//! The behaviour tests of the lightbox's video in a window (epic E21), ported from
//! \`src/features/lightbox/video/__tests__/LightboxVideo.test.tsx\` where the case is a
//! view's (keys, focus, layers, fullscreen of the window, what is drawn), plus the
//! acceptance criteria of the epic that no ported case covers. GPUI's test platform,
//! the scripted backend on the deterministic executor and a [\`FakePlayer\`] in place of
//! libmpv, as in \`video_window.rs\`. Each test names what it ports or proves.

use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    px, size, KeyDownEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, WindowHandle,
};
use media_tagger_client::{
    backend::{FakeBackend, ThumbnailImage, ThumbnailReply},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    lightbox::{
        video::{
            FakePlayer, PlayerCall, PlayerCommand, PlayerEvent, VideoFrame, VideoPhase,
            VideoPlayer as _,
        },
        FocusTarget, LightboxCommand, WINDOW_ANSWER_POLL,
    },
    prefs::MemoryPrefsStore,
    runtime::{RuntimeConfig, RuntimeInput},
    theme::ThemeName,
};
use media_tagger_core::models::{
    AssetDetails, AssetQueryPageResult, AssetQueryPositionResult, AssetQuerySectionsResult,
    AssetSummary, ScanRoot, StartAssetQueryResult, TagListPage,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    video,
    views::{
        lightbox::{self, LightboxView},
        shell::ShellView,
    },
    window::{init_application, open_main_window},
};

const TOTAL: usize = 3;
/// Two videos and an image.
const KINDS: [&str; TOTAL] = ["video", "video", "image"];

/// An 8 x 8 JPEG, the thumbnail of every tile.
const JPEG: [u8; 285] = [
    0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x0d, 0x09, 0x0a, 0x0b, 0x0a, 0x08, 0x0d,
    0x0b, 0x0a, 0x0b, 0x0e, 0x0e, 0x0d, 0x0f, 0x13, 0x20, 0x15, 0x13, 0x12, 0x12, 0x13, 0x27, 0x1c,
    0x1e, 0x17, 0x20, 0x2e, 0x29, 0x31, 0x30, 0x2e, 0x29, 0x2d, 0x2c, 0x33, 0x3a, 0x4a, 0x3e, 0x33,
    0x36, 0x46, 0x37, 0x2c, 0x2d, 0x40, 0x57, 0x41, 0x46, 0x4c, 0x4e, 0x52, 0x53, 0x52, 0x32, 0x3e,
    0x5a, 0x61, 0x5a, 0x50, 0x60, 0x4a, 0x51, 0x52, 0x4f, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x0e, 0x0e,
    0x0e, 0x13, 0x11, 0x13, 0x26, 0x15, 0x15, 0x26, 0x4f, 0x35, 0x2d, 0x35, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0xff, 0xc0,
    0x00, 0x11, 0x08, 0x00, 0x08, 0x00, 0x08, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
    0x01, 0xff, 0xc4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0xff, 0xc4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xc4, 0x00,
    0x15, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x05, 0x06, 0xff, 0xc4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01,
    0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0x32, 0x80, 0x43, 0xff, 0xd9,
];

fn summary(index: usize) -> AssetSummary {
    let id = index as i64 + 1;
    let kind = KINDS[index];
    let name = if kind == "video" {
        format!("clip-{id}.mp4")
    } else {
        format!("picture-{id}.jpg")
    };
    AssetSummary {
        id,
        file_name: name.clone(),
        preview_path: (kind == "video").then(|| format!("/media/{name}")),
        kind: kind.to_owned(),
        modified_at: 0,
        width: Some(640),
        height: Some(360),
        duration_ms: (kind == "video").then_some(6_000),
        thumb_version: format!("{id:016x}"),
        is_favorite: false,
        media_group_key: None,
        media_group_order: None,
    }
}

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
}

