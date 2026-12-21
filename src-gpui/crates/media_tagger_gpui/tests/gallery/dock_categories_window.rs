//! The category switch of the bulk dock's tag field (plan "tags v2", stage 9) on GPUI's
//! test platform with the scripted backend: none without categories, a segmented
//! control for up to four, a button with a list for more; the field suggests from the
//! chosen category, and a new name added with a category chosen is created in it
//! before the add-only merge.

use crate::support::{asset, bounds, bulk_dock_helpers::dock, ctrl};
use std::sync::Arc;

use gpui::{
    point, px, Entity, Focusable, Modifiers, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, WindowHandle,
};
use media_tagger_client::{
    backend::{fake::Call, FakeBackend},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    prefs::MemoryPrefsStore,
    runtime::RuntimeConfig,
    theme::ThemeName,
};
use media_tagger_core::models::{
    AssetDetails, AssetQueryPageResult, AssetQuerySectionsResult, AssetTagResult,
    BulkTagMergeSummary, ScanRoot, StartAssetQueryResult, TagCategory, TagCategoryFilter, TagInfo,
    TagListPage, TagQueryImpact,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui::segmented::SegmentedEvent,
    views::{
        bulk_dock::{self, BulkDock},
        gallery,
        shell::ShellView,
    },
    window::{init_application, open_main_window},
};

const TOTAL: usize = 4;

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
}

impl Fixture {
    /// Four images tagged `cat`, and `categories` categories with IDs from 10 in
    /// position order; `erin` is a tag of the first one.
    fn library(categories: usize) -> Self {
        let backend = Arc::new(FakeBackend::new());
        let items = || (0..TOTAL).map(asset).collect::<Vec<_>>();
        let list: Vec<TagCategory> = (0..categories)
            .map(|index| TagCategory {
                id: 10 + index as i64,
                name: format!("group-{index}"),
                position: index as i64,
                text_color: None,
                bg_color: None,
            })
            .collect();
        backend
            .on_start_asset_query(move |_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: TOTAL,
                    offset: 0,
                    items: items(),
                })
            })
            .on_get_asset_query_page(move |_, offset, _| {
                Ok(AssetQueryPageResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: TOTAL,
                    offset,
                    items: (0..TOTAL).map(asset).collect(),
                })
            })
            .on_get_asset_query_sections(|_| {
                Ok(AssetQuerySectionsResult::Ready {
                    session_id: 1,
                    total: TOTAL,
                    sections: Vec::new(),
                })
            })
            .on_list_tags(|_, _, _| {
                Ok(TagListPage {
                    items: vec![
                        TagInfo::plain(1, "cat"),
                        TagInfo::plain(2, "eagle"),
                        TagInfo {
                            category_id: Some(10),
                            ..TagInfo::plain(3, "erin")
                        },
                    ],
                    total: 3,
                })
            })
            .on_list_tag_categories(move || Ok(list.clone()))
            .on_get_asset_details(|asset_id| {
                Ok(Some(AssetDetails {
                    summary: asset(asset_id as usize - 1),
                    path: format!("/media/asset-{asset_id}.png"),
                    size_bytes: 1,
                    thumb_path: None,
                    tags: vec!["cat".to_owned()],
                }))
            })
            .on_create_tag(|name, category_id| {
                Ok(TagInfo {
                    category_id,
                    ..TagInfo::plain(9, name)
                })
            })
            .on_merge_asset_tags_bulk(|asset_ids, tags| {
                Ok(BulkTagMergeSummary {
                    vocabulary_changed: false,
                    query_impact: TagQueryImpact::None,
                    processed_assets: asset_ids.len(),
                    updated_assets: asset_ids.len(),
                    processed_asset_ids: asset_ids.clone(),
                    updated_asset_ids: asset_ids.clone(),
                    results: asset_ids
                        .iter()
                        .map(|asset_id| AssetTagResult {
                            asset_id: *asset_id,
                            changed: true,
                            tags: [vec!["cat".to_owned()], tags.clone()].concat(),
                        })
                        .collect(),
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
}

fn settle(fixture: &Fixture, cx: &mut VisualTestContext) {
    for pass in 0..2 {
        for _ in 0..4 {
            loop {
                cx.run_until_parked();
                if fixture.executor.run_all() == 0 {
                    break;
                }
            }
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        if pass == 0 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(160));
        }
    }
    cx.run_until_parked();
}

/// The main window with selection mode on and the first two tiles selected.
fn open(
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext, Entity<BulkDock>) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, fixture.parts(), cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    let toggle = cx
        .debug_bounds(gallery::BULK_TOGGLE_ID)
        .expect("the bulk toggle");
    cx.simulate_click(toggle.center(), Modifiers::none());
    settle(fixture, &mut cx);
    for index in [0, 1] {
        let tile = bounds(gallery::tile_selector(index), &mut cx).expect("the tile is drawn");
        cx.simulate_click(tile.center(), ctrl());
        settle(fixture, &mut cx);
    }
    let dock = dock(&window, &cx);
    (window, cx, dock)
}

/// Enter on a focused button: GPUI's keyboard click completes on the key's release.
fn press_enter(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("a key"),
    });
}

