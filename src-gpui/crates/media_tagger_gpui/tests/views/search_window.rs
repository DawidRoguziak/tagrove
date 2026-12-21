//! The search header in the window (epic E12): typing opens the suggestion list, keys
//! and the pointer pick a suggestion, Enter and the controls submit, Ctrl+K focuses the
//! field, Escape closes the list, a refused submit shows its message. The scripted
//! backend runs on the deterministic executor, so the suggestion searches do too.

use crate::support::{search_helpers::field_focused, search_helpers::text};
use std::sync::Arc;

use gpui::{HeadlessAppContext, Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use media_tagger_client::{
    backend::{fake::Call, FakeBackend, MediaKind, MetaFilter},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    prefs::MemoryPrefsStore,
    runtime::RuntimeConfig,
    scenario::ScenarioSearch,
    search::{split_draft, ChipKind, SearchFilterValidationError},
    theme::ThemeName,
};
use media_tagger_core::models::{StartAssetQueryResult, TagListPage};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui::assets::Assets,
    views::{search, shell::ShellView},
    window::{
        init_application, open_main_window, open_main_window_started, ShellStart, WINDOW_SIZE,
    },
};

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
}

impl Fixture {
    fn new(tags: &[&str]) -> Self {
        let backend = Arc::new(FakeBackend::new());
        let items: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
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
            .on_list_tags(move |_, _, _| {
                Ok(TagListPage::of_names(items.clone(), items.len() as i64))
            })
            .on_scan_startup_roots(|| Ok(None))
            .on_list_scan_roots(|| Ok(Vec::new()));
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

    /// The query requests the backend got, oldest first.
    fn queries(&self) -> Vec<media_tagger_client::backend::AssetQueryRequest> {
        self.backend
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::StartAssetQuery { request } => Some(request),
                _ => None,
            })
            .collect()
    }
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
    // Focus events reach their listeners only in an active window.
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    (window, cx)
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

fn selector(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}

fn options(cx: &mut VisualTestContext) -> usize {
    (0..10)
        .take_while(|index| {
            let selector: &'static str =
                Box::leak(search::option_selector(*index).into_boxed_str());
            cx.debug_bounds(selector).is_some()
        })
        .count()
}

fn type_text(fixture: &Fixture, text: &str, cx: &mut VisualTestContext) {
    cx.simulate_input(text);
    settle(fixture, cx);
}

fn key(fixture: &Fixture, keystroke: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keystroke);
    settle(fixture, cx);
}

#[gpui::test]
fn ctrl_k_focuses_the_field_and_typing_opens_the_suggestions(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat", "dog"]);
    let (window, mut cx) = open(&fixture, cx);
    assert!(!field_focused(&window, &mut cx));

    key(&fixture, "ctrl-k", &mut cx);
    assert!(field_focused(&window, &mut cx));
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_none());

    type_text(&fixture, "ca", &mut cx);
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_some());
    assert_eq!(options(&mut cx), 3);
    assert_eq!(fixture.queries().len(), 1, "typing applies nothing");

    key(&fixture, "escape", &mut cx);
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_none());
    assert!(
        field_focused(&window, &mut cx),
        "Escape keeps the focus in the field"
    );
    assert_eq!(text(&window, &mut cx), "ca");
}

/// Tab into the field selects the whole input, as WebKit does for an `input`, and the
/// list shows the suggestions of the token at the start of the selection: the Tauri
/// field reads its caret from `selectionStart`. The open quote keeps both tokens in the
/// input instead of making the first a chip.
#[gpui::test]
fn tab_into_the_field_selects_the_draft_and_the_list_follows_the_selection_start(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(&["camera", "car", "cat", "dog", "door"]);
    let (window, mut cx) = open(&fixture, cx);
    let selection = |cx: &mut VisualTestContext| {
        window
            .update(cx, |shell, _, cx| {
                let gallery = shell.gallery().expect("the gallery").read(cx);
                gallery.search().read(cx).input().read(cx).selection()
            })
            .unwrap()
    };
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "\"ca do", &mut cx);
    assert!(cx.debug_bounds(search::CHIPS_SELECTOR).is_none());
    assert_eq!(options(&mut cx), 2, "dog and door");

    key(&fixture, "tab", &mut cx);
    assert!(!field_focused(&window, &mut cx));
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_none());
    key(&fixture, "shift-tab", &mut cx);

    assert!(field_focused(&window, &mut cx));
    assert_eq!(selection(&mut cx).range(), 0..6);
    assert_eq!(
        options(&mut cx),
        3,
        "camera, car and cat: the token at the start"
    );

    // A selection made in the focused field moves the list the same way.
    key(&fixture, "end", &mut cx);
    assert_eq!(options(&mut cx), 2);
    key(&fixture, "ctrl-a", &mut cx);
    assert_eq!(selection(&mut cx).range(), 0..6);
    assert_eq!(options(&mut cx), 3);

    // Ctrl+K is a focus from code: the draft stays as it was left.
    key(&fixture, "end", &mut cx);
    key(&fixture, "tab", &mut cx);
    key(&fixture, "ctrl-k", &mut cx);
    assert!(field_focused(&window, &mut cx));
    assert_eq!(selection(&mut cx).range(), 6..6);
    assert_eq!(options(&mut cx), 2);

    // Typing over the selection Tab made replaces the draft.
    key(&fixture, "tab", &mut cx);
    key(&fixture, "shift-tab", &mut cx);
    type_text(&fixture, "d", &mut cx);
    assert_eq!(text(&window, &mut cx), "d");
}

