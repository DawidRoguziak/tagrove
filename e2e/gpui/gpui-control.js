#!/usr/bin/env node
import { execFile, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync } from "node:fs";
import fs from "node:fs/promises";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import {
  gpuiE2eBinaryFor,
  gpuiE2eIdentifier,
  gpuiE2eTargetDir,
  gpuiE2eWindowTitle,
  projectRoot,
  validateGpuiE2eBuildConfiguration
} from "../../scripts/gpui-build-e2e.mjs";
import { assertPrivateDisplay } from "../display.js";
import {
  acquireLock,
  assertBakedIdentifier,
  assertInputDisplay,
  assertWindowIdentity,
  beginLaunch,
  chooseDisplayNumber,
  createCommandQueue,
  createLineSplitter,
  createProbeChannel,
  createSettleTracker,
  createXTool,
  dialogAnswer,
  expandTargets,
  GPUI_CONTROL_LOCK,
  IDLE_TIMEOUT_MS,
  INPUT_COMMANDS,
  inputBudgetMs,
  launchTimes,
  liveGroupMembers,
  parseImageInfo,
  parseDialog,
  parseInput,
  restartTimeout,
  parseStartArguments,
  parseTargetName,
  parseWait,
  parseWindowId,
  parseWindowProperties,
  parseXdotoolVersion,
  PROBE_FLAG,
  PROBE_PROTOCOL,
  profileDirectory,
  releaseArguments,
  releaseLock,
  removeOwnedScratch,
  requireIdle,
  resetScenarioState,
  SCRATCH_PREFIX,
  SCREEN,
  SESSION_STOPPING,
  sessionEnvironment,
  stopOwnedGroup,
  targetCenter,
  targetNames,
  validateGpuiIdentity,
  validateRequest,
  validateSessionId,
  validateSocketPath,
  waitForFact,
  windowFocusArguments,
  windowSearchArguments,
  xdotoolArguments
} from "./gpui-control-support.js";
import { loadCatalog, POINTER_HOME, requireScenario } from "./scenarios.js";
import { seedMedia } from "./seed.js";

const execFileAsync = promisify(execFile);
const evidenceRoot = path.join(projectRoot, "artifacts", "gpui-control");
const lockPath = path.join(projectRoot, GPUI_CONTROL_LOCK);
// Above the longest command: an idle wait of two minutes after an input.
const SOCKET_TIMEOUT_MS = 180_000;
const TOOL_TIMEOUT_MS = 15_000;
const WINDOW_TIMEOUT_MS = 30_000;
const SETTLE_TIMEOUT_MS = 20_000;
const SETTLE_INTERVAL_MS = 200;
const signalExitCodes = { SIGHUP: 129, SIGINT: 130, SIGTERM: 143 };
const help = `Usage: bun run gpui:control start [--scenario <id>] [--release] [--frame-log]
                                   [--launch-timeout <ms 20000-120000>]
Keep start running in a terminal or an exec session. It builds the GPUI E2E binary, starts it on
a private Xvfb display with scratch XDG directories and prints READY with a session ID.
For a measurement: --release builds and starts the optimized binary of the same profile,
--frame-log makes the application write one line a frame into the evidence folder
(frames-NN.log, one file a launch), --launch-timeout waits longer for the first idle, and
scenario and restart inherit it.
In another command: bun run gpui:control <command> <session> [arguments]
Observe:
  doctor            Check owned processes, the window title, class and process, the profile,
                    and that xdotool is there for the input commands
  probe             Read what the window shows now: the snapshot of the application's facts
  screenshot        Capture the private display to a PNG
  logs              Read the recent process log
  wait idle [timeoutMs<=120000]
                    Wait until the application says it is idle (default 20000 ms)
  wait <fact> <value> [timeoutMs<=90000]
                    Poll the snapshot until a fact has a value, e.g. wait library.results 7,
                    wait tooltip "Open settings" (default 15000 ms)
  dialog cancel | dialog <path> [path...]
                    Queue the answer of the next file or folder dialog instead of opening
                    it: cancelled, or up to 8 paths relative to the session scratch root
                    (media/export.csv); the application refuses a path outside it (ADR 0063)
  locate <name>     Where the last frame drew a named target, in window pixels, and its
                    middle: tile:<index>, search-field, settings-button, bulk-toggle,
                    theme-card:<id>, language-field, settings-nav:<section>,
                    button:<i18n-key>, field:<id>, control:<id>, timeline-rail (ADR 0063)
Act (x and y are pixels of the 1440x900 window, or @name for the middle of a named target
in move, click, dblclick and drag: click @search-field, drag @tile:0 @tile:5; each command
returns the snapshot once the application is idle again, and fails when it is not idle
within 20000 ms):
  move <x> <y>                     Move the pointer
  click <x> <y> [left|middle|right] [count 1-3] [Shift|Control|Alt joined by +]
  dblclick <x> <y> [button]        click with count 2
  modclick <modifiers> <x> <y> [button]
                                   click while holding modifiers; they are always released
  press <x> <y> [button]           Move and hold a button down
  release [button]                 Let the button go where the pointer is
  drag <x1> <y1> <x2> <y2> [button] [holdMs 0-3000] [modifiers]
                                   Press, hold (default 200 ms), move 6 px, then the rest
  wheel <x> <y> <steps +-50> [modifiers]
                                   Turn the wheel over a point: positive down, negative up
  keys <key> [key...]              Press a key, or several as a chord: keys Control a
  type <text>                      Type printable ASCII text into the focused field
Control:
  scenario <id>     Restart the application in a named state on a fresh profile and seed
  restart [timeoutMs 20000-120000]
                    (default: the session's --launch-timeout)
                    Restart the application on the profile and media directory it has, in
                    no scenario; the answer's launch member has the times of that launch
  halt              Stop the application only: the display, the profile and the media stay,
                    so media.db can be read (e2e/gpui/session-files.js) until restart or
                    scenario starts it again
  stop              Stop owned processes and remove the scratch root; evidence is kept
Scenarios are the files of e2e/gpui/scenarios. Only one GPUI control session per checkout,
and never next to bun run test:e2e:gpui. Input is sent with xdotool to the
session's private display only; the first input command of a launch makes the window the
active one of that display. There are no selectors: the window has no DOM, and a test reads
the snapshot instead (docs/development/testing.md, "GPUI window driver").`;

