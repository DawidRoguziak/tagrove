//! The backfill of animation flags as the runtime runs it (ADR 0067): rows of kind
//! `image` indexed before `assets.is_animated` existed, or restored without it, get
//! their flag from the core's `backfill_animation_flags`, one batch per backend call.
//!
//! One run at a time. A run starts after the startup scan answered (whether it
//! scanned or not), after every scan and after a bundle was restored; a request while
//! a run is on its way only marks that it goes once more from the start when it ends.
//! The next batch is asked for only once the last one answered, so the executor's
//! thread is never held for a whole run. A run that made a picture animated ends with
//! a refresh of the library: the tile gets its `preview_path` and plays.

use media_tagger_core::models::AnimationBackfill;

use crate::backend::BackendResult;

/// Where the backfill is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackfillRun {
    running: bool,
    /// A request came while running: one more run from the start.
    again: bool,
    /// A batch of this run made a picture animated.
    animated: bool,
}

/// What the runtime does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackfillStep {
    /// Ask for the batch after this cursor.
    Batch(i64),
    /// The run ended; `refresh`: a picture became animated.
    Done { refresh: bool },
    /// Nothing to do now.
    Wait,
}

impl BackfillRun {
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// A run is asked for.
    pub fn request(&mut self) -> BackfillStep {
        if self.running {
            self.again = true;
            BackfillStep::Wait
        } else {
            self.running = true;
            self.animated = false;
            BackfillStep::Batch(0)
        }
    }

    /// A batch answered. A failed batch ends the run as an empty one does: the next
    /// trigger tries again.
    pub fn answered(&mut self, result: &BackendResult<AnimationBackfill>) -> BackfillStep {
        if !self.running {
            return BackfillStep::Wait;
        }
        if let Ok(batch) = result {
            self.animated |= batch.animated > 0;
            if batch.more {
                return BackfillStep::Batch(batch.next_cursor);
            }
        }
        if std::mem::take(&mut self.again) {
            return BackfillStep::Batch(0);
        }
        self.running = false;
        BackfillStep::Done {
            refresh: std::mem::take(&mut self.animated),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::BackendError;

    fn batch(next_cursor: i64, animated: usize, more: bool) -> BackendResult<AnimationBackfill> {
        Ok(AnimationBackfill {
            next_cursor,
            probed: 3,
            animated,
            more,
        })
    }

    #[test]
    fn a_run_asks_batch_after_batch_until_there_is_no_more() {
        let mut run = BackfillRun::default();
        assert_eq!(run.request(), BackfillStep::Batch(0));
        assert!(run.is_running());
        assert_eq!(run.answered(&batch(512, 0, true)), BackfillStep::Batch(512));
        assert_eq!(run.answered(&batch(900, 1, true)), BackfillStep::Batch(900));
        assert_eq!(
            run.answered(&batch(900, 0, false)),
            BackfillStep::Done { refresh: true }
        );
        assert!(!run.is_running());
    }

    #[test]
    fn a_request_during_a_run_goes_once_more_from_the_start() {
        let mut run = BackfillRun::default();
        run.request();
        assert_eq!(run.request(), BackfillStep::Wait);
        assert_eq!(run.request(), BackfillStep::Wait, "joined");
        assert_eq!(run.answered(&batch(4, 0, false)), BackfillStep::Batch(0));
        assert_eq!(
            run.answered(&batch(0, 0, false)),
            BackfillStep::Done { refresh: false }
        );
        assert_eq!(
            run.answered(&batch(0, 0, false)),
            BackfillStep::Wait,
            "a late answer"
        );
    }

    #[test]
    fn a_failed_batch_ends_the_run() {
        let mut run = BackfillRun::default();
        run.request();
        assert_eq!(
            run.answered(&Err(BackendError::rejected("busy"))),
            BackfillStep::Done { refresh: false }
        );
        assert_eq!(
            run.request(),
            BackfillStep::Batch(0),
            "the next trigger runs again"
        );
    }
}
