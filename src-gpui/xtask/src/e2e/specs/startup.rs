//! The startup spec (port of `e2e/gpui/specs/startup.js`): start-up scans through the real
//! window (SHELL-3, SCAN-3). The scenario startup-roots holds two roots below the media
//! directory, root-a (three PNGs, marked for the scan at start-up) and root-b (two PNGs, not
//! marked); both are indexed before the window opens. Files added on disk show only after a
//! scan: a restart scans the marked root, and "Rescan all" in the settings scans every root.

use serde_json::{json, Value};

use super::{
    super::{
        context::Cx,
        select::{Check, Spec, Step, Tier},
        snap::{check_eq, Snap},
    },
    common::{media_file, query},
};
use crate::{fixtures, fsx, session_files};

const SEEDED: u64 = 5;
const ROOT_A: &str = "media/root-a";
const ROOT_B: &str = "media/root-b";

pub static STARTUP: Spec = Spec {
    name: "startup",
    tier: Tier::Core,
    scenario: "startup-roots",
    steps: &[
        Step {
            name: "both roots are indexed and only root-a scans at start-up",
            run: both_roots_are_indexed_and_only_root_a_scans,
        },
        Step {
            name: "a restart scans the marked root only and indexes a new video with ffprobe",
            run: a_restart_scans_the_marked_root_only,
        },
        Step {
            name: "Rescan all indexes the root that is not scanned at start-up",
            run: rescan_all_indexes_the_other_root,
        },
        Step {
            name: "the start-up switch is kept and a root switched off is not scanned on restart",
            run: the_startup_switch_is_kept,
        },
        Step {
            name: "media.db holds what the scans indexed",
            run: the_database_holds_what_the_scans_indexed,
        },
    ],
};

