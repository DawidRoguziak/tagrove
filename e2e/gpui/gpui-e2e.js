#!/usr/bin/env node
import { existsSync } from "node:fs";
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { projectRoot } from "../../scripts/gpui-build-e2e.mjs";
import { createController, signalExitCodes } from "./controller.js";
import { GPUI_CONTROL_LOCK } from "./gpui-control-support.js";
import {
  evidenceStem,
  findLibmpv,
  formatResult,
  listLines,
  loadSpecs,
  parseE2eArguments,
  runSpecs,
  selectSpecs,
  sessionStartArguments
} from "./gpui-e2e-support.js";
import { readManifest, seedSessionMedia } from "./session-files.js";

// `bun run test:e2e:gpui`: the specs of e2e/gpui/specs through one real GPUI session. It starts
// one gpui:control session (which builds the E2E binary behind its guards and seeds a fresh
// temporary media root) in the scenario of the first spec, switches the scenario between specs,
// drives each spec's steps through the real window with xdotool, and always stops the session.
// A failed step leaves a screenshot, the application log and the error in
// artifacts/gpui-control/<session>/, ends its spec, and the run goes on with the next spec; the
// exit status is 1 when anything failed.
//
// Display-bound and serial: it refuses to start while the gpui:control lock exists, and
// gpui:control start refuses again once it holds the lock.

const gpuiControl = fileURLToPath(new URL("./gpui-control.js", import.meta.url));

async function main() {
  const options = parseE2eArguments(process.argv.slice(2));
  const specs = await loadSpecs();
  if (options.list) {
    for (const line of listLines(selectSpecs(specs, options).run)) console.log(line);
    return;
  }
  if (existsSync(path.join(projectRoot, GPUI_CONTROL_LOCK)))
    throw new Error(
      `Refusing to run the GPUI session test: ${GPUI_CONTROL_LOCK} exists: a gpui:control session owns this checkout. Stop it first; never delete a live lock.`
    );

  const plan = selectSpecs(specs, options, { libmpv: await findLibmpv(), env: process.env });
  for (const { spec, reason } of plan.skipped)
    console.log(`# skipped spec ${spec.name} (${spec.tier}): ${reason}`);
  if (plan.refused) throw new Error(`Refusing to run the GPUI session test: ${plan.refused}`);
  if (plan.run.length === 0) {
    console.log("# no spec to run");
    return;
  }

  const controller = createController("gpui", gpuiControl, {
    ipc: true,
    startArguments: sessionStartArguments(plan.run)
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
    const command = (name, ...args) => controller.command(name, ...args);
    // What the window showed and what the application logged when a step failed.
    const evidence = async (spec, index, step, error) => {
      const stem = path.join(evidenceDirectory, evidenceStem(index, step.name, spec.name));
      const notes = { spec: spec.name, step: step.name, error: String(error?.stack ?? error) };
      const shot = await command("screenshot").catch((failure) => {
        notes.screenshotError = String(failure.message);
        return null;
      });
      if (shot?.file) await fs.copyFile(shot.file, `${stem}.png`);
      const logs = await command("logs").catch((failure) => {
        notes.logsError = String(failure.message);
        return null;
      });
      if (logs?.process !== undefined) await fs.writeFile(`${stem}.log`, logs.process);
      notes.snapshot = await command("probe")
        .then((value) => value.snapshot)
        .catch(() => null);
      await fs.writeFile(`${stem}.json`, `${JSON.stringify(notes, null, 2)}\n`);
      return path.relative(projectRoot, `${stem}.{png,log,json}`);
    };
    // Besides `command`, a step gets the session's evidence folder, its manifest (read anew,
    // for session-files.js), `halt`, which stops the application alone so that readDb may
    // open media.db, and `restart`, which starts the application again on the same profile and
    // media (persistence), and `seed`, which writes a generated `large:<n>` seed into the
    // session's empty media directory (the scale tier; session-files.js seedSessionMedia).
    const context = (spec) => ({
      spec: spec.name,
      evidence: evidenceDirectory,
      manifest: () => readManifest(evidenceDirectory),
      seed: async (seed) => seedSessionMedia(await readManifest(evidenceDirectory), seed),
      halt: () => command("halt"),
      restart: (timeoutMs) => command("restart", ...(timeoutMs ? [String(timeoutMs)] : []))
    });
    const started = Date.now();
    outcome = await runSpecs(plan.run, command, {
      startedScenario: plan.run[0].scenario,
      evidence,
      context,
      announce: (spec) =>
        console.log(`# spec ${spec.name} (${spec.tier}, scenario ${spec.scenario})`),
      report: (result, number) => console.log(formatResult(result, number))
    });
    for (const spec of outcome.outcomes)
      for (const name of spec.skipped) console.log(`# skipped: ${spec.spec}: ${name}`);
    const failed = outcome.failed.length ? `; failed specs: ${outcome.failed.join(", ")}` : "";
    console.log(
      `# ${outcome.passed}/${outcome.total} steps of ${plan.run.length} specs passed in ${Date.now() - started} ms${failed}; session ${path.relative(projectRoot, evidenceDirectory)}`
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