#[gpui::test]
fn arrows_and_enter_pick_a_suggestion_and_a_second_enter_submits(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "dog -ca", &mut cx);
    assert_eq!(options(&mut cx), 3);

    key(&fixture, "down", &mut cx);
    key(&fixture, "enter", &mut cx);
    assert_eq!(text(&window, &mut cx), "dog -car ");
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_none());
    assert_eq!(fixture.queries().len(), 1);

    key(&fixture, "enter", &mut cx);
    let query = fixture.queries().pop().expect("a query");
    assert_eq!(fixture.queries().len(), 2);
    assert_eq!(
        (query.tags_and, query.tags_not),
        (vec!["dog".to_owned()], vec!["car".to_owned()])
    );
}

#[gpui::test]
fn a_press_on_a_suggestion_picks_it_and_keeps_the_focus(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "ca", &mut cx);
    let third = cx
        .debug_bounds(Box::leak(search::option_selector(2).into_boxed_str()))
        .expect("the third suggestion")
        .center();
    cx.simulate_click(third, Modifiers::none());
    settle(&fixture, &mut cx);
    // The picked tag ends the draft, so a space follows and it is a chip (D15).
    assert_eq!(text(&window, &mut cx), "cat ");
    assert!(cx
        .debug_bounds(selector(search::chip_selector(0)))
        .is_some());
    assert!(field_focused(&window, &mut cx));
}

#[gpui::test]
fn the_controls_submit_and_clear_resets_the_header(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "tags:2", &mut cx);
    let submit = cx.debug_bounds(search::SUBMIT_ID).expect("Search").center();
    cx.simulate_click(submit, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(
        fixture.queries().pop().expect("a query").meta_filter,
        Some(MetaFilter::HasNoTags { tag_count: 2 })
    );

    let favorites = cx
        .debug_bounds(search::FAVORITES_ID)
        .expect("favourites")
        .center();
    cx.simulate_click(favorites, Modifiers::none());
    settle(&fixture, &mut cx);
    let query = fixture.queries().pop().expect("a query");
    assert!(query.favorites_only);
    assert_eq!(
        query.meta_filter,
        Some(MetaFilter::HasNoTags { tag_count: 2 })
    );

    window
        .update(&mut cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery.search().read(cx).kind_control().clone()
        })
        .unwrap()
        .update(&mut cx, |control, cx| {
            cx.emit(media_tagger_gpui::ui::segmented::SegmentedEvent::Change(
                "video".into(),
            ));
            let _ = control;
        });
    settle(&fixture, &mut cx);
    assert_eq!(
        fixture.queries().pop().expect("a query").kind,
        Some(MediaKind::Video)
    );

    let clear = cx.debug_bounds(search::CLEAR_ID).expect("Clear").center();
    cx.simulate_click(clear, Modifiers::none());
    settle(&fixture, &mut cx);
    let query = fixture.queries().pop().expect("a query");
    assert_eq!(
        (query.kind, query.favorites_only, query.meta_filter),
        (None, false, None)
    );
    assert_eq!(text(&window, &mut cx), "");
    assert!(
        field_focused(&window, &mut cx),
        "Clear gives the focus back to the field"
    );
}

#[gpui::test]
fn a_refused_submit_shows_its_message_until_the_draft_changes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "gN:", &mut cx);
    key(&fixture, "enter", &mut cx);
    assert!(cx.debug_bounds(search::VALIDATION_SELECTOR).is_some());
    assert_eq!(fixture.queries().len(), 1);
    let error = window
        .update(&mut cx, |shell, _, cx| {
            shell.runtime().read(cx).model().search().validation_error()
        })
        .unwrap();
    assert_eq!(
        error,
        Some(SearchFilterValidationError::GroupNameMissingValue)
    );
    type_text(&fixture, "x", &mut cx);
    assert!(cx.debug_bounds(search::VALIDATION_SELECTOR).is_none());
}

#[gpui::test]
fn operators_and_group_names_open_no_list_and_enter_submits_them(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["tags", "tagstone", "trip-2026"]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "gN:Trip 2026", &mut cx);
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_none());
    key(&fixture, "enter", &mut cx);
    assert_eq!(text(&window, &mut cx), "gN:Trip 2026");
    assert_eq!(
        fixture.queries().pop().expect("a query").meta_filter,
        Some(MetaFilter::GroupName {
            group_name: "trip 2026".into()
        })
    );
}

/// The `search-suggestions` state through the headless renderer: the list below the
/// field, its first option in the active colours. Skipped without a GPU or software
/// driver; `MEDIATAGGER_GPUI_SCREENSHOT_DIR` keeps the picture.
#[test]
fn the_suggestion_list_renders_below_the_field() {
    if gpui_platform::current_headless_renderer().is_err() {
        if std::env::var_os("MEDIATAGGER_GPUI_REQUIRE_RENDERER").is_some() {
            panic!("no headless renderer");
        }
        eprintln!("skipped: no GPU adapter for the headless renderer");
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    let fixture = Fixture::new(&["camera", "car", "cat", "dog"]);
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window_started(
                profile::E2E,
                fixture.parts(),
                ShellStart {
                    search: Some(ScenarioSearch {
                        input: "ca",
                        kind: None,
                        focus: true,
                    }),
                    ..ShellStart::default()
                },
                cx,
            )
        })
        .expect("open the main window");
    cx.update(|cx| {
        window
            .update(cx, |shell, window, cx| {
                shell.runtime().update(cx, |runtime, cx| {
                    runtime.send(
                        media_tagger_client::runtime::RuntimeInput::SetMotionPreference(
                            media_tagger_client::prefs::MotionPreference::Reduce,
                        ),
                        cx,
                    );
                });
                window.activate_window();
            })
            .ok();
    });
    for _ in 0..4 {
        loop {
            cx.run_until_parked();
            if fixture.executor.run_all() == 0 {
                break;
            }
        }
    }
    let image = cx
        .capture_screenshot(window.into())
        .expect("capture the window");
    if let Some(dir) = std::env::var_os("MEDIATAGGER_GPUI_SCREENSHOT_DIR") {
        let target = std::path::PathBuf::from(dir).join("search-suggestions-headless.png");
        image.save(&target).expect("write the screenshot");
        eprintln!("screenshot: {}", target.display());
    }
    let open = cx.update(|cx| {
        window
            .read_with(cx, |shell, cx| {
                let gallery = shell.gallery().expect("the gallery").read(cx);
                let combobox = gallery.search().read(cx).combobox();
                (combobox.popup(), combobox.items().len())
            })
            .expect("the window is open")
    });
    assert_eq!(open, (true, 3));
    // The first option is active: its fill is `primary` at 12 % over the list's
    // `surface_container_low`, just inside the list below the capsule.
    let roles = media_tagger_client::theme::Theme::from(ThemeName::Dark)
        .tokens()
        .roles;
    let alpha = f32::from(roles.accent_subtle.a) / 255.0;
    let over = |top: u8, under: u8| f32::from(top) * alpha + f32::from(under) * (1.0 - alpha);
    let under = roles.bg_elevated;
    let active = [
        over(roles.accent_subtle.r, under.r),
        over(roles.accent_subtle.g, under.g),
        over(roles.accent_subtle.b, under.b),
    ];
    let scale = image.width() as f32 / WINDOW_SIZE.0;
    let pixel = image
        .get_pixel((600.0 * scale) as u32, (60.0 * scale) as u32)
        .0;
    for (drawn, expected) in pixel.iter().zip(active) {
        assert!(
            (f32::from(*drawn) - expected).abs() <= 2.0,
            "{pixel:?} against {active:?}"
        );
    }
}

