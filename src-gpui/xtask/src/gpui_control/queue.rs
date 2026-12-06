//! The serial queue of the commands of a session (port of `createCommandQueue`). `stop` runs
//! at once, outside the queue, because queued work may wait on an application that no longer
//! answers. A command that has not started when stopping begins, or whose client already left,
//! is not run. (The `poll` of the Tauri console, which the JavaScript kept as a relic, is not
//! ported.)

use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
};

pub const SESSION_STOPPING: &str = "The session is stopping or stopped; the command was not run.";
pub const CLIENT_GONE: &str = "The client disconnected before the command started; it was not run.";

type Job = Box<dyn FnOnce() + Send>;

/// One worker thread runs the jobs of the queue in the order they were dispatched.
pub struct CommandQueue {
    jobs: Sender<Job>,
    is_stopping: Arc<dyn Fn() -> bool + Send + Sync>,
}

/// The answer of a dispatched command, to wait for.
pub struct Dispatched<T> {
    answer: Receiver<Result<T, String>>,
}

impl<T> Dispatched<T> {
    /// The result of the command, when it has run.
    pub fn wait(self) -> Result<T, String> {
        self.answer
            .recv()
            .unwrap_or_else(|_| Err("The command was dropped without an answer.".to_owned()))
    }

    /// The result within `timeout`; `None` when the command has not finished by then (it can
    /// still be waited for).
    #[cfg(test)]
    pub fn wait_timeout(&self, timeout: std::time::Duration) -> Option<Result<T, String>> {
        match self.answer.recv_timeout(timeout) {
            Ok(result) => Some(result),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Some(Err("The command was dropped without an answer.".to_owned()))
            }
        }
    }
}

impl CommandQueue {
    pub fn new(is_stopping: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        thread::spawn(move || {
            for job in queue {
                job();
            }
        });
        Self {
            jobs,
            is_stopping: Arc::new(is_stopping),
        }
    }

    /// Runs `job` for `command`: `stop` at once on a thread of its own, every other command
    /// after the ones before it. `is_abandoned` says whether the client already left.
    pub fn dispatch<T: Send + 'static>(
        &self,
        command: &str,
        job: impl FnOnce() -> Result<T, String> + Send + 'static,
        is_abandoned: impl Fn() -> bool + Send + 'static,
    ) -> Dispatched<T> {
        let (answer, receiver) = mpsc::channel();
        let dispatched = Dispatched { answer: receiver };
        if command == "stop" {
            thread::spawn(move || {
                let _ = answer.send(run_job(job));
            });
            return dispatched;
        }
        let is_stopping = Arc::clone(&self.is_stopping);
        let queued: Job = Box::new(move || {
            let result = if is_stopping() {
                Err(SESSION_STOPPING.to_owned())
            } else if is_abandoned() {
                Err(CLIENT_GONE.to_owned())
            } else {
                run_job(job)
            };
            let _ = answer.send(result);
        });
        if self.jobs.send(queued).is_err() {
            // The worker is gone: the receiver reports it.
        }
        dispatched
    }
}

fn run_job<T>(job: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(job)).unwrap_or_else(|_| Err("The command panicked.".to_owned()))
}

#[cfg(test)]
mod tests;
