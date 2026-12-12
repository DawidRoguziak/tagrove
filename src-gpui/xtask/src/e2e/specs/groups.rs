//! The groups spec (port of `e2e/gpui/specs/groups.js`): BULK-2, a group key, a keyboard
//! reorder on the dock's inline board, Apply, the order in media.db, and the removal of the
//! group by clearing the key. Scenario bulk-dock-group: the control seed's first three tiles
//! selected, the dock on Group & order with the key "trip" typed and nothing saved.

use serde_json::{json, Value};

use super::{
    super::{
        context::Cx,
        select::{Check, Spec, Step, Tier},
        snap::{check, check_eq},
    },
    common::query,
};

const MEMBERS: [&str; 3] = ["control-playable.gif", "control-1.png", "control-2.png"];
const REORDERED: [&str; 3] = ["control-1.png", "control-playable.gif", "control-2.png"];
const GROUP_SQL: &str = "SELECT path, media_group_key AS key, media_group_order AS position FROM assets WHERE media_group_key IS NOT NULL OR media_group_order IS NOT NULL ORDER BY media_group_order";

pub static GROUPS: Spec = Spec {
    name: "groups",
    tier: Tier::Core,
    scenario: "bulk-dock-group",
    steps: &[
        Step {
            name: "the dock shows the typed key and the board of the selected tiles",
            run: the_dock_shows_the_typed_key_and_the_board,
        },
        Step {
            name: "a grip moved with the arrow keys reorders the board",
            run: a_grip_moved_with_the_arrow_keys_reorders_the_board,
        },
        Step {
            name: "Apply saves the key and the order in media.db",
            run: apply_saves_the_key_and_the_order,
        },
        Step {
            name: "after a restart the dock shows the saved group and order",
            run: after_a_restart_the_dock_shows_the_saved_group,
        },
        Step {
            name: "clearing the key and applying removes the group",
            run: clearing_the_key_and_applying_removes_the_group,
        },
    ],
};

/// The group columns of media.db with the application stopped; optionally restarts it again.
fn group_rows(cx: &mut Cx<'_>, restart: bool) -> Check<Value> {
    cx.halt()?;
    let rows = query(cx, GROUP_SQL);
    let restarted = if restart {
        cx.restart(None).map(|_| ())
    } else {
        Ok(())
    };
    let rows = rows?;
    restarted?;
    Ok(Value::Array(
        rows.iter()
            .map(|row| {
                let path = row.get("path").and_then(Value::as_str).unwrap_or_default();
                let file = std::path::Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned());
                json!({
                    "file": file,
                    "key": row.get("key").cloned().unwrap_or(Value::Null),
                    "position": row.get("position").cloned().unwrap_or(Value::Null),
                })
            })
            .collect(),
    ))
}

fn the_dock_shows_the_typed_key_and_the_board(cx: &mut Cx<'_>) -> Check {
    let snapshot = cx.probe()?;
    check_eq!(snapshot.at("selection.count"), 3);
    check_eq!(
        json!({"tab": snapshot.at("dock.tab"), "groupKey": snapshot.at("dock.groupKey")}),
        {"tab": "group", "groupKey": "trip"}
    );
    check_eq!(snapshot.at("dock.board"), MEMBERS);
    Ok(())
}

fn a_grip_moved_with_the_arrow_keys_reorders_the_board(cx: &mut Cx<'_>) -> Check {
    let focused = cx.input("click", &["@button:bulk.order.grip.0"])?;
    check!(
        focused.includes("focus", "GroupOrderHandle"),
        "{}",
        focused.part("focus")
    );
    let right = cx.input("keys", &["Right"])?;
    check_eq!(right.at("dock.board"), REORDERED);
    let edge = cx.input("keys", &["Right"])?;
    check_eq!(
        edge.at("dock.board"),
        [REORDERED[0], REORDERED[2], REORDERED[1]]
    );
    let back = cx.input("keys", &["Left"])?;
    check_eq!(back.at("dock.board"), REORDERED);
    check!(
        back.includes("focus", "GroupOrderHandle"),
        "the grip keeps the focus"
    );
    Ok(())
}

fn apply_saves_the_key_and_the_order(cx: &mut Cx<'_>) -> Check {
    let applied = cx.input("click", &["@button:bulk.groupModal.applyGroup"])?;
    check_eq!(applied.at("dock.board"), REORDERED);
    check_eq!(applied.at("notices"), []);
    let rows = group_rows(cx, true)?;
    check_eq!(
        rows,
        [
            {"file": "control-1.png", "key": "trip", "position": 1},
            {"file": "control-playable.gif", "key": "trip", "position": 2},
            {"file": "control-2.png", "key": "trip", "position": 3}
        ]
    );
    Ok(())
}

fn after_a_restart_the_dock_shows_the_saved_group(cx: &mut Cx<'_>) -> Check {
    cx.input("click", &["@bulk-toggle"])?;
    for tile in [0, 1, 2] {
        cx.input("click", &[&format!("@tile:{tile}")])?;
    }
    let snapshot = cx.input("click", &["@button:bulk.dock.tabGroup"])?;
    check_eq!(snapshot.at("selection.count"), 3);
    check_eq!(snapshot.at("dock.groupKey"), "trip");
    check_eq!(snapshot.at("dock.board"), REORDERED);
    Ok(())
}

fn clearing_the_key_and_applying_removes_the_group(cx: &mut Cx<'_>) -> Check {
    cx.input("click", &["@field:group-key"])?;
    cx.input("keys", &["Control", "a"])?;
    let cleared = cx.input("keys", &["Backspace"])?;
    check_eq!(cleared.at("dock.groupKey"), "");
    cx.input("click", &["@button:bulk.panel.removeGroups"])?;
    let rows = group_rows(cx, false)?;
    check_eq!(rows, []);
    Ok(())
}
