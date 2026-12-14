//! The main window's shell (epic E06) on GPUI's test platform (no display, no GPU) with
//! the scripted backend and the deterministic executor, and through the in-process
//! headless renderer (skipped without a GPU or software driver).

use crate::support::{
    renderer_available, screenshot_target, shell_helpers::settle, shell_helpers::Fixture,
};
use std::sync::Arc;

use gpui::{
    div, font, px, Entity, EntityId, HeadlessAppContext, Styled as _, TestAppContext,
    VisualTestContext, WindowDecorations, WindowHandle,
};
use media_tagger_client::{
    backend::BackendError,
    i18n::Language,
    model::Model as _,
    prefs::{Prefs, PrefsStore},
    runtime::{RuntimeConfig, RuntimeInput, View},
    theme::{ThemeName, TYPOGRAPHY},
    window_chrome::{ResizeDirection, WindowControl},
};
use media_tagger_core::models::{ScanCompletion, ScanSummary, StartAssetQueryResult};
use media_tagger_gpui::{
    profile,
    runtime::Runtime,
    ui::{self, assets::Assets},
    views::{chrome, gallery, settings, shell::ShellView},
    window::{
        init_application, main_window_options, open_main_window, WINDOW_MIN_SIZE, WINDOW_SIZE,
    },
};

fn open(
    fixture: &Fixture,
    theme: ThemeName,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let window = cx
        .update(|cx| {
            init_application(theme, cx)?;
            open_main_window(profile::E2E, fixture.parts(theme), cx)
        })
        .expect("open the main window");
    let cx = VisualTestContext::from_window(window.into(), cx);
    (window, cx)
}

