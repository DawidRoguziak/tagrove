//! `UiButton` and `UiIconButton`.
//!
//! A button is a focusable tab stop while it is enabled; Enter and Space activate the
//! focused one (GPUI's keyboard click). Its focus handle lives in the element state
//! under the button's id unless the owner gives one with [`Button::track_focus`],
//! which the owner needs to restore the focus to the button (a dialog's trigger).

use std::rc::Rc;

use gpui::{
    div, prelude::*, px, App, ClickEvent, ElementId, FocusHandle, Role, SharedString, Toggled,
    Window,
};
use media_tagger_client::{
    controls::{
        button_visuals_for, icon_button_visuals_for, ButtonSize, ButtonState, ButtonVariant,
        ButtonVisuals, IconButtonKind, TooltipContent, TooltipPlacement,
    },
    icons::IconName,
    theme::{Rgba, Shadow, Theme},
};

use super::focus_visible;
use super::{
    icon::Icon,
    theme::{self, box_shadow, color, focus_ring, shadows_beneath, weight, RingBorder},
    tooltip::{TooltipExt, TooltipOptions},
};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

enum Content {
    Label(SharedString),
    Icon {
        icon: IconName,
        kind: IconButtonKind,
    },
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    content: Content,
    variant: ButtonVariant,
    button_size: Option<ButtonSize>,
    disabled: bool,
    theme: Option<Theme>,
    focus_handle: Option<FocusHandle>,
    aria_label: Option<SharedString>,
    leading_icon: Option<(IconName, f32)>,
    trailing_icon: Option<(IconName, f32)>,
    leading_dot: Option<Rgba>,
    gap: Option<f32>,
    pressed: Option<bool>,
    debug_selector: Option<SharedString>,
    size: Option<f32>,
    height: Option<f32>,
    text_size: Option<f32>,
    transparent: bool,
    icon_half_turn: bool,
    icon_heavy: bool,
    full_width: bool,
    truncate: bool,
    max_width: Option<f32>,
    inert: bool,
    tooltip: Option<TooltipContent>,
    tooltip_placement: TooltipPlacement,
    owns_pointer: bool,
    radius: Option<f32>,
    borderless: bool,
    tint: Option<Rgba>,
    fill: Option<(Rgba, Rgba)>,
    stage_control: bool,
    leading_icon_filled: bool,
    padding_x: Option<f32>,
    icon_size: Option<f32>,
    on_click: Option<ClickHandler>,
}

