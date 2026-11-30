//! The process-wide libmpv player of the GPUI lightbox: the playback worker of the
//! Tauri adapter (`src-tauri/src/video/player.rs`) behind the client's
//! [`VideoPlayer`] port, with libmpv's software render API in place of the GTK
//! surface (ADR 0057).
//!
//! Threads: the UI thread only queues ([`VideoPlayer`]'s methods take a lock of the
//! player's own state and send a command; none calls libmpv). The playback worker
//! owns the core's commands, properties and event client; the render thread
//! ([`super::render`]) renders frames and calls nothing else of libmpv. What the
//! player reports goes through the sink of the open that started the session.
//!
//! The options are those of the Tauri player (ADR 0028), with one difference: the
//! hardware decoder is `auto-copy-safe`, since the software renderer reads every
//! frame from memory and has no interop with a decoder's surfaces. Volume, mute and
//! speed are properties of the one core and so carry over from one file to the next
//! until the process ends; every file starts at its beginning, looped.

use std::{
    ffi::{c_int, CStr},
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use libmpv2::Mpv;
use media_tagger_client::lightbox::video::{
    FrameSlot, PlaybackSnapshot, PlayerCommand, PlayerEvent, PlayerEvents, VideoPlayer,
};

use super::{
    events::{NativeEvent, VideoEventClient},
    render::{RenderContext, RenderTarget, RenderThread},
};

/// libmpv2 6's `GetData` for `bool` supplies one byte, but `MPV_FORMAT_FLAG` writes a
/// C int: flags are read through this adapter, as in the Tauri player.
fn boolean_property(mpv: &Mpv, name: &CStr) -> Result<bool, libmpv2::Error> {
    let mut value: c_int = 0;
    // SAFETY: the live handle and C string outlive this synchronous call. FLAG
    // requires writable, aligned sizeof(int) storage, provided by value.
    let result = unsafe {
        libmpv2_sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            name.as_ptr(),
            libmpv2_sys::mpv_format_MPV_FORMAT_FLAG,
            (&mut value as *mut c_int).cast(),
        )
    };
    if result < 0 {
        Err(libmpv2::Error::Raw(result))
    } else {
        Ok(value != 0)
    }
}

/// The hardware decoding of the GPUI player. The software render API takes frames
/// in memory, so a decoder's frames are copied back (`-copy`), and only for the
/// decoders libmpv calls safe. Checked against the real libmpv by
/// `tests/measure/video_mpv.rs` (ADR 0057).
pub const HWDEC: &str = "auto-copy-safe";

/// The startup options of the player: those of the Tauri player
/// (`src-tauri/src/video/player.rs`, ADR 0028) except [`HWDEC`]. See there for why
/// each is set; in short, `video-timing-offset=0` belongs to the render call that
/// does not wait for the frame's time, `audio-fallback-to-null` plays a file
/// silently without an audio device, and the rest keeps the player on the one
/// authorized file: no reference, playlist or manifest is followed, no protocol but
/// inline data is opened by a demuxer, no sibling file is searched, and no user
/// configuration is read.
pub const PLAYER_OPTIONS: &[(&str, &str)] = &[
    ("vo", "libmpv"),
    ("hwdec", HWDEC),
    ("loop-file", "inf"),
    ("volume", "100"),
    ("mute", "no"),
    ("video-timing-offset", "0"),
    ("audio-fallback-to-null", "yes"),
    ("config", "no"),
    ("access-references", "no"),
    ("demuxer-lavf-o", "protocol_whitelist=data"),
    ("ordered-chapters", "no"),
    ("load-unsafe-playlists", "no"),
];

/// The script options of the Tauri player: no `yt-dlp` hook and no script from a
/// configuration folder. A libmpv without script support does not know them, and
/// then there is nothing to turn off.
pub const SCRIPT_OPTIONS: &[(&str, &str)] = &[("ytdl", "no"), ("load-scripts", "no")];

/// Applies [`PLAYER_OPTIONS`] and [`SCRIPT_OPTIONS`], then `overrides`.
pub fn apply_player_options(
    init: &libmpv2::MpvInitializer,
    overrides: &[(&str, &str)],
) -> libmpv2::Result<()> {
    for (name, value) in PLAYER_OPTIONS {
        init.set_option(name, *value)?;
    }
    for (name, value) in SCRIPT_OPTIONS {
        set_option_if_known(init, name, value)?;
    }
    for (name, value) in overrides {
        init.set_option(name, *value)?;
    }
    Ok(())
}

