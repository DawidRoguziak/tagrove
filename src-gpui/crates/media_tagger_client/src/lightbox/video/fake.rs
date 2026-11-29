//! A player for tests (feature `test-support`): it records what it is asked and lets
//! a test answer as the player would, with events and synthetic frames.
//!
//! By default an open is committed at once, as a session numbered from 1, and its
//! sink kept, so a test can send the session's events with [`FakePlayer::emit`].
//! [`FakePlayer::manual`] makes a player that commits nothing by itself: the test
//! answers an open with [`FakePlayer::commit`] or [`FakePlayer::fail_open`].

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use super::{
    frames::{FrameSlot, VideoFrame},
    port::{PlaybackSnapshot, PlayerCommand, PlayerEvent, PlayerEvents, VideoPlayer},
};

/// One call of the port.
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerCall {
    BeginOpen(u64),
    Open {
        request: u64,
        path: PathBuf,
    },
    CancelOpen(u64),
    Control {
        session: u64,
        command: PlayerCommand,
    },
    Close(u64),
    RenderSize {
        session: u64,
        width: u32,
        height: u32,
    },
}

#[derive(Default)]
struct State {
    manual: bool,
    next_request: u64,
    next_session: u64,
    pending: Option<u64>,
    calls: Vec<PlayerCall>,
    /// Opens not answered yet, with their sinks.
    opens: Vec<(u64, PathBuf, PlayerEvents)>,
    /// The committed session and its sink.
    current: Option<(u64, PlayerEvents)>,
    /// Every control is answered with `ControlDone` at once (and a failure first).
    fail_controls: Option<String>,
}

/// The test double of [`VideoPlayer`].
pub struct FakePlayer {
    state: Mutex<State>,
    frames: FrameSlot,
}

impl Default for FakePlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl FakePlayer {
    /// A player that commits every open at once and answers every control.
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State::default()),
            frames: FrameSlot::new(),
        }
    }

    /// A player that leaves opens to the test.
    pub fn manual() -> Self {
        let player = Self::new();
        player.state().manual = true;
        player
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<PlayerCall> {
        self.state().calls.clone()
    }

    /// The calls since the last call of this method.
    pub fn take_calls(&self) -> Vec<PlayerCall> {
        std::mem::take(&mut self.state().calls)
    }

    /// The controls sent so far, in order.
    pub fn controls(&self) -> Vec<(u64, PlayerCommand)> {
        self.state()
            .calls
            .iter()
            .filter_map(|call| match call {
                PlayerCall::Control { session, command } => Some((*session, *command)),
                _ => None,
            })
            .collect()
    }

    /// The committed session, if one is current.
    pub fn session(&self) -> Option<u64> {
        self.state().current.as_ref().map(|(session, _)| *session)
    }

    /// The requests of the opens that wait for an answer.
    pub fn waiting_opens(&self) -> Vec<u64> {
        self.state()
            .opens
            .iter()
            .map(|(request, ..)| *request)
            .collect()
    }

    /// Commits the waiting open of `request` as a new session and answers it.
    pub fn commit(&self, request: u64) -> Option<u64> {
        let (session, sink) = {
            let mut state = self.state();
            let index = state.opens.iter().position(|(open, ..)| *open == request)?;
            let (_, _, sink) = state.opens.remove(index);
            state.next_session += 1;
            let session = state.next_session;
            state.current = Some((session, sink.clone()));
            (session, sink)
        };
        sink(PlayerEvent::Opened { request, session });
        Some(session)
    }

    /// Answers the waiting open of `request` with a failure.
    pub fn fail_open(&self, request: u64, message: &str) {
        let sink = {
            let mut state = self.state();
            let Some(index) = state.opens.iter().position(|(open, ..)| *open == request) else {
                return;
            };
            state.opens.remove(index).2
        };
        sink(PlayerEvent::OpenFailed {
            request,
            message: message.to_owned(),
        });
    }

    /// Sends `event` through the sink of the current session (or of the last one).
    pub fn emit(&self, event: PlayerEvent) {
        let sink = self.state().current.as_ref().map(|(_, sink)| sink.clone());
        if let Some(sink) = sink {
            sink(event);
        }
    }

    /// Sends a snapshot of the current session made by `change`.
    pub fn emit_snapshot(&self, change: impl FnOnce(&mut PlaybackSnapshot)) {
        let Some(session) = self.session() else {
            return;
        };
        let mut snapshot = PlaybackSnapshot::new(session);
        change(&mut snapshot);
        self.emit(PlayerEvent::Snapshot(snapshot));
    }

    /// Publishes a frame of one colour for the current session.
    pub fn publish_frame(&self, width: u32, height: u32, shade: u8) -> bool {
        let Some(session) = self.session() else {
            return false;
        };
        self.frames.publish(VideoFrame::filled(
            session,
            width,
            height,
            [shade, shade, shade, 0xff],
        ))
    }

    /// From now on every control fails with `message` (and is still answered).
    pub fn fail_controls(&self, message: Option<&str>) {
        self.state().fail_controls = message.map(str::to_owned);
    }
}

impl VideoPlayer for FakePlayer {
    fn begin_open(&self) -> u64 {
        let mut state = self.state();
        state.next_request += 1;
        let request = state.next_request;
        state.pending = Some(request);
        state.calls.push(PlayerCall::BeginOpen(request));
        request
    }

    fn open(&self, request: u64, path: PathBuf, events: PlayerEvents) {
        let (manual, refused) = {
            let mut state = self.state();
            state.calls.push(PlayerCall::Open {
                request,
                path: path.clone(),
            });
            let refused = state.pending != Some(request);
            if !refused {
                state.opens.push((request, path, events.clone()));
            }
            (state.manual, refused)
        };
        if refused {
            events(PlayerEvent::OpenFailed {
                request,
                message: "video open was cancelled or superseded".into(),
            });
        } else if !manual {
            self.commit(request);
        }
    }

    fn cancel_open(&self, request: u64) {
        let mut state = self.state();
        state.calls.push(PlayerCall::CancelOpen(request));
        if state.pending == Some(request) {
            state.pending = None;
        }
        state.opens.retain(|(open, ..)| *open != request);
    }

    fn control(&self, session: u64, command: PlayerCommand) {
        let (sink, failure) = {
            let mut state = self.state();
            state.calls.push(PlayerCall::Control { session, command });
            let sink = state
                .current
                .as_ref()
                .filter(|(current, _)| *current == session)
                .map(|(_, sink)| sink.clone());
            (sink, state.fail_controls.clone())
        };
        if let Some(sink) = sink {
            if let Some(message) = failure {
                sink(PlayerEvent::ControlError { session, message });
            }
            sink(PlayerEvent::ControlDone { session });
        }
    }

    fn close(&self, session: u64) {
        let mut state = self.state();
        state.calls.push(PlayerCall::Close(session));
        if state
            .current
            .as_ref()
            .is_some_and(|(current, _)| *current == session)
        {
            state.current = None;
        }
    }

    fn set_render_size(&self, session: u64, width: u32, height: u32) {
        self.state().calls.push(PlayerCall::RenderSize {
            session,
            width,
            height,
        });
    }

    fn frames(&self) -> FrameSlot {
        self.frames.clone()
    }
}
