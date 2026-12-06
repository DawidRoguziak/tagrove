import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { findLibmpv } from "../gpui-e2e-support.js";
import { frameStats, parseFrameLog, percentile } from "../measure-support.js";
import { LARGE_SEED_MAX } from "../seed.js";
import { thumbnailFileCount } from "../session-files.js";

const projectRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

// The scale tier of `bun run test:e2e:gpui` (plan e2e-coverage, removed, in git history, WP-9): a soak of the real
// video player and measurements on a large generated library, through the real window. It runs
// only with MEDIATAGGER_E2E_SCALE=1; a run of this tier alone is a measurement session (the
// release build and a frame log, sessionStartArguments of gpui-e2e-support.js).
//
// Results are observational (decision 4 of the plan): every measurement is written to
// artifacts/gpui-e2e/scale/<run>/<case>.json and fails nothing, except the PERF-1 gate of
// 200 ms, which applies only with MEDIATAGGER_E2E_PERF_STRICT=1. What the steps assert is that
// the application did what was asked (counts, positions, a played video), not how fast.

export const FILES_VARIABLE = "MEDIATAGGER_E2E_SCALE_FILES";
export const STRICT_VARIABLE = "MEDIATAGGER_E2E_PERF_STRICT";
export const DEFAULT_FILES = 100_000;
// The large seed lies one second a file back from 2020-01-01T12:30:00Z, so from 45,001 files
// on it spans two months and the gallery draws its timeline rail, which the deep jumps press.
export const MIN_FILES = 50_000;
// PERF-1: a Shift-click that spans this many positions (the most that become IDs).
export const RANGE = 10_000;
export const SHIFT_CLICK_LIMIT_MS = 200;
// VID-18: rate changes and reopenings of the soak.
export const SOAK_CYCLES = 30;
// The rates of the speed menu, in its order (PLAYBACK_RATES of the client).
export const RATES = Object.freeze([0.5, 0.75, 1, 1.25, 1.5, 2]);
// PERF-4: the stops of the route, as shares of the rail's height; none is a stop of PERF-7.
export const ROUTE_FRACTIONS = Object.freeze([0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.35, 0.4]);
// PERF-6: wheel turns of a fling, alternately down and up.
export const FLINGS = Object.freeze([50, -50, 50, -50, 50, -50]);
// PERF-7: where the rail is pressed on an unseen part of the library, as a share of its height.
export const DEEP_FRACTIONS = Object.freeze([0.6, 0.75, 0.9]);
// Where the wheel turns: the middle of the gallery's tiles.
const WHEEL_POINT = Object.freeze(["720", "520"]);
const POLL_MS = 1000;
const INDEX_TIMEOUT_MS = 30 * 60_000;

export function scaleFiles(env = process.env) {
  const text = env[FILES_VARIABLE];
  if (text === undefined || text === "") return DEFAULT_FILES;
  const count = Number(text);
  if (!/^\d+$/.test(text) || count < MIN_FILES || count > LARGE_SEED_MAX)
    throw new Error(
      `${FILES_VARIABLE} is a whole number from ${MIN_FILES} to ${LARGE_SEED_MAX}, not ${JSON.stringify(text)}`
    );
  return count;
}

export const strict = (env = process.env) => env[STRICT_VARIABLE] === "1";

// What the steps share: the run's results folder, the library and the grid's measures.
const run = { directory: null, files: null, geometry: null };

function resultsDirectory() {
  run.directory ??= path.join(
    projectRoot,
    "artifacts",
    "gpui-e2e",
    "scale",
    new Date().toISOString().replace(/[:.]/g, "-")
  );
  return run.directory;
}

async function record(name, value) {
  const directory = resultsDirectory();
  await fs.mkdir(directory, { recursive: true });
  const file = path.join(directory, `${name}.json`);
  await fs.writeFile(
    file,
    `${JSON.stringify({ case: name, files: run.files, ...value }, null, 2)}
`
  );
  console.log(`# scale: ${name} -> ${path.relative(projectRoot, file)}`);
}

