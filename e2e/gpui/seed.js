import { execFile } from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";
import { copyPngFixtures, createPlayableFixtures } from "../fixtures.js";

// Synthetic media of a scenario. `control` is four PNGs, one GIF and two MP4s with fixed file
// names. `empty` is a library with no scan root. `duplicates` is `control` and one more file with
// the name of the first PNG in a subfolder of the root, so the library holds one duplicate group
// of two files (`addControlDuplicate`).
// `timeline` is 120 plain-colour PNGs made here, with modification times in 30 months of three
// years and five times before the Unix epoch, so the gallery scrolls and shows its month timeline
// (`timelineSeedFiles`).
// `startup-roots` is two media roots in the session's media directory, `root-a` and `root-b`
// (`startupRootsSeedDirectories`); the application adds both and marks only `root-a` for the scan
// at startup (`seed_media`, src-gpui/crates/media_tagger_gpui/src/scenario.rs).
// `broken` is `control` and two more files (`addBrokenFiles`): a PNG that is not a picture and a
// small valid MP4 that a test can corrupt later.
// `tags` is `control` as it stands: the application makes the tag definitions of the scenario
// (categories, defined tags and a link) before its window opens (`Seed::Tags`, scenario.rs).
// `large:<n>` (`LARGE_SEED`, 1 to `LARGE_SEED_MAX`) is a generator for the scale tier, no scenario
// seed: it is not in SEEDS, but `validateSeed` and `seedMedia` accept it.
export const SEEDS = Object.freeze([
  "empty",
  "control",
  "duplicates",
  "timeline",
  "startup-roots",
  "broken",
  "tags"
]);
const execFileAsync = promisify(execFile);
export const CONTROL_PNG_PREFIX = "control";
export const CONTROL_PNG_COUNT = 4;
export const CONTROL_PLAYABLE_PREFIX = "control-playable";

// The gallery order of the control seed, first tile first. The gallery sorts by modification
// time in whole seconds (newest first) and then by asset ID, and the seed is written within about
// a second while a scan gives IDs in the order its workers finish, so both seeding paths pin the
// order with `pinControlSeedOrder` before the application scans the root. The GIF comes first so
// the first tile is not one of the four PNGs (search-applied keeps "4 items" whether or not GIFs
// count as images), and the first three tiles have names that stay apart on the order board.
export const CONTROL_SEED_ORDER = Object.freeze([
  `${CONTROL_PLAYABLE_PREFIX}.gif`,
  ...Array.from(
    { length: CONTROL_PNG_COUNT },
    (_, index) => `${CONTROL_PNG_PREFIX}-${index + 1}.png`
  ),
  `${CONTROL_PLAYABLE_PREFIX}-1.mp4`,
  `${CONTROL_PLAYABLE_PREFIX}-2.mp4`
]);
// 2020-01-01T12:30:00Z: fixed and in the past, so the run's clock changes nothing. The files lie
// one minute apart, newest first, between 12:24 and 12:30 UTC, which is one calendar day in every
// time zone from UTC-12 to UTC+14.
export const CONTROL_SEED_BASE_SECONDS = 1_577_881_800;
export const CONTROL_SEED_STEP_SECONDS = 60;

// The duplicate of the `duplicates` seed: `<root>/copy/control-1.png`. It is older than every
// control seed file, so the seven control tiles keep their places and it is the last tile.
export const CONTROL_DUPLICATE_DIRECTORY = "copy";
export const CONTROL_DUPLICATE_NAME = `${CONTROL_PNG_PREFIX}-1.png`;
export const CONTROL_DUPLICATE_SECONDS =
  CONTROL_SEED_BASE_SECONDS - CONTROL_SEED_ORDER.length * CONTROL_SEED_STEP_SECONDS;

export function controlSeedModifiedSeconds(name) {
  const rank = CONTROL_SEED_ORDER.indexOf(name);
  if (rank < 0) throw new Error(`Not a control seed file: ${JSON.stringify(name)}`);
  return CONTROL_SEED_BASE_SECONDS - rank * CONTROL_SEED_STEP_SECONDS;
}

