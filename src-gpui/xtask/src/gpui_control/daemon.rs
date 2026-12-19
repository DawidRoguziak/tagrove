//! The daemon of a window session: `cargo xtask gpui:control start` (port of `start` of
//! `e2e/gpui/gpui-control.js`). It checks the identity of the E2E build, takes the checkout
//! lock, builds the E2E binary, starts a private Xvfb and the application on it with scratch
//! XDG directories, and then serves the commands of the client on a Unix socket until `stop`,
//! a signal, the end of its launcher's standard input (`--exit-with-stdin`) or the end of its
//! Xvfb. Every way out goes through the same cleanup: the owned process groups are stopped, the
//! owned scratch root is removed, the manifest says `stopped` and the lock is given back. A
//! group that does not stop keeps the scratch root and the lock for a person to inspect.
//!
//! Long-lived children (Xvfb, the application) and the build run in process groups of their
//! own ([`OwnedChildren`]); short X tools run through the guarded [`XTool`] with timeouts.
//! The application starts only through [`launch::spawn_application`] with the permit of
//! [`launch::begin_launch`]. Commands run one at a time ([`CommandQueue`]); `stop` runs at once.

use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Map, Value};

use super::{
    args::{
        parse_start_arguments, restart_timeout, validate_request, validate_socket_path,
        Request as ClientRequest, StartOptions, INPUT_COMMANDS,
    },
    capture,
    dialog::{dialog_answer, parse_dialog},
    env::{assert_input_display, session_environment, Invoking},
    identity::{
        assert_baked_identifier, assert_window_identity, parse_window_properties,
        validate_gpui_identity, Identity, WindowProperties, EXPECTED_IDENTIFIER,
        EXPECTED_WINDOW_TITLE,
    },
    input::{
        expand_targets, input_budget_ms, parse_input, parse_target_name, parse_window_id,
        parse_xdotool_version, release_arguments, target_center, target_names,
        window_focus_arguments, window_search_arguments, xdotool_arguments, Action, Point,
    },
    launch::{begin_launch, spawn_application},
    lock::{acquire_lock, release_lock, Lock, LockOwner, GPUI_CONTROL_LOCK},
    probe_channel::{Request, PROBE_PROTOCOL},
    procs::{is_group_alive, OwnedChild, OwnedChildren, SpawnError},
    queue::{CommandQueue, SESSION_STOPPING},
    scratch::{
        profile_directory, real_tmpdir, remove_owned_scratch, reset_scenario_state, SCRATCH_PREFIX,
    },
    settle::{launch_times, ImageInfo, LaunchMarks, SettleTracker},
    surface::{Surface, Utf8Stream},
    tool::{self, error_code},
    utf16_len,
    wait::{parse_wait, require_idle, wait_for_fact, Wait},
    xtool::{XTool, TOOL_TIMEOUT_MS},
    xvfb::{choose_display_number, display_is_taken},
    Env, SystemClock,
};
use crate::{
    build_e2e, display,
    gpui_control::probe_channel::LineSplitter,
    process,
    scenarios::{
        load_catalogue, require_scenario, Scenario, POINTER_HOME, SCREEN_HEIGHT, SCREEN_WIDTH,
    },
    seed,
};

/// The hidden option of `start` for a launcher: the end of standard input stops the session
/// (it replaces the IPC channel of the JavaScript launcher; ADR 0082, D11).
pub const EXIT_WITH_STDIN: &str = "--exit-with-stdin";
/// Above the longest command: an idle wait of two minutes after an input.
pub const SOCKET_TIMEOUT_MS: u64 = 180_000;
const WINDOW_TIMEOUT_MS: u64 = 30_000;
const WINDOW_POLL_MS: u64 = 15;
const SETTLE_TIMEOUT_MS: u64 = 20_000;
const SETTLE_INTERVAL_MS: u64 = 25;
const XVFB_READY_TIMEOUT_MS: u64 = 15_000;
/// Cap Mesa llvmpipe rasterizer threads when unset so software EGL keeps enough threads to
/// stay under GPUI's 16 ms Xvfb frame tick without spawning one thread per core on large hosts.
const MAX_DEFAULT_LP_NUM_THREADS: usize = 8;
const XVFB_ATTEMPTS: usize = 10;
/// The most a client may write before its line ends (JavaScript characters).
const REQUEST_MAX: usize = 16_000;
/// The end of `process.log` that `logs` returns (JavaScript characters).
const LOG_TAIL: usize = 24_000;
const PROBE_FLAG: &str = "--control";

/// Wall-clock milliseconds since the epoch (`Date.now()`).
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// `new Date().toISOString()`: `2026-12-06T13:00:00.000Z`.
pub fn iso_time(ms: u64) -> String {
    let seconds = ms / 1000;
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let rest = seconds % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        ms % 1000
    )
}

