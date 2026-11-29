// The session helpers of gpui-control-support.js that came from the Tauri driver's
// e2e/control-support.js at the cutover (epic E22), with their tests.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import net from "node:net";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import {
  CLIENT_GONE,
  chooseDisplayNumber,
  createCommandQueue,
  DISPLAY_FIRST,
  DISPLAY_LAST,
  liveGroupMembers,
  requireFreePort,
  SESSION_STOPPING,
  SOCKET_PATH_LIMIT,
  stopOwnedGroup,
  validateSessionId,
  validateSocketPath
} from "./gpui-control-support.js";

const id = "a".repeat(32);

const deferred = () => {
  let resolve;
  const promise = new Promise((done) => {
    resolve = done;
  });
  return { promise, resolve };
};
const settledWithin = (promise, ms) =>
  Promise.race([
    promise.then(
      () => true,
      () => true
    ),
    delay(ms).then(() => false)
  ]);

test("rejects paths as session IDs", () => {
  for (const invalid of ["../other", "", "/tmp/test", undefined]) {
    assert.throws(() => validateSessionId(invalid));
  }
  assert.equal(validateSessionId(id), id);
});

test("occupied local port is refused without disturbing its owner", async () => {
  const server = net.createServer((socket) => socket.end("unrelated"));
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const port = server.address().port;
  try {
    await assert.rejects(requireFreePort(port), /occupied/);
    assert.equal(server.listening, true);
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
  await requireFreePort(port);
});

test("stops an owned process tree, supports repeated cleanup, leaves unrelated process alive", async () => {
  const owned = spawn(
    process.execPath,
    [
      "-e",
      `
    require('node:child_process').spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], {stdio:'ignore'});
    setInterval(() => {}, 1000);
  `
    ],
    { detached: true, stdio: "ignore" }
  );
  const other = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], {
    detached: true,
    stdio: "ignore"
  });
  try {
    for (let attempt = 0; (await liveGroupMembers(owned.pid)).length < 2 && attempt < 50; attempt++)
      await delay(20);
    assert.ok((await liveGroupMembers(owned.pid)).length >= 2);
    await stopOwnedGroup(owned);
    await stopOwnedGroup(owned);
    assert.deepEqual(await liveGroupMembers(owned.pid), []);
    assert.ok((await liveGroupMembers(other.pid)).includes(other.pid));
  } finally {
    await stopOwnedGroup(owned);
    await stopOwnedGroup(other);
  }
});

test("stop runs outside the command queue while a command hangs, and skips queued work", async () => {
  let stopping = false;
  const queue = createCommandQueue({ isStopping: () => stopping });
  const hang = deferred();
  const ran = [];
  const hanging = queue.dispatch({ command: "doctor", args: [] }, async () => {
    ran.push("doctor");
    await hang.promise;
    return "late";
  });
  const queued = queue.dispatch({ command: "click", args: ["x"] }, async () => ran.push("click"));
  await delay(10);
  const stopped = queue.dispatch({ command: "stop", args: [] }, async () => {
    stopping = true;
    ran.push("stop");
    return { status: "stopped" };
  });
  assert.equal(
    await settledWithin(stopped, 200),
    true,
    "stop must not wait behind the hung command"
  );
  assert.deepEqual(await stopped, { status: "stopped" });
  assert.equal(await settledWithin(hanging, 50), false);
  hang.resolve();
  assert.equal(await hanging, "late");
  await assert.rejects(queued, (error) => error.message === SESSION_STOPPING);
  await assert.rejects(
    queue.dispatch({ command: "inspect", args: [] }, async () => ran.push("inspect")),
    {
      message: SESSION_STOPPING
    }
  );
  // A repeated stop still runs its job (cleanup itself is idempotent).
  assert.deepEqual(
    await queue.dispatch({ command: "stop", args: [] }, async () => "again"),
    "again"
  );
  assert.deepEqual(ran, ["doctor", "stop"]);
  assert.equal(
    queue.poll(async () => ran.push("poll")),
    null,
    "no console poll after stop"
  );
});

test("queued commands whose client left are not run, and a failure does not block the queue", async () => {
  const queue = createCommandQueue({ isStopping: () => false });
  const hang = deferred();
  const ran = [];
  const first = queue.dispatch({ command: "wait", args: ["idle"] }, async () => {
    await hang.promise;
    throw new Error("wait timed out");
  });
  let gone = false;
  const abandoned = queue.dispatch(
    { command: "click", args: ["x"] },
    async () => ran.push("click"),
    () => gone
  );
  const next = queue.dispatch({ command: "inspect", args: [] }, async () => ran.push("inspect"));
  gone = true;
  hang.resolve();
  await assert.rejects(first, /wait timed out/);
  await assert.rejects(abandoned, { message: CLIENT_GONE });
  await next;
  assert.deepEqual(ran, ["inspect"]);
});

test("console polls coalesce while the queue is blocked", async () => {
  const queue = createCommandQueue({ isStopping: () => false });
  const hang = deferred();
  let drains = 0;
  const blocked = queue.dispatch({ command: "doctor", args: [] }, () => hang.promise);
  const first = queue.poll(async () => drains++);
  assert.ok(first);
  for (let index = 0; index < 20; index++)
    assert.equal(
      queue.poll(async () => drains++),
      null
    );
  const command = queue.dispatch({ command: "inspect", args: [] }, async () => "inspected");
  hang.resolve();
  await blocked;
  await first;
  assert.equal(drains, 1);
  assert.equal(await command, "inspected");
  // Once the pending poll ran, the next one is accepted again; a failing poll does not stick.
  await assert.rejects(
    queue.poll(async () => {
      throw new Error("drain failed");
    }),
    /drain failed/
  );
  await queue.poll(async () => drains++);
  assert.equal(drains, 2);
});

test("socket paths longer than the Linux limit are refused with a readable error", () => {
  const ok = `/${"a".repeat(SOCKET_PATH_LIMIT - 1)}`;
  assert.equal(validateSocketPath(ok), ok);
  assert.throws(
    () => validateSocketPath(`${ok}b`),
    /108 bytes; Linux allows 107\. Start with a shorter TMPDIR/
  );
  // Multibyte characters count as bytes, not code units.
  assert.throws(() => validateSocketPath(`/${"ż".repeat(54)}`), /bytes/);
});

test("the private display is allocated from a high range, never :0 or :1", () => {
  assert.ok(DISPLAY_FIRST > 1);
  assert.equal(
    chooseDisplayNumber(() => false),
    DISPLAY_FIRST
  );
  assert.equal(
    chooseDisplayNumber((n) => n < DISPLAY_FIRST + 3),
    DISPLAY_FIRST + 3
  );
  assert.equal(
    chooseDisplayNumber(() => false, new Set([DISPLAY_FIRST])),
    DISPLAY_FIRST + 1
  );
  assert.throws(() => chooseDisplayNumber(() => true), /No free X display/);
  assert.throws(
    () => chooseDisplayNumber((n) => n !== DISPLAY_LAST + 1, new Set([DISPLAY_LAST])),
    /No free X display/
  );
});
