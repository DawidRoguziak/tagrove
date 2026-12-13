//! The switch of the settings page in Design System v3.1 — Precision Studio:
//! a 34 × 18 pill track with a 14 × 14 `#FFFFFF` thumb that glides smoothly from `1px` to `17px`
//! in `110ms ease-out` (snapping immediately with zero animation frames under reduced motion).
//!
//! It is controlled: it asks the owner with `on_change` and shows `checked` as given.

use std::{rc::Rc, time::Instant};

use gpui::{div, prelude::*, px, App, ElementId, Role, SharedString, Toggled, Window};
use media_tagger_client::{
    controls::{switch_visuals, SwitchState, TooltipContent, TooltipPlacement},
    theme::{Rgba, Theme, MOTION},
};

use super::focus_visible;
use super::{
    button::keyed_focus_handle,
    motion,
    theme::{self, color, focus_ring, shadows_beneath, RingBorder},
    tooltip::{TooltipExt, TooltipOptions},
};

type ChangeHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(Clone, Copy)]
struct SwitchAnim {
    checked: bool,
    from_x: f32,
    to_x: f32,
    from_track: Rgba,
    to_track: Rgba,
    from_border: Rgba,
    to_border: Rgba,
    from_hover_track: Rgba,
    to_hover_track: Rgba,
    from_hover_border: Rgba,
    to_hover_border: Rgba,
    started_at: Instant,
    animating: bool,
}

#[derive(Clone, Copy)]
struct SwitchSample {
    knob_x: f32,
    track: Rgba,
    border: Rgba,
    hover_track: Rgba,
    hover_border: Rgba,
    still_animating: bool,
}

fn mix_rgba(from: Rgba, to: Rgba, eased: f32) -> Rgba {
    let pct = (eased * 100.0).round().clamp(0.0, 100.0) as u8;
    let rgb = to.mix_srgb(pct, from);
    let a = ((u32::from(to.a) * u32::from(pct) + u32::from(from.a) * (100 - u32::from(pct)) + 50)
        / 100) as u8;
    Rgba { a, ..rgb }
}

impl SwitchAnim {
    fn sample(&self, now: Instant, reduce_motion: bool) -> SwitchSample {
        if !self.animating || reduce_motion || MOTION.durations.snappy.is_zero() {
            return SwitchSample {
                knob_x: self.to_x,
                track: self.to_track,
                border: self.to_border,
                hover_track: self.to_hover_track,
                hover_border: self.to_hover_border,
                still_animating: false,
            };
        }
        let elapsed = now.saturating_duration_since(self.started_at);
        let raw = (elapsed.as_secs_f32() / MOTION.durations.snappy.as_secs_f32()).clamp(0.0, 1.0);
        let eased = MOTION.easings.out.sample(raw);
        SwitchSample {
            knob_x: self.from_x + (self.to_x - self.from_x) * eased,
            track: mix_rgba(self.from_track, self.to_track, eased),
            border: mix_rgba(self.from_border, self.to_border, eased),
            hover_track: mix_rgba(self.from_hover_track, self.to_hover_track, eased),
            hover_border: mix_rgba(self.from_hover_border, self.to_hover_border, eased),
            still_animating: raw < 1.0,
        }
    }
}

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    label: SharedString,
    text: Option<SharedString>,
    theme: Option<Theme>,
    debug_selector: Option<SharedString>,
    tooltip: Option<TooltipContent>,
    tooltip_placement: TooltipPlacement,
    on_change: Option<ChangeHandler>,
}

