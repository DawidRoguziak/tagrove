//! The xtask binary as a process: run with a fake repository root as its working directory
//! and fake programs first on its `PATH`, each of which records how it was called.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};

const MARKERS: [&str; 3] = [
    "src-gpui/Cargo.toml",
    "rust-toolchain.toml",
    "src-gpui/crates/media_tagger_gpui/src/identity.rs",
];

/// A fake checkout: the marker files of the root and a `bin/` of fake programs.
struct Checkout {
    directory: tempfile::TempDir,
}

impl Checkout {
    fn new() -> Self {
        let checkout = Self::bare();
        for marker in MARKERS {
            let path = checkout.root().join(marker);
            fs::create_dir_all(path.parent().expect("a parent")).expect("create the parent");
            fs::write(path, "").expect("write the marker");
        }
        checkout
    }

    /// A directory without the markers.
    fn bare() -> Self {
        let directory = tempfile::tempdir().expect("temporary directory");
        fs::create_dir(directory.path().join("bin")).expect("create bin");
        Self { directory }
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn bin(&self) -> PathBuf {
        self.root().join("bin")
    }

    fn log(&self) -> PathBuf {
        self.root().join("calls.log")
    }

    /// A fake program that appends `<name> <args…>` to the log, then runs `body`.
    fn program(&self, name: &str, body: &str) {
        let path = self.bin().join(name);
        let log = self.log();
        fs::write(
            &path,
            format!(
                "#!/bin/sh\necho \"{name} $*\" >> '{}'\n{body}\n",
                log.display()
            ),
        )
        .expect("write the program");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("make it executable");
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
        command
            .args(args)
            .current_dir(self.root())
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin().display()));
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("run xtask")
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.log())
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_command_runs_its_program_from_the_root_with_the_arguments_appended() {
    let checkout = Checkout::new();
    checkout.program("cargo", "pwd >> \"$0.cwd\"");

    let output = checkout.run(&["audit:rust", "--no-fetch"]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        checkout.calls(),
        ["cargo audit --file src-gpui/Cargo.lock --no-fetch"]
    );
    let cwd = fs::read_to_string(checkout.bin().join("cargo.cwd")).expect("the program ran");
    assert_eq!(
        Path::new(cwd.trim()).canonicalize().expect("cwd"),
        checkout.root().canonicalize().expect("root")
    );
    assert!(stderr(&output).contains("$ cargo audit --file src-gpui/Cargo.lock --no-fetch"));
}

#[test]
fn one_leading_double_dash_is_dropped() {
    let checkout = Checkout::new();
    checkout.program("cargo", "");

    assert!(checkout
        .run(&["audit:rust", "--", "--no-fetch"])
        .status
        .success());
    assert!(checkout
        .run(&["audit:rust", "--", "--", "x"])
        .status
        .success());

    assert_eq!(
        checkout.calls(),
        [
            "cargo audit --file src-gpui/Cargo.lock --no-fetch",
            "cargo audit --file src-gpui/Cargo.lock -- x"
        ]
    );
}

#[test]
fn the_exit_code_of_the_program_is_passed_through() {
    let checkout = Checkout::new();
    checkout.program("python3", "exit 7");
    assert_eq!(checkout.run(&["lock:sources"]).status.code(), Some(7));

    checkout.program("python3", "kill -TERM $$");
    assert_eq!(checkout.run(&["lock:sources"]).status.code(), Some(143));

    checkout.program("python3", "kill -KILL $$");
    assert_eq!(checkout.run(&["lock:sources"]).status.code(), Some(137));
}

