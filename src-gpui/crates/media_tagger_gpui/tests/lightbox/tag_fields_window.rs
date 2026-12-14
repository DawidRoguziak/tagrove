//! The tag fields of the lightbox's side panel by category (plan "tags v2", stage 9) on
//! GPUI's test platform with the scripted backend: the general field first, then one
//! field per category in `position` order, each with the chips of its category and
//! suggestions only from it; Tab goes through them in that order; a new name typed
//! into a category's field is created in that category with the write; a tag of
//! another category is refused there; the exact name of a categorized tag typed into
//! the general field is assigned and its chip shows in its category's field. The
//! picture files are synthetic and live in a temporary directory.

use crate::support::{lightbox_helpers::lightbox_view, JPEG, TOTAL};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use gpui::{Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use media_tagger_client::{
    backend::{fake::Call, FakeBackend},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    lightbox::{TagField, TagNotice},
    prefs::MemoryPrefsStore,
    runtime::RuntimeConfig,
    theme::ThemeName,
};
use media_tagger_core::models::{
    AssetDetails, AssetQueryPageResult, AssetQueryPositionResult, AssetQuerySectionsResult,
    AssetSummary, ScanRoot, SetAssetTagsSummary, StartAssetQueryResult, TagCategory, TagInfo,
    TagListPage, TagQueryImpact,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    views::{
        gallery,
        lightbox::{self, LightboxView},
        shell::ShellView,
        tag_editor::{self, suffixed, TagEditor},
    },
    window::{init_application, open_main_window},
};
use tempfile::TempDir;

/// The categories, in position order: People (7), then Hair (3).
const PEOPLE: i64 = 7;
const HAIR: i64 = 3;

fn asset(index: usize) -> AssetSummary {
    let id = index as i64 + 1;
    AssetSummary {
        id,
        file_name: format!("asset-{id}.jpg"),
        preview_path: None,
        kind: "image".to_owned(),
        modified_at: 0,
        width: Some(8),
        height: Some(8),
        duration_ms: None,
        thumb_version: format!("{id:016x}"),
        is_favorite: false,
        media_group_key: None,
        media_group_order: None,
    }
}

fn tag(id: i64, name: &str, category_id: Option<i64>) -> TagInfo {
    TagInfo {
        category_id,
        ..TagInfo::plain(id, name)
    }
}

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    _media: TempDir,
}