impl Fixture {
    fn new() -> Self {
        let rows = || (0..TOTAL).map(summary).collect::<Vec<_>>();
        let backend = Arc::new(FakeBackend::new());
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
                    items: rows().split_off(offset.min(TOTAL)),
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
                Ok(usize::try_from(asset_id - 1)
                    .ok()
                    .filter(|index| *index < TOTAL)
                    .map_or(AssetQueryPositionResult::Missing, |index| {
                        AssetQueryPositionResult::Resolved { index }
                    }))
            })
            .on_get_asset_details(|asset_id| {
                let summary = summary(usize::try_from(asset_id - 1).unwrap());
                Ok(Some(AssetDetails {
                    path: format!("/media/{}", summary.file_name),
                    summary,
                    size_bytes: 2048,
                    thumb_path: None,
                    tags: vec!["cat".to_owned()],
                }))
            })
            .on_list_tags(|_, _, _| {
                Ok(TagListPage {
                    items: vec!["cat".into()],
                    total: 1,
                })
            })
            .on_request_thumbnail(|request, responder| {
                responder.respond(ThumbnailReply::Ready(ThumbnailImage {
                    bytes: JPEG.to_vec(),
                    version: request.version,
                }));
            })
            .on_resolve_video_source(|asset_id| Ok(format!("/media/clip-{asset_id}.mp4").into()))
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
                language: Language::En,
            },
            backend: self.backend.clone(),
            prefs: Arc::new(MemoryPrefsStore::default()),
            executor: self.executor.clone() as Arc<dyn Executor>,
        }
    }
}

fn open_with(
    fixture: &Fixture,
    player: Arc<dyn media_tagger_client::lightbox::video::VideoPlayer>,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            video::install(player, cx);
            open_main_window(profile::E2E, fixture.parts(), cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    (window, cx)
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

fn view(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> gpui::Entity<LightboxView> {
    window
        .read_with(cx, |shell, _| shell.lightbox().clone())
        .expect("the window is open")
}

fn select(window: &WindowHandle<ShellView>, index: usize, cx: &mut VisualTestContext) {
    window
        .update(cx, |shell, _, cx| {
            shell.runtime().clone().update(cx, |runtime, cx| {
                runtime.send(
                    RuntimeInput::lightbox(LightboxCommand::Select {
                        asset: Box::new(summary(index)),
                        index: Some(index),
                    }),
                    cx,
                )
            })
        })
        .expect("the window is open");
}

fn selected_id(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Option<i64> {
    window
        .read_with(cx, |shell, cx| {
            shell
                .runtime()
                .read(cx)
                .model()
                .lightbox()
                .selected()
                .map(|selected| selected.id())
        })
        .expect("the window is open")
}

fn drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
}

fn phase(view: &gpui::Entity<LightboxView>, cx: &VisualTestContext) -> VideoPhase {
    view.read_with(cx, |view, cx| view.video().read(cx).model().phase())
}

fn fullscreen(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.is_fullscreen())
}

/// A video selected, its session committed and a snapshot of a playing six-second
/// clip at half volume.
fn playing(
    fixture: &Fixture,
    player: &Arc<FakePlayer>,
    index: usize,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let (window, mut cx) = open_with(fixture, player.clone(), cx);
    select(&window, index, &mut cx);
    settle(fixture, &mut cx);
    player.emit_snapshot(|snapshot| {
        snapshot.duration = 6.0;
        snapshot.current_time = 1.0;
        snapshot.paused = false;
        snapshot.volume = 0.5;
    });
    settle(fixture, &mut cx);
    (window, cx)
}

fn close_lightbox(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) {
    window
        .update(cx, |shell, _, cx| {
            shell.runtime().clone().update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::lightbox(LightboxCommand::Close), cx)
            })
        })
        .expect("the window is open");
}

fn focus_dialog(view: &gpui::Entity<LightboxView>, cx: &mut VisualTestContext) {
    let dialog = view.read_with(cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));
    cx.update(|window, cx| window.focus(&dialog, cx));
}

/// The window manager changes the window's fullscreen state: the window changes and
/// tells the view only through its bounds, as on X11.
fn window_manager_toggles(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.toggle_fullscreen());
    cx.update(|window, cx| window.bounds_changed(cx));
}

fn video_fullscreen(view: &gpui::Entity<LightboxView>, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |view, _| {
        view.session()
            .is_some_and(|session| session.video_fullscreen())
    })
}

fn opens_and_closes(player: &FakePlayer) -> Vec<PlayerCall> {
    player
        .calls()
        .into_iter()
        .filter(|call| {
            matches!(
                call,
                PlayerCall::Open { .. } | PlayerCall::Close(_) | PlayerCall::CancelOpen(_)
            )
        })
        .collect()
}

