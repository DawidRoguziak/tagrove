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

/// The commands of xtask whose `package.json` script still runs JavaScript: the Rust runner of the
/// session test holds the smoke alone until stage 6b of the plan tooling-in-rust ports the other
/// specs and switches the script.
const NOT_YET_FORWARDED: [(&str, &str); 1] = [("test:e2e:gpui", "node ./e2e/gpui/gpui-e2e.js")];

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
        if let Some((_, script)) = NOT_YET_FORWARDED.iter().find(|(name, _)| name == command) {
            assert_eq!(
                scripts.get(*command).and_then(|script| script.as_str()),
                Some(*script),
                "{command}"
            );
            continue;
        }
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

// ---- gpui:control ------------------------------------------------------------------------------
// The port of e2e/gpui/guards.test.js (the driver's part): every refusal comes before anything
// is built, locked or started, so no case needs a display. The interrupted start gets as far
// as its Xvfb with stand-ins for the tools.

const CONTROL_LOCK: &str = "artifacts/gpui-control/active.lock";
const SESSION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

impl BuildCheckout {
    /// `cargo xtask gpui:control …` with the fake cargo's switches off and no display of the
    /// caller.
    fn control(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut all = vec!["gpui:control"];
        all.extend_from_slice(args);
        let mut command = self.control_command(&all);
        for (name, value) in env {
            command.env(name, value);
        }
        command.output().expect("run xtask")
    }

    fn control_command(&self, args: &[&str]) -> Command {
        let mut command = self.checkout.command(args);
        command
            .env("FAIL_CARGO", "0")
            .env("SKIP_BINARY", "0")
            .env("FAKE_IDENTIFIER", "")
            .env_remove("FFMPEG_PATH")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("MEDIATAGGER_GPUI_IDENTIFIER");
        command
    }

    fn write(&self, name: &str, content: &str) {
        let path = self.checkout.root().join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create the parent");
        fs::write(path, content).expect("write");
    }

    /// The session folders under artifacts/gpui-control (everything but the lock).
    fn sessions(&self) -> Vec<String> {
        fs::read_dir(self.checkout.root().join("artifacts/gpui-control"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| name != "active.lock")
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Nothing was built or left behind by a refused start.
    fn assert_nothing_started(&self) {
        assert_eq!(self.read("calls"), "", "the build ran");
        assert_eq!(
            self.sessions(),
            Vec::<String>::new(),
            "a session folder was made"
        );
    }

    /// Stand-ins for the X tools, so that `start` gets as far as its Xvfb without a display:
    /// the tools say yes, and Xvfb records its process ID in `xvfb-started` and then never
    /// reports ready. The fake cargo builds a binary that names the E2E identifier.
    fn fake_session_tools(&self) {
        for tool in ["xauth", "xprop", "xdotool", "import", "magick", "ffmpeg"] {
            self.checkout.program(tool, "exit 0");
        }
        self.checkout.program(
            "Xvfb",
            "[ \"$1\" = \"-help\" ] && exit 0\necho \"$$\" >> xvfb-started\nexec sleep 30",
        );
    }

    fn xvfb_started(&self) -> Vec<i32> {
        self.read("xvfb-started")
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect()
    }
}

/// Stops what a failed interrupted-start test may have left: only the Xvfb stand-ins this copy
/// of the checkout started (their working directory is the copy).
struct XvfbStandIns<'a> {
    checkout: &'a BuildCheckout,
}

impl Drop for XvfbStandIns<'_> {
    fn drop(&mut self) {
        let root = self.checkout.root();
        for pid in self.checkout.xvfb_started() {
            let cwd = fs::read_link(format!("/proc/{pid}/cwd")).unwrap_or_default();
            let cwd = cwd.to_string_lossy().replace(" (deleted)", "");
            if pid > 1 && Path::new(&cwd) == root {
                // SAFETY: SIGKILL to a process of this test's own copy of the checkout.
                unsafe {
                    libc::kill(pid, libc::SIGKILL);
                }
            }
        }
    }
}

