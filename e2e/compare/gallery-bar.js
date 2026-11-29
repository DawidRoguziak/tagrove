import { SCREEN } from "./gpui-control-support.js";

// WebKit's overlay scrollbar in a Tauri capture of the gallery (compare.js, the `timeline` seed).
//
// The gallery of the Tauri application scrolls natively, and WebKitGTK draws its overlay
// scrollbar over it only for a while after a pointer move over the gallery: the bar appears
// within about a second, rests for two and then fades out (ADR 0049). The timeline scenarios
// wake it with their last native pointer move and are captured while it rests. A capture taken
// outside that time shows a paler bar or none, and its pixels, and with them its signature in
// result.json, would say more about the timing of the run than about the application.
// Everything here is pure: compare.js reads the strip out of the screenshot and asks.

// Where the gallery begins below the title bar and the tools row of the 1440x900 window.
const GALLERY_TOP = 97;
// The thumb is 3 px wide and 3 px from the right edge of the window, with a 1 px line around
// it: columns 1434 to 1436, the line in 1433 and 1437. The strip read from a capture is those
// five columns and one more on either side, 1432 and 1438, which are the gallery's background
// at every row (the timeline's rail ends 24 px from the edge).
export const GALLERY_BAR_STRIP = Object.freeze({
  left: SCREEN.width - 8,
  top: GALLERY_TOP,
  width: 7,
  height: SCREEN.height - GALLERY_TOP
});
const CENTRE = 3;
// The bar at rest, per theme. `track` is what lies beside it, `--color-base-200` of
// src/styles.css (the page's background), and `thumb` is `--border-strong`, the
// `scrollbar-color` of `.gallery-scroll`; gallery-bar.test.js keeps the two in step with the
// style sheet. The rest is how WebKitGTK 2.54 draws a thumb of that colour, read from the
// captures of the six timeline scenarios: `line` is the 1 px line beside the thumb, and `ends`
// are the two rows at either end of the bar, the outer one first, each from the line's column
// to the middle of the thumb (the other half mirrors it): the line closing around a thumb with
// rounded corners.
export const GALLERY_BAR_COLORS = Object.freeze({
  dark: Object.freeze({
    track: "#141618",
    thumb: "#2c2e31",
    line: "#101213",
    ends: Object.freeze([
      Object.freeze(["#131517", "#111314", "#101213"]),
      Object.freeze(["#111314", "#232428", "#2c2e31"])
    ])
  }),
  light: Object.freeze({
    track: "#f4f6f5",
    thumb: "#ccd7d0",
    line: "#f8faf9",
    ends: Object.freeze([
      Object.freeze(["#f5f7f6", "#f7f9f8", "#f8faf9"]),
      Object.freeze(["#f7f9f8", "#dde3df", "#ccd7d0"])
    ])
  })
});
// The shortest thumb WebKitGTK was seen to draw (ADR 0049). Fewer rows are not a scrollbar.
export const GALLERY_BAR_MINIMUM_ROWS = 28;

const channels = (hex) => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
const hex = (rgb) => `#${rgb.map((value) => value.toString(16).padStart(2, "0")).join("")}`;
const same = (a, b) => a[0] === b[0] && a[1] === b[1] && a[2] === b[2];
// A row of the bar from its left half: the five columns from line to line.
const mirrored = ([outer, inner, centre]) => [outer, inner, centre, inner, outer].map(channels);

// The `magick` arguments that write the strip of a capture as raw 8-bit RGB to standard output.
export function galleryBarStripArguments(file) {
  const { left, top, width, height } = GALLERY_BAR_STRIP;
  return [file, "-crop", `${width}x${height}+${left}+${top}`, "+repage", "-depth", "8", "rgb:-"];
}

