//! The tags-v2 spec (port of `e2e/gpui/specs/tags-v2.js`): tags v2 (plan "tags v2", stage 11)
//! through the real window: the Tags page of the settings with its modal (icon through the
//! injectable file dialog, colours, category, meta-tag), a search for a meta-tag that finds
//! the media of its members, the category buckets of the lightbox and of the bulk dock, and a
//! rename, a merge and a delete with their confirmations. The scenario settings-tags is the
//! control seed (a fresh temporary media root) tagged on its four PNGs:
//!   control-1.png dana, cat    control-2.png eli    control-3.png blond    control-4.png dana
//! with the categories People (id 1) and Traits (id 2), dana and eli in People, blond in
//! Traits and the link dana -> blond. cat has no definition. media.db is read after `halt` at
//! the end of each part; the icon file lies in the session's scratch root beside the media,
//! never in it.

use std::fs;

use serde_json::{json, Map, Value};

use super::{
    super::{
        context::Cx,
        select::{Check, Spec, Step, Tier},
        snap::{check, check_eq, json_eq, Snap},
    },
    common::{
        add_tag, close_lightbox, column, control_click_tiles, locate, media_file, num, open_tile,
        query, search,
    },
};
use crate::{fsx, gpui_control::js_json, seed::png::plain_png};

const PEOPLE: u64 = 1;
const TRAITS: u64 = 2;
const ICON_FILE: &str = "icons/dana.png";
const TEXT_COLOR: u64 = 0xff00_00ff;
const BACKGROUND_COLOR: u64 = 0x1122_33cc;
/// `media_tagger_client::controls::color_picker::PRESETS[0]` (red quick swatch in Basic mode).
const QUICK_SWATCH_COLOR: u64 = 0xef44_44ff;

pub static TAGS_V2: Spec = Spec {
    name: "tags-v2",
    tier: Tier::Core,
    scenario: "settings-tags",
    steps: &[
        Step {
            name: "the Tags page lists the seeded tags and the modal of dana opens",
            run: the_tags_page_lists_the_seeded_tags,
        },
        Step {
            name: "an icon chosen through the file dialog and two colours are written for dana",
            run: an_icon_and_two_colours_are_written_for_dana,
        },
        Step {
            name: "cat gets the category People and the meta-tag eli",
            run: cat_gets_the_category_people_and_the_meta_tag_eli,
        },
        Step {
            name: "media.db holds the categories, tag_meta, the icon, the colours and the links",
            run: the_database_holds_the_definitions,
        },
        Step {
            name: "searching a meta-tag finds the media of its members",
            run: searching_a_meta_tag_finds_its_members,
        },
        Step {
            name: "the lightbox has a field for each category and sorts what it saves into its bucket",
            run: the_lightbox_sorts_tags_into_buckets,
        },
        Step {
            name: "Next and Previous keep working after the open medium leaves the results",
            run: next_and_previous_keep_working,
        },
        Step {
            name: "the bulk dock tags two tiles in a category",
            run: the_bulk_dock_tags_two_tiles_in_a_category,
        },
        Step {
            name: "with more than four categories the dock lists them and Tab reaches the options",
            run: with_more_than_four_categories_the_dock_lists_them,
        },
        Step {
            name: "a rename, a merge and a delete of a tag each ask first",
            run: a_rename_a_merge_and_a_delete_each_ask_first,
        },
        Step {
            name: "a row's edit button opens its modal and its gallery button searches the tag",
            run: a_rows_buttons_open_the_modal_and_search_the_tag,
        },
        Step {
            name: "media.db holds the renamed, merged and deleted tags and what the lightbox and dock wrote",
            run: the_database_holds_the_renamed_merged_and_deleted_tags,
        },
    ],
};

/// `"#" + value.toString(16).padStart(8, "0")`.
fn rgba(value: u64) -> String {
    format!("#{value:08x}")
}

/// A target that a scroller of the page or of the modal may have clipped: the wheel turns
/// until the last frame draws it.
fn reveal(cx: &mut Cx<'_>, target: &str) -> Check {
    let mut last_error = String::new();
    for _ in 0..12 {
        match cx.locate(target) {
            Ok(_) => return Ok(()),
            Err(error) => {
                last_error = error;
                cx.cmd("wheel", &["720", "450", "4"])?;
            }
        }
    }
    Err(format!("{target} was never drawn: {last_error}"))
}

