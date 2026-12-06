use serde_json::{json, Value};

use super::*;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn request(command: &str, args: &[&str]) -> Value {
    json!({ "command": command, "args": args })
}

fn refused(command: &str, args: &[&str]) -> String {
    validate_command(command, &strings(args))
        .expect_err(&format!("{command} {args:?} must be refused"))
}

fn assert_invalid(error: &str) {
    assert!(
        error.starts_with("Invalid control command or arguments"),
        "{error}"
    );
}

const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

// gpui-control-support.test.js: "accepts only the documented commands and scenario ids".
#[test]
fn accepts_only_the_documented_commands_and_scenario_ids() {
    for (command, args) in [
        ("doctor", &[][..]),
        ("scenario", &["shell-empty"]),
        ("screenshot", &[]),
        ("logs", &[]),
        ("halt", &[]),
        ("stop", &[]),
    ] {
        assert_eq!(
            validate_request(&request(command, args)),
            Ok(Request {
                command: command.to_owned(),
                args: strings(args),
            })
        );
    }
    for value in [
        Value::Null,
        request("__proto__", &[]),
        request("click", &["button"]),
        request("start", &[]),
        request("scenario", &[]),
        request("scenario", &["shell-empty", "extra"]),
        json!({ "command": "scenario", "args": [42] }),
        request("screenshot", &["file.png"]),
        json!({ "command": "stop" }),
        json!({ "args": [] }),
        json!({ "command": 7, "args": [] }),
    ] {
        assert_invalid(&validate_request(&value).expect_err(&value.to_string()));
    }
    for id in [
        "",
        "../other",
        "Shell-Empty",
        "shell--empty",
        "-shell",
        "shell empty",
        &"a".repeat(65),
    ] {
        let error = validate_scenario_id(id).expect_err(id);
        assert!(error.contains("scenario id"), "{error}");
    }
    // An argument longer than 256 UTF-16 units is refused; the limit counts units.
    assert_invalid(&refused("type", &[&"x".repeat(257)]));
    assert_invalid(&refused("scenario", &[&"a".repeat(257)]));
}

// gpui-control-support.test.js: "start takes nothing or one scenario".
#[test]
fn start_takes_nothing_or_one_scenario() {
    let defaults = StartOptions {
        scenario: None,
        release: false,
        frame_log: false,
        launch_timeout_ms: 20_000,
    };
    assert_eq!(parse_start_arguments(&[]), Ok(defaults.clone()));
    assert_eq!(
        parse_start_arguments(&strings(&["--scenario", "shell-empty"])),
        Ok(StartOptions {
            scenario: Some("shell-empty".to_owned()),
            ..defaults
        })
    );
    for args in [
        &["shell-empty"][..],
        &["--scenario"],
        &["--scenario", "../x"],
        &["--scenario", "a", "b"],
    ] {
        assert_invalid(&parse_start_arguments(&strings(args)).expect_err(&args.join(" ")));
    }
}

// gpui-control-support.test.js: "a measurement session is asked for with explicit options and
// the defaults stay".
#[test]
fn a_measurement_session_is_asked_for_with_explicit_options_and_the_defaults_stay() {
    assert_eq!(
        parse_start_arguments(&strings(&[
            "--release",
            "--frame-log",
            "--launch-timeout",
            "90000",
            "--scenario",
            "gallery-default",
        ])),
        Ok(StartOptions {
            scenario: Some("gallery-default".to_owned()),
            release: true,
            frame_log: true,
            launch_timeout_ms: 90_000,
        })
    );
    assert_eq!(
        parse_start_arguments(&strings(&["--frame-log"])),
        Ok(StartOptions {
            scenario: None,
            release: false,
            frame_log: true,
            launch_timeout_ms: 20_000,
        })
    );
    for args in [
        &["--release", "--release"][..],
        &["--frame-log", "frames.log"],
        &["--launch-timeout"],
        &["--launch-timeout", "19999"],
        &["--launch-timeout", "120001"],
        &["--launch-timeout", "soon"],
        &["--scenario", "a", "--scenario", "b"],
        &["--debug"],
    ] {
        assert_invalid(&parse_start_arguments(&strings(args)).expect_err(&args.join(" ")));
    }
}

