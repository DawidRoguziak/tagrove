//! `UiModal`: a dialog over a dimmed backdrop, one layer of the layer stack.
//!
//! The owner keeps a [`ModalState`] for as long as it lives and renders a [`Modal`]
//! with the content every frame, open or not, as Solid owners keep `UiModal` mounted:
//!
//! - **Open**: [`ModalState::set_open`] registers a modal layer. The dialog fades in
//!   (opacity only, `--motion-entrance`) and takes the focus one frame later.
//! - **Close request**: Escape (only while it is the top layer) or a press on the
//!   backdrop (only while open, on top, and `close_on_overlay_click`) emit
//!   [`ModalEvent::Dismiss`]. The owner decides and calls `set_open(false)`.
//! - **Close**: the layer is released at once, so the focus goes back one frame later,
//!   while the dialog fades out (`--motion-exit`). It stays drawn and blocks the pointer
//!   until the fade ends, but takes no input: a focus inside it moves to the window's
//!   root at once (`inert`). Owners show the values it had open with
//!   `media_tagger_client::overlay::ModalSnapshot`.
//!
//! Render the `Modal` inside the window's [`super::layers::root`]; it draws itself over
//! the whole window.

use std::time::Duration;

use gpui::{
    anchored, deferred, div, prelude::*, px, AnyElement, App, Context, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, MouseButton, Role, SharedString, Task, Window,
};
use media_tagger_client::{
    controls::dialog_visuals,
    icons::IconName,
    overlay::{LayerId, ModalMotion, ModalPresence, ModalSize, Phase},
    probe::Busy,
    theme::Theme,
};

use super::{
    button::Button,
    fonts,
    icon::Icon,
    layers::{self, LayerOptions},
    theme::{self, color, fading_shadows, weight},
};
use crate::control::hooks::{self, Target};

/// The key context of an open dialog's content.
pub const KEY_CONTEXT: &str = "UiModal";

/// What a modal asks of its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalEvent {
    /// Escape or a press on the backdrop: the owner's `onClose`.
    Dismiss,
}

pub struct ModalState {
    presence: ModalPresence,
    layer: Option<LayerId>,
    close_on_escape: bool,
    close_on_overlay_click: bool,
    focus_handle: FocusHandle,
    initial_focus: Option<FocusHandle>,
    restore_focus: Option<FocusHandle>,
    origin: std::time::Instant,
    timer: Option<Task<()>>,
}

impl EventEmitter<ModalEvent> for ModalState {}

impl Focusable for ModalState {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ModalState {
    /// A closed modal with the motion of every dialog except the lightbox.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::with_motion(ModalMotion::DEFAULT, cx)
    }

    pub fn with_motion(motion: ModalMotion, cx: &mut Context<Self>) -> Self {
        cx.on_release(|state: &mut Self, cx| {
            if let Some(layer) = state.layer.take() {
                layers::forget(layer, cx);
            }
        })
        .detach();
        let origin = cx.background_executor().now();
        Self {
            presence: ModalPresence::new(
                false,
                super::motion::effective_reduce_motion(cx),
                motion,
                Duration::ZERO,
            ),
            layer: None,
            close_on_escape: true,
            close_on_overlay_click: true,
            focus_handle: cx.focus_handle(),
            initial_focus: None,
            restore_focus: None,
            origin,
            timer: None,
        }
    }

    fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.origin)
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_open()
    }

    pub fn phase(&self) -> Phase {
        self.presence.phase()
    }

    /// Open, or still fading out.
    pub fn is_present(&self) -> bool {
        self.presence.is_present()
    }

    pub fn layer(&self) -> Option<LayerId> {
        self.layer
    }

    /// The fade in or out has not ended: the owner of a dialog that draws itself (the
    /// lightbox) asks for another frame.
    pub fn is_fading(&self, cx: &App) -> bool {
        !self.presence.is_settled(self.now(cx))
    }

    /// The opacity the backdrop and dialog are drawn with now.
    pub fn opacity(&self, cx: &App) -> f32 {
        self.presence.opacity(self.now(cx))
    }

    /// Vertical settle offset in pixels (`6px -> 0` while opening, `0` otherwise).
    pub fn translate_y(&self, cx: &App) -> f32 {
        self.presence.translate_y(self.now(cx))
    }

    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_open() == open {
            return;
        }
        self.presence
            .set_reduced_motion(super::motion::effective_reduce_motion(cx));
        let now = self.now(cx);
        let timer = self.presence.set_open(open, now);
        self.timer = timer.map(|(generation, duration)| {
            hooks::busy_for(Busy::ModalFade, duration);
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update_in(cx, |state, window, cx| {
                    if state.presence.finish(generation) {
                        cx.notify();
                        window.refresh();
                    }
                })
                .ok();
            })
        });
        if open {
            let this = cx.entity().downgrade();
            let mut options = LayerOptions::modal(self.focus_handle.clone(), move |_, cx| {
                this.update(cx, |_, cx| cx.emit(ModalEvent::Dismiss)).ok();
            });
            options.close_on_escape = self.close_on_escape;
            options.initial_focus = self.initial_focus.clone();
            self.layer = Some(layers::register(options, window, cx));
        } else if let Some(layer) = self.layer.take() {
            // The closing content is `inert`: the focus leaves it at once, as a browser
            // moves it to the body, so no key reaches the dialog while it fades out.
            // The restore one frame later moves it on from the root.
            if self.focus_handle.contains_focused(window, cx) {
                layers::focus_root(window, cx);
            }
            layers::release(layer, self.restore_focus.clone(), window, cx);
        }
        cx.notify();
        window.refresh();
    }

    /// `closeOnEscape` (default true).
    pub fn set_close_on_escape(&mut self, close_on_escape: bool, cx: &mut Context<Self>) {
        self.close_on_escape = close_on_escape;
        if let Some(layer) = self.layer {
            layers::set_close_on_escape(layer, close_on_escape, cx);
        }
    }

    /// `closeOnOverlayClick` (default true).
    pub fn set_close_on_overlay_click(&mut self, close: bool) {
        self.close_on_overlay_click = close;
    }

    /// The element focused when the dialog opens (`data-initial-focus`); without one its
    /// first tab stop, else the dialog itself.
    pub fn set_initial_focus(&mut self, focus: Option<FocusHandle>) {
        self.initial_focus = focus;
    }

    /// `getRestoreFocus`: where the focus goes when the dialog closes, instead of the
    /// element that had it when it opened.
    pub fn set_restore_focus(&mut self, focus: Option<FocusHandle>) {
        self.restore_focus = focus;
    }

    fn backdrop_pressed(&mut self, cx: &mut Context<Self>) {
        let on_top = self.layer.is_some_and(|layer| layers::is_top(layer, cx));
        if self.presence.is_open() && self.close_on_overlay_click && on_top {
            cx.emit(ModalEvent::Dismiss);
        }
    }
}

/// The dialog surface of `UiModal` (`media_tagger_client::controls::dialog_visuals`):
/// a 12 px card with a 1px `border_default` edge, padded as the viewport allows.
pub fn modal_surface(theme: Theme, viewport_width: f32) -> gpui::Div {
    modal_surface_at(theme, viewport_width, 1.0)
}

/// [`modal_surface`] drawn at `opacity`: ramps outer drop shadows smoothly via
/// [`fading_shadows`] so modal edges never flash bright and snap dark at `t == 1.0`.
pub fn modal_surface_at(theme: Theme, viewport_width: f32, opacity: f32) -> gpui::Div {
    let visuals = dialog_visuals(theme.tokens());
    div()
        .rounded(px(visuals.radius))
        .border_1()
        .border_color(color(visuals.border))
        .bg(color(visuals.background))
        .p(px(ModalSize::content_padding(viewport_width)))
        .shadow(fading_shadows(visuals.shadows, visuals.background, opacity))
}

/// The backdrop colour: the theme's scrim.
pub fn backdrop_color(theme: Theme) -> gpui::Hsla {
    color(dialog_visuals(theme.tokens()).scrim)
}

fn backdrop_color_at(theme: Theme, opacity: f32) -> gpui::Hsla {
    let mut scrim = backdrop_color(theme);
    scrim.a *= opacity.clamp(0.0, 1.0);
    scrim
}

/// The title of a dialog: Inter at `section-title` (15/20) in `text_primary`. A dialog
/// is drawn `deferred`, outside the text styles of its owner, so the title names its
/// whole style.
pub fn title(theme: Theme, text: impl Into<SharedString>) -> gpui::Div {
    let visuals = dialog_visuals(theme.tokens());
    div()
        .text_size(px(visuals.title_size))
        .line_height(px(visuals.title_line_height))
        .font_family(fonts::SANS)
        .font_weight(weight(visuals.title_weight))
        .text_color(color(visuals.title))
        .child(text.into())
}

