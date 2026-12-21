//! The video of the GPUI lightbox in a window (epic E21), on GPUI's test platform with
//! the scripted backend on the deterministic executor and a [`FakePlayer`] installed
//! in place of libmpv: the poster until the first frame, the frame, the control bar,
//! the speed menu, the keys with the focus on the player and without it, Escape,
//! fullscreen, the error states, the textures of the frames, and frames that never
//! hold up a key.

use crate::support::{
    drawn, selected_id, video_helpers::click, video_helpers::fullscreen, video_helpers::open_with,
    video_helpers::phase, video_helpers::playing, video_helpers::select, video_helpers::settle,
    video_helpers::summary, video_helpers::view, video_helpers::Fixture, video_helpers::TOTAL,
};
use std::sync::Arc;

use gpui::{point, px, Modifiers, TestAppContext, VisualTestContext};
use media_tagger_client::{
    backend::BackendError,
    i18n::Language,
    lightbox::{
        video::{
            FakePlayer, PlayerCall, PlayerCommand, PlayerEvent, UnavailablePlayer, VideoPhase,
            VideoPlayer as _,
        },
        FocusTarget, LightboxCommand,
    },
    runtime::RuntimeInput,
};
use media_tagger_core::models::{
    AssetDetails, AssetQueryPageResult, AssetSummary, StartAssetQueryResult,
};
use media_tagger_gpui::views::lightbox::{self};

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
    // The menu was opened by a press: the focus goes to the player, not the button
    // (ADR 0088).
    let player_focus = view.read_with(&cx, |view, _| view.video_player_focus().clone());
    assert!(cx.update(|window, _| player_focus.is_focused(window)));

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

    // A choice by the pointer leaves the focus to the player, not to the speed
    // button, whose arrows would do nothing: they seek.
    let rate_focus = view.read_with(&cx, |view, _| view.video_rate_focus().clone());
    assert!(!cx.update(|window, _| rate_focus.is_focused(window)));
    assert!(cx.update(|window, _| player_focus.is_focused(window)));
    player.take_calls();
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(player.controls(), [(1, PlayerCommand::SeekRelative(5.0))]);
    assert_eq!(selected_id(&window, &cx), Some(1));
}

/// A press or a drag on the seek bar seeks and gives the focus to the player: the
/// arrows seek by five seconds (ADR 0088). A press beside the video, or Escape, gives
/// the arrows back to the results.
#[gpui::test]
fn a_press_on_the_seek_bar_gives_the_arrows_to_the_video(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    let seek_focus = view.read_with(&cx, |view, _| view.video_seek_focus().clone());
    let player_focus = view.read_with(&cx, |view, _| view.video_player_focus().clone());
    let dialog = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));
    player.take_calls();

    let seek = cx
        .debug_bounds(lightbox::VIDEO_SEEK_SELECTOR)
        .expect("seek bar");
    cx.simulate_click(seek.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(
        matches!(player.controls().last(), Some((1, PlayerCommand::Seek(_)))),
        "{:?}",
        player.controls()
    );
    assert!(!cx.update(|window, _| seek_focus.is_focused(window)));
    assert!(cx.update(|window, _| player_focus.is_focused(window)));
    player.take_calls();
    cx.simulate_keystrokes("right");
    cx.simulate_keystrokes("left");
    settle(&fixture, &mut cx);
    assert_eq!(
        player.controls(),
        [
            (1, PlayerCommand::SeekRelative(5.0)),
            (1, PlayerCommand::SeekRelative(-5.0)),
        ]
    );
    assert_eq!(
        selected_id(&window, &cx),
        Some(1),
        "the arrows did not navigate"
    );

    // Escape takes the focus out of the video first; the lightbox stays open.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(cx.update(|window, _| dialog.is_focused(window)));
    assert_eq!(
        selected_id(&window, &cx),
        Some(1),
        "the first Escape closes nothing"
    );
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));

    // On the next video, a press on the seek bar and then on the stage beside the
    // letterboxed picture: the arrows go to the results again.
    let seek = cx
        .debug_bounds(lightbox::VIDEO_SEEK_SELECTOR)
        .expect("seek bar");
    cx.simulate_click(seek.center(), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(cx.update(|window, _| player_focus.is_focused(window)));
    let stage = cx.debug_bounds(lightbox::STAGE_SELECTOR).expect("stage");
    let picture = cx
        .debug_bounds(lightbox::VIDEO_PLAYER_SELECTOR)
        .expect("player");
    assert!(
        picture.top() > stage.top() + px(8.),
        "{stage:?} {picture:?}"
    );
    cx.simulate_click(
        point(stage.center().x, stage.top() + px(4.)),
        Modifiers::none(),
    );
    settle(&fixture, &mut cx);
    assert!(cx.update(|window, _| dialog.is_focused(window)));
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(3));
}