fn runtime(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Entity<Runtime> {
    window
        .read_with(cx, |shell, _| shell.runtime().clone())
        .expect("the window is open")
}

fn send(window: &WindowHandle<ShellView>, input: RuntimeInput, cx: &mut VisualTestContext) {
    let runtime = runtime(window, cx);
    runtime.update(cx, |runtime, cx| runtime.send(input, cx));
    cx.run_until_parked();
}

fn gallery_id(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Option<EntityId> {
    window
        .read_with(cx, |shell, _| {
            shell.gallery().map(|gallery| gallery.entity_id())
        })
        .unwrap()
}

#[gpui::test]
fn each_profile_opens_a_window_with_its_own_title_and_client_decorations(cx: &mut TestAppContext) {
    for (profile, title, identifier) in [
        (
            profile::DEV,
            "Tagrove GPUI Dev",
            "com.example.mediatagger.gpui.dev",
        ),
        (
            profile::E2E,
            "Tagrove GPUI E2E",
            "com.example.mediatagger.gpui.e2e",
        ),
    ] {
        let options = cx.update(|cx| main_window_options(profile, cx));

        let titlebar = options.titlebar.expect("the window has a title");
        assert_eq!(titlebar.title.as_deref(), Some(title));
        assert_eq!(options.app_id.as_deref(), Some(identifier));
        assert_eq!(options.window_decorations, Some(WindowDecorations::Client));
        let min_size = options.window_min_size.expect("minimum size");
        assert_eq!(
            (f32::from(min_size.width), f32::from(min_size.height)),
            WINDOW_MIN_SIZE
        );
    }
}

/// A window that floats freely and draws its own frame is rounded (ADR 0070): its
/// box lies inside a margin for its shadow, which the resize grips cover. The
/// headless platform grants no client decorations, so the shape is forced here.
#[gpui::test]
fn a_rounded_window_lies_inside_its_shadow_margin(cx: &mut TestAppContext) {
    use media_tagger_client::window_chrome::{WindowShape, CLIENT_INSET};
    cx.update(|cx| ui::window_frame::force_shape(Some(WindowShape::ROUNDED), cx));
    let fixture = Fixture::empty();
    let (_window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    cx.run_until_parked();

    let inset = CLIENT_INSET;
    let bounds = cx.update(|window, cx| ui::window_frame::content_bounds(window, cx));
    assert_eq!(
        (f32::from(bounds.left()), f32::from(bounds.top())),
        (inset, inset)
    );
    assert_eq!(f32::from(bounds.size.width), WINDOW_SIZE.0 - 2.0 * inset);
    // The docked 2-row header spans the window's inner width directly inside the 1 px
    // outline, starting at `inset + 1.0`.
    let header = cx
        .debug_bounds(gallery::HEADER_SELECTOR)
        .expect("the header");
    assert_eq!(f32::from(header.top()), inset + 1.0);
    assert_eq!(
        f32::from(header.size.width),
        WINDOW_SIZE.0 - 2.0 * inset - 2.0
    );
    assert_eq!(f32::from(header.center().x), WINDOW_SIZE.0 / 2.0);
    // The top grip spans the margin and 4 px of the window.
    let north = cx
        .debug_bounds(Box::leak(
            chrome::grip_selector(ResizeDirection::North).into_boxed_str(),
        ))
        .expect("the north grip");
    assert_eq!(f32::from(north.top()), 0.0);
    assert_eq!(f32::from(north.size.height), inset + 4.0);

    // Maximised, the window is square again.
    cx.update(|_, cx| ui::window_frame::force_shape(Some(WindowShape::SQUARE), cx));
    cx.run_until_parked();
    let bounds = cx.update(|window, cx| ui::window_frame::content_bounds(window, cx));
    assert_eq!(f32::from(bounds.left()), 0.0);
    cx.update(|_, cx| ui::window_frame::force_shape(None, cx));
}

#[gpui::test]
fn the_shell_starts_once_and_shows_the_empty_gallery(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);

    assert_eq!(fixture.calls("start_asset_query"), 1);
    assert_eq!(fixture.calls("scan_startup_roots"), 1);
    assert_eq!(fixture.calls("list_scan_roots"), 1);
    let viewport = cx.update(|window, _| window.viewport_size());
    assert_eq!(
        (f32::from(viewport.width), f32::from(viewport.height)),
        WINDOW_SIZE
    );
    for selector in [
        gallery::HEADER_SELECTOR,
        gallery::SEARCH_SLOT_SELECTOR,
        gallery::EMPTY_STATE_SELECTOR,
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is drawn");
    }
    for control in WindowControl::ALL {
        assert!(cx.debug_bounds(chrome::control_selector(control)).is_some());
    }
    for direction in ResizeDirection::ALL {
        let grip = chrome::grip_selector(direction);
        assert!(cx.debug_bounds(Box::leak(grip.into_boxed_str())).is_some());
    }
    // The docked header sits above the empty state, which is centred inside the gallery
    // canvas (12 px left padding, 28 px right padding).
    let header = cx.debug_bounds(gallery::HEADER_SELECTOR).unwrap();
    let empty = cx.debug_bounds(gallery::EMPTY_STATE_SELECTOR).unwrap();
    assert!(empty.top() >= header.bottom());
    let canvas_center = (12.0 + (WINDOW_SIZE.0 - 28.0)) / 2.0;
    let off_center = f32::from(empty.center().x) - canvas_center;
    assert!(off_center.abs() <= 1.0, "{empty:?}");
    assert!((f32::from(header.center().x) - WINDOW_SIZE.0 / 2.0).abs() <= 1.0);
    // The start preferences are stored, as the Solid frontend stores them at boot.
    assert_eq!(
        fixture.prefs.load(),
        Prefs::default()
            .with_theme(ThemeName::Dark)
            .with_palette(media_tagger_client::theme::Palette::Indigo)
            .with_language(Language::En)
            .with_motion(media_tagger_client::prefs::MotionPreference::System)
            .with_tutorial_completed(true)
    );
}

#[gpui::test]
fn models_survive_a_view_switch_and_views_are_made_anew(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);
    let runtime_before = runtime(&window, &cx).entity_id();
    let gallery_before = gallery_id(&window, &cx).expect("the gallery is shown");
    send(&window, RuntimeInput::SetTileSize(260.0), &mut cx);

    send(&window, RuntimeInput::OpenSettings, &mut cx);
    assert_eq!(
        window.read_with(&cx, |shell, _| shell.view()).unwrap(),
        View::Settings
    );
    assert_eq!(gallery_id(&window, &cx), None);
    assert!(cx.debug_bounds(settings::SIDEBAR_SELECTOR).is_some());
    assert!(cx.debug_bounds(settings::BODY_SELECTOR).is_some());
    assert!(cx.debug_bounds(gallery::HEADER_SELECTOR).is_none());

    send(&window, RuntimeInput::CloseSettings, &mut cx);
    let gallery_after = gallery_id(&window, &cx).expect("the gallery is back");
    assert_ne!(gallery_after, gallery_before, "the view was made anew");
    assert_eq!(runtime(&window, &cx).entity_id(), runtime_before);
    let (tile_size, slider) = window
        .read_with(&cx, |shell, cx| {
            let gallery = shell.gallery().unwrap().read(cx);
            (
                shell.runtime().read(cx).model().tile_size(),
                gallery.tile_size_slider().read(cx).value(),
            )
        })
        .unwrap();
    assert_eq!(tile_size, 260, "the runtime keeps the size");
    assert_eq!(slider, 260.0, "the new slider shows the runtime's size");
    // Switching views asked the backend for nothing.
    assert_eq!(fixture.executor.pending(), 0);
    assert_eq!(fixture.calls("start_asset_query"), 1);
}

#[gpui::test]
fn a_failed_startup_scan_does_not_block_the_window(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    fixture
        .backend
        .on_scan_startup_roots(|| Err(BackendError::rejected("synthetic scan failure")));
    let (window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);

    assert!(cx.debug_bounds(gallery::EMPTY_STATE_SELECTOR).is_some());
    let loading =
        runtime(&window, &cx).read_with(&cx, |runtime, _| runtime.model().maintenance_loading());
    assert!(!loading);
    // Library and roots are refreshed once more after the failure, and the scan is
    // never asked again, however often the views switch.
    send(&window, RuntimeInput::OpenSettings, &mut cx);
    send(&window, RuntimeInput::CloseSettings, &mut cx);
    send(&window, RuntimeInput::Start, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(fixture.calls("scan_startup_roots"), 1);
    assert_eq!(fixture.calls("start_asset_query"), 2);
}

#[gpui::test]
fn the_startup_scan_refreshes_the_count_when_it_found_work(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let mut totals = vec![4, 0];
    fixture.backend.on_start_asset_query(move |_| {
        Ok(StartAssetQueryResult::Ready {
            session_id: 1,
            revision: 1,
            total: totals.pop().unwrap_or(4),
            offset: 0,
            items: Vec::new(),
        })
    });
    fixture.backend.on_scan_startup_roots(|| {
        Ok(Some(ScanSummary {
            completion: ScanCompletion::Complete,
            indexed: 4,
            removed: 0,
            failed: 0,
        }))
    });
    let (window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);

    let total = runtime(&window, &cx).read_with(&cx, |runtime, _| runtime.model().query().total());
    assert_eq!(total, 4);
    assert!(
        cx.debug_bounds(gallery::EMPTY_STATE_SELECTOR).is_none(),
        "a library with assets shows no empty state"
    );
}

#[gpui::test]
fn the_close_button_closes_the_window(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);
    let close = cx
        .debug_bounds(chrome::control_selector(WindowControl::Close))
        .expect("the close button is drawn");

    cx.simulate_click(close.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert!(
        window.read_with(&cx, |_, _| ()).is_err(),
        "the window is gone"
    );
}

/// The window buttons are tab stops after the settings button (`UiButton` in Tauri),
/// and Enter presses the focused one: three Tabs from the settings button reach Close.
#[gpui::test]
fn the_window_buttons_are_reached_with_tab_and_pressed_with_enter(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);
    let opener = window
        .read_with(&cx, |shell, _| shell.settings_opener().clone())
        .unwrap();
    cx.update(|window, cx| window.focus(&opener, cx));
    cx.run_until_parked();

    let mut seen = Vec::new();
    for _ in WindowControl::ALL {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        let focused = cx
            .update(|window, cx| window.focused(cx))
            .expect("Tab focuses a window button");
        assert!(focused != opener);
        assert!(!seen.contains(&focused), "each Tab reaches a new button");
        seen.push(focused);
    }
    assert!(
        window.read_with(&cx, |_, _| ()).is_ok(),
        "Tab pressed nothing"
    );

    // GPUI's keyboard click fires on the key's release.
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("a key"),
    });
    cx.run_until_parked();

    assert!(
        window.read_with(&cx, |_, _| ()).is_err(),
        "Enter on the focused close button closes the window"
    );
}