fn key_down(key: &'static str, held: bool, cx: &mut VisualTestContext) {
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("a key"),
        is_held: held,
        prefer_character_input: false,
    });
}

/// LightboxVideo.test.tsx, "follows window-manager fullscreen changes so the next F
/// and Escape act on the real state".
///
/// GPUI's test window turns fullscreen within the call; as in \`lightbox_window.rs\`,
/// the view is given a window manager that only counts what it is asked, and the
/// test grants a request by toggling the window itself, which the view sees when it
/// looks at the window again (\`WINDOW_ANSWER_POLL\`). A change the window manager
/// makes on its own also changes the window's bounds.
#[gpui::test]
fn follows_window_manager_fullscreen_so_the_next_f_and_escape_act_on_the_real_state(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    let asked = Rc::new(Cell::new(0u32));
    view.update(&mut cx, |view, _| {
        let asked = asked.clone();
        view.set_window_toggle(move |_| asked.set(asked.get() + 1));
    });
    player.take_calls();

    // The window manager enters fullscreen on its own: the lightbox follows.
    window_manager_toggles(&mut cx);
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx));
    assert!(
        video_fullscreen(&view, &cx),
        "the lightbox follows the window"
    );
    assert!(!drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    // …and leaves it again: the layout comes back without a request of its own.
    window_manager_toggles(&mut cx);
    settle(&fixture, &mut cx);
    assert!(!fullscreen(&mut cx));
    assert!(!video_fullscreen(&view, &cx));
    assert!(drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    assert_eq!(asked.get(), 0, "no request of the lightbox");
    assert!(opens_and_closes(&player).is_empty(), "playback goes on");

    // One F asks the window once, which grants it.
    focus_dialog(&view, &mut cx);
    cx.simulate_keystrokes("f");
    settle(&fixture, &mut cx);
    assert_eq!(asked.get(), 1);
    assert!(video_fullscreen(&view, &cx));
    cx.update(|window, _| window.toggle_fullscreen());
    cx.executor().advance_clock(WINDOW_ANSWER_POLL);
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx) && video_fullscreen(&view, &cx));
    // The window manager takes it out; windowed again, Escape closes the lightbox.
    window_manager_toggles(&mut cx);
    settle(&fixture, &mut cx);
    assert!(!fullscreen(&mut cx));
    assert!(!video_fullscreen(&view, &cx));
    assert!(drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), None);
    assert_eq!(asked.get(), 1, "Escape asked the window for nothing");
    assert!(player.calls().contains(&PlayerCall::Close(1)));
}

/// A window that was fullscreen before the video was shown is not taken over (plan:
/// "pełny ekran wejścia sprzed otwarcia wideo nie jest przejmowany").
#[gpui::test]
fn a_window_fullscreen_before_the_video_is_not_taken_over(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = open_with(&fixture, player.clone(), cx);
    window_manager_toggles(&mut cx);
    settle(&fixture, &mut cx);
    select(&window, 0, &mut cx);
    settle(&fixture, &mut cx);
    let view = view(&window, &cx);
    assert!(fullscreen(&mut cx));
    assert!(!video_fullscreen(&view, &cx));
    assert!(drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    close_lightbox(&window, &mut cx);
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx), "the user's fullscreen stays");
}

/// LightboxVideo.test.tsx, "consumes fullscreen Escape without closing or replacing
/// playback", narrow=false: Escape leaves fullscreen, the lightbox, the panel and the
/// session stay.
#[gpui::test]
fn consumes_fullscreen_escape_without_closing_or_replacing_playback(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    player.publish_frame(64, 36, 0x40);
    settle(&fixture, &mut cx);
    player.take_calls();

    click(lightbox::VIDEO_FULLSCREEN_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx));
    assert!(
        !drawn(lightbox::FLOATING_CLOSE_ID, &mut cx),
        "no close button"
    );
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!fullscreen(&mut cx));
    assert_eq!(selected_id(&window, &cx), Some(1));
    assert!(drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    assert!(
        drawn(lightbox::VIDEO_FRAME_SELECTOR, &mut cx),
        "the same frame"
    );
    assert!(opens_and_closes(&player).is_empty(), "{:?}", player.calls());
    assert_eq!(
        view.read_with(&cx, |view, cx| view.video().read(cx).model().session()),
        Some(1)
    );
}

