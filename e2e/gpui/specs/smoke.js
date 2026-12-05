import assert from "node:assert/strict";
import { SCREEN } from "../gpui-control-support.js";

// The smoke of `bun run test:e2e:gpui`: a short walk through the real GPUI window, driven with the
// input commands of gpui:control and checked against the application's own snapshot (ADR 0053).
// A spec of the runner (gpui-e2e.js): it exports its name, tier, start scenario and steps.

// The start state of the session: the control seed (seven synthetic files) in a fresh
// temporary media root, the dark theme, English.
export const E2E_SCENARIO = "gallery-default";
export const SEEDED_FILES = 7;

// The controls the smoke points at, as named targets (ADR 0063): the controller asks the
// application where the last frame drew each one, so a change of the layout moves no step.
export const TARGETS = Object.freeze({
  searchField: "@search-field",
  settingsButton: "@settings-button",
  // The first window control, beside the settings button.
  minimizeButton: "@button:window.minimize",
  bulkActionsButton: "@bulk-toggle",
  // The second tile of the control seed's pinned order: control-1.png.
  secondTile: "@tile:1"
});

// Places without a control, in pixels of the 1440x900 window of that start state.
export const PLACES = Object.freeze({
  // Below the tiles: nothing to press and no tooltip.
  blankGallery: Object.freeze({ x: 720, y: 680 }),
  // On the settings page right of its column, beside the unfolded legal texts, for the wheel.
  settingsPage: Object.freeze({ x: 1400, y: 500 })
});
export const SECOND_TILE_FILE = "control-1.png";
export const SETTINGS_TOOLTIP = "Open settings";
export const MINIMIZE_TOOLTIP = "Minimize window";

const at = ({ x, y }) => [String(x), String(y)];
// Mode and count of the selection; later facts of the snapshot (selection.rectangle) are not
// this smoke's business.
const selectionOf = ({ selection }) => ({ mode: selection.mode, count: selection.count });
const scrollbar = (snapshot, name) => snapshot.scrollbars.find((bar) => bar.name === name);

// The smoke. Each step gets `run(command, context)`: `command(name, ...args)`, which performs one gpui:control command of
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
      const over = (await command("move", TARGETS.settingsButton)).snapshot;
      assert.equal(over.window.active, true, "the first input activates the window");
      assert.equal(over.tooltip, SETTINGS_TOOLTIP);
      // Straight from a shown tooltip to the next control: the application is idle only once
      // that control's own tooltip shows, a whole delay later.
      const next = (await command("move", TARGETS.minimizeButton)).snapshot;
      assert.equal(next.tooltip, MINIMIZE_TOOLTIP);
      const away = (await command("move", ...at(PLACES.blankGallery))).snapshot;
      assert.equal(away.tooltip, null);
    }
  },
  {
    name: "a search changes the result count",
    async run(command) {
      const focused = (await command("click", TARGETS.searchField)).snapshot;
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
      const open = (await command("click", TARGETS.secondTile)).snapshot;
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
      const mode = (await command("click", TARGETS.bulkActionsButton)).snapshot;
      assert.deepEqual(selectionOf(mode), { mode: true, count: 0 });
      const all = (await command("keys", "Control", "a")).snapshot;
      assert.deepEqual(selectionOf(all), { mode: true, count: SEEDED_FILES });
      const off = (await command("click", TARGETS.bulkActionsButton)).snapshot;
      assert.deepEqual(selectionOf(off), { mode: false, count: 0 });
    }
  },
  {
    name: "settings open, the page's overlay scrollbar reacts to the wheel, and Escape returns",
    async run(command) {
      const opened = (await command("click", TARGETS.settingsButton)).snapshot;
      assert.equal(opened.view, "settings");
      assert.equal(opened.gallery, null);
      assert.equal(opened.settings.section, "scan");
      assert.equal(
        scrollbar(opened, "settings-page")?.visible,
        false,
        "no bar before the page is scrolled"
      );
      // The About page with both legal texts unfolded is longer than the window. The pointer
      // moved over the page by the clicks shows its bar, so only the length is checked here.
      const about = (await command("click", "@settings-nav:about")).snapshot;
      assert.equal(about.settings.section, "about");
      await command("click", "@button:settings.about.fullLicense");
      const page = (await command("click", "@button:settings.about.privacy")).snapshot;
      assert.equal(page.settings.scrollTop, 0);
      assert.ok(
        scrollbar(page, "settings-page").maxOffset > 0,
        "the page is longer than the window"
      );
      const scrolled = (await command("wheel", ...at(PLACES.settingsPage), "3")).snapshot;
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

export const name = "smoke";
export const tier = "core";
export const scenario = E2E_SCENARIO;
export const steps = SMOKE_STEPS;
