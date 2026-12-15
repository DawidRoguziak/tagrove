//! The bulk dock (epic E14) in the main window on GPUI's test platform, with the
//! scripted backend and the deterministic executor: the chip and the expanded dock, the
//! counter, a tag added to several assets, the tabs, the group key with the inline order
//! board (keys and drag), the larger order view, and the start states of the three dock
//! scenarios.

use crate::support::{
    asset, bounds, bulk_dock_helpers::dock, bulk_dock_helpers::shown, ctrl, gallery_view, runtime,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::{
    Bounds, Entity, Focusable as _, Modifiers, MouseButton, Pixels, TestAppContext,
    VisualTestContext, WindowHandle,
};
use media_tagger_client::{
    backend::{fake::Call, AssetIdRange, FakeBackend, MediaGroupUpdate},
    bulk::{
        layout::{dock as dock_layout, group as group_layout},
        DockTab,
    },
    exec::{Executor, ManualExecutor},
    gallery::{Interaction, SelectionInput},
    i18n::Language,
    prefs::MemoryPrefsStore,
    runtime::{RuntimeConfig, RuntimeInput},
    text::Selection,
    theme::ThemeName,
};
use media_tagger_core::models::{
    AssetDetails, AssetQueryPageResult, AssetQuerySectionsResult, AssetTagResult,
    BulkFavoriteSummary, BulkMediaGroupSummary, BulkTagMergeSummary, ScanRoot, SetAssetTagsSummary,
    StartAssetQueryResult, TagListPage, TagQueryImpact,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    scenario::start_state,
    ui::text_input::TextInputEvent,
    views::{
        bulk_dock::{self, BulkDock},
        gallery::{self},
        shell::ShellView,
        tag_editor,
    },
    window::{init_application, open_main_window, open_main_window_started, ShellStart},
};

const TOTAL: usize = 7;

/// One group write: the assets with their orders, in the order sent, and the key.
type GroupWrite = (Vec<(i64, Option<f64>)>, Option<String>);

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
}

