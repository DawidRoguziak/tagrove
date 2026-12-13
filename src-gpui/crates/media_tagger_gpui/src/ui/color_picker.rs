//! The colour picker: a field of saturation and brightness over the current hue, a hue
//! slider, an opacity slider, the hex text, a row of ready swatches, the button that
//! chooses the theme's look, and a preview over a checkerboard. The state and the
//! arithmetic are [`media_tagger_client::controls::color_picker`]; this view draws the
//! parts and routes input to it.
//!
//! # Drawing
//!
//! The pinned GPUI draws linear gradients with two stops (`gpui::linear_gradient`, also
//! used by the lightbox's video bar), so the field is the pure hue under two gradients,
//! white to clear from left to right and clear to black from top to bottom, and the
//! hue track is six two-stop gradients side by side. The sliders are the shared
//! [`Slider`] with a track of the picker's drawing ([`SliderTrack`]).
//!
//! # Owner
//!
//! The picker keeps its own state and tells the owner with
//! [`ColorPickerEvent::Change`] what the choice became (`None` is "Default (theme)"):
//! once for every edit that changes it, and [`ColorPickerCommit`] when the owner may write
//! it (the end of a drag of the field, Enter in the hex field, a swatch, the default
//! button). The owner sets a value from outside with
//! [`ColorPicker::set_value`], which does not emit.
//!
//! # Keys
//!
//! Tab walks the field, the hue slider, the opacity slider, the hex field, the swatches
//! (one stop for the group, as a radio group) and the default button. On the field the
//! arrows move the point by 1 %, the Page keys change brightness by 10 %, Home and End
//! take saturation to its ends; the sliders answer the keys of a range input; on the
//! swatches the arrows move the focus and Enter or Space chooses. In the hex field
//! Enter applies the text (an empty text is the default) and Escape puts back the
//! colour's own text; an Escape with nothing to put back goes on to the layer around.

use std::{cell::Cell, rc::Rc};

use crate::control::hooks::{self, Target};

use gpui::{
    actions, canvas, div, prelude::*, px, relative, App, Bounds, Context, DispatchPhase, Entity,
    EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Role, SharedString, Subscription, Window,
};
use media_tagger_client::{
    controls::{
        color_picker::{
            self as model, alpha_range, hue_range, hue_stops, ColorPickerTexts, FieldKey,
            FIELD_HEIGHT, HEX_PLACEHOLDER, PRESETS, SWATCHES_PER_ROW, SWATCH_GAP, SWATCH_SIZE,
            TRACK_HEIGHT,
        },
        rgba_of, ButtonVariant, FocusRing,
    },
    text::FieldSize,
    theme::{Rgba, Theme, RADII, TYPOGRAPHY},
};

use super::{
    button::Button,
    checkerboard::checkerboard,
    focus_visible,
    slider::{Slider, SliderEvent, SliderTrack},
    text_input::{actions as field_actions, TextInput, TextInputEvent},
    theme::{self, color, focus_ring, RingBorder},
};

/// The key context of the focused saturation and brightness field.
pub const FIELD_CONTEXT: &str = "UiColorField";
/// The key context of the swatches.
pub const SWATCH_CONTEXT: &str = "UiColorSwatches";

/// The point of the field: its diameter.
const POINT_SIZE: f32 = 14.0;
/// The preview's width and height (`28 × 30` per `components.md` §5).
const PREVIEW_SIZE: (f32, f32) = (28.0, 30.0);

actions!(
    ui_color_picker,
    [
        /// Arrow left on the field: less saturation.
        FieldLeft,
        /// Arrow right on the field: more saturation.
        FieldRight,
        /// Arrow up on the field: more brightness.
        FieldUp,
        /// Arrow down on the field: less brightness.
        FieldDown,
        FieldPageUp,
        FieldPageDown,
        FieldHome,
        FieldEnd,
        /// Arrow right and arrow down on the swatches.
        SwatchNext,
        /// Arrow left and arrow up on the swatches.
        SwatchPrevious,
    ]
);

