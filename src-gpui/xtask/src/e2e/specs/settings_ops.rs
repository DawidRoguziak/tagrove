//! The settings-ops spec (port of `e2e/gpui/specs/settings-ops.js`): SCAN-1, MAINT-2, DUP-1,
//! IMPEX-1 (the tags export as a ZIP and the legacy CSV) and RESTORE-1, the settings page's destructive and data operations through the real
//! window, each on a fresh library of its own (`scenario`). The file and folder pickers are
//! answered with `dialog` (ADR 0063), with paths in the session's scratch; the files are
//! checked on disk. The control seed is seven files; the `duplicates` seed one more.

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{
    super::{
        context::Cx,
        select::{Check, Spec, Step, Tier},
        snap::{check, check_eq, Snap},
    },
    common::{media_file, open_settings_on},
};
use crate::fsx;

const SEEDED: u64 = 7;
const TAG: &str = "csv-tag";
const TAGGED_TILE: usize = 2;
const TAGGED_FILE: &str = "control-2.png";

pub static SETTINGS_OPS: Spec = Spec {
    name: "settings-ops",
    tier: Tier::Core,
    scenario: "gallery-default",
    steps: &[
        Step {
            name: "removing the scan folder asks first, empties the library and keeps the files",
            run: removing_the_scan_folder_asks_first,
        },
        Step {
            name: "clearing the library asks first and empties it with the typed Yes, files stay",
            run: clearing_the_library_asks_first,
        },
        Step {
            name:
                "a tags export (ZIP) imports back into a library that was cleared and indexed again",
            run: a_tags_export_imports_back,
        },
        Step {
            name: "a CSV of an earlier version still imports",
            run: a_csv_of_an_earlier_version_still_imports,
        },
        Step {
            name: "a backup restores the library it was made of after a confirmation",
            run: a_backup_restores_the_library,
        },
        Step {
            name: "the duplicates resolver renames and deletes only after the confirmation",
            run: the_duplicates_resolver_renames_and_deletes,
        },
    ],
};

/// The files below the media directory, relative to it, sorted.
fn media_files(cx: &mut Cx<'_>) -> Check<Vec<String>> {
    let root = media_file(cx, ".")?;
    let mut files = Vec::new();
    collect(&root, &root, &mut files)?;
    files.sort_by(|a, b| fsx::utf16_cmp(a, b));
    Ok(files)
}

fn collect(root: &Path, directory: &Path, files: &mut Vec<String>) -> Check {
    let scan = |error: std::io::Error| fsx::node_message(&error, "scandir", directory);
    for entry in fs::read_dir(directory).map_err(scan)? {
        let entry = entry.map_err(scan)?;
        let kind = entry.file_type().map_err(scan)?;
        if kind.is_dir() {
            collect(root, &entry.path(), files)?;
        } else if kind.is_file() {
            files.push(fsx::relative(root, &entry.path()));
        }
    }
    Ok(())
}

fn go_to(cx: &mut Cx<'_>, section: &str) -> Check<Snap> {
    cx.input("click", &[&format!("@settings-nav:{section}")])
}

fn press(cx: &mut Cx<'_>, key: &str) -> Check<Snap> {
    cx.input("click", &[&format!("@button:{key}")])
}

fn clear_library(cx: &mut Cx<'_>) -> Check<Snap> {
    go_to(cx, "danger")?;
    check_eq!(
        press(cx, "settings.danger.clearLibrary")?.at("dialogs"),
        ["clear-library"]
    );
    let cleared = press(cx, "common.yes")?;
    check_eq!(cleared.at("library.results"), 0);
    check_eq!(cleared.at("library.scanRoots"), 0);
    Ok(cleared)
}

/// Tags one tile through the bulk dock and leaves the window on the gallery.
fn tag_one_tile(cx: &mut Cx<'_>) -> Check {
    cx.input("click", &["@bulk-toggle"])?;
    cx.input("click", &[&format!("@tile:{TAGGED_TILE}")])?;
    cx.input("click", &["@field:dock-tag"])?;
    cx.input("type", &[TAG])?;
    let saved = cx.input("keys", &["Enter"])?;
    check_eq!(
        saved.at("dock.tagDraft"),
        "",
        "the tag was saved and the draft emptied"
    );
    check_eq!(saved.at("notices"), []);
    Ok(())
}

/// A search for the tag: the first Enter may take a suggestion, a later one applies the text.
/// A picked suggestion is a chip (ADR 0072): Ctrl+A and BackSpace empty the input, and
/// BackSpace in the empty input pulls the last chip back, so the pair repeats until the draft
/// is empty.
fn search_tag(cx: &mut Cx<'_>) -> Check<Snap> {
    let focused = cx.input("click", &["@search-field"])?;
    if focused.str("search.text") != Some("") {
        for _ in 0..32 {
            cx.input("keys", &["Control", "a"])?;
            let snapshot = cx.input("keys", &["BackSpace"])?;
            if snapshot.str("search.text") == Some("") {
                break;
            }
        }
    }
    cx.input("type", &[TAG])?;
    for _ in 0..3 {
        let snapshot = cx.input("keys", &["Enter"])?;
        if snapshot.includes("search.applied.include", TAG) {
            return Ok(snapshot);
        }
    }
    Err(format!("the search for {TAG} was not applied"))
}