impl Fixture {
    /// A library of seven synthetic images (ID = index + 1) whose bulk writes reach
    /// every asset they name.
    fn library() -> Self {
        let backend = Arc::new(FakeBackend::new());
        let items = || (0..TOTAL).map(asset).collect::<Vec<_>>();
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
                    items: items(),
                })
            })
            .on_get_asset_query_sections(|_| {
                Ok(AssetQuerySectionsResult::Ready {
                    session_id: 1,
                    total: TOTAL,
                    sections: Vec::new(),
                })
            })
            .on_get_asset_query_id_range(|_, start, end| {
                Ok(AssetIdRange::Ready(
                    (start..=end).map(|index| index as i64 + 1).collect(),
                ))
            })
            .on_list_tags(|_, _, _| {
                Ok(TagListPage {
                    items: Vec::new(),
                    total: 0,
                })
            })
            .on_get_asset_details(|asset_id| {
                Ok(Some(AssetDetails {
                    summary: asset(asset_id as usize - 1),
                    path: format!("/media/asset-{asset_id}.png"),
                    size_bytes: 1,
                    thumb_path: None,
                    tags: vec!["cat".to_owned(), "dog".to_owned()],
                }))
            })
            .on_set_asset_tags(|asset_id, tags, _| {
                Ok(SetAssetTagsSummary {
                    vocabulary_changed: true,
                    query_impact: TagQueryImpact::None,
                    asset_id,
                    changed: true,
                    tags,
                    revision: 2,
                })
            })
            .on_toggle_assets_favorite_bulk(|asset_ids| {
                Ok(BulkFavoriteSummary {
                    processed_asset_ids: asset_ids,
                    is_favorite: true,
                    revision: 2,
                })
            })
            .on_merge_asset_tags_bulk(|asset_ids, tags| {
                Ok(BulkTagMergeSummary {
                    vocabulary_changed: true,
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
                            tags: tags.clone(),
                        })
                        .collect(),
                    revision: 2,
                })
            })
            .on_set_assets_media_group_bulk(|updates, media_group_key| {
                Ok(BulkMediaGroupSummary {
                    processed_asset_ids: updates.iter().map(|update| update.asset_id).collect(),
                    processed_assets: updates.len(),
                    updated_assets: updates.len(),
                    media_group_key,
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

    /// The group writes sent since the last call: the updates in order, and the key.
    fn take_group_writes(&self) -> Vec<GroupWrite> {
        self.backend
            .take_calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::SetAssetsMediaGroupBulk {
                    updates,
                    media_group_key,
                } => Some((
                    updates
                        .into_iter()
                        .map(
                            |MediaGroupUpdate {
                                 asset_id,
                                 media_group_order,
                             }| { (asset_id, media_group_order) },
                        )
                        .collect(),
                    media_group_key,
                )),
                _ => None,
            })
            .collect()
    }
}

/// Runs the backend calls and lets the replies reach the UI thread without advancing
/// the animation clock (used by transition tests that inspect mid-flight frames).
fn settle_instant(fixture: &Fixture, cx: &mut VisualTestContext) {
    for _ in 0..4 {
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

/// Runs the backend calls, lets replies reach the UI thread, and advances past any
/// dock size transition (`150ms`) so settled layout assertions see the final geometry.
fn settle(fixture: &Fixture, cx: &mut VisualTestContext) {
    settle_instant(fixture, cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(160));
    settle_instant(fixture, cx);
}

fn open(
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, fixture.parts(), cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    (window, cx)
}

fn click(selector: &'static str, fixture: &Fixture, cx: &mut VisualTestContext) {
    let at = shown(selector, cx).center();
    cx.simulate_click(at, Modifiers::none());
    settle(fixture, cx);
}

/// Selection mode on and the tiles at `indexes` selected with Ctrl-clicks.
fn select(indexes: &[usize], fixture: &Fixture, cx: &mut VisualTestContext) {
    click(gallery::BULK_TOGGLE_ID, fixture, cx);
    for index in indexes {
        let tile = bounds(gallery::tile_selector(*index), cx).expect("the tile is drawn");
        cx.simulate_click(tile.center(), ctrl());
        settle(fixture, cx);
    }
}

fn selected(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Vec<i64> {
    runtime(window, cx).read_with(cx, |runtime, _| runtime.model().selection().ids().to_vec())
}

fn inline_tile(asset_id: i64, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    bounds(bulk_dock::tile_selector(false, asset_id), cx)
}

#[gpui::test]
fn the_dock_is_a_chip_until_something_is_selected_and_its_counter_clears(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    assert!(cx.debug_bounds(bulk_dock::PANEL_SELECTOR).is_none());

    click(gallery::BULK_TOGGLE_ID, &fixture, &mut cx);
    let chip = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    let viewport = shown(gallery::VIEWPORT_SELECTOR, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_some());
    assert!(cx.debug_bounds(bulk_dock::HEADER_SELECTOR).is_none());
    assert_eq!(f32::from(chip.size.height), dock_layout::CHIP_HEIGHT + 2.0);
    // Bottom centre of the gallery's viewport.
    assert_eq!(
        viewport.bottom() - chip.bottom(),
        gpui::px(dock_layout::MARGIN)
    );
    assert!((f32::from(chip.center().x) - f32::from(viewport.center().x)).abs() <= 1.0);

    let tile = bounds(gallery::tile_selector(0), &mut cx).expect("a tile");
    cx.simulate_click(tile.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    let panel = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_none());
    assert!(cx.debug_bounds(bulk_dock::HEADER_SELECTOR).is_some());
    assert!(cx.debug_bounds(bulk_dock::TAGS_PANEL_SELECTOR).is_some());
    assert_eq!(
        f32::from(panel.size.width),
        dock_layout::expanded_width(f32::from(viewport.size.width))
    );
    assert_eq!(selected(&window, &cx), [1]);

    click(bulk_dock::CLEAR_ID, &fixture, &mut cx);
    assert!(selected(&window, &cx).is_empty());
    assert!(cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_some());
    // Selection mode stays on.
    assert!(
        runtime(&window, &cx).read_with(&cx, |runtime, _| runtime.model().selection().enabled())
    );

    // Off: the dock goes with the mode.
    click(gallery::BULK_TOGGLE_ID, &fixture, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::PANEL_SELECTOR).is_none());
}

/// The counter clears the selection and the dock collapses to the chip, where the
/// focused counter is no longer drawn: the focus goes to the gallery's grid, so the
/// gallery's keys keep working.
#[gpui::test]
fn clearing_the_selection_from_the_focused_counter_gives_the_focus_to_the_grid(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    cx.update(|window, _| window.activate_window());
    select(&[0, 1], &fixture, &mut cx);
    let dock = dock(&window, &cx);

    click(bulk_dock::CLEAR_ID, &fixture, &mut cx);
    assert!(selected(&window, &cx).is_empty());
    assert!(cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_some());
    assert!(!cx.update(|window, cx| dock.read(cx).contains_focused(window, cx)));
    let grid = gallery_view(&window, &cx).read_with(&cx, |gallery, _| gallery.grid_focus().clone());
    assert!(
        cx.update(|window, _| grid.is_focused(window)),
        "the focus left the collapsed dock for the grid"
    );
}

#[gpui::test]
fn a_press_on_the_dock_is_none_on_the_grid_beneath_it(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    select(&[0, 1], &fixture, &mut cx);
    let before = selected(&window, &cx);

    let header = shown(bulk_dock::HEADER_SELECTOR, &mut cx);
    let panel = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    // The dock's own padding, left of the header row.
    let blank = gpui::point(panel.left() + gpui::px(4.), header.center().y);
    cx.simulate_click(blank, Modifiers::none());
    settle(&fixture, &mut cx);

    assert_eq!(selected(&window, &cx), before);
}

/// `BulkDock.tsx` keeps no press from its default: in the webview a press on a part of
/// the dock that cannot be focused takes the focus out of the dock's field and gives it
/// to the body, where the gallery's keys go on working (its listeners on the window
/// accept the body). Here the gallery's grid stands for the body: the window's root is
/// outside the gallery's key context. A press on the field itself keeps the field, and
/// the press never touches the selection beneath the dock.
#[gpui::test]
fn a_press_on_blank_space_of_the_dock_takes_the_focus_out_of_its_field(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    select(&[0, 1], &fixture, &mut cx);
    let before = selected(&window, &cx);
    let dock = dock(&window, &cx);
    let editor = dock.read_with(&cx, |dock, _| dock.editor().clone());
    let in_field = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| editor.focus_handle(cx).is_focused(window))
    };
    let grid = gallery_view(&window, &cx).read_with(&cx, |gallery, _| gallery.grid_focus().clone());
    let at_grid = |cx: &mut VisualTestContext| cx.update(|window, _| grid.is_focused(window));
    let blank = |cx: &mut VisualTestContext| {
        let header = shown(bulk_dock::HEADER_SELECTOR, cx);
        let panel = shown(bulk_dock::PANEL_SELECTOR, cx);
        // The dock's own padding, left of the header row.
        gpui::point(panel.left() + gpui::px(4.), header.center().y)
    };

    // The tag field.
    let field = shown(tag_editor::INPUT_SELECTOR, &mut cx);
    cx.simulate_click(field.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(in_field(&mut cx));
    cx.simulate_click(field.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(in_field(&mut cx), "a press on the field keeps it");

    let point = blank(&mut cx);
    cx.simulate_click(point, Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(!in_field(&mut cx), "the field lost the focus");
    assert!(at_grid(&mut cx), "the focus is on the gallery's grid");
    // What is typed now goes into no field.
    cx.simulate_input("x");
    settle(&fixture, &mut cx);
    assert_eq!(
        editor.read_with(&cx, |editor, cx| editor.draft(cx).to_owned()),
        ""
    );
    assert_eq!(selected(&window, &cx), before);
    // Ctrl+A is the gallery's again, as with the focus on the body in the webview
    // (`createGridHandlers.ts`).
    let all: Vec<i64> = (1..=TOTAL as i64).collect();
    cx.simulate_keystrokes("ctrl-a");
    settle(&fixture, &mut cx);
    assert_eq!(selected(&window, &cx), all, "Ctrl+A selected every result");

    // A plain field: the group key.
    click(DockTab::Group.test_id(), &fixture, &mut cx);
    let key_bounds = shown(bulk_dock::GROUP_KEY_SELECTOR, &mut cx);
    cx.simulate_click(key_bounds.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    let key = dock.read_with(&cx, |dock, _| dock.group_key_input().clone());
    assert!(cx.update(|window, cx| key.focus_handle(cx).is_focused(window)));
    let point = blank(&mut cx);
    cx.simulate_click(point, Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(!cx.update(|window, cx| key.focus_handle(cx).is_focused(window)));
    assert!(at_grid(&mut cx));
    assert_eq!(selected(&window, &cx), all);
    assert!(cx.debug_bounds(bulk_dock::PANEL_SELECTOR).is_some());
}

/// The scroll keys after such a press: in the webview the focus is on the body, which
/// the gallery's `keydown` listener on the window accepts (`createVirtualGrid.ts`), so
/// End and Home scroll the grid. With the focus in the dock's field they are the
/// field's.
#[gpui::test]
fn the_scroll_keys_are_the_grid_s_again_after_a_press_on_blank_space_of_the_dock(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    // A window narrow & low enough for the seven tiles to wrap and scroll.
    cx.simulate_resize(gpui::size(gpui::px(700.), gpui::px(420.)));
    settle(&fixture, &mut cx);
    let gallery = gallery_view(&window, &cx);
    let scroll = |cx: &VisualTestContext| {
        gallery.read_with(cx, |gallery, _| {
            (gallery.grid().offset(), gallery.grid().max_offset())
        })
    };
    let (start, max) = scroll(&cx);
    assert!(max > start, "the grid scrolls");
    select(&[0, 1], &fixture, &mut cx);

    let field = shown(tag_editor::INPUT_SELECTOR, &mut cx);
    cx.simulate_click(field.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    cx.simulate_keystrokes("end");
    settle(&fixture, &mut cx);
    assert_eq!(
        scroll(&cx).0,
        start,
        "End in the dock's field is the field's"
    );

    let header = shown(bulk_dock::HEADER_SELECTOR, &mut cx);
    let panel = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    // The dock's own padding, left of the header row.
    let blank = gpui::point(panel.left() + gpui::px(4.), header.center().y);
    cx.simulate_click(blank, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(scroll(&cx).0, start, "the press scrolled nothing");

    cx.simulate_keystrokes("end");
    settle(&fixture, &mut cx);
    let (offset, max) = scroll(&cx);
    assert!(offset > start, "End scrolled the grid");
    assert_eq!(offset, max, "to its end");
    cx.simulate_keystrokes("home");
    settle(&fixture, &mut cx);
    assert_eq!(scroll(&cx).0, start, "Home scrolled it back");
    assert_eq!(selected(&window, &cx), [1, 2]);
}

#[gpui::test]
fn a_tag_for_several_assets_is_merged_shown_without_removal_and_the_field_gets_the_focus_back(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    select(&[0, 1, 2], &fixture, &mut cx);
    fixture.backend.take_calls();

    let field = shown(tag_editor::INPUT_SELECTOR, &mut cx);
    cx.simulate_click(field.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    cx.simulate_input(" Holiday ");
    cx.simulate_keystrokes("enter");
    settle(&fixture, &mut cx);

    let merges: Vec<_> = fixture
        .backend
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::MergeAssetTagsBulk { asset_ids, tags } => Some((asset_ids, tags)),
            _ => None,
        })
        .collect();
    assert_eq!(merges, [(vec![1, 2, 3], vec!["holiday".to_owned()])]);
    let dock = dock(&window, &cx);
    let editor = dock.read_with(&cx, |dock, _| dock.editor().clone());
    assert_eq!(
        editor.read_with(&cx, |editor, _| editor.props().tags.clone()),
        ["holiday"]
    );
    assert!(bounds(tag_editor::chip_selector(0), &mut cx).is_some());
    assert!(
        bounds(tag_editor::remove_selector(0), &mut cx).is_none(),
        "several assets: add-only"
    );
    assert_eq!(
        editor.read_with(&cx, |editor, cx| editor.draft(cx).to_owned()),
        ""
    );
    assert!(
        cx.update(|window, cx| editor.focus_handle(cx).is_focused(window)),
        "the field has the focus again"
    );

    // An invalid draft stays and is explained; nothing is sent.
    cx.simulate_input("two words");
    cx.simulate_keystrokes("enter");
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::TAG_INVALID_SELECTOR).is_some());
    assert_eq!(
        editor.read_with(&cx, |editor, cx| editor.draft(cx).to_owned()),
        "two words"
    );
    assert!(fixture
        .backend
        .take_calls()
        .iter()
        .all(|call| !matches!(call, Call::MergeAssetTagsBulk { .. })));
}

#[gpui::test]
fn one_selected_asset_shows_its_tags_with_removal_and_the_heart_toggles_favorites(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    select(&[1], &fixture, &mut cx);
    let dock = dock(&window, &cx);
    let editor = dock.read_with(&cx, |dock, _| dock.editor().clone());
    assert_eq!(
        editor.read_with(&cx, |editor, _| editor.props().tags.clone()),
        ["cat", "dog"],
        "the complete tag list of the one asset"
    );
    assert!(!editor.read_with(&cx, |editor, _| editor.editing_disabled()));

    // A chip's remove button writes the list without that tag.
    fixture.backend.take_calls();
    let remove = bounds(tag_editor::remove_selector(0), &mut cx).expect("a remove button");
    cx.simulate_click(remove.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    let writes: Vec<_> = fixture
        .backend
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::SetAssetTags { asset_id, tags, .. } => Some((asset_id, tags)),
            _ => None,
        })
        .collect();
    assert_eq!(writes, [(2, vec!["dog".to_owned()])]);
    assert_eq!(
        editor.read_with(&cx, |editor, _| editor.props().tags.clone()),
        ["dog"],
        "the backend's canonical list"
    );

    // The heart toggles the favorite of the selection and is filled afterwards.
    click(bulk_dock::FAVORITE_ID, &fixture, &mut cx);
    let toggles: Vec<_> = fixture
        .backend
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::ToggleAssetsFavoriteBulk { asset_ids } => Some(asset_ids),
            _ => None,
        })
        .collect();
    assert_eq!(toggles, [vec![2]]);
    assert!(runtime(&window, &cx).read_with(&cx, |runtime, _| runtime
        .model()
        .bulk()
        .all_selected_favorites()));
}

/// tag-editor (T-TAG-10): the dock's tag editor with 24 chips and a long wrapped tag
/// keeps its focused field in view inside the frame's 144 px at 1100 and at 600 px in
/// the light theme, and a tag typed and entered is written and keeps the field in view.
#[gpui::test]
fn a_dock_editor_with_many_chips_keeps_its_focused_field_in_view_at_1100_and_600(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let mut tags: Vec<String> = (0..24)
        .map(|index| format!("synthetic-tag-{index:02}"))
        .collect();
    tags.push(format!("long-{}", "x".repeat(150)));
    let stored = tags.clone();
    fixture.backend.on_get_asset_details(move |asset_id| {
        Ok(Some(AssetDetails {
            summary: asset(asset_id as usize - 1),
            path: format!("/media/asset-{asset_id}.png"),
            size_bytes: 1,
            thumb_path: None,
            tags: stored.clone(),
        }))
    });
    let (window, mut cx) = open(&fixture, cx);
    runtime(&window, &cx).update(&mut cx, |runtime, cx| {
        runtime.send(RuntimeInput::SetTheme(ThemeName::Light), cx)
    });
    settle(&fixture, &mut cx);
    select(&[0], &fixture, &mut cx);
    let editor = dock(&window, &cx).read_with(&cx, |dock, _| dock.editor().clone());
    assert_eq!(
        editor.read_with(&cx, |editor, _| editor.props().tags.len()),
        25
    );

    for width in [1100.0_f32, 600.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(900.0)));
        settle(&fixture, &mut cx);
        // The field of a long list lies below the frame's fold until it has the focus.
        cx.update(|window, cx| window.blur(cx));
        settle(&fixture, &mut cx);
        cx.update(|window, cx| {
            let handle = editor.focus_handle(cx);
            window.focus(&handle, cx)
        });
        settle(&fixture, &mut cx);
        assert!(
            cx.update(|window, cx| editor.focus_handle(cx).is_focused(window)),
            "{width}: the field has the focus"
        );
        let in_view = |cx: &mut VisualTestContext| {
            let frame = shown("bulk-tag-list", cx);
            let input = shown(tag_editor::INPUT_SELECTOR, cx);
            assert!(
                input.top() >= frame.top() - gpui::px(1.0)
                    && input.bottom() <= frame.bottom() + gpui::px(1.0),
                "{width}: the field {input:?} lies in the frame {frame:?}"
            );
            assert!(
                input.left() >= frame.left() - gpui::px(1.0)
                    && input.right() <= frame.right() + gpui::px(1.0),
                "{width}: the field is inside the frame's width"
            );
            frame
        };
        let frame = in_view(&mut cx);
        assert!(
            frame.size.height <= gpui::px(145.0),
            "{width}: the frame is at most 144 px high: {frame:?}"
        );
        let viewport = cx.update(|window, _| window.viewport_size());
        assert!(
            frame.right() <= viewport.width,
            "{width}: no horizontal overflow"
        );
        let mut wrapped = false;
        for index in 0..25 {
            let chip = bounds(tag_editor::chip_selector(index), &mut cx);
            if let Some(chip) = chip {
                assert!(
                    chip.left() >= frame.left() - gpui::px(1.0)
                        && chip.right() <= frame.right() + gpui::px(1.0),
                    "{width}: chip {index} {chip:?} stays inside the frame {frame:?}"
                );
                wrapped |= chip.size.height > gpui::px(40.0);
            }
        }
        assert!(wrapped, "{width}: the long tag wraps to more than 40 px");

        let before = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
        let added = format!("added-bulk-light-{}", width as u32);
        fixture.backend.take_calls();
        cx.simulate_input(&added);
        cx.simulate_keystrokes("enter");
        settle(&fixture, &mut cx);
        let writes: Vec<_> = fixture
            .backend
            .take_calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::SetAssetTags { tags, .. } => Some(tags),
                _ => None,
            })
            .collect();
        assert_eq!(writes.len(), 1, "{width}: one write");
        assert!(writes[0].contains(&added), "{width}: {:?}", writes[0]);
        in_view(&mut cx);
        assert!(
            cx.update(|window, cx| editor.focus_handle(cx).is_focused(window)),
            "{width}: the field keeps the focus after Enter"
        );
        let after = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
        assert_eq!(
            after.top(),
            before.top(),
            "{width}: typing and Enter moved the dock"
        );
    }
}

