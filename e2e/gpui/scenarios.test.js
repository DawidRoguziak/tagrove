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
  validateGpuiStep,
  validateScenario
} from "./scenarios.js";
import {
  GPUI_TIMELINE_FOCUS,
  GPUI_TIMELINE_FOCUS_TABS,
  GPUI_TIMELINE_HOVER,
  GPUI_TIMELINE_REST,
  TIMELINE_FIRST_MONTH,
  TIMELINE_HOVER_MONTH,
  TIMELINE_HOVER_POINT,
  TIMELINE_PARK_POINT,
  TIMELINE_RAIL
} from "./timeline-steps.js";

// A scenario as validateScenario returns it: `gpui` is there even when the file has none.
const scenario = { id: "shell-empty", theme: "dark", seed: "empty", gpui: [] };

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
  const catalogue = source.slice(
    source.indexOf("pub const SCENARIOS"),
    source.indexOf("pub fn find")
  );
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
  assert.deepEqual(catalog.get("shell-empty-light"), {
    ...scenario,
    id: "shell-empty-light",
    theme: "light"
  });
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
    assert.ok(catalog.has(id), `${id} has a GPUI start state and no e2e/gpui/scenarios/${id}.js`);
});

test("requireScenario names the known scenarios", async () => {
  const catalog = await loadCatalog();
  assert.equal(requireScenario(catalog, "shell-empty").id, "shell-empty");
  assert.throws(
    () => requireScenario(catalog, "no-such"),
    /Unknown scenario no-such; known: .*shell-empty/
  );
  assert.throws(() => requireScenario(catalog, "../shell-empty"), /scenario id/);
  assert.throws(() => requireScenario(new Map(), "shell-empty"), /known: none/);
});

test("a scenario file is validated whole", () => {
  assert.deepEqual(validateScenario(scenario, "shell-empty"), scenario);
  assert.ok(Object.isFrozen(validateScenario(scenario)));
  // `gpui` is optional in a file.
  const { gpui: _, ...withoutGpui } = scenario;
  assert.deepEqual(validateScenario(withoutGpui, "shell-empty"), scenario);
  const input = {
    ...scenario,
    gpui: [
      ["move", "10", "20"],
      ["wait", "tooltip", "Open settings"]
    ]
  };
  assert.deepEqual(validateScenario(input).gpui, input.gpui);
  assert.ok(Object.isFrozen(validateScenario(input).gpui[0]));
  for (const [change, message] of [
    [{ id: "Shell" }, /scenario id/],
    [{ id: "other" }, /must live in scenarios\/other\.js/],
    [{ theme: "sepia" }, /theme must be one of dark, light/],
    [{ theme: undefined }, /theme must be one of/],
    [{ seed: "personal" }, /Unknown seed/],
    [{ tauri: [] }, /Unknown scenario fields: tauri/],
    [{ gpui: "move" }, /gpui must be a list/],
    [{ gpui: [["stop"]] }, /GPUI scenario steps cannot run "stop"/],
    [{ gpui: [["move", "10", "2000"]] }, /Invalid control command/],
    [{ steps: [] }, /Unknown scenario fields: steps/]
  ])
    assert.throws(() => validateScenario({ ...scenario, ...change }, "shell-empty"), message);
  assert.throws(() => validateScenario(null), /A scenario is an object/);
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
  for (const command of [
    "scenario",
    "stop",
    "screenshot",
    "doctor",
    "logs",
    "probe",
    "start",
    "native"
  ])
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
  assert.equal(
    capturesActiveWindows({
      ...scenario,
      gpui: [
        ["wait", "idle"],
        ["move", "1", "1"]
      ]
    }),
    true
  );
  assert.equal(capturesActiveWindows({ ...scenario, gpui: [["keys", "Tab"]] }), true);
});

// One GPUI session serves every scenario of a run, and its display keeps the pointer where the
// last input left it.
test("after a scenario that sent input the pointer goes back to the middle of the display", async () => {
  assert.deepEqual(POINTER_HOME, ["720", "450"]);
  assert.deepEqual(gpuiRestoreSteps(scenario), []);
  assert.deepEqual(gpuiRestoreSteps({ ...scenario, gpui: [["wait", "idle"]] }), []);
  assert.deepEqual(gpuiRestoreSteps({ ...scenario, gpui: [["keys", "Tab"]] }), [
    ["move", "720", "450"]
  ]);
  for (const entry of (await loadCatalog()).values())
    assert.equal(gpuiRestoreSteps(entry).length, capturesActiveWindows(entry) ? 1 : 0, entry.id);
});

