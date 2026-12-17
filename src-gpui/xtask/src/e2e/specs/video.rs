//! The video spec (port of `e2e/gpui/specs/video.js`), the video tier of `cargo xtask
//! test:e2e:gpui`: the real libmpv (ADR 0057) and the real animated picture decoder (ADR 0058)
//! in the real window, checked against the application's snapshot (VID-2, VID-3, VID-4,
//! VID-17, ANIM-1; ported from the Tauri specs app.workflows, video-speed and
//! gallery.performance of commit 9129d85). Runs only when libmpv is found. Every file it
//! writes or corrupts lies in the session's scratch root.

use std::{process::Command, time::Instant};

use serde_json::Value;

use super::{
    super::{
        context::Cx,
        select::{Check, Spec, Step, Tier},
        snap::{check, check_close, check_eq, Snap},
    },
    common::{is_greater, locate, media_file, px, sleep_ms, Rect},
};
use crate::{
    fixtures,
    gpui_control::js_json,
    seed::{BROKEN_MP4_NAME, BROKEN_MP4_SECONDS},
    session_files::{self, Corruption},
};

// The `broken` seed in gallery order: the control seed (GIF, four PNGs, two MP4s of eight
// seconds), the PNG that is not a picture and the MP4 a step corrupts; the spec adds a video of
// sixty seconds with an audio track, older than all of them, so it is the last tile.
pub const GIF_TILE: usize = 0;
pub const FIRST_MP4_TILE: usize = 5;
pub const SECOND_MP4_TILE: usize = 6;
pub const BROKEN_MP4_TILE: usize = 8;
pub const LONG_VIDEO: &str = "long-audio.mp4";
pub const LONG_VIDEO_TILE: usize = 9;
pub const LONG_VIDEO_SECONDS: u32 = 60;
pub const RESULTS: u64 = 10;
// The MP4s of the control seed last eight seconds; the player seeks by five.
const CONTROL_VIDEO_SECONDS: f64 = 8.0;
const SEEK_STEP: f64 = 5.0;
// A probe answered while the video plays (the Tauri spec's IPC bound).
const PROBE_BOUND_MS: u128 = 2000;
// An input answered once the application is idle again; a tooltip delay is part of it.
const INPUT_BOUND_MS: u128 = 5000;
const STASH: &str = "../stash/broken-later.mp4";
// The key context of the lightbox's dialog: where Escape on the video and a press beside it leave the focus.
const DIALOG: &str = "UiModal Lightbox";
/// The key context of the video's player, which a press on the video focuses (ADR 0088).
const PLAYER: &str = "VideoPlayer";

pub static VIDEO: Spec = Spec {
    name: "video",
    tier: Tier::Video,
    scenario: "broken",
    steps: &[
        Step {
            name: "a sixty-second video with an audio track joins the library and animations play after a restart",
            run: a_long_video_joins_the_library,
        },
        Step {
            name: "ANIM-1: the GIF tile and the lightbox's GIF advance their frames",
            run: anim_1_the_gif_advances,
        },
        Step {
            name: "VID-4: rapid previous and next between the MP4s settle on the last target",
            run: vid_4_rapid_previous_and_next,
        },
        Step {
            name: "VID-2: pause, seek, mute, volume, speed and fullscreen keep the session; the next video keeps the settings",
            run: vid_2_the_controls_keep_the_session,
        },
        Step {
            name: "VID-3: probes and inputs stay answered while a sixty-second video with audio plays",
            run: vid_3_probes_and_inputs_stay_answered,
        },
        Step {
            name: "VID-17: a corrupt MP4 shows the error, and once restored Retry plays it",
            run: vid_17_a_corrupt_mp4_shows_the_error,
        },
    ],
};

/// The video the lightbox shows, or why a step fails.
fn video(snapshot: &Snap) -> Check<Snap> {
    if snapshot.is_null("lightbox.video") {
        return Err(format!(
            "a video is shown: {}",
            js_json(snapshot.at("lightbox"))
        ));
    }
    Ok(snapshot.part("lightbox.video"))
}

