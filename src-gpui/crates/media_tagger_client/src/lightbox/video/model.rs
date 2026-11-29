//! The video session of the lightbox (`createNativeVideoSession.ts`): the video that
//! is shown, its source resolved through the [`Backend`], its open, its player
//! session, its controls and its errors.
//!
//! An activation is one video shown ([`VideoInput::Activate`]); it is numbered, and
//! everything started for it carries that number: the reply of the source's
//! resolution and every event of the player. A deactivation, another asset or a
//! retry starts a new number, so whatever answers for the old one is dropped (or, a
//! request or a session the player still holds for it, cancelled and closed).
//!
//! The order of an open is that of the Tauri lightbox: the player reserves a request
//! first ([`VideoPlayer::begin_open`], which supersedes an older reservation), then
//! the backend resolves the asset's authorized path, then the player opens it for
//! that request and answers with the session it committed ([`PlayerEvent::Opened`])
//! or with the reason it did not. Events of a session that arrive before the model
//! knows the session are kept, the newest of each kind, and applied once it does.
//!
//! A fatal error of the player or of the resolution ends the activation in
//! [`VideoPhase::Failed`]: the stage shows the video's error with Retry, which is a
//! new activation of the same asset. A control the player could not apply leaves a
//! notice ([`VideoModel::control_error`]) the user closes; the video plays on.

use std::{path::PathBuf, sync::Arc};

use super::port::{PlaybackSnapshot, PlayerCommand, PlayerEvent, PlayerEvents, VideoPlayer};
use crate::{
    backend::{Backend, BackendResult},
    model::{Dispatch, Model, Runner},
};

/// Where the session of the shown video is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoPhase {
    /// No video is shown.
    #[default]
    None,
    /// The source is resolved or the player opens it.
    Opening,
    /// The player committed a session.
    Playing,
    /// The activation failed; Retry starts a new one.
    Failed,
}

/// What the model is told.
#[derive(Debug)]
pub enum VideoInput {
    /// The lightbox shows the video `asset_id`. Nothing happens for the asset that is
    /// shown already, also when it failed (Retry starts it again).
    Activate { asset_id: i64 },
    /// No video is shown any more (another kind, the lightbox closed).
    Deactivate,
    /// Retry of the video's error: a new activation of the same asset.
    Retry,
    /// The player reserved `request` and the backend resolved the source of
    /// `activation`.
    Resolved {
        activation: u64,
        request: u64,
        result: BackendResult<PathBuf>,
    },
    /// The player reported `event` for `activation`.
    Player { activation: u64, event: PlayerEvent },
    /// A control of the bar or a key.
    Control(PlayerCommand),
    /// The close button of the control error.
    DismissControlError,
    /// The size frames are to be rendered at, in device pixels.
    RenderSize { width: u32, height: u32 },
    /// The view drew a frame of `session`.
    FrameShown { session: u64 },
}

/// What the model asks the runner for.
#[derive(Debug, Clone, PartialEq)]
pub enum VideoEffect {
    /// Reserve a request of the player, then resolve the source of `asset_id`.
    Start {
        activation: u64,
        asset_id: i64,
    },
    /// Open `path` for the reserved `request`.
    Open {
        activation: u64,
        request: u64,
        path: PathBuf,
    },
    CancelOpen {
        request: u64,
    },
    Close {
        session: u64,
    },
    Control {
        session: u64,
        command: PlayerCommand,
    },
    RenderSize {
        session: u64,
        width: u32,
        height: u32,
    },
}

/// The session model of the shown video.
#[derive(Debug, Clone, Default)]
pub struct VideoModel {
    activation: u64,
    asset_id: Option<i64>,
    phase: VideoPhase,
    request: Option<u64>,
    session: Option<u64>,
    /// Events of a session the model does not know yet, the newest of each kind.
    early: Vec<PlayerEvent>,
    loading: bool,
    snapshot: Option<PlaybackSnapshot>,
    metadata: Option<(u32, u32)>,
    /// The player reported a file without a picture (metadata without a size).
    no_picture: bool,
    control_error: Option<String>,
    error: Option<String>,
    first_frame: bool,
    pending_controls: usize,
    render_size: Option<(u32, u32)>,
    sent_render_size: Option<(u32, u32)>,
}

