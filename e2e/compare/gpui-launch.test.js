import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { assertPrivateDisplay } from "../display.js";
import {
  beginLaunch,
  createXTool,
  pointerRestArguments,
  SCRATCH_PREFIX,
  SCREEN
} from "./gpui-control-support.js";
import { gpuiRestoreSteps, POINTER_HOME } from "./scenarios.js";

// How a launch of gpui:control begins, without a display: the pointer goes home through the
// guarded X tool runner before the display is captured and before the application starts.

const scratch = path.join(os.tmpdir(), `${SCRATCH_PREFIX}launch-test`);
const authority = path.join(scratch, "Xauthority");

// A /proc that holds one Xvfb: the session's, on `display`, with the session's authority.
function fakeProc(t, display) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "mediatagger-launch-test-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  fs.mkdirSync(path.join(root, "10"));
  fs.writeFileSync(
    path.join(root, "10", "cmdline"),
    `${["Xvfb", display, "-screen", "0", "1440x900x24", "-auth", authority].join("\0")}\0`
  );
  fs.writeFileSync(path.join(root, "10", "environ"), "\0");
  return root;
}

// A launch on a recorded display: every proof, tool call, capture and start, in order.
function session(
  t,
  { manifest = { scratch, display: ":99" }, served = ":99", failing = null } = {}
) {
  const procRoot = fakeProc(t, served);
  const events = [];
  const xTool = createXTool({
    manifest: () => manifest,
    searchPath: "/usr/bin",
    prove: (env) => {
      assertPrivateDisplay(env, { procRoot, uid: undefined });
      events.push(["proved", env.DISPLAY]);
    },
    execute: async (command, args, options) => {
      events.push([command, args, options]);
      if (command === failing) throw new Error(`${command} failed`);
      return { stdout: "", stderr: "" };
    },
    timeoutMs: 15_000
  });
  const launch = () =>
    beginLaunch({
      xTool,
      home: POINTER_HOME,
      capture: async () => {
        await xTool("import", ["-display", manifest.display, "-window", "root", "png:settle.png"]);
        return { signature: "baseline" };
      },
      spawn: async () => {
        events.push(["spawn"]);
        return "application";
      }
    });
  return { events, launch, xTool };
}

test("the pointer's home is the middle of the screen, as an absolute move", () => {
  assert.deepEqual(POINTER_HOME, [String(SCREEN.width / 2), String(SCREEN.height / 2)]);
  // No --window: the move is sent while no application window exists.
  assert.deepEqual(pointerRestArguments(POINTER_HOME), ["mousemove", "720", "450"]);
  for (const point of [
    ["1440", "450"],
    ["720", "900"],
    ["-1", "0"],
    ["720"],
    [],
    ["1e2", "3"],
    ["7 ", "3"]
  ])
    assert.throws(() => pointerRestArguments(point), /Invalid control command or arguments/);
  assert.throws(() => pointerRestArguments(), /Invalid control command or arguments/);
});

test("a launch moves the pointer home before it captures the display and starts the application", async (t) => {
  const { events, launch } = session(t);

  assert.deepEqual(await launch(), { baseline: "baseline", application: "application" });

  assert.deepEqual(
    events.map(([name]) => name),
    ["proved", "xdotool", "proved", "import", "spawn"]
  );
  const [, move] = events;
  assert.deepEqual(move[1], ["mousemove", "720", "450"]);
  // Display and authority of the manifest and nothing of the caller's environment.
  assert.deepEqual(move[2], {
    env: {
      PATH: "/usr/bin",
      DISPLAY: ":99",
      MEDIATAGGER_NATIVE_DISPLAY: ":99",
      XAUTHORITY: authority
    },
    timeout: 15_000,
    encoding: "utf8"
  });
});

test("the move follows the manifest's display, not the invoking environment's", async (t) => {
  const before = { DISPLAY: process.env.DISPLAY, XAUTHORITY: process.env.XAUTHORITY };
  t.after(() => {
    for (const [name, value] of Object.entries(before))
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
  });
  process.env.DISPLAY = ":0";
  process.env.XAUTHORITY = "/elsewhere/Xauthority";
  const { events, launch } = session(t, { manifest: { scratch, display: ":123" }, served: ":123" });

  await launch();

  assert.equal(events[1][2].env.DISPLAY, ":123");
  assert.equal(events[1][2].env.XAUTHORITY, authority);
});

test("a display that is not the session's private one gets no move, no capture and no application", async (t) => {
  for (const [manifest, pattern] of [
    [{ scratch, display: ":0" }, /not a private display/],
    [{ scratch, display: ":1" }, /not a private display/],
    [{ scratch, display: "remote:99" }, /not a private display/],
    [{ scratch }, /not a private display/],
    [
      { scratch: path.join(os.tmpdir(), "elsewhere"), display: ":99" },
      /not a GPUI controller root/
    ],
    // No Xvfb of this user serves the display with the session's authority.
    [{ scratch, display: ":98" }, /no Xvfb owned by this user serves :98/]
  ]) {
    const { events, launch } = session(t, { manifest });
    await assert.rejects(launch(), pattern, JSON.stringify(manifest));
    assert.deepEqual(events, []);
  }
});

test("a move that fails starts nothing", async (t) => {
  const { events, launch } = session(t, { failing: "xdotool" });

  await assert.rejects(launch(), /xdotool failed/);

  assert.deepEqual(
    events.map(([name]) => name),
    ["proved", "xdotool"]
  );
});

test("an X tool runner without its display proof is not built", () => {
  const parts = { manifest: () => ({}), searchPath: "/usr/bin", execute: async () => ({}) };
  assert.throws(() => createXTool(parts), /needs its display proof/);
  assert.throws(() => createXTool({ ...parts, prove: true }), /needs its display proof/);
});

test("gpui:control launches through beginLaunch with the real display proof", () => {
  const source = fs.readFileSync(
    fileURLToPath(new URL("./gpui-control.js", import.meta.url)),
    "utf8"
  );
  assert.match(source, /import \{ assertPrivateDisplay \} from "\.\.\/display\.js";/);
  assert.match(source, /createXTool\(\{[^}]*prove: assertPrivateDisplay,[^}]*\}\)/);
  const launch = source.slice(
    source.indexOf("async function launch("),
    source.indexOf("async function cleanup(")
  );
  assert.match(launch, /await beginLaunch\(\{\s*xTool,\s*home: POINTER_HOME,/);
  // Nothing of a launch reaches the display or starts a process before beginLaunch.
  const head = launch.slice(0, launch.indexOf("beginLaunch("));
  assert.doesNotMatch(head, /capture\(|ownedSpawn\(|xTool\(/);
  assert.equal(launch.match(/ownedSpawn\(/g).length, 1);
});

test("compare:ui still sends the pointer home itself after a scenario that sent input", () => {
  assert.deepEqual(gpuiRestoreSteps({ gpui: [["move", "10", "10"]] }), [["move", ...POINTER_HOME]]);
  const source = fs.readFileSync(fileURLToPath(new URL("./compare.js", import.meta.url)), "utf8");
  assert.match(source, /for \(const \[name, \.\.\.args\] of gpuiRestoreSteps\(scenario\)\)/);
});
