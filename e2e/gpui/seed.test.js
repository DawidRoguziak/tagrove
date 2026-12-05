import assert from "node:assert/strict";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { after, test } from "node:test";
import zlib from "node:zlib";
import {
  addBrokenFiles,
  addControlDuplicate,
  BROKEN_MP4_NAME,
  BROKEN_PNG_NAME,
  CONTROL_DUPLICATE_DIRECTORY,
  CONTROL_DUPLICATE_NAME,
  CONTROL_DUPLICATE_SECONDS,
  CONTROL_SEED_BASE_SECONDS,
  CONTROL_SEED_ORDER,
  controlSeedModifiedSeconds,
  LARGE_SEED_MAX,
  largeSeedCount,
  largeSeedFile,
  STARTUP_ROOT_MARKED,
  STARTUP_ROOT_PNG_COUNTS,
  STARTUP_ROOT_UNMARKED,
  pinControlSeedOrder,
  plainPng,
  replaceControlSeedWithTimeline,
  SEEDS,
  seedMedia,
  TIMELINE_EMPTY_MONTHS,
  TIMELINE_GROUP_KEY,
  TIMELINE_GROUP_TILES,
  TIMELINE_IMAGE_SIZE,
  TIMELINE_UNDATED_COLOR,
  TIMELINE_UNDATED_COUNT,
  TIMELINE_YEARS,
  timelineSeedFiles,
  validateSeed
} from "./seed.js";
import {
  TIMELINE_FIRST_MONTH,
  TIMELINE_HOVER_FRACTION,
  TIMELINE_HOVER_MONTH,
  TIMELINE_HOVER_POINT,
  TIMELINE_RAIL
} from "./timeline-steps.js";

// One ffmpeg encode for the whole file: the cases that only read the control seed copy from it.
let sharedTemplate;
async function seedOptions() {
  sharedTemplate ??= await fs.mkdtemp(path.join(os.tmpdir(), "mediatagger-compare-seed-template-"));
  return { template: sharedTemplate };
}
after(() => (sharedTemplate ? fs.rm(sharedTemplate, { recursive: true, force: true }) : null));

async function freshRoot(t) {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "mediatagger-compare-seed-test-"));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  return root;
}

test("knows the named seeds and the large generator", () => {
  assert.deepEqual(SEEDS, [
    "empty",
    "control",
    "duplicates",
    "timeline",
    "startup-roots",
    "broken",
    "tags"
  ]);
  for (const seed of SEEDS) assert.equal(validateSeed(seed), seed);
  for (const seed of ["large:1", "large:100000"]) assert.equal(validateSeed(seed), seed);
  for (const seed of [
    "",
    "personal",
    undefined,
    "Empty",
    "large:",
    "large:0",
    "large:007",
    "large:x"
  ])
    assert.throws(() => validateSeed(seed), /Unknown seed/, String(seed));
});

test("the empty seed leaves the directory empty", async (t) => {
  const root = await freshRoot(t);
  assert.deepEqual(await seedMedia(root, "empty"), []);
  assert.deepEqual(await fs.readdir(root), []);
});

// Needs ffmpeg for the playable fixtures.
test("the control seed is the media a control session indexes", async (t) => {
  const root = await freshRoot(t);
  const files = await seedMedia(root, "control", await seedOptions());
  assert.deepEqual(files, [
    "control-1.png",
    "control-2.png",
    "control-3.png",
    "control-4.png",
    "control-playable-1.mp4",
    "control-playable-2.mp4",
    "control-playable.gif"
  ]);
  for (const file of files) assert.ok((await fs.stat(path.join(root, file))).size > 0, file);
  assert.deepEqual(await galleryOrder(root), CONTROL_SEED_ORDER);
});

// The order the gallery shows: modification time in whole seconds, newest first. Ties would fall
// to the asset ID, which the scan hands out in no fixed order, so the test fails on any tie.
async function galleryOrder(root) {
  const entries = [];
  for (const name of await fs.readdir(root)) {
    const { mtimeMs } = await fs.stat(path.join(root, name));
    entries.push({ name, seconds: Math.floor(mtimeMs / 1000) });
  }
  const seconds = entries.map((entry) => entry.seconds);
  assert.equal(new Set(seconds).size, seconds.length, `tied seconds: ${seconds}`);
  return entries.sort((a, b) => b.seconds - a.seconds).map((entry) => entry.name);
}