/// Sets an option that not every libmpv build has. A rejected value is still an
/// error.
pub fn set_option_if_known(
    init: &libmpv2::MpvInitializer,
    name: &str,
    value: &str,
) -> libmpv2::Result<()> {
    match init.set_option(name, value) {
        Err(libmpv2::Error::Raw(libmpv2_sys::mpv_error_MPV_ERROR_OPTION_NOT_FOUND)) => Ok(()),
        result => result,
    }
}

fn refresh(snapshot: &mut PlaybackSnapshot, mpv: &Mpv) {
    snapshot.duration = mpv.get_property("duration").unwrap_or(0.0);
    snapshot.current_time = mpv.get_property("time-pos").unwrap_or(0.0);
    snapshot.paused = boolean_property(mpv, c"pause").unwrap_or(true);
    snapshot.seeking = boolean_property(mpv, c"seeking").unwrap_or(false);
    snapshot.buffering = boolean_property(mpv, c"paused-for-cache").unwrap_or(false);
    snapshot.volume = mpv.get_property::<f64>("volume").unwrap_or(100.0) / 100.0;
    snapshot.muted = boolean_property(mpv, c"mute").unwrap_or(false);
    snapshot.rate = mpv.get_property("speed").unwrap_or(1.0);
}

struct ActiveSession {
    request: u64,
    session: u64,
    events: PlayerEvents,
    playback: PlaybackSnapshot,
}

#[derive(Default)]
struct PlayerState {
    next_request: u64,
    pending: Option<u64>,
    next_session: u64,
    active: Option<ActiveSession>,
}

enum WorkerCommand {
    Shutdown(mpsc::SyncSender<()>),
    Open {
        request: u64,
        path: PathBuf,
        events: PlayerEvents,
    },
    Control {
        session: u64,
        command: PlayerCommand,
    },
    Close {
        session: u64,
    },
}

struct Inner {
    mpv: &'static Mpv,
    worker: mpsc::Sender<WorkerCommand>,
    state: Mutex<PlayerState>,
    target: Arc<RenderTarget>,
    frames: FrameSlot,
    render: Mutex<Option<RenderThread>>,
}

/// The libmpv player. Cloning it shares the player.
#[derive(Clone)]
pub struct MpvPlayer {
    inner: Arc<Inner>,
}

impl MpvPlayer {
    /// Starts the player of the application: the core with the player's options,
    /// its render context (before any file is loaded), the render thread and the
    /// playback worker. An error says why there is no player; the application then
    /// uses an `UnavailablePlayer` with that text.
    pub fn start() -> Result<Self, String> {
        Self::with_options(&[])
    }

    /// [`Self::start`] with options set after the player's own (diagnostics).
    pub fn with_options(overrides: &[(&str, &str)]) -> Result<Self, String> {
        let mpv = Mpv::with_initializer(|init| apply_player_options(&init, overrides))
            .map_err(|error| format!("libmpv initialization failed: {error}"))?;
        // The render context borrows the core for the life of the process.
        let mpv: &'static Mpv = Box::leak(Box::new(mpv));
        let target = Arc::new(RenderTarget::default());
        let frames = FrameSlot::new();
        let render = RenderContext::new(mpv, Arc::clone(&target))?.spawn(frames.clone())?;
        let (worker, commands) = mpsc::channel();
        let player = Self {
            inner: Arc::new(Inner {
                mpv,
                worker,
                state: Mutex::new(PlayerState::default()),
                target,
                frames,
                render: Mutex::new(Some(render)),
            }),
        };
        let worker_player = player.clone();
        std::thread::Builder::new()
            .name("libmpv-playback".into())
            .spawn(move || {
                PlaybackWorker {
                    player: worker_player,
                    session: None,
                }
                .run(&commands);
            })
            .map_err(|error| format!("libmpv worker failed to start: {error}"))?;
        Ok(player)
    }

