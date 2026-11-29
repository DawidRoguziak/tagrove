import assert from "node:assert/strict";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { projectRoot } from "../../scripts/gpui-build-e2e.mjs";
import { INPUT_COMMANDS } from "./gpui-control-support.js";
import {
  capturesActiveWindows,
  GPUI_STEP_COMMANDS,
  gpuiRestoreSteps,
  gpuiSteps,
  loadCatalog,
  POINTER_HOME,
  requireScenario,
  STEP_COMMANDS,
  tauriSteps,
  validateGpuiStep,
  validateScenario,
  validateStep
} from "./scenarios.js";
import { TIMELINE_GROUP_KEY, TIMELINE_GROUP_TILES } from "./seed.js";
import {
  GPUI_TIMELINE_FOCUS,
  GPUI_TIMELINE_FOCUS_TABS,
  GPUI_TIMELINE_HOVER,
  GPUI_TIMELINE_REST,
  TAURI_TIMELINE_FOCUS,
  TAURI_TIMELINE_HOVER,
  TAURI_TIMELINE_REST,
  TIMELINE_FIRST_MONTH,
  TIMELINE_HOVER_MONTH,
  TIMELINE_HOVER_POINT,
  TIMELINE_PARK_POINT,
  TIMELINE_RAIL
} from "./timeline-steps.js";

// A scenario as validateScenario returns it: `gpui` is there even when the file has none.
const scenario = { id: "shell-empty", theme: "dark", seed: "empty", tauri: [], gpui: [] };

async function planScenarios() {
  const manifest = JSON.parse(
    await fs.readFile(path.join(projectRoot, "docs/plans/gpui-port/epics.json"), "utf8")
  );
  return manifest.scenarios;
}

// id -> theme of `SCENARIOS` in the client crate.
async function rustScenarios() {
  const source = await fs.readFile(
    path.join(projectRoot, "src-gpui/crates/media_tagger_client/src/scenario.rs"),
    "utf8"
  );
  const catalogue = source.slice(source.indexOf("pub const SCENARIOS"), source.indexOf("pub fn find"));
  return new Map(
    [...catalogue.matchAll(/id: "([^"]+)",\s*theme: ThemeName::(Dark|Light),/g)].map((match) => [
      match[1],
      match[2].toLowerCase()
    ])
  );
}

test("the first scenarios of the harness exist", async () => {
  const catalog = await loadCatalog();
  assert.deepEqual(catalog.get("shell-empty"), scenario);
  assert.deepEqual(catalog.get("shell-empty-light"), { ...scenario, id: "shell-empty-light", theme: "light" });
  assert.deepEqual([...catalog.keys()], [...catalog.keys()].sort());
});

test("every scenario is in the plan catalogue and starts the GPUI application in the same theme", async () => {
  const catalog = await loadCatalog();
  const plan = await planScenarios();
  const rust = await rustScenarios();
  assert.ok(rust.size >= 2, "the Rust catalogue was not read");
  for (const { id, theme } of catalog.values()) {
    assert.ok(Object.hasOwn(plan, id), `${id} is missing from scenarios in epics.json`);
    assert.equal(rust.get(id), theme, `${id}: theme of the GPUI start state`);
  }
  for (const id of rust.keys())
    assert.ok(catalog.has(id), `${id} has a GPUI start state and no e2e/compare/scenarios/${id}.js`);
});

test("requireScenario names the known scenarios", async () => {
  const catalog = await loadCatalog();
  assert.equal(requireScenario(catalog, "shell-empty").id, "shell-empty");
  assert.throws(() => requireScenario(catalog, "no-such"), /Unknown scenario no-such; known: .*shell-empty/);
  assert.throws(() => requireScenario(catalog, "../shell-empty"), /scenario id/);
  assert.throws(() => requireScenario(new Map(), "shell-empty"), /known: none/);
});

