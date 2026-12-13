//! The library-edits spec (port of `e2e/gpui/specs/library-edits.js`): edits of the real library
//! through the real window (GAL-13, SRCH-1, TAG-12, BULK-1, LB-3). The scenario gallery-default
//! holds the control seed in a fresh temporary media root, in this order:
//! control-playable.gif, control-1.png ... control-4.png, control-playable-1.mp4,
//! control-playable-2.mp4. The deletion of the last step removes a file of that scratch root
//! and nothing else.

use std::{fs, io, path::Path};

use serde_json::json;

use super::{
    super::{
        context::Cx,
        select::{Check, Spec, Step, Tier},
        snap::{check, check_eq, Snap},
    },
    common::{
        add_tag, assert_not_drawn, close_lightbox, control_click_tiles, locate, media_file,
        open_tile, query, search,
    },
};

const SEEDED: u64 = 7;
const LIGHTBOX_TAG: &str = "lightbox-e2e";
const DOCK_TAG: &str = "dock-e2e";
const DOOMED: &str = "control-3.png";

pub static LIBRARY_EDITS: Spec = Spec {
    name: "library-edits",
    tier: Tier::Core,
    scenario: "gallery-default",
    steps: &[
        Step {
            name: "the lightbox favorites and tags a picture",
            run: the_lightbox_favorites_and_tags_a_picture,
        },
        Step {
            name: "the dock tags two Ctrl-clicked tiles and a search finds exactly them",
            run: the_dock_tags_two_ctrl_clicked_tiles,
        },
        Step {
            name: "tags, media kind and favorites filter the real library",
            run: tags_media_kind_and_favorites_filter_the_library,
        },
        Step {
            name: "the lightbox and dock writes survive a restart and are in media.db",
            run: the_writes_survive_a_restart_and_are_in_the_database,
        },
        Step {
            name: "favorites only drops a picture the lightbox un-favorites",
            run: favorites_only_drops_a_picture_the_lightbox_un_favorites,
        },
        Step {
            name: "a favorited, tagged and grouped picture is deleted with the typed word",
            run: a_picture_is_deleted_with_the_typed_word,
        },
    ],
};

/// The media kind control is one segmented group: a click on its first option ("All")
/// focuses it, the arrow keys move the choice; each choice applies at once. The group's
/// middle can fall in the 2 px gap between two options, which takes no press. When the
/// segmented control is already focused (and `kind` is not `"all"`), arrow keys step directly
/// from the current selection without resetting to `"all"` first.
fn choose_kind(cx: &mut Cx<'_>, kind: &str, already_focused: bool) -> Check<Snap> {
    const ORDER: [&str; 4] = ["all", "image", "gif", "video"];
    let index = |name: Option<&str>| {
        name.and_then(|name| ORDER.iter().position(|each| *each == name))
            .map_or(-1, |position| position as i64)
    };
    let mut snapshot = if already_focused && kind != "all" {
        cx.probe()?
    } else {
        let control = locate(cx, "button:search.mediaKind")?;
        cx.input(
            "click",
            &[
                &super::common::num(control.x + 16.0),
                &super::common::num(control.center_y),
            ],
        )?
    };
    for _ in 0..ORDER.len() {
        if snapshot.str("search.kind") == Some(kind) {
            break;
        }
        let step = if index(Some(kind)) > index(snapshot.str("search.kind")) {
            "Right"
        } else {
            "Left"
        };
        snapshot = cx.input("keys", &[step])?;
    }
    check_eq!(snapshot.at("search.kind"), kind);
    Ok(snapshot)
}

fn the_lightbox_favorites_and_tags_a_picture(cx: &mut Cx<'_>) -> Check {
    open_tile(cx, 1, "control-1.png")?;
    // Clicking `<`/`>` on the bottom Action Rail navigates and keeps dialog focus so
    // `←`/`→` keep working immediately (ADR 0069).
    let next_btn = cx.input("click", &["@button:tooltips.nextItem"])?;
    check_eq!(next_btn.at("lightbox.fileName"), "control-2.png");
    let next_key = cx.input("keys", &["Right"])?;
    check_eq!(next_key.at("lightbox.fileName"), "control-3.png");
    let prev_btn = cx.input("click", &["@button:tooltips.previousItem"])?;
    check_eq!(prev_btn.at("lightbox.fileName"), "control-2.png");
    let prev_key = cx.input("keys", &["Left"])?;
    check_eq!(prev_key.at("lightbox.fileName"), "control-1.png");

    let favorite = cx.input("click", &["@button:lightbox.favorite.add"])?;
    check_eq!(favorite.at("lightbox.asset.favorite"), true);
    let tagged = add_tag(cx, "lightbox-tag", LIGHTBOX_TAG)?;
    check_eq!(tagged.at("lightbox.asset.tags"), [LIGHTBOX_TAG]);
    close_lightbox(cx)?;
    Ok(())
}

