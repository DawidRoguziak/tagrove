//! The commands of `cargo xtask` and what each runs. Their names are the script names of
//! `package.json` (ADR 0082). A command is ported to Rust stage by stage
//! (`docs/plans/tooling-in-rust/README.md`); until then a part that is still JavaScript runs
//! through `node` or `bun run`.

use std::{
    ffi::{OsStr, OsString},
    path::Path,
};

use crate::{
    build_e2e, cargo_dev, e2e, gpui_control, locale, measure, mutants, process, release, USAGE,
};

/// One command of `cargo xtask`.
pub struct Task {
    pub name: &'static str,
    about: &'static str,
    plan: Plan,
}

enum Plan {
    /// One program and its arguments; the arguments given to the command are appended.
    Run(&'static [&'static str]),
    /// The arguments of cargo, run through mold when it is installed (`cargo_dev`); the
    /// arguments given to the command are appended.
    Cargo(&'static [&'static str]),
    /// A command written in Rust, given the root and the arguments.
    Own(fn(&Path, &[OsString]) -> u8),
    /// Commands and programs one after another, stopping at the first that fails. Takes no
    /// arguments.
    Sequence(&'static [Part]),
}

enum Part {
    Task(&'static str),
    Run(&'static [&'static str]),
    Cargo(&'static [&'static str]),
}

/// One program a command runs, with every command of a sequence expanded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Run(&'static [&'static str]),
    Cargo(&'static [&'static str]),
    /// The command of this name, written in Rust.
    Own(&'static str),
}

impl Step {
    fn run(self, root: &Path, args: &[OsString]) -> u8 {
        match self {
            Self::Run(argv) => {
                let mut all: Vec<OsString> = argv[1..].iter().map(OsString::from).collect();
                all.extend(args.iter().cloned());
                process::run(root, OsStr::new(argv[0]), &all)
            }
            Self::Cargo(cargo_args) => {
                let mut all: Vec<OsString> = cargo_args.iter().map(OsString::from).collect();
                all.extend(args.iter().cloned());
                cargo_dev::run(root, &all)
            }
            Self::Own(name) => match find(name).map(|task| &task.plan) {
                Some(Plan::Own(main)) => main(root, args),
                _ => unreachable!("{name} is a command written in Rust"),
            },
        }
    }

    /// The command line, for the tests: `cargo …` for a cargo step, `cargo xtask <name>` for
    /// a command written in Rust.
    #[cfg(test)]
    fn line(self) -> String {
        match self {
            Self::Run(argv) => argv.join(" "),
            Self::Cargo(args) => format!("cargo {}", args.join(" ")),
            Self::Own(name) => format!("cargo xtask {name}"),
        }
    }
}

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
        plan: Plan::Cargo(&[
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
        plan: Plan::Cargo(&[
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
        plan: Plan::Cargo(&[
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
        plan: Plan::Cargo(&[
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
        plan: Plan::Cargo(&[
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
        plan: Plan::Cargo(&[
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
        plan: Plan::Cargo(&[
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
        name: "build:release",
        about:
            "the release binary for com.example.mediatagger (the user's library) in src-gpui/target",
        plan: Plan::Own(release::main),
    },
    Task {
        name: "gpui:build:e2e",
        about: "the E2E-profile binary in src-gpui/target-e2e; --release for a measurement build",
        plan: Plan::Own(build_e2e::main),
    },
    Task {
        name: "gpui:control",
        about: "the window driver: start a session on a private Xvfb, then its commands (help)",
        plan: Plan::Own(gpui_control::main),
    },
    Task {
        name: "test:e2e:gpui",
        about: "the session test through one real window (display-bound, serial); --tier, --spec, --list",
        plan: Plan::Own(e2e::main),
    },
    Task {
        name: "gpui:dev",
        about: "the application on its development profile; arguments go to cargo run",
        plan: Plan::Cargo(&[
            "run",
            "--manifest-path",
            "src-gpui/Cargo.toml",
            "--locked",
            "-p",
            "media_tagger_gpui",
        ]),
    },
    Task {
        name: "locale:check",
        about: "every locale file keeps the keys, types and placeholders of en.json (offline)",
        plan: Plan::Own(locale::check_main),
    },
    Task {
        name: "locale:generate",
        about: "fill the locale files with machine translations (network via curl); --overwrite",
        plan: Plan::Own(locale::generate_main),
    },
    Task {
        name: "mutants",
        about:
            "mutation testing of the core and the client, only in its bubblewrap sandbox (ADR 0073)",
        plan: Plan::Own(mutants::run_main),
    },
    Task {
        name: "mutants:install",
        about: "cargo-mutants into src-gpui/target-mutants/tools, built in the sandbox",
        plan: Plan::Own(mutants::install_main),
    },
    Task {
        name: "mutants:sandbox-check",
        about: "the sandbox probe of the mutation runs alone (every run starts with it)",
        plan: Plan::Own(mutants::sandbox_check_main),
    },
    Task {
        name: "measure",
        about: "read-only tools of a measurement session: fingerprint <dir> | frames <log> | memory <pid>",
        plan: Plan::Own(measure::main),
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
            Part::Cargo(&[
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
            Part::Task("locale:check"),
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
                "e2e/gpui",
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
pub fn run(task: &'static Task, root: &Path, args: &[OsString]) -> u8 {
    if let Plan::Sequence(_) = task.plan {
        if !args.is_empty() {
            eprintln!("error: {} takes no arguments", task.name);
            return USAGE;
        }
        for step in steps(task) {
            let code = step.run(root, &[]);
            if code != 0 {
                return code;
            }
        }
        return 0;
    }
    steps(task)[0].run(root, args)
}

/// The programs a task runs, in order, with every command of a sequence expanded.
fn steps(task: &'static Task) -> Vec<Step> {
    match task.plan {
        Plan::Run(argv) => vec![Step::Run(argv)],
        Plan::Cargo(args) => vec![Step::Cargo(args)],
        Plan::Own(_) => vec![Step::Own(task.name)],
        Plan::Sequence(parts) => parts
            .iter()
            .flat_map(|part| match part {
                Part::Run(argv) => vec![Step::Run(argv)],
                Part::Cargo(args) => vec![Step::Cargo(args)],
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
                steps(task).iter().all(|step| match step {
                    Step::Run(argv) => !argv.is_empty(),
                    Step::Cargo(_) | Step::Own(_) => true,
                }),
                "{}",
                task.name
            );
        }
    }

    #[test]
    fn quality_runs_the_checks_in_the_order_of_package_json() {
        let programs: Vec<String> = steps(find("quality").expect("quality"))
            .into_iter()
            .map(Step::line)
            .collect();
        let position = |needle: &str| {
            programs
                .iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle} in {programs:#?}"))
        };
        let order = [
            "cargo xtask locale:check",
            "bun run lint",
            "bun run format:check",
            "cargo fmt",
            "cargo clippy",
            "lock-sources.py",
            "cargo audit",
            "test_gpui_*.py",
            "test_lock_sources.py",
            "-p xtask",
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
        assert_eq!(
            all[quality.len() + 1],
            Step::Run(&["node", "e2e/gpui/gpui-e2e.js"])
        );
        assert_eq!(all.len(), quality.len() + 2);
    }
}
