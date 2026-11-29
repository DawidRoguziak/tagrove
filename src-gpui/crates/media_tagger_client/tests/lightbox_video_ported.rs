//! The behaviour tests of the lightbox's video (epic E21) on the client side, ported
//! from the Solid suite (\`src/features/lightbox/video/__tests__/createNativeVideoSession.test.ts\`
//! and \`LightboxVideo.test.tsx\`) and from the unit tests of the Tauri player
//! (\`src-tauri/src/video/player.rs\`, \`surface.rs\`). Each test names the case it ports
//! in its doc comment.
//!
//! The session model runs on the deterministic executor with a [\`FakeBackend\`] and a
//! [\`FakePlayer\`]; the lightbox's rules for Escape and fullscreen run on [\`Session\`].
//! What the Solid cases check of the DOM (bounds of the native surface, resize
//! observers, \`requestAnimationFrame\`) has no counterpart: the GPUI view draws the
//! frame in its own layout (ADR 0057).

use std::{path::PathBuf, sync::Arc, time::Duration};

use media_tagger_client::{
    backend::{fake::Call, Backend, FakeBackend},
    exec::{Executor, ManualExecutor},
    i18n::{I18n, Language},
    library::{MutationError, TagStateError},
    lightbox::{
        video::ControlLabels,
        video::{
            controls::{seek_to, time_text},
            controls_bounds, format_rate, render_size, FakePlayer, FrameSlot, PlaybackSnapshot,
            PlayerCall, PlayerCommand, PlayerEvent, VideoFrame, VideoInput, VideoModel, VideoPhase,
            VideoPlayer, VideoRunner, PLAYBACK_RATES,
        },
        Dismissal, ImageRect, KeyOutcome, NavigationStatus, SelectedAsset, Session, Shown,
        StageKind, ViewerKey,
    },
    model::Driver,
};
use media_tagger_core::models::AssetSummary;

const MS: fn(u64) -> Duration = Duration::from_millis;

struct Rig {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    player: Arc<FakePlayer>,
    driver: Driver<VideoModel, VideoRunner>,
}

fn rig(player: FakePlayer) -> Rig {
    let backend = Arc::new(FakeBackend::new());
    backend.on_resolve_video_source(|id| Ok(PathBuf::from(format!("/synthetic/{id}.mp4"))));
    let executor = Arc::new(ManualExecutor::new());
    let player = Arc::new(player);
    let driver = Driver::new(
        VideoModel::new(),
        VideoRunner::new(
            Arc::clone(&backend) as Arc<dyn Backend>,
            Arc::clone(&player) as Arc<dyn VideoPlayer>,
        ),
        Arc::clone(&executor) as Arc<dyn Executor>,
    );
    Rig {
        backend,
        executor,
        player,
        driver,
    }
}

impl Rig {
    fn settle(&mut self) {
        loop {
            let ran = self.executor.run_all();
            let applied = self.driver.pump();
            if ran == 0 && applied == 0 {
                break;
            }
        }
    }

    fn model(&self) -> &VideoModel {
        self.driver.model()
    }

    fn activate(&mut self, asset_id: i64) {
        self.driver.handle(VideoInput::Activate { asset_id });
    }

    /// Sends \`event\` as the player would for \`activation\`, and applies it.
    fn deliver(&mut self, activation: u64, event: PlayerEvent) {
        self.driver
            .sender()
            .send(VideoInput::Player { activation, event });
        self.driver.pump();
    }

    fn opens(&self) -> Vec<(u64, PathBuf)> {
        self.player
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                PlayerCall::Open { request, path } => Some((request, path)),
                _ => None,
            })
            .collect()
    }
}

/// createNativeVideoSession.test.ts, "cancels a reservation that arrives after
/// unmount without opening media": the request reserved for a video that is no longer
/// shown is cancelled once its source is resolved, and nothing is opened.
#[test]
fn cancels_a_reservation_that_arrives_after_unmount_without_opening_media() {
    let mut rig = rig(FakePlayer::new());
    rig.activate(1);
    rig.driver.handle(VideoInput::Deactivate);
    rig.settle();
    assert_eq!(
        rig.player.calls(),
        [PlayerCall::BeginOpen(1), PlayerCall::CancelOpen(1)]
    );
    assert!(rig.opens().is_empty());
    assert_eq!(rig.model().phase(), VideoPhase::None);
    assert_eq!(rig.model().error(), None);
}

