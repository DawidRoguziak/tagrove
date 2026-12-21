//! The settings page (epic E17) on GPUI's test platform with the scripted backend and the
//! deterministic executor: the pages, the navigation, the confirmations, the theme
//! cards and the language list, by pointer and by keyboard.

use crate::support::{drawn, settings_helpers::send};
use std::sync::Arc;

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use media_tagger_client::{
    backend::FakeBackend,
    exec::{Executor, ManualExecutor},
    i18n::Language,
    prefs::{MemoryPrefsStore, MotionPreference, Prefs, PrefsStore},
    runtime::{RuntimeConfig, RuntimeInput},
    settings::{
        about::LegalText, layout, navigation, OperationSection, SettingsGroup, SettingsSection,
    },
    theme::{Palette, ThemeName},
};
use media_tagger_core::models::{ScanRoot, StartAssetQueryResult, VideoToolStatus};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    views::{settings, shell::ShellView},
    window::{init_application, open_main_window},
};

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    prefs: Arc<MemoryPrefsStore>,
}

impl Fixture {
    fn with_root() -> Self {
        Self::with_roots(&["/media/synthetic"])
    }

    fn with_roots(paths: &'static [&'static str]) -> Self {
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
            .on_list_scan_roots(move || {
                Ok(paths
                    .iter()
                    .map(|path| ScanRoot {
                        path: (*path).to_owned(),
                        auto_scan_on_startup: true,
                    })
                    .collect())
            })
            .on_get_video_tool_status(|| {
                Ok(VideoToolStatus {
                    ffmpeg_available: true,
                    ffprobe_available: true,
                })
            });
        Self {
            backend,
            executor: Arc::new(ManualExecutor::new()),
            prefs: Arc::new(MemoryPrefsStore::default()),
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
            prefs: self.prefs.clone(),
            executor: self.executor.clone() as Arc<dyn Executor>,
        }
    }
}

fn settle(fixture: &Fixture, cx: &mut VisualTestContext) {
    loop {
        cx.run_until_parked();
        if fixture.executor.run_all() == 0 {
            break;
        }
    }
    cx.run_until_parked();
}

fn open_settings(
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
    settle(fixture, &mut cx);
    send(&window, RuntimeInput::OpenSettings, &mut cx);
    settle(fixture, &mut cx);
    (window, cx)
}

fn click(selector: &str, fixture: &Fixture, cx: &mut VisualTestContext) {
    let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    let at = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    cx.simulate_click(at, Modifiers::none());
    settle(fixture, cx);
}

fn settings_view(
    window: &WindowHandle<ShellView>,
    cx: &VisualTestContext,
) -> gpui::Entity<settings::SettingsView> {
    window
        .read_with(cx, |shell, _| shell.settings().cloned())
        .unwrap()
        .expect("the settings page is shown")
}

/// Section ids as debug selectors.
fn section_selector(section: SettingsSection) -> &'static str {
    Box::leak(settings::section_id(section).to_string().into_boxed_str())
}

/// The pages drawn now.
fn drawn_pages(cx: &mut VisualTestContext) -> Vec<SettingsSection> {
    SettingsSection::ALL
        .into_iter()
        .filter(|section| cx.debug_bounds(section_selector(*section)).is_some())
        .collect()
}

#[gpui::test]
fn the_settings_open_on_the_scan_page_alone_with_the_roots_and_the_video_tools(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::with_root();
    let (_window, mut cx) = open_settings(&fixture, cx);

    assert!(cx.debug_bounds(settings::SCAN_SECTION_SELECTOR).is_some());
    assert!(cx.debug_bounds(settings::VIDEO_TOOLS_SELECTOR).is_some());
    assert!(cx.debug_bounds(settings::NAV_SELECTOR).is_some());
    assert_eq!(drawn_pages(&mut cx), [SettingsSection::Scan]);
    for section in SettingsSection::ALL {
        assert!(
            cx.debug_bounds(Box::leak(
                settings::nav_link_id(section).to_string().into_boxed_str()
            ))
            .is_some(),
            "every link is drawn: {section:?}"
        );
    }
}

#[gpui::test]
fn a_navigation_click_shows_its_page_alone_and_marks_it(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    assert_eq!(
        view.read_with(&cx, |view, cx| view.page(cx)),
        SettingsSection::Scan
    );

    for section in SettingsSection::ALL.into_iter().rev() {
        click(&settings::nav_link_id(section), &fixture, &mut cx);
        let (offset, page) = view.read_with(&cx, |view, cx| {
            (view.scroll_handle().offset().y, view.page(cx))
        });
        assert_eq!(page, section);
        assert_eq!(offset, gpui::px(0.), "{section:?} starts at its top");
        assert_eq!(drawn_pages(&mut cx), [section], "only {section:?} is drawn");
        assert_eq!(
            bounds(section_selector(section), &mut cx).top(),
            gpui::px(navigation::PAGE_TOP),
            "{section:?} starts below the header"
        );
    }
}

fn bounds(selector: &str, cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// `settings-language` (T-LANG-2, 3, 5, 6; the 1440 px sample of T-LANG-1/4 rides along):
/// the language field sits below its card's heading on the Language page, and cards, field and window buttons stay inside the window at
/// 1440 and 600 px in English and in Polish; the chosen language is stored.
#[gpui::test]
fn the_appearance_and_language_cards_fit_1440_and_600_in_english_and_polish(
    cx: &mut TestAppContext,
) {
    cards_fit_the_window(&[1440.0, 600.0], cx);
}

/// T-LANG-3 and T-LANG-6 at the narrowest window a user can have: the Tauri spec's
/// 320 px sample is below the window's minimum width (`WINDOW_MIN_SIZE`, 1000 px), so
/// the narrow end is checked at that minimum instead (600 px, the other sample, is
/// checked above as a stricter layout bound).
#[gpui::test]
fn the_appearance_and_language_cards_fit_the_minimum_width_in_english_and_polish(
    cx: &mut TestAppContext,
) {
    cards_fit_the_window(&[media_tagger_gpui::window::WINDOW_MIN_SIZE.0], cx);
}

fn cards_fit_the_window(widths: &[f32], cx: &mut TestAppContext) {
    use media_tagger_client::window_chrome::WindowControl;
    use media_tagger_gpui::views::chrome;

    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    for language in [Language::En, Language::Pl] {
        let current = window
            .read_with(&cx, |shell, cx| shell.runtime().read(cx).model().language())
            .unwrap();
        if current != language {
            cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(900.0)));
            view.update(&mut cx, |view, cx| {
                view.show_page(SettingsSection::Language, cx)
            });
            settle(&fixture, &mut cx);
            click(&settings::language_option_id(language), &fixture, &mut cx);
        }
        settle(&fixture, &mut cx);
        let stored = fixture.prefs.load();
        assert_eq!(
            stored,
            Prefs::default()
                .with_theme(ThemeName::Dark)
                .with_palette(media_tagger_client::theme::Palette::Indigo)
                .with_language(language)
                .with_motion(MotionPreference::System)
                .with_tutorial_completed(true)
        );

        for &width in widths {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(600.0)));
            settle(&fixture, &mut cx);
            let label = format!("{language:?} at {width}");
            view.update(&mut cx, |view, cx| {
                view.show_page(SettingsSection::Language, cx)
            });
            settle(&fixture, &mut cx);
            cx.executor()
                .advance_clock(layout::PAGE_TRANSITION_DURATION);
            settle(&fixture, &mut cx);
            let language_page = bounds(&settings::section_id(SettingsSection::Language), &mut cx);
            let grid = bounds(settings::LANGUAGE_GRID_SELECTOR, &mut cx);
            assert!(
                grid.top() > language_page.top() && grid.bottom() <= language_page.bottom(),
                "the 2-column grid lies inside its page, below the heading: {label}"
            );
            let mut inside = vec![language_page, grid];
            view.update(&mut cx, |view, cx| {
                view.show_page(SettingsSection::Appearance, cx)
            });
            settle(&fixture, &mut cx);
            cx.executor()
                .advance_clock(layout::PAGE_TRANSITION_DURATION);
            settle(&fixture, &mut cx);
            let appearance = bounds(&settings::section_id(SettingsSection::Appearance), &mut cx);
            inside.push(appearance);
            let mut previews = Vec::new();
            for theme in [ThemeName::Light, ThemeName::Dark] {
                let card = bounds(&settings::theme_choice_id(theme), &mut cx);
                assert!(card.size.width > gpui::px(0.0), "{label}");
                // Below 600 px the window is far under its 1000 px minimum: the page keeps
                // its 240 px navigation column and the section shrinks to a sliver, so
                // only the window bounds are checked there.
                assert!(
                    width < 600.0
                        || (card.left() >= appearance.left() && card.right() <= appearance.right()),
                    "the theme card stays in its section: {label}: {card:?} in {appearance:?}"
                );
                previews.push(card.size.width);
                inside.push(card);
            }
            for control in WindowControl::ALL {
                inside.push(bounds(chrome::control_selector(control), &mut cx));
            }
            let viewport = f32::from(cx.update(|window, _| window.viewport_size()).width);
            assert!(
                (viewport - width).abs() <= 1.0,
                "{label}: viewport {viewport}"
            );
            for rect in inside {
                assert!(
                    f32::from(rect.left()) >= -1.0 && f32::from(rect.right()) <= viewport + 1.0,
                    "{label}: {rect:?} leaves the window"
                );
            }
            assert!(
                width < 600.0 || (f32::from(previews[0]) - f32::from(previews[1])).abs() <= 1.0,
                "both theme cards are as wide as each other: {label}"
            );
        }
    }
}

