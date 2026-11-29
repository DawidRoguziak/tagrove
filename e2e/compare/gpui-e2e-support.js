import assert from "node:assert/strict";
import { SCREEN } from "./gpui-control-support.js";

// The steps and pure parts of `bun run test:e2e:gpui` (gpui-e2e.js): a short smoke through the
// real GPUI window, driven with the input commands of gpui:control and checked against the
// application's own snapshot (ADR 0053). Nothing here starts a process.

// The start state of the session: the control seed (seven synthetic files) in a fresh
// temporary media root, the dark theme, English.
export const E2E_SCENARIO = "gallery-default";
export const SEEDED_FILES = 7;

// Where the smoke points, in pixels of the 1440x900 window of that start state. The window has
// no DOM to look a control up in; these places are fixed by the layout the comparison
// scenarios capture.
export const TARGETS = Object.freeze({
  searchField: Object.freeze({ x: 600, y: 26 }),
  settingsButton: Object.freeze({ x: 1284, y: 26 }),
  // The first window control, beside the settings button.
  minimizeButton: Object.freeze({ x: 1340, y: 26 }),
  bulkActionsButton: Object.freeze({ x: 1158, y: 74 }),
  // The second tile of the control seed's pinned order: control-1.png.
  secondTile: Object.freeze({ x: 363, y: 227 }),
  // Below the tiles: nothing to press and no tooltip.
  blankGallery: Object.freeze({ x: 720, y: 680 }),
  settingsPage: Object.freeze({ x: 720, y: 500 })
});
export const SECOND_TILE_FILE = "control-1.png";
export const SETTINGS_TOOLTIP = "Open settings";
export const MINIMIZE_TOOLTIP = "Minimize window";

const usage = "Usage: bun run test:e2e:gpui [--list]";

export function parseE2eArguments(args) {
  if (args.length === 0) return { list: false };
  if (args.length === 1 && args[0] === "--list") return { list: true };
  throw new Error(`Unknown arguments ${JSON.stringify(args)}. ${usage}`);
}

// The file name stem of a failed step's evidence: failed-03-a-search-changes-the-result-count.
export function evidenceStem(index, name) {
  const slug = String(name)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 60);
  return `failed-${String(index + 1).padStart(2, "0")}-${slug || "step"}`;
}

const at = ({ x, y }) => [String(x), String(y)];
const scrollbar = (snapshot, name) => snapshot.scrollbars.find((bar) => bar.name === name);