async function main() {
  const [command, ...rest] = process.argv.slice(2);
  if (!command || command === "help") {
    console.log(help);
    return;
  }
  if (command === "start") {
    await start(parseStartArguments(rest));
    return;
  }
  const [id, ...args] = rest;
  validateSessionId(id);
  const request = validateRequest({ command, args });
  const manifest = JSON.parse(
    await fs.readFile(path.join(evidenceRoot, id, "session.json"), "utf8")
  );
  if (manifest.status === "stopped" && command === "stop") {
    console.log(JSON.stringify({ status: "stopped", evidence: manifest.evidence }));
    return;
  }
  // Input never leaves for a display this command could be running on itself.
  if (INPUT_COMMANDS.includes(command)) assertInputDisplay(manifest, process.env);
  const result = await new Promise((resolve, reject) => {
    const socket = net.createConnection(manifest.socket);
    socket.setTimeout(SOCKET_TIMEOUT_MS, () =>
      socket.destroy(new Error("Control command timed out"))
    );
    socket.once("error", (error) =>
      reject(
        ["ENOENT", "ECONNREFUSED"].includes(error.code)
          ? new Error(
              `The controller for ${id} is not reachable (${error.code}); it may have exited. ` +
                `Inspect ${path.join(evidenceRoot, id, "session.json")} and the checkout lock. ` +
                "Never delete a lock because a client cannot connect."
            )
          : error
      )
    );
    socket.once("connect", () => socket.write(`${JSON.stringify(request)}\n`));
    let response = "";
    socket.on("data", (chunk) => {
      response += chunk;
    });
    socket.once("end", () => {
      try {
        resolve(JSON.parse(response));
      } catch {
        reject(new Error("Controller closed without a response"));
      }
    });
  });
  if (!result.ok) throw new Error(result.error);
  console.log(JSON.stringify(result.value, null, 2));
}

