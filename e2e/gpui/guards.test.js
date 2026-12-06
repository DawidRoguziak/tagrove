import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

// The session test runner in a disposable copy of the checkout, with a fake `bun` that records
// its calls: every case here must be refused before anything is built, locked or started, so no
// case needs a display or the Rust binary of the window driver.

const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const gpuiControlLock = "artifacts/gpui-control/active.lock";
const id = "a".repeat(32);

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "mediatagger-gpui-guard-test-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const copy = (file) => {
    const target = path.join(root, file);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.copyFileSync(path.join(repositoryRoot, file), target);
  };
  for (const file of ["package.json", "e2e/gpui/scenarios.json", "e2e/fixtures.js"]) copy(file);
  const driver = path.join(repositoryRoot, "e2e/gpui");
  for (const name of fs.readdirSync(driver))
    if (name.endsWith(".js") && !name.endsWith(".test.js")) copy(`e2e/gpui/${name}`);
  for (const name of fs.readdirSync(path.join(driver, "scenarios")))
    copy(`e2e/gpui/scenarios/${name}`);
  for (const name of fs.readdirSync(path.join(driver, "specs"))) copy(`e2e/gpui/specs/${name}`);
  fs.mkdirSync(path.join(root, "bin"));
  fs.writeFileSync(
    path.join(root, "bin", "bun"),
    '#!/bin/sh\nprintf "%s\\n" "$*" >> calls\nexit 1\n',
    {
      mode: 0o755
    }
  );
  const environment = {
    ...process.env,
    NODE_TEST_CONTEXT: undefined,
    FFMPEG_PATH: undefined,
    PATH: `${path.join(root, "bin")}:${process.env.PATH}`
  };
  const run = (script, args, extra = {}) =>
    spawnSync(process.execPath, [script, ...args], {
      cwd: root,
      encoding: "utf8",
      timeout: 60_000,
      env: { ...environment, ...extra }
    });
  const writeLock = (file, content = JSON.stringify({ id, pid: 1 })) => {
    fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    fs.writeFileSync(path.join(root, file), content);
    return content;
  };
  return {
    root,
    writeLock,
    sessionTest: (...args) => run("e2e/gpui/gpui-e2e.js", args),
    read: (file) =>
      fs.existsSync(path.join(root, file)) ? fs.readFileSync(path.join(root, file), "utf8") : null,
    exists: (file) => fs.existsSync(path.join(root, file))
  };
}

// Nothing was built, locked or left behind by a refused start.
function assertNothingStarted(f) {
  assert.equal(f.read("calls"), null, "a build tool ran");
  assert.deepEqual(
    fs.existsSync(path.join(f.root, "artifacts/gpui-control"))
      ? fs
          .readdirSync(path.join(f.root, "artifacts/gpui-control"))
          .filter((name) => name !== "active.lock")
      : [],
    []
  );
}

test("the GPUI session test does not start next to a GPUI control session", (t) => {
  const f = fixture(t);
  const lock = f.writeLock(gpuiControlLock);

  const result = f.sessionTest();

  assert.equal(result.status, 1, result.stderr);
  assert.match(
    result.stderr,
    /Refusing to run the GPUI session test: artifacts\/gpui-control\/active\.lock exists/
  );
  assert.doesNotMatch(result.stdout, /^ok |BUILD|READY/m);
  assert.equal(f.read(gpuiControlLock), lock, "the foreign lock was touched");
  assertNothingStarted(f);
});

test("the GPUI session test lists its steps and refuses other arguments without a session", (t) => {
  const f = fixture(t);

  const listed = f.sessionTest("--list");
  assert.equal(listed.status, 0, listed.stderr);
  assert.match(listed.stdout, /^smoke core gallery-default$/m);
  assert.match(listed.stdout, /^ {2}1 the gallery shows the seeded tiles$/m);
  // Other specs list their own steps; the smoke alone is its header and six steps.
  const smoke = f.sessionTest("--list", "--spec", "smoke");
  assert.equal(smoke.status, 0, smoke.stderr);
  assert.equal(smoke.stdout.trim().split("\n").length, 7);

  const unknown = f.sessionTest("--headed");
  assert.equal(unknown.status, 1);
  assert.match(unknown.stderr, /Unknown arguments \["--headed"\]/);
  assert.equal(f.exists(gpuiControlLock), false);
  assertNothingStarted(f);
});