impl Fixture {
    /// Each asset carries `cat` and `eve` (a person). The vocabulary: `cat`, `dog`
    /// and `ebony` without a category, `eve` and `erin` in People, `blond` in Hair.
    /// A write creates its new names in the category it names, as the core does.
    fn new() -> Self {
        let media = tempfile::tempdir().expect("a temporary media directory");
        for index in 0..TOTAL {
            std::fs::write(media.path().join(asset(index).file_name), JPEG)
                .expect("write a synthetic picture");
        }
        let root = media.path().to_path_buf();
        let rows = || (0..TOTAL).map(asset).collect::<Vec<_>>();
        let vocabulary = Arc::new(Mutex::new(vec![
            tag(1, "cat", None),
            tag(2, "dog", None),
            tag(3, "ebony", None),
            tag(4, "eve", Some(PEOPLE)),
            tag(5, "erin", Some(PEOPLE)),
            tag(6, "blond", Some(HAIR)),
        ]));
        let assigned: Arc<Mutex<HashMap<i64, Vec<String>>>> = Arc::default();
        let backend = Arc::new(FakeBackend::new());
        let (listed, written) = (vocabulary.clone(), vocabulary);
        let (read, write) = (assigned.clone(), assigned);
        backend
            .on_start_asset_query(move |_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: TOTAL,
                    offset: 0,
                    items: rows(),
                })
            })
            .on_get_asset_query_page(move |_, offset, _| {
                Ok(AssetQueryPageResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: TOTAL,
                    offset,
                    items: (0..TOTAL)
                        .map(asset)
                        .collect::<Vec<_>>()
                        .split_off(offset.min(TOTAL)),
                })
            })
            .on_get_asset_query_sections(|_| {
                Ok(AssetQuerySectionsResult::Ready {
                    session_id: 1,
                    total: TOTAL,
                    sections: Vec::new(),
                })
            })
            .on_get_asset_query_position(|_, asset_id| {
                Ok(AssetQueryPositionResult::Resolved {
                    index: (asset_id - 1) as usize,
                })
            })
            .on_get_asset_details(move |asset_id| {
                let summary = asset((asset_id - 1) as usize);
                let path = root.join(&summary.file_name);
                let tags = read
                    .lock()
                    .unwrap()
                    .get(&asset_id)
                    .cloned()
                    .unwrap_or_else(|| vec!["cat".to_owned(), "eve".to_owned()]);
                Ok(Some(AssetDetails {
                    summary,
                    path: path.to_string_lossy().into_owned(),
                    size_bytes: JPEG.len() as i64,
                    thumb_path: None,
                    tags,
                }))
            })
            .on_list_tags(move |_, offset, _| {
                let tags = listed.lock().unwrap().clone();
                let total = tags.len() as i64;
                Ok(TagListPage {
                    items: tags.into_iter().skip(offset as usize).collect(),
                    total,
                })
            })
            .on_list_tag_categories(|| {
                Ok(vec![
                    TagCategory {
                        id: PEOPLE,
                        name: "People".into(),
                        position: 0,
                        text_color: None,
                        bg_color: None,
                    },
                    TagCategory {
                        id: HAIR,
                        name: "Hair".into(),
                        position: 1,
                        text_color: None,
                        bg_color: None,
                    },
                ])
            })
            .on_set_asset_tags(move |asset_id, tags, category| {
                let mut vocabulary = written.lock().unwrap();
                for name in &tags {
                    if !vocabulary.iter().any(|known| &known.name == name) {
                        let id = vocabulary.len() as i64 + 1;
                        vocabulary.push(tag(id, name, category));
                    }
                }
                write.lock().unwrap().insert(asset_id, tags.clone());
                Ok(SetAssetTagsSummary {
                    vocabulary_changed: true,
                    query_impact: TagQueryImpact::None,
                    asset_id,
                    changed: true,
                    tags,
                    revision: 2,
                })
            })
            .on_scan_startup_roots(|| Ok(None))
            .on_list_scan_roots(|| {
                Ok(vec![ScanRoot {
                    path: "/media".into(),
                    auto_scan_on_startup: false,
                }])
            });
        Self {
            backend,
            executor: Arc::new(ManualExecutor::new()),
            _media: media,
        }
    }

    fn parts(&self) -> RuntimeParts {
        RuntimeParts {
            config: RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: true,
            },
            backend: self.backend.clone(),
            prefs: Arc::new(MemoryPrefsStore::default()),
            executor: self.executor.clone() as Arc<dyn Executor>,
        }
    }

    /// The tag writes since the last call: the list and the category of new names.
    fn writes(&self) -> Vec<(Vec<String>, Option<i64>)> {
        self.backend
            .take_calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::SetAssetTags {
                    tags,
                    new_tags_category,
                    ..
                } => Some((tags, new_tags_category)),
                _ => None,
            })
            .collect()
    }
}