/// createNativeVideoSession.test.ts, "cancels a pending open and closes its late
/// committed session"; LightboxVideo.test.tsx, "cancels a pending open on close and
/// closes its late session".
#[test]
fn cancels_a_pending_open_and_closes_its_late_committed_session() {
    let mut rig = rig(FakePlayer::manual());
    rig.activate(1);
    rig.settle();
    assert_eq!(rig.player.waiting_opens(), [1]);
    let first = rig.model().activation();
    rig.player.take_calls();
    rig.driver.handle(VideoInput::Deactivate);
    assert_eq!(rig.player.take_calls(), [PlayerCall::CancelOpen(1)]);

    // The player had committed the open before the cancel reached it.
    rig.deliver(
        first,
        PlayerEvent::Opened {
            request: 1,
            session: 10,
        },
    );
    assert_eq!(rig.player.take_calls(), [PlayerCall::Close(10)]);
    assert_eq!(rig.model().phase(), VideoPhase::None);
    assert_eq!(rig.model().session(), None);
    assert_eq!(rig.model().error(), None, "no error for a cancelled open");
}

/// createNativeVideoSession.test.ts, "ignores old errors and bounds acknowledgements
/// during A to B to A navigation" (the error half; bounds belong to the native
/// surface of Tauri).
#[test]
fn ignores_old_errors_during_a_to_b_to_a_navigation() {
    let mut rig = rig(FakePlayer::new());
    let mut activations = Vec::new();
    for asset_id in [1, 2, 1] {
        rig.activate(asset_id);
        rig.settle();
        activations.push(rig.model().activation());
    }
    assert_eq!(rig.model().session(), Some(3));
    // The error of A's first session, as its own activation's sink delivers it…
    rig.deliver(
        activations[0],
        PlayerEvent::Error {
            session: 1,
            message: "old failure".into(),
        },
    );
    // …and as it would arrive through the current sink.
    rig.deliver(
        activations[2],
        PlayerEvent::Error {
            session: 1,
            message: "old failure".into(),
        },
    );
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_eq!(rig.model().error(), None);
    assert_eq!(rig.model().session(), Some(3));
    // The current session's events still count.
    rig.player.emit_snapshot(|snapshot| snapshot.paused = false);
    rig.driver.pump();
    assert_eq!(rig.model().state_name(), "playing");
}

/// createNativeVideoSession.test.ts, "updates labels and callbacks without
/// restarting playback": the labels are texts of the active language, which the
/// session does not hold; metadata reported afterwards still sizes the video, and the
/// video was opened once.
#[test]
fn updates_labels_without_restarting_playback() {
    let english = ControlLabels::of(&I18n::new(Language::En));
    let polish = ControlLabels::of(&I18n::new(Language::Pl));
    assert_eq!(english.play, "Play");
    assert_ne!(english.play, polish.play, "the labels follow the language");

    let mut rig = rig(FakePlayer::new());
    rig.activate(1);
    rig.settle();
    rig.player.emit(PlayerEvent::Metadata {
        session: 1,
        duration: 5.0,
        width: 320,
        height: 180,
    });
    rig.driver.pump();
    assert_eq!(rig.model().metadata(), Some((320, 180)));
    assert_eq!(rig.opens().len(), 1);
}

