//! The runner's side of its one window session (port of `e2e/gpui/controller.js` and
//! `controller-support.js`): it starts `gpui:control start` of this same binary, reads its
//! `READY` line, sends the session's commands and always stops it.
//!
//! The daemon is started with `--exit-with-stdin` and a standard input this process never
//! closes: when the runner dies, however it dies, the pipe closes, the daemon reads its end,
//! cleans up and exits 1 (ADR 0082, D11). Commands go to the daemon's Unix socket from this
//! process, through the client's own checks ([`client::request`]), one at a time.
//!
//! Every line is written with the write errors ignored: a closed standard output (a pager that
//! quit) must not end the runner before it stops its session.

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::context::Control;
use crate::{
    gpui_control::{client, daemon::EXIT_WITH_STDIN},
    process,
};

/// A cold build of the application can take many minutes.
pub const READY_TIMEOUT_MS: u64 = 45 * 60_000;
pub const STOP_TIMEOUT_MS: u64 = 90_000;
/// How long a session that has served READY gets to stop by itself after `stop`.
pub(super) const STOP_GRACE_MS: u64 = 5_000;
const POLL: Duration = Duration::from_millis(50);
/// The prefix of the lines of the session's own output.
const LABEL: &str = "gpui";

/// One line on standard output; a closed stream is ignored.
pub fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// One line on standard error; a closed stream is ignored.
pub fn say_err(line: &str) {
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{line}");
    let _ = err.flush();
}

/// A line of the daemon that the launcher reads.
#[derive(Debug, Clone, PartialEq)]
pub enum ControllerLine {
    /// `BUILD <id>; …`: the session's ID, before the build.
    Build(String),
    /// `READY {json}`: the session is ready; the value is the daemon's doctor answer.
    Ready(String, Value),
}

