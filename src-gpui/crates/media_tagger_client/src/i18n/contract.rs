//! The locale contract: what every locale file must share with the English one (epic E03,
//! ADR 0082). `cargo xtask locale:check` and the generator of `cargo xtask locale:generate`
//! use it through `#[path]`, and the client compiles it under `cfg(test)` and checks the real
//! files with it (`contract_tests.rs`), so `cargo xtask test:client` catches a broken locale too.
//!
//! It depends on nothing but `std` and `serde_json` (no `crate::` path), because xtask includes
//! this file as a module of its own. The results do not depend on the `preserve_order` feature
//! of `serde_json`: leaves are visited in the order of their paths.

use std::{collections::BTreeMap, fs, path::Path};

use serde_json::Value;

/// The locale directory, relative to the repository root.
pub const LOCALES_DIR: &str = "src-gpui/crates/media_tagger_client/locales";
/// The one list of interface languages, in the order the language setting shows them; the
/// client checks `Language::ALL` against it.
pub const LANGUAGES_FILE: &str = "languages.json";

/// One leaf of a locale tree: the type name of its value (`string`, `number`, `boolean` or
/// `null`) and the value.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    pub kind: &'static str,
    pub value: Value,
}

/// The codes of `languages.json` in `locales_dir`: a non-empty list of unique strings that
/// starts with `en`.
pub fn load_language_codes(locales_dir: &Path) -> Result<Vec<String>, String> {
    let path = locales_dir.join(LANGUAGES_FILE);
    let list = read_json(&path)?;
    let codes: Vec<Option<&str>> = match list.get("languages").and_then(Value::as_array) {
        Some(languages) => languages
            .iter()
            .map(|entry| entry.get("code").and_then(Value::as_str))
            .collect(),
        None => Vec::new(),
    };
    let mut seen = std::collections::BTreeSet::new();
    let valid = !codes.is_empty()
        && codes
            .iter()
            .all(|code| code.is_some_and(|code| seen.insert(code)))
        && codes[0] == Some("en");
    if !valid {
        return Err(format!(
            "{LOCALES_DIR}/{LANGUAGES_FILE}: languages must be a non-empty list of unique codes starting with en"
        ));
    }
    Ok(codes.into_iter().flatten().map(str::to_owned).collect())
}

/// The locale file of `code` in `locales_dir`.
pub fn read_locale(locales_dir: &Path, code: &str) -> Result<Value, String> {
    read_json(&locales_dir.join(format!("{code}.json")))
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Every leaf of a tree under its path: `a.b` for an object key (a top-level key has no dot),
/// `a[0]` for an array element. An empty object or array has no leaf.
pub fn flatten(value: &Value) -> BTreeMap<String, Leaf> {
    let mut leaves = BTreeMap::new();
    flatten_into(value, "", &mut leaves);
    leaves
}

fn flatten_into(value: &Value, path: &str, leaves: &mut BTreeMap<String, Leaf>) {
    match value {
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                flatten_into(entry, &format!("{path}[{index}]"), leaves);
            }
        }
        Value::Object(entries) => {
            for (key, entry) in entries {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                flatten_into(entry, &child, leaves);
            }
        }
        _ => {
            leaves.insert(
                path.to_owned(),
                Leaf {
                    kind: kind(value),
                    value: value.clone(),
                },
            );
        }
    }
}

/// Whitespace as the `\s` of a JavaScript regular expression reads it.
fn is_space(c: char) -> bool {
    // Unicode White_Space without U+0085, plus the byte order mark.
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

/// The byte ranges of the `{{ name }}` placeholders of a text, left to right and without
/// overlap: `{{`, white space, one or more of `[A-Za-z0-9_.]`, white space, `}}`. Where a
/// match fails the scan moves on by one character, so `{{{a}}}` has one placeholder, from the
/// second brace.
pub fn placeholder_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("{{") {
        let start = from + found;
        match match_placeholder(&text[start..]) {
            Some(length) => {
                spans.push((start, start + length));
                from = start + length;
            }
            None => from = start + 1,
        }
    }
    spans
}