/// createNativeVideoSession.test.ts, "coalesces resize work and acknowledges only
/// completed native placement": the GPUI counterpart of the surface's bounds is the
/// render size. Sizes asked before the session exists collapse into the latest, and
/// a size that did not change is not sent again.
#[test]
fn coalesces_render_size_work_into_the_latest_size() {
    let mut rig = rig(FakePlayer::manual());
    rig.activate(1);
    rig.settle();
    for width in [200, 300, 400] {
        rig.driver
            .handle(VideoInput::RenderSize { width, height: 100 });
    }
    assert!(
        !rig.player
            .calls()
            .iter()
            .any(|call| matches!(call, PlayerCall::RenderSize { .. })),
        "nothing before the session is committed"
    );
    assert_eq!(rig.player.commit(1), Some(1));
    rig.driver.pump();
    let sizes = |rig: &Rig| -> Vec<PlayerCall> {
        rig.player
            .calls()
            .into_iter()
            .filter(|call| matches!(call, PlayerCall::RenderSize { .. }))
            .collect()
    };
    assert_eq!(
        sizes(&rig),
        [PlayerCall::RenderSize {
            session: 1,
            width: 400,
            height: 100
        }]
    );
    rig.driver.handle(VideoInput::RenderSize {
        width: 400,
        height: 100,
    });
    assert_eq!(sizes(&rig).len(), 1);
    // A size of nothing is no size.
    rig.driver.handle(VideoInput::RenderSize {
        width: 0,
        height: 100,
    });
    assert_eq!(sizes(&rig).len(), 1);
}

/// createNativeVideoSession.test.ts, "stops and reports fatal placement failures, but
/// preserves playback after control failures" (the control half; placement is the
/// native surface's) and LightboxVideo.test.tsx, "publishes explicit snapshot
/// attribute values and preserves playback on control errors" (the error half).
#[test]
fn preserves_playback_after_control_failures() {
    let mut rig = rig(FakePlayer::new());
    rig.activate(1);
    rig.settle();
    rig.player.take_calls();
    rig.player.emit(PlayerEvent::ControlError {
        session: 1,
        message: "seek rejected".into(),
    });
    rig.driver.pump();
    assert_eq!(rig.model().control_error(), Some("seek rejected"));
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert!(
        !rig.player
            .calls()
            .iter()
            .any(|call| matches!(call, PlayerCall::Close(_))),
        "the session is not closed"
    );
    rig.driver.handle(VideoInput::DismissControlError);
    assert_eq!(rig.model().control_error(), None);
    assert_eq!(rig.model().session(), Some(1));
}

/// createNativeVideoSession.test.ts, "keeps queued playback controls on their
/// original session and ignores retired failures".
#[test]
fn keeps_queued_controls_on_their_original_session_and_ignores_retired_failures() {
    let mut rig = rig(FakePlayer::new());
    rig.activate(1);
    rig.settle();
    rig.player.fail_controls(Some("retired session"));
    rig.driver
        .handle(VideoInput::Control(PlayerCommand::TogglePause));
    rig.driver
        .handle(VideoInput::Control(PlayerCommand::SeekRelative(5.0)));
    // The answers wait in the inbox while the lightbox moves on to another video.
    rig.activate(2);
    rig.settle();
    assert_eq!(rig.model().session(), Some(2));
    assert_eq!(
        rig.player.controls(),
        [
            (1, PlayerCommand::TogglePause),
            (1, PlayerCommand::SeekRelative(5.0))
        ],
        "the queued controls stayed on their session"
    );
    assert_eq!(rig.model().control_error(), None, "a retired failure");
    assert_eq!(rig.model().pending_controls(), 0);

    rig.player.fail_controls(Some("seek failed"));
    rig.driver
        .handle(VideoInput::Control(PlayerCommand::SeekRelative(-5.0)));
    rig.driver.pump();
    assert_eq!(
        rig.player.controls().last(),
        Some(&(2, PlayerCommand::SeekRelative(-5.0)))
    );
    assert_eq!(rig.model().control_error(), Some("seek failed"));
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_eq!(rig.model().error(), None);
}

