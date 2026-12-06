use serde_json::{json, Value};

use super::*;
use crate::gpui_control::scratch::SCRATCH_PREFIX;

fn os_env(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(name, value)| (OsString::from(name), OsString::from(value)))
        .collect()
}

fn scratch() -> String {
    format!("/tmp/{SCRATCH_PREFIX}abc")
}

// gpui-control-support.test.js: "the application environment stays inside the session".
#[test]
fn the_application_environment_stays_inside_the_session() {
    let scratch = scratch();
    let base = os_env(&[
        ("PATH", "/usr/bin"),
        ("HOME", "/synthetic/home"),
        ("WAYLAND_DISPLAY", "wayland-0"),
        ("WAYLAND_SOCKET", "5"),
        ("DISPLAY", ":0"),
        ("XAUTHORITY", "/synthetic/home/.Xauthority"),
        ("XDG_DATA_HOME", "/synthetic/home/.local/share"),
        ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
    ]);
    let manifest = json!({ "scratch": scratch, "display": ":93" });
    let env = session_environment(&base, &manifest, None).expect("environment");
    assert_eq!(
        env,
        os_env(&[
            ("PATH", "/usr/bin"),
            ("HOME", "/synthetic/home"),
            ("DISPLAY", ":93"),
            ("XAUTHORITY", &format!("{scratch}/Xauthority")),
            ("XDG_DATA_HOME", &format!("{scratch}/data")),
            ("XDG_CONFIG_HOME", &format!("{scratch}/config")),
            ("XDG_CACHE_HOME", &format!("{scratch}/cache")),
            ("XDG_RUNTIME_DIR", &format!("{scratch}/runtime")),
            (
                "DBUS_SESSION_BUS_ADDRESS",
                &format!("unix:path={scratch}/runtime/bus")
            ),
            ("LANGUAGE", "en"),
            ("LC_ALL", "C.UTF-8"),
            ("LANG", "C.UTF-8"),
            (SCENARIO_MEDIA_VARIABLE, &format!("{scratch}/media")),
            (DIALOG_ROOT_VARIABLE, &scratch),
        ])
    );
    // The frame log is on only when the session names its file; a variable of the caller's
    // own environment is dropped.
    let stray = os_env(&[
        ("PATH", "/usr/bin"),
        (FRAME_LOG_VARIABLE, "/synthetic/home/frames.log"),
    ]);
    assert!(!session_environment(&stray, &manifest, None)
        .expect("environment")
        .contains_key(OsStr::new(FRAME_LOG_VARIABLE)));
    assert_eq!(
        session_environment(&stray, &manifest, Some("/synthetic/evidence/frames-01.log"))
            .expect("environment")
            .get(OsStr::new(FRAME_LOG_VARIABLE)),
        Some(&OsString::from("/synthetic/evidence/frames-01.log"))
    );
    for frame_log in ["frames.log", ""] {
        let error =
            session_environment(&Env::new(), &manifest, Some(frame_log)).expect_err(frame_log);
        assert!(error.contains("frame log path is not absolute"), "{error}");
    }
    for manifest in [
        json!({ "scratch": scratch, "display": ":0" }),
        json!({ "scratch": scratch, "display": ":1" }),
        json!({ "scratch": scratch, "display": "remote:93" }),
        json!({ "scratch": scratch }),
        json!({ "scratch": "relative/root", "display": ":93" }),
        json!({ "scratch": "/tmp/media-tagger-control-abc", "display": ":93" }),
        Value::Null,
    ] {
        let error =
            session_environment(&Env::new(), &manifest, None).expect_err(&manifest.to_string());
        assert!(error.starts_with("Refusing"), "{manifest}: {error}");
    }
}

// gpui-control-support.test.js: "X tools get their display and authority from the manifest
// only".
#[test]
fn x_tools_get_their_display_and_authority_from_the_manifest_only() {
    let scratch = scratch();
    let manifest = json!({ "scratch": scratch, "display": ":93" });
    assert_eq!(
        display_environment(&manifest, DEFAULT_SEARCH_PATH),
        Ok(os_env(&[
            ("PATH", "/usr/bin:/bin"),
            ("DISPLAY", ":93"),
            ("MEDIATAGGER_NATIVE_DISPLAY", ":93"),
            ("XAUTHORITY", &format!("{scratch}/Xauthority")),
        ]))
    );
    assert_eq!(
        display_environment(&manifest, "/opt/bin")
            .expect("environment")
            .get(OsStr::new("PATH")),
        Some(&OsString::from("/opt/bin"))
    );
    for display in [
        json!(":0"),
        json!(":1"),
        json!(""),
        Value::Null,
        json!(":93.0"),
    ] {
        let manifest = json!({ "scratch": scratch, "display": display });
        let error =
            display_environment(&manifest, DEFAULT_SEARCH_PATH).expect_err(&manifest.to_string());
        assert!(error.contains("private display"), "{error}");
    }
    let error = display_environment(&json!({ "scratch": scratch }), DEFAULT_SEARCH_PATH)
        .expect_err("no display");
    assert!(error.contains("private display"), "{error}");
}

// gpui-input.test.js: "input goes only to the session's own display".
#[test]
fn input_goes_only_to_the_sessions_own_display() {
    let manifest = json!({ "display": ":97" });
    let invoking = |display: Option<&str>, wayland: Option<&str>| Invoking {
        display: display.map(str::to_owned),
        wayland_display: wayland.map(str::to_owned),
    };
    assert_eq!(
        assert_input_display(&manifest, &invoking(None, None)),
        Ok(":97".to_owned())
    );
    assert_eq!(
        assert_input_display(&manifest, &invoking(Some(":0"), Some("wayland-0"))),
        Ok(":97".to_owned())
    );

    for missing in [
        Value::Null,
        json!({}),
        json!({ "display": "" }),
        json!({ "display": 97 }),
    ] {
        let error =
            assert_input_display(&missing, &Invoking::default()).expect_err(&missing.to_string());
        assert!(error.contains("names no display"), "{missing}: {error}");
    }
    for display in [":0", ":1", "host:97", ":97.0", "wayland-0", "unix:97", ":x"] {
        let error = assert_input_display(&json!({ "display": display }), &Invoking::default())
            .expect_err(display);
        assert!(
            error.contains("is not a private display"),
            "{display}: {error}"
        );
    }
    // The display the command itself runs on is never a session's display.
    for display in [":97", ":97.0"] {
        let error =
            assert_input_display(&manifest, &invoking(Some(display), None)).expect_err(display);
        assert!(
            error.contains("is the DISPLAY of the invoking environment"),
            "{display}: {error}"
        );
    }
    let error = assert_input_display(&manifest, &invoking(None, Some(":97"))).expect_err("wayland");
    assert!(
        error.contains("is the Wayland session of the invoking environment"),
        "{error}"
    );
    assert_eq!(
        assert_input_display(&json!({ "display": "host:97" }), &Invoking::default()),
        Err("Refusing input: \"host:97\" is not a private display.".to_owned())
    );
}

#[test]
fn a_display_environment_is_read_back_for_the_proof() {
    let manifest = json!({ "scratch": scratch(), "display": ":93" });
    let env = display_environment(&manifest, "/usr/bin").expect("environment");
    let seen = display_env_of(&env);
    assert_eq!(seen.display.as_deref(), Some(":93"));
    assert_eq!(seen.native_display.as_deref(), Some(":93"));
    assert_eq!(seen.xauthority, Some(format!("{}/Xauthority", scratch())));
}
