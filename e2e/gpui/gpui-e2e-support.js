import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { validateScenarioId } from "./gpui-control-support.js";

// The pure parts of `bun run test:e2e:gpui` (gpui-e2e.js): the command line, the specs of
// e2e/gpui/specs and their selection by tier, and running their steps through one gpui:control
// session. Nothing here starts a session.

// A spec is a module of e2e/gpui/specs that exports `name` (its file name), `tier`, the
// `scenario` it starts from and its `steps` ({name, run(command, context)}).
export const TIERS = Object.freeze(["core", "video", "scale"]);
export const TIER_CHOICES = Object.freeze([...TIERS, "all"]);
// Without --tier or --spec: the core tier, and the video tier when libmpv is found.
export const DEFAULT_TIERS = Object.freeze(["core", "video"]);
// The scale tier runs only with this variable set to 1.
export const SCALE_VARIABLE = "MEDIATAGGER_E2E_SCALE";
// The spec run first within its tier, so a broken window shows before the longer specs.
export const FIRST_SPEC = "smoke";
export const specsDirectory = fileURLToPath(new URL("./specs", import.meta.url));

const usage =
  "Usage: bun run test:e2e:gpui [--tier core|video|scale|all | --spec <name> ...] [--list]";

export function parseE2eArguments(args) {
  const options = { list: false, tier: null, specs: [] };
  const unknown = () => new Error(`Unknown arguments ${JSON.stringify(args)}. ${usage}`);
  for (let index = 0; index < args.length; index += 1) {
    const argument = args[index];
    if (argument === "--list" && !options.list) options.list = true;
    else if (argument === "--tier" && options.tier === null) {
      const value = args[++index];
      if (!TIER_CHOICES.includes(value)) throw unknown();
      options.tier = value;
    } else if (argument === "--spec") {
      const value = args[++index];
      if (typeof value !== "string" || value.startsWith("--")) throw unknown();
      validateSpecName(value);
      if (!options.specs.includes(value)) options.specs.push(value);
    } else throw unknown();
  }
  if (options.tier !== null && options.specs.length)
    throw new Error(`--tier and --spec do not go together. ${usage}`);
  return options;
}

const SPEC_NAME = /^[a-z0-9]+(-[a-z0-9]+)*$/;

function validateSpecName(name) {
  if (typeof name !== "string" || name.length > 64 || !SPEC_NAME.test(name))
    throw new Error(
      `Invalid spec name ${JSON.stringify(name)}: lower-case words joined by hyphens.`
    );
  return name;
}

// The checked, frozen form of a spec module; `expectedName` is its file name without .js.
export function validateSpec(value, expectedName) {
  const where = `spec ${expectedName}`;
  if (validateSpecName(value?.name) !== expectedName)
    throw new Error(`${where}: its name must be its file name, not ${JSON.stringify(value?.name)}`);
  if (!TIERS.includes(value.tier))
    throw new Error(`${where}: the tier must be one of ${TIERS.join(", ")}`);
  validateScenarioId(value.scenario);
  if (!Array.isArray(value.steps) || value.steps.length === 0)
    throw new Error(`${where}: steps must be a non-empty array`);
  const names = new Set();
  for (const step of value.steps) {
    if (typeof step?.name !== "string" || step.name.trim() === "" || typeof step.run !== "function")
      throw new Error(`${where}: every step has a name and a run function`);
    if (names.has(step.name)) throw new Error(`${where}: the step "${step.name}" is there twice`);
    names.add(step.name);
  }
  return Object.freeze({
    name: value.name,
    tier: value.tier,
    scenario: value.scenario,
    steps: Object.freeze([...value.steps])
  });
}

// Tier order, the first spec, then the name.
export function orderSpecs(specs) {
  const rank = (spec) => (spec.name === FIRST_SPEC ? 0 : 1);
  return [...specs].sort(
    (a, b) =>
      TIERS.indexOf(a.tier) - TIERS.indexOf(b.tier) ||
      rank(a) - rank(b) ||
      a.name.localeCompare(b.name)
  );
}

// Every spec of the directory, checked and ordered.
export async function loadSpecs(directory = specsDirectory) {
  const files = (await fs.readdir(directory)).filter((file) => file.endsWith(".js")).sort();
  const specs = [];
  for (const file of files)
    specs.push(
      validateSpec(await import(pathToFileURL(path.join(directory, file)).href), file.slice(0, -3))
    );
  return orderSpecs(specs);
}

