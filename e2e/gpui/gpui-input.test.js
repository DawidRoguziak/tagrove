import assert from "node:assert/strict";
import { test } from "node:test";
import {
  assertInputDisplay,
  COMMAND_ARITIES,
  createLineSplitter,
  createProbeChannel,
  dragPath,
  EXPECTED_IDENTIFIER,
  expandTargets,
  factAt,
  factEquals,
  IDLE_TIMEOUT_MS,
  INPUT_COMMANDS,
  inputBudgetMs,
  parseInput,
  parseProbeLine,
  parseTargetName,
  parseWait,
  parseWindowId,
  parseXdotoolVersion,
  PROBE_MARGIN_MS,
  PROBE_PREFIX,
  releaseArguments,
  requireIdle,
  SCREEN,
  TARGET_COMMANDS,
  targetCenter,
  targetNames,
  validateRequest,
  waitForFact,
  windowFocusArguments,
  windowSearchArguments,
  xdotoolArguments
} from "./gpui-control-support.js";

// The input driver of gpui:control without a display: what a command may look like, the
// xdotool command line built for it, where input may go, and the conversation with the
// application's control surface on a clock the test owns (ADR 0053).

const line = (command, args, windowId = "2097153") =>
  xdotoolArguments(parseInput(command, args), windowId).join(" ");
const refused = (command, args, pattern = /Invalid control command or arguments/) =>
  assert.throws(
    () => validateRequest({ command, args }),
    pattern,
    `${command} ${JSON.stringify(args)}`
  );

test("every input command is a documented command with an arity", () => {
  for (const command of INPUT_COMMANDS) assert.ok(Object.hasOwn(COMMAND_ARITIES, command), command);
  assert.deepEqual([...INPUT_COMMANDS].sort(), [
    "click",
    "dblclick",
    "drag",
    "keys",
    "modclick",
    "move",
    "press",
    "release",
    "type",
    "wheel"
  ]);
});

test("pointer commands take window pixels of the 1440x900 capture and nothing outside it", () => {
  assert.deepEqual(parseInput("move", ["0", "0"]), { kind: "move", x: 0, y: 0 });
  assert.deepEqual(parseInput("move", [String(SCREEN.width - 1), String(SCREEN.height - 1)]), {
    kind: "move",
    x: 1439,
    y: 899
  });
  for (const args of [
    ["1440", "10"],
    ["10", "900"],
    ["-1", "10"],
    ["10.5", "10"],
    ["1e2", "10"],
    ["0x10", "10"],
    [" 10", "10"],
    ["10", ""],
    ["ten", "10"],
    ["10"],
    ["10", "10", "10"]
  ])
    refused("move", args);
});

test("a click takes a button, a count and modifiers in any order, each once", () => {
  assert.deepEqual(parseInput("click", ["10", "20"]), {
    kind: "click",
    x: 10,
    y: 20,
    button: 1,
    count: 1,
    modifiers: []
  });
  const full = { kind: "click", x: 10, y: 20, button: 3, count: 2, modifiers: ["ctrl", "shift"] };
  assert.deepEqual(parseInput("click", ["10", "20", "right", "2", "Control+Shift"]), full);
  assert.deepEqual(parseInput("click", ["10", "20", "Control+Shift", "right", "2"]), full);
  assert.deepEqual(parseInput("click", ["10", "20", "middle", "3", "Alt"]).button, 2);
  for (const extra of [
    ["4"],
    ["0"],
    ["left", "right"],
    ["2", "3"],
    ["Shift", "Control"],
    ["Shift+Shift"],
    ["shift"],
    ["Meta"],
    ["Control+"],
    ["double"],
    ["1", "2", "left", "Shift"]
  ])
    refused("click", ["10", "20", ...extra]);
});

