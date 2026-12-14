//! The window a comparison scenario starts in (`media_tagger_gpui --scenario <id>`,
//! epics E01 and E06): the start state the E2E profile accepts becomes the shell over an
//! empty library, in the scenario's theme and in English, as the Tauri E2E specs start;
//! and the same scenario always lays out the same, so a rerun of `compare:ui` gives the
//! same capture. GPUI's test platform needs no display; pixels are checked by the
//! headless case of `shell_window`.

use std::sync::Arc;

use gpui::{Bounds, Pixels, Size, TestAppContext, VisualTestContext};
use media_tagger_client::{
    backend::FakeBackend,
    exec::{Executor, ManualExecutor},
    i18n::Language,
    prefs::MemoryPrefsStore,
    runtime::RuntimeConfig,
    scenario::SCENARIOS,
    theme::ThemeName,
};
use media_tagger_core::models::StartAssetQueryResult;
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    scenario::start_state,
    views::gallery,
    window::{init_application, open_main_window, WINDOW_SIZE},
};

/// What `run` would start for `--scenario <id>` in the E2E build, over an empty
/// library.
fn scenario_parts(id: &str) -> (RuntimeParts, Arc<ManualExecutor>) {
    let start = start_state(profile::E2E, Some(id)).expect("the E2E profile accepts it");
    let backend = Arc::new(FakeBackend::new());
    backend
        .on_start_asset_query(|_| {
            Ok(StartAssetQueryResult::Ready {
                session_id: 1,
                revision: 1,
                total: 0,
                offset: 0,
                items: Vec::new(),
            })
        })
        .on_scan_startup_roots(|| Ok(None))
        .on_list_scan_roots(|| Ok(Vec::new()));
    let executor = Arc::new(ManualExecutor::new());
    let parts = RuntimeParts {
        config: RuntimeConfig {
            theme: start.theme,
            palette: Default::default(),
            language: Language::En,
            motion: Default::default(),
            tutorial_completed: !start.tutorial,
        },
        backend,
        prefs: Arc::new(MemoryPrefsStore::default()),
        executor: executor.clone() as Arc<dyn Executor>,
    };
    (parts, executor)
}

type Layout = (Size<Pixels>, Vec<Option<Bounds<Pixels>>>);

/// Opens the scenario's main window and returns its viewport and where the shell's
/// parts are drawn.
fn open(cx: &mut TestAppContext, id: &str) -> Layout {
    let (parts, executor) = scenario_parts(id);
    let theme = parts.config.theme;
    let window = cx
        .update(|cx| {
            init_application(theme, cx)?;
            open_main_window(profile::E2E, parts, cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    loop {
        cx.run_until_parked();
        if executor.run_all() == 0 {
            break;
        }
    }
    cx.run_until_parked();
    let viewport = cx.update(|window, _| window.viewport_size());
    let bounds = [
        gallery::HEADER_SELECTOR,
        gallery::SEARCH_SLOT_SELECTOR,
        gallery::EMPTY_STATE_SELECTOR,
    ]
    .into_iter()
    .map(|selector| cx.debug_bounds(selector))
    .collect();
    (viewport, bounds)
}

#[test]
fn every_scenario_starts_in_english_in_its_theme() {
    for scenario in SCENARIOS {
        let (parts, _) = scenario_parts(scenario.id);
        assert_eq!(parts.config.language, Language::En, "{}", scenario.id);
        assert_eq!(parts.config.theme, scenario.theme, "{}", scenario.id);
    }
    assert_eq!(
        scenario_parts("shell-empty").0.config.theme,
        ThemeName::Dark,
        "shell-empty is the default dark start"
    );
    assert_eq!(
        scenario_parts("shell-empty-light").0.config.theme,
        ThemeName::Light
    );
}

/// Opens the scenario twice and checks that both layouts match and fill the capture size.
fn reopen_gives_the_same_layout(cx: &mut TestAppContext, id: &str) {
    let first = open(cx, id);
    let second = open(cx, id);

    assert_eq!(first, second, "{id}");
    assert!(
        first.1.iter().all(Option::is_some),
        "{id}: header, count and empty state are drawn"
    );
    assert_eq!(
        (f32::from(first.0.width), f32::from(first.0.height)),
        WINDOW_SIZE,
        "{id}: the capture size of compare:ui"
    );
}

/// One test per scenario, so a parallel runner (nextest) spreads them across cores.
/// `LISTED` is checked against `SCENARIOS`, so a new scenario cannot be left out.
macro_rules! reopen_each_scenario {
    ($($name:ident => $id:literal,)*) => {
        mod reopening_a_scenario_gives_the_same_layout {
            use super::*;

            pub(super) const LISTED: &[&str] = &[$($id),*];

            $(
                #[gpui::test]
                fn $name(cx: &mut TestAppContext) {
                    reopen_gives_the_same_layout(cx, $id);
                }
            )*
        }
    };
}

reopen_each_scenario! {
        shell_empty => "shell-empty",
        shell_empty_light => "shell-empty-light",
        gallery_default => "gallery-default",
        gallery_tiles_small => "gallery-tiles-small",
        gallery_tiles_large => "gallery-tiles-large",
        gallery_selection => "gallery-selection",
        search_suggestions => "search-suggestions",
        search_applied => "search-applied",
        tag_list_modal => "tag-list-modal",
        bulk_dock_tags => "bulk-dock-tags",
        bulk_dock_group => "bulk-dock-group",
        group_order_modal => "group-order-modal",
        lightbox_image => "lightbox-image",
        lightbox_image_zoomed => "lightbox-image-zoomed",
        lightbox_gif => "lightbox-gif",
        lightbox_video => "lightbox-video",
        lightbox_delete_confirm => "lightbox-delete-confirm",
        settings_scan => "settings-scan",
        settings_appearance_language => "settings-appearance-language",
        settings_danger_about => "settings-danger-about",
        settings_import_export => "settings-import-export",
        settings_duplicates => "settings-duplicates",
        settings_tags => "settings-tags",
        duplicates_resolver => "duplicates-resolver",
        gallery_timeline => "gallery-timeline",
        gallery_timeline_hover => "gallery-timeline-hover",
        gallery_timeline_focus => "gallery-timeline-focus",
        gallery_timeline_light => "gallery-timeline-light",
        gallery_timeline_light_hover => "gallery-timeline-light-hover",
        gallery_timeline_light_focus => "gallery-timeline-light-focus",
        startup_roots => "startup-roots",
        broken => "broken",
        tutorial_first_run => "tutorial-first-run",
}

#[test]
fn every_scenario_has_its_reopening_test() {
    let catalogue: Vec<&str> = SCENARIOS.iter().map(|scenario| scenario.id).collect();
    assert_eq!(
        reopening_a_scenario_gives_the_same_layout::LISTED,
        catalogue.as_slice()
    );
}

#[gpui::test]
fn the_light_scenario_lays_out_like_the_dark_one(cx: &mut TestAppContext) {
    let dark = open(cx, "shell-empty");
    let light = open(cx, "shell-empty-light");

    assert_eq!(dark, light);
}