async function holdsExactlyTheControlSeed(root) {
  const names = (await fs.readdir(root)).sort();
  const expected = [...CONTROL_SEED_ORDER].sort();
  return names.length === expected.length && names.every((name, index) => name === expected[index]);
}

// Sets the access and modification time of every control seed file in `root` from its name.
// `root` must hold exactly the control seed, so the rule never touches anything else.
export async function pinControlSeedOrder(root) {
  if (!(await holdsExactlyTheControlSeed(root)))
    throw new Error(
      `Refusing to pin a directory that does not hold exactly the control seed: ${root}`
    );
  for (const name of CONTROL_SEED_ORDER) {
    const seconds = controlSeedModifiedSeconds(name);
    await fs.utimes(path.join(root, name), seconds, seconds);
  }
}

// Adds the duplicate of the `duplicates` seed to `root`: a copy of the first PNG under the same
// name in the subfolder `copy`, with a fixed modification time. `root` must hold exactly the
// control seed, so nothing is ever written into another directory. Returns the path of the new
// file relative to `root`.
export async function addControlDuplicate(root) {
  if (!(await holdsExactlyTheControlSeed(root)))
    throw new Error(
      `Refusing to add a duplicate to a directory that does not hold exactly the control seed: ${root}`
    );
  const directory = path.join(root, CONTROL_DUPLICATE_DIRECTORY);
  await fs.mkdir(directory);
  const target = path.join(directory, CONTROL_DUPLICATE_NAME);
  await fs.copyFile(path.join(root, CONTROL_DUPLICATE_NAME), target);
  await fs.utimes(target, CONTROL_DUPLICATE_SECONDS, CONTROL_DUPLICATE_SECONDS);
  return path.join(CONTROL_DUPLICATE_DIRECTORY, CONTROL_DUPLICATE_NAME);
}

// The `timeline` seed. Every dated file has its own second, so the gallery order (modification
// time in whole seconds, newest first) is the order of `timelineSeedFiles` whatever order a scan
// hands out asset IDs in. The days lie between the 15th and the 20th at noon UTC, which is the
// same calendar month in every time zone; the timeline's months are UTC (ADR 0007).
export const TIMELINE_PREFIX = "timeline";
export const TIMELINE_YEARS = Object.freeze([2023, 2022, 2021]);
// Six of the 36 months hold nothing: a timeline has gaps, and a year need not begin in January.
export const TIMELINE_EMPTY_MONTHS = Object.freeze([
  "2023-08",
  "2023-03",
  "2022-10",
  "2022-05",
  "2021-12",
  "2021-07"
]);
// Files a month, repeated along the months from the newest: 115 files in 30 months.
export const TIMELINE_MONTH_COUNTS = Object.freeze([2, 3, 4, 5, 6, 3]);
// The newest file of a month; each further one is a day older.
export const TIMELINE_NEWEST_DAY = 20;
// Files without a date: a modification time before the Unix epoch, which the index stores as 0
// and the timeline shows as its last section, "No date" (ADR 0007). They tie at 0, so their order
// falls to the asset ID, which a scan hands out in no fixed order: all five are the same grey, so
// that order shows nowhere.
export const TIMELINE_UNDATED_COUNT = 5;
// 1969-12-01T12:00:00Z; each further file is a day older.
export const TIMELINE_UNDATED_SECONDS = -31 * 86_400 + 12 * 3_600;
export const TIMELINE_UNDATED_COLOR = Object.freeze([128, 128, 128]);
export const TIMELINE_IMAGE_SIZE = 64;
// The seed's one media group: the second and the third tile, which are the older file of the
// newest month (December 2023) and the newest file of the month before it. A group stands in the
// gallery at the time of its newest member (ADR 0004), so the tiles keep their places and the
// November file counts into December's section of the timeline. The group is made before the window opens
// (`seed_library`, src-gpui/crates/media_tagger_gpui/src/scenario.rs).
export const TIMELINE_GROUP_KEY = "trip";
export const TIMELINE_GROUP_TILES = Object.freeze([1, 2]);