fn click_in(cx: &mut Cx<'_>, target: &str) -> Check<Snap> {
    let at = format!("@{target}");
    match cx.input("click", &[&at]) {
        Ok(snapshot) => Ok(snapshot),
        Err(error) if error.contains("did not draw that target") => {
            cx.cmd("wheel", &["720", "450", "4"])?;
            reveal(cx, target)?;
            cx.input("click", &[&at])
        }
        Err(error) => Err(error),
    }
}

fn type_into(cx: &mut Cx<'_>, target: &str, text: &str) -> Check {
    click_in(cx, target)?;
    cx.input("keys", &["Control", "a"])?;
    cx.input("type", &[text])?;
    Ok(())
}

fn open_row(cx: &mut Cx<'_>, tag: &str) -> Check<Snap> {
    let opened = click_in(cx, &format!("control:tags-row-{tag}"))?;
    check_eq!(
        opened.at("layers.modal"),
        true,
        "the modal of {tag} is open"
    );
    Ok(opened)
}

fn close_modal(cx: &mut Cx<'_>) -> Check<Snap> {
    let closed = cx.input("keys", &["Escape"])?;
    check_eq!(closed.at("layers.modal"), false);
    Ok(closed)
}

/// The definitions of media.db, read with the application stopped.
struct Definitions {
    categories: Vec<Value>,
    meta: Vec<Value>,
    icons: Vec<Value>,
    links: Vec<Value>,
    tagged: Vec<Value>,
    names: Vec<Value>,
}

/// Rows of the definitions in media.db, read with the application stopped; optionally starts
/// the application again on the same profile (in the gallery).
fn read_definitions(cx: &mut Cx<'_>, restart: bool) -> Check<Definitions> {
    cx.halt()?;
    let definitions = Definitions {
        categories: query(cx, "SELECT id, name FROM tag_categories ORDER BY position, id")?,
        meta: query(
            cx,
            "SELECT t.name AS tag, m.category_id AS category, m.text_color AS text, m.bg_color AS bg FROM tag_meta m JOIN tags t ON t.id = m.tag_id ORDER BY t.name",
        )?,
        icons: query(
            cx,
            "SELECT t.name AS tag, hex(substr(i.png, 1, 8)) AS magic, hex(substr(i.png, 17, 8)) AS size, i.version AS version FROM tag_icons i JOIN tags t ON t.id = i.tag_id ORDER BY t.name",
        )?,
        links: query(
            cx,
            "SELECT t.name AS tag, m.name AS meta FROM tag_links l JOIN tags t ON t.id = l.tag_id JOIN tags m ON m.id = l.meta_tag_id ORDER BY t.name, m.name",
        )?,
        tagged: query(
            cx,
            "SELECT a.file_name AS file, group_concat(t.name) AS tags FROM assets a JOIN asset_tags x ON x.asset_id = a.id JOIN tags t ON t.id = x.tag_id GROUP BY a.id ORDER BY a.file_name",
        )?,
        names: column(&query(cx, "SELECT name FROM tags ORDER BY name")?, "name"),
    };
    if restart {
        cx.restart(None)?;
    }
    Ok(definitions)
}

/// Tags of each file, sorted, from the "tagged" rows.
fn tags_of(definitions: &Definitions) -> Value {
    let mut files: Map<String, Value> = Map::new();
    for row in &definitions.tagged {
        let mut tags: Vec<&str> = row
            .get("tags")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .split(',')
            .collect();
        tags.sort_by(|a, b| fsx::utf16_cmp(a, b));
        files.insert(
            row.get("file")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            json!(tags),
        );
    }
    Value::Object(files)
}

fn bucket<'s>(snapshot: &'s Snap, category: &Value) -> Option<&'s Value> {
    snapshot
        .at("lightbox.asset.buckets")
        .as_array()?
        .iter()
        .find(|candidate| {
            candidate
                .get("category")
                .is_some_and(|each| json_eq(each, category))
        })
}

fn bucket_tags(snapshot: &Snap, category: &Value) -> Vec<String> {
    let mut tags: Vec<String> = bucket(snapshot, category)
        .and_then(|bucket| bucket.get("tags"))
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| tag.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    tags.sort_by(|a, b| fsx::utf16_cmp(a, b));
    tags
}

