//! The blinking of the caret.
//!
//! A field draws its caret only while it has the focus in an active window, and then
//! in phases: shown, hidden, shown again. This module is that cycle as a state machine
//! without a timer of its own: the element asks whether the caret is shown now and
//! when that changes next, and schedules one redraw for then.
//!
//! The phase is WebKitGTK's. `RenderThemeAdwaita::caretBlinkInterval()`
//! (`Source/WebCore/rendering/adwaita/RenderThemeAdwaita.cpp` of WebKit) returns half
//! of GTK's `gtk-cursor-blink-time`, whose default is 1200 ms; the port reads no GTK
//! setting, so it is the default. WebKit also keeps the caret shown while a mouse
//! button is held in the field (`setCaretBlinkingSuspended` in `EventHandler.cpp`),
//! which is [`CaretBlink::set_held`].

use std::time::Duration;

/// How long the caret is shown, and then how long it is hidden.
pub const CARET_BLINK_PHASE: Duration = Duration::from_millis(600);

/// The blink cycle of one field's caret. Every call takes the current time on the
/// clock of its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CaretBlink {
    /// When the running cycle began, with the caret shown. `None` while the field
    /// does not blink: it has no focus, or its window is not the active one.
    since: Option<Duration>,
    /// A pointer button is held in the field: the caret stays shown.
    held: bool,
}

impl CaretBlink {
    pub const fn new() -> Self {
        Self {
            since: None,
            held: false,
        }
    }

    /// The field blinks: it has the focus in an active window.
    pub const fn is_active(&self) -> bool {
        self.since.is_some()
    }

    /// The field took the focus in an active window, or stopped having it. Becoming
    /// active starts a cycle with the caret shown. Returns whether that changed.
    pub fn set_active(&mut self, active: bool, now: Duration) -> bool {
        if active == self.is_active() {
            return false;
        }
        self.since = active.then_some(now);
        if !active {
            self.held = false;
        }
        true
    }

    /// An edit or a caret move: the cycle starts again with the caret shown. Nothing
    /// happens while the field does not blink.
    pub fn restart(&mut self, now: Duration) {
        if self.since.is_some() {
            self.since = Some(now);
        }
    }

    /// A pointer button went down in the field (`held`) or was released: the caret
    /// stays shown while it is held, and the cycle starts again on release.
    pub fn set_held(&mut self, held: bool, now: Duration) {
        if self.since.is_none() {
            return;
        }
        if self.held && !held {
            self.since = Some(now);
        }
        self.held = held;
    }

    /// How many whole phases of the running cycle have passed.
    fn phases(since: Duration, now: Duration) -> u128 {
        now.saturating_sub(since).as_nanos() / CARET_BLINK_PHASE.as_nanos()
    }

    /// Whether the caret is drawn at `now`. Never while the field does not blink.
    pub fn visible(&self, now: Duration) -> bool {
        self.since
            .is_some_and(|since| self.held || Self::phases(since, now).is_multiple_of(2))
    }