/// The keys of the field and of the swatches.
pub fn key_bindings() -> Vec<KeyBinding> {
    let field = Some(FIELD_CONTEXT);
    let swatches = Some(SWATCH_CONTEXT);
    vec![
        KeyBinding::new("left", FieldLeft, field),
        KeyBinding::new("right", FieldRight, field),
        KeyBinding::new("up", FieldUp, field),
        KeyBinding::new("down", FieldDown, field),
        KeyBinding::new("pageup", FieldPageUp, field),
        KeyBinding::new("pagedown", FieldPageDown, field),
        KeyBinding::new("home", FieldHome, field),
        KeyBinding::new("end", FieldEnd, field),
        KeyBinding::new("right", SwatchNext, swatches),
        KeyBinding::new("down", SwatchNext, swatches),
        KeyBinding::new("left", SwatchPrevious, swatches),
        KeyBinding::new("up", SwatchPrevious, swatches),
    ]
}

pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPickerEvent {
    /// The choice after an edit that changed it: a colour `0xRRGGBBAA`, or `None` for
    /// the theme's look.
    Change(Option<u32>),
}

pub struct ColorPicker {
    state: model::ColorPicker,
    texts: ColorPickerTexts,
    theme: Option<Theme>,
    hue: Entity<Slider>,
    alpha: Entity<Slider>,
    hex: Entity<TextInput>,
    field_focus: FocusHandle,
    swatch_handles: Vec<FocusHandle>,
    /// The field as the last frame drew it: what a press is turned into a position with.
    field_span: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging: bool,
    /// The hex text was applied and is no colour.
    hex_invalid: bool,
    /// Names the hex field for the E2E control surface (`control:<prefix>-hex`); none: the
    /// default `control:color-hex`.
    control_prefix: Option<&'static str>,
    /// Draws the built-in "Default (theme)" button (the default); an owner that draws
    /// its own turns it off and calls [`Self::choose_default`].
    show_default: bool,
    /// Draws the 2×8 preset swatches inside the picker (the default); an owner that
    /// already renders [`QuickSwatches`] above the picker turns this off to avoid duplicate
    /// swatches and debug selectors.
    show_swatches: bool,
    _subscriptions: Vec<Subscription>,
}

/// The owner may write what the picker showed now: a drag of the field ended, Enter was
/// pressed in the hex field, a swatch or "Default (theme)" was chosen. Emitted after the
/// `Change` of the same edit, and also when that edit changed nothing. A key on the field
/// or a slider asks for no commit: the owner's own delay writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorPickerCommit;

impl EventEmitter<ColorPickerEvent> for ColorPicker {}
impl EventEmitter<ColorPickerCommit> for ColorPicker {}

impl Focusable for ColorPicker {
    /// The first stop of the picker: the field.
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.field_focus.clone()
    }
}

/// The track of the hue slider: the six ramps between the pure hues.
fn hue_track() -> SliderTrack {
    SliderTrack {
        height: TRACK_HEIGHT,
        paint: Rc::new(|| {
            let stops = hue_stops();
            div()
                .size_full()
                .flex()
                .children(stops.windows(2).enumerate().map(|(index, pair)| {
                    let segment = div().flex_1().h_full().bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(color(pair[0]), 0.),
                        gpui::linear_color_stop(color(pair[1]), 1.),
                    ));
                    match index {
                        0 => segment.rounded_l_full(),
                        5 => segment.rounded_r_full(),
                        _ => segment,
                    }
                }))
                .into_any_element()
        }),
    }
}