/// The side of the icon that leads a dialog's header, in pixels.
pub const HEADER_ICON_SIZE: f32 = 18.0;
/// The side of the header's close button (`28×28` per Precision Studio).
pub const HEADER_CLOSE_SIZE: f32 = 28.0;
/// The debug selector of the header's close button.
pub const HEADER_CLOSE_SELECTOR: &str = "modal-close";

/// The close button of a dialog's header: a round icon button with a cross, `label` its
/// accessible name and its tooltip (`common.close`). The owner adds `on_click`; the
/// button closes as Escape does.
pub fn close_button(
    id: impl Into<ElementId>,
    theme: Theme,
    label: impl Into<SharedString>,
) -> Button {
    let label = label.into();
    Button::icon(id, IconName::Close, label.clone())
        .size(HEADER_CLOSE_SIZE)
        .tooltip(label)
        .debug_selector(HEADER_CLOSE_SELECTOR)
        .theme(theme)
}

/// The header of a wide dialog: an optional icon in the accent colour, the title, a thin
/// divider and `badge` after it when there is one, then a spacer and `close`
/// ([`close_button`] with its `on_click`) at the right. The E2E control surface finds the
/// close button as `@button:common.close`.
pub fn header(
    theme: Theme,
    icon: Option<IconName>,
    text: impl Into<SharedString>,
    badge: Option<AnyElement>,
    close: Option<Button>,
) -> gpui::Div {
    let roles = &theme.tokens().roles;
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .when_some(icon, |header, icon| {
            header.child(
                Icon::new(icon)
                    .size(HEADER_ICON_SIZE)
                    .color(color(roles.accent_text)),
            )
        })
        .child(title(theme, text))
        .when_some(badge, |header, badge| {
            header
                .child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(20.))
                        .bg(color(roles.border_subtle)),
                )
                .child(badge)
        })
        .child(div().flex_1())
        .when_some(close, |header, close| {
            header.child(hooks::target(Target::Button("common.close"), close))
        })
}

/// Padded Precision Studio modal header band (`14px 18px`, bottom `border_subtle` hairline)
/// for flush modals (`Modal::flush(true)`).
pub fn header_band(
    theme: Theme,
    icon: Option<IconName>,
    text: impl Into<SharedString>,
    badge: Option<AnyElement>,
    close: Option<Button>,
) -> gpui::Div {
    let visuals = dialog_visuals(theme.tokens());
    div()
        .px(px(visuals.header_padding_x))
        .py(px(visuals.header_padding_y))
        .border_b_1()
        .border_color(color(visuals.header_border))
        .child(header(theme, icon, text, badge, close))
}

/// Padded Precision Studio modal footer band (`12px 18px` on `bg_sidebar`, top
/// `border_subtle` hairline, rounded bottom corners matching `RADII.lg` so `overflow_hidden`
/// never clips corners square).
pub fn footer_band(theme: Theme) -> gpui::Div {
    let visuals = dialog_visuals(theme.tokens());
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .px(px(visuals.footer_padding_x))
        .py(px(visuals.footer_padding_y))
        .bg(color(visuals.footer_background))
        .border_t_1()
        .border_color(color(visuals.footer_border))
        .rounded_b(px((visuals.radius - 1.0).max(0.0)))
}

