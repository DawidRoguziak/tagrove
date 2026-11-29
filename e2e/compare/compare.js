#!/usr/bin/env node
import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { projectRoot } from "../../scripts/gpui-build-e2e.mjs";
import {
  buildResult,
  controlMediaRoot,
  GPUI_IMAGE,
  OUTPUT_DIRECTORY,
  parseCompareArguments,
  RESULT_FILE,
  resetScenarioOutput,
  SIDE_BY_SIDE_IMAGE,
  TAURI_IMAGE
} from "./compare-support.js";
import { createController, signalExitCodes } from "./controller.js";
import {
  captureWithGalleryBar,
  GALLERY_BAR_STRIP,
  galleryBarStripArguments,
  readGalleryBar
} from "./gallery-bar.js";
import {
  desktopConflict,
  GPUI_CONTROL_LOCK,
  parseImageInfo,
  SCREEN
} from "./gpui-control-support.js";
import {
  gpuiRestoreSteps,
  gpuiSteps,
  loadCatalog,
  requireScenario,
  tauriSteps
} from "./scenarios.js";
import { addControlDuplicate, replaceControlSeedWithTimeline } from "./seed.js";

// `bun run compare:ui <scenario...>`: captures the same named state of the Tauri application
// (through app:control and the scenario's steps) and of the GPUI application (through
// gpui:control: its start state, then the scenario's input steps, if it has any), and leaves
// tauri.png, gpui.png, side-by-side.png and result.json in artifacts/gpui-compare/<scenario>/.
// The two applications never run at the same time: every Tauri capture finishes and stops its
// session before the GPUI session starts.

const execFileAsync = promisify(execFile);
const tauriControl = fileURLToPath(new URL("../control.js", import.meta.url));
const gpuiControl = fileURLToPath(new URL("./gpui-control.js", import.meta.url));

// The controller whose session is live, if any; an interrupted run stops it before exiting.
let active = null;
// Set by the first signal. From then on nothing new starts: the run only stops what it started
// and waits for the exit the signal handler performs.
let interrupted = false;
const haltIfInterrupted = () => (interrupted ? new Promise(() => {}) : Promise.resolve());

async function withController(controller, work) {
  await haltIfInterrupted();
  active = controller;
  try {
    const readyValue = await controller.start();
    return await work(readyValue);
  } finally {
    await controller.stop();
    active = null;
    await haltIfInterrupted();
  }
}

async function imageInfo(file) {
  const { stdout } = await execFileAsync("magick", ["identify", "-format", "%# %w %h", file], {
    encoding: "utf8"
  });
  return parseImageInfo(stdout);
}

// What a capture shows of WebKit's overlay scrollbar on the gallery (gallery-bar.js).
async function galleryBar(file, theme) {
  const { width, height } = GALLERY_BAR_STRIP;
  const { stdout } = await execFileAsync("magick", galleryBarStripArguments(file), {
    encoding: "buffer",
    maxBuffer: width * height * 3 + 1024
  });
  return readGalleryBar({ data: stdout, width, height }, theme);
}

async function captureTauri(scenario, directory) {
  const controller = createController("tauri", tauriControl);
  return withController(controller, async (readyValue) => {
    try {
      // The `duplicates` seed is the control seed `app:control start` indexed plus one file; the
      // scenario's first steps rescan the root through the settings page (tauriSteps).
      if (scenario.seed === "duplicates")
        await addControlDuplicate(
          controlMediaRoot(readyValue, await fs.realpath(os.tmpdir()))
        );
      // The `timeline` seed replaces the control seed in that root; the same rescan indexes it.
      if (scenario.seed === "timeline")
        await replaceControlSeedWithTimeline(
          controlMediaRoot(readyValue, await fs.realpath(os.tmpdir()))
        );
      for (const [name, ...args] of tauriSteps(scenario)) await controller.command(name, ...args);
    } catch (error) {
      // Keep what the window showed when a step failed; it is not the reference image.
      const failed = await controller.command("screenshot").catch(() => null);
      if (failed?.file) await fs.copyFile(failed.file, path.join(directory, "tauri-failed.png"));
      throw error;
    }
    let shot;
    if (scenario.seed === "timeline") {
      // The scenarios of the timeline seed are captured with WebKit's overlay scrollbar on the
      // gallery, which is there only for a while after their last native pointer move. A
      // screenshot that does not hold it at full strength says when it was taken, not what the
      // application draws. One taken while the bar still appeared is taken again; one that
      // still does not hold it is kept as such and fails this side instead of becoming the
      // reference.
      const capture = await captureWithGalleryBar({
        screenshot: () => controller.command("screenshot"),
        read: (taken) => galleryBar(taken.file, scenario.theme),
        theme: scenario.theme,
        onRetake: ({ strength }) =>
          console.log(
            `[tauri] ${scenario.id}: the overlay scrollbar was at ${Math.round(strength * 100)}% ` +
              "of its strength; capturing again"
          )
      });
      if (capture.problem) {
        await fs.copyFile(capture.shot.file, path.join(directory, "tauri-failed.png"));
        throw new Error(capture.problem);
      }
      shot = capture.shot;
    } else shot = await controller.command("screenshot");
    const target = path.join(directory, TAURI_IMAGE);
    await fs.copyFile(shot.file, target);
    return { ok: true, title: readyValue.title, ...(await imageInfo(target)) };
  });
}

