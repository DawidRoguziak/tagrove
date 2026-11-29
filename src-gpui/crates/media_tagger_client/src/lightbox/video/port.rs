//! The player port: what the lightbox asks of a native video player and what the
//! player reports (`src-tauri/src/video/player.rs` without its IPC channel).
//!
//! One player serves the whole process. Its methods are called on the UI thread and
//! must not block it: they only queue work for the player's own threads (the
//! playback worker of the Tauri adapter), so no method returns a result of libmpv.
//! Whatever the player has to say arrives later, on any thread, as a
//! [`PlayerEvent`] through the sink of the open that started the session.
//!
//! Request and session ids work as in the Tauri player: [`VideoPlayer::begin_open`]
//! reserves a request id before the source is known, which a later reservation
//! supersedes; [`VideoPlayer::open`] commits the reserved request as a new session,
//! unless it was cancelled or superseded meanwhile; [`VideoPlayer::cancel_open`]
//! also closes the session the request was committed as. A control or a close for a
//! session that is no longer current changes nothing.

use std::{path::PathBuf, sync::Arc};

use super::frames::FrameSlot;

/// A command of the controls (`PlayerCommand` of the Tauri player, without the track
/// choices, which neither interface offers).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerCommand {
    Play,
    Pause,
    TogglePause,
    /// To this time, in seconds; refused while the duration is unknown.
    Seek(f64),
    /// By this many seconds; libmpv adds it to a seek that is still running.
    SeekRelative(f64),
    /// From 0 to 1.
    SetVolume(f64),
    SetMuted(bool),
    SetRate(f64),
}

/// The playback state of a session as the player last read it (`PlaybackSnapshot` of
/// the Tauri player without its fullscreen flag: fullscreen is the window's, which the
/// lightbox owns).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaybackSnapshot {
    pub session: u64,
    pub duration: f64,
    pub current_time: f64,
    pub paused: bool,
    pub seeking: bool,
    pub buffering: bool,
    /// From 0 to 1.
    pub volume: f64,
    pub muted: bool,
    pub rate: f64,
}

impl PlaybackSnapshot {
    /// What a session starts with before the player has read anything.
    pub fn new(session: u64) -> Self {
        Self {
            session,
            duration: 0.0,
            current_time: 0.0,
            paused: true,
            seeking: false,
            buffering: false,
            volume: 1.0,
            muted: false,
            rate: 1.0,
        }
    }

    /// The mute button shows "muted": muted, or the volume is at zero.
    pub fn sounds_muted(&self) -> bool {
        self.muted || self.volume <= 0.0
    }

