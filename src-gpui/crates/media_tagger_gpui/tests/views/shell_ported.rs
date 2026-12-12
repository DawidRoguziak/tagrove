//! The main window's shell (epic E06) ported from the Solid specification
//! (`src/app/__tests__/shell.test.tsx`, `WindowControls.test.tsx`, `bootstrap.test.tsx`)
//! and the acceptance criteria a view has to prove: clicks, keys and focus on GPUI's
//! test platform, with the scripted backend on the deterministic executor.

use crate::support::{shell_helpers::settle, shell_helpers::Fixture};

use gpui::{
    Focusable as _, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
    WindowHandle,
};
use media_tagger_client::{
    i18n::{I18n, Language},
    prefs::{Prefs, PrefsStore},
    runtime::{RuntimeInput, View, DEFAULT_TILE_SIZE, TILE_SIZE_STEP},
    theme::{Palette, Theme, ThemeName},
    window_chrome::ResizeDirection,
};
use media_tagger_gpui::{
    profile, ui,
    views::{chrome, gallery, settings, shell::ShellView},
    window::{init_application, open_main_window, WINDOW_SIZE},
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
    cx.run_until_parked();
    (window, cx)
}

fn open_settled(
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let (window, mut cx) = open(fixture, ThemeName::Dark, cx);
    settle(fixture, &mut cx);
    (window, cx)
}

fn view(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> View {
    window.read_with(cx, |shell, _| shell.view()).unwrap()
}

fn send(window: &WindowHandle<ShellView>, input: RuntimeInput, cx: &mut VisualTestContext) {
    let runtime = window
        .read_with(cx, |shell, _| shell.runtime().clone())
        .unwrap();
    runtime.update(cx, |runtime, cx| runtime.send(input, cx));
    cx.run_until_parked();
}

fn center(selector: &'static str, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"))
        .center()
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let position = center(selector, cx);
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
}

/// Escape, then the frame in which the layer stack hands the focus back.
fn escape(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
}

fn highlights_scan(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> bool {
    window
        .read_with(cx, |shell, cx| {
            shell
                .settings()
                .expect("the settings page is shown")
                .read(cx)
                .highlights_scan(cx)
        })
        .unwrap()
}

fn grips_drawn(cx: &mut VisualTestContext) -> usize {
    ResizeDirection::ALL
        .into_iter()
        .filter(|direction| {
            let selector: &'static str =
                Box::leak(chrome::grip_selector(*direction).into_boxed_str());
            cx.debug_bounds(selector).is_some()
        })
        .count()
}

/// shell.test.tsx "highlights scanning only for the first-folder route and clears it
/// on Back", through the buttons a user clicks.
#[gpui::test]
fn add_first_folder_highlights_scanning_until_back(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);

    click(gallery::ADD_FIRST_FOLDER_ID, &mut cx);
    assert_eq!(view(&window, &cx), View::Settings);
    assert!(highlights_scan(&window, &cx));

    click(settings::BACK_ID, &mut cx);
    assert_eq!(view(&window, &cx), View::Gallery);
    click(gallery::OPEN_SETTINGS_ID, &mut cx);
    assert_eq!(view(&window, &cx), View::Settings);
    assert!(!highlights_scan(&window, &cx));
}

/// shell.test.tsx "switches views, translates live, persists appearance and returns
/// with Escape": the change of theme and language is live in the window, Escape goes
/// back to the gallery, whose new view speaks the new language, and reopening the
/// settings page keeps both. (The controls that make the change are the settings
/// content of E17; the runtime command is what they send.)
#[gpui::test]
fn appearance_changes_are_live_and_survive_escape_and_reopening(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);

    click(gallery::OPEN_SETTINGS_ID, &mut cx);
    assert!(cx.debug_bounds(settings::HEADING_SELECTOR).is_some());
    send(&window, RuntimeInput::SetTheme(ThemeName::Light), &mut cx);
    assert_eq!(
        cx.update(|_, cx| ui::theme::active(cx).mode),
        ThemeName::Light
    );
    send(&window, RuntimeInput::SetLanguage(Language::Pl), &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(
        fixture.prefs.load(),
        Prefs::default()
            .with_theme(ThemeName::Light)
            .with_palette(media_tagger_client::theme::Palette::Indigo)
            .with_language(Language::Pl)
            .with_motion(media_tagger_client::prefs::MotionPreference::System)
    );

    escape(&mut cx);
    assert_eq!(view(&window, &cx), View::Gallery);
    let label = window
        .read_with(&cx, |shell, cx| {
            shell
                .gallery()
                .unwrap()
                .read(cx)
                .tile_size_slider()
                .read(cx)
                .label()
                .to_string()
        })
        .unwrap();
    assert_eq!(label, I18n::new(Language::Pl).t("controls.tileSize"));
    assert_ne!(label, I18n::new(Language::En).t("controls.tileSize"));

    click(gallery::OPEN_SETTINGS_ID, &mut cx);
    let (theme, language) = window
        .read_with(&cx, |shell, cx| {
            let runtime = shell.runtime().read(cx).model();
            (runtime.theme(), runtime.language())
        })
        .unwrap();
    assert_eq!((theme, language), (ThemeName::Light, Language::Pl));
    assert_eq!(
        cx.update(|_, cx| ui::theme::active(cx).mode),
        ThemeName::Light
    );
}

/// shell.test.tsx "restores focus to the settings opener after Escape (bulk mode
/// false)": opened by a click, the focus moved on to Back, Escape returns to the
/// gallery with the focus on the settings button.
#[gpui::test]
fn escape_from_back_returns_the_focus_to_the_settings_button(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);
    let opener = window
        .read_with(&cx, |shell, _| shell.settings_opener().clone())
        .unwrap();

    click(gallery::OPEN_SETTINGS_ID, &mut cx);
    assert_eq!(view(&window, &cx), View::Settings);
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    cx.update(|window, cx| {
        let focused = window
            .focused(cx)
            .expect("Tab focuses a control of the page");
        assert!(focused != opener, "the opener is not on the settings page");
    });

    escape(&mut cx);

    assert_eq!(view(&window, &cx), View::Gallery);
    cx.update(|window, _| assert!(opener.is_focused(window), "focus is back on the opener"));
    assert!(cx.update(|_, cx| ui::layers::layer_ids(cx)).is_empty());
}