/// gallery-browsing (T-GAL-2; T-GAL-7 is its theme repeat): the header, the search slot
/// and the tiles keep inside the window in English and Polish, in both themes, at 1440,
/// 600 and 320 px. Below the window's 1000 px minimum the layout is checked as the
/// window draws it.
#[gpui::test]
fn the_gallery_header_and_tiles_fit_every_width_language_and_theme(cx: &mut TestAppContext) {
    use media_tagger_core::models::{AssetQueryPageResult, AssetQuerySectionsResult, AssetSummary};

    const TOTAL: usize = 12;
    let rows = || {
        (0..TOTAL)
            .map(|index| AssetSummary {
                id: index as i64 + 1,
                file_name: format!("asset-{index}.png"),
                preview_path: None,
                kind: "image".to_owned(),
                modified_at: 0,
                width: Some(8),
                height: Some(8),
                duration_ms: None,
                thumb_version: format!("{index:016x}"),
                is_favorite: false,
                media_group_key: None,
                media_group_order: None,
            })
            .collect::<Vec<_>>()
    };
    let fixture = Fixture::empty();
    fixture
        .backend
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
                items: rows().split_off(offset.min(TOTAL)),
            })
        })
        .on_get_asset_query_sections(|_| {
            Ok(AssetQuerySectionsResult::Ready {
                session_id: 1,
                total: TOTAL,
                sections: Vec::new(),
            })
        });
    let (window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);
    for theme in [ThemeName::Light, ThemeName::Dark] {
        send(&window, RuntimeInput::SetTheme(theme), &mut cx);
        for language in [Language::En, Language::Pl] {
            send(&window, RuntimeInput::SetLanguage(language), &mut cx);
            for width in [1440.0_f32, 600.0, 320.0] {
                cx.simulate_resize(gpui::size(px(width), px(900.0)));
                settle(&fixture, &mut cx);
                let label = format!("{theme:?} {language:?} at {width}");
                let viewport = f32::from(cx.update(|window, _| window.viewport_size()).width);
                assert!((viewport - width).abs() <= 1.0, "{label}: {viewport}");
                assert_eq!(
                    cx.update(|_, cx| ui::theme::active(cx).mode),
                    theme,
                    "{label}"
                );
                let mut drawn = vec![
                    cx.debug_bounds(gallery::HEADER_SELECTOR)
                        .expect("the header"),
                    cx.debug_bounds(gallery::SEARCH_SLOT_SELECTOR)
                        .expect("the search slot"),
                ];
                let mut tiles = 0;
                for index in 0..TOTAL {
                    let selector: &'static str =
                        Box::leak(gallery::tile_selector(index).into_boxed_str());
                    if let Some(tile) = cx.debug_bounds(selector) {
                        tiles += 1;
                        drawn.push(tile);
                    }
                }
                assert!(tiles > 0, "{label}: tiles are drawn");
                for rect in drawn {
                    assert!(
                        f32::from(rect.left()) >= -1.0 && f32::from(rect.right()) <= viewport + 1.0,
                        "{label}: {rect:?} leaves the window"
                    );
                }
            }
        }
    }
}

