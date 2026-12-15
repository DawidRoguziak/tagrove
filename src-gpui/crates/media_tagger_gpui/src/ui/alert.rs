//! `UiAlert`: a message with an optional title, announced as an alert.

use std::time::{Duration, Instant};

use gpui::{
    div, point, prelude::*, px, AnyElement, App, BoxShadow, ElementId, Role, SharedString, Task,
    Window,
};
use media_tagger_client::{
    controls::{alert_visuals, AlertTone},
    overlay::{ModalMotion, ModalPresence},
    probe::Busy,
    theme::{Theme, MOTION},
};

use crate::control::hooks;

use super::{
    motion::effective_reduce_motion,
    theme::{self, color, weight},
};

#[derive(Clone)]
struct AlertSnapshot {
    tone: AlertTone,
    title: Option<SharedString>,
    message: SharedString,
    theme: Option<Theme>,
}

struct AlertSlotState {
    presence: ModalPresence,
    origin: Instant,
    snapshot: Option<AlertSnapshot>,
    timer: Option<Task<()>>,
}

#[derive(IntoElement)]
pub struct Alert {
    id: ElementId,
    tone: AlertTone,
    title: Option<SharedString>,
    message: SharedString,
    theme: Option<Theme>,
    debug_selector: Option<&'static str>,
    animate_enter: bool,
    /// What follows the message inside the alert (a Retry button).
    children: Vec<AnyElement>,
}

impl ParentElement for Alert {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Alert {
    pub fn new(id: impl Into<ElementId>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            tone: AlertTone::default(),
            title: None,
            message: message.into(),
            theme: None,
            debug_selector: None,
            animate_enter: true,
            children: Vec::new(),
        }
    }

    /// Renders an optional inline [`Alert`] with Precision Studio toast/alert enter
    /// (`140ms ease-out`, `+8px -> 0`) and exit (`100ms ease-in` opacity fade, `0ms` under
    /// reduced motion). Returns `None` once closed so parent flex containers reserve zero
    /// gap when idle; drops `debug_selector` and interactive children immediately while
    /// fading out.
    pub fn animated_slot(
        slot_id: impl Into<ElementId>,
        alert: Option<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let slot_id = slot_id.into();
        let reduced = effective_reduce_motion(cx);
        let now_instant = cx.background_executor().now();
        let state =
            window.use_keyed_state((slot_id.clone(), "alert-slot"), cx, |_, _| AlertSlotState {
                presence: ModalPresence::new(false, reduced, ModalMotion::TOAST, Duration::ZERO),
                origin: now_instant,
                snapshot: None,
                timer: None,
            });
        let open = alert.is_some();
        let (present, opacity, offset_y, settled, closing_snapshot) =
            state.update(cx, |slot, cx| {
                if let Some(ref current) = alert {
                    slot.snapshot = Some(AlertSnapshot {
                        tone: current.tone,
                        title: current.title.clone(),
                        message: current.message.clone(),
                        theme: current.theme,
                    });
                }
                let elapsed = now_instant.saturating_duration_since(slot.origin);
                slot.presence.set_reduced_motion(reduced);
                if slot.presence.is_open() != open {
                    let timer = slot.presence.set_open(open, elapsed);
                    slot.timer = timer.map(|(generation, duration)| {
                        // The slot keeps its height until the exit ends.
                        hooks::busy_for(Busy::UiTransition, duration);
                        cx.spawn_in(window, async move |this, cx| {
                            cx.background_executor().timer(duration).await;
                            this.update_in(cx, |slot, window, cx| {
                                if slot.presence.finish(generation) {
                                    if !slot.presence.is_present() {
                                        slot.snapshot = None;
                                    }
                                    cx.notify();
                                    window.refresh();
                                }
                            })
                            .ok();
                        })
                    });
                }
                let present = slot.presence.is_present();
                if !present {
                    slot.snapshot = None;
                }
                (
                    present,
                    slot.presence.opacity(elapsed),
                    slot.presence.translate_y(elapsed),
                    slot.presence.is_settled(elapsed),
                    (!open).then(|| slot.snapshot.clone()).flatten(),
                )
            });
        if !present {
            return None;
        }
        if !settled {
            window.request_animation_frame();
        }
        let body: AnyElement = match alert {
            Some(alert) => alert.animate_enter(false).into_any_element(),
            None => {
                let snap = closing_snapshot?;
                let mut fading = Alert::new((slot_id, "closing"), snap.message)
                    .tone(snap.tone)
                    .animate_enter(false);
                if let Some(title) = snap.title {
                    fading = fading.title(title);
                }
                if let Some(theme) = snap.theme {
                    fading = fading.theme(theme);
                }
                fading.into_any_element()
            }
        };
        Some(
            div()
                .relative()
                .when(offset_y != 0.0, |el| el.top(px(offset_y)))
                .opacity(opacity)
                .child(body)
                .into_any_element(),
        )
    }