/// The seek bar as Tab reaches it seeks by five seconds with the arrows, as its
/// tooltip says (ADR 0088).
#[gpui::test]
fn the_seek_bar_focused_by_tab_seeks_five_seconds(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    let seek_focus = view.read_with(&cx, |view, _| view.video_seek_focus().clone());
    cx.update(|window, cx| window.focus(&seek_focus, cx));
    player.take_calls();
    cx.simulate_keystrokes("right");
    cx.simulate_keystrokes("left");
    settle(&fixture, &mut cx);
    assert_eq!(
        player.controls(),
        [
            (1, PlayerCommand::SeekRelative(5.0)),
            (1, PlayerCommand::SeekRelative(-5.0)),
        ]
    );
    assert_eq!(selected_id(&window, &cx), Some(1));
    // Its other keys keep their steps: End goes to the end of the video.
    player.take_calls();
    cx.simulate_keystrokes("end");
    settle(&fixture, &mut cx);
    assert!(
        matches!(player.controls().last(), Some((1, PlayerCommand::Seek(_)))),
        "{:?}",
        player.controls()
    );
}

#[gpui::test]
fn the_arrows_seek_on_the_player_and_navigate_elsewhere(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    player.take_calls();

    // A click on the picture flips the pause and gives the focus to the player
    // (ADR 0088), where Space flips it again and the arrows seek.
    click(lightbox::VIDEO_PLAYER_SELECTOR, &mut cx);
    settle(&fixture, &mut cx);
    let focus = view.read_with(&cx, |view, _| view.video_player_focus().clone());
    let dialog = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));
    assert!(cx.update(|window, _| focus.is_focused(window)));
    cx.simulate_keystrokes("space");
    settle(&fixture, &mut cx);
    assert_eq!(
        player.controls(),
        [
            (1, PlayerCommand::TogglePause),
            (1, PlayerCommand::TogglePause)
        ]
    );
    player.take_calls();

    for key in ["right", "left", "space", "enter"] {
        cx.simulate_keystrokes(key);
    }
    settle(&fixture, &mut cx);
    assert_eq!(
        player.controls(),
        [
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

    // The play button as Tab reaches it takes the arrows too.
    let play = view.read_with(&cx, |view, _| view.video_play_focus().clone());
    cx.update(|window, cx| window.focus(&play, cx));
    player.take_calls();
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(player.controls(), [(1, PlayerCommand::SeekRelative(5.0))]);

    // A click on a button of the bar gives the focus to the player: the arrows seek.
    click(lightbox::VIDEO_PLAY_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.update(|window, _| focus.is_focused(window)));
    assert!(!cx.update(|window, _| play.is_focused(window)));
    player.take_calls();
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(player.controls(), [(1, PlayerCommand::SeekRelative(5.0))]);
    assert_eq!(selected_id(&window, &cx), Some(1));

    // Escape gives the arrows back to the results.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(cx.update(|window, _| dialog.is_focused(window)));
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

/// Design v3.1 Stage 4 (D12): video mode renders exactly one Fullscreen button
/// (in the integrated video bar only); the Action Rail's Fullscreen button is hidden.
#[gpui::test]
fn video_mode_renders_exactly_one_fullscreen_button_in_video_bar_only(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (_window, mut cx) = playing(&fixture, &player, 0, cx);
    assert!(
        drawn(lightbox::VIDEO_FULLSCREEN_ID, &mut cx),
        "video bar Fullscreen button is drawn"
    );
    assert!(
        !drawn(lightbox::FULLSCREEN_ID, &mut cx),
        "Action Rail Fullscreen button is hidden in video mode"
    );
    assert!(
        drawn(lightbox::RAIL_SELECTOR, &mut cx),
        "Action Rail remains visible below the video stage"
    );
    click(lightbox::VIDEO_FULLSCREEN_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(fullscreen(&mut cx));
}

#[gpui::test]
fn seekbar_hover_tooltip_previews_cursor_timestamp_instead_of_playback_position(
    cx: &mut TestAppContext,
) {
    use gpui::{point, px, Modifiers};
    use media_tagger_client::controls::TOOLTIP_SHOW_DELAY;
    use media_tagger_gpui::ui::tooltip;
    use std::time::Duration;

    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (_window, mut cx) = playing(&fixture, &player, 0, cx);
    // Playback is at 0:00 of a 100s video (01:40).
    player.emit_snapshot(|s| {
        s.current_time = 0.0;
        s.duration = 100.0;
        s.paused = true;
    });
    settle(&fixture, &mut cx);

    let seek = cx
        .debug_bounds(lightbox::VIDEO_SEEK_SELECTOR)
        .expect("seekbar is drawn");
    // Hover the exact horizontal center of the seekbar -> 50% of 100s = 0:50.
    let mid = point(seek.center().x, seek.center().y);
    cx.simulate_mouse_move(mid, None, Modifiers::none());
    cx.executor()
        .advance_clock(TOOLTIP_SHOW_DELAY + Duration::from_millis(50));
    settle(&fixture, &mut cx);
    let mid_selector: &'static str =
        Box::leak(tooltip::tooltip_selector("Seek · 0:50").into_boxed_str());
    assert!(
        cx.debug_bounds(mid_selector).is_some(),
        "seekbar hover tooltip must preview hovered timestamp 0:50 rather than playback 0:00"
    );

    // Moving near the right edge previews a later timestamp (near 1:40).
    let near_end = point(seek.right() - px(2.0), seek.center().y);
    cx.simulate_mouse_move(near_end, None, Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(mid_selector).is_none(),
        "moving cursor along seekbar updates hovered timestamp tooltip live"
    );
}

#[gpui::test]
fn fast_click_on_video_seek_and_volume_ends_drag_and_unblocks_progress(cx: &mut TestAppContext) {
    use gpui::{point, Modifiers, MouseButton};
    use media_tagger_gpui::ui::tooltip;

    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (_window, mut cx) = playing(&fixture, &player, 0, cx);
    player.emit_snapshot(|s| {
        s.current_time = 10.0;
        s.duration = 100.0;
        s.paused = false;
        s.volume = 0.5;
    });
    settle(&fixture, &mut cx);

    for selector in [
        lightbox::VIDEO_SEEK_SELECTOR,
        lightbox::VIDEO_VOLUME_SELECTOR,
    ] {
        let bar = cx.debug_bounds(selector).expect("slider is drawn");
        let at = point(bar.origin.x + bar.size.width * 0.7, bar.center().y);
        // Back-to-back MouseDown + MouseUp before any frame paints and without MouseMove.
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        settle(&fixture, &mut cx);
        assert!(
            cx.debug_bounds(tooltip::TOOLTIP_SELECTOR).is_none(),
            "fast click on {selector} must not leave a pinned Tier 3 tooltip"
        );
    }

    // Playback continues advancing without being frozen by a stuck seek_drag.
    player.emit_snapshot(|s| {
        s.current_time = 42.0;
        s.duration = 100.0;
        s.paused = false;
    });
    settle(&fixture, &mut cx);
    let time_bounds = cx
        .debug_bounds(lightbox::VIDEO_TIME_SELECTOR)
        .expect("time readout");
    assert!(time_bounds.size.width > gpui::px(0.0));
}

/// BUG-08 (E2E S24) regression: the video speed menu navigates options with
/// ArrowDown / ArrowUp (wrapping) and Home / End, applies the focused option on
/// Enter / Space, keeps Tab / Shift+Tab contained inside the menu without escaping
/// into background controls, and closes cleanly on Escape.
#[gpui::test]
fn the_speed_menu_navigates_with_arrows_traps_tab_and_closes_on_escape(cx: &mut TestAppContext) {
    use media_tagger_client::lightbox::video::PLAYBACK_RATES;

    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    let menu_open =
        |cx: &VisualTestContext| view.read_with(cx, |view, _| view.video_rate_menu_open());
    let entry_focused = |index: usize, cx: &mut VisualTestContext| {
        let handle = view
            .read_with(cx, |view, _| view.video_rate_entry_focus(index).cloned())
            .expect("rate entry handle");
        cx.update(|window, _| handle.is_focused(window))
    };

    // 1. S24 flow: click playbackRate button (current 1x at index 2), ArrowDown -> 1.25x, Enter applies.
    click(lightbox::VIDEO_RATE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(menu_open(&cx));
    assert!(entry_focused(2, &mut cx), "current rate 1x starts focused");

    player.take_calls();
    cx.simulate_keystrokes("down");
    settle(&fixture, &mut cx);
    assert!(
        entry_focused(3, &mut cx),
        "ArrowDown moves focus from 1x to 1.25x"
    );
    cx.simulate_keystrokes("enter");
    settle(&fixture, &mut cx);
    assert!(!menu_open(&cx), "Enter closes rate_menu");
    assert_eq!(
        player.controls(),
        [(1, PlayerCommand::SetRate(1.25))],
        "Enter applies 1.25x"
    );
    // Simulate player reporting the updated rate.
    player.emit_snapshot(|s| s.rate = 1.25);
    settle(&fixture, &mut cx);

    // 2. Open via keyboard from playbackRate button: arrows, Home/End, Tab wrap, Space, and Escape.
    let press_key = |key: &'static str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).expect("keystroke"),
        });
    };
    let rate_focus = view.read_with(&cx, |view, _| view.video_rate_focus().clone());
    cx.update(|window, cx| window.focus(&rate_focus, cx));
    settle(&fixture, &mut cx);
    press_key("enter", &mut cx);
    settle(&fixture, &mut cx);
    assert!(menu_open(&cx));
    assert!(entry_focused(3, &mut cx), "current rate 1.25x focused");

    // ArrowUp moves to 1x; Home jumps to 0.5x; ArrowUp wraps to 2x.
    cx.simulate_keystrokes("up");
    settle(&fixture, &mut cx);
    assert!(entry_focused(2, &mut cx));
    cx.simulate_keystrokes("home");
    settle(&fixture, &mut cx);
    assert!(entry_focused(0, &mut cx));
    cx.simulate_keystrokes("up");
    settle(&fixture, &mut cx);
    let last = PLAYBACK_RATES.len() - 1;
    assert!(entry_focused(last, &mut cx), "ArrowUp wraps to 2x");

    // Tab at 2x wraps back inside the menu to 0.5x (never escapes to background controls).
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    assert!(entry_focused(0, &mut cx), "Tab stays contained and wraps");

    // Shift+Tab at 0.5x wraps back to 2x; Space picks 2x and returns focus to playbackRate.
    cx.simulate_keystrokes("shift-tab");
    settle(&fixture, &mut cx);
    assert!(entry_focused(last, &mut cx));
    player.take_calls();
    press_key("space", &mut cx);
    settle(&fixture, &mut cx);
    assert!(!menu_open(&cx));
    assert_eq!(player.controls(), [(1, PlayerCommand::SetRate(2.0))]);
    assert!(
        cx.update(|window, _| rate_focus.is_focused(window)),
        "keyboard selection returns focus to playbackRate button"
    );

    // 3. Reopen via keyboard and press Escape: closes only rate_menu and returns focus to playbackRate.
    press_key("enter", &mut cx);
    settle(&fixture, &mut cx);
    assert!(menu_open(&cx));
    cx.simulate_keystrokes("end");
    settle(&fixture, &mut cx);
    assert!(entry_focused(last, &mut cx));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!menu_open(&cx));
    assert_eq!(selected_id(&window, &cx), Some(1), "lightbox stays open");
    assert!(
        cx.update(|window, _| rate_focus.is_focused(window)),
        "Escape returns focus to playbackRate button"
    );
}

