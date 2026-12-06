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

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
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
    // The first step, `locale:check`, is Rust and reads the locale files of the checkout.
    copy_directory(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/media_tagger_client/locales"),
        &checkout
            .root()
            .join("src-gpui/crates/media_tagger_client/locales"),
    );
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
        ["bun", "bun", "cargo", "cargo", "python3"],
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

/// `locale:check` reads the locale files of the checkout it runs in and reports a broken one
/// the way the JavaScript tool did (one error per line on stderr, exit 1).
#[test]
fn locale_check_validates_the_locale_files_of_the_root() {
    let checkout = Checkout::new();
    let locales = checkout
        .root()
        .join("src-gpui/crates/media_tagger_client/locales");
    copy_directory(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/media_tagger_client/locales"),
        &locales,
    );

    let output = checkout.run(&["locale:check"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "Locale contract valid for 11 languages.\n");

    let path = locales.join("pl.json");
    let mut pl: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("read pl.json")).expect("parse");
    pl.as_object_mut().expect("an object").remove("lightbox");
    pl["extraKey"] = serde_json::json!("x");
    fs::write(&path, serde_json::to_string_pretty(&pl).expect("serialize")).expect("write");

    let output = checkout.run(&["locale:check"]);
    assert_eq!(output.status.code(), Some(1));
    let errors = stderr(&output);
    assert!(
        errors.contains("pl: missing lightbox.deleteConfirm.confirmWord\n"),
        "{errors}"
    );
    assert!(errors.ends_with("pl: extra extraKey\n"), "{errors}");
    assert!(stdout(&output).is_empty());

    let output = checkout.run(&["locale:check", "x"]);
    assert_eq!(output.status.code(), Some(64));
    let output = checkout.run(&["locale:generate", "--force", "x"]);
    assert_eq!(output.status.code(), Some(64));
    assert!(stderr(&output).contains("error: Unknown option(s): --force, x"));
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

fn copy_directory(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create the directory");
    for entry in fs::read_dir(from).expect("read the directory") {
        let entry = entry.expect("directory entry");
        fs::copy(entry.path(), to.join(entry.file_name())).expect("copy the file");
    }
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

/// The mold wrapper of the development commands: `rust:check` (like `test:*` and `gpui:dev`)
/// runs `mold -run cargo …` when mold is on `PATH`, plain cargo with `TAGROVE_LINKER=default`
/// or without mold, and passes the arguments and the exit code of cargo through.
#[test]
fn the_development_commands_pass_the_arguments_and_the_exit_code_of_cargo_through() {
    let checkout = Checkout::new();
    checkout.program("cargo", "exit \"$CARGO_EXIT\"");

    let output = checkout
        .command(&["rust:check", "--quiet"])
        .env("PATH", checkout.bin())
        .env("CARGO_EXIT", "3")
        .env("TAGROVE_LINKER", "default")
        .output()
        .expect("run xtask");

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert_eq!(
        checkout.calls(),
        ["cargo check --manifest-path src-gpui/Cargo.toml --all-targets --all-features --locked --quiet"]
    );
}

#[test]
fn the_development_commands_link_with_mold_unless_tagrove_linker_is_default() {
    let checkout = Checkout::new();
    checkout.program("cargo", "");
    checkout.program("mold", "exit 4");

    let wrapped = checkout
        .command(&["test:client"])
        .env("PATH", checkout.bin())
        .env_remove("TAGROVE_LINKER")
        .output()
        .expect("run xtask");
    assert_eq!(wrapped.status.code(), Some(4), "{}", stderr(&wrapped));
    let mold = checkout.bin().join("mold");
    assert!(
        stderr(&wrapped).contains(&format!("$ {} -run cargo nextest run", mold.display())),
        "{}",
        stderr(&wrapped)
    );

    for linker in ["mold", ""] {
        let kept = checkout
            .command(&["gpui:dev"])
            .env("PATH", checkout.bin())
            .env("TAGROVE_LINKER", linker)
            .output()
            .expect("run xtask");
        assert_eq!(kept.status.code(), Some(4), "{linker:?}");
    }

    let plain = checkout
        .command(&["test:client"])
        .env("PATH", checkout.bin())
        .env("TAGROVE_LINKER", "default")
        .output()
        .expect("run xtask");
    assert_eq!(plain.status.code(), Some(0), "{}", stderr(&plain));

    assert_eq!(
        checkout.calls(),
        [
            "mold -run cargo nextest run --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_client",
            "mold -run cargo run --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui",
            "mold -run cargo run --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui",
            "cargo nextest run --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_client",
        ]
    );
}

const RELEASE_IDENTIFIER: &str = "com.example.mediatagger";
const E2E_IDENTIFIER: &str = "com.example.mediatagger.gpui.e2e";
const DEV_IDENTIFIER: &str = "com.example.mediatagger.gpui.dev";
const SOURCES: &str = "src-gpui/crates/media_tagger_gpui/src";

/// A fake checkout for the build commands: the real `identity.rs` and `profile.rs`, and a fake
/// `cargo` that records its arguments in `calls` and its target directory and identifier in
/// `environment`, then writes a binary that answers `--identifier` with the identifier it was
/// built for. `FAIL_CARGO` makes it fail, `SKIP_BINARY` writes no binary and `FAKE_IDENTIFIER`
/// bakes another identifier.
struct BuildCheckout {
    checkout: Checkout,
}

impl BuildCheckout {
    fn new() -> Self {
        let checkout = Checkout::new();
        let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/media_tagger_gpui/src");
        for file in ["identity.rs", "profile.rs"] {
            fs::copy(sources.join(file), checkout.root().join(SOURCES).join(file))
                .expect("copy a source of the adapter");
        }
        let cargo = checkout.bin().join("cargo");
        fs::write(
            &cargo,
            [
                "#!/bin/sh",
                "set -eu",
                r#"printf "%s\n" "$*" >> calls"#,
                r#"printf "%s %s\n" "$CARGO_TARGET_DIR" "$MEDIATAGGER_GPUI_IDENTIFIER" >> environment"#,
                r#"[ "$FAIL_CARGO" = 0 ] || exit "$FAIL_CARGO""#,
                r#"[ "$SKIP_BINARY" = 0 ] || exit 0"#,
                "profile=debug",
                r#"case " $* " in *" --release "*) profile=release ;; esac"#,
                r#"mkdir -p "$CARGO_TARGET_DIR/$profile""#,
                r#"identifier="$MEDIATAGGER_GPUI_IDENTIFIER""#,
                r#"[ -z "$FAKE_IDENTIFIER" ] || identifier="$FAKE_IDENTIFIER""#,
                r##"printf "#!/bin/sh\necho %s\n" "$identifier" > "$CARGO_TARGET_DIR/$profile/media_tagger_gpui""##,
                r#"chmod +x "$CARGO_TARGET_DIR/$profile/media_tagger_gpui""#,
                "",
            ]
            .join("\n"),
        )
        .expect("write the fake cargo");
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).expect("make it executable");
        Self { checkout }
    }

    /// The root as xtask sees it (its working directory, with symbolic links resolved).
    fn root(&self) -> PathBuf {
        self.checkout.root().canonicalize().expect("the root")
    }

    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut command = self.checkout.command(args);
        command
            .env("FAIL_CARGO", "0")
            .env("SKIP_BINARY", "0")
            .env("FAKE_IDENTIFIER", "")
            .env("MEDIATAGGER_GPUI_IDENTIFIER", DEV_IDENTIFIER)
            .env("CARGO_TARGET_DIR", "/elsewhere")
            .env("TAGROVE_LINKER", "mold");
        for (name, value) in env {
            command.env(name, value);
        }
        command.output().expect("run xtask")
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.checkout.root().join(name)).unwrap_or_default()
    }

    fn edit(&self, file: &str, from: &str, to: &str) {
        let path = self.checkout.root().join(SOURCES).join(file);
        let text = fs::read_to_string(&path).expect("read the source");
        assert!(text.contains(from), "{file} names {from}");
        fs::write(&path, text.replace(from, to)).expect("write the source");
    }

    fn release_binary(&self) -> PathBuf {
        self.checkout
            .root()
            .join("src-gpui/target/release/media_tagger_gpui")
    }

    fn e2e_binary(&self, profile: &str) -> PathBuf {
        self.checkout
            .root()
            .join("src-gpui/target-e2e")
            .join(profile)
            .join("media_tagger_gpui")
    }

    fn exists(&self, path: &str) -> bool {
        self.checkout.root().join(path).exists()
    }
}

