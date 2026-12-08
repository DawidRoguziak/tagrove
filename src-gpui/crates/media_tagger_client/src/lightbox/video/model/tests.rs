//! The cases of `createNativeVideoSession.test.ts` and `LightboxVideo.test.tsx` that
//! the session model decides, with a [`FakePlayer`] and a [`FakeBackend`].

use std::{path::PathBuf, sync::Arc};

use super::{VideoEffect, VideoInput, VideoModel, VideoPhase, VideoRunner};
use crate::{
    backend::{Backend, BackendError, FakeBackend},
    exec::{Executor, ManualExecutor},
    lightbox::video::{
        fake::{FakePlayer, PlayerCall},
        port::{PlayerCommand, PlayerEvent, VideoPlayer},
    },
    model::{Driver, Model},
};

struct Rig {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    player: Arc<FakePlayer>,
    driver: Driver<VideoModel, VideoRunner>,
}

fn rig(player: FakePlayer) -> Rig {
    let backend = Arc::new(FakeBackend::new());
    backend.on_resolve_video_source(|id| Ok(PathBuf::from(format!("/media/clip-{id}.mp4"))));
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
    /// Runs the backend calls and applies every answer.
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
}

/// "reserves the request before the source is resolved": the request is reserved
/// when the video is shown, before the backend is asked.
#[test]
fn the_request_is_reserved_before_the_source_is_resolved() {
    let mut rig = rig(FakePlayer::new());
    rig.driver.handle(VideoInput::Activate { asset_id: 7 });
    assert_eq!(rig.player.calls(), [PlayerCall::BeginOpen(1)]);
    assert!(
        rig.backend.calls().is_empty(),
        "the resolution waits for the executor"
    );
    assert_eq!(rig.model().phase(), VideoPhase::Opening);
    assert!(rig.model().busy());

    rig.settle();
    assert_eq!(
        rig.player.calls(),
        [
            PlayerCall::BeginOpen(1),
            PlayerCall::Open {
                request: 1,
                path: "/media/clip-7.mp4".into()
            }
        ]
    );
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_eq!(rig.model().session(), Some(1));
    assert_eq!(rig.model().state_name(), "paused", "no snapshot yet");
}

/// "cancels an open that is still resolving when the player unmounts".
#[test]
fn a_deactivation_while_the_source_resolves_cancels_the_reserved_request() {
    let mut rig = rig(FakePlayer::new());
    rig.driver.handle(VideoInput::Activate { asset_id: 7 });
    rig.driver.handle(VideoInput::Deactivate);
    rig.settle();
    assert_eq!(
        rig.player.calls(),
        [PlayerCall::BeginOpen(1), PlayerCall::CancelOpen(1)]
    );
    assert_eq!(rig.model().phase(), VideoPhase::None);
    assert!(!rig.model().busy());
}

/// "closes the committed session when the player unmounts or navigates".
#[test]
fn a_deactivation_and_another_asset_close_the_committed_session() {
    let mut rig = rig(FakePlayer::new());
    rig.driver.handle(VideoInput::Activate { asset_id: 7 });
    rig.settle();
    rig.player.take_calls();
    rig.driver.handle(VideoInput::Activate { asset_id: 8 });
    assert_eq!(
        rig.player.take_calls(),
        [
            PlayerCall::Close(1),
            PlayerCall::CancelOpen(1),
            PlayerCall::BeginOpen(2)
        ]
    );
    rig.settle();
    assert_eq!(rig.model().session(), Some(2));
    rig.player.take_calls();
    rig.driver.handle(VideoInput::Deactivate);
    assert_eq!(
        rig.player.take_calls(),
        [PlayerCall::Close(2), PlayerCall::CancelOpen(2)]
    );
}

/// A→B→A opens A again with a new request and session.
#[test]
fn a_to_b_to_a_opens_a_again() {
    let mut rig = rig(FakePlayer::new());
    for asset_id in [1, 2, 1] {
        rig.driver.handle(VideoInput::Activate { asset_id });
        rig.settle();
    }
    assert_eq!(rig.model().session(), Some(3));
    let opens: Vec<_> = rig
        .player
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            PlayerCall::Open { request, path } => Some((request, path)),
            _ => None,
        })
        .collect();
    assert_eq!(
        opens,
        [
            (1, PathBuf::from("/media/clip-1.mp4")),
            (2, PathBuf::from("/media/clip-2.mp4")),
            (3, PathBuf::from("/media/clip-1.mp4")),
        ]
    );
    // The same asset again opens nothing.
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    assert_eq!(rig.executor.pending(), 0);
}