/// The `search-suggestions` start state in a window that never becomes active, as on
/// the comparison harness's display without a window manager: the scripted focus
/// still opens the list (WebKit sends `focusin` there too), and the frame keeps its
/// normal border until the window is active (`focus-within` needs an active window).
#[gpui::test]
fn a_scenario_focus_opens_the_list_in_an_inactive_window(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat", "dog"]);
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window_started(
                profile::E2E,
                fixture.parts(),
                ShellStart {
                    search: Some(ScenarioSearch {
                        input: "ca",
                        kind: None,
                        focus: true,
                    }),
                    ..ShellStart::default()
                },
                cx,
            )
        })
        .expect("open the main window");
    cx.update(|cx| {
        media_tagger_gpui::ui::motion::set_active(
            media_tagger_client::prefs::MotionPreference::Reduce,
            cx,
        );
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    settle(&fixture, &mut cx);
    assert!(!cx.update(|window, _| window.is_window_active()));

    assert!(field_focused(&window, &mut cx));
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_some());
    assert_eq!(options(&mut cx), 3);
    let highlighted = |window: &WindowHandle<ShellView>, cx: &mut VisualTestContext| {
        window
            .update(cx, |shell, window, cx| {
                let gallery = shell.gallery().expect("the gallery").read(cx);
                gallery.search().read(cx).frame_highlighted(window, cx)
            })
            .unwrap()
    };
    assert!(!highlighted(&window, &mut cx));

    cx.update(|window, _| window.activate_window());
    settle(&fixture, &mut cx);
    assert!(highlighted(&window, &mut cx));
    assert_eq!(options(&mut cx), 3, "the activation keeps the list");
}

/// The input's box (and the list hanging below it) starts after the 14 pixel
/// magnifier, 31 pixels into the search field (Design System v3.1).
#[gpui::test]
fn the_input_and_the_list_start_31_pixels_into_the_field(cx: &mut TestAppContext) {
    // The border, 10 px left padding, 14 px magnifier and 6 px gap.
    assert_eq!(media_tagger_client::search::layout::field::ICON_SIZE, 14.0);
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (_window, mut cx) = open(&fixture, cx);

    // Unfocused and empty: the Ctrl K hint is shown as a 20 px mono badge.
    let hint = cx.debug_bounds(search::HINT_SELECTOR).expect("the hint");
    assert_eq!(f32::from(hint.size.height), 20.0);

    key(&fixture, "ctrl-k", &mut cx);
    // Once focused, the Ctrl K hint hides.
    assert!(cx.debug_bounds(search::HINT_SELECTOR).is_none());
    type_text(&fixture, "ca", &mut cx);

    let field = cx.debug_bounds(search::FIELD_SELECTOR).expect("the field");
    let frame = cx.debug_bounds(search::FRAME_ID).expect("the frame");
    let input = cx.debug_bounds(search::INPUT_SELECTOR).expect("the input");
    let list = cx.debug_bounds(search::LIST_SELECTOR).expect("the list");
    // The search slot is at most 560 pixels wide (Design System v3.1).
    assert!(f32::from(field.size.width) <= 560.0, "{field:?}");
    let offset = f32::from(input.origin.x - field.origin.x);
    assert_eq!(offset, 31.0);
    assert_eq!(
        offset,
        media_tagger_client::search::layout::field::input_left()
    );
    // The popover aligns to the full search field frame (`FRAME_ID`), not the shrinking input.
    assert!(
        (f32::from(list.origin.x) - f32::from(frame.origin.x)).abs() <= 1.5,
        "list={list:?}, frame={frame:?}"
    );
    assert!(
        (f32::from(list.right()) - f32::from(frame.right())).abs() <= 1.5,
        "list={list:?}, frame={frame:?}"
    );
    assert!(list.origin.y >= frame.bottom());
    assert!(f32::from(list.size.width) >= 240.0, "{list:?}");
}