/// LightboxVideo.test.tsx, "consumes fullscreen Escape …", narrow=true, and "routes
/// native Escape through confirmation, drawer and lightbox priority": in a narrow
/// window the delete button opens the drawer with the confirmation over the playing
/// video (nothing native hides, ADR 0057); Escape closes the confirmation, then the
/// drawer, then the lightbox, which closes the session.
#[gpui::test]
fn routes_escape_through_confirmation_drawer_and_lightbox_in_a_narrow_window(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = open_with(&fixture, player.clone(), cx);
    cx.simulate_resize(size(px(700.0), px(720.0)));
    settle(&fixture, &mut cx);
    select(&window, 0, &mut cx);
    settle(&fixture, &mut cx);
    let view = view(&window, &cx);
    player.take_calls();

    click(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    assert!(view.read_with(&cx, |view, _| view
        .session()
        .is_some_and(|session| session.confirm().is_open())));
    assert_eq!(phase(&view, &cx), VideoPhase::Playing, "playback goes on");

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, _| view
        .session()
        .is_some_and(|session| !session.confirm().is_open())));
    assert!(
        drawn(lightbox::SIDEBAR_SELECTOR, &mut cx),
        "the drawer stays"
    );
    cx.simulate_keystrokes("escape");
    // The drawer slides out.
    cx.executor().advance_clock(Duration::from_millis(300));
    settle(&fixture, &mut cx);
    assert!(!drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    assert_eq!(selected_id(&window, &cx), Some(1));
    assert!(opens_and_closes(&player).is_empty());
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), None);
    assert!(player.calls().contains(&PlayerCall::Close(1)));
}

/// Escape order of the epic: the speed menu, then the video's fullscreen, then the
/// lightbox.
#[gpui::test]
fn escape_closes_the_speed_menu_then_fullscreen_then_the_lightbox(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    click(lightbox::VIDEO_FULLSCREEN_ID, &mut cx);
    settle(&fixture, &mut cx);
    click(lightbox::VIDEO_RATE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, _| view.video_rate_menu_open()));

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!view.read_with(&cx, |view, _| view.video_rate_menu_open()));
    assert!(fullscreen(&mut cx), "the menu only");
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!fullscreen(&mut cx));
    assert_eq!(selected_id(&window, &cx), Some(1));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), None);
}

/// LightboxVideo.test.tsx, "restores image layout when navigating away from a
/// fullscreen native session".
#[gpui::test]
fn restores_the_window_when_navigating_from_a_fullscreen_video_to_an_image(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    click(lightbox::VIDEO_FULLSCREEN_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx));
    select(&window, 2, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(3));
    assert!(!fullscreen(&mut cx));
    assert!(!view.read_with(&cx, |view, _| view
        .session()
        .is_some_and(|session| session.is_fullscreen())));
    assert!(player.calls().contains(&PlayerCall::Close(1)));
    assert_eq!(phase(&view, &cx), VideoPhase::None);
    assert!(!drawn(lightbox::VIDEO_PLAYER_SELECTOR, &mut cx));
}

