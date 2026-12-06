//! `wait idle [ms]` and `wait <fact> <value> [ms]` (port of `parseWait`, `factAt`,
//! `factEquals`, `requireIdle` and `waitForFact`). A fact is a path into the snapshot of the
//! state probe; the value is JSON when it parses as JSON (7, true, null, "text") and plain
//! text otherwise.

use serde_json::Value;

use super::{
    args::{integer, IDLE_TIMEOUT_MAX_MS, IDLE_TIMEOUT_MS},
    invalid, js_json, Clock,
};

pub const WAIT_DEFAULT_MS: u64 = 15_000;
pub const WAIT_MAX_MS: u64 = 90_000;
pub const WAIT_INTERVAL_MS: u64 = 50;

#[derive(Debug, Clone, PartialEq)]
pub enum Wait {
    Idle {
        timeout_ms: u64,
    },
    Fact {
        path: String,
        expected: Value,
        timeout_ms: u64,
    },
}

fn timeout(text: Option<&String>, fallback: u64, max: u64) -> Result<u64, String> {
    match text {
        None => Ok(fallback),
        Some(text) => integer(Some(text), "timeoutMs", 1, max as i64).map(|value| value as u64),
    }
}

/// A dotted path of letters and indexes (one to three digits), such as `library.results` or
/// `scrollbars.0.visible`; never a segment that names something of a prototype.
fn is_fact_path(path: &str) -> bool {
    let mut parts = path.split('.');
    let letters =
        |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphabetic());
    let Some(first) = parts.next() else {
        return false;
    };
    letters(first)
        && parts.all(|part| {
            letters(part)
                || ((1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
        })
        && !path
            .split('.')
            .any(|part| matches!(part, "__proto__" | "constructor" | "prototype"))
}

/// `wait idle [timeoutMs]` or `wait <fact> <value> [timeoutMs]`.
pub fn parse_wait(args: &[String]) -> Result<Wait, String> {
    if args.first().map(String::as_str) == Some("idle") {
        if args.len() > 2 {
            return Err(invalid("wait idle takes an optional timeout"));
        }
        return Ok(Wait::Idle {
            timeout_ms: timeout(args.get(1), IDLE_TIMEOUT_MS, IDLE_TIMEOUT_MAX_MS)?,
        });
    }
    if args.len() < 2 {
        return Err(invalid("wait takes idle, or a fact and its value"));
    }
    if !is_fact_path(&args[0]) {
        return Err(invalid("a fact is a dotted path such as library.results"));
    }
    let expected =
        serde_json::from_str::<Value>(&args[1]).unwrap_or_else(|_| Value::String(args[1].clone()));
    Ok(Wait::Fact {
        path: args[0].clone(),
        expected,
        timeout_ms: timeout(args.get(2), WAIT_DEFAULT_MS, WAIT_MAX_MS)?,
    })
}

/// The value at a dotted path of a snapshot; `None` when the path leads nowhere. Only the
/// own members of an object and the elements of an array are followed (and the `length` of an
/// array, as JavaScript's `hasOwn` does), never anything of a prototype.
pub fn fact_at<'a>(snapshot: &'a Value, path: &str) -> Option<std::borrow::Cow<'a, Value>> {
    let mut value = std::borrow::Cow::Borrowed(snapshot);
    for part in path.split('.') {
        let next = match value.as_ref() {
            Value::Object(map) => map.get(part).cloned(),
            Value::Array(items) => {
                if part == "length" {
                    Some(Value::from(items.len()))
                } else {
                    part.parse::<usize>()
                        .ok()
                        .filter(|index| index.to_string() == part)
                        .and_then(|index| items.get(index).cloned())
                }
            }
            _ => None,
        };
        value = std::borrow::Cow::Owned(next?);
    }
    Some(value)
}

/// JSON equality as JavaScript's `JSON.stringify` comparison sees it, except that the order
/// of an object's keys does not matter: a number is its value as a double (`1` is `1.0`).
pub fn json_equal(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| json_equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| json_equal(a, b)))
        }
        (a, b) => a == b,
    }
}

/// A fact that is missing equals nothing, not even `null`.
pub fn fact_equals(actual: Option<&Value>, expected: &Value) -> bool {
    actual.is_some_and(|actual| json_equal(actual, expected))
}

/// What an input command or `wait idle` returns, or the error of an application that stayed
/// busy.
pub fn require_idle(reply: &Value, what: &str) -> Result<Value, String> {
    if reply.get("idle") != Some(&Value::Bool(true)) {
        let waited = reply
            .get("waitedMs")
            .map_or_else(|| "undefined".to_owned(), js_json);
        let busy: Vec<&str> = reply
            .get("busy")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let busy = if busy.is_empty() {
            "unknown".to_owned()
        } else {
            busy.join(", ")
        };
        return Err(format!(
            "The application was not idle {what} (waited {waited} ms); busy: {busy}."
        ));
    }
    let mut result = serde_json::Map::new();
    result.insert("idle".to_owned(), Value::Bool(true));
    result.insert(
        "waitedMs".to_owned(),
        reply.get("waitedMs").cloned().unwrap_or(Value::Null),
    );
    result.insert(
        "snapshot".to_owned(),
        reply.get("snapshot").cloned().unwrap_or(Value::Null),
    );
    Ok(Value::Object(result))
}

/// The fact `wait` found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub path: String,
    pub value: Value,
    pub waited_ms: u64,
    pub snapshot: Value,
}

/// Asks `probe` for a snapshot until the fact has its value or the time is up. `clock` is
/// the clock, so a test needs no real time.
pub fn wait_for_fact(
    probe: &mut dyn FnMut() -> Result<Value, String>,
    path: &str,
    expected: &Value,
    timeout_ms: u64,
    clock: &dyn Clock,
) -> Result<Found, String> {
    let started = clock.now_ms();
    loop {
        let reply = probe()?;
        let snapshot = reply.get("snapshot").cloned().unwrap_or(Value::Null);
        let actual = fact_at(&snapshot, path);
        if fact_equals(actual.as_deref(), expected) {
            return Ok(Found {
                path: path.to_owned(),
                value: actual
                    .map(std::borrow::Cow::into_owned)
                    .unwrap_or(Value::Null),
                waited_ms: clock.now_ms().saturating_sub(started),
                snapshot,
            });
        }
        if clock.now_ms().saturating_sub(started) >= timeout_ms {
            let shown = match actual.as_deref() {
                None => "null".to_owned(),
                Some(value) => js_json(value),
            };
            return Err(format!(
                "{path} did not become {} within {timeout_ms} ms; it is {shown}.",
                js_json(expected)
            ));
        }
        clock.sleep_ms(WAIT_INTERVAL_MS);
    }
}

#[cfg(test)]
mod tests;