fn leave_settings_if_open(cx: &mut Cx<'_>) -> Check {
    if cx.probe()?.str("view") == Some("settings") {
        leave_settings(cx)?;
    }
    Ok(())
}

/// Leaves the settings for the gallery.
fn leave_settings(cx: &mut Cx<'_>) -> Check<Snap> {
    let mut snapshot = cx.input("keys", &["Escape"])?;
    if snapshot.str("view") == Some("settings") {
        snapshot = cx.input("keys", &["Escape"])?;
    }
    check_eq!(snapshot.at("view"), "gallery");
    Ok(snapshot)
}

fn the_tags_page_lists_the_seeded_tags(cx: &mut Cx<'_>) -> Check {
    let page = cx.probe()?;
    check_eq!(page.at("view"), "settings");
    check_eq!(page.at("settings.section"), "tags");
    for tag in ["dana", "eli", "blond", "cat"] {
        cx.locate(&format!("control:tags-row-{tag}"))?;
    }
    let opened = open_row(cx, "dana")?;
    check_eq!(opened.at("notices"), []);
    cx.locate("field:tag-name")?;
    close_modal(cx)?;
    Ok(())
}

fn an_icon_and_two_colours_are_written_for_dana(cx: &mut Cx<'_>) -> Check {
    let icon = media_file(cx, &format!("../{ICON_FILE}"))?;
    if let Some(parent) = icon.parent() {
        fs::create_dir_all(parent).map_err(|error| fsx::node_message(&error, "mkdir", parent))?;
    }
    fs::write(&icon, plain_png(64, [200, 60, 60])?)
        .map_err(|error| fsx::node_message(&error, "open", &icon))?;
    open_row(cx, "dana")?;
    cx.cmd("dialog", &[ICON_FILE])?;
    check_eq!(cx.probe()?.at("dialogAnswers"), 1);
    let chosen = click_in(cx, "button:settings.tags.editor.chooseIcon")?;
    check_eq!(
        chosen.at("dialogAnswers"),
        0,
        "the icon dialog took the answer"
    );
    check_eq!(chosen.at("notices"), []);

    // Tier 1 Basic mode: precision RGBA controls are collapsed under Advanced, and the
    // 2×8 quick swatches + Reset work directly in Basic mode.
    super::common::assert_not_drawn(cx, "control:tag-color-slot-background")?;
    let swatched = click_in(cx, "control:tag-swatch-0")?;
    check_eq!(swatched.at("notices"), []);
    let reset = click_in(cx, "control:tag-swatch-reset")?;
    check_eq!(reset.at("notices"), []);

    // Expand Tier 2 Advanced (Precision RGBA Studio opens on the Background slot first).
    click_in(cx, "control:tag-editor-advanced")?;
    type_into(cx, "control:tag-background-hex", &rgba(BACKGROUND_COLOR))?;
    cx.input("keys", &["Enter"])?;
    // Switch to the Text slot and write the custom text colour, then verify switching back
    // to Background still works.
    click_in(cx, "control:tag-color-slot-text")?;
    type_into(cx, "control:tag-text-hex", &rgba(TEXT_COLOR))?;
    let colored = cx.input("keys", &["Enter"])?;
    check_eq!(colored.at("notices"), []);
    click_in(cx, "control:tag-color-slot-background")?;
    close_modal(cx)?;
    Ok(())
}

fn cat_gets_the_category_people_and_the_meta_tag_eli(cx: &mut Cx<'_>) -> Check {
    open_row(cx, "cat")?;
    let assigned = click_in(cx, &format!("control:tag-category-{PEOPLE}"))?;
    check_eq!(assigned.at("notices"), []);
    // Pick Basic quick swatch #0 (`PRESETS[0]`): writes only `bg_color` and leaves
    // `text_color` as `Default (theme)` (`NULL` in SQLite).
    let swatched = click_in(cx, "control:tag-swatch-0")?;
    check_eq!(swatched.at("notices"), []);
    // Meta-tags live inside the collapsible Advanced section.
    click_in(cx, "control:tag-editor-advanced")?;
    click_in(cx, "field:lightbox-tag")?;
    cx.input("type", &["eli"])?;
    let linked = cx.input("keys", &["Enter"])?;
    check_eq!(linked.at("notices"), []);
    close_modal(cx)?;
    Ok(())
}

