import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  captureWithGalleryBar,
  GALLERY_BAR_CAPTURES,
  GALLERY_BAR_COLORS,
  GALLERY_BAR_MINIMUM_ROWS,
  GALLERY_BAR_STRIP,
  galleryBarProblem,
  galleryBarStripArguments,
  readGalleryBar
} from "./gallery-bar.js";
import { SCREEN } from "./gpui-control-support.js";
import { THEMES } from "./scenarios.js";

// The check compare.js makes on a Tauri capture of the timeline seed, on small strips built
// here: the gallery's background, and WebKit's overlay scrollbar drawn over it at a strength.

// The bar at rest as the captures of 2026-11-28 show it, written out here on its own: columns
// 1432 to 1438 of the outer end row, of the inner end row and of a row of the thumb.
const AT_REST = {
  dark: {
    track: "#141618",
    rows: [
      ["#141618", "#131517", "#111314", "#101213", "#111314", "#131517", "#141618"],
      ["#141618", "#111314", "#232428", "#2c2e31", "#232428", "#111314", "#141618"],
      ["#141618", "#101213", "#2c2e31", "#2c2e31", "#2c2e31", "#101213", "#141618"]
    ]
  },
  light: {
    track: "#f4f6f5",
    rows: [
      ["#f4f6f5", "#f5f7f6", "#f7f9f8", "#f8faf9", "#f7f9f8", "#f5f7f6", "#f4f6f5"],
      ["#f4f6f5", "#f7f9f8", "#dde3df", "#ccd7d0", "#dde3df", "#f7f9f8", "#f4f6f5"],
      ["#f4f6f5", "#f8faf9", "#ccd7d0", "#ccd7d0", "#ccd7d0", "#f8faf9", "#f4f6f5"]
    ]
  }
};
const WIDTH = GALLERY_BAR_STRIP.width;
const rgb = (hex) => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
const blend = (over, under, alpha) =>
  over.map((value, index) => Math.round(under[index] + (value - under[index]) * alpha));
const at = (row, column) => (row * WIDTH + column) * 3;

// A strip of `height` rows in `theme`. `bar` is { first, rows, alpha }: the bar's first row,
// how many rows it has with the line at both ends, and the opacity WebKit draws all of it with;
// without it the strip is background only.
function strip(theme, { height = 80, bar = null } = {}) {
  const track = rgb(AT_REST[theme].track);
  const data = new Uint8Array(WIDTH * height * 3);
  for (let row = 0; row < height; row += 1)
    for (let column = 0; column < WIDTH; column += 1) data.set(track, at(row, column));
  if (bar)
    for (let index = 0; index < bar.rows; index += 1) {
      const pattern = AT_REST[theme].rows[Math.min(index, bar.rows - 1 - index, 2)];
      for (let column = 0; column < WIDTH; column += 1)
        data.set(blend(rgb(pattern[column]), track, bar.alpha), at(bar.first + index, column));
    }
  return { data, width: WIDTH, height };
}

test("the strip is the bar at the gallery's right edge with the background on both sides", () => {
  const { left, top, width, height } = GALLERY_BAR_STRIP;
  // The thumb is 3 px wide, 3 px from the right edge, with a 1 px line around it.
  assert.equal(left, SCREEN.width - 3 - 3 - 1 - 1);
  assert.equal(width, 1 + 1 + 3 + 1 + 1);
  assert.equal(top + height, SCREEN.height);
  assert.ok(top > 0);
  assert.deepEqual(galleryBarStripArguments("capture.png"), [
    "capture.png",
    "-crop",
    "7x803+1432+97",
    "+repage",
    "-depth",
    "8",
    "rgb:-"
  ]);
});

test("the colours are the theme tokens of the style sheet and the bar the captures show", () => {
  const css = fs.readFileSync(
    fileURLToPath(new URL("../../src/styles.css", import.meta.url)),
    "utf8"
  );
  assert.deepEqual(Object.keys(GALLERY_BAR_COLORS).sort(), [...THEMES].sort());
  for (const theme of THEMES) {
    const colors = GALLERY_BAR_COLORS[theme];
    // `scrollbar-color: var(--border-strong) transparent` on `.gallery-scroll`.
    const tokens = new RegExp(
      `\\[data-theme="${theme}"\\] \\{[^}]*?--border-strong: (#[0-9a-f]{6});`
    );
    assert.equal(tokens.exec(css)?.[1], colors.thumb, `${theme} thumb`);
    // The page's background, `--bg-1`, is `--color-base-200` of the theme.
    const palette = new RegExp(`name: "${theme}";[^}]*?--color-base-200: (#[0-9a-f]{6});`);
    assert.equal(palette.exec(css)?.[1], colors.track, `${theme} background`);
    const [outer, inner, body] = AT_REST[theme].rows;
    assert.equal(colors.track, AT_REST[theme].track);
    assert.deepEqual([colors.line, colors.thumb], body.slice(1, 3));
    assert.deepEqual(colors.ends, [outer.slice(1, 4), inner.slice(1, 4)]);
  }
  assert.match(
    css,
    /\.gallery-scroll, \.panel-scroll \{[^}]*scrollbar-color: var\(--border-strong\) transparent;/
  );
  assert.match(css, /--bg-1: var\(--color-base-200\);/);
});

