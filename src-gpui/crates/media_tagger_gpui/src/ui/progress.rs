//! `UiProgressBar`: a thin `4px` pill bar with semantic tone (`accent` / `success` /
//! `danger_solid`) and its label beside it. Pauses the indeterminate sweep when
//! `still` is set or `ui::motion::effective_reduce_motion(cx)` is `true`.

use std::time::Duration;

use gpui::{
    div, linear, prelude::*, px, relative, Animation, AnimationExt as _, App, ElementId, Role,
    SharedString, Window,
};
use media_tagger_client::{
    controls::{progress_visuals_for, ProgressTone, ProgressValue},
    theme::Theme,
};

use super::{
    motion,
    theme::{self, color},
};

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
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = progress_visuals_for(theme.tokens(), self.tone);
        let fill = color(visuals.fill);
        let pause_indeterminate = self.still || motion::effective_reduce_motion(cx);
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
            (ProgressValue::Determinate { value, max }, Some(fraction)) => track
                .aria_numeric_value(value)
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value(max)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(relative(fraction as f32))
                        .rounded(px(visuals.radius))
                        .bg(fill),
                ),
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
                if pause_indeterminate {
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
