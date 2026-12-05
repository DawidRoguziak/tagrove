import { lstatSync, readFileSync, realpathSync } from "node:fs";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { EXPECTED_IDENTIFIER, profileDirectory, SCRATCH_PREFIX } from "./gpui-control-support.js";
import { largeSeedCount, seedMedia } from "./seed.js";

// The disk and the database of a gpui:control session, from Node, for the specs of
// `bun run test:e2e:gpui` (plan e2e-coverage, removed, in git history, ADR 0063 "Disk and DB from Node"). Every
// path is checked against the session manifest: it must lie in the session's own scratch root
// (a marked directory of the temporary directory), never through a symbolic link out of it, so a
// copy, corruption or time change can only reach disposable media. The database is opened
// read-only, and only while the application is not running.

export const DATABASE_FILE = "media.db";
// Files of the scratch root itself that hold the session together.
const PROTECTED = Object.freeze(["owner", "control.sock", "Xauthority"]);

const refuse = (detail) => new Error(`Refusing a session file: ${detail}`);

// The manifest (session.json) of a session's evidence folder.
export async function readManifest(evidenceDirectory) {
  return JSON.parse(await fs.readFile(path.join(evidenceDirectory, "session.json"), "utf8"));
}

const inside = (root, target) => {
  const relative = path.relative(root, target);
  return relative !== "" && !relative.startsWith("..") && !path.isAbsolute(relative);
};

// The scratch root, media directory and profile of a manifest, after the checks that make it
// this session's own: in the temporary directory, the controller's prefix, no symbolic link,
// and the owner file naming the session.
export function sessionRoots(manifest, { tmpdir = os.tmpdir() } = {}) {
  const scratch = manifest?.scratch;
  if (manifest?.status === "stopped")
    throw refuse("the session was stopped and its scratch root removed.");
  if (typeof scratch !== "string" || !path.isAbsolute(scratch))
    throw refuse("the manifest names no absolute scratch root.");
  if (
    path.dirname(scratch) !== realpathSync(tmpdir) ||
    !path.basename(scratch).startsWith(SCRATCH_PREFIX)
  )
    throw refuse(`${scratch} is not a gpui:control scratch root.`);
  let owner;
  try {
    if (lstatSync(scratch).isSymbolicLink()) throw refuse(`${scratch} is a symbolic link.`);
    owner = readFileSync(path.join(scratch, "owner"), "utf8");
  } catch (error) {
    if (error.message.startsWith("Refusing")) throw error;
    throw refuse(`${scratch} has no owner mark (${error.code ?? error.message}).`);
  }
  if (owner !== manifest.id) throw refuse(`${scratch} belongs to another session.`);
  const media = path.join(scratch, "media");
  const appData = profileDirectory(scratch, EXPECTED_IDENTIFIER);
  if (manifest.media !== undefined && manifest.media !== media)
    throw refuse("the manifest's media directory is not the one of its scratch root.");
  if (manifest.appData !== undefined && manifest.appData !== appData)
    throw refuse("the manifest's profile is not the one of its scratch root.");
  return { scratch, media, appData };
}

// The real location of `target`: its nearest existing ancestor resolved, the rest appended.
function realLocation(target) {
  let existing = target;
  const rest = [];
  for (;;) {
    try {
      return path.join(realpathSync(existing), ...rest.reverse());
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
      rest.push(path.basename(existing));
      const parent = path.dirname(existing);
      if (parent === existing) throw error;
      existing = parent;
    }
  }
}

// The absolute path of `relative`, resolved against the session's media directory. It is
// refused unless it lies inside the session scratch, also after symbolic links, and is not the
// scratch root or one of its control files. `../stash/a.mp4` (a copy beside the media) is fine.
export function mediaPath(manifest, relative, options) {
  if (typeof relative !== "string" || relative === "" || relative.includes("\0"))
    throw refuse("a media path is a non-empty relative string.");
  if (path.isAbsolute(relative))
    throw refuse(`${relative} is absolute; give it relative to the media directory.`);
  const { scratch, media } = sessionRoots(manifest, options);
  const target = path.resolve(media, relative);
  if (!inside(scratch, target) || !inside(scratch, realLocation(target)))
    throw refuse(`${relative} lies outside the session scratch.`);
  if (path.dirname(target) === scratch && PROTECTED.includes(path.basename(target)))
    throw refuse(`${relative} is a control file of the session.`);
  return target;
}

async function regularFile(file) {
  const stat = await fs.lstat(file);
  if (!stat.isFile()) throw refuse(`${file} is not a regular file.`);
  return stat;
}

