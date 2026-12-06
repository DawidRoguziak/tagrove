//! The appearance spec (port of `e2e/gpui/specs/appearance.js`): appearance and language
//! through the real window and a real restart (LANG-4, ABOUT-4). The scenario gallery-default
//! starts dark and in English on the control seed.

use super::super::{
    context::Cx,
    select::{Check, Spec, Step, Tier},
    snap::{check_eq, Snap},
};

const SEEDED: u64 = 7;

pub static APPEARANCE: Spec = Spec {
    name: "appearance",
    tier: Tier::Core,
    scenario: "gallery-default",
    steps: &[
        Step {
            name: "the light theme and Polish are chosen in the settings",
            run: the_light_theme_and_polish_are_chosen,
        },
        Step {
            name: "the theme and the language survive a restart",
            run: the_theme_and_the_language_survive_a_restart,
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

fn the_light_theme_and_polish_are_chosen(cx: &mut Cx<'_>) -> Check {
    let start = cx.probe()?;
    check_eq!(
        serde_json::json!([start.at("theme"), start.at("language")]),
        ["dark", "en"]
    );
    open_settings(cx)?;
    cx.input("click", &["@settings-nav:appearance"])?;
    let light = cx.input("click", &["@theme-card:light"])?;
    check_eq!(light.at("theme"), "light");
    cx.input("click", &["@settings-nav:language"])?;
    let open = cx.input("click", &["@language-field"])?;
    check_eq!(
        open.at("language"),
        "en",
        "opening the list chooses nothing"
    );
    // Polish follows English in languages.json: Down marks it, Enter picks it.
    cx.input("keys", &["Down"])?;
    let chosen = cx.input("keys", &["Enter"])?;
    check_eq!(chosen.at("language"), "pl");
    check_eq!(chosen.at("theme"), "light");
    Ok(())
}

fn the_theme_and_the_language_survive_a_restart(cx: &mut Cx<'_>) -> Check {
    cx.restart(None)?;
    let restarted = cx.probe()?;
    check_eq!(restarted.at("view"), "gallery");
    check_eq!(restarted.at("theme"), "light");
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