fn the_database_holds_the_definitions(cx: &mut Cx<'_>) -> Check {
    let db = read_definitions(cx, true)?;
    check_eq!(
        db.categories,
        [{"id": PEOPLE, "name": "People"}, {"id": TRAITS, "name": "Traits"}]
    );
    check_eq!(
        db.meta,
        [
            {"tag": "blond", "category": TRAITS, "text": null, "bg": null},
            {"tag": "cat", "category": PEOPLE, "text": null, "bg": QUICK_SWATCH_COLOR},
            {"tag": "dana", "category": PEOPLE, "text": TEXT_COLOR, "bg": BACKGROUND_COLOR},
            {"tag": "eli", "category": PEOPLE, "text": null, "bg": null}
        ]
    );
    check_eq!(db.icons.len(), 1);
    check_eq!(db.icons[0]["tag"], "dana");
    check_eq!(db.icons[0]["magic"], "89504E470D0A1A0A");
    check_eq!(
        db.icons[0]["size"],
        "0000002000000020",
        "the icon is 32 x 32"
    );
    check!(
        db.icons[0]["version"]
            .as_f64()
            .is_some_and(|version| version >= 1.0),
        "the icon has a version: {}",
        js_json(&db.icons[0]["version"])
    );
    check_eq!(
        db.links,
        [{"tag": "cat", "meta": "eli"}, {"tag": "dana", "meta": "blond"}]
    );
    Ok(())
}

fn searching_a_meta_tag_finds_its_members(cx: &mut Cx<'_>) -> Check {
    let gallery = cx.probe()?;
    check_eq!(gallery.at("view"), "gallery");
    // blond is on control-3 only; dana (control-1, control-4) has it as a meta-tag.
    let blond = search(cx, "blond")?;
    check_eq!(blond.at("library.results"), 3);
    // eli is on control-2; cat (control-1) has it as a meta-tag.
    check_eq!(search(cx, "eli")?.at("library.results"), 2);
    // Excluding a meta-tag hides its members too.
    check_eq!(search(cx, "-blond")?.at("library.results"), (7 - 3));
    check_eq!(search(cx, "")?.at("library.results"), 7);
    Ok(())
}

fn the_lightbox_sorts_tags_into_buckets(cx: &mut Cx<'_>) -> Check {
    let general = Value::Null;
    let people = json!(PEOPLE);
    let traits = json!(TRAITS);
    let open = open_tile(cx, 1, "control-1.png")?;
    check_eq!(bucket_tags(&open, &general), []);
    check_eq!(bucket_tags(&open, &people), ["cat", "dana"]);
    check_eq!(bucket_tags(&open, &traits), []);
    let names: Vec<Value> = open
        .at("lightbox.asset.buckets")
        .as_array()
        .map(|buckets| {
            buckets
                .iter()
                .map(|entry| entry.get("name").cloned().unwrap_or(Value::Null))
                .collect()
        })
        .unwrap_or_default();
    check_eq!(names, [null, "People", "Traits"]);
    // A new name typed into the field of People is a new tag of People.
    let gus = add_tag(cx, &format!("lightbox-tag-{PEOPLE}"), "gus")?;
    check_eq!(bucket_tags(&gus, &people), ["cat", "dana", "gus"]);
    // A new name in the general field stays general.
    let plain = add_tag(cx, "lightbox-tag", "plain")?;
    check_eq!(bucket_tags(&plain, &general), ["plain"]);
    // The exact name of a tag of People typed into the general field goes to its own bucket.
    let eli = add_tag(cx, "lightbox-tag", "eli")?;
    check_eq!(bucket_tags(&eli, &people), ["cat", "dana", "eli", "gus"]);
    check_eq!(bucket_tags(&eli, &general), ["plain"]);
    // A tag of Traits does not go into the field of People.
    let refused = add_tag(cx, &format!("lightbox-tag-{PEOPLE}"), "blond")?;
    check_eq!(
        bucket_tags(&refused, &people),
        ["cat", "dana", "eli", "gus"]
    );
    check_eq!(bucket_tags(&refused, &traits), []);
    let from_lightbox = refused.at("notices").as_array().is_some_and(|notices| {
        notices
            .iter()
            .any(|notice| notice.get("source").and_then(Value::as_str) == Some("lightbox"))
    });
    check!(
        from_lightbox,
        "the refusal is a notice of the lightbox: {}",
        js_json(refused.at("notices"))
    );
    close_lightbox(cx)?;
    Ok(())
}