    /// The core, for diagnostics that read a property. Never on the UI thread.
    pub fn mpv(&self) -> &'static Mpv {
        self.inner.mpv
    }

    /// Stops the worker and the render thread (tests and diagnostics). The core
    /// stays: the process ends with it, as the application's does.
    pub fn shutdown(&self) {
        let (done, wait) = mpsc::sync_channel(1);
        if self.enqueue(WorkerCommand::Shutdown(done)) {
            let _ = wait.recv_timeout(Duration::from_secs(10));
        }
        if let Some(mut render) = self.lock_render().take() {
            render.stop();
        }
    }

    fn lock_render(&self) -> MutexGuard<'_, Option<RenderThread>> {
        self.inner
            .render
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn state(&self) -> MutexGuard<'_, PlayerState> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn enqueue(&self, command: WorkerCommand) -> bool {
        self.inner.worker.send(command).is_ok()
    }

    fn is_pending(&self, request: u64) -> bool {
        self.state().pending == Some(request)
    }

    fn is_current(&self, session: u64) -> bool {
        self.state()
            .active
            .as_ref()
            .is_some_and(|active| active.session == session)
    }

    /// The playback state of the current session, as last read.
    pub fn playback_snapshot(&self) -> Option<PlaybackSnapshot> {
        self.state().active.as_ref().map(|active| active.playback)
    }

    /// Takes `session` off the player if it is current. Its frames end with it.
    fn retire(&self, session: u64) -> bool {
        let retired = {
            let mut state = self.state();
            if state
                .active
                .as_ref()
                .is_none_or(|active| active.session != session)
            {
                return false;
            }
            let active = state.active.take().expect("current session");
            if state.pending == Some(active.request) {
                state.pending = None;
            }
            true
        };
        self.inner.target.set_session(None);
        self.inner.frames.retain_session(None);
        retired
    }

    /// Sends `event` to the sink of `session` if it is current. The sink is never
    /// called with the lock held.
    fn send(&self, session: u64, event: PlayerEvent) {
        let events = self
            .state()
            .active
            .as_ref()
            .filter(|active| active.session == session)
            .map(|active| active.events.clone());
        if let Some(events) = events {
            events(event);
        }
    }

    /// The session failed: its error is reported and it is retired.
    fn fail(&self, session: u64, message: String) {
        self.send(session, PlayerEvent::Error { session, message });
        if self.retire(session) {
            self.enqueue(WorkerCommand::Close { session });
        }
    }

    fn publish_snapshot(&self, session: u64) {
        let Some(mut snapshot) = self.playback_snapshot().filter(|s| s.session == session) else {
            return;
        };
        // Property reads may wait for the core: never with the state's lock held.
        refresh(&mut snapshot, self.inner.mpv);
        let changed = {
            let mut state = self.state();
            match state
                .active
                .as_mut()
                .filter(|active| active.session == session)
            {
                Some(active) => {
                    let changed = active.playback != snapshot;
                    active.playback = snapshot;
                    changed
                }
                None => false,
            }
        };
        if changed {
            self.send(session, PlayerEvent::Snapshot(snapshot));
        }
    }
}

impl VideoPlayer for MpvPlayer {
    fn begin_open(&self) -> u64 {
        let mut state = self.state();
        state.next_request += 1;
        state.pending = Some(state.next_request);
        state.next_request
    }

    fn open(&self, request: u64, path: PathBuf, events: PlayerEvents) {
        if !self.is_pending(request) {
            events(PlayerEvent::OpenFailed {
                request,
                message: "video open was cancelled or superseded".into(),
            });
            return;
        }
        let failed = events.clone();
        if !self.enqueue(WorkerCommand::Open {
            request,
            path,
            events,
        }) {
            failed(PlayerEvent::OpenFailed {
                request,
                message: "libmpv worker is unavailable".into(),
            });
        }
    }

    fn cancel_open(&self, request: u64) {
        let session = {
            let mut state = self.state();
            if state.pending == Some(request) {
                state.pending = None;
            }
            state
                .active
                .as_ref()
                .filter(|active| active.request == request)
                .map(|active| active.session)
        };
        if let Some(session) = session {
            self.close(session);
        }
    }

    fn control(&self, session: u64, command: PlayerCommand) {
        if self.is_current(session) {
            self.enqueue(WorkerCommand::Control { session, command });
        }
    }

    fn close(&self, session: u64) {
        // Closing a retired session does nothing.
        if self.retire(session) {
            self.enqueue(WorkerCommand::Close { session });
        }
    }