const snap = async (command) => (await command("probe")).snapshot;

// One command and the time the round trip took in this process, besides the controller's
// waitedMs (input sent until the application was idle again).
async function timed(command, ...args) {
  const started = performance.now();
  const value = await command(...args);
  return { value, ms: Math.round(performance.now() - started) };
}

// Polls the snapshot until `ready(snapshot)` holds; for work longer than one wait may last.
async function until(command, what, ready, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const snapshot = await snap(command);
    if (ready(snapshot)) return snapshot;
    if (Date.now() >= deadline)
      throw new Error(
        `${what} did not happen within ${timeoutMs} ms; operation ${JSON.stringify(snapshot.operation)}, library ${JSON.stringify(snapshot.library)}`
      );
    await new Promise((resolve) => setTimeout(resolve, POLL_MS));
  }
}

const spread = (values) => {
  const sorted = values.filter((value) => Number.isFinite(value)).sort((a, b) => a - b);
  if (!sorted.length) return null;
  return {
    n: sorted.length,
    mean: Math.round(sorted.reduce((sum, value) => sum + value, 0) / sorted.length),
    p50: percentile(sorted, 50),
    p95: percentile(sorted, 95),
    max: sorted.at(-1)
  };
};

// The frames the window drew between two snapshots, from the session's frame log; null in a
// session without one (a run that mixes tiers).
async function framesBetween(context, after, upTo) {
  const log = (await context.manifest()).launch?.frameLog;
  if (!log) return null;
  return frameStats(parseFrameLog(await fs.readFile(log, "utf8")), { after, upTo });
}

const locate = async (command, name) => (await command("locate", name)).bounds;
const tryLocate = (command, name) => locate(command, name).catch(() => null);

// The grid's measures at the top of the library: columns, the distance of two rows, where the
// first row lies when nothing is scrolled, and how far one step of the wheel scrolls.
async function measureGrid(command) {
  const top = await snap(command);
  const first = await locate(command, "tile:0");
  let columns = 1;
  for (; columns < 64; columns++) {
    const next = await locate(command, `tile:${columns}`);
    if (Math.abs(next.y - first.y) > 1) break;
  }
  const below = await locate(command, `tile:${columns}`);
  const stride = below.y - first.y;
  assert.ok(stride > 0, `rows lie apart: ${stride}`);
  const turned = (await command("wheel", ...WHEEL_POINT, "3")).snapshot.gallery.scrollTop;
  const stepPx = (turned - top.gallery.scrollTop) / 3;
  assert.ok(stepPx > 0, `the wheel scrolls the gallery: ${stepPx} px a step`);
  await command("wheel", ...WHEEL_POINT, "-3");
  return {
    columns,
    stride,
    tileHeight: first.height,
    firstRowY: first.y + top.gallery.scrollTop,
    stepPx
  };
}

// The first result index whose row is drawn whole at the top of the viewport.
const firstWholeIndex = (geometry, scrollTop) =>
  Math.ceil(scrollTop / geometry.stride - 1e-6) * geometry.columns;

// A press on the timeline rail at a share of its height: the gallery jumps to the result at
// that share (index_at_fraction of the client). Returns the command's value and round trip.
async function railJump(command, fraction) {
  const rail = await locate(command, "timeline-rail");
  const y = Math.min(
    rail.y + rail.height - 1,
    Math.max(rail.y + 1, rail.y + fraction * rail.height)
  );
  return timed(
    command,
    "click",
    String(Math.round(rail.x + rail.width / 2)),
    String(Math.round(y))
  );
}

// Back to the first result: a press at the rail's top and Home, which the rail has the focus
// for after the press (the timeline's first month starts at the first result), then the wheel.
async function railTop(command) {
  await railJump(command, 0);
  await command("keys", "Home");
  // Home lands on the first month's row; the wheel takes the rest of the way to the top.
  const top = (await command("wheel", ...WHEEL_POINT, "-10")).snapshot;
  assert.equal(top.gallery.scrollTop, 0, "the gallery is back at its first result");
  return top;
}