/// A window too low for the scan page, which then scrolls.
const LOW_WINDOW: f32 = 400.0;

fn offset_and_max(
    view: &gpui::Entity<settings::SettingsView>,
    cx: &mut VisualTestContext,
) -> (f32, f32) {
    view.read_with(cx, |view, _| {
        (
            -f32::from(view.scroll_handle().offset().y),
            f32::from(view.scroll_handle().max_offset().y),
        )
    })
}

/// Another page starts at its top, and so does a page shown again; a click on the link
/// of the page shown leaves it where it is. Neither a moved nor a resized window changes
/// the page.
#[gpui::test]
fn a_page_starts_at_its_top_and_its_own_link_keeps_its_place(cx: &mut TestAppContext) {
    let fixture = Fixture::with_roots(&["/media/a", "/media/b", "/media/c"]);
    let (window, mut cx) = open_settings(&fixture, cx);
    cx.simulate_resize(gpui::size(gpui::px(1000.0), gpui::px(LOW_WINDOW)));
    settle(&fixture, &mut cx);
    let view = settings_view(&window, &cx);
    let (_, max) = offset_and_max(&view, &mut cx);
    assert!(max > 0.0, "the scan page scrolls in a low window");
    let scroll_to = |offset: f32, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.scroll_handle()
                .set_offset(gpui::point(gpui::px(0.0), gpui::px(-offset)));
            cx.notify();
        });
        cx.run_until_parked();
    };

    scroll_to(max, &mut cx);
    click(
        &settings::nav_link_id(SettingsSection::Scan),
        &fixture,
        &mut cx,
    );
    assert_eq!(offset_and_max(&view, &mut cx).0, max, "its own link");

    for _ in 0..2 {
        cx.update(|window, cx| window.bounds_changed(cx));
        cx.run_until_parked();
    }
    cx.simulate_resize(gpui::size(gpui::px(1000.0), gpui::px(LOW_WINDOW - 20.0)));
    settle(&fixture, &mut cx);
    assert_eq!(
        view.read_with(&cx, |view, cx| view.page(cx)),
        SettingsSection::Scan,
        "a moved or resized window keeps the page"
    );

    click(
        &settings::nav_link_id(SettingsSection::Appearance),
        &fixture,
        &mut cx,
    );
    assert_eq!(offset_and_max(&view, &mut cx).0, 0.0, "another page");
    click(
        &settings::nav_link_id(SettingsSection::Scan),
        &fixture,
        &mut cx,
    );
    assert_eq!(offset_and_max(&view, &mut cx).0, 0.0, "shown again");
}

/// The end of a page: the page's bottom padding (`py-6`) stays below its card.
#[gpui::test]
fn the_end_of_a_page_keeps_its_bottom_padding(cx: &mut TestAppContext) {
    let fixture = Fixture::with_roots(&["/media/a", "/media/b", "/media/c"]);
    let (window, mut cx) = open_settings(&fixture, cx);
    cx.simulate_resize(gpui::size(gpui::px(1000.0), gpui::px(LOW_WINDOW)));
    settle(&fixture, &mut cx);
    let view = settings_view(&window, &cx);
    let (_, max) = offset_and_max(&view, &mut cx);
    assert!(max > 0.0);
    view.update(&mut cx, |view, cx| {
        view.scroll_handle()
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(-max)));
        cx.notify();
    });
    settle(&fixture, &mut cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    let scan = bounds(section_selector(SettingsSection::Scan), &mut cx);
    assert_eq!(
        viewport.height - scan.bottom(),
        gpui::px(layout::PAGE_PADDING_BOTTOM)
    );
}

#[gpui::test]
fn clear_library_asks_first_and_no_closes_the_question(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::Danger, cx)
    });
    cx.run_until_parked();

    click(settings::CLEAR_LIBRARY_ID, &fixture, &mut cx);
    assert!(view.read_with(&cx, |view, cx| view.clear_modal().read(cx).is_open()));
    click(settings::CLEAR_CANCEL_ID, &fixture, &mut cx);
    assert!(!view.read_with(&cx, |view, cx| view.clear_modal().read(cx).is_open()));
    let cleared = fixture
        .backend
        .called_methods()
        .into_iter()
        .filter(|method| *method == "clear_library_data")
        .count();
    assert_eq!(cleared, 0);
    let status = window
        .read_with(&cx, |shell, cx| {
            shell
                .runtime()
                .read(cx)
                .model()
                .settings()
                .status(OperationSection::Danger)
                .loading
        })
        .unwrap();
    assert!(!status);
}

#[gpui::test]
fn the_theme_cards_and_the_language_grid_change_the_runtime(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::Appearance, cx)
    });
    cx.run_until_parked();

    click(
        &settings::theme_choice_id(ThemeName::Light),
        &fixture,
        &mut cx,
    );
    let theme = window
        .read_with(&cx, |shell, cx| shell.runtime().read(cx).model().theme())
        .unwrap();
    assert_eq!(theme, ThemeName::Light);

    click(
        &settings::nav_link_id(SettingsSection::Language),
        &fixture,
        &mut cx,
    );
    assert!(drawn(
        &settings::language_check_selector(Language::En),
        &mut cx
    ));
    assert!(!drawn(
        &settings::language_check_selector(Language::Pl),
        &mut cx
    ));
    click(
        &settings::language_option_id(Language::Pl),
        &fixture,
        &mut cx,
    );
    let language = window
        .read_with(&cx, |shell, cx| shell.runtime().read(cx).model().language())
        .unwrap();
    assert_eq!(language, Language::Pl);
    assert!(drawn(
        &settings::language_check_selector(Language::Pl),
        &mut cx
    ));
    assert!(!drawn(
        &settings::language_check_selector(Language::En),
        &mut cx
    ));
}

