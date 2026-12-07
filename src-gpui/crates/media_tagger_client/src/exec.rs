//! The executor port: where backend calls and timers of the models run.
//!
//! Models are state machines: an input gives a new state and a list of effects. An
//! effect that calls the backend or waits is handed to an [`Executor`], and its
//! result comes back as another input through the model's inbox
//! ([`crate::model::Inbox`]). The model thread (the UI thread in the GPUI adapter)
//! therefore never waits for the backend.
//!
//! Two implementations: [`ThreadExecutor`] runs tasks on background threads and is
//! what the application uses; `ManualExecutor` (feature `test-support`) runs them
//! only when a test says so, in the order the test chooses, on a virtual clock.
//! [`Watched`] wraps either and counts what it still owes; only the E2E control
//! surface of the adapter uses it (ADR 0053).

use std::time::Duration;

#[cfg(any(test, feature = "test-support"))]
pub mod manual;
pub mod thread;
pub mod watch;

#[cfg(any(test, feature = "test-support"))]
pub use manual::ManualExecutor;
pub use thread::ThreadExecutor;
pub use watch::{Activity, Watched};

/// Runs one task of an executor. In test builds it marks the thread as inside a
/// task while the task runs, so the strict `FakeBackend` can tell a port call made
/// by an executor task from one made on a model's or a view's own thread.
pub(crate) fn run_task(task: Task) {
    #[cfg(any(test, feature = "test-support"))]
    let _inside = task_mark::Inside::enter();
    task();
}

/// Whether the calling thread is running an executor task right now (test builds).
#[cfg(any(test, feature = "test-support"))]
pub fn in_task() -> bool {
    task_mark::DEPTH.with(|depth| depth.get() > 0)
}

#[cfg(any(test, feature = "test-support"))]
mod task_mark {
    use std::cell::Cell;

    thread_local! { pub(super) static DEPTH: Cell<usize> = const { Cell::new(0) }; }

    /// Marks the thread for as long as it lives, also when the task panics.
    pub(super) struct Inside;

    impl Inside {
        pub(super) fn enter() -> Self {
            DEPTH.with(|depth| depth.set(depth.get() + 1));
            Self
        }
    }

    impl Drop for Inside {
        fn drop(&mut self) {
            DEPTH.with(|depth| depth.set(depth.get() - 1));
        }
    }
}

/// One unit of background work. A task dropped without running must be safe: a
/// reply that depends on it is answered by its own drop guard
/// ([`crate::model::Dispatch::call`]).
pub type Task = Box<dyn FnOnce() + Send + 'static>;

pub trait Executor: Send + Sync + 'static {
    /// Runs `task` off the calling thread. Never blocks the caller on the task.
    fn spawn(&self, task: Task);

    /// Runs `task` once `delay` has passed. Timers are not cancelled: a model
    /// drops the firing of an obsolete timer by its token.
    fn spawn_after(&self, delay: Duration, task: Task);
}

#[cfg(test)]
mod tests {
    use std::{
        panic::{catch_unwind, AssertUnwindSafe},
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
    };

    use super::{in_task, run_task};

    /// The strict `FakeBackend` relies on the mark: a thread that ran a task (the
    /// test thread under `ManualExecutor`) must not count as inside one afterwards.
    #[test]
    fn a_task_marks_its_thread_only_while_it_runs_also_when_it_panics() {
        assert!(!in_task());
        let seen = Arc::new(AtomicBool::new(false));
        let inside = Arc::clone(&seen);
        run_task(Box::new(move || inside.store(in_task(), Ordering::SeqCst)));
        assert!(seen.load(Ordering::SeqCst));
        assert!(!in_task());

        let panicked = catch_unwind(AssertUnwindSafe(|| {
            run_task(Box::new(|| panic!("synthetic task panic")));
        }));
        assert!(panicked.is_err());
        assert!(!in_task());
    }
}