fn session_id(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The `READY` line of a daemon (`READY {json}` with a session ID) and the earlier `BUILD`
/// line with the session; `None` for any other line.
pub fn parse_controller_line(line: &str) -> Option<ControllerLine> {
    if let Some(rest) = line.strip_prefix("READY ") {
        let json = rest.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        let ready_form = json.starts_with('{')
            && json.ends_with('}')
            && !json.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
        if ready_form {
            let value: Value = serde_json::from_str(json).ok()?;
            let id = value.get("id").and_then(Value::as_str)?.to_owned();
            return session_id(&id).then_some(ControllerLine::Ready(id, value));
        }
    }
    let rest = line.strip_prefix("BUILD ")?;
    let id = rest.get(..32)?;
    (session_id(id) && rest[32..].starts_with(';')).then(|| ControllerLine::Build(id.to_owned()))
}

/// True once `settled()` says so, false when `ms` passed first; an error of `settled` ends
/// the wait with that error.
pub fn settles_within(
    settled: &mut dyn FnMut() -> Result<bool, String>,
    ms: u64,
) -> Result<bool, String> {
    let deadline = Instant::now() + Duration::from_millis(ms);
    loop {
        if settled()? {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(false);
        }
        thread::sleep(POLL.min(deadline - now));
    }
}

/// How a child ended, as Node names it: the code, or the signal's name.
fn ending(status: std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    if let Some(code) = status.code() {
        return code.to_string();
    }
    match status.signal() {
        Some(libc::SIGHUP) => "SIGHUP".to_owned(),
        Some(libc::SIGINT) => "SIGINT".to_owned(),
        Some(libc::SIGKILL) => "SIGKILL".to_owned(),
        Some(libc::SIGTERM) => "SIGTERM".to_owned(),
        Some(signal) => format!("signal {signal}"),
        None => "unknown".to_owned(),
    }
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The daemon process and its standard input, which stays open while the daemon runs.
struct Daemon {
    child: Child,
    _stdin: Option<ChildStdin>,
}

/// The one `start` process of a run and the commands of its session.
pub struct Controller {
    root: PathBuf,
    binary: PathBuf,
    start_arguments: Vec<String>,
    daemon: Mutex<Option<Daemon>>,
    pid: Mutex<Option<u32>>,
    /// The session's ID, set by the reader of the daemon's output (BUILD, then READY).
    id: Arc<Mutex<Option<String>>>,
    ready: AtomicBool,
    /// The outcome of the one stop; held while a stop runs, so a second caller waits for it.
    stopped: Mutex<Option<Result<(), String>>>,
    stop_grace_ms: u64,
}

impl Controller {
    /// A controller that will start `binary gpui:control start --exit-with-stdin <arguments>`
    /// in `root`.
    pub fn new(root: &Path, binary: &Path, start_arguments: Vec<String>) -> Self {
        Self {
            root: root.to_path_buf(),
            binary: binary.to_path_buf(),
            start_arguments,
            daemon: Mutex::new(None),
            pid: Mutex::new(None),
            id: Arc::new(Mutex::new(None)),
            ready: AtomicBool::new(false),
            stopped: Mutex::new(None),
            stop_grace_ms: STOP_GRACE_MS,
        }
    }

    #[cfg(test)]
    pub(super) fn with_stop_grace_ms(mut self, ms: u64) -> Self {
        self.stop_grace_ms = ms;
        self
    }

    /// Whether the daemon has ended (and is collected); a daemon never started counts as ended.
    fn gone(&self) -> Result<bool, String> {
        match guard(&self.daemon).as_mut() {
            None => Ok(true),
            Some(daemon) => daemon
                .child
                .try_wait()
                .map(|status| status.is_some())
                .map_err(|error| format!("cannot wait for the {LABEL} controller: {error}")),
        }
    }

    /// How the daemon ended, once it has.
    fn exit(&self) -> Option<String> {
        guard(&self.daemon)
            .as_mut()
            .and_then(|daemon| daemon.child.try_wait().ok().flatten())
            .map(ending)
    }

    /// SIGTERM to the daemon only (never anything by name), unless it has ended: under the
    /// lock of the child, so a collected PID is never signalled.
    fn terminate(&self) {
        if let Some(daemon) = guard(&self.daemon).as_mut() {
            if matches!(daemon.child.try_wait(), Ok(None)) {
                if let Ok(pid) = libc::pid_t::try_from(daemon.child.id()) {
                    // SAFETY: a signal to the child this controller started and has not collected.
                    unsafe {
                        libc::kill(pid, libc::SIGTERM);
                    }
                }
            }
        }
    }

    /// Starts the daemon and waits for its `READY` line: the daemon's doctor answer, with the
    /// session's `evidence` folder. The daemon's other lines are printed as `[gpui] <line>`.
    pub fn start(&self) -> Result<Value, String> {
        let mut command = process::command(&self.root, &self.binary);
        command
            .arg("gpui:control")
            .arg("start")
            .arg(EXIT_WITH_STDIN)
            .args(&self.start_arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (stdout, stderr) = {
            let mut slot = guard(&self.daemon);
            let mut child = command
                .spawn()
                .map_err(|error| format!("{LABEL} start ended before READY ({error}): "))?;
            *guard(&self.pid) = Some(child.id());
            let stdout = child.stdout.take();
            let stderr = child.stderr.take();
            let stdin = child.stdin.take();
            *slot = Some(Daemon {
                child,
                _stdin: stdin,
            });
            (stdout, stderr)
        };
        let errors = Arc::new(Mutex::new(Vec::<String>::new()));
        let stderr_reader = stderr.map(|stream| {
            let errors = Arc::clone(&errors);
            thread::spawn(move || {
                for line in lines(stream) {
                    say(&format!("[{LABEL}] {line}"));
                    guard(&errors).push(line);
                }
            })
        });
        let (ready_tx, ready_rx) = mpsc::channel::<Value>();
        if let Some(stream) = stdout {
            let id = Arc::clone(&self.id);
            thread::spawn(move || {
                for line in lines(stream) {
                    match parse_controller_line(&line) {
                        Some(ControllerLine::Ready(ready_id, value)) => {
                            *guard(&id) = Some(ready_id.clone());
                            say(&format!("[{LABEL}] READY {ready_id}"));
                            let _ = ready_tx.send(value);
                        }
                        Some(ControllerLine::Build(build_id)) => {
                            *guard(&id) = Some(build_id);
                            say(&format!("[{LABEL}] {line}"));
                        }
                        None => say(&format!("[{LABEL}] {line}")),
                    }
                }
            });
        }
        let deadline = Instant::now() + Duration::from_millis(READY_TIMEOUT_MS);
        loop {
            if let Ok(value) = ready_rx.recv_timeout(POLL) {
                self.ready.store(true, Ordering::SeqCst);
                return Ok(value);
            }
            if let Some(ending) = self.exit() {
                // The last lines of standard error, once its reader has them.
                if let Some(reader) = &stderr_reader {
                    let _ = settles_within(&mut || Ok(reader.is_finished()), 1_000);
                }
                if let Ok(value) = ready_rx.try_recv() {
                    self.ready.store(true, Ordering::SeqCst);
                    return Ok(value);
                }
                let errors = guard(&errors);
                let last = &errors[errors.len().saturating_sub(5)..];
                return Err(format!(
                    "{LABEL} start ended before READY ({ending}): {}",
                    last.join(" | ")
                ));
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "{LABEL} did not become ready in {READY_TIMEOUT_MS} ms"
                ));
            }
        }
    }

    /// One command of the session, in this process over the daemon's socket.
    pub fn command(&self, name: &str, args: &[String]) -> Result<Value, String> {
        let id = guard(&self.id).clone().unwrap_or_default();
        let mut rest = vec![id];
        rest.extend(args.iter().cloned());
        client::request(&self.root, name, &rest).map_err(|detail| {
            format!("{LABEL} {name} {} failed: {detail}", args.join(" "))
                .trim()
                .to_owned()
        })
    }

    /// Always ends the session: the `stop` command once the daemon serves it, otherwise the
    /// signal its handlers turn into the same cleanup. Idempotent: a second call waits for the
    /// first and returns its outcome.
    pub fn stop(&self) -> Result<(), String> {
        let mut stopped = guard(&self.stopped);
        if let Some(result) = stopped.as_ref() {
            return result.clone();
        }
        let result = self.stop_once();
        *stopped = Some(result.clone());
        result
    }

    fn stop_once(&self) -> Result<(), String> {
        if guard(&self.daemon).is_none() {
            return Ok(());
        }
        let ready = self.ready.load(Ordering::SeqCst);
        if !self.gone()? && ready {
            if let Err(error) = self.command("stop", &[]) {
                say(&format!("[{LABEL}] {error}"));
            }
        }
        let grace = if ready { self.stop_grace_ms } else { 0 };
        if !self.gone()? && !settles_within(&mut || self.gone(), grace)? {
            self.terminate();
        }
        if !settles_within(&mut || self.gone(), STOP_TIMEOUT_MS)? {
            let pid = guard(&self.pid).map_or_else(String::new, |pid| pid.to_string());
            return Err(format!(
                "{LABEL} controller {pid} did not stop within {STOP_TIMEOUT_MS} ms; inspect its lock and session before any manual recovery."
            ));
        }
        Ok(())
    }
}

/// The session's commands for the steps.
pub struct Session<'c>(pub &'c Controller);