/// The track of the opacity slider: clear to `opaque` over a checkerboard.
fn alpha_track(opaque: Rgba) -> SliderTrack {
    SliderTrack {
        height: TRACK_HEIGHT,
        paint: Rc::new(move || {
            div()
                .size_full()
                .relative()
                .child(
                    // Half a pixel inside the gradient's edge, so the antialiased rim of the
                    // squares does not show round the opaque end cap.
                    div()
                        .absolute()
                        .inset(px(0.5))
                        .child(checkerboard(TRACK_HEIGHT / 2.0 - 0.5)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .bg(gpui::linear_gradient(
                            90.,
                            gpui::linear_color_stop(color(Rgba { a: 0, ..opaque }), 0.),
                            gpui::linear_color_stop(color(opaque), 1.),
                        )),
                )
                .into_any_element()
        }),
    }
}

impl ColorPicker {
    /// A picker showing `value` (`None`: the default choice), in `texts`.
    pub fn new(
        texts: ColorPickerTexts,
        value: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = model::ColorPicker::new(value);
        let hue = cx.new(|cx| {
            let mut slider = Slider::new(hue_range(), state.hue(), texts.hue.clone(), cx);
            slider.set_track(Some(hue_track()), cx);
            slider
        });
        let alpha = cx.new(|cx| {
            let mut slider = Slider::new(
                alpha_range(),
                f64::from(state.alpha()),
                texts.alpha.clone(),
                cx,
            );
            slider.set_track(Some(alpha_track(state.opaque())), cx);
            slider
        });
        let hex = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            input.set_size(FieldSize::Sm, cx);
            input.set_label(texts.hex.clone(), cx);
            input.set_placeholder(HEX_PLACEHOLDER, cx);
            input.set_text(&state.hex_text(), cx);
            input
        });
        let subscriptions = vec![
            cx.subscribe(&hue, |this, _, event, cx| {
                let SliderEvent::Input(value) = *event;
                let changed = this.state.set_hue(value);
                this.edited(changed, cx);
            }),
            cx.subscribe(&alpha, |this, _, event, cx| {
                let SliderEvent::Input(value) = *event;
                let changed = this.state.set_alpha(value);
                this.edited(changed, cx);
            }),
            // Typing makes the text a new attempt.
            cx.subscribe(&hex, |this, _, event, cx| {
                if *event == TextInputEvent::Changed && this.hex_invalid {
                    this.hex_invalid = false;
                    this.hex
                        .update(cx, |input, cx| input.set_invalid(false, cx));
                    cx.notify();
                }
            }),
        ];
        Self {
            state,
            theme: None,
            hue,
            alpha,
            hex,
            field_focus: cx.focus_handle().tab_stop(true),
            swatch_handles: PRESETS.iter().map(|_| cx.focus_handle()).collect(),
            field_span: Rc::default(),
            dragging: false,
            hex_invalid: false,
            control_prefix: None,
            show_default: true,
            show_swatches: true,
            texts,
            _subscriptions: subscriptions,
        }
    }

    /// The choice: a colour `0xRRGGBBAA`, or `None` for the theme's look.
    pub fn value(&self) -> Option<u32> {
        self.state.value()
    }

    /// The state, for a view that draws something of its own from the colour.
    pub fn state(&self) -> &model::ColorPicker {
        &self.state
    }

    /// Shows a value of the owner's. It emits nothing.
    pub fn set_value(&mut self, value: Option<u32>, cx: &mut Context<Self>) {
        self.state.set_value(value);
        self.hex_invalid = false;
        self.hex
            .update(cx, |input, cx| input.set_invalid(false, cx));
        self.show(cx);
    }

    pub fn set_texts(&mut self, texts: ColorPickerTexts, cx: &mut Context<Self>) {
        self.hue
            .update(cx, |slider, cx| slider.set_label(texts.hue.clone(), cx));
        self.alpha
            .update(cx, |slider, cx| slider.set_label(texts.alpha.clone(), cx));
        self.hex
            .update(cx, |input, cx| input.set_label(texts.hex.clone(), cx));
        self.texts = texts;
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: Option<Theme>, cx: &mut Context<Self>) {
        self.theme = theme;
        let hex_theme = theme.unwrap_or_else(|| theme::active(cx));
        for slider in [&self.hue, &self.alpha] {
            slider.update(cx, |slider, cx| slider.set_theme(theme, cx));
        }
        self.hex
            .update(cx, |input, cx| input.set_theme(hex_theme, cx));
        cx.notify();
    }

    pub fn hue_slider(&self) -> &Entity<Slider> {
        &self.hue
    }

    pub fn alpha_slider(&self) -> &Entity<Slider> {
        &self.alpha
    }

    /// Whether the picker draws its own "Default (theme)" button (the default). With
    /// `false` the owner draws one and calls [`Self::choose_default`]; the Tab order is
    /// the field, the sliders, the hex field and the swatches.
    pub fn set_show_default(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.show_default != show {
            self.show_default = show;
            cx.notify();
        }
    }

    /// Whether the picker draws its built-in 2×8 preset swatches (the default). Turning
    /// this off keeps Tab walking field → hue → alpha → hex without duplicating an outer
    /// [`QuickSwatches`] rail.
    pub fn set_show_swatches(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.show_swatches != show {
            self.show_swatches = show;
            cx.notify();
        }
    }

    /// Whether `Self::choose_default` is currently the choice, for the owner's button.
    pub fn is_default(&self) -> bool {
        self.state.is_default()
    }

    /// Names the hex field `control:<prefix>-hex` for the E2E control surface.
    pub fn set_control_prefix(&mut self, prefix: &'static str) {
        self.control_prefix = Some(prefix);
    }

    pub fn hex_input(&self) -> &Entity<TextInput> {
        &self.hex
    }

    /// The focus handle of swatch `index` of [`PRESETS`].
    pub fn swatch_focus_handle(&self, index: usize) -> Option<&FocusHandle> {
        self.swatch_handles.get(index)
    }

    /// Whether the hex text that was applied is no colour.
    pub fn hex_invalid(&self) -> bool {
        self.hex_invalid
    }

    /// Puts the state on the controls: the sliders, the hex text and the opacity track.
    fn show(&mut self, cx: &mut Context<Self>) {
        let (hue, alpha, opaque) = (
            self.state.hue(),
            f64::from(self.state.alpha()),
            self.state.opaque(),
        );
        let text = self.state.hex_text();
        self.hue.update(cx, |slider, cx| slider.set_value(hue, cx));
        self.alpha.update(cx, |slider, cx| {
            slider.set_value(alpha, cx);
            slider.set_track(Some(alpha_track(opaque)), cx);
        });
        self.hex.update(cx, |input, cx| {
            if input.text() != text {
                input.set_text(&text, cx);
            }
        });
        cx.notify();
    }

    /// An edit of the user's: shows the state and tells the owner when the choice
    /// changed.
    fn edited(&mut self, changed: bool, cx: &mut Context<Self>) {
        self.hex_invalid = false;
        self.hex
            .update(cx, |input, cx| input.set_invalid(false, cx));
        self.show(cx);
        if changed {
            cx.emit(ColorPickerEvent::Change(self.state.value()));
        }
    }

    fn field_key(&mut self, key: FieldKey, cx: &mut Context<Self>) {
        let changed = self.state.field_key(key);
        self.edited(changed, cx);
    }

    /// The end of a drag of the field: the owner may write the colour.
    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.dragging = false;
            cx.emit(ColorPickerCommit);
            cx.notify();
        }
    }

    /// Whether the user is actively dragging the 2D saturation/value field or the hue/alpha
    /// slider. Consumers skip colour-transition animations (`0ms`) while this returns `true`.
    pub fn is_dragging(&self, cx: &App) -> bool {
        self.dragging || self.hue.read(cx).is_dragging() || self.alpha.read(cx).is_dragging()
    }

    /// Drops a drag in progress, of the field or of a slider, without a change and
    /// without a commit. The owner calls it when it hides the picker or reuses it for
    /// something else: the release of a drag that began before may come while the picker
    /// is not drawn, and only a drawn picker listens for it.
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.dragging = false;
            cx.notify();
        }
        self.hue.update(cx, |slider, cx| slider.cancel_drag(cx));
        self.alpha.update(cx, |slider, cx| slider.cancel_drag(cx));
    }

    /// Resets the picker cleanly for a different subject (dropping any in-progress drag
    /// and clearing prior hue/alpha so a default-coloured subject never inherits them).
    pub fn reset(&mut self, value: Option<u32>, cx: &mut Context<Self>) {
        self.cancel_drag(cx);
        self.state = model::ColorPicker::new(value);
        self.hex_invalid = false;
        self.hex
            .update(cx, |input, cx| input.set_invalid(false, cx));
        self.show(cx);
    }

    /// The saturation and brightness under the pointer.
    fn field_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(span) = self.field_span.get() else {
            return;
        };
        let (width, height) = (f32::from(span.size.width), f32::from(span.size.height));
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let saturation = f32::from(position.x - span.origin.x) / width;
        let brightness = 1.0 - f32::from(position.y - span.origin.y) / height;
        let changed = self
            .state
            .set_saturation_brightness(f64::from(saturation), f64::from(brightness));
        self.edited(changed, cx);
    }

    fn on_field_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.field_focus, cx);
        self.dragging = true;
        self.field_at(event.position, cx);
        cx.notify();
    }

    fn choose_preset(&mut self, index: usize, cx: &mut Context<Self>) {
        let changed = self.state.choose_preset(index);
        self.edited(changed, cx);
        cx.emit(ColorPickerCommit);
    }

    /// What the "Default (theme)" button does: the choice becomes the theme's look.
    /// It emits `Change(None)` when that changed anything, then [`ColorPickerCommit`].
    pub fn choose_default(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.state.choose_default();
        self.edited(changed, cx);
        cx.emit(ColorPickerCommit);
    }

    /// Enter in the hex field.
    fn apply_hex(&mut self, cx: &mut Context<Self>) {
        let text = self.hex.read(cx).text().to_owned();
        match self.state.apply_hex(&text) {
            Ok(changed) => {
                self.edited(changed, cx);
                // The text as the colour writes it, also when nothing changed.
                let text = self.state.hex_text();
                self.hex.update(cx, |input, cx| {
                    if input.text() != text {
                        input.set_text(&text, cx);
                    }
                });
                cx.emit(ColorPickerCommit);
            }
            Err(_) => {
                self.hex_invalid = true;
                self.hex.update(cx, |input, cx| input.set_invalid(true, cx));
                cx.notify();
            }
        }
    }

    /// Escape in the hex field: puts back the text of the colour. Whether there was
    /// anything to put back.
    fn revert_hex(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.state.hex_text();
        let edited = self.hex.read(cx).text() != text;
        if !edited && !self.hex_invalid {
            return false;
        }
        self.hex_invalid = false;
        self.hex.update(cx, |input, cx| {
            input.set_invalid(false, cx);
            input.set_text(&text, cx);
        });
        cx.notify();
        true
    }

    /// An arrow on the swatches: the focus moves around the group, wrapping.
    fn move_swatch(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.swatch_handles.len();
        let from = self
            .swatch_handles
            .iter()
            .position(|handle| handle.is_focused(window))
            .or_else(|| self.state.preset())
            .unwrap_or(0);
        let target = if forward {
            (from + 1) % count
        } else {
            (from + count - 1) % count
        };
        window.focus(&self.swatch_handles[target], cx);
        cx.notify();
    }

    fn field(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = theme.tokens();
        let radius = RADII.sm;
        let (saturation, brightness) = (
            self.state.saturation() as f32,
            self.state.brightness() as f32,
        );
        let white = Rgba::hex(0xffffff);
        let black = Rgba::hex(0x000000);
        let span = self.field_span.clone();
        let ring = FocusRing::base(tokens);
        let focus_visible = focus_visible::ring_shows(&self.field_focus, window, cx);
        let point = px(POINT_SIZE);
        let entity = cx.entity();
        let name = SharedString::from(format!(
            "{}: {}",
            self.texts.field,
            self.texts
                .field_value(self.state.saturation(), self.state.brightness())
        ));

        div()
            .id("color-field")
            .debug_selector(|| "color-field".into())
            .role(Role::Slider)
            .aria_label(name)
            .key_context(FIELD_CONTEXT)
            .track_focus(&self.field_focus)
            .relative()
            .w_full()
            .h(px(FIELD_HEIGHT))
            .rounded(px(radius))
            .border_1()
            .border_color(color(tokens.roles.border_default))
            .bg(color(self.state.hue_color()))
            .cursor_crosshair()
            .child(canvas(move |bounds, _, _| span.set(Some(bounds)), |_, _, _, _| {}).size_full())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(color(white), 0.),
                        gpui::linear_color_stop(color(Rgba { a: 0, ..white }), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(color(Rgba { a: 0, ..black }), 0.),
                        gpui::linear_color_stop(color(black), 1.),
                    )),
            )
            .child(
                div()
                    .debug_selector(|| "color-field-point".into())
                    .absolute()
                    .left(relative(saturation))
                    .top(relative(1.0 - brightness))
                    .ml(-point / 2.)
                    .mt(-point / 2.)
                    .size(point)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded_full()
                            .border_2()
                            .border_color(color(white)),
                    )
                    // The dark outline is a ring of its own: an outer box shadow would be
                    // drawn beneath the hollow point and darken the colour in its centre.
                    .child(
                        div()
                            .absolute()
                            .top(px(-1.))
                            .left(px(-1.))
                            .size(point + px(2.))
                            .rounded_full()
                            .border_1()
                            .border_color(color(Rgba { a: 0x66, ..black })),
                    ),
            )
            .when(focus_visible, |field| {
                field.child(focus_ring(ring, radius, RingBorder::NONE))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_field_down))
            .on_action(cx.listener(|this, _: &FieldLeft, _, cx| this.field_key(FieldKey::Left, cx)))
            .on_action(
                cx.listener(|this, _: &FieldRight, _, cx| this.field_key(FieldKey::Right, cx)),
            )
            .on_action(cx.listener(|this, _: &FieldUp, _, cx| this.field_key(FieldKey::Up, cx)))
            .on_action(cx.listener(|this, _: &FieldDown, _, cx| this.field_key(FieldKey::Down, cx)))
            .on_action(
                cx.listener(|this, _: &FieldPageUp, _, cx| this.field_key(FieldKey::PageUp, cx)),
            )
            .on_action(
                cx.listener(|this, _: &FieldPageDown, _, cx| {
                    this.field_key(FieldKey::PageDown, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &FieldHome, _, cx| this.field_key(FieldKey::Home, cx)))
            .on_action(cx.listener(|this, _: &FieldEnd, _, cx| this.field_key(FieldKey::End, cx)))
            // Register window-wide drag listeners on every frame so a fast click whose
            // MouseUp arrives before the next render still ends the drag and commits.
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moved = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble || !moved.read(cx).dragging {
                                return;
                            }
                            if event.dragging() {
                                moved.update(cx, |this, cx| this.field_at(event.position, cx));
                            } else {
                                // The release was missed (the control was not drawn
                                // when it came): the drag is over, and nothing changes.
                                moved.update(cx, |this, cx| this.end_drag(cx));
                            }
                        });
                        let released = entity.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture
                                && event.button == MouseButton::Left
                                && released.read(cx).dragging
                            {
                                released.update(cx, |this, cx| this.end_drag(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
    }

    fn preview(&self, theme: Theme) -> impl IntoElement {
        let roles = &theme.tokens().roles;
        let radius = RADII.sm;
        let (width, height) = PREVIEW_SIZE;
        let base = div()
            .id("color-preview")
            .debug_selector(|| "color-preview".into())
            .role(Role::Image)
            .aria_label(self.texts.preview.clone())
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(px(radius));
        match self.state.value() {
            Some(value) => base
                .child(checkerboard(radius))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(radius))
                        .bg(color(rgba_of(value))),
                )
                .child(
                    // The edge, so a colour like the surface still has a shape.
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(radius))
                        .border_1()
                        .border_color(color(roles.border_default)),
                ),
            // The theme's look has no colour of its own to show: an empty frame.
            None => base.border_1().border_color(color(roles.border_default)),
        }
    }

    fn swatches(&self, theme: Theme, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.state.preset();
        render_swatch_grid(
            theme,
            &self.texts,
            &self.swatch_handles,
            chosen,
            false,
            None,
            window,
            cx,
            |this, forward, window, cx| this.move_swatch(forward, window, cx),
            |this, index, window, cx| {
                window.focus(&this.swatch_handles[index], cx);
                this.choose_preset(index, cx);
            },
        )
    }
}