/// "ignores events of another session" and late events of a retired one.
#[test]
fn events_of_another_or_a_retired_session_are_dropped() {
    let mut rig = rig(FakePlayer::new());
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    rig.settle();
    let activation = rig.model().activation();
    let sender = rig.driver.sender();
    sender.send(VideoInput::Player {
        activation,
        event: PlayerEvent::Metadata {
            session: 99,
            duration: 3.0,
            width: 10,
            height: 10,
        },
    });
    sender.send(VideoInput::Player {
        activation: activation - 1,
        event: PlayerEvent::Error {
            session: 1,
            message: "late".into(),
        },
    });
    rig.driver.pump();
    assert_eq!(rig.model().metadata(), None);
    assert_eq!(rig.model().phase(), VideoPhase::Playing);

    // A session the player committed for an activation that ended is closed.
    sender.send(VideoInput::Player {
        activation: activation - 1,
        event: PlayerEvent::Opened {
            request: 1,
            session: 42,
        },
    });
    rig.player.take_calls();
    rig.driver.pump();
    assert_eq!(rig.player.take_calls(), [PlayerCall::Close(42)]);
}

/// "applies events that arrive before the open is confirmed".
#[test]
fn events_before_the_open_is_confirmed_are_applied_once_it_is() {
    let mut rig = rig(FakePlayer::manual());
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    rig.settle();
    assert_eq!(rig.player.waiting_opens(), [1]);
    let activation = rig.model().activation();
    let sender = rig.driver.sender();
    for event in [
        PlayerEvent::Metadata {
            session: 1,
            duration: 3.0,
            width: 640,
            height: 360,
        },
        PlayerEvent::Snapshot(crate::lightbox::video::PlaybackSnapshot {
            paused: false,
            ..crate::lightbox::video::PlaybackSnapshot::new(1)
        }),
    ] {
        sender.send(VideoInput::Player { activation, event });
    }
    rig.driver.pump();
    assert_eq!(rig.model().metadata(), None, "the session is not known yet");
    assert_eq!(rig.player.commit(1), Some(1));
    rig.driver.pump();
    assert_eq!(rig.model().metadata(), Some((640, 360)));
    assert_eq!(rig.model().state_name(), "playing");
}

/// "shows the error state with Retry after a fatal error" and "retries with a new
/// session".
#[test]
fn a_fatal_error_fails_the_activation_and_retry_starts_a_new_one() {
    let mut rig = rig(FakePlayer::new());
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    rig.settle();
    rig.player.emit(PlayerEvent::Error {
        session: 1,
        message: "libmpv could not decode the video".into(),
    });
    rig.player.take_calls();
    rig.driver.pump();
    assert_eq!(rig.model().phase(), VideoPhase::Failed);
    assert_eq!(
        rig.model().error(),
        Some("libmpv could not decode the video")
    );
    assert_eq!(rig.model().state_name(), "error");
    assert!(!rig.model().busy());
    assert_eq!(
        rig.player.take_calls(),
        [PlayerCall::Close(1), PlayerCall::CancelOpen(1)]
    );
    // The same asset shown again does not retry by itself.
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    assert!(rig.player.take_calls().is_empty());

    rig.driver.handle(VideoInput::Retry);
    rig.settle();
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    assert_eq!(rig.model().session(), Some(2));
    assert_eq!(rig.model().error(), None);
}

/// A refused source and a refused open fail the activation with their text.
#[test]
fn a_refused_source_or_open_fails_the_activation() {
    let mut rig = rig(FakePlayer::new());
    rig.backend
        .on_resolve_video_source(|_| Err(BackendError::rejected("video file is unavailable")));
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    rig.settle();
    assert_eq!(rig.model().phase(), VideoPhase::Failed);
    assert_eq!(rig.model().error(), Some("video file is unavailable"));
    assert!(rig.player.calls().contains(&PlayerCall::CancelOpen(1)));

    let mut rig = self::rig(FakePlayer::manual());
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    rig.settle();
    rig.player.fail_open(1, "libmpv initialization failed");
    rig.driver.pump();
    assert_eq!(rig.model().phase(), VideoPhase::Failed);
    assert_eq!(rig.model().error(), Some("libmpv initialization failed"));
}