    /// When the caret is next shown or hidden: the moment of the one redraw the
    /// element schedules. `None` while nothing will change by itself (no focus, an
    /// inactive window, a held button).
    pub fn deadline(&self, now: Duration) -> Option<Duration> {
        let since = self.since.filter(|_| !self.held)?;
        let next = u32::try_from(Self::phases(since, now) + 1).unwrap_or(u32::MAX);
        Some(since.saturating_add(CARET_BLINK_PHASE.saturating_mul(next)))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{CaretBlink, CARET_BLINK_PHASE};

    const PHASE: Duration = CARET_BLINK_PHASE;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn the_phase_is_webkitgtks_half_of_the_default_cursor_blink_time() {
        // gtk-cursor-blink-time defaults to 1200 ms; WebKit shows the caret for half
        // of it and hides it for the other half.
        assert_eq!(CARET_BLINK_PHASE, ms(1200) / 2);
    }

    #[test]
    fn a_field_without_focus_draws_no_caret_and_wants_no_redraw() {
        let blink = CaretBlink::new();

        assert!(!blink.is_active());
        assert!(!blink.visible(ms(0)));
        assert!(!blink.visible(ms(5_000)));
        assert_eq!(blink.deadline(ms(0)), None);
        assert_eq!(blink, CaretBlink::default());
    }

    #[test]
    fn the_caret_is_shown_for_a_phase_and_hidden_for_the_next() {
        let mut blink = CaretBlink::new();
        let start = ms(10_000);

        assert!(blink.set_active(true, start));

        assert!(blink.visible(start));
        assert!(blink.visible(start + PHASE - ms(1)));
        assert!(!blink.visible(start + PHASE));
        assert!(!blink.visible(start + PHASE * 2 - ms(1)));
        assert!(blink.visible(start + PHASE * 2));
        assert!(!blink.visible(start + PHASE * 3));
    }

    #[test]
    fn the_deadline_is_the_next_change_and_never_the_present() {
        let mut blink = CaretBlink::new();
        let start = ms(250);
        blink.set_active(true, start);

        assert_eq!(blink.deadline(start), Some(start + PHASE));
        assert_eq!(blink.deadline(start + ms(1)), Some(start + PHASE));
        // At the moment of a change the next one is a whole phase away: a timer set
        // for the deadline never fires twice for one change.
        assert_eq!(blink.deadline(start + PHASE), Some(start + PHASE * 2));
        assert_eq!(
            blink.deadline(start + PHASE * 7 + ms(599)),
            Some(start + PHASE * 8)
        );
    }

    #[test]
    fn an_idle_field_changes_its_caret_less_than_twice_a_second() {
        let mut blink = CaretBlink::new();
        blink.set_active(true, ms(0));

        let mut now = ms(0);
        let mut redraws = 0;
        while let Some(deadline) = blink.deadline(now).filter(|at| *at <= ms(10_000)) {
            assert!(deadline > now);
            now = deadline;
            redraws += 1;
        }

        // Ten seconds: sixteen changes, and no more than two a second.
        assert_eq!(redraws, 16);
        assert!(redraws <= 20);
    }

    #[test]
    fn an_edit_or_a_caret_move_starts_the_cycle_again_with_the_caret_shown() {
        let mut blink = CaretBlink::new();
        blink.set_active(true, ms(0));
        let hidden = PHASE + ms(100);
        assert!(!blink.visible(hidden));

        blink.restart(hidden);

        assert!(blink.visible(hidden));
        assert!(blink.visible(hidden + PHASE - ms(1)));
        assert!(!blink.visible(hidden + PHASE));
        assert_eq!(blink.deadline(hidden), Some(hidden + PHASE));
    }

    #[test]
    fn typing_faster_than_the_phase_keeps_the_caret_shown() {
        let mut blink = CaretBlink::new();
        blink.set_active(true, ms(0));

        for step in 1..40 {
            let now = ms(step * 150);
            assert!(blink.visible(now), "hidden at {now:?}");
            blink.restart(now);
        }
    }

    #[test]
    fn losing_the_focus_or_the_active_window_ends_the_cycle() {
        let mut blink = CaretBlink::new();
        blink.set_active(true, ms(0));

        assert!(blink.set_active(false, ms(100)));

        assert!(!blink.is_active());
        assert!(!blink.visible(ms(100)));
        assert_eq!(blink.deadline(ms(100)), None);
        // A change while the field does not blink starts nothing.
        blink.restart(ms(200));
        blink.set_held(true, ms(200));
        assert!(!blink.visible(ms(200)));
        assert_eq!(blink.deadline(ms(200)), None);
        assert_eq!(blink, CaretBlink::new());
    }

    #[test]
    fn gaining_the_focus_again_starts_with_the_caret_shown() {
        let mut blink = CaretBlink::new();
        blink.set_active(true, ms(0));
        blink.set_active(false, PHASE + ms(10));
        let back = PHASE * 5 + ms(10);

        assert!(blink.set_active(true, back));

        assert!(blink.visible(back));
        assert_eq!(blink.deadline(back), Some(back + PHASE));
        // Told again that it is active, the cycle goes on undisturbed.
        assert!(!blink.set_active(true, back + ms(400)));
        assert_eq!(blink.deadline(back + ms(400)), Some(back + PHASE));
    }

    #[test]
    fn a_held_pointer_keeps_the_caret_shown_and_release_starts_the_cycle_again() {
        let mut blink = CaretBlink::new();
        blink.set_active(true, ms(0));

        blink.set_held(true, ms(100));

        assert!(blink.visible(PHASE + ms(1)));
        assert!(blink.visible(PHASE * 9));
        assert_eq!(blink.deadline(PHASE * 9), None);

        let released = PHASE * 9 + ms(77);
        blink.set_held(false, released);

        assert!(blink.visible(released));
        assert_eq!(blink.deadline(released), Some(released + PHASE));
        assert!(!blink.visible(released + PHASE));
    }

    #[test]
    fn a_release_without_a_hold_leaves_the_cycle_alone() {
        // A drag that is cancelled lets the caret go; a release that follows it, or
        // one that no press came before, must not start the cycle a second time.
        let mut blink = CaretBlink::new();
        blink.set_active(true, ms(0));
        let before = blink;

        blink.set_held(false, ms(250));

        assert_eq!(blink, before);
        assert_eq!(blink.deadline(ms(250)), Some(PHASE));

        blink.set_held(true, ms(300));
        blink.set_held(false, ms(400));
        blink.set_held(false, PHASE + ms(100));

        // The cycle is the one the real release began at 400 ms.
        assert_eq!(blink.deadline(PHASE + ms(100)), Some(ms(400) + PHASE));
        assert!(blink.visible(ms(400) + PHASE - ms(1)));
        assert!(!blink.visible(ms(400) + PHASE));
    }

    #[test]
    fn a_clock_that_runs_backwards_does_not_panic() {
        let mut blink = CaretBlink::new();
        blink.set_active(true, ms(1_000));

        assert!(blink.visible(ms(0)));
        assert_eq!(blink.deadline(ms(0)), Some(ms(1_000) + PHASE));
        assert_eq!(
            blink.deadline(Duration::MAX),
            Some(ms(1_000).saturating_add(PHASE.saturating_mul(u32::MAX)))
        );
    }
}