/// `TagEditor.tsx` revealed its field from a `ResizeObserver` as well: a field that
/// keeps the focus while the window narrows (the chips wrap to more rows) stays in view
/// without being focused again.
#[gpui::test]
fn a_focused_dock_field_stays_in_view_when_the_window_narrows(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let mut tags: Vec<String> = (0..24)
        .map(|index| format!("synthetic-tag-{index:02}"))
        .collect();
    tags.push(format!("long-{}", "x".repeat(150)));
    fixture.backend.on_get_asset_details(move |asset_id| {
        Ok(Some(AssetDetails {
            summary: asset(asset_id as usize - 1),
            path: format!("/media/asset-{asset_id}.png"),
            size_bytes: 1,
            thumb_path: None,
            tags: tags.clone(),
        }))
    });
    let (window, mut cx) = open(&fixture, cx);
    cx.simulate_resize(gpui::size(gpui::px(1400.0), gpui::px(900.0)));
    settle(&fixture, &mut cx);
    select(&[0], &fixture, &mut cx);
    let editor = dock(&window, &cx).read_with(&cx, |dock, _| dock.editor().clone());
    cx.update(|window, cx| editor.update(cx, |editor, cx| editor.focus(window, cx)));
    settle(&fixture, &mut cx);

    for width in [1400.0_f32, 1000.0, 700.0, 600.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(900.0)));
        settle(&fixture, &mut cx);
        assert!(
            cx.update(|window, cx| editor.focus_handle(cx).is_focused(window)),
            "{width}: the field keeps the focus"
        );
        let frame = shown("bulk-tag-list", &mut cx);
        let input = shown(tag_editor::INPUT_SELECTOR, &mut cx);
        assert!(
            input.top() >= frame.top() - gpui::px(1.0)
                && input.bottom() <= frame.bottom() + gpui::px(1.0),
            "{width}: the field {input:?} lies in the frame {frame:?}"
        );
    }
}