/// createNativeVideoSession.test.ts, "buffers only the latest early event of each
/// type and accepts the returned session".
#[test]
fn buffers_only_the_latest_early_event_of_each_type_and_accepts_the_returned_session() {
    let mut rig = rig(FakePlayer::manual());
    rig.activate(1);
    rig.settle();
    let activation = rig.model().activation();
    for width in 1..=1000 {
        rig.deliver(
            activation,
            PlayerEvent::Metadata {
                session: 10,
                duration: 5.0,
                width,
                height: 180,
            },
        );
    }
    rig.deliver(
        activation,
        PlayerEvent::Error {
            session: 99,
            message: "another session".into(),
        },
    );
    assert_eq!(rig.model().metadata(), None, "not before the open answered");
    rig.deliver(
        activation,
        PlayerEvent::Opened {
            request: 1,
            session: 10,
        },
    );
    assert_eq!(rig.model().session(), Some(10));
    assert_eq!(rig.model().metadata(), Some((1000, 180)));
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_eq!(rig.model().error(), None);
    // Another session's event after the commit changes nothing either.
    rig.deliver(
        activation,
        PlayerEvent::Error {
            session: 99,
            message: "another session".into(),
        },
    );
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
}

/// createNativeVideoSession.test.ts, "disposes observers and queued frames and
/// rejects all events after cleanup" (the events; the observers are the DOM's).
#[test]
fn rejects_all_events_after_cleanup() {
    let mut rig = rig(FakePlayer::new());
    rig.activate(1);
    rig.settle();
    let activation = rig.model().activation();
    rig.driver.handle(VideoInput::Deactivate);
    for event in [
        PlayerEvent::Error {
            session: 1,
            message: "late".into(),
        },
        PlayerEvent::ControlError {
            session: 1,
            message: "late".into(),
        },
        PlayerEvent::Snapshot(PlaybackSnapshot {
            paused: false,
            ..PlaybackSnapshot::new(1)
        }),
    ] {
        rig.deliver(activation, event);
    }
    assert_eq!(rig.model().phase(), VideoPhase::None);
    assert_eq!(rig.model().error(), None);
    assert_eq!(rig.model().control_error(), None);
    assert_eq!(rig.model().snapshot(), None);
    assert_eq!(rig.model().state_name(), "none");
    assert!(!rig.model().busy());
}

/// LightboxVideo.test.tsx, "publishes explicit snapshot attribute values …" and
/// player.rs, "snapshot_serialization_keeps_pause_seek_and_buffering_independent":
/// the snapshot is kept as the player reported it, each flag on its own.
#[test]
fn publishes_snapshot_values_with_pause_seek_and_buffering_independent() {
    let mut rig = rig(FakePlayer::new());
    rig.activate(1);
    rig.settle();
    let playing = PlaybackSnapshot {
        session: 1,
        duration: 8.0,
        current_time: 2.5,
        paused: false,
        seeking: false,
        buffering: true,
        volume: 0.5,
        muted: false,
        rate: 1.5,
    };
    rig.player.emit(PlayerEvent::Snapshot(playing));
    rig.driver.pump();
    assert_eq!(rig.model().snapshot(), Some(&playing));
    assert_eq!(rig.model().state_name(), "playing");

    let stalled = PlaybackSnapshot {
        paused: true,
        seeking: true,
        buffering: true,
        ..playing
    };
    rig.player.emit(PlayerEvent::Snapshot(stalled));
    rig.driver.pump();
    assert_eq!(rig.model().snapshot(), Some(&stalled));
    assert_eq!(rig.model().state_name(), "paused");
}

/// LightboxVideo.test.tsx, "opens by asset ID with translated native labels and no
/// HTML video": the source is the one the backend authorizes for the asset's ID.
#[test]
fn opens_by_asset_id_through_the_backend() {
    let mut rig = rig(FakePlayer::new());
    rig.activate(7);
    rig.settle();
    assert_eq!(
        rig.backend.calls(),
        [Call::ResolveVideoSource { asset_id: 7 }]
    );
    assert_eq!(rig.opens(), [(1, PathBuf::from("/synthetic/7.mp4"))]);
}

