import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { EXPECTED_IDENTIFIER, SCRATCH_PREFIX } from "./gpui-control-support.js";
import {
  copyMedia,
  corruptMedia,
  mediaPath,
  processAlive,
  queryDb,
  readDb,
  readManifest,
  seedSessionMedia,
  sessionRoots,
  thumbnailFileCount,
  touchMedia
} from "./session-files.js";

// session-files.js on a fake session scratch root in the temporary directory: nothing here
// starts a session, and every write lands in that disposable root.

const id = "b".repeat(32);
const dead = () => false;

function session(t, extra = {}) {
  const scratch = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), SCRATCH_PREFIX));
  t.after(() => fs.rmSync(scratch, { recursive: true, force: true }));
  fs.writeFileSync(path.join(scratch, "owner"), id);
  const media = path.join(scratch, "media");
  const appData = path.join(scratch, "data", EXPECTED_IDENTIFIER);
  fs.mkdirSync(media);
  fs.mkdirSync(appData, { recursive: true });
  fs.writeFileSync(path.join(media, "a.png"), Buffer.alloc(200, 7));
  return {
    manifest: { id, status: "ready", scratch, media, appData, ...extra },
    scratch,
    media,
    appData
  };
}

test("a media path stays inside the session scratch, also through symbolic links", (t) => {
  const { manifest, scratch, media } = session(t);
  assert.equal(mediaPath(manifest, "a.png"), path.join(media, "a.png"));
  assert.equal(mediaPath(manifest, "sub/new.mp4"), path.join(media, "sub", "new.mp4"));
  assert.equal(mediaPath(manifest, "../stash/a.png"), path.join(scratch, "stash", "a.png"));
  for (const relative of [
    "",
    "/etc/passwd",
    "..",
    "../..",
    "../../x",
    "a\0b",
    7,
    "../owner",
    "../control.sock"
  ])
    assert.throws(() => mediaPath(manifest, relative), /Refusing a session file/, String(relative));
  const outside = fs.mkdtempSync(path.join(os.tmpdir(), "mediatagger-outside-"));
  t.after(() => fs.rmSync(outside, { recursive: true, force: true }));
  fs.symlinkSync(outside, path.join(media, "link"));
  assert.throws(() => mediaPath(manifest, "link/x.png"), /outside the session scratch/);
  assert.throws(() => mediaPath(manifest, "link"), /outside the session scratch/);
});

test("a manifest that is not this session's own scratch is refused", (t) => {
  const { manifest } = session(t);
  assert.throws(() => sessionRoots({ ...manifest, id: "c".repeat(32) }), /another session/);
  assert.throws(() => sessionRoots({ ...manifest, status: "stopped" }), /was stopped/);
  assert.throws(() => sessionRoots({ ...manifest, scratch: "relative" }), /absolute/);
  assert.throws(
    () => sessionRoots({ ...manifest, scratch: os.homedir() }),
    /not a gpui:control scratch/
  );
  assert.throws(() => sessionRoots({ ...manifest, media: os.tmpdir() }), /media directory/);
  assert.throws(() => sessionRoots({ ...manifest, appData: os.tmpdir() }), /profile/);
  assert.throws(() => sessionRoots(null), /no absolute scratch root/);
  const missing = path.join(fs.realpathSync(os.tmpdir()), `${SCRATCH_PREFIX}gone`);
  assert.throws(() => sessionRoots({ ...manifest, scratch: missing }), /no owner mark/);
});

