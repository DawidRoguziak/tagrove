use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::{display::assert_private_display, gpui_control::scratch::SCRATCH_PREFIX};

// The runner of the X tools without a display: display and authority of the manifest, the
// proof before every run, nothing runs when the proof refuses. Port of the createXTool tests
// of gpui-launch.test.js. (The test that a runner without its proof is not built is a type
// here: the proof is an argument of XTool::new.)

/// A recorded run of the fake program runner.
type Event = (String, Vec<String>, ToolRun);

struct Recorded {
    events: Arc<Mutex<Vec<String>>>,
    runs: Arc<Mutex<Vec<Event>>>,
}

fn scratch() -> String {
    std::env::temp_dir()
        .join(format!("{SCRATCH_PREFIX}launch-test"))
        .display()
        .to_string()
}

/// A /proc that holds one Xvfb: the session's, on `display›, with the session's authority.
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

fn session(
    manifest: Value,
    served: &str,
    failing: Option<&'static str>,
) -> (XTool, Recorded, tempfile::TempDir) {
    let proc_root = fake_proc(served);
    let events: Arc<Mutex<Vec<String>>> = Arc::default();
    let runs: Arc<Mutex<Vec<Event>>> = Arc::default();
    let xtool = XTool::new(
        move || manifest.clone(),
        "/usr/bin",
        {
            let events = Arc::clone(&events);
            let root = proc_root.path().to_path_buf();
            move |env| {
                assert_private_display(env, &root, None)?;
                events.lock().expect("events").push(format!(
                    "proved {}",
                    env.display.clone().unwrap_or_default()
                ));
                Ok(())
            }
        },
        {
            let events = Arc::clone(&events);
            let runs = Arc::clone(&runs);
            move |command, args, run| {
                events.lock().expect("events").push(command.to_owned());
                runs.lock()
                    .expect("runs")
                    .push((command.to_owned(), args.to_vec(), run.clone()));
                if failing == Some(command) {
                    return Err(ToolError::from(format!("{command} failed")));
                }
                Ok(ToolOutput::default())
            }
        },
        15_000,
    );
    (xtool, Recorded { events, runs }, proc_root)
}

#[test]
fn a_tool_runs_with_the_environment_of_the_manifest_after_the_proof() {
    let manifest = json!({"scratch": scratch(), "display": ":99"});
    let (xtool, recorded, _proc) = session(manifest, ":99", None);

    xtool
        .run(
            "xdotool",
            &["mousemove".to_owned(), "720".to_owned(), "450".to_owned()],
            None,
        )
        .expect("a tool");

    assert_eq!(
        *recorded.events.lock().expect("events"),
        ["proved :99", "xdotool"]
    );
    let runs = recorded.runs.lock().expect("runs");
    let (command, args, run) = &runs[0];
    assert_eq!(command, "xdotool");
    assert_eq!(args, &["mousemove", "720", "450"]);
    // Display and authority of the manifest and nothing of the caller's environment.
    assert_eq!(
        run,
        &ToolRun {
            env: [
                ("PATH", "/usr/bin".to_owned()),
                ("DISPLAY", ":99".to_owned()),
                ("MEDIATAGGER_NATIVE_DISPLAY", ":99".to_owned()),
                ("XAUTHORITY", format!("{}/Xauthority", scratch())),
            ]
            .into_iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect(),
            timeout_ms: 15_000,
        }
    );
}

#[test]
fn a_call_may_name_its_own_timeout() {
    let manifest = json!({"scratch": scratch(), "display": ":99"});
    let (xtool, recorded, _proc) = session(manifest, ":99", None);
    xtool.run("xprop", &[], Some(1234)).expect("a tool");
    assert_eq!(recorded.runs.lock().expect("runs")[0].2.timeout_ms, 1234);
}

#[test]
fn a_display_that_is_not_the_sessions_private_one_runs_nothing() {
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
        let (xtool, recorded, _proc) = session(manifest.clone(), ":99", None);
        let error = xtool
            .run("xdotool", &[], None)
            .expect_err(&manifest.to_string());
        assert!(
            error.message.contains(pattern),
            "{manifest}: {}",
            error.message
        );
        assert!(
            recorded.events.lock().expect("events").is_empty(),
            "{manifest}"
        );
    }
}

#[test]
fn the_manifest_is_read_for_every_run() {
    let manifests = Arc::new(Mutex::new(json!({"scratch": scratch(), "display": ":99"})));
    let proc_root = fake_proc(":123");
    let displays: Arc<Mutex<Vec<String>>> = Arc::default();
    let xtool = XTool::new(
        {
            let manifests = Arc::clone(&manifests);
            move || manifests.lock().expect("manifest").clone()
        },
        "/usr/bin",
        |_| Ok(()),
        {
            let displays = Arc::clone(&displays);
            move |_, _, run| {
                displays.lock().expect("displays").push(
                    run.env[std::ffi::OsStr::new("DISPLAY")]
                        .to_string_lossy()
                        .into_owned(),
                );
                Ok(ToolOutput::default())
            }
        },
        1,
    );
    xtool.run("a", &[], None).expect("first");
    *manifests.lock().expect("manifest") = json!({"scratch": scratch(), "display": ":123"});
    xtool.run("a", &[], None).expect("second");
    assert_eq!(*displays.lock().expect("displays"), [":99", ":123"]);
    drop(proc_root);
}