// gpui-control-support.test.js: "a launch never waits shorter than the default or longer than
// an idle request may".
#[test]
fn a_launch_never_waits_shorter_than_the_default_or_longer_than_an_idle_request_may() {
    assert_eq!(parse_launch_timeout(None), Ok(20_000));
    assert_eq!(parse_launch_timeout(Some("20000")), Ok(20_000));
    assert_eq!(parse_launch_timeout(Some("120000")), Ok(120_000));
    for text in ["0", "5000", "120001", "1e5", "-1", ""] {
        assert_invalid(&parse_launch_timeout(Some(text)).expect_err(text));
    }
    assert!(validate_command("restart", &[]).is_ok());
    assert!(validate_command("restart", &strings(&["60000"])).is_ok());
    for args in [&["1000"][..], &["60000", "x"], &["gallery-default"]] {
        assert_invalid(&refused("restart", args));
    }
}

// gpui-control-support.test.js: "a restart waits as long as its session was started to wait,
// unless it names its own time".
#[test]
fn a_restart_waits_as_long_as_its_session_was_started_to_wait_unless_it_names_its_own_time() {
    assert_eq!(restart_timeout(None, 20_000), Ok(20_000));
    assert_eq!(restart_timeout(None, 90_000), Ok(90_000));
    assert_eq!(restart_timeout(Some("30000"), 90_000), Ok(30_000));
    assert_eq!(restart_timeout(Some("120000"), 20_000), Ok(120_000));
    for text in ["1000", "120001", "x", ""] {
        assert_invalid(&restart_timeout(Some(text), 90_000).expect_err(text));
    }
}

// session-support.test.js: "rejects paths as session IDs".
#[test]
fn rejects_paths_as_session_ids() {
    for invalid in [Some("../other"), Some(""), Some("/tmp/test"), None] {
        assert_eq!(
            validate_session_id(invalid),
            Err("Expected a session ID from start.".to_owned())
        );
    }
    // Upper case, a wrong length and a trailing newline are not an ID either.
    for invalid in [
        "A".repeat(32),
        "a".repeat(31),
        "a".repeat(33),
        format!("{}\n", "a".repeat(31)),
    ] {
        assert!(validate_session_id(Some(&invalid)).is_err(), "{invalid:?}");
    }
    assert_eq!(validate_session_id(Some(ID)), Ok(ID));
}

// session-support.test.js: "socket paths longer than the Linux limit are refused with a
// readable error".
#[test]
fn socket_paths_longer_than_the_linux_limit_are_refused_with_a_readable_error() {
    let ok = format!("/{}", "a".repeat(SOCKET_PATH_LIMIT - 1));
    assert_eq!(validate_socket_path(&ok), Ok(ok.as_str()));
    assert_eq!(
        validate_socket_path(&format!("{ok}b")),
        Err(
            "The control socket path is 108 bytes; Linux allows 107. Start with a shorter TMPDIR."
                .to_owned()
        )
    );
    // Multibyte characters count as bytes, not code units.
    let error = validate_socket_path(&format!("/{}", "ż".repeat(54))).expect_err("108 bytes");
    assert!(error.contains("bytes"), "{error}");
}

// The numbers of the grammar: one to six digits, a sign, nothing else.
#[test]
fn a_whole_number_is_ascii_digits_with_an_optional_minus() {
    assert_eq!(integer(Some("0"), "n", 0, 10), Ok(0));
    assert_eq!(integer(Some("-7"), "n", -10, 10), Ok(-7));
    assert_eq!(integer(Some("999999"), "n", 0, 999_999), Ok(999_999));
    for text in [
        None,
        Some(""),
        Some("-"),
        Some("1.5"),
        Some("+1"),
        Some(" 1"),
        Some("1e2"),
        Some("0x1"),
        Some("1234567"),
        Some("١"),
    ] {
        let error = integer(text, "n", -100, i64::MAX).expect_err(&format!("{text:?}"));
        assert!(error.contains("n is a whole number"), "{error}");
    }
    let error = integer(Some("11"), "n", 0, 10).expect_err("above the limit");
    assert!(error.contains("n is from 0 to 10"), "{error}");
}

#[test]
fn every_command_has_an_arity_and_the_input_commands_are_among_them() {
    for command in INPUT_COMMANDS {
        assert!(arity(command).is_some(), "{command}");
    }
    assert_eq!(arity("stop"), Some((0, 0)));
    assert_eq!(arity("start"), None);
    assert_eq!(arity("__proto__"), None);
    assert_eq!(COMMAND_ARITIES.len(), 21);
}
