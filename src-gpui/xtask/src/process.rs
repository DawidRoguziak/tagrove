//! Children of xtask: run from the repository root with the terminal, their exit code passed
//! through as `scripts/cargo-dev.mjs` did (`exitCodeOf`): the child's code, 128 + the signal
//! number when a signal ended it, 127 when it could not be started.

use std::{
    ffi::{OsStr, OsString},
    os::unix::process::ExitStatusExt,
    path::Path,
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

/// Runs `program args… extra…` in `root` and waits for it. The command line is echoed on
/// stderr first, as `bun run` does.
pub fn run(root: &Path, program: &str, args: &[&str], extra: &[OsString]) -> u8 {
    let mut command = Command::new(program);
    command.args(args).args(extra).current_dir(root);
    for (name, _) in std::env::vars_os() {
        if is_cargo_run_variable(&name) {
            command.env_remove(&name);
        }
    }
    eprintln!("$ {}", display(program, args, extra));

    // A Ctrl-C reaches the child through the terminal's process group; xtask waits for the
    // child to decide and then passes its code on. A handler, not SIG_IGN: an ignored
    // disposition would be inherited through exec, a handler is reset to the default.
    let _interrupt = InterruptGuard::install();
    match command.status() {
        Ok(status) => exit_code_of(status),
        Err(error) => {
            eprintln!("error: cannot run {program}: {error}");
            NOT_STARTED
        }
    }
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
fn display(program: &str, args: &[&str], extra: &[OsString]) -> String {
    std::iter::once(program.to_owned())
        .chain(args.iter().map(|arg| quote(arg)))
        .chain(extra.iter().map(|arg| quote(&arg.to_string_lossy())))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn status(raw: i32) -> ExitStatus {
        ExitStatus::from_raw(raw)
    }

    #[test]
    fn the_exit_code_is_the_childs_or_128_plus_its_signal() {
        assert_eq!(exit_code_of(status(0)), 0);
        assert_eq!(exit_code_of(status(3 << 8)), 3);
        assert_eq!(exit_code_of(status(255 << 8)), 255);
        assert_eq!(exit_code_of(status(libc::SIGINT)), 130);
        assert_eq!(exit_code_of(status(libc::SIGKILL)), 137);
        assert_eq!(exit_code_of(status(libc::SIGTERM)), 143);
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
        let extra = [OsString::from("test(a b)"), OsString::from("it's")];
        assert_eq!(
            display("cargo", &["nextest", "-E"], &extra),
            "cargo nextest -E 'test(a b)' 'it'\\''s'"
        );
    }
}