#[gpui::test]
fn the_tabs_follow_clicks_and_keys_and_the_group_tab_is_tall(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    select(&[0, 1], &fixture, &mut cx);
    let compact = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    let viewport = shown(gallery::VIEWPORT_SELECTOR, &mut cx);

    click(DockTab::Group.test_id(), &fixture, &mut cx);
    let group_empty = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::GROUP_PANEL_SELECTOR).is_some());
    assert!(cx.debug_bounds(bulk_dock::TAGS_PANEL_SELECTOR).is_none());
    let tall_cap = dock_layout::tall_height(f32::from(viewport.size.height));
    assert!(
        f32::from(group_empty.size.height) < tall_cap - 100.0,
        "Group & order stays compact when groupKey is empty (height={:?}, cap={tall_cap})",
        group_empty.size.height
    );
    assert_eq!(group_empty.bottom(), compact.bottom());

    // Entering a group key exposes the 1-row inline order board and grows to fit content
    // without forcing the full 72% tall cap.
    click(bulk_dock::GENERATE_KEY_ID, &fixture, &mut cx);
    let group_one_row = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert!(
        group_one_row.size.height > group_empty.size.height
            && f32::from(group_one_row.size.height) < tall_cap,
        "1-row inline board fits content dynamically: empty={:?} one_row={:?} cap={tall_cap}",
        group_empty.size.height,
        group_one_row.size.height
    );
    assert_eq!(group_one_row.bottom(), compact.bottom());

    // Return focus to the Group tab button for keyboard tablist checks.
    click(DockTab::Group.test_id(), &fixture, &mut cx);

    // Arrow left wraps to Tags and moves the focus with the selection.
    let grid_top = |cx: &VisualTestContext| {
        gallery_view(&window, cx).read_with(cx, |gallery, _| gallery.grid().offset())
    };
    let scrolled_to = grid_top(&cx);
    let dock = dock(&window, &cx);
    cx.simulate_keystrokes("left");
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tab()),
        DockTab::Tags
    );
    assert!(cx.update(|window, cx| dock.read(cx).tab_focus(DockTab::Tags).is_focused(window)));
    cx.simulate_keystrokes("end");
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tab()),
        DockTab::Group
    );
    assert!(cx.update(|window, cx| dock.read(cx).tab_focus(DockTab::Group).is_focused(window)));
    cx.simulate_keystrokes("home");
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tab()),
        DockTab::Tags
    );

    // The keys of the tablist scrolled nothing beneath.
    assert_eq!(grid_top(&cx), scrolled_to);

    // Clearing the selection returns to the Tags tab.
    click(DockTab::Group.test_id(), &fixture, &mut cx);
    click(bulk_dock::CLEAR_ID, &fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tab()),
        DockTab::Tags
    );
}

/// Three tiles selected, the group tab open and `trip` typed as the key.
fn group_tab_with_key(
    fixture: &Fixture,
    window: &WindowHandle<ShellView>,
    cx: &mut VisualTestContext,
) -> Entity<BulkDock> {
    select(&[0, 1, 2], fixture, cx);
    click(DockTab::Group.test_id(), fixture, cx);
    assert!(
        cx.debug_bounds(bulk_dock::ORDER_PANEL_SELECTOR).is_none(),
        "no ordering before a group key is set"
    );
    let key = shown(bulk_dock::GROUP_KEY_SELECTOR, cx);
    cx.simulate_click(key.center(), Modifiers::none());
    settle(fixture, cx);
    cx.simulate_input("trip");
    settle(fixture, cx);
    dock(window, cx)
}

#[gpui::test]
fn a_group_key_shows_the_inline_board_and_a_grip_moves_its_tile_with_the_arrow_keys(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    let dock = group_tab_with_key(&fixture, &window, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::ORDER_PANEL_SELECTOR).is_some());
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [1, 2, 3]
    );
    let first = inline_tile(1, &mut cx).expect("the first tile");
    let second = inline_tile(2, &mut cx).expect("the second tile");
    assert!(first.right() < second.left() && first.top() == second.top());
    // As tall as the Solid tile: the preview (0.66 of the width, rounded), the 44px
    // caption with its line inside, and the 1px border above and below.
    assert_eq!(
        f32::from(first.size.height),
        (f32::from(first.size.width) * 0.66).round() + 46.0
    );

    // The grip of the first tile: arrow right moves it behind the second and the grip
    // keeps the focus.
    let grip = dock
        .read_with(&cx, |dock, _| dock.handle_focus(false, 1).cloned())
        .expect("the grip of the first tile");
    cx.update(|window, cx| window.focus(&grip, cx));
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [2, 1, 3]
    );
    assert!(cx.update(|window, _| grip.is_focused(window)));
    assert_eq!(
        inline_tile(1, &mut cx).expect("moved").origin,
        second.origin
    );
    // At the edge of the order a key moves nothing.
    cx.simulate_keystrokes("right right");
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [2, 3, 1]
    );
    assert!(cx.update(|window, _| grip.is_focused(window)));

    // Apply sends the inline order with orders 1..n.
    fixture.backend.take_calls();
    click(bulk_dock::APPLY_GROUP_ID, &fixture, &mut cx);
    assert_eq!(
        fixture.take_group_writes(),
        [(
            vec![(2, Some(1.0)), (3, Some(2.0)), (1, Some(3.0))],
            Some("trip".to_owned())
        )]
    );
}

#[gpui::test]
fn a_grip_is_kept_while_its_asset_is_ordered_and_goes_when_the_asset_leaves_the_order(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    let dock = group_tab_with_key(&fixture, &window, &mut cx);
    let grip = |asset_id: i64, cx: &VisualTestContext| {
        dock.read_with(cx, |dock, _| dock.handle_focus(false, asset_id).cloned())
    };
    let first = grip(1, &cx).expect("the grip of the first tile");
    assert!(grip(3, &cx).is_some());

    // Frames that change nothing, and a new order of the same assets, keep the grips.
    settle(&fixture, &mut cx);
    assert!(grip(1, &cx).as_ref() == Some(&first));
    cx.update(|window, cx| window.focus(&first, cx));
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [2, 1, 3]
    );
    assert!(grip(1, &cx).as_ref() == Some(&first));
    assert!(grip(3, &cx).is_some());

    // The third asset leaves the selection, and so the order the board shows once a
    // key is typed again: its grip goes, the others are the ones they were.
    let tile = bounds(gallery::tile_selector(2), &mut cx).expect("the tile is drawn");
    cx.simulate_click(
        gpui::point(tile.center().x, tile.top() + gpui::px(20.0)),
        ctrl(),
    );
    settle(&fixture, &mut cx);
    assert_eq!(selected(&window, &cx), [1, 2]);
    let key = shown(bulk_dock::GROUP_KEY_SELECTOR, &mut cx);
    cx.simulate_click(key.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    cx.simulate_input("trip");
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [1, 2]
    );
    assert!(inline_tile(1, &mut cx).is_some() && inline_tile(3, &mut cx).is_none());
    assert!(grip(1, &cx).as_ref() == Some(&first));
    assert!(grip(2, &cx).is_some());
    assert!(grip(3, &cx).is_none());
}

#[gpui::test]
fn a_tile_dragged_onto_another_takes_its_place(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    let dock = group_tab_with_key(&fixture, &window, &mut cx);
    let first = inline_tile(1, &mut cx).expect("the first tile");
    let third = inline_tile(3, &mut cx).expect("the third tile");

    cx.simulate_mouse_down(first.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(third.center(), MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(
        bounds(bulk_dock::insertion_line_selector(false), &mut cx).is_some(),
        "the insertion line shows where the tile lands"
    );
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [1, 2, 3],
        "nothing moves before the drop"
    );
    cx.simulate_mouse_up(third.center(), MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);

    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [2, 3, 1]
    );
    assert!(bounds(bulk_dock::insertion_line_selector(false), &mut cx).is_none());
    // The selection beneath the dock is what it was.
    assert_eq!(selected(&window, &cx), [1, 2, 3]);
}