/// All 11 languages are rendered in a 2-column grid with deterministic E2E targets
/// (`@control:settings-language-<code>`), and keyboard navigation selects them.
#[gpui::test]
fn the_language_grid_shows_all_11_languages_in_two_columns_with_e2e_targets(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::Language, cx)
    });
    settle(&fixture, &mut cx);

    let first = bounds(&settings::language_option_id(Language::ALL[0]), &mut cx);
    let second = bounds(&settings::language_option_id(Language::ALL[1]), &mut cx);
    let third = bounds(&settings::language_option_id(Language::ALL[2]), &mut cx);
    assert_eq!(first.top(), second.top(), "two columns per row");
    assert!(
        second.left() > first.left(),
        "second column is to the right"
    );
    assert!(third.top() > first.top(), "third language starts row 2");
    assert_eq!(
        third.left(),
        first.left(),
        "row 2 col 0 aligns with row 1 col 0"
    );

    assert_eq!(Language::ALL.len(), 11);
    for language in Language::ALL {
        let id = settings::language_option_id(language);
        assert_eq!(id, format!("settings-language-{}", language.code()));
        assert!(drawn(&id, &mut cx), "{id} is drawn");
    }
}

fn focus(handle: &gpui::FocusHandle, cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.focus(handle, cx));
    cx.run_until_parked();
}

fn press(keys: &str, fixture: &Fixture, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    settle(fixture, cx);
}

/// A key pressed and released: GPUI's keyboard click (Enter, Space) fires on the release.
fn activate(key: &'static str, fixture: &Fixture, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse(key).expect("a key"),
    });
    settle(fixture, cx);
}

fn focused(handle: &gpui::FocusHandle, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| handle.is_focused(window))
}

/// The radios of `AppearanceSection.tsx`: the checked card is the group's one tab stop,
/// the arrows move the focus and the selection (wrapping), Space selects the focused card.
/// Tab leaves the group for the palette cards, the next group.
#[gpui::test]
fn the_theme_cards_are_one_tab_stop_driven_by_the_arrows(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::Appearance, cx)
    });
    cx.run_until_parked();
    let theme = |cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| shell.runtime().read(cx).model().theme())
            .unwrap()
    };
    let (dark, light, palette) = view.read_with(&cx, |view, _| {
        (
            view.theme_focus(ThemeName::Dark).clone(),
            view.theme_focus(ThemeName::Light).clone(),
            view.palette_focus(Palette::Indigo).clone(),
        )
    });

    focus(&dark, &mut cx);
    press("tab", &fixture, &mut cx);
    assert!(
        focused(&palette, &mut cx),
        "Tab leaves the group for the checked palette card"
    );
    press("shift-tab", &fixture, &mut cx);
    assert!(
        focused(&dark, &mut cx),
        "Shift+Tab lands on the checked card, not on Light"
    );

    press("left", &fixture, &mut cx);
    assert_eq!(theme(&cx), ThemeName::Light);
    assert!(focused(&light, &mut cx));
    press("down", &fixture, &mut cx);
    assert_eq!(theme(&cx), ThemeName::Dark, "the arrows wrap");
    assert!(focused(&dark, &mut cx));

    focus(&light, &mut cx);
    activate("space", &fixture, &mut cx);
    assert_eq!(theme(&cx), ThemeName::Light);
}

/// The 2-column Language grid radio group: arrows, Home, and End navigate and select
/// across the 11 languages, and the selected language is the grid's single tab stop.
#[gpui::test]
fn the_language_grid_navigates_and_picks_from_the_keyboard(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::Language, cx)
    });
    cx.run_until_parked();
    let language = |cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| shell.runtime().read(cx).model().language())
            .unwrap()
    };
    let first = view.read_with(&cx, |view, _| view.language_focus(Language::ALL[0]).clone());
    focus(&first, &mut cx);

    press("right", &fixture, &mut cx);
    assert_eq!(language(&cx), Language::ALL[1]);
    press("down", &fixture, &mut cx);
    assert_eq!(language(&cx), Language::ALL[3]);
    press("up", &fixture, &mut cx);
    assert_eq!(language(&cx), Language::ALL[1]);
    press("left", &fixture, &mut cx);
    assert_eq!(language(&cx), Language::ALL[0]);
    press("end", &fixture, &mut cx);
    assert_eq!(language(&cx), *Language::ALL.last().unwrap());
    press("home", &fixture, &mut cx);
    assert_eq!(language(&cx), Language::ALL[0]);
}

/// The anchors and the About legal disclosures: tab stops that Enter and Space activate.
#[gpui::test]
fn the_navigation_links_and_the_legal_summaries_answer_enter_and_space(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    let (about, license) = view.read_with(&cx, |view, cx| {
        (
            view.nav_focus(SettingsSection::About).clone(),
            view.legal_focus(LegalText::License, cx),
        )
    });
    assert!(about.tab_stop && license.tab_stop, "Tab reaches both");

    focus(&about, &mut cx);
    activate("enter", &fixture, &mut cx);
    cx.run_until_parked();
    assert_eq!(
        view.read_with(&cx, |view, cx| view.page(cx)),
        SettingsSection::About
    );
    assert!(!focused(&about, &mut cx), "the focus left the link");

    focus(&license, &mut cx);
    activate("space", &fixture, &mut cx);
    assert!(view.read_with(&cx, |view, cx| view.legal_open(LegalText::License, cx)));
    activate("enter", &fixture, &mut cx);
    assert!(!view.read_with(&cx, |view, cx| view.legal_open(LegalText::License, cx)));
}

/// The Split-Pane navigation rail (`232px` wide) with 3 groups (`General`, `Library`,
/// `System`) and `32px`-tall links (`RADII.sm`), beside the right canvas (`max 740px`).
#[gpui::test]
fn the_split_pane_rail_shows_three_groups_and_32px_links(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (_window, mut cx) = open_settings(&fixture, cx);
    assert_eq!(layout::SIDEBAR_WIDTH, 232.0);
    assert_eq!(layout::nav::LINK_HEIGHT, 32.0);
    assert_eq!(layout::nav::ICON_SIZE, 15.0);

    let sidebar = bounds(settings::SIDEBAR_SELECTOR, &mut cx);
    let topbar = bounds(settings::TOPBAR_SELECTOR, &mut cx);
    let scan = bounds(&settings::section_id(SettingsSection::Scan), &mut cx);

    assert_eq!(sidebar.left(), gpui::px(0.0));
    assert_eq!(sidebar.top(), gpui::px(0.0));
    assert_eq!(sidebar.size.width, gpui::px(layout::SIDEBAR_WIDTH));
    assert_eq!(topbar.left(), sidebar.right());
    assert_eq!(topbar.size.height, gpui::px(layout::TOPBAR_HEIGHT));
    assert_eq!(scan.top(), gpui::px(navigation::PAGE_TOP));
    assert!(scan.size.width <= gpui::px(layout::CONTENT_MAX_WIDTH + 0.5));

    let group_tops: Vec<_> = SettingsGroup::ALL
        .iter()
        .map(|group| bounds(settings::nav_group_selector(*group), &mut cx).top())
        .collect();
    assert!(
        group_tops.windows(2).all(|pair| pair[0] < pair[1]),
        "General < Library < System: {group_tops:?}"
    );
    let links: Vec<_> = SettingsSection::ALL
        .iter()
        .map(|section| bounds(&settings::nav_link_id(*section), &mut cx))
        .collect();
    for link in &links {
        assert_eq!(link.size.height, gpui::px(layout::nav::LINK_HEIGHT));
    }
    assert!(
        links.windows(2).all(|pair| pair[0].top() < pair[1].top()),
        "links follow D13 order from top to bottom"
    );
}

