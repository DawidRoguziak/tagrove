//! An executor that can say what it still owes: the wrapper the E2E control surface
//! puts around the application's executor (ADR 0053).
//!
//! Every backend call and every timer of a model goes through the [`Executor`] it was
//! given, so counting there answers "does any model still wait for the background?"
//! without asking each model. [`Watched`] runs nothing itself: it hands each task to
//! the executor it wraps and keeps count until the task has run or was dropped. Only
//! the composition of the E2E profile makes one; every other build uses its executor
//! bare.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use super::{Executor, Task};

/// What a [`Watched`] executor still owes; cheap to clone and readable on any thread.
#[derive(Clone, Default)]
pub struct Activity {
    state: Arc<Mutex<ActivityState>>,
}

#[derive(Default)]
struct ActivityState {
    /// Tasks handed over that have neither finished nor been dropped, a fired timer's
    /// task included.
    tasks: usize,
    /// When each timer that has not fired is due.
    timers: BTreeMap<u64, Instant>,
    next_timer: u64,
}

impl Activity {
    fn state(&self) -> MutexGuard<'_, ActivityState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Tasks queued or running.
    pub fn tasks(&self) -> usize {
        self.state().tasks
    }

    /// Timers that have not fired, whenever they are due.
    pub fn timers(&self) -> usize {
        self.state().timers.len()
    }

    /// Whether a timer is due at or before `now + horizon`. A timer that is overdue
    /// and has not fired yet counts.
    pub fn timer_due_within(&self, now: Instant, horizon: Duration) -> bool {
        let limit = now + horizon;
        self.state().timers.values().any(|due| *due <= limit)
    }

    fn begin_task(&self) -> TaskGuard {
        self.state().tasks += 1;
        TaskGuard(self.clone())
    }

    fn begin_timer(&self, due: Instant) -> TimerGuard {
        let mut state = self.state();
        let id = state.next_timer;
        state.next_timer += 1;
        state.timers.insert(id, due);
        TimerGuard {
            activity: self.clone(),
            id,
        }
    }
}

struct TaskGuard(Activity);

impl Drop for TaskGuard {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.tasks = state.tasks.saturating_sub(1);
    }
}

struct TimerGuard {
    activity: Activity,
    id: u64,
}

impl Drop for TimerGuard {
    fn drop(&mut self) {
        self.activity.state().timers.remove(&self.id);
    }
}

/// A task with what counts it. The fields drop in this order, so a task that is
/// dropped without running answers its caller (its own drop guard,
/// [`crate::model::Dispatch::call`]) before it stops counting: there is no moment in
/// which neither the count nor the model's inbox shows the reply that is on its way.
struct Counted<G> {
    task: Option<Task>,
    _guard: G,
}

/// An [`Executor`] that counts what it handed to `inner`.
pub struct Watched {
    inner: Arc<dyn Executor>,
    activity: Activity,
}

impl Watched {
    pub fn new(inner: Arc<dyn Executor>) -> Self {
        Self {
            inner,
            activity: Activity::default(),
        }
    }

    pub fn activity(&self) -> Activity {
        self.activity.clone()
    }
}

impl Executor for Watched {
    fn spawn(&self, task: Task) {
        let counted = Counted {
            task: Some(task),
            _guard: self.activity.begin_task(),
        };
        self.inner.spawn(Box::new(move || {
            // The whole value moves in: a closure that named only the task would
            // leave the guard behind, and the count would end with this call.
            let mut counted = counted;
            if let Some(task) = counted.task.take() {
                task();
            }
        }));
    }