impl Button {
    /// A text button (`UiButton`), secondary unless [`Self::variant`] says otherwise.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            content: Content::Label(label.into()),
            variant: ButtonVariant::default(),
            button_size: None,
            disabled: false,
            theme: None,
            focus_handle: None,
            aria_label: None,
            leading_icon: None,
            trailing_icon: None,
            leading_dot: None,
            gap: None,
            pressed: None,
            debug_selector: None,
            size: None,
            height: None,
            text_size: None,
            transparent: false,
            icon_half_turn: false,
            icon_heavy: false,
            full_width: false,
            truncate: false,
            max_width: None,
            inert: false,
            tooltip: None,
            tooltip_placement: TooltipPlacement::Bottom,
            owns_pointer: false,
            radius: None,
            borderless: false,
            tint: None,
            fill: None,
            stage_control: false,
            leading_icon_filled: false,
            padding_x: None,
            icon_size: None,
            on_click: None,
        }
    }

    /// Draws a text button as an active toggle tinted with `ink`: the label and icon in
    /// it, the fill `ink` at 12 % and the edge at 40 % (the active icon button's look).
    /// `None` leaves the variant's colours.
    pub fn tint(mut self, ink: Option<Rgba>) -> Self {
        self.tint = ink;
        self
    }

    /// The fill at rest and under the pointer in place of the variant's, the edge
    /// staying the variant's (the translucent round buttons floating over the
    /// lightbox's stage).
    pub fn fill(mut self, rest: Rgba, hover: Rgba) -> Self {
        self.fill = Some((rest, hover));
        self
    }

    /// Styles the button with Precision Studio darkroom stage tokens (`stage_control_*`)
    /// so floating stage controls stay high-contrast in both Light and Dark themes.
    pub fn stage_control(mut self, enabled: bool) -> Self {
        self.stage_control = enabled;
        self
    }

    /// The inline padding of a text button in place of the variant's (`px-2` of the
    /// quiet pills in the gallery's tools row).
    pub fn padding_x(mut self, padding: f32) -> Self {
        self.padding_x = Some(padding);
        self
    }

    /// The side of an icon button's icon in place of the 20 px default (the 16 px
    /// icons of the gallery island's round buttons).
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Fills the leading icon (the heart of an active favourites toggle).
    pub fn leading_icon_filled(mut self, filled: bool) -> Self {
        self.leading_icon_filled = filled;
        self
    }

    /// Shows an `8px` circular colour dot before the label (category pills & chips).
    pub fn leading_dot(mut self, dot: Option<Rgba>) -> Self {
        self.leading_dot = dot;
        self
    }

    /// No border and no shadow; a plain icon button also shows its fill only under
    /// the pointer (the quiet buttons of the floating header). A pressed or active
    /// button keeps its fill.
    pub fn borderless(mut self, borderless: bool) -> Self {
        self.borderless = borderless;
        self
    }

    /// The radius of the corners in place of the variant's pill (a square-ish
    /// control).
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    /// Tier 1 tooltip text shown while the pointer rests on the button (or keyboard
    /// `:focus-visible` arrives), also when disabled. Not the accessible name: an icon
    /// button's is its label.
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.tooltip = Some(TooltipContent::tier1(text.to_string()));
        self
    }

    /// Structured Precision Studio tooltip (Tier 1, 2, or 3) anchored to this button.
    pub fn tooltip_content(mut self, content: impl Into<TooltipContent>) -> Self {
        self.tooltip = Some(content.into());
        self
    }

    /// Preferred side where this button's tooltip anchors (`Bottom` by default).
    pub fn tooltip_placement(mut self, placement: TooltipPlacement) -> Self {
        self.tooltip_placement = placement;
        self
    }

    /// The pointer over the button is not over what lies behind it
    /// (`block_mouse_except_scroll`). For a button with a tooltip inside an element
    /// that has a tooltip of its own: the outer text would otherwise show first when
    /// the pointer came across the outer element.
    pub fn owns_pointer(mut self, owns: bool) -> Self {
        self.owns_pointer = owns;
        self
    }

    /// Draws the button as it is and takes it out of the tab order and away from the
    /// pointer: a control under a drawer or a scrim (the `inert` attribute).
    pub fn inert(mut self, inert: bool) -> Self {
        self.inert = inert;
        self
    }

    /// A text button as wide as its container (`w-full justify-center`).
    pub fn full_width(mut self, full_width: bool) -> Self {
        self.full_width = full_width;
        self
    }

    /// Truncates an overflowing text label with an ellipsis (`…`) instead of expanding
    /// the button beyond its parent or [`Self::max_width`].
    pub fn truncate(mut self, truncate: bool) -> Self {
        self.truncate = truncate;
        self
    }

    /// Caps the button's width in CSS pixels (typically paired with [`Self::truncate`]).
    pub fn max_width(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self
    }

    /// Draws the icon of an icon button turned by half a turn (`rotate-180` in
    /// `iconClassName`).
    pub fn icon_half_turn(mut self, half_turn: bool) -> Self {
        self.icon_half_turn = half_turn;
        self
    }

    /// Draws the icon of an icon button with the heavier stroke (`[stroke-width:2.4]`
    /// in the icon's class).
    pub fn icon_heavy(mut self, heavy: bool) -> Self {
        self.icon_heavy = heavy;
        self
    }

    /// An icon button (`UiIconButton`). `label` is its accessible name (`aria-label`).
    pub fn icon(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            content: Content::Icon {
                icon,
                kind: IconButtonKind::Plain,
            },
            aria_label: Some(label.into()),
            ..Self::new(id, SharedString::default())
        }
    }

    /// Typed Precision Studio size class (`Xs`, `Sm`, `Md`, `Lg`).
    /// Text buttons default to `Md` (32 px); icon buttons default to `Sm` (28 px).
    pub fn button_size(mut self, size: ButtonSize) -> Self {
        self.button_size = Some(size);
        self
    }

    /// The side of a square icon button in place of the default 28 px
    /// (`ICON_BUTTON_SIZE_SMALL` 28, `ICON_BUTTON_SIZE_MEDIUM` 32).
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    /// The height of a text button in place of its 32 px (`h-7!`).
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// The font size of a text button (`text-xs`).
    pub fn text_size(mut self, size: f32) -> Self {
        self.text_size = Some(size);
        self
    }

    /// No border and no background, also on hover (`border-transparent!
    /// bg-transparent!`); the text colour still changes on hover.
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// `active` of an icon button; the heart is filled and tinted with the favourite
    /// colour.
    pub fn active(mut self, active: bool) -> Self {
        if let Content::Icon { icon, kind } = &mut self.content {
            if !matches!(*kind, IconButtonKind::Danger | IconButtonKind::DangerSubtle) {
                *kind = if active {
                    IconButtonKind::Active {
                        heart: *icon == IconName::Heart,
                    }
                } else {
                    IconButtonKind::Plain
                };
            }
        }
        self
    }

    /// `danger` of an icon button.
    pub fn danger(mut self, danger: bool) -> Self {
        if let Content::Icon { kind, .. } = &mut self.content {
            *kind = if danger {
                IconButtonKind::Danger
            } else {
                IconButtonKind::Plain
            };
        }
        self
    }

    /// Calm row-level destructive icon button (`text_muted` at rest, `danger` +
    /// `danger_subtle` on hover/press).
    pub fn danger_subtle(mut self, danger_subtle: bool) -> Self {
        if let Content::Icon { kind, .. } = &mut self.content {
            *kind = if danger_subtle {
                IconButtonKind::DangerSubtle
            } else {
                IconButtonKind::Plain
            };
        }
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draws with these tokens instead of the active theme's.
    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }

    /// The focus handle of the button, for an owner that moves the focus to it.
    pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }

    /// An icon of `size` CSS pixels before the label of a text button (`<UiIcon>` as the
    /// first child of `UiButton`), in the label's colour.
    pub fn leading_icon(mut self, icon: IconName, size: f32) -> Self {
        self.leading_icon = Some((icon, size));
        self
    }

    /// An icon of `size` CSS pixels after the label of a text button, in the label's colour.
    pub fn trailing_icon(mut self, icon: IconName, size: f32) -> Self {
        self.trailing_icon = Some((icon, size));
        self
    }

    /// The space between the leading icon and the label, when it is not the
    /// button's own (`gap-2` on a `UiButton`).
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = Some(gap);
        self
    }

    /// A toggle button and whether it is on (`aria-pressed`).
    pub fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = Some(pressed);
        self
    }

    /// A debug selector for tests (`VisualTestContext::debug_bounds`); a no-op outside
    /// test builds.
    pub fn debug_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.debug_selector = Some(selector.into());
        self
    }

    /// The accessible name, when it differs from the label.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    fn resolved_size(&self) -> ButtonSize {
        self.button_size.unwrap_or(match self.content {
            Content::Label(_) => ButtonSize::Md,
            Content::Icon { .. } => ButtonSize::Sm,
        })
    }

    fn visuals(&self, theme: Theme, hovered: bool, pressed: bool) -> ButtonVisuals {
        let state = ButtonState {
            hovered,
            pressed,
            disabled: self.disabled,
        };
        let size = self.resolved_size();
        let effective_variant = if self.pressed == Some(true)
            && matches!(
                self.variant,
                ButtonVariant::Default | ButtonVariant::Ghost | ButtonVariant::Secondary
            ) {
            ButtonVariant::GhostActive
        } else {
            self.variant
        };
        let mut visuals = match self.content {
            Content::Label(_) => button_visuals_for(theme.tokens(), effective_variant, size, state),
            Content::Icon { kind, .. } => {
                icon_button_visuals_for(theme.tokens(), kind, size, state)
            }
        };
        // An icon button with both is `size` wide and `height` tall (`h-[50px]! w-10!`).
        if let Some(height) = self.height.or(self.size) {
            visuals.height = height;
        }
        if let Some(size) = self.text_size {
            visuals.font_size = size;
        }
        if let (Some(padding), Content::Label(_)) = (self.padding_x, &self.content) {
            visuals.padding_x = padding;
        }
        if self.borderless {
            visuals.border = Rgba::TRANSPARENT;
            visuals.inset_shine = None;
            visuals.shadows = &[];
            let plain = matches!(
                self.content,
                Content::Icon {
                    kind: IconButtonKind::Plain,
                    ..
                }
            );
            if plain && !hovered && !pressed {
                visuals.background = Rgba::TRANSPARENT;
            }
        }
        let darken_press = |c: Rgba| {
            let rgb = c.mix_srgb(86, Rgba::hex(0x000000));
            Rgba { a: c.a, ..rgb }
        };
        if let Some((rest, hover)) = self.fill {
            visuals.background = if pressed {
                darken_press(hover)
            } else if hovered {
                hover
            } else {
                rest
            };
        }
        if self.stage_control {
            let roles = &theme.tokens().roles;
            visuals.background = if pressed {
                darken_press(roles.stage_control_hover)
            } else if hovered {
                roles.stage_control_hover
            } else {
                roles.stage_control_bg
            };
            visuals.border = if hovered || pressed {
                roles.border_strong
            } else {
                roles.stage_control_border
            };
            visuals.text = roles.stage_control_text;
        }
        if let Some(ink) = self.tint {
            visuals.text = ink;
            visuals.background = if pressed {
                ink.with_alpha_percent(28)
            } else if hovered {
                ink.with_alpha_percent(20)
            } else {
                ink.with_alpha_percent(12)
            };
            visuals.border = if pressed {
                ink.with_alpha_percent(65)
            } else if hovered {
                ink.with_alpha_percent(55)
            } else {
                ink.with_alpha_percent(40)
            };
        }
        if let Some(radius) = self.radius {
            visuals.radius = radius;
        }
        // No corner radius exceeds half the shorter side.
        let icon_width = self.size.unwrap_or(size.height());
        let shorter = match self.content {
            Content::Icon { .. } => visuals.height.min(icon_width),
            Content::Label(_) => visuals.height,
        };
        visuals.radius = visuals.radius.min(shorter / 2.0);
        if self.transparent {
            visuals.border = Rgba::TRANSPARENT;
            visuals.background = Rgba::TRANSPARENT;
            visuals.inset_shine = None;
            visuals.shadows = &[];
        }
        visuals
    }
}

