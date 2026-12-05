import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";

// Pure checks and small owned-file helpers of `bun run gpui:control` (gpui-control.js), the
// window driver of the GPUI adapter. Nothing here starts a process, except the owned process
// group that stopOwnedGroup stops.

// The private display is fixed by `start`, a fixed screen size.
export const SCREEN = Object.freeze({ width: 1440, height: 900, depth: 24 });
export const SCRATCH_PREFIX = "media-tagger-gpui-control-";
// The seeded media directory of the running scenario, exported to the application.
export const SCENARIO_MEDIA_VARIABLE = "MEDIATAGGER_GPUI_SCENARIO_MEDIA";
// Names the file of the application's frame log (media_tagger_client::probe); set only for a
// session started with --frame-log.
export const FRAME_LOG_VARIABLE = "MEDIATAGGER_GPUI_FRAME_LOG";
// The directory every path of a dialog answer must lie in: the session's scratch root
// (media_tagger_client::probe, ADR 0063). The application refuses every answer without it.
export const DIALOG_ROOT_VARIABLE = "MEDIATAGGER_E2E_DIALOG_ROOT";
// The most paths one dialog answer carries (MAX_DIALOG_PATHS of the application).
export const DIALOG_PATHS_MAX = 8;
export const GPUI_CONTROL_LOCK = path.join("artifacts", "gpui-control", "active.lock");
export const TAURI_IDENTIFIERS = Object.freeze([
  "com.example.mediatagger",
  "com.example.mediatagger.dev",
  "com.example.mediatagger.e2e"
]);
export const EXPECTED_IDENTIFIER = "com.example.mediatagger.gpui.e2e";
export const EXPECTED_WINDOW_TITLE = "Tagrove GPUI E2E";

export const COMMAND_ARITIES = Object.freeze({
  doctor: [0, 0],
  scenario: [1, 1],
  restart: [0, 1],
  screenshot: [0, 0],
  logs: [0, 0],
  stop: [0, 0],
  probe: [0, 0],
  wait: [1, 3],
  dialog: [1, 8],
  locate: [1, 1],
  halt: [0, 0],
  move: [1, 2],
  click: [1, 5],
  dblclick: [1, 3],
  modclick: [3, 4],
  press: [2, 3],
  release: [0, 1],
  drag: [2, 7],
  wheel: [3, 4],
  keys: [1, 6],
  type: [1, 1]
});

// The arities of the pointer commands that may name targets, with their points as pixels.
const POINT_ARITIES = Object.freeze({ move: [2, 2], click: [2, 5], dblclick: [2, 3], drag: [4, 7] });

// The commands that send input to the window. Each one goes through xdotool on the session's
// private display and returns once the application says it is idle again.
export const INPUT_COMMANDS = Object.freeze([
  "move",
  "click",
  "dblclick",
  "modclick",
  "press",
  "release",
  "drag",
  "wheel",
  "keys",
  "type"
]);

const SCENARIO_ID = /^[a-z0-9]+(-[a-z0-9]+)*$/;

const invalid = (detail) =>
  new Error(
    `Invalid control command or arguments${detail ? ` (${detail})` : ""}. Run gpui:control help.`
  );

export function validateScenarioId(id) {
  if (typeof id !== "string" || id.length > 64 || !SCENARIO_ID.test(id))
    throw invalid("a scenario id is lower-case words joined by single hyphens");
  return id;
}

export function validateRequest(value) {
  const limits = Object.hasOwn(COMMAND_ARITIES, value?.command)
    ? COMMAND_ARITIES[value.command]
    : null;
  if (
    !limits ||
    !Array.isArray(value.args) ||
    value.args.length < limits[0] ||
    value.args.length > limits[1] ||
    value.args.some((arg) => typeof arg !== "string" || arg.length > 256)
  ) {
    throw invalid();
  }
  if (value.command === "scenario") validateScenarioId(value.args[0]);
  if (value.command === "restart") parseLaunchTimeout(value.args[0]);
  if (value.command === "wait") parseWait(value.args);
  if (value.command === "dialog") parseDialog(value.args);
  if (value.command === "locate") parseTargetName(value.args[0]);
  // A named target stands for a point of the window until the application says where it is;
  // with its points written out the command has the arity of one written with pixels.
  if (INPUT_COMMANDS.includes(value.command)) {
    const expanded = expandTargets(value.command, value.args, () => ({ x: 0, y: 0 }));
    const pixels = POINT_ARITIES[value.command];
    if (pixels && (expanded.length < pixels[0] || expanded.length > pixels[1])) throw invalid();
    parseInput(value.command, expanded);
  }
  return value;
}

// How long a launch may take until the application says it is idle: the default of every
// command, or what a measurement session asks for (a library that takes longer to show).
export function parseLaunchTimeout(text) {
  return text === undefined
    ? IDLE_TIMEOUT_MS
    : integer(text, "timeoutMs", IDLE_TIMEOUT_MS, IDLE_TIMEOUT_MAX_MS);
}

// The wait of a `restart`: the timeout it names, else the one the session was started with
// (`--launch-timeout`), as a `scenario` launch has.
export function restartTimeout(text, sessionTimeoutMs) {
  return text === undefined ? sessionTimeoutMs : parseLaunchTimeout(text);
}

// `start` takes nothing, or any of: `--scenario <id>` to launch the application in that state at
// once, and the three options of a measurement session, `--release` (the optimized build of
// the same profile), `--frame-log` (the application writes its frame log into the evidence
// folder) and `--launch-timeout <ms>` (a longer wait for the first idle than the default).
// Each option at most once; the defaults are the session every test uses.
export function parseStartArguments(args) {
  const options = {
    scenario: null,
    release: false,
    frameLog: false,
    launchTimeoutMs: IDLE_TIMEOUT_MS
  };
  const refuse = () =>
    invalid("start takes --scenario <id>, --release, --frame-log and --launch-timeout <ms>");
  const seen = new Set();
  for (let index = 0; index < args.length; index++) {
    const flag = args[index];
    if (seen.has(flag)) throw refuse();
    seen.add(flag);
    if (flag === "--release") options.release = true;
    else if (flag === "--frame-log") options.frameLog = true;
    else if (flag === "--scenario" && index + 1 < args.length)
      options.scenario = validateScenarioId(args[++index]);
    else if (flag === "--launch-timeout" && index + 1 < args.length)
      options.launchTimeoutMs = parseLaunchTimeout(args[++index]);
    else throw refuse();
  }
  return options;
}