// Scrolls with the wheel until the row of `index` is the second whole row of the viewport (or
// as close as the end of the library lets it), then requires its tile drawn whole.
async function bringIntoView(command, geometry, index) {
  const row = Math.floor(index / geometry.columns);
  for (let round = 0; round < 60; round++) {
    const { gallery } = await snap(command);
    const wanted = Math.min(gallery.maxScroll, Math.max(0, (row - 1) * geometry.stride));
    const delta = wanted - gallery.scrollTop;
    if (Math.abs(delta) < geometry.stride / 2) break;
    const steps =
      Math.max(-50, Math.min(50, Math.round(delta / geometry.stepPx))) || Math.sign(delta);
    await command("wheel", ...WHEEL_POINT, String(steps));
  }
  const tile = await tryLocate(command, `tile:${index}`);
  assert.ok(
    tile && Math.abs(tile.height - geometry.tileHeight) < 1,
    `tile ${index} is drawn whole: ${JSON.stringify(tile)}`
  );
  return tile;
}

// An input that starts work longer than an input's idle wait (20 s): the input is sent, and
// a reply that the application was not idle in time is expected, not a failure.
async function startLongWork(command, ...args) {
  try {
    return { idle: true, value: await command(...args) };
  } catch (error) {
    if (!/not idle/.test(String(error.message))) throw error;
    return { idle: false, error: String(error.message).split("\n")[0] };
  }
}

// The two MP4s of the control seed (gallery-default), in gallery order.
export const SOAK_TILES = Object.freeze([5, 6]);

const shownVideo = (snapshot) => {
  assert.ok(snapshot.lightbox?.video, `a video is shown: ${JSON.stringify(snapshot.lightbox)}`);
  return snapshot.lightbox.video;
};

// Waits until the shown video plays a session whose first frame is drawn and its clock runs.
async function playing(command, opened) {
  let snapshot = opened;
  const deadline = Date.now() + 15_000;
  while (
    !(shownVideo(snapshot).state === "playing" && shownVideo(snapshot).firstFrame) &&
    Date.now() < deadline
  ) {
    await new Promise((resolve) => setTimeout(resolve, 100));
    snapshot = await snap(command);
  }
  assert.equal(shownVideo(snapshot).state, "playing", "the video plays");
  assert.equal(shownVideo(snapshot).firstFrame, true, "a frame of libmpv is drawn, not the poster");
  return snapshot;
}

// The window draws new frames of the video and its clock moves on.
async function advancing(command, before) {
  await new Promise((resolve) => setTimeout(resolve, 400));
  const after = await snap(command);
  const [earlier, later] = [shownVideo(before), shownVideo(after)];
  assert.equal(later.session, earlier.session);
  assert.ok(after.frames > before.frames, `frames advance: ${before.frames} -> ${after.frames}`);
  assert.ok(
    later.time > earlier.time || later.time < earlier.time - 1,
    `the clock moves: ${earlier.time} -> ${later.time}`
  );
  return { framesDrawn: after.frames - before.frames, from: earlier.time, to: later.time };
}