/// The player of a process without libmpv fails every open: the video's error
/// state, nothing else.
#[test]
fn an_unavailable_player_gives_the_error_state() {
    let backend = Arc::new(FakeBackend::new());
    backend.on_resolve_video_source(|_| Ok(PathBuf::from("/media/clip.mp4")));
    let executor = Arc::new(ManualExecutor::new());
    let mut driver = Driver::new(
        VideoModel::new(),
        VideoRunner::new(
            backend as Arc<dyn Backend>,
            Arc::new(crate::lightbox::video::UnavailablePlayer::new("no libmpv")),
        ),
        Arc::clone(&executor) as Arc<dyn Executor>,
    );
    driver.handle(VideoInput::Activate { asset_id: 1 });
    executor.run_all();
    driver.pump();
    driver.pump();
    assert_eq!(driver.model().phase(), VideoPhase::Failed);
    assert_eq!(driver.model().error(), Some("no libmpv"));
}

/// "queues controls in order and drops them for a retired session"; a control
/// error leaves a notice and the video plays on.
#[test]
fn controls_go_in_order_to_the_current_session_only() {
    let mut rig = rig(FakePlayer::new());
    rig.driver
        .handle(VideoInput::Control(PlayerCommand::TogglePause));
    assert!(rig.player.controls().is_empty(), "no session yet");
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    rig.settle();
    for command in [
        PlayerCommand::SeekRelative(5.0),
        PlayerCommand::SeekRelative(5.0),
        PlayerCommand::SetVolume(0.4),
    ] {
        rig.driver.handle(VideoInput::Control(command));
    }
    assert_eq!(rig.model().pending_controls(), 3);
    assert!(rig.model().busy());
    rig.driver.pump();
    assert_eq!(rig.model().pending_controls(), 0);
    assert_eq!(
        rig.player.controls(),
        [
            (1, PlayerCommand::SeekRelative(5.0)),
            (1, PlayerCommand::SeekRelative(5.0)),
            (1, PlayerCommand::SetVolume(0.4)),
        ]
    );

    rig.player.fail_controls(Some("libmpv control failed"));
    rig.driver
        .handle(VideoInput::Control(PlayerCommand::SetRate(1.5)));
    rig.driver.pump();
    assert_eq!(rig.model().control_error(), Some("libmpv control failed"));
    assert_eq!(rig.model().phase(), VideoPhase::Playing);
    rig.driver.handle(VideoInput::DismissControlError);
    assert_eq!(rig.model().control_error(), None);

    // A retired session takes no control.
    rig.driver.handle(VideoInput::Deactivate);
    rig.player.take_calls();
    rig.driver.handle(VideoInput::Control(PlayerCommand::Play));
    assert!(rig.player.take_calls().is_empty());
}

/// The render size goes to the session once it exists, again only when it
/// changes, and again for the next session.
#[test]
fn the_render_size_follows_the_session() {
    let mut rig = rig(FakePlayer::new());
    rig.driver.handle(VideoInput::RenderSize {
        width: 640,
        height: 360,
    });
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    rig.settle();
    let sizes = |rig: &Rig| {
        rig.player
            .calls()
            .into_iter()
            .filter(|call| matches!(call, PlayerCall::RenderSize { .. }))
            .count()
    };
    assert!(rig.player.calls().contains(&PlayerCall::RenderSize {
        session: 1,
        width: 640,
        height: 360
    }));
    rig.driver.handle(VideoInput::RenderSize {
        width: 640,
        height: 360,
    });
    assert_eq!(sizes(&rig), 1);
    rig.driver.handle(VideoInput::RenderSize {
        width: 1280,
        height: 720,
    });
    assert_eq!(sizes(&rig), 2);
    rig.driver.handle(VideoInput::Activate { asset_id: 2 });
    rig.settle();
    assert!(rig.player.calls().contains(&PlayerCall::RenderSize {
        session: 2,
        width: 1280,
        height: 720
    }));
}

/// The first frame ends the wait of the E2E surface; a file without a picture has
/// none to wait for.
#[test]
fn the_first_frame_ends_the_wait() {
    let mut rig = rig(FakePlayer::new());
    rig.driver.handle(VideoInput::Activate { asset_id: 1 });
    rig.settle();
    assert!(rig.model().busy());
    rig.driver.handle(VideoInput::FrameShown { session: 9 });
    assert!(!rig.model().first_frame_shown());
    rig.driver.handle(VideoInput::FrameShown { session: 1 });
    assert!(rig.model().first_frame_shown() && !rig.model().busy());

    rig.driver.handle(VideoInput::Activate { asset_id: 2 });
    rig.settle();
    rig.player.emit(PlayerEvent::Metadata {
        session: 2,
        duration: 3.0,
        width: 0,
        height: 0,
    });
    rig.driver.pump();
    assert!(!rig.model().busy());
}