/// LightboxVideo.test.tsx, "retries failed native opening and rejects late events
/// after A to B to A".
#[test]
fn retries_failed_opening_and_rejects_late_events_after_a_to_b_to_a() {
    let mut rig = rig(FakePlayer::manual());
    rig.activate(1);
    rig.settle();
    rig.player.fail_open(1, "decoder failed");
    rig.driver.pump();
    assert_eq!(rig.model().phase(), VideoPhase::Failed);
    assert_eq!(rig.model().state_name(), "error");

    rig.driver.handle(VideoInput::Retry);
    rig.settle();
    assert_eq!(rig.player.commit(2), Some(1));
    rig.driver.pump();
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_eq!(rig.model().session(), Some(1));

    rig.activate(2);
    rig.settle();
    assert_eq!(rig.player.commit(3), Some(2));
    rig.driver.pump();
    let b = rig.model().activation();
    rig.activate(1);
    rig.settle();
    assert_eq!(rig.player.commit(4), Some(3));
    rig.driver.pump();
    assert_eq!(rig.model().session(), Some(3));

    rig.deliver(
        b,
        PlayerEvent::Error {
            session: 2,
            message: "retired decoder".into(),
        },
    );
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_eq!(rig.model().session(), Some(3));
}

/// player.rs, "cancellation_covers_pending_and_committed_opens_without_touching_a_replacement"
/// and "supersession_after_commit_retires_the_session_without_cancelling_the_new_request":
/// a second video shown before the first resolved cancels only the first request,
/// and the replacement opens; a video shown after a commit closes the committed
/// session and the replacement's request is not cancelled.
#[test]
fn supersession_cancels_the_old_request_without_touching_the_replacement() {
    let mut rig = rig(FakePlayer::new());
    rig.activate(1);
    rig.activate(2);
    rig.settle();
    let calls = rig.player.calls();
    assert!(calls.contains(&PlayerCall::CancelOpen(1)), "{calls:?}");
    assert!(!calls.contains(&PlayerCall::CancelOpen(2)), "{calls:?}");
    assert_eq!(rig.opens(), [(2, PathBuf::from("/synthetic/2.mp4"))]);
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_eq!(rig.model().asset_id(), Some(2));

    let committed = rig.model().session().expect("a session");
    rig.player.take_calls();
    rig.activate(3);
    rig.settle();
    let calls = rig.player.calls();
    assert!(calls.contains(&PlayerCall::Close(committed)), "{calls:?}");
    assert!(!calls.contains(&PlayerCall::CancelOpen(3)), "{calls:?}");
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_ne!(rig.model().session(), Some(committed));
}

/// player.rs, "stale_closes_and_surface_operations_do_not_change_the_current_session"
/// and surface.rs, "stale_surface_tasks_cannot_replace_or_hide_the_latest_session":
/// a session committed for a retired activation is closed, and the current session,
/// its first frame and its render size stay untouched.
#[test]
fn stale_sessions_do_not_change_the_current_one() {
    let mut rig = rig(FakePlayer::new());
    rig.activate(1);
    rig.settle();
    let old = rig.model().activation();
    rig.activate(2);
    rig.settle();
    let current = rig.model().session().expect("a session");
    rig.player.take_calls();

    rig.deliver(
        old,
        PlayerEvent::Opened {
            request: 1,
            session: 42,
        },
    );
    assert_eq!(rig.player.take_calls(), [PlayerCall::Close(42)]);
    assert_eq!(rig.model().session(), Some(current));
    assert_eq!(rig.player.session(), Some(current));

    rig.driver.handle(VideoInput::FrameShown { session: 42 });
    assert!(!rig.model().first_frame_shown());
    rig.driver.handle(VideoInput::RenderSize {
        width: 320,
        height: 180,
    });
    assert_eq!(
        rig.player.take_calls(),
        [PlayerCall::RenderSize {
            session: current,
            width: 320,
            height: 180
        }]
    );
}