/// The dividers between the groups of the tools row are drawn: one pixel lines in
/// `outline_variant`, 14 pixels high, in the middle of the row. Skipped without a GPU or
/// software driver.
#[test]
fn the_tools_divider_is_drawn() {
    if gpui_platform::current_headless_renderer().is_err() {
        if std::env::var_os("MEDIATAGGER_GPUI_REQUIRE_RENDERER").is_some() {
            panic!("no headless renderer");
        }
        eprintln!("skipped: no GPU adapter for the headless renderer");
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    let fixture = Fixture::new(&["camera"]);
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, fixture.parts(), cx)
        })
        .expect("open the main window");
    for _ in 0..4 {
        loop {
            cx.run_until_parked();
            if fixture.executor.run_all() == 0 {
                break;
            }
        }
    }
    let image = cx
        .capture_screenshot(window.into())
        .expect("capture the window");
    let scale = (image.width() as f32 / WINDOW_SIZE.0).round() as u32;
    let roles = media_tagger_client::theme::Theme::from(ThemeName::Dark)
        .tokens()
        .roles;
    let alpha = f32::from(roles.border_subtle.a) / 255.0;
    let blend = |top: u8, under: u8| {
        (f32::from(top) * alpha + f32::from(under) * (1.0 - alpha)).round() as u8
    };
    let line = [
        blend(roles.border_subtle.r, roles.bg_sidebar.r),
        blend(roles.border_subtle.g, roles.bg_sidebar.g),
        blend(roles.border_subtle.b, roles.bg_sidebar.b),
        0xff,
    ];
    let near_line = |pixel: [u8; 4]| {
        pixel
            .iter()
            .zip(line)
            .all(|(a, b)| (i32::from(*a) - i32::from(b)).abs() <= 2)
    };
    // Row 2 of the docked header runs from y 44 to 80 (center y 62), so its 14 px
    // divider spans y 55..69. Scan x 220..300 (past the SegmentedControl right border,
    // before the tag list launcher) for the filled 1 px column.
    let columns: Vec<u32> = (220 * scale..300 * scale)
        .filter(|x| {
            (57 * scale..67 * scale).all(|y| near_line(image.get_pixel(*x, y).0))
                && !near_line(image.get_pixel(*x, 51 * scale).0)
        })
        .collect();
    // Runs of adjacent columns: one per divider. The one divider stands between the
    // media kind and the tag list (the item count and the divider before it are gone).
    let mut runs: Vec<Vec<u32>> = Vec::new();
    for x in &columns {
        match runs.last_mut() {
            Some(run) if run.last() == Some(&(x - 1)) => run.push(*x),
            _ => runs.push(vec![*x]),
        }
    }
    assert_eq!(runs.len(), 1, "one divider: {columns:?}");
    for run in &runs {
        assert_eq!(
            run.len() as u32,
            scale,
            "one logical divider column, filled: {columns:?}"
        );
    }
}

/// `role="listbox"` with `aria-label={listboxAriaLabel}` of `SearchSuggestionsList`: the
/// header's suggestion list is named by `search.tagSuggestions` (`SearchTagatorWrapper`)
/// in the language of the interface, and it is drawn while it has options (epic E19,
/// keyboard and accessibility review).
#[gpui::test]
fn the_suggestion_list_has_the_translated_name_of_the_header_list(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat", "dog"]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "ca", &mut cx);
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_some());
    let label = window
        .update(&mut cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery.search().read(cx).suggestion_list_label(cx)
        })
        .unwrap();
    assert_eq!(label.as_ref(), "Tag suggestions");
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

/// The `title` attributes of `AppGalleryView`, `WindowControls`, `SearchTagatorWrapper`,
/// `TagListSearchLauncher` and `TileSizeSlider`, as tooltips with the same texts.
#[gpui::test]
fn the_header_controls_show_their_tooltips(cx: &mut TestAppContext) {
    use media_tagger_client::i18n::I18n;
    use media_tagger_gpui::{
        ui::tooltip::TOOLTIP_SELECTOR,
        views::{gallery, tag_list},
    };

    let fixture = Fixture::new(&[]);
    let (_window, mut cx) = open(&fixture, cx);
    let en = I18n::new(Language::En);
    assert!(
        cx.debug_bounds(TOOLTIP_SELECTOR).is_none(),
        "no tooltip without a pointer"
    );
    assert_eq!(en.t("topBar.openSettings"), "Open settings");
    assert_eq!(en.t("search.syntaxHint").lines().count(), 4);

    assert!(
        cx.debug_bounds(search::CLEAR_ID).is_none(),
        "clear button stays hidden when search bar and filters are completely empty"
    );
    for (selector, key) in [
        (gallery::IDENTITY_SELECTOR, "tooltips.brandLibrary"),
        (gallery::OPEN_SETTINGS_ID, "tooltips.settings"),
        ("window-minimize", "window.minimize"),
        ("window-toggle-maximize", "window.maximize"),
        ("window-close", "window.close"),
        // The field and what it holds without a tooltip of its own.
        (search::INPUT_SELECTOR, "tooltips.searchByTags"),
        (search::HINT_SELECTOR, "tooltips.searchByTags"),
        (search::SUBMIT_ID, "tooltips.runSearch"),
        (search::FAVORITES_ID, "search.favoritesOnly.label"),
        (tag_list::LAUNCHER_ID, "tooltips.browseAllTags"),
        (gallery::BULK_TOGGLE_ID, "tooltips.bulkSelectionMode"),
    ] {
        assert!(
            tooltip_on(selector, &en.t(key), &fixture, &mut cx),
            "{selector} shows {key}"
        );
    }

    // The titles that follow a state; enabling favorites also reveals the Clear button
    // whose tooltip is the button's alone.
    let at = cx.debug_bounds(search::FAVORITES_ID).unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    settle(&fixture, &mut cx);
    let hint: &'static str = Box::leak(
        media_tagger_gpui::ui::tooltip::tooltip_selector(&en.t("tooltips.searchByTags"))
            .into_boxed_str(),
    );
    assert!(tooltip_on(
        search::CLEAR_ID,
        &en.t("tooltips.clearSearch"),
        &fixture,
        &mut cx
    ));
    assert!(cx.debug_bounds(hint).is_none());
    let at = cx.debug_bounds(search::FAVORITES_ID).unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    settle(&fixture, &mut cx);
    let at = cx.debug_bounds(search::FAVORITES_ID).unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(TOOLTIP_SELECTOR).is_none(),
        "a press takes the tooltip away"
    );
    assert!(tooltip_on(
        search::FAVORITES_ID,
        &en.t("tooltips.showingFavoritesOnly"),
        &fixture,
        &mut cx
    ));
    let at = cx.debug_bounds(gallery::BULK_TOGGLE_ID).unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(tooltip_on(
        gallery::BULK_TOGGLE_ID,
        &en.t("tooltips.bulkSelectionMode"),
        &fixture,
        &mut cx
    ));
}