test("a scenario file is validated whole", () => {
  assert.deepEqual(validateScenario(scenario, "shell-empty"), scenario);
  assert.ok(Object.isFrozen(validateScenario(scenario)));
  // `gpui` is optional in a file.
  const { gpui: _, ...withoutGpui } = scenario;
  assert.deepEqual(validateScenario(withoutGpui, "shell-empty"), scenario);
  const input = { ...scenario, gpui: [["move", "10", "20"], ["wait", "tooltip", "Open settings"]] };
  assert.deepEqual(validateScenario(input).gpui, input.gpui);
  assert.ok(Object.isFrozen(validateScenario(input).gpui[0]));
  for (const [change, message] of [
    [{ id: "Shell" }, /scenario id/],
    [{ id: "other" }, /must live in scenarios\/other\.js/],
    [{ theme: "sepia" }, /theme must be one of dark, light/],
    [{ theme: undefined }, /theme must be one of/],
    [{ seed: "personal" }, /Unknown seed/],
    [{ tauri: undefined }, /tauri must be a list/],
    [{ tauri: [["stop"]] }, /cannot run "stop"/],
    [{ gpui: "move" }, /gpui must be a list/],
    [{ gpui: [["stop"]] }, /GPUI scenario steps cannot run "stop"/],
    [{ gpui: [["move", "10", "2000"]] }, /Invalid control command/],
    [{ steps: [] }, /Unknown scenario fields: steps/]
  ])
    assert.throws(() => validateScenario({ ...scenario, ...change }, "shell-empty"), message);
  assert.throws(() => validateScenario(null), /A scenario is an object/);
});

test("steps may act and wait, never manage the session", () => {
  for (const step of [
    ["click", "#open-settings-button"],
    ["wait", "idle"],
    ["wait", ".tile", "gone", "20000"],
    ["keys", "Control", "k"],
    ["fill", ".filter-input", "cat"],
    ["refresh"]
  ])
    assert.equal(validateStep(step), step);
  for (const command of ["stop", "screenshot", "doctor", "logs", "inspect", "diagnose", "start", "exec"])
    assert.throws(() => validateStep([command]), /cannot run/, command);
  for (const step of [
    [],
    "click",
    ["click"],
    ["click", 5],
    ["wait", ".tile", "sometimes"],
    ["resize", "10", "10"],
    ["native", "key", "rm -rf"]
  ])
    assert.throws(() => validateStep(step), Error, JSON.stringify(step));
  assert.ok(!STEP_COMMANDS.includes("stop") && STEP_COMMANDS.includes("click"));
});

test("GPUI steps may send input and wait, never manage the session", () => {
  assert.deepEqual(GPUI_STEP_COMMANDS, [...INPUT_COMMANDS, "wait"]);
  for (const step of [
    ["move", "1411", "421"],
    ["click", "700", "75"],
    ["keys", "Tab"],
    ["keys", "Control", "a"],
    ["type", "cat"],
    ["wheel", "700", "400", "3"],
    ["wait", "idle"],
    ["wait", "gallery.timeline.label", "August 2022"],
    ["wait", "gallery.timeline.focused", "true", "5000"]
  ])
    assert.equal(validateGpuiStep(step), step);
  for (const command of ["scenario", "stop", "screenshot", "doctor", "logs", "probe", "start", "native"])
    assert.throws(() => validateGpuiStep([command]), /GPUI scenario steps cannot run/, command);
  for (const step of [
    [],
    "move",
    ["move"],
    ["move", 1, 2],
    ["move", "1440", "10"],
    ["keys"],
    ["type", "zażółć"],
    ["wait", "gallery..label", "x"]
  ])
    assert.throws(() => validateGpuiStep(step), Error, JSON.stringify(step));
  assert.deepEqual(gpuiSteps(scenario), []);
  assert.deepEqual(gpuiSteps({ ...scenario, gpui: undefined }), []);
  assert.deepEqual(gpuiSteps({ ...scenario, gpui: [["keys", "Tab"]] }), [["keys", "Tab"]]);
  assert.throws(() => gpuiSteps({ ...scenario, gpui: [["stop"]] }), /cannot run "stop"/);
});

test("a scenario is captured in active windows exactly when its GPUI steps send input", () => {
  assert.equal(capturesActiveWindows(scenario), false);
  assert.equal(capturesActiveWindows({ ...scenario, gpui: [["wait", "idle"]] }), false);
  assert.equal(capturesActiveWindows({ ...scenario, gpui: [["wait", "idle"], ["move", "1", "1"]] }), true);
  assert.equal(capturesActiveWindows({ ...scenario, gpui: [["keys", "Tab"]] }), true);
});

