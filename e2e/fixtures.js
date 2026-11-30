import { execFile } from "node:child_process";
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
const iconsRoot = fileURLToPath(new URL("../packaging/linux/icons", import.meta.url));

// Callers own the temporary destination and its cleanup, including on failure.
export async function copyPngFixtures(root, prefix, count) {
  const sources = (await fs.readdir(iconsRoot)).filter((name) =>
    name.toLowerCase().endsWith(".png")
  );
  if (!sources.length) throw new Error("Cannot seed media: no PNG source files found.");
  for (let index = 0; index < count; index++) {
    await fs.copyFile(
      path.join(iconsRoot, sources[index % sources.length]),
      path.join(root, `${prefix}-${index + 1}.png`)
    );
  }
}

const TEMPLATE_NAMES = Object.freeze(["playable.gif", "playable-1.mp4", "playable-2.mp4"]);
const templateBuilds = new Map();

// With `template` (a directory the caller owns, such as one inside a session's scratch root) the
// three encodes run once per process for that directory and every call copies the files from it.
// They are copies, never links: a spec may corrupt its own copy.
export async function createPlayableFixtures(root, prefix, { template = null } = {}) {
  if (template === null) return encodePlayableFixtures(root, prefix);
  const key = path.resolve(template);
  if (!templateBuilds.has(key)) {
    const build = (async () => {
      await fs.mkdir(key, { recursive: true });
      await encodePlayableFixtures(key, "playable");
    })();
    templateBuilds.set(key, build);
    build.catch(() => templateBuilds.delete(key));
  }
  await templateBuilds.get(key);
  const gifPath = path.join(root, `${prefix}.gif`);
  const videoPaths = [1, 2].map((index) => path.join(root, `${prefix}-${index}.mp4`));
  const targets = [gifPath, ...videoPaths];
  for (const [index, name] of TEMPLATE_NAMES.entries())
    await fs.copyFile(path.join(key, name), targets[index], fs.constants.COPYFILE_EXCL);
  return { gifPath, videoPaths };
}

export async function encodePlayableFixtures(root, prefix) {
  const gifPath = path.join(root, `${prefix}.gif`);
  const videoPaths = [1, 2].map((index) => path.join(root, `${prefix}-${index}.mp4`));
  const ffmpeg = process.env.FFMPEG_PATH ?? "ffmpeg";
  await execFileAsync(ffmpeg, [
    "-hide_banner",
    "-loglevel",
    "error",
    "-f",
    "lavfi",
    "-i",
    "testsrc=size=96x64:rate=8",
    "-t",
    "1",
    "-y",
    gifPath
  ]);
  for (const [index, videoPath] of videoPaths.entries()) {
    await execFileAsync(ffmpeg, [
      "-hide_banner",
      "-loglevel",
      "error",
      "-f",
      "lavfi",
      "-i",
      "testsrc2=size=160x90:rate=24",
      "-t",
      "8",
      "-c:v",
      "mpeg4",
      "-q:v",
      "5",
      "-an",
      ...(index === 1 ? ["-movflags", "+faststart"] : []),
      "-y",
      videoPath
    ]);
  }
  return { gifPath, videoPaths };
}
