//! `--control`, the E2E control surface (ADR 0053): it exists only in a build for the
//! isolated E2E profile, and a start that asks for it elsewhere stops before the display
//! check, so nothing here needs or touches a display. All app data would live in
//! temporary directories; every case asserts that none was created.
//!
//! This target is built like the binary it starts, without the crate's test
//! configuration: for the dev profile (the default identifier) it has no surface, and
//! the cases say so. Built with the E2E identifier it has one, and the same cases say
//! that. What the surface answers is tested where it is compiled for tests, in the
//! crate's unit tests (`src/control/`).

use std::{
    collections::HashMap,
    ffi::OsString,
    path::Path,
    process::{Command, Output, Stdio},
};

use media_tagger_gpui::{cli, control, profile, run_started_with};
use tempfile::tempdir;

/// A process environment made of exactly `vars`.
fn env_of(vars: &[(&str, &OsString)]) -> impl Fn(&str) -> Option<OsString> {
    let vars: HashMap<String, OsString> = vars
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).clone()))
        .collect();
    move |name| vars.get(name).cloned()
}

fn error_of(result: Result<(), Box<dyn std::error::Error>>) -> String {
    match result {
        Ok(()) => panic!("expected the startup to stop"),
        Err(error) => error.to_string(),
    }
}

fn is_empty_dir(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true)
}

const NO_DISPLAY: &str = "no display server: neither WAYLAND_DISPLAY nor DISPLAY is set";

#[test]
fn the_dev_profile_refuses_the_control_surface_before_the_display_check() {
    let tmp = tempdir().expect("tempdir");
    let data_home = OsString::from(tmp.path());
    let env = env_of(&[("XDG_DATA_HOME", &data_home)]);

    // Whatever the build contains: the profile decides first.
    for built_in in [false, true] {
        let error = error_of(run_started_with(
            profile::DEV.identifier,
            None,
            Some(built_in),
            &env,
        ));

        assert!(
            error.starts_with(
                "Refusing the control surface on profile com.example.mediatagger.gpui.dev."
            ),
            "built in {built_in}: {error}"
        );
    }
    assert!(is_empty_dir(tmp.path()), "a refused start created app data");
}

#[test]
fn the_e2e_profile_refuses_the_control_surface_in_a_build_that_has_none() {
    let tmp = tempdir().expect("tempdir");
    let data_home = OsString::from(tmp.path());
    let env = env_of(&[("XDG_DATA_HOME", &data_home)]);

    let error = error_of(run_started_with(
        profile::E2E.identifier,
        None,
        Some(false),
        &env,
    ));

    assert_eq!(
        error,
        "this build has no control surface; only a build for the E2E profile \
         com.example.mediatagger.gpui.e2e has"
    );
    assert!(is_empty_dir(tmp.path()), "a refused start created app data");
}

#[test]
fn the_e2e_profile_with_the_surface_goes_on_to_the_display_check() {
    let tmp = tempdir().expect("tempdir");
    let data_home = OsString::from(tmp.path());
    let env = env_of(&[("XDG_DATA_HOME", &data_home)]);

    for scenario in [None, Some("gallery-default")] {
        let error = error_of(run_started_with(
            profile::E2E.identifier,
            scenario,
            Some(true),
            &env,
        ));

        assert_eq!(error, NO_DISPLAY, "{scenario:?}");
    }
    assert!(is_empty_dir(tmp.path()), "no app data without a display");
}

#[test]
fn the_identifier_and_the_scenario_are_refused_before_the_control_surface_is_looked_at() {
    let env = env_of(&[]);

    let error = error_of(run_started_with(
        "com.example.mediatagger.e2e",
        None,
        Some(true),
        &env,
    ));
    assert!(
        error.starts_with("Refusing to start with identifier com.example.mediatagger.e2e."),
        "{error}"
    );

    let error = error_of(run_started_with(
        profile::DEV.identifier,
        Some("shell-empty"),
        Some(true),
        &env,
    ));
    assert!(
        error.starts_with("Refusing a scenario on profile com.example.mediatagger.gpui.dev."),
        "{error}"
    );
}

/// The surface is compiled exactly when the identifier baked into this build is the
/// E2E one, and this build's command line knows the flag exactly then.
#[test]
fn this_build_has_the_surface_exactly_when_it_was_built_for_the_e2e_profile() {
    let e2e = profile::BUILT_IDENTIFIER == profile::E2E.identifier;

    assert_eq!(control::BUILT_IN, e2e);
    let parsed = cli::parse(["--control".to_owned()]);
    if e2e {
        assert_eq!(
            parsed,
            Ok(cli::Command::Run {
                scenario: None,
                control: true
            })
        );
    } else {
        assert_eq!(parsed, Err(cli::CliError::Unknown("--control".to_owned())));
    }
}