/// surface.rs, "formats_native_control_time_and_rate_labels", with the speed menu's
/// rates in their order and the bar's time text.
#[test]
fn formats_time_and_rate_labels_of_the_bar_and_the_speed_menu() {
    assert_eq!(
        PLAYBACK_RATES.map(format_rate),
        ["0.5×", "0.75×", "1×", "1.25×", "1.5×", "2×"]
    );
    let snapshot = PlaybackSnapshot {
        current_time: 65.4,
        duration: 3661.0,
        ..PlaybackSnapshot::new(1)
    };
    assert_eq!(time_text(Some(&snapshot)), "1:05 / 1:01:01");
}

/// surface.rs, "limits_the_input_receiving_overlay_to_the_bottom_of_the_video": the
/// bar is 88 px at the bottom of the video's rectangle, in whole pixels, and never
/// higher than the video.
#[test]
fn limits_the_bar_to_the_bottom_of_the_video() {
    let rect = |left, top, width, height| ImageRect {
        left,
        top,
        width,
        height,
    };
    assert_eq!(
        controls_bounds(rect(10.4, 20.6, 400.2, 300.4)),
        rect(10.0, 233.0, 400.0, 88.0)
    );
    assert_eq!(
        controls_bounds(rect(0.0, 0.0, 120.0, 60.0)),
        rect(0.0, 0.0, 120.0, 60.0)
    );
}

/// The seek slider takes input once the duration is known (\`setRange\` of the GTK
/// scale is set from the duration).
#[test]
fn seeking_waits_for_the_duration() {
    let unknown = PlaybackSnapshot::new(1);
    assert_eq!(seek_to(0.5, &unknown), None);
    let known = PlaybackSnapshot {
        duration: 6.0,
        ..unknown
    };
    assert_eq!(seek_to(0.5, &known), Some(PlayerCommand::Seek(3.0)));
}

/// The render size is the shown size in device pixels, capped by the source and
/// keeping its shape.
#[test]
fn frames_are_rendered_at_the_shown_size_capped_by_the_source() {
    assert_eq!(render_size(400.0, 225.0, 2.0, None), Some((800, 450)));
    assert_eq!(
        render_size(400.0, 225.0, 2.0, Some((640, 360))),
        Some((640, 360))
    );
    let (width, height) = render_size(400.0, 400.0, 1.0, Some((200, 100))).unwrap();
    assert!(width <= 200 && height <= 100, "{width} x {height}");
}

// ----- the lightbox's rules for a video (\`Session\`) -----

fn summary(id: i64, kind: &str) -> AssetSummary {
    AssetSummary {
        id,
        file_name: format!("{id}.mp4"),
        preview_path: (kind == "video").then(|| format!("/synthetic/{id}.mp4")),
        kind: kind.into(),
        modified_at: 1,
        width: Some(640),
        height: Some(360),
        duration_ms: None,
        thumb_version: "0123456789abcdef".into(),
        is_favorite: false,
        media_group_key: None,
        media_group_order: None,
    }
}

fn shown(id: i64, kind: &str) -> Shown {
    let summary = summary(id, kind);
    Shown {
        selected: SelectedAsset {
            path: Some(format!("/synthetic/{}", summary.file_name)),
            summary,
            size_bytes: Some(10),
            tags: vec!["cat".into()],
        },
        selected_index: Some(0),
        navigation: NavigationStatus::Ready,
        tags: vec!["cat".into()],
        tag_saving: false,
        tag_failed: false,
        tag_details_loading: false,
        tag_details_failed: false,
        tag_editing_disabled: false,
        asset_details_failed: false,
        favorite_pending: false,
        favorite_failed: false,
        group_pending: false,
        group_failed: false,
        group_key: String::new(),
        group_order: String::new(),
        group_valid: true,
    }
}

/// A lightbox showing video 1 in a window that is not fullscreen.
fn video_session(narrow: bool) -> Session {
    let mut session = Session::new(narrow, false, false, MS(0));
    session.sync(&shown(1, "video"), MS(0));
    assert!(!session.sync_fullscreen(StageKind::Video, false, true));
    session
}

const VIDEO: StageKind = StageKind::Video;