test("dblclick and modclick are clicks with a count and with modifiers", () => {
  assert.deepEqual(parseInput("dblclick", ["5", "6"]), parseInput("click", ["5", "6", "2"]));
  assert.deepEqual(
    parseInput("dblclick", ["5", "6", "middle"]),
    parseInput("click", ["5", "6", "2", "middle"])
  );
  assert.deepEqual(
    parseInput("modclick", ["Shift", "5", "6"]),
    parseInput("click", ["5", "6", "Shift"])
  );
  assert.deepEqual(
    parseInput("modclick", ["Control+Shift", "5", "6", "right"]),
    parseInput("click", ["5", "6", "Control+Shift", "right"])
  );
  refused("dblclick", ["5", "6", "2"]);
  refused("dblclick", ["5", "6", "left", "left"]);
  refused("modclick", ["5", "6", "Shift"]);
  refused("modclick", ["Ctrl", "5", "6"]);
  refused("modclick", ["Shift", "5", "6", "2"]);
});

test("press, release, drag, wheel, keys and type have their own forms", () => {
  assert.deepEqual(parseInput("press", ["5", "6", "right"]), {
    kind: "press",
    x: 5,
    y: 6,
    button: 3
  });
  assert.deepEqual(parseInput("release", []), { kind: "release", button: 1 });
  assert.deepEqual(parseInput("release", ["middle"]), { kind: "release", button: 2 });
  assert.deepEqual(parseInput("drag", ["1", "2", "30", "40"]), {
    kind: "drag",
    from: { x: 1, y: 2 },
    to: { x: 30, y: 40 },
    button: 1,
    modifiers: [],
    holdMs: 200
  });
  assert.deepEqual(parseInput("drag", ["1", "2", "30", "40", "Control", "0", "right"]).holdMs, 0);
  assert.equal(parseInput("drag", ["1", "2", "30", "40", "3000"]).holdMs, 3000);
  assert.deepEqual(parseInput("wheel", ["7", "8", "-3", "Control"]), {
    kind: "wheel",
    x: 7,
    y: 8,
    steps: -3,
    modifiers: ["ctrl"]
  });
  assert.deepEqual(parseInput("keys", ["Enter"]), { kind: "keys", keys: ["Return"] });
  assert.deepEqual(parseInput("keys", ["Control", "Shift", "ArrowLeft"]).keys, [
    "ctrl",
    "shift",
    "Left"
  ]);
  assert.deepEqual(parseInput("keys", ["F5"]).keys, ["F5"]);
  assert.deepEqual(parseInput("type", ['cat -dog "x y"']), {
    kind: "type",
    text: 'cat -dog "x y"'
  });

  refused("press", ["5", "6", "up"]);
  refused("release", ["1"]);
  refused("release", ["left", "left"]);
  refused("drag", ["1", "2", "30"]);
  refused("drag", ["1", "2", "30", "40", "3001"]);
  refused("drag", ["1", "2", "30", "40", "100", "200"]);
  refused("drag", ["1", "2", "30", "1440"]);
  refused("wheel", ["7", "8", "0"]);
  refused("wheel", ["7", "8", "51"]);
  refused("wheel", ["7", "8", "1.5"]);
  refused("wheel", ["7", "8", "2", "ctrl"]);
  refused("keys", []);
  refused("keys", ["a", "b", "c", "d", "e", "f", "g"]);
  for (const key of ["", "a b", "a+b", "ctrl+a", "--window", "a;b", "$(id)", "x".repeat(33), "é"])
    refused("keys", [key]);
  for (const text of ["", "line\nbreak", "tab\there", "żółw", "x".repeat(257), "\x1b[A"])
    refused("type", [text]);
  refused("type", ["a", "b"]);
});