// What a run does with the specs: `run` in order, `skipped` with the reason of each (printed,
// never silent). `refused` is set when an explicit choice (--tier or --spec) cannot run at all.
export function selectSpecs(specs, { tier = null, specs: names = [] } = {}, gates = null) {
  let chosen;
  if (names.length) {
    chosen = names.map((name) => {
      const spec = specs.find((candidate) => candidate.name === name);
      if (!spec)
        throw new Error(
          `Unknown spec ${JSON.stringify(name)}; the specs are ${specs.map((s) => s.name).join(", ")}`
        );
      return spec;
    });
    chosen = orderSpecs(chosen);
  } else {
    const tiers = tier === null ? DEFAULT_TIERS : tier === "all" ? TIERS : [tier];
    chosen = specs.filter((spec) => tiers.includes(spec.tier));
  }
  if (gates === null) return { run: chosen, skipped: [], refused: null };
  const run = [];
  const skipped = [];
  for (const spec of chosen) {
    const reason = gateReason(spec.tier, gates);
    if (reason) skipped.push({ spec, reason });
    else run.push(spec);
  }
  const explicit = names.length > 0 || tier !== null;
  const refused =
    explicit && run.length === 0 && skipped.length > 0
      ? `nothing of the chosen specs can run here: ${[...new Set(skipped.map((s) => s.reason))].join("; ")}`
      : null;
  return { run, skipped, refused };
}

// Why specs of a tier cannot run here, or null. `gates` = {libmpv, env}.
export function gateReason(tier, { libmpv, env }) {
  if (tier === "video" && !libmpv) return "libmpv was not found (ldconfig -p, /usr/lib*)";
  if (tier === "scale" && env?.[SCALE_VARIABLE] !== "1") return `${SCALE_VARIABLE}=1 is not set`;
  return null;
}

// True when ldconfig's cache lists a libmpv shared object.
export function libmpvListed(text) {
  return /^\s*libmpv\.so(\.\d+)*\s/m.test(String(text));
}

export const LIBMPV_FILES = Object.freeze(
  ["/usr/lib", "/usr/lib64", "/usr/lib/x86_64-linux-gnu", "/usr/local/lib"].flatMap((dir) =>
    ["libmpv.so.2", "libmpv.so.1"].map((name) => path.join(dir, name))
  )
);

const execFileAsync = promisify(execFile);
const ldconfig = async (command) =>
  (await execFileAsync(command, ["-p"], { encoding: "utf8", timeout: 10_000 })).stdout;

// Whether the video tier can run: libmpv in ldconfig's cache, or one of the usual files.
export async function findLibmpv({ list = ldconfig, exists = existsSync } = {}) {
  for (const command of ["ldconfig", "/sbin/ldconfig", "/usr/sbin/ldconfig"]) {
    try {
      if (libmpvListed(await list(command))) return true;
      break;
    } catch {
      // Not on this path; try the next one.
    }
  }
  return LIBMPV_FILES.some((file) => exists(file));
}

// The options of the run's one gpui:control start: the first spec's scenario and, when every
// spec of the run is of the scale tier, a measurement session (docs/development/testing.md,
// "Measurement sessions"): the release build, a frame log for `bun run measure frames`, and a
// longer wait for a launch on an indexed large library. A run that mixes tiers keeps the
// debug build of the other specs.
export const SCALE_START_OPTIONS = Object.freeze([
  "--release",
  "--frame-log",
  "--launch-timeout",
  "120000"
]);

export function sessionStartArguments(specs) {
  if (!specs.length) throw new Error("A run without specs starts no session");
  const measured = specs.every((spec) => spec.tier === "scale");
  return ["--scenario", specs[0].scenario, ...(measured ? SCALE_START_OPTIONS : [])];
}

// The lines of --list: each spec with its tier and scenario, then its numbered steps.
export function listLines(specs) {
  return specs.flatMap((spec) => [
    `${spec.name} ${spec.tier} ${spec.scenario}`,
    ...spec.steps.map((step, index) => `  ${index + 1} ${step.name}`)
  ]);
}