// A hue apart by the golden angle for each month, so neighbouring months differ at a glance, and
// a lighter shade for each older file of a month.
function timelineColor(monthIndex, rank) {
  const hue = (monthIndex * 137) % 360;
  const saturation = 0.6;
  const lightness = 0.3 + rank * 0.08;
  const chroma = (1 - Math.abs(2 * lightness - 1)) * saturation;
  const second = chroma * (1 - Math.abs(((hue / 60) % 2) - 1));
  const floor = lightness - chroma / 2;
  const [red, green, blue] = [
    [chroma, second, 0],
    [second, chroma, 0],
    [0, chroma, second],
    [0, second, chroma],
    [second, 0, chroma],
    [chroma, 0, second]
  ][Math.floor(hue / 60)];
  return [red, green, blue].map((part) => Math.round((part + floor) * 255));
}

// The files of the timeline seed in gallery order, first tile first: `{ name, seconds, month,
// color }` with the modification time in seconds, the UTC month as yyyymm (0: no date) and the
// colour as [red, green, blue].
export function timelineSeedFiles() {
  const files = [];
  let monthIndex = 0;
  for (const year of TIMELINE_YEARS)
    for (let month = 12; month >= 1; month--) {
      const label = `${year}-${String(month).padStart(2, "0")}`;
      if (TIMELINE_EMPTY_MONTHS.includes(label)) continue;
      const count = TIMELINE_MONTH_COUNTS[monthIndex % TIMELINE_MONTH_COUNTS.length];
      for (let rank = 0; rank < count; rank++)
        files.push({
          name: `${TIMELINE_PREFIX}-${label}-${rank + 1}.png`,
          seconds: Date.UTC(year, month - 1, TIMELINE_NEWEST_DAY - rank, 12) / 1000,
          month: year * 100 + month,
          color: timelineColor(monthIndex, rank)
        });
      monthIndex++;
    }
  for (let rank = 0; rank < TIMELINE_UNDATED_COUNT; rank++)
    files.push({
      name: `${TIMELINE_PREFIX}-undated-${rank + 1}.png`,
      seconds: TIMELINE_UNDATED_SECONDS - rank * 86_400,
      month: 0,
      color: [...TIMELINE_UNDATED_COLOR]
    });
  return files;
}

const CRC_TABLE = Array.from({ length: 256 }, (_, index) => {
  let value = index;
  for (let bit = 0; bit < 8; bit++) value = value & 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1;
  return value >>> 0;
});

function crc32(bytes) {
  let value = 0xffffffff;
  for (const byte of bytes) value = CRC_TABLE[(value ^ byte) & 0xff] ^ (value >>> 8);
  return (value ^ 0xffffffff) >>> 0;
}

function adler32(bytes) {
  let low = 1;
  let high = 0;
  for (const byte of bytes) {
    low = (low + byte) % 65_521;
    high = (high + low) % 65_521;
  }
  return ((high << 16) | low) >>> 0;
}

function pngChunk(type, data) {
  const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
  const chunk = Buffer.alloc(body.length + 8);
  chunk.writeUInt32BE(data.length, 0);
  body.copy(chunk, 4);
  chunk.writeUInt32BE(crc32(body), body.length + 4);
  return chunk;
}

// A square PNG of one colour (8-bit RGB, no filter), written byte by byte: the pixel rows go into
// one stored block of a zlib stream, so the file depends on no compressor and no fixture, and the
// same arguments give the same bytes in every run.
export function plainPng(size, [red, green, blue]) {
  if (!Number.isInteger(size) || size < 1 || size > 128)
    throw new Error(`Unsupported PNG size: ${size}`);
  for (const part of [red, green, blue])
    if (!Number.isInteger(part) || part < 0 || part > 255)
      throw new Error(`Not a colour: ${JSON.stringify([red, green, blue])}`);
  const rowLength = 1 + size * 3;
  const rows = Buffer.alloc(rowLength * size);
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++) rows.set([red, green, blue], y * rowLength + 1 + x * 3);
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header.set([8, 2, 0, 0, 0], 8);
  // Deflate: one final stored block (length and its complement, little-endian), then Adler-32.
  const stream = Buffer.alloc(rows.length + 11);
  stream.set([0x78, 0x01, 0x01], 0);
  stream.writeUInt16LE(rows.length, 3);
  stream.writeUInt16LE(~rows.length & 0xffff, 5);
  rows.copy(stream, 7);
  stream.writeUInt32BE(adler32(rows), rows.length + 7);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", header),
    pngChunk("IDAT", stream),
    pngChunk("IEND", Buffer.alloc(0))
  ]);
}