fn the_dock_tags_two_ctrl_clicked_tiles(cx: &mut Cx<'_>) -> Check {
    let mode = cx.input("click", &["@bulk-toggle"])?;
    check_eq!(mode.at("selection.mode"), true);
    control_click_tiles(cx, &[2, 4])?;
    let selected = cx.probe()?;
    check_eq!(selected.at("selection.count"), 2);
    check_eq!(selected.at("dock.tab"), "tags");
    let tagged = add_tag(cx, "dock-tag", DOCK_TAG)?;
    check_eq!(
        tagged.at("dock.tagDraft"),
        "",
        "the field clears once the write is saved"
    );
    let off = cx.input("click", &["@bulk-toggle"])?;
    check_eq!(off.at("selection.mode"), false);
    let found = search(cx, DOCK_TAG)?;
    check_eq!(found.at("library.results"), 2);
    check_eq!(found.at("search.applied.include"), [DOCK_TAG]);
    open_tile(cx, 0, "control-2.png")?;
    let next = cx.input("keys", &["Right"])?;
    check_eq!(next.at("lightbox.fileName"), "control-4.png");
    check_eq!(next.at("lightbox.asset.tags"), [DOCK_TAG]);
    close_lightbox(cx)?;
    Ok(())
}

fn tags_media_kind_and_favorites_filter_the_library(cx: &mut Cx<'_>) -> Check {
    check_eq!(search(cx, LIGHTBOX_TAG)?.at("library.results"), 1);
    check_eq!(
        search(cx, &format!("-{DOCK_TAG}"))?.at("library.results"),
        (SEEDED - 2)
    );
    // A token followed by a space is a chip; its × takes the token out of the draft and
    // searches at once (ADR 0072).
    check_eq!(
        search(cx, &format!("-{DOCK_TAG} "))?.at("library.results"),
        (SEEDED - 2)
    );
    let removed = cx.input("click", &["@button:search.removeToken.0"])?;
    check_eq!(removed.at("search.text"), "");
    check_eq!(removed.at("search.applied.exclude"), []);
    check_eq!(removed.at("library.results"), SEEDED);
    check_eq!(search(cx, "")?.at("library.results"), SEEDED);
    let favorites = cx.input("click", &["@button:search.favoritesOnly.enable"])?;
    check_eq!(favorites.at("search.favoritesOnly"), true);
    check_eq!(favorites.at("library.results"), 1);
    let every = cx.input("click", &["@button:search.favoritesOnly.disable"])?;
    check_eq!(every.at("search.favoritesOnly"), false);
    check_eq!(every.at("library.results"), SEEDED);
    check_eq!(choose_kind(cx, "image", false)?.at("library.results"), 4);
    check_eq!(choose_kind(cx, "gif", true)?.at("library.results"), 1);
    check_eq!(choose_kind(cx, "video", true)?.at("library.results"), 2);
    check_eq!(choose_kind(cx, "all", false)?.at("library.results"), SEEDED);
    Ok(())
}

fn the_writes_survive_a_restart_and_are_in_the_database(cx: &mut Cx<'_>) -> Check {
    cx.halt()?;
    let rows = query(
        cx,
        r#"SELECT a.file_name AS file, a.is_favorite AS favorite, group_concat(t.name) AS tags
           FROM assets a LEFT JOIN asset_tags at ON at.asset_id = a.id
           LEFT JOIN tags t ON t.id = at.tag_id
          GROUP BY a.id HAVING favorite = 1 OR tags IS NOT NULL ORDER BY a.file_name"#,
    )?;
    check_eq!(
        serde_json::Value::Array(rows),
        [
            {"file": "control-1.png", "favorite": 1, "tags": LIGHTBOX_TAG},
            {"file": "control-2.png", "favorite": 0, "tags": DOCK_TAG},
            {"file": "control-4.png", "favorite": 0, "tags": DOCK_TAG}
        ]
    );
    cx.restart(None)?;
    let restarted = open_tile(cx, 1, "control-1.png")?;
    check_eq!(restarted.at("lightbox.asset.tags"), [LIGHTBOX_TAG]);
    check_eq!(restarted.at("lightbox.asset.favorite"), true);
    close_lightbox(cx)?;
    Ok(())
}