/// The focus handle a control keeps in its element state under `id`: a tab stop.
pub(crate) fn keyed_focus_handle(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle().tab_stop(true))
        .read(cx)
        .clone()
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let size = self.resolved_size();
        let rest = self.visuals(theme, false, false);
        let hover = self.visuals(theme, true, false);
        let active = self.visuals(theme, true, true);
        let focus_handle = self
            .focus_handle
            .clone()
            .unwrap_or_else(|| keyed_focus_handle(&self.id, window, cx));
        let focus_visible = !self.disabled && focus_visible::ring_shows(&focus_handle, window, cx);
        let mut shadows = shadows_beneath(rest.shadows, rest.background, rest.opacity);
        if let Some(shine) = rest.inset_shine {
            shadows.insert(
                0,
                box_shadow(&Shadow {
                    offset_x: 0.0,
                    offset_y: 1.0,
                    blur: 0.0,
                    spread: 0.0,
                    color: shine,
                    inset: true,
                }),
            );
        }

        let hover_group = (!self.disabled && !self.inert && hover.text != rest.text)
            .then(|| SharedString::from(format!("button-hover-{:?}", self.id)));

        let button = div()
            .id(self.id.clone())
            .when_some(hover_group.clone(), |button, group| button.group(group))
            .role(Role::Button)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(self.gap.unwrap_or(rest.gap)))
            .h(px(rest.height))
            .px(px(rest.padding_x))
            .rounded(px(rest.radius))
            .border_1()
            .border_color(color(rest.border))
            .bg(color(rest.background))
            .text_color(color(rest.text))
            .text_size(px(rest.font_size))
            .font_weight(weight(rest.font_weight))
            .whitespace_nowrap()
            .shadow(shadows)
            .opacity(rest.opacity)
            .when(self.full_width, |button| button.w_full())
            .when(self.truncate, |button| button.min_w_0().max_w_full())
            .when_some(self.max_width, |button, max_width| {
                button.max_w(px(max_width))
            })
            .when_some(self.aria_label.clone(), |button, label| {
                button.aria_label(label)
            })
            .when_some(self.pressed, |button, pressed| {
                button.aria_toggled(if pressed {
                    Toggled::True
                } else {
                    Toggled::False
                })
            })
            .when_some(self.debug_selector, |button, selector| {
                button.debug_selector(move || selector.to_string())
            })
            .when(focus_visible, |button| {
                button.child(focus_ring(
                    rest.focus_ring,
                    rest.radius,
                    RingBorder::all(rest.border_width),
                ))
            });
        let button = match self.content {
            Content::Label(label) => button
                .when_some(self.leading_dot, |button, dot_color| {
                    button.child(
                        div()
                            .flex_none()
                            .size(px(8.0))
                            .rounded_full()
                            .border_1()
                            .border_color(color(theme.tokens().roles.border_default))
                            .bg(color(dot_color)),
                    )
                })
                .when_some(self.leading_icon, |button, (icon, size)| {
                    button.child(
                        Icon::new(icon)
                            .size(size)
                            .filled(self.leading_icon_filled)
                            .color(color(rest.text))
                            .when_some(hover_group.clone(), |icon, group| {
                                icon.group_hover_color(group, color(hover.text))
                            }),
                    )
                })
                .child(if self.truncate {
                    div().min_w_0().truncate().child(label).into_any_element()
                } else {
                    label.into_any_element()
                })
                .when_some(self.trailing_icon, |button, (icon, size)| {
                    button.child(
                        Icon::new(icon)
                            .size(size)
                            .color(color(rest.text))
                            .when_some(hover_group, |icon, group| {
                                icon.group_hover_color(group, color(hover.text))
                            }),
                    )
                }),
            Content::Icon { icon, kind } => button.w(px(self.size.unwrap_or(size.height()))).child(
                Icon::new(icon)
                    .size(self.icon_size.unwrap_or(rest.icon_size))
                    .filled(
                        icon == IconName::Heart && matches!(kind, IconButtonKind::Active { .. }),
                    )
                    .half_turn(self.icon_half_turn)
                    .heavy(self.icon_heavy)
                    .color(color(rest.text))
                    .when_some(hover_group, |icon, group| {
                        icon.group_hover_color(group, color(hover.text))
                    }),
            ),
        };
        // An inert control is not hit by the pointer, so it shows no tooltip.
        let tooltip = self.tooltip.filter(|_| !self.inert);
        let tooltip_placement = self.tooltip_placement;
        let tooltip_focus = (!self.disabled && !self.inert).then_some(focus_handle.clone());
        let button = button
            .when_some(tooltip, |button, content| {
                let mut options = TooltipOptions::new(tooltip_placement);
                if let Some(handle) = tooltip_focus {
                    options = options.focus_handle(handle);
                }
                button.tooltip_with_options(content, options, cx)
            })
            .when(self.owns_pointer && !self.inert, |button| {
                button.block_mouse_except_scroll()
            });
        if self.disabled {
            return button.cursor_not_allowed();
        }
        if self.inert {
            return button;
        }
        let on_click = self.on_click;
        button
            .track_focus(&focus_handle)
            .cursor_pointer()
            .hover(move |style| {
                style
                    .bg(color(hover.background))
                    .border_color(color(hover.border))
                    .text_color(color(hover.text))
            })
            .active(move |style| {
                style
                    .bg(color(active.background))
                    .border_color(color(active.border))
                    .text_color(color(active.text))
            })
            .when_some(on_click, |button, on_click| {
                button.on_click(move |event, window, cx| on_click(event, window, cx))
            })
    }
}
