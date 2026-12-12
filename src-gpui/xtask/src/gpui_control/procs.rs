//! The process groups the driver owns (port of `liveGroupMembers`, `stopOwnedGroup` and the
//! `children` of `gpui-control.js`). Every long-lived child (Xvfb, the application, a build)
//! gets a process group of its own, so the driver can stop it together with its helpers and
//! never touches a process that is not its own: signals go to `-pgid`, never to a name.

use std::{
    fs, io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use super::queue::SESSION_STOPPING;
use crate::fsx;

/// Checks whether a single `/proc/<pid>/stat` entry is alive (not a zombie) and belongs to
/// process group `group`.
fn pid_alive_in_group(proc_root: &Path, pid: u32, group: u32) -> io::Result<bool> {
    let stat = match fs::read(proc_root.join(pid.to_string()).join("stat")) {
        Ok(stat) => String::from_utf8_lossy(&stat).into_owned(),
        Err(error) if is_gone(&error) => return Ok(false),
        Err(error) => return Err(error),
    };
    let Some(close) = stat.rfind(')') else {
        return Ok(false);
    };
    let fields: Vec<&str> = stat.get(close + 2..).unwrap_or("").split(' ').collect();
    let alive = fields.first().is_some_and(|state| *state != "Z");
    let pgrp = fields.get(2).and_then(|field| field.parse::<u32>().ok());
    Ok(alive && pgrp == Some(group))
}

/// Whether process group `group` has at least one live member: checks the group leader `leader`
/// in O(1) first, and falls back to scanning `proc_root` if the leader is gone or moved.
pub fn is_group_alive(proc_root: &Path, leader: u32, group: u32) -> io::Result<bool> {
    if pid_alive_in_group(proc_root, leader, group)? {
        return Ok(true);
    }
    Ok(!live_group_members(proc_root, group)?.is_empty())
}

/// The processes of group `group` that live: not zombies (they cannot touch files, and their
/// parent reaps them). `proc_root` is `/proc` (a parameter for the tests).
pub fn live_group_members(proc_root: &Path, group: u32) -> io::Result<Vec<u32>> {
    let mut members = Vec::new();
    for entry in fs::read_dir(proc_root)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let stat = match fs::read(proc_root.join(&name).join("stat")) {
            Ok(stat) => String::from_utf8_lossy(&stat).into_owned(),
            Err(error) if is_gone(&error) => continue,
            Err(error) => return Err(error),
        };
        // The fields after the command name, which is in parentheses and may hold anything.
        let Some(close) = stat.rfind(')') else {
            continue;
        };
        let fields: Vec<&str> = stat.get(close + 2..).unwrap_or("").split(' ').collect();
        let alive = fields.first().is_some_and(|state| *state != "Z");
        let pgrp = fields.get(2).and_then(|field| field.parse::<u32>().ok());
        if alive && pgrp == Some(group) {
            if let Ok(pid) = name.parse() {
                members.push(pid);
            }
        }
    }
    members.sort_unstable();
    Ok(members)
}

fn is_gone(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ESRCH))
}

/// Stops the process group `group`: SIGTERM, then SIGKILL, each followed by up to `attempts`
/// looks every `interval` for a group with no live member. A group that is gone is no error,
/// so stopping twice is fine.
pub fn stop_group(
    proc_root: &Path,
    group: u32,
    attempts: u32,
    interval: Duration,
) -> Result<(), String> {
    stop_group_with(proc_root, group, attempts, interval, &kill_group)
}