/// The empty shell in both themes: the header in the chrome colour, the gallery in the
/// application background, and the same picture twice.
#[test]
fn the_empty_shell_renders_through_the_headless_renderer() {
    if !renderer_available() {
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    for (theme, name) in [
        (ThemeName::Dark, "shell-empty-headless.png"),
        (ThemeName::Light, "shell-empty-light-headless.png"),
    ] {
        let mut captures = Vec::new();
        for _ in 0..2 {
            let fixture = Fixture::empty();
            let window = cx
                .update(|cx| {
                    init_application(theme, cx)?;
                    open_main_window(profile::E2E, fixture.parts(theme), cx)
                })
                .expect("open the main window");
            loop {
                cx.run_until_parked();
                if fixture.executor.run_all() == 0 {
                    break;
                }
            }
            cx.run_until_parked();
            captures.push(
                cx.capture_screenshot(window.into())
                    .expect("capture the window"),
            );
        }
        let image = &captures[0];
        assert!(
            image.as_raw() == captures[1].as_raw(),
            "{name}: two captures of the same state differ"
        );
        let tokens = media_tagger_client::theme::Theme::from(theme).tokens();
        let scale = image.width() as f32 / WINDOW_SIZE.0;
        let pixel = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
        let chrome = tokens.roles.bg_surface;
        let background = tokens.roles.bg_canvas;
        // Inside Row 1 of the docked header (44 px tall), above the centered 30 px search
        // field.
        assert_eq!(
            pixel(600.0, 3.0),
            [chrome.r, chrome.g, chrome.b, 0xff],
            "{name}: the header"
        );
        assert_eq!(
            pixel(20.0, WINDOW_SIZE.1 - 20.0),
            [background.r, background.g, background.b, 0xff],
            "{name}: the gallery background"
        );
        if let Some(target) = screenshot_target(name) {
            image.save(&target).expect("write the screenshot");
            eprintln!("screenshot: {}", target.display());
        }
    }
}

#[test]
fn the_runtime_model_is_the_client_model() {
    // The adapter adds no state machine of its own: the runtime entity drives the
    // client's AppRuntime, which tests in media_tagger_client cover.
    let mut model = media_tagger_client::runtime::AppRuntime::new(RuntimeConfig {
        theme: ThemeName::Dark,
        palette: Default::default(),
        language: Language::En,
        motion: Default::default(),
        tutorial_completed: true,
    });
    assert!(model.handle(RuntimeInput::OpenSettings).is_empty());
    assert_eq!(model.view(), View::Settings);
}

/// Every text of the window draws in the bundled fonts, which `init_application`
/// registers at startup: the shell's root names the sans family of the typography
/// tokens (`Inter`), and both bundled families resolve to a face of their own with
/// that face's metrics, never to GPUI's fallback stack. Without the registration "JetBrains
/// Mono" (not a usual system font) falls back to a proportional sans.
#[test]
fn the_window_text_uses_the_bundled_fonts() {
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::new(text_system);
    cx.update(|cx| init_application(ThemeName::Dark, cx))
        .expect("prepare the application");

    let mut root = ui::theme::app_root(div(), ThemeName::Dark);
    assert_eq!(
        root.style()
            .text
            .font_family
            .as_ref()
            .map(|family| family.as_ref()),
        Some(TYPOGRAPHY.sans[0]),
        "the shell's root text style"
    );
    assert_eq!(
        (ui::fonts::SANS, ui::fonts::MONO),
        (TYPOGRAPHY.sans[0], TYPOGRAPHY.mono[0])
    );

    let text_system = cx.text_system().clone();
    // Advance widths in font units at a size of one em: Inter.ttf has 2048 units per
    // em ('m' 1794 and '0' 1292) and JetBrainsMono.ttf has 1000 units per em (600 for
    // every glyph).
    for (family, units_per_em, advances) in [
        (ui::fonts::SANS, 2048.0, [('m', 1794.0), ('0', 1292.0)]),
        (ui::fonts::MONO, 1000.0, [('m', 600.0), ('0', 600.0)]),
    ] {
        let font_id = text_system.resolve_font(&font(family));
        assert_eq!(
            text_system
                .get_font_for_id(font_id)
                .map(|resolved| resolved.family),
            Some(family.into()),
            "{family} resolves to a face of its own"
        );
        for (ch, units) in advances {
            let advance = text_system
                .advance(font_id, px(units_per_em), ch)
                .expect("the glyph exists")
                .width;
            assert!(
                (f32::from(advance) - units).abs() < 0.01,
                "{family} '{ch}': advance {advance:?}, expected {units} units"
            );
        }
    }
}

/// Precision Studio `EmptyState`: centered stack (`<= 340px` wide) with the `Add first
/// folder` CTA when no folders are configured, and `Clear filters` CTA when filters yield
/// no results.
#[gpui::test]
fn the_empty_state_renders_centered_and_clear_filters_resets_no_results(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);
    let empty = cx
        .debug_bounds(gallery::EMPTY_STATE_SELECTOR)
        .expect("the empty state");
    assert!(f32::from(empty.size.width) <= ui::empty_state::MAX_WIDTH);
    assert!(cx.debug_bounds(gallery::ADD_FIRST_FOLDER_ID).is_some());
    assert!(cx.debug_bounds(gallery::CLEAR_FILTERS_ID).is_none());
}