// Copies a file of the session to another place in it; refuses to replace one unless asked.
export async function copyMedia(manifest, from, to, { overwrite = false, ...options } = {}) {
  const source = mediaPath(manifest, from, options);
  const target = mediaPath(manifest, to, options);
  await regularFile(source);
  await fs.mkdir(path.dirname(target), { recursive: true });
  await fs.copyFile(source, target, overwrite ? 0 : fs.constants.COPYFILE_EXCL);
  return target;
}

// Overwrites `length` bytes from `offset` (default: the first 64) with `fill`, so a decoder or
// ffprobe can no longer read the file; with `truncate` the file is cut to that many bytes instead.
export async function corruptMedia(
  manifest,
  relative,
  { offset = 0, length = 64, fill = 0, truncate = null, ...options } = {}
) {
  const file = mediaPath(manifest, relative, options);
  const { size } = await regularFile(file);
  if (truncate !== null) {
    if (!Number.isInteger(truncate) || truncate < 0 || truncate >= size)
      throw refuse(`truncate must be a whole number below the size ${size}.`);
    await fs.truncate(file, truncate);
    return file;
  }
  if (!Number.isInteger(offset) || offset < 0 || !Number.isInteger(length) || length < 1)
    throw refuse("offset and length are whole numbers, length at least 1.");
  const count = Math.min(length, size - offset);
  if (count < 1) throw refuse(`offset ${offset} is past the end of ${relative}.`);
  const handle = await fs.open(file, "r+");
  try {
    await handle.write(Buffer.alloc(count, fill), 0, count, offset);
  } finally {
    await handle.close();
  }
  return file;
}

// Sets the modification (and access) time of a file of the session, in seconds since the epoch.
export async function touchMedia(manifest, relative, seconds, options) {
  if (!Number.isFinite(seconds)) throw refuse("the time is a number of seconds.");
  const file = mediaPath(manifest, relative, options);
  await regularFile(file);
  await fs.utimes(file, seconds, seconds);
  return file;
}

// Writes the generated seed `large:<n>` (seed.js) into the session's media directory, for the
// specs of the scale tier, which index it from the settings page of the running application.
// Only that generator: a scenario's own seed comes with `scenario <id>`. The media directory
// must be this session's and empty (a scenario with the `empty` seed). Returns the count.
export async function seedSessionMedia(manifest, seed, options) {
  const count = largeSeedCount(seed);
  if (count === null)
    throw refuse(
      `only a large:<n> seed is written into a running session, not ${JSON.stringify(seed)}.`
    );
  const { media } = sessionRoots(manifest, options);
  const stat = await fs.lstat(media);
  if (!stat.isDirectory()) throw refuse(`${media} is not a directory.`);
  await seedMedia(media, seed);
  return count;
}

// The thumbnail files of the session's profile (`<profile>/thumbs`), read-only: how many
// finished JPEGs there are (a `.tmp.jpg` is one being written), for the scale tier's cache
// measurements. 0 while the folder does not exist.
export async function thumbnailFileCount(manifest, options) {
  const { appData } = sessionRoots(manifest, options);
  const names = await fs.readdir(path.join(appData, "thumbs")).catch((error) => {
    if (error.code === "ENOENT") return [];
    throw error;
  });
  return names.filter((name) => name.endsWith(".jpg") && !name.endsWith(".tmp.jpg")).length;
}

// Whether a process exists (a process of another user counts as alive).
export function processAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error.code === "EPERM";
  }
}

// The session's media.db, opened read-only (node:sqlite). Refused while the application of the
// manifest may be running: a test reads what the application left behind, never beside it.
// The caller closes the database; `queryDb` does it for one query.
export async function readDb(manifest, { isAlive = processAlive, ...options } = {}) {
  const { appData } = sessionRoots(manifest, options);
  if (Number.isInteger(manifest.appPid) && isAlive(manifest.appPid))
    throw refuse(
      `the application (pid ${manifest.appPid}) is running; read the database only once it has stopped.`
    );
  const file = path.join(appData, DATABASE_FILE);
  await regularFile(file);
  const { DatabaseSync } = await import("node:sqlite");
  return new DatabaseSync(file, { readOnly: true });
}

export async function queryDb(manifest, sql, parameters = [], options) {
  const db = await readDb(manifest, options);
  try {
    return db
      .prepare(sql)
      .all(...parameters)
      .map((row) => ({ ...row }));
  } finally {
    db.close();
  }
}
