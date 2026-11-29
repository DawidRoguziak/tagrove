import assert from "node:assert/strict";
import { test } from "node:test";
import { SCREEN, validateRequest } from "./gpui-control-support.js";
import {
  E2E_SCENARIO,
  evidenceStem,
  formatResult,
  MINIMIZE_TOOLTIP,
  parseE2eArguments,
  runSteps,
  SECOND_TILE_FILE,
  SEEDED_FILES,
  SETTINGS_TOOLTIP,
  SMOKE_STEPS,
  TARGETS
} from "./gpui-e2e-support.js";
import { loadCatalog, requireScenario } from "./scenarios.js";

// The session test of `bun run test:e2e:gpui` without a display: its steps run against a small
// stand-in for the window, which answers each gpui:control command the way the application was
// seen to, so a changed step or a wrong answer shows here before a real session is started.

const near = (target, x, y) => Math.abs(target.x - x) <= 4 && Math.abs(target.y - y) <= 4;

// The controls of the stand-in that have a tooltip.
const TOOLTIPS = [
  [TARGETS.settingsButton, SETTINGS_TOOLTIP],
  [TARGETS.minimizeButton, MINIMIZE_TOOLTIP]
];

// A stand-in for one session: it accepts only valid commands and keeps the few facts the smoke
// reads. `faults` switches single behaviours off.
function standIn(faults = {}) {
  const state = {
    view: "gallery",
    active: false,
    tooltip: null,
    field: false,
    allSelected: false,
    text: "",
    applied: "",
    mode: false,
    count: 0,
    lightbox: false,
    scrollTop: 0,
    bar: false
  };
  const commands = [];
  const snapshot = () => {
    const results = state.applied === "" ? SEEDED_FILES : 0;
    const settings = state.view === "settings";
    return {
      view: state.view,
      window: { width: SCREEN.width, height: SCREEN.height, active: state.active },
      focus: state.lightbox
        ? ["UiLayers Shell", "UiModal Lightbox"]
        : [
            "UiLayers Shell",
            ...(settings ? [] : ["Gallery"]),
            ...(state.field ? ["TextInput"] : [])
          ],
      layers: { open: Number(state.lightbox || settings || state.mode), modal: state.lightbox },
      tooltip: state.tooltip,
      scrollbars: [
        ...(settings
          ? [
              {
                name: "settings-page",
                visible: state.bar,
                offset: state.scrollTop,
                maxOffset: 1230
              }
            ]
          : []),
        ...(state.lightbox
          ? [{ name: "lightbox-panel", visible: false, offset: 0, maxOffset: 0 }]
          : [])
      ],
      library: { results, loading: false, failed: false, scanRoots: 1 },
      search: { text: state.text, favoritesOnly: false, invalid: false },
      selection: { mode: state.mode, count: state.count },
      dialogs: state.lightbox ? ["lightbox"] : [],
      gallery: settings
        ? null
        : { tileSize: 188, scrollTop: 0, maxScroll: 0, tiles: results, thumbnailsPending: 0 },
      settings: settings ? { section: "scan", scrollTop: state.scrollTop, locked: false } : null,
      lightbox: state.lightbox
        ? { assetId: 4, index: 1, fileName: SECOND_TILE_FILE, kind: "image", media: "ready" }
        : null
    };
  };
  const key = (keys) => {
    const chord = keys.join("+");
    if (chord === "Enter" && state.field && !faults.searchNeverApplies) state.applied = state.text;
    else if (chord === "Control+a" && state.field) state.allSelected = true;
    else if (chord === "Control+a" && state.mode) state.count = SEEDED_FILES;
    else if (chord === "Backspace" && state.field && state.allSelected) state.text = "";
    else if (chord === "Escape" && state.lightbox) state.lightbox = false;
    else if (chord === "Escape" && state.view === "settings") {
      state.view = "gallery";
      state.scrollTop = 0;
      state.bar = false;
    }
    if (chord !== "Control+a") state.allSelected = false;
  };
  const click = (x, y) => {
    state.field = false;
    if (near(TARGETS.searchField, x, y)) state.field = true;
    else if (near(TARGETS.secondTile, x, y)) state.lightbox = true;
    else if (near(TARGETS.bulkActionsButton, x, y)) {
      state.mode = !state.mode;
      state.count = 0;
    } else if (near(TARGETS.settingsButton, x, y)) state.view = "settings";
  };
  const command = async (name, ...args) => {
    validateRequest({ command: name, args });
    commands.push([name, ...args]);
    if (name === "probe") return { idle: true, busy: [], snapshot: snapshot() };
    state.active = true;
    const [x, y] = args.map(Number);
    if (name === "move") {
      const text = TOOLTIPS.find(([target]) => near(target, x, y))?.[1] ?? null;
      // `idleBeforeTheNextTooltip`: a move from a shown tooltip is answered before the next
      // control's tooltip shows, as an idle rule that asks only whether some tooltip shows does.
      const early = faults.idleBeforeTheNextTooltip && state.tooltip !== null;
      state.tooltip = faults.noTooltip || early ? null : text;
    } else state.tooltip = null;
    if (name === "click") click(x, y);
    if (name === "type") state.text += args[0];
    if (name === "keys") key(args);
    if (name === "wheel" && state.view === "settings") {
      state.scrollTop = Math.max(0, state.scrollTop + Number(args[2]) * 60);
      state.bar = true;
    }
    return { command: name, idle: true, waitedMs: 1, snapshot: snapshot() };
  };
  return { command, commands };
}