/// Sixteen random bytes as 32 hexadecimal digits (`randomBytes(16).toString("hex")`).
fn random_hex() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .map_err(|error| format!("cannot read /dev/urandom: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `fs.mkdtemp(prefix)`: a new directory, mode 0700, named `prefix` and six random characters.
fn make_temporary_directory(prefix: &Path) -> Result<PathBuf, String> {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    for _ in 0..100 {
        let random = random_hex()?;
        let suffix: String = random
            .as_bytes()
            .chunks(2)
            .take(6)
            .map(|pair| {
                let value =
                    u8::from_str_radix(std::str::from_utf8(pair).unwrap_or("0"), 16).unwrap_or(0);
                char::from(LETTERS[usize::from(value) % LETTERS.len()])
            })
            .collect();
        let mut name = prefix.as_os_str().to_owned();
        name.push(suffix);
        let path = PathBuf::from(name);
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(crate::fsx::node_message(&error, "mkdtemp", &path)),
        }
    }
    Err(format!("mkdtemp {}: no free name", prefix.display()))
}

/// The last `count` UTF-16 units of `text` (`text.slice(-count)`), cut at a character.
pub fn tail_utf16(text: &str, count: usize) -> &str {
    let mut units = 0;
    for (index, character) in text.char_indices().rev() {
        units += character.len_utf16();
        if units > count {
            return &text[index + character.len_utf8()..];
        }
    }
    text
}

fn string(value: impl Into<String>) -> Value {
    Value::String(value.into())
}

fn path_value(path: &Path) -> Value {
    string(path.to_string_lossy())
}

/// Who ends the process. The first caller of [`ExitGate::claim`] ends it; everyone after it
/// waits for that end, so a stop, a signal and the end of the launcher never race each other to
/// different exit codes.
#[derive(Default)]
struct ExitGate {
    claimed: AtomicBool,
}

impl ExitGate {
    fn claim(&self) -> bool {
        self.claimed
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
}

/// Parks the thread for good: another thread ends the process.
fn wait_for_exit() -> ! {
    loop {
        thread::park();
    }
}

/// What the commands change: the running application and its surface, the X window that takes
/// the input and whether it was made the active one since it opened, and the counters of the
/// evidence files.
#[derive(Default)]
struct Work {
    app: Option<Arc<OwnedChild>>,
    surface: Option<Arc<Surface>>,
    window_id: Option<String>,
    activated: bool,
    sequence: u32,
    launches: u32,
    app_env: Option<Env>,
}

/// One session.
struct Daemon {
    root: PathBuf,
    id: String,
    evidence: PathBuf,
    lock_path: PathBuf,
    lock: Mutex<Option<Lock>>,
    options: StartOptions,
    binary: PathBuf,
    catalogue: BTreeMap<String, Scenario>,
    children: OwnedChildren,
    manifest: Arc<Mutex<Map<String, Value>>>,
    scratch: Mutex<Option<PathBuf>>,
    display: Mutex<Option<Arc<OwnedChild>>>,
    work: Mutex<Work>,
    cleanup: Mutex<Option<Result<(), String>>>,
    gate: ExitGate,
    xtool: XTool,
    queue: Mutex<Option<CommandQueue>>,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// `cargo xtask gpui:control start [options]`: returns only when the session could not start
/// (its exit code); a session that started ends the process itself.
pub fn start(root: &Path, args: &[String]) -> u8 {
    let mut args = args.to_vec();
    let exit_with_stdin = match args.iter().position(|arg| arg == EXIT_WITH_STDIN) {
        Some(index) => {
            args.remove(index);
            true
        }
        None => false,
    };
    match prepare(root, &args) {
        Ok(daemon) => daemon.run(exit_with_stdin),
        Err(message) => {
            say_err(&format!("error: {message}"));
            1
        }
    }
}

/// One line on standard output. A launcher that died has closed the pipe: the write fails and
/// is ignored, where `println!` would panic (Rust ignores SIGPIPE) and end the process in the
/// middle of the cleanup of another thread.
fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// One line on standard error, as [`say`]: a closed pipe is ignored.
fn say_err(line: &str) {
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{line}");
    let _ = err.flush();
}

/// Everything `start` checks before the lock: the arguments, the identity of the build and the
/// scenario. A refusal here leaves nothing behind.
fn prepare(root: &Path, args: &[String]) -> Result<Arc<Daemon>, String> {
    let options = parse_start_arguments(args)?;
    let binary = build_e2e::binary(root, options.release);
    let target_dir = build_e2e::target_dir(root);
    build_e2e::validate(
        build_e2e::E2E_IDENTIFIER,
        &build_e2e::profile_source(root)?,
        &target_dir,
        &root.join("src-gpui/target"),
    )?;
    validate_gpui_identity(
        &Identity {
            identifier: Some(build_e2e::E2E_IDENTIFIER),
            window_title: Some(build_e2e::E2E_WINDOW_TITLE),
            target_dir: Some(&target_dir),
            binary_path: Some(&binary),
        },
        root,
        options.release,
    )?;
    let catalogue = load_catalogue()?;
    if let Some(scenario) = &options.scenario {
        require_scenario(&catalogue, scenario)?;
    }
    let evidence_root = root.join("artifacts/gpui-control");
    fs::create_dir_all(&evidence_root)
        .map_err(|error| crate::fsx::node_message(&error, "mkdir", &evidence_root))?;
    let id = random_hex()?;
    let lock_path = root.join(GPUI_CONTROL_LOCK);
    let lock = acquire_lock(
        &lock_path,
        &LockOwner {
            id: id.clone(),
            pid: std::process::id(),
        },
    )?;
    let manifest = Arc::new(Mutex::new(Map::new()));
    let search_path =
        std::env::var("PATH").unwrap_or_else(|_| super::env::DEFAULT_SEARCH_PATH.to_owned());
    let xtool = {
        let manifest = Arc::clone(&manifest);
        XTool::new(
            move || Value::Object(guard(&manifest).clone()),
            &search_path,
            |env| {
                // SAFETY: getuid has no failure mode.
                let uid = unsafe { libc::getuid() };
                display::assert_private_display(env, Path::new("/proc"), Some(uid))
            },
            tool::execute_tool,
            TOOL_TIMEOUT_MS,
        )
    };
    let daemon = Arc::new(Daemon {
        root: root.to_path_buf(),
        evidence: evidence_root.join(&id),
        id,
        lock_path,
        lock: Mutex::new(Some(lock)),
        options,
        binary,
        catalogue,
        children: OwnedChildren::new(),
        manifest,
        scratch: Mutex::new(None),
        display: Mutex::new(None),
        work: Mutex::new(Work::default()),
        cleanup: Mutex::new(None),
        gate: ExitGate::default(),
        xtool,
        queue: Mutex::new(None),
    });
    Ok(daemon)
}

impl Daemon {
    /// The session after the lock: signals, the startup, the socket, then serving until
    /// something ends the process.
    fn run(self: Arc<Self>, exit_with_stdin: bool) -> u8 {
        install_signal_handlers(&self);
        if exit_with_stdin {
            let daemon = Arc::clone(&self);
            thread::spawn(move || {
                let mut sink = [0_u8; 4096];
                let mut stdin = std::io::stdin().lock();
                loop {
                    match stdin.read(&mut sink) {
                        Ok(0) => break,
                        Ok(_) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                // The launcher is gone: stop instead of leaving the display, the application
                // and the lock behind.
                daemon.exit_after_cleanup(1);
            });
        }
        let daemon = self;
        match daemon.startup() {
            Ok(ready) => {
                say(&format!("READY {ready}"));
                wait_for_exit()
            }
            Err(error) => {
                guard(&daemon.manifest).insert("failure".to_owned(), string(error.clone()));
                let _ = daemon.record(json!({"phase": "startup", "error": error.clone()}));
                if !daemon.gate.claim() {
                    // A signal or the launcher ends the session: its code wins, and this thread
                    // writes nothing (the launcher's pipes may be gone).
                    wait_for_exit()
                }
                say_err(&format!("Startup failed: {error}"));
                if let Err(failure) = daemon.cleanup() {
                    say_err(&format!("error: {failure}"));
                }
                say_err(&format!("error: {error}"));
                1
            }
        }
    }

    /// Ends the process after the cleanup: `code`, or 1 when the cleanup failed. Only the
    /// first caller ends it; a later one waits for that.
    fn exit_after_cleanup(&self, code: i32) -> ! {
        if !self.gate.claim() {
            wait_for_exit()
        }
        match self.cleanup() {
            Ok(()) => std::process::exit(code),
            Err(error) => {
                say_err(&format!("error: {error}"));
                std::process::exit(1)
            }
        }
    }

    fn scratch(&self) -> Result<PathBuf, String> {
        guard(&self.scratch)
            .clone()
            .ok_or_else(|| "The session has no scratch root.".to_owned())
    }

    fn manifest_value(&self) -> Value {
        Value::Object(guard(&self.manifest).clone())
    }

    fn set_manifest(&self, key: &str, value: Value) {
        guard(&self.manifest).insert(key.to_owned(), value);
    }

    /// Writes `session.json` (the whole manifest, indented by two, as `JSON.stringify`).
    fn save_manifest(&self) -> Result<(), String> {
        let text = {
            let manifest = guard(&self.manifest);
            serde_json::to_string_pretty(&*manifest).map_err(|error| error.to_string())?
        };
        let file = self.evidence.join("session.json");
        fs::write(&file, text).map_err(|error| crate::fsx::node_message(&error, "open", &file))
    }

    /// One line of `actions.jsonl`: the time, then `value`'s members.
    fn record(&self, value: Value) -> Result<(), String> {
        let mut line = Map::new();
        line.insert("time".to_owned(), string(iso_time(now_ms())));
        if let Value::Object(members) = value {
            line.extend(members);
        }
        let file = self.evidence.join("actions.jsonl");
        let mut output = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .map_err(|error| crate::fsx::node_message(&error, "open", &file))?;
        writeln!(output, "{}", Value::Object(line))
            .map_err(|error| crate::fsx::node_message(&error, "write", &file))
    }

    fn log_path(&self) -> PathBuf {
        self.evidence.join("process.log")
    }

    /// `process.log`, opened to append.
    fn log_file(&self) -> Result<File, String> {
        let file = self.log_path();
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .map_err(|error| crate::fsx::node_message(&error, "open", &file))
    }

    /// Starts `command` in a process group of its own, unless the session is stopping.
    fn spawn_owned(&self, program: &str, command: &mut Command) -> Result<Arc<OwnedChild>, String> {
        self.children.spawn(command).map_err(|error| match error {
            SpawnError::Stopping => SESSION_STOPPING.to_owned(),
            SpawnError::Io(error) => tool::spawn_message(program, &error),
        })
    }

    /// A command of the driver's own (`program` from the root, with the driver's environment),
    /// its output in `process.log`.
    fn owned_command(&self, program: impl AsRef<std::ffi::OsStr>) -> Result<Command, String> {
        let log = self.log_file()?;
        let mut command = process::command(&self.root, program);
        command
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|error| error.to_string())?)
            .stderr(log);
        Ok(command)
    }

    /// Runs a short command in a group of its own and retires it: it must exit 0.
    fn run_owned(&self, program: &str, args: &[String], shown: &str) -> Result<(), String> {
        let mut command = self.owned_command(program)?;
        command.args(args);
        let child = self.spawn_owned(program, &mut command)?;
        // Collected only by retire, after its group was stopped.
        let exit = child.wait_exit();
        self.children.retire(&child)?;
        if exit != super::procs::ChildExit::Code(0) {
            return Err(format!(
                "{shown} failed ({exit}); see {}/process.log",
                self.evidence.display()
            ));
        }
        Ok(())
    }

    /// Steps 8 to 19 of `start`: the evidence folder, the scratch root, the tools, the build, the
    /// display, the first launch and the socket. Returns the READY line's JSON.
    fn startup(self: &Arc<Self>) -> Result<String, String> {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&self.evidence)
            .map_err(|error| crate::fsx::node_message(&error, "mkdir", &self.evidence))?;
        let tmpdir = real_tmpdir()?;
        let scratch = make_temporary_directory(&tmpdir.join(SCRATCH_PREFIX))?;
        *guard(&self.scratch) = Some(scratch.clone());
        let owner = scratch.join("owner");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&owner)
            .and_then(|mut file| file.write_all(self.id.as_bytes()))
            .map_err(|error| crate::fsx::node_message(&error, "open", &owner))?;
        let socket = scratch.join("control.sock").to_string_lossy().into_owned();
        {
            let mut manifest = guard(&self.manifest);
            manifest.insert("id".to_owned(), string(&self.id));
            manifest.insert("pid".to_owned(), Value::from(std::process::id()));
            manifest.insert("status".to_owned(), string("starting"));
            manifest.insert("evidence".to_owned(), path_value(&self.evidence));
            manifest.insert("scratch".to_owned(), path_value(&scratch));
            manifest.insert("socket".to_owned(), string(validate_socket_path(&socket)?));
            manifest.insert(
                "appData".to_owned(),
                path_value(&profile_directory(&scratch, EXPECTED_IDENTIFIER)?),
            );
            manifest.insert("media".to_owned(), path_value(&scratch.join("media")));
            manifest.insert("scenario".to_owned(), Value::Null);
        }
        self.save_manifest()?;
        for directory in ["data", "config", "cache", "media"] {
            let path = scratch.join(directory);
            fs::create_dir(&path)
                .map_err(|error| crate::fsx::node_message(&error, "mkdir", &path))?;
        }
        let runtime = scratch.join("runtime");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&runtime)
            .map_err(|error| crate::fsx::node_message(&error, "mkdir", &runtime))?;
        // Fail before the build if a required executable is unavailable.
        let ffmpeg = std::env::var("FFMPEG_PATH").unwrap_or_else(|_| "ffmpeg".to_owned());
        for (program, args) in [
            ("Xvfb", "-help"),
            ("xauth", "-V"),
            ("xprop", "-version"),
            ("xdotool", "version"),
            ("import", "-version"),
            ("magick", "-version"),
            (ffmpeg.as_str(), "-version"),
        ] {
            self.run_owned(program, &[args.to_owned()], program)?;
        }
        say(&format!(
            "BUILD {}; output: {}/process.log",
            self.id,
            self.evidence.display()
        ));
        // The build of gpui:build:e2e, as this binary's own command in a group of its own.
        let xtask = crate::process::own_executable();
        let mut build_args = vec!["gpui:build:e2e".to_owned()];
        if self.options.release {
            build_args.push("--release".to_owned());
        }
        self.run_owned(
            &xtask.to_string_lossy(),
            &build_args,
            "cargo xtask gpui:build:e2e",
        )?;
        let baked = tool::exec(
            &self.binary.to_string_lossy(),
            &["--identifier".to_owned()],
            Some(&process::inherited_env()),
            None,
            Some(&self.root),
        )
        .map_err(|error| error.message)?;
        assert_baked_identifier(Some(&baked.stdout))?;

        let xvfb_help = tool::exec(
            "Xvfb",
            &["-help".to_owned()],
            Some(&process::inherited_env()),
            None,
            Some(&self.root),
        )
        .map_err(|error| error.message)?;
        let xvfb_has_crtcs =
            xvfb_help.stdout.contains("-crtcs") || xvfb_help.stderr.contains("-crtcs");
        let number = self.start_display(&scratch, xvfb_has_crtcs)?;
        self.set_manifest("display", string(format!(":{number}")));
        let display_pid = guard(&self.display).as_ref().map(|display| display.pid);
        self.set_manifest("displayPid", Value::from(display_pid));
        let app_env = session_environment(&app_base_env(), &self.manifest_value(), None)?;
        guard(&self.work).app_env = Some(app_env);
        self.save_manifest()?;
        let initial = match &self.options.scenario {
            Some(id) => Some(require_scenario(&self.catalogue, id)?),
            None => None,
        };
        {
            let mut work = guard(&self.work);
            self.launch(
                &mut work,
                initial.as_ref(),
                false,
                self.options.launch_timeout_ms,
            )?;
        }
        self.set_manifest("status", string("ready"));
        self.save_manifest()?;
        self.serve(&socket)?;
        self.monitor_display();
        let health = {
            let work = guard(&self.work);
            self.doctor(&work, true)?
        };
        Ok(Value::Object(health).to_string())
    }

    /// The private Xvfb on an explicit high display number, never the lowest free one (which
    /// can be :0 or :1). Another server that wins the race for a number makes it try the next.
    fn start_display(&self, scratch: &Path, xvfb_has_crtcs: bool) -> Result<String, String> {
        let xauthority = scratch.join("Xauthority");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&xauthority)
            .map_err(|error| crate::fsx::node_message(&error, "open", &xauthority))?;
        let cookie = random_hex()?;
        let mut tried = HashSet::new();
        loop {
            let candidate = choose_display_number(&display_is_taken, &tried)?;
            tried.insert(candidate);
            let name = format!(":{candidate}");
            self.run_owned(
                "xauth",
                &[
                    "-f".to_owned(),
                    xauthority.to_string_lossy().into_owned(),
                    "add".to_owned(),
                    name.clone(),
                    "MIT-MAGIC-COOKIE-1".to_owned(),
                    cookie.clone(),
                ],
                "xauth",
            )?;
            let log = self.log_file()?;
            let mut command = process::command(&self.root, "Xvfb");
            // -displayfd names the standard output: the number arrives on a pipe of our own
            // (the private-display proof reads argv[0], argv[1] and -auth only).
            let screen_spec = format!("{SCREEN_WIDTH}x{SCREEN_HEIGHT}x24");
            let crtc_spec = format!("1@{SCREEN_WIDTH}x{SCREEN_HEIGHT}");
            let mut xvfb_args: Vec<&str> = vec![
                name.as_str(),
                "-displayfd",
                "1",
                "-screen",
                "0",
                screen_spec.as_str(),
            ];
            if xvfb_has_crtcs {
                // Newer Xvfb initializes its default RandR CRTC at 1280x1024 even when
                // `-screen 0` is 1440x900, clamping pointer motion at x = 1279.
                xvfb_args.extend(["-crtcs", crtc_spec.as_str()]);
            }
            let xauthority_str = xauthority.to_string_lossy();
            xvfb_args.extend([
                "-nolisten",
                "tcp",
                "-auth",
                xauthority_str.as_ref(),
                "-noreset",
            ]);
            command
                .args(xvfb_args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(log);
            let xvfb = self.spawn_owned("Xvfb", &mut command)?;
            *guard(&self.display) = Some(Arc::clone(&xvfb));
            match wait_for_display_number(&xvfb, &self.children) {
                Ok(number) => return Ok(number),
                Err(error) => {
                    // An Xvfb that the cleanup stopped did not lose a display number, and one
                    // that runs and did not answer is no race: no retry.
                    if self.children.is_stopping() || xvfb.exit().is_none() {
                        return Err(error);
                    }
                    self.children.retire(&xvfb)?;
                    if tried.len() >= XVFB_ATTEMPTS {
                        return Err(error);
                    }
                }
            }
        }
    }

    /// Ends the session when its Xvfb is gone.
    fn monitor_display(self: &Arc<Self>) {
        let daemon = Arc::clone(self);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(1_000));
            if daemon.children.is_stopping() {
                return;
            }
            let gone = guard(&daemon.display)
                .as_ref()
                .is_none_or(|display| display.exited());
            if gone {
                daemon.exit_after_cleanup(1);
            }
        });
    }

    /// The cleanup, once: whatever calls it again gets the same result.
    fn cleanup(&self) -> Result<(), String> {
        let mut done = guard(&self.cleanup);
        if let Some(result) = done.as_ref() {
            return result.clone();
        }
        let result = self.cleanup_once();
        *done = Some(result.clone());
        result
    }

    fn cleanup_once(&self) -> Result<(), String> {
        let children = self.children.begin_stopping();
        let mut failures = Vec::new();
        for child in &children {
            if let Err(error) = self.children.retire(child) {
                failures.push(error);
            }
        }
        if !failures.is_empty() {
            return Err(failures.join("\n"));
        }
        if let Some(scratch) = guard(&self.scratch).clone() {
            let tmpdir = real_tmpdir()?;
            remove_owned_scratch(&tmpdir, &scratch, &self.id)?;
        }
        if !guard(&self.manifest).is_empty() {
            self.set_manifest("status", string("stopped"));
            self.save_manifest()?;
        }
        if let Some(lock) = guard(&self.lock).take() {
            release_lock(&self.lock_path, lock, &self.id)?;
        }
        Ok(())
    }

    fn alive(&self, child: Option<&Arc<OwnedChild>>) -> Result<bool, String> {
        let Some(child) = child else {
            return Ok(false);
        };
        if child.exited() {
            return Ok(false);
        }
        is_group_alive(Path::new("/proc"), child.pid, child.pid)
            .map_err(|error| crate::fsx::node_message(&error, "scandir", Path::new("/proc")))
    }

    fn display_string(&self) -> String {
        guard(&self.manifest)
            .get("display")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    /// The window of the application as xprop reports it; `None` while no window carries the
    /// title (xprop exits non-zero then).
    fn window_properties(&self) -> Result<Option<WindowProperties>, String> {
        let args: Vec<String> = [
            "-display",
            &self.display_string(),
            "-name",
            EXPECTED_WINDOW_TITLE,
            "WM_NAME",
            "_NET_WM_NAME",
            "WM_CLASS",
            "_NET_WM_PID",
        ]
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
        match self.xtool.run("xprop", &args, None) {
            Ok(output) => Ok(Some(parse_window_properties(&output.stdout))),
            Err(error) if error.exit_code.is_some() => Ok(None),
            Err(error) => Err(error.message),
        }
    }

    fn capture(&self, file: &Path) -> Result<ImageInfo, String> {
        let root = self.root.clone();
        capture::capture(
            &self.xtool,
            &move |file: &Path| {
                tool::exec(
                    "magick",
                    &[
                        "identify".to_owned(),
                        "-format".to_owned(),
                        "%# %w %h".to_owned(),
                        file.to_string_lossy().into_owned(),
                    ],
                    Some(&process::inherited_env()),
                    Some(TOOL_TIMEOUT_MS),
                    Some(&root),
                )
                .map(|output| output.stdout)
                .map_err(|error| error.message)
            },
            file,
        )
    }

    fn capture_settle(&self, file: &Path) -> Result<ImageInfo, String> {
        capture::capture_raw(&self.xtool, file)
    }

    fn data_dir(&self) -> Result<PathBuf, String> {
        profile_directory(&self.scratch()?, EXPECTED_IDENTIFIER)
    }

    /// The health of the session: the display, and with `application` the application, its
    /// window and its profile.
    fn doctor(&self, work: &Work, application: bool) -> Result<Map<String, Value>, String> {
        let display = guard(&self.display).clone();
        if !self.alive(display.as_ref())? {
            return Err("The owned Xvfb exited".to_owned());
        }
        let mut health = Map::new();
        health.insert("id".to_owned(), string(&self.id));
        health.insert("display".to_owned(), string(self.display_string()));
        health.insert("pid".to_owned(), Value::from(std::process::id()));
        health.insert(
            "displayPid".to_owned(),
            Value::from(display.as_ref().map(|display| display.pid)),
        );
        health.insert(
            "scenario".to_owned(),
            guard(&self.manifest)
                .get("scenario")
                .cloned()
                .unwrap_or(Value::Null),
        );
        health.insert("evidence".to_owned(), path_value(&self.evidence));
        if !application {
            return Ok(health);
        }
        if !self.alive(work.app.as_ref())? {
            return Err(format!(
                "The application is not running; see {}/process.log. restart or scenario <id> starts it again.",
                self.evidence.display()
            ));
        }
        let app_pid = work.app.as_ref().map_or(0, |app| app.pid);
        let Some(properties) = self.window_properties()? else {
            return Err(format!(
                "No window titled {EXPECTED_WINDOW_TITLE} on {}",
                self.display_string()
            ));
        };
        assert_window_identity(&properties, u64::from(app_pid))?;
        let data_dir = self.data_dir()?;
        if !data_dir.join("instance.lock").exists() {
            return Err(format!(
                "The application did not open its profile in {}",
                data_dir.display()
            ));
        }
        health.insert("state".to_owned(), string("ok"));
        health.insert("control".to_owned(), Value::from(PROBE_PROTOCOL));
        health.insert(
            "launch".to_owned(),
            guard(&self.manifest)
                .get("launch")
                .cloned()
                .unwrap_or(Value::Null),
        );
        health.insert("appPid".to_owned(), Value::from(app_pid));
        health.insert(
            "title".to_owned(),
            properties.title.map_or(Value::Null, Value::String),
        );
        health.insert(
            "windowClass".to_owned(),
            properties
                .wm_class
                .first()
                .cloned()
                .map_or(Value::Null, Value::String),
        );
        health.insert("dataDir".to_owned(), path_value(&data_dir));
        Ok(health)
    }

    /// Stops the application alone; the display, the profile and the media stay.
    fn stop_application(&self, work: &mut Work) -> Result<(), String> {
        let Some(app) = work.app.take() else {
            return Ok(());
        };
        if let Some(surface) = work.surface.take() {
            surface.close("The application was stopped.");
        }
        work.window_id = None;
        work.activated = false;
        self.children.retire(&app)
    }

    fn surface(&self, work: &Work) -> Result<Arc<Surface>, String> {
        work.surface.clone().ok_or_else(|| {
            format!(
                "The application is not running; see {}/process.log. restart or scenario <id> starts it again.",
                self.evidence.display()
            )
        })
    }

    /// Starts the application on a fresh profile and a freshly seeded media directory, then
    /// waits until its window carries the E2E identity and the display has stopped changing.
    /// Every launch begins with the pointer where a fresh display has it ([`begin_launch`]),
    /// whatever the launch before did with it.
    ///
    /// `keep` is the restart of a measurement: the profile and the media directory stay as they
    /// are, and the application starts in no scenario, as a user's second start does.
    fn launch(
        &self,
        work: &mut Work,
        scenario: Option<&Scenario>,
        keep: bool,
        idle_timeout_ms: u64,
    ) -> Result<(), String> {
        self.stop_application(work)?;
        let scratch = self.scratch()?;
        if !keep {
            let tmpdir = real_tmpdir()?;
            let (_, media) =
                reset_scenario_state(&tmpdir, &scratch, &self.id, EXPECTED_IDENTIFIER)?;
            seed::seed_media(
                &self.root,
                &media,
                scenario.map_or("empty", |scenario| scenario.seed.as_str()),
                Some(&scratch.join("seed-template")),
            )?;
        }
        // One frame log a launch, in the evidence folder; none unless the session asked.
        let frames = if self.options.frame_log {
            work.launches += 1;
            Some(
                self.evidence
                    .join(format!("frames-{:02}.log", work.launches)),
            )
        } else {
            None
        };
        let settle_file = scratch.join("settle.ppm");
        let mut spawned = 0_u64;
        let app_env = match &frames {
            Some(frames) => session_environment(
                &app_base_env(),
                &self.manifest_value(),
                Some(&frames.to_string_lossy()),
            )?,
            None => work
                .app_env
                .clone()
                .ok_or_else(|| "The session has no application environment.".to_owned())?,
        };
        let (baseline, app) = begin_launch(
            &self.xtool,
            &POINTER_HOME,
            || self.capture_settle(&settle_file),
            |permit| {
                self.set_manifest(
                    "scenario",
                    scenario.map_or(Value::Null, |scenario| string(&scenario.id)),
                );
                spawned = now_ms();
                let log = self.log_file()?;
                let mut command = process::command(&self.root, &self.binary);
                command.arg(PROBE_FLAG);
                if let Some(scenario) = scenario {
                    command.args(["--scenario", &scenario.id]);
                }
                command
                    .env_clear()
                    .envs(&app_env)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(log);
                spawn_application(permit, &self.children, &mut command).map_err(|error| match error
                {
                    SpawnError::Stopping => SESSION_STOPPING.to_owned(),
                    SpawnError::Io(error) => {
                        tool::spawn_message(&self.binary.to_string_lossy(), &error)
                    }
                })
            },
        )?;
        work.app = Some(Arc::clone(&app));
        let surface = Arc::new(Surface::new(app.take_stdin()));
        work.surface = Some(Arc::clone(&surface));
        self.watch_application(&app, &surface);
        self.set_manifest("appPid", Value::from(app.pid));
        self.save_manifest()?;

        let evidence = self.evidence.display().to_string();
        let fail_if_exited = || match app.exit() {
            Some(exit) => Err(format!(
                "The application exited during startup ({exit}); see {evidence}/process.log"
            )),
            None => Ok(()),
        };
        let window_deadline = Instant::now() + Duration::from_millis(WINDOW_TIMEOUT_MS);
        loop {
            fail_if_exited()?;
            // The title is set before the window class; wait until the identity is complete.
            if let Some(properties) = self.window_properties()? {
                if !properties.wm_class.is_empty() && properties.pid.is_some() {
                    assert_window_identity(&properties, u64::from(app.pid))?;
                    break;
                }
            }
            if Instant::now() >= window_deadline {
                return Err(format!(
                    "No window titled {EXPECTED_WINDOW_TITLE} within {WINDOW_TIMEOUT_MS} ms"
                ));
            }
            thread::sleep(Duration::from_millis(WINDOW_POLL_MS));
        }
        let window = now_ms();
        // The application itself says when its window has drawn and nothing is pending. The
        // captures below then only confirm that the display shows that frame.
        surface.hello()?;
        let hello = now_ms();
        let idle = require_idle(
            &surface.request(&Request::Idle {
                timeout_ms: i64::try_from(idle_timeout_ms).unwrap_or(i64::MAX),
            })?,
            "after its launch",
        )?;
        let idle_mark = now_ms();
        let mut tracker = SettleTracker::new(&baseline);
        let settle_deadline = Instant::now() + Duration::from_millis(SETTLE_TIMEOUT_MS);
        loop {
            fail_if_exited()?;
            let signature = self.capture_settle(&settle_file)?.signature;
            // Whether animated pictures play right now, by the application's own count; the
            // window of a playing animation never draws two equal captures.
            let reply = surface.request(&Request::Probe)?;
            let animated = reply
                .get("snapshot")
                .and_then(|snapshot| snapshot.get("animations"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                > 0.0
                || reply
                    .get("snapshot")
                    .and_then(|snapshot| snapshot.get("tutorial"))
                    .and_then(|tutorial| tutorial.get("playing"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            if tracker.observe(&signature, animated) {
                break;
            }
            if Instant::now() >= settle_deadline {
                return Err(format!(
                    "The window did not settle within {SETTLE_TIMEOUT_MS} ms"
                ));
            }
            thread::sleep(Duration::from_millis(SETTLE_INTERVAL_MS));
        }
        let _ = fs::remove_file(&settle_file);
        let settled = now_ms();
        let times = launch_times(LaunchMarks {
            spawned: spawned as f64,
            window: window as f64,
            hello: hello as f64,
            idle: idle_mark as f64,
            settled: settled as f64,
        })?;
        let whole = |ms: f64| Value::from(ms as i64);
        let mut launch = Map::new();
        launch.insert("windowMs".to_owned(), whole(times.window_ms));
        launch.insert("helloMs".to_owned(), whole(times.hello_ms));
        launch.insert("idleMs".to_owned(), whole(times.idle_ms));
        launch.insert("settledMs".to_owned(), whole(times.settled_ms));
        launch.insert("spawnedAt".to_owned(), Value::from(spawned));
        launch.insert(
            "frames".to_owned(),
            idle.get("snapshot")
                .and_then(|snapshot| snapshot.get("frames"))
                .cloned()
                .unwrap_or(Value::Null),
        );
        launch.insert(
            "frameLog".to_owned(),
            frames.as_deref().map_or(Value::Null, path_value),
        );
        launch.insert("release".to_owned(), Value::Bool(self.options.release));
        self.set_manifest("launch", Value::Object(launch));
        self.save_manifest()
    }

    /// The threads of one application: its standard output, split into the lines of the
    /// surface and the process log, and the watch that closes the surface when it exits.
    fn watch_application(&self, app: &Arc<OwnedChild>, surface: &Arc<Surface>) {
        if let Some(stdout) = app.take_stdout() {
            let surface = Arc::clone(surface);
            let log = self.log_path();
            thread::spawn(move || {
                let mut decoder = Utf8Stream::default();
                let mut lines = LineSplitter::default();
                let mut reader = BufReader::new(stdout);
                let deliver = |line: String| {
                    if !surface.handle_line(&line) {
                        if let Ok(mut file) =
                            OpenOptions::new().create(true).append(true).open(&log)
                        {
                            let _ = writeln!(file, "{line}");
                        }
                    }
                };
                loop {
                    let chunk = match reader.fill_buf() {
                        Ok([]) => break,
                        Ok(chunk) => chunk.to_vec(),
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    reader.consume(chunk.len());
                    for line in lines.push(&decoder.push(&chunk)) {
                        deliver(line);
                    }
                }
                for line in lines.push(&decoder.end()) {
                    deliver(line);
                }
                if let Some(line) = lines.end() {
                    deliver(line);
                }
            });
        }
        let app = Arc::clone(app);
        let surface = Arc::clone(surface);
        let evidence = self.evidence.display().to_string();
        thread::spawn(move || loop {
            if surface.is_closed() {
                return;
            }
            if let Some(exit) = app.exit() {
                surface.close(&format!(
                    "The application exited ({exit}); see {evidence}/process.log"
                ));
                return;
            }
            thread::sleep(Duration::from_millis(50));
        });
    }

    /// One input in the application window, and the application's word that it is idle again.
    /// The first input of a launch makes the window the active one of the display first, as the
    /// window a user works in is.
    fn input(&self, work: &mut Work, command: &str, action: &Action) -> Result<Value, String> {
        assert_input_display(&self.manifest_value(), &Invoking::from_process())?;
        let surface = self.surface(work)?;
        let window_id = match work.window_id.clone() {
            Some(window_id) => window_id,
            None => {
                let found = self
                    .xtool
                    .run(
                        "xdotool",
                        &window_search_arguments(EXPECTED_WINDOW_TITLE),
                        None,
                    )
                    .map_err(|error| error.message)?;
                let window_id = parse_window_id(&found.stdout)?;
                work.window_id = Some(window_id.clone());
                window_id
            }
        };
        if !work.activated {
            self.xtool
                .run("xdotool", &window_focus_arguments(&window_id)?, None)
                .map_err(|error| error.message)?;
            require_idle(
                &surface.request(&Request::idle())?,
                "after its window was activated",
            )?;
            work.activated = true;
        }
        let budget = u64::try_from(input_budget_ms(action)).unwrap_or(TOOL_TIMEOUT_MS);
        if let Err(error) = self.xtool.run(
            "xdotool",
            &xdotool_arguments(action, &window_id)?,
            Some(budget),
        ) {
            // Nothing stays pressed for the next command.
            let release = release_arguments(action);
            if !release.is_empty() {
                let _ = self.xtool.run("xdotool", &release, None);
            }
            let detail = if error.stderr.trim().is_empty() {
                error.message
            } else {
                error.stderr.trim().to_owned()
            };
            return Err(format!("xdotool failed for {command}: {detail}"));
        }
        require_idle(
            &surface.request(&Request::idle())?,
            &format!("after {command}"),
        )
    }

    /// One command of a client (every command but `stop`, which [`Daemon::dispatch`] runs).
    fn handle(&self, request: &ClientRequest) -> Result<Value, String> {
        let command = request.command.as_str();
        let args = &request.args;
        if command == "logs" {
            let log = self.log_path();
            let text = fs::read(&log)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .map_err(|error| crate::fsx::node_message(&error, "open", &log))?;
            return Ok(json!({
                "process": tail_utf16(&text, LOG_TAIL),
                "evidence": path_value(&self.evidence),
            }));
        }
        let mut work = guard(&self.work);
        if command == "scenario" {
            let scenario = require_scenario(&self.catalogue, &args[0])?;
            self.doctor(&work, false)?;
            self.launch(
                &mut work,
                Some(&scenario),
                false,
                self.options.launch_timeout_ms,
            )?;
            return self.with_health(&work, command, "ok");
        }
        if command == "halt" {
            // The application alone: its profile and media stay for a read of media.db (db
            // refuses while appPid runs), and restart starts it on them again.
            self.doctor(&work, false)?;
            self.stop_application(&mut work)?;
            self.set_manifest("appPid", Value::Null);
            self.save_manifest()?;
            return Ok(json!({
                "command": command,
                "status": "halted",
                "dataDir": path_value(&self.data_dir()?),
            }));
        }
        if command == "restart" {
            self.doctor(&work, false)?;
            let timeout = restart_timeout(
                args.first().map(String::as_str),
                self.options.launch_timeout_ms,
            )?;
            self.launch(&mut work, None, true, timeout)?;
            return self.with_health(&work, command, "ok");
        }
        let health = self.doctor(&work, true)?;
        if command == "doctor" {
            // The input commands need xdotool; a session without it can still observe.
            let version = tool::exec(
                "xdotool",
                &["version".to_owned()],
                Some(&process::inherited_env()),
                Some(TOOL_TIMEOUT_MS),
                Some(&self.root),
            )
            .map_err(|error| {
                format!(
                    "xdotool is not available ({}); input commands cannot run.",
                    error_code(&error)
                )
            })?;
            let mut health = health;
            health.insert(
                "xdotool".to_owned(),
                string(parse_xdotool_version(&version.stdout)?),
            );
            return Ok(Value::Object(health));
        }
        let surface = self.surface(&work)?;
        match command {
            "probe" => {
                let reply = surface.request(&Request::Probe)?;
                let member = |key: &str| reply.get(key).cloned().unwrap_or(Value::Null);
                Ok(
                    json!({"idle": member("idle"), "busy": member("busy"), "snapshot": member("snapshot")}),
                )
            }
            "wait" => match parse_wait(args)? {
                Wait::Idle { timeout_ms } => require_idle(
                    &surface.request(&Request::Idle {
                        timeout_ms: i64::try_from(timeout_ms).unwrap_or(i64::MAX),
                    })?,
                    "in time",
                ),
                Wait::Fact {
                    path,
                    expected,
                    timeout_ms,
                } => {
                    let found = wait_for_fact(
                        &mut || surface.request(&Request::Probe),
                        &path,
                        &expected,
                        timeout_ms,
                        &SystemClock,
                    )?;
                    Ok(json!({
                        "path": found.path,
                        "value": found.value,
                        "waitedMs": found.waited_ms,
                        "snapshot": found.snapshot,
                    }))
                }
            },
            "dialog" => {
                let scratch = self.scratch()?;
                let answer = dialog_answer(&scratch.to_string_lossy(), &parse_dialog(args)?)?;
                let reply = surface.request(&Request::Dialog(answer))?;
                Ok(
                    json!({"command": command, "queued": reply.get("queued").cloned().unwrap_or(Value::Null)}),
                )
            }
            "locate" => {
                let name = parse_target_name(&args[0])?;
                let located = surface.request(&Request::Locate { name: name.clone() })?;
                let center = target_center(&located)?;
                Ok(json!({
                    "command": command,
                    "name": name,
                    "bounds": located.get("bounds").cloned().unwrap_or(Value::Null),
                    "center": {"x": center.x, "y": center.y},
                }))
            }
            _ if INPUT_COMMANDS.contains(&command) => {
                // Each @name is the middle of where the last frame drew it: the frame the
                // command before this one waited for.
                let mut centers = Map::new();
                let mut points: Vec<(String, Point)> = Vec::new();
                for name in target_names(command, args)? {
                    let center =
                        target_center(&surface.request(&Request::Locate { name: name.clone() })?)?;
                    centers.insert(name.clone(), json!({"x": center.x, "y": center.y}));
                    points.retain(|(known, _)| *known != name);
                    points.push((name, center));
                }
                let expanded = expand_targets(command, args, &mut |name| {
                    points
                        .iter()
                        .find(|(known, _)| known == name)
                        .map_or(Point { x: 0, y: 0 }, |(_, point)| *point)
                })?;
                let action = parse_input(command, &expanded)?;
                let idle = self.input(&mut work, command, &action)?;
                let mut result = Map::new();
                result.insert("command".to_owned(), string(command));
                if !centers.is_empty() {
                    result.insert("targets".to_owned(), Value::Object(centers));
                }
                if let Value::Object(members) = idle {
                    result.extend(members);
                }
                Ok(Value::Object(result))
            }
            _ => {
                // screenshot
                work.sequence += 1;
                let file = self
                    .evidence
                    .join(format!("screen-{:04}.png", work.sequence));
                let image = self.capture(&file)?;
                Ok(json!({
                    "file": path_value(&file),
                    "signature": image.signature,
                    "width": image.width,
                    "height": image.height,
                    "scenario": guard(&self.manifest).get("scenario").cloned().unwrap_or(Value::Null),
                    "state": health.get("state").cloned().unwrap_or(Value::Null),
                }))
            }
        }
    }

    fn with_health(&self, work: &Work, command: &str, status: &str) -> Result<Value, String> {
        let mut result = Map::new();
        result.insert("command".to_owned(), string(command));
        result.insert("status".to_owned(), string(status));
        result.extend(self.doctor(work, true)?);
        Ok(Value::Object(result))
    }

    /// The socket of the session: one request a connection, one answer.
    fn serve(self: &Arc<Self>, socket: &str) -> Result<(), String> {
        let listener = UnixListener::bind(socket)
            .map_err(|error| crate::fsx::node_message(&error, "listen", Path::new(socket)))?;
        fs::set_permissions(socket, fs::Permissions::from_mode(0o600))
            .map_err(|error| crate::fsx::node_message(&error, "chmod", Path::new(socket)))?;
        let queue = {
            let daemon = Arc::clone(self);
            CommandQueue::new(move || daemon.children.is_stopping())
        };
        *guard(&self.queue) = Some(queue);
        let daemon = Arc::clone(self);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    continue;
                };
                let daemon = Arc::clone(&daemon);
                thread::spawn(move || daemon.connection(stream));
            }
        });
        Ok(())
    }

    /// One client: its request line, the command in its turn, the answer.
    fn connection(self: Arc<Self>, mut stream: UnixStream) {
        let timeout = Some(Duration::from_millis(SOCKET_TIMEOUT_MS));
        let _ = stream.set_read_timeout(timeout);
        let _ = stream.set_write_timeout(timeout);
        let mut data = Vec::new();
        let mut chunk = [0_u8; 4096];
        let line = loop {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(read) => data.extend_from_slice(&chunk[..read]),
            }
            if utf16_len(&String::from_utf8_lossy(&data)) > REQUEST_MAX {
                return;
            }
            if let Some(end) = data.iter().position(|byte| *byte == b'\n') {
                break String::from_utf8_lossy(&data[..end]).into_owned();
            }
        };
        let request = serde_json::from_str::<Value>(&line)
            .map_err(|error| format!("SyntaxError: {error}"))
            .and_then(|value| validate_request(&value));
        let reply = match request {
            Err(error) => {
                let _ = self.record(json!({"error": error.clone()}));
                Err(error)
            }
            Ok(request) => {
                let result = self.dispatch(&request, stream.as_raw_fd());
                let base = json!({"command": request.command, "args": request.args});
                let mut line = base.as_object().cloned().unwrap_or_default();
                match &result {
                    Ok(value) => {
                        let mut after = Map::new();
                        after.insert("phase".to_owned(), string("after"));
                        after.extend(line);
                        after.insert("value".to_owned(), value.clone());
                        let _ = self.record(Value::Object(after));
                    }
                    Err(error) => {
                        line.insert("error".to_owned(), string(error.clone()));
                        let _ = self.record(Value::Object(line));
                    }
                }
                if request.command == "stop" {
                    let answer = answer_line(&result);
                    let _ = stream.write_all(answer.as_bytes());
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    if self.gate.claim() {
                        std::process::exit(if result.is_ok() { 0 } else { 1 });
                    }
                    wait_for_exit()
                }
                result
            }
        };
        let _ = stream.write_all(answer_line(&reply).as_bytes());
        let _ = stream.shutdown(std::net::Shutdown::Both);
    }

    /// Runs a command in its turn of the queue (`stop` at once) and waits for its result.
    fn dispatch(self: &Arc<Self>, request: &ClientRequest, fd: i32) -> Result<Value, String> {
        let daemon = Arc::clone(self);
        let job_request = request.clone();
        let job = move || {
            let mut before = Map::new();
            before.insert("phase".to_owned(), string("before"));
            before.insert("command".to_owned(), string(&job_request.command));
            before.insert("args".to_owned(), json!(job_request.args));
            let _ = daemon.record(Value::Object(before));
            if job_request.command == "stop" {
                daemon.cleanup()?;
                return Ok(json!({"status": "stopped", "evidence": path_value(&daemon.evidence)}));
            }
            daemon.handle(&job_request)
        };
        let dispatched = {
            let queue = guard(&self.queue);
            let Some(queue) = queue.as_ref() else {
                return Err(SESSION_STOPPING.to_owned());
            };
            queue.dispatch(&request.command, job, move || peer_gone(fd))
        };
        dispatched.wait()
    }
}

