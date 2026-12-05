import assert from "node:assert/strict";
import { test } from "node:test";
import { parseTargetName, SCREEN, validateRequest } from "./gpui-control-support.js";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  evidenceStem,
  findLibmpv,
  formatResult,
  libmpvListed,
  listLines,
  loadSpecs,
  parseE2eArguments,
  runSpecs,
  runSteps,
  SCALE_START_OPTIONS,
  SCALE_VARIABLE,
  selectSpecs,
  sessionStartArguments,
  validateSpec
} from "./gpui-e2e-support.js";
import { loadCatalog, requireScenario } from "./scenarios.js";
import {
  E2E_SCENARIO,
  MINIMIZE_TOOLTIP,
  PLACES,
  SECOND_TILE_FILE,
  SEEDED_FILES,
  SETTINGS_TOOLTIP,
  SMOKE_STEPS,
  TARGETS
} from "./specs/smoke.js";

// The session test of `bun run test:e2e:gpui` without a display: its steps run against a small
// stand-in for the window, which answers each gpui:control command the way the application was
// seen to, so a changed step or a wrong answer shows here before a real session is started.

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
    section: "scan",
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
      settings: settings
        ? { section: state.section, scrollTop: state.scrollTop, locked: false }
        : null,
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
  // `target` is the @name a pointer command aims at, or undefined for a pixel point.
  const click = (target) => {
    state.field = false;
    if (target === TARGETS.searchField) state.field = true;
    else if (target === TARGETS.secondTile) state.lightbox = true;
    else if (target === TARGETS.bulkActionsButton) {
      state.mode = !state.mode;
      state.count = 0;
    } else if (target === TARGETS.settingsButton) {
      state.view = "settings";
      state.section = "scan";
    } else if (target?.startsWith("@settings-nav:")) {
      state.section = target.slice("@settings-nav:".length);
      state.scrollTop = 0;
    }
  };
  const command = async (name, ...args) => {
    validateRequest({ command: name, args });
    commands.push([name, ...args]);
    if (name === "probe") return { idle: true, busy: [], snapshot: snapshot() };
    state.active = true;
    const target = args[0]?.startsWith?.("@") ? args[0] : undefined;
    if (name === "move") {
      const text = TOOLTIPS.find(([control]) => control === target)?.[1] ?? null;
      // `idleBeforeTheNextTooltip`: a move from a shown tooltip is answered before the next
      // control's tooltip shows, as an idle rule that asks only whether some tooltip shows does.
      const early = faults.idleBeforeTheNextTooltip && state.tooltip !== null;
      state.tooltip = faults.noTooltip || early ? null : text;
    } else state.tooltip = null;
    if (name === "click") click(target);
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

test("the arguments are --list, one --tier, or --spec names", () => {
  assert.deepEqual(parseE2eArguments([]), { list: false, tier: null, specs: [] });
  assert.deepEqual(parseE2eArguments(["--list"]), { list: true, tier: null, specs: [] });
  assert.deepEqual(parseE2eArguments(["--tier", "core", "--list"]), {
    list: true,
    tier: "core",
    specs: []
  });
  assert.deepEqual(parseE2eArguments(["--spec", "smoke", "--spec", "video", "--spec", "smoke"]), {
    list: false,
    tier: null,
    specs: ["smoke", "video"]
  });
  for (const tier of ["video", "scale", "all"])
    assert.equal(parseE2eArguments(["--tier", tier]).tier, tier);
  for (const args of [
    ["--watch"],
    ["--list", "--list"],
    ["gallery-default"],
    ["--tier"],
    ["--tier", "fast"],
    ["--tier", "core", "--tier", "video"],
    ["--spec"],
    ["--spec", "--list"]
  ])
    assert.throws(
      () => parseE2eArguments(args),
      /Unknown arguments .* Usage: bun run test:e2e:gpui/,
      JSON.stringify(args)
    );
  assert.throws(() => parseE2eArguments(["--spec", "../x"]), /Invalid spec name/);
  assert.throws(
    () => parseE2eArguments(["--tier", "core", "--spec", "smoke"]),
    /do not go together/
  );
});

test("the smoke starts from a scenario of the catalogue and points inside the window", async () => {
  const scenario = requireScenario(await loadCatalog(), E2E_SCENARIO);
  assert.equal(scenario.seed, "control", "the seven synthetic files of the control seed");
  assert.equal(scenario.theme, "dark");
  for (const [name, target] of Object.entries(TARGETS))
    assert.doesNotThrow(() => parseTargetName(target), name);
  for (const [name, place] of Object.entries(PLACES)) {
    assert.ok(Number.isInteger(place.x) && place.x >= 0 && place.x < SCREEN.width, name);
    assert.ok(Number.isInteger(place.y) && place.y >= 0 && place.y < SCREEN.height, name);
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
  assert.deepEqual(window.commands.at(-1), ["move", TARGETS.minimizeButton]);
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

test("evidence files are named by the spec, the step's place and words", () => {
  assert.equal(evidenceStem(0, "opens", "library-edits"), "failed-library-edits-01-opens");
  assert.equal(evidenceStem(-1, "scenario smoke", "smoke"), "failed-smoke-00-scenario-smoke");
  assert.throws(() => evidenceStem(0, "opens", "../x"), /Invalid spec name/);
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

// Specs, their selection and the runner over several of them.

const spec = (name, tier, scenario, steps = [{ name: "one", run: async () => {} }]) =>
  validateSpec({ name, tier, scenario, steps }, name);

test("every spec file is valid, starts from a scenario of the catalogue, and smoke comes first", async () => {
  const catalog = await loadCatalog();
  const specs = await loadSpecs();
  assert.equal(specs[0].name, "smoke");
  assert.equal(specs[0].tier, "core");
  assert.equal(specs[0].scenario, E2E_SCENARIO);
  assert.deepEqual(
    specs[0].steps.map((step) => step.name),
    SMOKE_STEPS.map((step) => step.name)
  );
  for (const each of specs) requireScenario(catalog, each.scenario);
});

test("a spec is refused for a wrong name, tier, scenario or steps", () => {
  const run = async () => {};
  const valid = {
    name: "a",
    tier: "core",
    scenario: "gallery-default",
    steps: [{ name: "s", run }]
  };
  assert.equal(validateSpec(valid, "a").name, "a");
  assert.throws(() => validateSpec(valid, "b"), /its name must be its file name/);
  assert.throws(() => validateSpec({ ...valid, tier: "slow" }, "a"), /tier must be one of/);
  assert.throws(() => validateSpec({ ...valid, scenario: "../x" }, "a"), /scenario id/);
  assert.throws(() => validateSpec({ ...valid, steps: [] }, "a"), /non-empty/);
  assert.throws(() => validateSpec({ ...valid, steps: [{ name: "s" }] }, "a"), /run function/);
  assert.throws(
    () =>
      validateSpec(
        {
          ...valid,
          steps: [
            { name: "s", run },
            { name: "s", run }
          ]
        },
        "a"
      ),
    /there twice/
  );
});

test("specs load from a directory in tier order with smoke first", async (t) => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "mediatagger-specs-test-"));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  const write = (name, tier) =>
    fs.writeFileSync(
      path.join(directory, `${name}.js`),
      `export const name = "${name}"; export const tier = "${tier}"; export const scenario = "gallery-default"; export const steps = [{ name: "s", run: async () => {} }];\n`
    );
  write("zeta", "scale");
  write("video", "video");
  write("groups", "core");
  write("smoke", "core");
  assert.deepEqual(
    (await loadSpecs(directory)).map((each) => each.name),
    ["smoke", "groups", "video", "zeta"]
  );
  fs.writeFileSync(path.join(directory, "bad.js"), 'export const name = "other";\n');
  await assert.rejects(loadSpecs(directory), /spec bad: its name must be its file name/);
});

test("the default runs core and video, gates skip with a reason, and an explicit choice that cannot run is refused", () => {
  const specs = [
    spec("smoke", "core", "gallery-default"),
    spec("groups", "core", "gallery-default"),
    spec("video", "video", "lightbox-video"),
    spec("scale", "scale", "gallery-default")
  ];
  const names = (list) => list.map((each) => each.name ?? each.spec.name);
  const everything = { libmpv: true, env: { [SCALE_VARIABLE]: "1" } };
  const nothing = { libmpv: false, env: {} };

  assert.deepEqual(names(selectSpecs(specs, {}, everything).run), ["smoke", "groups", "video"]);
  const bare = selectSpecs(specs, {}, nothing);
  assert.deepEqual(names(bare.run), ["smoke", "groups"]);
  assert.deepEqual(names(bare.skipped), ["video"]);
  assert.match(bare.skipped[0].reason, /libmpv was not found/);
  assert.equal(bare.refused, null);

  assert.deepEqual(names(selectSpecs(specs, { tier: "all" }, everything).run), names(specs));
  const all = selectSpecs(specs, { tier: "all" }, nothing);
  assert.deepEqual(names(all.skipped), ["video", "scale"]);
  assert.match(all.skipped[1].reason, /MEDIATAGGER_E2E_SCALE=1 is not set/);
  assert.equal(all.refused, null);
  assert.deepEqual(
    names(
      selectSpecs(specs, { tier: "scale" }, { libmpv: true, env: { [SCALE_VARIABLE]: "true" } })
        .skipped
    ),
    ["scale"]
  );

  assert.match(selectSpecs(specs, { tier: "video" }, nothing).refused, /libmpv/);
  assert.match(selectSpecs(specs, { specs: ["scale"] }, nothing).refused, /MEDIATAGGER_E2E_SCALE/);
  assert.deepEqual(names(selectSpecs(specs, { specs: ["video", "smoke"] }, everything).run), [
    "smoke",
    "video"
  ]);
  assert.throws(() => selectSpecs(specs, { specs: ["nope"] }, everything), /Unknown spec "nope"/);
  // --list shows the choice without the gates.
  assert.deepEqual(names(selectSpecs(specs, { tier: "all" }).run), names(specs));
  assert.deepEqual(listLines([specs[0]]), ["smoke core gallery-default", "  1 one"]);
});

test("libmpv is found in ldconfig's cache or in the usual files", async () => {
  assert.equal(libmpvListed("\tlibmpv.so.2 (libc6,x86-64) => /usr/lib/libmpv.so.2\n"), true);
  assert.equal(libmpvListed("\tlibmpv.so (libc6,x86-64) => /usr/lib/libmpv.so\n"), true);
  assert.equal(libmpvListed("\tlibmpvx.so.1 (libc6) => /x\n\tlibc.so.6 (libc6) => /y\n"), false);
  const listed = async () => "\tlibmpv.so.2 (libc6,x86-64) => /usr/lib/libmpv.so.2\n";
  const empty = async () => "\tlibc.so.6 (libc6) => /usr/lib/libc.so.6\n";
  const missing = async () => {
    throw Object.assign(new Error("spawn ldconfig ENOENT"), { code: "ENOENT" });
  };
  assert.equal(await findLibmpv({ list: listed, exists: () => false }), true);
  assert.equal(await findLibmpv({ list: empty, exists: () => false }), false);
  assert.equal(await findLibmpv({ list: missing, exists: () => false }), false);
  assert.equal(
    await findLibmpv({ list: missing, exists: (file) => file === "/usr/lib64/libmpv.so.2" }),
    true
  );
});

test("the runner switches scenarios between specs, continues after a failure and fails the run", async () => {
  const sent = [];
  const command = async (name, ...args) => {
    sent.push([name, ...args]);
    if (name === "scenario" && args[0] === "broken-scenario") throw new Error("no such state");
    return {};
  };
  const contexts = [];
  const step = (name, fail = false) => ({
    name,
    run: async (run, context) => {
      contexts.push(context.spec);
      await run("probe");
      if (fail) throw new Error(`${name} failed`);
    }
  });
  const specs = [
    validateSpec(
      {
        name: "first",
        tier: "core",
        scenario: "gallery-default",
        steps: [step("a"), step("b", true), step("c")]
      },
      "first"
    ),
    validateSpec(
      { name: "second", tier: "core", scenario: "broken-scenario", steps: [step("d")] },
      "second"
    ),
    validateSpec(
      { name: "third", tier: "core", scenario: "gallery-default", steps: [step("e")] },
      "third"
    )
  ];
  const evidence = [];
  const reported = [];

  const outcome = await runSpecs(specs, command, {
    startedScenario: "gallery-default",
    evidence: async (each, index, failed) => {
      evidence.push([each.name, index, failed.name]);
      return "evidence";
    },
    report: (result, number) => reported.push([number, result.spec, result.name, result.ok]),
    context: (each) => ({ spec: each.name }),
    now: () => 0
  });

  assert.equal(outcome.ok, false);
  assert.deepEqual(outcome.failed, ["first", "second"]);
  assert.equal(outcome.passed, 2);
  assert.equal(outcome.total, 5);
  assert.deepEqual(outcome.outcomes[0].skipped, ["c"]);
  assert.deepEqual(outcome.outcomes[1].skipped, ["d"]);
  assert.deepEqual(evidence, [
    ["first", 1, "b"],
    ["second", -1, "scenario broken-scenario"]
  ]);
  assert.deepEqual(reported, [
    [0, "first", "a", true],
    [1, "first", "b", false],
    [3, "second", "scenario broken-scenario", false],
    [4, "third", "e", true]
  ]);
  // The session started in the first spec's scenario; each later spec switches.
  assert.deepEqual(
    sent.filter(([name]) => name === "scenario"),
    [
      ["scenario", "broken-scenario"],
      ["scenario", "gallery-default"]
    ]
  );
  assert.deepEqual(contexts, ["first", "first", "third"]);
  assert.equal(
    formatResult({ spec: "third", name: "e", ok: true, ms: 3 }, 4),
    "ok 5 - third: e (3 ms)"
  );
});

test("a run whose specs all pass is ok, and the first spec switches when the session started elsewhere", async () => {
  const sent = [];
  const outcome = await runSpecs(
    [spec("smoke", "core", "gallery-default")],
    async (name, ...args) => sent.push([name, ...args]),
    { startedScenario: "settings-scan" }
  );
  assert.equal(outcome.ok, true);
  assert.deepEqual(outcome.failed, []);
  assert.deepEqual(sent, [["scenario", "gallery-default"]]);
});

test("a run of the scale tier alone starts a measurement session", () => {
  const spec = (name, tier, scenario) => ({ name, tier, scenario, steps: [] });
  assert.deepEqual(sessionStartArguments([spec("smoke", "core", "gallery-default")]), [
    "--scenario",
    "gallery-default"
  ]);
  assert.deepEqual(sessionStartArguments([spec("scale", "scale", "gallery-default")]), [
    "--scenario",
    "gallery-default",
    ...SCALE_START_OPTIONS
  ]);
  assert.deepEqual(
    sessionStartArguments([
      spec("smoke", "core", "gallery-default"),
      spec("scale", "scale", "shell-empty")
    ]),
    ["--scenario", "gallery-default"]
  );
  assert.throws(() => sessionStartArguments([]), /without specs/);
  assert.deepEqual(SCALE_START_OPTIONS, ["--release", "--frame-log", "--launch-timeout", "120000"]);
});
