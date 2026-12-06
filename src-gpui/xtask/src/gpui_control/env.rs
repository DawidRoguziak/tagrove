//! The environments of the session's children and the display they may reach (port of
//! `sessionEnvironment`, `displayEnvironment`, `assertPrivateDisplayName` and
//! `assertInputDisplay`). The manifest (`session.json`) is a JSON value here as it is a
//! parsed object in the JavaScript: a field it lacks is a field with no value.

use std::{
    ffi::{OsStr, OsString},
    path::Path,
};

use serde_json::Value;

use super::{scratch::assert_scratch_path, Env};
use crate::{display::DisplayEnv, fsx};

/// The seeded media directory of the running scenario, exported to the application.
pub const SCENARIO_MEDIA_VARIABLE: &str = "MEDIATAGGER_GPUI_SCENARIO_MEDIA";
/// Names the file of the application's frame log (`media_tagger_client::probe`); set only for
/// a session started with `--frame-log`.
pub const FRAME_LOG_VARIABLE: &str = "MEDIATAGGER_GPUI_FRAME_LOG";
/// The directory every path of a dialog answer must lie in: the session's scratch root
/// (`media_tagger_client::probe`, ADR 0063). The application refuses every answer without it.
pub const DIALOG_ROOT_VARIABLE: &str = "MEDIATAGGER_E2E_DIALOG_ROOT";
/// The `PATH` of the X tools unless the caller names one.
pub const DEFAULT_SEARCH_PATH: &str = "/usr/bin:/bin";

fn manifest_str<'a>(manifest: &'a Value, key: &str) -> Option<&'a str> {
    manifest.get(key).and_then(Value::as_str)
}

/// `display` when it is a private display (`:N`, not `:0` or `:1`).
pub fn assert_private_display_name(display: Option<&str>) -> Result<&str, String> {
    let digits = display.and_then(|display| display.strip_prefix(':'));
    match (display, digits) {
        (Some(display), Some(digits))
            if !digits.is_empty()
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && !matches!(display, ":0" | ":1") =>
        {
            Ok(display)
        }
        _ => Err("Refusing: the session display is not a private display.".to_owned()),
    }
}

/// `path.join(scratch, parts…)`.
fn join(scratch: &str, parts: &[&str]) -> String {
    let mut path = Path::new(scratch).to_path_buf();
    for part in parts {
        path.push(part);
    }
    fsx::normalize(&path).to_string_lossy().into_owned()
}

fn os(text: impl AsRef<OsStr>) -> OsString {
    text.as_ref().to_owned()
}

/// The environment of the application. XDG directories, the X authority, the D-Bus address and
/// the display all point into the session, so the profile, portal state and window stay out of
/// the user's session. The D-Bus address names a socket that does not exist: GPUI runs without
/// the desktop portal instead of reaching the user's session bus.
///
/// The frame log is off unless `frame_log` names its file: a variable of the caller's own
/// environment never turns it on.
pub fn session_environment(
    base: &Env,
    manifest: &Value,
    frame_log: Option<&str>,
) -> Result<Env, String> {
    let scratch = assert_scratch_path(manifest_str(manifest, "scratch"))?;
    if frame_log.is_some_and(|file| !file.starts_with('/')) {
        return Err("Refusing: the frame log path is not absolute.".to_owned());
    }
    let display = assert_private_display_name(manifest_str(manifest, "display"))?;
    let mut env = base.clone();
    let mut set = |name: &str, value: String| {
        env.insert(os(name), os(value));
    };
    set("XDG_DATA_HOME", join(scratch, &["data"]));
    set("XDG_CONFIG_HOME", join(scratch, &["config"]));
    set("XDG_CACHE_HOME", join(scratch, &["cache"]));
    set("XDG_RUNTIME_DIR", join(scratch, &["runtime"]));
    set(
        "DBUS_SESSION_BUS_ADDRESS",
        format!("unix:path={}", join(scratch, &["runtime", "bus"])),
    );
    set("XAUTHORITY", join(scratch, &["Xauthority"]));
    set("DISPLAY", display.to_owned());
    set("LANGUAGE", "en".to_owned());
    set("LC_ALL", "C.UTF-8".to_owned());
    set("LANG", "C.UTF-8".to_owned());
    set(SCENARIO_MEDIA_VARIABLE, join(scratch, &["media"]));
    set(DIALOG_ROOT_VARIABLE, scratch.to_owned());
    // GPUI prefers Wayland whenever a compositor answers; the session has only its Xvfb.
    env.remove(OsStr::new("WAYLAND_DISPLAY"));
    env.remove(OsStr::new("WAYLAND_SOCKET"));
    env.remove(OsStr::new(FRAME_LOG_VARIABLE));
    if let Some(file) = frame_log {
        env.insert(os(FRAME_LOG_VARIABLE), os(file));
    }
    Ok(env)
}

