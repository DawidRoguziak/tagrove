#!/usr/bin/env node
import { existsSync } from "node:fs";
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { projectRoot } from "../../scripts/gpui-build-e2e.mjs";
import { createController, signalExitCodes } from "./controller.js";
import { desktopConflict, GPUI_CONTROL_LOCK } from "./gpui-control-support.js";
import {
  E2E_SCENARIO,
  evidenceStem,
  formatResult,
  parseE2eArguments,
  runSteps,
  SMOKE_STEPS
} from "./gpui-e2e-support.js";

// `bun run test:e2e:gpui`: an automatic test of a real GPUI session. It starts one gpui:control
// session (which builds the E2E binary behind its guards and seeds a fresh temporary media
// root), drives the smoke of gpui-e2e-support.js through the real window with xdotool, and
// always stops the session. A failed step leaves a screenshot, the application log and the
// error in artifacts/gpui-control/<session>/.
//
// Display-bound and serial like desktop E2E, app:control and compare:ui: it refuses to start
// beside any of them, and gpui:control start refuses again once it holds the lock.

const gpuiControl = fileURLToPath(new URL("./gpui-control.js", import.meta.url));

async function main() {
  const { list } = parseE2eArguments(process.argv.slice(2));
  if (list) {
    for (const [index, step] of SMOKE_STEPS.entries()) console.log(`${index + 1} ${step.name}`);
    return;
  }
  const conflict =
    desktopConflict(projectRoot) ??
    (existsSync(path.join(projectRoot, GPUI_CONTROL_LOCK))
      ? `${GPUI_CONTROL_LOCK} exists: a gpui:control session owns this checkout. Stop it first; never delete a live lock.`
      : null);
  if (conflict) throw new Error(`Refusing to run the GPUI session test: ${conflict}`);

  const controller = createController("gpui", gpuiControl, {
    ipc: true,
    startArguments: ["--scenario", E2E_SCENARIO]
  });
  let interrupted = false;
  for (const [signal, code] of Object.entries(signalExitCodes)) {
    process.once(signal, () => {
      interrupted = true;
      console.error(`test:e2e:gpui interrupted by ${signal}; stopping the session`);
      void controller
        .stop()
        .catch((error) => console.error(String(error)))
        .finally(() => process.exit(code));
    });
  }

  let outcome;
  try {
    const ready = await controller.start();
    const evidenceDirectory = ready.evidence;
    // What the window showed and what the application logged when a step failed.
    const evidence = async (index, step, error) => {
      const stem = path.join(evidenceDirectory, evidenceStem(index, step.name));
      const notes = { step: step.name, error: String(error?.stack ?? error) };
      const shot = await controller.command("screenshot").catch((failure) => {
        notes.screenshotError = String(failure.message);
        return null;
      });
      if (shot?.file) await fs.copyFile(shot.file, `${stem}.png`);
      const logs = await controller.command("logs").catch((failure) => {
        notes.logsError = String(failure.message);
        return null;
      });
      if (logs?.process !== undefined) await fs.writeFile(`${stem}.log`, logs.process);
      notes.snapshot = await controller
        .command("probe")
        .then((value) => value.snapshot)
        .catch(() => null);
      await fs.writeFile(`${stem}.json`, `${JSON.stringify(notes, null, 2)}\n`);
      return path.relative(projectRoot, `${stem}.{png,log,json}`);
    };
    const started = Date.now();
    outcome = await runSteps(SMOKE_STEPS, (name, ...args) => controller.command(name, ...args), {
      evidence,
      report: (result, index) => console.log(formatResult(result, index))
    });
    for (const name of outcome.skipped) console.log(`# skipped: ${name}`);
    const passed = outcome.results.filter((result) => result.ok).length;
    console.log(
      `# ${passed}/${SMOKE_STEPS.length} steps passed in ${Date.now() - started} ms; session ${path.relative(projectRoot, evidenceDirectory)}`
    );
  } finally {
    // Also after a failed start or step: the session never outlives the test.
    if (!interrupted) await controller.stop();
  }
  if (!outcome?.ok) process.exitCode = 1;
}

main().catch((error) => {
  console.error(String(error.message ?? error));
  process.exitCode = 1;
});
