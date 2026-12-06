//! The identity of the build and the window the driver launches (port of
//! `validateGpuiIdentity›, `assertBakedIdentifier›, `parseWindowProperties› and
//! `assertWindowIdentity›). The constants are literals on purpose; the tests compare them with
//! `build_e2e.rs› and with the identifier rule of the adapter (`identity.rs› of
//! `media_tagger_gpui›), so a change of the profile cannot go unnoticed.

use std::path::{Path, PathBuf};

use super::js_string;
use crate::fsx;

pub const EXPECTED_IDENTIFIER: &str = "com.example.mediatagger.gpui.e2e";
pub const EXPECTED_WINDOW_TITLE: &str = "Tagrove GPUI E2E";
/// The identifiers of the Tauri application, which no session may launch.
pub const TAURI_IDENTIFIERS: [&str; 3] = [
    "com.example.mediatagger",
    "com.example.mediatagger.dev",
    "com.example.mediatagger.e2e",
];

/// What a launch is about to start: the values come from `build_e2e.rs› and `boot›; each is
/// `None› when the caller has nothing.
#[derive(Debug, Clone, Default)]
pub struct Identity<'a> {
    pub identifier: Option<&'a str>,
    pub window_title: Option<&'a str>,
    pub target_dir: Option<&'a Path>,
    pub binary_path: Option<&'a Path>,
}

fn shown(value: Option<&str>) -> &str {
    value.unwrap_or("undefined")
}

fn shown_path(value: Option<&Path>) -> String {
    value.map_or_else(|| "undefined".to_owned(), |path| path.display().to_string())
}

/// `path.resolve(path)›: lexical, against the current directory when relative.
fn resolve_here(path: &Path) -> PathBuf {
    if path.is_absolute() {
        fsx::normalize(path)
    } else {
        let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        fsx::resolve(&here, path)
    }
}

/// The controller launches one binary only: the isolated E2E profile of the GPUI adapter,
/// built into its own target directory. A change that points at another profile, title or
/// target directory is refused before anything is built, locked or started.
///
/// A session runs exactly one binary of that target directory: the debug one, or with
/// `release› (`start --release›, a measurement) the optimized one and not the debug one.
pub fn validate_gpui_identity(
    identity: &Identity,
    root: &Path,
    release: bool,
) -> Result<(), String> {
    let identifier = identity.identifier;
    if identifier != Some(EXPECTED_IDENTIFIER)
        || !EXPECTED_IDENTIFIER.ends_with(".gpui.e2e")
        || identifier.is_some_and(|identifier| TAURI_IDENTIFIERS.contains(&identifier))
    {
        return Err(format!(
            "Refusing GPUI control: expected isolated identifier {EXPECTED_IDENTIFIER}, received {}",
            shown(identifier)
        ));
    }
    if identity.window_title != Some(EXPECTED_WINDOW_TITLE) {
        return Err(format!(
            "Refusing GPUI control: expected isolated window title {EXPECTED_WINDOW_TITLE}, received {}",
            shown(identity.window_title)
        ));
    }
    let expected_target = fsx::resolve(root, Path::new("src-gpui/target-e2e"));
    if identity.target_dir.map(resolve_here).as_deref() != Some(expected_target.as_path())
        || !expected_target.ends_with("target-e2e")
    {
        return Err(format!(
            "Refusing GPUI control with unsafe target directory: {}",
            shown_path(identity.target_dir)
        ));
    }
    let expected_binary = expected_target
        .join(if release { "release" } else { "debug" })
        .join("media_tagger_gpui");
    if identity.binary_path.map(resolve_here).as_deref() != Some(expected_binary.as_path()) {
        return Err(format!(
            "Refusing GPUI control with a binary outside the E2E target: {}",
            shown_path(identity.binary_path)
        ));
    }
    Ok(())
}

/// What `media_tagger_gpui --identifier› printed must be the E2E identifier, whatever the
/// build script believes it built.
pub fn assert_baked_identifier(output: Option<&str>) -> Result<String, String> {
    let baked = output.unwrap_or("").trim();
    if baked != EXPECTED_IDENTIFIER {
        return Err(format!(
            "Refusing to launch a binary built for {} instead of {EXPECTED_IDENTIFIER}",
            js_string(baked)
        ));
    }
    Ok(baked.to_owned())
}

/// The window of the application as `xprop› reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowProperties {
    pub title: Option<String>,
    pub wm_class: Vec<String>,
    pub pid: Option<u64>,
}

/// The lines of a text as a JavaScript regular expression with the `m› flag sees them.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// The value of the first line `NAME(TYPE) = value› of `xprop› output.
fn property<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    lines(text).find_map(|line| {
        let rest = line.strip_prefix(name)?.strip_prefix('(')?;
        let (kind, value) = rest.split_once(") = ")?;
        let valid = !kind.is_empty()
            && kind
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_');
        valid.then_some(value)
    })
}

/// The strings in double quotes of a property value, as written (escapes kept).
fn quoted(value: &str) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut found = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        if chars[start] != '"' {
            start += 1;
            continue;
        }
        let mut index = start + 1;
        let mut closed = None;
        while index < chars.len() {
            match chars[index] {
                '"' => {
                    closed = Some(index);
                    break;
                }
                '\\' if index + 1 < chars.len() => index += 2,
                '\\' => break,
                _ => index += 1,
            }
        }
        match closed {
            Some(end) => {
                found.push(chars[start + 1..end].iter().collect());
                start = end + 1;
            }
            None => start += 1,
        }
    }
    found
}

/// `xprop WM_NAME _NET_WM_NAME WM_CLASS _NET_WM_PID› of the application window.
pub fn parse_window_properties(text: &str) -> WindowProperties {
    let title = property(text, "_NET_WM_NAME").or_else(|| property(text, "WM_NAME"));
    let pid = property(text, "_NET_WM_PID")
        .map(str::trim)
        .filter(|pid| !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()));
    WindowProperties {
        title: title.and_then(|title| quoted(title).into_iter().next()),
        wm_class: property(text, "WM_CLASS").map(quoted).unwrap_or_default(),
        pid: pid.and_then(|pid| pid.parse().ok()),
    }
}

/// The window on the private display must be the one the controller started: the E2E title,
/// the E2E identifier as its window class, and the process the controller owns.
pub fn assert_window_identity(properties: &WindowProperties, pid: u64) -> Result<(), String> {
    if properties.title.as_deref() != Some(EXPECTED_WINDOW_TITLE) {
        let title = properties
            .title
            .as_deref()
            .map_or_else(|| "null".to_owned(), js_string);
        return Err(format!("Refusing unexpected window title: {title}"));
    }
    if properties.wm_class.is_empty()
        || properties
            .wm_class
            .iter()
            .any(|name| name != EXPECTED_IDENTIFIER)
    {
        let classes = serde_json::to_string(&properties.wm_class).unwrap_or_default();
        return Err(format!("Refusing unexpected window class: {classes}"));
    }
    if properties.pid != Some(pid) {
        let shown = properties
            .pid
            .map_or_else(|| "null".to_owned(), |pid| pid.to_string());
        return Err(format!(
            "Refusing a window of process {shown}; the session owns {pid}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