#[gpui::test]
fn the_larger_view_starts_from_the_inline_draft_replaces_the_inline_board_and_saves_its_order(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    let dock = group_tab_with_key(&fixture, &window, &mut cx);
    let grip = dock
        .read_with(&cx, |dock, _| dock.handle_focus(false, 1).cloned())
        .expect("the grip of the first tile");
    cx.update(|window, cx| window.focus(&grip, cx));
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);

    click(bulk_dock::OPEN_ORDER_MODAL_ID, &fixture, &mut cx);
    let modal = dock.read_with(&cx, |dock, _| dock.order_modal().clone());
    assert!(modal.read_with(&cx, |modal, _| modal.is_open()));
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().modal_order().to_vec()),
        [2, 1, 3]
    );
    assert!(inline_tile(1, &mut cx).is_none(), "never both boards");
    assert!(bounds(bulk_dock::tile_selector(true, 1), &mut cx).is_some());

    // A change in the larger view stays there; Cancel drops it.
    let larger_grip = dock
        .read_with(&cx, |dock, _| dock.handle_focus(true, 3).cloned())
        .expect("a grip in the larger view");
    cx.update(|window, cx| window.focus(&larger_grip, cx));
    cx.simulate_keystrokes("left");
    settle(&fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().modal_order().to_vec()),
        [2, 3, 1]
    );
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [2, 1, 3]
    );
    click(bulk_dock::ORDER_MODAL_CANCEL_ID, &fixture, &mut cx);
    assert!(!modal.read_with(&cx, |modal, _| modal.is_open()));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    settle(&fixture, &mut cx);
    assert!(
        inline_tile(1, &mut cx).is_some(),
        "the inline board is back"
    );

    // Opened again it starts from the inline draft, and Save writes exactly its order.
    click(bulk_dock::OPEN_ORDER_MODAL_ID, &fixture, &mut cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().modal_order().to_vec()),
        [2, 1, 3]
    );
    let larger_grip = dock
        .read_with(&cx, |dock, _| dock.handle_focus(true, 3).cloned())
        .expect("a grip in the larger view");
    cx.update(|window, cx| window.focus(&larger_grip, cx));
    cx.simulate_keystrokes("left left");
    settle(&fixture, &mut cx);
    fixture.backend.take_calls();
    click(bulk_dock::ORDER_MODAL_SAVE_ID, &fixture, &mut cx);
    assert_eq!(
        fixture.take_group_writes(),
        [(
            vec![(3, Some(1.0)), (2, Some(2.0)), (1, Some(3.0))],
            Some("trip".to_owned())
        )]
    );
    assert!(
        !modal.read_with(&cx, |modal, _| modal.is_open()),
        "saved: closed"
    );
    // The model's order is the saved one, and the inline draft restarts from it.
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().inline_order().to_vec()),
        [3, 2, 1]
    );
}

/// `BulkDock.tsx`: the key row is `grid-cols-[minmax(0,1fr)_40px_auto]` with `gap-2`. The
/// "Generate UUID" button (36 pixels) sits at the start of its 40-pixel track, so Apply
/// starts 48 pixels after the button's left edge and ends at the panel's right edge.
#[gpui::test]
fn the_group_key_row_keeps_a_fixed_track_for_the_generate_button(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (_window, mut cx) = open(&fixture, cx);
    select(&[0, 1], &fixture, &mut cx);
    click(DockTab::Group.test_id(), &fixture, &mut cx);

    let panel = shown(bulk_dock::GROUP_PANEL_SELECTOR, &mut cx);
    let key = shown(bulk_dock::GROUP_KEY_SELECTOR, &mut cx);
    let generate = shown(bulk_dock::GENERATE_KEY_ID, &mut cx);
    let apply = shown(bulk_dock::APPLY_GROUP_ID, &mut cx);
    let near = |left: Pixels, right: f32, what: &str| {
        assert!(
            (f32::from(left) - right).abs() < 0.01,
            "{what}: {left:?}, expected {right}"
        );
    };
    // With ungrouped items and an empty key, Generate renders as a prominent labeled button.
    near(
        key.left(),
        f32::from(panel.left()),
        "the field starts the row",
    );
    near(
        generate.left() - key.right(),
        group_layout::ROW_GAP,
        "the gap after the field",
    );
    assert!(
        f32::from(generate.size.width) > group_layout::KEY_BUTTON_TRACK,
        "prominent Generate button should be wider than the compact 32px icon track: {generate:?}"
    );
    near(
        apply.left() - generate.right(),
        group_layout::ROW_GAP,
        "the gap before Apply",
    );
    near(
        apply.right(),
        f32::from(panel.right()),
        "Apply ends the row",
    );
    near(
        key.size.height,
        group_layout::INPUT_HEIGHT,
        "the field's height",
    );
    near(key.center().y, f32::from(generate.center().y), "centred");
    near(apply.center().y, f32::from(generate.center().y), "centred");

    // Once a group key is generated, Generate compacts into the fixed 32px track so the
    // UUID input keeps full width.
    click(bulk_dock::GENERATE_KEY_ID, &fixture, &mut cx);
    let key = shown(bulk_dock::GROUP_KEY_SELECTOR, &mut cx);
    let generate = shown(bulk_dock::GENERATE_KEY_ID, &mut cx);
    let apply = shown(bulk_dock::APPLY_GROUP_ID, &mut cx);
    near(
        generate.size.width,
        group_layout::KEY_BUTTON_TRACK,
        "the compact button's width",
    );
    near(
        apply.left() - generate.left(),
        group_layout::KEY_BUTTON_TRACK + group_layout::ROW_GAP,
        "the button's track and the gap after it",
    );
    near(key.center().y, f32::from(generate.center().y), "centred");
    near(apply.center().y, f32::from(generate.center().y), "centred");
}

fn vocabulary(fixture: &Fixture, tags: &'static [&'static str]) {
    fixture.backend.on_list_tags(move |_, _, _| {
        Ok(TagListPage::of_names(
            tags.iter().copied(),
            tags.len() as i64,
        ))
    });
}