fn next_and_previous_keep_working(cx: &mut Cx<'_>) -> Check {
    // blond finds control-1 (dana), control-3 (blond) and control-4 (dana).
    check_eq!(search(cx, "blond")?.at("library.results"), 3);
    let open = open_tile(cx, 0, "control-1.png")?;
    let people = json!(PEOPLE);
    let index = bucket(&open, &people)
        .and_then(|bucket| bucket.get("tags"))
        .and_then(Value::as_array)
        .and_then(|tags| tags.iter().position(|tag| tag.as_str() == Some("dana")));
    let Some(index) = index else {
        return Err("dana is a chip of People".to_owned());
    };
    let removed = cx.input(
        "click",
        &[&format!("@control:lightbox-tag-{PEOPLE}-remove-{index}")],
    )?;
    check!(
        !bucket_tags(&removed, &people)
            .iter()
            .any(|tag| tag == "dana"),
        "dana is still a chip of People"
    );
    check_eq!(
        removed.at("lightbox.fileName"),
        "control-1.png",
        "the medium stays open"
    );
    let next = cx.input("keys", &["Right"])?;
    let next_file = next.at("lightbox.fileName").clone();
    check!(
        ["control-3.png", "control-4.png"]
            .iter()
            .any(|file| next_file.as_str() == Some(file)),
        "Next goes to a result: {}",
        js_json(&next_file)
    );
    let again = cx.input("keys", &["Right"])?;
    check!(
        !json_eq(again.at("lightbox.fileName"), &next_file),
        "a second Next moves on"
    );
    let back = cx.input("keys", &["Left"])?;
    check_eq!(back.at("lightbox.fileName"), (next_file));
    close_lightbox(cx)?;
    let closed = cx.probe()?;
    check_eq!(
        closed.at("library.results"),
        2,
        "control-1 left the results of blond"
    );
    check_eq!(search(cx, "")?.at("library.results"), 7);
    Ok(())
}

fn the_bulk_dock_tags_two_tiles_in_a_category(cx: &mut Cx<'_>) -> Check {
    cx.input("click", &["@bulk-toggle"])?;
    control_click_tiles(cx, &[2, 4])?;
    let selected = cx.probe()?;
    check_eq!(selected.at("selection.count"), 2);
    check_eq!(selected.at("dock.tab"), "tags");
    check_eq!(selected.at("dock.tagCategory"), null);
    // The category switch is a segmented control (two categories): its first option is the
    // tags without a category, the arrow keys move to People.
    let switch = locate(cx, "control:bulk-category-switch")?;
    cx.input("click", &[&num(switch.x + 16.0), &num(switch.center_y)])?;
    let chosen = cx.input("keys", &["Right"])?;
    check_eq!(chosen.at("dock.tagCategory"), PEOPLE);
    cx.input("click", &["@field:dock-tag"])?;
    cx.input("type", &["hank"])?;
    let saved = cx.input("keys", &["Enter"])?;
    check_eq!(saved.at("dock.tagDraft"), "", "the write is saved");
    check_eq!(saved.at("notices"), []);
    // Tab and Shift+Tab in the field switch the category and keep the focus there: People,
    // Traits, then round to the tags without one.
    let traits = cx.input("keys", &["Tab"])?;
    check_eq!(traits.at("dock.tagCategory"), TRAITS);
    let wrapped = cx.input("keys", &["Tab"])?;
    check_eq!(wrapped.at("dock.tagCategory"), null, "Tab wraps");
    let back = cx.input("keys", &["Shift", "Tab"])?;
    check_eq!(back.at("dock.tagCategory"), TRAITS, "Shift+Tab goes back");
    check!(
        back.includes("focus", "TextInput"),
        "the focus stays in the field: {}",
        back.part("focus")
    );
    Ok(())
}

