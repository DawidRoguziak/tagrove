//! What several specs share (port of the helpers of the specs of `e2e/gpui/specs/`): opening a
//! tile, closing the lightbox, tagging, the search field, the places of controls, the database
//! of a halted session and the arithmetic of `Math.round`.

use std::time::Duration;

use serde_json::Value;

use super::super::{
    context::Cx,
    select::Check,
    snap::{check, check_eq, Snap},
};
use crate::{gpui_control::js_number, session_files};

/// `a > b` of two numbers the way JavaScript compares them: false when either is missing.
pub fn is_greater(a: Option<f64>, b: Option<f64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a > b)
}

pub fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// `Math.round`: halves go up, also below zero (-2.5 is -2).
pub fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// `String(Math.round(value))`.
pub fn px(value: f64) -> String {
    js_number(js_round(value))
}

/// `String(value)` of a number.
pub fn num(value: f64) -> String {
    js_number(value)
}

/// A control or tile as the last frame drew it (`locate`): its bounds and its centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub center_x: f64,
    pub center_y: f64,
}

/// `locate <name>`; an error when the last frame did not draw the target.
pub fn locate(cx: &mut Cx<'_>, name: &str) -> Check<Rect> {
    let located = cx.locate(name)?;
    let number = |path: &str| {
        located
            .f64(path)
            .ok_or_else(|| format!("locate {name} answered without {path}: {located}"))
    };
    Ok(Rect {
        x: number("bounds.x")?,
        y: number("bounds.y")?,
        width: number("bounds.width")?,
        height: number("bounds.height")?,
        center_x: number("center.x")?,
        center_y: number("center.y")?,
    })
}

/// `assert.rejects(command("locate", name))`: the target must not be drawn.
pub fn assert_not_drawn(cx: &mut Cx<'_>, name: &str) -> Check {
    match cx.locate(name) {
        Err(_) => Ok(()),
        Ok(found) => Err(format!("{name} is drawn, but should not be: {found}")),
    }
}

/// Clicks the tile `index` and requires the lightbox on `file_name`.
pub fn open_tile(cx: &mut Cx<'_>, index: usize, file_name: &str) -> Check<Snap> {
    let open = cx.input("click", &[&format!("@tile:{index}")])?;
    check_eq!(open.at("dialogs"), ["lightbox"]);
    check_eq!(open.at("lightbox.fileName"), file_name);
    Ok(open)
}

/// Escape closes the lightbox; a focused tag field takes the first one.
pub fn close_lightbox(cx: &mut Cx<'_>) -> Check<Snap> {
    let mut snapshot = cx.input("keys", &["Escape"])?;
    if !snapshot.is_null("lightbox") {
        snapshot = cx.input("keys", &["Escape"])?;
    }
    check_eq!(snapshot.at("lightbox"), null);
    Ok(snapshot)
}

/// A tag typed into a field and saved with Enter.
pub fn add_tag(cx: &mut Cx<'_>, field: &str, tag: &str) -> Check<Snap> {
    let focused = cx.input("click", &[&format!("@field:{field}")])?;
    check!(
        focused.includes("focus", "TextInput"),
        "the tag field has the focus: {}",
        focused.part("focus")
    );
    cx.input("type", &[tag])?;
    cx.input("keys", &["Enter"])
}

/// Empties the search field: Ctrl+A and BackSpace empty its input, and a BackSpace in the empty
/// input pulls the last chip back as text (ADR 0072), so the pair repeats until the draft is
/// empty. Skips the clear keystrokes when the field is already empty on focus.
pub fn clear_search_field(cx: &mut Cx<'_>) -> Check {
    let focused = cx.input("click", &["@search-field"])?;
    if focused.str("search.text") == Some("") {
        return Ok(());
    }
    for _ in 0..32 {
        cx.input("keys", &["Control", "a"])?;
        let snapshot = cx.input("keys", &["BackSpace"])?;
        if snapshot.str("search.text") == Some("") {
            return Ok(());
        }
    }
    Err("the search field did not empty".to_owned())
}

/// A search for `text`: the field emptied, the text typed, the Search button pressed.
pub fn search(cx: &mut Cx<'_>, text: &str) -> Check<Snap> {
    clear_search_field(cx)?;
    if !text.is_empty() {
        cx.input("type", &[text])?;
    }
    // The search field picks its first suggestion on Enter once one has arrived; the Search
    // button submits the typed draft itself.
    let applied = cx.input("click", &["@button:workspace.search"])?;
    check_eq!(applied.at("search.text"), text);
    Ok(applied)
}

/// Control-clicks the centre of each of the tiles (the selection mode is on).
pub fn control_click_tiles(cx: &mut Cx<'_>, tiles: &[usize]) -> Check {
    for index in tiles {
        let tile = locate(cx, &format!("tile:{index}"))?;
        cx.cmd(
            "modclick",
            &["Control", &num(tile.center_x), &num(tile.center_y)],
        )?;
    }
    Ok(())
}

/// The rows of `sql` on the session's `media.db`, read with the application stopped (`halt`
/// first); the manifest is read anew.
pub fn query(cx: &mut Cx<'_>, sql: &str) -> Check<Vec<Value>> {
    let manifest = cx.manifest()?;
    let rows = session_files::query_db(&manifest, sql, &[], &session_files::process_alive, None)?;
    Ok(rows.into_iter().map(Value::Object).collect())
}

/// The path of a file below the session's media directory (`..` leads to the scratch root).
pub fn media_file(cx: &mut Cx<'_>, relative: &str) -> Check<std::path::PathBuf> {
    let manifest = cx.manifest()?;
    session_files::media_path(&manifest, relative, None)
}

/// `rows.map(row => row[key])`.
pub fn column(rows: &[Value], key: &str) -> Vec<Value> {
    rows.iter()
        .map(|row| row.get(key).cloned().unwrap_or(Value::Null))
        .collect()
}

/// `Settings`: the settings page on a section, whatever page they were left on.
pub fn open_settings_on(cx: &mut Cx<'_>, section: &str) -> Check<Snap> {
    let page = cx.input("click", &["@settings-button"])?;
    check_eq!(page.at("view"), "settings");
    if page.str("settings.section") == Some(section) {
        return Ok(page);
    }
    cx.input("click", &[&format!("@settings-nav:{section}")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_round_sends_halves_up_also_below_zero() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(-2.6), -3.0);
        assert_eq!(px(1099.5), "1100");
        assert_eq!(px(-0.4), "0");
        assert_eq!(num(116.0), "116");
        assert_eq!(num(100.5), "100.5");
    }

    #[test]
    fn a_column_is_null_for_a_missing_member() {
        let rows = vec![serde_json::json!({"a": 1}), serde_json::json!({"b": 2})];
        assert_eq!(column(&rows, "a"), [serde_json::json!(1), Value::Null]);
    }
}
