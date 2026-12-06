//! The answers of a session as a spec reads them: a snapshot or any value of a command with
//! dotted paths that are `null` where JavaScript's `?.` was `undefined`, and checks that
//! return an error instead of panicking (`node:assert` of the JavaScript specs). Numbers are
//! compared as JavaScript compares them, as doubles (`7` equals `7.0`).

use serde_json::Value;

use crate::gpui_control::js_json;

/// A value of the session: a command's answer, a snapshot, a part of one.
#[derive(Debug, Clone, PartialEq)]
pub struct Snap(pub Value);

static NULL: Value = Value::Null;

/// The value at a dotted path (`lightbox.video.state`, `scrollbars.0.name`): `null` for a
/// member or an item that is not there, and below a value that is not an object or array.
pub fn at<'v>(value: &'v Value, path: &str) -> &'v Value {
    if path.is_empty() {
        return value;
    }
    path.split('.').fold(value, |value, key| match value {
        Value::Object(map) => map.get(key).unwrap_or(&NULL),
        Value::Array(items) => key
            .parse::<usize>()
            .ok()
            .and_then(|index| items.get(index))
            .unwrap_or(&NULL),
        _ => &NULL,
    })
}

impl Snap {
    pub fn at(&self, path: &str) -> &Value {
        at(&self.0, path)
    }

    /// The part at `path` as a value of its own.
    pub fn part(&self, path: &str) -> Snap {
        Snap(self.at(path).clone())
    }

    pub fn f64(&self, path: &str) -> Option<f64> {
        self.at(path).as_f64()
    }

    #[cfg(test)]
    pub fn i64(&self, path: &str) -> Option<i64> {
        let value = self.at(path);
        value.as_i64().or_else(|| {
            value
                .as_f64()
                .filter(|float| float.fract() == 0.0 && float.abs() < 9_007_199_254_740_992.0)
                .map(|float| float as i64)
        })
    }

    pub fn str(&self, path: &str) -> Option<&str> {
        self.at(path).as_str()
    }

    pub fn bool(&self, path: &str) -> Option<bool> {
        self.at(path).as_bool()
    }

    pub fn is_null(&self, path: &str) -> bool {
        self.at(path).is_null()
    }

    /// The first item of the array at `path` whose member `key` is `value`
    /// (`list.find((item) => item[key] === value)`), or `null`.
    pub fn find(&self, path: &str, key: &str, value: &str) -> &Value {
        match self.at(path) {
            Value::Array(items) => items
                .iter()
                .find(|item| item.get(key).and_then(Value::as_str) == Some(value))
                .unwrap_or(&NULL),
            _ => &NULL,
        }
    }

    /// Whether the array at `path` holds the string `item` (`list.includes(item)`).
    pub fn includes(&self, path: &str, item: &str) -> bool {
        match self.at(path) {
            Value::Array(items) => items.iter().any(|each| each.as_str() == Some(item)),
            _ => false,
        }
    }
}

impl std::fmt::Display for Snap {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&js_json(&self.0))
    }
}

/// Deep equality as `assert.deepEqual` sees JSON: numbers as doubles, members in any order.
pub fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| json_eq(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, value)| y.get(key).is_some_and(|other| json_eq(value, other)))
        }
        _ => a == b,
    }
}

/// The error of an equality check: both values as JavaScript prints them, after `message`.
pub fn equality(actual: &Value, expected: &Value, message: Option<String>) -> Result<(), String> {
    if json_eq(actual, expected) {
        return Ok(());
    }
    let values = format!("{} !== {}", js_json(actual), js_json(expected));
    Err(match message {
        Some(message) => format!("{message}: {values}"),
        None => format!("Expected values to be equal: {values}"),
    })
}

/// The error of a closeness check: `|actual - expected| <= margin`.
pub fn closeness(actual: &Value, expected: f64, margin: f64, what: &str) -> Result<(), String> {
    match actual.as_f64() {
        Some(value) if (value - expected).abs() <= margin => Ok(()),
        _ => Err(format!(
            "{what}: {} is not within {} of {}",
            js_json(actual),
            crate::gpui_control::js_number(margin),
            crate::gpui_control::js_number(expected)
        )),
    }
}

/// `check_eq!(actual, expected[, message…])`: returns the error from the step when the two
/// differ as JSON (numbers as doubles). Both sides go through `serde_json::json!`; `expected`
/// is one token tree (a literal, a name, `[…]`, `{…}`, or an expression in parentheses).
macro_rules! check_eq {
    ($actual:expr, $expected:tt $(,)?) => {
        $crate::e2e::snap::equality(&serde_json::json!($actual), &serde_json::json!($expected), None)?
    };
    ($actual:expr, $expected:tt, $($message:tt)+) => {
        $crate::e2e::snap::equality(
            &serde_json::json!($actual),
            &serde_json::json!($expected),
            Some(format!($($message)+)),
        )?
    };
}

/// `check!(condition, message…)`: returns the message from the step when the condition is false.
macro_rules! check {
    ($condition:expr, $($message:tt)+) => {
        if !$condition {
            return Err(format!($($message)+));
        }
    };
}

/// `check_close!(actual, expected, margin, what)`: returns an error from the step unless the
/// number `actual` is within `margin` of `expected`.
#[allow(unused_macros)]
macro_rules! check_close {
    ($actual:expr, $expected:expr, $margin:expr, $what:expr $(,)?) => {
        $crate::e2e::snap::closeness(
            &serde_json::json!($actual),
            $expected as f64,
            $margin as f64,
            $what,
        )?
    };
}

#[allow(unused_imports)]
pub(crate) use {check, check_close, check_eq};
