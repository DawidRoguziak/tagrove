//! Diagnostics against the real libmpv (epic E21, ADR 0057). Every test is ignored:
//! they need libmpv at run time, ffmpeg to make their clips, and time. Run them
//! explicitly, one at a time:
//!
//! ```text
//! cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui \
//!     --features measure --test measure video_mpv -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Clips are made by ffmpeg in a temporary directory; nothing else is read.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

use media_tagger_client::lightbox::video::{
    PlaybackSnapshot, PlayerCommand, PlayerEvent, PlayerEvents, VideoFrame, VideoPlayer,
};
use media_tagger_gpui::video::{player::HWDEC, set_numeric_locale, MpvPlayer};

const WAIT: Duration = Duration::from_secs(15);

/// A test clip of `seconds` at 320 x 240, a moving test pattern, with a sine tone
/// when `audio`.
fn clip(dir: &Path, name: &str, seconds: u32, audio: bool) -> PathBuf {
    let path = dir.join(name);
    let mut command = Command::new("ffmpeg");
    command.args(["-v", "error", "-y", "-f", "lavfi", "-i"]);
    command.arg(format!("testsrc=size=320x240:rate=25:duration={seconds}"));
    if audio {
        command.args(["-f", "lavfi", "-i"]);
        command.arg(format!("sine=frequency=440:duration={seconds}"));
    }
    command.args(["-pix_fmt", "yuv420p"]).arg(&path);
    let status = command.status().expect("ffmpeg runs");
    assert!(status.success(), "ffmpeg made {name}");
    path
}

fn player(overrides: &[(&str, &str)]) -> MpvPlayer {
    set_numeric_locale();
    MpvPlayer::with_options(overrides).expect("libmpv starts with the player's options")
}

/// A sink that hands the events to the test.
fn recorder() -> (PlayerEvents, mpsc::Receiver<PlayerEvent>) {
    let (sender, receiver) = mpsc::channel();
    let sender = Mutex::new(sender);
    let events: PlayerEvents = Arc::new(move |event| {
        let _ = sender.lock().unwrap().send(event);
    });
    (events, receiver)
}

/// Opens `path` and returns its session once committed.
fn open(player: &MpvPlayer, path: &Path) -> (u64, mpsc::Receiver<PlayerEvent>) {
    let (events, received) = recorder();
    let request = player.begin_open();
    player.open(request, path.to_path_buf(), events);
    let deadline = Instant::now() + WAIT;
    loop {
        let event = received
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("the open is answered");
        match event {
            PlayerEvent::Opened { session, .. } => return (session, received),
            PlayerEvent::OpenFailed { message, .. } => panic!("the open failed: {message}"),
            _ => {}
        }
    }
}