test("the six timeline scenarios share their seed and their input steps", async () => {
  const catalog = await loadCatalog();
  const expected = {
    "gallery-timeline": ["dark", GPUI_TIMELINE_REST],
    "gallery-timeline-hover": ["dark", GPUI_TIMELINE_HOVER],
    "gallery-timeline-focus": ["dark", GPUI_TIMELINE_FOCUS],
    "gallery-timeline-light": ["light", GPUI_TIMELINE_REST],
    "gallery-timeline-light-hover": ["light", GPUI_TIMELINE_HOVER],
    "gallery-timeline-light-focus": ["light", GPUI_TIMELINE_FOCUS]
  };
  assert.deepEqual(
    [...catalog.values()]
      .filter((entry) => entry.seed === "timeline")
      .map((entry) => entry.id)
      .sort(),
    Object.keys(expected).sort()
  );
  for (const [id, [theme, gpui]] of Object.entries(expected)) {
    const entry = catalog.get(id);
    assert.equal(entry.theme, theme, id);
    assert.deepEqual(entry.gpui, gpui, id);
  }
});

test("the timeline scenarios park the pointer, hover the rail and focus it with Tab", () => {
  const moves = (steps) =>
    steps.filter(([command]) => command === "move").map((step) => step.slice(1));
  // The pointer ends at the parking point, or on the rail for the hover.
  assert.deepEqual(moves(GPUI_TIMELINE_REST).at(-1), [...TIMELINE_PARK_POINT]);
  assert.deepEqual(moves(GPUI_TIMELINE_HOVER), [[...TIMELINE_HOVER_POINT]]);
  assert.deepEqual(moves(GPUI_TIMELINE_FOCUS).at(-1), [...TIMELINE_PARK_POINT]);
  // GPUI parks by way of a tile (timeline-steps.js says why): two moves, the same in both.
  assert.equal(moves(GPUI_TIMELINE_REST).length, 2);
  assert.deepEqual(moves(GPUI_TIMELINE_FOCUS), moves(GPUI_TIMELINE_REST));
  // The hover point is on the rail, the parking point left of it and below the header.
  const [x, y] = TIMELINE_HOVER_POINT.map(Number);
  assert.ok(x >= TIMELINE_RAIL.left && x < TIMELINE_RAIL.left + TIMELINE_RAIL.width);
  assert.ok(y > TIMELINE_RAIL.top && y < TIMELINE_RAIL.top + TIMELINE_RAIL.height);
  assert.ok(
    Number(TIMELINE_PARK_POINT[0]) < TIMELINE_RAIL.left &&
      Number(TIMELINE_PARK_POINT[1]) > TIMELINE_RAIL.top
  );

  // The steps wait for the label they are about to be captured with.
  const waited = (steps) =>
    steps
      .filter(([command]) => command === "wait")
      .flat()
      .join(" ");
  assert.ok(waited(GPUI_TIMELINE_HOVER).includes(TIMELINE_HOVER_MONTH));
  assert.ok(waited(GPUI_TIMELINE_FOCUS).includes(TIMELINE_FIRST_MONTH));
  assert.ok(waited(GPUI_TIMELINE_FOCUS).includes("gallery.timeline.focused true"));

  // Tab only: the rail is reached from the keyboard. The pointer is parked after the last Tab:
  // the focus ring stays through a pointer move (ui::focus_visible).
  const tabs = (steps) => steps.filter((step) => step[0] === "keys");
  assert.ok(tabs(GPUI_TIMELINE_FOCUS).every((step) => step.length === 2 && step[1] === "Tab"));
  assert.equal(tabs(GPUI_TIMELINE_FOCUS).length, GPUI_TIMELINE_FOCUS_TABS);
  const lastTab = GPUI_TIMELINE_FOCUS.findLastIndex(([command]) => command === "keys");
  const firstMove = GPUI_TIMELINE_FOCUS.findIndex(([command]) => command === "move");
  assert.ok(firstMove > lastTab, "the pointer moves after the last Tab");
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