/// Shared 2×8 preset swatch rail renderer (`SWATCH_SIZE = 22px`, `SWATCH_GAP = 5px`,
/// `RADII.xs = 4px`), used by both [`ColorPicker`] and [`QuickSwatches`].
#[allow(clippy::too_many_arguments)]
fn render_swatch_grid<V: 'static>(
    theme: Theme,
    texts: &ColorPickerTexts,
    handles: &[FocusHandle],
    chosen: Option<usize>,
    fill_width: bool,
    control_prefix: Option<&'static str>,
    window: &Window,
    cx: &mut Context<V>,
    on_move: fn(&mut V, bool, &mut Window, &mut Context<V>),
    on_choose: fn(&mut V, usize, &mut Window, &mut Context<V>),
) -> gpui::Stateful<gpui::Div> {
    let tokens = theme.tokens();
    let roles = &tokens.roles;
    let stop = handles
        .iter()
        .position(|handle| handle.is_focused(window))
        .or(chosen)
        .unwrap_or(0);
    let keyboard = focus_visible::is_visible(window, cx);
    let ring = FocusRing::base(tokens);
    let radius = RADII.xs;

    let make_swatch = |index: usize, preset: u32| {
        let handle = handles[index].clone().tab_stop(index == stop);
        let selected = chosen == Some(index);
        let focused = keyboard && handle.is_focused(window);
        let selector: SharedString = format!("color-swatch-{index}").into();
        let base = div()
            .id(("color-swatch", index))
            .debug_selector(move || selector.to_string())
            .role(Role::RadioButton)
            .aria_label(texts.swatch[index].clone())
            .aria_toggled(if selected {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .aria_position_in_set(index + 1)
            .aria_size_of_set(PRESETS.len())
            .track_focus(&handle)
            .relative()
            .rounded(px(radius))
            .bg(color(rgba_of(preset)))
            .border_1()
            .border_color(color(roles.border_default))
            .cursor_pointer()
            .when(selected, |swatch| {
                // Active swatch: GPUI paints shadows in ascending order, so paint the
                // outer 2px accent ring first and the 1px inner surface hairline on top.
                swatch.shadow(vec![
                    gpui::BoxShadow {
                        color: color(roles.accent),
                        offset: gpui::point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(3.),
                        inset: false,
                    },
                    gpui::BoxShadow {
                        color: color(roles.bg_surface),
                        offset: gpui::point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(1.),
                        inset: false,
                    },
                ])
            })
            .when(focused, |swatch| {
                swatch.child(focus_ring(ring, radius, RingBorder::all(1.0)))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                on_choose(this, index, window, cx);
            }));
        let swatch = if fill_width {
            base.flex_1().min_w_0().h(px(SWATCH_SIZE))
        } else {
            base.flex_none().size(px(SWATCH_SIZE))
        };
        match control_prefix {
            Some(prefix) => hooks::target(Target::Control(&format!("{prefix}-{index}")), swatch)
                .into_any_element(),
            None => swatch.into_any_element(),
        }
    };

    let root = div()
        .id("color-swatches")
        .role(Role::RadioGroup)
        .aria_label(texts.swatches.clone())
        .key_context(SWATCH_CONTEXT)
        .on_action(cx.listener(move |this, _: &SwatchNext, window, cx| {
            on_move(this, true, window, cx);
        }))
        .on_action(cx.listener(move |this, _: &SwatchPrevious, window, cx| {
            on_move(this, false, window, cx);
        }));

    if fill_width {
        root.w_full()
            .flex()
            .flex_col()
            .gap(px(SWATCH_GAP))
            .children(
                PRESETS
                    .chunks(SWATCHES_PER_ROW)
                    .enumerate()
                    .map(|(row_index, chunk)| {
                        let base_index = row_index * SWATCHES_PER_ROW;
                        div().w_full().flex().gap(px(SWATCH_GAP)).children(
                            chunk
                                .iter()
                                .enumerate()
                                .map(|(offset, preset)| make_swatch(base_index + offset, *preset)),
                        )
                    }),
            )
    } else {
        // Rows of eight, as wide as eight swatches and their gaps.
        root.max_w(px(
            SWATCHES_PER_ROW as f32 * (SWATCH_SIZE + SWATCH_GAP) - SWATCH_GAP
        ))
        .flex()
        .flex_wrap()
        .gap(px(SWATCH_GAP))
        .children(
            PRESETS
                .iter()
                .enumerate()
                .map(|(index, preset)| make_swatch(index, *preset)),
        )
    }
}

/// Compact swatch-only preset rail (Tier 1 of Precision Studio colour picking,
/// `docs/design/components.md` §5): renders the 16 curated `PRESETS` in 2 rows of 8
/// (`22px` tall, `5px` gap, `RADII.xs`) without the 2D SV field, sliders, or hex input.
///
/// Emits [`ColorPickerEvent::Change`] and [`ColorPickerCommit`] just like [`ColorPicker`],
/// ready for the Basic mode of the simplified Tag Editor (Stage 6).
pub struct QuickSwatches {
    state: model::ColorPicker,
    texts: ColorPickerTexts,
    theme: Option<Theme>,
    fill_width: bool,
    control_prefix: Option<&'static str>,
    swatch_handles: Vec<FocusHandle>,
}

impl EventEmitter<ColorPickerEvent> for QuickSwatches {}
impl EventEmitter<ColorPickerCommit> for QuickSwatches {}

impl Focusable for QuickSwatches {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        let index = self.state.preset().unwrap_or(0);
        self.swatch_handles[index].clone()
    }
}