// One GPUI session serves every scenario of a run, and its display keeps the pointer where the
// last input left it.
test("after a scenario that sent input the pointer goes back to the middle of the display", async () => {
  assert.deepEqual(POINTER_HOME, ["720", "450"]);
  assert.deepEqual(gpuiRestoreSteps(scenario), []);
  assert.deepEqual(gpuiRestoreSteps({ ...scenario, gpui: [["wait", "idle"]] }), []);
  assert.deepEqual(gpuiRestoreSteps({ ...scenario, gpui: [["keys", "Tab"]] }), [["move", "720", "450"]]);
  for (const entry of (await loadCatalog()).values())
    assert.equal(gpuiRestoreSteps(entry).length, capturesActiveWindows(entry) ? 1 : 0, entry.id);
});

// The first input of gpui:control activates the GPUI window; only a native click activates the
// Tauri one. A pair with one active window and one inactive is not comparable (a focus ring and
// a caret are drawn in an active window only), so every scenario file is held to this.
test("the Tauri steps activate the window exactly when the GPUI steps do", async () => {
  let active = 0;
  for (const entry of (await loadCatalog()).values()) {
    const nativeClick = entry.tauri.some(([command, kind]) => command === "native" && kind === "click");
    const native = entry.tauri.some(([command]) => command === "native");
    assert.equal(nativeClick, capturesActiveWindows(entry), `${entry.id}: one window active, one not`);
    assert.equal(native, nativeClick, `${entry.id}: native input without a native click`);
    if (nativeClick) {
      active += 1;
      // The activating click comes before any other native input.
      assert.deepEqual(entry.tauri.find(([command]) => command === "native").slice(0, 2), ["native", "click"]);
    }
  }
  assert.ok(active >= 6, "the timeline scenarios capture active windows");
});

test("the timeline seed is indexed by a rescan, grouped through the dock, then reloaded", () => {
  const own = [["native", "click", "700", "75"]];
  const steps = tauriSteps({ ...scenario, seed: "timeline", tauri: own });
  const at = (predicate, from = 0) => {
    const index = steps.findIndex((step, position) => position >= from && predicate(step));
    assert.ok(index >= 0, `a step is missing after ${from}`);
    return index;
  };
  const selector = (text) => (step) => step.some((part) => part.includes(text));
  assert.deepEqual(steps[0], ["click", 'button[aria-label="Open settings"]']);
  const rescan = at(selector('"Rescan all"'));
  const done = at(selector("Done. Indexed:"), rescan);
  const reloaded = at(([command]) => command === "refresh", done);
  assert.ok(!steps.some(selector("remove-scan-root")));

  // The group: the first tile clicked, each further one Control-clicked, in the group's order.
  const bulk = at(selector("Enable bulk actions"), reloaded);
  const [first, ...others] = TIMELINE_GROUP_TILES;
  let last = at((step) => step[0] === "click" && step[1] === `button[data-asset-index="${first}"]`, bulk);
  for (const index of others)
    last = at(
      (step) =>
        step[0] === "modclick" && step[1] === "Control" && step[2] === `button[data-asset-index="${index}"]`,
      last
    );
  const key = at((step) => step[0] === "fill" && step[2] === TIMELINE_GROUP_KEY, last);
  const applied = at((step) => step[0] === "click" && step[1].includes("bulk-apply-group"), key);
  // Every tile of the group says it is grouped before bulk mode goes off.
  let grouped = applied;
  for (const index of TIMELINE_GROUP_TILES)
    grouped = at(selector(`@data-asset-index="${index}"][normalize-space(.)="Part of a media group"`), grouped);
  const off = at(selector("Disable bulk actions"), grouped);
  const again = at(([command]) => command === "refresh", off);
  const rail = at(selector('[role="slider"][aria-label="Timeline"]'), again);
  assert.deepEqual(steps.slice(rail + 1), [...own, ["wait", "idle"]]);

  // The light theme is chosen on the same visit of the settings page as the rescan.
  const light = tauriSteps({ ...scenario, seed: "timeline", theme: "light" });
  const theme = light.findIndex(selector("theme-choice"));
  assert.ok(theme > 0 && theme < light.findIndex(selector('"Rescan all"')));
  assert.equal(light.filter(([command]) => command === "refresh").length, 2);
});

