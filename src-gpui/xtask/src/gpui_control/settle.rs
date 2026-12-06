//! When a launched window has drawn and stopped changing, and how long a launch took (port of
//! `createSettleTracker`, `parseImageInfo` and `launchTimes`).

use super::{js_number, js_string};

/// Two captures in a row with the same pixels, different from the display before the window
/// opened, mean the window has drawn and stopped changing.
///
/// A window whose animated pictures play (the probe's `animations`, epic E20) never stops
/// changing, and the application already counts a frame that only advanced an animation as
/// rest (the idle rule, ADR 0058). For a capture taken while animations play, two captures in
/// a row that both differ from the display before the window opened are enough: the window
/// has drawn and the display shows it. The application's own idle answer comes first in
/// either case.
#[derive(Debug, Clone)]
pub struct SettleTracker {
    baseline: String,
    previous: Option<String>,
}

impl SettleTracker {
    pub fn new(baseline: &str) -> Self {
        Self {
            baseline: baseline.to_owned(),
            previous: None,
        }
    }

    /// Whether the window has settled after a capture with this signature.
    pub fn observe(&mut self, signature: &str, animated: bool) -> bool {
        let drawn = signature != self.baseline;
        let settled = drawn
            && if animated {
                self.previous
                    .as_deref()
                    .is_some_and(|previous| previous != self.baseline)
            } else {
                self.previous.as_deref() == Some(signature)
            };
        self.previous = Some(signature.to_owned());
        settled
    }
}

/// `magick identify -format "%# %w %h"`: pixel signature, width, height.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub signature: String,
    pub width: u64,
    pub height: u64,
}

pub fn parse_image_info(text: Option<&str>) -> Result<ImageInfo, String> {
    let trimmed = text.unwrap_or("").trim();
    let parts: Vec<&str> = trimmed.split(' ').collect();
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if let [signature, width, height] = parts[..] {
        if signature.len() == 64
            && signature
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            && digits(width)
            && digits(height)
        {
            if let (Ok(width), Ok(height)) = (width.parse(), height.parse()) {
                return Ok(ImageInfo {
                    signature: signature.to_owned(),
                    width,
                    height,
                });
            }
        }
    }
    Err(format!(
        "Unexpected image description: {}",
        text.map_or_else(|| "undefined".to_owned(), js_string)
    ))
}

/// The wall-clock marks of one launch, in milliseconds: the process was started, the window
/// carried its identity (found by polling), the control surface said hello, the application
/// said it was idle (its window drawn, nothing owed), the display had stopped changing.
#[derive(Debug, Clone, Copy)]
pub struct LaunchMarks {
    pub spawned: f64,
    pub window: f64,
    pub hello: f64,
    pub idle: f64,
    pub settled: f64,
}

/// The times of one launch as the controller saw them, in milliseconds after it started the
/// process. Each mark must be a finite time and none may lie before the one before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaunchTimes {
    pub window_ms: f64,
    pub hello_ms: f64,
    pub idle_ms: f64,
    pub settled_ms: f64,
}

pub fn launch_times(marks: LaunchMarks) -> Result<LaunchTimes, String> {
    let list = [
        marks.spawned,
        marks.window,
        marks.hello,
        marks.idle,
        marks.settled,
    ];
    if list
        .iter()
        .enumerate()
        .any(|(index, mark)| !mark.is_finite() || (index > 0 && *mark < list[index - 1]))
    {
        let shown: Vec<String> = list.iter().map(|mark| js_number(*mark)).collect();
        return Err(format!(
            "The launch marks are not in order: [{}]",
            shown.join(",")
        ));
    }
    Ok(LaunchTimes {
        window_ms: marks.window - marks.spawned,
        hello_ms: marks.hello - marks.spawned,
        idle_ms: marks.idle - marks.spawned,
        settled_ms: marks.settled - marks.spawned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // gpui-control-support.test.js: "the times of a launch count from the start of the process
    // and need their order".
    #[test]
    fn the_times_of_a_launch_count_from_the_start_of_the_process_and_need_their_order() {
        let marks = |spawned, window, hello, idle, settled| LaunchMarks {
            spawned,
            window,
            hello,
            idle,
            settled,
        };
        assert_eq!(
            launch_times(marks(1000.0, 1400.0, 1400.0, 1650.0, 2100.0)),
            Ok(LaunchTimes {
                window_ms: 400.0,
                hello_ms: 400.0,
                idle_ms: 650.0,
                settled_ms: 1100.0,
            })
        );
        for (given, shown) in [
            (
                marks(1000.0, 900.0, 1400.0, 1650.0, 2100.0),
                "[1000,900,1400,1650,2100]",
            ),
            (
                marks(1000.0, 1400.0, 1400.0, 1300.0, 2100.0),
                "[1000,1400,1400,1300,2100]",
            ),
            // A mark that is missing is not a finite time (undefined in the JavaScript).
            (
                marks(1000.0, 1400.0, 1400.0, 1650.0, f64::NAN),
                "[1000,1400,1400,1650,null]",
            ),
            (
                marks(f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN),
                "[null,null,null,null,null]",
            ),
        ] {
            assert_eq!(
                launch_times(given),
                Err(format!("The launch marks are not in order: {shown}"))
            );
        }
    }

    // gpui-control-support.test.js: "the display has settled after two equal captures that
    // differ from the empty display".
    #[test]
    fn the_display_has_settled_after_two_equal_captures_that_differ_from_the_empty_display() {
        let mut settled = SettleTracker::new("empty");
        let seen: Vec<bool> = [
            "empty", "empty", "frame-1", "frame-2", "frame-2", "frame-3", "frame-3",
        ]
        .iter()
        .map(|signature| settled.observe(signature, false))
        .collect();
        assert_eq!(seen, [false, false, false, false, true, false, true]);
    }

    // gpui-control-support.test.js: "while animations play, two captures of the drawn window
    // settle without being equal".
    #[test]
    fn while_animations_play_two_captures_of_the_drawn_window_settle_without_being_equal() {
        let mut settled = SettleTracker::new("empty");
        let seen: Vec<bool> = ["empty", "frame-1", "frame-2", "frame-3"]
            .iter()
            .map(|signature| settled.observe(signature, true))
            .collect();
        assert_eq!(seen, [false, false, true, true]);
        // The display before the window opened never counts, also not as the capture before.
        let mut fresh = SettleTracker::new("empty");
        assert!(!fresh.observe("empty", true));
        assert!(!fresh.observe("frame-1", true));
        assert!(!fresh.observe("empty", true));
        assert!(!fresh.observe("frame-2", true));
        // Animations that ended fall back to two equal captures.
        assert!(fresh.observe("frame-2", false));
    }

    // gpui-control-support.test.js: "reads signature and size of a capture".
    #[test]
    fn reads_signature_and_size_of_a_capture() {
        let signature = "0123456789abcdef".repeat(4);
        assert_eq!(
            parse_image_info(Some(&format!("{signature} 1440 900\n"))),
            Ok(ImageInfo {
                signature: signature.clone(),
                width: 1440,
                height: 900,
            })
        );
        for text in [
            Some(String::new()),
            Some("1440 900".to_owned()),
            Some(format!("{signature} 1440")),
            Some(format!("{} 1440 900", signature.to_uppercase())),
            Some(format!("{signature}  1440 900")),
            None,
        ] {
            let error = parse_image_info(text.as_deref()).expect_err(&format!("{text:?}"));
            assert!(error.starts_with("Unexpected image description"), "{error}");
        }
    }
}