impl QuickSwatches {
    pub fn new(texts: ColorPickerTexts, value: Option<u32>, cx: &mut Context<Self>) -> Self {
        Self {
            state: model::ColorPicker::new(value),
            texts,
            theme: None,
            fill_width: false,
            control_prefix: None,
            swatch_handles: PRESETS.iter().map(|_| cx.focus_handle()).collect(),
        }
    }

    /// Names each swatch as an E2E `Target::Control("<prefix>-<index>")` for `locate`/`click`.
    pub fn set_control_prefix(&mut self, prefix: &'static str) {
        self.control_prefix = Some(prefix);
    }

    /// Stretches the two 8-swatch rows across the container width (`repeat(8, 1fr)`).
    pub fn set_fill_width(&mut self, fill: bool, cx: &mut Context<Self>) {
        if self.fill_width != fill {
            self.fill_width = fill;
            cx.notify();
        }
    }

    pub fn value(&self) -> Option<u32> {
        self.state.value()
    }

    pub fn is_default(&self) -> bool {
        self.state.is_default()
    }

    /// Shows an external colour value without emitting events.
    ///
    /// When `value` is `None`, resets the underlying model cleanly so stale alpha from an
    /// earlier custom RGBA colour cannot bleed into subsequent opaque preset clicks.
    pub fn set_value(&mut self, value: Option<u32>, cx: &mut Context<Self>) {
        if value.is_none() {
            self.state = model::ColorPicker::new(None);
        } else {
            self.state.set_value(value);
        }
        cx.notify();
    }