// The file name stem of a failed step's evidence: failed-smoke-03-a-search-changes-the-result-count.
export function evidenceStem(index, name, spec = null) {
  const slug = String(name)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 60);
  const prefix = spec === null ? "failed" : `failed-${validateSpecName(spec)}`;
  return `${prefix}-${String(index + 1).padStart(2, "0")}-${slug || "step"}`;
}

// Runs the steps of one spec in order and stops at the first that fails: the later steps build
// on the state the earlier ones left. `evidence(index, step, error)` is called for the failed
// step before anything else happens to the session; what it throws is noted and never hides the
// step's own error. Each step gets `run(command, context)`. `now` is the clock.
export async function runSteps(
  steps,
  command,
  { evidence = async () => {}, report = () => {}, now = Date.now, context = {} } = {}
) {
  const results = [];
  for (const [index, step] of steps.entries()) {
    const started = now();
    try {
      await step.run(command, context);
      results.push({ name: step.name, ok: true, ms: now() - started });
    } catch (error) {
      const result = {
        name: step.name,
        ok: false,
        ms: now() - started,
        error: String(error?.message ?? error)
      };
      try {
        result.evidence = await evidence(index, step, error);
      } catch (evidenceError) {
        result.evidenceError = String(evidenceError?.message ?? evidenceError);
      }
      results.push(result);
      report(result, index);
      break;
    }
    report(results.at(-1), index);
  }
  return {
    ok: results.length === steps.length && results.every((result) => result.ok),
    results,
    skipped: steps.slice(results.length).map((step) => step.name)
  };
}

// Runs the specs through one session. The session was started in `startedScenario`; every
// other spec, and every spec after the first, begins with `scenario <id>` (a fresh profile and
// seed). A failed step ends its spec, and the run goes on with the next one. `report(result,
// number)` gets one result a step with its number in the whole run; `context(spec)` is what
// the steps of a spec get besides `command`.
export async function runSpecs(
  specs,
  command,
  {
    startedScenario = null,
    evidence = async () => {},
    report = () => {},
    announce = () => {},
    context = () => ({}),
    now = Date.now
  } = {}
) {
  const outcomes = [];
  let offset = 0;
  for (const [position, spec] of specs.entries()) {
    announce(spec);
    const first = offset;
    offset += spec.steps.length;
    if (position > 0 || spec.scenario !== startedScenario) {
      const started = now();
      try {
        await command("scenario", spec.scenario);
      } catch (error) {
        const step = { name: `scenario ${spec.scenario}` };
        const result = {
          name: step.name,
          ok: false,
          ms: now() - started,
          error: String(error?.message ?? error)
        };
        try {
          result.evidence = await evidence(spec, -1, step, error);
        } catch (evidenceError) {
          result.evidenceError = String(evidenceError?.message ?? evidenceError);
        }
        report({ ...result, spec: spec.name }, first);
        outcomes.push({
          spec: spec.name,
          ok: false,
          results: [result],
          skipped: spec.steps.map((s) => s.name)
        });
        continue;
      }
    }
    const outcome = await runSteps(spec.steps, command, {
      evidence: (index, step, error) => evidence(spec, index, step, error),
      report: (result, index) => report({ ...result, spec: spec.name }, first + index),
      context: context(spec),
      now
    });
    outcomes.push({ spec: spec.name, ...outcome });
  }
  const passed = outcomes
    .flatMap((outcome) => outcome.results)
    .filter((result) => result.ok).length;
  return {
    ok: outcomes.every((outcome) => outcome.ok),
    outcomes,
    passed,
    total: offset,
    failed: outcomes.filter((outcome) => !outcome.ok).map((outcome) => outcome.spec)
  };
}

// One line a step, in the form of the Test Anything Protocol.
export function formatResult(result, index) {
  const status = result.ok ? "ok" : "not ok";
  const label = result.spec ? `${result.spec}: ${result.name}` : result.name;
  const lines = [`${status} ${index + 1} - ${label} (${result.ms} ms)`];
  if (!result.ok) {
    for (const line of result.error.split("\n")) lines.push(`  # ${line}`);
    if (result.evidence) lines.push(`  # evidence: ${result.evidence}`);
    if (result.evidenceError) lines.push(`  # no evidence: ${result.evidenceError}`);
  }
  return lines.join("\n");
}