fn with_more_than_four_categories_the_dock_lists_them(cx: &mut Cx<'_>) -> Check {
    cx.input("click", &["@settings-button"])?;
    cx.input("click", &["@settings-nav:tags"])?;
    let mut focused = false;
    for category in ["Places", "Things", "Moods"] {
        if !focused {
            click_in(cx, "field:tags-new-category")?;
        }
        cx.input("type", &[category])?;
        let added = cx.input("keys", &["Enter"])?;
        check_eq!(added.at("notices"), []);
        focused = added.includes("focus", "TextInput");
    }
    leave_settings(cx)?;
    let mut dock = cx.probe()?.part("dock");
    if dock.0.is_null() {
        cx.input("click", &["@bulk-toggle"])?;
        control_click_tiles(cx, &[2, 4])?;
        dock = cx.probe()?.part("dock");
    }
    check_eq!(dock.at("tab"), "tags");
    // Five categories: a button with a list in place of the segmented control.
    cx.locate("control:bulk-category-button")?;
    let opened = cx.input("click", &["@control:bulk-category-button"])?;
    check_eq!(opened.at("dock.tagCategory"), (dock.at("tagCategory")));
    cx.locate("control:bulk-category-option-none")?;
    // Tab moves the focus from the button into the options in the deferred list.
    let tabbed = cx.input("keys", &["Tab"])?;
    let picked = cx.input("keys", &["Enter"])?;
    // The focus went into the list on the chosen option (the tags without a category) and
    // Tab reached the next one, People.
    check_eq!(dock.at("tagCategory"), null);
    check_eq!(
        picked.at("dock.tagCategory"),
        PEOPLE,
        "Enter chose the option Tab reached; focus after Tab: {}",
        tabbed.part("focus")
    );
    Ok(())
}

fn a_rename_a_merge_and_a_delete_each_ask_first(cx: &mut Cx<'_>) -> Check {
    leave_settings_if_open(cx)?;
    cx.input("click", &["@settings-button"])?;
    cx.input("click", &["@settings-nav:tags"])?;
    // A free name renames at once.
    open_row(cx, "cat")?;
    type_into(cx, "field:tag-name", "kit")?;
    let renamed = click_in(cx, "button:settings.tags.editor.rename")?;
    check_eq!(renamed.at("operation.name"), "rename-tag");
    check_eq!(renamed.at("operation.errorKey"), null);
    if renamed.bool("layers.modal") == Some(true) {
        close_modal(cx)?;
    }
    // The page is longer than the window once five categories lie one tile per row.
    reveal(cx, "control:tags-row-kit")?;
    super::common::assert_not_drawn(cx, "control:tags-row-cat")?;

    // A name that is taken asks to merge; Escape gives it up.
    open_row(cx, "kit")?;
    type_into(cx, "field:tag-name", "eli")?;
    click_in(cx, "button:settings.tags.editor.rename")?;
    cx.locate("button:settings.tags.operations.merge")?;
    let declined = cx.input("keys", &["Escape"])?;
    check_eq!(
        declined.at("layers.modal"),
        true,
        "Escape closed only the confirmation"
    );
    super::common::assert_not_drawn(cx, "button:settings.tags.operations.merge")?;
    cx.locate("control:tags-row-kit")?;
    click_in(cx, "button:settings.tags.editor.rename")?;
    let merged = click_in(cx, "button:settings.tags.operations.merge")?;
    check_eq!(merged.at("operation.name"), "rename-tag");
    check_eq!(merged.at("operation.errorKey"), null);
    if cx.probe()?.bool("layers.modal") == Some(true) {
        close_modal(cx)?;
    }
    super::common::assert_not_drawn(cx, "control:tags-row-kit")?;

    // A delete opens the anchored popover above Delete tag; Escape closes only the popover.
    open_row(cx, "blond")?;
    click_in(cx, "button:settings.tags.editor.deleteTag")?;
    cx.locate("button:settings.tags.operations.delete")?;
    let declined_delete = cx.input("keys", &["Escape"])?;
    check_eq!(
        declined_delete.at("layers.modal"),
        true,
        "Escape closed only the anchored delete popover"
    );
    super::common::assert_not_drawn(cx, "button:settings.tags.operations.delete")?;
    cx.locate("control:tags-row-blond")?;
    click_in(cx, "button:settings.tags.editor.deleteTag")?;
    let deleted = click_in(cx, "button:settings.tags.operations.delete")?;
    check_eq!(deleted.at("operation.name"), "delete-tag");
    check_eq!(deleted.at("operation.errorKey"), null);
    check_eq!(
        deleted.at("layers.modal"),
        false,
        "the modal of a deleted tag is closed"
    );
    super::common::assert_not_drawn(cx, "control:tags-row-blond")?;
    Ok(())
}