const vid18 = {
  name: "VID-18: thirty rate changes and reopenings keep the video's frames advancing",
  async run(command) {
    if (!(await findLibmpv())) {
      console.log("# skipped: scale: VID-18 needs libmpv, which was not found");
      await record("vid-18", { skipped: "libmpv was not found" });
      return;
    }
    await command("scenario", "gallery-default");
    const cycles = [];
    let rate = 1;
    let session = null;
    for (let cycle = 0; cycle < SOAK_CYCLES; cycle++) {
      const tile = SOAK_TILES[Math.floor(cycle / 2) % SOAK_TILES.length];
      const started = performance.now();
      const opened = await playing(command, (await command("click", `@tile:${tile}`)).snapshot);
      const openMs = Math.round(performance.now() - started);
      const current = shownVideo(opened);
      assert.ok(session === null || current.session > session, "every opening is a new session");
      assert.equal(current.rate, rate, "the rate carries over to the next opening");
      session = current.session;
      // The speed menu opens on the entry of the rate that plays; Tab and Shift+Tab move
      // through its entries in the order of RATES.
      const wanted = RATES[cycle % RATES.length];
      const menu = (await command("click", "@button:lightbox.videoControls.playbackRate")).snapshot;
      assert.equal(shownVideo(menu).speedMenu, true);
      const moves = RATES.indexOf(wanted) - RATES.indexOf(rate);
      for (let move = 0; move < Math.abs(moves); move++)
        await command("keys", ...(moves > 0 ? ["Tab"] : ["Shift", "Tab"]));
      const rated = (await command("keys", "Return")).snapshot;
      assert.deepEqual(
        [shownVideo(rated).rate, shownVideo(rated).speedMenu, shownVideo(rated).session],
        [wanted, false, session]
      );
      rate = wanted;
      const moving = await advancing(command, await playing(command, rated));
      // Every third cycle the lightbox closes with the speed menu open, layer by layer.
      if (cycle % 3 === 0) {
        const again = (await command("click", "@button:lightbox.videoControls.playbackRate"))
          .snapshot;
        assert.equal(shownVideo(again).speedMenu, true);
        const menuClosed = (await command("keys", "Escape")).snapshot;
        assert.equal(shownVideo(menuClosed).speedMenu, false, "Escape closes the menu first");
      }
      const closed = (await command("keys", "Escape")).snapshot;
      assert.equal(closed.lightbox, null, "Escape closes the lightbox");
      assert.deepEqual(closed.notices, [], "no media error and no failed control");
      cycles.push({ cycle, tile, session, rate, openMs, ...moving });
    }
    await record("vid-18", {
      measurement:
        "each cycle: open an MP4, choose the next rate in the speed menu, see frames and the clock advance, close (every third with the menu open); openMs until playing with a drawn frame",
      cycles,
      openMs: spread(cycles.map((cycle) => cycle.openMs))
    });
  }
};

const index = {
  name: "a generated library is indexed from the settings page",
  async run(command, context) {
    run.files = scaleFiles();
    let snapshot = await snap(command);
    if (snapshot.library.scanRoots !== 0 || snapshot.library.results !== 0)
      await command("scenario", "shell-empty");
    snapshot = await snap(command);
    assert.deepEqual(
      { results: snapshot.library.results, roots: snapshot.library.scanRoots },
      { results: 0, roots: 0 }
    );
    let started = Date.now();
    await context.seed(`large:${run.files}`);
    const seedMs = Date.now() - started;
    await command("click", "@settings-button");
    await command("click", "@settings-nav:scan");
    await command("dialog", "media");
    const added = await startLongWork(command, "click", "@button:settings.scan.chooseFolder");
    const folder = await until(
      command,
      "the folder's addition",
      (s) => s.operation?.name === "add-folder" && s.operation.running === false,
      INDEX_TIMEOUT_MS
    );
    assert.equal(
      folder.operation.errorKey,
      null,
      `the folder was added: ${JSON.stringify(folder.operation)}`
    );
    assert.deepEqual(
      folder.settings.roots.map((root) => root.name),
      ["media"]
    );
    // Adding a folder indexes nothing; the scan of every root does.
    started = Date.now();
    const click = await startLongWork(command, "click", "@button:settings.scan.rescanAll");
    const done = await until(
      command,
      "the scan of the library",
      (s) => s.operation?.name === "rescan" && s.operation.running === false,
      INDEX_TIMEOUT_MS
    );
    const scanMs = Date.now() - started;
    assert.equal(
      done.operation.errorKey,
      null,
      `the scan ended without an error: ${JSON.stringify(done.operation)}`
    );
    assert.equal(done.library.results, run.files);
    await command("wait", "idle", "120000");
    const back = (await command("keys", "Escape")).snapshot;
    assert.equal(back.view, "gallery");
    const shown = await until(
      command,
      "the indexed library",
      (s) => s.library.results === run.files && s.gallery?.thumbnailsPending === 0,
      120_000
    );
    assert.ok(shown.gallery.timeline, "the library spans two months, so the rail is drawn");
    await record("index", {
      seedMs,
      scanMs,
      addClickIdle: added.idle,
      scanClickIdle: click.idle,
      operation: done.operation,
      thumbnailFiles: await thumbnailFileCount(await context.manifest()),
      release: (await context.manifest()).launch?.release ?? null
    });
  }
};

