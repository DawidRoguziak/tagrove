//! Children of xtask: run from the repository root with the terminal, their exit code passed
//! through as the former `scripts/cargo-dev.mjs` did (`exitCodeOf`): the child's code, 128 + the
//! signal number when a signal ended it, 127 when it could not be started.

use std::{
    ffi::{OsStr, OsString},
    io,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

/// The code of a child that could not be started (as a shell reports a missing command).
pub const NOT_STARTED: u8 = 127;

/// Variables `cargo run` sets for xtask that describe xtask's own package. A cargo or an
/// application started from here must not see them; cargo sets its own for what it runs.
const CARGO_RUN_VARIABLES: [&str; 5] = [
    "CARGO_MANIFEST_DIR",
    "CARGO_MANIFEST_PATH",
    "CARGO_PRIMARY_PACKAGE",
    "CARGO_CRATE_NAME",
    "CARGO_BIN_NAME",
];

/// Runs `program args…` in `root` and waits for it. The command line is echoed on stderr
/// first, as the former `bun run` did.
pub fn run(root: &Path, program: &OsStr, args: &[OsString]) -> u8 {
    let mut child = command(root, program);
    child.args(args);
    eprintln!("$ {}", display(program, args));
    match status(&mut child) {
        Ok(status) => exit_code_of(status),
        Err(error) => {
            eprintln!("error: cannot run {}: {error}", program.to_string_lossy());
            NOT_STARTED
        }
    }
}

/// `program` to run in `root`, without the variables of xtask's own package.
pub fn command(root: &Path, program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.current_dir(root);
    for (name, _) in std::env::vars_os() {
        if is_cargo_run_variable(&name) {
            command.env_remove(&name);
        }
    }
    command
}

/// Runs `command` with the terminal and waits for it.
///
/// A Ctrl-C reaches the child through the terminal's process group; xtask waits for the
/// child to decide and then passes its code on. A handler, not SIG_IGN: an ignored
/// disposition would be inherited through exec, a handler is reset to the default.
pub fn status(command: &mut Command) -> io::Result<ExitStatus> {
    let _interrupt = InterruptGuard::install();
    command.status()
}

/// What `binary --identifier` prints, trimmed, when it exits 0; empty otherwise. The
/// application answers `--identifier` before it touches a display or the disk.
pub fn baked_identifier(binary: &Path) -> String {
    match Command::new(binary).arg("--identifier").output() {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        _ => String::new(),
    }
}

/// Removes `path` when it exists, as `rm -f`.
pub fn remove_file_if_present(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove {}: {error}", path.display())),
    }
}

/// The environment of this process without the variables of xtask's own package: what a child
/// of a command gets (Node's `process.env` of the former scripts).
pub fn inherited_env() -> std::collections::BTreeMap<OsString, OsString> {
    std::env::vars_os()
        .filter(|(name, _)| !is_cargo_run_variable(name))
        .collect()
}

fn is_cargo_run_variable(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    name.starts_with("CARGO_PKG_") || CARGO_RUN_VARIABLES.contains(&name)
}

/// The exit code of xtask for a finished child.
pub fn exit_code_of(status: ExitStatus) -> u8 {
    if let Some(code) = status.code() {
        return u8::try_from(code).unwrap_or(1);
    }
    match status.signal() {
        Some(signal) => u8::try_from(128 + signal).unwrap_or(1),
        None => 1,
    }
}

/// The command line as it is echoed: arguments with a space or a shell character in single
/// quotes.
fn display(program: &OsStr, args: &[OsString]) -> String {
    std::iter::once(program.to_string_lossy().into_owned())
        .chain(args.iter().map(|arg| quote(&arg.to_string_lossy())))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote(arg: &str) -> String {
    let plain = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+%".contains(c));
    if plain {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

extern "C" fn on_interrupt(_: libc::c_int) {}

/// Keeps SIGINT handled by a function that does nothing while it lives, and restores the
/// previous disposition when it is dropped.
struct InterruptGuard {
    previous: libc::sigaction,
}

impl InterruptGuard {
    fn install() -> Self {
        // SAFETY: plain sigaction calls with zeroed, then filled structures; the handler
        // touches nothing.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_interrupt as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            let mut previous: libc::sigaction = std::mem::zeroed();
            libc::sigaction(libc::SIGINT, &action, &mut previous);
            Self { previous }
        }
    }
}

impl Drop for InterruptGuard {
    fn drop(&mut self) {
        // SAFETY: restores the disposition read in `install`.
        unsafe {
            libc::sigaction(libc::SIGINT, &self.previous, std::ptr::null_mut());
        }
    }
}

/// The program file of this very process, for running xtask's own commands as children (the
/// daemon of `gpui:control`, its `gpui:build:e2e`). `current_exe` names the file the process was
/// started from; when cargo has rebuilt xtask since (`test:all` runs `test:rust`, which relinks
/// `src-gpui/target/debug/xtask`, before `test:e2e:gpui`), that name is `… (deleted)` and
/// `/proc/self/exe` still opens the running binary.
pub fn own_executable() -> PathBuf {
    own_executable_from(std::env::current_exe())
}

fn own_executable_from(current: io::Result<PathBuf>) -> PathBuf {
    match current {
        Ok(path) if path.is_file() => path,
        _ => PathBuf::from("/proc/self/exe"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_executable_is_the_running_file_also_after_it_was_replaced() {
        let current = std::env::current_exe().expect("current_exe");
        assert_eq!(own_executable_from(Ok(current.clone())), current);
        let replaced = PathBuf::from(format!("{} (deleted)", current.display()));
        assert_eq!(
            own_executable_from(Ok(replaced)),
            PathBuf::from("/proc/self/exe")
        );
        assert_eq!(
            own_executable_from(Err(io::Error::from(io::ErrorKind::NotFound))),
            PathBuf::from("/proc/self/exe")
        );
        assert!(own_executable().is_file());
    }

    fn raw_status(raw: i32) -> ExitStatus {
        ExitStatus::from_raw(raw)
    }

    #[test]
    fn the_exit_code_is_the_childs_or_128_plus_its_signal() {
        assert_eq!(exit_code_of(raw_status(0)), 0);
        assert_eq!(exit_code_of(raw_status(3 << 8)), 3);
        assert_eq!(exit_code_of(raw_status(101 << 8)), 101);
        assert_eq!(exit_code_of(raw_status(255 << 8)), 255);
        assert_eq!(exit_code_of(raw_status(libc::SIGINT)), 130);
        assert_eq!(exit_code_of(raw_status(libc::SIGKILL)), 137);
        assert_eq!(exit_code_of(raw_status(libc::SIGTERM)), 143);
    }

    #[test]
    fn the_variables_of_xtasks_own_package_are_recognised() {
        for name in [
            "CARGO_PKG_NAME",
            "CARGO_PKG_VERSION",
            "CARGO_MANIFEST_DIR",
            "CARGO_BIN_NAME",
        ] {
            assert!(is_cargo_run_variable(OsStr::new(name)), "{name}");
        }
        for name in [
            "CARGO_HOME",
            "CARGO_TARGET_DIR",
            "CARGO",
            "PATH",
            "TAGROVE_LINKER",
        ] {
            assert!(!is_cargo_run_variable(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn the_echoed_command_quotes_what_a_shell_would_split() {
        let args = ["nextest", "-E", "test(a b)", "it's"].map(OsString::from);
        assert_eq!(
            display(OsStr::new("cargo"), &args),
            "cargo nextest -E 'test(a b)' 'it'\\''s'"
        );
    }
}