// Needs ffmpeg, as the control seed does.
test("the duplicates seed is the control seed and one more file of the same name", async (t) => {
  const root = await freshRoot(t);
  const entries = await seedMedia(root, "duplicates", await seedOptions());
  assert.deepEqual(entries, [...CONTROL_SEED_ORDER, CONTROL_DUPLICATE_DIRECTORY].sort());
  assert.deepEqual(await fs.readdir(path.join(root, CONTROL_DUPLICATE_DIRECTORY)), [
    CONTROL_DUPLICATE_NAME
  ]);
  assert.ok(CONTROL_SEED_ORDER.includes(CONTROL_DUPLICATE_NAME));
  const copy = await fs.readFile(
    path.join(root, CONTROL_DUPLICATE_DIRECTORY, CONTROL_DUPLICATE_NAME)
  );
  assert.deepEqual(copy, await fs.readFile(path.join(root, CONTROL_DUPLICATE_NAME)));
  // Older than every control file: the seven control tiles keep their places.
  const { mtimeMs } = await fs.stat(
    path.join(root, CONTROL_DUPLICATE_DIRECTORY, CONTROL_DUPLICATE_NAME)
  );
  assert.equal(mtimeMs, CONTROL_DUPLICATE_SECONDS * 1000);
  assert.ok(
    CONTROL_DUPLICATE_SECONDS < Math.min(...CONTROL_SEED_ORDER.map(controlSeedModifiedSeconds))
  );
});

test("a duplicate is added only to a directory that holds exactly the control seed", async (t) => {
  const root = await freshRoot(t);
  await assert.rejects(addControlDuplicate(root), /exactly the control seed/);
  for (const name of CONTROL_SEED_ORDER) await fs.writeFile(path.join(root, name), name);
  await fs.writeFile(path.join(root, "keep.png"), "x");
  await assert.rejects(addControlDuplicate(root), /exactly the control seed/);
  assert.deepEqual((await fs.readdir(root)).sort(), [...CONTROL_SEED_ORDER, "keep.png"].sort());
  await fs.rm(path.join(root, "keep.png"));
  assert.equal(
    await addControlDuplicate(root),
    path.join(CONTROL_DUPLICATE_DIRECTORY, CONTROL_DUPLICATE_NAME)
  );
  // A second call finds more than the control seed and writes nothing.
  await assert.rejects(addControlDuplicate(root), /exactly the control seed/);
});

test("the control seed order is a fixed rule over the file names", () => {
  assert.deepEqual(CONTROL_SEED_ORDER, [
    "control-playable.gif",
    "control-1.png",
    "control-2.png",
    "control-3.png",
    "control-4.png",
    "control-playable-1.mp4",
    "control-playable-2.mp4"
  ]);
  const seconds = CONTROL_SEED_ORDER.map(controlSeedModifiedSeconds);
  assert.equal(seconds[0], CONTROL_SEED_BASE_SECONDS);
  for (const [index, value] of seconds.entries()) {
    assert.ok(Number.isInteger(value), String(value));
    if (index) assert.ok(value < seconds[index - 1], "strictly older along the gallery order");
  }
  // A fixed instant in the past, not the time of the run.
  assert.ok(CONTROL_SEED_BASE_SECONDS * 1000 < Date.now() - 365 * 24 * 3600 * 1000);
  for (const name of ["control-5.png", "keep.png", "", "../control-1.png"])
    assert.throws(() => controlSeedModifiedSeconds(name), /Not a control seed file/, name);
});

test("pinning gives the same order whatever order and time the files were written in", async (t) => {
  const forward = await freshRoot(t);
  const backward = await freshRoot(t);
  for (const name of CONTROL_SEED_ORDER) await fs.writeFile(path.join(forward, name), name);
  for (const name of [...CONTROL_SEED_ORDER].reverse()) {
    await fs.writeFile(path.join(backward, name), name);
    // A newer write would otherwise come first: fake a spread of write times.
    const now = Date.now() / 1000 + CONTROL_SEED_ORDER.indexOf(name);
    await fs.utimes(path.join(backward, name), now, now);
  }
  await pinControlSeedOrder(forward);
  await pinControlSeedOrder(backward);
  assert.deepEqual(await galleryOrder(forward), CONTROL_SEED_ORDER);
  assert.deepEqual(await galleryOrder(backward), CONTROL_SEED_ORDER);
  for (const name of CONTROL_SEED_ORDER) {
    const [a, b] = await Promise.all(
      [forward, backward].map((root) => fs.stat(path.join(root, name)))
    );
    assert.equal(a.mtimeMs, controlSeedModifiedSeconds(name) * 1000, name);
    assert.equal(b.mtimeMs, a.mtimeMs, name);
  }
});