// The smoke. Each step gets `run(command, ...args)`, which performs one gpui:control command of
// the session and resolves to its value; an input command's value carries the snapshot taken
// once the application was idle again, so no step sleeps.
export const SMOKE_STEPS = Object.freeze([
  {
    name: "the gallery shows the seeded tiles",
    async run(command) {
      const { idle, snapshot } = await command("probe");
      assert.equal(idle, true, "the session starts idle");
      assert.equal(snapshot.view, "gallery");
      assert.deepEqual(
        { width: snapshot.window.width, height: snapshot.window.height },
        { width: SCREEN.width, height: SCREEN.height }
      );
      assert.equal(snapshot.library.results, SEEDED_FILES);
      assert.equal(snapshot.library.scanRoots, 1);
      assert.equal(snapshot.gallery.tiles, SEEDED_FILES);
      assert.equal(snapshot.gallery.thumbnailsPending, 0);
      assert.deepEqual(snapshot.dialogs, []);
      assert.equal(snapshot.lightbox, null);
    }
  },
  {
    name: "a tooltip appears on hover and goes when the pointer leaves",
    async run(command) {
      const over = (await command("move", ...at(TARGETS.settingsButton))).snapshot;
      assert.equal(over.window.active, true, "the first input activates the window");
      assert.equal(over.tooltip, SETTINGS_TOOLTIP);
      // Straight from a shown tooltip to the next control: the application is idle only once
      // that control's own tooltip shows, a whole delay later.
      const next = (await command("move", ...at(TARGETS.minimizeButton))).snapshot;
      assert.equal(next.tooltip, MINIMIZE_TOOLTIP);
      const away = (await command("move", ...at(TARGETS.blankGallery))).snapshot;
      assert.equal(away.tooltip, null);
    }
  },
  {
    name: "a search changes the result count",
    async run(command) {
      const focused = (await command("click", ...at(TARGETS.searchField))).snapshot;
      assert.ok(
        focused.focus.includes("TextInput"),
        `the search field has the focus: ${focused.focus}`
      );
      const typed = (await command("type", "zzz")).snapshot;
      assert.equal(typed.search.text, "zzz");
      assert.equal(typed.library.results, SEEDED_FILES, "typing alone applies nothing");
      const applied = (await command("keys", "Enter")).snapshot;
      assert.equal(applied.library.results, 0);
      assert.equal(applied.gallery.tiles, 0);
      await command("keys", "Control", "a");
      const cleared = (await command("keys", "Backspace")).snapshot;
      assert.equal(cleared.search.text, "");
      const restored = (await command("keys", "Enter")).snapshot;
      assert.equal(restored.library.results, SEEDED_FILES);
      assert.equal(restored.gallery.thumbnailsPending, 0);
    }
  },
  {
    name: "a tile opens in the lightbox and Escape leaves it",
    async run(command) {
      const open = (await command("click", ...at(TARGETS.secondTile))).snapshot;
      assert.deepEqual(open.dialogs, ["lightbox"]);
      assert.equal(open.lightbox?.fileName, SECOND_TILE_FILE);
      assert.equal(open.lightbox.index, 1);
      assert.equal(open.lightbox.media, "ready", "idle means the original is decoded");
      assert.equal(open.layers.modal, true);
      assert.ok(
        open.focus.some((context) => context.includes("Lightbox")),
        `${open.focus}`
      );
      const closed = (await command("keys", "Escape")).snapshot;
      assert.equal(closed.lightbox, null);
      assert.deepEqual(closed.dialogs, []);
      assert.equal(closed.layers.open, 0);
    }
  },
  {
    name: "Ctrl+A selects every result in selection mode",
    async run(command) {
      const mode = (await command("click", ...at(TARGETS.bulkActionsButton))).snapshot;
      assert.deepEqual(mode.selection, { mode: true, count: 0 });
      const all = (await command("keys", "Control", "a")).snapshot;
      assert.deepEqual(all.selection, { mode: true, count: SEEDED_FILES });
      const off = (await command("click", ...at(TARGETS.bulkActionsButton))).snapshot;
      assert.deepEqual(off.selection, { mode: false, count: 0 });
    }
  },
  {
    name: "settings open, the page's overlay scrollbar reacts to the wheel, and Escape returns",
    async run(command) {
      const page = (await command("click", ...at(TARGETS.settingsButton))).snapshot;
      assert.equal(page.view, "settings");
      assert.equal(page.gallery, null);
      assert.equal(page.settings.scrollTop, 0);
      const rest = scrollbar(page, "settings-page");
      assert.equal(rest?.visible, false, "no bar before the page is scrolled");
      assert.ok(rest.maxOffset > 0, "the page is longer than the window");
      const scrolled = (await command("wheel", ...at(TARGETS.settingsPage), "3")).snapshot;
      assert.ok(scrolled.settings.scrollTop > 0, `scrolled: ${scrolled.settings.scrollTop}`);
      const bar = scrollbar(scrolled, "settings-page");
      assert.equal(bar?.visible, true, "the bar shows after a wheel turn");
      assert.equal(bar.offset, scrolled.settings.scrollTop);
      const back = (await command("keys", "Escape")).snapshot;
      assert.equal(back.view, "gallery");
      assert.equal(back.settings, null);
      assert.equal(back.library.results, SEEDED_FILES);
    }
  }
]);

// Runs the steps in order and stops at the first that fails. `evidence(index, step, error)` is
// called for the failed step before anything else happens to the session; what it throws is
// noted and never hides the step's own error. `now` is the clock.
export async function runSteps(
  steps,
  command,
  { evidence = async () => {}, report = () => {}, now = Date.now } = {}
) {
  const results = [];
  for (const [index, step] of steps.entries()) {
    const started = now();
    try {
      await step.run(command);
      results.push({ name: step.name, ok: true, ms: now() - started });
    } catch (error) {
      const result = {
        name: step.name,
        ok: false,
        ms: now() - started,
        error: String(error?.message ?? error)
      };
      try {
        result.evidence = await evidence(index, step, error);
      } catch (evidenceError) {
        result.evidenceError = String(evidenceError?.message ?? evidenceError);
      }
      results.push(result);
      report(result, index);
      break;
    }
    report(results.at(-1), index);
  }
  return {
    ok: results.length === steps.length && results.every((result) => result.ok),
    results,
    skipped: steps.slice(results.length).map((step) => step.name)
  };
}

// One line a step, in the form of the Test Anything Protocol.
export function formatResult(result, index) {
  const status = result.ok ? "ok" : "not ok";
  const lines = [`${status} ${index + 1} - ${result.name} (${result.ms} ms)`];
  if (!result.ok) {
    for (const line of result.error.split("\n")) lines.push(`  # ${line}`);
    if (result.evidence) lines.push(`  # evidence: ${result.evidence}`);
    if (result.evidenceError) lines.push(`  # no evidence: ${result.evidenceError}`);
  }
  return lines.join("\n");
}
