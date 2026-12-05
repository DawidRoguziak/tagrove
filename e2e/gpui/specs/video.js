import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { BROKEN_MP4_NAME, BROKEN_MP4_SECONDS } from "../seed.js";
import { copyMedia, corruptMedia, mediaPath, touchMedia } from "../session-files.js";

// The video tier of `bun run test:e2e:gpui`: the real libmpv (ADR 0057) and the real animated
// picture decoder (ADR 0058) in the real window, checked against the application's snapshot
// (plan e2e-coverage, removed, in git history: VID-2, VID-3, VID-4, VID-17, ANIM-1; ported from the Tauri specs
// app.workflows, video-speed and gallery.performance of commit 9129d85). Runs only when libmpv
// is found. Every file it writes or corrupts lies in the session's scratch root.

const execFileAsync = promisify(execFile);

// The `broken` seed in gallery order: the control seed (GIF, four PNGs, two MP4s of eight
// seconds), the PNG that is not a picture and the MP4 a step corrupts; the spec adds a video of
// sixty seconds with an audio track, older than all of them, so it is the last tile.
export const GIF_TILE = 0;
export const FIRST_MP4_TILE = 5;
export const SECOND_MP4_TILE = 6;
export const BROKEN_MP4_TILE = 8;
export const LONG_VIDEO = "long-audio.mp4";
export const LONG_VIDEO_TILE = 9;
export const LONG_VIDEO_SECONDS = 60;
export const RESULTS = 10;
// The MP4s of the control seed last eight seconds; the player seeks by five.
const CONTROL_VIDEO_SECONDS = 8;
const SEEK_STEP = 5;
// A probe answered while the video plays (the Tauri spec's IPC bound).
const PROBE_BOUND_MS = 2000;
// An input answered once the application is idle again; a tooltip delay is part of it.
const INPUT_BOUND_MS = 5000;
const STASH = "../stash/broken-later.mp4";

const at = ({ x, y }) => [String(x), String(y)];
const close = (actual, expected, what, margin = 0.15) =>
  assert.ok(Math.abs(actual - expected) <= margin, `${what}: ${actual}, expected ${expected}`);
const video = (snapshot) => {
  assert.ok(snapshot.lightbox?.video, `a video is shown: ${JSON.stringify(snapshot.lightbox)}`);
  return snapshot.lightbox.video;
};
const last = (snapshot) => snapshot.focus.at(-1);
// The key context of the lightbox's dialog: where a pointer press on the video leaves the focus.
const DIALOG = "UiModal Lightbox";

// Tab until the focus is in `context` for the `nth` time; the snapshot then.
async function tabTo(command, context, nth = 1, max = 30) {
  let seen = 0;
  for (let step = 0; step < max; step++) {
    const snapshot = (await command("keys", "Tab")).snapshot;
    if (last(snapshot) === context && ++seen === nth) return snapshot;
  }
  assert.fail(`Tab did not reach ${context} #${nth} within ${max} steps`);
}
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// A point on the picture of the video: above the middle of its control bar, which lies over the
// bottom of the video's rectangle from its play button to its fullscreen button.
async function picturePoint(command, playKey) {
  const play = await command("locate", `button:${playKey}`);
  const fullscreen = await command("locate", "button:lightbox.fullscreen");
  return {
    x: Math.round((play.bounds.x + fullscreen.bounds.x + fullscreen.bounds.width) / 2),
    y: Math.round(play.bounds.y - 160)
  };
}

// The pixels of a window rectangle in a capture of the display, as raw RGBA.
async function pixels(command, { x, y, width, height }) {
  const shot = await command("screenshot");
  const crop = `${Math.round(width)}x${Math.round(height)}+${Math.round(x)}+${Math.round(y)}`;
  const { stdout } = await execFileAsync(
    "magick",
    [shot.file, "-crop", crop, "-depth", "8", "rgba:-"],
    {
      encoding: "buffer",
      maxBuffer: 16 * 1024 * 1024
    }
  );
  return stdout;
}

// The snapshot once the shown video's duration is known: libmpv reports it a little after
// the first frame, and the idle rule waits for that frame only. A seek waits for the duration.
async function withDuration(command, snapshot, timeoutMs = 10_000) {
  const deadline = Date.now() + timeoutMs;
  let current = snapshot;
  while (!(video(current).duration > 0)) {
    assert.ok(
      Date.now() < deadline,
      `no duration within ${timeoutMs} ms: ${JSON.stringify(video(current))}`
    );
    await sleep(100);
    current = (await command("probe")).snapshot;
  }
  return current;
}

