//! `UiSlider`: a range input. Keys, a press on the track and a drag ask the owner for a
//! value with [`SliderEvent::Input`]; the slider keeps drawing the owner's value until
//! the owner calls [`Slider::set_value`], as `UiSlider` puts the committed value back
//! after every input.

use std::{cell::Cell, rc::Rc};

use gpui::{
    actions, canvas, div, prelude::*, px, relative, AnyElement, App, Bounds, Context,
    DispatchPhase, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, SharedString, Window,
};
use media_tagger_client::{
    controls::{slider_visuals, SliderKey, SliderRange},
    theme::Theme,
};

use super::focus_visible;
use super::theme::{self, color, focus_ring, shadows_beneath, RingBorder};

/// The key context of a focused slider.
pub const KEY_CONTEXT: &str = "UiSlider";

actions!(
    ui_slider,
    [
        /// Arrow right and arrow up.
        Increase,
        /// Arrow left and arrow down.
        Decrease,
        PageUp,
        PageDown,
        Home,
        End,
    ]
);

/// The keys of a focused range input, in [`KEY_CONTEXT`].
pub fn key_bindings() -> Vec<KeyBinding> {
    let context = Some(KEY_CONTEXT);
    vec![
        KeyBinding::new("right", Increase, context),
        KeyBinding::new("up", Increase, context),
        KeyBinding::new("left", Decrease, context),
        KeyBinding::new("down", Decrease, context),
        KeyBinding::new("pageup", PageUp, context),
        KeyBinding::new("pagedown", PageDown, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
    ]
}

pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SliderEvent {
    /// The value a key, a press or a drag asks for (`onInput`).
    Input(f64),
}

/// A track of the owner's drawing in place of the plain one (a hue ramp, a transparency
/// ramp): its `height` in pixels, and what fills it. The element `paint` returns is
/// laid over the whole track, which it must round itself (a pill: half the `height`),
/// and the primary fill is not drawn.
#[derive(Clone)]
pub struct SliderTrack {
    pub height: f32,
    pub paint: Rc<dyn Fn() -> AnyElement>,
}

pub struct Slider {
    range: SliderRange,
    value: f64,
    label: SharedString,
    disabled: bool,
    theme: Option<Theme>,
    track: Option<SliderTrack>,
    focus_handle: FocusHandle,
    /// Where the thumb's centre can go, as the last frame drew the track.
    thumb_span: Rc<Cell<Option<Bounds<Pixels>>>>,
    hovered: bool,
    dragging: bool,
}

impl EventEmitter<SliderEvent> for Slider {}

impl Focusable for Slider {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Slider {
    /// `label` is the accessible name (`aria-label`).
    pub fn new(
        range: SliderRange,
        value: f64,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            range,
            value: range.sanitize(value),
            label: label.into(),
            disabled: false,
            theme: None,
            track: None,
            focus_handle: cx.focus_handle().tab_stop(true),
            thumb_span: Rc::default(),
            hovered: false,
            dragging: false,
        }
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    /// The accessible name.
    pub fn label(&self) -> &SharedString {
        &self.label
    }

    pub fn range(&self) -> SliderRange {
        self.range
    }

    /// Whether the pointer is currently dragging the slider thumb (used by live Tier 3
    /// drag-value tooltips such as the gallery tile size slider).
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// The owner's value; the slider draws it.
    pub fn set_value(&mut self, value: f64, cx: &mut Context<Self>) {
        let value = self.range.sanitize(value);
        if value != self.value {
            self.value = value;
            cx.notify();
        }
    }

    pub fn set_range(&mut self, range: SliderRange, cx: &mut Context<Self>) {
        self.range = range;
        self.value = range.sanitize(self.value);
        cx.notify();
    }

    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let label = label.into();
        if label != self.label {
            self.label = label;
            cx.notify();
        }
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        if disabled {
            self.dragging = false;
            self.hovered = false;
        }
        cx.notify();
    }

    /// Drops a drag in progress. The owner calls it when it hides the slider or reuses
    /// it: the release of a drag that began before may come while the slider is not
    /// drawn, and only a drawn slider listens for it.
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.dragging = false;
            cx.notify();
        }
    }

    pub fn set_theme(&mut self, theme: Option<Theme>, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// The owner's track, or the plain one for `None`.
    pub fn set_track(&mut self, track: Option<SliderTrack>, cx: &mut Context<Self>) {
        self.track = track;
        cx.notify();
    }

    fn key(&mut self, key: SliderKey, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if let Some(value) = self.range.key(self.value, key) {
            cx.emit(SliderEvent::Input(value));
        }
    }

    /// The value under the pointer: the thumb's centre follows it.
    fn input_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(span) = self.thumb_span.get() else {
            return;
        };
        let width = f32::from(span.size.width);
        let fraction = if width > 0.0 {
            f32::from(position.x - span.origin.x) / width
        } else {
            0.0
        };
        let value = self.range.value_at(f64::from(fraction));
        if value != self.value {
            cx.emit(SliderEvent::Input(value));
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        window.focus(&self.focus_handle, cx);
        self.dragging = true;
        self.input_at(event.position, cx);
        cx.notify();
    }
}

