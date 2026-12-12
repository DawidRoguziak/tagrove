//! The switch of the settings page in Design System v3.1 — Precision Studio:
//! a 34 × 18 pill track with a 14 × 14 `#FFFFFF` thumb that glides smoothly from `1px` to `17px`
//! in `110ms ease-out` (snapping immediately with zero animation frames under reduced motion).
//!
//! It is controlled: it asks the owner with `on_change` and shows `checked` as given.

use std::rc::Rc;

use gpui::{
    div, prelude::*, px, Animation, AnimationExt as _, App, ElementId, Role, SharedString, Toggled,
    Window,
};
use media_tagger_client::{
    controls::{switch_visuals, SwitchState},
    theme::{Theme, MOTION},
};

use super::focus_visible;
use super::{
    button::keyed_focus_handle,
    motion,
    theme::{self, color, focus_ring, shadows_beneath, RingBorder},
};

type ChangeHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(Clone, Copy)]
struct SwitchAnim {
    checked: bool,
    from_x: f32,
    to_x: f32,
    generation: u64,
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
        let anim_state =
            window.use_keyed_state((self.id.clone(), "switch-anim"), cx, |_, _| SwitchAnim {
                checked: self.checked,
                from_x: target_x,
                to_x: target_x,
                generation: 0,
            });
        let anim = anim_state.update(cx, |anim, _| {
            if anim.checked != self.checked {
                anim.from_x = if anim.checked {
                    visuals.knob_offset_on
                } else {
                    visuals.knob_offset_off
                };
                anim.to_x = target_x;
                anim.checked = self.checked;
                anim.generation += 1;
            }
            *anim
        });

        let reduce_motion = motion::effective_reduce_motion(cx);
        let knob_base = div()
            .absolute()
            .top(px(visuals.knob_y))
            .size(px(visuals.knob_size))
            .rounded(px(visuals.knob_radius))
            .bg(color(visuals.knob))
            .shadow(shadows_beneath(
                visuals.knob_shadows,
                visuals.knob,
                visuals.opacity,
            ));
        let knob = if reduce_motion
            || anim.generation == 0
            || (anim.from_x - anim.to_x).abs() < f32::EPSILON
        {
            knob_base.left(px(target_x)).into_any_element()
        } else {
            let (from_x, to_x) = (anim.from_x, anim.to_x);
            knob_base
                .left(px(to_x))
                .with_animation(
                    (
                        self.id.clone(),
                        SharedString::from(format!("switch-knob-{}", anim.generation)),
                    ),
                    Animation::new(MOTION.durations.snappy)
                        .with_easing(|t| MOTION.easings.out.sample(t)),
                    move |knob, progress| {
                        let x = from_x + (to_x - from_x) * progress;
                        knob.left(px(x))
                    },
                )
                .into_any_element()
        };

        let track_radius = visuals.radius.min(visuals.height / 2.0);
        let track = div()
            .relative()
            .flex_none()
            .w(px(visuals.width))
            .h(px(visuals.height))
            .rounded(px(visuals.radius))
            .border_1()
            .border_color(color(visuals.border))
            .bg(color(visuals.track))
            .opacity(visuals.opacity)
            .when(!self.disabled, |track| {
                track.hover(move |style| {
                    style
                        .bg(color(hover.track))
                        .border_color(color(hover.border))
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