/// A late resolution of an activation that ended cancels its request.
#[test]
fn a_late_resolution_cancels_its_request() {
    let mut model = VideoModel::new();
    let effects = model.handle(VideoInput::Activate { asset_id: 1 });
    let activation = match effects.as_slice() {
        [VideoEffect::Start { activation, .. }] => *activation,
        other => panic!("{other:?}"),
    };
    model.handle(VideoInput::Deactivate);
    assert_eq!(
        model.handle(VideoInput::Resolved {
            activation,
            request: 4,
            result: Ok("/media/clip.mp4".into())
        }),
        [VideoEffect::CancelOpen { request: 4 }]
    );
}

fn event(model: &mut VideoModel, event: PlayerEvent) -> Vec<VideoEffect> {
    let activation = model.activation();
    model.handle(VideoInput::Player { activation, event })
}

/// A model that reserved request 1 for asset 1 and waits for the player to open it.
fn opening_model() -> VideoModel {
    let mut model = VideoModel::new();
    model.handle(VideoInput::Activate { asset_id: 1 });
    let activation = model.activation();
    let effects = model.handle(VideoInput::Resolved {
        activation,
        request: 1,
        result: Ok("/media/clip.mp4".into()),
    });
    assert_eq!(effects.len(), 1, "{effects:?}");
    model
}

/// A model whose request 1 was committed as `session`.
fn playing_model(session: u64) -> VideoModel {
    let mut model = opening_model();
    assert!(event(
        &mut model,
        PlayerEvent::Opened {
            request: 1,
            session
        }
    )
    .is_empty());
    assert_eq!(model.phase(), VideoPhase::Playing);
    model
}

#[test]
fn every_activation_has_a_number_of_its_own() {
    let mut model = VideoModel::new();
    assert_eq!(model.activation(), 0);
    let effects = model.handle(VideoInput::Activate { asset_id: 1 });
    assert_eq!(
        effects,
        [VideoEffect::Start {
            activation: 1,
            asset_id: 1
        }]
    );
    assert_eq!(model.activation(), 1);
    // The asset that is shown already is no new activation.
    assert!(model
        .handle(VideoInput::Activate { asset_id: 1 })
        .is_empty());
    assert_eq!(model.activation(), 1);
    let effects = model.handle(VideoInput::Activate { asset_id: 2 });
    assert_eq!(
        effects,
        [VideoEffect::Start {
            activation: 2,
            asset_id: 2
        }]
    );
    assert_eq!(model.activation(), 2);
    model.handle(VideoInput::Deactivate);
    assert_eq!(model.activation(), 3);
    model.handle(VideoInput::Activate { asset_id: 2 });
    assert_eq!(model.activation(), 4);
}

#[test]
fn the_file_is_loading_until_the_player_has_read_something() {
    let mut model = playing_model(1);
    assert!(!model.loading());
    event(&mut model, PlayerEvent::Loading { session: 1 });
    assert!(model.loading());
    event(
        &mut model,
        PlayerEvent::Metadata {
            session: 1,
            duration: 3.0,
            width: 640,
            height: 360,
        },
    );
    assert!(!model.loading(), "metadata is something read");
    event(&mut model, PlayerEvent::Loading { session: 1 });
    assert!(model.loading());
    event(
        &mut model,
        PlayerEvent::Snapshot(crate::lightbox::video::PlaybackSnapshot::new(1)),
    );
    assert!(!model.loading(), "a snapshot is something read");
    // The loading of another session is not this one's.
    event(&mut model, PlayerEvent::Loading { session: 2 });
    assert!(!model.loading());
}

#[test]
fn a_control_that_is_not_answered_keeps_a_shown_video_busy() {
    let mut model = playing_model(1);
    model.handle(VideoInput::FrameShown { session: 1 });
    assert!(!model.busy(), "the first frame was shown");
    let effects = model.handle(VideoInput::Control(PlayerCommand::Pause));
    assert_eq!(
        effects,
        [VideoEffect::Control {
            session: 1,
            command: PlayerCommand::Pause
        }]
    );
    assert_eq!(model.pending_controls(), 1);
    assert!(model.busy(), "the answer is awaited");
    event(&mut model, PlayerEvent::ControlDone { session: 1 });
    assert_eq!(model.pending_controls(), 0);
    assert!(!model.busy());
}