async function closeLightbox(command) {
  const closed = (await command("keys", "Escape")).snapshot;
  assert.equal(closed.lightbox, null, "Escape closes the lightbox");
}

export const VIDEO_STEPS = Object.freeze([
  {
    name: "a sixty-second video with an audio track joins the library and animations play after a restart",
    async run(command, context) {
      const manifest = await context.manifest();
      const target = mediaPath(manifest, LONG_VIDEO);
      await execFileAsync(process.env.FFMPEG_PATH ?? "ffmpeg", [
        ...["-hide_banner", "-loglevel", "error"],
        ...["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=24"],
        ...["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"],
        ...["-t", String(LONG_VIDEO_SECONDS), "-c:v", "mpeg4", "-q:v", "8"],
        ...["-c:a", "aac", "-b:a", "64k", "-shortest", "-y", target]
      ]);
      const { stdout } = await execFileAsync("ffprobe", [
        ...["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", target]
      ]);
      assert.deepEqual(stdout.trim().split("\n").sort(), ["audio", "video"]);
      await touchMedia(manifest, LONG_VIDEO, BROKEN_MP4_SECONDS - 60);
      // A scenario holds its animations on their first frame; a restart starts in none.
      await context.restart();
      await command("click", "@settings-button");
      await command("click", "@settings-nav:scan");
      const rescanned = (await command("click", "@button:settings.scan.rescanAll")).snapshot;
      assert.equal(rescanned.operation?.name, "rescan");
      assert.equal(rescanned.operation.running, false);
      assert.equal(rescanned.operation.errorKey, null);
      const gallery = (await command("keys", "Escape")).snapshot;
      assert.equal(gallery.view, "gallery");
      assert.equal(gallery.library.results, RESULTS);
      assert.equal(gallery.gallery.thumbnailsPending, 0);
    }
  },
  {
    name: "ANIM-1: the GIF tile and the lightbox's GIF advance their frames",
    async run(command) {
      const { snapshot } = await command("probe");
      assert.ok(snapshot.animations >= 1, `the GIF tile plays: ${snapshot.animations}`);
      const tile = (await command("locate", `tile:${GIF_TILE}`)).bounds;
      const first = await pixels(command, tile);
      let advanced = false;
      for (let attempt = 0; attempt < 6 && !advanced; attempt++) {
        await sleep(170 + attempt * 43);
        advanced = !first.equals(await pixels(command, tile));
      }
      assert.ok(advanced, "the GIF tile's pixels change on the private display");

      const open = (await command("click", `@tile:${GIF_TILE}`)).snapshot;
      assert.equal(open.lightbox?.kind, "gif");
      assert.equal(open.lightbox.media, "ready", "the GIF decodes in the lightbox");
      assert.deepEqual(open.notices, []);
      const frames = new Set([open.lightbox.frame]);
      for (let attempt = 0; attempt < 10 && frames.size < 3; attempt++) {
        await sleep(150);
        frames.add((await command("probe")).snapshot.lightbox?.frame);
      }
      assert.ok(frames.size >= 3, `the lightbox's GIF advances: frames ${[...frames]}`);
      await closeLightbox(command);
    }
  },
  {
    name: "VID-4: rapid previous and next between the MP4s settle on the last target",
    async run(command) {
      const open = (await command("click", `@tile:${FIRST_MP4_TILE}`)).snapshot;
      assert.equal(open.lightbox?.fileName, "control-playable-1.mp4");
      const first = video(open);
      assert.equal(first.state, "playing");
      assert.equal(first.firstFrame, true, "a frame of libmpv is drawn, not the poster");
      assert.equal(last(open), "UiModal Lightbox", "the dialog has the focus: the arrows navigate");
      // One chord: the second key goes down before the first comes up, so the second MP4 is
      // still opening when the first is asked for again.
      const back = (await command("keys", "Right", "Left")).snapshot;
      assert.equal(back.lightbox.fileName, "control-playable-1.mp4");
      assert.equal(back.lightbox.index, FIRST_MP4_TILE);
      assert.ok(video(back).session > first.session, "the first MP4 was opened again");
      assert.equal(video(back).state, "playing");
      assert.equal(video(back).firstFrame, true);
      const second = (await command("keys", "Right")).snapshot;
      assert.equal(second.lightbox.fileName, "control-playable-2.mp4");
      const settled = (await command("keys", "Left", "Right")).snapshot;
      assert.equal(settled.lightbox.fileName, "control-playable-2.mp4");
      assert.equal(settled.lightbox.index, SECOND_MP4_TILE);
      assert.ok(video(settled).session > video(second).session);
      assert.equal(video(settled).state, "playing");
      assert.equal(video(settled).firstFrame, true);
      assert.deepEqual(settled.notices, [], "no media error and no failed control");
      await closeLightbox(command);
    }
  },
  {
    name: "VID-2: pause, seek, mute, volume, speed and fullscreen keep the session; the next video keeps the settings",
    async run(command) {
      const open = await withDuration(
        command,
        (await command("click", `@tile:${FIRST_MP4_TILE}`)).snapshot
      );
      const session = video(open).session;
      assert.equal(video(open).state, "playing");
      const picture = at(await picturePoint(command, "lightbox.videoControls.pause"));
      // A click on the picture flips the pause and leaves the focus to the dialog (ADR 0069),
      // where Space flips it too.
      const paused = (await command("click", ...picture)).snapshot;
      assert.equal(video(paused).state, "paused");
      assert.equal(last(paused), DIALOG);
      assert.equal(video((await command("keys", "space")).snapshot).state, "playing");
      assert.equal(video((await command("click", ...picture)).snapshot).state, "paused");
      // The arrows of the player, focused by Tab, seek by five seconds, within the video.
      await tabTo(command, "VideoPlayer");
      await command("keys", "Left");
      const start = video((await command("keys", "Left")).snapshot);
      close(start.time, 0, "two seeks back reach the start");
      const ahead = video((await command("keys", "Right")).snapshot);
      close(ahead.time, SEEK_STEP, "Right seeks five seconds");
      assert.equal(ahead.state, "paused", "a seek keeps the pause");
      close(
        video((await command("keys", "Right")).snapshot).time,
        CONTROL_VIDEO_SECONDS,
        "the end"
      );
      const back = video((await command("keys", "Left")).snapshot);
      close(back.time, CONTROL_VIDEO_SECONDS - SEEK_STEP, "Left seeks five seconds back");
      // Mute, then the volume slider beside it (PageDown is a tenth), which unmutes; mute again.
      const muted = (await command("click", "@button:lightbox.videoControls.mute")).snapshot;
      assert.equal(video(muted).muted, true);
      assert.equal(last(muted), DIALOG, "a press on the bar leaves the focus to the dialog");
      // The volume slider is the second slider in the Tab order, after the seek bar.
      await tabTo(command, "UiSlider", 2);
      let lowered;
      for (let step = 0; step < 6; step++) lowered = (await command("keys", "Next")).snapshot;
      close(video(lowered).volume, 0.4, "six pages down", 0.001);
      assert.equal(video(lowered).muted, false, "a volume above zero unmutes");
      const remuted = video(
        (await command("click", "@button:lightbox.videoControls.mute")).snapshot
      );
      assert.deepEqual([remuted.muted, remuted.volume], [true, 0.4], "mute keeps the level");
      // The speed menu opens on the entry of the rate that plays; two Tabs reach 1.5x.
      const menu = (await command("click", "@button:lightbox.videoControls.playbackRate")).snapshot;
      assert.equal(video(menu).speedMenu, true);
      await command("keys", "Tab");
      await command("keys", "Tab");
      const rated = (await command("keys", "Return")).snapshot;
      assert.equal(video(rated).rate, 1.5);
      assert.equal(video(rated).speedMenu, false);
      assert.equal(video(rated).state, "paused");
      // f and Escape: fullscreen in and out on the same paused session.
      const full = video((await command("keys", "f")).snapshot);
      assert.deepEqual([full.fullscreen, full.session, full.state], [true, session, "paused"]);
      const windowed = (await command("keys", "Escape")).snapshot;
      assert.deepEqual(
        [video(windowed).fullscreen, video(windowed).session, video(windowed).state],
        [false, session, "paused"]
      );
      assert.deepEqual(windowed.dialogs, ["lightbox"], "Escape left fullscreen, not the lightbox");
      await closeLightbox(command);
      // Again, from the dialog's focus: fullscreen, then the next result ends fullscreen and
      // plays the next MP4 with the same mute, volume and speed.
      const reopened = (await command("click", `@tile:${FIRST_MP4_TILE}`)).snapshot;
      assert.deepEqual(
        [video(reopened).muted, video(reopened).volume, video(reopened).rate],
        [true, 0.4, 1.5],
        "the settings carry over to the next file"
      );
      assert.equal(video(reopened).state, "playing", "each video plays from its start");
      const fullAgain = video((await command("keys", "f")).snapshot);
      assert.equal(fullAgain.fullscreen, true);
      const next = (await command("keys", "Right")).snapshot;
      assert.equal(next.lightbox.fileName, "control-playable-2.mp4");
      const nextVideo = video(next);
      assert.ok(nextVideo.session > fullAgain.session, "the next video is a session of its own");
      assert.deepEqual(
        [nextVideo.state, nextVideo.fullscreen, nextVideo.muted, nextVideo.volume, nextVideo.rate],
        ["playing", false, true, 0.4, 1.5]
      );
      assert.equal(next.window.width, 1440, "the window is back");
      await closeLightbox(command);
    }
  },
  {
    name: "VID-3: probes and inputs stay answered while a sixty-second video with audio plays",
    async run(command) {
      const open = await withDuration(
        command,
        (await command("click", `@tile:${LONG_VIDEO_TILE}`)).snapshot
      );
      assert.equal(open.lightbox?.fileName, LONG_VIDEO);
      const started = video(open);
      assert.equal(started.state, "playing");
      close(started.duration, LONG_VIDEO_SECONDS, "the duration", 0.5);
      const latencies = [];
      for (let attempt = 0; attempt < 10; attempt++) {
        const sent = Date.now();
        await command("probe");
        latencies.push(Date.now() - sent);
      }
      assert.ok(
        Math.max(...latencies) <= PROBE_BOUND_MS,
        `a probe stalled during playback: ${latencies.join(", ")} ms`
      );
      // The mute button twice (the earlier step left the player muted: mute carries over).
      const keys = ["lightbox.videoControls.mute", "lightbox.videoControls.unmute"];
      if (started.muted) keys.reverse();
      const inputMs = [];
      for (const [index, key] of keys.entries()) {
        const sent = Date.now();
        const toggled = (await command("click", `@button:${key}`)).snapshot;
        inputMs.push(Date.now() - sent);
        assert.equal(video(toggled).muted, index === 0 ? !started.muted : started.muted);
      }
      assert.ok(
        Math.max(...inputMs) <= INPUT_BOUND_MS,
        `an input stalled during playback: ${inputMs.join(", ")} ms`
      );
      const now = video((await command("probe")).snapshot);
      assert.ok(now.time > started.time, `playback advanced: ${started.time} then ${now.time}`);
      assert.equal(now.state, "playing", "the video plays on");
      assert.equal(now.session, started.session);
      await closeLightbox(command);
    }
  },
  {
    name: "VID-17: a corrupt MP4 shows the error, and once restored Retry plays it",
    async run(command, context) {
      const manifest = await context.manifest();
      await copyMedia(manifest, BROKEN_MP4_NAME, STASH, { overwrite: true });
      try {
        await corruptMedia(manifest, BROKEN_MP4_NAME, { length: 1 << 30 });
        const failed = (await command("click", `@tile:${BROKEN_MP4_TILE}`)).snapshot;
        assert.equal(failed.lightbox?.fileName, BROKEN_MP4_NAME);
        assert.equal(video(failed).state, "error", "libmpv cannot read it");
        assert.equal(video(failed).firstFrame, false);
        await command("locate", "button:gallery.retry");
      } finally {
        await copyMedia(manifest, STASH, BROKEN_MP4_NAME, { overwrite: true });
      }
      const retried = (await command("click", "@button:gallery.retry")).snapshot;
      assert.deepEqual(retried.dialogs, ["lightbox"], "Retry does not reopen the dialog");
      assert.equal(retried.lightbox.fileName, BROKEN_MP4_NAME);
      const playing = video(retried);
      assert.equal(playing.state, "playing");
      assert.equal(playing.firstFrame, true);
      await sleep(400);
      const later = video((await command("probe")).snapshot);
      assert.ok(later.time > playing.time, `playback advanced: ${playing.time} then ${later.time}`);
      await closeLightbox(command);
    }
  }
]);

export const name = "video";
export const tier = "video";
export const scenario = "broken";
export const steps = VIDEO_STEPS;