/// createNativeVideoSession.test.ts, "resets the lightbox fullscreen layout when
/// replacing a fullscreen session".
#[test]
fn resets_the_fullscreen_layout_when_replacing_a_fullscreen_session() {
    let mut session = video_session(false);
    assert_eq!(
        session.toggle_fullscreen(VIDEO, false),
        KeyOutcome::ToggleWindowFullscreen
    );
    assert!(!session.sync_fullscreen(VIDEO, true, false), "the answer");
    assert!(session.video_fullscreen());
    session.sync(&shown(2, "video"), MS(10));
    assert!(
        session.sync_fullscreen(VIDEO, true, true),
        "the window is taken out"
    );
    assert!(!session.video_fullscreen());
}

/// createNativeVideoSession.test.ts, "follows unsolicited fullscreen changes from the
/// window manager in both directions", and surface.rs,
/// "window_manager_fullscreen_changes_reconcile_only_the_shown_session".
#[test]
fn follows_unsolicited_fullscreen_changes_in_both_directions() {
    let mut session = video_session(false);
    assert!(!session.sync_fullscreen(VIDEO, true, true));
    assert!(session.video_fullscreen());
    assert!(!session.sync_fullscreen(VIDEO, false, true));
    assert!(!session.video_fullscreen());
    // The button then asks the window, once.
    assert_eq!(
        session.toggle_fullscreen(VIDEO, false),
        KeyOutcome::ToggleWindowFullscreen
    );
    assert!(session.video_fullscreen());

    // An image shown is not reconciled.
    let mut image = Session::new(false, false, false, MS(0));
    image.sync(&shown(3, "image"), MS(0));
    image.sync_fullscreen(StageKind::Image, false, true);
    assert!(!image.sync_fullscreen(StageKind::Image, true, true));
    assert!(!image.is_fullscreen());
}

/// LightboxVideo.test.tsx, "routes native Escape through confirmation, drawer and
/// lightbox priority" (narrow window): Escape closes the confirmation, then the
/// drawer, then the lightbox.
#[test]
fn routes_escape_through_confirmation_drawer_and_lightbox() {
    let mut session = video_session(true);
    session.open_delete_confirm(MS(0));
    assert!(session.confirm().is_open() && session.sidebar().open());
    assert_eq!(session.escape(false, MS(1)), Dismissal::ConfirmClosed);
    assert!(session.sidebar().open());
    assert_eq!(session.escape(false, MS(2)), Dismissal::SidebarClosed);
    assert!(!session.sidebar().open());
    assert_eq!(session.escape(false, MS(3)), Dismissal::Close);
}

/// LightboxVideo.test.tsx, "keeps pending deletion locked against native Escape".
#[test]
fn keeps_a_pending_deletion_locked_against_escape() {
    let mut session = video_session(false);
    session.open_delete_confirm(MS(0));
    session.set_confirm_text("yes");
    let request = session.submit_delete("Yes", MS(1)).expect("a request");
    assert_eq!(session.escape(false, MS(2)), Dismissal::Nothing);
    assert!(session.confirm().is_open());
    let refused = Err(MutationError::Refused(TagStateError::Unavailable));
    session.delete_settled(request, &refused, MS(3));
    assert_eq!(session.escape(false, MS(4)), Dismissal::ConfirmClosed);
    assert!(!session.confirm().is_open());
}

/// LightboxVideo.test.tsx, "consumes fullscreen Escape without closing or replacing
/// playback", narrow=false.
#[test]
fn consumes_fullscreen_escape_without_closing_in_a_wide_window() {
    let mut session = video_session(false);
    session.toggle_fullscreen(VIDEO, false);
    session.sync_fullscreen(VIDEO, true, false);
    assert_eq!(
        session.escape(true, MS(1)),
        Dismissal::LeftFullscreen {
            toggle_window: true
        }
    );
    assert!(!session.video_fullscreen());
    assert!(session.is_active());
}