    /// Resets the swatch rail cleanly for a newly opened tag.
    pub fn reset(&mut self, value: Option<u32>, cx: &mut Context<Self>) {
        self.state = model::ColorPicker::new(value);
        cx.notify();
    }

    pub fn set_texts(&mut self, texts: ColorPickerTexts, cx: &mut Context<Self>) {
        self.texts = texts;
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: Option<Theme>, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn swatch_focus_handle(&self, index: usize) -> Option<&FocusHandle> {
        self.swatch_handles.get(index)
    }

    pub fn choose_default(&mut self, cx: &mut Context<Self>) {
        let changed = self.state.choose_default();
        cx.notify();
        if changed {
            cx.emit(ColorPickerEvent::Change(None));
        }
        cx.emit(ColorPickerCommit);
    }

    fn choose_preset(&mut self, index: usize, cx: &mut Context<Self>) {
        let changed = self.state.choose_preset(index);
        cx.notify();
        if changed {
            cx.emit(ColorPickerEvent::Change(self.state.value()));
        }
        cx.emit(ColorPickerCommit);
    }

    fn move_swatch(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.swatch_handles.len();
        let from = self
            .swatch_handles
            .iter()
            .position(|handle| handle.is_focused(window))
            .or_else(|| self.state.preset())
            .unwrap_or(0);
        let target = if forward {
            (from + 1) % count
        } else {
            (from + count - 1) % count
        };
        window.focus(&self.swatch_handles[target], cx);
        cx.notify();
    }
}

impl Render for QuickSwatches {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        render_swatch_grid(
            theme,
            &self.texts,
            &self.swatch_handles,
            self.state.preset(),
            self.fill_width,
            self.control_prefix,
            window,
            cx,
            |this, forward, window, cx| this.move_swatch(forward, window, cx),
            |this, index, window, cx| {
                window.focus(&this.swatch_handles[index], cx);
                this.choose_preset(index, cx);
            },
        )
    }
}