const perf7 = {
  name: "PERF-7: the viewport's previews after a start and after deep jumps into an empty cache",
  async run(command, context) {
    const restarted = await context.restart(120_000);
    const after = await snap(command);
    assert.equal(after.library.results, run.files);
    assert.equal(after.gallery.thumbnailsPending, 0);
    run.geometry = await measureGrid(command);
    const jumps = [];
    for (const fraction of DEEP_FRACTIONS) {
      const manifest = await context.manifest();
      const thumbnailsBefore = await thumbnailFileCount(manifest);
      const framesBefore = (await snap(command)).frames;
      const { value, ms } = await railJump(command, fraction);
      const { gallery, frames } = value.snapshot;
      assert.equal(gallery.thumbnailsPending, 0, "idle means the viewport's previews are drawn");
      jumps.push({
        fraction,
        firstIndex: firstWholeIndex(run.geometry, gallery.scrollTop),
        roundTripMs: ms,
        waitedMs: value.waitedMs,
        newThumbnailFiles: (await thumbnailFileCount(manifest)) - thumbnailsBefore,
        tiles: gallery.tiles,
        frames: await framesBetween(context, framesBefore, frames)
      });
    }
    await record("perf-7", {
      measurement:
        "launch: the controller's marks of a restart on the indexed library; jumps: a press on the timeline rail until the application is idle with no preview pending, roundTripMs with the driver's own cost",
      launch: restarted.launch ?? null,
      geometry: run.geometry,
      jumps,
      waitedMs: spread(jumps.map((jump) => jump.waitedMs))
    });
  }
};

const perf4 = {
  name: "PERF-4: previews on the first visit of a route and on the revisit of the same route",
  async run(command, context) {
    const passes = [];
    for (const pass of ["first", "revisit"]) {
      const legs = [];
      for (const fraction of ROUTE_FRACTIONS) {
        const manifest = await context.manifest();
        const thumbnailsBefore = await thumbnailFileCount(manifest);
        const framesBefore = (await snap(command)).frames;
        const { value, ms } = await railJump(command, fraction);
        const { gallery, frames } = value.snapshot;
        assert.equal(gallery.thumbnailsPending, 0, "idle means the viewport's previews are drawn");
        legs.push({
          fraction,
          firstIndex: firstWholeIndex(run.geometry, gallery.scrollTop),
          roundTripMs: ms,
          waitedMs: value.waitedMs,
          newThumbnailFiles: (await thumbnailFileCount(manifest)) - thumbnailsBefore,
          pictures: gallery.pictures,
          frames: await framesBetween(context, framesBefore, frames)
        });
      }
      passes.push({ pass, legs, waitedMs: spread(legs.map((leg) => leg.waitedMs)) });
    }
    const [first, revisit] = passes;
    assert.deepEqual(
      revisit.legs.map((leg) => leg.firstIndex),
      first.legs.map((leg) => leg.firstIndex),
      "the revisit goes over the same route"
    );
    assert.ok(
      first.legs.every((leg) => leg.newThumbnailFiles > 0),
      "the first visit renders the previews of every stop"
    );
    assert.ok(
      revisit.legs.every((leg) => leg.newThumbnailFiles === 0),
      "the revisit renders no preview again"
    );
    await record("perf-4", {
      measurement:
        "each stop: a press on the timeline rail until the application is idle with no preview pending; the first visit renders the previews, the revisit finds them (on disk and in the picture cache)",
      passes
    });
  }
};