/// `EmptyState::NoResults`: when scan roots exist and active filters yield zero items,
/// the `Clear filters` CTA resets the search query & filters and restores results.
#[gpui::test]
fn no_results_empty_state_clear_filters_cta_resets_search_and_filters(cx: &mut TestAppContext) {
    use media_tagger_client::search::SearchCommand;
    use media_tagger_core::models::{AssetSummary, ScanRoot};

    let fixture = Fixture::empty();
    fixture.backend.on_list_scan_roots(|| {
        Ok(vec![ScanRoot {
            path: "/synthetic/photos".into(),
            auto_scan_on_startup: false,
        }])
    });
    fixture.backend.on_start_asset_query(|request| {
        let filtered = request.favorites_only || !request.tags_and.is_empty();
        if filtered {
            Ok(StartAssetQueryResult::Ready {
                session_id: 2,
                revision: 1,
                total: 0,
                offset: 0,
                items: Vec::new(),
            })
        } else {
            Ok(StartAssetQueryResult::Ready {
                session_id: 1,
                revision: 1,
                total: 1,
                offset: 0,
                items: vec![AssetSummary {
                    id: 1,
                    file_name: "a.png".into(),
                    preview_path: None,
                    kind: "image".into(),
                    modified_at: 0,
                    width: Some(10),
                    height: Some(10),
                    duration_ms: None,
                    thumb_version: "0000000000000001".into(),
                    is_favorite: false,
                    media_group_key: None,
                    media_group_order: None,
                }],
            })
        }
    });

    let (window, mut cx) = open(&fixture, ThemeName::Dark, cx);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(gallery::EMPTY_STATE_SELECTOR).is_none());

    // Apply favorites-only filter -> zero results -> NoResults empty state with Clear filters CTA.
    send(
        &window,
        RuntimeInput::Search(SearchCommand::ApplyFavorites(true)),
        &mut cx,
    );
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(gallery::EMPTY_STATE_SELECTOR).is_some());
    assert!(cx.debug_bounds(gallery::ADD_FIRST_FOLDER_ID).is_none());
    let clear = cx
        .debug_bounds(gallery::CLEAR_FILTERS_ID)
        .expect("Clear filters CTA");
    cx.simulate_click(clear.center(), gpui::Modifiers::none());
    settle(&fixture, &mut cx);

    let favorites_only = runtime(&window, &cx)
        .read_with(&cx, |runtime, _| runtime.model().search().favorites_only());
    assert!(!favorites_only, "Clear filters reset favorites_only");
    assert!(
        cx.debug_bounds(gallery::EMPTY_STATE_SELECTOR).is_none(),
        "results restored after clearing filters"
    );
}