fn favorites_only_drops_a_picture_the_lightbox_un_favorites(cx: &mut Cx<'_>) -> Check {
    let favorites = cx.input("click", &["@button:search.favoritesOnly.enable"])?;
    check_eq!(favorites.at("library.results"), 1);
    open_tile(cx, 0, "control-1.png")?;
    let removed = cx.input("click", &["@button:lightbox.favorite.remove"])?;
    // `removed.lightbox?.asset.favorite ?? false`: a lightbox that is gone counts as false.
    let favorite = removed.at("lightbox.asset.favorite");
    check_eq!(
        if favorite.is_null() {
            json!(false)
        } else {
            favorite.clone()
        },
        false
    );
    let closed = if removed.is_null("lightbox") {
        removed
    } else {
        close_lightbox(cx)?
    };
    check_eq!(
        closed.at("library.results"),
        0,
        "the un-favorited picture left the filter"
    );
    let every = cx.input("click", &["@button:search.favoritesOnly.disable"])?;
    check_eq!(every.at("library.results"), SEEDED);
    Ok(())
}

fn a_picture_is_deleted_with_the_typed_word(cx: &mut Cx<'_>) -> Check {
    let file = media_file(cx, DOOMED)?;
    fs::metadata(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    open_tile(cx, 3, DOOMED)?;
    let favorite = cx.input("click", &["@button:lightbox.favorite.add"])?;
    check_eq!(favorite.at("lightbox.asset.favorite"), true);
    let tagged = add_tag(cx, "lightbox-tag", "doomed")?;
    check_eq!(tagged.at("lightbox.asset.tags"), ["doomed"]);
    // Unassigned items start with the Media Group disclosure collapsed (Design v3.1).
    assert_not_drawn(cx, "field:lightbox-group-key")?;
    cx.input("click", &["@control:lightbox-media-group-toggle"])?;
    cx.input("click", &["@field:lightbox-group-key"])?;
    cx.input("type", &["e2e-group"])?;
    cx.input("click", &["@field:lightbox-group-order"])?;
    cx.input("type", &["2"])?;
    let grouped = cx.input("click", &["@button:common.apply"])?;
    check_eq!(
        grouped.at("lightbox.asset.group"),
        {"key": "e2e-group", "order": 2}
    );

    // Collapse the Inspector sidebar before triggering Delete: the anchored Delete
    // Popover must open without forcing the sidebar open (D12 / ADR 0086).
    let collapsed = cx.input("click", &["@button:lightbox.closePanel"])?;
    check_eq!(collapsed.at("lightbox.panel.open"), false);
    let asked = cx.input("click", &["@button:lightbox.deleteMedia"])?;
    check_eq!(asked.at("lightbox.confirm.open"), true);
    check_eq!(
        asked.at("lightbox.panel.open"),
        false,
        "opening the anchored delete popover keeps the sidebar collapsed"
    );
    check!(
        asked.includes("dialogs", "delete-asset"),
        "{}",
        asked.part("dialogs")
    );
    let typed = cx.input("type", &["Yes"])?;
    check_eq!(typed.at("lightbox.confirm.typedOk"), true);
    let deleted = cx.input("click", &["@button:lightbox.deleteConfirm.confirm"])?;
    check!(
        !deleted.includes("dialogs", "delete-asset"),
        "{}",
        deleted.part("dialogs")
    );
    if !deleted.is_null("lightbox") {
        close_lightbox(cx)?;
    }
    let after = cx.input("wait", &["library.results", &(SEEDED - 1).to_string()])?;
    check_eq!(after.at("lightbox"), null);
    match fs::metadata(&file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        other => return Err(format!("the file left the media root: {other:?}")),
    }
    let media = media_file(cx, ".")?;
    let mut left = names(&media)?;
    left.sort();
    check_eq!(left.len(), (SEEDED - 1));
    check!(!left.iter().any(|name| name == DOOMED), "{left:?}");
    Ok(())
}

fn names(directory: &Path) -> Check<Vec<String>> {
    crate::fsx::read_names(directory)
        .map_err(|error| crate::fsx::node_message(&error, "scandir", directory))
}