fn settle(fixture: &Fixture, cx: &mut VisualTestContext) {
    for _ in 0..3 {
        loop {
            cx.run_until_parked();
            if fixture.executor.run_all() == 0 {
                break;
            }
        }
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

/// The main window with the lightbox open on the first asset.
fn open(
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (
    WindowHandle<ShellView>,
    VisualTestContext,
    Entity<LightboxView>,
) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, fixture.parts(), cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    let tile = cx
        .debug_bounds(Box::leak(gallery::tile_selector(0).into_boxed_str()))
        .expect("the tile is drawn");
    cx.simulate_click(tile.center(), Modifiers::none());
    settle(fixture, &mut cx);
    let view = lightbox_view(&window, &cx);
    assert!(view.read_with(&cx, |view, _| view.is_open()));
    (window, cx, view)
}

fn editor(
    view: &Entity<LightboxView>,
    field: TagField,
    cx: &VisualTestContext,
) -> Entity<TagEditor> {
    view.read_with(cx, |view, _| view.editor_of(field).cloned())
        .unwrap_or_else(|| panic!("the field {field:?} is there"))
}

fn chips(view: &Entity<LightboxView>, field: TagField, cx: &VisualTestContext) -> Vec<String> {
    editor(view, field, cx).read_with(cx, |editor, _| editor.props().tags.clone())
}

/// Types `text` into the field and presses Enter.
fn add(
    fixture: &Fixture,
    view: &Entity<LightboxView>,
    field: TagField,
    text: &str,
    cx: &mut VisualTestContext,
) {
    let editor = editor(view, field, cx);
    cx.update(|window, cx| editor.update(cx, |editor, cx| editor.focus(window, cx)));
    settle(fixture, cx);
    cx.simulate_input(text);
    settle(fixture, cx);
    cx.simulate_keystrokes("enter");
    settle(fixture, cx);
}

fn leak(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

#[gpui::test]
fn each_category_has_a_field_with_its_chips_in_position_order(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_window, mut cx, view) = open(&fixture, cx);

    assert_eq!(
        view.read_with(&cx, |view, _| view.category_field_ids()),
        [PEOPLE, HAIR]
    );
    assert_eq!(chips(&view, TagField::General, &cx), ["cat"]);
    assert_eq!(chips(&view, TagField::Category(PEOPLE), &cx), ["eve"]);
    assert!(chips(&view, TagField::Category(HAIR), &cx).is_empty());

    let general = cx
        .debug_bounds(tag_editor::INPUT_SELECTOR)
        .expect("the general field");
    let people = cx
        .debug_bounds(leak(suffixed(lightbox::TAG_FIELD_SELECTOR, Some(PEOPLE))))
        .expect("the field of People");
    let hair = cx
        .debug_bounds(leak(suffixed(lightbox::TAG_FIELD_SELECTOR, Some(HAIR))))
        .expect("the field of Hair");
    assert!(
        general.bottom() <= people.top(),
        "the general field comes first"
    );
    assert!(
        people.bottom() <= hair.top(),
        "then the categories in position order"
    );
    // Each field draws its own chips, under its own names.
    assert!(cx
        .debug_bounds(leak(tag_editor::chip_selector(0)))
        .is_some());
    assert!(cx
        .debug_bounds(leak(suffixed(&tag_editor::chip_selector(0), Some(PEOPLE))))
        .is_some());
    assert!(cx
        .debug_bounds(leak(suffixed(&tag_editor::chip_selector(0), Some(HAIR))))
        .is_none());
    assert!(cx
        .debug_bounds(leak(suffixed(
            lightbox::TAG_FIELD_HEADING_SELECTOR,
            Some(HAIR)
        )))
        .is_some());
}

#[gpui::test]
fn tab_goes_through_the_fields_in_their_order(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_window, mut cx, view) = open(&fixture, cx);
    let inputs: Vec<(TagField, gpui::FocusHandle)> = [
        TagField::General,
        TagField::Category(PEOPLE),
        TagField::Category(HAIR),
    ]
    .into_iter()
    .map(|field| {
        let editor = editor(&view, field, &cx);
        let handle = cx.update(|_, cx| editor.read(cx).input().read(cx).focus_handle(cx));
        (field, handle)
    })
    .collect();
    let general = inputs[0].1.clone();
    cx.update(|window, cx| window.focus(&general, cx));
    settle(&fixture, &mut cx);
    let mut reached = vec![TagField::General];
    for _ in 0..12 {
        cx.simulate_keystrokes("tab");
        settle(&fixture, &mut cx);
        let focused = cx.update(|window, _| {
            inputs
                .iter()
                .find(|(_, handle)| handle.is_focused(window))
                .map(|(field, _)| *field)
        });
        if let Some(field) = focused {
            if reached.last() != Some(&field) {
                reached.push(field);
            }
        }
        if reached.len() == inputs.len() {
            break;
        }
    }
    assert_eq!(
        reached,
        [
            TagField::General,
            TagField::Category(PEOPLE),
            TagField::Category(HAIR)
        ]
    );
}

#[gpui::test]
fn a_field_suggests_only_its_own_tags(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_window, mut cx, view) = open(&fixture, cx);
    let suggested = |field: TagField, cx: &mut VisualTestContext| {
        let editor = editor(&view, field, cx);
        cx.update(|window, cx| editor.update(cx, |editor, cx| editor.focus(window, cx)));
        settle(&fixture, cx);
        cx.simulate_input("e");
        settle(&fixture, cx);
        let items: Vec<String> = editor.read_with(cx, |editor, _| {
            editor
                .combobox()
                .items()
                .iter()
                .map(|item| item.value.clone())
                .collect()
        });
        cx.simulate_keystrokes("backspace");
        settle(&fixture, cx);
        items
    };
    // `eve` is assigned already; `blond` and `ebony` are not People's.
    assert_eq!(suggested(TagField::Category(PEOPLE), &mut cx), ["erin"]);
    assert_eq!(
        suggested(TagField::General, &mut cx),
        ["ebony"],
        "the general field suggests the tags without a category only"
    );
    assert_eq!(
        suggested(TagField::Category(HAIR), &mut cx),
        Vec::<String>::new()
    );
}