    fn spawn_after(&self, delay: Duration, task: Task) {
        let activity = self.activity.clone();
        let counted = Counted {
            task: Some(task),
            _guard: self.activity.begin_timer(Instant::now() + delay),
        };
        self.inner.spawn_after(
            delay,
            Box::new(move || {
                // Counted as a task before it stops being a timer.
                let _running = activity.begin_task();
                let mut counted = counted;
                let task = counted.task.take();
                drop(counted);
                if let Some(task) = task {
                    task();
                }
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{mpsc, Arc},
        time::{Duration, Instant},
    };

    use super::{Activity, Watched};
    use crate::exec::{Executor, ManualExecutor, ThreadExecutor};

    #[test]
    fn a_task_counts_until_it_has_run() {
        let manual = Arc::new(ManualExecutor::new());
        let watched = Watched::new(manual.clone());
        let activity = watched.activity();
        assert_eq!(activity.tasks(), 0);

        watched.spawn(Box::new(|| {}));
        watched.spawn(Box::new(|| {}));
        assert_eq!(activity.tasks(), 2);

        assert!(manual.run_next());
        assert_eq!(activity.tasks(), 1);
        manual.run_all();
        assert_eq!(activity.tasks(), 0);
    }

    #[test]
    fn a_task_dropped_without_running_stops_counting_after_its_own_drop() {
        struct Answer(mpsc::Sender<usize>, Activity);
        impl Drop for Answer {
            fn drop(&mut self) {
                // What the reply's drop guard sees: the task still counts.
                let _ = self.0.send(self.1.tasks());
            }
        }

        let executor = Arc::new(ThreadExecutor::new());
        executor.shutdown();
        let watched = Watched::new(executor);
        let activity = watched.activity();
        let (sender, receiver) = mpsc::channel();
        let answer = Answer(sender, activity.clone());

        watched.spawn(Box::new(move || {
            let _keep = &answer;
        }));

        assert_eq!(receiver.recv_timeout(Duration::from_secs(10)), Ok(1));
        assert_eq!(activity.tasks(), 0);
    }

    #[test]
    fn a_panicking_task_stops_counting() {
        let executor = Arc::new(ThreadExecutor::new());
        let watched = Watched::new(executor.clone());
        let activity = watched.activity();

        watched.spawn(Box::new(|| panic!("synthetic task panic")));

        assert!(executor.wait_until_quiet(Duration::from_secs(10)));
        assert_eq!(activity.tasks(), 0);
    }

    #[test]
    fn a_timer_counts_as_a_timer_until_it_fires_and_as_a_task_until_it_has_run() {
        let manual = Arc::new(ManualExecutor::new());
        let watched = Watched::new(manual.clone());
        let activity = watched.activity();
        let now = Instant::now();

        watched.spawn_after(Duration::from_millis(400), Box::new(|| {}));
        watched.spawn_after(Duration::from_secs(60), Box::new(|| {}));

        assert_eq!((activity.tasks(), activity.timers()), (0, 2));
        assert!(activity.timer_due_within(now, Duration::from_secs(1)));
        assert!(!activity.timer_due_within(now, Duration::from_millis(100)));

        // The first timer fires and runs: one timer is left, and it is not due soon.
        manual.advance(Duration::from_millis(400));
        manual.run_all();
        assert_eq!((activity.tasks(), activity.timers()), (0, 1));
        assert!(!activity.timer_due_within(now, Duration::from_secs(1)));
        assert!(activity.timer_due_within(now, Duration::from_secs(61)));
    }

    #[test]
    fn an_overdue_timer_counts_as_due() {
        let manual = Arc::new(ManualExecutor::new());
        let watched = Watched::new(manual);
        let activity = watched.activity();

        watched.spawn_after(Duration::ZERO, Box::new(|| {}));

        let later = Instant::now() + Duration::from_secs(5);
        assert!(activity.timer_due_within(later, Duration::ZERO));
    }

    #[test]
    fn a_timer_dropped_without_firing_is_forgotten() {
        let executor = Arc::new(ThreadExecutor::new());
        let watched = Watched::new(executor.clone());
        let activity = watched.activity();

        watched.spawn_after(Duration::from_secs(3600), Box::new(|| {}));
        assert_eq!(activity.timers(), 1);

        executor.shutdown();
        assert_eq!((activity.tasks(), activity.timers()), (0, 0));
    }
}
