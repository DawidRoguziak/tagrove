//! The commands of `cargo xtask` and what each runs. Their names are the script names of
//! `package.json` (ADR 0082). A command is ported to Rust stage by stage
//! (`docs/plans/tooling-in-rust/README.md`); until then a part that is still JavaScript runs
//! through `node` or `bun run`, and the commands that go through `scripts/cargo-dev.mjs`
//! (mold) keep going through it.

use std::{ffi::OsString, path::Path};

use crate::{process, USAGE};

/// One command of `cargo xtask`.
pub struct Task {
    pub name: &'static str,
    about: &'static str,
    plan: Plan,
}

enum Plan {
    /// One program and its arguments; the arguments given to the command are appended.
    Run(&'static [&'static str]),
    /// Commands and programs one after another, stopping at the first that fails. Takes no
    /// arguments.
    Sequence(&'static [Part]),
}

enum Part {
    Task(&'static str),
    Run(&'static [&'static str]),
}

const CARGO_DEV: &str = "scripts/cargo-dev.mjs";

pub const TASKS: &[Task] = &[
    Task {
        name: "rust:fmt",
        about: "cargo fmt --check of the workspace",
        plan: Plan::Run(&[
            "cargo",
            "fmt",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--all",
            "--",
            "--check",
        ]),
    },
    Task {
        name: "rust:clippy",
        about: "cargo clippy -D warnings of the workspace, every target and feature",
        plan: Plan::Run(&[
            "cargo",
            "clippy",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--all-targets",
            "--all-features",
            "--locked",
            "--",
            "-D",
            "warnings",
        ]),
    },
    Task {
        name: "rust:check",
        about: "cargo check of the workspace, every target and feature (mold when installed)",
        plan: Plan::Run(&[
            "node",
            CARGO_DEV,
            "check",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--all-targets",
            "--all-features",
            "--locked",
        ]),
    },
    Task {
        name: "test:rust",
        about: "every Rust test of the workspace with nextest (mold when installed)",
        plan: Plan::Run(&[
            "node",
            CARGO_DEV,
            "nextest",
            "run",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--locked",
            "--workspace",
        ]),
    },
    Task {
        name: "test:backend",
        about: "the tests of media_tagger_core with nextest",
        plan: Plan::Run(&[
            "node",
            CARGO_DEV,
            "nextest",
            "run",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--locked",
            "-p",
            "media_tagger_core",
        ]),
    },
    Task {
        name: "test:backend:integration",
        about: "the module backend_integration of the core's binary core, with cargo test",
        plan: Plan::Run(&[
            "node",
            CARGO_DEV,
            "test",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--locked",
            "-p",
            "media_tagger_core",
            "--test",
            "core",
            "backend_integration::",
        ]),
    },
    Task {
        name: "test:backend:e2e",
        about: "the module backend_e2e of the core's binary core, with cargo test",
        plan: Plan::Run(&[
            "node",
            CARGO_DEV,
            "test",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--locked",
            "-p",
            "media_tagger_core",
            "--test",
            "core",
            "backend_e2e::",
        ]),
    },
    Task {
        name: "test:client",
        about: "the tests of media_tagger_client with nextest",
        plan: Plan::Run(&[
            "node",
            CARGO_DEV,
            "nextest",
            "run",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--locked",
            "-p",
            "media_tagger_client",
        ]),
    },
    Task {
        name: "test:gpui",
        about: "the tests of media_tagger_gpui with nextest",
        plan: Plan::Run(&[
            "node",
            CARGO_DEV,
            "nextest",
            "run",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--locked",
            "-p",
            "media_tagger_gpui",
        ]),
    },
    Task {
        name: "gpui:dev",
        about: "the application on its development profile; arguments go to cargo run",
        plan: Plan::Run(&[
            "node",
            CARGO_DEV,
            "run",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--locked",
            "-p",
            "media_tagger_gpui",
        ]),
    },
    Task {
        name: "lock:sources",
        about: "every package of src-gpui/Cargo.lock comes from a reviewed source",
        plan: Plan::Run(&["python3", "scripts/lock-sources.py"]),
    },
    Task {
        name: "audit:rust",
        about: "cargo audit of src-gpui/Cargo.lock (needs the network)",
        plan: Plan::Run(&["cargo", "audit", "--file", "src-gpui/Cargo.lock"]),
    },
    Task {
        name: "privacy:check",
        about: "the repository privacy gate (Gitleaks and the history scanner)",
        plan: Plan::Run(&["python3", "scripts/privacy-check.py"]),
    },
    Task {
        name: "test:privacy",
        about: "the privacy gate's tests",
        plan: Plan::Run(&[
            "python3",
            "-m",
            "unittest",
            "discover",
            "-s",
            "scripts",
            "-p",
            "test_privacy.py",
            "-v",
        ]),
    },
    Task {
        name: "test:packaging",
        about: "the packaging tests",
        plan: Plan::Run(&[
            "python3",
            "-m",
            "unittest",
            "discover",
            "-s",
            "packaging/tests",
            "-v",
        ]),
    },
    Task {
        name: "gpui:fonts",
        about: "cut the static font instances of assets/fonts/",
        plan: Plan::Run(&["python3", "scripts/gpui-font-instances.py"]),
    },
    Task {
        name: "gpui:fonts:check",
        about: "the static font instances match instances.json and the sources",
        plan: Plan::Run(&["python3", "scripts/gpui-font-instances.py", "--check"]),
    },
    Task {
        name: "build:linux:docker",
        about: "the Docker packages; arguments go to scripts/build-linux-docker.sh",
        plan: Plan::Run(&["bash", "./scripts/build-linux-docker.sh"]),
    },
    Task {
        name: "test:tools",
        about: "the tests of the developer tools: the font and lock scripts and xtask",
        plan: Plan::Sequence(&[
            Part::Run(&[
                "python3",
                "-m",
                "unittest",
                "discover",
                "-s",
                "scripts",
                "-p",
                "test_gpui_*.py",
                "-v",
            ]),
            Part::Run(&[
                "python3",
                "-m",
                "unittest",
                "discover",
                "-s",
                "scripts",
                "-p",
                "test_lock_sources.py",
                "-v",
            ]),
            Part::Run(&[
                "node",
                CARGO_DEV,
                "nextest",
                "run",
                "--manifest-path",
                "src-gpui/Cargo.toml",
                "--locked",
                "-p",
                "xtask",
            ]),
        ]),
    },
    Task {
        name: "quality",
        about: "the static checks and the tests of the tools (no Rust tests besides xtask's)",
        plan: Plan::Sequence(&[
            Part::Run(&["node", "scripts/validate-locales.mjs"]),
            Part::Run(&["node", "--test", "scripts/locale-tools.test.mjs"]),
            Part::Run(&["bun", "run", "lint"]),
            Part::Run(&["bun", "run", "format:check"]),
            Part::Task("rust:fmt"),
            Part::Task("rust:clippy"),
            Part::Task("lock:sources"),
            Part::Task("audit:rust"),
            Part::Task("test:tools"),
            Part::Run(&[
                "node",
                "--test",
                "scripts/gpui-build-e2e.test.mjs",
                "scripts/build-release.test.mjs",
                "scripts/cargo-dev.test.mjs",
                "scripts/mutants.test.mjs",
            ]),
            Part::Run(&[
                "node",
                "--test",
                "e2e/gpui",
                "e2e/display.test.js",
                "e2e/fixtures.test.js",
            ]),
            Part::Task("test:packaging"),
            Part::Task("test:privacy"),
        ]),
    },
    Task {
        name: "test:all",
        about: "quality, then test:rust, then the window session test (display-bound, serial)",
        plan: Plan::Sequence(&[
            Part::Task("quality"),
            Part::Task("test:rust"),
            Part::Run(&["node", "e2e/gpui/gpui-e2e.js"]),
        ]),
    },
];