/// A file of the scratch root beside the media (`../<relative>`), its folder made.
fn scratch_file(cx: &mut Cx<'_>, relative: &str) -> Check<PathBuf> {
    let target = media_file(cx, &format!("../{relative}"))?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| fsx::node_message(&error, "mkdir", parent))?;
    }
    Ok(target)
}

/// Adds the session's media folder back (a dialog answer) and indexes it.
fn index_media_folder(cx: &mut Cx<'_>) -> Check {
    go_to(cx, "scan")?;
    cx.cmd("dialog", &["media"])?;
    let added = press(cx, "settings.scan.chooseFolder")?;
    check_eq!(added.at("library.scanRoots"), 1);
    let scanned = press(cx, "settings.scan.rescanAll")?;
    check_eq!(scanned.at("library.results"), SEEDED);
    Ok(())
}

fn removing_the_scan_folder_asks_first(cx: &mut Cx<'_>) -> Check {
    let page = open_settings_on(cx, "scan")?;
    check_eq!(page.at("settings.roots").as_array().map(Vec::len), 1);
    let asked = press(cx, "settings.scan.remove.0")?;
    check_eq!(asked.at("dialogs"), ["remove-root"]);
    let declined = press(cx, "common.cancel")?;
    check_eq!(declined.at("dialogs"), []);
    check_eq!(declined.at("library.results"), SEEDED);
    check_eq!(declined.at("library.scanRoots"), 1);
    press(cx, "settings.scan.remove.0")?;
    let removed = press(cx, "common.remove")?;
    check_eq!(removed.at("operation.name"), "remove-root");
    check_eq!(removed.at("operation.errorKey"), null);
    check_eq!(removed.at("library.results"), 0);
    check_eq!(removed.at("library.scanRoots"), 0);
    check_eq!(removed.at("settings.roots"), []);
    check_eq!(media_files(cx)?.len(), SEEDED, "the files stay on disk");
    Ok(())
}

fn clearing_the_library_asks_first(cx: &mut Cx<'_>) -> Check {
    cx.cmd("scenario", &["gallery-default"])?;
    open_settings_on(cx, "danger")?;
    let asked = press(cx, "settings.danger.clearLibrary")?;
    check_eq!(asked.at("dialogs"), ["clear-library"]);
    let declined = press(cx, "common.no")?;
    check_eq!(declined.at("dialogs"), []);
    check_eq!(declined.at("library.results"), SEEDED);
    press(cx, "settings.danger.clearLibrary")?;
    let cleared = press(cx, "common.yes")?;
    check_eq!(cleared.at("operation.name"), "clear-library");
    check_eq!(cleared.at("operation.errorKey"), null);
    check_eq!(cleared.at("library.results"), 0);
    check_eq!(cleared.at("library.scanRoots"), 0);
    check_eq!(media_files(cx)?.len(), SEEDED, "the files stay on disk");
    Ok(())
}

fn a_tags_export_imports_back(cx: &mut Cx<'_>) -> Check {
    cx.cmd("scenario", &["gallery-default"])?;
    tag_one_tile(cx)?;
    let archive = scratch_file(cx, "exports/tags.zip")?;
    open_settings_on(cx, "import-export")?;
    cx.cmd("dialog", &["exports/tags.zip"])?;
    let exported = press(cx, "settings.importExport.exportCsv")?;
    check_eq!(exported.at("operation.name"), "export-csv");
    check_eq!(exported.at("operation.errorKey"), null);
    check_eq!(
        exported.at("operation.summaryKey"),
        "settings.actions.summary.csvExported"
    );
    // The export is a ZIP archive of CSV files (ADR 0084). xtask has no ZIP reader and takes
    // no dependency for one: the names of the entries are stored as plain bytes in the local
    // headers and the central directory, so their presence is read from the file, and the
    // content is proved by the import below.
    let bytes = fs::read(&archive).map_err(|error| fsx::node_message(&error, "open", &archive))?;
    check!(
        bytes.starts_with(b"PK\x03\x04"),
        "the export is not a ZIP archive: it starts with {:?}",
        &bytes[..bytes.len().min(8)]
    );
    for entry in [
        "manifest.json",
        "assets.csv",
        "categories.csv",
        "tags.csv",
        "meta_tags.csv",
    ] {
        check!(
            contains(&bytes, entry.as_bytes()),
            "the archive has no entry {entry}"
        );
    }

    import_back(cx, "exports/tags.zip")
}

