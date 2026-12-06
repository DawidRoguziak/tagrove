//! The read-only tools of a measurement session (port of `e2e/gpui/measure.js`;
//! docs/development/testing.md, "Measurements on a real library"). They read a directory
//! listing, a frame log or `/proc` and print JSON; they start nothing and write nothing.

mod fingerprint;
pub(crate) mod frames;
mod memory;

use std::{ffi::OsString, path::Path};

use serde_json::{Number, Value};

use crate::USAGE;

const HELP: &str = "Usage: cargo xtask measure <command>
  fingerprint <directory>        Files, bytes and a hash over path, size and modification time
                                 of every file below the directory (contents are not read)
  frames <frame log> [after] [upTo]
                                 Statistics of the GPUI frame log for the frames after
                                 <after> up to <upTo>, as two probes' \"frames\" name them
  memory <pid>                   Resident and proportional memory of a process and of every
                                 process it started";

/// A usage error (exit 64) or a failure while reading (exit 1).
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Usage(String),
    Read(String),
}

/// `measure <command> …`: the answer as pretty JSON on stdout.
pub fn main(_root: &Path, args: &[OsString]) -> u8 {
    let args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match run(&args, Path::new("/proc")) {
        Ok(value) => {
            match serde_json::to_string_pretty(&value) {
                Ok(text) => println!("{text}"),
                Err(error) => {
                    eprintln!("{error}");
                    return 1;
                }
            }
            0
        }
        Err(Failure::Usage(message)) => {
            eprintln!("{message}");
            USAGE
        }
        Err(Failure::Read(message)) => {
            eprintln!("{message}");
            1
        }
    }
}

/// A whole number of at most 15 digits (`^\d{1,15}$` with ASCII digits).
fn whole(text: Option<&str>, name: &str) -> Result<f64, Failure> {
    match text {
        Some(text)
            if (1..=15).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            text.parse()
                .map_err(|_| Failure::Usage(format!("{name} must be a whole number\n{HELP}")))
        }
        _ => Err(Failure::Usage(format!(
            "{name} must be a whole number\n{HELP}"
        ))),
    }
}

fn run(args: &[String], proc_root: &Path) -> Result<Value, Failure> {
    let Some((command, rest)) = args.split_first() else {
        return Err(Failure::Usage(HELP.to_owned()));
    };
    match (command.as_str(), rest) {
        ("fingerprint", [directory]) => fingerprint::fingerprint_tree(Path::new(directory))
            .map(|fingerprint| fingerprint.to_json())
            .map_err(Failure::Read),
        ("frames", [log, bounds @ ..]) if bounds.len() <= 2 => {
            // The log is read before the numbers are looked at, as the JavaScript did.
            let text = std::fs::read(log)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .map_err(|error| {
                    Failure::Read(crate::fsx::node_message(&error, "open", Path::new(log)))
                })?;
            let parsed = frames::parse_frame_log(&text).map_err(Failure::Read)?;
            let after = match bounds.first() {
                None => 0.0,
                Some(text) => whole(Some(text), "after")?,
            };
            let up_to = match bounds.get(1) {
                None => f64::INFINITY,
                Some(text) => whole(Some(text), "upTo")?,
            };
            Ok(frames::frame_stats(&parsed, after, up_to, 16.7))
        }
        ("memory", [pid]) => {
            let pid = whole(Some(pid), "pid")?;
            Ok(memory::memory_of_tree(pid as u64, proc_root))
        }
        _ => Err(Failure::Usage(HELP.to_owned())),
    }
}

/// A JSON number the way `JSON.stringify` prints it: an integral value without a fraction.
pub(crate) fn number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        return Value::from(value as i64);
    }
    Number::from_f64(value).map_or(Value::Null, Value::Number)
}

#[cfg(test)]
mod tests;