test("the six timeline scenarios share their seed and their input steps", async () => {
  const catalog = await loadCatalog();
  const expected = {
    "gallery-timeline": ["dark", TAURI_TIMELINE_REST, GPUI_TIMELINE_REST],
    "gallery-timeline-hover": ["dark", TAURI_TIMELINE_HOVER, GPUI_TIMELINE_HOVER],
    "gallery-timeline-focus": ["dark", TAURI_TIMELINE_FOCUS, GPUI_TIMELINE_FOCUS],
    "gallery-timeline-light": ["light", TAURI_TIMELINE_REST, GPUI_TIMELINE_REST],
    "gallery-timeline-light-hover": ["light", TAURI_TIMELINE_HOVER, GPUI_TIMELINE_HOVER],
    "gallery-timeline-light-focus": ["light", TAURI_TIMELINE_FOCUS, GPUI_TIMELINE_FOCUS]
  };
  assert.deepEqual(
    [...catalog.values()].filter((entry) => entry.seed === "timeline").map((entry) => entry.id).sort(),
    Object.keys(expected).sort()
  );
  for (const [id, [theme, tauri, gpui]] of Object.entries(expected)) {
    const entry = catalog.get(id);
    assert.equal(entry.theme, theme, id);
    assert.deepEqual(entry.tauri, tauri, id);
    assert.deepEqual(entry.gpui, gpui, id);
  }
});

test("both applications get the same pointer and the same focus in a timeline scenario", () => {
  const nativeMoves = (steps) =>
    steps.filter(([command, kind]) => command === "native" && kind === "move").map((step) => step.slice(2));
  const moves = (steps) => steps.filter(([command]) => command === "move").map((step) => step.slice(1));
  // The pointer ends at the same pixel of the 1440x900 window on both sides.
  assert.deepEqual(nativeMoves(TAURI_TIMELINE_REST), [[...TIMELINE_PARK_POINT]]);
  assert.deepEqual(moves(GPUI_TIMELINE_REST).at(-1), [...TIMELINE_PARK_POINT]);
  assert.deepEqual(nativeMoves(TAURI_TIMELINE_HOVER), [[...TIMELINE_HOVER_POINT]]);
  assert.deepEqual(moves(GPUI_TIMELINE_HOVER), [[...TIMELINE_HOVER_POINT]]);
  assert.deepEqual(nativeMoves(TAURI_TIMELINE_FOCUS), [[...TIMELINE_PARK_POINT]]);
  assert.deepEqual(moves(GPUI_TIMELINE_FOCUS).at(-1), [...TIMELINE_PARK_POINT]);
  // GPUI parks by way of a tile (timeline-steps.js says why): two moves, the same in both.
  assert.equal(moves(GPUI_TIMELINE_REST).length, 2);
  assert.deepEqual(moves(GPUI_TIMELINE_FOCUS), moves(GPUI_TIMELINE_REST));
  // The hover point is on the rail, the parking point left of it and below the header.
  const [x, y] = TIMELINE_HOVER_POINT.map(Number);
  assert.ok(x >= TIMELINE_RAIL.left && x < TIMELINE_RAIL.left + TIMELINE_RAIL.width);
  assert.ok(y > TIMELINE_RAIL.top && y < TIMELINE_RAIL.top + TIMELINE_RAIL.height);
  assert.ok(Number(TIMELINE_PARK_POINT[0]) < TIMELINE_RAIL.left && Number(TIMELINE_PARK_POINT[1]) > TIMELINE_RAIL.top);

  // Each side waits for the label it is about to be captured with.
  const waited = (steps) => steps.filter(([command]) => command === "wait").flat().join(" ");
  assert.ok(waited(TAURI_TIMELINE_HOVER).includes(TIMELINE_HOVER_MONTH));
  assert.ok(waited(GPUI_TIMELINE_HOVER).includes(TIMELINE_HOVER_MONTH));
  assert.ok(waited(TAURI_TIMELINE_FOCUS).includes(TIMELINE_FIRST_MONTH));
  assert.ok(waited(TAURI_TIMELINE_FOCUS).includes(":focus-visible"));
  assert.ok(waited(GPUI_TIMELINE_FOCUS).includes(TIMELINE_FIRST_MONTH));
  assert.ok(waited(GPUI_TIMELINE_FOCUS).includes("gallery.timeline.focused true"));

  // Tab only: the rail is reached from the keyboard. On both sides the pointer is parked after the
  // last Tab: the focus ring stays through a pointer move (ui::focus_visible in the GPUI window).
  const tabs = (steps) => steps.filter((step) => step[0] === "keys");
  assert.ok(tabs(TAURI_TIMELINE_FOCUS).every((step) => step.length === 2 && step[1] === "Tab"));
  assert.equal(tabs(TAURI_TIMELINE_FOCUS).length, 6);
  assert.ok(tabs(GPUI_TIMELINE_FOCUS).every((step) => step.length === 2 && step[1] === "Tab"));
  assert.equal(tabs(GPUI_TIMELINE_FOCUS).length, GPUI_TIMELINE_FOCUS_TABS);
  const lastTab = GPUI_TIMELINE_FOCUS.findLastIndex(([command]) => command === "keys");
  const firstMove = GPUI_TIMELINE_FOCUS.findIndex(([command]) => command === "move");
  assert.ok(firstMove > lastTab, "the pointer moves after the last Tab");
  const lastNativeTab = TAURI_TIMELINE_FOCUS.findLastIndex((step) => step[0] === "keys");
  const nativeMove = TAURI_TIMELINE_FOCUS.findIndex(([command, kind]) =>
    command === "native" && kind === "move");
  assert.ok(nativeMove > lastNativeTab, "the Tauri pointer moves after the last Tab too");
});