#[gpui::test]
fn the_general_field_assigns_a_categorized_tag_and_its_chip_goes_to_its_field(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (_window, mut cx, view) = open(&fixture, cx);
    fixture.backend.take_calls();

    add(&fixture, &view, TagField::General, "blond", &mut cx);
    assert_eq!(
        fixture.writes(),
        [(vec!["cat".into(), "eve".into(), "blond".into()], None)],
        "the complete list of the medium"
    );
    assert_eq!(chips(&view, TagField::General, &cx), ["cat"]);
    assert_eq!(chips(&view, TagField::Category(HAIR), &cx), ["blond"]);
    assert!(cx
        .debug_bounds(leak(suffixed(&tag_editor::chip_selector(0), Some(HAIR))))
        .is_some());
}

#[gpui::test]
fn a_category_field_creates_new_names_in_its_category_and_refuses_other_tags(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (_window, mut cx, view) = open(&fixture, cx);
    fixture.backend.take_calls();

    add(&fixture, &view, TagField::Category(PEOPLE), "dana", &mut cx);
    assert_eq!(
        fixture.writes(),
        [(
            vec!["cat".into(), "eve".into(), "dana".into()],
            Some(PEOPLE)
        )]
    );
    assert_eq!(
        chips(&view, TagField::Category(PEOPLE), &cx),
        ["eve", "dana"]
    );
    // The field keeps the focus for the next name.
    let people = editor(&view, TagField::Category(PEOPLE), &cx);
    assert!(cx.update(|window, cx| people.focus_handle(cx).is_focused(window)));

    // A tag of another category, or of none, is refused with a notice; nothing is
    // written and the draft stays.
    add(
        &fixture,
        &view,
        TagField::Category(PEOPLE),
        "blond",
        &mut cx,
    );
    assert!(fixture.writes().is_empty());
    let notice = leak(suffixed(lightbox::TAG_ELSEWHERE_SELECTOR, Some(PEOPLE)));
    assert!(cx.debug_bounds(notice).is_some(), "the notice is shown");
    assert_eq!(
        people.read_with(&cx, |editor, cx| editor.draft(cx).to_owned()),
        "blond"
    );
    for _ in 0.."blond".len() {
        cx.simulate_keystrokes("backspace");
    }
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(notice).is_none(),
        "typing takes the notice away"
    );
    add(&fixture, &view, TagField::Category(PEOPLE), "dog", &mut cx);
    assert!(
        fixture.writes().is_empty(),
        "a tag without a category is refused too"
    );
    assert!(cx.debug_bounds(notice).is_some());
    assert_eq!(
        view.read_with(&cx, |view, _| view.session().and_then(|session| session
            .tag_notice_in(TagField::Category(PEOPLE))
            .cloned())),
        Some(TagNotice::Elsewhere {
            tag: "dog".into(),
            category: None,
        })
    );
}