fn focused_option(dock: &Entity<BulkDock>, cx: &mut VisualTestContext) -> Option<usize> {
    let dock = dock.clone();
    cx.update(|window, cx| dock.read(cx).category_option_focused(window))
}

fn scope(dock: &Entity<BulkDock>, cx: &VisualTestContext) -> Option<TagCategoryFilter> {
    dock.read_with(cx, |dock, cx| dock.editor().read(cx).props().scope)
}

#[gpui::test]
fn without_categories_the_dock_has_no_switch(cx: &mut TestAppContext) {
    let fixture = Fixture::library(0);
    let (_window, mut cx, dock) = open(&fixture, cx);
    assert!(cx
        .debug_bounds(bulk_dock::CATEGORY_SWITCH_SELECTOR)
        .is_none());
    assert_eq!(
        scope(&dock, &cx),
        Some(TagCategoryFilter::Uncategorized),
        "every tag is one without a category"
    );
}

#[gpui::test]
fn a_few_categories_get_a_segmented_switch_and_a_new_name_goes_in_the_chosen_one(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library(3);
    let (_window, mut cx, dock) = open(&fixture, cx);
    assert!(cx
        .debug_bounds(bulk_dock::CATEGORY_SWITCH_SELECTOR)
        .is_some());
    assert!(cx.debug_bounds(bulk_dock::CATEGORY_BUTTON_ID).is_none());
    let control = dock.read_with(&cx, |dock, _| dock.category_control().clone());
    let values: Vec<String> = control.read_with(&cx, |control, _| {
        control
            .options()
            .iter()
            .map(|option| option.value.to_string())
            .collect()
    });
    assert_eq!(values, ["none", "10", "11", "12"]);

    control.update(&mut cx, |_, cx| {
        cx.emit(SegmentedEvent::Change("10".into()))
    });
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tag_category()),
        Some(10)
    );
    assert_eq!(scope(&dock, &cx), Some(TagCategoryFilter::Category(10)));
    assert_eq!(
        control.read_with(&cx, |control, _| control
            .value()
            .map(|value| value.to_string())),
        Some("10".to_owned())
    );

    // The field suggests the chosen category's tags only.
    let editor = dock.read_with(&cx, |dock, _| dock.editor().clone());
    cx.update(|window, cx| editor.update(cx, |editor, cx| editor.focus(window, cx)));
    settle(&fixture, &mut cx);
    cx.simulate_input("e");
    settle(&fixture, &mut cx);
    let items: Vec<String> = editor.read_with(&cx, |editor, _| {
        editor
            .combobox()
            .items()
            .iter()
            .map(|item| item.value.clone())
            .collect()
    });
    assert_eq!(items, ["erin"]);

    // A new name is created in the category, then added to both assets.
    cx.simulate_input("ve");
    fixture.backend.take_calls();
    cx.simulate_keystrokes("enter");
    settle(&fixture, &mut cx);
    let writes: Vec<Call> = fixture
        .backend
        .take_calls()
        .into_iter()
        .filter(|call| {
            matches!(
                call,
                Call::CreateTag { .. } | Call::MergeAssetTagsBulk { .. }
            )
        })
        .collect();
    assert_eq!(
        writes,
        [
            Call::CreateTag {
                name: "eve".into(),
                category_id: Some(10),
            },
            Call::MergeAssetTagsBulk {
                asset_ids: vec![1, 2],
                tags: vec!["eve".into()],
            },
        ]
    );
}