impl Render for ColorPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let roles = &theme.tokens().roles;
        let field = self.field(theme, window, cx);
        let preview = self.preview(theme);
        let swatches = self.show_swatches.then(|| self.swatches(theme, window, cx));
        let entity = cx.entity();

        let hex_row = div()
            .flex()
            .items_start()
            .gap(px(10.))
            .child(preview)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(hooks::target(
                        Target::Control(&format!("{}-hex", self.control_prefix.unwrap_or("color"))),
                        div()
                            .id("color-hex")
                            .debug_selector(|| "color-hex".into())
                            .on_action(cx.listener(|this, _: &field_actions::Confirm, _, cx| {
                                this.apply_hex(cx);
                            }))
                            .on_action(cx.listener(|this, _: &field_actions::Cancel, _, cx| {
                                if !this.revert_hex(cx) {
                                    cx.propagate();
                                }
                            }))
                            .child(self.hex.clone()),
                    ))
                    .when(self.hex_invalid, |column| {
                        column.child(
                            div()
                                .id("color-hex-invalid")
                                .role(Role::Alert)
                                .text_size(px(TYPOGRAPHY.label_xs.size))
                                .line_height(px(TYPOGRAPHY.label_xs.line_height_px()))
                                .text_color(color(roles.danger))
                                .child(self.texts.hex_invalid.clone()),
                        )
                    }),
            );

        let default_button = Button::new("color-default", self.texts.default_choice.clone())
            .variant(ButtonVariant::Secondary)
            .pressed(self.state.is_default())
            .debug_selector("color-default")
            .theme(theme)
            .on_click(move |_, window, cx| {
                entity.update(cx, |this, cx| this.choose_default(window, cx));
            });

        div()
            .id("color-picker")
            .role(Role::Group)
            .aria_label(self.texts.label.clone())
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(field)
            .child(
                div()
                    .debug_selector(|| "color-hue".into())
                    .child(self.hue.clone()),
            )
            .child(
                div()
                    .debug_selector(|| "color-alpha".into())
                    .child(self.alpha.clone()),
            )
            .child(hex_row)
            .children(swatches)
            .when(self.show_default, |picker| {
                picker.child(div().flex().child(default_button))
            })
    }
}