fn selection_mode(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> bool {
    runtime(window, cx).read_with(cx, |runtime, _| runtime.model().selection().enabled())
}

/// Escape with the focus in the dock's tag field, as in the Solid interface: the
/// combobox takes the key only while its list shows items (`SearchTagator.tsx` closes
/// the list and stops the event); any other Escape reaches the layer stack, whose top
/// layer in selection mode is the gallery's (`createGridHandlers.ts`, `onEscape:
/// clearSelection`): the selection is cleared and selection mode stays on.
#[gpui::test]
fn escape_in_the_tag_field_closes_its_suggestions_first_and_then_clears_the_selection(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    vocabulary(&fixture, &["travel", "train"]);
    let (window, mut cx) = open(&fixture, cx);
    select(&[0, 1], &fixture, &mut cx);
    let editor = dock(&window, &cx).read_with(&cx, |dock, _| dock.editor().clone());

    let field = shown(tag_editor::INPUT_SELECTOR, &mut cx);
    cx.simulate_click(field.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    cx.simulate_input("tra");
    settle(&fixture, &mut cx);
    assert!(editor.read_with(&cx, |editor, _| editor.combobox().popup()));
    assert!(cx.debug_bounds(tag_editor::LIST_SELECTOR).is_some());

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!editor.read_with(&cx, |editor, _| editor.combobox().popup()));
    assert!(cx.debug_bounds(tag_editor::LIST_SELECTOR).is_none());
    assert_eq!(selected(&window, &cx), [1, 2], "the list took the key");
    assert!(cx.update(|window, cx| editor.focus_handle(cx).is_focused(window)));
    assert_eq!(
        editor.read_with(&cx, |editor, cx| editor.draft(cx).to_owned()),
        "tra"
    );

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(
        selected(&window, &cx).is_empty(),
        "the selection is cleared"
    );
    assert!(selection_mode(&window, &cx), "selection mode stays on");
    assert!(cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_some());
}

/// The group key field is a plain input in the Solid dock: its Escape goes straight to
/// the layer stack and clears the selection.
#[gpui::test]
fn escape_in_the_group_key_field_clears_the_selection_and_keeps_selection_mode(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    let dock = group_tab_with_key(&fixture, &window, &mut cx);
    let key = dock.read_with(&cx, |dock, _| dock.group_key_input().clone());
    assert!(cx.update(|window, cx| key.focus_handle(cx).is_focused(window)));
    assert_eq!(selected(&window, &cx), [1, 2, 3]);

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(
        selected(&window, &cx).is_empty(),
        "the selection is cleared"
    );
    assert!(selection_mode(&window, &cx), "selection mode stays on");
    assert!(cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_some());
    assert!(fixture.take_group_writes().is_empty());
}

/// `BulkDock::apply` runs on every publish of the runtime and hands the group key
/// field its text and its disabled state again. Values that did not change leave the
/// field alone: its caret, its selection and the focus stay, and it reports nothing.
#[gpui::test]
fn a_publish_of_the_runtime_leaves_the_group_key_field_as_the_user_left_it(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    let dock = group_tab_with_key(&fixture, &window, &mut cx);
    let key = dock.read_with(&cx, |dock, _| dock.group_key_input().clone());
    cx.simulate_keystrokes("left shift-left shift-left");
    settle(&fixture, &mut cx);
    let state = |cx: &mut VisualTestContext| {
        let (text, selection, disabled) = key.read_with(cx, |key, _| {
            (key.text().to_owned(), key.selection(), key.is_disabled())
        });
        let focused = cx.update(|window, cx| key.focus_handle(cx).is_focused(window));
        (text, selection, disabled, focused)
    };
    let before = state(&mut cx);
    assert_eq!(
        before,
        (
            "trip".to_owned(),
            Selection { anchor: 3, head: 1 },
            false,
            true
        )
    );

    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = events.clone();
    let subscription = cx.update(|_, cx| {
        cx.subscribe(&key, move |_, event: &TextInputEvent, _| {
            seen.borrow_mut().push(*event);
        })
    });
    let runtime = runtime(&window, &cx);
    for _ in 0..3 {
        // An input that changes nothing the dock shows, and a bare publish.
        runtime.update(&mut cx, |runtime, cx| {
            runtime.send(
                RuntimeInput::Selection(SelectionInput::Interact(Interaction::RectangleCancel)),
                cx,
            );
        });
        settle(&fixture, &mut cx);
        runtime.update(&mut cx, |_, cx| cx.notify());
        settle(&fixture, &mut cx);
    }
    drop(subscription);

    assert_eq!(state(&mut cx), before);
    assert_eq!(*events.borrow(), []);
    assert_eq!(selected(&window, &cx), [1, 2, 3]);
}

/// The main window in the start state of scenario `id`, over the scripted library.
fn open_scenario(
    id: &str,
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let start = start_state(profile::E2E, Some(id)).expect("a scenario of the E2E profile");
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window_started(
                profile::E2E,
                fixture.parts(),
                ShellStart {
                    tile_size: start.tile_size,
                    selection: start.selection,
                    search: start.search,
                    tag_list: start.tag_list,
                    dock: start.dock,
                    lightbox: start.lightbox,
                    settings: start.settings,
                    still_animations: true,
                },
                cx,
            )
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    settle(fixture, &mut cx);
    (window, cx)
}

#[gpui::test]
fn the_tags_scenario_starts_with_its_tag_added_to_the_three_tiles(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (window, mut cx) = open_scenario("bulk-dock-tags", &fixture, cx);

    let mut ids = selected(&window, &cx);
    ids.sort_unstable();
    assert_eq!(ids, [1, 2, 3]);
    let dock = dock(&window, &cx);
    assert_eq!(
        dock.read_with(&cx, |dock, _| dock.dock().tab()),
        DockTab::Tags
    );
    let editor = dock.read_with(&cx, |dock, _| dock.editor().clone());
    assert_eq!(
        editor.read_with(&cx, |editor, _| editor.props().tags.clone()),
        ["holiday"]
    );
    assert_eq!(
        editor.read_with(&cx, |editor, cx| editor.draft(cx).to_owned()),
        ""
    );
    // As a capture of the Tauri window: no field has the focus.
    assert!(!cx.update(|window, cx| editor.focus_handle(cx).is_focused(window)));
    assert!(cx.debug_bounds(bulk_dock::TAGS_PANEL_SELECTOR).is_some());
}

#[gpui::test]
fn the_group_scenarios_start_with_the_key_typed_and_the_board_inline_or_in_the_larger_view(
    cx: &mut TestAppContext,
) {
    for (id, larger) in [("bulk-dock-group", false), ("group-order-modal", true)] {
        let fixture = Fixture::library();
        let (window, mut cx) = open_scenario(id, &fixture, cx);

        // The Shift click replaces the selection with the range of the first three
        // tiles, so the selection and the board follow the gallery's order (ID = index
        // + 1 here), not the order of the clicks (second, first, third).
        assert_eq!(selected(&window, &cx), [1, 2, 3], "{id}");
        let dock = dock(&window, &cx);
        assert_eq!(
            dock.read_with(&cx, |dock, _| if larger {
                dock.dock().modal_order().to_vec()
            } else {
                dock.dock().inline_order().to_vec()
            }),
            [1, 2, 3],
            "{id}"
        );
        assert_eq!(
            dock.read_with(&cx, |dock, _| dock.dock().tab()),
            DockTab::Group,
            "{id}"
        );
        let key = dock.read_with(&cx, |dock, _| dock.group_key_input().clone());
        assert_eq!(
            key.read_with(&cx, |key, _| key.text().to_owned()),
            "trip",
            "{id}"
        );
        let modal = dock.read_with(&cx, |dock, _| dock.order_modal().clone());
        assert_eq!(
            modal.read_with(&cx, |modal, _| modal.is_open()),
            larger,
            "{id}"
        );
        assert_eq!(inline_tile(1, &mut cx).is_some(), !larger, "{id}");
        assert_eq!(
            bounds(bulk_dock::tile_selector(true, 1), &mut cx).is_some(),
            larger,
            "{id}"
        );
        assert!(
            fixture.take_group_writes().is_empty(),
            "{id}: nothing is saved"
        );
    }
}

/// `listboxAriaLabel={t("bulk.tagModal.suggestions")}` of `BulkDock`: the dock's tag
/// editor names its suggestion list, which carries that name while it is shown (epic
/// E19; the open position of the E14 notes).
#[gpui::test]
fn the_tag_editor_of_the_dock_names_its_suggestion_list(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    select(&[1], &fixture, &mut cx);
    let editor = dock(&window, &cx).read_with(&cx, |dock, _| dock.editor().clone());
    let (list, field) = editor.read_with(&cx, |editor, _| {
        (
            editor.props().list_label.clone(),
            editor.props().input_label.clone(),
        )
    });
    assert_eq!(list.as_ref(), "Bulk tagging suggestions");
    assert_eq!(field.as_ref(), "Add tag");
}

/// Rests the pointer on `selector` for the delay of a tooltip and says whether the
/// tooltip that shows then has `text`.
fn tooltip_on(selector: &str, text: &str, fixture: &Fixture, cx: &mut VisualTestContext) -> bool {
    use media_tagger_gpui::ui::tooltip::tooltip_selector;
    let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    let at = cx
        .debug_bounds(leak(selector.to_owned()))
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    // Off the window first: the tooltip before goes and this one starts anew.
    let outside = gpui::point(gpui::px(-10.0), gpui::px(-10.0));
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    settle(fixture, cx);
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.executor()
        .advance_clock(media_tagger_client::controls::TOOLTIP_SHOW_DELAY);
    settle(fixture, cx);
    cx.debug_bounds(leak(tooltip_selector(text))).is_some()
}

/// The `title` attributes of `BulkDock`, `GroupOrderBoard` and `GroupOrderModal` as
/// tooltips: the heart, the counter, the UUID button, a tile's file name and the
/// group's key.
#[gpui::test]
fn the_dock_buttons_tiles_and_group_key_show_their_tooltips(cx: &mut TestAppContext) {
    use media_tagger_client::i18n::{I18n, Params};

    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);
    let en = I18n::new(Language::En);
    let _dock = group_tab_with_key(&fixture, &window, &mut cx);

    assert!(tooltip_on(
        bulk_dock::FAVORITE_ID,
        &en.t("tooltips.favoriteSelected"),
        &fixture,
        &mut cx
    ));
    let cleared = en.t_with("bulk.dock.clearSelectionAria", &Params::new().with_count(3));
    assert!(cleared.contains('3'), "{cleared}");
    assert!(tooltip_on(bulk_dock::CLEAR_ID, &cleared, &fixture, &mut cx));
    assert!(tooltip_on(
        bulk_dock::GENERATE_KEY_ID,
        &en.t("tooltips.generateGroupKey"),
        &fixture,
        &mut cx
    ));
    assert_ne!(
        en.t("bulk.groupModal.generateUuid"),
        en.t("bulk.groupModal.generateGroupAria"),
        "the title is not the accessible name"
    );
    assert!(tooltip_on(
        &bulk_dock::name_selector(false, 2),
        &asset(1).file_name,
        &fixture,
        &mut cx
    ));

    click(bulk_dock::OPEN_ORDER_MODAL_ID, &fixture, &mut cx);
    assert!(tooltip_on(
        bulk_dock::ORDER_SUMMARY_SELECTOR,
        "trip",
        &fixture,
        &mut cx
    ));
    assert!(tooltip_on(
        &bulk_dock::name_selector(true, 3),
        &asset(2).file_name,
        &fixture,
        &mut cx
    ));
}