test("pinning refuses a directory that does not hold exactly the control seed", async (t) => {
  const root = await freshRoot(t);
  await assert.rejects(pinControlSeedOrder(root), /exactly the control seed/);
  for (const name of CONTROL_SEED_ORDER.slice(1)) await fs.writeFile(path.join(root, name), name);
  await assert.rejects(pinControlSeedOrder(root), /exactly the control seed/);
  await fs.writeFile(path.join(root, CONTROL_SEED_ORDER[0]), "x");
  await fs.writeFile(path.join(root, "keep.png"), "x");
  const before = (await fs.stat(path.join(root, "keep.png"))).mtimeMs;
  await assert.rejects(pinControlSeedOrder(root), /exactly the control seed/);
  for (const name of [...CONTROL_SEED_ORDER, "keep.png"]) {
    const { mtimeMs } = await fs.stat(path.join(root, name));
    assert.notEqual(Math.floor(mtimeMs / 1000), controlSeedModifiedSeconds(CONTROL_SEED_ORDER[0]));
  }
  assert.equal((await fs.stat(path.join(root, "keep.png"))).mtimeMs, before);
});

test("refuses a directory that already holds files and an unknown seed", async (t) => {
  const root = await freshRoot(t);
  await fs.writeFile(path.join(root, "keep.png"), "x");
  for (const seed of SEEDS) await assert.rejects(seedMedia(root, seed), /not empty/);
  await fs.rm(path.join(root, "keep.png"));
  await assert.rejects(seedMedia(root, "personal"), /Unknown seed/);
  assert.deepEqual(await fs.readdir(root), []);
});

// The timeline seed: no fixture and no ffmpeg, every byte and every time comes from seed.js.

const monthName = (month) =>
  new Date(Date.UTC(Math.floor(month / 100), (month % 100) - 1, 15)).toLocaleDateString("en-US", {
    month: "long",
    year: "numeric",
    timeZone: "UTC"
  });

test("the timeline seed is 120 files in 30 months of three years and five without a date", () => {
  const files = timelineSeedFiles();
  assert.equal(files.length, 120);
  assert.equal(new Set(files.map((file) => file.name)).size, 120);
  for (const { name } of files)
    assert.match(name, /^timeline-(\d{4}-\d{2}|undated)-\d\.png$/, name);

  const dated = files.filter((file) => file.month !== 0);
  const undated = files.filter((file) => file.month === 0);
  assert.equal(undated.length, TIMELINE_UNDATED_COUNT);
  assert.equal(dated.length, 115);
  // The undated files come last, as the gallery lists them.
  assert.deepEqual(files.slice(-TIMELINE_UNDATED_COUNT), undated);

  const perMonth = new Map();
  for (const { month } of dated) perMonth.set(month, (perMonth.get(month) ?? 0) + 1);
  assert.equal(perMonth.size, 30);
  for (const [month, count] of perMonth) assert.ok(count >= 2, `${month} has ${count} file(s)`);
  assert.deepEqual([...new Set(dated.map((file) => Math.floor(file.month / 100)))], TIMELINE_YEARS);
  assert.equal(TIMELINE_EMPTY_MONTHS.length, TIMELINE_YEARS.length * 12 - perMonth.size);
  for (const empty of TIMELINE_EMPTY_MONTHS) {
    assert.ok(TIMELINE_YEARS.includes(Number(empty.slice(0, 4))), empty);
    assert.ok(!perMonth.has(Number(empty.replace("-", ""))), `${empty} holds files`);
  }
});

test("the timeline seed pins the gallery order with a second of its own for every dated file", () => {
  const files = timelineSeedFiles();
  const dated = files.filter((file) => file.month !== 0);
  for (const [index, file] of dated.entries()) {
    assert.ok(Number.isInteger(file.seconds), file.name);
    // Strictly older along the list: no tie falls to the asset ID.
    if (index) assert.ok(file.seconds < dated[index - 1].seconds, file.name);
    // Mid-month at noon UTC: the same calendar month in every time zone.
    const time = new Date(file.seconds * 1000);
    assert.equal(time.getUTCFullYear() * 100 + time.getUTCMonth() + 1, file.month, file.name);
    assert.ok(time.getUTCDate() >= 15 && time.getUTCDate() <= 20, file.name);
    assert.equal(time.getUTCHours(), 12, file.name);
  }
  // A fixed span in the past, not the time of the run.
  assert.ok(dated[0].seconds * 1000 < Date.now() - 365 * 24 * 3600 * 1000);
  // Dated files have a colour each; the months differ at their first file.
  assert.equal(new Set(dated.map((file) => file.color.join())).size, dated.length);
  for (const { color } of files)
    for (const part of color) assert.ok(Number.isInteger(part) && part >= 0 && part <= 255);
});

