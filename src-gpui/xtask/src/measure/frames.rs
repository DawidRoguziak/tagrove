//! Statistics of the GPUI frame log (`media_tagger_client::probe::frame_log_line`): the frames
//! after one probe's `frames` up to another's.

use serde_json::{Map, Value};

use super::number;

/// One line of the log. The numbers are `f64` as in the JavaScript (`Number(...)`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub frame: f64,
    pub start_us: f64,
    pub took_us: f64,
}

/// `^(\d+) (\d+) (\d+)$` with ASCII digits.
fn parse_line(line: &str) -> Option<Frame> {
    let mut parts = line.split(' ');
    let mut next = || {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse::<f64>().ok()
    };
    let frame = Frame {
        frame: next()?,
        start_us: next()?,
        took_us: next()?,
    };
    parts.next().is_none().then_some(frame)
}

/// A line is `<frame> <start in µs of the Unix time> <µs the UI thread took>`. A last line
/// that was cut while the application was still writing is dropped; any other malformed line
/// is an error.
pub fn parse_frame_log(text: &str) -> Result<Vec<Frame>, String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let complete = text.ends_with('\n');
    let mut frames = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        match parse_line(line) {
            Some(frame) => frames.push(frame),
            None if index == lines.len() - 1 && !complete => {}
            None => {
                return Err(format!(
                    "Line {} of the frame log is not a frame: {}",
                    index + 1,
                    crate::fsx::json_string(line)
                ))
            }
        }
    }
    Ok(frames)
}

/// The nearest-rank percentile of numbers sorted upwards.
pub fn percentile(sorted: &[f64], share: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (share / 100.0 * sorted.len() as f64).ceil();
    let index = rank.clamp(1.0, sorted.len() as f64) as usize;
    Some(sorted[index - 1])
}

/// JavaScript's `Number(value.toFixed(digits))`: the nearest decimal with `digits` places of the
/// exact value, a tie going up.
pub fn round(value: f64, digits: usize) -> f64 {
    if !value.is_finite() || value < 0.0 {
        return value;
    }
    // A double has at most 1,074 fractional digits, but those of the values here end far
    // sooner: 40 places hold every digit that can decide a tie.
    let exact = format!("{value:.40}");
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let kept = &fraction[..digits];
    let up = fraction
        .as_bytes()
        .get(digits)
        .is_some_and(|digit| *digit >= b'5');
    let Ok(scaled) = format!("{whole}{kept}").parse::<u128>() else {
        return value;
    };
    let scaled = scaled + u128::from(up);
    let divisor = 10u128.pow(digits as u32);
    format!(
        "{}.{:0width$}",
        scaled / divisor,
        scaled % divisor,
        width = digits
    )
    .parse()
    .unwrap_or(value)
}

/// `{mean, p50, p95, p99, max}` of the values, each rounded to two places; all `null` for none.
fn spread(values: &[f64]) -> Value {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mut object = Map::new();
    let figures: [(&str, Option<f64>); 5] = if sorted.is_empty() {
        [
            ("mean", None),
            ("p50", None),
            ("p95", None),
            ("p99", None),
            ("max", None),
        ]
    } else {
        [
            (
                "mean",
                Some(sorted.iter().fold(0.0, |sum, value| sum + value) / sorted.len() as f64),
            ),
            ("p50", percentile(&sorted, 50.0)),
            ("p95", percentile(&sorted, 95.0)),
            ("p99", percentile(&sorted, 99.0)),
            ("max", sorted.last().copied()),
        ]
    };
    for (name, value) in figures {
        object.insert(
            name.to_owned(),
            value.map_or(Value::Null, |value| number(round(value, 2))),
        );
    }
    Value::Object(object)
}

/// The frames after `after` up to and with `up_to`, as two snapshots' `frames` name them: how
/// many, how long the UI thread took for each (ms) and how far their starts lie apart (ms).
/// `over_ms` counts the frames that took longer than one refresh of a 60 Hz display.
pub fn frame_stats(frames: &[Frame], after: f64, up_to: f64, over_ms: f64) -> Value {
    let chosen: Vec<&Frame> = frames
        .iter()
        .filter(|frame| frame.frame > after && frame.frame <= up_to)
        .collect();
    let took: Vec<f64> = chosen.iter().map(|frame| frame.took_us / 1000.0).collect();
    let intervals: Vec<f64> = chosen
        .windows(2)
        .map(|pair| (pair[1].start_us - pair[0].start_us) / 1000.0)
        .collect();
    let span_ms = match (chosen.first(), chosen.last()) {
        (Some(first), Some(last)) => (last.start_us + last.took_us - first.start_us) / 1000.0,
        _ => 0.0,
    };
    let mut object = Map::new();
    object.insert("frames".to_owned(), Value::from(chosen.len()));
    object.insert("spanMs".to_owned(), number(round(span_ms, 1)));
    object.insert("tookMs".to_owned(), spread(&took));
    object.insert(
        "over".to_owned(),
        Value::from(took.iter().filter(|value| **value > over_ms).count()),
    );
    object.insert("intervalMs".to_owned(), spread(&intervals));
    Value::Object(object)
}