/// A single CSV written by an earlier version (the five columns, no archive) still imports.
fn a_csv_of_an_earlier_version_still_imports(cx: &mut Cx<'_>) -> Check {
    cx.cmd("scenario", &["gallery-default"])?;
    let legacy = scratch_file(cx, "exports/legacy.csv")?;
    let text = format!(
        "file_name,tags,favorite,media_group_key,media_group_order\n{TAGGED_FILE},{TAG},0,,\n"
    );
    fs::write(&legacy, text).map_err(|error| fsx::node_message(&error, "write", &legacy))?;
    open_settings_on(cx, "import-export")?;
    cx.cmd("dialog", &["exports/legacy.csv"])?;
    let imported = press(cx, "settings.importExport.importCsv")?;
    check_eq!(imported.at("operation.name"), "import-csv");
    check_eq!(imported.at("operation.errorKey"), null);
    check_eq!(
        imported.at("operation.summaryKey"),
        "settings.actions.summary.csvImported"
    );
    cx.input("keys", &["Escape"])?;
    check_eq!(
        search_tag(cx)?.at("library.results"),
        1,
        "the tag of the CSV is on one file"
    );
    Ok(())
}

/// Whether `needle` occurs in `haystack`.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Clears the library, indexes the media folder again and imports `relative` (a path of the
/// scratch root): the tag of the export is back on one file.
fn import_back(cx: &mut Cx<'_>, relative: &str) -> Check {
    clear_library(cx)?;
    index_media_folder(cx)?;
    go_to(cx, "import-export")?;
    cx.cmd("dialog", &[relative])?;
    let imported = press(cx, "settings.importExport.importCsv")?;
    check_eq!(imported.at("operation.name"), "import-csv");
    check_eq!(imported.at("operation.errorKey"), null);
    check_eq!(
        imported.at("operation.summaryKey"),
        "settings.actions.summary.csvImported"
    );
    cx.input("keys", &["Escape"])?;
    let found = search_tag(cx)?;
    check_eq!(
        found.at("library.results"),
        1,
        "the tag is back on one file"
    );
    Ok(())
}

fn a_backup_restores_the_library(cx: &mut Cx<'_>) -> Check {
    cx.cmd("scenario", &["gallery-default"])?;
    tag_one_tile(cx)?;
    scratch_file(cx, "exports/backup.zip")?;
    open_settings_on(cx, "import-export")?;
    cx.cmd("dialog", &["exports/backup.zip"])?;
    let exported = press(cx, "settings.importExport.exportDbBundle")?;
    check_eq!(exported.at("operation.name"), "export-backup");
    check_eq!(exported.at("operation.errorKey"), null);

    clear_library(cx)?;
    go_to(cx, "import-export")?;
    // The archive, then the folder of its one scan root.
    cx.cmd("dialog", &["exports/backup.zip", "media"])?;
    let chosen = press(cx, "settings.importExport.importDbBundle")?;
    check_eq!(chosen.at("dialogs"), ["restore-confirm"]);
    check_eq!(
        chosen.at("library.results"),
        0,
        "nothing is restored before the confirmation"
    );
    let restored = press(cx, "common.confirm")?;
    check_eq!(restored.at("operation.name"), "restore-backup");
    check_eq!(restored.at("operation.errorKey"), null);
    check_eq!(restored.at("library.results"), SEEDED);
    check_eq!(restored.at("library.scanRoots"), 1);
    cx.input("keys", &["Escape"])?;
    check_eq!(
        search_tag(cx)?.at("library.results"),
        1,
        "the tag came back"
    );
    Ok(())
}

fn the_duplicates_resolver_renames_and_deletes(cx: &mut Cx<'_>) -> Check {
    cx.cmd("scenario", &["duplicates-resolver"])?;
    let resolver = cx.probe()?;
    check_eq!(resolver.at("dialogs"), ["duplicates"]);
    check_eq!(resolver.at("library.results"), (SEEDED + 1));
    let before = media_files(cx)?;
    check_eq!(
        before
            .iter()
            .filter(|file| file.ends_with("control-1.png"))
            .count(),
        2
    );

    cx.input("click", &["@field:duplicate-rename-0"])?;
    cx.input("keys", &["Control", "a"])?;
    cx.input("type", &["renamed.png"])?;
    press(cx, "settings.duplicates.queueRename.0")?;
    press(cx, "settings.duplicates.queueDelete.1")?;
    let asked = press(cx, "settings.duplicates.saveAll")?;
    check_eq!(asked.at("dialogs"), ["duplicates", "duplicate-delete"]);
    let cancelled = press(cx, "common.cancel")?;
    check_eq!(cancelled.at("dialogs"), ["duplicates"]);
    check!(media_files(cx)? == before, "Cancel changes nothing on disk");

    press(cx, "settings.duplicates.saveAll")?;
    let applied = press(cx, "common.confirm")?;
    check_eq!(applied.at("operation.name"), "apply-duplicates");
    check_eq!(applied.at("operation.errorKey"), null);
    check_eq!(applied.at("library.results"), SEEDED);
    let after = media_files(cx)?;
    check_eq!(after.len(), SEEDED);
    check_eq!(
        after
            .iter()
            .filter(|file| file.ends_with("control-1.png"))
            .count(),
        0
    );
    check_eq!(
        after
            .iter()
            .filter(|file| Path::new(file)
                .file_name()
                .is_some_and(|name| name == "renamed.png"))
            .count(),
        1
    );
    Ok(())
}