// The times of one launch as the controller saw them, in milliseconds after it started the
// process: the window carried its identity (found by polling), the control surface said hello,
// the application said it was idle (its window drawn, nothing owed), the display had stopped
// changing. Each is a wall-clock mark of the controller; none may lie before the one before.
export function launchTimes({ spawned, window, hello, idle, settled }) {
  const marks = [spawned, window, hello, idle, settled];
  if (marks.some((mark, index) => !Number.isFinite(mark) || (index > 0 && mark < marks[index - 1])))
    throw new Error(`The launch marks are not in order: ${JSON.stringify(marks)}`);
  return {
    windowMs: window - spawned,
    helloMs: hello - spawned,
    idleMs: idle - spawned,
    settledMs: settled - spawned
  };
}

// The controller launches one binary only: the isolated E2E profile of the GPUI adapter, built
// into its own target directory. These values come from scripts/gpui-build-e2e.mjs; a change
// there that points at another profile, title or target directory is refused before anything
// is built, locked or started.
//
// A session runs exactly one binary of that target directory: the debug one, or with
// `release` (start --release, a measurement) the optimized one and not the debug one.
export function validateGpuiIdentity(
  { identifier, windowTitle, targetDir, binaryPath },
  root,
  { release = false } = {}
) {
  if (
    identifier !== EXPECTED_IDENTIFIER ||
    !identifier.endsWith(".gpui.e2e") ||
    TAURI_IDENTIFIERS.includes(identifier)
  ) {
    throw new Error(
      `Refusing GPUI control: expected isolated identifier ${EXPECTED_IDENTIFIER}, received ${identifier}`
    );
  }
  if (windowTitle !== EXPECTED_WINDOW_TITLE) {
    throw new Error(
      `Refusing GPUI control: expected isolated window title ${EXPECTED_WINDOW_TITLE}, received ${windowTitle}`
    );
  }
  const expectedTarget = path.resolve(root, "src-gpui", "target-e2e");
  if (
    typeof targetDir !== "string" ||
    path.resolve(targetDir) !== expectedTarget ||
    !expectedTarget.endsWith(`${path.sep}target-e2e`)
  ) {
    throw new Error(`Refusing GPUI control with unsafe target directory: ${targetDir}`);
  }
  if (
    typeof binaryPath !== "string" ||
    path.resolve(binaryPath) !==
      path.join(expectedTarget, release === true ? "release" : "debug", "media_tagger_gpui")
  ) {
    throw new Error(`Refusing GPUI control with a binary outside the E2E target: ${binaryPath}`);
  }
}

// What `media_tagger_gpui --identifier` printed must be the E2E identifier, whatever the build
// script believes it built.
export function assertBakedIdentifier(output) {
  const baked = String(output ?? "").trim();
  if (baked !== EXPECTED_IDENTIFIER) {
    throw new Error(
      `Refusing to launch a binary built for ${JSON.stringify(baked)} instead of ${EXPECTED_IDENTIFIER}`
    );
  }
  return baked;
}

function assertPrivateDisplayName(display) {
  if (!/^:\d+$/.test(display ?? "") || [":0", ":1"].includes(display))
    throw new Error("Refusing: the session display is not a private display.");
  return display;
}

function assertScratchPath(scratch) {
  if (typeof scratch !== "string" || !path.isAbsolute(scratch))
    throw new Error("Refusing: the session scratch path is not absolute.");
  if (!path.basename(scratch).startsWith(SCRATCH_PREFIX))
    throw new Error("Refusing: the session scratch path is not a GPUI controller root.");
  return scratch;
}

// Environment of the application. XDG directories, the X authority, the D-Bus address and the
// display all point into the session, so the profile, portal state and window stay out of the
// user's session. The D-Bus address names a socket that does not exist: GPUI runs without the
// desktop portal instead of reaching the user's session bus.
//
// The frame log is off unless `frameLog` names its file: a variable of the caller's own
// environment never turns it on.
export function sessionEnvironment(base, manifest, { frameLog = null } = {}) {
  const scratch = assertScratchPath(manifest?.scratch);
  if (frameLog !== null && (typeof frameLog !== "string" || !path.isAbsolute(frameLog)))
    throw new Error("Refusing: the frame log path is not absolute.");
  const env = {
    ...base,
    XDG_DATA_HOME: path.join(scratch, "data"),
    XDG_CONFIG_HOME: path.join(scratch, "config"),
    XDG_CACHE_HOME: path.join(scratch, "cache"),
    XDG_RUNTIME_DIR: path.join(scratch, "runtime"),
    DBUS_SESSION_BUS_ADDRESS: `unix:path=${path.join(scratch, "runtime", "bus")}`,
    XAUTHORITY: path.join(scratch, "Xauthority"),
    DISPLAY: assertPrivateDisplayName(manifest.display),
    LANGUAGE: "en",
    LC_ALL: "C.UTF-8",
    LANG: "C.UTF-8",
    [SCENARIO_MEDIA_VARIABLE]: path.join(scratch, "media"),
    [DIALOG_ROOT_VARIABLE]: scratch
  };
  // GPUI prefers Wayland whenever a compositor answers; the session has only its Xvfb.
  delete env.WAYLAND_DISPLAY;
  delete env.WAYLAND_SOCKET;
  delete env[FRAME_LOG_VARIABLE];
  if (frameLog !== null) env[FRAME_LOG_VARIABLE] = frameLog;
  return env;
}

// Environment of the X tools (xprop, import). Display and authority come only from the session
// manifest, so a stray DISPLAY or XAUTHORITY of the caller cannot redirect a capture.
export function displayEnvironment(manifest, searchPath = "/usr/bin:/bin") {
  const scratch = assertScratchPath(manifest?.scratch);
  const display = assertPrivateDisplayName(manifest.display);
  return {
    PATH: searchPath,
    DISPLAY: display,
    MEDIATAGGER_NATIVE_DISPLAY: display,
    XAUTHORITY: path.join(scratch, "Xauthority")
  };
}

async function assertOwnedScratch(root, id) {
  const resolved = path.resolve(root);
  if (
    path.dirname(resolved) !== (await fs.realpath(os.tmpdir())) ||
    !path.basename(resolved).startsWith(SCRATCH_PREFIX) ||
    (await fs.lstat(resolved)).isSymbolicLink() ||
    (await fs.readFile(path.join(resolved, "owner"), "utf8")) !== validateSessionId(id)
  ) {
    throw new Error(`Refusing unsafe temporary directory cleanup: ${root}`);
  }
  return resolved;
}