impl VideoModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn phase(&self) -> VideoPhase {
        self.phase
    }

    /// The number of the current activation; every reply carries one.
    pub fn activation(&self) -> u64 {
        self.activation
    }

    /// The asset shown, also after it failed.
    pub fn asset_id(&self) -> Option<i64> {
        self.asset_id
    }

    /// The player session of the shown video, once committed.
    pub fn session(&self) -> Option<u64> {
        self.session
    }

    /// The playback state the player last reported for the session.
    pub fn snapshot(&self) -> Option<&PlaybackSnapshot> {
        self.snapshot.as_ref()
    }

    /// The size of the video in pixels, as the player reported it.
    pub fn metadata(&self) -> Option<(u32, u32)> {
        self.metadata
    }

    /// The notice of a control that failed.
    pub fn control_error(&self) -> Option<&str> {
        self.control_error.as_deref()
    }

    /// Why the activation failed (for the log; the stage shows a fixed text).
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// A frame of the session was drawn.
    pub fn first_frame_shown(&self) -> bool {
        self.first_frame
    }

    /// The file of the session is being loaded and no state was read since.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Controls sent to the player and not answered yet.
    pub fn pending_controls(&self) -> usize {
        self.pending_controls
    }

    /// Whether the model still waits for something it started: an open, the first
    /// frame of a video that has a picture, or the answer to a control. The E2E
    /// control surface counts it as work (`Busy::Video`).
    pub fn busy(&self) -> bool {
        match self.phase {
            VideoPhase::Opening => true,
            VideoPhase::Playing => {
                self.pending_controls > 0 || (!self.no_picture && !self.first_frame)
            }
            VideoPhase::None | VideoPhase::Failed => false,
        }
    }

    /// The state the E2E probe reports: `none`, `opening`, `playing`, `paused` or
    /// `error`.
    pub fn state_name(&self) -> &'static str {
        match self.phase {
            VideoPhase::None => "none",
            VideoPhase::Opening => "opening",
            VideoPhase::Failed => "error",
            VideoPhase::Playing => {
                if self.snapshot.is_none_or(|snapshot| snapshot.paused) {
                    "paused"
                } else {
                    "playing"
                }
            }
        }
    }

    /// Ends the current activation: what the player holds for it is cancelled and
    /// closed, and every later answer for it is dropped.
    fn stop(&mut self) -> Vec<VideoEffect> {
        let mut effects = Vec::new();
        if let Some(session) = self.session.take() {
            effects.push(VideoEffect::Close { session });
        }
        if let Some(request) = self.request.take() {
            effects.push(VideoEffect::CancelOpen { request });
        }
        self.activation += 1;
        self.phase = VideoPhase::None;
        self.early.clear();
        self.loading = false;
        self.snapshot = None;
        self.metadata = None;
        self.no_picture = false;
        self.control_error = None;
        self.error = None;
        self.first_frame = false;
        self.pending_controls = 0;
        self.sent_render_size = None;
        effects
    }

    fn start(&mut self, asset_id: i64) -> Vec<VideoEffect> {
        let mut effects = self.stop();
        self.asset_id = Some(asset_id);
        self.phase = VideoPhase::Opening;
        effects.push(VideoEffect::Start {
            activation: self.activation,
            asset_id,
        });
        effects
    }

    /// The activation failed with `message`.
    fn fail(&mut self, message: String) -> Vec<VideoEffect> {
        let asset_id = self.asset_id;
        let effects = self.stop();
        self.asset_id = asset_id;
        self.phase = VideoPhase::Failed;
        self.error = Some(message);
        effects
    }

    fn render_size_effect(&mut self) -> Option<VideoEffect> {
        let session = self.session?;
        let (width, height) = self.render_size?;
        if self.sent_render_size == Some((width, height)) {
            return None;
        }
        self.sent_render_size = Some((width, height));
        Some(VideoEffect::RenderSize {
            session,
            width,
            height,
        })
    }

    fn player_event(&mut self, event: PlayerEvent) -> Vec<VideoEffect> {
        match event {
            PlayerEvent::Opened { request, session } => {
                if self.request != Some(request) || self.session.is_some() {
                    // A session committed for a request this activation did not
                    // reserve is not this video's.
                    return vec![VideoEffect::Close { session }];
                }
                self.session = Some(session);
                self.phase = VideoPhase::Playing;
                let mut effects = Vec::new();
                for early in std::mem::take(&mut self.early) {
                    if early.session() == Some(session) && self.session == Some(session) {
                        effects.extend(self.session_event(early));
                    }
                }
                effects.extend(self.render_size_effect());
                effects
            }
            PlayerEvent::OpenFailed { request, message } => {
                if self.request == Some(request) && self.session.is_none() {
                    self.fail(message)
                } else {
                    Vec::new()
                }
            }
            event => {
                let Some(session) = event.session() else {
                    return Vec::new();
                };
                match self.session {
                    Some(current) if current == session => self.session_event(event),
                    Some(_) => Vec::new(),
                    None => {
                        if self.phase == VideoPhase::Opening {
                            self.keep_early(event);
                        }
                        Vec::new()
                    }
                }
            }
        }
    }

    /// Keeps the newest event of each kind of a session not known yet.
    fn keep_early(&mut self, event: PlayerEvent) {
        let kind = std::mem::discriminant(&event);
        self.early.retain(|kept| {
            std::mem::discriminant(kept) != kind || kept.session() != event.session()
        });
        self.early.push(event);
    }

    fn session_event(&mut self, event: PlayerEvent) -> Vec<VideoEffect> {
        match event {
            PlayerEvent::Loading { .. } => {
                self.loading = true;
                Vec::new()
            }
            PlayerEvent::Metadata { width, height, .. } => {
                self.loading = false;
                if width > 0 && height > 0 {
                    self.metadata = Some((width, height));
                    self.no_picture = false;
                } else {
                    self.no_picture = true;
                }
                Vec::new()
            }
            PlayerEvent::Snapshot(snapshot) => {
                self.loading = false;
                self.snapshot = Some(snapshot);
                Vec::new()
            }
            PlayerEvent::Error { message, .. } => self.fail(message),
            PlayerEvent::ControlError { message, .. } => {
                self.control_error = Some(message);
                Vec::new()
            }
            PlayerEvent::ControlDone { .. } => {
                self.pending_controls = self.pending_controls.saturating_sub(1);
                Vec::new()
            }
            PlayerEvent::Opened { .. } | PlayerEvent::OpenFailed { .. } => Vec::new(),
        }
    }
}