for (const theme of THEMES) {
  test(`${theme}: a bar at rest is accepted wherever it stands`, () => {
    for (const bar of [
      { first: 6, rows: 62, alpha: 1 },
      { first: 0, rows: GALLERY_BAR_MINIMUM_ROWS + 2, alpha: 1 },
      { first: 40, rows: 40, alpha: 1 }
    ]) {
      const reading = readGalleryBar(strip(theme, { bar }), theme);
      assert.equal(reading.state, "full", JSON.stringify(bar));
      assert.equal(reading.strength, 1);
      assert.equal(reading.rows, bar.rows);
      assert.equal(reading.first, bar.first);
      assert.equal(reading.color, GALLERY_BAR_COLORS[theme].thumb);
      assert.equal(galleryBarProblem(reading, theme), null);
    }
  });

  test(`${theme}: a capture without the bar fails as a timing artefact`, () => {
    const reading = readGalleryBar(strip(theme), theme);
    assert.deepEqual(reading, { state: "absent", strength: 0, rows: 0 });
    const problem = galleryBarProblem(reading, theme);
    assert.match(problem, /shows no overlay scrollbar on the gallery/);
    assert.match(problem, /timing artefact of the capture/);
    assert.match(problem, /run the scenario again/);
  });

  test(`${theme}: a half faded bar fails and says how strong it was`, () => {
    const reading = readGalleryBar(
      strip(theme, { bar: { first: 6, rows: 62, alpha: 0.5 } }),
      theme
    );
    assert.equal(reading.state, "faded");
    assert.ok(Math.abs(reading.strength - 0.5) < 0.03, String(reading.strength));
    const problem = galleryBarProblem(reading, theme);
    assert.match(problem, /at about (4[89]|5[012])% of its strength/);
    assert.ok(problem.includes(`${reading.color} in its middle`));
    assert.ok(problem.includes(`the bar at rest is ${GALLERY_BAR_COLORS[theme].thumb}`));
    assert.match(problem, /timing artefact of the capture/);
    assert.match(problem, /run the scenario again/);
    assert.doesNotMatch(problem, /drawn differently/);
  });

  test(`${theme}: a bar a pixel value short of its colour is not recorded as ok`, () => {
    for (const alpha of [0.97, 0.9, 0.75, 0.2, 0.05]) {
      const reading = readGalleryBar(strip(theme, { bar: { first: 6, rows: 62, alpha } }), theme);
      assert.equal(reading.state, "faded", String(alpha));
      assert.ok(Math.abs(reading.strength - alpha) < 0.03, `${alpha}: ${reading.strength}`);
      assert.match(galleryBarProblem(reading, theme), /timing artefact/);
    }
  });

  test(`${theme}: one pixel of the bar off its value is enough, wherever it lies`, () => {
    const bar = { first: 6, rows: 62, alpha: 1 };
    // Each pixel of the two end rows, of the row after them and of the middle row, in turn.
    for (const row of [6, 7, 8, 37, 65, 66, 67])
      for (let column = 1; column < WIDTH - 1; column += 1) {
        const picture = strip(theme, { bar });
        picture.data[at(row, column) + 1] += 1;
        const reading = readGalleryBar(picture, theme);
        assert.equal(reading.state, "faded", `row ${row}, column ${column}`);
        assert.ok(reading.strength <= 0.99);
      }
  });

  test(`${theme}: a strip that is not the gallery's background is not called a timing artefact`, () => {
    const other = THEMES.find((name) => name !== theme);
    const foreign = readGalleryBar(strip(other, { bar: { first: 6, rows: 62, alpha: 1 } }), theme);
    assert.equal(foreign.state, "unreadable");
    assert.ok(foreign.detail.includes(`${AT_REST[other].track} beside the bar in row 0`));
    // Something drawn over the column right of the bar.
    const covered = strip(theme, { bar: { first: 6, rows: 62, alpha: 1 } });
    covered.data.set([1, 2, 3], at(50, WIDTH - 1));
    assert.match(readGalleryBar(covered, theme).detail, /#010203 beside the bar in row 50/);
    const short = readGalleryBar(
      strip(theme, { bar: { first: 6, rows: GALLERY_BAR_MINIMUM_ROWS + 1, alpha: 1 } }),
      theme
    );
    assert.equal(short.state, "unreadable");
    assert.match(short.detail, /too few for a scrollbar/);
    for (const reading of [foreign, short]) {
      const problem = galleryBarProblem(reading, theme);
      assert.match(problem, /cannot be checked for WebKit's overlay scrollbar/);
      assert.match(problem, /GALLERY_BAR_COLORS/);
      assert.doesNotMatch(problem, /timing artefact/);
    }
  });
}

test("the corners of the thumb a value short are a bar that still appears", () => {
  // The capture of gallery-timeline-light-focus of 2026-11-28 that had another signature: the
  // middle of the thumb at its colour, its four corner pixels at #dee4e0 instead of #dde3df.
  const picture = strip("light", { height: 140, bar: { first: 6, rows: 122, alpha: 1 } });
  for (const row of [7, 126])
    for (const column of [2, 4]) picture.data.set(rgb("#dee4e0"), at(row, column));
  const reading = readGalleryBar(picture, "light");
  assert.equal(reading.state, "faded");
  assert.equal(reading.strength, 0.99);
  assert.equal(reading.color, "#ccd7d0");
  const problem = galleryBarProblem(reading, "light");
  assert.match(problem, /at about 99% of its strength/);
  assert.match(problem, /timing artefact/);
  // What to look at when it is not the timing after all.
  assert.match(problem, /drawn differently by the installed WebKitGTK/);
});

test("the longest run of the bar's column is read, not a stray row", () => {
  const picture = strip("dark", { bar: { first: 30, rows: 40, alpha: 1 } });
  // One odd pixel above the bar, as a tick or a label's edge would leave.
  picture.data.set([255, 0, 0], at(3, 3));
  const reading = readGalleryBar(picture, "dark");
  assert.equal(reading.state, "full");
  assert.equal(reading.first, 30);
});

// A capture over screenshots that show the bar at the given strengths, one after the other.
async function capture(theme, alphas) {
  const retakes = [];
  let taken = 0;
  const result = await captureWithGalleryBar({
    screenshot: async () => {
      const alpha = alphas[taken];
      taken += 1;
      assert.notEqual(alpha, undefined, "more screenshots than the bar allows");
      return { file: `screen-${taken}.png`, alpha };
    },
    read: async ({ alpha }) =>
      readGalleryBar(strip(theme, alpha ? { bar: { first: 6, rows: 62, alpha } } : {}), theme),
    theme,
    onRetake: (reading) => retakes.push(reading.strength)
  });
  return { ...result, retakes };
}

for (const theme of THEMES) {
  test(`${theme}: a screenshot with the bar at rest is the capture`, async () => {
    const result = await capture(theme, [1]);
    assert.equal(result.problem, null);
    assert.equal(result.taken, 1);
    assert.equal(result.shot.file, "screen-1.png");
    assert.deepEqual(result.retakes, []);
  });

  test(`${theme}: a bar that still appears is captured once more, and that capture counts`, async () => {
    const result = await capture(theme, [0.95, 1]);
    assert.equal(result.problem, null);
    assert.equal(result.taken, 2);
    assert.equal(result.shot.file, "screen-2.png");
    assert.equal(result.reading.state, "full");
    assert.equal(result.retakes.length, 1);
    assert.ok(Math.abs(result.retakes[0] - 0.95) < 0.03);
  });

  test(`${theme}: a bar that fades fails with the last screenshot and no third one`, async () => {
    assert.equal(GALLERY_BAR_CAPTURES, 2);
    const result = await capture(theme, [0.84, 0.58, 1]);
    assert.equal(result.taken, 2);
    assert.equal(result.shot.file, "screen-2.png");
    assert.match(result.problem, /at about 5[5-9]% of its strength/);
    assert.match(result.problem, /timing artefact/);
    assert.equal(result.retakes.length, 1);
  });

  test(`${theme}: a missing bar fails at once`, async () => {
    const result = await capture(theme, [0, 1]);
    assert.equal(result.taken, 1);
    assert.match(result.problem, /shows no overlay scrollbar/);
    assert.deepEqual(result.retakes, []);
  });
}

test("a strip that cannot be read fails at once", async () => {
  let taken = 0;
  const result = await captureWithGalleryBar({
    screenshot: async () => {
      taken += 1;
      return { file: "screen.png" };
    },
    read: async () => readGalleryBar(strip("light"), "dark"),
    theme: "dark"
  });
  assert.equal(taken, 1);
  assert.match(result.problem, /cannot be checked/);
});

test("a strip of the wrong shape and an unknown theme are refused", () => {
  const picture = strip("dark");
  assert.throws(() => readGalleryBar(picture, "sepia"), /Unknown theme sepia/);
  for (const broken of [
    null,
    { ...picture, height: picture.height + 1 },
    { ...picture, width: WIDTH - 1 },
    { ...picture, data: picture.data.subarray(1) },
    { data: picture.data, width: String(WIDTH), height: picture.height }
  ])
    assert.throws(() => readGalleryBar(broken, "dark"), /A strip is \{ data, width: 7, height \}/);
});
