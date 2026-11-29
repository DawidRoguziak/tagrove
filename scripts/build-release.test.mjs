import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const identityFile = "src-gpui/crates/media_tagger_gpui/src/identity.rs";
const releaseIdentifier = "com.example.mediatagger";

// A copy of the build script and identity.rs in a scratch root, with a fake `cargo` that
// records its call and writes a binary answering `--identifier`.
function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "mediatagger-release-build-test-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  for (const file of ["scripts/build-release.mjs", identityFile]) {
    const target = path.join(root, file);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.copyFileSync(path.join(repositoryRoot, file), target);
  }
  fs.mkdirSync(path.join(root, "bin"));
  fs.writeFileSync(
    path.join(root, "bin", "cargo"),
    [
      "#!/bin/sh",
      "set -eu",
      'printf "%s\\n" "$*" >> calls',
      'printf "%s %s\\n" "$CARGO_TARGET_DIR" "$MEDIATAGGER_GPUI_IDENTIFIER" >> environment',
      '[ "$FAIL_CARGO" = 0 ] || exit "$FAIL_CARGO"',
      '[ "$SKIP_BINARY" = 0 ] || exit 0',
      'mkdir -p "$CARGO_TARGET_DIR/release"',
      'identifier="$MEDIATAGGER_GPUI_IDENTIFIER"',
      '[ -z "$FAKE_IDENTIFIER" ] || identifier="$FAKE_IDENTIFIER"',
      'printf "#!/bin/sh\\necho %s\\n" "$identifier" > "$CARGO_TARGET_DIR/release/media_tagger_gpui"',
      'chmod +x "$CARGO_TARGET_DIR/release/media_tagger_gpui"',
      ""
    ].join("\n"),
    { mode: 0o755 }
  );
  const run = (env = {}, args = []) =>
    spawnSync(process.execPath, ["scripts/build-release.mjs", ...args], {
      cwd: root,
      encoding: "utf8",
      env: {
        ...process.env,
        NODE_TEST_CONTEXT: undefined,
        FAIL_CARGO: "0",
        SKIP_BINARY: "0",
        FAKE_IDENTIFIER: "",
        MEDIATAGGER_GPUI_IDENTIFIER: "com.example.mediatagger.gpui.dev",
        PATH: `${path.join(root, "bin")}:${process.env.PATH}`,
        ...env
      }
    });
  const read = (name) =>
    fs.existsSync(path.join(root, name)) ? fs.readFileSync(path.join(root, name), "utf8") : "";
  const binary = path.join(root, "src-gpui", "target", "release", "media_tagger_gpui");
  return { root, run, read, binary };
}

test("builds the locked, optimized adapter for the release identifier in src-gpui/target", (t) => {
  const { root, run, read, binary } = fixture(t);

  const result = run();

  assert.equal(result.status, 0, result.stderr);
  assert.equal(
    read("calls"),
    `build --manifest-path ${path.join(root, "src-gpui", "Cargo.toml")} --locked --release -p media_tagger_gpui\n`
  );
  assert.equal(
    read("environment"),
    `${path.join(root, "src-gpui", "target")} ${releaseIdentifier}\n`
  );
  assert.equal(
    spawnSync(binary, ["--identifier"], { encoding: "utf8" }).stdout,
    `${releaseIdentifier}\n`
  );
  assert.equal(fs.existsSync(path.join(root, "src-gpui", "target-e2e")), false);
});

test("a binary that names another identifier is deleted and reported", (t) => {
  for (const other of ["com.example.mediatagger.gpui.dev", "com.example.mediatagger.dev"]) {
    const { run, binary } = fixture(t);

    const result = run({ FAKE_IDENTIFIER: other });

    assert.notEqual(result.status, 0, other);
    assert.match(result.stderr, /instead of com\.example\.mediatagger/);
    assert.equal(fs.existsSync(binary), false);
  }
});

test("an identity file without the release identifier is refused before cargo runs", (t) => {
  const { root, run, read } = fixture(t);
  const identity = path.join(root, identityFile);
  fs.writeFileSync(
    identity,
    fs.readFileSync(identity, "utf8").replace(`"${releaseIdentifier}"`, '"com.example.other"')
  );

  const result = run();

  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Refusing release build/);
  assert.equal(read("calls"), "");
});

test("an argument is refused before cargo runs", (t) => {
  const { run, read } = fixture(t);

  const result = run({}, ["--debug"]);

  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Usage: build-release\.mjs/);
  assert.equal(read("calls"), "");
});

test("a failed or empty cargo build is an error and leaves no stale binary", (t) => {
  const { run, binary } = fixture(t);
  assert.equal(run().status, 0);
  assert.equal(fs.existsSync(binary), true);

  const failed = run({ FAIL_CARGO: "101" });
  assert.notEqual(failed.status, 0);
  assert.match(failed.stderr, /Release build failed/);
  assert.equal(fs.existsSync(binary), false, "the binary of the previous build is removed first");

  const empty = run({ SKIP_BINARY: "1" });
  assert.notEqual(empty.status, 0);
  assert.match(empty.stderr, /did not create the binary/);
});