test("the arguments are nothing or --list", () => {
  assert.deepEqual(parseE2eArguments([]), { list: false });
  assert.deepEqual(parseE2eArguments(["--list"]), { list: true });
  for (const args of [["--watch"], ["--list", "--list"], ["gallery-default"]])
    assert.throws(
      () => parseE2eArguments(args),
      /Unknown arguments .* Usage: bun run test:e2e:gpui/
    );
});

test("the smoke starts from a scenario of the catalogue and points inside the window", async () => {
  const scenario = requireScenario(await loadCatalog(), E2E_SCENARIO);
  assert.equal(scenario.seed, "control", "the seven synthetic files of the control seed");
  assert.equal(scenario.theme, "dark");
  for (const [name, target] of Object.entries(TARGETS)) {
    assert.ok(Number.isInteger(target.x) && target.x >= 0 && target.x < SCREEN.width, name);
    assert.ok(Number.isInteger(target.y) && target.y >= 0 && target.y < SCREEN.height, name);
  }
  const names = SMOKE_STEPS.map((step) => step.name);
  assert.equal(new Set(names).size, names.length);
  assert.equal(names.length, 6);
});

test("the smoke passes on a window that behaves, with valid commands only", async () => {
  const window = standIn();
  let ticks = 0;
  const now = () => {
    ticks += 5;
    return ticks;
  };

  const outcome = await runSteps(SMOKE_STEPS, window.command, { now });

  assert.deepEqual(
    outcome.results.filter((result) => !result.ok),
    []
  );
  assert.equal(outcome.ok, true);
  assert.deepEqual(outcome.skipped, []);
  assert.ok(outcome.results.every((result) => result.ms === 5));
  // What the task asks the smoke to drive: a tooltip by hover, a typed search, the lightbox by a
  // tile and back by Escape, Ctrl+A in selection mode, settings with a wheel turn and back.
  const used = new Set(window.commands.map(([name]) => name));
  assert.deepEqual([...used].sort(), ["click", "keys", "move", "probe", "type", "wheel"]);
  assert.ok(
    window.commands.some(([name, ...keys]) => name === "keys" && keys.join("+") === "Control+a")
  );
  assert.ok(window.commands.some(([name, key]) => name === "keys" && key === "Escape"));
});