    /// Where the seek slider stands, from 0 to 1.
    pub fn progress(&self) -> f64 {
        if self.duration > 0.0 {
            (self.current_time / self.duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The seek slider takes input once the duration is known.
    pub fn can_seek(&self) -> bool {
        self.duration > 0.0
    }
}

/// What the player reports.
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerEvent {
    /// The reserved request `request` was committed as `session`. Comes before every
    /// event of that session.
    Opened { request: u64, session: u64 },
    /// The open of `request` failed before a session existed (no player, a cancelled
    /// or superseded request, a refused file).
    OpenFailed { request: u64, message: String },
    /// The file of `session` is being loaded.
    Loading { session: u64 },
    /// The file of `session` was loaded or its video changed: its duration and the
    /// size of its video in pixels (0 when unknown).
    Metadata {
        session: u64,
        duration: f64,
        width: u32,
        height: u32,
    },
    /// The playback state changed.
    Snapshot(PlaybackSnapshot),
    /// The session failed and was retired (a decoder error, the end of the player).
    Error { session: u64, message: String },
    /// A control could not be applied; the session plays on.
    ControlError { session: u64, message: String },
    /// One control of `session` was handled, applied or not.
    ControlDone { session: u64 },
}

impl PlayerEvent {
    /// The session the event belongs to; `None` for the events of a request.
    pub fn session(&self) -> Option<u64> {
        match self {
            Self::Opened { .. } | Self::OpenFailed { .. } => None,
            Self::Loading { session }
            | Self::Metadata { session, .. }
            | Self::Error { session, .. }
            | Self::ControlError { session, .. }
            | Self::ControlDone { session } => Some(*session),
            Self::Snapshot(snapshot) => Some(snapshot.session),
        }
    }
}

/// Where a session's events go. Called on the player's threads.
pub type PlayerEvents = Arc<dyn Fn(PlayerEvent) + Send + Sync>;

/// A native video player. Every method returns at once.
pub trait VideoPlayer: Send + Sync {
    /// Reserves a request for the next open; an older pending request is superseded.
    fn begin_open(&self) -> u64;
    /// Opens `path` for the reserved `request`: the current session (if any) is
    /// stopped, the file plays from its start, looped, with the volume, mute and rate
    /// the player has. Answers with [`PlayerEvent::Opened`] or
    /// [`PlayerEvent::OpenFailed`] through `events`, which also receives every later
    /// event of the session.
    fn open(&self, request: u64, path: PathBuf, events: PlayerEvents);
    /// Cancels `request`: a pending open does not commit, and a session it was
    /// committed as is closed.
    fn cancel_open(&self, request: u64);
    /// Applies `command` to `session` if it is current; answers with
    /// [`PlayerEvent::ControlDone`], after a [`PlayerEvent::ControlError`] when it
    /// failed.
    fn control(&self, session: u64, command: PlayerCommand);
    /// Stops `session` if it is current. Closing a retired session does nothing.
    fn close(&self, session: u64);
    /// Renders the frames of `session` at `width` x `height` device pixels from now
    /// on; the current frame is rendered again at that size, also while paused.
    fn set_render_size(&self, session: u64, width: u32, height: u32);
    /// Where the rendered frames are handed over.
    fn frames(&self) -> FrameSlot;
}

/// The player of a process in which libmpv could not start: every open fails with
/// `message`, and nothing else happens. The rest of the application is unaffected.
pub struct UnavailablePlayer {
    message: String,
    frames: FrameSlot,
}

impl UnavailablePlayer {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            frames: FrameSlot::new(),
        }
    }

    /// Why there is no player.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl VideoPlayer for UnavailablePlayer {
    fn begin_open(&self) -> u64 {
        0
    }

    fn open(&self, request: u64, _path: PathBuf, events: PlayerEvents) {
        events(PlayerEvent::OpenFailed {
            request,
            message: self.message.clone(),
        });
    }

    fn cancel_open(&self, _request: u64) {}

    fn control(&self, _session: u64, _command: PlayerCommand) {}

    fn close(&self, _session: u64) {}

    fn set_render_size(&self, _session: u64, _width: u32, _height: u32) {}

    fn frames(&self) -> FrameSlot {
        self.frames.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::{PlaybackSnapshot, PlayerEvent, UnavailablePlayer, VideoPlayer};

    #[test]
    fn a_snapshot_tells_the_slider_and_the_mute_button_what_to_show() {
        let mut snapshot = PlaybackSnapshot::new(3);
        assert!(!snapshot.can_seek());
        assert_eq!(snapshot.progress(), 0.0);
        snapshot.duration = 20.0;
        snapshot.current_time = 5.0;
        assert!(snapshot.can_seek());
        assert_eq!(snapshot.progress(), 0.25);
        snapshot.current_time = 30.0;
        assert_eq!(snapshot.progress(), 1.0);
        assert!(!snapshot.sounds_muted());
        snapshot.volume = 0.0;
        assert!(snapshot.sounds_muted());
        snapshot.volume = 0.5;
        snapshot.muted = true;
        assert!(snapshot.sounds_muted());
    }

    #[test]
    fn an_unavailable_player_fails_every_open_with_its_message() {
        let player = UnavailablePlayer::new("libmpv initialization failed");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let request = player.begin_open();
        player.open(
            request,
            "clip.mp4".into(),
            Arc::new(move |event| sink.lock().unwrap().push(event)),
        );
        assert_eq!(
            *seen.lock().unwrap(),
            [PlayerEvent::OpenFailed {
                request,
                message: "libmpv initialization failed".into()
            }]
        );
        assert_eq!(player.message(), "libmpv initialization failed");
    }
}
