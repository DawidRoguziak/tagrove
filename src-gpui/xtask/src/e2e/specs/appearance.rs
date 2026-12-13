//! The appearance spec (port of `e2e/gpui/specs/appearance.js`): appearance, motion preference
//! and language through the real window and a real restart (LANG-4, ABOUT-4, ADR 0085). The
//! scenario gallery-default starts dark, with system motion, and in English on the control seed.

use std::fs;

use serde_json::Value;

use super::super::{
    context::Cx,
    select::{Check, Spec, Step, Tier},
    snap::{check_eq, Snap},
};
use crate::{fsx, session_files};

const SEEDED: u64 = 7;

pub static APPEARANCE: Spec = Spec {
    name: "appearance",
    tier: Tier::Core,
    scenario: "gallery-default",
    steps: &[
        Step {
            name: "the light theme, motion preference and Polish are chosen in the settings",
            run: the_light_theme_motion_and_polish_are_chosen,
        },
        Step {
            name: "the theme, motion preference and language are persisted and survive a restart",
            run: the_theme_motion_and_language_survive_a_restart,
        },
        Step {
            name: "each settings confirmation opens and Escape closes it",
            run: each_settings_confirmation_opens_and_escape_closes_it,
        },
    ],
};

fn open_settings(cx: &mut Cx<'_>) -> Check<Snap> {
    let page = cx.input("click", &["@settings-button"])?;
    check_eq!(page.at("view"), "settings");
    Ok(page)
}

fn read_prefs(cx: &mut Cx<'_>) -> Check<Value> {
    let manifest = cx.manifest()?;
    let roots = session_files::session_roots(&manifest, None)?;
    let path = roots.app_data.join("ui-preferences.json");
    let text =
        fs::read_to_string(&path).map_err(|error| fsx::node_message(&error, "open", &path))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn the_light_theme_motion_and_polish_are_chosen(cx: &mut Cx<'_>) -> Check {
    let start = cx.probe()?;
    check_eq!(
        serde_json::json!([start.at("theme"), start.at("motion"), start.at("language")]),
        ["dark", "system", "en"]
    );
    open_settings(cx)?;
    cx.input("click", &["@settings-nav:appearance"])?;
    let light = cx.input("click", &["@theme-card:light"])?;
    check_eq!(light.at("theme"), "light");

    // MotionPreference segmented control (`System | Reduce | Full`, ADR 0085).
    let reduced = cx.input("click", &["@control:settings-motion-reduce"])?;
    check_eq!(reduced.at("motion"), "reduce");
    let full = cx.input("click", &["@control:settings-motion-full"])?;
    check_eq!(full.at("motion"), "full");
    let back_to_reduce = cx.input("click", &["@control:settings-motion-reduce"])?;
    check_eq!(back_to_reduce.at("motion"), "reduce");

    // Two-column language grid (`@control:settings-language-<code>`, Design v3.1).
    cx.input("click", &["@settings-nav:language"])?;
    let chosen = cx.input("click", &["@control:settings-language-pl"])?;
    check_eq!(chosen.at("language"), "pl");
    check_eq!(chosen.at("theme"), "light");
    check_eq!(chosen.at("motion"), "reduce");

    let prefs = read_prefs(cx)?;
    check_eq!(prefs.get("theme").unwrap_or(&Value::Null), "light");
    check_eq!(prefs.get("language").unwrap_or(&Value::Null), "pl");
    check_eq!(prefs.get("motion").unwrap_or(&Value::Null), "reduce");
    Ok(())
}

fn the_theme_motion_and_language_survive_a_restart(cx: &mut Cx<'_>) -> Check {
    cx.restart(None)?;
    let restarted = cx.probe()?;
    check_eq!(restarted.at("view"), "gallery");
    check_eq!(restarted.at("theme"), "light");
    check_eq!(restarted.at("motion"), "reduce");
    check_eq!(restarted.at("language"), "pl");
    check_eq!(restarted.at("library.results"), SEEDED);
    Ok(())
}

fn each_settings_confirmation_opens_and_escape_closes_it(cx: &mut Cx<'_>) -> Check {
    open_settings(cx)?;
    cx.input("click", &["@settings-nav:danger"])?;
    let clear = cx.input("click", &["@button:settings.danger.clearLibrary"])?;
    check_eq!(clear.at("dialogs"), ["clear-library"]);
    check_eq!(clear.at("layers.modal"), true);
    let cleared = cx.input("keys", &["Escape"])?;
    check_eq!(cleared.at("dialogs"), []);
    check_eq!(
        cleared.at("view"),
        "settings",
        "Escape closes the question, not the page"
    );
    cx.input("click", &["@settings-nav:scan"])?;
    let remove = cx.input("click", &["@button:settings.scan.remove.0"])?;
    check_eq!(remove.at("dialogs"), ["remove-root"]);
    let removed = cx.input("keys", &["Escape"])?;
    check_eq!(removed.at("dialogs"), []);
    check_eq!(removed.at("view"), "settings");
    check_eq!(
        removed.at("library.results"),
        SEEDED,
        "nothing was cleared or removed"
    );
    check_eq!(removed.at("library.scanRoots"), 1);
    let back = cx.input("keys", &["Escape"])?;
    check_eq!(back.at("view"), "gallery");
    check_eq!(back.at("theme"), "light");
    Ok(())
}