// `SearchSuggestionsList.tsx` is `overflow-y-auto` below `max-h-[min(18rem,45vh)]`: a full list
// of eight suggestions is a little higher than that and scrolls, with WebKitGTK's overlay
// scrollbar. A press on the bar picks no suggestion and keeps the focus in the field,
// so the list stays open.
#[gpui::test]
fn a_suggestion_list_that_scrolls_has_an_overlay_scrollbar(cx: &mut TestAppContext) {
    use gpui::{point, px};

    let fixture = Fixture::new(&[
        "cab", "cabin", "cable", "cake", "camel", "camera", "camp", "canal", "candle", "canoe",
        "zebra",
    ]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    let scroll = window
        .update(&mut cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery.search().read(cx).suggestions_scroll().clone()
        })
        .unwrap();
    type_text(&fixture, "zebra", &mut cx);
    assert_eq!(options(&mut cx), 1);
    assert_eq!(scroll.bar.frame(), None, "one suggestion fits");

    for _ in 0.."zebra".len() {
        key(&fixture, "backspace", &mut cx);
    }
    type_text(&fixture, "ca", &mut cx);
    assert_eq!(options(&mut cx), 8);
    let frame = scroll.bar.frame().expect("eight suggestions scroll");
    assert_eq!(frame.opacity, 0.0);
    let end = point(frame.zone.center().x, frame.track.bottom() - px(1.0));
    cx.simulate_mouse_move(end, None, Modifiers::none());
    cx.simulate_click(end, Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(scroll.handle.max_offset().y > px(0.0));
    assert_eq!(scroll.handle.offset().y, -scroll.handle.max_offset().y);
    assert_eq!(text(&window, &mut cx), "ca", "no suggestion was picked");
    assert!(field_focused(&window, &mut cx));
    assert!(scroll.bar.frame().is_some(), "the list is still open");

    // The list closes: its bar and its position go with it.
    key(&fixture, "escape", &mut cx);
    assert_eq!(scroll.bar.frame(), None);
    assert_eq!(scroll.handle.offset().y, px(0.0));
}

// --- Chips (plan new-design-v2, D14–D16; ADR 0072) ------------------------------------

/// The chips the window draws.
fn drawn_chips(cx: &mut VisualTestContext) -> usize {
    (0..64)
        .take_while(|index| {
            cx.debug_bounds(selector(search::chip_selector(*index)))
                .is_some()
        })
        .count()
}

/// The kinds of the draft's chips.
fn chip_kinds(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> Vec<ChipKind> {
    let draft = window
        .update(cx, |shell, _, cx| {
            shell
                .runtime()
                .read(cx)
                .model()
                .search()
                .filter_input()
                .to_owned()
        })
        .unwrap();
    split_draft(&draft)
        .chips
        .into_iter()
        .map(|chip| chip.kind)
        .collect()
}

/// The input's own text and the start of its selection.
fn input_state(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> (String, usize) {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let input = gallery.search().read(cx).input().read(cx);
            (input.text().to_owned(), input.selection_start())
        })
        .unwrap()
}

fn click_at(fixture: &Fixture, point: gpui::Point<gpui::Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_click(point, Modifiers::none());
    settle(fixture, cx);
}

#[gpui::test]
fn completed_tokens_become_chips_and_the_rest_stays_in_the_input(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "cat -dog ", &mut cx);

    assert_eq!(drawn_chips(&mut cx), 2);
    assert_eq!(
        chip_kinds(&window, &mut cx),
        [ChipKind::Tag, ChipKind::NegatedTag]
    );
    assert_eq!(input_state(&window, &mut cx), (String::new(), 0));
    assert_eq!(text(&window, &mut cx), "cat -dog ");
    assert!(
        field_focused(&window, &mut cx),
        "the focus stays in the input"
    );
    assert_eq!(fixture.queries().len(), 1, "typing applies nothing");

    type_text(&fixture, "bi", &mut cx);
    assert_eq!(input_state(&window, &mut cx), ("bi".to_owned(), 2));
    assert_eq!(text(&window, &mut cx), "cat -dog bi");
    // One line: the chips in order, then the input; each chip a 20 pixel chip.
    let first = cx.debug_bounds(selector(search::chip_selector(0))).unwrap();
    let second = cx.debug_bounds(selector(search::chip_selector(1))).unwrap();
    let input = cx.debug_bounds(search::INPUT_SELECTOR).unwrap();
    assert!(first.right() <= second.left() && second.right() <= input.left());
    assert_eq!(f32::from(first.size.height), 20.0);
    assert_eq!(first.center().y, input.center().y);
    let remove = cx
        .debug_bounds(selector(search::chip_remove_selector(0)))
        .unwrap();
    assert_eq!(f32::from(remove.size.width), 14.0);
}

#[gpui::test]
fn the_remove_button_takes_the_token_out_and_submits_once(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "cat -dog ", &mut cx);
    let remove = cx
        .debug_bounds(selector(search::chip_remove_selector(0)))
        .expect("the first chip's remove button")
        .center();
    click_at(&fixture, remove, &mut cx);

    assert_eq!(fixture.queries().len(), 2, "one submit");
    let query = fixture.queries().pop().expect("a query");
    assert_eq!(
        (query.tags_and, query.tags_not),
        (Vec::<String>::new(), vec!["dog".to_owned()])
    );
    assert_eq!(text(&window, &mut cx), "-dog ");
    assert_eq!(drawn_chips(&mut cx), 1);
    assert!(field_focused(&window, &mut cx), "the focus is in the input");
}