pub fn find(name: &str) -> Option<&'static Task> {
    TASKS.iter().find(|task| task.name == name)
}

/// The list of commands, for `help` and usage errors.
pub fn usage() -> String {
    let width = TASKS.iter().map(|task| task.name.len()).max().unwrap_or(0);
    let mut text = String::from(
        "Usage: cargo xtask <command> [arguments…] (from the repository root)\n\nCommands:\n",
    );
    for task in TASKS {
        text.push_str(&format!("  {:width$}  {}\n", task.name, task.about));
    }
    text
}

/// Runs `task` in `root` and returns the exit code of xtask.
pub fn run(task: &Task, root: &Path, args: &[OsString]) -> u8 {
    match task.plan {
        Plan::Run(argv) => process::run(root, argv[0], &argv[1..], args),
        Plan::Sequence(_) => {
            if !args.is_empty() {
                eprintln!("error: {} takes no arguments", task.name);
                return USAGE;
            }
            for argv in steps(task) {
                let code = process::run(root, argv[0], &argv[1..], &[]);
                if code != 0 {
                    return code;
                }
            }
            0
        }
    }
}

/// The programs a task runs, in order, with every command of a sequence expanded.
fn steps(task: &Task) -> Vec<&'static [&'static str]> {
    match task.plan {
        Plan::Run(argv) => vec![argv],
        Plan::Sequence(parts) => parts
            .iter()
            .flat_map(|part| match part {
                Part::Run(argv) => vec![*argv],
                Part::Task(name) => {
                    steps(find(name).unwrap_or_else(|| panic!("no command {name}")))
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_unique_and_every_sequence_names_commands_that_exist() {
        for (index, task) in TASKS.iter().enumerate() {
            assert!(
                TASKS[..index].iter().all(|other| other.name != task.name),
                "{} twice",
                task.name
            );
            assert!(
                steps(task).iter().all(|argv| !argv.is_empty()),
                "{}",
                task.name
            );
        }
    }

    #[test]
    fn quality_runs_the_checks_in_the_order_of_package_json() {
        let programs: Vec<String> = steps(find("quality").expect("quality"))
            .iter()
            .map(|argv| argv.join(" "))
            .collect();
        let position = |needle: &str| {
            programs
                .iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle} in {programs:#?}"))
        };
        let order = [
            "validate-locales.mjs",
            "locale-tools.test.mjs",
            "bun run lint",
            "bun run format:check",
            "cargo fmt",
            "cargo clippy",
            "lock-sources.py",
            "cargo audit",
            "test_gpui_*.py",
            "test_lock_sources.py",
            "-p xtask",
            "mutants.test.mjs",
            "e2e/fixtures.test.js",
            "packaging/tests",
            "test_privacy.py",
        ];
        let positions: Vec<usize> = order.iter().map(|needle| position(needle)).collect();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "{programs:#?}"
        );
        assert_eq!(programs.len(), order.len());
    }

    #[test]
    fn test_all_is_quality_then_the_rust_tests_then_the_window_session() {
        let all = steps(find("test:all").expect("test:all"));
        let quality = steps(find("quality").expect("quality"));
        assert_eq!(&all[..quality.len()], &quality[..]);
        assert_eq!(
            all[quality.len()],
            steps(find("test:rust").expect("test:rust"))[0]
        );
        assert_eq!(all[quality.len() + 1], &["node", "e2e/gpui/gpui-e2e.js"]);
        assert_eq!(all.len(), quality.len() + 2);
    }
}