/// LightboxVideo.test.tsx, "keeps seek and pause keys on the video and suppresses
/// repeats and modifiers".
#[gpui::test]
fn suppresses_held_keys_and_modifiers_on_the_player(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    click(lightbox::VIDEO_PLAYER_SELECTOR, &mut cx);
    settle(&fixture, &mut cx);
    player.take_calls();

    key_down("enter", true, &mut cx);
    key_down("space", true, &mut cx);
    cx.simulate_keystrokes("ctrl-right");
    cx.simulate_keystrokes("shift-left");
    settle(&fixture, &mut cx);
    assert!(player.controls().is_empty(), "{:?}", player.controls());
    assert_eq!(selected_id(&window, &cx), Some(1), "no navigation either");

    key_down("enter", false, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(player.controls(), [(1, PlayerCommand::TogglePause)]);
}

/// LightboxVideo.test.tsx, "closes playback on logical close while retaining the
/// exiting dialog".
#[gpui::test]
fn closes_playback_when_the_lightbox_closes(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    player.take_calls();
    close_lightbox(&window, &mut cx);
    cx.run_until_parked();
    let calls = player.calls();
    assert!(calls.contains(&PlayerCall::Close(1)), "{calls:?}");
    assert!(calls.contains(&PlayerCall::CancelOpen(1)), "{calls:?}");
    assert_eq!(phase(&view, &cx), VideoPhase::None);
    // Once the dialog has faded out, nothing of the video is drawn.
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(&fixture, &mut cx);
    assert!(!drawn(lightbox::VIDEO_PLAYER_SELECTOR, &mut cx));
}

/// LightboxVideo.test.tsx, "cancels a pending open on close and closes its late
/// session" (the window half; the late session is the model's,
/// \`lightbox_video_ported.rs\`).
#[gpui::test]
fn cancels_a_pending_open_when_the_lightbox_closes(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::manual());
    let (window, mut cx) = open_with(&fixture, player.clone(), cx);
    select(&window, 0, &mut cx);
    settle(&fixture, &mut cx);
    let view = view(&window, &cx);
    assert_eq!(player.waiting_opens(), [1]);
    assert_eq!(phase(&view, &cx), VideoPhase::Opening);
    assert!(drawn(lightbox::VIDEO_POSTER_SELECTOR, &mut cx));
    close_lightbox(&window, &mut cx);
    settle(&fixture, &mut cx);
    assert!(player.calls().contains(&PlayerCall::CancelOpen(1)));
    assert!(player.waiting_opens().is_empty());
    assert_eq!(phase(&view, &cx), VideoPhase::None);
}

/// LightboxVideo.test.tsx, "retries failed native opening …" (the window half): the
/// video's error with Retry, then the video.
#[gpui::test]
fn retries_a_failed_open_from_the_error_state(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::manual());
    let (window, mut cx) = open_with(&fixture, player.clone(), cx);
    select(&window, 0, &mut cx);
    settle(&fixture, &mut cx);
    let view = view(&window, &cx);
    player.fail_open(1, "decoder failed");
    settle(&fixture, &mut cx);
    assert_eq!(phase(&view, &cx), VideoPhase::Failed);
    assert!(drawn(lightbox::MEDIA_ERROR_SELECTOR, &mut cx));
    assert!(!drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));

    click(lightbox::VIDEO_RETRY_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(player.waiting_opens(), [2]);
    assert_eq!(player.commit(2), Some(1));
    settle(&fixture, &mut cx);
    assert_eq!(phase(&view, &cx), VideoPhase::Playing);
    assert!(!drawn(lightbox::MEDIA_ERROR_SELECTOR, &mut cx));
    assert!(drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));
}

/// Acceptance "Odtwarzanie": the frame is drawn in a rectangle fitted to the size the
/// player reports, before it to the stored size: metadata of a square video changes
/// the shape frames are rendered at, never above the source.
#[gpui::test]
fn metadata_reshapes_the_rendered_video(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (_window, mut cx) = playing(&fixture, &player, 0, cx);
    let before = cx
        .debug_bounds(lightbox::VIDEO_PLAYER_SELECTOR)
        .expect("player");
    player.take_calls();
    player.emit(PlayerEvent::Metadata {
        session: 1,
        duration: 6.0,
        width: 300,
        height: 300,
    });
    settle(&fixture, &mut cx);
    let size = player.calls().into_iter().find_map(|call| match call {
        PlayerCall::RenderSize { width, height, .. } => Some((width, height)),
        _ => None,
    });
    let (width, height) = size.expect("a new render size");
    assert_eq!(width, height, "the square shape");
    assert!(width <= 300, "never above the source: {width}");
    let after = cx
        .debug_bounds(lightbox::VIDEO_PLAYER_SELECTOR)
        .expect("player");
    assert!(
        (f32::from(before.size.width) / f32::from(before.size.height) - 16.0 / 9.0).abs() < 0.05,
        "before the metadata, the stored 640 x 360: {before:?}"
    );
    assert!(
        (f32::from(after.size.width) - f32::from(after.size.height)).abs() <= 1.0,
        "after it, the reported square: {after:?}"
    );
}