#[gpui::test]
fn backspace_in_the_empty_input_pulls_the_last_chip_back_without_a_submit(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "cat -dog ", &mut cx);

    key(&fixture, "backspace", &mut cx);
    assert_eq!(input_state(&window, &mut cx), ("-dog".to_owned(), 4));
    assert_eq!(text(&window, &mut cx), "cat -dog");
    assert_eq!(drawn_chips(&mut cx), 1);
    assert_eq!(fixture.queries().len(), 1, "nothing is submitted");

    // With text in the input Backspace edits it, also at its start.
    key(&fixture, "backspace", &mut cx);
    assert_eq!(input_state(&window, &mut cx), ("-do".to_owned(), 3));
    key(&fixture, "home", &mut cx);
    key(&fixture, "backspace", &mut cx);
    assert_eq!(input_state(&window, &mut cx), ("-do".to_owned(), 0));
    assert_eq!(text(&window, &mut cx), "cat -do");
    assert_eq!(drawn_chips(&mut cx), 1);
}

#[gpui::test]
fn an_operator_chip_still_has_to_stand_alone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "tags cat ", &mut cx);
    assert_eq!(
        chip_kinds(&window, &mut cx),
        [ChipKind::Operator, ChipKind::Tag]
    );
    key(&fixture, "enter", &mut cx);
    assert!(cx.debug_bounds(search::VALIDATION_SELECTOR).is_some());
    assert_eq!(fixture.queries().len(), 1);

    // Removing the tag leaves the operator alone, which applies.
    let remove = cx
        .debug_bounds(selector(search::chip_remove_selector(1)))
        .expect("the tag's remove button")
        .center();
    click_at(&fixture, remove, &mut cx);
    assert!(cx.debug_bounds(search::VALIDATION_SELECTOR).is_none());
    assert_eq!(
        fixture.queries().pop().expect("a query").meta_filter,
        Some(MetaFilter::HasNoTags { tag_count: 0 })
    );
    assert_eq!(text(&window, &mut cx), "tags ");
}

#[gpui::test]
fn a_picked_suggestion_becomes_a_chip_without_a_submit(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "dog ca", &mut cx);
    assert_eq!(options(&mut cx), 3);
    // The list aligns to the full search frame (`FRAME_ID`) regardless of chips before the input.
    let frame = cx.debug_bounds(search::FRAME_ID).expect("the frame");
    let input = cx.debug_bounds(search::INPUT_SELECTOR).expect("the input");
    let chip = cx
        .debug_bounds(selector(search::chip_selector(0)))
        .expect("the chip");
    let list = cx.debug_bounds(search::LIST_SELECTOR).expect("the list");
    let submit = cx
        .debug_bounds(search::SUBMIT_ID)
        .expect("the submit button");
    assert!(chip.right() < input.left());
    assert!((f32::from(list.left()) - f32::from(frame.left())).abs() <= 1.5);
    assert!(
        list.right() <= submit.left(),
        "autocomplete popover must not protrude under the Search button: list={list:?}, submit={submit:?}"
    );
    assert!(f32::from(list.size.width) >= 240.0, "{list:?}");

    key(&fixture, "down", &mut cx);
    key(&fixture, "enter", &mut cx);
    assert_eq!(text(&window, &mut cx), "dog car ");
    assert_eq!(drawn_chips(&mut cx), 2);
    assert_eq!(input_state(&window, &mut cx), (String::new(), 0));
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_none());
    assert_eq!(fixture.queries().len(), 1, "a pick submits nothing");
    assert!(field_focused(&window, &mut cx));

    key(&fixture, "enter", &mut cx);
    let query = fixture.queries().pop().expect("a query");
    assert_eq!(query.tags_and, ["car".to_owned(), "dog".to_owned()]);
}

/// The combobox reads the caret as an offset into the whole draft, so a focus or a press
/// counts the chips' part in: back in the field after a chip, no suggestion is for the
/// chip's tag, and Enter submits instead of replacing the chip.
#[gpui::test]
fn a_caret_after_the_chips_suggests_nothing_for_a_chip(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "cat ", &mut cx);
    assert_eq!(drawn_chips(&mut cx), 1);
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_none());

    // Away and back by Ctrl+K: the caret is after the chip.
    key(&fixture, "tab", &mut cx);
    assert!(!field_focused(&window, &mut cx));
    key(&fixture, "ctrl-k", &mut cx);
    assert!(field_focused(&window, &mut cx));
    assert!(
        cx.debug_bounds(search::LIST_SELECTOR).is_none(),
        "no suggestions for the chip"
    );

    // A press in the input does the same.
    let input = cx.debug_bounds(search::INPUT_SELECTOR).expect("the input");
    click_at(&fixture, input.center(), &mut cx);
    assert!(cx.debug_bounds(search::LIST_SELECTOR).is_none());

    key(&fixture, "enter", &mut cx);
    assert_eq!(text(&window, &mut cx), "cat ");
    assert_eq!(fixture.queries().len(), 2, "Enter submits");
    let query = fixture.queries().pop().expect("a query");
    assert_eq!(query.tags_and, ["cat".to_owned()]);
}

#[gpui::test]
fn a_press_on_a_chip_only_puts_the_focus_in_the_input(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "cat do", &mut cx);
    key(&fixture, "tab", &mut cx);
    assert!(!field_focused(&window, &mut cx));

    let chip = cx
        .debug_bounds(selector(search::chip_selector(0)))
        .expect("the chip");
    // On the label, not on the ×.
    let label = gpui::point(chip.left() + gpui::px(10.0), chip.center().y);
    click_at(&fixture, label, &mut cx);
    assert!(field_focused(&window, &mut cx));
    assert_eq!(text(&window, &mut cx), "cat do");
    assert_eq!(fixture.queries().len(), 1, "nothing is submitted");
}

