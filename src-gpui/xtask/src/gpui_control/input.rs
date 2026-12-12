//! Input for the real window (ADR 0053), port of the second half of `gpui-control-support.js`.
//!
//! Input is sent with xdotool (XTEST) to the session's private display and to nothing else.
//! Coordinates are pixels of the application window, which fills the 1440x900 screen.
//! Everything here is pure: it parses a command into an [`Action`] and builds the one xdotool
//! command line that performs it. The daemon runs that line and then waits for the
//! application's idle answer.

use serde_json::Value;

use super::{invalid, js_string, slice_utf16, utf16_len};
use crate::scenarios::{SCREEN_HEIGHT, SCREEN_WIDTH};

pub const POINTER_BUTTONS: [(&str, u8); 3] = [("left", 1), ("middle", 2), ("right", 3)];
/// Modifier names as the driver spells them, and what xdotool calls the keys.
pub const INPUT_MODIFIERS: [(&str, &str); 3] =
    [("Shift", "shift"), ("Control", "ctrl"), ("Alt", "alt")];
/// Names a script may use for a key, next to X keysym names (Return, Escape, a, F5, …).
pub const KEY_ALIASES: [(&str, &str); 13] = [
    ("Enter", "Return"),
    ("Esc", "Escape"),
    ("Space", "space"),
    ("Backspace", "BackSpace"),
    ("ArrowLeft", "Left"),
    ("ArrowRight", "Right"),
    ("ArrowUp", "Up"),
    ("ArrowDown", "Down"),
    ("PageUp", "Prior"),
    ("PageDown", "Next"),
    ("Control", "ctrl"),
    ("Shift", "shift"),
    ("Alt", "alt"),
];
pub const CLICK_COUNT_MAX: i64 = 3;
pub const WHEEL_STEPS_MAX: i64 = 50;
pub const KEYS_MAX: usize = 6;
pub const TYPE_MAX: usize = 256;
pub const DRAG_HOLD_DEFAULT_MS: i64 = 200;
pub const DRAG_HOLD_MAX_MS: i64 = 3000;
pub const DRAG_STEPS: i64 = 8;
pub const DRAG_STEP_MS: i64 = 10;
/// Pause between the two halves of a click and between repeated clicks, and between the keys
/// of typed text. Shorter than the double-click time of the window system, long enough to be
/// distinct XTEST events on the local private Xvfb.
pub const CLICK_DELAY_MS: i64 = 5;
pub const TYPE_DELAY_MS: i64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i64,
    pub y: i64,
}

/// One input command as a plain action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Move(Point),
    Click {
        at: Point,
        button: u8,
        count: i64,
        modifiers: Vec<&'static str>,
    },
    Press {
        at: Point,
        button: u8,
    },
    Release {
        button: u8,
    },
    Drag {
        from: Point,
        to: Point,
        button: u8,
        modifiers: Vec<&'static str>,
        hold_ms: i64,
    },
    Wheel {
        at: Point,
        steps: i64,
        modifiers: Vec<&'static str>,
    },
    Keys(Vec<String>),
    Type(String),
}

fn integer(text: Option<&str>, name: &str, min: i64, max: i64) -> Result<i64, String> {
    super::args::integer(text, name, min, max)
}

fn point(x: Option<&str>, y: Option<&str>) -> Result<Point, String> {
    Ok(Point {
        x: integer(x, "x", 0, i64::from(SCREEN_WIDTH) - 1)?,
        y: integer(y, "y", 0, i64::from(SCREEN_HEIGHT) - 1)?,
    })
}

fn button(name: Option<&str>) -> Result<u8, String> {
    POINTER_BUTTONS
        .iter()
        .find(|(known, _)| Some(*known) == name)
        .map(|(_, number)| *number)
        .ok_or_else(|| invalid("a button is left, middle or right"))
}

