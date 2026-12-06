//! `cargo xtask gpui:control <command> …` (port of `main` of `e2e/gpui/gpui-control.js`): `start`
//! runs the daemon of a session ([`super::daemon`]); every other command is a client that
//! checks its request, reads the session's manifest and asks the daemon over its socket, or,
//! for `db`, reads the database of a halted session itself.

use std::{
    ffi::OsString,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::Duration,
};

use serde_json::Value;

use super::{
    args::{validate_command, validate_session_id, INPUT_COMMANDS},
    daemon::{self, SOCKET_TIMEOUT_MS},
    env::{assert_input_display, Invoking},
};
use crate::{fsx, session_files};

pub const HELP: &str = r#"Usage: cargo xtask gpui:control start [--scenario <id>] [--release] [--frame-log]
                                       [--launch-timeout <ms 20000-120000>]
Keep start running in a terminal or an exec session. It builds the GPUI E2E binary, starts it on
a private Xvfb display with scratch XDG directories and prints READY with a session ID.
For a measurement: --release builds and starts the optimized binary of the same profile,
--frame-log makes the application write one line a frame into the evidence folder
(frames-NN.log, one file a launch), --launch-timeout waits longer for the first idle, and
scenario and restart inherit it.
In another command: cargo xtask gpui:control <command> <session> [arguments]
Observe:
  doctor            Check owned processes, the window title, class and process, the profile,
                    and that xdotool is there for the input commands
  probe             Read what the window shows now: the snapshot of the application's facts
  screenshot        Capture the private display to a PNG
  logs              Read the recent process log
  wait idle [timeoutMs<=120000]
                    Wait until the application says it is idle (default 20000 ms)
  wait <fact> <value> [timeoutMs<=90000]
                    Poll the snapshot until a fact has a value, e.g. wait library.results 7,
                    wait tooltip "Open settings" (default 15000 ms)
  dialog cancel | dialog <path> [path...]
                    Queue the answer of the next file or folder dialog instead of opening
                    it: cancelled, or up to 8 paths relative to the session scratch root
                    (media/export.csv); the application refuses a path outside it (ADR 0063)
  locate <name>     Where the last frame drew a named target, in window pixels, and its
                    middle: tile:<index>, search-field, settings-button, bulk-toggle,
                    theme-card:<id>, language-field, settings-nav:<section>,
                    button:<i18n-key>, field:<id>, control:<id>, timeline-rail (ADR 0063)
  db "<sql>"        Run one SQL query on media.db of a halted session, read-only, and print
                    the rows as JSON; refused while the application runs (halt stops it)
Act (x and y are pixels of the 1440x900 window, or @name for the middle of a named target
in move, click, dblclick and drag: click @search-field, drag @tile:0 @tile:5; each command
returns the snapshot once the application is idle again, and fails when it is not idle
within 20000 ms):
  move <x> <y>                     Move the pointer
  click <x> <y> [left|middle|right] [count 1-3] [Shift|Control|Alt joined by +]
  dblclick <x> <y> [button]        click with count 2
  modclick <modifiers> <x> <y> [button]
                                   click while holding modifiers; they are always released
  press <x> <y> [button]           Move and hold a button down
  release [button]                 Let the button go where the pointer is
  drag <x1> <y1> <x2> <y2> [button] [holdMs 0-3000] [modifiers]
                                   Press, hold (default 200 ms), move 6 px, then the rest
  wheel <x> <y> <steps +-50> [modifiers]
                                   Turn the wheel over a point: positive down, negative up
  keys <key> [key...]              Press a key, or several as a chord: keys Control a
  type <text>                      Type printable ASCII text into the focused field