test("copy, corrupt and touch change files of the session only", async (t) => {
  const { manifest, media, scratch } = session(t);
  const stash = await copyMedia(manifest, "a.png", "../stash/a.png");
  assert.equal(stash, path.join(scratch, "stash", "a.png"));
  await assert.rejects(copyMedia(manifest, "a.png", "../stash/a.png"), /EEXIST/);
  await copyMedia(manifest, "a.png", "../stash/a.png", { overwrite: true });

  await corruptMedia(manifest, "a.png", { offset: 10, length: 5, fill: 0xff });
  const bytes = fs.readFileSync(path.join(media, "a.png"));
  assert.equal(bytes.length, 200);
  assert.deepEqual([...bytes.subarray(8, 17)], [7, 7, 255, 255, 255, 255, 255, 7, 7]);
  await corruptMedia(manifest, "a.png", { truncate: 50 });
  assert.equal(fs.statSync(path.join(media, "a.png")).size, 50);
  await assert.rejects(corruptMedia(manifest, "a.png", { truncate: 50 }), /below the size/);
  await assert.rejects(corruptMedia(manifest, "a.png", { offset: 60 }), /past the end/);
  await assert.rejects(corruptMedia(manifest, "../owner"), /control file/);

  await copyMedia(manifest, "../stash/a.png", "a.png", { overwrite: true });
  assert.equal(fs.statSync(path.join(media, "a.png")).size, 200);

  await touchMedia(manifest, "a.png", 1_577_881_800);
  assert.equal(Math.round(fs.statSync(path.join(media, "a.png")).mtimeMs / 1000), 1_577_881_800);
  await assert.rejects(touchMedia(manifest, "a.png", Number.NaN), /seconds/);
  fs.mkdirSync(path.join(media, "dir"));
  await assert.rejects(touchMedia(manifest, "dir", 1), /not a regular file/);
});

test("the database is read only, and only while the application is not running", async (t) => {
  const { manifest, appData } = session(t, { appPid: 4242 });
  await assert.rejects(readDb(manifest, { isAlive: dead }), /ENOENT/);
  const writer = new DatabaseSync(path.join(appData, "media.db"));
  writer.exec(
    "CREATE TABLE assets (id INTEGER PRIMARY KEY, file_name TEXT); INSERT INTO assets (file_name) VALUES ('a.png'), ('b.png');"
  );
  writer.close();

  await assert.rejects(readDb(manifest, { isAlive: () => true }), /\(pid 4242\) is running/);
  await assert.rejects(readDb({ ...manifest, appPid: process.pid }), /is running/);
  assert.deepEqual(
    await queryDb(manifest, "SELECT file_name FROM assets WHERE id > ? ORDER BY id", [0], {
      isAlive: dead
    }),
    [{ file_name: "a.png" }, { file_name: "b.png" }]
  );
  const db = await readDb(manifest, { isAlive: dead });
  try {
    assert.throws(() => db.exec("DELETE FROM assets"), /readonly/);
  } finally {
    db.close();
  }
  await assert.rejects(
    readDb({ ...manifest, status: "stopped" }, { isAlive: dead }),
    /was stopped/
  );
});

test("a process that has exited is not alive, this one is", () => {
  const child = spawnSync(process.execPath, ["-e", "process.stdout.write(String(process.pid))"], {
    encoding: "utf8"
  });
  assert.equal(processAlive(Number(child.stdout)), false);
  assert.equal(processAlive(process.pid), true);
});

test("the manifest is read from the evidence folder", async (t) => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "mediatagger-evidence-test-"));
  t.after(() => fs.rmSync(folder, { recursive: true, force: true }));
  fs.writeFileSync(path.join(folder, "session.json"), JSON.stringify({ id, status: "ready" }));
  assert.deepEqual(await readManifest(folder), { id, status: "ready" });
});

test("a large seed is written into an empty media directory of the session only", async (t) => {
  const { manifest, media } = session(t);
  await assert.rejects(seedSessionMedia(manifest, "control"), /only a large:<n> seed/);
  await assert.rejects(seedSessionMedia(manifest, "large:3"), /not empty/);
  fs.rmSync(path.join(media, "a.png"));
  await assert.rejects(
    seedSessionMedia({ ...manifest, id: "c".repeat(32) }, "large:3"),
    /another session/
  );
  assert.equal(await seedSessionMedia(manifest, "large:3"), 3);
  assert.deepEqual(fs.readdirSync(path.join(media, "part-00")).sort(), [
    "large-000001.png",
    "large-000002.png",
    "large-000003.png"
  ]);
});

test("the thumbnail count reads the profile's finished JPEGs only", async (t) => {
  const { manifest, appData } = session(t);
  assert.equal(await thumbnailFileCount(manifest), 0);
  const thumbs = path.join(appData, "thumbs");
  fs.mkdirSync(thumbs);
  for (const name of ["a.jpg", "b.jpg", "c.tmp.jpg", "notes.txt"])
    fs.writeFileSync(path.join(thumbs, name), "x");
  assert.equal(await thumbnailFileCount(manifest), 2);
  await assert.rejects(thumbnailFileCount({ ...manifest, status: "stopped" }), /was stopped/);
});