test("each input is one xdotool call on the session's window", () => {
  assert.equal(line("move", ["100", "200"]), "mousemove --window 2097153 --sync 100 200");
  assert.equal(
    line("click", ["100", "200"]),
    "mousemove --window 2097153 --sync 100 200 click --repeat 1 --delay 40 1"
  );
  assert.equal(
    line("click", ["100", "200", "right", "2", "Control+Shift"]),
    "keydown ctrl keydown shift mousemove --window 2097153 --sync 100 200 click --repeat 2 --delay 40 3 keyup shift keyup ctrl"
  );
  assert.equal(
    line("dblclick", ["363", "227"]),
    "mousemove --window 2097153 --sync 363 227 click --repeat 2 --delay 40 1"
  );
  assert.equal(
    line("modclick", ["Shift", "363", "227"]),
    "keydown shift mousemove --window 2097153 --sync 363 227 click --repeat 1 --delay 40 1 keyup shift"
  );
  assert.equal(
    line("press", ["10", "20", "middle"]),
    "mousemove --window 2097153 --sync 10 20 mousedown 2"
  );
  assert.equal(line("release", []), "mouseup 1");
  assert.equal(
    line("wheel", ["720", "500", "3"]),
    "mousemove --window 2097153 --sync 720 500 click --repeat 3 --delay 40 5"
  );
  assert.equal(
    line("wheel", ["720", "500", "-2", "Control"]),
    "keydown ctrl mousemove --window 2097153 --sync 720 500 click --repeat 2 --delay 40 4 keyup ctrl"
  );
  assert.equal(line("keys", ["Escape"]), "key --delay 12 Escape");
  assert.equal(line("keys", ["Control", "a"]), "key --delay 12 ctrl+a");
  // The text is one argument after "--", so it is never read as an option or split.
  assert.deepEqual(xdotoolArguments(parseInput("type", ["--window 7 -x"]), "9"), [
    "type",
    "--delay",
    "12",
    "--",
    "--window 7 -x"
  ]);
});

test("a drag presses, holds, passes the drag threshold and releases where it was told", () => {
  const args = xdotoolArguments(
    parseInput("drag", ["100", "100", "300", "100", "Control", "150"]),
    "42"
  );

  assert.deepEqual(args.slice(0, 11), [
    "keydown",
    "ctrl",
    "mousemove",
    "--window",
    "42",
    "--sync",
    "100",
    "100",
    "mousedown",
    "1",
    "sleep"
  ]);
  assert.equal(args[11], "0.150");
  assert.deepEqual(args.slice(-4), ["mouseup", "1", "keyup", "ctrl"]);
  const path = dragPath({ x: 100, y: 100 }, { x: 300, y: 100 });
  assert.deepEqual(path[0], { x: 106, y: 100 }, "the first move is 6 px towards the end");
  assert.deepEqual(path.at(-1), { x: 300, y: 100 });
  assert.equal(path.length, 9);
  assert.ok(path.every((point, index) => index === 0 || point.x > path[index - 1].x));
  // A drag that ends where it starts still moves, and never leaves the window.
  assert.deepEqual(dragPath({ x: 1439, y: 5 }, { x: 1439, y: 5 })[0], { x: 1439, y: 5 });
  assert.equal(args.filter((argument) => argument === "mousemove").length, 10);
});

test("what a failed call may have left pressed is released", () => {
  assert.deepEqual(releaseArguments(parseInput("click", ["1", "2", "Control+Shift", "right"])), [
    "keyup",
    "shift",
    "keyup",
    "ctrl",
    "mouseup",
    "3"
  ]);
  assert.deepEqual(releaseArguments(parseInput("drag", ["1", "2", "3", "4"])), ["mouseup", "1"]);
  assert.deepEqual(releaseArguments(parseInput("keys", ["Control", "a"])), [
    "keyup",
    "a",
    "keyup",
    "ctrl"
  ]);
  assert.deepEqual(releaseArguments(parseInput("wheel", ["1", "2", "3", "Alt"])), ["keyup", "alt"]);
  assert.deepEqual(releaseArguments(parseInput("move", ["1", "2"])), []);
  assert.deepEqual(releaseArguments(parseInput("type", ["abc"])), []);
});

test("an input call gets time for its own pauses", () => {
  assert.equal(inputBudgetMs(parseInput("move", ["1", "2"])), 10_000);
  assert.equal(inputBudgetMs(parseInput("drag", ["1", "2", "3", "4", "3000"])), 13_270);
  assert.ok(inputBudgetMs(parseInput("type", ["x".repeat(256)])) > 16_000);
});