impl Model for VideoModel {
    type Input = VideoInput;
    type Effect = VideoEffect;

    fn handle(&mut self, input: VideoInput) -> Vec<VideoEffect> {
        match input {
            VideoInput::Activate { asset_id } => {
                if self.asset_id == Some(asset_id) && self.phase != VideoPhase::None {
                    Vec::new()
                } else {
                    self.start(asset_id)
                }
            }
            VideoInput::Deactivate => {
                let effects = self.stop();
                self.asset_id = None;
                effects
            }
            VideoInput::Retry => match (self.phase, self.asset_id) {
                (VideoPhase::Failed, Some(asset_id)) => self.start(asset_id),
                _ => Vec::new(),
            },
            VideoInput::Resolved {
                activation,
                request,
                result,
            } => {
                if activation != self.activation || self.phase != VideoPhase::Opening {
                    return vec![VideoEffect::CancelOpen { request }];
                }
                self.request = Some(request);
                match result {
                    Ok(path) => vec![VideoEffect::Open {
                        activation,
                        request,
                        path,
                    }],
                    Err(error) => self.fail(error.to_string()),
                }
            }
            VideoInput::Player { activation, event } => {
                if activation != self.activation {
                    // A session the player committed for an activation that ended
                    // is closed; everything else of it is dropped.
                    return match event {
                        PlayerEvent::Opened { session, .. } => {
                            vec![VideoEffect::Close { session }]
                        }
                        _ => Vec::new(),
                    };
                }
                self.player_event(event)
            }
            VideoInput::Control(command) => match (self.phase, self.session) {
                (VideoPhase::Playing, Some(session)) => {
                    self.pending_controls += 1;
                    vec![VideoEffect::Control { session, command }]
                }
                _ => Vec::new(),
            },
            VideoInput::DismissControlError => {
                self.control_error = None;
                Vec::new()
            }
            VideoInput::RenderSize { width, height } => {
                if width == 0 || height == 0 {
                    return Vec::new();
                }
                self.render_size = Some((width, height));
                self.render_size_effect().into_iter().collect()
            }
            VideoInput::FrameShown { session } => {
                if self.session == Some(session) {
                    self.first_frame = true;
                }
                Vec::new()
            }
        }
    }
}

/// Runs the effects of a [`VideoModel`]: the player's methods (which only queue) on
/// the calling thread, the resolution of the source on the executor.
pub struct VideoRunner {
    backend: Arc<dyn Backend>,
    player: Arc<dyn VideoPlayer>,
}

impl VideoRunner {
    pub fn new(backend: Arc<dyn Backend>, player: Arc<dyn VideoPlayer>) -> Self {
        Self { backend, player }
    }

    pub fn player(&self) -> &Arc<dyn VideoPlayer> {
        &self.player
    }
}

impl Runner<VideoModel> for VideoRunner {
    fn run(&mut self, effect: VideoEffect, dispatch: &Dispatch<VideoInput>) {
        match effect {
            VideoEffect::Start {
                activation,
                asset_id,
            } => {
                // Reserved before the source is known, as `beginVideoOpen` is.
                let request = self.player.begin_open();
                let backend = Arc::clone(&self.backend);
                dispatch.call(
                    "resolve_video_source",
                    move || backend.resolve_video_source(asset_id),
                    move |result| VideoInput::Resolved {
                        activation,
                        request,
                        result,
                    },
                );
            }
            VideoEffect::Open {
                activation,
                request,
                path,
            } => {
                let sender = dispatch.sender();
                let events: PlayerEvents = Arc::new(move |event| {
                    sender.send(VideoInput::Player { activation, event });
                });
                self.player.open(request, path, events);
            }
            VideoEffect::CancelOpen { request } => self.player.cancel_open(request),
            VideoEffect::Close { session } => self.player.close(session),
            VideoEffect::Control { session, command } => self.player.control(session, command),
            VideoEffect::RenderSize {
                session,
                width,
                height,
            } => self.player.set_render_size(session, width, height),
        }
    }
}

#[cfg(test)]
mod tests;