/// shell.test.tsx "applies theme before readiness" and acceptance "the startup scan
/// does not block the window": before the backend has answered anything the window is
/// drawn in its theme, and while the startup scan still runs the views switch and the
/// gallery is shown; the scan is asked once and finishes afterwards.
#[gpui::test]
fn the_window_is_drawn_and_usable_before_the_startup_scan_answers(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open(&fixture, ThemeName::Light, cx);

    assert_eq!(
        cx.update(|_, cx| ui::theme::active(cx).mode),
        ThemeName::Light
    );
    assert_eq!(
        fixture.executor.pending(),
        6,
        "the library's query, its known tags, scan, roots, preferences, video tools"
    );
    assert!(cx.debug_bounds(gallery::HEADER_SELECTOR).is_some());
    assert!(cx.debug_bounds(gallery::EMPTY_STATE_SELECTOR).is_some());

    // Everything but the scan answers (the scan is the third job, and the oldest
    // one left once the library's two have answered).
    assert!(fixture.executor.run_nth(0));
    assert!(fixture.executor.run_nth(0));
    assert!(fixture.executor.run_nth(1));
    assert!(fixture.executor.run_nth(1));
    assert!(fixture.executor.run_nth(1));
    cx.run_until_parked();
    let loading = |cx: &mut VisualTestContext| {
        window
            .read_with(cx, |shell, cx| {
                shell.runtime().read(cx).model().maintenance_loading()
            })
            .unwrap()
    };
    assert!(loading(&mut cx));

    click(gallery::OPEN_SETTINGS_ID, &mut cx);
    assert_eq!(view(&window, &cx), View::Settings);
    escape(&mut cx);
    assert_eq!(view(&window, &cx), View::Gallery);
    assert!(cx.debug_bounds(gallery::EMPTY_STATE_SELECTOR).is_some());
    assert_eq!(fixture.calls("scan_startup_roots"), 0);

    settle(&fixture, &mut cx);
    assert!(!loading(&mut cx));
    assert_eq!(fixture.calls("scan_startup_roots"), 1);
}