test("the undated files lie before the Unix epoch and look alike", () => {
  const undated = timelineSeedFiles().filter((file) => file.month === 0);
  for (const file of undated) {
    // The index stores a time before the epoch as 0 (ADR 0007: no date), so these tie and their
    // order falls to the asset ID; with one colour that order shows in no capture.
    assert.ok(file.seconds < 0, file.name);
    assert.deepEqual(file.color, TIMELINE_UNDATED_COLOR, file.name);
  }
  assert.equal(new Set(undated.map((file) => file.seconds)).size, undated.length);
});

test("the media group of the timeline seed lies across a month boundary", () => {
  const files = timelineSeedFiles();
  assert.deepEqual(TIMELINE_GROUP_TILES, [1, 2]);
  assert.equal(TIMELINE_GROUP_KEY, "trip");
  const [newer, older] = TIMELINE_GROUP_TILES.map((index) => files[index]);
  assert.equal(TIMELINE_GROUP_TILES[1], TIMELINE_GROUP_TILES[0] + 1, "neighbouring tiles");
  assert.equal(newer.month, 202312);
  assert.equal(older.month, 202311);
  // The group stands at the time of its newest member, which is where its first tile already
  // stands: after the tile before it and before the tile after its last member.
  assert.ok(files[TIMELINE_GROUP_TILES[0] - 1].seconds > newer.seconds);
  assert.ok(files[TIMELINE_GROUP_TILES[1] + 1].seconds < older.seconds);
});

test("the hover point of the timeline scenarios names a month no rounding can change", () => {
  const files = timelineSeedFiles();
  const [x, y] = TIMELINE_HOVER_POINT.map(Number);
  assert.ok(x >= TIMELINE_RAIL.left && x < TIMELINE_RAIL.left + TIMELINE_RAIL.width);
  const fraction = (y - TIMELINE_RAIL.top) / TIMELINE_RAIL.height;
  assert.ok(Math.abs(fraction - TIMELINE_HOVER_FRACTION) < 0.005, String(fraction));
  // `indexAtFraction` of the gallery: the file whose share of the track holds the pointer.
  const position = fraction * files.length;
  const index = Math.floor(position);
  assert.ok(position - index > 0.2 && position - index < 0.8, `${position} is near a border`);
  assert.equal(monthName(files[index].month), TIMELINE_HOVER_MONTH);
  assert.equal(monthName(files[0].month), TIMELINE_FIRST_MONTH);
});