// What a strip of a capture shows of the bar. `strip` is { data, width, height } with 8-bit RGB
// rows as wide as GALLERY_BAR_STRIP. The bar is the longest run of rows in which the middle of
// the thumb differs from the background beside it. It is
//   "full"       when every pixel of that run is the pixel of the bar at rest: the thumb, the
//                line around it and the two rows at either end;
//   "faded"      when any pixel is not: `strength` is how far the middle of the run is on the
//                way from the background (0) to the thumb's colour (1), and at most 0.99;
//   "absent"     when no row differs;
//   "unreadable" when a column beside the bar is not the theme's background, or the run is too
//                short to be a scrollbar: the capture does not show the gallery this check
//                knows.
// Every pixel is asked for on purpose. The private display draws the same pixels in every run,
// and the last pixels to settle while the bar appears are the corners of the thumb, not its
// middle: a capture of 2026-11-28 held the bar with its middle at full colour and those four
// corner pixels one value short, and with them another signature.
export function readGalleryBar(strip, theme) {
  if (!Object.hasOwn(GALLERY_BAR_COLORS, theme)) throw new Error(`Unknown theme ${theme}`);
  const { data, width, height } = strip ?? {};
  if (
    width !== GALLERY_BAR_STRIP.width ||
    !Number.isInteger(height) ||
    height < 1 ||
    data?.length !== width * height * 3
  )
    throw new Error(
      `A strip is { data, width: ${GALLERY_BAR_STRIP.width}, height } with three bytes a pixel.`
    );
  const colors = GALLERY_BAR_COLORS[theme];
  const thumb = channels(colors.thumb);
  const track = channels(colors.track);
  const body = mirrored([colors.line, colors.thumb, colors.thumb]);
  const ends = colors.ends.map(mirrored);
  const pixel = (row, column) => {
    const at = (row * width + column) * 3;
    return [data[at], data[at + 1], data[at + 2]];
  };

  let run = null;
  let current = null;
  for (let row = 0; row < height; row += 1) {
    for (const column of [0, width - 1]) {
      const beside = pixel(row, column);
      if (!same(beside, track))
        return {
          state: "unreadable",
          strength: null,
          detail: `${hex(beside)} beside the bar in row ${row}, where the ${theme} theme has ${hex(track)}`
        };
    }
    if (same(pixel(row, CENTRE), track)) {
      current = null;
      continue;
    }
    current = current ? { first: current.first, last: row } : { first: row, last: row };
    if (!run || current.last - current.first > run.last - run.first) run = current;
  }
  if (!run) return { state: "absent", strength: 0, rows: 0 };

  const rows = run.last - run.first + 1;
  const color = pixel(Math.floor((run.first + run.last) / 2), CENTRE);
  // How far the colour lies on the way from the background to the thumb's colour.
  const span = thumb.map((value, index) => value - track[index]);
  const along = color.reduce((sum, value, index) => sum + (value - track[index]) * span[index], 0);
  const strength = Math.min(
    Math.max(along / span.reduce((sum, value) => sum + value * value, 0), 0),
    1
  );
  // The rows of the bar at rest, by their distance from its nearer end.
  let atRest = true;
  for (let row = run.first; row <= run.last && atRest; row += 1) {
    const expected = ends[Math.min(row - run.first, run.last - row)] ?? body;
    atRest = expected.every((value, index) => same(pixel(row, index + 1), value));
  }
  const reading = { rows, first: run.first, color: hex(color) };
  if (!atRest) return { state: "faded", strength: Math.min(strength, 0.99), ...reading };
  // The line closes the bar above and below the thumb.
  if (rows - 2 < GALLERY_BAR_MINIMUM_ROWS)
    return {
      state: "unreadable",
      strength: null,
      detail: `a bar of ${rows} rows, too few for a scrollbar`,
      ...reading
    };
  return { state: "full", strength: 1, ...reading };
}

// Why a capture with that reading must not be recorded, or null when the bar is at rest. A
// paler or missing bar is named for what it is: an artefact of when the screenshot was taken,
// cured by running the scenario again.
export function galleryBarProblem(reading, theme) {
  if (reading.state === "full") return null;
  const full = GALLERY_BAR_COLORS[theme].thumb;
  const artefact =
    "This is a timing artefact of the capture, not a difference between the applications: " +
    "run the scenario again.";
  if (reading.state === "absent")
    return (
      "The Tauri capture shows no overlay scrollbar on the gallery. WebKit draws it only for " +
      `a short time after a pointer move, and the screenshot was taken outside it. ${artefact}`
    );
  if (reading.state === "faded")
    return (
      "The Tauri capture shows WebKit's overlay scrollbar on the gallery at about " +
      `${Math.round(reading.strength * 100)}% of its strength (${reading.color} in its middle, ` +
      `where the bar at rest is ${full}): the screenshot was taken while the bar appeared or ` +
      `faded. ${artefact}` +
      (reading.strength >= 0.99
        ? " A bar that is this close in every run is drawn differently by the installed " +
          "WebKitGTK: read GALLERY_BAR_COLORS in e2e/compare/gallery-bar.js against a capture."
        : "")
    );
  return (
    "The Tauri capture cannot be checked for WebKit's overlay scrollbar on the gallery: " +
    `${reading.detail}. The scenario is not in the state the check knows, or the theme's colours ` +
    "changed (GALLERY_BAR_COLORS in e2e/compare/gallery-bar.js)."
  );
}

// How many screenshots one capture may take. For most of a second after the move that woke it
// the bar is still appearing, and a screenshot that comes early shows it short of its pixels
// (measured: 88 to 97% between 0.54 and 0.71 s after the move, and the corners of the thumb a
// value short as late as 0.95 s; docs/development/testing.md, "Timeline scenarios"). A second
// screenshot, a third of a second later, then shows it at rest. One that still does not is of a
// bar that fades, and no further screenshot would find it stronger.
export const GALLERY_BAR_CAPTURES = 2;

// Screenshots for a capture that must hold the bar at full strength. `screenshot` takes one and
// `read` gives its reading (readGalleryBar). A paler bar gets one more screenshot, announced
// through `onRetake`; a missing bar and a strip that cannot be read get none, since time would
// not change them. Returns the last screenshot with its reading, how many were taken, and the
// problem of that last one, or null when it holds the bar: nothing is ever accepted that
// readGalleryBar did not call "full".
export async function captureWithGalleryBar({ screenshot, read, theme, onRetake = () => {} }) {
  for (let taken = 1; ; taken += 1) {
    const shot = await screenshot();
    const reading = await read(shot);
    if (reading.state === "faded" && taken < GALLERY_BAR_CAPTURES) {
      onRetake(reading);
      continue;
    }
    return { shot, reading, taken, problem: galleryBarProblem(reading, theme) };
  }
}