export async function removeOwnedScratch(root, id) {
  await fs.rm(await assertOwnedScratch(root, id), { recursive: true });
}

// The profile directory of the GPUI E2E identifier inside the session scratch, the only app
// data the controller ever removes.
export function profileDirectory(scratch, identifier) {
  const dataHome = path.join(path.resolve(assertScratchPath(scratch)), "data");
  const directory = path.resolve(dataHome, String(identifier));
  if (
    identifier !== EXPECTED_IDENTIFIER ||
    path.dirname(directory) !== dataHome ||
    path.basename(directory) !== EXPECTED_IDENTIFIER
  ) {
    throw new Error(`Refusing unsafe GPUI app data cleanup: ${directory}`);
  }
  return directory;
}

// A scenario starts on a fresh profile and a fresh media directory. Both live in the owned
// scratch root and nothing else is touched.
export async function resetScenarioState(scratch, id, identifier) {
  const root = await assertOwnedScratch(scratch, id);
  const profile = profileDirectory(root, identifier);
  const media = path.join(root, "media");
  await fs.rm(profile, { recursive: true, force: true });
  await fs.rm(media, { recursive: true, force: true });
  await fs.mkdir(media);
  return { profile, media };
}

// `xprop WM_NAME _NET_WM_NAME WM_CLASS _NET_WM_PID` of the application window.
export function parseWindowProperties(text) {
  const quoted = (value) => [...value.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((match) => match[1]);
  const property = (name) => {
    const match = new RegExp(`^${name}\\([A-Z0-9_]+\\) = (.*)$`, "m").exec(text ?? "");
    return match ? match[1] : null;
  };
  const title = property("_NET_WM_NAME") ?? property("WM_NAME");
  const wmClass = property("WM_CLASS");
  const pid = property("_NET_WM_PID");
  return {
    title: title === null ? null : (quoted(title)[0] ?? null),
    wmClass: wmClass === null ? [] : quoted(wmClass),
    pid: pid !== null && /^\d+$/.test(pid.trim()) ? Number(pid.trim()) : null
  };
}

// The window on the private display must be the one the controller started: the E2E title, the
// E2E identifier as its window class, and the process the controller owns.
export function assertWindowIdentity(properties, { pid }) {
  if (properties.title !== EXPECTED_WINDOW_TITLE)
    throw new Error(`Refusing unexpected window title: ${JSON.stringify(properties.title)}`);
  if (!properties.wmClass.length || properties.wmClass.some((name) => name !== EXPECTED_IDENTIFIER))
    throw new Error(`Refusing unexpected window class: ${JSON.stringify(properties.wmClass)}`);
  if (properties.pid !== pid)
    throw new Error(`Refusing a window of process ${properties.pid}; the session owns ${pid}`);
  return properties;
}

export async function acquireLock(lockPath, owner) {
  let handle;
  try {
    handle = await fs.open(lockPath, "wx");
  } catch (error) {
    if (error.code !== "EEXIST") throw error;
    throw new Error(
      `A GPUI controller may already own this checkout. Inspect ${lockPath}; do not delete a live lock.`
    );
  }
  await handle.writeFile(JSON.stringify(owner));
  return handle;
}

// Removes the lock only while it still names this session, so a lock another controller wrote
// is never deleted.
export async function releaseLock(lockPath, handle, id) {
  await handle.close();
  let owner;
  try {
    owner = JSON.parse(await fs.readFile(lockPath, "utf8"));
  } catch {
    return false;
  }
  if (owner?.id !== id) return false;
  await fs.unlink(lockPath);
  return true;
}

// Two captures in a row with the same pixels, different from the display before the window
// opened, mean the window has drawn and stopped changing.
//
// A window whose animated pictures play (the probe's `animations`, epic E20) never stops
// changing, and the application already counts a frame that only advanced an animation as rest
// (the idle rule, ADR 0058). For a capture taken while animations play, two captures in a row
// that both differ from the display before the window opened are enough: the window has drawn
// and the display shows it. The application's own idle answer comes first in either case.
export function createSettleTracker(baseline) {
  let previous = null;
  return (signature, { animated = false } = {}) => {
    const drawn = signature !== baseline;
    const settled =
      drawn && (animated ? previous !== null && previous !== baseline : signature === previous);
    previous = signature;
    return settled;
  };
}

// `magick identify -format "%# %w %h"`: pixel signature, width, height.
export function parseImageInfo(text) {
  const match = /^([a-f0-9]{64}) (\d+) (\d+)$/.exec(String(text ?? "").trim());
  if (!match) throw new Error(`Unexpected image description: ${JSON.stringify(text)}`);
  return { signature: match[1], width: Number(match[2]), height: Number(match[3]) };
}

// ---- Input for the real window (ADR 0053) ----------------------------------------------------
//
// Input is sent with xdotool (XTEST) to the session's private display and to nothing else.
// Coordinates are pixels of the application window, which fills the 1440x900 screen. Everything
// below is pure: it parses a command into an action and builds the one xdotool command line
// that performs it. gpui-control.js runs that line and then waits for the application's idle
// answer.

export const POINTER_BUTTONS = Object.freeze({ left: 1, middle: 2, right: 3 });
// Modifier names as the driver spells them, and what xdotool calls the keys.
export const INPUT_MODIFIERS = Object.freeze({ Shift: "shift", Control: "ctrl", Alt: "alt" });
// Names a script may use for a key, next to X keysym names (Return, Escape, a, F5, ...).
export const KEY_ALIASES = Object.freeze({
  Enter: "Return",
  Esc: "Escape",
  Space: "space",
  Backspace: "BackSpace",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  ArrowUp: "Up",
  ArrowDown: "Down",
  PageUp: "Prior",
  PageDown: "Next",
  Control: "ctrl",
  Shift: "shift",
  Alt: "alt"
});
export const CLICK_COUNT_MAX = 3;
export const WHEEL_STEPS_MAX = 50;
export const KEYS_MAX = 6;
export const TYPE_MAX = 256;
export const DRAG_HOLD_DEFAULT_MS = 200;
export const DRAG_HOLD_MAX_MS = 3000;
export const DRAG_STEPS = 8;
export const DRAG_STEP_MS = 30;
// Pause between the two halves of a click and between repeated clicks, and between the keys of
// typed text. Shorter than the double-click time of the window system, long enough to be events
// of their own.
export const CLICK_DELAY_MS = 40;
export const TYPE_DELAY_MS = 12;
// How long the application may take to become idle after an input, and after a launch.
export const IDLE_TIMEOUT_MS = 20_000;
export const IDLE_TIMEOUT_MAX_MS = 120_000;
export const WAIT_DEFAULT_MS = 15_000;
export const WAIT_MAX_MS = 90_000;
export const WAIT_INTERVAL_MS = 50;

function integer(text, name, min, max) {
  if (!/^-?\d{1,6}$/.test(text ?? "")) throw invalid(`${name} is a whole number`);
  const value = Number(text);
  if (value < min || value > max) throw invalid(`${name} is from ${min} to ${max}`);
  return value;
}

function point(x, y) {
  return {
    x: integer(x, "x", 0, SCREEN.width - 1),
    y: integer(y, "y", 0, SCREEN.height - 1)
  };
}

function button(name) {
  if (!Object.hasOwn(POINTER_BUTTONS, name ?? ""))
    throw invalid("a button is left, middle or right");
  return POINTER_BUTTONS[name];
}

const isModifierSpec = (text) => /^(Shift|Control|Alt)(\+(Shift|Control|Alt))*$/.test(text ?? "");

// "Control+Shift" becomes ["ctrl", "shift"], each modifier once.
function modifiers(spec) {
  const names = String(spec ?? "").split("+");
  if (!isModifierSpec(spec) || new Set(names).size !== names.length)
    throw invalid("modifiers are Shift, Control and Alt joined by +");
  return names.map((name) => INPUT_MODIFIERS[name]);
}

function key(name) {
  const resolved = Object.hasOwn(KEY_ALIASES, name) ? KEY_ALIASES[name] : name;
  if (!/^[A-Za-z0-9_]{1,32}$/.test(resolved ?? ""))
    throw invalid("a key is an X keysym name such as Return, Escape or a");
  return resolved;
}

// The targets the views name for `locate` (ADR 0063); the grammar is the one of
// `media_tagger_client::probe::Target::parse`.
export const TARGET_NAME_MAX = 160;
const TARGET_NAME =
  /^(search-field|settings-button|bulk-toggle|language-field|timeline-rail|tile:(0|[1-9]\d{0,8})|theme-card:[a-z0-9-]+|settings-nav:[a-z0-9-]+|button:[A-Za-z0-9._-]+|field:[a-z0-9-]+|control:[a-z0-9-]+)$/;
// The pointer commands whose points may be named targets: `click @search-field`, `drag @a @b`.
export const TARGET_COMMANDS = Object.freeze(["move", "click", "dblclick", "drag"]);

// A target's name, with or without the @ of a pointer command.
export function parseTargetName(text) {
  const name = typeof text === "string" && text.startsWith("@") ? text.slice(1) : text;
  if (typeof name !== "string" || name.length > TARGET_NAME_MAX || !TARGET_NAME.test(name))
    throw invalid(
      "a target is tile:<index>, search-field, settings-button, bulk-toggle, theme-card:<id>, language-field, settings-nav:<section>, button:<i18n-key>, field:<id>, control:<id> or timeline-rail"
    );
  return name;
}

// The names of the targets a pointer command points at (its @name arguments), in order.
export function targetNames(command, args) {
  if (!TARGET_COMMANDS.includes(command)) return [];
  const names = [];
  let index = 0;
  for (let point = 0; point < (command === "drag" ? 2 : 1); point++) {
    if (args[index]?.startsWith?.("@")) {
      names.push(parseTargetName(args[index]));
      index += 1;
    } else index += 2;
  }
  return names;
}

// The arguments with each @name replaced by the x and y of `at(name)`.
export function expandTargets(command, args, at) {
  if (!TARGET_COMMANDS.includes(command)) return args;
  const expanded = [];
  let index = 0;
  for (let point = 0; point < (command === "drag" ? 2 : 1); point++) {
    if (args[index]?.startsWith?.("@")) {
      const { x, y } = at(parseTargetName(args[index]));
      expanded.push(String(x), String(y));
      index += 1;
    } else {
      expanded.push(...args.slice(index, index + 2));
      index += 2;
    }
  }
  return [...expanded, ...args.slice(index)];
}

// The point a pointer command aims at in a located target: the middle of what the last frame
// showed of it, as a whole pixel of the window.
export function targetCenter(located) {
  const { x, y, width, height } = located?.bounds ?? {};
  if (![x, y, width, height].every(Number.isFinite) || width <= 0 || height <= 0)
    throw new Error(`The application located ${located?.name ?? "a target"} without bounds.`);
  return {
    x: Math.min(SCREEN.width - 1, Math.max(0, Math.floor(x + width / 2))),
    y: Math.min(SCREEN.height - 1, Math.max(0, Math.floor(y + height / 2)))
  };
}

// Optional arguments of a pointer command, in any order: a button, a count, modifiers, a hold.
function pointerOptions(args, { count = false, hold = false } = {}) {
  const options = {
    button: POINTER_BUTTONS.left,
    count: 1,
    modifiers: [],
    holdMs: DRAG_HOLD_DEFAULT_MS
  };
  const seen = new Set();
  const once = (kind) => {
    if (seen.has(kind)) throw invalid(`${kind} is given twice`);
    seen.add(kind);
  };
  for (const arg of args) {
    if (Object.hasOwn(POINTER_BUTTONS, arg)) {
      once("button");
      options.button = POINTER_BUTTONS[arg];
    } else if (isModifierSpec(arg)) {
      once("modifiers");
      options.modifiers = modifiers(arg);
    } else if (count && /^\d$/.test(arg)) {
      once("count");
      options.count = integer(arg, "count", 1, CLICK_COUNT_MAX);
    } else if (hold && /^\d{1,4}$/.test(arg)) {
      once("holdMs");
      options.holdMs = integer(arg, "holdMs", 0, DRAG_HOLD_MAX_MS);
    } else throw invalid(`unexpected argument ${JSON.stringify(arg)}`);
  }
  return options;
}

// One input command as a plain action. Throws for anything outside the documented forms, so
// neither the client nor the controller passes unchecked text to xdotool.
export function parseInput(command, args) {
  switch (command) {
    case "move":
      return { kind: "move", ...point(args[0], args[1]) };
    case "click": {
      const {
        button: pressed,
        count,
        modifiers: held
      } = pointerOptions(args.slice(2), { count: true });
      return { kind: "click", ...point(args[0], args[1]), button: pressed, count, modifiers: held };
    }
    case "dblclick": {
      const pressed = args[2] === undefined ? POINTER_BUTTONS.left : button(args[2]);
      return {
        kind: "click",
        ...point(args[0], args[1]),
        button: pressed,
        count: 2,
        modifiers: []
      };
    }
    case "modclick": {
      const pressed = args[3] === undefined ? POINTER_BUTTONS.left : button(args[3]);
      return {
        kind: "click",
        ...point(args[1], args[2]),
        button: pressed,
        count: 1,
        modifiers: modifiers(args[0])
      };
    }
    case "press": {
      const pressed = args[2] === undefined ? POINTER_BUTTONS.left : button(args[2]);
      return { kind: "press", ...point(args[0], args[1]), button: pressed };
    }
    case "release":
      return {
        kind: "release",
        button: args[0] === undefined ? POINTER_BUTTONS.left : button(args[0])
      };
    case "drag": {
      const {
        button: pressed,
        modifiers: held,
        holdMs
      } = pointerOptions(args.slice(4), { hold: true });
      return {
        kind: "drag",
        from: point(args[0], args[1]),
        to: point(args[2], args[3]),
        button: pressed,
        modifiers: held,
        holdMs
      };
    }
    case "wheel": {
      const steps = integer(args[2], "steps", -WHEEL_STEPS_MAX, WHEEL_STEPS_MAX);
      if (steps === 0) throw invalid("steps is not 0: positive turns down, negative up");
      return {
        kind: "wheel",
        ...point(args[0], args[1]),
        steps,
        modifiers: args[3] === undefined ? [] : modifiers(args[3])
      };
    }
    case "keys": {
      if (args.length < 1 || args.length > KEYS_MAX) throw invalid("keys takes one to six keys");
      return { kind: "keys", keys: args.map(key) };
    }
    case "type": {
      const text = args[0];
      // Printable ASCII only: xdotool rewrites the keyboard map for any other character.
      if (
        typeof text !== "string" ||
        text.length < 1 ||
        text.length > TYPE_MAX ||
        !/^[\x20-\x7e]+$/.test(text)
      )
        throw invalid("type takes 1 to 256 printable ASCII characters");
      return { kind: "type", text };
    }
    default:
      throw invalid();
  }
}

// The version `xdotool version` prints, for the doctor's report.
export function parseXdotoolVersion(output) {
  const match = /^xdotool version (\S+)/m.exec(String(output ?? ""));
  if (!match)
    throw new Error(
      `Unexpected answer of xdotool version: ${JSON.stringify(String(output ?? "").slice(0, 80))}`
    );
  return match[1];
}

// The X window ID xdotool printed for the application window.
export function parseWindowId(output) {
  const ids = String(output ?? "")
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  if (ids.length !== 1 || !/^\d{1,10}$/.test(ids[0]))
    throw new Error(`Expected one application window, xdotool found ${JSON.stringify(ids)}`);
  return ids[0];
}

// The arguments of the xdotool call that finds the application window by its exact title.
export function windowSearchArguments(title = EXPECTED_WINDOW_TITLE) {
  return ["search", "--name", `^${title.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`];
}

// Gives the window the keyboard focus of its display, as a window manager does for the window a
// user works in. The private display has no window manager, so nothing else ever would, and an
// inactive GPUI window draws no caret and reports no focus change.
export function windowFocusArguments(windowId) {
  return ["windowfocus", "--sync", parseWindowId(windowId)];
}

const seconds = (ms) => (ms / 1000).toFixed(3);
const moveTo = (windowId, { x, y }) => [
  "mousemove",
  "--window",
  windowId,
  "--sync",
  String(x),
  String(y)
];
const hold = (keys, down) => keys.flatMap((name) => [down ? "keydown" : "keyup", name]);

// The points of a drag after the press: a short first move that passes the application's drag
// threshold, then the rest of the way in equal steps.
export function dragPath(from, to, steps = DRAG_STEPS) {
  const length = Math.hypot(to.x - from.x, to.y - from.y);
  const [ux, uy] = length >= 6 ? [(to.x - from.x) / length, (to.y - from.y) / length] : [1, 0];
  const first = { x: Math.round(from.x + ux * 6), y: Math.round(from.y + uy * 6) };
  const points = [first];
  for (let step = 1; step <= steps; step += 1)
    points.push({
      x: Math.round(first.x + ((to.x - first.x) * step) / steps),
      y: Math.round(first.y + ((to.y - first.y) * step) / steps)
    });
  return points.map((p) => ({
    x: Math.min(Math.max(p.x, 0), SCREEN.width - 1),
    y: Math.min(Math.max(p.y, 0), SCREEN.height - 1)
  }));
}

// The arguments of the single xdotool call that performs an action in the window. Modifiers are
// pressed before and released after the action in the same call.
export function xdotoolArguments(action, windowId) {
  const id = parseWindowId(windowId);
  const wrap = (held, body) => [...hold(held, true), ...body, ...hold([...held].reverse(), false)];
  switch (action.kind) {
    case "move":
      return moveTo(id, action);
    case "click":
      return wrap(action.modifiers, [
        ...moveTo(id, action),
        "click",
        "--repeat",
        String(action.count),
        "--delay",
        String(CLICK_DELAY_MS),
        String(action.button)
      ]);
    case "press":
      return [...moveTo(id, action), "mousedown", String(action.button)];
    case "release":
      return ["mouseup", String(action.button)];
    case "drag":
      return wrap(action.modifiers, [
        ...moveTo(id, action.from),
        "mousedown",
        String(action.button),
        "sleep",
        seconds(action.holdMs),
        ...dragPath(action.from, action.to).flatMap((p) => [
          "mousemove",
          "--window",
          id,
          String(p.x),
          String(p.y),
          "sleep",
          seconds(DRAG_STEP_MS)
        ]),
        "mouseup",
        String(action.button)
      ]);
    case "wheel":
      return wrap(action.modifiers, [
        ...moveTo(id, action),
        "click",
        "--repeat",
        String(Math.abs(action.steps)),
        "--delay",
        String(CLICK_DELAY_MS),
        // X wheel buttons: 4 turns up, 5 turns down.
        action.steps < 0 ? "4" : "5"
      ]);
    case "keys":
      return ["key", "--delay", String(TYPE_DELAY_MS), action.keys.join("+")];
    case "type":
      return ["type", "--delay", String(TYPE_DELAY_MS), "--", action.text];
    default:
      throw invalid();
  }
}

// What a failed input call may have left pressed. Run after any xdotool failure, so a modifier
// or a button never stays down for the next command.
export function releaseArguments(action) {
  const keys = action.kind === "keys" ? action.keys : (action.modifiers ?? []);
  const buttons = ["click", "press", "drag"].includes(action.kind) ? [action.button] : [];
  return [
    ...hold([...keys].reverse(), false),
    ...buttons.flatMap((pressed) => ["mouseup", String(pressed)])
  ];
}

// How long the xdotool call of an action may take: its own pauses plus a margin.
export function inputBudgetMs(action) {
  const pauses = {
    drag: () => action.holdMs + (DRAG_STEPS + 1) * DRAG_STEP_MS,
    type: () => action.text.length * TYPE_DELAY_MS * 2,
    click: () => action.count * CLICK_DELAY_MS * 2,
    wheel: () => Math.abs(action.steps) * CLICK_DELAY_MS * 2
  };
  return (pauses[action.kind]?.() ?? 0) + 10_000;
}

// Input goes to the display the session started and to no other. The display comes from the
// session manifest; the command is refused when the manifest names none, names a display that
// may be a real desktop, or names the display of the environment the command was started in
// (its X display or its Wayland session).
export function assertInputDisplay(manifest, invoking = process.env) {
  const display = manifest?.display;
  if (typeof display !== "string" || display === "")
    throw new Error("Refusing input: the session manifest names no display.");
  try {
    assertPrivateDisplayName(display);
  } catch {
    throw new Error(`Refusing input: ${JSON.stringify(display)} is not a private display.`);
  }
  const screenless = (name) => String(name ?? "").replace(/\.\d+$/, "");
  if (invoking.DISPLAY && screenless(invoking.DISPLAY) === display)
    throw new Error(
      `Refusing input: ${display} is the DISPLAY of the invoking environment, not a session's own display.`
    );
  if (invoking.WAYLAND_DISPLAY && invoking.WAYLAND_DISPLAY === display)
    throw new Error(
      `Refusing input: ${display} is the Wayland session of the invoking environment.`
    );
  return display;
}

// Runs the X tools of a session (xprop, import, xdotool). Display and authority come from the
// session manifest only, and `prove` (assertPrivateDisplay of e2e/display.js, the proof the
// the specs use before a native capture) sees that environment before `execute` starts the
// tool; when it throws, nothing runs. Both are parameters, so a test needs neither a display
// nor a process.
export function createXTool({ manifest, searchPath, prove, execute, timeoutMs }) {
  if (typeof prove !== "function") throw new Error("An X tool runner needs its display proof.");
  return async function xTool(command, args, timeout = timeoutMs) {
    const env = displayEnvironment(manifest(), searchPath);
    prove(env);
    return execute(command, args, { env, timeout, encoding: "utf8" });
  };
}

// The xdotool arguments that put the pointer at a point of the screen: an absolute move, which
// names no window, so it can be sent while no application runs.
export function pointerRestArguments([x, y] = []) {
  const at = point(x, y);
  return ["mousemove", String(at.x), String(at.y)];
}

// The first steps of a launch that touch the display, in the order they must have. The pointer
// goes to `home`, where a fresh private display has it, before anything else: `scenario <id>`
// restarts the application and not the display, and the pinned GPUI draws whatever lies under
// the pointer hovered from its first frame on, so a pointer left behind by the input of the
// launch before (also of an application that died before its script could move it back) would
// show in this launch's captures. Then the display is captured as the baseline of the settle
// loop, and only then is the application started. A move that is refused or fails starts
// nothing.
export async function beginLaunch({ xTool, home, capture, spawn }) {
  await xTool("xdotool", pointerRestArguments(home));
  const baseline = (await capture()).signature;
  return { baseline, application: await spawn() };
}

// ---- The application's own answers (ADR 0053) ------------------------------------------------
//
// The E2E binary started with --control reads one JSON request a line on its standard input and
// answers on its standard output with lines that start with PROBE_PREFIX
// (media_tagger_client::probe). Every other line of that stream is process log.

export const PROBE_PREFIX = "@tagrove-e2e ";
export const PROBE_PROTOCOL = 1;
export const PROBE_FLAG = "--control";
// How much longer than the application's own timeout the controller waits for an answer.
export const PROBE_MARGIN_MS = 5_000;
export const PROBE_HELLO_TIMEOUT_MS = 30_000;

// The JSON of a line of the surface, or null for a line of the process log.
export function parseProbeLine(line) {
  if (typeof line !== "string" || !line.startsWith(PROBE_PREFIX)) return null;
  try {
    const body = JSON.parse(line.slice(PROBE_PREFIX.length));
    return body !== null && typeof body === "object" && !Array.isArray(body) ? body : null;
  } catch {
    return null;
  }
}

// Splits a stream into lines whatever its chunks are; end() hands over a last line without a
// line break.
export function createLineSplitter(onLine) {
  let pending = "";
  return {
    push(chunk) {
      pending += chunk;
      for (;;) {
        const index = pending.indexOf("\n");
        if (index < 0) break;
        onLine(pending.slice(0, index).replace(/\r$/, ""));
        pending = pending.slice(index + 1);
      }
    },
    end() {
      if (pending !== "") onLine(pending);
      pending = "";
    }
  };
}

// The surface of one application process: send writes a request line to its standard input, and
// handleLine is given every line of its standard output. Requests are answered by ID. A request
// fails when the application refuses it, does not answer within its timeout plus a margin, or
// exits.
export function createProbeChannel({
  send,
  identifier = EXPECTED_IDENTIFIER,
  setTimer = setTimeout,
  clearTimer = clearTimeout,
  marginMs = PROBE_MARGIN_MS,
  helloTimeoutMs = PROBE_HELLO_TIMEOUT_MS
}) {
  const pending = new Map();
  let nextId = 0;
  let closed = null;
  let helloSettled = false;
  let resolveHello;
  let rejectHello;
  const hello = new Promise((resolve, reject) => {
    resolveHello = resolve;
    rejectHello = reject;
  });
  // A rejection nobody waits for must not end the controller.
  hello.catch(() => {});
  const helloTimer = setTimer(
    () =>
      settleHello(
        rejectHello,
        new Error(
          `The application did not announce its control surface within ${helloTimeoutMs} ms.`
        )
      ),
    helloTimeoutMs
  );
  function settleHello(settle, value) {
    if (helloSettled) return;
    helloSettled = true;
    clearTimer(helloTimer);
    settle(value);
  }

  function settle(id, outcome) {
    const entry = pending.get(id);
    if (!entry) return false;
    pending.delete(id);
    clearTimer(entry.timer);
    outcome(entry);
    return true;
  }

  return {
    hello,
    // True when the line belonged to the surface; false for a line of the process log.
    handleLine(line) {
      const body = parseProbeLine(line);
      if (!body) return false;
      if (Object.hasOwn(body, "hello")) {
        if (body.hello !== PROBE_PROTOCOL)
          settleHello(
            rejectHello,
            new Error(
              `Unsupported control surface version ${JSON.stringify(body.hello)}; expected ${PROBE_PROTOCOL}.`
            )
          );
        else if (body.identifier !== identifier)
          settleHello(
            rejectHello,
            new Error(
              `Refusing the control surface of ${JSON.stringify(body.identifier)}; the session runs ${identifier}.`
            )
          );
        else settleHello(resolveHello, body);
        return true;
      }
      if (body.ok === true) settle(body.id, (entry) => entry.resolve(body));
      else
        settle(body.id, (entry) =>
          entry.reject(
            new Error(`The application refused the request: ${body.error ?? "no reason given"}`)
          )
        );
      return true;
    },
    // kind is "probe", "idle", "dialog" or "locate"; an idle request carries the time the
    // application may wait, a dialog request its answer ({cancel: true} or
    // {paths: [absolute...]}), a locate request the target's name.
    request(kind, { timeoutMs = IDLE_TIMEOUT_MS, answer, name } = {}) {
      if (closed) return Promise.reject(new Error(closed));
      if (!["probe", "idle", "dialog", "locate"].includes(kind))
        return Promise.reject(invalid("unknown probe request"));
      if (kind === "locate") {
        try {
          parseTargetName(name);
        } catch (error) {
          return Promise.reject(error);
        }
        if (name.startsWith("@")) return Promise.reject(invalid("a located name has no @"));
      }
      if (
        kind === "dialog" &&
        !(answer?.cancel === true && Object.keys(answer).length === 1) &&
        !(
          Array.isArray(answer?.paths) &&
          Object.keys(answer).length === 1 &&
          answer.paths.length >= 1 &&
          answer.paths.length <= DIALOG_PATHS_MAX &&
          answer.paths.every((entry) => typeof entry === "string" && path.isAbsolute(entry))
        )
      )
        return Promise.reject(invalid("a dialog answer is cancel or absolute paths"));
      if (
        kind === "idle" &&
        (!Number.isInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > IDLE_TIMEOUT_MAX_MS)
      )
        return Promise.reject(invalid(`an idle timeout is from 1 to ${IDLE_TIMEOUT_MAX_MS} ms`));
      nextId += 1;
      const id = nextId;
      const body =
        kind === "idle"
          ? { id, request: kind, timeoutMs }
          : kind === "dialog"
            ? { id, request: kind, ...answer }
            : kind === "locate"
              ? { id, request: kind, name }
              : { id, request: kind };
      const budget = (kind === "idle" ? timeoutMs : 0) + marginMs;
      return new Promise((resolve, reject) => {
        const timer = setTimer(() => {
          pending.delete(id);
          reject(
            new Error(`The application did not answer the ${kind} request within ${budget} ms.`)
          );
        }, budget);
        pending.set(id, { resolve, reject, timer });
        try {
          send(`${JSON.stringify(body)}\n`);
        } catch (error) {
          settle(id, (entry) => entry.reject(error));
        }
      });
    },
    // The application is gone: nothing more is answered.
    close(reason = "The application exited.") {
      if (closed) return;
      closed = reason;
      settleHello(rejectHello, new Error(reason));
      for (const id of [...pending.keys()]) settle(id, (entry) => entry.reject(new Error(reason)));
    },
    get pending() {
      return pending.size;
    }
  };
}

// "dialog cancel" or "dialog <path> [path...]": what the next file or folder dialog of the
// application answers instead of opening (ADR 0063). A path is relative to the session's
// scratch root, without "." or ".." segments; the application checks the resolved path again.
export function parseDialog(args) {
  if (!Array.isArray(args) || args.length < 1 || args.length > DIALOG_PATHS_MAX)
    throw invalid(`dialog takes cancel, or 1 to ${DIALOG_PATHS_MAX} paths`);
  if (args[0] === "cancel") {
    if (args.length !== 1) throw invalid("dialog cancel takes nothing else");
    return { cancel: true };
  }
  for (const arg of args) {
    if (
      typeof arg !== "string" ||
      arg === "" ||
      arg.includes("\0") ||
      path.isAbsolute(arg) ||
      arg.split(/[\\/]/).some((part) => part === "." || part === "..")
    )
      throw invalid("a dialog path is relative to the session scratch, without . or ..");
  }
  return { paths: [...args] };
}

// The answer of parseDialog with its paths made absolute inside the session's scratch root.
export function dialogAnswer(scratch, parsed) {
  const root = assertScratchPath(scratch);
  if (parsed.cancel) return { cancel: true };
  return {
    paths: parsed.paths.map((relative) => {
      const absolute = path.resolve(root, relative);
      if (!absolute.startsWith(`${root}${path.sep}`))
        throw new Error("Refusing: a dialog path is outside the session scratch.");
      return absolute;
    })
  };
}

// What an input command or "wait idle" returns, or the error of an application that stayed busy.
export function requireIdle(reply, what) {
  if (reply.idle !== true)
    throw new Error(
      `The application was not idle ${what} (waited ${reply.waitedMs} ms); busy: ${(reply.busy ?? []).join(", ") || "unknown"}.`
    );
  return { idle: true, waitedMs: reply.waitedMs, snapshot: reply.snapshot };
}

// "wait idle [timeoutMs]" or "wait <fact> <value> [timeoutMs]". A fact is a path into the
// snapshot (library.results, tooltip, lightbox.fileName); the value is JSON when it parses as
// JSON (7, true, null, "text") and plain text otherwise.
export function parseWait(args) {
  const timeout = (text, fallback, max) =>
    text === undefined ? fallback : integer(text, "timeoutMs", 1, max);
  if (args[0] === "idle") {
    if (args.length > 2) throw invalid("wait idle takes an optional timeout");
    return { kind: "idle", timeoutMs: timeout(args[1], IDLE_TIMEOUT_MS, IDLE_TIMEOUT_MAX_MS) };
  }
  if (args.length < 2) throw invalid("wait takes idle, or a fact and its value");
  if (
    !/^[A-Za-z]+(\.([A-Za-z]+|\d{1,3}))*$/.test(args[0] ?? "") ||
    /(^|\.)(__proto__|constructor|prototype)(\.|$)/.test(args[0])
  )
    throw invalid("a fact is a dotted path such as library.results");
  let expected = args[1];
  try {
    expected = JSON.parse(args[1]);
  } catch {
    // Plain text.
  }
  return {
    kind: "fact",
    path: args[0],
    expected,
    timeoutMs: timeout(args[2], WAIT_DEFAULT_MS, WAIT_MAX_MS)
  };
}

// The value at a dotted path of a snapshot; undefined when the path leads nowhere.
export function factAt(snapshot, path) {
  let value = snapshot;
  for (const part of path.split(".")) {
    if (value === null || typeof value !== "object" || !Object.hasOwn(value, part))
      return undefined;
    value = value[part];
  }
  return value;
}

export const factEquals = (actual, expected) =>
  actual !== undefined && JSON.stringify(actual) === JSON.stringify(expected);

// Asks probe for a snapshot until the fact has its value or the time is up. now and sleep are
// the clock, so a test needs no real time.
export async function waitForFact(
  probe,
  { path, expected, timeoutMs },
  { now = Date.now, sleep, intervalMs = WAIT_INTERVAL_MS } = {}
) {
  const started = now();
  for (;;) {
    const reply = await probe();
    const actual = factAt(reply.snapshot, path);
    if (factEquals(actual, expected))
      return { path, value: actual, waitedMs: now() - started, snapshot: reply.snapshot };
    if (now() - started >= timeoutMs)
      throw new Error(
        `${path} did not become ${JSON.stringify(expected)} within ${timeoutMs} ms; it is ${JSON.stringify(actual ?? null)}.`
      );
    await sleep(intervalMs);
  }
}

// Session helpers moved from the Tauri driver's e2e/control-support.js at the cutover (E22).

export function validateSessionId(id) {
  if (!/^[a-f0-9]{32}$/.test(id ?? "")) throw new Error("Expected a session ID from start.");
  return id;
}

// A Linux sockaddr_un path holds 108 bytes including the terminating NUL.
export const SOCKET_PATH_LIMIT = 107;

// The controller's Xvfb never takes the lowest free display (which can be :0 or :1, refused by
// every native check). It probes numbers from this range and starts Xvfb on an explicit one.
export const DISPLAY_FIRST = 90;
export const DISPLAY_LAST = 189;

export function chooseDisplayNumber(isTaken, skip = new Set()) {
  for (let number = DISPLAY_FIRST; number <= DISPLAY_LAST; number++)
    if (!skip.has(number) && !isTaken(number)) return number;
  throw new Error(
    `No free X display between :${DISPLAY_FIRST} and :${DISPLAY_LAST} for the private Xvfb.`
  );
}

export const SESSION_STOPPING = "The session is stopping or stopped; the command was not run.";
export const CLIENT_GONE = "The client disconnected before the command started; it was not run.";

// Serializes session commands through one browser session. `stop` runs at once, outside the
// queue, because queued work may wait on a WebView or driver that no longer answers. Commands
// that have not started when stopping begins, or whose client already left, are not run.
// Console polls coalesce: at most one waits or runs at a time, so a hang cannot pile them up.
export function createCommandQueue({ isStopping }) {
  let tail = Promise.resolve();
  let pollPending = false;
  const enqueue = (job) => {
    const result = tail.then(() => {
      if (isStopping()) throw new Error(SESSION_STOPPING);
      return job();
    });
    tail = result.then(
      () => undefined,
      () => undefined
    );
    return result;
  };
  return {
    dispatch(request, job, isAbandoned = () => false) {
      if (request.command === "stop") return Promise.resolve().then(job);
      return enqueue(() => {
        if (isAbandoned()) throw new Error(CLIENT_GONE);
        return job();
      });
    },
    poll(job) {
      if (pollPending || isStopping()) return null;
      pollPending = true;
      return enqueue(job).finally(() => {
        pollPending = false;
      });
    }
  };
}

export function validateSocketPath(socketPath) {
  const bytes = Buffer.byteLength(socketPath);
  if (bytes > SOCKET_PATH_LIMIT) {
    throw new Error(
      `The control socket path is ${bytes} bytes; Linux allows ${SOCKET_PATH_LIMIT}. ` +
        "Start with a shorter TMPDIR."
    );
  }
  return socketPath;
}

// Linux process groups let us stop the application and its helpers as well as the driver.
// Exclude zombies: they cannot touch files and their reaping belongs to their parent.
export async function liveGroupMembers(group) {
  const entries = await fs.readdir("/proc");
  const members = await Promise.all(
    entries
      .filter((name) => /^\d+$/.test(name))
      .map(async (pid) => {
        try {
          const stat = await fs.readFile(`/proc/${pid}/stat`, "utf8");
          const fields = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
          return Number(fields[2]) === group && fields[0] !== "Z" ? Number(pid) : null;
        } catch (error) {
          if (error.code === "ENOENT" || error.code === "ESRCH") return null;
          throw error;
        }
      })
  );
  return members.filter((pid) => pid !== null);
}

export async function stopOwnedGroup(child) {
  if (!child.pid) return;
  for (const signal of ["SIGTERM", "SIGKILL"]) {
    if (!(await liveGroupMembers(child.pid)).length) return;
    try {
      process.kill(-child.pid, signal);
    } catch (error) {
      if (error.code !== "ESRCH") throw error;
    }
    for (let attempt = 0; attempt < 20; attempt++) {
      if (!(await liveGroupMembers(child.pid)).length) return;
      await delay(100);
    }
  }
  throw new Error(`Owned process group ${child.pid} did not stop; preserving temporary data.`);
}