    /// Disables the default `140ms` enter animation (when a parent `ModalPresence`
    /// already drives enter/exit opacity and slide).
    pub fn animate_enter(mut self, animate: bool) -> Self {
        self.animate_enter = animate;
        self
    }

    pub fn tone(mut self, tone: AlertTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }

    /// A debug selector for tests (`data-testid`); a no-op outside test builds.
    pub fn debug_selector(mut self, selector: &'static str) -> Self {
        self.debug_selector = Some(selector);
        self
    }
}

impl RenderOnce for Alert {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = alert_visuals(theme.tokens(), self.tone);
        let has_title = self.title.is_some();
        let has_message = !self.message.is_empty();
        let has_children = !self.children.is_empty();
        let alert = div()
            .id(self.id.clone())
            .role(Role::Alert)
            .when_some(self.debug_selector, |alert, selector| {
                alert.debug_selector(move || selector.to_owned())
            })
            .relative()
            .flex()
            .flex_col()
            .rounded(px(visuals.radius))
            .border_1()
            .border_color(color(visuals.border))
            .bg(color(visuals.background))
            .shadow(vec![BoxShadow {
                color: color(visuals.accent_bar),
                // Add 1px so a full `accent_bar_width` (3px) bar remains visible inside the 1px border.
                offset: point(px(visuals.accent_bar_width + 1.0), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            }])
            .px(px(visuals.padding_x))
            .py(px(visuals.padding_y))
            .text_size(px(visuals.font_size))
            .line_height(px(visuals.line_height))
            .when_some(self.title, |alert, title| {
                alert.child(
                    div()
                        .text_color(color(visuals.title))
                        .font_weight(weight(visuals.title_weight))
                        .child(title),
                )
            })
            .when(has_message || has_children, |alert| {
                alert.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(8.0))
                        .text_color(color(visuals.body))
                        .when(has_title, |body| body.mt(px(visuals.title_gap)))
                        .when(has_message, |body| body.child(self.message))
                        .children(self.children),
                )
            });
        if self.animate_enter
            && !effective_reduce_motion(cx)
            && !MOTION.durations.toast_enter.is_zero()
        {
            let now = cx.background_executor().now();
            let started = *window
                .use_keyed_state((self.id, "alert-enter"), cx, |_, _| now)
                .read(cx);
            let raw = (now.saturating_duration_since(started).as_secs_f32()
                / MOTION.durations.toast_enter.as_secs_f32())
            .clamp(0.0, 1.0);
            if raw < 1.0 {
                window.request_animation_frame();
                let progress = MOTION.easings.out.sample(raw);
                let slide = MOTION.distances.toast_slide_y * (1.0 - progress);
                return alert.opacity(progress).top(px(slide)).into_any_element();
            }
        }
        alert.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui::{div, prelude::*, Context, TestAppContext, VisualTestContext, Window};
    use media_tagger_client::{prefs::MotionPreference, probe::Busy, theme::ThemeName};

    use super::Alert;
    use crate::{
        control::hooks,
        ui::{self, layers, motion, theme::app_root},
    };

    struct Board {
        show: bool,
    }

    impl Render for Board {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let alert = self.show.then(|| Alert::new("alert", "Could not save"));
            app_root(layers::root(cx), ThemeName::Dark)
                .child(div().children(Alert::animated_slot("slot", alert, window, cx)))
        }
    }

    /// The slot keeps its height until the exit ends, so both of its transitions keep the
    /// E2E idle rule busy (`Busy::UiTransition`).
    #[gpui::test]
    fn animated_slot_signals_ui_transition_on_enter_and_exit(cx: &mut TestAppContext) {
        cx.update(|cx| {
            ui::init(cx);
            motion::set_active(MotionPreference::Full, cx);
        });
        let window = cx.add_window(|_, _| Board { show: false });
        let board = window.root(cx).expect("board");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        for show in [true, false] {
            hooks::clear_busy(Busy::UiTransition);
            board.update(&mut cx, |board, cx| {
                board.show = show;
                cx.notify();
            });
            cx.run_until_parked();
            assert!(
                hooks::pending_busy(Instant::now()).contains(&Busy::UiTransition),
                "showing={show} registers Busy::UiTransition"
            );
            cx.executor().advance_clock(Duration::from_millis(300));
            cx.run_until_parked();
        }
    }
}