/// Acceptance "views lose only their local state": the tile size set with the slider's
/// keys lives in the runtime, so the gallery made anew after the settings page shows it.
#[gpui::test]
fn the_tile_size_slider_drives_the_runtime_and_survives_a_view_switch(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);
    let slider = window
        .read_with(&cx, |shell, cx| {
            shell
                .gallery()
                .unwrap()
                .read(cx)
                .tile_size_slider()
                .read(cx)
                .focus_handle(cx)
        })
        .unwrap();
    cx.update(|window, cx| window.focus(&slider, cx));
    cx.run_until_parked();

    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    let expected = DEFAULT_TILE_SIZE + TILE_SIZE_STEP;
    let size = |window: &WindowHandle<ShellView>, cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| shell.runtime().read(cx).model().tile_size())
            .unwrap()
    };
    assert_eq!(size(&window, &cx), expected);

    click(gallery::OPEN_SETTINGS_ID, &mut cx);
    click(settings::BACK_ID, &mut cx);
    let value = window
        .read_with(&cx, |shell, cx| {
            shell
                .gallery()
                .unwrap()
                .read(cx)
                .tile_size_slider()
                .read(cx)
                .value()
        })
        .unwrap();
    assert_eq!(value, f64::from(expected));
    assert_eq!(size(&window, &cx), expected);
}

/// WindowControls.test.tsx "follows externally changed maximized/fullscreen state",
/// fullscreen half (GPUI's test window is never maximised): a fullscreen window has no
/// resize grips, and they come back when it leaves fullscreen.
#[gpui::test]
fn fullscreen_removes_the_resize_grips_until_it_ends(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);
    let size = gpui::size(gpui::px(WINDOW_SIZE.0), gpui::px(WINDOW_SIZE.1));
    assert_eq!(grips_drawn(&mut cx), 8);

    cx.update(|window, _| window.toggle_fullscreen());
    cx.simulate_resize(size);
    cx.run_until_parked();
    assert_eq!(grips_drawn(&mut cx), 0);

    cx.update(|window, _| window.toggle_fullscreen());
    cx.simulate_resize(size);
    cx.run_until_parked();
    assert_eq!(grips_drawn(&mut cx), 8);
}

