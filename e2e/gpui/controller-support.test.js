import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { parseControllerLine, settlesWithin } from "./controller-support.js";

const id = "a".repeat(32);

test("reads the session from a controller's BUILD and READY lines", () => {
  assert.deepEqual(parseControllerLine(`BUILD ${id}; output: /synthetic/process.log`), {
    type: "build",
    id
  });
  assert.deepEqual(parseControllerLine(`READY {"id":"${id}","title":"Tagrove E2E"}`), {
    type: "ready",
    id,
    value: { id, title: "Tagrove E2E" }
  });
  for (const line of [
    "",
    "READY",
    "READY {}",
    'READY {"id":"../x"}',
    "READY {broken",
    `BUILD ${id}`,
    "building"
  ])
    assert.equal(parseControllerLine(line), null, line);
});

test("a wait reports whether the promise settled in time", async () => {
  assert.equal(await settlesWithin(Promise.resolve("exit"), 60_000), true);
  assert.equal(await settlesWithin(new Promise(() => {}), 10), false);
  await assert.rejects(settlesWithin(Promise.reject(new Error("broken")), 60_000), /broken/);
});

test("a wait the promise won leaves no timer that keeps the process alive", () => {
  // A launcher that ends by returning from main() would be held for the whole length of a
  // pending stop timeout.
  const support = fileURLToPath(new URL("./controller-support.js", import.meta.url));
  const script = `
    const { settlesWithin } = await import(process.argv[1]);
    console.log(await settlesWithin(Promise.resolve(), 10 * 60_000));
  `;
  const started = Date.now();
  const child = spawnSync(process.execPath, ["--input-type=module", "-e", script, support], {
    encoding: "utf8",
    timeout: 30_000,
    env: { ...process.env, NODE_TEST_CONTEXT: undefined }
  });
  assert.equal(child.signal, null, "the process waited for the lost timeout");
  assert.equal(child.status, 0, child.stderr);
  assert.equal(child.stdout.trim(), "true");
  assert.ok(Date.now() - started < 30_000);
});
