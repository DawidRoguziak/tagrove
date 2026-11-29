import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { COMMAND_CLASS, validateRequest } from "../control-support.js";
import {
  INPUT_COMMANDS,
  SCREEN,
  validateRequest as validateGpuiRequest,
  validateScenarioId
} from "./gpui-control-support.js";
import { TIMELINE_GROUP_KEY, TIMELINE_GROUP_TILES, validateSeed } from "./seed.js";

// Comparison scenarios: one file per scenario in scenarios/<id>.js, default-exporting
//   { id, theme: "dark" | "light", seed: one of SEEDS, tauri: [[command, ...args], ...],
//     gpui: [[command, ...args], ...] (optional) }
// The same id starts the GPUI application in that state (`media_tagger_gpui --scenario <id>`,
// src-gpui/crates/media_tagger_client/src/scenario.rs). `tauri` holds the app:control commands
// that bring the Tauri application there, after the harness has applied `theme` and `seed`
// (tauriSteps). `gpui` holds gpui:control commands sent to the GPUI window after it started in
// its state and before the capture (gpuiSteps): real pointer and keyboard input, for a scenario
// that is about an input (a hover, a Tab). The catalogue with the descriptions is `scenarios` in
// docs/plans/gpui-port/epics.json.
//
// Activation. Neither private display has a window manager, so a window is inactive until it is
// given the input focus. A scenario without `gpui` steps is captured in two inactive windows:
// no caret, no focus ring. The first input command of gpui:control makes the GPUI window the
// active one (`xdotool windowfocus`), so a scenario with `gpui` input is captured in an active
// GPUI window, and its `tauri` steps must activate the Tauri window as well, with a native click
// (`["native", "click", x, y]`: the GTK WebView has the focus only after one, and only then does
// WebKit match `:focus-visible`). `capturesActiveWindows` says which kind a scenario is, and
// scenarios.test.js holds every scenario file to the rule.

export const scenariosDirectory = fileURLToPath(new URL("./scenarios", import.meta.url));
export const THEMES = Object.freeze(["dark", "light"]);

// A scenario step may act on the UI and wait for it. It may not manage the session or read
// evidence: the harness starts, captures and stops.
export const STEP_COMMANDS = Object.freeze(
  Object.keys(COMMAND_CLASS).filter(
    (command) => COMMAND_CLASS[command] === "act" || command === "wait" || command === "refresh"
  )
);

export function validateStep(step) {
  if (!Array.isArray(step) || !step.length || step.some((part) => typeof part !== "string"))
    throw new Error(`A scenario step is [command, ...arguments] of strings: ${JSON.stringify(step)}`);
  const [command, ...args] = step;
  if (!STEP_COMMANDS.includes(command))
    throw new Error(`Scenario steps cannot run ${JSON.stringify(command)}`);
  validateRequest({ command, args });
  return step;
}

// A step for the GPUI window may send input and wait (for idle or for a fact of the snapshot).
// Like a Tauri step it may not manage the session or read evidence.
export const GPUI_STEP_COMMANDS = Object.freeze([...INPUT_COMMANDS, "wait"]);

export function validateGpuiStep(step) {
  if (!Array.isArray(step) || !step.length || step.some((part) => typeof part !== "string"))
    throw new Error(`A scenario step is [command, ...arguments] of strings: ${JSON.stringify(step)}`);
  const [command, ...args] = step;
  if (!GPUI_STEP_COMMANDS.includes(command))
    throw new Error(`GPUI scenario steps cannot run ${JSON.stringify(command)}`);
  validateGpuiRequest({ command, args });
  return step;
}