/// The last context of the focus.
fn last(snapshot: &Snap) -> Value {
    snapshot
        .at("focus")
        .as_array()
        .and_then(|focus| focus.last())
        .cloned()
        .unwrap_or(Value::Null)
}

/// Tab until the focus is in `context` for the `nth` time; the snapshot then.
fn tab_to(cx: &mut Cx<'_>, context: &str, nth: usize, max: usize) -> Check<Snap> {
    let mut seen = 0;
    for _ in 0..max {
        let snapshot = cx.input("keys", &["Tab"])?;
        if last(&snapshot).as_str() == Some(context) {
            seen += 1;
            if seen == nth {
                return Ok(snapshot);
            }
        }
    }
    Err(format!(
        "Tab did not reach {context} #{nth} within {max} steps"
    ))
}

/// A point on the picture of the video: above the middle of its control bar, which lies over
/// the bottom of the video's rectangle from its play button to its fullscreen button.
fn picture_point(cx: &mut Cx<'_>, play_key: &str) -> Check<[String; 2]> {
    let play = locate(cx, &format!("button:{play_key}"))?;
    let fullscreen = locate(cx, "button:lightbox.fullscreen")?;
    Ok([
        px((play.x + fullscreen.x + fullscreen.width) / 2.0),
        px(play.y - 160.0),
    ])
}

/// The pixels of a window rectangle in a capture of the display, as raw RGBA.
fn pixels(cx: &mut Cx<'_>, rect: Rect) -> Check<Vec<u8>> {
    let shot = cx.cmd("screenshot", &[])?;
    let file = shot
        .str("file")
        .ok_or_else(|| format!("screenshot answered without a file: {shot}"))?;
    let picture = image::open(file)
        .map_err(|error| format!("cannot read the capture {file}: {error}"))?
        .to_rgba8();
    let crop = |value: f64| js_round_u32(value);
    Ok(image::imageops::crop_imm(
        &picture,
        crop(rect.x),
        crop(rect.y),
        crop(rect.width),
        crop(rect.height),
    )
    .to_image()
    .into_raw())
}

fn js_round_u32(value: f64) -> u32 {
    super::common::js_round(value).max(0.0) as u32
}

/// The snapshot once the shown video's duration is known: libmpv reports it a little after
/// the first frame, and the idle rule waits for that frame only. A seek waits for the duration.
fn with_duration(cx: &mut Cx<'_>, snapshot: Snap, timeout_ms: u128) -> Check<Snap> {
    let started = Instant::now();
    let mut current = snapshot;
    while !video(&current)?
        .f64("duration")
        .is_some_and(|duration| duration > 0.0)
    {
        check!(
            started.elapsed().as_millis() < timeout_ms,
            "no duration within {timeout_ms} ms: {}",
            video(&current)?
        );
        sleep_ms(100);
        current = cx.probe()?;
    }
    Ok(current)
}

/// Waits until the shown video's reported `time` advances past `before`, returning the newer
/// video snapshot. A single probe right after fast inputs can still read the previous frame's
/// `time-pos` (the synthetic 4 fps video steps in 0.25 s / 0.5 s ticks).
fn wait_for_advance(cx: &mut Cx<'_>, before: &Snap, timeout_ms: u128) -> Check<Snap> {
    let deadline = Instant::now();
    let mut later = video(&cx.probe()?)?;
    while !is_greater(later.f64("time"), before.f64("time"))
        && deadline.elapsed().as_millis() < timeout_ms
    {
        sleep_ms(50);
        later = video(&cx.probe()?)?;
    }
    check!(
        is_greater(later.f64("time"), before.f64("time")),
        "playback advanced: {} then {}",
        before.at("time"),
        later.at("time")
    );
    Ok(later)
}

