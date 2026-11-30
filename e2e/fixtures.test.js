import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";
import { copyPngFixtures, createPlayableFixtures } from "./fixtures.js";

const execFileAsync = promisify(execFile);

test("shared fixtures create real media exclusively in the supplied temporary root", async () => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "media-tagger-control-fixture-"));
  try {
    await copyPngFixtures(root, "sample", 4);
    await createPlayableFixtures(root, "playable");
    assert.equal((await fs.readdir(root)).length, 7);
    const png = await fs.readFile(path.join(root, "sample-1.png"));
    assert.equal(png.subarray(1, 4).toString(), "PNG");
    const gif = await fs.readFile(path.join(root, "playable.gif"));
    assert.equal(gif.subarray(0, 3).toString(), "GIF");
    for (const index of [1, 2]) {
      const videoPath = path.join(root, `playable-${index}.mp4`);
      const mp4 = await fs.readFile(videoPath);
      assert.equal(mp4.subarray(4, 8).toString(), "ftyp");
      const { stdout } = await execFileAsync(process.env.FFPROBE_PATH ?? "ffprobe", [
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type",
        "-of",
        "json",
        videoPath
      ]);
      const { streams } = JSON.parse(stdout);
      assert.ok(
        streams.some((stream) => stream.codec_type === "video"),
        videoPath
      );
      assert.equal(streams.filter((stream) => stream.codec_type === "audio").length, 0, videoPath);
    }
  } finally {
    await fs.rm(root, { recursive: true, force: true });
  }
});

test("a template is encoded once per directory and every call gets independent copies", async (t) => {
  const base = await fs.mkdtemp(path.join(os.tmpdir(), "media-tagger-fixture-template-test-"));
  t.after(() => fs.rm(base, { recursive: true, force: true }));
  const template = path.join(base, "template");
  const [first, second] = [path.join(base, "first"), path.join(base, "second")];
  await fs.mkdir(first);
  await fs.mkdir(second);
  await createPlayableFixtures(first, "a", { template });
  const built = (await fs.stat(path.join(template, "playable.gif"))).ino;
  const stamp = (await fs.stat(path.join(template, "playable-1.mp4"))).mtimeMs;
  await createPlayableFixtures(second, "b", { template });
  assert.equal((await fs.stat(path.join(template, "playable.gif"))).ino, built);
  assert.equal((await fs.stat(path.join(template, "playable-1.mp4"))).mtimeMs, stamp);
  assert.deepEqual((await fs.readdir(template)).sort(), [
    "playable-1.mp4",
    "playable-2.mp4",
    "playable.gif"
  ]);
  assert.deepEqual((await fs.readdir(second)).sort(), ["b-1.mp4", "b-2.mp4", "b.gif"]);
  const pristine = await fs.readFile(path.join(template, "playable-1.mp4"));
  assert.deepEqual(await fs.readFile(path.join(first, "a-1.mp4")), pristine);
  assert.notEqual(
    (await fs.stat(path.join(first, "a-1.mp4"))).ino,
    (await fs.stat(path.join(template, "playable-1.mp4"))).ino
  );
  await fs.writeFile(path.join(first, "a-1.mp4"), "corrupt");
  assert.deepEqual(await fs.readFile(path.join(template, "playable-1.mp4")), pristine);
  assert.deepEqual(await fs.readFile(path.join(second, "b-1.mp4")), pristine);
});
