import path from "node:path";

// What is left of the JavaScript window driver: the command grammar and the constants the
// JavaScript runner (gpui-e2e.js and its specs) validates its steps with, until stage 6b of plan
// tooling-in-rust. The window driver itself is `cargo xtask gpui:control`
// (src-gpui/xtask/src/gpui_control/).

// The private display is fixed by `start`, a fixed screen size.
export const SCREEN = Object.freeze({ width: 1440, height: 900, depth: 24 });

export const SCRATCH_PREFIX = "media-tagger-gpui-control-";

// The most paths one dialog answer carries (MAX_DIALOG_PATHS of the application).
const DIALOG_PATHS_MAX = 8;

export const GPUI_CONTROL_LOCK = path.join("artifacts", "gpui-control", "active.lock");

export const EXPECTED_IDENTIFIER = "com.example.mediatagger.gpui.e2e";

const COMMAND_ARITIES = Object.freeze({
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
const POINT_ARITIES = Object.freeze({
  move: [2, 2],
  click: [2, 5],
  dblclick: [2, 3],
  drag: [4, 7]
});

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
function parseLaunchTimeout(text) {
  return text === undefined
    ? IDLE_TIMEOUT_MS
    : integer(text, "timeoutMs", IDLE_TIMEOUT_MS, IDLE_TIMEOUT_MAX_MS);
}

function assertScratchPath(scratch) {
  if (typeof scratch !== "string" || !path.isAbsolute(scratch))
    throw new Error("Refusing: the session scratch path is not absolute.");
  if (!path.basename(scratch).startsWith(SCRATCH_PREFIX))
    throw new Error("Refusing: the session scratch path is not a GPUI controller root.");
  return scratch;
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

const POINTER_BUTTONS = Object.freeze({ left: 1, middle: 2, right: 3 });

// Modifier names as the driver spells them, and what xdotool calls the keys.
const INPUT_MODIFIERS = Object.freeze({ Shift: "shift", Control: "ctrl", Alt: "alt" });

// Names a script may use for a key, next to X keysym names (Return, Escape, a, F5, ...).
const KEY_ALIASES = Object.freeze({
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

const CLICK_COUNT_MAX = 3;

const WHEEL_STEPS_MAX = 50;

const KEYS_MAX = 6;

const TYPE_MAX = 256;

const DRAG_HOLD_DEFAULT_MS = 200;

const DRAG_HOLD_MAX_MS = 3000;

// How long the application may take to become idle after an input, and after a launch.
const IDLE_TIMEOUT_MS = 20_000;

const IDLE_TIMEOUT_MAX_MS = 120_000;

const WAIT_DEFAULT_MS = 15_000;

const WAIT_MAX_MS = 90_000;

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
const TARGET_NAME_MAX = 160;

const TARGET_NAME =
  /^(search-field|settings-button|bulk-toggle|language-field|timeline-rail|tile:(0|[1-9]\d{0,8})|theme-card:[a-z0-9-]+|settings-nav:[a-z0-9-]+|button:[A-Za-z0-9._-]+|field:[a-z0-9-]+|control:[a-z0-9-]+)$/;

// The pointer commands whose points may be named targets: `click @search-field`, `drag @a @b`.
const TARGET_COMMANDS = Object.freeze(["move", "click", "dblclick", "drag"]);

// A target's name, with or without the @ of a pointer command.
export function parseTargetName(text) {
  const name = typeof text === "string" && text.startsWith("@") ? text.slice(1) : text;
  if (typeof name !== "string" || name.length > TARGET_NAME_MAX || !TARGET_NAME.test(name))
    throw invalid(
      "a target is tile:<index>, search-field, settings-button, bulk-toggle, theme-card:<id>, language-field, settings-nav:<section>, button:<i18n-key>, field:<id>, control:<id> or timeline-rail"
    );
  return name;
}

// The arguments with each @name replaced by the x and y of `at(name)`.
function expandTargets(command, args, at) {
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
function parseInput(command, args) {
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

// "dialog cancel" or "dialog <path> [path...]": what the next file or folder dialog of the
// application answers instead of opening (ADR 0063). A path is relative to the session's
// scratch root, without "." or ".." segments; the application checks the resolved path again.
function parseDialog(args) {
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

// "wait idle [timeoutMs]" or "wait <fact> <value> [timeoutMs]". A fact is a path into the
// snapshot (library.results, tooltip, lightbox.fileName); the value is JSON when it parses as
// JSON (7, true, null, "text") and plain text otherwise.
function parseWait(args) {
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