impl Switch {
    /// `label` is the accessible name (`aria-label`).
    pub fn new(id: impl Into<ElementId>, checked: bool, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            checked,
            disabled: false,
            label: label.into(),
            text: None,
            theme: None,
            debug_selector: None,
            tooltip: None,
            tooltip_placement: TooltipPlacement::Top,
            on_change: None,
        }
    }

    /// Text beside the switch, inside the clickable label (`text-sm`).
    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }

    /// A debug selector for tests (`VisualTestContext::debug_bounds`); a no-op outside
    /// test builds.
    pub fn debug_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.debug_selector = Some(selector.into());
        self
    }

    /// Attaches a Precision Studio tooltip bound to the switch's keyboard focus handle.
    pub fn tooltip_content(mut self, content: TooltipContent) -> Self {
        self.tooltip = Some(content);
        self
    }

    pub fn tooltip_placement(mut self, placement: TooltipPlacement) -> Self {
        self.tooltip_placement = placement;
        self
    }

    /// Asked with the value a click or Space wants.
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = switch_visuals(
            theme.tokens(),
            SwitchState {
                checked: self.checked,
                hovered: false,
                disabled: self.disabled,
            },
        );
        let hover = switch_visuals(
            theme.tokens(),
            SwitchState {
                checked: self.checked,
                hovered: true,
                disabled: self.disabled,
            },
        );
        let focus_handle = keyed_focus_handle(&self.id, window, cx);
        let focus_visible = !self.disabled && focus_visible::ring_shows(&focus_handle, window, cx);

        let target_x = visuals.knob_x;
        let reduce_motion = motion::effective_reduce_motion(cx);
        let now = cx.background_executor().now();
        let anim_state =
            window.use_keyed_state((self.id.clone(), "switch-anim"), cx, |_, _| SwitchAnim {
                checked: self.checked,
                from_x: target_x,
                to_x: target_x,
                from_track: visuals.track,
                to_track: visuals.track,
                from_border: visuals.border,
                to_border: visuals.border,
                from_hover_track: hover.track,
                to_hover_track: hover.track,
                from_hover_border: hover.border,
                to_hover_border: hover.border,
                started_at: now,
                animating: false,
            });
        let sampled = anim_state.update(cx, |anim, _| {
            if anim.checked != self.checked {
                // Start an interrupted toggle from the current interpolated position and
                // colour (for both rest and hover palettes) instead of snapping.
                let cur = anim.sample(now, reduce_motion);
                anim.from_x = cur.knob_x;
                anim.to_x = target_x;
                anim.from_track = cur.track;
                anim.to_track = visuals.track;
                anim.from_border = cur.border;
                anim.to_border = visuals.border;
                anim.from_hover_track = cur.hover_track;
                anim.to_hover_track = hover.track;
                anim.from_hover_border = cur.hover_border;
                anim.to_hover_border = hover.border;
                anim.started_at = now;
                anim.checked = self.checked;
                anim.animating = !reduce_motion;
            } else if !anim.animating {
                anim.from_x = target_x;
                anim.to_x = target_x;
                anim.from_track = visuals.track;
                anim.to_track = visuals.track;
                anim.from_border = visuals.border;
                anim.to_border = visuals.border;
                anim.from_hover_track = hover.track;
                anim.to_hover_track = hover.track;
                anim.from_hover_border = hover.border;
                anim.to_hover_border = hover.border;
            }
            let sampled = anim.sample(now, reduce_motion);
            if !sampled.still_animating {
                anim.animating = false;
            }
            sampled
        });
        let knob_x = sampled.knob_x;
        let track_color = sampled.track;
        let border_color = sampled.border;
        let hover_track_color = sampled.hover_track;
        let hover_border_color = sampled.hover_border;
        if sampled.still_animating {
            window.request_animation_frame();
        }

        let knob = div()
            .absolute()
            .top(px(visuals.knob_y))
            .left(px(knob_x))
            .size(px(visuals.knob_size))
            .rounded(px(visuals.knob_radius))
            .bg(color(visuals.knob))
            .shadow(shadows_beneath(
                visuals.knob_shadows,
                visuals.knob,
                visuals.opacity,
            ));

        let track_radius = visuals.radius.min(visuals.height / 2.0);
        let track = div()
            .relative()
            .flex_none()
            .w(px(visuals.width))
            .h(px(visuals.height))
            .rounded(px(visuals.radius))
            .border_1()
            .border_color(color(border_color))
            .bg(color(track_color))
            .opacity(visuals.opacity)
            .when(!self.disabled, |track| {
                track.hover(move |style| {
                    style
                        .bg(color(hover_track_color))
                        .border_color(color(hover_border_color))
                })
            })
            .child(knob)
            .when(focus_visible, |track| {
                track.child(focus_ring(
                    visuals.focus_ring,
                    track_radius,
                    RingBorder::all(visuals.border_width),
                ))
            });
        let checked = self.checked;
        let tooltip_placement = self.tooltip_placement;
        let tooltip_focus = (!self.disabled).then_some(focus_handle.clone());
        let row = div()
            .id(self.id)
            .role(Role::Switch)
            .aria_label(self.label)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .items_center()
            .gap_2()
            .child(track)
            .when_some(self.text, |row, text| row.child(text))
            .when_some(self.debug_selector, |row, selector| {
                row.debug_selector(move || selector.to_string())
            })
            .when_some(self.tooltip, |row, content| {
                let mut options = TooltipOptions::new(tooltip_placement);
                if let Some(handle) = tooltip_focus {
                    options = options.focus_handle(handle);
                }
                row.tooltip_with_options(content, options, cx)
            });
        if self.disabled {
            return row.cursor_not_allowed();
        }
        let on_change = self.on_change;
        row.track_focus(&focus_handle)
            .cursor_pointer()
            .when_some(on_change, |row, on_change| {
                row.on_click(move |_, window, cx| on_change(!checked, window, cx))
            })
    }
}