#[test]
fn a_program_that_cannot_be_started_gives_127() {
    let checkout = Checkout::new();
    let output = checkout
        .command(&["lock:sources"])
        .env("PATH", checkout.bin())
        .output()
        .expect("run xtask");

    assert_eq!(output.status.code(), Some(127));
    assert!(
        stderr(&output).contains("error: cannot run python3:"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn outside_the_repository_root_nothing_runs() {
    let checkout = Checkout::bare();
    checkout.program("cargo", "");

    let output = checkout.run(&["rust:fmt"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("error: run cargo xtask from the repository root"),
        "{}",
        stderr(&output)
    );
    assert!(checkout.calls().is_empty());
}

#[test]
fn an_unknown_command_or_none_lists_the_commands_and_gives_64() {
    let checkout = Checkout::new();
    for args in [&["no:such-command"][..], &[]] {
        let output = checkout.run(args);
        assert_eq!(output.status.code(), Some(64), "{args:?}");
        assert!(
            stderr(&output).contains("Usage: cargo xtask <command>"),
            "{args:?}"
        );
        assert!(stderr(&output).contains("  test:rust "), "{args:?}");
    }
    let help = checkout.run(&["help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("  quality "));
}

#[test]
fn a_sequence_stops_at_the_first_failure_and_takes_no_arguments() {
    let checkout = Checkout::new();
    for name in ["node", "bun", "cargo"] {
        checkout.program(name, "");
    }
    checkout.program(
        "python3",
        r#"case "$1" in scripts/lock-sources.py) exit 3;; esac"#,
    );

    let output = checkout.run(&["quality"]);

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    let calls = checkout.calls();
    let programs: Vec<&str> = calls
        .iter()
        .map(|call| call.split(' ').next().unwrap_or(""))
        .collect();
    assert_eq!(
        programs,
        ["node", "node", "bun", "bun", "cargo", "cargo", "python3"],
        "{calls:#?}"
    );
    assert_eq!(
        calls.last().map(String::as_str),
        Some("python3 scripts/lock-sources.py")
    );

    let output = checkout.run(&["quality", "x"]);
    assert_eq!(output.status.code(), Some(64));
    assert!(stderr(&output).contains("error: quality takes no arguments"));
}

#[test]
fn a_child_does_not_see_the_variables_of_xtasks_own_package() {
    let checkout = Checkout::new();
    checkout.program("python3", "env > \"$0.env\"");

    let output = checkout
        .command(&["lock:sources"])
        .env("CARGO_PKG_NAME", "xtask")
        .env("CARGO_MANIFEST_DIR", "/nowhere")
        .env("CARGO_BIN_NAME", "xtask")
        .env("CARGO_TARGET_DIR", "/kept")
        .output()
        .expect("run xtask");

    assert!(output.status.success());
    let env = fs::read_to_string(checkout.bin().join("python3.env")).expect("the program ran");
    for name in ["CARGO_PKG_NAME=", "CARGO_MANIFEST_DIR=", "CARGO_BIN_NAME="] {
        assert!(!env.lines().any(|line| line.starts_with(name)), "{name}");
    }
    assert!(env.lines().any(|line| line == "CARGO_TARGET_DIR=/kept"));
}

/// The child gets SIGINT from the terminal's process group; xtask itself waits for the child
/// and passes on its code, and the child does not inherit an ignored SIGINT.
#[test]
fn an_interrupt_of_xtask_waits_for_the_child_which_keeps_the_default_disposition() {
    let checkout = Checkout::new();
    let started = checkout.root().join("started");
    let go = checkout.root().join("go");
    checkout.program(
        "python3",
        &format!(
            // The loop also ends when the temporary checkout is gone, so a failed assertion
            // leaves no shell behind.
            "grep '^SigIgn:' /proc/$$/status > \"$0.sigign\"\ntouch '{started}'\nwhile [ ! -e '{go}' ] && [ -e '{started}' ]; do sleep 0.05; done\nexit 5",
            started = started.display(),
            go = go.display()
        ),
    );

    let mut child = checkout
        .command(&["lock:sources"])
        .spawn()
        .expect("start xtask");
    wait_for(&started);
    let pid = libc::pid_t::try_from(child.id()).expect("a pid");
    // SAFETY: a signal to the xtask process this test started.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        child.try_wait().expect("try_wait").is_none(),
        "xtask ended on SIGINT"
    );
    fs::write(&go, "").expect("let the child end");

    assert_eq!(child.wait().expect("wait").code(), Some(5));
    let ignored = fs::read_to_string(checkout.bin().join("python3.sigign")).expect("the mask");
    let mask = u64::from_str_radix(ignored.trim().trim_start_matches("SigIgn:").trim(), 16)
        .expect("a hex mask");
    assert_eq!(mask & (1 << (libc::SIGINT - 1)), 0, "{ignored}");
}

fn wait_for(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "{} never appeared",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Until Bun goes (ADR 0082, D9) a ported script of `package.json` is `cargo xtask <its name> --`:
/// the trailing `--` takes the place of the one `bun run <name> -- …` drops, so the arguments
/// reach the command as they reached the script before.
#[test]
fn the_package_scripts_that_xtask_runs_forward_to_the_command_of_their_name() {
    let help = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("help")
        .output()
        .expect("run xtask help");
    let help = String::from_utf8(help.stdout).expect("utf-8");
    let commands: Vec<&str> = help
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(commands.contains(&"quality"), "{help}");

    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../package.json");
    let package: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(package).expect("read package.json"))
            .expect("parse package.json");
    let scripts = package["scripts"].as_object().expect("scripts");
    for command in &commands {
        assert_eq!(
            scripts.get(*command).and_then(|script| script.as_str()),
            Some(format!("cargo xtask {command} --").as_str()),
            "{command}"
        );
    }
    for (name, script) in scripts {
        if script
            .as_str()
            .is_some_and(|script| script.contains("cargo xtask"))
        {
            assert!(commands.contains(&name.as_str()), "{name}: {script}");
        }
    }
    assert!(
        package.get("version").is_none(),
        "the version is [workspace.package].version alone"
    );
}

/// `/.cargo/config.toml` holds the alias and nothing else: no `[build]`, `[target]`, `[env]`
/// or `rustflags`, which would change fingerprints and reach the Docker and Flatpak builds
/// (ADR 0065, ADR 0082).
#[test]
fn the_cargo_config_of_the_repository_is_only_the_xtask_alias() {
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cargo/config.toml");
    let text = fs::read_to_string(&config).expect("read .cargo/config.toml");
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(
        lines,
        [
            "[alias]",
            r#"xtask = "run --manifest-path src-gpui/Cargo.toml --locked --quiet -p xtask --""#
        ]
    );
}