/// An activated link moves the focus to its page, which is no tab stop itself, and the
/// next Tab reaches the first control of that page. The page shows the focus ring after
/// a key, not after a click.
#[gpui::test]
fn an_activated_navigation_link_moves_the_focus_to_its_page(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    let (link, page, dark, first_language) = view.read_with(&cx, |view, _| {
        (
            view.nav_focus(SettingsSection::Appearance).clone(),
            view.page_focus().clone(),
            view.theme_focus(ThemeName::Dark).clone(),
            view.language_focus(Language::En).clone(),
        )
    });
    assert!(!page.tab_stop, "a page is not a tab stop");
    assert!(!drawn(settings::SECTION_FOCUS_RING_SELECTOR, &mut cx));

    // By keyboard.
    focus(&link, &mut cx);
    activate("enter", &fixture, &mut cx);
    assert!(focused(&page, &mut cx), "Enter moves the focus");
    assert_eq!(
        view.read_with(&cx, |view, cx| view.page(cx)),
        SettingsSection::Appearance
    );
    assert_eq!(
        bounds(&settings::section_id(SettingsSection::Appearance), &mut cx).top(),
        gpui::px(navigation::PAGE_TOP)
    );
    assert!(
        drawn(settings::SECTION_FOCUS_RING_SELECTOR, &mut cx),
        "the page shows where the keyboard is"
    );
    press("tab", &fixture, &mut cx);
    assert!(
        focused(&dark, &mut cx),
        "Tab enters the page at its first control, the checked theme card"
    );
    assert!(!drawn(settings::SECTION_FOCUS_RING_SELECTOR, &mut cx));

    // By pointer.
    click(
        &settings::nav_link_id(SettingsSection::Language),
        &fixture,
        &mut cx,
    );
    assert!(focused(&page, &mut cx), "a click moves the focus");
    assert_eq!(
        view.read_with(&cx, |view, cx| view.page(cx)),
        SettingsSection::Language
    );
    assert!(
        !drawn(settings::SECTION_FOCUS_RING_SELECTOR, &mut cx),
        "no ring after a pointer click"
    );
    press("tab", &fixture, &mut cx);
    assert!(
        focused(&first_language, &mut cx),
        "Tab enters the page at the active language grid cell"
    );
}

/// confirmationPresence.test.tsx "retains the root path through the remove confirmation
/// exit": the closed dialog keeps the path it asked about while it fades out, and the
/// next question shows its own root.
#[gpui::test]
fn the_remove_confirmation_keeps_its_path_while_it_fades_out(cx: &mut TestAppContext) {
    let fixture = Fixture::with_roots(&["/media/synthetic", "/media/other"]);
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    let shown = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.remove_dialog_path());
    let presence = |cx: &VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let modal = view.remove_modal().read(cx);
            (modal.is_open(), modal.is_present())
        })
    };
    let asked = |cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| {
                shell
                    .runtime()
                    .read(cx)
                    .model()
                    .settings()
                    .remove_root_confirm()
                    .map(str::to_owned)
            })
            .unwrap()
    };

    click(&settings::root_remove_id(0), &fixture, &mut cx);
    assert_eq!(presence(&cx), (true, true));
    assert_eq!(shown(&cx), "/media/synthetic");

    click(settings::REMOVE_CANCEL_ID, &fixture, &mut cx);
    assert_eq!(asked(&cx), None, "the model forgot the root");
    assert_eq!(
        presence(&cx),
        (false, true),
        "the dialog is closed and fades out"
    );
    assert!(
        drawn(settings::REMOVE_CONFIRM_ID, &mut cx),
        "it is still drawn"
    );
    assert_eq!(
        shown(&cx),
        "/media/synthetic",
        "with the path it asked about"
    );

    cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(presence(&cx), (false, false), "the fade has ended");
    assert!(!drawn(settings::REMOVE_CONFIRM_ID, &mut cx));

    click(&settings::root_remove_id(1), &fixture, &mut cx);
    assert_eq!(presence(&cx), (true, true));
    assert_eq!(
        shown(&cx),
        "/media/other",
        "the next question shows its own root"
    );
}

/// The two About legal disclosures use the shared `ui::disclosure::Disclosure`: a click
/// expands the text (`Busy::UiTransition`), a second click collapses it, and each keeps
/// its own state.
#[gpui::test]
fn a_click_on_a_legal_summary_unfolds_and_folds_its_text_alone(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    let to_end = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.show_page(SettingsSection::About, cx));
        cx.run_until_parked();
    };
    let state = |text: LegalText, cx: &mut VisualTestContext| {
        let open = view.read_with(cx, |view, cx| view.legal_open(text, cx));
        assert_eq!(
            drawn(&settings::legal_text_selector(text), cx),
            open,
            "{text:?}: the text is drawn only while unfolded (after collapse settles)"
        );
        open
    };
    let toggle = |text: LegalText, cx: &mut VisualTestContext| {
        to_end(cx);
        click(&settings::legal_summary_id(text), &fixture, cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(200));
        settle(&fixture, cx);
    };

    to_end(&mut cx);
    assert!(!state(LegalText::License, &mut cx) && !state(LegalText::Privacy, &mut cx));

    toggle(LegalText::License, &mut cx);
    assert!(state(LegalText::License, &mut cx), "a click unfolds");
    assert!(
        !state(LegalText::Privacy, &mut cx),
        "the other stays folded"
    );

    toggle(LegalText::Privacy, &mut cx);
    assert!(state(LegalText::License, &mut cx) && state(LegalText::Privacy, &mut cx));

    toggle(LegalText::License, &mut cx);
    assert!(!state(LegalText::License, &mut cx), "a second click folds");
    assert!(
        state(LegalText::Privacy, &mut cx),
        "the other stays unfolded"
    );

    toggle(LegalText::Privacy, &mut cx);
    assert!(!state(LegalText::License, &mut cx) && !state(LegalText::Privacy, &mut cx));
}