    fn set_render_size(&self, session: u64, width: u32, height: u32) {
        if self.is_current(session) {
            self.inner.target.set_size(session, width, height);
        }
    }

    fn frames(&self) -> FrameSlot {
        self.inner.frames.clone()
    }
}

/// The thread that owns the core's commands and its event client.
struct PlaybackWorker {
    player: MpvPlayer,
    session: Option<(u64, VideoEventClient)>,
}

impl PlaybackWorker {
    fn mpv(&self) -> &'static Mpv {
        self.player.inner.mpv
    }

    fn run(&mut self, commands: &mpsc::Receiver<WorkerCommand>) {
        loop {
            let command = if self.session.is_none() {
                commands
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            } else {
                commands.recv_timeout(Duration::from_millis(10))
            };
            match command {
                Ok(WorkerCommand::Shutdown(done)) => {
                    let _ = self.stop();
                    let _ = done.send(());
                    break;
                }
                Ok(WorkerCommand::Open {
                    request,
                    path,
                    events,
                }) => self.open(request, &path, events),
                Ok(WorkerCommand::Control { session, command }) => {
                    if self.player.is_current(session) {
                        if let Err(message) = self.control(command) {
                            self.player
                                .send(session, PlayerEvent::ControlError { session, message });
                        }
                        self.player.publish_snapshot(session);
                        self.player
                            .send(session, PlayerEvent::ControlDone { session });
                    }
                }
                Ok(WorkerCommand::Close { session }) => {
                    if self.session.as_ref().is_some_and(|(id, _)| *id == session) {
                        if let Err(error) = self.stop() {
                            eprintln!("libmpv stop failed: {error}");
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            self.drain_events();
        }
    }

    /// Stops the file. Its completion is a boundary: no event of the old decoder
    /// reaches the next client's queue.
    fn stop(&mut self) -> Result<(), String> {
        self.mpv()
            .command("stop", &[])
            .map_err(|error| error.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !boolean_property(self.mpv(), c"idle-active").unwrap_or(false) {
            if Instant::now() >= deadline {
                return Err("libmpv stop timed out".into());
            }
            if let Some((_, client)) = &self.session {
                let _ = client.wait_event(0.01);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if let Some((session, client)) = self.session.take() {
            // Retired before the next client: even a failed client creation must not
            // leave controls attached to the decoder that just stopped.
            self.player.retire(session);
            while client.wait_event(0.0).is_some() {}
        }
        Ok(())
    }

    fn open(&mut self, request: u64, path: &std::path::Path, events: PlayerEvents) {
        let refused = |events: &PlayerEvents, message: String| {
            events(PlayerEvent::OpenFailed { request, message });
        };
        if !self.player.is_pending(request) {
            return refused(&events, "video open was cancelled or superseded".into());
        }
        if let Err(error) = self.stop() {
            return refused(&events, error);
        }
        if !self.player.is_pending(request) {
            return refused(&events, "video open was cancelled or superseded".into());
        }
        let client = match VideoEventClient::new(self.mpv()) {
            Ok(client) => client,
            Err(error) => return refused(&events, error),
        };
        let session = {
            let mut state = self.player.state();
            if state.pending != Some(request) {
                drop(state);
                return refused(&events, "video open was cancelled or superseded".into());
            }
            state.next_session += 1;
            let session = state.next_session;
            state.active = Some(ActiveSession {
                request,
                session,
                events: events.clone(),
                playback: PlaybackSnapshot::new(session),
            });
            session
        };
        self.player.inner.target.set_session(Some(session));
        self.session = Some((session, client));
        events(PlayerEvent::Opened { request, session });
        self.player.send(session, PlayerEvent::Loading { session });
        if let Err(error) = self.load_committed(request, session, path) {
            self.player.send(
                session,
                PlayerEvent::Error {
                    session,
                    message: error,
                },
            );
            self.player.retire(session);
            if let Err(error) = self.stop() {
                eprintln!("libmpv stop failed: {error}");
            }
        }
    }

    fn load_committed(
        &self,
        request: u64,
        session: u64,
        path: &std::path::Path,
    ) -> Result<(), String> {
        let path = path
            .to_str()
            .ok_or_else(|| "the video path is not valid UTF-8".to_string())?;
        // Cancellation cannot acknowledge success between this check and loadfile.
        let state = self.player.state();
        if state.pending != Some(request)
            || state
                .active
                .as_ref()
                .is_none_or(|active| active.session != session)
        {
            return Err("video open was cancelled or superseded".to_string());
        }
        let (_, client) = self
            .session
            .as_ref()
            .ok_or("video event client is unavailable")?;
        client
            .command_async(1, &["set", "pause", "no"])
            .and_then(|()| client.command_async(2, &["loadfile", path, "replace"]))
            .map_err(|error| format!("libmpv could not open the video: {error}"))
    }

    fn control(&self, command: PlayerCommand) -> Result<(), String> {
        let mpv = self.mpv();
        match command {
            PlayerCommand::Play => mpv.set_property("pause", false),
            PlayerCommand::Pause => mpv.set_property("pause", true),
            PlayerCommand::TogglePause => mpv.command("cycle", &["pause"]),
            PlayerCommand::SeekRelative(seconds) => {
                let duration = mpv.get_property::<f64>("duration").unwrap_or(0.0);
                if duration <= 0.0 {
                    return Err("video duration is unavailable".into());
                }
                // libmpv adds relative seeks to its pending seek target.
                mpv.command("seek", &[&seconds.to_string(), "relative+exact"])
            }
            PlayerCommand::Seek(time) => {
                let duration = mpv.get_property::<f64>("duration").unwrap_or(0.0);
                if duration <= 0.0 {
                    return Err("video duration is unavailable".into());
                }
                mpv.set_property("time-pos", time.clamp(0.0, duration))
            }
            PlayerCommand::SetVolume(volume) => {
                mpv.set_property("volume", volume.clamp(0.0, 1.0) * 100.0)
            }
            PlayerCommand::SetMuted(muted) => mpv.set_property("mute", muted),
            PlayerCommand::SetRate(rate) => mpv.set_property("speed", rate),
        }
        .map_err(|error| format!("libmpv control failed: {error}"))
    }

    fn drain_events(&self) {
        let Some((session, client)) = &self.session else {
            return;
        };
        let session = *session;
        let mut snapshot_changed = false;
        // Bounded per turn, so commands stay responsive under frequent time updates.
        for _ in 0..64 {
            let Some(event) = client.wait_event(0.0) else {
                break;
            };
            if !self.player.is_current(session) {
                continue;
            }
            match event {
                NativeEvent::Metadata => {
                    let mpv = self.mpv();
                    let dimension = |name: &str| {
                        mpv.get_property::<i64>(name)
                            .ok()
                            .and_then(|value| u32::try_from(value).ok())
                            .unwrap_or(0)
                    };
                    self.player.send(
                        session,
                        PlayerEvent::Metadata {
                            session,
                            duration: mpv.get_property("duration").unwrap_or(0.0),
                            width: dimension("width"),
                            height: dimension("height"),
                        },
                    );
                    snapshot_changed = true;
                }
                NativeEvent::StateChanged => snapshot_changed = true,
                NativeEvent::Error(error) => self.player.fail(session, error),
                NativeEvent::Other => {}
            }
        }
        if snapshot_changed {
            self.player.publish_snapshot(session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HWDEC, PLAYER_OPTIONS, SCRIPT_OPTIONS};

    /// The options of the Tauri player (ADR 0028), word for word, except the hardware
    /// decoding (ADR 0057). A change here needs a new ADR.
    #[test]
    fn the_options_are_the_tauri_player_s_but_the_hardware_decoding() {
        let tauri: &[(&str, &str)] = &[
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            ("loop-file", "inf"),
            ("volume", "100"),
            ("mute", "no"),
            ("video-timing-offset", "0"),
            ("audio-fallback-to-null", "yes"),
            ("config", "no"),
            ("access-references", "no"),
            ("demuxer-lavf-o", "protocol_whitelist=data"),
            ("ordered-chapters", "no"),
            ("load-unsafe-playlists", "no"),
        ];
        assert_eq!(PLAYER_OPTIONS.len(), tauri.len());
        for (ours, theirs) in PLAYER_OPTIONS.iter().zip(tauri) {
            if ours.0 == "hwdec" {
                assert_eq!(ours.1, HWDEC);
            } else {
                assert_eq!(ours, theirs);
            }
        }
        assert_eq!(SCRIPT_OPTIONS, [("ytdl", "no"), ("load-scripts", "no")]);
    }
}
