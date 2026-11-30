import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { cargoCommand, exitCodeOf, findOnPath } from "./cargo-dev.mjs";

const script = path.join(path.dirname(fileURLToPath(import.meta.url)), "cargo-dev.mjs");
const found = (name) => (name === "mold" ? "/opt/tools/mold" : null);
const missing = () => null;
const args = ["nextest", "run", "--manifest-path", "src-gpui/Cargo.toml", "--locked"];

test("wraps cargo in mold -run when mold is on PATH", () => {
  assert.deepEqual(cargoCommand(args, {}, found), {
    command: "/opt/tools/mold",
    args: ["-run", "cargo", ...args],
    linker: "mold"
  });
});

test("any TAGROVE_LINKER other than default keeps mold", () => {
  assert.equal(cargoCommand(args, { TAGROVE_LINKER: "mold" }, found).linker, "mold");
  assert.equal(cargoCommand(args, { TAGROVE_LINKER: "" }, found).linker, "mold");
});

test("TAGROVE_LINKER=default runs plain cargo and does not look for mold", () => {
  const looked = [];
  const result = cargoCommand(args, { TAGROVE_LINKER: "default" }, (name) => {
    looked.push(name);
    return "/opt/tools/mold";
  });
  assert.deepEqual(result, { command: "cargo", args, linker: "default" });
  assert.deepEqual(looked, []);
});

test("without mold on PATH it runs plain cargo with the same arguments", () => {
  assert.deepEqual(cargoCommand(args, {}, missing), { command: "cargo", args, linker: "default" });
  assert.deepEqual(cargoCommand([], {}, missing), {
    command: "cargo",
    args: [],
    linker: "default"
  });
});

test("findOnPath takes the first executable entry and skips empty ones", () => {
  const executable = new Set(["/b/mold", "/c/mold"]);
  const isExecutable = (candidate) => executable.has(candidate);
  assert.equal(
    findOnPath("mold", ["", "/a", "/b", "/c"].join(path.delimiter), isExecutable),
    "/b/mold"
  );
  assert.equal(findOnPath("mold", "/a", isExecutable), null);
  assert.equal(findOnPath("mold", undefined, isExecutable), null);
});

test("exitCodeOf passes the code through and maps a signal or a spawn error", () => {
  assert.equal(exitCodeOf({ status: 0, signal: null }), 0);
  assert.equal(exitCodeOf({ status: 101, signal: null }), 101);
  assert.equal(exitCodeOf({ status: null, signal: "SIGINT" }), 130);
  assert.equal(exitCodeOf({ status: null, signal: null, error: new Error("ENOENT") }), 127);
});

// A fake cargo (and no mold) on PATH: the script runs it with the arguments and returns its code.
test("the script passes the arguments and the exit code of cargo through", (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "tagrove-cargo-dev-test-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  fs.writeFileSync(
    path.join(root, "cargo"),
    ["#!/bin/sh", 'printf "%s\\n" "$*" > "$CALLS"', 'exit "$CARGO_EXIT"', ""].join("\n"),
    { mode: 0o755 }
  );
  const calls = path.join(root, "calls");
  const result = spawnSync(process.execPath, [script, "check", "--locked"], {
    encoding: "utf8",
    env: { PATH: root, CALLS: calls, CARGO_EXIT: "3", TAGROVE_LINKER: "default" }
  });
  assert.equal(result.status, 3, result.stderr);
  assert.equal(fs.readFileSync(calls, "utf8"), "check --locked\n");
});