/// Signals every process of group `group`. Only a group this driver created is ever named.
fn kill_group(group: u32, signal: i32) -> io::Result<()> {
    // SAFETY: kill takes two integers; the negative pid names the process group.
    let result = unsafe { libc::kill(-(group as libc::pid_t), signal) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// [`stop_group`] with the signal as a parameter, so a test can stop a group that only a fake
/// `/proc` knows without signalling anything.
fn stop_group_with(
    proc_root: &Path,
    group: u32,
    attempts: u32,
    interval: Duration,
    kill: &dyn Fn(u32, i32) -> io::Result<()>,
) -> Result<(), String> {
    // 0 and 1 are no group of a child: kill(-1) would signal every process of the user and
    // kill(0) the driver's own group. Neither is ever the pid of a child.
    if group <= 1 {
        return Ok(());
    }
    let live = || {
        live_group_members(proc_root, group)
            .map_err(|error| fsx::node_message(&error, "scandir", proc_root))
    };
    for signal in [libc::SIGTERM, libc::SIGKILL] {
        if live()?.is_empty() {
            return Ok(());
        }
        if let Err(error) = kill(group, signal) {
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(format!("kill {group}: {error}"));
            }
        }
        for _ in 0..attempts {
            if live()?.is_empty() {
                return Ok(());
            }
            thread::sleep(interval);
        }
    }
    Err(format!(
        "Owned process group {group} did not stop; preserving temporary data."
    ))
}

/// [`stop_group`] on the real `/proc` with the driver's own patience: 2,000 ms per signal
/// (200 looks, 10 ms apart).
pub fn stop_owned_group(group: u32) -> Result<(), String> {
    stop_group(Path::new("/proc"), group, 200, Duration::from_millis(10))
}

/// Why a process could not be started.
#[derive(Debug)]
pub enum SpawnError {
    /// The session is stopping or stopped; nothing was started.
    Stopping,
    Io(io::Error),
}

impl std::fmt::Display for SpawnError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopping => formatter.write_str(SESSION_STOPPING),
            Self::Io(error) => error.fmt(formatter),
        }
    }
}

/// How a child ended: its exit code, or the signal that ended it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildExit {
    Code(i32),
    Signal(i32),
}

impl std::fmt::Display for ChildExit {
    /// As Node's `code ?? signal` prints it: the code, or the name of the signal.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(code) => write!(formatter, "{code}"),
            Self::Signal(signal) => formatter.write_str(&signal_name(*signal)),
        }
    }
}

/// The name Node gives a signal (`SIGTERM`), or its number for one it rarely meets.
pub fn signal_name(signal: i32) -> String {
    let name = match signal {
        libc::SIGHUP => "SIGHUP",
        libc::SIGINT => "SIGINT",
        libc::SIGQUIT => "SIGQUIT",
        libc::SIGILL => "SIGILL",
        libc::SIGTRAP => "SIGTRAP",
        libc::SIGABRT => "SIGABRT",
        libc::SIGBUS => "SIGBUS",
        libc::SIGFPE => "SIGFPE",
        libc::SIGKILL => "SIGKILL",
        libc::SIGUSR1 => "SIGUSR1",
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGUSR2 => "SIGUSR2",
        libc::SIGPIPE => "SIGPIPE",
        libc::SIGALRM => "SIGALRM",
        libc::SIGTERM => "SIGTERM",
        _ => return signal.to_string(),
    };
    name.to_owned()
}

/// A child in a process group of its own.
///
/// Whether it has exited is read without collecting it ([`OwnedChild::exit`]): the pid of an
/// exited child that was not collected stays a zombie and cannot be reused, so the group of a
/// child that died by itself can still be stopped without signalling a stranger. The child is
/// collected after its group was stopped ([`OwnedChildren::retire`]) or by [`OwnedChild::wait`].
#[derive(Debug)]
pub struct OwnedChild {
    pub pid: u32,
    child: Mutex<Child>,
    /// Set once the child was collected: its pid may belong to another process from then on.
    collected: std::sync::atomic::AtomicBool,
}

