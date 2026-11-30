//! Helpers shared by the test modules of this binary.

use std::{collections::HashMap, ffi::OsString, path::Path};

/// A process environment made of exactly `vars`.
pub fn env_of(vars: &[(&str, &OsString)]) -> impl Fn(&str) -> Option<OsString> {
    let vars: HashMap<String, OsString> = vars
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).clone()))
        .collect();
    move |name| vars.get(name).cloned()
}

pub fn error_of(result: Result<(), Box<dyn std::error::Error>>) -> String {
    match result {
        Ok(()) => panic!("expected the startup to stop"),
        Err(error) => error.to_string(),
    }
}

pub fn is_empty_dir(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true)
}

pub const NO_DISPLAY: &str = "no display server: neither WAYLAND_DISPLAY nor DISPLAY is set";

pub const BINARY: &str = env!("CARGO_BIN_EXE_media_tagger_gpui");