async function writeTimelineSeed(root) {
  for (const { name, seconds, color } of timelineSeedFiles()) {
    const file = path.join(root, name);
    await fs.writeFile(file, plainPng(TIMELINE_IMAGE_SIZE, color));
    // A Date: fs.utimes turns a negative number into the current time.
    const time = new Date(seconds * 1000);
    await fs.utimes(file, time, time);
  }
}

// Turns a root holding the control seed into the timeline seed: removes the seven control
// files by name and writes the timeline files. `root` must hold exactly the control seed, so
// nothing is ever removed from, or written into, another directory. The session's rescan then
// drops the control assets from the library and indexes the new files.
export async function replaceControlSeedWithTimeline(root) {
  if (!(await holdsExactlyTheControlSeed(root)))
    throw new Error(
      `Refusing to replace the media of a directory that does not hold exactly the control seed: ${root}`
    );
  for (const name of CONTROL_SEED_ORDER) await fs.rm(path.join(root, name));
  await writeTimelineSeed(root);
  return (await fs.readdir(root)).sort();
}

// The `startup-roots` seed: two roots below the media directory, three and two PNGs. Only the
// first is marked for the scan at startup (constants of the same names in scenario.rs).
export const STARTUP_ROOT_MARKED = "root-a";
export const STARTUP_ROOT_UNMARKED = "root-b";
export const STARTUP_ROOT_PNG_COUNTS = Object.freeze({
  [STARTUP_ROOT_MARKED]: 3,
  [STARTUP_ROOT_UNMARKED]: 2
});

export function startupRootsSeedDirectories(media) {
  return [STARTUP_ROOT_MARKED, STARTUP_ROOT_UNMARKED].map((name) => path.join(media, name));
}

async function writeStartupRootsSeed(media) {
  for (const [name, count] of Object.entries(STARTUP_ROOT_PNG_COUNTS)) {
    const root = path.join(media, name);
    await fs.mkdir(root);
    await copyPngFixtures(root, name, count);
  }
}

// The `broken` seed: the control seed and, older than every control file, a PNG that is not a
// picture (the PNG signature and then bytes no decoder accepts) and a valid MP4 of one second.
export const BROKEN_PNG_NAME = "broken-image.png";
export const BROKEN_MP4_NAME = "broken-later.mp4";
export const BROKEN_PNG_SECONDS = CONTROL_DUPLICATE_SECONDS - CONTROL_SEED_STEP_SECONDS;
export const BROKEN_MP4_SECONDS = BROKEN_PNG_SECONDS - CONTROL_SEED_STEP_SECONDS;

// Adds the two files to `root`, which must hold exactly the control seed. Returns their names.
export async function addBrokenFiles(root) {
  if (!(await holdsExactlyTheControlSeed(root)))
    throw new Error(
      `Refusing to add broken files to a directory that does not hold exactly the control seed: ${root}`
    );
  const png = path.join(root, BROKEN_PNG_NAME);
  await fs.writeFile(
    png,
    Buffer.concat([
      Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
      Buffer.from("this is not a picture ".repeat(8), "latin1")
    ])
  );
  const mp4 = path.join(root, BROKEN_MP4_NAME);
  await execFileAsync(process.env.FFMPEG_PATH ?? "ffmpeg", [
    "-hide_banner",
    "-loglevel",
    "error",
    "-f",
    "lavfi",
    "-i",
    "testsrc2=size=64x48:rate=8",
    "-t",
    "1",
    "-c:v",
    "mpeg4",
    "-q:v",
    "8",
    "-an",
    "-y",
    mp4
  ]);
  await fs.utimes(png, BROKEN_PNG_SECONDS, BROKEN_PNG_SECONDS);
  await fs.utimes(mp4, BROKEN_MP4_SECONDS, BROKEN_MP4_SECONDS);
  return [BROKEN_PNG_NAME, BROKEN_MP4_NAME];
}