test("a wrong answer fails its step, takes evidence once and skips the rest", async () => {
  const window = standIn({ searchNeverApplies: true });
  const evidence = [];
  const reported = [];

  const outcome = await runSteps(SMOKE_STEPS, window.command, {
    evidence: async (index, step, error) => {
      evidence.push([index, step.name, error.message]);
      return "artifacts/gpui-control/<session>/failed-03.{png,log,json}";
    },
    report: (result, index) => reported.push([index, result.ok])
  });

  assert.equal(outcome.ok, false);
  assert.deepEqual(reported, [
    [0, true],
    [1, true],
    [2, false]
  ]);
  assert.equal(evidence.length, 1);
  assert.equal(evidence[0][0], 2);
  assert.equal(evidence[0][1], "a search changes the result count");
  assert.match(outcome.results[2].error, /7 !== 0/);
  assert.equal(
    outcome.results[2].evidence,
    "artifacts/gpui-control/<session>/failed-03.{png,log,json}"
  );
  assert.deepEqual(
    outcome.skipped,
    SMOKE_STEPS.slice(3).map((step) => step.name)
  );
  // Nothing was sent after the failed check.
  assert.deepEqual(window.commands.at(-1), ["keys", "Enter"]);
});

test("a missing tooltip fails the hover step", async () => {
  const outcome = await runSteps(SMOKE_STEPS, standIn({ noTooltip: true }).command);

  assert.equal(outcome.results.length, 2);
  assert.equal(outcome.results[1].ok, false);
  assert.match(outcome.results[1].error, /Open settings/);
});

test("an answer that comes before the next control's tooltip fails the hover step", async () => {
  const window = standIn({ idleBeforeTheNextTooltip: true });

  const outcome = await runSteps(SMOKE_STEPS, window.command);

  assert.equal(outcome.results.length, 2);
  assert.equal(outcome.results[1].ok, false);
  assert.match(outcome.results[1].error, /Minimize window/);
  assert.deepEqual(window.commands.at(-1), ["move", "1340", "26"]);
});

test("evidence that cannot be taken never hides the step's own error", async () => {
  const outcome = await runSteps(
    [
      {
        name: "fails",
        run: async () => {
          throw new Error("the step's error");
        }
      }
    ],
    async () => ({}),
    {
      evidence: async () => {
        throw new Error("the controller is gone");
      },
      now: () => 0
    }
  );

  assert.equal(outcome.ok, false);
  assert.equal(outcome.results[0].error, "the step's error");
  assert.equal(outcome.results[0].evidenceError, "the controller is gone");
  assert.equal(
    formatResult(outcome.results[0], 0),
    "not ok 1 - fails (0 ms)\n  # the step's error\n  # no evidence: the controller is gone"
  );
});

test("a result is one line, and a failure names its error and evidence", () => {
  assert.equal(formatResult({ name: "opens", ok: true, ms: 12 }, 3), "ok 4 - opens (12 ms)");
  assert.equal(
    formatResult(
      { name: "opens", ok: false, ms: 7, error: "first\nsecond", evidence: "artifacts/x" },
      0
    ),
    "not ok 1 - opens (7 ms)\n  # first\n  # second\n  # evidence: artifacts/x"
  );
});

test("evidence files are named by the step's place and words", () => {
  assert.equal(
    evidenceStem(2, "a search changes the result count"),
    "failed-03-a-search-changes-the-result-count"
  );
  assert.equal(evidenceStem(0, "Ctrl+A / ../../etc"), "failed-01-ctrl-a-etc");
  assert.equal(evidenceStem(11, "!!!"), "failed-12-step");
  assert.ok(evidenceStem(0, "x".repeat(200)).length <= 70);
  for (const [index, step] of SMOKE_STEPS.entries())
    assert.match(evidenceStem(index, step.name), /^failed-\d\d-[a-z0-9-]+$/);
});
