//! The video of the GPUI lightbox in a window (epic E21), on GPUI's test platform with
//! the scripted backend on the deterministic executor and a [`FakePlayer`] installed
//! in place of libmpv: the poster until the first frame, the frame, the control bar,
//! the speed menu, the keys with the focus on the player and without it, Escape,
//! fullscreen, the error states, the textures of the frames, and frames that never
//! hold up a key.

use std::sync::Arc;

use gpui::{point, px, Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use media_tagger_client::{
    backend::{BackendError, FakeBackend, ThumbnailImage, ThumbnailReply},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    lightbox::{
        video::{
            FakePlayer, PlayerCall, PlayerCommand, PlayerEvent, UnavailablePlayer, VideoPhase,
            VideoPlayer as _,
        },
        FocusTarget, LightboxCommand,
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

#[gpui::test]
fn the_poster_shows_until_the_first_frame_and_then_the_frame(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    assert_eq!(phase(&view, &cx), VideoPhase::Playing);
    assert!(drawn(lightbox::VIDEO_POSTER_SELECTOR, &mut cx));
    assert!(!drawn(lightbox::VIDEO_FRAME_SELECTOR, &mut cx));
    assert!(drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));
    assert!(
        !drawn(lightbox::IMAGE_SELECTOR, &mut cx),
        "no placeholder, no picture"
    );
    let calls = player.calls();
    assert!(
        calls.iter().any(|call| matches!(call, PlayerCall::Open { request: 1, path } if path.ends_with("clip-1.mp4"))),
        "{calls:?}"
    );
    let size = calls.iter().find_map(|call| match call {
        PlayerCall::RenderSize { width, height, .. } => Some((*width, *height)),
        _ => None,
    });
    let (width, height) = size.expect("the render size was sent");
    assert!(width <= 640 && height <= 360, "never above the source");
    assert_eq!(width * 9, height * 16, "the shape of the video");

    assert!(player.publish_frame(width, height, 0x80));
    settle(&fixture, &mut cx);
    assert!(drawn(lightbox::VIDEO_FRAME_SELECTOR, &mut cx));
    assert!(!drawn(lightbox::VIDEO_POSTER_SELECTOR, &mut cx));
    assert!(view.read_with(&cx, |view, cx| view
        .video()
        .read(cx)
        .model()
        .first_frame_shown()));
}

#[gpui::test]
fn the_bar_s_buttons_send_their_controls(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (_window, mut cx) = playing(&fixture, &player, 0, cx);
    player.take_calls();

    click(lightbox::VIDEO_PLAY_ID, &mut cx);
    click(lightbox::VIDEO_MUTE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(
        player.controls(),
        [
            (1, PlayerCommand::TogglePause),
            (1, PlayerCommand::SetMuted(true))
        ]
    );

    // The middle of the seek bar is the middle of the clip.
    let seek = cx
        .debug_bounds(lightbox::VIDEO_SEEK_SELECTOR)
        .expect("seek bar");
    cx.simulate_click(seek.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    let last = player.controls().last().copied();
    match last {
        Some((1, PlayerCommand::Seek(time))) => assert!((time - 3.0).abs() < 0.2, "{time}"),
        other => panic!("{other:?}"),
    }
    // The volume slider sets the volume and unmutes.
    let volume = cx
        .debug_bounds(lightbox::VIDEO_VOLUME_SELECTOR)
        .expect("volume");
    cx.simulate_click(volume.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    let controls = player.controls();
    let tail = &controls[controls.len() - 2..];
    assert!(
        matches!(tail[0], (1, PlayerCommand::SetVolume(volume)) if (volume - 0.5).abs() < 0.1),
        "{tail:?}"
    );
    assert_eq!(tail[1], (1, PlayerCommand::SetMuted(false)));
    assert!(
        !player.controls().contains(&(1, PlayerCommand::TogglePause))
            || player
                .controls()
                .iter()
                .filter(|(_, command)| *command == PlayerCommand::TogglePause)
                .count()
                == 1,
        "a press on the bar is not a click on the picture"
    );
}

#[gpui::test]
fn the_speed_menu_closes_with_escape_or_a_press_beside_it_and_sets_the_rate(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    let menu_open =
        |cx: &VisualTestContext| view.read_with(cx, |view, _| view.video_rate_menu_open());

    click(lightbox::VIDEO_RATE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(menu_open(&cx));
    assert!(drawn(lightbox::VIDEO_RATE_MENU_SELECTOR, &mut cx));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!menu_open(&cx));
    assert_eq!(
        selected_id(&window, &cx),
        Some(1),
        "Escape closed the menu only"
    );

    click(lightbox::VIDEO_RATE_ID, &mut cx);
    settle(&fixture, &mut cx);
    player.take_calls();
    // A press on the picture beside the menu only closes it.
    let picture = cx
        .debug_bounds(lightbox::VIDEO_PLAYER_SELECTOR)
        .expect("player");
    cx.simulate_click(picture.origin + point(px(10.), px(10.)), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(!menu_open(&cx));
    assert!(player.controls().is_empty(), "the press is eaten");
    assert_eq!(selected_id(&window, &cx), Some(1));

    click(lightbox::VIDEO_RATE_ID, &mut cx);
    settle(&fixture, &mut cx);
    let option: &'static str = Box::leak(lightbox::rate_option_selector(1.5).into_boxed_str());
    click(option, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(player.controls(), [(1, PlayerCommand::SetRate(1.5))]);
    assert!(!menu_open(&cx));

    // The choice gives the focus back to the speed button, whose arrows neither seek
    // nor go to another result.
    let rate_focus = view.read_with(&cx, |view, _| view.video_rate_focus().clone());
    assert!(cx.update(|window, _| rate_focus.is_focused(window)));
    player.take_calls();
    for key in ["right", "left"] {
        cx.simulate_keystrokes(key);
        settle(&fixture, &mut cx);
        assert!(player.controls().is_empty(), "{key} did not seek");
        assert_eq!(selected_id(&window, &cx), Some(1), "{key} did not navigate");
    }
}

#[gpui::test]
fn the_arrows_seek_on_the_player_and_navigate_elsewhere(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    player.take_calls();

    // A click on the picture focuses the player and flips the pause.
    click(lightbox::VIDEO_PLAYER_SELECTOR, &mut cx);
    settle(&fixture, &mut cx);
    let focus = view.read_with(&cx, |view, _| view.video_player_focus().clone());
    assert!(cx.update(|window, _| focus.is_focused(window)));
    for key in ["right", "left", "space", "enter"] {
        cx.simulate_keystrokes(key);
    }
    settle(&fixture, &mut cx);
    assert_eq!(
        player.controls(),
        [
            (1, PlayerCommand::TogglePause),
            (1, PlayerCommand::SeekRelative(5.0)),
            (1, PlayerCommand::SeekRelative(-5.0)),
            (1, PlayerCommand::TogglePause),
            (1, PlayerCommand::TogglePause),
        ]
    );
    assert_eq!(
        selected_id(&window, &cx),
        Some(1),
        "the arrows did not navigate"
    );

    // The play button takes the arrows too.
    click(lightbox::VIDEO_PLAY_ID, &mut cx);
    player.take_calls();
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(player.controls(), [(1, PlayerCommand::SeekRelative(5.0))]);

    // Outside the player the arrows go to the next result.
    let dialog = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));
    cx.update(|window, cx| window.focus(&dialog, cx));
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
}

#[gpui::test]
fn fullscreen_hides_the_panels_and_ends_with_escape_navigation_and_close(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    assert!(drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    assert!(drawn(lightbox::RAIL_SELECTOR, &mut cx));

    click(lightbox::VIDEO_FULLSCREEN_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx));
    assert!(!drawn(lightbox::SIDEBAR_SELECTOR, &mut cx));
    assert!(!drawn(lightbox::RAIL_SELECTOR, &mut cx));
    assert!(drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!fullscreen(&mut cx));
    assert_eq!(selected_id(&window, &cx), Some(1));
    assert!(
        drawn(lightbox::SIDEBAR_SELECTOR, &mut cx),
        "the panel kept its choice"
    );

    // F, then the next result (with the focus on the dialog, not on the bar's
    // button, whose arrows seek): the window comes back.
    let view = self::view(&window, &cx);
    let dialog = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));
    cx.update(|window, cx| window.focus(&dialog, cx));
    cx.simulate_keystrokes("f");
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx));
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
    assert!(!fullscreen(&mut cx));

    // F, then the close: the window comes back too.
    cx.simulate_keystrokes("f");
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx));
    window
        .update(&mut cx, |shell, _, cx| {
            shell.runtime().clone().update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::lightbox(LightboxCommand::Close), cx)
            })
        })
        .unwrap();
    settle(&fixture, &mut cx);
    assert!(!fullscreen(&mut cx));
}