/// Inherited environment for the E2E application, defaulting `LP_NUM_THREADS` when unset.
fn app_base_env() -> Env {
    let mut env = process::inherited_env();
    apply_default_lp_threads(&mut env);
    env
}

fn apply_default_lp_threads(env: &mut Env) {
    let threads = thread::available_parallelism()
        .map(|count| count.get().clamp(1, MAX_DEFAULT_LP_NUM_THREADS))
        .unwrap_or(MAX_DEFAULT_LP_NUM_THREADS);
    env.entry(std::ffi::OsString::from("LP_NUM_THREADS"))
        .or_insert_with(|| std::ffi::OsString::from(threads.to_string()));
}

/// The answer line of a command.
fn answer_line(result: &Result<Value, String>) -> String {
    let answer = match result {
        Ok(value) => json!({"ok": true, "value": value}),
        Err(error) => json!({"ok": false, "error": error}),
    };
    format!("{answer}\n")
}

/// Whether the client of a connection has hung up (it closed its end before its command
/// started): a peek that finds the end of the stream.
fn peer_gone(fd: i32) -> bool {
    let mut byte = 0_u8;
    // SAFETY: a one-byte peek into a local buffer on a socket this connection owns; MSG_DONTWAIT
    // returns at once.
    let read = unsafe {
        libc::recv(
            fd,
            (&mut byte as *mut u8).cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    read == 0
}

/// Waits for the number Xvfb writes to its standard output when it is ready (`-displayfd`):
/// digits and a line break. Fails when Xvfb exits first, when it takes longer than 15 s, and
/// when the session begins to stop.
fn wait_for_display_number(
    xvfb: &Arc<OwnedChild>,
    children: &OwnedChildren,
) -> Result<String, String> {
    let (sender, receiver) = mpsc::channel::<Option<String>>();
    if let Some(mut stdout) = xvfb.take_stdout() {
        thread::spawn(move || {
            let mut data = String::new();
            let mut chunk = [0_u8; 256];
            let mut sent = false;
            loop {
                match stdout.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        data.push_str(&String::from_utf8_lossy(&chunk[..read]));
                        let digits = data.strip_suffix('\n').unwrap_or("");
                        if !sent
                            && !digits.is_empty()
                            && digits.bytes().all(|byte| byte.is_ascii_digit())
                        {
                            sent = true;
                            let _ = sender.send(Some(digits.to_owned()));
                        }
                    }
                }
            }
            let _ = sender.send(None);
        });
    }
    let deadline = Instant::now() + Duration::from_millis(XVFB_READY_TIMEOUT_MS);
    let mut stream_ended = false;
    loop {
        if children.is_stopping() {
            return Err("Xvfb exited before readiness".to_owned());
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(Some(number)) => return Ok(number),
            Ok(None) => stream_ended = true,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => stream_ended = true,
        }
        if xvfb.exited() {
            return Err("Xvfb exited before readiness".to_owned());
        }
        if Instant::now() >= deadline {
            return Err("Xvfb readiness timed out".to_owned());
        }
        if stream_ended {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

// ---- Signals ----------------------------------------------------------------------------------

/// The write end of the pipe the signal handler writes to (-1 before it exists).
static SIGNAL_PIPE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(signal: libc::c_int) {
    let fd = SIGNAL_PIPE.load(Ordering::SeqCst);
    if fd >= 0 {
        let byte = u8::try_from(signal).unwrap_or(0);
        // SAFETY: write is async-signal-safe; one byte from the stack.
        unsafe {
            libc::write(fd, (&byte as *const u8).cast(), 1);
        }
    }
}

/// SIGHUP, SIGINT and SIGTERM end the session after its cleanup with 129, 130 and 143. A
/// handler, not a blocked mask: a mask would be inherited through exec by Xvfb and the
/// application, a handler is reset to the default there.
fn install_signal_handlers(daemon: &Arc<Daemon>) {
    let mut fds = [0; 2];
    // SAFETY: pipe2 fills the two descriptors of the array.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return;
    }
    SIGNAL_PIPE.store(fds[1], Ordering::SeqCst);
    for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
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
    let daemon = Arc::clone(daemon);
    thread::spawn(move || {
        let mut byte = 0_u8;
        loop {
            // SAFETY: a one-byte read into a local buffer from the pipe this thread owns.
            let read = unsafe { libc::read(read_end, (&mut byte as *mut u8).cast(), 1) };
            if read == 1 {
                let code = match i32::from(byte) {
                    libc::SIGHUP => 129,
                    libc::SIGINT => 130,
                    _ => 143,
                };
                daemon.exit_after_cleanup(code);
            }
            if read == 0 {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpui_control::args::validate_session_id;

    #[test]
    fn the_time_of_an_action_is_written_as_javascript_writes_it() {
        assert_eq!(iso_time(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_time(1_765_026_000_123), "2025-12-06T13:00:00.123Z");
        assert_eq!(iso_time(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso_time(4_107_542_399_999), "2100-02-28T23:59:59.999Z");
    }

    #[test]
    fn the_log_tail_counts_javascript_characters_and_never_splits_one() {
        assert_eq!(tail_utf16("abcdef", 3), "def");
        assert_eq!(tail_utf16("abc", 10), "abc");
        // An astral character is two units: it fits whole or not at all.
        assert_eq!(tail_utf16("a😀b", 2), "b");
        assert_eq!(tail_utf16("a😀b", 3), "😀b");
        assert_eq!(tail_utf16("żółw", 2), "łw");
    }

    #[test]
    fn a_temporary_directory_is_new_private_and_named_with_its_prefix() {
        let parent = tempfile::tempdir().expect("temporary directory");
        let prefix = parent.path().join(SCRATCH_PREFIX);
        let first = make_temporary_directory(&prefix).expect("first");
        let second = make_temporary_directory(&prefix).expect("second");
        assert_ne!(first, second);
        for directory in [&first, &second] {
            let name = directory
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned();
            assert!(name.starts_with(SCRATCH_PREFIX), "{name}");
            assert_eq!(name.len(), SCRATCH_PREFIX.len() + 6);
            let mode = fs::metadata(directory)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700);
        }
    }

    #[test]
    fn a_session_id_is_32_lower_case_hexadecimal_digits() {
        let id = random_hex().expect("random");
        assert_eq!(validate_session_id(Some(&id)), Ok(id.as_str()));
        assert_ne!(random_hex().expect("random"), id);
    }

    #[test]
    fn a_hung_up_client_is_seen_and_a_waiting_one_is_not() {
        let (client, server) = UnixStream::pair().expect("a pair");
        assert!(!peer_gone(server.as_raw_fd()));
        drop(client);
        assert!(peer_gone(server.as_raw_fd()));
    }

    #[test]
    fn the_answer_of_a_command_is_one_json_line() {
        assert_eq!(
            answer_line(&Ok(json!({"a": 1}))),
            "{\"ok\":true,\"value\":{\"a\":1}}\n"
        );
        assert_eq!(
            answer_line(&Err("no".to_owned())),
            "{\"ok\":false,\"error\":\"no\"}\n"
        );
    }

    #[test]
    fn default_lp_num_threads_caps_llvmpipe_without_overriding_caller() {
        let mut env = Env::new();
        apply_default_lp_threads(&mut env);
        let value = env
            .get(std::ffi::OsStr::new("LP_NUM_THREADS"))
            .and_then(|v| v.to_str())
            .and_then(|s| s.parse::<usize>().ok())
            .expect("numeric LP_NUM_THREADS");
        assert!((1..=MAX_DEFAULT_LP_NUM_THREADS).contains(&value));

        let mut preset = Env::new();
        preset.insert("LP_NUM_THREADS".into(), "2".into());
        apply_default_lp_threads(&mut preset);
        assert_eq!(
            preset.get(std::ffi::OsStr::new("LP_NUM_THREADS")),
            Some(&std::ffi::OsString::from("2"))
        );
    }
}