async function start({ scenario: initialScenario, release, frameLog, launchTimeoutMs }) {
  const gpuiE2eBinaryPath = gpuiE2eBinaryFor(release);
  validateGpuiE2eBuildConfiguration();
  validateGpuiIdentity(
    {
      identifier: gpuiE2eIdentifier,
      windowTitle: gpuiE2eWindowTitle,
      targetDir: gpuiE2eTargetDir,
      binaryPath: gpuiE2eBinaryPath
    },
    projectRoot,
    { release }
  );
  const catalog = await loadCatalog();
  if (initialScenario) requireScenario(catalog, initialScenario);
  await fs.mkdir(evidenceRoot, { recursive: true });
  const id = randomBytes(16).toString("hex");
  const lock = await acquireLock(lockPath, { id, pid: process.pid });
  const evidence = path.join(evidenceRoot, id);
  const children = [];
  let scratch;
  let server;
  let manifest;
  let stopping;
  let monitor;
  let display;
  let app;
  let appEnvironment;
  // The control surface of the running application, the X window that takes its input, and
  // whether that window was made the active one since it opened.
  let probe;
  let windowId = null;
  let activated = false;
  let sequence = 0;
  let launches = 0;
  const commands = createCommandQueue({ isStopping: () => Boolean(stopping) });
  const saveManifest = () =>
    fs.writeFile(path.join(evidence, "session.json"), JSON.stringify(manifest, null, 2));
  const record = (value) =>
    fs.appendFile(
      path.join(evidence, "actions.jsonl"),
      `${JSON.stringify({ time: new Date().toISOString(), ...value })}\n`
    );

  // Long-lived children (Xvfb, the application) and the build run in their own process groups,
  // so stopping a group also stops what the child started. cleanup() stops the children that
  // exist when it begins, so nothing is spawned after that: it would outlive the session.
  async function ownedSpawn(command, args, options = {}) {
    const output = await fs.open(path.join(evidence, "process.log"), "a");
    if (stopping) {
      await output.close();
      throw new Error(SESSION_STOPPING);
    }
    // A caller that talks to the child names its pipes around the log's descriptor.
    const { stdio, ...rest } = options;
    const child = spawn(command, args, {
      cwd: projectRoot,
      env: process.env,
      detached: true,
      stdio:
        typeof stdio === "function"
          ? stdio(output.fd)
          : (stdio ?? ["ignore", output.fd, output.fd]),
      ...rest
    });
    children.push(child);
    const started = new Promise((resolve) => {
      child.once("spawn", () => resolve(null));
      child.once("error", resolve);
    });
    child.completed = new Promise((resolve) => {
      child.once("exit", (code, signal) => resolve({ code, signal }));
      child.once("error", (error) => resolve({ error }));
    });
    await output.close();
    const error = await started;
    if (error) {
      children.splice(children.indexOf(child), 1);
      throw error;
    }
    return child;
  }

  async function retire(child) {
    await stopOwnedGroup(child);
    const index = children.indexOf(child);
    if (index >= 0) children.splice(index, 1);
  }

  async function run(command, args, options = {}) {
    const child = await ownedSpawn(command, args, options);
    const { code, signal, error } = await child.completed;
    // Retire short-lived commands now, so a long session never retains stale tool PIDs.
    await retire(child);
    if (code !== 0)
      throw new Error(
        `${command} failed (${error ?? code ?? signal}); see ${evidence}/process.log`
      );
  }

  const alive = async (child) =>
    Boolean(child) &&
    child.exitCode === null &&
    child.signalCode === null &&
    (await liveGroupMembers(child.pid)).length > 0;

  // X tools get the display and authority of the session manifest only, after the same
  // private-display proof the specs use before a native capture.
  const xTool = createXTool({
    manifest: () => manifest,
    searchPath: process.env.PATH,
    prove: assertPrivateDisplay,
    execute: execFileAsync,
    timeoutMs: TOOL_TIMEOUT_MS
  });

  // One input in the application window, and the application's word that it is idle again.
  // The first input of a launch makes the window the active one of the display first, as the
  // window a user works in is.
  async function input(command, action) {
    assertInputDisplay(manifest, process.env);
    windowId ??= parseWindowId(
      (await xTool("xdotool", windowSearchArguments(gpuiE2eWindowTitle))).stdout
    );
    if (!activated) {
      await xTool("xdotool", windowFocusArguments(windowId));
      requireIdle(
        await probe.request("idle", { timeoutMs: IDLE_TIMEOUT_MS }),
        "after its window was activated"
      );
      activated = true;
    }
    try {
      await xTool("xdotool", xdotoolArguments(action, windowId), inputBudgetMs(action));
    } catch (error) {
      // Nothing stays pressed for the next command.
      const release = releaseArguments(action);
      if (release.length) await xTool("xdotool", release).catch(() => {});
      throw new Error(`xdotool failed for ${command}: ${error.stderr?.trim() || error.message}`);
    }
    return requireIdle(
      await probe.request("idle", { timeoutMs: IDLE_TIMEOUT_MS }),
      `after ${command}`
    );
  }

  async function capture(file) {
    await xTool("import", ["-display", manifest.display, "-window", "root", `png:${file}`]);
    const { stdout } = await execFileAsync("magick", ["identify", "-format", "%# %w %h", file], {
      timeout: TOOL_TIMEOUT_MS,
      encoding: "utf8"
    });
    return parseImageInfo(stdout);
  }

  async function windowProperties() {
    try {
      const { stdout } = await xTool("xprop", [
        "-display",
        manifest.display,
        "-name",
        gpuiE2eWindowTitle,
        "WM_NAME",
        "_NET_WM_NAME",
        "WM_CLASS",
        "_NET_WM_PID"
      ]);
      return parseWindowProperties(stdout);
    } catch (error) {
      // xprop exits non-zero while no window carries the title yet.
      if (typeof error.code === "number") return null;
      throw error;
    }
  }

  async function doctor({ application = true } = {}) {
    if (!(await alive(display))) throw new Error("The owned Xvfb exited");
    const base = {
      id,
      display: manifest.display,
      pid: process.pid,
      displayPid: display.pid,
      scenario: manifest.scenario,
      evidence
    };
    if (!application) return base;
    if (!(await alive(app)))
      throw new Error(
        `The application is not running; see ${evidence}/process.log. ` +
          "restart or scenario <id> starts it again."
      );
    const properties = await windowProperties();
    if (!properties)
      throw new Error(`No window titled ${gpuiE2eWindowTitle} on ${manifest.display}`);
    assertWindowIdentity(properties, { pid: app.pid });
    const dataDir = profileDirectory(scratch, gpuiE2eIdentifier);
    if (!existsSync(path.join(dataDir, "instance.lock")))
      throw new Error(`The application did not open its profile in ${dataDir}`);
    return {
      ...base,
      state: "ok",
      control: PROBE_PROTOCOL,
      launch: manifest.launch,
      appPid: app.pid,
      title: properties.title,
      windowClass: properties.wmClass[0],
      dataDir
    };
  }

  async function stopApplication() {
    if (!app) return;
    const child = app;
    app = undefined;
    probe?.close("The application was stopped.");
    probe = undefined;
    windowId = null;
    activated = false;
    await retire(child);
  }

  // Starts the application on a fresh profile and a freshly seeded media directory, then waits
  // until its window carries the E2E identity and the display has stopped changing. Every
  // launch begins with the pointer where a fresh display has it (beginLaunch), whatever the
  // launch before did with it.
  //
  // `keep` is the restart of a measurement: the profile and the media directory stay as they
  // are, and the application starts in no scenario, as a user's second start does.
  async function launch(scenario, { keep = false, idleTimeoutMs = launchTimeoutMs } = {}) {
    await stopApplication();
    if (!keep) {
      await resetScenarioState(scratch, id, gpuiE2eIdentifier);
      await seedMedia(manifest.media, scenario?.seed ?? "empty", {
        template: path.join(scratch, "seed-template")
      });
    }
    // One frame log a launch, in the evidence folder; none unless the session asked.
    const frames = frameLog
      ? path.join(evidence, `frames-${String(++launches).padStart(2, "0")}.log`)
      : null;
    const marks = {};
    const settleFile = path.join(scratch, "settle.png");
    const { baseline, application } = await beginLaunch({
      xTool,
      home: POINTER_HOME,
      capture: () => capture(settleFile),
      // The application answers on its standard output and is asked on its standard input
      // (ADR 0053); its other output lines and its standard error are process log.
      spawn: () => {
        manifest.scenario = scenario?.id ?? null;
        marks.spawned = Date.now();
        return ownedSpawn(
          gpuiE2eBinaryPath,
          [PROBE_FLAG, ...(scenario ? ["--scenario", scenario.id] : [])],
          {
            env: frames
              ? sessionEnvironment(process.env, manifest, { frameLog: frames })
              : appEnvironment,
            stdio: (log) => ["pipe", "pipe", log]
          }
        );
      }
    });
    app = application;
    const started = app;
    const surface = createProbeChannel({ send: (line) => started.stdin.write(line) });
    probe = surface;
    const logLine = (line) =>
      void fs.appendFile(path.join(evidence, "process.log"), `${line}\n`).catch(() => {});
    const lines = createLineSplitter((line) => {
      if (!surface.handleLine(line)) logLine(line);
    });
    started.stdin.on("error", () => {});
    started.stdout.setEncoding("utf8");
    started.stdout.on("data", (chunk) => lines.push(chunk));
    started.stdout.once("end", () => lines.end());
    started.once("exit", (code, signal) =>
      surface.close(`The application exited (${code ?? signal}); see ${evidence}/process.log`)
    );
    manifest.appPid = app.pid;
    await saveManifest();
    const exited = () => app.exitCode !== null || app.signalCode !== null;
    const failIfExited = () => {
      if (exited())
        throw new Error(
          `The application exited during startup (${app.exitCode ?? app.signalCode}); see ${evidence}/process.log`
        );
    };
    const windowDeadline = Date.now() + WINDOW_TIMEOUT_MS;
    for (;;) {
      failIfExited();
      const properties = await windowProperties();
      // The title is set before the window class; wait until the identity is complete.
      if (properties?.wmClass.length && properties.pid !== null) {
        assertWindowIdentity(properties, { pid: app.pid });
        break;
      }
      if (Date.now() >= windowDeadline)
        throw new Error(`No window titled ${gpuiE2eWindowTitle} within ${WINDOW_TIMEOUT_MS} ms`);
      await delay(100);
    }
    marks.window = Date.now();
    // The application itself says when its window has drawn and nothing is pending. The
    // captures below then only confirm that the display shows that frame.
    await surface.hello;
    marks.hello = Date.now();
    const idle = requireIdle(
      await surface.request("idle", { timeoutMs: idleTimeoutMs }),
      "after its launch"
    );
    marks.idle = Date.now();
    const settled = createSettleTracker(baseline);
    const settleDeadline = Date.now() + SETTLE_TIMEOUT_MS;
    for (;;) {
      failIfExited();
      const { signature } = await capture(settleFile);
      // Whether animated pictures play right now, by the application's own count; the window
      // of a playing animation never draws two equal captures (createSettleTracker).
      const { snapshot } = await surface.request("probe");
      if (settled(signature, { animated: (snapshot?.animations ?? 0) > 0 })) break;
      if (Date.now() >= settleDeadline)
        throw new Error(`The window did not settle within ${SETTLE_TIMEOUT_MS} ms`);
      await delay(SETTLE_INTERVAL_MS);
    }
    await fs.rm(settleFile, { force: true });
    marks.settled = Date.now();
    manifest.launch = {
      ...launchTimes(marks),
      spawnedAt: marks.spawned,
      frames: idle.snapshot?.frames ?? null,
      frameLog: frames,
      release
    };
    await saveManifest();
  }

  async function cleanup() {
    if (stopping) return stopping;
    stopping = (async () => {
      clearInterval(monitor);
      if (server) server.close();
      const failures = [];
      for (const child of [...children].reverse()) {
        try {
          await stopOwnedGroup(child);
        } catch (error) {
          failures.push(String(error));
        }
      }
      if (failures.length) throw new Error(failures.join("\n"));
      if (scratch) await removeOwnedScratch(scratch, id);
      if (manifest) {
        manifest.status = "stopped";
        await saveManifest();
      }
      await releaseLock(lockPath, lock, id);
    })();
    return stopping;
  }

  async function handle({ command, args }) {
    if (command === "stop") {
      await cleanup();
      return { status: "stopped", evidence };
    }
    if (command === "logs")
      return {
        process: (await fs.readFile(path.join(evidence, "process.log"), "utf8")).slice(-24000),
        evidence
      };
    if (command === "scenario") {
      const scenario = requireScenario(catalog, args[0]);
      await doctor({ application: false });
      await launch(scenario);
      return { command, status: "ok", ...(await doctor()) };
    }
    if (command === "halt") {
      // The application alone: its profile and media stay for a read of media.db
      // (session-files.js refuses while appPid runs), and restart starts it on them again.
      await doctor({ application: false });
      await stopApplication();
      manifest.appPid = null;
      await saveManifest();
      return { command, status: "halted", dataDir: profileDirectory(scratch, gpuiE2eIdentifier) };
    }
    if (command === "restart") {
      await doctor({ application: false });
      await launch(null, { keep: true, idleTimeoutMs: restartTimeout(args[0], launchTimeoutMs) });
      return { command, status: "ok", ...(await doctor()) };
    }
    const health = await doctor();
    if (command === "doctor") {
      // The input commands need xdotool; a session without it can still observe.
      const tool = await execFileAsync("xdotool", ["version"], {
        timeout: TOOL_TIMEOUT_MS,
        encoding: "utf8"
      }).catch((error) => {
        throw new Error(
          `xdotool is not available (${error.code ?? error.message}); input commands cannot run.`
        );
      });
      return { ...health, xdotool: parseXdotoolVersion(tool.stdout) };
    }
    if (command === "probe") {
      const { idle, busy, snapshot } = await probe.request("probe");
      return { idle, busy, snapshot };
    }
    if (command === "wait") {
      const wait = parseWait(args);
      if (wait.kind === "idle")
        return requireIdle(await probe.request("idle", { timeoutMs: wait.timeoutMs }), "in time");
      return waitForFact(() => probe.request("probe"), wait, { sleep: delay });
    }
    if (command === "dialog") {
      const answer = dialogAnswer(manifest.scratch, parseDialog(args));
      const { queued } = await probe.request("dialog", { answer });
      return { command, queued };
    }
    if (command === "locate") {
      const name = parseTargetName(args[0]);
      const located = await probe.request("locate", { name });
      return { command, name, bounds: located.bounds, center: targetCenter(located) };
    }
    if (INPUT_COMMANDS.includes(command)) {
      // Each @name is the middle of where the last frame drew it: the frame the command before
      // this one waited for.
      const centers = new Map();
      for (const name of targetNames(command, args))
        centers.set(name, targetCenter(await probe.request("locate", { name })));
      const action = parseInput(
        command,
        expandTargets(command, args, (name) => centers.get(name))
      );
      return {
        command,
        ...(centers.size ? { targets: Object.fromEntries(centers) } : {}),
        ...(await input(command, action))
      };
    }
    // screenshot
    const file = path.join(evidence, `screen-${String(++sequence).padStart(4, "0")}.png`);
    const image = await capture(file);
    return { file, ...image, scenario: manifest.scenario, state: health.state };
  }

  const exitAfterCleanup = (code) =>
    cleanup().then(
      () => process.exit(code),
      (error) => {
        console.error(error);
        process.exit(1);
      }
    );
  // An interrupted session must not report success.
  for (const [signal, code] of Object.entries(signalExitCodes))
    process.once(signal, () => void exitAfterCleanup(code));
  // Started by test:e2e:gpui over an IPC channel: when that launcher goes away, stop instead of
  // leaving the display, the application and the lock behind.
  if (typeof process.send === "function") {
    process.once("disconnect", () => void exitAfterCleanup(1));
    process.channel?.unref();
  }

  try {
    await fs.mkdir(evidence, { mode: 0o700 });
    scratch = await fs.mkdtemp(path.join(await fs.realpath(os.tmpdir()), SCRATCH_PREFIX));
    await fs.writeFile(path.join(scratch, "owner"), id, { mode: 0o600 });
    manifest = {
      id,
      pid: process.pid,
      status: "starting",
      evidence,
      scratch,
      socket: validateSocketPath(path.join(scratch, "control.sock")),
      appData: profileDirectory(scratch, gpuiE2eIdentifier),
      media: path.join(scratch, "media"),
      scenario: null
    };
    await saveManifest();
    for (const dir of ["data", "config", "cache", "media"]) await fs.mkdir(path.join(scratch, dir));
    await fs.mkdir(path.join(scratch, "runtime"), { mode: 0o700 });
    // Fail before the build if a required executable is unavailable.
    for (const [command, args] of [
      ["Xvfb", ["-help"]],
      ["xauth", ["-V"]],
      ["xprop", ["-version"]],
      ["xdotool", ["version"]],
      ["import", ["-version"]],
      ["magick", ["-version"]],
      [process.env.FFMPEG_PATH ?? "ffmpeg", ["-version"]]
    ])
      await run(command, args);
    console.log(`BUILD ${id}; output: ${evidence}/process.log`);
    await run("bun", ["run", "gpui:build:e2e", ...(release ? ["--release"] : [])]);
    assertBakedIdentifier(
      (await execFileAsync(gpuiE2eBinaryPath, ["--identifier"], { encoding: "utf8" })).stdout
    );
    const xauthority = path.join(scratch, "Xauthority");
    const cookie = randomBytes(16).toString("hex");
    await fs.writeFile(xauthority, "", { mode: 0o600 });
    // An explicit high display number, never the lowest free one (which can be :0 or :1).
    // Retry with the next number if another server wins the race.
    let number;
    const tried = new Set();
    for (;;) {
      const candidate = chooseDisplayNumber(
        (n) => existsSync(`/tmp/.X11-unix/X${n}`) || existsSync(`/tmp/.X${n}-lock`),
        tried
      );
      tried.add(candidate);
      await run("xauth", ["-f", xauthority, "add", `:${candidate}`, "MIT-MAGIC-COOKIE-1", cookie]);
      display = await ownedSpawn(
        "Xvfb",
        [
          `:${candidate}`,
          "-displayfd",
          "3",
          "-screen",
          "0",
          `${SCREEN.width}x${SCREEN.height}x${SCREEN.depth}`,
          "-nolisten",
          "tcp",
          "-auth",
          xauthority,
          "-noreset"
        ],
        { stdio: ["ignore", "ignore", "pipe", "pipe"] }
      );
      display.stderr.on("data", (chunk) => {
        void fs.appendFile(path.join(evidence, "process.log"), chunk).catch(() => {});
      });
      const xvfb = display;
      try {
        number = await new Promise((resolve, reject) => {
          const timeout = setTimeout(() => reject(new Error("Xvfb readiness timed out")), 15000);
          let data = "";
          xvfb.stdio[3].on("data", (chunk) => {
            data += chunk;
            if (/^\d+\n$/.test(data)) {
              clearTimeout(timeout);
              resolve(data.trim());
            }
          });
          xvfb.once("exit", () => {
            clearTimeout(timeout);
            reject(new Error("Xvfb exited before readiness"));
          });
        });
        break;
      } catch (error) {
        // An Xvfb that cleanup() stopped did not lose a display number: no retry.
        if (stopping || (xvfb.exitCode === null && xvfb.signalCode === null)) throw error;
        children.splice(children.indexOf(xvfb), 1);
        if (tried.size >= 10) throw error;
      }
    }
    manifest.display = `:${number}`;
    manifest.displayPid = display.pid;
    appEnvironment = sessionEnvironment(process.env, manifest);
    await saveManifest();
    await launch(initialScenario ? requireScenario(catalog, initialScenario) : null);
    manifest.status = "ready";
    await saveManifest();
    server = net.createServer((socket) => {
      socket.setTimeout(SOCKET_TIMEOUT_MS, () => socket.destroy());
      socket.on("error", () => {});
      let data = "";
      socket.on("data", (chunk) => {
        data += chunk;
        if (data.length > 16000) {
          socket.destroy();
          return;
        }
        if (!data.includes("\n")) return;
        socket.removeAllListeners("data");
        let request;
        (async () => {
          try {
            request = validateRequest(JSON.parse(data));
            // stop bypasses the queue; other commands wait for their turn and are skipped when
            // stopping began or their client left in the meantime.
            const value = await commands.dispatch(
              request,
              async () => {
                await record({ phase: "before", ...request });
                return handle(request);
              },
              () => socket.destroyed
            );
            await record({ phase: "after", ...request, value });
            socket.end(`${JSON.stringify({ ok: true, value })}\n`);
          } catch (error) {
            await record({ ...request, error: String(error) });
            socket.end(`${JSON.stringify({ ok: false, error: String(error) })}\n`);
          }
        })().catch((error) => {
          console.error(error);
          socket.destroy();
        });
      });
    });
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(manifest.socket, resolve);
    });
    await fs.chmod(manifest.socket, 0o600);
    monitor = setInterval(() => {
      if (display.exitCode !== null || display.signalCode !== null) void exitAfterCleanup(1);
    }, 1000);
    console.log(`READY ${JSON.stringify(await doctor())}`);
  } catch (error) {
    console.error(`Startup failed: ${error}`);
    if (manifest) manifest.failure = String(error);
    await record({ phase: "startup", error: String(error) }).catch(console.error);
    await cleanup();
    throw error;
  }
}

main().catch((error) => {
  console.error(String(error));
  process.exitCode = 1;
});