test("the application window is found by its exact title and named by one numeric ID", () => {
  assert.deepEqual(windowSearchArguments(), ["search", "--name", "^Tagrove GPUI E2E$"]);
  assert.deepEqual(windowSearchArguments("A.B (C)"), ["search", "--name", "^A\\.B \\(C\\)$"]);
  assert.equal(parseWindowId("2097153\n"), "2097153");
  assert.deepEqual(windowFocusArguments("2097153"), ["windowfocus", "--sync", "2097153"]);
  for (const output of ["", "1\n2\n", "0x200001", "window", "-5", "12345678901"])
    assert.throws(
      () => parseWindowId(output),
      /Expected one application window/,
      JSON.stringify(output)
    );
  assert.throws(
    () => xdotoolArguments(parseInput("move", ["1", "2"]), "--window"),
    /one application window/
  );
});

test("the doctor reports the xdotool it found", () => {
  assert.equal(parseXdotoolVersion("xdotool version 4.20260303.1\n"), "4.20260303.1");
  for (const output of ["", "xdotool: command not found", "version 3"])
    assert.throws(
      () => parseXdotoolVersion(output),
      /Unexpected answer of xdotool version/,
      output
    );
});

test("input goes only to the session's own display", () => {
  const manifest = { display: ":97" };
  assert.equal(assertInputDisplay(manifest, {}), ":97");
  assert.equal(
    assertInputDisplay(manifest, { DISPLAY: ":0", WAYLAND_DISPLAY: "wayland-0" }),
    ":97"
  );

  for (const missing of [undefined, null, {}, { display: "" }, { display: 97 }])
    assert.throws(
      () => assertInputDisplay(missing, {}),
      /names no display/,
      JSON.stringify(missing)
    );
  for (const display of [":0", ":1", "host:97", ":97.0", "wayland-0", "unix:97", ":x"])
    assert.throws(() => assertInputDisplay({ display }, {}), /is not a private display/, display);
  // The display the command itself runs on is never a session's display.
  for (const DISPLAY of [":97", ":97.0"])
    assert.throws(
      () => assertInputDisplay(manifest, { DISPLAY }),
      /is the DISPLAY of the invoking environment/,
      DISPLAY
    );
  assert.throws(
    () => assertInputDisplay(manifest, { WAYLAND_DISPLAY: ":97" }),
    /is the Wayland session of the invoking environment/
  );
});

test("a line of the control surface is the prefix and one JSON object", () => {
  assert.deepEqual(parseProbeLine(`${PROBE_PREFIX}{"id":1,"ok":true}`), { id: 1, ok: true });
  for (const other of [
    '{"id":1}',
    `log ${PROBE_PREFIX}{"id":1}`,
    `${PROBE_PREFIX}not json`,
    `${PROBE_PREFIX}[1]`,
    `${PROBE_PREFIX}null`,
    PROBE_PREFIX.trim(),
    "",
    null
  ])
    assert.equal(parseProbeLine(other), null, String(other));
});

test("a stream is split into lines whatever its chunks are", () => {
  const lines = [];
  const splitter = createLineSplitter((text) => lines.push(text));

  splitter.push("first\nsec");
  splitter.push("ond\r\n\nthi");
  assert.deepEqual(lines, ["first", "second", ""]);
  splitter.push("rd");
  splitter.end();
  splitter.end();
  assert.deepEqual(lines, ["first", "second", "", "third"]);
});

// A clock the test moves: timers fire only in advance().
function fakeClock() {
  let now = 0;
  const timers = new Set();
  return {
    setTimer(run, ms) {
      const timer = { run, at: now + ms };
      timers.add(timer);
      return timer;
    },
    clearTimer(timer) {
      timers.delete(timer);
    },
    advance(ms) {
      now += ms;
      for (const timer of [...timers].sort((a, b) => a.at - b.at))
        if (timer.at <= now && timers.delete(timer)) timer.run();
    },
    get pending() {
      return timers.size;
    }
  };
}