export function validateScenario(value, expectedId) {
  if (!value || typeof value !== "object") throw new Error("A scenario is an object");
  const unknown = Object.keys(value).filter(
    (key) => !["id", "theme", "seed", "tauri", "gpui"].includes(key)
  );
  if (unknown.length) throw new Error(`Unknown scenario fields: ${unknown.join(", ")}`);
  const id = validateScenarioId(value.id);
  if (expectedId !== undefined && id !== expectedId)
    throw new Error(`Scenario ${id} must live in scenarios/${id}.js, not ${expectedId}.js`);
  if (!THEMES.includes(value.theme))
    throw new Error(`Scenario ${id}: theme must be one of ${THEMES.join(", ")}`);
  validateSeed(value.seed);
  if (!Array.isArray(value.tauri)) throw new Error(`Scenario ${id}: tauri must be a list of steps`);
  if (value.gpui !== undefined && !Array.isArray(value.gpui))
    throw new Error(`Scenario ${id}: gpui must be a list of steps`);
  return Object.freeze({
    id,
    theme: value.theme,
    seed: value.seed,
    tauri: Object.freeze(value.tauri.map((step) => Object.freeze([...validateStep(step)]))),
    gpui: Object.freeze((value.gpui ?? []).map((step) => Object.freeze([...validateGpuiStep(step)])))
  });
}

// The gpui:control commands of one scenario, sent after `scenario <id>` has started the GPUI
// application in its state and before the capture. Each input command returns once the
// application says it is idle again, so the steps need no sleeps.
export function gpuiSteps(scenario) {
  return (scenario.gpui ?? []).map(validateGpuiStep);
}

// Whether the scenario's captures show active windows: its GPUI steps send input, and the first
// input of a launch activates the window. Its Tauri steps then hold a native click, which
// activates the Tauri window.
export function capturesActiveWindows(scenario) {
  return gpuiSteps(scenario).some(([command]) => INPUT_COMMANDS.includes(command));
}

// Where the pointer of a fresh private display rests: the middle of the screen.
export const POINTER_HOME = Object.freeze([String(SCREEN.width / 2), String(SCREEN.height / 2)]);

// The gpui:control commands sent after the capture of a scenario whose steps sent input: the
// pointer goes back to where the display had it. One gpui:control session serves every scenario
// of a run and `scenario <id>` restarts the application, not the display, so a pointer left
// where this scenario put it would have the next one draw whatever lies there hovered: its
// capture would depend on the scenarios before it. gpui:control makes the same move at the start
// of every launch (beginLaunch of gpui-control-support.js), which also covers an application
// that died before this step, an input command, could reach it; this step leaves the display as
// the run found it right after the capture.
export function gpuiRestoreSteps(scenario) {
  return capturesActiveWindows(scenario) ? [validateGpuiStep(["move", ...POINTER_HOME])] : [];
}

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

export function requireScenario(catalog, id) {
  validateScenarioId(id);
  const scenario = catalog.get(id);
  if (!scenario)
    throw new Error(`Unknown scenario ${id}; known: ${[...catalog.keys()].join(", ") || "none"}`);
  return scenario;
}

const SETTINGS_OPEN = [
  ["click", 'button[aria-label="Open settings"]'],
  ["wait", '[data-testid="scan-settings-section"]']
];
// Leaving the settings page restores focus to its button. The reload after it drops that and
// every other transient state, so the capture shows what a fresh start on the prepared
// profile shows, which is what a GPUI scenario start is.
const SETTINGS_CLOSE = [
  ["click", 'button[aria-label="Back"]'],
  ["wait", "#open-settings-button"],
  ["refresh"]
];
const THEME_LIGHT = [
  ["scroll", "#settings-appearance"],
  // The label, as the desktop specs do: its invisible radio input covers the visible span.
  ["click", '.theme-choice:has(input[value="light"])'],
  ["wait", 'html[data-theme="light"]']
];
// `app:control start` always indexes its own seeded root. Removing that root through the
// settings page leaves a library with no scan roots and no assets.
const LIBRARY_EMPTY = [
  ["scroll", "#settings-scan"],
  ["click", '//*[@data-testid="scan-settings-section"]//li//button[normalize-space(.)="Remove"]'],
  ["wait", '[role="dialog"][aria-labelledby="remove-scan-root-confirm-heading"]'],
  [
    "click",
    '//*[@role="dialog"][@aria-labelledby="remove-scan-root-confirm-heading"]//button[normalize-space(.)="Remove"]'
  ],
  ["wait", '[data-testid="scan-settings-section"] li', "gone"],
  ["wait", "idle"]
];