#[gpui::test]
fn a_chip_wider_than_the_box_keeps_its_width_and_the_box_shows_its_end(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (_window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    let long = "w".repeat(120);
    type_text(&fixture, &format!("{long} "), &mut cx);
    type_text(&fixture, "x", &mut cx);
    assert_eq!(drawn_chips(&mut cx), 1);

    let chips = cx.debug_bounds(search::CHIPS_SELECTOR).expect("the chips");
    let chip = cx
        .debug_bounds(selector(search::chip_selector(0)))
        .expect("the chip");
    let remove = cx
        .debug_bounds(selector(search::chip_remove_selector(0)))
        .expect("the ×");
    // The chip is not squeezed to the box: it is wider, and its start is cut off.
    assert!(
        chip.size.width > chips.size.width,
        "the chip keeps its natural width: {chip:?} {chips:?}"
    );
    assert!(chip.left() < chips.left(), "{chip:?} {chips:?}");
    // The box shows its end: the chip ends at the box's end and the × lies inside it.
    assert!(
        (f32::from(chip.right()) - f32::from(chips.right())).abs() <= 0.5,
        "{chip:?} {chips:?}"
    );
    assert!(
        remove.left() >= chips.left() && remove.right() <= chips.right() + gpui::px(0.5),
        "{remove:?} {chips:?}"
    );
    // The label does not run over the ×.
    assert!(remove.left() >= chip.left());
}

#[gpui::test]
fn chips_that_do_not_fit_show_their_end_and_arrows_stay_in_the_input(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    let draft: String = (1..=24).map(|index| format!("tag{index:02} ")).collect();
    type_text(&fixture, &draft, &mut cx);
    type_text(&fixture, "x", &mut cx);
    assert_eq!(drawn_chips(&mut cx), 24);

    let field = cx.debug_bounds(search::FIELD_SELECTOR).expect("the field");
    let chips = cx.debug_bounds(search::CHIPS_SELECTOR).expect("the chips");
    let first = cx.debug_bounds(selector(search::chip_selector(0))).unwrap();
    let last = cx
        .debug_bounds(selector(search::chip_selector(23)))
        .unwrap();
    let input = cx.debug_bounds(search::INPUT_SELECTOR).unwrap();
    // The field keeps its width, the input its room, and the chips their end.
    assert!(field.right() >= input.right(), "{field:?} {input:?}");
    assert!(f32::from(input.size.width) >= 80.0, "{input:?}");
    assert!(first.left() < chips.left(), "the first chips are cut off");
    assert!(
        (f32::from(last.right()) - f32::from(chips.right())).abs() <= 0.5,
        "{last:?} {chips:?}"
    );

    // The caret never leaves the input: Home and Left stop at its start.
    key(&fixture, "home", &mut cx);
    key(&fixture, "left", &mut cx);
    assert_eq!(input_state(&window, &mut cx), ("x".to_owned(), 0));
    assert_eq!(text(&window, &mut cx), format!("{draft}x"));
}

/// Design System v3.1: the autocomplete popover includes a quiet bottom syntax bar
/// (`-tag`, `tags`, `tags:N`, `gN:`) whose mini-chips insert the operator prefix into
/// the draft and keep focus in the search input.
#[gpui::test]
fn search_popover_syntax_bar_inserts_operator_prefix_and_keeps_focus(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "ca", &mut cx);

    assert!(cx.debug_bounds(search::SYNTAX_BAR_SELECTOR).is_some());
    let exclude = cx
        .debug_bounds(selector(search::syntax_hint_selector("exclude")))
        .expect("exclude mini-chip");
    click_at(&fixture, exclude.center(), &mut cx);

    assert_eq!(text(&window, &mut cx), "ca -");
    assert!(field_focused(&window, &mut cx), "focus stays in input");

    // Re-open suggestions and click the `tags:N` mini-chip.
    type_text(&fixture, "ca", &mut cx);
    let count = cx
        .debug_bounds(selector(search::syntax_hint_selector("count")))
        .expect("count mini-chip");
    click_at(&fixture, count.center(), &mut cx);

    assert_eq!(text(&window, &mut cx), "ca -ca tags:");
    assert!(field_focused(&window, &mut cx));

    // Clear and test the `gN:` mini-chip inserts valid `"gN:"` (not `"g1:"`), which
    // submits cleanly once a group name follows.
    let clear = cx
        .debug_bounds(search::CLEAR_ID)
        .expect("clear search button");
    click_at(&fixture, clear.center(), &mut cx);
    type_text(&fixture, "ca", &mut cx);
    let group = cx
        .debug_bounds(selector(search::syntax_hint_selector("group")))
        .expect("group mini-chip");
    click_at(&fixture, group.center(), &mut cx);
    assert_eq!(text(&window, &mut cx), "ca gN:");
    assert!(field_focused(&window, &mut cx));

    // Remove the leading `ca` chip so the inserted `"gN:"` prefix stands solo, type a
    // group name, and verify Enter submits a valid `MetaFilter::GroupName`.
    let chip_remove = cx
        .debug_bounds(selector(search::chip_remove_selector(0)))
        .expect("leading chip remove");
    click_at(&fixture, chip_remove.center(), &mut cx);
    type_text(&fixture, "trip", &mut cx);
    assert_eq!(text(&window, &mut cx), "gN:trip");
    key(&fixture, "enter", &mut cx);
    let last_query = fixture.queries().pop().expect("group query");
    assert_eq!(
        last_query.meta_filter,
        Some(MetaFilter::GroupName {
            group_name: "trip".into()
        })
    );
}

