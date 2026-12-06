//! The window driver `cargo xtask gpui:control` (port of `e2e/gpui/gpui-control.js` and
//! `gpui-control-support.js`, plan tooling-in-rust, stages 5a and 5b): the daemon of a session
//! (`start`, [`daemon`]) and its client ([`client`]), and the parts they are made of: the
//! grammar of the commands, the input sent through xdotool, the guards of identity,
//! environment, scratch root and lock, the conversation with the application's control
//! surface, the settle rule, the serial command queue and the owned process groups.
//!
//! The parts take their dependencies as parameters where a test needs that (the clock, the
//! program runner, the `/proc` directory, the image description), so their tests need neither a
//! display nor a window; the daemon wires the real ones in.
//!
//! Every refusal keeps the text of the JavaScript driver, except that the commands are named
//! `cargo xtask gpui:control …` (ADR 0082).

pub mod args;
pub mod capture;
pub mod client;
pub mod daemon;
pub mod dialog;
pub mod env;
pub mod identity;
pub mod input;
pub mod launch;
pub mod lock;
pub mod probe_channel;
pub mod procs;
pub mod queue;
pub mod scratch;
pub mod settle;
pub mod surface;
pub mod tool;
pub mod wait;
pub mod xtool;
pub mod xvfb;

use std::{
    collections::BTreeMap,
    ffi::OsString,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

pub use client::main;

/// The environment of a child process (`{...process.env}` in the JavaScript).
pub type Env = BTreeMap<OsString, OsString>;

/// The error of a command or argument outside the documented forms, worded as the driver
/// words it; `detail` is what was wrong (may be empty).
pub fn invalid(detail: &str) -> String {
    let detail = if detail.is_empty() {
        String::new()
    } else {
        format!(" ({detail})")
    };
    format!("Invalid control command or arguments{detail}. Run cargo xtask gpui:control help.")
}

/// The length JavaScript's `.length` reports: UTF-16 code units.
pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The time of the driver: milliseconds and sleeping, so a test owns it (`now` and `sleep` of
/// the JavaScript's `waitForFact`, the timers of the probe channel).
pub trait Clock {
    fn now_ms(&self) -> u64;
    fn sleep_ms(&self, ms: u64);
}

/// The wall clock (`Date.now()`).
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
            })
    }

    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

/// `JSON.stringify` of a value as JavaScript prints it: a number that is a whole number has no
/// fraction (`1.0` is `1`). Messages quote values with it.
pub fn js_json(value: &Value) -> String {
    match value {
        Value::Number(number) => number_text(number.as_f64().unwrap_or(f64::NAN), number),
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(js_json).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => {
            let parts: Vec<String> = map
                .iter()
                .map(|(key, value)| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_default(),
                        js_json(value)
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        other => other.to_string(),
    }
}

fn number_text(float: f64, number: &serde_json::Number) -> String {
    if float.is_finite() && float.fract() == 0.0 && float.abs() < 1e21 {
        format!("{float:.0}")
    } else {
        number.to_string()
    }
}

/// A number as `JSON.stringify` prints it inside an array: `null` for what JSON cannot hold.
pub fn js_number(float: f64) -> String {
    match serde_json::Number::from_f64(float) {
        Some(number) => number_text(float, &number),
        None => "null".to_owned(),
    }
}

/// `JSON.stringify(text)`.
pub fn js_string(text: &str) -> String {
    crate::fsx::json_string(text)
}

/// The first `count` UTF-16 units of `text` (`text.slice(0, count)`), cut at a character.
pub fn slice_utf16(text: &str, count: usize) -> String {
    let mut units = 0;
    let mut kept = String::new();
    for character in text.chars() {
        units += character.len_utf16();
        if units > count {
            break;
        }
        kept.push(character);
    }
    kept
}