/// The source of the rule above: `build.rs` sets the configuration only in the branch
/// that compares the baked identifier with the E2E one, and every module of the surface
/// is declared under it. A surface module declared without the condition would be in
/// every build.
#[test]
fn the_surface_modules_are_declared_under_the_e2e_configuration_only() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let build = std::fs::read_to_string(crate_dir.join("build.rs")).expect("build.rs");
    let set = build
        .find("println!(\"cargo:rustc-cfg=e2e_profile\");")
        .expect("build.rs sets the configuration");
    let condition = build
        .find("if identifier == E2E_IDENTIFIER {")
        .expect("build.rs compares the baked identifier");
    assert!(
        condition < set,
        "the configuration is set inside the comparison"
    );
    assert_eq!(build.matches("rustc-cfg=").count(), 1);
    // The identifiers live in src/identity.rs, which build.rs includes.
    assert!(build.contains("#[path = \"src/identity.rs\"]"));
    let identity = std::fs::read_to_string(crate_dir.join("src/identity.rs")).expect("identity.rs");
    assert!(
        identity.contains("pub const E2E_IDENTIFIER: &str = \"com.example.mediatagger.gpui.e2e\";")
    );

    let control = std::fs::read_to_string(crate_dir.join("src/control.rs")).expect("control.rs");
    let lines: Vec<&str> = control.lines().collect();
    let mut gated = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(module) = line.trim().strip_suffix(';').and_then(|line| {
            line.strip_prefix("pub mod ")
                .or_else(|| line.strip_prefix("mod "))
        }) else {
            continue;
        };
        let condition = index.checked_sub(1).map(|above| lines[above].trim());
        if module == "hooks" {
            assert_ne!(condition, Some("#[cfg(any(e2e_profile, test))]"));
        } else {
            assert_eq!(
                condition,
                Some("#[cfg(any(e2e_profile, test))]"),
                "mod {module} is in every build"
            );
            gated.push(module);
        }
    }
    assert_eq!(gated, ["dialogs", "facts", "frames", "state", "surface"]);
    // The hooks the views call are in every build, and do nothing without the surface.
    let hooks = std::fs::read_to_string(crate_dir.join("src/control/hooks.rs")).expect("hooks.rs");
    let bodies = hooks.matches("#[cfg(any(e2e_profile, test))]").count();
    assert_eq!(
        bodies,
        hooks.matches("pub fn ").count(),
        "every hook is empty elsewhere"
    );
    assert!(!hooks.contains("std::io") && !hooks.contains("std::thread"));
}

const BINARY: &str = env!("CARGO_BIN_EXE_media_tagger_gpui");

fn run_binary(arguments: &[&str], data_home: &Path) -> Output {
    Command::new(BINARY)
        .args(arguments)
        .env_clear()
        .env("XDG_DATA_HOME", data_home)
        .stdin(Stdio::null())
        .output()
        .expect("run the binary")
}

/// The binary of this build, asked for its control surface without a display. Built
/// for the dev profile it does not know the flag; built for the E2E profile it takes
/// the flag and stops at the display check. Neither writes a line of the surface or
/// touches the disk.
#[test]
fn the_binary_knows_the_control_flag_only_when_it_was_built_for_the_e2e_profile() {
    let tmp = tempdir().expect("tempdir");

    for arguments in [
        &["--control"][..],
        &["--control", "--scenario", "gallery-default"],
        &["--scenario", "gallery-default", "--control"],
    ] {
        let output = run_binary(arguments, tmp.path());

        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        if control::BUILT_IN {
            assert!(stderr.contains(NO_DISPLAY), "{arguments:?}: {stderr}");
        } else if arguments[0] == "--control" {
            assert!(
                stderr.contains("Tagrove GPUI cannot start: unknown argument \"--control\""),
                "{arguments:?}: {stderr}"
            );
        } else {
            // The scenario is parsed first and then the flag is not known either.
            assert!(
                stderr.contains("unknown argument \"--control\""),
                "{arguments:?}: {stderr}"
            );
        }
        assert!(output.stdout.is_empty(), "{arguments:?}: {output:?}");
    }
    assert!(is_empty_dir(tmp.path()), "a refused start created app data");
}
