//! A sandboxed child under watch: `systemd-run … bwrap …` with the terminal, stopped through its
//! scope (`systemctl --user stop <unit>.scope`, then SIGTERM) when xtask gets SIGINT or SIGTERM
//! or, with the watch, every 30 s when the disk falls under 50 GiB free or `target-mutants`
//! passes 80 GiB. A stopped run exits 75; otherwise the child's code passes through (128 + the
//! signal, 127 when it could not start).
//!
//! Signals reach a handler that only sets a flag (D12 of the plan): a disposition of SIG_IGN or
//! a blocked mask would be inherited through exec, a handler is reset to the default there.

use std::{
    process::{Child, Command},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use crate::process::{exit_code_of, NOT_STARTED};

/// The exit code of a run that was stopped (sysexits `EX_TEMPFAIL`).
pub const STOPPED: u8 = 75;

/// How often the loop looks at the child and the flag.
const TICK: Duration = Duration::from_millis(200);

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

/// SIGINT and SIGTERM set [`INTERRUPTED`] while this lives; the previous dispositions come back
/// when it is dropped.
pub struct Signals {
    previous: [(libc::c_int, libc::sigaction); 2],
}

impl Signals {
    pub fn install() -> Self {
        INTERRUPTED.store(false, Ordering::SeqCst);
        let previous = [libc::SIGINT, libc::SIGTERM].map(|signal| {
            // SAFETY: plain sigaction calls with zeroed, then filled structures; the handler
            // only stores to an atomic.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
                action.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                let mut previous: libc::sigaction = std::mem::zeroed();
                libc::sigaction(signal, &action, &mut previous);
                (signal, previous)
            }
        });
        Self { previous }
    }

    /// Whether SIGINT or SIGTERM arrived since [`Signals::install`].
    pub fn interrupted(&self) -> bool {
        INTERRUPTED.load(Ordering::SeqCst)
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for (signal, previous) in &self.previous {
            // SAFETY: restores the disposition read in `install`.
            unsafe {
                libc::sigaction(*signal, previous, std::ptr::null_mut());
            }
        }
    }
}

/// Spawns `command` and waits for it. Every tick, `check` may name a reason to stop; then the
/// reason is printed as `mutants: stopping: <reason>`, `stop` runs once, and the run ends with
/// [`STOPPED`] when the child is gone. A child that is gone before `check` saw a reason still
/// counts as stopped when `interrupted` says so: a Ctrl-C in the terminal reaches the child's
/// process group too, and the child can die of it before the next tick reads the flag.
pub fn supervise(
    command: &mut Command,
    interrupted: impl Fn() -> bool,
    check: impl FnMut() -> Option<&'static str>,
    stop: impl FnOnce(&Child),
) -> u8 {
    supervise_with_tick(command, interrupted, check, stop, TICK)
}

fn supervise_with_tick(
    command: &mut Command,
    interrupted: impl Fn() -> bool,
    mut check: impl FnMut() -> Option<&'static str>,
    stop: impl FnOnce(&Child),
    tick: Duration,
) -> u8 {
    let Ok(mut child) = command.spawn() else {
        return NOT_STARTED;
    };
    let mut stop = Some(stop);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if stop.is_none() {
                    STOPPED
                } else if interrupted() {
                    eprintln!("mutants: stopping: interrupted");
                    STOPPED
                } else {
                    exit_code_of(status)
                };
            }
            Ok(None) => {}
            Err(_) => return NOT_STARTED,
        }
        if stop.is_some() {
            if let Some(reason) = check() {
                eprintln!("mutants: stopping: {reason}");
                if let Some(stop) = stop.take() {
                    stop(&child);
                }
            }
        }
        std::thread::sleep(tick);
    }
}

/// Stops the systemd scope `unit` (everything in it, also what left the child's process group)
/// and sends SIGTERM to the child.
pub fn stop_scope(unit: &str, child: &Child) {
    let _ = Command::new("systemctl")
        .args(["--user", "stop", &format!("{unit}.scope")])
        .output();
    terminate(child);
}

fn terminate(child: &Child) {
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        // SAFETY: the child is not reaped yet (`try_wait` has not returned it), so the PID is
        // still its own.
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, time::Instant};

    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    const FAST_TICK: Duration = Duration::from_millis(20);

    #[test]
    fn the_childs_code_passes_through_a_signal_maps_to_128_plus_it_a_spawn_error_to_127() {
        assert_eq!(TICK, Duration::from_millis(200));
        let calm = || false;
        assert_eq!(
            supervise_with_tick(&mut sh("exit 2"), calm, || None, |_| {}, FAST_TICK),
            2
        );
        assert_eq!(
            supervise_with_tick(&mut sh("kill -TERM $$"), calm, || None, |_| {}, FAST_TICK),
            143
        );
        assert_eq!(
            supervise_with_tick(
                &mut Command::new("/nonexistent/program"),
                calm,
                || None,
                |_| {},
                FAST_TICK
            ),
            127
        );
    }

    #[test]
    fn a_reason_to_stop_runs_the_stop_once_and_the_run_ends_with_75() {
        let checks = Cell::new(0);
        let stops = Cell::new(0);
        let started = Instant::now();
        let code = supervise_with_tick(
            &mut sh("exec sleep 30"),
            || false,
            || {
                checks.set(checks.get() + 1);
                (checks.get() >= 2).then_some("interrupted")
            },
            |child| {
                stops.set(stops.get() + 1);
                terminate(child);
            },
            FAST_TICK,
        );
        assert_eq!(code, STOPPED);
        assert_eq!(stops.get(), 1);
        assert_eq!(checks.get(), 2, "no check after the stop");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_child_that_ends_by_itself_after_a_stop_still_counts_as_stopped() {
        let code = supervise_with_tick(
            &mut sh("sleep 0.08; exit 0"),
            || false,
            || Some("target-mutants passed 80 GiB"),
            |_| {},
            FAST_TICK,
        );
        assert_eq!(code, STOPPED);
    }

    #[test]
    fn a_child_killed_by_the_terminals_ctrl_c_before_the_check_counts_as_stopped() {
        // The terminal's SIGINT reaches the child's group as well: the child dies of it while
        // the flag is set, before `check` ran in that tick.
        let stops = Cell::new(0);
        let code = supervise_with_tick(
            &mut sh("kill -INT $$"),
            || true,
            || None,
            |_| stops.set(stops.get() + 1),
            FAST_TICK,
        );
        assert_eq!(code, STOPPED);
        assert_eq!(stops.get(), 0, "the child is gone; nothing to stop");
    }

    #[test]
    fn a_signal_sets_the_flag_while_the_handler_is_installed() {
        let _guard = crate::SIGNAL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let signals = Signals::install();
        assert!(!signals.interrupted());
        // SAFETY: raise delivers SIGTERM to this thread; the handler only sets the flag.
        unsafe {
            libc::raise(libc::SIGTERM);
        }
        assert!(signals.interrupted());
        drop(signals);
        let signals = Signals::install();
        assert!(!signals.interrupted(), "a new watch starts clean");
    }
}