/// Design System v3.1: the `0`-selected pill shows an inline `×` exit button that leaves
/// selection mode; selecting an item transitions to the expanded `640px` dock whose right
/// tab-row `Select all` button selects every result in the query.
#[gpui::test]
fn bulk_dock_0_sel_pill_exits_mode_and_expanded_dock_select_all_selects_every_item(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);

    // Enter bulk mode -> 0-selected compact pill (`36px` + 2px border) with exit × button.
    click(gallery::BULK_TOGGLE_ID, &fixture, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_some());
    assert!(cx.debug_bounds(bulk_dock::EXIT_MODE_ID).is_some());

    // Clicking × on the 0-selected pill exits selection mode completely.
    click(bulk_dock::EXIT_MODE_ID, &fixture, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::PANEL_SELECTOR).is_none());

    // Re-enter and select 1 item -> expands to `640px` dock with `Select all`.
    select(&[0], &fixture, &mut cx);
    let panel = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert_eq!(f32::from(panel.size.width), dock_layout::MAX_WIDTH);
    assert!(cx.debug_bounds(bulk_dock::SELECT_ALL_ID).is_some());

    // Clicking `Select all` selects all 7 items of the fixture library.
    click(bulk_dock::SELECT_ALL_ID, &fixture, &mut cx);
    assert_eq!(selected(&window, &cx).len(), 7);
}

/// Regression: Bulk Dock smoothly animates size across `0 <-> >=1` (pill <-> expanded),
/// `Tags <-> Group & order`, and inline order board (`shown.tall`) while keeping full
/// opacity + `shadows.lg` on every frame (zero shadow pop-in), settles to 0 idle frames,
/// and snaps in `0ms` under reduced motion.
#[gpui::test]
fn bulk_dock_animates_smoothly_across_modes_keeps_shadow_and_snaps_under_reduced_motion(
    cx: &mut TestAppContext,
) {
    use media_tagger_client::prefs::MotionPreference;
    use std::time::Duration;

    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);

    // Source guard: outer BulkDock surface must never use `shadows_beneath` (which drops
    // the shadow until `progress == 1.0`) and must apply `tokens.shadows.lg` unconditionally.
    let src = include_str!("../../src/views/bulk_dock.rs");
    assert!(
        !src.contains("shadows_beneath"),
        "BulkDock must not hide its shadow via shadows_beneath during transitions"
    );
    assert!(
        src.contains("fading_shadows(") && src.contains("tokens.shadows.lg"),
        "BulkDock keeps tokens.shadows.lg via fading_shadows on its outer surface"
    );

    // 0-selected pill at rest.
    click(gallery::BULK_TOGGLE_ID, &fixture, &mut cx);
    let dock = dock(&window, &cx);
    assert!(!dock.read_with(&cx, |dock, _| dock.is_animating()));
    let pill = shown(bulk_dock::PANEL_SELECTOR, &mut cx);

    // 0 -> 1: expands smoothly over 150ms from pill size to 640px expanded dock.
    let tile0 = bounds(gallery::tile_selector(0), &mut cx).expect("tile 0");
    cx.simulate_click(tile0.center(), Modifiers::none());
    settle_instant(&fixture, &mut cx);
    assert!(
        dock.read_with(&cx, |dock, _| dock.is_animating()),
        "0 -> 1 starts expand animation"
    );
    cx.executor().advance_clock(Duration::from_millis(75));
    settle_instant(&fixture, &mut cx);
    let mid_expand = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert!(
        mid_expand.size.width > pill.size.width
            && mid_expand.size.width < gpui::px(dock_layout::MAX_WIDTH),
        "mid-expand width interpolates smoothly: pill={:?} mid={:?}",
        pill.size.width,
        mid_expand.size.width
    );
    assert!(
        mid_expand.size.height > pill.size.height,
        "mid-expand height grows smoothly: pill={:?} mid={:?}",
        pill.size.height,
        mid_expand.size.height
    );
    cx.executor().advance_clock(Duration::from_millis(85));
    settle_instant(&fixture, &mut cx);
    assert!(
        !dock.read_with(&cx, |dock, _| dock.is_animating()),
        "expand animation settles after 150ms (0 idle frames)"
    );
    let expanded = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert_eq!(f32::from(expanded.size.width), dock_layout::MAX_WIDTH);

    // Select a second tile and switch to Group & order (empty key stays compact, then
    // generating a UUID grows smoothly to the 1-row inline board height).
    let tile1 = bounds(gallery::tile_selector(1), &mut cx).expect("tile 1");
    cx.simulate_click(tile1.center(), ctrl());
    settle(&fixture, &mut cx);
    let tags_tab = shown(bulk_dock::PANEL_SELECTOR, &mut cx);

    let group_tab_btn = shown(DockTab::Group.test_id(), &mut cx).center();
    cx.simulate_click(group_tab_btn, Modifiers::none());
    settle(&fixture, &mut cx);
    let empty_group = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    let viewport = shown(gallery::VIEWPORT_SELECTOR, &mut cx);
    let expected_tall = dock_layout::tall_height(f32::from(viewport.size.height));
    assert!(
        f32::from(empty_group.size.height) < expected_tall - 100.0,
        "empty Group & order tab must not force tall cap: height={:?} cap={expected_tall}",
        empty_group.size.height
    );

    // Generating a UUID exposes the 1-row inline board and animates smoothly over 150ms.
    let gen_btn = shown(bulk_dock::GENERATE_KEY_ID, &mut cx).center();
    cx.simulate_click(gen_btn, Modifiers::none());
    settle_instant(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.is_animating()));
    cx.executor().advance_clock(Duration::from_millis(75));
    settle_instant(&fixture, &mut cx);
    let mid_group = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    cx.executor().advance_clock(Duration::from_millis(85));
    settle_instant(&fixture, &mut cx);
    assert!(!dock.read_with(&cx, |dock, _| dock.is_animating()));
    let group_tab = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert!(
        mid_group.size.height > empty_group.size.height
            && mid_group.size.height < group_tab.size.height,
        "inline board animates height smoothly: empty={:?} mid={:?} target={:?}",
        empty_group.size.height,
        mid_group.size.height,
        group_tab.size.height
    );
    assert!(
        f32::from(group_tab.size.height) < expected_tall,
        "1-row inline board stays below 72% cap: height={:?} cap={expected_tall}",
        group_tab.size.height
    );

    // Group & order -> Tags (110ms shrink).
    let tags_tab_btn = shown(DockTab::Tags.test_id(), &mut cx).center();
    cx.simulate_click(tags_tab_btn, Modifiers::none());
    settle_instant(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.is_animating()));
    cx.executor().advance_clock(Duration::from_millis(55));
    settle_instant(&fixture, &mut cx);
    let mid_back = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert!(
        mid_back.size.height > tags_tab.size.height && mid_back.size.height < group_tab.size.height,
        "Group -> Tags shrinks height smoothly: tags={:?} mid={:?} group={:?}",
        tags_tab.size.height,
        mid_back.size.height,
        group_tab.size.height
    );
    cx.executor().advance_clock(Duration::from_millis(65));
    settle_instant(&fixture, &mut cx);
    assert!(!dock.read_with(&cx, |dock, _| dock.is_animating()));

    // >=1 -> 0: collapses smoothly back to the pill over 110ms.
    let clear_btn = shown(bulk_dock::CLEAR_ID, &mut cx).center();
    cx.simulate_click(clear_btn, Modifiers::none());
    settle_instant(&fixture, &mut cx);
    assert!(dock.read_with(&cx, |dock, _| dock.is_animating()));
    cx.executor().advance_clock(Duration::from_millis(55));
    settle_instant(&fixture, &mut cx);
    let mid_collapse = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert!(
        mid_collapse.size.width > pill.size.width && mid_collapse.size.width < expanded.size.width,
        ">=1 -> 0 shrinks width smoothly: pill={:?} mid={:?} expanded={:?}",
        pill.size.width,
        mid_collapse.size.width,
        expanded.size.width
    );
    cx.executor().advance_clock(Duration::from_millis(65));
    settle_instant(&fixture, &mut cx);
    assert!(!dock.read_with(&cx, |dock, _| dock.is_animating()));
    let collapsed = shown(bulk_dock::PANEL_SELECTOR, &mut cx);
    assert_eq!(collapsed.size, pill.size);

    // Reduced motion: 0ms snap with zero animating frames.
    runtime(&window, &cx).update(&mut cx, |rt, cx| {
        rt.send(
            RuntimeInput::SetMotionPreference(MotionPreference::Reduce),
            cx,
        )
    });
    settle_instant(&fixture, &mut cx);
    let tile0 = bounds(gallery::tile_selector(0), &mut cx).expect("tile 0");
    cx.simulate_click(tile0.center(), Modifiers::none());
    settle_instant(&fixture, &mut cx);
    assert!(
        !dock.read_with(&cx, |dock, _| dock.is_animating()),
        "reduced motion never animates bulk dock"
    );
    assert_eq!(
        f32::from(shown(bulk_dock::PANEL_SELECTOR, &mut cx).size.width),
        dock_layout::MAX_WIDTH
    );
}

