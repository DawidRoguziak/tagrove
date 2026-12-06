use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::{
    display::assert_private_display,
    gpui_control::{
        input::pointer_rest_arguments,
        scratch::SCRATCH_PREFIX,
        settle::ImageInfo,
        xtool::{ToolOutput, ToolRun},
    },
    scenarios::{POINTER_HOME, SCREEN_HEIGHT, SCREEN_WIDTH},
};

// How a launch of gpui:control begins, without a display: the pointer goes home through the
// guarded X tool runner before the display is captured and before the application starts.
// Port of gpui-launch.test.js.

fn scratch() -> String {
    std::env::temp_dir()
        .join(format!("{SCRATCH_PREFIX}launch-test"))
        .display()
        .to_string()
}

fn fake_proc(display: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("fake proc");
    let entry = root.path().join("10");
    std::fs::create_dir(&entry).expect("process");
    let argv = [
        "Xvfb",
        display,
        "-screen",
        "0",
        "1440x900x24",
        "-auth",
        &format!("{}/Xauthority", scratch()),
    ];
    std::fs::write(entry.join("cmdline"), format!("{}\0", argv.join("\0"))).expect("cmdline");
    std::fs::write(entry.join("environ"), "\0").expect("environ");
    root
}

type Events = Arc<Mutex<Vec<(String, Vec<String>, Option<ToolRun>)>>>;

/// A launch on a recorded display: every proof, tool call, capture and start, in order.
struct Session {
    xtool: XTool,
    events: Events,
    manifest: Value,
    _proc: tempfile::TempDir,
}

fn session(manifest: Value, served: &str, failing: Option<&'static str>) -> Session {
    let proc_root = fake_proc(served);
    let events: Events = Arc::default();
    let xtool = XTool::new(
        {
            let manifest = manifest.clone();
            move || manifest.clone()
        },
        "/usr/bin",
        {
            let events = Arc::clone(&events);
            let root = proc_root.path().to_path_buf();
            move |env| {
                assert_private_display(env, &root, None)?;
                events
                    .lock()
                    .expect("events")
                    .push(("proved".to_owned(), vec![], None));
                Ok(())
            }
        },
        {
            let events = Arc::clone(&events);
            move |command, args, run| {
                events.lock().expect("events").push((
                    command.to_owned(),
                    args.to_vec(),
                    Some(run.clone()),
                ));
                if failing == Some(command) {
                    return Err(format!("{command} failed").into());
                }
                Ok(ToolOutput::default())
            }
        },
        15_000,
    );
    Session {
        xtool,
        events,
        manifest,
        _proc: proc_root,
    }
}

impl Session {
    fn launch(&self) -> Result<(String, &'static str), String> {
        let display = self.manifest["display"].as_str().unwrap_or("").to_owned();
        begin_launch(
            &self.xtool,
            &POINTER_HOME,
            || {
                self.xtool
                    .run(
                        "import",
                        &[
                            "-display".to_owned(),
                            display,
                            "-window".to_owned(),
                            "root".to_owned(),
                            "png:settle.png".to_owned(),
                        ],
                        None,
                    )
                    .map_err(|error| error.message)?;
                Ok(ImageInfo {
                    signature: "baseline".to_owned(),
                    width: 1440,
                    height: 900,
                })
            },
            |_permit| {
                self.events
                    .lock()
                    .expect("events")
                    .push(("spawn".to_owned(), vec![], None));
                Ok("application")
            },
        )
    }

    fn names(&self) -> Vec<String> {
        self.events
            .lock()
            .expect("events")
            .iter()
            .map(|(name, _, _)| name.clone())
            .collect()
    }
}

#[test]
fn the_pointers_home_is_the_middle_of_the_screen_as_an_absolute_move() {
    assert_eq!(
        POINTER_HOME,
        [
            (SCREEN_WIDTH / 2).to_string(),
            (SCREEN_HEIGHT / 2).to_string()
        ]
    );
    // No --window: the move is sent while no application window exists.
    assert_eq!(
        pointer_rest_arguments(&POINTER_HOME),
        Ok(vec![
            "mousemove".to_owned(),
            "720".to_owned(),
            "450".to_owned()
        ])
    );
}