impl OwnedChild {
    /// How the child ended, or `None` while it runs. Does not collect it.
    pub fn exit(&self) -> Option<ChildExit> {
        // SAFETY: waitid fills the zeroed siginfo_t it is given; WNOWAIT leaves the child
        // waitable and WNOHANG returns at once.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                self.pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if result != 0 {
            // Collected already (ECHILD): std keeps the status it collected.
            return self
                .child
                .lock()
                .ok()
                .and_then(|mut child| child.try_wait().ok().flatten())
                .map(|status| {
                    use std::os::unix::process::ExitStatusExt;
                    status.code().map_or_else(
                        || ChildExit::Signal(status.signal().unwrap_or(0)),
                        ChildExit::Code,
                    )
                });
        }
        // SAFETY: the fields of a siginfo_t that waitid filled for an exited child.
        let (pid, status) = unsafe { (info.si_pid(), info.si_status()) };
        if pid == 0 {
            return None;
        }
        Some(if info.si_code == libc::CLD_EXITED {
            ChildExit::Code(status)
        } else {
            ChildExit::Signal(status)
        })
    }

    /// Whether the child has exited. Does not collect it.
    pub fn exited(&self) -> bool {
        self.exit().is_some()
    }

    /// Waits until the child has exited, without collecting it, and says how it ended.
    pub fn wait_exit(&self) -> ChildExit {
        if let Some(exit) = self.exit() {
            return exit;
        }
        // SAFETY: SYS_pidfd_open returns a pollable fd that becomes readable when `self.pid`
        // exits without reaping it.
        let fd =
            unsafe { libc::syscall(libc::SYS_pidfd_open, self.pid as libc::pid_t, 0_u32) as i32 };
        if fd >= 0 {
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            loop {
                if let Some(exit) = self.exit() {
                    // SAFETY: `fd` is open.
                    unsafe {
                        libc::close(fd);
                    }
                    return exit;
                }
                // SAFETY: `pfd` points to a valid pollfd of length 1.
                let rc = unsafe { libc::poll(&mut pfd, 1, 100) };
                if rc < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
            }
        }
        loop {
            if let Some(exit) = self.exit() {
                return exit;
            }
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Takes the stdout pipe of the child, if it was piped.
    pub fn take_stdout(&self) -> Option<std::process::ChildStdout> {
        self.child
            .lock()
            .ok()
            .and_then(|mut child| child.stdout.take())
    }

    /// Takes the stdin pipe of the child, if it was piped.
    pub fn take_stdin(&self) -> Option<std::process::ChildStdin> {
        self.child
            .lock()
            .ok()
            .and_then(|mut child| child.stdin.take())
    }

    /// Waits for the child to exit and collects it. The lock of the child is taken only for
    /// the collection, so other threads can ask [`OwnedChild::exit`] or take its pipes while
    /// this one waits.
    pub fn wait(&self) -> io::Result<std::process::ExitStatus> {
        self.wait_exit();
        let status = self
            .child
            .lock()
            .map_err(|_| io::Error::other("the child lock is poisoned"))?
            .wait();
        self.collected
            .store(true, std::sync::atomic::Ordering::SeqCst);
        status
    }
}

#[derive(Debug, Default)]
struct Owned {
    stopping: bool,
    children: Vec<Arc<OwnedChild>>,
}

/// The children of a session. Checking that the session is not stopping, starting the
/// process and adding it to the list happen under one lock, so a process can never start
/// after the cleanup took the list: an interrupted start does not leave a second Xvfb behind.
#[derive(Debug, Default)]
pub struct OwnedChildren {
    inner: Mutex<Owned>,
}

impl OwnedChildren {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts `command` in a process group of its own, unless the session is stopping.
    pub fn spawn(&self, command: &mut Command) -> Result<Arc<OwnedChild>, SpawnError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| SpawnError::Io(io::Error::other("the children lock is poisoned")))?;
        if inner.stopping {
            return Err(SpawnError::Stopping);
        }
        command.process_group(0);
        let child = command.spawn().map_err(SpawnError::Io)?;
        let owned = Arc::new(OwnedChild {
            pid: child.id(),
            child: Mutex::new(child),
            collected: std::sync::atomic::AtomicBool::new(false),
        });
        inner.children.push(Arc::clone(&owned));
        Ok(owned)
    }

    /// Whether the session has begun to stop.
    pub fn is_stopping(&self) -> bool {
        self.inner.lock().map_or(true, |inner| inner.stopping)
    }

    /// Marks the session as stopping, so nothing starts any more, and hands over the
    /// children that still run, the last started first: the order they are stopped in.
    pub fn begin_stopping(&self) -> Vec<Arc<OwnedChild>> {
        let mut inner = match self.inner.lock() {
            Ok(inner) => inner,
            Err(poisoned) => poisoned.into_inner(),
        };
        inner.stopping = true;
        let mut children = inner.children.clone();
        children.reverse();
        children
    }

    /// Stops the process group of `child`, collects the child and forgets it. A group that does
    /// not stop stays listed, so the cleanup can say so and be tried again. The child is
    /// collected only after its group was stopped: until then its pid cannot be reused, so the
    /// signal never reaches a process that took the number over.
    pub fn retire(&self, child: &Arc<OwnedChild>) -> Result<(), String> {
        // A child collected before (OwnedChild::wait) may have handed its pid on: never signal
        // that number again.
        if !child.collected.load(std::sync::atomic::Ordering::SeqCst) {
            stop_owned_group(child.pid)?;
        }
        let _ = child.wait();
        self.forget(child);
        Ok(())
    }

    /// Forgets `child` without stopping it (a child that has already exited).
    pub fn forget(&self, child: &Arc<OwnedChild>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.children.retain(|owned| !Arc::ptr_eq(owned, child));
        }
    }

    /// The number of children that are still listed.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.inner.lock().map_or(0, |inner| inner.children.len())
    }
}

#[cfg(test)]
mod tests;