impl Render for Slider {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = slider_visuals(theme.tokens());
        let fraction = self.range.fraction(self.value) as f32;
        let focus_visible =
            !self.disabled && focus_visible::ring_shows(&self.focus_handle, window, cx);
        let opacity = if self.disabled {
            visuals.disabled_opacity
        } else {
            1.0
        };
        let rest_thumb = px(visuals.thumb_size);
        let active_thumb = px(if !self.disabled && (self.hovered || self.dragging) {
            visuals.thumb_hover_size
        } else {
            visuals.thumb_size
        });
        let hit_height = px(visuals.thumb_hover_size);
        let track_px = self
            .track
            .as_ref()
            .map_or(visuals.track_height, |track| track.height);
        let track_height = px(track_px);

        // The thumb's centre runs from half a rest thumb in from each end.
        let span = self.thumb_span.clone();
        let thumb_lane = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(rest_thumb / 2.)
            .right(rest_thumb / 2.)
            .child(canvas(move |bounds, _, _| span.set(Some(bounds)), |_, _, _, _| {}).size_full())
            .child(
                div()
                    .debug_selector(|| "slider-thumb".into())
                    .absolute()
                    .left(relative(fraction))
                    .top((track_height - active_thumb) / 2.)
                    .ml(-active_thumb / 2.)
                    .size(active_thumb)
                    .rounded_full()
                    .border(px(visuals.thumb_border_width))
                    .border_color(color(visuals.thumb_border))
                    .bg(color(visuals.thumb))
                    .shadow(shadows_beneath(
                        visuals.thumb_shadows,
                        visuals.thumb,
                        opacity,
                    )),
            );

        let entity = cx.entity();
        let slider = div()
            .id("slider")
            .role(Role::Slider)
            .aria_label(self.label.clone())
            .aria_numeric_value(self.value)
            .aria_min_numeric_value(self.range.min)
            .aria_max_numeric_value(self.range.max)
            .aria_numeric_value_step(self.range.step)
            .key_context(KEY_CONTEXT)
            .relative()
            .w_full()
            .h(track_height)
            .rounded_full()
            .when(self.track.is_none(), |slider| {
                slider.bg(color(visuals.track))
            })
            .opacity(opacity)
            .map(|slider| match &self.track {
                Some(track) => slider.child(div().absolute().inset_0().child((track.paint)())),
                None => slider.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(relative(fraction))
                        .rounded_l_full()
                        .bg(color(visuals.fill)),
                ),
            })
            .child(thumb_lane)
            .when(focus_visible, |slider| {
                slider.child(focus_ring(
                    visuals.focus_ring,
                    track_px / 2.0,
                    RingBorder::NONE,
                ))
            })
            // The track is 4px high; the thumb and a little around the track take
            // presses and hover too.
            .child(
                div()
                    .id("slider-hit")
                    .absolute()
                    .left_0()
                    .right_0()
                    .top((track_height - hit_height) / 2.)
                    .h(hit_height)
                    .on_hover(cx.listener(|this, hovered, _, cx| {
                        if !this.disabled && this.hovered != *hovered {
                            this.hovered = *hovered;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down)),
            );
        if self.disabled {
            return slider.cursor_not_allowed();
        }
        slider
            .track_focus(&self.focus_handle)
            .cursor_pointer()
            .on_action(cx.listener(|this, _: &Increase, _, cx| this.key(SliderKey::Increase, cx)))
            .on_action(cx.listener(|this, _: &Decrease, _, cx| this.key(SliderKey::Decrease, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.key(SliderKey::PageUp, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.key(SliderKey::PageDown, cx)))
            .on_action(cx.listener(|this, _: &Home, _, cx| this.key(SliderKey::Home, cx)))
            .on_action(cx.listener(|this, _: &End, _, cx| this.key(SliderKey::End, cx)))
            // Register window-wide drag listeners on every enabled frame so a fast click
            // whose MouseUp arrives before the next render still releases the drag.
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
                                moved.update(cx, |this, cx| this.input_at(event.position, cx));
                            } else {
                                // The release was missed: the drag is over.
                                moved.update(cx, |this, cx| this.cancel_drag(cx));
                            }
                        });
                        let released = entity.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture
                                && event.button == MouseButton::Left
                                && released.read(cx).dragging
                            {
                                released.update(cx, |this, cx| this.cancel_drag(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}
