//! The developer commands of the repository, run from its root as `cargo xtask <command>`
//! (ADR 0082). The command names are those of the former `package.json` scripts.

mod build_e2e;
mod cargo_dev;
mod e2e;
mod gpui_control;
mod integration;
mod locale;
mod measure;
mod mutants;
mod process;
mod release;
mod root;
mod tasks;
mod unit;

// The libraries of the window driver and of the session runner. A few of their items are used
// only by their own tests (helpers of the seeds and of the display guard), hence the allowance.
#[allow(dead_code)]
mod display;
#[allow(dead_code)]
mod fixtures;
#[allow(dead_code)]
mod fsx;
#[allow(dead_code)]
mod scenarios;
#[allow(dead_code)]
mod seed;
#[allow(dead_code)]
mod session_files;

use std::{ffi::OsString, process::ExitCode};

/// The exit code of a command used the wrong way (sysexits `EX_USAGE`).
const USAGE: u8 = 64;

/// Serializes unit tests that mutate process-global signal dispositions so they remain
/// deterministic under in-process test runners (`cargo test`, `cargo xtask test:unit`).
#[cfg(test)]
pub(crate) static SIGNAL_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn main() -> ExitCode {
    ExitCode::from(run(std::env::args_os().skip(1).collect()))
}

fn run(args: Vec<OsString>) -> u8 {
    let Some(first) = args.first() else {
        eprint!("{}", tasks::usage());
        return USAGE;
    };
    let name = first.to_string_lossy();
    if matches!(name.as_ref(), "help" | "--help" | "-h") {
        print!("{}", tasks::usage());
        return 0;
    }
    let Some(task) = tasks::find(&name) else {
        eprintln!("error: unknown command {name:?}");
        eprint!("{}", tasks::usage());
        return USAGE;
    };
    let rest = strip_leading_separator(&args[1..]);
    let root = match root::current() {
        Ok(root) => root,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    tasks::run(task, &root, rest)
}

/// The arguments of a command without one leading `--`, so that a command line written for the
/// former `bun run <name> -- …` keeps working as `cargo xtask <name> -- …`.
fn strip_leading_separator(args: &[OsString]) -> &[OsString] {
    match args.split_first() {
        Some((first, rest)) if first == "--" => rest,
        _ => args,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn one_leading_separator_is_dropped_and_no_other() {
        assert_eq!(
            strip_leading_separator(&os(&["--", "--spec", "x"])),
            os(&["--spec", "x"])
        );
        assert_eq!(
            strip_leading_separator(&os(&["--", "--", "x"])),
            os(&["--", "x"])
        );
        assert_eq!(
            strip_leading_separator(&os(&["x", "--", "y"])),
            os(&["x", "--", "y"])
        );
        assert!(strip_leading_separator(&[]).is_empty());
    }

    #[test]
    fn no_command_and_an_unknown_command_are_usage_errors() {
        assert_eq!(run(Vec::new()), USAGE);
        assert_eq!(run(os(&["no:such-command"])), USAGE);
        assert_eq!(run(os(&["help"])), 0);
    }
}