/// The tab order: Back to library, the 8 navigation links in order, the controls of the
/// page shown, and then the window controls overlay. Shift+Tab goes the same way back.
#[gpui::test]
fn tab_goes_through_the_header_the_navigation_and_then_the_page(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    let (links, page, dark, privacy) = view.read_with(&cx, |view, cx| {
        (
            SettingsSection::ALL.map(|section| view.nav_focus(section).clone()),
            view.page_focus().clone(),
            view.theme_focus(ThemeName::Dark).clone(),
            view.legal_focus(LegalText::Privacy, cx),
        )
    });
    /// Where the focus is.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Place {
        Header,
        Link(usize),
        /// On a control of the page shown.
        Page(SettingsSection),
    }
    let place = |cx: &mut VisualTestContext| {
        let shown = view.read_with(cx, |view, cx| view.page(cx));
        cx.update(|window, cx| {
            if let Some(index) = links.iter().position(|link| link.is_focused(window)) {
                return Place::Link(index);
            }
            if page.contains_focused(window, cx) {
                assert!(!page.is_focused(window), "a page is no tab stop");
                return Place::Page(shown);
            }
            Place::Header
        })
    };
    let last = SettingsSection::ALL.len() - 1;
    // A whole round from the first navigation link.
    let round = |cx: &mut VisualTestContext| {
        focus(&links[0], cx);
        let mut round = vec![place(cx)];
        loop {
            press("tab", &fixture, cx);
            let at = place(cx);
            if at == Place::Link(0) {
                break;
            }
            round.push(at);
            assert!(round.len() < 64, "Tab comes round: {round:?}");
        }
        round
    };

    for (section, controls) in [
        (SettingsSection::Appearance, None),
        (SettingsSection::ImportExport, Some(4)),
        (SettingsSection::Duplicates, Some(1)),
        (SettingsSection::Scan, None),
    ] {
        view.update(&mut cx, |view, cx| view.show_page(section, cx));
        settle(&fixture, &mut cx);
        let round = round(&mut cx);
        assert_eq!(
            round[..SettingsSection::ALL.len()],
            std::array::from_fn::<_, 8, _>(Place::Link),
            "the links in order: {round:?}"
        );
        let header = round
            .iter()
            .position(|at| *at == Place::Header)
            .expect("the round reaches the header");
        let on_page = &round[SettingsSection::ALL.len()..header];
        assert!(!on_page.is_empty(), "{section:?} has a control");
        assert!(
            on_page.iter().all(|at| *at == Place::Page(section)),
            "only the controls of {section:?}: {round:?}"
        );
        if let Some(count) = controls {
            assert_eq!(on_page.len(), count, "{section:?}: {round:?}");
        }
        assert!(
            round[header..].iter().all(|at| *at == Place::Header),
            "after the page only the header is left before the links: {round:?}"
        );
    }

    // The ends of the three parts.
    focus(&links[last], &mut cx);
    press("tab", &fixture, &mut cx);
    assert_eq!(
        place(&mut cx),
        Place::Page(SettingsSection::Scan),
        "after the last link, the first control of the page"
    );
    press("shift-tab", &fixture, &mut cx);
    assert_eq!(
        place(&mut cx),
        Place::Link(last),
        "and back to the last link"
    );
    focus(&links[0], &mut cx);
    press("shift-tab", &fixture, &mut cx);
    assert_eq!(place(&mut cx), Place::Header, "before the first link");
    press("tab", &fixture, &mut cx);
    assert_eq!(place(&mut cx), Place::Link(0));

    // From a page a link moved the focus to: forward into it, backwards to the links.
    focus(&links[SettingsSection::Appearance.index()], &mut cx);
    activate("enter", &fixture, &mut cx);
    assert!(focused(&page, &mut cx));
    press("tab", &fixture, &mut cx);
    assert!(focused(&dark, &mut cx), "the page's first control");
    press("shift-tab", &fixture, &mut cx);
    assert_eq!(
        place(&mut cx),
        Place::Link(last),
        "before the first control"
    );

    focus(&links[SettingsSection::About.index()], &mut cx);
    activate("enter", &fixture, &mut cx);
    focus(&privacy, &mut cx);
    // Replay tutorial sits below the legal disclosures as the final control of About.
    press("tab", &fixture, &mut cx);
    assert_eq!(
        place(&mut cx),
        Place::Page(SettingsSection::About),
        "replay tutorial is the last control of the About page"
    );
    press("tab", &fixture, &mut cx);
    assert_eq!(
        place(&mut cx),
        Place::Header,
        "after the last control of the page"
    );
}