#[test]
fn a_session_committed_for_a_request_that_was_not_reserved_is_closed() {
    let mut model = opening_model();
    let effects = event(
        &mut model,
        PlayerEvent::Opened {
            request: 99,
            session: 5,
        },
    );
    assert_eq!(effects, [VideoEffect::Close { session: 5 }]);
    assert_eq!(model.phase(), VideoPhase::Opening);
    assert_eq!(model.session(), None);

    // The reserved one still opens, once.
    assert!(event(
        &mut model,
        PlayerEvent::Opened {
            request: 1,
            session: 6
        }
    )
    .is_empty());
    assert_eq!(model.session(), Some(6));
    let effects = event(
        &mut model,
        PlayerEvent::Opened {
            request: 1,
            session: 7,
        },
    );
    assert_eq!(effects, [VideoEffect::Close { session: 7 }]);
    assert_eq!(model.session(), Some(6));
}

#[test]
fn an_open_that_fails_after_the_session_was_committed_is_ignored() {
    let mut model = playing_model(1);
    let effects = event(
        &mut model,
        PlayerEvent::OpenFailed {
            request: 1,
            message: "late".into(),
        },
    );
    assert!(effects.is_empty());
    assert_eq!(model.phase(), VideoPhase::Playing);
    assert_eq!(model.error(), None);
    assert_eq!(model.session(), Some(1));

    // Nor does the failure of another request end an open that waits.
    let mut model = opening_model();
    let effects = event(
        &mut model,
        PlayerEvent::OpenFailed {
            request: 99,
            message: "another".into(),
        },
    );
    assert!(effects.is_empty());
    assert_eq!(model.phase(), VideoPhase::Opening);
    assert_eq!(model.error(), None);
}

#[test]
fn every_kind_of_early_event_of_the_session_is_applied_once_it_is_known() {
    let mut model = opening_model();
    for early in [
        PlayerEvent::Loading { session: 3 },
        PlayerEvent::Metadata {
            session: 3,
            duration: 3.0,
            width: 640,
            height: 360,
        },
        PlayerEvent::Snapshot(crate::lightbox::video::PlaybackSnapshot {
            paused: false,
            ..crate::lightbox::video::PlaybackSnapshot::new(3)
        }),
    ] {
        assert!(event(&mut model, early).is_empty());
    }
    assert_eq!(model.metadata(), None);
    assert!(model.snapshot().is_none());
    event(
        &mut model,
        PlayerEvent::Opened {
            request: 1,
            session: 3,
        },
    );
    assert_eq!(model.metadata(), Some((640, 360)));
    assert_eq!(model.state_name(), "playing");
    assert!(!model.loading(), "the snapshot came after the loading");
}

#[test]
fn the_newest_early_event_of_a_kind_is_kept_for_each_session() {
    let mut model = opening_model();
    let metadata = |session, width, height| PlayerEvent::Metadata {
        session,
        duration: 3.0,
        width,
        height,
    };
    // Metadata of the session that will open, then of one that will not (an older
    // open, closed since), then a newer one of the first: each session keeps its own.
    for early in [
        metadata(2, 100, 50),
        metadata(1, 10, 10),
        metadata(2, 640, 360),
    ] {
        event(&mut model, early);
    }
    event(
        &mut model,
        PlayerEvent::Opened {
            request: 1,
            session: 2,
        },
    );
    assert_eq!(model.metadata(), Some((640, 360)));

    let mut model = opening_model();
    for early in [metadata(2, 640, 360), metadata(1, 10, 10)] {
        event(&mut model, early);
    }
    event(
        &mut model,
        PlayerEvent::Opened {
            request: 1,
            session: 2,
        },
    );
    assert_eq!(
        model.metadata(),
        Some((640, 360)),
        "an event of another session does not push out this one's"
    );
}

#[test]
fn metadata_without_a_size_is_a_file_without_a_picture() {
    for (width, height) in [(0, 10), (10, 0), (0, 0)] {
        let mut model = playing_model(1);
        assert!(model.busy(), "the first frame is awaited");
        event(
            &mut model,
            PlayerEvent::Metadata {
                session: 1,
                duration: 3.0,
                width,
                height,
            },
        );
        assert_eq!(model.metadata(), None, "{width} x {height}");
        assert!(!model.busy(), "{width} x {height}: no picture to wait for");

        // A size read later brings the picture back.
        event(
            &mut model,
            PlayerEvent::Metadata {
                session: 1,
                duration: 3.0,
                width: 1,
                height: 1,
            },
        );
        assert_eq!(model.metadata(), Some((1, 1)));
        assert!(model.busy());
    }
}