#[gpui::test]
fn more_categories_get_a_list(cx: &mut TestAppContext) {
    let fixture = Fixture::library(6);
    let (_window, mut cx, dock) = open(&fixture, cx);
    assert!(cx
        .debug_bounds(bulk_dock::CATEGORY_SWITCH_SELECTOR)
        .is_some());
    let button = cx
        .debug_bounds(bulk_dock::CATEGORY_BUTTON_ID)
        .expect("the list's button");
    assert!(cx.debug_bounds(bulk_dock::CATEGORY_LIST_SELECTOR).is_none());

    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.category_list_open()));
    let option: &'static str = Box::leak(
        bulk_dock::category_option_id(Some(14))
            .to_string()
            .into_boxed_str(),
    );
    let option = cx
        .debug_bounds(option)
        .expect("the option of the fifth category");
    cx.simulate_click(option.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tag_category()),
        Some(14)
    );
    assert!(!dock.read_with(&cx, |dock, _| dock.category_list_open()));
    assert!(cx.debug_bounds(bulk_dock::CATEGORY_LIST_SELECTOR).is_none());
    assert_eq!(scope(&dock, &cx), Some(TagCategoryFilter::Category(14)));

    // A click on the button while the list is open closes it and leaves it closed: the
    // press closes it (outside the list), and the click that follows does not reopen it.
    let button = cx
        .debug_bounds(bulk_dock::CATEGORY_BUTTON_ID)
        .expect("the list's button");
    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.category_list_open()));
    let list = cx
        .debug_bounds(bulk_dock::CATEGORY_LIST_SELECTOR)
        .expect("the open list");
    assert!(
        list.bottom() <= button.top(),
        "the list hangs above its button and does not cover it"
    );
    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(!dock.read_with(&cx, |dock, _| dock.category_list_open()));
    assert!(cx.debug_bounds(bulk_dock::CATEGORY_LIST_SELECTOR).is_none());
    // A further click opens it again.
    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.category_list_open()));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!dock.read_with(&cx, |dock, _| dock.category_list_open()));

    // Escape closes an open list without a choice.
    let button = cx
        .debug_bounds(bulk_dock::CATEGORY_BUTTON_ID)
        .expect("the list's button");
    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.category_list_open()));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!dock.read_with(&cx, |dock, _| dock.category_list_open()));
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tag_category()),
        Some(14)
    );
}

/// The list is drawn deferred, so its tab stops come last in the window: opening it moves
/// the focus onto the chosen option, and Tab walks the options from there (Enter chooses).
#[gpui::test]
fn the_focus_goes_into_the_open_list_and_tab_walks_its_options(cx: &mut TestAppContext) {
    let fixture = Fixture::library(6);
    let (_window, mut cx, dock) = open(&fixture, cx);
    let button = cx
        .debug_bounds(bulk_dock::CATEGORY_BUTTON_ID)
        .expect("the list's button");
    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.category_list_open()));

    // The tags without a category are chosen: Tab goes to the first category, which Enter
    // chooses, and the list closes.
    assert_eq!(
        focused_option(&dock, &mut cx),
        Some(0),
        "the chosen option has the focus"
    );
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    assert_eq!(
        focused_option(&dock, &mut cx),
        Some(1),
        "Tab reached the next option"
    );
    press_enter(&mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tag_category()),
        Some(10)
    );
    assert!(!dock.read_with(&cx, |dock, _| dock.category_list_open()));

    // Opened again, the list starts on the chosen category: Shift+Tab goes back to the tags
    // without one.
    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.category_list_open()));
    cx.simulate_keystrokes("shift-tab");
    settle(&fixture, &mut cx);
    press_enter(&mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tag_category()),
        None
    );
}

/// Thirty categories: the list stops at its cap and scrolls, so the last option is
/// reached with the wheel and a click on it chooses it.
#[gpui::test]
fn a_long_category_list_is_capped_and_scrolls(cx: &mut TestAppContext) {
    let fixture = Fixture::library(30);
    let (_window, mut cx, dock) = open(&fixture, cx);
    let button = cx
        .debug_bounds(bulk_dock::CATEGORY_BUTTON_ID)
        .expect("the list's button");
    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.category_list_open()));
    let list = cx
        .debug_bounds(bulk_dock::CATEGORY_LIST_SELECTOR)
        .expect("the open list");
    let cap = 10.0 * 32.0 + 9.0 * 2.0 + 2.0 * 4.0 + 2.0 * 1.0;
    assert!(
        f32::from(list.size.height) <= cap + 0.5,
        "the list is no taller than its cap: {:?}",
        list.size.height
    );
    assert!(list.top() >= px(0.0), "the list lies in the window");

    let last: &'static str = Box::leak(
        bulk_dock::category_option_id(Some(39))
            .to_string()
            .into_boxed_str(),
    );
    let before = cx.debug_bounds(last).expect("the last option is laid out");
    assert!(
        before.bottom() > list.bottom(),
        "the last option lies below the list before it scrolls"
    );

    cx.simulate_event(ScrollEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-2000.0))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    settle(&fixture, &mut cx);
    let list = cx
        .debug_bounds(bulk_dock::CATEGORY_LIST_SELECTOR)
        .expect("the open list");
    let last_bounds = cx.debug_bounds(last).expect("the last option");
    assert!(
        last_bounds.bottom() <= list.bottom() && last_bounds.top() >= list.top(),
        "the wheel brought the last option into the list"
    );
    cx.simulate_click(last_bounds.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tag_category()),
        Some(39)
    );
    assert!(!dock.read_with(&cx, |dock, _| dock.category_list_open()));
}