/// Adds a handler of the owner's to the dialog's content.
type ContentDecorator = Box<dyn FnOnce(gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div>>;

/// The element of a dialog. Render it every frame; it draws nothing while the state is
/// hidden.
#[derive(IntoElement)]
pub struct Modal {
    id: ElementId,
    state: Entity<ModalState>,
    label: Option<SharedString>,
    size: ModalSize,
    max_width: Option<f32>,
    height: Option<f32>,
    max_height: Option<f32>,
    flush: bool,
    theme: Option<Theme>,
    children: Vec<AnyElement>,
    /// A key context of the owner's, beside [`KEY_CONTEXT`].
    context: Option<&'static str>,
    /// The owner's action handlers, put on the dialog's content.
    actions: Vec<ContentDecorator>,
}

impl Modal {
    pub fn new(id: impl Into<ElementId>, state: &Entity<ModalState>) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            label: None,
            size: ModalSize::default(),
            max_width: None,
            height: None,
            max_height: None,
            flush: false,
            theme: None,
            children: Vec::new(),
            context: None,
            actions: Vec::new(),
        }
    }

    /// A key context of the owner's on the dialog's content, beside [`KEY_CONTEXT`]: a
    /// key bound in it reaches [`Modal::on_action`] wherever the focus is in the dialog,
    /// the content itself included (a press on its blank space focuses it).
    pub fn key_context(mut self, context: &'static str) -> Self {
        self.context = Some(context);
        self
    }

    /// An action handler on the dialog's content, the element that holds the focus of
    /// the dialog and is around every control in it.
    pub fn on_action<A: gpui::Action>(
        mut self,
        listener: impl Fn(&A, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.actions
            .push(Box::new(move |content| content.on_action(listener)));
        self
    }

    /// An action handler on the dialog's content in the capture phase: it runs before
    /// the focused control's own (a text field's paste) and may stop the action there.
    pub fn capture_action<A: gpui::Action>(
        mut self,
        listener: impl Fn(&A, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.actions
            .push(Box::new(move |content| content.capture_action(listener)));
        self
    }

    /// The accessible name of the dialog (`ariaLabel`).
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn size(mut self, size: ModalSize) -> Self {
        self.size = size;
        self
    }

    /// Clamps the dialog's maximum width in logical CSS pixels (still respecting the
    /// viewport overlay padding on narrow windows).
    pub fn max_width(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }

    /// Takes the dialog's padding away: the content reaches its edges and pads itself
    /// (a dialog of bands with hairlines between them).
    pub fn flush(mut self, flush: bool) -> Self {
        self.flush = flush;
        self
    }

    /// A fixed height of the dialog, padding included, in place of its content's
    /// (`h-[90vh]` in `contentClassName`).
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// The dialog is as high as its content up to `max_height` (padding included); the
    /// surface is a column, so a child that may shrink (`min_h_0`, a scroller) takes the
    /// room that is left when the content is taller.
    pub fn max_height(mut self, max_height: f32) -> Self {
        self.max_height = Some(max_height);
        self
    }
}

impl ParentElement for Modal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state.read(cx);
        if !state.is_present() {
            return div().into_any_element();
        }
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let open = state.is_open();
        let opacity = state.opacity(cx);
        let slide_y = state.translate_y(cx);
        if !state.presence.is_settled(state.now(cx)) {
            window.request_animation_frame();
        }
        let focus_handle = state.focus_handle.clone();
        // The window's own box, inside the shadow margin of a rounded window.
        let window_box = super::window_frame::content_bounds(window, cx);
        let radius = super::window_frame::shape(window, cx).radius;
        let viewport = window_box.size;
        let width = f32::from(viewport.width);

        let dialog_width = match self.max_width {
            Some(max_width) => max_width
                .min(width - 2.0 * ModalSize::overlay_padding(width))
                .max(0.0),
            None => self.size.width(width),
        };
        let content = modal_surface_at(theme, width, opacity)
            .id((self.id.clone(), "dialog"))
            .relative()
            .when(slide_y != 0.0, |content| content.top(px(slide_y)))
            .w(px(dialog_width))
            .when(self.flush, |content| content.p_0())
            .when_some(self.height, |content, height| content.h(px(height)))
            .when_some(self.max_height, |content, height| {
                content.max_h(px(height)).flex().flex_col()
            })
            .key_context(
                match self.context {
                    Some(context) => format!("{KEY_CONTEXT} {context}"),
                    None => KEY_CONTEXT.to_owned(),
                }
                .as_str(),
            )
            .track_focus(&focus_handle)
            // A press inside the dialog never reaches the backdrop.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(open, |content| {
                let content = content.role(Role::Dialog);
                match self.label.clone() {
                    Some(label) => content.aria_label(label),
                    None => content,
                }
            })
            .children(self.children);
        let content = self
            .actions
            .into_iter()
            .fold(content, |content, add| add(content))
            // Fading out: still drawn, no longer interactive (`inert`).
            .when(!open, |content| {
                content.child(div().id("inert").absolute().inset_0().occlude())
            });

        let content = content.opacity(opacity);

        let state = self.state.clone();
        // Keep the backdrop scrim as an independent sibling layer (fading only its own
        // alpha) so `content` fades cleanly on its own without parent-opacity stacking
        // across the scrim and modal edges.
        let backdrop = div()
            .absolute()
            .inset_0()
            .rounded(px(radius))
            .bg(backdrop_color_at(theme, opacity))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                state.update(cx, |state, cx| state.backdrop_pressed(cx));
            });
        let overlay = div()
            .id(self.id)
            .relative()
            .occlude()
            .w(viewport.width)
            .h(viewport.height)
            .rounded(px(radius))
            .flex()
            .items_center()
            .justify_center()
            .p(px(ModalSize::overlay_padding(width)))
            .child(backdrop)
            .child(content);
        deferred(anchored().position(window_box.origin).child(overlay))
            .with_priority(layers::priority::MODAL)
            .into_any_element()
    }
}