function channel(options = {}) {
  const clock = fakeClock();
  const sent = [];
  const surface = createProbeChannel({
    send: (text) => sent.push(text),
    setTimer: clock.setTimer,
    clearTimer: clock.clearTimer,
    ...options
  });
  const answer = (body) => surface.handleLine(`${PROBE_PREFIX}${JSON.stringify(body)}`);
  return { clock, sent, surface, answer };
}

test("the application announces its surface, in this version and for the E2E profile", async () => {
  const ok = channel();
  assert.equal(ok.answer({ hello: 1, identifier: EXPECTED_IDENTIFIER }), true);
  assert.deepEqual(await ok.surface.hello, { hello: 1, identifier: EXPECTED_IDENTIFIER });
  assert.equal(ok.clock.pending, 0, "the hello timer is cleared");

  const newer = channel();
  newer.answer({ hello: 2, identifier: EXPECTED_IDENTIFIER });
  await assert.rejects(newer.surface.hello, /Unsupported control surface version 2; expected 1/);

  const other = channel();
  other.answer({ hello: 1, identifier: "com.example.mediatagger.gpui.dev" });
  await assert.rejects(
    other.surface.hello,
    /Refusing the control surface of "com\.example\.mediatagger\.gpui\.dev"/
  );

  const silent = channel({ helloTimeoutMs: 30_000 });
  silent.clock.advance(29_999);
  silent.clock.advance(1);
  await assert.rejects(
    silent.surface.hello,
    /did not announce its control surface within 30000 ms/
  );
});

test("requests are numbered, sent as one line and answered by their own ID", async () => {
  const { sent, surface, answer, clock } = channel();

  const first = surface.request("idle", { timeoutMs: 2500 });
  const second = surface.request("probe");
  assert.deepEqual(sent, [
    '{"id":1,"request":"idle","timeoutMs":2500}\n',
    '{"id":2,"request":"probe"}\n'
  ]);
  assert.equal(surface.pending, 2);

  // The answers may come in any order, and a line of the log is not one of them.
  assert.equal(surface.handleLine("the application logged this"), false);
  answer({ id: 2, ok: true, idle: true, busy: [], snapshot: { view: "gallery" } });
  answer({ id: 1, ok: true, idle: false, busy: ["thumbnails"], waitedMs: 2500, snapshot: {} });
  assert.equal((await second).snapshot.view, "gallery");
  assert.deepEqual((await first).busy, ["thumbnails"]);
  assert.equal(surface.pending, 0);
  assert.equal(clock.pending, 1, "only the hello timer is left");
  // An answer nobody waits for changes nothing.
  assert.equal(answer({ id: 1, ok: true }), true);
  const defaulted = surface.request("idle");
  defaulted.catch(() => {});
  assert.equal(JSON.parse(sent.at(-1)).timeoutMs, IDLE_TIMEOUT_MS);
  surface.close();
});

test("a dialog answer is sent with its paths or as cancelled, and nothing else", async () => {
  const { sent, surface, answer } = channel();

  const paths = surface.request("dialog", { answer: { paths: ["/tmp/s/media/a.csv"] } });
  const cancel = surface.request("dialog", { answer: { cancel: true } });
  assert.deepEqual(sent, [
    '{"id":1,"request":"dialog","paths":["/tmp/s/media/a.csv"]}\n',
    '{"id":2,"request":"dialog","cancel":true}\n'
  ]);
  answer({ id: 1, ok: true, queued: 1 });
  answer({ id: 2, ok: true, queued: 2 });
  assert.equal((await paths).queued, 1);
  assert.equal((await cancel).queued, 2);
  for (const odd of [
    undefined,
    {},
    { cancel: false },
    { paths: [] },
    { paths: ["relative/a.csv"] },
    { paths: ["/a"], cancel: true },
    { paths: Array(9).fill("/a") }
  ])
    await assert.rejects(
      surface.request("dialog", { answer: odd }),
      /a dialog answer is cancel or absolute paths/,
      JSON.stringify(odd)
    );
  assert.equal(sent.length, 2, "nothing invalid was sent");
  surface.close();
});

