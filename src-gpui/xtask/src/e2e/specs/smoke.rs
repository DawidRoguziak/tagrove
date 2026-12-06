//! The smoke (port of `e2e/gpui/specs/smoke.js`): a short walk through the real GPUI window,
//! driven with the input commands of `gpui:control` and checked against the application's own
//! snapshot (ADR 0053). Each input command's answer carries the snapshot taken once the
//! application was idle again, so no step sleeps.

use super::super::{
    context::Cx,
    select::{Check, Spec, Step, Tier},
    snap::{check, check_eq, Snap},
};
use crate::scenarios::{SCREEN_HEIGHT, SCREEN_WIDTH};

/// The start state of the session: the control seed (seven synthetic files) in a fresh
/// temporary media root, the dark theme, English.
pub const E2E_SCENARIO: &str = "gallery-default";
pub const SEEDED_FILES: u64 = 7;

/// The controls the smoke points at, as named targets (ADR 0063): the daemon asks the
/// application where the last frame drew each one, so a change of the layout moves no step.
pub const SEARCH_FIELD: &str = "@search-field";
pub const SETTINGS_BUTTON: &str = "@settings-button";
/// The first window control, beside the settings button.
pub const MINIMIZE_BUTTON: &str = "@button:window.minimize";
pub const BULK_ACTIONS_BUTTON: &str = "@bulk-toggle";
/// The second tile of the control seed's pinned order: control-1.png.
pub const SECOND_TILE: &str = "@tile:1";
#[cfg(test)]
pub const TARGETS: [&str; 5] = [
    SEARCH_FIELD,
    SETTINGS_BUTTON,
    MINIMIZE_BUTTON,
    BULK_ACTIONS_BUTTON,
    SECOND_TILE,
];

/// Places without a control, in pixels of the 1440x900 window of that start state.
/// Below the tiles: nothing to press and no tooltip.
pub const BLANK_GALLERY: (u32, u32) = (720, 680);
/// On the settings page right of its column, beside the unfolded legal texts, for the wheel.
pub const SETTINGS_PAGE: (u32, u32) = (1400, 500);
#[cfg(test)]
pub const PLACES: [(u32, u32); 2] = [BLANK_GALLERY, SETTINGS_PAGE];
pub const SECOND_TILE_FILE: &str = "control-1.png";
pub const SETTINGS_TOOLTIP: &str = "Open settings";
pub const MINIMIZE_TOOLTIP: &str = "Minimize window";

pub static SMOKE: Spec = Spec {
    name: "smoke",
    tier: Tier::Core,
    scenario: E2E_SCENARIO,
    steps: &[
        Step {
            name: "the gallery shows the seeded tiles",
            run: the_gallery_shows_the_seeded_tiles,
        },
        Step {
            name: "a tooltip appears on hover and goes when the pointer leaves",
            run: a_tooltip_appears_on_hover_and_goes,
        },
        Step {
            name: "a search changes the result count",
            run: a_search_changes_the_result_count,
        },
        Step {
            name: "a tile opens in the lightbox and Escape leaves it",
            run: a_tile_opens_in_the_lightbox,
        },
        Step {
            name: "Ctrl+A selects every result in selection mode",
            run: ctrl_a_selects_every_result,
        },
        Step {
            name: "settings open, the page's overlay scrollbar reacts to the wheel, and Escape returns",
            run: settings_scrollbar_and_escape,
        },
    ],
};

/// Mode and count of the selection; later facts of the snapshot (selection.rectangle) are not
/// this smoke's business.
fn selection_of(snapshot: &Snap) -> serde_json::Value {
    serde_json::json!({
        "mode": snapshot.at("selection.mode"),
        "count": snapshot.at("selection.count"),
    })
}

fn place((x, y): (u32, u32)) -> [String; 2] {
    [x.to_string(), y.to_string()]
}

fn the_gallery_shows_the_seeded_tiles(cx: &mut Cx<'_>) -> Check {
    let probe = cx.cmd("probe", &[])?;
    check_eq!(probe.at("idle"), true, "the session starts idle");
    let snapshot = probe.part("snapshot");
    check_eq!(snapshot.at("view"), "gallery");
    check_eq!(
        serde_json::json!({"width": snapshot.at("window.width"), "height": snapshot.at("window.height")}),
        {"width": SCREEN_WIDTH, "height": SCREEN_HEIGHT}
    );
    check_eq!(snapshot.at("library.results"), SEEDED_FILES);
    check_eq!(snapshot.at("library.scanRoots"), 1);
    check_eq!(snapshot.at("gallery.tiles"), SEEDED_FILES);
    check_eq!(snapshot.at("gallery.thumbnailsPending"), 0);
    check_eq!(snapshot.at("dialogs"), []);
    check_eq!(snapshot.at("lightbox"), null);
    Ok(())
}