const perf6 = {
  name: "PERF-6: flings over warm previews settle, with the frame gaps of the frame log",
  async run(command, context) {
    await railTop(command);
    // The first round warms the previews of the rows the flings cross; the second is measured.
    let flings = [];
    for (const round of ["warm-up", "measured"]) {
      flings = [];
      for (const steps of FLINGS) {
        const manifest = await context.manifest();
        const thumbnailsBefore = await thumbnailFileCount(manifest);
        const framesBefore = (await snap(command)).frames;
        const { value, ms } = await timed(command, "wheel", ...WHEEL_POINT, String(steps));
        flings.push({
          steps,
          settleMs: value.waitedMs,
          roundTripMs: ms,
          scrollTop: value.snapshot.gallery.scrollTop,
          newThumbnailFiles: (await thumbnailFileCount(manifest)) - thumbnailsBefore,
          frames: await framesBetween(context, framesBefore, value.snapshot.frames)
        });
      }
      if (round === "measured")
        assert.ok(
          flings.every((fling) => fling.newThumbnailFiles === 0),
          "the measured flings cross warm previews only"
        );
    }
    const manifest = await context.manifest();
    await record("perf-6", {
      measurement:
        "a fling: one xdotool call of n wheel steps over the first rows, after a round that rendered their previews; settleMs: from the end of the call until idle; frames from the frame log (tookMs: the UI thread's time a frame, intervalMs: gaps between frame starts)",
      release: manifest.launch?.release ?? null,
      frameLog: manifest.launch?.frameLog
        ? path.relative(projectRoot, manifest.launch.frameLog)
        : null,
      flings,
      settleMs: spread(flings.map((fling) => fling.settleMs)),
      worstIntervalMs: spread(flings.map((fling) => fling.frames?.intervalMs.max ?? null))
    });
  }
};

const perf1 = {
  name: "PERF-1: a Shift-click of 10,000 positions deep in the library",
  async run(command) {
    const { geometry } = run;
    const mode = (await command("click", "@bulk-toggle")).snapshot;
    assert.deepEqual(
      { mode: mode.selection.mode, count: mode.selection.count },
      { mode: true, count: 0 }
    );
    await railJump(command, 0.4);
    const deep = await snap(command);
    const anchor = firstWholeIndex(geometry, deep.gallery.scrollTop);
    assert.ok(anchor > run.files * 0.3, `the anchor ${anchor} lies deep in the library`);
    await bringIntoView(command, geometry, anchor);
    const single = await timed(command, "click", `@tile:${anchor}`);
    assert.equal(single.value.snapshot.selection.count, 1);
    const end = anchor + RANGE - 1;
    assert.ok(end < run.files);
    await railJump(command, (end - 4 * geometry.columns) / run.files);
    await bringIntoView(command, geometry, end);
    const shift = await timed(command, "click", `@tile:${end}`, "left", "1", "Shift");
    assert.equal(shift.value.snapshot.selection.count, RANGE, "the range holds 10,000 results");
    await record("perf-1", {
      measurement:
        "waitedMs: the Shift-click's xdotool call until the application is idle (the range read and its frame); a plain click's for comparison; roundTripMs with the driver's own cost",
      anchor,
      end,
      singleClick: { waitedMs: single.value.waitedMs, roundTripMs: single.ms },
      shiftClick: { waitedMs: shift.value.waitedMs, roundTripMs: shift.ms },
      gateMs: SHIFT_CLICK_LIMIT_MS,
      strict: strict()
    });
    const cleared = (await command("keys", "Escape")).snapshot;
    assert.equal(cleared.selection.count, 0);
    await command("click", "@bulk-toggle");
    if (strict())
      assert.ok(
        shift.value.waitedMs < SHIFT_CLICK_LIMIT_MS,
        `${STRICT_VARIABLE}=1: the Shift-click of ${RANGE} positions took ${shift.value.waitedMs} ms, over ${SHIFT_CLICK_LIMIT_MS} ms`
      );
  }
};

export const name = "scale";
export const tier = "scale";
export const scenario = "shell-empty";
export const steps = Object.freeze([index, perf7, perf4, perf6, perf1, vid18]);