async function captureGpui(scenarios, directories) {
  const captures = new Map();
  const controller = createController("gpui", gpuiControl, { ipc: true });
  await withController(controller, async () => {
    for (const scenario of scenarios) {
      try {
        const state = await controller.command("scenario", scenario.id);
        // Real input for a scenario that is about one; each command waits for the application
        // to be idle again.
        for (const [name, ...args] of gpuiSteps(scenario)) await controller.command(name, ...args);
        const shot = await controller.command("screenshot");
        const target = path.join(directories.get(scenario.id), GPUI_IMAGE);
        await fs.copyFile(shot.file, target);
        captures.set(scenario.id, { ok: true, title: state.title, ...(await imageInfo(target)) });
      } catch (error) {
        console.error(`[gpui] ${scenario.id}: ${error.message}`);
        captures.set(scenario.id, { ok: false, error: error.message });
      }
      // After input, also input that failed half-way, the pointer goes home, so the next
      // scenario starts on the display a first scenario finds.
      for (const [name, ...args] of gpuiRestoreSteps(scenario))
        await controller
          .command(name, ...args)
          .catch((error) => console.error(`[gpui] ${scenario.id}: ${error.message}`));
    }
  });
  return captures;
}

async function readDescriptions() {
  try {
    const manifest = JSON.parse(
      await fs.readFile(path.join(projectRoot, "docs/plans/gpui-port/epics.json"), "utf8")
    );
    return manifest.scenarios ?? {};
  } catch {
    return {};
  }
}

async function main() {
  const { list, scenarios: ids } = parseCompareArguments(process.argv.slice(2));
  const catalog = await loadCatalog();
  if (list) {
    for (const scenario of catalog.values())
      console.log(`${scenario.id}\ttheme=${scenario.theme}\tseed=${scenario.seed}`);
    return;
  }
  const scenarios = ids.map((id) => requireScenario(catalog, id));
  const conflict =
    desktopConflict(projectRoot) ??
    (existsSync(path.join(projectRoot, GPUI_CONTROL_LOCK))
      ? `${GPUI_CONTROL_LOCK} exists: a gpui:control session owns this checkout. Stop it first; never delete a live lock.`
      : null);
  if (conflict) throw new Error(`Refusing to compare: ${conflict}`);
  await execFileAsync("magick", ["-version"]).catch(() => {
    throw new Error("compare:ui needs ImageMagick (magick) to read and join the screenshots.");
  });

  for (const [signal, code] of Object.entries(signalExitCodes)) {
    process.once(signal, () => {
      interrupted = true;
      console.error(`compare:ui interrupted by ${signal}; stopping the running session`);
      void (active ? active.stop() : Promise.resolve())
        .catch((error) => console.error(String(error)))
        .finally(() => process.exit(code));
    });
  }

  const directories = new Map();
  for (const scenario of scenarios)
    directories.set(scenario.id, await resetScenarioOutput(projectRoot, scenario.id));

  const tauri = new Map();
  for (const scenario of scenarios) {
    console.log(`[compare] ${scenario.id}: Tauri`);
    try {
      tauri.set(scenario.id, await captureTauri(scenario, directories.get(scenario.id)));
    } catch (error) {
      console.error(`[tauri] ${scenario.id}: ${error.message}`);
      tauri.set(scenario.id, { ok: false, error: error.message });
    }
  }

  console.log(`[compare] ${ids.join(", ")}: GPUI`);
  let gpui = new Map();
  try {
    gpui = await captureGpui(scenarios, directories);
  } catch (error) {
    console.error(`[gpui] ${error.message}`);
    for (const scenario of scenarios)
      if (!gpui.has(scenario.id)) gpui.set(scenario.id, { ok: false, error: error.message });
  }

  const descriptions = await readDescriptions();
  // result.json names these directories instead of quoting them; see portableError.
  const places = [
    [projectRoot, "<checkout>"],
    [os.tmpdir(), "<tmp>"],
    [await fs.realpath(os.tmpdir()).catch(() => os.tmpdir()), "<tmp>"],
    [os.homedir(), "<home>"]
  ];
  let failed = false;
  for (const scenario of scenarios) {
    const directory = directories.get(scenario.id);
    const sides = { tauri: tauri.get(scenario.id), gpui: gpui.get(scenario.id) };
    let sideBySide = false;
    if (sides.tauri?.ok && sides.gpui?.ok) {
      await execFileAsync("magick", [
        path.join(directory, TAURI_IMAGE),
        path.join(directory, GPUI_IMAGE),
        "+append",
        path.join(directory, SIDE_BY_SIDE_IMAGE)
      ]);
      sideBySide = true;
    }
    const result = buildResult({
      scenario,
      description: descriptions[scenario.id],
      screen: SCREEN,
      ...sides,
      sideBySide,
      places
    });
    await fs.writeFile(path.join(directory, RESULT_FILE), `${JSON.stringify(result, null, 2)}\n`);
    failed ||= !result.ok;
    console.log(
      `[compare] ${scenario.id}: ${result.ok ? "ok" : "FAILED"} -> ${path.join(OUTPUT_DIRECTORY, scenario.id)}`
    );
  }
  if (failed) process.exitCode = 1;
}

main().catch((error) => {
  console.error(String(error.message ?? error));
  process.exitCode = 1;
});