#[test]
fn a_launch_moves_the_pointer_home_before_it_captures_the_display_and_starts_the_application() {
    let session = session(json!({"scratch": scratch(), "display": ":99"}), ":99", None);

    assert_eq!(session.launch(), Ok(("baseline".to_owned(), "application")));

    assert_eq!(
        session.names(),
        ["proved", "xdotool", "proved", "import", "spawn"]
    );
    let events = session.events.lock().expect("events");
    let (_, move_arguments, move_run) = &events[1];
    assert_eq!(move_arguments, &["mousemove", "720", "450"]);
    // Display and authority of the manifest and nothing of the caller's environment.
    let env = &move_run.as_ref().expect("a run").env;
    let get = |name: &str| {
        env[std::ffi::OsStr::new(name)]
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(env.len(), 4);
    assert_eq!(get("PATH"), "/usr/bin");
    assert_eq!(get("DISPLAY"), ":99");
    assert_eq!(get("MEDIATAGGER_NATIVE_DISPLAY"), ":99");
    assert_eq!(get("XAUTHORITY"), format!("{}/Xauthority", scratch()));
    assert_eq!(move_run.as_ref().expect("a run").timeout_ms, 15_000);
}

#[test]
fn the_move_follows_the_manifests_display_not_the_invoking_environments() {
    // The runner never reads DISPLAY or XAUTHORITY of this process (the JavaScript test set
    // them; nothing of this process's environment is an input of the runner here).
    let session = session(
        json!({"scratch": scratch(), "display": ":123"}),
        ":123",
        None,
    );

    session.launch().expect("a launch");

    let events = session.events.lock().expect("events");
    let env = &events[1].2.as_ref().expect("a run").env;
    assert_eq!(env[std::ffi::OsStr::new("DISPLAY")], ":123");
    assert_eq!(
        env[std::ffi::OsStr::new("XAUTHORITY")],
        std::ffi::OsString::from(format!("{}/Xauthority", scratch()))
    );
}

#[test]
fn a_display_that_is_not_the_sessions_private_one_gets_no_move_no_capture_and_no_application() {
    let elsewhere = std::env::temp_dir().join("elsewhere").display().to_string();
    for (manifest, pattern) in [
        (
            json!({"scratch": scratch(), "display": ":0"}),
            "not a private display",
        ),
        (
            json!({"scratch": scratch(), "display": ":1"}),
            "not a private display",
        ),
        (
            json!({"scratch": scratch(), "display": "remote:99"}),
            "not a private display",
        ),
        (json!({"scratch": scratch()}), "not a private display"),
        (
            json!({"scratch": elsewhere, "display": ":99"}),
            "not a GPUI controller root",
        ),
        // No Xvfb of this user serves the display with the session's authority.
        (
            json!({"scratch": scratch(), "display": ":98"}),
            "no Xvfb owned by this user serves :98",
        ),
    ] {
        let session = session(manifest.clone(), ":99", None);
        let error = session.launch().expect_err(&manifest.to_string());
        assert!(error.contains(pattern), "{manifest}: {error}");
        assert!(session.names().is_empty(), "{manifest}");
    }
}

#[test]
fn a_move_that_fails_starts_nothing() {
    let session = session(
        json!({"scratch": scratch(), "display": ":99"}),
        ":99",
        Some("xdotool"),
    );

    assert_eq!(session.launch(), Err("xdotool failed".to_owned()));

    assert_eq!(session.names(), ["proved", "xdotool"]);
}

#[test]
fn a_move_to_a_point_outside_the_screen_starts_nothing() {
    let session = session(json!({"scratch": scratch(), "display": ":99"}), ":99", None);
    let result = begin_launch(
        &session.xtool,
        &["1440", "450"],
        || panic!("no capture"),
        |_permit| -> Result<(), String> { panic!("no application") },
    );
    let error = result.expect_err("a point outside the screen");
    assert!(
        error.starts_with("Invalid control command or arguments"),
        "{error}"
    );
    assert!(session.names().is_empty());
}

#[test]
fn the_application_starts_only_with_the_permit_of_a_launch() {
    // spawn_application takes a SpawnPermit, whose only constructor is inside begin_launch
    // (the field is private to this module's parent); the JavaScript pinned the order by
    // reading its own source. Here: a launch that fails before its permit is made never
    // reaches the closure that starts the application, and one that succeeds gets it once.
    let session = session(json!({"scratch": scratch(), "display": ":99"}), ":99", None);
    let children = OwnedChildren::new();
    let started = std::cell::Cell::new(0);
    let (baseline, child) = begin_launch(
        &session.xtool,
        &POINTER_HOME,
        || {
            Ok(ImageInfo {
                signature: "s".to_owned(),
                width: 1,
                height: 1,
            })
        },
        |permit| {
            started.set(started.get() + 1);
            let mut command = Command::new("true");
            spawn_application(permit, &children, &mut command).map_err(|error| error.to_string())
        },
    )
    .expect("a launch");
    assert_eq!((baseline.as_str(), started.get()), ("s", 1));
    child.wait().expect("collect");
    assert_eq!(children.count(), 1);

    // A session that is stopping refuses the application even with a permit.
    children.begin_stopping();
    let refused = begin_launch(
        &session.xtool,
        &POINTER_HOME,
        || {
            Ok(ImageInfo {
                signature: "s".to_owned(),
                width: 1,
                height: 1,
            })
        },
        |permit| {
            let mut command = Command::new("true");
            spawn_application(permit, &children, &mut command)
                .map(|_| ())
                .map_err(|error| error.to_string())
        },
    );
    assert_eq!(
        refused,
        Err("The session is stopping or stopped; the command was not run.".to_owned())
    );
}