test("an empty library is reached by removing the seeded root, then a reload", () => {
  const steps = tauriSteps(scenario);
  const commands = steps.map(([command]) => command);
  assert.deepEqual(steps[0], ["click", 'button[aria-label="Open settings"]']);
  assert.ok(steps.some(([, selector]) => selector?.includes("remove-scan-root-confirm-heading")));
  assert.ok(!steps.some(([, selector]) => selector?.includes("theme-choice")));
  assert.ok(commands.indexOf("refresh") > commands.lastIndexOf("scroll"));
  assert.deepEqual(steps.at(-2), ["wait", '//h3[normalize-space(.)="No folders attached"]']);
  assert.deepEqual(steps.at(-1), ["wait", "idle"]);
});

test("the light theme is chosen before the library is emptied, and own steps come last", () => {
  const own = [["click", "#tile-size"]];
  const steps = tauriSteps({ ...scenario, theme: "light", tauri: own });
  const theme = steps.findIndex(([, selector]) => selector?.includes("theme-choice"));
  const remove = steps.findIndex(([, selector]) => selector?.includes("scan-settings-section\"]//li"));
  assert.ok(theme > 0 && remove > theme);
  assert.deepEqual(steps.slice(-2), [...own, ["wait", "idle"]]);
});

test("the seeded dark state needs no setup", () => {
  assert.deepEqual(tauriSteps({ ...scenario, seed: "control" }), [["wait", "idle"]]);
  const light = tauriSteps({ ...scenario, seed: "control", theme: "light" });
  assert.ok(light.some(([command]) => command === "refresh"));
  assert.ok(!light.some(([, selector]) => selector?.includes("remove-scan-root")));
});

test("the duplicates seed is indexed by a rescan through the settings page, then a reload", () => {
  const own = [["click", "#tile-size"]];
  const steps = tauriSteps({ ...scenario, seed: "duplicates", tauri: own });
  const commands = steps.map(([command]) => command);
  assert.deepEqual(steps[0], ["click", 'button[aria-label="Open settings"]']);
  const rescan = steps.findIndex(([, selector]) => selector?.includes('"Rescan all"'));
  const done = steps.findIndex(([, selector]) => selector?.includes("Done. Indexed:"));
  assert.ok(rescan > 0 && done > rescan && commands.indexOf("refresh") > done);
  assert.ok(!steps.some(([, selector]) => selector?.includes("remove-scan-root")));
  assert.deepEqual(steps.slice(-2), [...own, ["wait", "idle"]]);
});

test("a scenario file must carry its own id", async (t) => {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), "mediatagger-scenarios-test-"));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const body = (id) => `export default ${JSON.stringify({ ...scenario, id })};\n`;
  await fs.writeFile(path.join(directory, "b-state.mjs.txt"), "ignored");
  await fs.writeFile(path.join(directory, "b-state.js"), body("b-state"));
  await fs.writeFile(path.join(directory, "a-state.js"), body("a-state"));
  assert.deepEqual([...(await loadCatalog(directory)).keys()], ["a-state", "b-state"]);

  await fs.writeFile(path.join(directory, "c-state.js"), body("d-state"));
  await assert.rejects(loadCatalog(directory), /must live in scenarios\/d-state\.js/);
});