#[gpui::test]
fn overflowing_search_chips_show_overflow_indicator_and_preserve_unchip_and_remove(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(&[]);
    let (window, mut cx) = open(&fixture, cx);
    let search_bar = |cx: &mut VisualTestContext| {
        window
            .update(cx, |shell, _, cx| {
                let gallery = shell.gallery().expect("the gallery").read(cx);
                let search = gallery.search().read(cx);
                (search.chips_overflowing(), search.hidden_chips())
            })
            .unwrap()
    };

    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "alpha ", &mut cx);
    assert_eq!(search_bar(&mut cx), (false, 0));
    assert!(cx.debug_bounds(search::CHIPS_OVERFLOW_SELECTOR).is_none());

    // Type 11 tokens (matching E2E S12) so leading chips overflow on the left.
    type_text(
        &fixture,
        "-beta gamma -delta epsilon zeta eta theta iota kappa lambda ",
        &mut cx,
    );
    let (overflowing, hidden) = search_bar(&mut cx);
    assert!(overflowing, "11 chips overflow the search bar on the left");
    assert!(hidden > 0, "hidden leading chips are counted: {hidden}");
    let frame = cx.debug_bounds(search::FRAME_ID).expect("search frame");
    let badge = cx
        .debug_bounds(search::CHIPS_OVERFLOW_SELECTOR)
        .expect("+N overflow badge");
    let chips = cx.debug_bounds(search::CHIPS_SELECTOR).expect("chips box");
    let input = cx.debug_bounds(search::INPUT_SELECTOR).expect("input box");
    assert_eq!(f32::from(frame.size.height), 30.0);
    assert!(badge.left() > frame.left(), "{badge:?} {frame:?}");
    assert!(
        badge.right() <= chips.left() + gpui::px(0.5),
        "{badge:?} {chips:?}"
    );
    assert!(f32::from(input.size.width) >= 80.0, "{input:?}");
    assert!(input.right() <= frame.right(), "{input:?} {frame:?}");

    // Backspace still unchips the trailing chip (`lambda`).
    key(&fixture, "backspace", &mut cx);
    assert_eq!(
        input_state(&window, &mut cx),
        ("lambda".to_owned(), "lambda".len())
    );

    // Removing the last visible chip via its × still works.
    let remove_last = cx
        .debug_bounds(selector(search::chip_remove_selector(9)))
        .expect("remove kappa chip");
    click_at(&fixture, remove_last.center(), &mut cx);
    assert!(!text(&window, &mut cx).contains("kappa"));

    // Clearing removes all chips and hides the overflow cue.
    let clear = cx.debug_bounds(search::CLEAR_ID).expect("clear button");
    click_at(&fixture, clear.center(), &mut cx);
    assert_eq!(search_bar(&mut cx), (false, 0));
    assert!(cx.debug_bounds(search::CHIPS_OVERFLOW_SELECTOR).is_none());
}

#[gpui::test]
fn arrow_navigation_scrolls_active_search_suggestion_into_view(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        "tag01", "tag02", "tag03", "tag04", "tag05", "tag06", "tag07", "tag08",
    ]);
    let (window, mut cx) = open(&fixture, cx);
    // Keep window compact so `list::max_height` is smaller than 8 suggestion rows.
    cx.simulate_resize(gpui::size(gpui::px(1200.0), gpui::px(360.0)));
    settle(&fixture, &mut cx);

    key(&fixture, "ctrl-k", &mut cx);
    type_text(&fixture, "tag", &mut cx);
    assert_eq!(options(&mut cx), 8);

    let scroll_metrics = |cx: &mut VisualTestContext| {
        window
            .update(cx, |shell, _, cx| {
                let gallery = shell.gallery().expect("the gallery").read(cx);
                let handle = &gallery.search().read(cx).suggestions_scroll().handle;
                (
                    f32::from(handle.offset().y),
                    f32::from(handle.max_offset().y),
                )
            })
            .unwrap()
    };
    let (initial_y, max_y) = scroll_metrics(&mut cx);
    assert!(
        max_y > 0.0,
        "8 suggestions exceed popover max_height (max_y={max_y})"
    );
    assert_eq!(initial_y, 0.0);

    // Step Down to the last suggestion (index 7): list must scroll so it is visible.
    for _ in 0..7 {
        key(&fixture, "down", &mut cx);
    }
    let (scrolled_y, _) = scroll_metrics(&mut cx);
    assert!(
        scrolled_y < 0.0,
        "ArrowDown scrolls suggestions list down (offset_y={scrolled_y})"
    );
    let list_bounds = cx.debug_bounds(search::LIST_SELECTOR).expect("list bounds");
    let last_bounds = cx
        .debug_bounds(selector(search::option_selector(7)))
        .expect("last option bounds");
    assert!(
        last_bounds.top() >= list_bounds.top() - gpui::px(1.0)
            && last_bounds.bottom() <= list_bounds.bottom() + gpui::px(1.0),
        "active last option stays inside popover viewport: {last_bounds:?} vs {list_bounds:?}"
    );

    // Wrapping Down to index 0 scrolls back to the top item.
    key(&fixture, "down", &mut cx);
    let first_bounds = cx
        .debug_bounds(selector(search::option_selector(0)))
        .expect("first option bounds");
    assert!(
        first_bounds.top() >= list_bounds.top() - gpui::px(1.0)
            && first_bounds.bottom() <= list_bounds.bottom() + gpui::px(1.0),
        "wrapping to first option scrolls it into view: {first_bounds:?} vs {list_bounds:?}"
    );

    // Wrapping Up to index 7 scrolls back down to the last item.
    key(&fixture, "up", &mut cx);
    let wrapped_last = cx
        .debug_bounds(selector(search::option_selector(7)))
        .expect("wrapped last option bounds");
    assert!(
        wrapped_last.top() >= list_bounds.top() - gpui::px(1.0)
            && wrapped_last.bottom() <= list_bounds.bottom() + gpui::px(1.0),
        "wrapping up to last option scrolls it into view: {wrapped_last:?} vs {list_bounds:?}"
    );
}