impl Control for Session<'_> {
    fn command(&mut self, name: &str, args: &[String]) -> Result<Value, String> {
        self.0.command(name, args)
    }
}

/// The exit code of the runner after each signal it stops its session on.
pub const SIGNAL_EXIT_CODES: [(libc::c_int, &str, u8); 3] = [
    (libc::SIGHUP, "SIGHUP", 129),
    (libc::SIGINT, "SIGINT", 130),
    (libc::SIGTERM, "SIGTERM", 143),
];

static SIGNAL_PIPE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(signal: libc::c_int) {
    // The first signal is the only one handled (the JavaScript's `process.once`): the next one
    // of the three ends the runner with the default action, even while the stop of the first
    // is stuck. The daemon still cleans up when its standard input ends with this process.
    for (each, _, _) in SIGNAL_EXIT_CODES {
        // SAFETY: sigaction is async-signal-safe; a zeroed action is SIG_DFL with no flags.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = libc::SIG_DFL;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(each, &action, std::ptr::null_mut());
        }
    }
    let fd = SIGNAL_PIPE.load(Ordering::SeqCst);
    if fd >= 0 {
        let byte = u8::try_from(signal).unwrap_or(0);
        // SAFETY: write is async-signal-safe; one byte from the stack.
        unsafe {
            libc::write(fd, (&byte as *const u8).cast(), 1);
        }
    }
}

/// Calls `handler(name, code)` on a thread of its own for the first of SIGHUP, SIGINT and
/// SIGTERM; that signal restores the default action of all three, so a second one ends the
/// process. A handler, not a blocked mask: a mask would be inherited through exec by the
/// daemon, a handler is reset to the default there.
pub fn on_signals(handler: impl FnOnce(&'static str, u8) + Send + 'static) {
    let mut fds = [0; 2];
    // SAFETY: pipe2 fills the two descriptors of the array.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return;
    }
    SIGNAL_PIPE.store(fds[1], Ordering::SeqCst);
    for (signal, _, _) in SIGNAL_EXIT_CODES {
        // SAFETY: a zeroed sigaction filled with a handler that only writes to the pipe.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
    let read_end = fds[0];
    thread::spawn(move || {
        let mut byte = 0_u8;
        loop {
            // SAFETY: a one-byte read into a local buffer from the pipe this thread owns.
            let read = unsafe { libc::read(read_end, (&mut byte as *mut u8).cast(), 1) };
            if read == 1 {
                if let Some((_, name, code)) = SIGNAL_EXIT_CODES
                    .iter()
                    .find(|(signal, _, _)| *signal == libc::c_int::from(byte))
                {
                    handler(name, *code);
                    return;
                }
            } else if read == 0 {
                return;
            }
        }
    });
}

/// The lines of a stream, decoded lossily, without their line ends, until its end.
fn lines(stream: impl std::io::Read) -> impl Iterator<Item = String> {
    let mut reader = BufReader::new(stream);
    std::iter::from_fn(move || {
        let mut bytes = Vec::new();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                if bytes.ends_with(b"\n") {
                    bytes.pop();
                    if bytes.ends_with(b"\r") {
                        bytes.pop();
                    }
                }
                Some(String::from_utf8_lossy(&bytes).into_owned())
            }
        }
    })
}