Control:
  scenario <id>     Restart the application in a named state on a fresh profile and seed
  restart [timeoutMs 20000-120000]
                    (default: the session's --launch-timeout)
                    Restart the application on the profile and media directory it has, in
                    no scenario; the answer's launch member has the times of that launch
  halt              Stop the application only: the display, the profile and the media stay,
                    so media.db can be read (db) until restart or scenario starts it again
  stop              Stop owned processes and remove the scratch root; evidence is kept
Scenarios are the entries of src-gpui/xtask/data/scenarios.json. Only one GPUI control session
per checkout, and never next to test:e2e:gpui. Input is sent with xdotool to the session's
private display only; the first input command of a launch makes the window the active one of
that display. There are no selectors: the window has no DOM, and a test reads the snapshot
instead (docs/development/testing.md, "GPUI window driver")."#;

/// `cargo xtask gpui:control …`.
pub fn main(root: &Path, args: &[OsString]) -> u8 {
    let args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let Some((command, rest)) = args.split_first() else {
        println!("{HELP}");
        return 0;
    };
    match command.as_str() {
        "help" => {
            println!("{HELP}");
            0
        }
        "start" => daemon::start(root, rest),
        _ => match answer(root, command, rest).and_then(Answer::printed) {
            Ok(output) => {
                println!("{output}");
                0
            }
            Err(message) => {
                eprintln!("error: {message}");
                1
            }
        },
    }
}

/// A command of a session (`rest` is the session ID and the arguments): the value of the
/// daemon's answer, with whole numbers as JavaScript reads them (`220.0` is `220`), or why it
/// failed. The session test's runner calls it in its own process (ADR 0082, D11), with the
/// same checks as the client of the command line.
pub fn request(root: &Path, command: &str, rest: &[String]) -> Result<Value, String> {
    answer(root, command, rest).map(Answer::into_value)
}

/// What a command of a session answered, as the client of the command line prints it.
enum Answer {
    /// `stop` of a session that was already stopped, answered from its manifest without the
    /// daemon: one compact line, as the JavaScript client printed it (`JSON.stringify(value)`).
    AlreadyStopped(Value),
    /// The daemon's value: indented (`JSON.stringify(value, null, 2)`).
    Daemon(Value),
}

impl Answer {
    fn into_value(self) -> Value {
        match self {
            Self::AlreadyStopped(value) | Self::Daemon(value) => value,
        }
    }

    fn printed(self) -> Result<String, String> {
        match self {
            Self::AlreadyStopped(value) => {
                serde_json::to_string(&value).map_err(|error| error.to_string())
            }
            Self::Daemon(value) => pretty(value),
        }
    }
}

fn answer(root: &Path, command: &str, rest: &[String]) -> Result<Answer, String> {
    let (id, args) = match rest.split_first() {
        Some((id, args)) => (Some(id.as_str()), args),
        None => (None, &[][..]),
    };
    let id = validate_session_id(id)?;
    let evidence = root.join("artifacts/gpui-control").join(id);
    if command == "db" {
        return db(&evidence, args).map(Answer::Daemon);
    }
    validate_command(command, args)?;
    let manifest = session_files::read_manifest(&evidence)?;
    if manifest.get("status").and_then(Value::as_str) == Some("stopped") && command == "stop" {
        // In this order (`preserve_order`); without an evidence member there is none, as
        // `JSON.stringify` leaves out `undefined`.
        let mut stopped = serde_json::Map::new();
        stopped.insert("status".to_owned(), Value::from("stopped"));
        if let Some(evidence) = manifest.get("evidence") {
            stopped.insert("evidence".to_owned(), evidence.clone());
        }
        return Ok(Answer::AlreadyStopped(Value::Object(stopped)));
    }
    // Input never leaves for a display this command could be running on itself.
    if INPUT_COMMANDS.contains(&command) {
        assert_input_display(&manifest, &Invoking::from_process())?;
    }
    let socket = manifest
        .get("socket")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let session = evidence.join("session.json");
    let mut stream = UnixStream::connect(socket).map_err(|error| {
        match fsx::errno_name(&error) {
            Some(code @ ("ENOENT" | "ECONNREFUSED")) => format!(
                "The controller for {id} is not reachable ({code}); it may have exited. Inspect {} and the checkout lock. Never delete a lock because a client cannot connect.",
                session.display()
            ),
            _ => fsx::node_message(&error, "connect", Path::new(socket)),
        }
    })?;
    let timeout = Some(Duration::from_millis(SOCKET_TIMEOUT_MS));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    let request = serde_json::json!({"command": command, "args": args});
    stream
        .write_all(format!("{request}\n").as_bytes())
        .map_err(|error| fsx::node_message(&error, "write", Path::new(socket)))?;
    let mut response = Vec::new();
    if let Err(error) = stream.read_to_end(&mut response) {
        return Err(match error.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                "Control command timed out".to_owned()
            }
            _ => fsx::node_message(&error, "read", Path::new(socket)),
        });
    }
    let result: Value = serde_json::from_slice(&response)
        .map_err(|_| "Controller closed without a response".to_owned())?;
    if result.get("ok") != Some(&Value::Bool(true)) {
        return Err(match result.get("error") {
            Some(Value::String(error)) => error.clone(),
            Some(other) => other.to_string(),
            None => "The controller answered without a result.".to_owned(),
        });
    }
    Ok(Answer::Daemon(whole_numbers(
        result.get("value").cloned().unwrap_or(Value::Null),
    )))
}

/// `JSON.stringify(value, null, 2)`: a number that is a whole number has no fraction (the
/// application writes `220.0`, JavaScript printed `220`).
fn pretty(value: Value) -> Result<String, String> {
    serde_json::to_string_pretty(&whole_numbers(value)).map_err(|error| error.to_string())
}

fn whole_numbers(value: Value) -> Value {
    match value {
        Value::Number(number) if number.is_f64() => match number.as_f64() {
            Some(float) if float.fract() == 0.0 && float.abs() < 9_007_199_254_740_992.0 => {
                Value::from(float as i64)
            }
            _ => Value::Number(number),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(whole_numbers).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, whole_numbers(value)))
                .collect(),
        ),
        other => other,
    }
}

/// `db <session> "<sql>"`: the rows of one query on the session's `media.db`, opened
/// read-only, only while the application of the session does not run (`halt`), with the
/// guards of the session files.
fn db(evidence: &Path, args: &[String]) -> Result<Value, String> {
    let [sql] = args else {
        return Err(super::invalid("db takes one SQL query"));
    };
    let manifest = session_files::read_manifest(evidence)?;
    let rows = session_files::query_db(&manifest, sql, &[], &session_files::process_alive, None)?;
    Ok(whole_numbers(Value::Array(
        rows.into_iter().map(Value::Object).collect(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_float_is_printed_as_javascript_prints_it() {
        let value = serde_json::json!({"x": 220.0, "y": 0.5, "n": 7, "list": [1.0, -3.0, 2.25]});
        assert_eq!(
            pretty(value).expect("json"),
            "{\n  \"x\": 220,\n  \"y\": 0.5,\n  \"n\": 7,\n  \"list\": [\n    1,\n    -3,\n    2.25\n  ]\n}"
        );
    }
}