#[gpui::test]
fn an_error_offers_retry_and_a_control_error_a_notice_to_close(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);

    player.fail_controls(Some("libmpv control failed"));
    click(lightbox::VIDEO_PLAY_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(drawn(lightbox::VIDEO_CONTROL_ERROR_SELECTOR, &mut cx));
    assert_eq!(phase(&view, &cx), VideoPhase::Playing, "the video plays on");
    click(lightbox::VIDEO_CONTROL_ERROR_CLOSE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(!drawn(lightbox::VIDEO_CONTROL_ERROR_SELECTOR, &mut cx));
    player.fail_controls(None);

    player.emit(PlayerEvent::Error {
        session: 1,
        message: "libmpv could not decode the video".into(),
    });
    settle(&fixture, &mut cx);
    assert_eq!(phase(&view, &cx), VideoPhase::Failed);
    assert!(drawn(lightbox::MEDIA_ERROR_SELECTOR, &mut cx));
    assert!(!drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));
    click(lightbox::VIDEO_RETRY_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(phase(&view, &cx), VideoPhase::Playing);
    assert_eq!(
        view.read_with(&cx, |view, cx| view.video().read(cx).model().session()),
        Some(2)
    );
}

#[gpui::test]
fn without_libmpv_the_video_fails_and_the_lightbox_works_on(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open_with(
        &fixture,
        Arc::new(UnavailablePlayer::new("libmpv initialization failed")),
        cx,
    );
    let view = view(&window, &cx);
    select(&window, 0, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(phase(&view, &cx), VideoPhase::Failed);
    assert!(drawn(lightbox::MEDIA_ERROR_SELECTOR, &mut cx));
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), None);
}