#[gpui::test]
fn escape_collapsing_bulk_dock_restores_focus_to_gallery(cx: &mut TestAppContext) {
    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);

    click(gallery::BULK_TOGGLE_ID, &fixture, &mut cx);
    let tile0 = bounds(gallery::tile_selector(0), &mut cx).expect("tile 0");
    cx.simulate_click(tile0.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(bulk_dock::CLEAR_ID).is_some());

    // Focus the dock's tag editor field, then press Escape to clear selection and collapse
    // the dock back to the 0-sel chip.
    let editor_focus = dock(&window, &cx).read_with(&cx, |dock, cx| {
        dock.editor().read(cx).input().focus_handle(cx)
    });
    cx.update(|window, cx| window.focus(&editor_focus, cx));
    settle(&fixture, &mut cx);

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_some(),
        "Escape collapses the bulk dock to the 0-sel chip"
    );
    let view = gallery_view(&window, &cx);
    let grid_focused = cx.update(|window, cx| view.read(cx).grid_focus().is_focused(window));
    assert!(
        grid_focused,
        "Escape collapsing the bulk dock must restore focus to Gallery"
    );
}

/// Regression: during the 110ms Bulk Mode closing fade-out, the dock is inert:
/// debug selectors are omitted, clicking or pressing Enter/Space on `×` does not
/// re-toggle bulk mode back on, and focus returns to the gallery grid immediately.
#[gpui::test]
fn closing_bulk_dock_ignores_click_and_enter_during_fade_out_and_restores_focus(
    cx: &mut TestAppContext,
) {
    use std::time::Duration;

    let fixture = Fixture::library();
    let (window, mut cx) = open(&fixture, cx);

    // Case 1: mouse click on `×` followed by a second click mid-fade-out.
    click(gallery::BULK_TOGGLE_ID, &fixture, &mut cx);
    let exit_center = shown(bulk_dock::EXIT_MODE_ID, &mut cx).center();
    cx.simulate_click(exit_center, Modifiers::none());
    settle_instant(&fixture, &mut cx);

    let view = gallery_view(&window, &cx);
    assert!(
        !runtime(&window, &cx).read_with(&cx, |rt, _| rt.model().selection().enabled()),
        "clicking × exits bulk mode"
    );
    assert!(
        view.read_with(&cx, |view, cx| view.dock_mount_animating(cx)),
        "exit starts the 110ms fade-out animation"
    );
    assert!(cx.debug_bounds(bulk_dock::PANEL_SELECTOR).is_none());
    assert!(cx.debug_bounds(bulk_dock::CHIP_SELECTOR).is_none());
    assert!(cx.debug_bounds(bulk_dock::EXIT_MODE_ID).is_none());

    // Mid-fade-out (50ms): clicking the fading × position must not re-open bulk mode.
    cx.executor().advance_clock(Duration::from_millis(50));
    settle_instant(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, cx| view.dock_mount_animating(cx)));
    cx.simulate_click(exit_center, Modifiers::none());
    settle_instant(&fixture, &mut cx);
    assert!(
        !runtime(&window, &cx).read_with(&cx, |rt, _| rt.model().selection().enabled()),
        "second click on × during fade-out must not re-open bulk mode"
    );

    settle(&fixture, &mut cx);
    assert!(!runtime(&window, &cx).read_with(&cx, |rt, _| rt.model().selection().enabled()));
    assert!(!view.read_with(&cx, |view, cx| view.dock_mount_animating(cx)));

    // Case 2: keyboard Enter on focused `×` restores focus to the gallery and a
    // second Enter/Space during the 110ms fade-out does not re-open bulk mode.
    let press_key = |key: &'static str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).expect("valid keystroke"),
        });
    };
    click(gallery::BULK_TOGGLE_ID, &fixture, &mut cx);
    let exit_focus = dock(&window, &cx).read_with(&cx, |dock, _| dock.exit_mode_focus().clone());
    cx.update(|window, cx| window.focus(&exit_focus, cx));
    settle_instant(&fixture, &mut cx);
    assert!(cx.update(|window, _| exit_focus.is_focused(window)));

    press_key("enter", &mut cx);
    settle_instant(&fixture, &mut cx);
    assert!(
        !runtime(&window, &cx).read_with(&cx, |rt, _| rt.model().selection().enabled()),
        "Enter on × exits bulk mode"
    );
    assert!(
        view.read_with(&cx, |view, cx| view.dock_mount_animating(cx)),
        "Enter exit runs the 110ms fade-out animation"
    );
    let grid_focused = cx.update(|window, cx| view.read(cx).grid_focus().is_focused(window));
    assert!(
        grid_focused,
        "closing the bulk dock from keyboard focus must restore focus to Gallery immediately"
    );

    // Second Enter and Space mid-fade-out must not re-open bulk mode.
    cx.executor().advance_clock(Duration::from_millis(50));
    settle_instant(&fixture, &mut cx);
    press_key("enter", &mut cx);
    press_key("space", &mut cx);
    settle_instant(&fixture, &mut cx);
    assert!(
        !runtime(&window, &cx).read_with(&cx, |rt, _| rt.model().selection().enabled()),
        "repeated Enter/Space during fade-out must not re-open bulk mode"
    );

    settle(&fixture, &mut cx);
    assert!(!runtime(&window, &cx).read_with(&cx, |rt, _| rt.model().selection().enabled()));
}