/// The roots as the settings list them, by name (the list's own order is not this spec's).
fn roots(snapshot: &Snap) -> Value {
    let mut roots: Vec<Value> = snapshot
        .at("settings.roots")
        .as_array()
        .cloned()
        .unwrap_or_default();
    roots.sort_by(|a, b| {
        let name = |root: &Value| {
            root.get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        fsx::utf16_cmp(&name(a), &name(b))
    });
    Value::Array(roots)
}

/// The row of the root `name` in the list as the application draws it, or -1.
fn row(snapshot: &Snap, name: &str) -> i64 {
    snapshot
        .at("settings.roots")
        .as_array()
        .and_then(|roots| {
            roots
                .iter()
                .position(|root| root.get("name").and_then(Value::as_str) == Some(name))
        })
        .map_or(-1, |position| position as i64)
}

/// The settings on the scan page, whatever page they were left on.
fn open_settings(cx: &mut Cx<'_>) -> Check<Snap> {
    let page = cx.input("click", &["@settings-button"])?;
    check_eq!(page.at("view"), "settings");
    let scan = cx.input("click", &["@settings-nav:scan"])?;
    check_eq!(scan.at("settings.section"), "scan");
    Ok(scan)
}

fn back_to_gallery(cx: &mut Cx<'_>) -> Check<Snap> {
    let back = cx.input("keys", &["Escape"])?;
    check_eq!(back.at("view"), "gallery");
    Ok(back)
}

fn both_roots_are_indexed_and_only_root_a_scans(cx: &mut Cx<'_>) -> Check {
    let probe = cx.cmd("probe", &[])?;
    check_eq!(probe.at("idle"), true);
    let snapshot = probe.part("snapshot");
    check_eq!(snapshot.at("library.results"), SEEDED);
    check_eq!(snapshot.at("library.scanRoots"), 2);
    let page = open_settings(cx)?;
    check_eq!(
        roots(&page),
        [
            {"name": ROOT_A, "autoScan": true},
            {"name": ROOT_B, "autoScan": false}
        ]
    );
    back_to_gallery(cx)?;
    Ok(())
}

fn a_restart_scans_the_marked_root_only(cx: &mut Cx<'_>) -> Check {
    let manifest = cx.manifest()?;
    // A new PNG in each root and a new MP4 in the marked one, all inside the session scratch.
    session_files::copy_media(
        &manifest,
        "root-a/root-a-1.png",
        "root-a/later.png",
        false,
        None,
    )?;
    session_files::copy_media(
        &manifest,
        "root-b/root-b-1.png",
        "root-b/later.png",
        false,
        None,
    )?;
    // Reuse the session's cached playable MP4 when already built by an earlier spec, or encode
    // one short MP4 on a standalone `--spec startup` run instead of encoding all three fixtures.
    let template_mp4 = media_file(cx, "../seed-template/playable-1.mp4")?;
    if template_mp4.is_file() {
        session_files::copy_media(
            &manifest,
            "../seed-template/playable-1.mp4",
            "root-a/new.mp4",
            false,
            None,
        )?;
    } else {
        let stash = media_file(cx, "../stash")?;
        std::fs::create_dir_all(&stash)
            .map_err(|error| fsx::node_message(&error, "mkdir", &stash))?;
        let new_mp4 = stash.join("new-1.mp4");
        fixtures::run_ffmpeg(&[
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=64x48:rate=8",
            "-t",
            "1",
            "-c:v",
            "mpeg4",
            "-q:v",
            "8",
            "-an",
            "-y",
            &new_mp4.to_string_lossy(),
        ])?;
        session_files::copy_media(
            &manifest,
            "../stash/new-1.mp4",
            "root-a/new.mp4",
            false,
            None,
        )?;
    }
    let before = cx.probe()?;
    check_eq!(
        before.at("library.results"),
        SEEDED,
        "nothing is indexed before a scan"
    );

    cx.restart(None)?;
    // The cached rows are the first page of the new launch; the start-up scan adds the two
    // files of root-a and leaves root-b's alone.
    let after = cx.input(
        "wait",
        &["library.results", &(SEEDED + 2).to_string(), "30000"],
    )?;
    check_eq!(after.at("view"), "gallery");
    check_eq!(after.at("operation.name"), "startup-scan");
    check_eq!(after.at("operation.running"), false);
    check_eq!(after.at("operation.errorKey"), null);
    Ok(())
}

fn rescan_all_indexes_the_other_root(cx: &mut Cx<'_>) -> Check {
    open_settings(cx)?;
    cx.input("click", &["@button:settings.scan.rescanAll"])?;
    let done = cx.input(
        "wait",
        &["library.results", &(SEEDED + 3).to_string(), "30000"],
    )?;
    check_eq!(done.at("operation.name"), "rescan");
    check_eq!(done.at("operation.errorKey"), null);
    cx.input("wait", &["operation.running", "false", "30000"])?;
    back_to_gallery(cx)?;
    Ok(())
}

fn the_startup_switch_is_kept(cx: &mut Cx<'_>) -> Check {
    let page = open_settings(cx)?;
    let target = format!("@button:settings.scan.autoScan.{}", row(&page, ROOT_A));
    let off = cx.input("click", &[&target])?;
    check_eq!(
        roots(&off),
        [
            {"name": ROOT_A, "autoScan": false},
            {"name": ROOT_B, "autoScan": false}
        ]
    );
    let manifest = cx.manifest()?;
    session_files::copy_media(
        &manifest,
        "root-a/root-a-1.png",
        "root-a/after-off.png",
        false,
        None,
    )?;
    cx.restart(None)?;
    let restarted = cx.probe()?;
    check_eq!(
        restarted.at("library.results"),
        (SEEDED + 3),
        "no root scans at start-up"
    );
    let again = open_settings(cx)?;
    check_eq!(
        roots(&again),
        [
            {"name": ROOT_A, "autoScan": false},
            {"name": ROOT_B, "autoScan": false}
        ]
    );
    back_to_gallery(cx)?;
    Ok(())
}

/// The path as the spec compares it: relative to the media directory.
fn below(media: &str, path: &Value) -> Value {
    let path = path.as_str().unwrap_or_default();
    Value::from(path.get(media.len() + 1..).unwrap_or(path))
}

fn the_database_holds_what_the_scans_indexed(cx: &mut Cx<'_>) -> Check {
    cx.halt()?;
    let rows = query(cx, "SELECT path, kind FROM assets ORDER BY path")?;
    let media = media_file(cx, ".")?.to_string_lossy().into_owned();
    let relative: Vec<Value> = rows
        .iter()
        .map(|row| json!([below(&media, &row["path"]), row["kind"]]))
        .collect();
    check_eq!(
        relative,
        [
            ["root-a/later.png", "image"],
            ["root-a/new.mp4", "video"],
            ["root-a/root-a-1.png", "image"],
            ["root-a/root-a-2.png", "image"],
            ["root-a/root-a-3.png", "image"],
            ["root-b/later.png", "image"],
            ["root-b/root-b-1.png", "image"],
            ["root-b/root-b-2.png", "image"]
        ]
    );
    let scan_roots = query(
        cx,
        "SELECT path, auto_scan_on_startup AS auto FROM scan_roots ORDER BY path",
    )?;
    let relative: Vec<Value> = scan_roots
        .iter()
        .map(|row| json!([below(&media, &row["path"]), row["auto"]]))
        .collect();
    check_eq!(relative, [["root-a", 0], ["root-b", 0]]);
    Ok(())
}