fn wait_until(what: &str, timeout: Duration, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn manifest_of(checkout: &BuildCheckout, session: &str) -> serde_json::Value {
    serde_json::from_str(&checkout.read(&format!("artifacts/gpui-control/{session}/session.json")))
        .expect("the manifest")
}

// guards.test.js: "a second GPUI session is refused and the first one's lock stays".
#[test]
fn a_second_gpui_session_is_refused_and_the_first_ones_lock_stays() {
    let checkout = BuildCheckout::new();
    let lock = format!("{{\"id\":\"{}\",\"pid\":1}}", "b".repeat(32));
    checkout.write(CONTROL_LOCK, &lock);

    let output = checkout.control(&["start"], &[]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(checkout.read(CONTROL_LOCK), lock);
    checkout.assert_nothing_started();
    assert!(
        stderr(&output).contains("A GPUI controller may already own this checkout"),
        "{}",
        stderr(&output)
    );
}

/// Starts `gpui:control start` with the stand-ins and waits until its Xvfb runs. Returns the
/// daemon, its Xvfb and its session.
fn start_until_xvfb(
    checkout: &BuildCheckout,
    extra: &[&str],
    stdin: std::process::Stdio,
) -> (std::process::Child, i32, String) {
    checkout.fake_session_tools();
    let mut args = vec!["gpui:control", "start"];
    args.extend_from_slice(extra);
    let mut daemon = checkout
        .control_command(&args)
        .stdin(stdin)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start the daemon");
    wait_until("the session's Xvfb", Duration::from_secs(60), || {
        !checkout.xvfb_started().is_empty() || matches!(daemon.try_wait(), Ok(Some(_)))
    });
    assert!(
        matches!(daemon.try_wait(), Ok(None)),
        "the daemon ended before its Xvfb: {}",
        {
            let mut text = String::new();
            if let Some(mut pipe) = daemon.stderr.take() {
                use std::io::Read;
                let _ = pipe.read_to_string(&mut text);
            }
            text
        }
    );
    let xvfb = checkout.xvfb_started()[0];
    let sessions = checkout.sessions();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    (daemon, xvfb, sessions[0].clone())
}

/// After the daemon ended: one Xvfb only and it is gone, the scratch root and the lock are
/// gone, and the manifest says the session stopped.
fn assert_cleaned_up(checkout: &BuildCheckout, xvfb: i32, session: &str, scratch: &Path) {
    // A display started after the cleanup began would write its line within a few milliseconds.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        checkout.xvfb_started(),
        vec![xvfb],
        "the cleanup was followed by another Xvfb"
    );
    assert!(
        !Path::new(&format!("/proc/{xvfb}")).exists(),
        "the session's Xvfb is still running"
    );
    assert!(!scratch.exists(), "the scratch root was left behind");
    assert!(!checkout.exists(CONTROL_LOCK), "the lock was left behind");
    assert_eq!(manifest_of(checkout, session)["status"], "stopped");
}

// guards.test.js: "a start interrupted while its Xvfb comes up starts no second display".
#[test]
fn a_start_interrupted_while_its_xvfb_comes_up_starts_no_second_display() {
    let checkout = BuildCheckout::new();
    let _stand_ins = XvfbStandIns {
        checkout: &checkout,
    };
    let (mut daemon, xvfb, session) = start_until_xvfb(&checkout, &[], std::process::Stdio::null());
    let scratch = PathBuf::from(
        manifest_of(&checkout, &session)["scratch"]
            .as_str()
            .expect("a scratch root"),
    );
    assert!(scratch.exists());

    // SAFETY: SIGTERM to the daemon this test started.
    unsafe {
        libc::kill(daemon.id() as libc::pid_t, libc::SIGTERM);
    }
    let status = daemon.wait().expect("the interrupted daemon");

    assert_eq!(status.code(), Some(143));
    assert_cleaned_up(&checkout, xvfb, &session, &scratch);
    assert!(
        checkout.read("calls").contains("build"),
        "the fake build ran"
    );
}

// ADR 0082 D11: a launcher that goes away ends its session (the IPC "disconnect" of Node).
#[test]
fn a_start_whose_standard_input_ends_stops_its_session_with_1() {
    let checkout = BuildCheckout::new();
    let _stand_ins = XvfbStandIns {
        checkout: &checkout,
    };
    let (mut daemon, xvfb, session) = start_until_xvfb(
        &checkout,
        &["--exit-with-stdin"],
        std::process::Stdio::piped(),
    );
    let scratch = PathBuf::from(
        manifest_of(&checkout, &session)["scratch"]
            .as_str()
            .expect("a scratch root"),
    );

    drop(daemon.stdin.take());
    let status = daemon.wait().expect("the daemon");

    assert_eq!(status.code(), Some(1));
    assert_cleaned_up(&checkout, xvfb, &session, &scratch);
}

// A launcher that dies takes all three pipes with it: the daemon's messages after that go to
// closed pipes, and a write that fails there must not end the process before its cleanup.
#[test]
fn a_start_whose_launcher_closes_every_pipe_still_cleans_up_and_exits_with_1() {
    let checkout = BuildCheckout::new();
    let _stand_ins = XvfbStandIns {
        checkout: &checkout,
    };
    let (mut daemon, xvfb, session) = start_until_xvfb(
        &checkout,
        &["--exit-with-stdin"],
        std::process::Stdio::piped(),
    );
    let scratch = PathBuf::from(
        manifest_of(&checkout, &session)["scratch"]
            .as_str()
            .expect("a scratch root"),
    );

    drop(daemon.stdout.take());
    drop(daemon.stderr.take());
    drop(daemon.stdin.take());
    let status = daemon.wait().expect("the daemon");

    assert_eq!(status.code(), Some(1));
    assert_cleaned_up(&checkout, xvfb, &session, &scratch);
}

// guards.test.js: "an input command is refused for a display that is not the session's own".
#[test]
fn an_input_command_is_refused_for_a_display_that_is_not_the_sessions_own() {
    let checkout = BuildCheckout::new();
    let socket = checkout.root().join("no-such-controller.sock");
    let session = |manifest: serde_json::Value| {
        let mut manifest = manifest;
        manifest["id"] = SESSION.into();
        manifest["status"] = "ready".into();
        manifest["socket"] = socket.to_string_lossy().into_owned().into();
        checkout.write(
            &format!("artifacts/gpui-control/{SESSION}/session.json"),
            &manifest.to_string(),
        );
    };

    // The display of the environment the command runs in is never a session's display.
    session(serde_json::json!({"display": ":97"}));
    for (env, message) in [
        (
            vec![("DISPLAY", ":97")],
            "Refusing input: :97 is the DISPLAY of the invoking environment",
        ),
        (
            vec![("DISPLAY", ":97.0")],
            "Refusing input: :97 is the DISPLAY of the invoking environment",
        ),
        (
            vec![("DISPLAY", ":0"), ("WAYLAND_DISPLAY", ":97")],
            "Refusing input: :97 is the Wayland session of the invoking environment",
        ),
    ] {
        let output = checkout.control(&["click", SESSION, "10", "10"], &env);
        assert_eq!(output.status.code(), Some(1), "{env:?}");
        assert!(
            stderr(&output).contains(message),
            "{env:?}: {}",
            stderr(&output)
        );
    }
    // A manifest without a display, or with one that may be a real desktop.
    for (manifest, message) in [
        (
            serde_json::json!({}),
            "Refusing input: the session manifest names no display",
        ),
        (
            serde_json::json!({"display": ":0"}),
            "Refusing input: \":0\" is not a private display",
        ),
        (
            serde_json::json!({"display": ":1"}),
            "Refusing input: \":1\" is not a private display",
        ),
        (
            serde_json::json!({"display": "host:97"}),
            "Refusing input: \"host:97\" is not a private display",
        ),
    ] {
        session(manifest);
        for args in [
            vec!["move", SESSION, "10", "10"],
            vec!["keys", SESSION, "Escape"],
            vec!["type", SESSION, "text"],
            vec!["wheel", SESSION, "10", "10", "1"],
        ] {
            let output = checkout.control(&args, &[("DISPLAY", ":0")]);
            assert_eq!(output.status.code(), Some(1), "{args:?}");
            assert!(
                stderr(&output).contains(message),
                "{args:?}: {}",
                stderr(&output)
            );
        }
    }
    // Observing needs no such proof at the client: it only reaches for the controller.
    session(serde_json::json!({"display": ":97"}));
    let probe = checkout.control(&["probe", SESSION], &[("DISPLAY", ":97")]);
    assert_eq!(probe.status.code(), Some(1));
    assert!(
        stderr(&probe).contains("is not reachable (ENOENT)"),
        "{}",
        stderr(&probe)
    );
    assert!(
        stderr(&probe).contains("Never delete a lock because a client cannot connect."),
        "{}",
        stderr(&probe)
    );
    // With a display of its own the input command gets as far as the controller.
    let reached = checkout.control(&["click", SESSION, "10", "10"], &[("DISPLAY", ":0")]);
    assert!(
        stderr(&reached).contains("is not reachable (ENOENT)"),
        "{}",
        stderr(&reached)
    );
    assert_eq!(checkout.read("calls"), "", "the build ran");
}

// guards.test.js: "unknown scenarios are refused before a session exists".
#[test]
fn unknown_scenarios_are_refused_before_a_session_exists() {
    let checkout = BuildCheckout::new();

    let output = checkout.control(&["start", "--scenario", "no-such-state"], &[]);

    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(
        text.contains("Unknown scenario no-such-state; known: "),
        "{text}"
    );
    assert!(text.contains("shell-empty, shell-empty-light"), "{text}");
    assert!(!checkout.exists(CONTROL_LOCK));
    checkout.assert_nothing_started();
}

// guards.test.js: "a build script that names another identifier / another window title is
// refused before the lock and the build". The identity is compiled into xtask; what a copy of
// the checkout can change are the sources of the adapter it reads (D6), so the edits are there.
// (The target directory and the binary path are compiled constants; validate_gpui_identity's
// unit tests refuse the development target and a binary outside the E2E target.)
#[test]
fn an_adapter_source_without_the_e2e_identity_is_refused_before_the_lock_and_the_build() {
    for (from, to, message) in [
        (
            "\"com.example.mediatagger.gpui.e2e\"",
            "\"com.example.mediatagger.gpui.dev\"",
            "does not allow the isolated identifier",
        ),
        (
            "\"Tagrove GPUI E2E\"",
            "\"Tagrove GPUI Dev\"",
            "without isolated window title: Tagrove GPUI E2E",
        ),
    ] {
        let checkout = BuildCheckout::new();
        let mut edited = false;
        for file in ["identity.rs", "profile.rs"] {
            let path = checkout.root().join(SOURCES).join(file);
            let text = fs::read_to_string(&path).expect("read the source");
            if text.contains(from) {
                fs::write(&path, text.replace(from, to)).expect("write the source");
                edited = true;
            }
        }
        assert!(edited, "no adapter source names {from}");

        let output = checkout.control(&["start"], &[]);

        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert!(stderr(&output).contains(message), "{}", stderr(&output));
        assert!(!checkout.exists(CONTROL_LOCK));
        checkout.assert_nothing_started();
    }
}

// guards.test.js: "client commands need a session id and a known session".
#[test]
fn client_commands_need_a_session_id_and_a_known_session() {
    let checkout = BuildCheckout::new();
    for args in [
        vec!["doctor"],
        vec!["doctor", "../other"],
        vec!["screenshot", "session"],
        vec!["db"],
    ] {
        let output = checkout.control(&args, &[]);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(
            stderr(&output).contains("Expected a session ID from start"),
            "{args:?}: {}",
            stderr(&output)
        );
    }
    for args in [vec!["click", SESSION, "button"], vec!["db", SESSION]] {
        let output = checkout.control(&args, &[]);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(
            stderr(&output).contains("Invalid control command"),
            "{}",
            stderr(&output)
        );
    }
    for args in [vec!["stop", SESSION], vec!["db", SESSION, "SELECT 1"]] {
        let output = checkout.control(&args, &[]);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(stderr(&output).contains("ENOENT"), "{}", stderr(&output));
    }
    let help = checkout.control(&["help"], &[]);
    assert_eq!(help.status.code(), Some(0));
    assert!(stdout(&help).starts_with("Usage: cargo xtask gpui:control start"));
    assert_eq!(checkout.control(&[], &[]).status.code(), Some(0));
    checkout.assert_nothing_started();
}

// spec-gpui-control.md §4.4: `stop` of a session whose manifest says it was stopped answers
// from the manifest, without the daemon, on one compact line (the JavaScript's
// `JSON.stringify(value)`), not indented like the daemon's answers.
#[test]
fn stop_of_a_stopped_session_prints_one_compact_line_without_the_daemon() {
    let checkout = BuildCheckout::new();
    checkout.write(
        &format!("artifacts/gpui-control/{SESSION}/session.json"),
        &serde_json::json!({
            "status": "stopped",
            "socket": "/nonexistent/control.sock",
            "evidence": "artifacts/gpui-control/evidence-of-the-session",
        })
        .to_string(),
    );
    let output = checkout.control(&["stop", SESSION], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "{\"status\":\"stopped\",\"evidence\":\"artifacts/gpui-control/evidence-of-the-session\"}\n"
    );
    assert_eq!(stderr(&output), "");
}

// The db subcommand replaces the Node one-liner of the verify-mediatagger skill: it reads the
// database of a halted session only, read-only, with the guards of the session files.
#[test]
fn db_reads_the_database_of_a_halted_session_and_refuses_while_the_application_runs() {
    let checkout = BuildCheckout::new();
    let tmp = tempfile::tempdir().expect("a temporary directory");
    let tmpdir = tmp.path().canonicalize().expect("its real path");
    let scratch = tmpdir.join("media-tagger-gpui-control-abc123");
    let app_data = scratch.join("data/com.example.mediatagger.gpui.e2e");
    fs::create_dir_all(&app_data).expect("the profile");
    fs::write(scratch.join("owner"), SESSION).expect("the owner mark");
    let database = rusqlite::Connection::open(app_data.join("media.db")).expect("a database");
    database
        .execute_batch("CREATE TABLE assets (id INTEGER, path TEXT); INSERT INTO assets VALUES (1, 'a.png'), (2, 'b.png');")
        .expect("rows");
    drop(database);
    let manifest = |app_pid: serde_json::Value| {
        let manifest = serde_json::json!({
            "id": SESSION,
            "status": "ready",
            "scratch": scratch.to_string_lossy(),
            "appData": app_data.to_string_lossy(),
            "media": scratch.join("media").to_string_lossy(),
            "appPid": app_pid,
        });
        checkout.write(
            &format!("artifacts/gpui-control/{SESSION}/session.json"),
            &manifest.to_string(),
        );
    };
    let tmp_env = tmpdir.to_string_lossy().into_owned();
    let env = [("TMPDIR", tmp_env.as_str())];

    manifest(serde_json::Value::Null);
    let rows = checkout.control(
        &[
            "db",
            SESSION,
            "SELECT count(*) AS n, max(path) AS last FROM assets",
        ],
        &env,
    );
    assert_eq!(rows.status.code(), Some(0), "{}", stderr(&rows));
    assert_eq!(
        stdout(&rows),
        "[\n  {\n    \"n\": 2,\n    \"last\": \"b.png\"\n  }\n]\n"
    );

    // Read-only: a write is refused by SQLite.
    let write = checkout.control(&["db", SESSION, "DELETE FROM assets"], &env);
    assert_eq!(write.status.code(), Some(1));
    assert!(stderr(&write).contains("readonly"), "{}", stderr(&write));

    // This test's own process stands for a running application.
    manifest(serde_json::Value::from(std::process::id()));
    let running = checkout.control(&["db", SESSION, "SELECT 1"], &env);
    assert_eq!(running.status.code(), Some(1));
    assert!(
        stderr(&running).contains("is running; read the database only once it has stopped"),
        "{}",
        stderr(&running)
    );
}

// ---- test:e2e:gpui ------------------------------------------------------------------------------
// The port of e2e/gpui/guards.test.js (the runner's part): the session test refuses beside a
// lock and lists its steps without a session; a session that refuses to start ends the run
// with the daemon's own error. No case needs a display.

const E2E_LIST: &str = include_str!("golden/e2e-list.txt");

impl BuildCheckout {
    fn session_test(&self, args: &[&str]) -> Output {
        let mut all = vec!["test:e2e:gpui"];
        all.extend_from_slice(args);
        self.control_command(&all).output().expect("run xtask")
    }
}

#[test]
fn the_gpui_session_test_does_not_start_next_to_a_gpui_control_session() {
    let checkout = BuildCheckout::new();
    let lock = format!("{{\"id\":\"{SESSION}\",\"pid\":1}}");
    checkout.write(CONTROL_LOCK, &lock);

    let output = checkout.session_test(&[]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "Refusing to run the GPUI session test: artifacts/gpui-control/active.lock exists: a gpui:control session owns this checkout. Stop it first; never delete a live lock.\n"
    );
    assert!(
        !stdout(&output).lines().any(|line| line.starts_with("ok ")
            || line.contains("BUILD")
            || line.contains("READY")),
        "{}",
        stdout(&output)
    );
    assert_eq!(
        checkout.read(CONTROL_LOCK),
        lock,
        "the foreign lock was touched"
    );
    checkout.assert_nothing_started();
}

#[test]
fn the_gpui_session_test_lists_its_steps_and_refuses_other_arguments_without_a_session() {
    let checkout = BuildCheckout::new();

    let listed = checkout.session_test(&["--list"]);
    assert_eq!(listed.status.code(), Some(0), "{}", stderr(&listed));
    assert!(stdout(&listed)
        .lines()
        .any(|line| line == "smoke core gallery-default"));
    assert!(stdout(&listed)
        .lines()
        .any(|line| line == "  1 the gallery shows the seeded tiles"));
    // The smoke alone is its header and six steps, the lines the JavaScript runner printed.
    for args in [
        &["--list", "--spec", "smoke"][..],
        &["--", "--spec", "smoke", "--list"],
    ] {
        let smoke = checkout.session_test(args);
        assert_eq!(smoke.status.code(), Some(0), "{}", stderr(&smoke));
        let recorded: Vec<&str> = E2E_LIST.lines().take(7).collect();
        assert_eq!(
            stdout(&smoke).lines().collect::<Vec<_>>(),
            recorded,
            "{args:?}"
        );
    }

    let unknown = checkout.session_test(&["--headed"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(
        stderr(&unknown)
            .contains("Unknown arguments [\"--headed\"]. Usage: cargo xtask test:e2e:gpui"),
        "{}",
        stderr(&unknown)
    );
    let unknown = checkout.session_test(&["--spec", "nope"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(stderr(&unknown).starts_with("Unknown spec \"nope\"; the specs are smoke"));
    assert!(!checkout.exists(CONTROL_LOCK));
    checkout.assert_nothing_started();
}

/// The runner starts the daemon of this same binary; one that refuses its start (here an
/// adapter without the E2E identifier) ends the run with its own error, before the lock and
/// the build, and leaves nothing behind.
#[test]
fn a_session_test_whose_session_refuses_to_start_ends_with_the_daemons_error() {
    let checkout = BuildCheckout::new();
    let from = "\"com.example.mediatagger.gpui.e2e\"";
    let mut edited = false;
    for file in ["identity.rs", "profile.rs"] {
        let path = checkout.root().join(SOURCES).join(file);
        let text = fs::read_to_string(&path).expect("read the source");
        if text.contains(from) {
            fs::write(
                &path,
                text.replace(from, "\"com.example.mediatagger.gpui.dev\""),
            )
            .expect("write the source");
            edited = true;
        }
    }
    assert!(edited, "no adapter source names the E2E identifier");

    let output = checkout.session_test(&["--spec", "smoke"]);

    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(
        stderr(&output).starts_with("gpui start ended before READY (1): error: "),
        "{}",
        stderr(&output)
    );
    assert!(
        stderr(&output).contains("does not allow the isolated identifier"),
        "{}",
        stderr(&output)
    );
    assert!(
        stdout(&output)
            .lines()
            .any(|line| line.starts_with("[gpui] error: ")),
        "{}",
        stdout(&output)
    );
    assert!(!checkout.exists(CONTROL_LOCK));
    checkout.assert_nothing_started();
}

/// A signal to the runner while its session comes up: the runner stops the session (the daemon
/// alone gets SIGTERM, since it has not served READY) and exits with the signal's code; the
/// session's Xvfb, scratch root and lock are gone (ADR 0082, D12).
#[test]
fn a_session_test_interrupted_while_its_session_starts_stops_it_and_exits_with_the_signals_code() {
    for (signal, name, code) in [
        (libc::SIGINT, "SIGINT", 130),
        (libc::SIGTERM, "SIGTERM", 143),
    ] {
        let checkout = BuildCheckout::new();
        let _stand_ins = XvfbStandIns {
            checkout: &checkout,
        };
        checkout.fake_session_tools();
        let mut runner = checkout
            .control_command(&["test:e2e:gpui", "--spec", "smoke"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("start the runner");
        wait_until("the session's Xvfb", Duration::from_secs(60), || {
            !checkout.xvfb_started().is_empty() || matches!(runner.try_wait(), Ok(Some(_)))
        });
        assert!(
            matches!(runner.try_wait(), Ok(None)),
            "the runner ended before its Xvfb"
        );
        let xvfb = checkout.xvfb_started()[0];
        let sessions = checkout.sessions();
        assert_eq!(sessions.len(), 1, "{sessions:?}");
        let scratch = PathBuf::from(
            manifest_of(&checkout, &sessions[0])["scratch"]
                .as_str()
                .expect("a scratch root"),
        );

        // SAFETY: a signal to the runner this test started.
        unsafe {
            libc::kill(runner.id() as libc::pid_t, signal);
        }
        let output = runner.wait_with_output().expect("the interrupted runner");

        assert_eq!(
            output.status.code(),
            Some(code),
            "{name}: {}",
            stderr(&output)
        );
        assert!(
            stderr(&output).starts_with(&format!(
                "test:e2e:gpui interrupted by {name}; stopping the session\n"
            )),
            "{}",
            stderr(&output)
        );
        assert!(
            stdout(&output)
                .lines()
                .any(|line| line.starts_with(&format!("[gpui] BUILD {}", sessions[0]))),
            "{}",
            stdout(&output)
        );
        assert_cleaned_up(&checkout, xvfb, &sessions[0], &scratch);
    }
}