test("a pointer command may name a target instead of a point (ADR 0063)", () => {
  for (const name of [
    "tile:0",
    "tile:120000",
    "search-field",
    "settings-button",
    "bulk-toggle",
    "theme-card:light",
    "language-field",
    "settings-nav:import-export",
    "button:settings.scan.rescanAll",
    "field:lightbox-tag",
    "field:lightbox-tag-7",
    "control:tags-row-dana",
    "control:tags-row-dana-gallery",
    "control:tags-category-2-rename-field",
    "timeline-rail"
  ]) {
    assert.equal(parseTargetName(name), name);
    assert.equal(parseTargetName(`@${name}`), name);
  }
  for (const odd of [
    "",
    "@",
    "tile:",
    "tile:01",
    "tile:-1",
    "Search-field",
    "theme-card:Dark",
    "settings-nav:../x",
    "button:a b",
    "field:Lightbox",
    "control:",
    "control:Tags-row",
    "lightbox:close",
    `button:${"a".repeat(160)}`,
    7
  ])
    assert.throws(() => parseTargetName(odd), /a target is tile:<index>/, String(odd));

  assert.deepEqual(TARGET_COMMANDS, ["move", "click", "dblclick", "drag"]);
  const at = (name) => ({ "search-field": { x: 700, y: 40 }, "tile:0": { x: 100, y: 200 } })[name];
  assert.deepEqual(targetNames("click", ["@search-field", "right"]), ["search-field"]);
  assert.deepEqual(expandTargets("click", ["@search-field", "right", "2"], at), [
    "700",
    "40",
    "right",
    "2"
  ]);
  assert.deepEqual(expandTargets("move", ["@tile:0"], at), ["100", "200"]);
  assert.deepEqual(targetNames("drag", ["@tile:0", "@search-field", "0"]), [
    "tile:0",
    "search-field"
  ]);
  assert.deepEqual(expandTargets("drag", ["@tile:0", "5", "6", "Control"], at), [
    "100",
    "200",
    "5",
    "6",
    "Control"
  ]);
  assert.deepEqual(expandTargets("drag", ["1", "2", "@tile:0"], at), ["1", "2", "100", "200"]);
  assert.deepEqual(targetNames("keys", ["@tile:0"]), []);
  assert.deepEqual(targetNames("click", ["10", "20"]), []);

  for (const [command, args] of [
    ["click", ["@search-field"]],
    ["click", ["@tile:3", "right", "2", "Shift"]],
    ["dblclick", ["@tile:3"]],
    ["move", ["@settings-button"]],
    ["drag", ["@tile:0", "@tile:5"]],
    ["drag", ["@tile:0", "300", "400", "Control", "0"]],
    ["locate", ["search-field"]],
    ["locate", ["@button:common.yes"]]
  ])
    assert.equal(validateRequest({ command, args }).command, command, args.join(" "));
  refused("click", ["@nope"], /a target is/);
  refused("click", ["@search-field", "@tile:0"]);
  refused("drag", ["@tile:0"]);
  refused("move", ["@tile:0", "5"]);
  refused("locate", []);
  refused("locate", ["tile:01"], /a target is/);
  refused("press", ["@tile:0"]);
});

test("a located target is aimed at in its middle, inside the window", () => {
  assert.deepEqual(
    targetCenter({ name: "tile:0", bounds: { x: 10, y: 20, width: 41, height: 10.5 } }),
    { x: 30, y: 25 }
  );
  assert.deepEqual(
    targetCenter({ bounds: { x: 1400, y: 880, width: 200, height: 100 } }),
    { x: SCREEN.width - 1, y: SCREEN.height - 1 }
  );
  for (const odd of [{}, { bounds: { x: 1, y: 2, width: 0, height: 3 } }, { bounds: { x: "1" } }])
    assert.throws(() => targetCenter(odd), /without bounds/);
});

