import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import {
  INPUT_COMMANDS,
  SCREEN,
  validateRequest as validateGpuiRequest,
  validateScenarioId
} from "./gpui-control-support.js";
import { validateSeed } from "./seed.js";

// Scenarios: one file per scenario in scenarios/<id>.js, default-exporting
//   { id, theme: "dark" | "light", seed: one of SEEDS, gpui: [[command, ...args], ...] (optional) }
// The same id starts the GPUI application in that state (`media_tagger_gpui --scenario <id>`,
// src-gpui/crates/media_tagger_client/src/scenario.rs); `bun run gpui:control start --scenario
// <id>` seeds the media `seed` names first. `gpui` holds gpui:control commands sent to the
// window after it started in its state (gpuiSteps): real pointer and keyboard input, for a
// scenario that is about an input (a hover, a Tab). The catalogue with the descriptions is
// e2e/gpui/scenarios.json. Until the cutover (epic E22) every scenario also
// held steps for the Tauri application; they left with it.
//
// Activation. The private display has no window manager, so a window is inactive until it is
// given the input focus. A scenario without `gpui` steps shows an inactive window: no caret, no
// focus ring. The first input command of gpui:control makes the window the active one
// (`xdotool windowfocus`), so a scenario whose `gpui` steps send input shows an active window.

export const scenariosDirectory = fileURLToPath(new URL("./scenarios", import.meta.url));
export const THEMES = Object.freeze(["dark", "light"]);

// A step for the GPUI window may send input and wait (for idle or for a fact of the snapshot).
// It may not manage the session or read evidence.
export const GPUI_STEP_COMMANDS = Object.freeze([...INPUT_COMMANDS, "wait"]);

export function validateGpuiStep(step) {
  if (!Array.isArray(step) || !step.length || step.some((part) => typeof part !== "string"))
    throw new Error(
      `A scenario step is [command, ...arguments] of strings: ${JSON.stringify(step)}`
    );
  const [command, ...args] = step;
  if (!GPUI_STEP_COMMANDS.includes(command))
    throw new Error(`GPUI scenario steps cannot run ${JSON.stringify(command)}`);
  validateGpuiRequest({ command, args });
  return step;
}

export function validateScenario(value, expectedId) {
  if (!value || typeof value !== "object") throw new Error("A scenario is an object");
  const unknown = Object.keys(value).filter(
    (key) => !["id", "theme", "seed", "gpui"].includes(key)
  );
  if (unknown.length) throw new Error(`Unknown scenario fields: ${unknown.join(", ")}`);
  const id = validateScenarioId(value.id);
  if (expectedId !== undefined && id !== expectedId)
    throw new Error(`Scenario ${id} must live in scenarios/${id}.js, not ${expectedId}.js`);
  if (!THEMES.includes(value.theme))
    throw new Error(`Scenario ${id}: theme must be one of ${THEMES.join(", ")}`);
  validateSeed(value.seed);
  if (value.gpui !== undefined && !Array.isArray(value.gpui))
    throw new Error(`Scenario ${id}: gpui must be a list of steps`);
  return Object.freeze({
    id,
    theme: value.theme,
    seed: value.seed,
    gpui: Object.freeze(
      (value.gpui ?? []).map((step) => Object.freeze([...validateGpuiStep(step)]))
    )
  });
}

// The gpui:control commands of one scenario, sent after `scenario <id>` has started the GPUI
// application in its state and before the capture. Each input command returns once the
// application says it is idle again, so the steps need no sleeps.
export function gpuiSteps(scenario) {
  return (scenario.gpui ?? []).map(validateGpuiStep);
}

// Where the pointer of a fresh private display rests: the middle of the screen.
export const POINTER_HOME = Object.freeze([String(SCREEN.width / 2), String(SCREEN.height / 2)]);

// Every scenario of the directory, by id, in id order.
export async function loadCatalog(directory = scenariosDirectory) {
  const catalog = new Map();
  const ids = (await fs.readdir(directory))
    .filter((name) => name.endsWith(".js"))
    .map((name) => name.slice(0, -".js".length))
    .sort();
  for (const id of ids) {
    const module = await import(pathToFileURL(path.join(directory, `${id}.js`)).href);
    catalog.set(id, validateScenario(module.default, id));
  }
  return catalog;
}

// The `kit` board of every shared control (`KIT` of scenario.rs) is no catalogue scenario: it
// has no file, no catalogue entry and no specs. `gpui:control start --scenario kit` starts on it
// for review, with no media and in the dark mode the board does not use.
export const KIT_BOARD = Object.freeze({
  id: "kit",
  theme: "dark",
  seed: "empty",
  gpui: Object.freeze([])
});

export function requireScenario(catalog, id) {
  validateScenarioId(id);
  if (id === KIT_BOARD.id && !catalog.has(id)) return KIT_BOARD;
  const scenario = catalog.get(id);
  if (!scenario)
    throw new Error(`Unknown scenario ${id}; known: ${[...catalog.keys()].join(", ") || "none"}`);
  return scenario;
}