fn a_tooltip_appears_on_hover_and_goes(cx: &mut Cx<'_>) -> Check {
    let over = cx.input("move", &[SETTINGS_BUTTON])?;
    check_eq!(
        over.at("window.active"),
        true,
        "the first input activates the window"
    );
    check_eq!(over.at("tooltip"), SETTINGS_TOOLTIP);
    // Straight from a shown tooltip to the next control: the application is idle only once
    // that control's own tooltip shows, a whole delay later.
    let next = cx.input("move", &[MINIMIZE_BUTTON])?;
    check_eq!(next.at("tooltip"), MINIMIZE_TOOLTIP);
    let [x, y] = place(BLANK_GALLERY);
    let away = cx.input("move", &[&x, &y])?;
    check_eq!(away.at("tooltip"), null);
    Ok(())
}

fn a_search_changes_the_result_count(cx: &mut Cx<'_>) -> Check {
    let focused = cx.input("click", &[SEARCH_FIELD])?;
    check!(
        focused.includes("focus", "TextInput"),
        "the search field has the focus: {}",
        focused.part("focus")
    );
    let typed = cx.input("type", &["zzz"])?;
    check_eq!(typed.at("search.text"), "zzz");
    check_eq!(
        typed.at("library.results"),
        SEEDED_FILES,
        "typing alone applies nothing"
    );
    let applied = cx.input("keys", &["Enter"])?;
    check_eq!(applied.at("library.results"), 0);
    check_eq!(applied.at("gallery.tiles"), 0);
    cx.input("keys", &["Control", "a"])?;
    let cleared = cx.input("keys", &["Backspace"])?;
    check_eq!(cleared.at("search.text"), "");
    let restored = cx.input("keys", &["Enter"])?;
    check_eq!(restored.at("library.results"), SEEDED_FILES);
    check_eq!(restored.at("gallery.thumbnailsPending"), 0);
    Ok(())
}

fn a_tile_opens_in_the_lightbox(cx: &mut Cx<'_>) -> Check {
    let open = cx.input("click", &[SECOND_TILE])?;
    check_eq!(open.at("dialogs"), ["lightbox"]);
    check_eq!(open.at("lightbox.fileName"), SECOND_TILE_FILE);
    check_eq!(open.at("lightbox.index"), 1);
    check_eq!(
        open.at("lightbox.media"),
        "ready",
        "idle means the original is decoded"
    );
    check_eq!(open.at("layers.modal"), true);
    let in_lightbox = open.at("focus").as_array().is_some_and(|focus| {
        focus.iter().any(|context| {
            context
                .as_str()
                .is_some_and(|text| text.contains("Lightbox"))
        })
    });
    check!(in_lightbox, "{}", open.part("focus"));
    let closed = cx.input("keys", &["Escape"])?;
    check_eq!(closed.at("lightbox"), null);
    check_eq!(closed.at("dialogs"), []);
    check_eq!(closed.at("layers.open"), 0);
    Ok(())
}

fn ctrl_a_selects_every_result(cx: &mut Cx<'_>) -> Check {
    let mode = cx.input("click", &[BULK_ACTIONS_BUTTON])?;
    check_eq!(selection_of(&mode), {"mode": true, "count": 0});
    let all = cx.input("keys", &["Control", "a"])?;
    check_eq!(selection_of(&all), {"mode": true, "count": SEEDED_FILES});
    let off = cx.input("click", &[BULK_ACTIONS_BUTTON])?;
    check_eq!(selection_of(&off), {"mode": false, "count": 0});
    Ok(())
}

fn settings_scrollbar_and_escape(cx: &mut Cx<'_>) -> Check {
    let opened = cx.input("click", &[SETTINGS_BUTTON])?;
    check_eq!(opened.at("view"), "settings");
    check_eq!(opened.at("gallery"), null);
    check_eq!(opened.at("settings.section"), "scan");
    check_eq!(
        opened.find("scrollbars", "name", "settings-page")["visible"],
        false,
        "no bar before the page is scrolled"
    );
    // The About page with both legal texts unfolded is longer than the window. The pointer
    // moved over the page by the clicks shows its bar, so only the length is checked here.
    let about = cx.input("click", &["@settings-nav:about"])?;
    check_eq!(about.at("settings.section"), "about");
    cx.input("click", &["@button:settings.about.fullLicense"])?;
    let page = cx.input("click", &["@button:settings.about.privacy"])?;
    check_eq!(page.at("settings.scrollTop"), 0);
    let longest = page.find("scrollbars", "name", "settings-page")["maxOffset"].as_f64();
    check!(
        longest.is_some_and(|offset| offset > 0.0),
        "the page is longer than the window"
    );
    let [x, y] = place(SETTINGS_PAGE);
    let scrolled = cx.input("wheel", &[&x, &y, "3"])?;
    let top = scrolled.at("settings.scrollTop");
    check!(
        top.as_f64().is_some_and(|top| top > 0.0),
        "scrolled: {}",
        crate::gpui_control::js_json(top)
    );
    let bar = scrolled.find("scrollbars", "name", "settings-page");
    check_eq!(bar["visible"], true, "the bar shows after a wheel turn");
    check_eq!(bar["offset"], top);
    let back = cx.input("keys", &["Escape"])?;
    check_eq!(back.at("view"), "gallery");
    check_eq!(back.at("settings"), null);
    check_eq!(back.at("library.results"), SEEDED_FILES);
    Ok(())
}