fn category(dock: &Entity<BulkDock>, cx: &VisualTestContext) -> Option<i64> {
    dock.read_with(cx, |dock, _| dock.dock().tag_category())
}

fn suggestions(dock: &Entity<BulkDock>, cx: &VisualTestContext) -> Vec<String> {
    dock.read_with(cx, |dock, cx| {
        dock.editor()
            .read(cx)
            .combobox()
            .items()
            .iter()
            .map(|item| item.value.clone())
            .collect()
    })
}

fn field_focused(dock: &Entity<BulkDock>, cx: &mut VisualTestContext) -> bool {
    let editor = dock.read_with(cx, |dock, _| dock.editor().clone());
    cx.update(|window, cx| {
        let handle = editor.read(cx).focus_handle(cx);
        handle.is_focused(window)
    })
}

fn focus_field(fixture: &Fixture, dock: &Entity<BulkDock>, cx: &mut VisualTestContext) {
    let editor = dock.read_with(cx, |dock, _| dock.editor().clone());
    cx.update(|window, cx| editor.update(cx, |editor, cx| editor.focus(window, cx)));
    settle(fixture, cx);
}

/// Tab and Shift+Tab in the tag field walk the categories in the switch's order and wrap;
/// the focus and the draft stay in the field, and the switch shows the choice.
#[gpui::test]
fn tab_in_the_tag_field_switches_the_category(cx: &mut TestAppContext) {
    let fixture = Fixture::library(2);
    let (_window, mut cx, dock) = open(&fixture, cx);
    let control = dock.read_with(&cx, |dock, _| dock.category_control().clone());
    focus_field(&fixture, &dock, &mut cx);
    cx.simulate_input("pi");
    settle(&fixture, &mut cx);

    for expected in [Some(10), Some(11), None] {
        cx.simulate_keystrokes("tab");
        settle(&fixture, &mut cx);
        assert_eq!(category(&dock, &cx), expected);
        assert!(
            field_focused(&dock, &mut cx),
            "the focus stays in the field"
        );
    }
    cx.simulate_keystrokes("shift-tab");
    settle(&fixture, &mut cx);
    assert_eq!(
        category(&dock, &cx),
        Some(11),
        "Shift+Tab wraps to the last"
    );
    assert!(field_focused(&dock, &mut cx));
    assert_eq!(scope(&dock, &cx), Some(TagCategoryFilter::Category(11)));
    assert_eq!(
        control.read_with(&cx, |control, _| control
            .value()
            .map(|value| value.to_string())),
        Some("11".to_owned())
    );
    assert_eq!(
        dock.read_with(&cx, |dock, cx| dock.editor().read(cx).draft(cx).to_owned()),
        "pi",
        "the draft stays"
    );
}

/// An open suggestion list searches again in the category Tab switched to.
#[gpui::test]
fn tab_refreshes_an_open_suggestion_list(cx: &mut TestAppContext) {
    let active = |dock: &Entity<BulkDock>, cx: &VisualTestContext| {
        dock.read_with(cx, |dock, cx| dock.editor().read(cx).combobox().active())
    };
    let fixture = Fixture::library(2);
    let (_window, mut cx, dock) = open(&fixture, cx);
    focus_field(&fixture, &dock, &mut cx);
    cx.simulate_input("e");
    settle(&fixture, &mut cx);
    assert_eq!(
        suggestions(&dock, &cx),
        ["eagle"],
        "the tags without a category"
    );
    cx.simulate_keystrokes("down");
    settle(&fixture, &mut cx);
    assert_eq!(active(&dock, &cx), Some(0), "the user moved into the list");
    assert!(dock.read_with(&cx, |dock, cx| dock.editor().read(cx).combobox().popup()));

    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    assert_eq!(category(&dock, &cx), Some(10));
    assert!(dock.read_with(&cx, |dock, cx| dock.editor().read(cx).combobox().popup()));
    assert_eq!(
        suggestions(&dock, &cx),
        ["erin"],
        "the tags of the new category"
    );
    assert_eq!(
        active(&dock, &cx),
        None,
        "Tab switched the category and picked nothing"
    );

    cx.simulate_keystrokes("shift-tab");
    settle(&fixture, &mut cx);
    assert_eq!(category(&dock, &cx), None);
    assert_eq!(suggestions(&dock, &cx), ["eagle"]);
}