fn a_rows_buttons_open_the_modal_and_search_the_tag(cx: &mut Cx<'_>) -> Check {
    let current = cx.probe()?;
    if current.str("view") != Some("settings") || current.str("settings.section") != Some("tags") {
        leave_settings_if_open(cx)?;
        cx.input("click", &["@settings-button"])?;
        cx.input("click", &["@settings-nav:tags"])?;
    }
    // The pencil of a row opens the modal like the row itself.
    let opened = click_in(cx, "control:tags-row-dana-edit")?;
    check_eq!(opened.at("layers.modal"), true, "the modal of dana is open");
    close_modal(cx)?;
    // Show in gallery needs no modal: the search becomes the tag and the settings close.
    let shown = click_in(cx, "control:tags-row-dana-gallery")?;
    check_eq!(shown.at("view"), "gallery");
    check_eq!(shown.at("layers.modal"), false);
    check_eq!(shown.str("search.text").map(str::trim), (Some("dana")));
    Ok(())
}

fn the_database_holds_the_renamed_merged_and_deleted_tags(cx: &mut Cx<'_>) -> Check {
    let db = read_definitions(cx, false)?;
    check_eq!(db.names, ["dana", "eli", "gus", "hank", "plain"]);
    let meta: Vec<Value> = db
        .meta
        .iter()
        .map(|row| json!([row["tag"], row["category"]]))
        .collect();
    check_eq!(
        meta,
        [
            ["dana", PEOPLE],
            ["eli", PEOPLE],
            ["gus", PEOPLE],
            ["hank", PEOPLE]
        ]
    );
    // The merge dropped the link cat -> eli (a self-link) and the delete the link dana -> blond.
    check_eq!(db.links, []);
    check_eq!(
        tags_of(&db),
        {
            "control-1.png": ["eli", "gus", "plain"],
            "control-2.png": ["eli", "hank"],
            "control-4.png": ["dana", "hank"]
        }
    );
    check_eq!(db.icons.len(), 1);
    check_eq!(db.icons[0]["tag"], "dana");
    let names: Vec<&str> = db
        .categories
        .iter()
        .map(|category| category["name"].as_str().unwrap_or_default())
        .collect();
    check_eq!(names.join(","), "People,Traits,Places,Things,Moods");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_written_as_eight_hex_digits_with_a_hash() {
        assert_eq!(rgba(TEXT_COLOR), "#ff0000ff");
        assert_eq!(rgba(BACKGROUND_COLOR), "#112233cc");
        assert_eq!(rgba(0x0000_00ff), "#000000ff");
    }

    #[test]
    fn the_stored_colours_are_the_numbers_the_spec_expects() {
        assert_eq!(TEXT_COLOR, 4_278_190_335);
        assert_eq!(BACKGROUND_COLOR, 287_454_156);
    }

    #[test]
    fn the_tags_of_a_file_are_sorted_and_a_bucket_is_found_by_its_category() {
        let db = Definitions {
            categories: Vec::new(),
            meta: Vec::new(),
            icons: Vec::new(),
            links: Vec::new(),
            tagged: vec![json!({"file": "a.png", "tags": "gus,eli,plain"})],
            names: Vec::new(),
        };
        assert_eq!(tags_of(&db), json!({"a.png": ["eli", "gus", "plain"]}));
        let snapshot = Snap(json!({"lightbox": {"asset": {"buckets": [
            {"category": null, "name": null, "tags": ["z", "a"]},
            {"category": 1, "name": "People", "tags": ["dana"]}
        ]}}}));
        assert_eq!(bucket_tags(&snapshot, &Value::Null), ["a", "z"]);
        assert_eq!(bucket_tags(&snapshot, &json!(1)), ["dana"]);
        assert!(bucket_tags(&snapshot, &json!(2)).is_empty());
    }
}