test("a locate request names its target and nothing else", async () => {
  const { sent, surface, answer } = channel();
  const located = surface.request("locate", { name: "tile:4" });
  assert.deepEqual(sent, ['{"id":1,"request":"locate","name":"tile:4"}\n']);
  answer({ id: 1, ok: true, name: "tile:4", bounds: { x: 1, y: 2, width: 3, height: 4 } });
  assert.deepEqual((await located).bounds, { x: 1, y: 2, width: 3, height: 4 });
  const missing = surface.request("locate", { name: "tile:9" });
  answer({ id: 2, ok: false, error: "the last frame did not draw that target" });
  await assert.rejects(missing, /refused the request: the last frame did not draw/);
  for (const name of [undefined, "", "@tile:1", "tile:01", "nope"])
    await assert.rejects(surface.request("locate", { name }), /target|@/, String(name));
  assert.equal(sent.length, 2, "nothing invalid was sent");
  surface.close();
});

test("a refused request and a request the channel does not know fail with their reason", async () => {
  const { surface, answer, sent } = channel();

  const refusedRequest = surface.request("probe");
  answer({ id: 1, ok: false, error: "unknown request; expected probe or idle" });
  await assert.rejects(refusedRequest, /The application refused the request: unknown request/);

  await assert.rejects(surface.request("click"), /unknown probe request/);
  for (const timeoutMs of [0, -1, 1.5, 120_001, "5"])
    await assert.rejects(
      surface.request("idle", { timeoutMs }),
      /an idle timeout is from 1 to 120000 ms/
    );
  assert.equal(sent.length, 1, "nothing invalid was sent");
});

test("an application that does not answer fails the request after its timeout and a margin", async () => {
  const { surface, clock, answer } = channel();

  const idle = surface.request("idle", { timeoutMs: 20_000 });
  const probe = surface.request("probe");
  let idleSettled = false;
  idle.catch(() => {
    idleSettled = true;
  });
  clock.advance(PROBE_MARGIN_MS);
  await assert.rejects(probe, /did not answer the probe request within 5000 ms/);
  assert.equal(idleSettled, false, "the idle request has its own timeout on top");
  clock.advance(20_000);
  await assert.rejects(idle, /did not answer the idle request within 25000 ms/);
  // A late answer finds nobody.
  assert.equal(answer({ id: 1, ok: true }), true);
  assert.equal(surface.pending, 0);
});

test("an application that exits fails what waits and everything after", async () => {
  const { surface, clock } = channel();
  const waiting = surface.request("idle");

  surface.close("The application exited (1); see process.log");
  surface.close("again");

  await assert.rejects(waiting, /The application exited \(1\)/);
  await assert.rejects(surface.hello, /The application exited \(1\)/);
  await assert.rejects(surface.request("probe"), /The application exited \(1\)/);
  assert.equal(clock.pending, 0);
});

test("a request that cannot be written fails at once", async () => {
  const { surface, clock } = channel({
    send: () => {
      throw new Error("write EPIPE");
    }
  });

  await assert.rejects(surface.request("probe"), /write EPIPE/);
  assert.equal(surface.pending, 0);
  assert.equal(clock.pending, 1);
});

test("an input command is an error unless the application became idle", () => {
  const snapshot = { view: "gallery" };
  assert.deepEqual(requireIdle({ idle: true, busy: [], waitedMs: 33, snapshot }, "after click"), {
    idle: true,
    waitedMs: 33,
    snapshot
  });
  assert.throws(
    () =>
      requireIdle(
        { idle: false, busy: ["backend", "drawing"], waitedMs: 20_000, snapshot },
        "after click"
      ),
    /was not idle after click \(waited 20000 ms\); busy: backend, drawing\./
  );
  assert.throws(() => requireIdle({ idle: false, waitedMs: 5 }, "in time"), /busy: unknown\./);
});