/// With the list switch (more than four categories) Tab in the field walks the same way.
#[gpui::test]
fn tab_switches_the_category_with_the_list_switch(cx: &mut TestAppContext) {
    let fixture = Fixture::library(6);
    let (_window, mut cx, dock) = open(&fixture, cx);
    focus_field(&fixture, &dock, &mut cx);
    cx.simulate_keystrokes("shift-tab");
    settle(&fixture, &mut cx);
    assert_eq!(
        category(&dock, &cx),
        Some(15),
        "Shift+Tab from none: the last"
    );
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    assert_eq!(category(&dock, &cx), None);
    assert!(field_focused(&dock, &mut cx));
    assert!(!dock.read_with(&cx, |dock, _| dock.category_list_open()));
}

/// Without categories Tab leaves the field as before.
#[gpui::test]
fn without_categories_tab_leaves_the_tag_field(cx: &mut TestAppContext) {
    let fixture = Fixture::library(0);
    let (_window, mut cx, dock) = open(&fixture, cx);
    focus_field(&fixture, &dock, &mut cx);
    assert!(field_focused(&dock, &mut cx));
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    assert!(!field_focused(&dock, &mut cx), "Tab moved the focus on");
    assert_eq!(category(&dock, &cx), None);
}

/// Regression (BUG-05): with 5+ categories including a 50-char category name, the
/// dropdown popover width stays clamped to `CATEGORY_LIST_MAX_WIDTH` instead of
/// expanding across the dock, and selecting it also clamps the trigger button width.
#[gpui::test]
fn a_long_category_name_clamps_the_dropdown_width_and_truncates(cx: &mut TestAppContext) {
    const LONG_NAME: &str = "VeryLongCategoryNameThatShouldClampHorizontally123";
    assert_eq!(LONG_NAME.len(), 50);
    let fixture = Fixture::library(5);
    let categories: Vec<TagCategory> = [
        (10, "group-0"),
        (11, "group-1"),
        (12, "group-2"),
        (13, "group-3"),
        (14, LONG_NAME),
    ]
    .into_iter()
    .enumerate()
    .map(|(position, (id, name))| TagCategory {
        id,
        name: name.to_owned(),
        position: position as i64,
        text_color: None,
        bg_color: None,
    })
    .collect();
    fixture
        .backend
        .on_list_tag_categories(move || Ok(categories.clone()));

    let (_window, mut cx, dock) = open(&fixture, cx);
    let button = cx
        .debug_bounds(bulk_dock::CATEGORY_BUTTON_ID)
        .expect("the list's button");
    cx.simulate_click(button.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.category_list_open()));

    let panel = cx
        .debug_bounds(bulk_dock::PANEL_SELECTOR)
        .expect("the bulk dock panel");
    let list = cx
        .debug_bounds(bulk_dock::CATEGORY_LIST_SELECTOR)
        .expect("the open list");
    assert!(
        f32::from(list.size.width) <= bulk_dock::CATEGORY_LIST_MAX_WIDTH + 0.5,
        "dropdown width must stay clamped to {}px, got {:?}",
        bulk_dock::CATEGORY_LIST_MAX_WIDTH,
        list.size.width
    );
    assert!(
        list.right() <= panel.right() + px(1.0),
        "dropdown must not overflow past the dock's right edge: list={list:?} panel={panel:?}"
    );

    let long_option_id: &'static str = Box::leak(
        bulk_dock::category_option_id(Some(14))
            .to_string()
            .into_boxed_str(),
    );
    let long_option = cx
        .debug_bounds(long_option_id)
        .expect("the 50-char category option");
    assert!(
        f32::from(long_option.size.width) <= f32::from(list.size.width) + 0.5,
        "truncated option button fits inside the clamped popover: option={long_option:?} list={list:?}"
    );

    // Selecting the 50-char category also keeps the trigger button clamped inside the dock.
    cx.simulate_click(long_option.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(category(&dock, &cx), Some(14));
    assert!(!dock.read_with(&cx, |dock, _| dock.category_list_open()));
    let button_after = cx
        .debug_bounds(bulk_dock::CATEGORY_BUTTON_ID)
        .expect("the list's button after choosing the long category");
    assert!(
        f32::from(button_after.size.width) <= bulk_dock::CATEGORY_LIST_MAX_WIDTH + 0.5,
        "trigger button width must also stay clamped, got {:?}",
        button_after.size.width
    );
}