/// The Split-Pane topbar is 44 px tall beside the 232 px sidebar, with the scrollable
/// canvas body directly underneath.
#[gpui::test]
fn the_settings_split_pane_topbar_and_body_span_the_right_canvas(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (_window, mut cx) = open_settings(&fixture, cx);
    let sidebar = bounds(settings::SIDEBAR_SELECTOR, &mut cx);
    let topbar = bounds(settings::TOPBAR_SELECTOR, &mut cx);
    let body = bounds(settings::BODY_SELECTOR, &mut cx);
    let viewport = cx.update(|window, _| window.viewport_size());
    assert_eq!(sidebar.size.width, gpui::px(layout::SIDEBAR_WIDTH));
    assert_eq!(sidebar.size.height, viewport.height);
    assert_eq!(topbar.left(), sidebar.right());
    assert_eq!(topbar.right(), viewport.width);
    assert_eq!(topbar.size.height, gpui::px(layout::TOPBAR_HEIGHT));
    assert_eq!(body.top(), topbar.bottom());
    assert_eq!(body.left(), sidebar.right());
    assert_eq!(body.right(), viewport.width);
    assert_eq!(body.bottom(), viewport.height);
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

/// Back to library button and scan root paths show their tooltips.
#[gpui::test]
fn the_back_button_and_the_root_paths_show_their_tooltips(cx: &mut TestAppContext) {
    use media_tagger_client::i18n::I18n;

    const ROOTS: &[&str] = &[
        "/media/synthetic",
        "/media/synthetic/a library with a long name/holiday pictures/2019/the summer by the sea/unsorted",
    ];
    let fixture = Fixture::with_roots(ROOTS);
    let (_window, mut cx) = open_settings(&fixture, cx);
    let en = I18n::new(Language::En);

    assert!(tooltip_on(
        settings::BACK_ID,
        &en.t("tooltips.backToLibrary"),
        &fixture,
        &mut cx
    ));
    for (index, root) in ROOTS.iter().enumerate() {
        assert!(
            tooltip_on(
                &settings::root_path_selector(index),
                root,
                &fixture,
                &mut cx
            ),
            "{root}"
        );
    }
}

/// Lets `duration` pass on the virtual clock and delivers the frame a fading or
/// appearing scrollbar asked for.
fn pass(duration: std::time::Duration, fixture: &Fixture, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(duration);
    settle(fixture, cx);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    settle(fixture, cx);
}

// The page's scroller of the Tauri interface (`overflow-y-auto` in `App.tsx`) shows
// WebKitGTK's overlay scrollbar; so does the unfolded text of the About section
// (`overflow-auto` in `AboutSection.tsx`).
#[gpui::test]
fn the_page_and_an_unfolded_text_have_overlay_scrollbars(cx: &mut TestAppContext) {
    use gpui::{point, px, ScrollDelta, ScrollEvent};
    use media_tagger_client::controls::scrollbar::{OVERLAY_APPEAR, OVERLAY_FADE, OVERLAY_HOLD};

    let fixture = Fixture::with_roots(&["/media/a", "/media/b", "/media/c"]);
    let (window, mut cx) = open_settings(&fixture, cx);
    cx.simulate_resize(gpui::size(px(1000.0), px(LOW_WINDOW)));
    settle(&fixture, &mut cx);
    let view = settings_view(&window, &cx);
    let bar = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.scrollbar().frame())
            .expect("the page scrolls")
    };
    let offset = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| -f32::from(view.scroll_handle().offset().y))
    };

    // At rest nothing is drawn, and the bar belongs to the scrolling body.
    let body = bounds(settings::BODY_SELECTOR, &mut cx);
    let section = bounds(
        settings::section_id(SettingsSection::Scan).as_ref(),
        &mut cx,
    );
    let rest = bar(&mut cx);
    assert_eq!(rest.opacity, 0.0);
    assert_eq!(rest.viewport, body);
    assert!(
        body.right() - section.right() >= px(layout::CONTENT_PADDING_X - 0.5),
        "content stays centered with horizontal padding and no scrollbar gutter"
    );

    // The wheel shows it.
    let max = view.read_with(&cx, |view, _| {
        f32::from(view.scroll_handle().max_offset().y)
    });
    assert!(
        max > 100.0,
        "the scan page scrolls in the low window: {max}"
    );
    cx.simulate_event(ScrollEvent {
        position: body.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-100.0))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    settle(&fixture, &mut cx);
    assert_eq!(offset(&mut cx), 100.0);
    pass(OVERLAY_APPEAR, &fixture, &mut cx);
    let shown = bar(&mut cx);
    assert_eq!(shown.opacity, 1.0);
    assert!(shown.thumb.top() > shown.track.top());

    // A press at the end of its track (clear of the 4px East / 8px SouthEast window
    // resize grips) goes to the end of the page, and the thumb is then dragged back
    // to the top; the page stays the one shown.
    let x = shown.zone.left() + px(2.0);
    let end = point(x, shown.track.bottom() - px(3.0));
    cx.simulate_mouse_move(end, None, Modifiers::none());
    cx.simulate_mouse_down(end, gpui::MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(offset(&mut cx), max);
    assert_eq!(
        view.read_with(&cx, |view, cx| view.page(cx)),
        SettingsSection::Scan
    );
    let top = point(x, shown.track.top() - px(400.0));
    cx.simulate_mouse_move(top, gpui::MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(offset(&mut cx), 0.0);
    assert_eq!(
        view.read_with(&cx, |view, cx| view.page(cx)),
        SettingsSection::Scan
    );
    cx.simulate_mouse_up(top, gpui::MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);

    // It rests and fades.
    pass(OVERLAY_HOLD + OVERLAY_FADE, &fixture, &mut cx);
    pass(std::time::Duration::from_millis(1), &fixture, &mut cx);
    assert_eq!(bar(&mut cx).opacity, 0.0);

    // The unfolded licence text scrolls on its own and has its own bar; a pointer
    // move over it shows that bar, not the page's.
    assert_eq!(
        view.read_with(&cx, |view, _| view
            .legal_scroll(LegalText::License)
            .bar
            .frame()),
        None
    );
    cx.simulate_resize(gpui::size(px(1000.0), px(900.0)));
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::About, cx)
    });
    cx.run_until_parked();
    click(
        &settings::legal_summary_id(LegalText::License),
        &fixture,
        &mut cx,
    );
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::About, cx)
    });
    settle(&fixture, &mut cx);
    pass(
        OVERLAY_HOLD + OVERLAY_FADE + OVERLAY_APPEAR,
        &fixture,
        &mut cx,
    );
    pass(std::time::Duration::from_millis(1), &fixture, &mut cx);
    let text = bounds(&settings::legal_text_selector(LegalText::License), &mut cx);
    let text_bar = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.legal_scroll(LegalText::License).bar.frame()
        })
        .expect("the text scrolls")
    };
    assert_eq!(text_bar(&mut cx).viewport, text);
    assert_eq!(text_bar(&mut cx).opacity, 0.0);
    assert_eq!(bar(&mut cx).opacity, 0.0);
    let visible = text.intersect(&body);
    cx.simulate_mouse_move(visible.center(), None, Modifiers::none());
    settle(&fixture, &mut cx);
    pass(OVERLAY_APPEAR, &fixture, &mut cx);
    assert_eq!(text_bar(&mut cx).opacity, 1.0);
    assert_eq!(bar(&mut cx).opacity, 0.0);

    // Folded and unfolded again, the text starts at its top.
    cx.simulate_event(ScrollEvent {
        position: visible.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-50.0))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    settle(&fixture, &mut cx);
    let text_offset = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            -f32::from(view.legal_scroll(LegalText::License).handle.offset().y)
        })
    };
    assert_eq!(text_offset(&mut cx), 50.0);
    for _ in 0..2 {
        view.update(&mut cx, |view, cx| {
            view.show_page(SettingsSection::About, cx)
        });
        cx.run_until_parked();
        click(
            &settings::legal_summary_id(LegalText::License),
            &fixture,
            &mut cx,
        );
    }
    assert!(view.read_with(&cx, |view, cx| view.legal_open(LegalText::License, cx)));
    assert_eq!(text_offset(&mut cx), 0.0);
}

/// "Add first folder" opens the scan page, highlighted, at its top, whatever page the
/// settings were left on; the settings button opens the page shown last.
#[gpui::test]
fn add_first_folder_opens_the_scan_page_and_the_settings_reopen_where_they_were_left(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::with_roots(&[]);
    let (window, mut cx) = open_settings(&fixture, cx);
    click(
        &settings::nav_link_id(SettingsSection::Duplicates),
        &fixture,
        &mut cx,
    );
    send(&window, RuntimeInput::CloseSettings, &mut cx);
    settle(&fixture, &mut cx);
    send(&window, RuntimeInput::OpenSettings, &mut cx);
    settle(&fixture, &mut cx);
    let view = settings_view(&window, &cx);
    assert_eq!(
        view.read_with(&cx, |view, cx| view.page(cx)),
        SettingsSection::Duplicates
    );
    assert_eq!(drawn_pages(&mut cx), [SettingsSection::Duplicates]);
    assert!(!view.read_with(&cx, |view, cx| view.highlights_scan(cx)));

    send(&window, RuntimeInput::CloseSettings, &mut cx);
    settle(&fixture, &mut cx);
    send(&window, RuntimeInput::OpenFirstFolderSettings, &mut cx);
    settle(&fixture, &mut cx);
    let view = settings_view(&window, &cx);
    assert!(view.read_with(&cx, |view, cx| view.highlights_scan(cx)));
    assert_eq!(drawn_pages(&mut cx), [SettingsSection::Scan]);
    assert_eq!(offset_and_max(&view, &mut cx).0, 0.0);
    assert_eq!(
        bounds(settings::SCAN_SECTION_SELECTOR, &mut cx).top(),
        gpui::px(navigation::PAGE_TOP),
        "the highlighted section is in view without a scroll"
    );
}