fn is_modifier_spec(text: Option<&str>) -> bool {
    let Some(text) = text else {
        return false;
    };
    text.split('+')
        .all(|name| INPUT_MODIFIERS.iter().any(|(known, _)| *known == name))
}

/// "Control+Shift" becomes ["ctrl", "shift"], each modifier once.
fn modifiers(spec: Option<&str>) -> Result<Vec<&'static str>, String> {
    let names: Vec<&str> = spec.unwrap_or("").split('+').collect();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    if !is_modifier_spec(spec) || unique.len() != names.len() {
        return Err(invalid("modifiers are Shift, Control and Alt joined by +"));
    }
    Ok(names
        .iter()
        .filter_map(|name| {
            INPUT_MODIFIERS
                .iter()
                .find(|(known, _)| known == name)
                .map(|(_, key)| *key)
        })
        .collect())
}

fn key(name: &str) -> Result<String, String> {
    let resolved = KEY_ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map_or(name, |(_, keysym)| *keysym);
    let valid = (1..=32).contains(&resolved.len())
        && resolved
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    if !valid {
        return Err(invalid(
            "a key is an X keysym name such as Return, Escape or a",
        ));
    }
    Ok(resolved.to_owned())
}

// ---- Named targets (ADR 0063) -------------------------------------------------------------

/// The longest name of a target.
pub const TARGET_NAME_MAX: usize = 160;
/// The pointer commands whose points may be named targets: `click @search-field`,
/// `drag @a @b`.
pub const TARGET_COMMANDS: [&str; 4] = ["move", "click", "dblclick", "drag"];

const TARGET_MESSAGE: &str = "a target is tile:<index>, search-field, settings-button, bulk-toggle, theme-card:<id>, language-field, settings-nav:<section>, button:<i18n-key>, field:<id>, control:<id> or timeline-rail";