test("a plain PNG is a valid image of one colour, the same bytes every time", () => {
  const png = plainPng(4, [10, 200, 30]);
  assert.deepEqual(png, plainPng(4, [10, 200, 30]));
  assert.deepEqual([...png.subarray(0, 8)], [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const chunks = [];
  for (let at = 8; at < png.length; ) {
    const length = png.readUInt32BE(at);
    const type = png.toString("latin1", at + 4, at + 8);
    const data = png.subarray(at + 8, at + 8 + length);
    // The checksum of the type and the data, by zlib's own CRC-32.
    assert.equal(
      png.readUInt32BE(at + 8 + length),
      zlib.crc32(png.subarray(at + 4, at + 8 + length)),
      type
    );
    chunks.push([type, data]);
    at += length + 12;
  }
  assert.deepEqual(
    chunks.map(([type]) => type),
    ["IHDR", "IDAT", "IEND"]
  );
  const header = chunks[0][1];
  assert.deepEqual([header.readUInt32BE(0), header.readUInt32BE(4)], [4, 4]);
  // 8 bits a channel, RGB, no interlace.
  assert.deepEqual([...header.subarray(8)], [8, 2, 0, 0, 0]);
  // zlib inflates the stream and checks its Adler-32: four rows of filter 0 and four pixels.
  const rows = zlib.inflateSync(chunks[1][1]);
  assert.deepEqual(
    [...rows],
    Array.from({ length: 4 }, () => [0, ...Array(4).fill([10, 200, 30]).flat()]).flat()
  );

  for (const [size, color] of [
    [0, [0, 0, 0]],
    [129, [0, 0, 0]],
    [4, [0, 0, 256]],
    [4, [0.5, 0, 0]]
  ])
    assert.throws(() => plainPng(size, color), /Unsupported PNG size|Not a colour/);
});

test("the timeline seed writes its files with their times, the same in every run", async (t) => {
  const first = await freshRoot(t);
  const second = await freshRoot(t);
  const files = timelineSeedFiles();
  const names = files.map((file) => file.name).sort();
  assert.deepEqual(await seedMedia(first, "timeline"), names);
  assert.deepEqual(await seedMedia(second, "timeline"), names);
  for (const { name, seconds, color } of files) {
    const [a, b] = await Promise.all(
      [first, second].map((root) => fs.readFile(path.join(root, name)))
    );
    assert.deepEqual(a, plainPng(TIMELINE_IMAGE_SIZE, color), name);
    assert.deepEqual(b, a, name);
    for (const root of [first, second])
      assert.equal((await fs.stat(path.join(root, name))).mtimeMs, seconds * 1000, name);
  }
  // The order the gallery shows the dated files in is the order of the list.
  const dated = files.filter((file) => file.month !== 0).map((file) => file.name);
  const byTime = [];
  for (const name of dated) byTime.push([name, (await fs.stat(path.join(first, name))).mtimeMs]);
  assert.deepEqual(
    byTime.sort((a, b) => b[1] - a[1]).map(([name]) => name),
    dated
  );
});

test("the timeline seed replaces only a directory that holds exactly the control seed", async (t) => {
  const root = await freshRoot(t);
  await assert.rejects(replaceControlSeedWithTimeline(root), /exactly the control seed/);
  for (const name of CONTROL_SEED_ORDER) await fs.writeFile(path.join(root, name), name);
  await fs.writeFile(path.join(root, "keep.png"), "x");
  await assert.rejects(replaceControlSeedWithTimeline(root), /exactly the control seed/);
  // A refusal removes and writes nothing.
  assert.deepEqual((await fs.readdir(root)).sort(), [...CONTROL_SEED_ORDER, "keep.png"].sort());
  await fs.rm(path.join(root, "keep.png"));

  const names = timelineSeedFiles()
    .map((file) => file.name)
    .sort();
  assert.deepEqual(await replaceControlSeedWithTimeline(root), names);
  assert.deepEqual((await fs.readdir(root)).sort(), names);
  // A second call finds no control seed and touches nothing.
  await assert.rejects(replaceControlSeedWithTimeline(root), /exactly the control seed/);
  assert.deepEqual((await fs.readdir(root)).sort(), names);
});

test("the startup-roots seed is two roots with their own PNGs", async (t) => {
  const root = await freshRoot(t);
  assert.deepEqual(await seedMedia(root, "startup-roots"), [
    STARTUP_ROOT_MARKED,
    STARTUP_ROOT_UNMARKED
  ]);
  for (const [name, count] of Object.entries(STARTUP_ROOT_PNG_COUNTS)) {
    const files = await fs.readdir(path.join(root, name));
    assert.equal(files.length, count, name);
    for (const file of files) assert.match(file, /\.png$/);
  }
});

test("the broken seed is the control seed, a corrupt PNG and a valid MP4", async (t) => {
  const root = await freshRoot(t);
  const files = await seedMedia(root, "broken", await seedOptions());
  assert.deepEqual(files, [...CONTROL_SEED_ORDER, BROKEN_PNG_NAME, BROKEN_MP4_NAME].sort());
  const png = await fs.readFile(path.join(root, BROKEN_PNG_NAME));
  assert.deepEqual([...png.subarray(0, 8)], [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  assert.throws(() => zlib.inflateSync(png.subarray(8)));
  const mp4 = await fs.readFile(path.join(root, BROKEN_MP4_NAME));
  assert.equal(mp4.subarray(4, 8).toString("latin1"), "ftyp");
  // The control tiles keep their places: both extra files are older than all of them.
  const oldest = controlSeedModifiedSeconds(CONTROL_SEED_ORDER.at(-1));
  for (const name of [BROKEN_PNG_NAME, BROKEN_MP4_NAME])
    assert.ok((await fs.stat(path.join(root, name))).mtimeMs / 1000 < oldest, name);
  await assert.rejects(addBrokenFiles(root), /exactly the control seed/);
});

test("the large seed writes n distinct files with distinct times", async (t) => {
  const root = await freshRoot(t);
  assert.equal(largeSeedCount("control"), null);
  assert.equal(largeSeedCount("large:12"), 12);
  assert.throws(() => largeSeedCount(`large:${LARGE_SEED_MAX + 1}`), /at most/);
  await seedMedia(root, "large:12");
  const seen = new Set();
  for (let index = 0; index < 12; index++) {
    const { path: relative, seconds } = largeSeedFile(index);
    const file = path.join(root, relative);
    seen.add((await fs.readFile(file)).toString("hex"));
    assert.equal((await fs.stat(file)).mtimeMs / 1000, seconds);
  }
  assert.equal(seen.size, 12);
  assert.equal(largeSeedFile(5000).path.split(path.sep)[0], "part-01");
});
