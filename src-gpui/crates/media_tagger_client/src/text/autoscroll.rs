//! Scrolling a line while a selection is dragged past the edge of its field.
//!
//! A drag extends the selection to the character under the pointer. With the pointer
//! held beyond the left or right edge of the field that character is outside the
//! visible part of the line; the field scrolls it into view, and the same pointer
//! position then lies over a character further on. So while the pointer stays out
//! there the field repeats the step at a fixed interval, and the text keeps scrolling
//! and the selection keeps growing, faster the further out the pointer is, until the
//! pointer comes back, the button is released or the line ends.
//!
//! This module is the clock of that repetition as a state machine without a timer;
//! the element makes the step (it has the shaped line) and schedules the next one.
//! The interval is WebKit's `autoscrollInterval`
//! (`Source/WebCore/page/AutoscrollController.h`).

use std::time::Duration;

/// The time between two steps of a drag that is held outside the field.
pub const DRAG_AUTOSCROLL_INTERVAL: Duration = Duration::from_millis(50);

/// Whether a pointer at `x` is beyond the left or right edge of a text area that
/// spans `left..right`. All three are in the same unit.
pub fn outside_horizontally(x: f32, left: f32, right: f32) -> bool {
    x < left || x > right
}

/// The repetition of one drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DragAutoscroll {
    /// When the next step is due. `None`: the pointer is inside the field, no drag
    /// runs, or the last step had nothing left to do.
    due: Option<Duration>,
}

impl DragAutoscroll {
    pub const fn new() -> Self {
        Self { due: None }
    }

    /// The pointer moved during a drag. Outside the field the repetition starts, and
    /// one that runs keeps its beat; inside it ends.
    pub fn pointer_moved(&mut self, outside: bool, now: Duration) {
        if !outside {
            self.due = None;
        } else if self.due.is_none() {
            self.due = Some(now.saturating_add(DRAG_AUTOSCROLL_INTERVAL));
        }
    }

    /// The drag ended, or a step changed nothing because the line has ended: no
    /// further step until the pointer moves outside the field again.
    pub fn stop(&mut self) {
        self.due = None;
    }

    /// When the element has to call [`Self::step_due`].
    pub const fn deadline(&self) -> Option<Duration> {
        self.due
    }

    /// Whether a step is due at `now`. When it is, the next one is an interval later.
    pub fn step_due(&mut self, now: Duration) -> bool {
        match self.due {
            Some(due) if now >= due => {
                self.due = Some(now.saturating_add(DRAG_AUTOSCROLL_INTERVAL));
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{outside_horizontally, DragAutoscroll, DRAG_AUTOSCROLL_INTERVAL};

    const STEP: Duration = DRAG_AUTOSCROLL_INTERVAL;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn the_pointer_is_outside_only_beyond_an_edge() {
        assert!(!outside_horizontally(10.0, 10.0, 170.0));
        assert!(!outside_horizontally(90.0, 10.0, 170.0));
        assert!(!outside_horizontally(170.0, 10.0, 170.0));
        assert!(outside_horizontally(9.5, 10.0, 170.0));
        assert!(outside_horizontally(170.5, 10.0, 170.0));
        assert!(outside_horizontally(-40.0, 10.0, 170.0));
    }

    #[test]
    fn nothing_repeats_while_the_pointer_is_inside_the_field() {
        let mut autoscroll = DragAutoscroll::new();

        autoscroll.pointer_moved(false, ms(0));

        assert_eq!(autoscroll.deadline(), None);
        assert!(!autoscroll.step_due(ms(1_000)));
        assert_eq!(autoscroll, DragAutoscroll::default());
    }

    #[test]
    fn a_pointer_held_outside_steps_at_the_interval() {
        let mut autoscroll = DragAutoscroll::new();
        autoscroll.pointer_moved(true, ms(100));

        assert_eq!(autoscroll.deadline(), Some(ms(100) + STEP));
        assert!(!autoscroll.step_due(ms(100) + STEP - ms(1)));
        assert!(autoscroll.step_due(ms(100) + STEP));
        assert_eq!(autoscroll.deadline(), Some(ms(100) + STEP * 2));
        // One step for one deadline.
        assert!(!autoscroll.step_due(ms(100) + STEP));
        assert!(autoscroll.step_due(ms(100) + STEP * 2));
    }

    #[test]
    fn moving_the_pointer_outside_does_not_postpone_the_step() {
        let mut autoscroll = DragAutoscroll::new();
        autoscroll.pointer_moved(true, ms(0));

        autoscroll.pointer_moved(true, ms(20));
        autoscroll.pointer_moved(true, ms(49));

        assert_eq!(autoscroll.deadline(), Some(STEP));
        assert!(autoscroll.step_due(STEP));
    }

    #[test]
    fn a_late_timer_makes_one_step_and_no_burst() {
        let mut autoscroll = DragAutoscroll::new();
        autoscroll.pointer_moved(true, ms(0));

        assert!(autoscroll.step_due(ms(400)));

        assert!(!autoscroll.step_due(ms(400)));
        assert_eq!(autoscroll.deadline(), Some(ms(400) + STEP));
    }

    #[test]
    fn the_pointer_coming_back_or_the_end_of_the_drag_ends_the_repetition() {
        let mut autoscroll = DragAutoscroll::new();
        autoscroll.pointer_moved(true, ms(0));

        autoscroll.pointer_moved(false, ms(30));
        assert_eq!(autoscroll.deadline(), None);
        assert!(!autoscroll.step_due(ms(500)));

        autoscroll.pointer_moved(true, ms(600));
        assert_eq!(autoscroll.deadline(), Some(ms(600) + STEP));
        autoscroll.stop();
        assert_eq!(autoscroll.deadline(), None);
        assert!(!autoscroll.step_due(ms(5_000)));
    }

    #[test]
    fn a_stopped_repetition_starts_again_with_the_next_move_outside() {
        let mut autoscroll = DragAutoscroll::new();
        autoscroll.pointer_moved(true, ms(0));
        assert!(autoscroll.step_due(STEP));
        // The line ended: the step changed nothing.
        autoscroll.stop();

        autoscroll.pointer_moved(true, ms(900));

        assert_eq!(autoscroll.deadline(), Some(ms(900) + STEP));
    }
}