fn is_target_name(name: &str) -> bool {
    if matches!(
        name,
        "search-field" | "settings-button" | "bulk-toggle" | "language-field" | "timeline-rail"
    ) {
        return true;
    }
    let Some((kind, rest)) = name.split_once(':') else {
        return false;
    };
    let words = |allowed: fn(u8) -> bool| !rest.is_empty() && rest.bytes().all(allowed);
    match kind {
        "tile" => {
            rest == "0"
                || (!rest.starts_with('0')
                    && (1..=9).contains(&rest.len())
                    && rest.bytes().all(|byte| byte.is_ascii_digit()))
        }
        "theme-card" | "settings-nav" | "field" | "control" => {
            words(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        }
        "button" => {
            words(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        }
        _ => false,
    }
}

/// A target's name, with or without the @ of a pointer command.
pub fn parse_target_name(text: &str) -> Result<String, String> {
    let name = text.strip_prefix('@').unwrap_or(text);
    if utf16_len(name) > TARGET_NAME_MAX || !is_target_name(name) {
        return Err(invalid(TARGET_MESSAGE));
    }
    Ok(name.to_owned())
}

fn target_points(command: &str) -> usize {
    if command == "drag" {
        2
    } else {
        1
    }
}

/// The names of the targets a pointer command points at (its @name arguments), in order.
pub fn target_names(command: &str, args: &[String]) -> Result<Vec<String>, String> {
    if !TARGET_COMMANDS.contains(&command) {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    let mut index = 0;
    for _ in 0..target_points(command) {
        if args.get(index).is_some_and(|arg| arg.starts_with('@')) {
            names.push(parse_target_name(&args[index])?);
            index += 1;
        } else {
            index += 2;
        }
    }
    Ok(names)
}

/// The arguments with each @name replaced by the x and y of `at(name)`.
pub fn expand_targets(
    command: &str,
    args: &[String],
    at: &mut dyn FnMut(&str) -> Point,
) -> Result<Vec<String>, String> {
    if !TARGET_COMMANDS.contains(&command) {
        return Ok(args.to_vec());
    }
    let mut expanded = Vec::new();
    let mut index = 0;
    for _ in 0..target_points(command) {
        if args.get(index).is_some_and(|arg| arg.starts_with('@')) {
            let name = parse_target_name(&args[index])?;
            let Point { x, y } = at(&name);
            expanded.push(x.to_string());
            expanded.push(y.to_string());
            index += 1;
        } else {
            for arg in args.iter().skip(index).take(2) {
                expanded.push(arg.clone());
            }
            index += 2;
        }
    }
    expanded.extend(args.iter().skip(index).cloned());
    Ok(expanded)
}

/// The point a pointer command aims at in a located target (the reply of `locate`): the
/// middle of what the last frame showed of it, as a whole pixel of the window.
pub fn target_center(located: &Value) -> Result<Point, String> {
    let bounds = located.get("bounds");
    let number = |key: &str| {
        bounds
            .and_then(|bounds| bounds.get(key))
            .and_then(|value| value.as_f64())
            .filter(|value| value.is_finite())
    };
    let (Some(x), Some(y), Some(width), Some(height)) =
        (number("x"), number("y"), number("width"), number("height"))
    else {
        return Err(without_bounds(located));
    };
    if width <= 0.0 || height <= 0.0 {
        return Err(without_bounds(located));
    }
    let clamp = |value: f64, limit: u32| (value.floor() as i64).clamp(0, i64::from(limit) - 1);
    Ok(Point {
        x: clamp(x + width / 2.0, SCREEN_WIDTH),
        y: clamp(y + height / 2.0, SCREEN_HEIGHT),
    })
}

fn without_bounds(located: &Value) -> String {
    let name = located
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("a target");
    format!("The application located {name} without bounds.")
}

// ---- Parsing --------------------------------------------------------------------------------

/// What the optional arguments of a pointer command may hold.
struct PointerOptions {
    button: u8,
    count: i64,
    modifiers: Vec<&'static str>,
    hold_ms: i64,
}

/// Optional arguments of a pointer command, in any order: a button, a count, modifiers, a
/// hold.
fn pointer_options(args: &[String], count: bool, hold: bool) -> Result<PointerOptions, String> {
    let mut options = PointerOptions {
        button: 1,
        count: 1,
        modifiers: Vec::new(),
        hold_ms: DRAG_HOLD_DEFAULT_MS,
    };
    let mut seen: Vec<&str> = Vec::new();
    let mut once = |kind: &'static str| {
        if seen.contains(&kind) {
            return Err(invalid(&format!("{kind} is given twice")));
        }
        seen.push(kind);
        Ok(())
    };
    for arg in args {
        let text = arg.as_str();
        if let Some((_, number)) = POINTER_BUTTONS.iter().find(|(name, _)| *name == text) {
            once("button")?;
            options.button = *number;
        } else if is_modifier_spec(Some(text)) {
            once("modifiers")?;
            options.modifiers = modifiers(Some(text))?;
        } else if count && text.len() == 1 && text.bytes().all(|byte| byte.is_ascii_digit()) {
            once("count")?;
            options.count = integer(Some(text), "count", 1, CLICK_COUNT_MAX)?;
        } else if hold
            && (1..=4).contains(&text.len())
            && text.bytes().all(|byte| byte.is_ascii_digit())
        {
            once("holdMs")?;
            options.hold_ms = integer(Some(text), "holdMs", 0, DRAG_HOLD_MAX_MS)?;
        } else {
            return Err(invalid(&format!("unexpected argument {}", js_string(text))));
        }
    }
    Ok(options)
}

fn argument(args: &[String], index: usize) -> Option<&str> {
    args.get(index).map(String::as_str)
}

/// One input command as a plain action. Refuses anything outside the documented forms, so
/// neither the client nor the daemon passes unchecked text to xdotool.
pub fn parse_input(command: &str, args: &[String]) -> Result<Action, String> {
    let rest = |from: usize| args.get(from..).unwrap_or(&[]);
    match command {
        "move" => Ok(Action::Move(point(argument(args, 0), argument(args, 1))?)),
        "click" => {
            let options = pointer_options(rest(2), true, false)?;
            Ok(Action::Click {
                at: point(argument(args, 0), argument(args, 1))?,
                button: options.button,
                count: options.count,
                modifiers: options.modifiers,
            })
        }
        "dblclick" => {
            let pressed = optional_button(argument(args, 2))?;
            Ok(Action::Click {
                at: point(argument(args, 0), argument(args, 1))?,
                button: pressed,
                count: 2,
                modifiers: Vec::new(),
            })
        }
        "modclick" => {
            let pressed = optional_button(argument(args, 3))?;
            Ok(Action::Click {
                at: point(argument(args, 1), argument(args, 2))?,
                button: pressed,
                count: 1,
                modifiers: modifiers(argument(args, 0))?,
            })
        }
        "press" => {
            let pressed = optional_button(argument(args, 2))?;
            Ok(Action::Press {
                at: point(argument(args, 0), argument(args, 1))?,
                button: pressed,
            })
        }
        "release" => Ok(Action::Release {
            button: optional_button(argument(args, 0))?,
        }),
        "drag" => {
            let options = pointer_options(rest(4), false, true)?;
            Ok(Action::Drag {
                from: point(argument(args, 0), argument(args, 1))?,
                to: point(argument(args, 2), argument(args, 3))?,
                button: options.button,
                modifiers: options.modifiers,
                hold_ms: options.hold_ms,
            })
        }
        "wheel" => {
            let steps = integer(
                argument(args, 2),
                "steps",
                -WHEEL_STEPS_MAX,
                WHEEL_STEPS_MAX,
            )?;
            if steps == 0 {
                return Err(invalid("steps is not 0: positive turns down, negative up"));
            }
            Ok(Action::Wheel {
                at: point(argument(args, 0), argument(args, 1))?,
                steps,
                modifiers: match argument(args, 3) {
                    None => Vec::new(),
                    spec => modifiers(spec)?,
                },
            })
        }
        "keys" => {
            if args.is_empty() || args.len() > KEYS_MAX {
                return Err(invalid("keys takes one to six keys"));
            }
            Ok(Action::Keys(
                args.iter()
                    .map(|name| key(name))
                    .collect::<Result<Vec<_>, _>>()?,
            ))
        }
        "type" => {
            // Printable ASCII only: xdotool rewrites the keyboard map for any other character.
            let text = argument(args, 0).unwrap_or("");
            if text.is_empty()
                || utf16_len(text) > TYPE_MAX
                || !text.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
            {
                return Err(invalid("type takes 1 to 256 printable ASCII characters"));
            }
            Ok(Action::Type(text.to_owned()))
        }
        _ => Err(invalid("")),
    }
}

fn optional_button(name: Option<&str>) -> Result<u8, String> {
    match name {
        None => Ok(1),
        name => button(name),
    }
}

// ---- xdotool --------------------------------------------------------------------------------

/// The version `xdotool version` prints, for the doctor's report.
pub fn parse_xdotool_version(output: &str) -> Result<String, String> {
    let version = output
        .split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .find_map(|line| {
            let rest = line.strip_prefix("xdotool version ")?;
            let version: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
            (!version.is_empty()).then_some(version)
        });
    version.ok_or_else(|| {
        format!(
            "Unexpected answer of xdotool version: {}",
            js_string(&slice_utf16(output, 80))
        )
    })
}

/// The X window ID xdotool printed for the application window.
pub fn parse_window_id(output: &str) -> Result<String, String> {
    let ids: Vec<&str> = output.split_whitespace().collect();
    if ids.len() != 1
        || !(1..=10).contains(&ids[0].len())
        || !ids[0].bytes().all(|b| b.is_ascii_digit())
    {
        return Err(format!(
            "Expected one application window, xdotool found {}",
            serde_json::to_string(&ids).unwrap_or_default()
        ));
    }
    Ok(ids[0].to_owned())
}

/// The arguments of the xdotool call that finds the application window by its exact title.
pub fn window_search_arguments(title: &str) -> Vec<String> {
    let mut escaped = String::new();
    for character in title.chars() {
        if ".*+?^${}()|[]\\".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    vec![
        "search".to_owned(),
        "--name".to_owned(),
        format!("^{escaped}$"),
    ]
}

/// Gives the window the keyboard focus of its display, as a window manager does for the
/// window a user works in. The private display has no window manager, so nothing else ever
/// would, and an inactive GPUI window draws no caret and reports no focus change.
pub fn window_focus_arguments(window_id: &str) -> Result<Vec<String>, String> {
    Ok(vec![
        "windowfocus".to_owned(),
        "--sync".to_owned(),
        parse_window_id(window_id)?,
    ])
}

fn seconds(ms: i64) -> String {
    // (ms / 1000).toFixed(3) for a whole number of milliseconds.
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

fn move_to(window: &str, at: Point) -> Vec<String> {
    vec![
        "mousemove".to_owned(),
        "--window".to_owned(),
        window.to_owned(),
        "--sync".to_owned(),
        at.x.to_string(),
        at.y.to_string(),
    ]
}

fn hold(keys: &[&str], down: bool) -> Vec<String> {
    keys.iter()
        .flat_map(|name| {
            [
                if down { "keydown" } else { "keyup" }.to_owned(),
                (*name).to_owned(),
            ]
        })
        .collect()
}

/// Math.round: halves go up.
fn round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

/// The points of a drag after the press: a short first move that passes the application's
/// drag threshold, then the rest of the way in equal steps.
pub fn drag_path(from: Point, to: Point, steps: i64) -> Vec<Point> {
    let (dx, dy) = ((to.x - from.x) as f64, (to.y - from.y) as f64);
    let length = dx.hypot(dy);
    let (ux, uy) = if length >= 6.0 {
        (dx / length, dy / length)
    } else {
        (1.0, 0.0)
    };
    let first = Point {
        x: round(from.x as f64 + ux * 6.0),
        y: round(from.y as f64 + uy * 6.0),
    };
    let mut points = vec![first];
    for step in 1..=steps {
        points.push(Point {
            x: round(first.x as f64 + ((to.x - first.x) as f64 * step as f64) / steps as f64),
            y: round(first.y as f64 + ((to.y - first.y) as f64 * step as f64) / steps as f64),
        });
    }
    points
        .into_iter()
        .map(|p| Point {
            x: p.x.clamp(0, i64::from(SCREEN_WIDTH) - 1),
            y: p.y.clamp(0, i64::from(SCREEN_HEIGHT) - 1),
        })
        .collect()
}

/// The arguments of the single xdotool call that performs an action in the window. Modifiers
/// are pressed before and released after the action in the same call.
pub fn xdotool_arguments(action: &Action, window_id: &str) -> Result<Vec<String>, String> {
    let id = parse_window_id(window_id)?;
    let wrap = |held: &[&'static str], body: Vec<String>| {
        let mut reversed: Vec<&str> = held.to_vec();
        reversed.reverse();
        let mut all = hold(held, true);
        all.extend(body);
        all.extend(hold(&reversed, false));
        all
    };
    let text = |items: &[&str]| {
        items
            .iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    Ok(match action {
        Action::Move(at) => move_to(&id, *at),
        Action::Click {
            at,
            button,
            count,
            modifiers,
        } => {
            let mut body = move_to(&id, *at);
            body.extend(text(&["click", "--repeat"]));
            body.push(count.to_string());
            body.push("--delay".to_owned());
            body.push(CLICK_DELAY_MS.to_string());
            body.push(button.to_string());
            wrap(modifiers, body)
        }
        Action::Press { at, button } => {
            let mut body = move_to(&id, *at);
            body.push("mousedown".to_owned());
            body.push(button.to_string());
            body
        }
        Action::Release { button } => vec!["mouseup".to_owned(), button.to_string()],
        Action::Drag {
            from,
            to,
            button,
            modifiers,
            hold_ms,
        } => {
            let mut body = move_to(&id, *from);
            body.push("mousedown".to_owned());
            body.push(button.to_string());
            body.push("sleep".to_owned());
            body.push(seconds(*hold_ms));
            for p in drag_path(*from, *to, DRAG_STEPS) {
                body.extend(text(&["mousemove", "--window"]));
                body.push(id.clone());
                body.push(p.x.to_string());
                body.push(p.y.to_string());
                body.push("sleep".to_owned());
                body.push(seconds(DRAG_STEP_MS));
            }
            body.push("mouseup".to_owned());
            body.push(button.to_string());
            wrap(modifiers, body)
        }
        Action::Wheel {
            at,
            steps,
            modifiers,
        } => {
            let mut body = move_to(&id, *at);
            body.extend(text(&["click", "--repeat"]));
            body.push(steps.abs().to_string());
            body.push("--delay".to_owned());
            body.push(CLICK_DELAY_MS.to_string());
            // X wheel buttons: 4 turns up, 5 turns down.
            body.push(if *steps < 0 { "4" } else { "5" }.to_owned());
            wrap(modifiers, body)
        }
        Action::Keys(keys) => vec![
            "key".to_owned(),
            "--delay".to_owned(),
            TYPE_DELAY_MS.to_string(),
            keys.join("+"),
        ],
        Action::Type(typed) => vec![
            "type".to_owned(),
            "--delay".to_owned(),
            TYPE_DELAY_MS.to_string(),
            "--".to_owned(),
            typed.clone(),
        ],
    })
}

/// What a failed input call may have left pressed. Run after any xdotool failure, so a
/// modifier or a button never stays down for the next command.
pub fn release_arguments(action: &Action) -> Vec<String> {
    let (keys, buttons): (Vec<&str>, Vec<u8>) = match action {
        Action::Keys(keys) => (keys.iter().map(String::as_str).collect(), Vec::new()),
        Action::Click {
            modifiers, button, ..
        }
        | Action::Drag {
            modifiers, button, ..
        } => (modifiers.clone(), vec![*button]),
        Action::Press { button, .. } => (Vec::new(), vec![*button]),
        Action::Wheel { modifiers, .. } => (modifiers.clone(), Vec::new()),
        Action::Move(_) | Action::Release { .. } | Action::Type(_) => (Vec::new(), Vec::new()),
    };
    let mut reversed = keys;
    reversed.reverse();
    let mut arguments = hold(&reversed, false);
    for pressed in buttons {
        arguments.push("mouseup".to_owned());
        arguments.push(pressed.to_string());
    }
    arguments
}

/// How long the xdotool call of an action may take: its own pauses plus a margin.
pub fn input_budget_ms(action: &Action) -> i64 {
    let pauses = match action {
        Action::Drag { hold_ms, .. } => hold_ms + (DRAG_STEPS + 1) * DRAG_STEP_MS,
        Action::Type(text) => utf16_len(text) as i64 * TYPE_DELAY_MS * 2,
        Action::Click { count, .. } => count * CLICK_DELAY_MS * 2,
        Action::Wheel { steps, .. } => steps.abs() * CLICK_DELAY_MS * 2,
        _ => 0,
    };
    pauses + 10_000
}

/// The xdotool arguments that put the pointer at a point of the screen: an absolute move,
/// which names no window, so it can be sent while no application runs.
pub fn pointer_rest_arguments(home: &[&str]) -> Result<Vec<String>, String> {
    let at = point(home.first().copied(), home.get(1).copied())?;
    Ok(vec![
        "mousemove".to_owned(),
        at.x.to_string(),
        at.y.to_string(),
    ])
}

#[cfg(test)]
mod tests;