// The `duplicates` seed: the harness has added one file to the root `app:control start` indexed
// (compare.js, `addControlDuplicate`); a rescan through the settings page indexes it.
const LIBRARY_RESCAN = [
  ["scroll", "#settings-scan"],
  ["click", '//*[@data-testid="scan-settings-section"]//button[normalize-space(.)="Rescan all"]'],
  ["wait", '//*[@data-testid="scan-settings-section"]//*[starts-with(normalize-space(text()),"Done. Indexed:")]'],
  ["wait", "idle"]
];

// The `timeline` seed: the harness has replaced the control seed in the root `app:control start`
// indexed with the timeline files (compare.js, `replaceControlSeedWithTimeline`); the same rescan
// drops the seven control assets and indexes the 120 new ones. Back in the gallery, the seed's
// one media group is made through the bulk dock: a click on the first of `TIMELINE_GROUP_TILES`
// and a Control-click on each further one (the board lists them as selected), the key typed on the
// Group & order tab, and Apply. The tile carries its group as a hidden text once the write is
// published. Bulk mode is turned off again and a reload drops the dock and every transient state.
const groupTile = (index) => `button[data-asset-index="${index}"]`;
const LIBRARY_TIMELINE_GROUP = [
  ["wait", groupTile(Math.max(...TIMELINE_GROUP_TILES))],
  ["click", 'button[aria-label="Enable bulk actions"]'],
  ["wait", 'button[aria-label="Disable bulk actions"]'],
  ...TIMELINE_GROUP_TILES.map((index, position) =>
    position ? ["modclick", "Control", groupTile(index)] : ["click", groupTile(index)]
  ),
  ["wait", `[data-testid="bulk-action-panel"][data-selected-count="${TIMELINE_GROUP_TILES.length}"]`],
  ["click", '[data-testid="bulk-tab-group"]'],
  ["wait", '[data-testid="bulk-group-panel"]'],
  ["fill", "#bulk-group-key-input", TIMELINE_GROUP_KEY],
  ["wait", '[data-testid="bulk-inline-order-grid"]'],
  ["click", '[data-testid="bulk-apply-group"]'],
  ...TIMELINE_GROUP_TILES.map((index) => [
    "wait",
    `//button[@data-asset-index="${index}"][normalize-space(.)="Part of a media group"]`
  ]),
  ["wait", '[data-testid="bulk-apply-group"]', "enabled"],
  ["click", 'button[aria-label="Disable bulk actions"]'],
  ["wait", 'button[aria-label="Enable bulk actions"]'],
  ["refresh"],
  ["wait", '[role="slider"][aria-label="Timeline"]']
];

// The app:control commands of one scenario, from the state `app:control start` leaves (English,
// dark theme, the `control` seed indexed, gallery view): theme and seed through the settings
// page (the light theme chosen, the root removed for `empty` or rescanned for `duplicates` and
// `timeline`) and a reload, the media group of the `timeline` seed and another reload, then the
// scenario's own steps, then a wait until no loader is visible.
export function tauriSteps(scenario) {
  const settings = [
    ...(scenario.theme === "light" ? THEME_LIGHT : []),
    ...(scenario.seed === "empty" ? LIBRARY_EMPTY : []),
    ...(scenario.seed === "duplicates" || scenario.seed === "timeline" ? LIBRARY_RESCAN : [])
  ];
  return [
    ...(settings.length ? [...SETTINGS_OPEN, ...settings, ...SETTINGS_CLOSE] : []),
    ...(scenario.seed === "empty" ? [["wait", '//h3[normalize-space(.)="No folders attached"]']] : []),
    ...(scenario.seed === "timeline" ? LIBRARY_TIMELINE_GROUP : []),
    ...scenario.tauri,
    ["wait", "idle"]
  ].map(validateStep);
}