/// WindowControls.test.tsx "a secondary press on a resize edge starts nothing", and
/// the drag region's rule that a press on a header control is no window drag. GPUI's
/// test window panics on a window move or zoom, so these gestures passing is the proof
/// that none was asked for.
#[gpui::test]
fn secondary_presses_and_presses_on_header_controls_never_move_the_window(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);
    // The search field is no drag surface (`data-tauri-drag-region="false"`); the
    // identity beside it is.
    let header = center(gallery::IDENTITY_SELECTOR, &mut cx);
    let away = Point::new(header.x + gpui::px(40.), header.y);

    // A secondary press and drag on the header and on a grip.
    let grip = Box::leak(chrome::grip_selector(ResizeDirection::SouthEast).into_boxed_str());
    for position in [header, center(grip, &mut cx)] {
        cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_move(away, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(away, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    // A primary press on the settings button, then a drag with the button held.
    let button = center(gallery::OPEN_SETTINGS_ID, &mut cx);
    cx.simulate_mouse_down(button, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(header, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(header, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    assert_eq!(view(&window, &cx), View::Gallery);
}

/// The drag region (`data-tauri-drag-region`): a primary press on the header and a
/// move with the button held hand the window to the window manager. GPUI's test window
/// answers a move with `unimplemented!`, which is how the request is seen here.
#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_primary_drag_on_the_header_starts_a_window_move(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);
    // The search field is no drag surface (`data-tauri-drag-region="false"`); the
    // identity beside it is.
    let header = center(gallery::IDENTITY_SELECTOR, &mut cx);

    cx.simulate_mouse_down(header, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        Point::new(header.x + gpui::px(30.), header.y),
        MouseButton::Left,
        Modifiers::none(),
    );
}

/// The floating settings header (ADR 0070): the strip above the island moves the
/// window as the island does, below the top resize grip. GPUI's test window answers
/// a move with `unimplemented!`.
#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_primary_drag_above_the_settings_header_starts_a_window_move(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);
    send(&window, RuntimeInput::OpenSettings, &mut cx);
    assert_eq!(view(&window, &cx), View::Settings);
    let island = cx
        .debug_bounds(settings::HEADER_SELECTOR)
        .expect("the settings header is drawn");
    // Between the 4 px grip at the top edge and the island 10 px below it.
    let above = Point::new(island.center().x, island.top() - gpui::px(3.));

    cx.simulate_mouse_down(above, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        Point::new(above.x + gpui::px(30.), above.y),
        MouseButton::Left,
        Modifiers::none(),
    );
}

/// The drag region: a double click on the header maximises or restores, as a native
/// title bar does. GPUI's test window answers a zoom with `unimplemented!`.
#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_double_click_on_the_header_toggles_maximize(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);
    // The search field is no drag surface (`data-tauri-drag-region="false"`); the
    // identity beside it is.
    let header = center(gallery::IDENTITY_SELECTOR, &mut cx);

    cx.simulate_event(gpui::MouseDownEvent {
        position: header,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
}

/// The empty room beside the search field, between the identity and the field and
/// between the field and the window buttons, is drag surface too: a drag there moves
/// the window and a double click maximises it. GPUI's test window answers both with
/// `unimplemented!`.
fn beside_the_search_field(right: bool, cx: &mut VisualTestContext) -> Point<gpui::Pixels> {
    let field = cx
        .debug_bounds(media_tagger_gpui::views::search::FIELD_SELECTOR)
        .expect("the search field");
    let edge = if right {
        cx.debug_bounds(gallery::OPEN_SETTINGS_ID)
            .expect("the settings button")
            .left()
    } else {
        cx.debug_bounds(gallery::IDENTITY_SELECTOR)
            .expect("the identity")
            .right()
    };
    let (from, to) = if right {
        (field.right(), edge)
    } else {
        (edge, field.left())
    };
    // The field takes the slot up to its 1152 px; what stays beside it is at
    // least the row's 16 px gap.
    assert!(
        to - from >= gpui::px(15.),
        "room beside the field: {from:?}..{to:?}"
    );
    Point::new((from + to) / 2.0, field.center().y)
}

#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_drag_left_of_the_search_field_starts_a_window_move(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);
    let point = beside_the_search_field(false, &mut cx);
    cx.simulate_mouse_down(point, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        Point::new(point.x + gpui::px(30.), point.y),
        MouseButton::Left,
        Modifiers::none(),
    );
}

#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_double_click_right_of_the_search_field_toggles_maximize(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);
    let point = beside_the_search_field(true, &mut cx);
    cx.simulate_event(gpui::MouseDownEvent {
        position: point,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
}

/// The whole upper part of the island is drag surface, its padding included: a
/// double click in the top left corner beside the logo maximises the window.
#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_double_click_in_the_islands_top_padding_toggles_maximize(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);
    let header = cx
        .debug_bounds(gallery::HEADER_SELECTOR)
        .expect("the header");
    let identity = cx
        .debug_bounds(gallery::IDENTITY_SELECTOR)
        .expect("the identity");
    // Empty Row 1 space between the identity and the search field, clear of corner resize grips.
    let corner = Point::new(
        identity.right() + gpui::px(20.),
        header.top() + gpui::px(22.),
    );
    assert!(corner.x > identity.right());
    cx.simulate_event(gpui::MouseDownEvent {
        position: corner,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
}

/// A drag starting in the island's padding above the search field moves the window.
#[gpui::test]
#[should_panic(expected = "not implemented")]
fn a_drag_in_the_islands_padding_above_the_search_field_starts_a_window_move(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);
    let header = cx
        .debug_bounds(gallery::HEADER_SELECTOR)
        .expect("the header");
    let field = cx
        .debug_bounds(media_tagger_gpui::views::search::FIELD_SELECTOR)
        .expect("the search field");
    let above = Point::new(field.center().x, header.top() + gpui::px(4.));
    assert!(above.y < field.top());
    cx.simulate_mouse_down(above, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        Point::new(above.x + gpui::px(30.), above.y),
        MouseButton::Left,
        Modifiers::none(),
    );
}

/// The lower part stays as it was: a press on the tools row's empty middle moves
/// nothing.
#[gpui::test]
fn a_press_and_drag_in_the_tools_row_never_move_the_window(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);
    let header = cx
        .debug_bounds(gallery::HEADER_SELECTOR)
        .expect("the header");
    let empty = Point::new(header.center().x, header.bottom() - gpui::px(14.));
    cx.simulate_mouse_down(empty, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        Point::new(empty.x + gpui::px(30.), empty.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(empty, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(view(&window, &cx), View::Gallery);
}

/// A press and a short drag inside the search field never move the window, and a
/// move within the drag threshold beside it is still a click.
#[gpui::test]
fn presses_in_the_search_field_and_trembling_clicks_never_move_the_window(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);
    let field = cx
        .debug_bounds(media_tagger_gpui::views::search::FIELD_SELECTOR)
        .expect("the search field");
    let inside = Point::new(field.left() + gpui::px(60.), field.center().y);
    cx.simulate_mouse_down(inside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        Point::new(inside.x + gpui::px(40.), inside.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    let beside = beside_the_search_field(false, &mut cx);
    cx.simulate_mouse_down(beside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        Point::new(beside.x + gpui::px(2.), beside.y + gpui::px(1.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(beside, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(view(&window, &cx), View::Gallery);
}

/// WindowControls.test.tsx "runs native actions": the minimise button asks the window
/// to minimise (GPUI's test window answers with `unimplemented!`).
#[gpui::test]
#[should_panic(expected = "not implemented")]
fn the_minimize_button_minimizes_the_window(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);

    click(
        chrome::control_selector(media_tagger_client::window_chrome::WindowControl::Minimize),
        &mut cx,
    );
}

/// WindowControls.test.tsx "runs native actions": the maximise button asks the window
/// to maximise (GPUI's test window answers with `unimplemented!`).
#[gpui::test]
#[should_panic(expected = "not implemented")]
fn the_maximize_button_maximizes_the_window(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_settled(&fixture, cx);

    click(
        chrome::control_selector(media_tagger_client::window_chrome::WindowControl::ToggleMaximize),
        &mut cx,
    );
}

/// shell.test.tsx "suppresses context menus": a secondary click anywhere in the window
/// opens no menu or layer and changes no view.
#[gpui::test]
fn a_secondary_click_opens_no_menu(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);

    for selector in [
        gallery::EMPTY_STATE_SELECTOR,
        gallery::IDENTITY_SELECTOR,
        gallery::HEADER_SELECTOR,
    ] {
        let position = center(selector, &mut cx);
        cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        assert!(
            cx.update(|_, cx| ui::layers::layer_ids(cx)).is_empty(),
            "{selector}"
        );
        assert_eq!(view(&window, &cx), View::Gallery);
    }
}

/// bootstrap.test.tsx "renders the bootstrap": the window opens on the gallery with the
/// identity and the settings button in its header.
#[gpui::test]
fn the_window_opens_on_the_gallery_with_its_header(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);

    assert_eq!(view(&window, &cx), View::Gallery);
    let header = cx.debug_bounds(gallery::HEADER_SELECTOR).unwrap();
    for selector in [gallery::OPEN_SETTINGS_ID, gallery::IDENTITY_SELECTOR] {
        let bounds = cx.debug_bounds(selector).unwrap();
        assert!(
            header.contains(&bounds.origin) && header.contains(&bounds.bottom_right()),
            "{selector} lies in the header"
        );
    }
    let settings_button = cx.debug_bounds(gallery::OPEN_SETTINGS_ID).unwrap();
    let close = cx
        .debug_bounds(chrome::control_selector(
            media_tagger_client::window_chrome::WindowControl::Close,
        ))
        .unwrap();
    assert!(
        settings_button.right() <= close.left(),
        "the window buttons close the header row"
    );
}

/// Design v2 (plan new-design-v2, D5): the palette is a runtime command like the theme.
/// Its change is live in the window (the active theme global), keeps the mode, and is
/// stored with the theme and the language. The settings picker that sends it is E7.
#[gpui::test]
fn a_palette_change_is_live_and_stored(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_settled(&fixture, cx);
    assert_eq!(
        cx.update(|_, cx| ui::theme::active(cx)),
        Theme::new(Palette::Indigo, ThemeName::Dark)
    );

    send(
        &window,
        RuntimeInput::SetPalette(Palette::TealCoral),
        &mut cx,
    );
    assert_eq!(
        cx.update(|_, cx| ui::theme::active(cx)),
        Theme::new(Palette::TealCoral, ThemeName::Dark)
    );
    send(&window, RuntimeInput::SetTheme(ThemeName::Light), &mut cx);
    assert_eq!(
        cx.update(|_, cx| ui::theme::active(cx)),
        Theme::new(Palette::TealCoral, ThemeName::Light),
        "a change of mode keeps the palette"
    );
    settle(&fixture, &mut cx);
    assert_eq!(fixture.prefs.load().palette, Some(Palette::TealCoral));
    assert_eq!(fixture.prefs.load().theme, Some(ThemeName::Light));
}
