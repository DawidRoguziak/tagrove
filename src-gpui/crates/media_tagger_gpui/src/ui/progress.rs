//! `UiProgressBar`: a thin `4px` pill bar with semantic tone (`accent` / `success` /
//! `danger_solid`) and its label beside it. Pauses the indeterminate sweep when
//! `still` is set or `ui::motion::effective_reduce_motion(cx)` is `true`.

use std::time::{Duration, Instant};

use gpui::{
    div, linear, prelude::*, px, relative, Animation, AnimationExt as _, App, ElementId, Role,
    SharedString, Window,
};
use media_tagger_client::{
    controls::{progress_visuals_for, ProgressTone, ProgressValue},
    theme::{Theme, MOTION},
};

use super::{
    motion,
    theme::{self, color},
};

#[derive(Clone, Copy)]
struct ProgressAnim {
    from: f32,
    to: f32,
    started_at: Instant,
    animating: bool,
}

impl ProgressAnim {
    fn sample(&self, now: Instant, instant: bool) -> (f32, bool) {
        if !self.animating || instant || MOTION.durations.snappy.is_zero() {
            return (self.to, false);
        }
        let elapsed = now.saturating_duration_since(self.started_at);
        let raw = (elapsed.as_secs_f32() / MOTION.durations.snappy.as_secs_f32()).clamp(0.0, 1.0);
        let eased = MOTION.easings.out.sample(raw);
        let value = self.from + (self.to - self.from) * eased;
        (value, raw < 1.0)
    }
}

#[derive(IntoElement)]
pub struct ProgressBar {
    id: ElementId,
    value: ProgressValue,
    tone: ProgressTone,
    label: Option<SharedString>,
    theme: Option<Theme>,
    still: bool,
}

impl ProgressBar {
    pub fn new(id: impl Into<ElementId>, value: ProgressValue) -> Self {
        Self {
            id: id.into(),
            value,
            tone: ProgressTone::default(),
            label: None,
            theme: None,
            still: false,
        }
    }

    /// Semantic fill tone (`Accent`, `Success`, or `Danger`).
    pub fn tone(mut self, tone: ProgressTone) -> Self {
        self.tone = tone;
        self
    }

    /// Draws the stripe of an indeterminate bar at rest, half way along, instead of
    /// sweeping: the `kit` board, whose window must settle for the window driver.
    pub fn still(mut self, still: bool) -> Self {
        self.still = still;
        self
    }

    /// Shown beside the bar and announced as its name.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = progress_visuals_for(theme.tokens(), self.tone);
        let fill = color(visuals.fill);
        let instant = self.still || motion::effective_reduce_motion(cx);
        let track = div()
            .id(self.id.clone())
            .role(Role::ProgressIndicator)
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(visuals.height))
            .rounded(px(visuals.radius))
            .overflow_hidden()
            .bg(color(visuals.track))
            .when_some(self.label.clone(), |track, label| track.aria_label(label));
        let track = match (self.value, self.value.fraction()) {
            (ProgressValue::Determinate { value, max }, Some(fraction)) => {
                let target = (fraction as f32).clamp(0.0, 1.0);
                let now = cx.background_executor().now();
                let anim_state =
                    window.use_keyed_state((self.id.clone(), "progress-anim"), cx, |_, _| {
                        ProgressAnim {
                            from: target,
                            to: target,
                            started_at: now,
                            animating: false,
                        }
                    });
                let (shown_fraction, still_animating) = anim_state.update(cx, |anim, _| {
                    if (anim.to - target).abs() > 1e-4 {
                        let (cur, _) = anim.sample(now, instant);
                        anim.from = cur;
                        anim.to = target;
                        anim.started_at = now;
                        anim.animating = !instant;
                    }
                    let sampled = anim.sample(now, instant);
                    if !sampled.1 {
                        anim.animating = false;
                    }
                    sampled
                });
                if still_animating {
                    window.request_animation_frame();
                }
                track
                    .aria_numeric_value(value)
                    .aria_min_numeric_value(0.0)
                    .aria_max_numeric_value(max)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(relative(shown_fraction))
                            .rounded(px(visuals.radius))
                            .bg(fill),
                    )
            }
            _ => {
                let width = visuals.stripe_width;
                let at = move |progress: f32| relative(-width + progress * (1.0 + width));
                let stripe = div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(relative(width))
                    .rounded(px(visuals.radius))
                    .bg(fill);
                if instant {
                    track.child(stripe.left(at(0.5)))
                } else {
                    track.child(
                        stripe.with_animation(
                            (self.id, "stripe"),
                            Animation::new(Duration::from_millis(visuals.stripe_period_ms))
                                .repeat()
                                .with_easing(linear),
                            move |stripe, progress| stripe.left(at(progress)),
                        ),
                    )
                }
            }
        };
        div()
            .flex()
            .items_center()
            .w_full()
            .max_w(px(visuals.max_width))
            .gap(px(visuals.gap))
            .child(track)
            .when_some(self.label, |row, label| {
                row.child(
                    div()
                        .flex_none()
                        .text_size(px(visuals.label_size))
                        .line_height(px(visuals.label_line_height))
                        .text_color(color(visuals.label))
                        .child(label),
                )
            })
    }
}