/// LightboxVideo.test.tsx, "consumes fullscreen Escape without closing or replacing
/// playback", narrow=true: the open drawer neither hides the fullscreen video nor
/// loses its choice, and is back over the media afterwards.
#[test]
fn consumes_fullscreen_escape_without_closing_in_a_narrow_window() {
    let mut session = video_session(true);
    session.open_sidebar(MS(0));
    assert!(session.media_inert());
    session.toggle_fullscreen(VIDEO, false);
    session.sync_fullscreen(VIDEO, true, false);
    assert!(session.video_fullscreen() && !session.media_inert());
    assert_eq!(
        session.escape(true, MS(1)),
        Dismissal::LeftFullscreen {
            toggle_window: true
        }
    );
    assert!(session.is_active());
    assert!(session.sidebar().open(), "the drawer kept its choice");
    assert!(session.media_inert());
}

/// LightboxVideo.test.tsx, "follows window-manager fullscreen changes so the next F
/// and Escape act on the real state".
#[test]
fn follows_window_manager_fullscreen_so_the_next_f_and_escape_act_on_the_real_state() {
    let mut session = video_session(false);
    assert!(!session.sync_fullscreen(VIDEO, true, true));
    assert!(session.video_fullscreen());
    assert!(!session.sync_fullscreen(VIDEO, false, true));
    assert!(!session.video_fullscreen());
    // One F enters fullscreen instead of only resyncing a stale state.
    assert_eq!(
        session.key(ViewerKey::ToggleFullscreen, VIDEO, true, false),
        KeyOutcome::ToggleWindowFullscreen
    );
    assert!(!session.sync_fullscreen(VIDEO, true, false), "the answer");
    assert!(session.video_fullscreen());
    // The window manager takes it out again.
    assert!(!session.sync_fullscreen(VIDEO, false, true));
    assert!(!session.video_fullscreen());
    // Windowed again: Escape closes the lightbox.
    assert_eq!(session.escape(false, MS(5)), Dismissal::Close);
}

/// LightboxVideo.test.tsx, "restores image layout when navigating away from a
/// fullscreen native session".
#[test]
fn restores_the_image_layout_when_navigating_away_from_a_fullscreen_video() {
    let mut session = video_session(false);
    session.toggle_fullscreen(VIDEO, false);
    session.sync_fullscreen(VIDEO, true, false);
    session.sync(&shown(4, "image"), MS(10));
    assert!(session.sync_fullscreen(StageKind::Image, true, true));
    assert!(!session.is_fullscreen());
    assert!(!session.video_fullscreen());
}

/// LightboxVideo.test.tsx, "keeps seek and pause keys on the video …" (the part the
/// lightbox decides): the zoom keys do nothing for a video, the arrows outside the
/// player navigate.
#[test]
fn the_zoom_keys_do_nothing_for_a_video_and_the_arrows_navigate() {
    let mut session = video_session(false);
    for key in [ViewerKey::ZoomIn, ViewerKey::ZoomOut, ViewerKey::ResetZoom] {
        assert_eq!(session.key(key, VIDEO, true, false), KeyOutcome::Ignored);
    }
    assert_eq!(
        session.key(ViewerKey::Next, VIDEO, true, false),
        KeyOutcome::Next
    );
    assert_eq!(
        session.key(ViewerKey::Previous, VIDEO, true, false),
        KeyOutcome::Previous
    );
}

/// surface.rs, "frame_wakeups_leave_room_for_idle_priority_sources": a render thread
/// that publishes frames as fast as it can wakes the UI thread once until the UI
/// thread takes a frame, and the frame it takes is the newest.
#[test]
fn a_burst_of_frames_from_another_thread_wakes_the_ui_thread_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let slot = FrameSlot::new();
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&wakes);
    slot.set_wake(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let publisher = slot.clone();
    std::thread::spawn(move || {
        for shade in 0..=200_u8 {
            publisher.publish(VideoFrame::filled(1, 4, 2, [shade, shade, shade, 0xff]));
        }
    })
    .join()
    .expect("the render thread");
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    let frame = slot.take().expect("a frame waits");
    assert_eq!(frame.bgra[0], 200, "the newest frame");
    assert!(frame.is_well_formed());
    assert!(slot.take().is_none(), "at most one frame waits");
    assert_eq!(slot.counts(), (201, 200, 1));
}