/// Acceptance "Kontrolki": seeking is off until the duration is known.
#[gpui::test]
fn the_seek_bar_takes_no_input_before_the_duration_is_known(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = open_with(&fixture, player.clone(), cx);
    select(&window, 0, &mut cx);
    settle(&fixture, &mut cx);
    player.emit_snapshot(|snapshot| snapshot.paused = false);
    settle(&fixture, &mut cx);
    player.take_calls();
    let seek = cx
        .debug_bounds(lightbox::VIDEO_SEEK_SELECTOR)
        .expect("seek bar");
    cx.simulate_click(seek.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(
        !player
            .controls()
            .iter()
            .any(|(_, command)| matches!(command, PlayerCommand::Seek(_))),
        "{:?}",
        player.controls()
    );
}

/// Acceptance "Kontrolki": unmuting at zero volume brings the volume back to 100 %.
#[gpui::test]
fn the_mute_button_at_zero_volume_brings_full_volume_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (_window, mut cx) = playing(&fixture, &player, 0, cx);
    player.emit_snapshot(|snapshot| {
        snapshot.duration = 6.0;
        snapshot.paused = false;
        snapshot.volume = 0.0;
    });
    settle(&fixture, &mut cx);
    player.take_calls();
    click(lightbox::VIDEO_MUTE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(
        player.controls(),
        [
            (1, PlayerCommand::SetVolume(1.0)),
            (1, PlayerCommand::SetMuted(false))
        ]
    );
}

/// Acceptance "Klawisze": \`F\` toggles the video's fullscreen from anywhere in the
/// lightbox but a text field, where it is typed.
#[gpui::test]
fn f_in_the_tag_field_is_typed_not_a_fullscreen(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    let field = view.read_with(&cx, |view, cx| {
        view.focus_handle_of(FocusTarget::TagInput, cx)
    });
    cx.update(|window, cx| window.focus(&field, cx));
    cx.simulate_keystrokes("f");
    settle(&fixture, &mut cx);
    assert!(!fullscreen(&mut cx));
    assert!(!video_fullscreen(&view, &cx));

    // From the player's picture it is the video's fullscreen.
    click(lightbox::VIDEO_PLAYER_SELECTOR, &mut cx);
    cx.simulate_keystrokes("f");
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx) && video_fullscreen(&view, &cx));
}

/// Acceptance "Kontrolki": the control bar does not fade with the idle timer (the
/// floating buttons do).
#[gpui::test]
fn the_control_bar_stays_after_the_idle_timer(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (_window, mut cx) = playing(&fixture, &player, 0, cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    settle(&fixture, &mut cx);
    assert!(drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));
    // A press on the play button still works.
    player.take_calls();
    click(lightbox::VIDEO_PLAY_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(player.controls(), [(1, PlayerCommand::TogglePause)]);
}

/// Acceptance "Sesje": a frame of a retired session is never drawn for the next
/// video; its poster shows until its own first frame.
#[gpui::test]
fn a_frame_of_a_retired_session_is_not_drawn(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    select(&window, 1, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(
        view.read_with(&cx, |view, cx| view.video().read(cx).model().session()),
        Some(2)
    );
    player
        .frames()
        .publish(VideoFrame::filled(1, 64, 36, [9, 9, 9, 0xff]));
    settle(&fixture, &mut cx);
    assert!(!drawn(lightbox::VIDEO_FRAME_SELECTOR, &mut cx));
    assert!(drawn(lightbox::VIDEO_POSTER_SELECTOR, &mut cx));
    assert!(!view.read_with(&cx, |view, cx| view
        .video()
        .read(cx)
        .model()
        .first_frame_shown()));
    assert!(player.publish_frame(64, 36, 0x30));
    settle(&fixture, &mut cx);
    assert!(drawn(lightbox::VIDEO_FRAME_SELECTOR, &mut cx));
}

/// LightboxVideo.test.tsx, "opens by asset ID with translated native labels …":
/// another language keeps the session and the bar, and an arrow outside the player
/// still navigates (the labels themselves: \`lightbox_video_ported.rs\`).
#[gpui::test]
fn another_language_keeps_playback_and_the_keys(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    window
        .update(&mut cx, |shell, _, cx| {
            shell.runtime().clone().update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::SetLanguage(Language::Pl), cx)
            })
        })
        .unwrap();
    settle(&fixture, &mut cx);
    assert_eq!(phase(&view, &cx), VideoPhase::Playing);
    assert_eq!(
        player
            .calls()
            .iter()
            .filter(|call| matches!(call, PlayerCall::Open { .. }))
            .count(),
        1
    );
    focus_dialog(&view, &mut cx);
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
}