test("wait takes idle with a timeout, or a fact with its value", () => {
  assert.deepEqual(parseWait(["idle"]), { kind: "idle", timeoutMs: 20_000 });
  assert.deepEqual(parseWait(["idle", "120000"]), { kind: "idle", timeoutMs: 120_000 });
  assert.deepEqual(parseWait(["library.results", "7"]), {
    kind: "fact",
    path: "library.results",
    expected: 7,
    timeoutMs: 15_000
  });
  assert.equal(parseWait(["tooltip", "Open settings"]).expected, "Open settings");
  assert.equal(parseWait(["tooltip", "null"]).expected, null);
  assert.equal(parseWait(["selection.mode", "true", "90000"]).timeoutMs, 90_000);
  assert.deepEqual(parseWait(["dialogs", '["lightbox"]']).expected, ["lightbox"]);
  assert.equal(parseWait(["scrollbars.0.visible", "true"]).path, "scrollbars.0.visible");
  assert.equal(parseWait(["search.text", '"7"']).expected, "7");

  refused("wait", ["idle", "0"]);
  refused("wait", ["idle", "120001"]);
  refused("wait", ["idle", "10", "extra"]);
  refused("wait", ["library.results"]);
  refused("wait", ["library.results", "7", "90001"]);
  for (const path of [
    "",
    "library..results",
    ".library",
    "library.",
    "a b",
    "__proto__",
    "a.constructor",
    "a.prototype.b",
    "library[0]"
  ])
    refused("wait", [path, "1"]);
});

test("a fact is read by its path and never from a prototype", () => {
  const snapshot = {
    library: { results: 7 },
    tooltip: null,
    scrollbars: [{ visible: true }],
    dialogs: []
  };
  assert.equal(factAt(snapshot, "library.results"), 7);
  assert.equal(factAt(snapshot, "tooltip"), null);
  assert.equal(factAt(snapshot, "scrollbars.0.visible"), true);
  assert.equal(factAt(snapshot, "scrollbars.1.visible"), undefined);
  assert.equal(factAt(snapshot, "library.missing"), undefined);
  assert.equal(factAt(snapshot, "tooltip.length"), undefined);
  assert.equal(factAt(snapshot, "dialogs.length"), 0);
  assert.equal(factAt(snapshot, "library.toString"), undefined);
  assert.equal(factAt(undefined, "view"), undefined);

  assert.equal(factEquals(7, 7), true);
  assert.equal(factEquals("7", 7), false);
  assert.equal(factEquals(null, null), true);
  assert.equal(factEquals(undefined, null), false, "a path that leads nowhere equals nothing");
  assert.equal(factEquals(["lightbox"], ["lightbox"]), true);
});

test("waiting for a fact polls the snapshot on its own clock", async () => {
  let now = 0;
  const sleeps = [];
  const clock = {
    now: () => now,
    sleep: async (ms) => {
      sleeps.push(ms);
      now += ms;
    }
  };
  const results = [7, 7, 0];
  let probes = 0;
  const probe = async () => {
    probes += 1;
    return {
      snapshot: { library: { results: results[Math.min(probes - 1, results.length - 1)] } }
    };
  };

  const found = await waitForFact(
    probe,
    { path: "library.results", expected: 0, timeoutMs: 1000 },
    clock
  );

  assert.deepEqual(found, {
    path: "library.results",
    value: 0,
    waitedMs: 100,
    snapshot: { library: { results: 0 } }
  });
  assert.deepEqual(sleeps, [50, 50]);
  assert.equal(probes, 3);

  await assert.rejects(
    waitForFact(probe, { path: "library.results", expected: 9, timeoutMs: 120 }, clock),
    /library\.results did not become 9 within 120 ms; it is 0\./
  );
  await assert.rejects(
    waitForFact(
      async () => ({ snapshot: {} }),
      { path: "missing", expected: null, timeoutMs: 50 },
      clock
    ),
    /missing did not become null within 50 ms; it is null\./
  );
});
