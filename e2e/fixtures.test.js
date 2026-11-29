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