/// Regression (E2E VID-2): when real GPUI fires `on_next_frame` at the start of the
/// next frame *before* drawing the newly opened speed menu, focus must remain on the
/// current playback rate entry (1.0x) so two Tabs + Enter pick 1.5x rather than 0.75x.
#[gpui::test]
fn the_speed_menu_keeps_current_rate_focus_when_next_frame_runs_before_draw(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let player = Arc::new(FakePlayer::new());
    let (window, mut cx) = playing(&fixture, &player, 0, cx);
    let view = view(&window, &cx);
    let entry_focused = |index: usize, cx: &mut VisualTestContext| {
        let handle = view
            .read_with(cx, |view, _| view.video_rate_entry_focus(index).cloned())
            .expect("rate entry handle");
        cx.update(|window, _| handle.is_focused(window))
    };

    click(lightbox::VIDEO_RATE_ID, &mut cx);
    // Simulate real GPUI's request_frame order: next-frame callbacks run BEFORE draw.
    cx.update(|window, cx| window.simulate_next_frame(cx));
    settle(&fixture, &mut cx);
    assert!(
        entry_focused(2, &mut cx),
        "current rate 1x (index 2) must stay focused after real-order frame delivery"
    );

    player.take_calls();
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    cx.simulate_keystrokes("enter");
    settle(&fixture, &mut cx);
    assert_eq!(
        player.controls(),
        [(1, PlayerCommand::SetRate(1.5))],
        "two Tabs from 1.0x followed by Enter must select 1.5x"
    );
}