/// The palette cards (plan new-design-v2, D6): a radio group of their own beside the
/// theme cards. The checked card is the group's one tab stop, the arrows move the focus
/// and the palette (wrapping), Space selects the focused card, and every change is saved
/// with the other preferences.
#[gpui::test]
fn the_palette_cards_are_one_tab_stop_driven_by_the_arrows(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::Appearance, cx)
    });
    cx.run_until_parked();
    let palette = |cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| shell.runtime().read(cx).model().palette())
            .unwrap()
    };
    let (cards, dark, motion_first) = view.read_with(&cx, |view, cx| {
        (
            Palette::ALL.map(|palette| view.palette_focus(palette).clone()),
            view.theme_focus(ThemeName::Dark).clone(),
            view.motion_control()
                .read(cx)
                .focus_handle(0)
                .expect("System segment")
                .clone(),
        )
    });
    let [indigo, primer, obsidian, teal_coral] = cards;
    let saved = |fixture: &Fixture| fixture.prefs.load().palette_or_default();

    focus(&indigo, &mut cx);
    press("tab", &fixture, &mut cx);
    assert!(
        focused(&motion_first, &mut cx),
        "Tab leaves the palette group for the Motion segmented control"
    );
    press("shift-tab", &fixture, &mut cx);
    assert!(
        focused(&indigo, &mut cx),
        "Shift+Tab lands on the checked card, not on the last one"
    );

    press("right", &fixture, &mut cx);
    assert_eq!(palette(&cx), Palette::Primer);
    assert!(focused(&primer, &mut cx));
    assert_eq!(saved(&fixture), Palette::Primer, "the palette is saved");
    press("down", &fixture, &mut cx);
    assert_eq!(palette(&cx), Palette::Obsidian);
    assert!(focused(&obsidian, &mut cx));
    press("up", &fixture, &mut cx);
    press("left", &fixture, &mut cx);
    assert_eq!(palette(&cx), Palette::Indigo);
    press("left", &fixture, &mut cx);
    assert_eq!(palette(&cx), Palette::TealCoral, "the arrows wrap");
    assert!(focused(&teal_coral, &mut cx));
    assert_eq!(saved(&fixture), Palette::TealCoral);
    // The theme stays what it was.
    assert_eq!(
        fixture.prefs.load().theme_or_default(),
        ThemeName::Dark,
        "the palette leaves the theme"
    );

    // The checked card is now the group's tab stop.
    focus(&dark, &mut cx);
    press("tab", &fixture, &mut cx);
    assert!(focused(&teal_coral, &mut cx));

    focus(&primer, &mut cx);
    activate("space", &fixture, &mut cx);
    assert_eq!(palette(&cx), Palette::Primer);
    assert_eq!(saved(&fixture), Palette::Primer);
}

/// A click on a palette card draws the whole window in that palette: the active theme
/// of the window, the About brand logo, and the checked card follow the click, and the
/// mode stays the same; the choice is saved.
#[gpui::test]
fn a_click_on_a_palette_card_recolours_the_window_and_changes_the_logo(cx: &mut TestAppContext) {
    use media_tagger_client::theme::Theme;
    use media_tagger_gpui::ui::theme as ui_theme;

    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);

    for palette in [
        Palette::TealCoral,
        Palette::Obsidian,
        Palette::Primer,
        Palette::Indigo,
    ] {
        view.update(&mut cx, |view, cx| {
            view.show_page(SettingsSection::Appearance, cx)
        });
        settle(&fixture, &mut cx);
        click(&settings::palette_choice_id(palette), &fixture, &mut cx);
        assert_eq!(
            cx.update(|_, cx| ui_theme::active(cx)),
            Theme::new(palette, ThemeName::Dark),
            "the window draws in {palette:?}"
        );
        assert_eq!(fixture.prefs.load().palette_or_default(), palette);

        view.update(&mut cx, |view, cx| {
            view.show_page(SettingsSection::About, cx)
        });
        settle(&fixture, &mut cx);
        for other in Palette::ALL {
            assert_eq!(
                drawn(&settings::about_logo_selector(other), &mut cx),
                other == palette,
                "the About brand logo is {palette:?}'s, not {other:?}'s"
            );
        }
    }
}

/// Appearance -> Motion segmented control switches `System | Reduce | Full`, updates
/// `ui::motion::effective_reduce_motion`, and persists to `PrefsStore`.
#[gpui::test]
fn motion_preference_segmented_control_updates_runtime_and_persists(cx: &mut TestAppContext) {
    use media_tagger_gpui::ui::motion;

    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);
    view.update(&mut cx, |view, cx| {
        view.show_page(SettingsSection::Appearance, cx)
    });
    settle(&fixture, &mut cx);

    assert!(drawn(settings::MOTION_CONTROL_SELECTOR, &mut cx));
    let current = |cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| shell.runtime().read(cx).model().motion())
            .unwrap()
    };
    assert_eq!(current(&cx), MotionPreference::System);

    let system_handle = view.read_with(&cx, |view, cx| {
        view.motion_control()
            .read(cx)
            .focus_handle(0)
            .expect("System segment")
            .clone()
    });
    focus(&system_handle, &mut cx);
    press("right", &fixture, &mut cx);
    assert_eq!(current(&cx), MotionPreference::Reduce);
    assert_eq!(
        fixture.prefs.load().motion_or_default(),
        MotionPreference::Reduce
    );
    assert!(cx.update(|_, cx| motion::effective_reduce_motion(cx)));

    press("right", &fixture, &mut cx);
    assert_eq!(current(&cx), MotionPreference::Full);
    assert_eq!(
        fixture.prefs.load().motion_or_default(),
        MotionPreference::Full
    );
    assert!(!cx.update(|_, cx| motion::effective_reduce_motion(cx)));

    press("right", &fixture, &mut cx);
    assert_eq!(current(&cx), MotionPreference::System);
    assert_eq!(
        fixture.prefs.load().motion_or_default(),
        MotionPreference::System
    );
}

/// Switching settings pages starts the `110ms` cross-reveal when motion is enabled,
/// settles cleanly after `110ms`, and snaps in `0ms` under `MotionPreference::Reduce`.
#[gpui::test]
fn page_switch_uses_ui_transition_and_snaps_under_reduced_motion(cx: &mut TestAppContext) {
    use std::time::Duration;

    let fixture = Fixture::with_root();
    let (window, mut cx) = open_settings(&fixture, cx);
    let view = settings_view(&window, &cx);

    send(
        &window,
        RuntimeInput::SetMotionPreference(MotionPreference::Full),
        &mut cx,
    );
    settle(&fixture, &mut cx);
    assert!(
        !view.read_with(&cx, |view, _| view.page_transition_active()),
        "initial settled page has no transition running"
    );

    click(
        &settings::nav_link_id(SettingsSection::Appearance),
        &fixture,
        &mut cx,
    );
    assert!(view.read_with(&cx, |view, _| view.page_transition_active()));

    cx.executor().advance_clock(Duration::from_millis(120));
    settle(&fixture, &mut cx);
    assert!(
        !view.read_with(&cx, |view, _| view.page_transition_active()),
        "transition settles cleanly after 110ms"
    );

    // Reduced motion: instant snap, zero transition frames.
    send(
        &window,
        RuntimeInput::SetMotionPreference(MotionPreference::Reduce),
        &mut cx,
    );
    settle(&fixture, &mut cx);
    click(
        &settings::nav_link_id(SettingsSection::Language),
        &fixture,
        &mut cx,
    );
    assert!(
        !view.read_with(&cx, |view, _| view.page_transition_active()),
        "reduced motion starts no page transition"
    );
}

/// With zero attached folders, Scan settings renders the shared `EmptyState`.
#[gpui::test]
fn scan_settings_shows_empty_state_with_zero_roots(cx: &mut TestAppContext) {
    let fixture = Fixture::with_roots(&[]);
    let (_window, mut cx) = open_settings(&fixture, cx);
    assert!(drawn(settings::SCAN_EMPTY_SELECTOR, &mut cx));
}

/// A page starts below the Split-Pane topbar, by the content's top padding (`44 + 12 = 56px`).
#[gpui::test]
fn a_page_starts_below_the_topbar(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (_window, mut cx) = open_settings(&fixture, cx);
    let topbar = bounds(settings::TOPBAR_SELECTOR, &mut cx);
    let scan = bounds(&settings::section_id(SettingsSection::Scan), &mut cx);
    assert_eq!(scan.top(), gpui::px(navigation::PAGE_TOP));
    assert_eq!(
        scan.top() - topbar.bottom(),
        gpui::px(layout::CONTENT_PADDING_TOP)
    );
}