/// Regression (gpui-2): collapsible tagging bucket headers are keyboard-focusable
/// tab stops that render a `:focus-visible` ring and toggle on keyboard activation.
#[gpui::test]
fn category_bucket_toggles_are_keyboard_focusable_with_focus_ring(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_window, mut cx, _view) = open(&fixture, cx);

    let people_heading = cx
        .debug_bounds(leak(suffixed(
            lightbox::TAG_FIELD_HEADING_SELECTOR,
            Some(PEOPLE),
        )))
        .expect("People bucket heading is drawn");
    let people_input_selector = leak(suffixed(tag_editor::INPUT_SELECTOR, Some(PEOPLE)));
    assert!(cx.debug_bounds(people_input_selector).is_some());

    // Tab until the focus ring lands on the People bucket header row.
    let mut reached = false;
    for _ in 0..32 {
        cx.simulate_keystrokes("tab");
        settle(&fixture, &mut cx);
        if let Some(ring) = cx.debug_bounds(media_tagger_gpui::ui::theme::FOCUS_RING_SELECTOR) {
            if ring.top() <= people_heading.top()
                && ring.bottom() >= people_heading.bottom()
                && ring.size.height <= gpui::px(48.0)
            {
                reached = true;
                break;
            }
        }
    }
    assert!(
        reached,
        "Tab must reach the People collapsible bucket header with a visible focus ring"
    );

    // Keyboard Enter collapses the Disclosure bucket (`110ms`), hiding its tag input;
    // another Enter expands it (`150ms`).
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("enter"),
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(120));
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(people_input_selector).is_none(),
        "Enter on focused bucket header collapses its field"
    );

    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("enter"),
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(160));
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(people_input_selector).is_some(),
        "Enter again expands the bucket field"
    );
}

/// Regression (Priority 2): quick-filter in Lightbox Inspector temporarily auto-expands
/// collapsed category buckets whose tags match and displays an empty state on 0 matches.
#[gpui::test]
fn category_quick_filter_auto_expands_matched_buckets_and_shows_empty_state(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (_window, mut cx, _view) = open(&fixture, cx);

    // Collapse all categories first.
    let toggle_all = cx
        .debug_bounds(lightbox::TOGGLE_ALL_CATEGORIES_ID)
        .expect("Collapse all button");
    cx.simulate_click(toggle_all.center(), Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(120));
    settle(&fixture, &mut cx);

    let people_input = leak(suffixed(tag_editor::INPUT_SELECTOR, Some(PEOPLE)));
    assert!(
        cx.debug_bounds(people_input).is_none(),
        "People bucket is collapsed before filtering"
    );

    // Focus quick-filter and type "eve" (tag inside People): People auto-expands!
    let filter = cx
        .debug_bounds(lightbox::CATEGORY_FILTER_SELECTOR)
        .expect("category quick-filter");
    cx.simulate_click(filter.center(), Modifiers::none());
    cx.simulate_input("eve");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(160));
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(people_input).is_some(),
        "matching quick-filter auto-expands collapsed People bucket"
    );
    assert!(cx
        .debug_bounds(lightbox::CATEGORY_FILTER_EMPTY_SELECTOR)
        .is_none());

    // Typing a non-matching query shows the empty state.
    cx.simulate_input("zzzz");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(120));
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(lightbox::CATEGORY_FILTER_EMPTY_SELECTOR)
            .is_some(),
        "0 matching buckets renders empty state"
    );

    // Clearing the filter restores the temporarily auto-expanded bucket to collapsed.
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_keystrokes("backspace");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(120));
    settle(&fixture, &mut cx);
    assert!(cx
        .debug_bounds(lightbox::CATEGORY_FILTER_EMPTY_SELECTOR)
        .is_none());
    assert!(
        cx.debug_bounds(people_input).is_none(),
        "clearing quick-filter re-collapses temporarily expanded bucket"
    );
}