/// The length of the placeholder `text` starts with, if it starts with one.
fn match_placeholder(text: &str) -> Option<usize> {
    let mut rest = text.strip_prefix("{{")?;
    rest = rest.trim_start_matches(is_space);
    let name = rest.len() - rest.trim_start_matches(is_name).len();
    if name == 0 {
        return None;
    }
    rest = rest[name..].trim_start_matches(is_space);
    rest = rest.strip_prefix("}}")?;
    Some(text.len() - rest.len())
}

/// The whole tokens (with their spaces) of a text, sorted: `{{ count }}` is not `{{count}}`.
pub fn placeholders(text: &str) -> Vec<String> {
    let mut tokens: Vec<String> = placeholder_spans(text)
        .into_iter()
        .map(|(start, end)| text[start..end].to_owned())
        .collect();
    tokens.sort();
    tokens
}

fn json_list(items: &[String]) -> String {
    serde_json::to_string(items).unwrap_or_default()
}

/// "??" or "?" between two letters: the mark of a lost non-ASCII character.
fn has_lost_character(text: &str) -> bool {
    if text.contains("??") {
        return true;
    }
    let chars: Vec<char> = text.chars().collect();
    chars
        .windows(3)
        .any(|window| window[1] == '?' && window[0].is_alphabetic() && window[2].is_alphabetic())
}

/// What `locale` (the file of `code`) lacks or adds against `canonical`, in this order: for
/// every leaf of the canonical file a missing leaf, a different type or different
/// placeholders; for a language other than `en` every text with a lost character; every leaf
/// the canonical file lacks.
pub fn validate_locale_tree(canonical: &Value, locale: &Value, code: &str) -> Vec<String> {
    let mut errors = Vec::new();
    let expected = flatten(canonical);
    let actual = flatten(locale);

    for (key, expected_leaf) in &expected {
        let Some(actual_leaf) = actual.get(key) else {
            errors.push(format!("{code}: missing {key}"));
            continue;
        };
        if actual_leaf.kind != expected_leaf.kind {
            errors.push(format!(
                "{code}: {key} has type {}, expected {}",
                actual_leaf.kind, expected_leaf.kind
            ));
            continue;
        }
        let of = |leaf: &Leaf| leaf.value.as_str().map(placeholders).unwrap_or_default();
        let (found, wanted) = (of(actual_leaf), of(expected_leaf));
        if found != wanted {
            errors.push(format!(
                "{code}: {key} placeholders {}, expected {}",
                json_list(&found),
                json_list(&wanted)
            ));
        }
    }

    if code != "en" {
        for (key, leaf) in &actual {
            let canonical_text = expected.get(key).and_then(|leaf| leaf.value.as_str());
            if let (Some(text), Some(canonical_text)) = (leaf.value.as_str(), canonical_text) {
                if !canonical_text.contains('?') && has_lost_character(text) {
                    errors.push(format!(
                        "{code}: {key} has a literal \"?\" inside a word (lost non-ASCII character)"
                    ));
                }
            }
        }
    }

    for key in actual.keys() {
        if !expected.contains_key(key) {
            errors.push(format!("{code}: extra {key}"));
        }
    }
    errors
}

/// The codes of `languages.json` and every error of every locale file: a file set that is not
/// one `<code>.json` per code, and the errors of [`validate_locale_tree`] for each code against
/// `en`.
pub fn validate_all_locales(locales_dir: &Path) -> Result<(Vec<String>, Vec<String>), String> {
    let codes = load_language_codes(locales_dir)?;
    let mut files: Vec<String> = fs::read_dir(locales_dir)
        .map_err(|error| format!("cannot read {}: {error}", locales_dir.display()))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json") && name != LANGUAGES_FILE)
        .collect();
    files.sort();
    let mut wanted: Vec<String> = codes.iter().map(|code| format!("{code}.json")).collect();
    wanted.sort();

    let mut errors = Vec::new();
    if files != wanted {
        errors.push(format!(
            "locale files {}, expected {}",
            json_list(&files),
            json_list(&wanted)
        ));
    }
    let canonical = read_locale(locales_dir, "en")?;
    for code in &codes {
        let locale = read_locale(locales_dir, code)?;
        errors.extend(validate_locale_tree(&canonical, &locale, code));
    }
    Ok((codes, errors))
}