/// Regression: every row of the 2-column Language grid — including the final row with
/// only `Čeština` + an empty right-hand spacer — keeps an identical 50%/50% column split.
#[gpui::test]
fn language_grid_keeps_uniform_column_split_across_all_six_rows(cx: &mut TestAppContext) {
    let fixture = Fixture::with_root();
    let (_window, mut cx) = open_settings(&fixture, cx);
    click(
        &settings::nav_link_id(SettingsSection::Language),
        &fixture,
        &mut cx,
    );

    let en = bounds("settings-language-en", &mut cx);
    let cs = bounds("settings-language-cs", &mut cx);
    assert!(
        (f32::from(cs.right()) - f32::from(en.right())).abs() <= 1.0,
        "last row Čeština right edge ({:?}) must match first row English ({:?})",
        cs.right(),
        en.right()
    );

    let split_x = f32::from(en.right());
    for chunk in Language::ALL.chunks(layout::language::COLUMNS) {
        let left_id = settings::language_option_id(chunk[0]);
        let left = bounds(&left_id, &mut cx);
        assert!(
            (f32::from(left.right()) - split_x).abs() <= 1.0,
            "{left_id} right edge ({:?}) deviated from 50% split ({split_x})",
            left.right()
        );
        if let Some(&right_lang) = chunk.get(1) {
            let right_id = settings::language_option_id(right_lang);
            let right = bounds(&right_id, &mut cx);
            assert!(
                (f32::from(right.left()) - split_x).abs() <= 1.0,
                "{right_id} left edge ({:?}) deviated from 50% split ({split_x})",
                right.left()
            );
        }
    }
}

/// Regression: clicking `Show more` / `Show less` on Scan settings smoothly expands and
/// collapses the extra roots drawer over `150ms` / `110ms`, settles cleanly, and snaps
/// in `0ms` under reduced motion.
#[gpui::test]
fn scan_show_more_animates_extra_roots_height_and_snaps_under_reduced_motion(
    cx: &mut TestAppContext,
) {
    use media_tagger_client::prefs::MotionPreference;

    const ROOTS: [&str; 5] = ["/media/a", "/media/b", "/media/c", "/media/d", "/media/e"];
    let fixture = Fixture::with_roots(&ROOTS);
    let (window, mut cx) = open_settings(&fixture, cx);

    assert!(cx.debug_bounds("settings-scan-extra-roots").is_none());

    // Expand: frame 0 measures height, mid-flight clips between 0 and full height, 160ms settles.
    click(settings::EXPAND_ROOTS_ID, &fixture, &mut cx);
    pass(std::time::Duration::from_millis(75), &fixture, &mut cx);
    let mid_open = bounds("settings-scan-extra-roots", &mut cx);
    pass(std::time::Duration::from_millis(90), &fixture, &mut cx);
    let full_open = bounds("settings-scan-extra-roots", &mut cx);
    assert!(
        mid_open.size.height > gpui::px(0.0) && mid_open.size.height < full_open.size.height,
        "Show more expands smoothly: mid={:?} full={:?}",
        mid_open.size.height,
        full_open.size.height
    );

    // Collapse: mid-flight shrinks between 0 and full height, past 110ms unmounts.
    click(settings::EXPAND_ROOTS_ID, &fixture, &mut cx);
    pass(std::time::Duration::from_millis(55), &fixture, &mut cx);
    let mid_close = bounds("settings-scan-extra-roots", &mut cx);
    assert!(
        mid_close.size.height > gpui::px(0.0) && mid_close.size.height < full_open.size.height,
        "Show less collapses smoothly: mid={:?} full={:?}",
        mid_close.size.height,
        full_open.size.height
    );
    pass(std::time::Duration::from_millis(70), &fixture, &mut cx);
    assert!(cx.debug_bounds("settings-scan-extra-roots").is_none());

    // Reduced motion: snaps in 0ms both ways.
    send(
        &window,
        RuntimeInput::SetMotionPreference(MotionPreference::Reduce),
        &mut cx,
    );
    settle(&fixture, &mut cx);
    click(settings::EXPAND_ROOTS_ID, &fixture, &mut cx);
    assert_eq!(
        bounds("settings-scan-extra-roots", &mut cx).size.height,
        full_open.size.height
    );
    click(settings::EXPAND_ROOTS_ID, &fixture, &mut cx);
    assert!(cx.debug_bounds("settings-scan-extra-roots").is_none());
}

/// Regression (BUG-25a): collapsing the extra scan-roots drawer tracks `panel_focus` on
/// its collapsing container so focus evacuates back to `Show more` and Tab / Shift+Tab
/// skip the collapsing root rows throughout the 110ms exit transition.
#[gpui::test]
fn closing_extra_scan_roots_drawer_evacuates_focus_and_blocks_tab_during_collapse(
    cx: &mut TestAppContext,
) {
    const ROOTS: [&str; 5] = ["/media/a", "/media/b", "/media/c", "/media/d", "/media/e"];
    let fixture = Fixture::with_roots(&ROOTS);
    let (window, mut cx) = open_settings(&fixture, cx);

    click(settings::EXPAND_ROOTS_ID, &fixture, &mut cx);
    pass(std::time::Duration::from_millis(160), &fixture, &mut cx);
    assert!(cx.debug_bounds("settings-scan-extra-roots").is_some());

    let (panel_focus, trigger_focus) = settings_view(&window, &cx).read_with(&cx, |page, cx| {
        let disclosure = page.roots_disclosure().read(cx);
        (
            disclosure.panel_focus().clone(),
            gpui::Focusable::focus_handle(disclosure, cx),
        )
    });

    // Move focus into an extra root row by Shift+Tabbing backward from the Show less button.
    cx.update(|window, cx| window.focus(&trigger_focus, cx));
    settle(&fixture, &mut cx);
    cx.simulate_keystrokes("shift-tab");
    settle(&fixture, &mut cx);
    assert!(
        cx.update(|window, cx| panel_focus.contains_focused(window, cx)),
        "Shift+Tab from Show less must enter the expanded extra roots drawer"
    );

    // Begin collapsing (110ms): focus must evacuate immediately to `trigger_focus` (`Show more`),
    // and Shift+Tab / Tab during collapse must skip every control inside `panel_focus`.
    click(settings::EXPAND_ROOTS_ID, &fixture, &mut cx);
    pass(std::time::Duration::from_millis(55), &fixture, &mut cx);
    assert!(
        cx.debug_bounds("settings-scan-extra-roots").is_some(),
        "extra roots drawer stays mounted mid-close"
    );
    assert!(
        !cx.update(|window, cx| panel_focus.contains_focused(window, cx)),
        "collapsing extra roots drawer must evacuate focus"
    );

    cx.update(|window, cx| window.focus(&trigger_focus, cx));
    settle(&fixture, &mut cx);
    cx.simulate_keystrokes("shift-tab");
    settle(&fixture, &mut cx);
    assert!(
        !cx.update(|window, cx| panel_focus.contains_focused(window, cx)),
        "Shift+Tab must skip the collapsing extra roots drawer"
    );
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    assert!(
        !cx.update(|window, cx| panel_focus.contains_focused(window, cx)),
        "Tab must skip the collapsing extra roots drawer"
    );

    pass(std::time::Duration::from_millis(80), &fixture, &mut cx);
    assert!(cx.debug_bounds("settings-scan-extra-roots").is_none());
}