// `large:<n>`: n distinct 8x8 PNGs `large-000001.png` ... in subfolders of 5,000 files, one
// second apart in modification time from 2020-01-01T12:30:00Z back, so the gallery order is
// the order of the numbers. Each file has its own colour (the number as red, green and blue
// bytes), so no two files are duplicates and a scan indexes n assets. Nothing is checked in.
export const LARGE_SEED_MAX = 100_000;
export const LARGE_SEED_FILES_PER_DIRECTORY = 5_000;
const LARGE_PATTERN = /^large:([1-9][0-9]{0,5})$/;

export function largeSeedCount(seed) {
  const match = typeof seed === "string" ? LARGE_PATTERN.exec(seed) : null;
  if (!match) return null;
  const count = Number(match[1]);
  if (count > LARGE_SEED_MAX)
    throw new Error(`The large seed holds at most ${LARGE_SEED_MAX} files: ${seed}`);
  return count;
}

export function largeSeedFile(index) {
  const directory = `part-${String(Math.floor(index / LARGE_SEED_FILES_PER_DIRECTORY)).padStart(2, "0")}`;
  return {
    path: path.join(directory, `large-${String(index + 1).padStart(6, "0")}.png`),
    seconds: CONTROL_SEED_BASE_SECONDS - index,
    color: [index & 0xff, (index >> 8) & 0xff, (index >> 16) & 0xff]
  };
}

async function writeLargeSeed(root, count) {
  const batch = 64;
  for (let start = 0; start < count; start += batch) {
    const writes = [];
    for (let index = start; index < Math.min(count, start + batch); index++) {
      const { path: relative, seconds, color } = largeSeedFile(index);
      const file = path.join(root, relative);
      if (index % LARGE_SEED_FILES_PER_DIRECTORY === 0)
        await fs.mkdir(path.dirname(file), { recursive: true });
      writes.push(
        (async () => {
          await fs.writeFile(file, plainPng(8, color));
          await fs.utimes(file, seconds, seconds);
        })()
      );
    }
    await Promise.all(writes);
  }
}

export function validateSeed(seed) {
  if (!SEEDS.includes(seed) && largeSeedCount(seed) === null)
    throw new Error(
      `Unknown seed ${JSON.stringify(seed)}; expected one of ${SEEDS.join(", ")} or large:<n>`
    );
  return seed;
}

// Callers own `root`: a fresh, empty temporary directory, removed by them even on failure.
// `template` is a directory the caller owns for the life of the session (the driver passes
// `<scratch>/seed-template`, which the scratch cleanup removes): the ffmpeg media of the control
// seeds are encoded into it once and copied from it on every later seeding.
export async function seedMedia(root, seed, { template = null } = {}) {
  validateSeed(seed);
  if ((await fs.readdir(root)).length)
    throw new Error(`Refusing to seed a directory that is not empty: ${root}`);
  if (seed === "empty") return [];
  const large = largeSeedCount(seed);
  if (large !== null) {
    await writeLargeSeed(root, large);
    return (await fs.readdir(root)).sort();
  }
  if (seed === "startup-roots") {
    await writeStartupRootsSeed(root);
    return (await fs.readdir(root)).sort();
  }
  if (seed === "timeline") {
    await writeTimelineSeed(root);
    return (await fs.readdir(root)).sort();
  }
  await copyPngFixtures(root, CONTROL_PNG_PREFIX, CONTROL_PNG_COUNT);
  await createPlayableFixtures(root, CONTROL_PLAYABLE_PREFIX, { template });
  await pinControlSeedOrder(root);
  if (seed === "duplicates") await addControlDuplicate(root);
  if (seed === "broken") await addBrokenFiles(root);
  return (await fs.readdir(root)).sort();
}
