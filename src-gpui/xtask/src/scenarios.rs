//! The scenario catalogue of the window driver: id -> description, theme and seed of every
//! start state, in `data/scenarios.json` (port of `e2e/gpui/scenarios.js` and `scenarios.json`).
//!
//! A scenario lives in two places that tests keep in step: `SCENARIOS` in
//! `media_tagger_client/src/scenario.rs` (the start state the application builds) and this
//! catalogue (the description and the seed the driver writes first). ADR 0082 records why the
//! steps the old scenario files held for the window (`gpui`) are gone: nothing has run them
//! since the comparison harness left (epic E22).
//!
//! `kit`, the board of every shared control, is no catalogue scenario: it has no entry and no
//! specs. `gpui:control start --scenario kit` starts on it for review, with no media.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::seed::validate_seed;

pub const THEMES: [&str; 2] = ["dark", "light"];
/// The id of the board of every shared control (`KIT` of the client's `scenario.rs`).
pub const KIT: &str = "kit";
/// The private display's size, fixed by `gpui:control start`.
pub const SCREEN_WIDTH: u32 = 1440;
pub const SCREEN_HEIGHT: u32 = 900;
/// Where the pointer of a fresh private display rests: the middle of the screen.
pub const POINTER_HOME: [&str; 2] = ["720", "450"];

const CATALOGUE: &str = include_str!("../data/scenarios.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    description: String,
    theme: String,
    seed: String,
}

/// A start state of the application and the media it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scenario {
    pub id: String,
    pub description: String,
    pub theme: String,
    pub seed: String,
}

/// `KIT_BOARD`: it starts without being a catalogue scenario.
pub fn kit_board() -> Scenario {
    Scenario {
        id: KIT.to_owned(),
        description: String::new(),
        theme: "dark".to_owned(),
        seed: "empty".to_owned(),
    }
}

/// The text of the error for an id that is not lower-case words joined by single hyphens.
const INVALID_ID: &str = "Invalid control command or arguments (a scenario id is lower-case words joined by single hyphens). Run cargo xtask gpui:control help.";

/// `id` when it is lower-case words (ASCII letters and digits) joined by single hyphens and at
/// most 64 characters long.
pub fn validate_scenario_id(id: &str) -> Result<&str, String> {
    let word = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    if id.encode_utf16().count() > 64 || !id.split('-').all(word) {
        return Err(INVALID_ID.to_owned());
    }
    Ok(id)
}

fn validate(id: &str, entry: Entry) -> Result<Scenario, String> {
    validate_scenario_id(id)?;
    if !THEMES.contains(&entry.theme.as_str()) {
        return Err(format!(
            "Scenario {id}: theme must be one of {}",
            THEMES.join(", ")
        ));
    }
    validate_seed(&entry.seed)?;
    Ok(Scenario {
        id: id.to_owned(),
        description: entry.description,
        theme: entry.theme,
        seed: entry.seed,
    })
}

/// Every scenario of `text` (the JSON of `data/scenarios.json`), by id, in id order.
pub fn parse_catalogue(text: &str) -> Result<BTreeMap<String, Scenario>, String> {
    let entries: BTreeMap<String, Entry> =
        serde_json::from_str(text).map_err(|error| format!("the scenario catalogue: {error}"))?;
    entries
        .into_iter()
        .map(|(id, entry)| validate(&id, entry).map(|scenario| (id, scenario)))
        .collect()
}

/// Every scenario of the catalogue compiled into xtask.
pub fn load_catalogue() -> Result<BTreeMap<String, Scenario>, String> {
    parse_catalogue(CATALOGUE)
}

/// The scenario `id`, or the board of the shared controls for `kit`.
pub fn require_scenario(
    catalogue: &BTreeMap<String, Scenario>,
    id: &str,
) -> Result<Scenario, String> {
    validate_scenario_id(id)?;
    if id == KIT && !catalogue.contains_key(id) {
        return Ok(kit_board());
    }
    catalogue.get(id).cloned().ok_or_else(|| {
        let known: Vec<&str> = catalogue.keys().map(String::as_str).collect();
        let known = if known.is_empty() {
            "none".to_owned()
        } else {
            known.join(", ")
        };
        format!("Unknown scenario {id}; known: {known}")
    })
}

#[cfg(test)]
mod tests;