/// The environment of the X tools (xprop, import). Display and authority come only from the
/// session manifest, so a stray `DISPLAY` or `XAUTHORITY` of the caller cannot redirect a
/// capture.
pub fn display_environment(manifest: &Value, search_path: &str) -> Result<Env, String> {
    let scratch = assert_scratch_path(manifest_str(manifest, "scratch"))?;
    let display = assert_private_display_name(manifest_str(manifest, "display"))?;
    let mut env = Env::new();
    env.insert(os("PATH"), os(search_path));
    env.insert(os("DISPLAY"), os(display));
    env.insert(os("MEDIATAGGER_NATIVE_DISPLAY"), os(display));
    env.insert(os("XAUTHORITY"), os(join(scratch, &["Xauthority"])));
    Ok(env)
}

/// The three variables `assert_private_display` reads, from an environment.
pub fn display_env_of(env: &Env) -> DisplayEnv {
    let get = |name: &str| {
        env.get(OsStr::new(name))
            .map(|value| value.to_string_lossy().into_owned())
    };
    DisplayEnv {
        display: get("DISPLAY"),
        native_display: get("MEDIATAGGER_NATIVE_DISPLAY"),
        xauthority: get("XAUTHORITY"),
    }
}

/// The two variables of the environment a command was started in that name a display.
#[derive(Debug, Clone, Default)]
pub struct Invoking {
    pub display: Option<String>,
    pub wayland_display: Option<String>,
}

impl Invoking {
    pub fn from_process() -> Self {
        Self {
            display: std::env::var("DISPLAY").ok(),
            wayland_display: std::env::var("WAYLAND_DISPLAY").ok(),
        }
    }
}

/// Input goes to the display the session started and to no other. The display comes from the
/// session manifest; the command is refused when the manifest names none, names a display that
/// may be a real desktop, or names the display of the environment the command was started in
/// (its X display or its Wayland session).
pub fn assert_input_display(manifest: &Value, invoking: &Invoking) -> Result<String, String> {
    let Some(display) = manifest_str(manifest, "display").filter(|display| !display.is_empty())
    else {
        return Err("Refusing input: the session manifest names no display.".to_owned());
    };
    if assert_private_display_name(Some(display)).is_err() {
        return Err(format!(
            "Refusing input: {} is not a private display.",
            super::js_string(display)
        ));
    }
    if let Some(own) = invoking.display.as_deref().filter(|own| !own.is_empty()) {
        if screenless(own) == display {
            return Err(format!(
                "Refusing input: {display} is the DISPLAY of the invoking environment, not a session's own display."
            ));
        }
    }
    if invoking.wayland_display.as_deref() == Some(display) {
        return Err(format!(
            "Refusing input: {display} is the Wayland session of the invoking environment."
        ));
    }
    Ok(display.to_owned())
}

/// `name` without a trailing `.<screen>`.
fn screenless(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((display, screen))
            if !screen.is_empty() && screen.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            display
        }
        _ => name,
    }
}

#[cfg(test)]
mod tests;