fn identifier_of(binary: &Path) -> String {
    let output = Command::new(binary)
        .arg("--identifier")
        .output()
        .expect("run the binary");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn build_release_builds_the_locked_optimized_adapter_for_the_release_identifier_in_src_gpui_target()
{
    let fixture = BuildCheckout::new();

    let output = fixture.run(&["build:release"], &[]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let root = fixture.root();
    assert_eq!(
        fixture.read("calls"),
        format!(
            "build --manifest-path {} --locked --release -p media_tagger_gpui\n",
            root.join("src-gpui/Cargo.toml").display()
        )
    );
    assert_eq!(
        fixture.read("environment"),
        format!(
            "{} {RELEASE_IDENTIFIER}\n",
            root.join("src-gpui/target").display()
        )
    );
    assert_eq!(
        identifier_of(&fixture.release_binary()),
        format!("{RELEASE_IDENTIFIER}\n")
    );
    assert!(!fixture.exists("src-gpui/target-e2e"));
    assert_eq!(
        stdout(&output),
        format!(
            "Release binary for {RELEASE_IDENTIFIER}: src-gpui/target/release/media_tagger_gpui\n"
        )
    );
}

#[test]
fn build_release_deletes_and_reports_a_binary_that_names_another_identifier() {
    for other in [DEV_IDENTIFIER, "com.example.mediatagger.dev"] {
        let fixture = BuildCheckout::new();

        let output = fixture.run(&["build:release"], &[("FAKE_IDENTIFIER", other)]);

        assert_eq!(output.status.code(), Some(1), "{other}");
        assert!(
            stderr(&output).contains(&format!(
                "error: Release build produced a binary for \"{other}\" instead of {RELEASE_IDENTIFIER}"
            )),
            "{}",
            stderr(&output)
        );
        assert!(!fixture.release_binary().exists());
    }
}

#[test]
fn build_release_refuses_an_identity_file_without_the_release_identifier_before_cargo_runs() {
    let fixture = BuildCheckout::new();
    fixture.edit(
        "identity.rs",
        &format!("\"{RELEASE_IDENTIFIER}\""),
        "\"com.example.other\"",
    );

    let output = fixture.run(&["build:release"], &[]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("error: Refusing release build: identity.rs does not name the release identifier com.example.mediatagger"),
        "{}",
        stderr(&output)
    );
    assert_eq!(fixture.read("calls"), "");
}

#[test]
fn build_release_refuses_an_argument_before_cargo_runs() {
    let fixture = BuildCheckout::new();

    for args in [
        &["build:release", "--debug"][..],
        &["build:release", "--", "--release"],
    ] {
        let output = fixture.run(args, &[]);

        assert_eq!(output.status.code(), Some(64), "{args:?}");
        assert!(
            stderr(&output).contains("Usage: cargo xtask build:release"),
            "{}",
            stderr(&output)
        );
    }
    assert_eq!(fixture.read("calls"), "");
}

#[test]
fn build_release_reports_a_failed_or_empty_build_and_leaves_no_stale_binary() {
    let fixture = BuildCheckout::new();
    assert_eq!(fixture.run(&["build:release"], &[]).status.code(), Some(0));
    assert!(fixture.release_binary().exists());

    let failed = fixture.run(&["build:release"], &[("FAIL_CARGO", "101")]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(stderr(&failed).contains("error: Release build failed"));
    assert!(
        !fixture.release_binary().exists(),
        "the binary of the previous build is removed first"
    );

    let empty = fixture.run(&["build:release"], &[("SKIP_BINARY", "1")]);
    assert_eq!(empty.status.code(), Some(1));
    assert!(
        stderr(&empty).contains(&format!(
            "error: Release build did not create the binary: {}",
            fixture
                .root()
                .join("src-gpui/target/release/media_tagger_gpui")
                .display()
        )),
        "{}",
        stderr(&empty)
    );
}

#[test]
fn gpui_build_e2e_builds_the_locked_adapter_for_the_e2e_identifier_in_its_own_target_directory() {
    let fixture = BuildCheckout::new();

    let output = fixture.run(&["gpui:build:e2e"], &[]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let root = fixture.root();
    assert_eq!(
        fixture.read("calls"),
        format!(
            "build --manifest-path {} --locked -p media_tagger_gpui\n",
            root.join("src-gpui/Cargo.toml").display()
        )
    );
    assert_eq!(
        fixture.read("environment"),
        format!(
            "{} {E2E_IDENTIFIER}\n",
            root.join("src-gpui/target-e2e").display()
        )
    );
    assert_eq!(
        identifier_of(&fixture.e2e_binary("debug")),
        format!("{E2E_IDENTIFIER}\n")
    );
    assert!(!fixture.exists("src-gpui/target"));
    assert_eq!(stdout(&output), "");
}

#[test]
fn gpui_build_e2e_release_builds_the_same_profile_optimized_beside_the_debug_binary() {
    let fixture = BuildCheckout::new();
    assert_eq!(fixture.run(&["gpui:build:e2e"], &[]).status.code(), Some(0));

    // `bun run gpui:build:e2e --release` reaches xtask as `gpui:build:e2e -- --release`.
    let output = fixture.run(&["gpui:build:e2e", "--", "--release"], &[]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let root = fixture.root();
    assert_eq!(
        fixture.read("calls").lines().nth(1),
        Some(
            format!(
                "build --manifest-path {} --locked -p media_tagger_gpui --release",
                root.join("src-gpui/Cargo.toml").display()
            )
            .as_str()
        )
    );
    assert_eq!(
        fixture.read("environment"),
        format!(
            "{} {E2E_IDENTIFIER}\n",
            root.join("src-gpui/target-e2e").display()
        )
        .repeat(2)
    );
    assert_eq!(
        identifier_of(&fixture.e2e_binary("release")),
        format!("{E2E_IDENTIFIER}\n")
    );
    assert!(
        fixture.e2e_binary("debug").exists(),
        "the debug binary stays"
    );

    // A release binary for another identifier is deleted like a debug one.
    let wrong = fixture.run(
        &["gpui:build:e2e", "--release"],
        &[("FAKE_IDENTIFIER", DEV_IDENTIFIER)],
    );
    assert_eq!(wrong.status.code(), Some(1));
    assert!(!fixture.e2e_binary("release").exists());
}

#[test]
fn gpui_build_e2e_refuses_any_other_argument_before_cargo_runs() {
    for args in [&["--debug"][..], &["--release", "--release"], &["release"]] {
        let fixture = BuildCheckout::new();
        let mut all = vec!["gpui:build:e2e"];
        all.extend(args);

        let output = fixture.run(&all, &[]);

        assert_eq!(output.status.code(), Some(64), "{args:?}");
        assert!(
            stderr(&output).contains("Usage: cargo xtask gpui:build:e2e [--release]"),
            "{}",
            stderr(&output)
        );
        assert_eq!(fixture.read("calls"), "");
    }
}

#[test]
fn gpui_build_e2e_refuses_a_profile_list_without_the_e2e_profile_before_cargo_runs() {
    for removed in [E2E_IDENTIFIER, "Tagrove GPUI E2E"] {
        let fixture = BuildCheckout::new();
        for file in ["profile.rs", "identity.rs"] {
            let path = fixture.checkout.root().join(SOURCES).join(file);
            let text = fs::read_to_string(&path).expect("read the source");
            fs::write(&path, text.replace(removed, "removed")).expect("write the source");
        }

        let output = fixture.run(&["gpui:build:e2e"], &[]);

        assert_eq!(output.status.code(), Some(1), "{removed}");
        assert!(
            stderr(&output).contains("error: Refusing GPUI E2E build"),
            "{}",
            stderr(&output)
        );
        assert_eq!(fixture.read("calls"), "");
    }
}

#[test]
fn gpui_build_e2e_deletes_and_reports_a_binary_built_for_another_identifier() {
    let fixture = BuildCheckout::new();

    let output = fixture.run(&["gpui:build:e2e"], &[("FAKE_IDENTIFIER", DEV_IDENTIFIER)]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains(&format!(
            "error: GPUI E2E build produced a binary for \"{DEV_IDENTIFIER}\" instead of {E2E_IDENTIFIER}"
        )),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.e2e_binary("debug").exists());
}

#[test]
fn gpui_build_e2e_reports_a_failed_or_empty_build_and_leaves_no_stale_binary() {
    let fixture = BuildCheckout::new();
    assert_eq!(fixture.run(&["gpui:build:e2e"], &[]).status.code(), Some(0));
    assert!(fixture.e2e_binary("debug").exists());

    let failed = fixture.run(&["gpui:build:e2e"], &[("FAIL_CARGO", "101")]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(stderr(&failed).contains("error: GPUI E2E build failed"));
    assert!(
        !fixture.e2e_binary("debug").exists(),
        "the binary of the previous build is removed first"
    );

    let empty = fixture.run(&["gpui:build:e2e"], &[("SKIP_BINARY", "1")]);
    assert_eq!(empty.status.code(), Some(1));
    assert!(
        stderr(&empty).contains(&format!(
            "error: GPUI E2E build did not create the isolated binary: {}",
            fixture
                .root()
                .join("src-gpui/target-e2e/debug/media_tagger_gpui")
                .display()
        )),
        "{}",
        stderr(&empty)
    );
}

/// The mutation commands refuse what the former script refused, before any tool runs: an
/// argument of `mutants:install` or `mutants:sandbox-check` (usage, 64), `--in-place` and an
/// unknown option (`mutants: <message>`, 1), and a missing sandbox tool, before the scratch
/// directory is created (ADR 0073).
#[test]
fn the_mutation_commands_refuse_before_any_tool_runs() {
    let checkout = Checkout::new();
    for name in ["bwrap", "systemd-run", "systemctl", "git", "cargo", "du"] {
        checkout.program(name, "exit 0");
    }
    let usage = "usage: cargo xtask mutants [options] | mutants:install | mutants:sandbox-check\n";
    for args in [
        &["mutants:install", "x"][..],
        &["mutants:sandbox-check", "--list"],
    ] {
        let output = checkout.run(args);
        assert_eq!(output.status.code(), Some(64), "{args:?}");
        assert_eq!(stderr(&output), usage, "{args:?}");
    }
    for (args, message) in [
        (
            &["mutants", "--in-place"][..],
            "mutants: --in-place is refused: mutants never touch the working tree (ADR 0073)\n",
        ),
        (
            &["mutants", "--", "--crate", "gpui"],
            "mutants: --crate takes core or client; the GPUI adapter is out of scope (ADR 0073)\n",
        ),
        (
            &["mutants", "-p", "media_tagger_gpui"],
            "mutants: unknown option -p\n",
        ),
    ] {
        let output = checkout.run(args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(stderr(&output), message, "{args:?}");
    }
    assert!(checkout.calls().is_empty(), "{:?}", checkout.calls());

    for args in [
        &["mutants"][..],
        &["mutants:install"],
        &["mutants:sandbox-check"],
    ] {
        let output = checkout
            .command(args)
            .env("PATH", checkout.bin().join("none"))
            .output()
            .expect("run xtask");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(
            stderr(&output),
            "mutants: missing bwrap, systemd-run, systemctl: mutants never run without the sandbox\n",
            "{args:?}"
        );
    }
    assert!(!checkout.root().join("src-gpui/target-mutants").exists());
    assert!(checkout.calls().is_empty(), "{:?}", checkout.calls());
}

/// `measure` is a command written in Rust: its answer is the JSON the JavaScript tool printed
/// (two-space indent, whole numbers without a fraction), a wrong use is a usage error (64) with
/// the help on stderr and a failure to read is 1. No program of the checkout's `PATH` is run.
#[test]
fn measure_prints_json_for_a_directory_and_a_frame_log_and_refuses_a_wrong_use() {
    let checkout = Checkout::new();
    fs::create_dir(checkout.root().join("media")).expect("create media");
    fs::write(checkout.root().join("media/a.png"), "1234").expect("write");
    fs::write(
        checkout.root().join("frames.log"),
        "1 1000 250\n2 17600 300\n3 17900 9000\n",
    )
    .expect("write the log");

    let output = checkout.run(&["measure", "fingerprint", "media"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let fingerprint: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("JSON");
    assert_eq!(fingerprint["files"], 1);
    assert_eq!(fingerprint["bytes"], "4");
    assert_eq!(fingerprint["sha256"].as_str().map(str::len), Some(64));
    assert!(stdout(&output).starts_with("{\n  \"files\": 1,\n  \"bytes\": \"4\",\n"));

    let output = checkout.run(&["measure", "frames", "frames.log", "0", "3"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stdout(&output).contains("  \"spanMs\": 25.9,\n  \"tookMs\": {\n    \"mean\": 3.18,\n    \"p50\": 0.3,\n    \"p95\": 9,\n"),
        "{}",
        stdout(&output)
    );

    for args in [
        &["measure"][..],
        &["measure", "fingerprint"],
        &["measure", "frames", "frames.log", "x"],
        &["measure", "memory", "self"],
    ] {
        let output = checkout.run(args);
        assert_eq!(output.status.code(), Some(64), "{args:?}");
        assert!(
            stderr(&output).contains("Usage: cargo xtask measure <command>"),
            "{args:?}"
        );
        assert!(stdout(&output).is_empty(), "{args:?}");
    }
    let output = checkout.run(&["measure", "fingerprint", "missing"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).starts_with("ENOENT: no such file or directory, realpath"));
}