/// A hundred frames leave at most three textures alive: the one drawn, one retired
/// and dropped at the next frame of the window, and none waiting.
#[gpui::test]
fn a_hundred_frames_leave_at_most_three_textures(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    for shade in 0..100_u8 {
        player.publish_frame(64, 36, shade);
        if shade % 3 == 0 {
            // Several frames between two draws: only the newest becomes a texture.
            player.publish_frame(64, 36, shade.wrapping_add(1));
        }
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        let live = view.read_with(&cx, |view, cx| view.video().read(cx).textures().live());
        assert!(live <= 3, "{live} textures after frame {shade}");
    }
    let (made, released) =
        view.read_with(&cx, |view, cx| view.video().read(cx).textures().counts());
    assert!(
        made >= 100 && made - released <= 2,
        "{made} made, {released} dropped"
    );
    let (published, replaced, wakes) = player.frames().counts();
    assert!(
        published > 100 && replaced > 0 && wakes <= 100,
        "{published} {replaced} {wakes}"
    );
}

/// A video row without a verified preview path, whose details are still on their way
/// or failed, has no source and no stage (the details spinner or notice shows), and
/// nothing plays: the player is opened once the path is known, as the Solid stage
/// mounts `LightboxVideoPlayer` only when `selected.path` is set.
#[gpui::test]
fn a_video_without_its_path_opens_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let rows = || {
        (0..TOTAL)
            .map(|index| AssetSummary {
                preview_path: None,
                ..summary(index)
            })
            .collect::<Vec<_>>()
    };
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
        // The second video's details fail, also when they are read ahead.
        .on_get_asset_details(|asset_id| {
            if asset_id == 2 {
                return Err(BackendError::rejected("read"));
            }
            let summary = AssetSummary {
                preview_path: None,
                ..summary(usize::try_from(asset_id - 1).unwrap())
            };
            Ok(Some(AssetDetails {
                path: format!("/media/{}", summary.file_name),
                summary,
                size_bytes: 2048,
                thumb_path: None,
                tags: vec!["cat".to_owned()],
            }))
        });
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = open_with(&fixture, player.clone(), cx);
    let view = view(&window, &cx);
    let opened = |player: &FakePlayer| {
        player
            .calls()
            .iter()
            .any(|call| matches!(call, PlayerCall::BeginOpen(_) | PlayerCall::Open { .. }))
    };
    let select_unverified = |index: usize, cx: &mut VisualTestContext| {
        let mut asset = summary(index);
        asset.preview_path = None;
        window
            .update(cx, |shell, _, cx| {
                shell.runtime().clone().update(cx, |runtime, cx| {
                    runtime.send(
                        RuntimeInput::lightbox(LightboxCommand::Select {
                            asset: Box::new(asset),
                            index: Some(index),
                        }),
                        cx,
                    )
                })
            })
            .expect("the window is open");
    };

    // The details are on their way: the executor has not run the read yet.
    select_unverified(0, &mut cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    assert_eq!(selected_id(&window, &cx), Some(1));
    assert_eq!(phase(&view, &cx), VideoPhase::None);
    assert!(!opened(&player), "{:?}", player.calls());
    assert!(!drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));
    // They arrive with the path: the video opens.
    settle(&fixture, &mut cx);
    assert!(opened(&player), "{:?}", player.calls());
    assert_ne!(phase(&view, &cx), VideoPhase::None);

    // The details of the next video fail: the one before is closed and nothing opens.
    player.take_calls();
    select_unverified(1, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
    assert_eq!(phase(&view, &cx), VideoPhase::None);
    assert!(!opened(&player), "{:?}", player.calls());
    assert!(!drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));
}

/// Frames that keep coming never hold up a key or a reply of the runtime: the next
/// result is shown with the next frame.
#[gpui::test]
fn continuous_frames_do_not_hold_up_a_key(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    let dialog = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));
    cx.update(|window, cx| window.focus(&dialog, cx));
    for shade in 0..20_u8 {
        player.publish_frame(64, 36, shade);
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    player.publish_frame(64, 36, 1);
    cx.simulate_keystrokes("right");
    player.publish_frame(64, 36, 2);
    fixture.executor.run_all();
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(selected_id(&window, &cx), Some(2));
}

/// Another language changes the labels and does not open the video again.
#[gpui::test]
fn another_language_keeps_the_session(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    player.take_calls();
    window
        .update(&mut cx, |shell, _, cx| {
            shell.runtime().clone().update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::SetLanguage(Language::De), cx)
            })
        })
        .unwrap();
    settle(&fixture, &mut cx);
    assert!(drawn(lightbox::VIDEO_CONTROLS_SELECTOR, &mut cx));
    assert!(
        !player
            .take_calls()
            .iter()
            .any(|call| matches!(call, PlayerCall::Open { .. } | PlayerCall::Close(_))),
        "the video plays on"
    );
}