/// Escape closes the lightbox; a first Escape on the video only takes the focus out
/// of it (ADR 0088).
fn close_lightbox(cx: &mut Cx<'_>) -> Check {
    let mut closed = cx.input("keys", &["Escape"])?;
    if !closed.is_null("lightbox") {
        check_eq!(last(&closed), DIALOG, "the first Escape left the video");
        closed = cx.input("keys", &["Escape"])?;
    }
    check_eq!(closed.at("lightbox"), null, "Escape closes the lightbox");
    Ok(())
}

fn ffprobe(args: &[&str]) -> Check<String> {
    let output = Command::new("ffprobe")
        .args(args)
        .output()
        .map_err(|error| format!("cannot run ffprobe: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Command failed: ffprobe {}\n{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn a_long_video_joins_the_library(cx: &mut Cx<'_>) -> Check {
    let manifest = cx.manifest()?;
    let target = media_file(cx, LONG_VIDEO)?;
    let target_text = target.to_string_lossy().into_owned();
    let seconds = LONG_VIDEO_SECONDS.to_string();
    fixtures::run_ffmpeg(&[
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=64x48:rate=4",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=22050",
        "-t",
        &seconds,
        "-c:v",
        "mpeg4",
        "-q:v",
        "12",
        "-c:a",
        "aac",
        "-b:a",
        "32k",
        "-shortest",
        "-y",
        &target_text,
    ])?;
    let streams = ffprobe(&[
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type",
        "-of",
        "csv=p=0",
        &target_text,
    ])?;
    let mut kinds: Vec<&str> = streams.trim().split('\n').collect();
    kinds.sort_unstable();
    check_eq!(kinds, ["audio", "video"]);
    session_files::touch_media(
        &manifest,
        LONG_VIDEO,
        (BROKEN_MP4_SECONDS - 60) as f64,
        None,
    )?;
    let page = cx.input("click", &["@settings-button"])?;
    if page.str("settings.section") != Some("scan") {
        cx.input("click", &["@settings-nav:scan"])?;
    }
    let rescanned = cx.input("click", &["@button:settings.scan.rescanAll"])?;
    check_eq!(rescanned.at("operation.name"), "rescan");
    check_eq!(rescanned.at("operation.running"), false);
    check_eq!(rescanned.at("operation.errorKey"), null);
    // A scenario holds its animations on their first frame; a restart starts in none and opens
    // the gallery with the newly scanned video already indexed.
    cx.restart(None)?;
    let gallery = cx.probe()?;
    check_eq!(gallery.at("view"), "gallery");
    check_eq!(gallery.at("library.results"), RESULTS);
    check_eq!(gallery.at("gallery.thumbnailsPending"), 0);
    Ok(())
}

fn anim_1_the_gif_advances(cx: &mut Cx<'_>) -> Check {
    let snapshot = cx.probe()?;
    check!(
        snapshot
            .f64("animations")
            .is_some_and(|animations| animations >= 1.0),
        "the GIF tile plays: {}",
        js_json(snapshot.at("animations"))
    );
    let tile = locate(cx, &format!("tile:{GIF_TILE}"))?;
    let first = pixels(cx, tile)?;
    let mut advanced = false;
    let mut attempt = 0;
    while attempt < 6 && !advanced {
        sleep_ms(170 + attempt * 43);
        advanced = first != pixels(cx, tile)?;
        attempt += 1;
    }
    check!(
        advanced,
        "the GIF tile's pixels change on the private display"
    );

    let open = cx.input("click", &[&format!("@tile:{GIF_TILE}")])?;
    check_eq!(open.at("lightbox.kind"), "gif");
    check_eq!(
        open.at("lightbox.media"),
        "ready",
        "the GIF decodes in the lightbox"
    );
    check_eq!(open.at("notices"), []);
    let mut frames: Vec<String> = vec![js_json(open.at("lightbox.frame"))];
    let mut attempt = 0;
    while attempt < 20 && frames.len() < 3 {
        sleep_ms(80);
        let frame = js_json(cx.probe()?.at("lightbox.frame"));
        if !frames.contains(&frame) {
            frames.push(frame);
        }
        attempt += 1;
    }
    check!(
        frames.len() >= 3,
        "the lightbox's GIF advances: frames {}",
        frames.join(",")
    );
    close_lightbox(cx)
}

fn vid_4_rapid_previous_and_next(cx: &mut Cx<'_>) -> Check {
    let open = cx.input("click", &[&format!("@tile:{FIRST_MP4_TILE}")])?;
    check_eq!(open.at("lightbox.fileName"), "control-playable-1.mp4");
    let first = video(&open)?;
    check_eq!(first.at("state"), "playing");
    check_eq!(
        first.at("firstFrame"),
        true,
        "a frame of libmpv is drawn, not the poster"
    );
    check_eq!(
        last(&open),
        "UiModal Lightbox",
        "the dialog has the focus: the arrows navigate"
    );
    // One chord: the second key goes down before the first comes up, so the second MP4 is
    // still opening when the first is asked for again.
    let back = cx.input("keys", &["Right", "Left"])?;
    check_eq!(back.at("lightbox.fileName"), "control-playable-1.mp4");
    check_eq!(back.at("lightbox.index"), FIRST_MP4_TILE);
    check!(
        is_greater(video(&back)?.f64("session"), first.f64("session")),
        "the first MP4 was opened again"
    );
    check_eq!(video(&back)?.at("state"), "playing");
    check_eq!(video(&back)?.at("firstFrame"), true);
    let second = cx.input("keys", &["Right"])?;
    check_eq!(second.at("lightbox.fileName"), "control-playable-2.mp4");
    let settled = cx.input("keys", &["Left", "Right"])?;
    check_eq!(settled.at("lightbox.fileName"), "control-playable-2.mp4");
    check_eq!(settled.at("lightbox.index"), SECOND_MP4_TILE);
    check!(
        is_greater(
            video(&settled)?.f64("session"),
            video(&second)?.f64("session")
        ),
        "the second MP4 was opened again"
    );
    check_eq!(video(&settled)?.at("state"), "playing");
    check_eq!(video(&settled)?.at("firstFrame"), true);
    check_eq!(
        settled.at("notices"),
        [],
        "no media error and no failed control"
    );
    close_lightbox(cx)
}

fn vid_2_the_controls_keep_the_session(cx: &mut Cx<'_>) -> Check {
    let clicked = cx.input("click", &[&format!("@tile:{FIRST_MP4_TILE}")])?;
    let open = with_duration(cx, clicked, 10_000)?;
    let session = video(&open)?.at("session").clone();
    check_eq!(video(&open)?.at("state"), "playing");
    let picture = picture_point(cx, "lightbox.videoControls.pause")?;
    // A click on the picture flips the pause and gives the focus to the player (ADR 0088),
    // where Space flips it too.
    let paused = cx.input("click", &[&picture[0], &picture[1]])?;
    check_eq!(video(&paused)?.at("state"), "paused");
    check_eq!(last(&paused), PLAYER);
    let space = cx.input("keys", &["space"])?;
    check_eq!(video(&space)?.at("state"), "playing");
    let again = cx.input("click", &[&picture[0], &picture[1]])?;
    check_eq!(video(&again)?.at("state"), "paused");
    // The arrows of the player, focused by the click, seek by five seconds, within the video.
    check_eq!(last(&again), PLAYER);
    cx.input("keys", &["Left"])?;
    let start = video(&cx.input("keys", &["Left"])?)?;
    check_close!(start.at("time"), 0, 0.15, "two seeks back reach the start");
    let ahead = video(&cx.input("keys", &["Right"])?)?;
    check_close!(
        ahead.at("time"),
        SEEK_STEP,
        0.15,
        "Right seeks five seconds"
    );
    check_eq!(ahead.at("state"), "paused", "a seek keeps the pause");
    let end = video(&cx.input("keys", &["Right"])?)?;
    check_close!(end.at("time"), CONTROL_VIDEO_SECONDS, 0.15, "the end");
    let back = video(&cx.input("keys", &["Left"])?)?;
    check_close!(
        back.at("time"),
        CONTROL_VIDEO_SECONDS - SEEK_STEP,
        0.15,
        "Left seeks five seconds back"
    );
    // Mute, then the volume slider beside it (PageDown is a tenth), which unmutes; mute again.
    let muted = cx.input("click", &["@button:lightbox.videoControls.mute"])?;
    check_eq!(video(&muted)?.at("muted"), true);
    check_eq!(
        last(&muted),
        PLAYER,
        "a press on the bar gives the focus to the player"
    );
    // The volume slider is the second slider in the Tab order, after the seek bar.
    tab_to(cx, "UiSlider", 2, 30)?;
    let mut lowered = None;
    for _ in 0..6 {
        lowered = Some(cx.input("keys", &["Next"])?);
    }
    let lowered = lowered.ok_or("no key was pressed")?;
    check_close!(video(&lowered)?.at("volume"), 0.4, 0.001, "six pages down");
    check_eq!(
        video(&lowered)?.at("muted"),
        false,
        "a volume above zero unmutes"
    );
    let remuted = video(&cx.input("click", &["@button:lightbox.videoControls.mute"])?)?;
    check_eq!(
        [remuted.at("muted"), remuted.at("volume")],
        [true, 0.4],
        "mute keeps the level"
    );
    // The speed menu opens on the entry of the rate that plays; two Tabs reach 1.5x.
    let menu = cx.input("click", &["@button:lightbox.videoControls.playbackRate"])?;
    check_eq!(video(&menu)?.at("speedMenu"), true);
    cx.input("keys", &["Tab"])?;
    cx.input("keys", &["Tab"])?;
    let rated = cx.input("keys", &["Return"])?;
    check_eq!(video(&rated)?.at("rate"), 1.5);
    check_eq!(video(&rated)?.at("speedMenu"), false);
    check_eq!(video(&rated)?.at("state"), "paused");
    // f and Escape: fullscreen in and out on the same paused session.
    let full = video(&cx.input("keys", &["f"])?)?;
    check_eq!(
        [full.at("fullscreen"), full.at("session"), full.at("state")],
        [true, (session), "paused"]
    );
    let windowed = cx.input("keys", &["Escape"])?;
    let windowed_video = video(&windowed)?;
    check_eq!(
        [
            windowed_video.at("fullscreen"),
            windowed_video.at("session"),
            windowed_video.at("state")
        ],
        [false, (session), "paused"]
    );
    check_eq!(
        windowed.at("dialogs"),
        ["lightbox"],
        "Escape left fullscreen, not the lightbox"
    );
    close_lightbox(cx)?;
    // Again, from the dialog's focus: fullscreen, then the next result ends fullscreen and
    // plays the next MP4 with the same mute, volume and speed.
    let reopened = cx.input("click", &[&format!("@tile:{FIRST_MP4_TILE}")])?;
    let reopened_video = video(&reopened)?;
    check_eq!(
        [
            reopened_video.at("muted"),
            reopened_video.at("volume"),
            reopened_video.at("rate")
        ],
        [true, 0.4, 1.5],
        "the settings carry over to the next file"
    );
    check_eq!(
        reopened_video.at("state"),
        "playing",
        "each video plays from its start"
    );
    let full_again = video(&cx.input("keys", &["f"])?)?;
    check_eq!(full_again.at("fullscreen"), true);
    let next = cx.input("keys", &["Right"])?;
    check_eq!(next.at("lightbox.fileName"), "control-playable-2.mp4");
    let next_video = video(&next)?;
    check!(
        is_greater(next_video.f64("session"), full_again.f64("session")),
        "the next video is a session of its own"
    );
    check_eq!(
        [
            next_video.at("state"),
            next_video.at("fullscreen"),
            next_video.at("muted"),
            next_video.at("volume"),
            next_video.at("rate")
        ],
        ["playing", false, true, 0.4, 1.5]
    );
    check_eq!(next.at("window.width"), 1440, "the window is back");
    close_lightbox(cx)
}

fn vid_3_probes_and_inputs_stay_answered(cx: &mut Cx<'_>) -> Check {
    let clicked = cx.input("click", &[&format!("@tile:{LONG_VIDEO_TILE}")])?;
    let open = with_duration(cx, clicked, 10_000)?;
    check_eq!(open.at("lightbox.fileName"), LONG_VIDEO);
    let started = video(&open)?;
    check_eq!(started.at("state"), "playing");
    check_close!(
        started.at("duration"),
        LONG_VIDEO_SECONDS,
        0.5,
        "the duration"
    );
    let mut latencies: Vec<u128> = Vec::new();
    for _ in 0..10 {
        let sent = Instant::now();
        cx.cmd("probe", &[])?;
        latencies.push(sent.elapsed().as_millis());
    }
    check!(
        latencies.iter().max().copied().unwrap_or(0) <= PROBE_BOUND_MS,
        "a probe stalled during playback: {} ms",
        join(&latencies)
    );
    // The mute button twice (the earlier step left the player muted: mute carries over).
    let mut keys = [
        "lightbox.videoControls.mute",
        "lightbox.videoControls.unmute",
    ];
    let was_muted = started.bool("muted") == Some(true);
    if was_muted {
        keys.reverse();
    }
    let mut input_ms: Vec<u128> = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        let sent = Instant::now();
        let toggled = cx.input("click", &[&format!("@button:{key}")])?;
        input_ms.push(sent.elapsed().as_millis());
        let expected = if index == 0 { !was_muted } else { was_muted };
        check_eq!(video(&toggled)?.at("muted"), expected);
    }
    check!(
        input_ms.iter().max().copied().unwrap_or(0) <= INPUT_BOUND_MS,
        "an input stalled during playback: {} ms",
        join(&input_ms)
    );
    let now = wait_for_advance(cx, &started, 2_000)?;
    check_eq!(now.at("state"), "playing", "the video plays on");
    check_eq!(now.at("session"), (started.at("session")));
    close_lightbox(cx)
}

fn join(values: &[u128]) -> String {
    values
        .iter()
        .map(u128::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn vid_17_a_corrupt_mp4_shows_the_error(cx: &mut Cx<'_>) -> Check {
    let manifest = cx.manifest()?;
    session_files::copy_media(&manifest, BROKEN_MP4_NAME, STASH, true, None)?;
    let corrupted = (|| -> Check {
        session_files::corrupt_media(
            &manifest,
            BROKEN_MP4_NAME,
            Corruption {
                length: 1 << 30,
                ..Corruption::default()
            },
            None,
        )?;
        let failed = cx.input("click", &[&format!("@tile:{BROKEN_MP4_TILE}")])?;
        check_eq!(failed.at("lightbox.fileName"), BROKEN_MP4_NAME);
        check_eq!(
            video(&failed)?.at("state"),
            "error",
            "libmpv cannot read it"
        );
        check_eq!(video(&failed)?.at("firstFrame"), false);
        cx.locate("button:gallery.retry")?;
        Ok(())
    })();
    // `finally`: the copy comes back whatever happened.
    let restored = session_files::copy_media(&manifest, STASH, BROKEN_MP4_NAME, true, None);
    corrupted?;
    restored?;
    let retried = cx.input("click", &["@button:gallery.retry"])?;
    check_eq!(
        retried.at("dialogs"),
        ["lightbox"],
        "Retry does not reopen the dialog"
    );
    check_eq!(retried.at("lightbox.fileName"), BROKEN_MP4_NAME);
    let playing = video(&retried)?;
    check_eq!(playing.at("state"), "playing");
    check_eq!(playing.at("firstFrame"), true);
    wait_for_advance(cx, &playing, 2_000)?;
    close_lightbox(cx)
}