/// Waits for a snapshot of `player` that `wanted` accepts.
fn wait_for(player: &MpvPlayer, wanted: impl Fn(&PlaybackSnapshot) -> bool) -> PlaybackSnapshot {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(snapshot) = player
            .playback_snapshot()
            .filter(|snapshot| wanted(snapshot))
        {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "no such snapshot: {:?}",
            player.playback_snapshot()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits for a frame of `session` in the player's slot.
fn wait_for_frame(player: &MpvPlayer, session: u64) -> VideoFrame {
    let frames = player.frames();
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(frame) = frames.take().filter(|frame| frame.session == session) {
            return frame;
        }
        assert!(Instant::now() < deadline, "no frame of session {session}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs libmpv and ffmpeg; run explicitly"]
fn real_mpv_accepts_the_player_options_with_the_chosen_hwdec() {
    let player = player(&[]);
    let mpv = player.mpv();
    assert_eq!(mpv.get_property::<String>("hwdec").unwrap(), HWDEC);
    assert_eq!(
        mpv.get_property::<String>("access-references").unwrap(),
        "no"
    );
    assert_eq!(
        mpv.get_property::<String>("video-timing-offset").unwrap(),
        "0.000000"
    );
    player.shutdown();
}

/// The software renderer draws the clip at the size asked for, with opaque pixels
/// that are not all black, and again after a resize while paused.
#[test]
#[ignore = "needs libmpv and ffmpeg; run explicitly"]
fn the_software_renderer_draws_frames_at_the_size_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let path = clip(dir.path(), "pattern.mp4", 4, false);
    let player = player(&[]);
    let (session, _events) = open(&player, &path);
    player.set_render_size(session, 160, 120);
    let frame = wait_for_frame(&player, session);
    assert_eq!((frame.width, frame.height), (160, 120));
    assert!(frame.is_well_formed());
    assert!(frame.bgra.chunks(4).all(|pixel| pixel[3] == 0xff));
    assert!(
        frame.bgra.chunks(4).any(|pixel| pixel[..3] != [0, 0, 0]),
        "the frame is not black"
    );
    let decoder = player
        .mpv()
        .get_property::<String>("hwdec-current")
        .unwrap_or_default();
    eprintln!("hwdec-current: {decoder:?}");

    player.control(session, PlayerCommand::Pause);
    wait_for(&player, |snapshot| snapshot.paused);
    std::thread::sleep(Duration::from_millis(200));
    let _ = player.frames().take();
    player.set_render_size(session, 80, 60);
    let resized = wait_for_frame(&player, session);
    assert_eq!(
        (resized.width, resized.height),
        (80, 60),
        "rendered again while paused"
    );
    player.close(session);
    player.shutdown();
}

/// A clip with sound plays on, loops, and keeps the pause, volume, mute and speed
/// into the next file. Its audio goes to libmpv's null output (`ao=null`), never to
/// the machine's sound server: the tone is not heard, and the properties the test
/// reads do not depend on the output.
#[test]
#[ignore = "needs libmpv and ffmpeg; run explicitly"]
fn playback_loops_and_the_preferences_carry_over_to_the_next_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = clip(dir.path(), "tone.mp4", 3, true);
    let player = player(&[("ao", "null")]);
    let (first, _events) = open(&player, &path);
    player.set_render_size(first, 64, 48);
    wait_for(&player, |s| {
        s.session == first && s.duration > 2.0 && !s.paused && s.current_time > 0.2
    });
    for command in [
        PlayerCommand::SetVolume(0.4),
        PlayerCommand::SetMuted(true),
        PlayerCommand::SetRate(1.5),
    ] {
        player.control(first, command);
    }
    wait_for(&player, |s| {
        s.muted && (s.volume - 0.4).abs() < 0.01 && s.rate == 1.5
    });
    player.control(first, PlayerCommand::Seek(2.8));
    wait_for(&player, |s| s.current_time < 1.0 && !s.seeking && !s.paused);

    let (second, _events) = open(&player, &path);
    assert_ne!(first, second);
    let snapshot = wait_for(&player, |s| {
        s.session == second && s.duration > 2.0 && !s.paused
    });
    assert!(
        snapshot.current_time < 1.0,
        "a file starts at its beginning"
    );
    assert!(snapshot.muted && (snapshot.volume - 0.4).abs() < 0.01 && snapshot.rate == 1.5);
    player.close(second);
    assert!(player.playback_snapshot().is_none());
    player.shutdown();
}

/// Playlist content in a file named like a video is refused, as the Tauri player
/// refuses it (ADR 0028): the session fails, and the file it names is not played.
#[test]
#[ignore = "needs libmpv and ffmpeg; run explicitly"]
fn real_mpv_refuses_the_reference_content_of_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let secret = clip(dir.path(), "secret.mp4", 2, false);
    let playlist = dir.path().join("playlist.mp4");
    std::fs::write(&playlist, format!("#EXTM3U\n{}\n", secret.display())).unwrap();
    let player = player(&[]);
    let (session, events) = open(&player, &playlist);
    let deadline = Instant::now() + WAIT;
    loop {
        match events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(PlayerEvent::Error {
                session: failed, ..
            }) => {
                assert_eq!(failed, session);
                break;
            }
            Ok(_) => {}
            Err(_) => panic!("the reference was not refused"),
        }
    }
    assert!(
        player.playback_snapshot().is_none(),
        "the session was retired"
    );
    player.shutdown();
}
