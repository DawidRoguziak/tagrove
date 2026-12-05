import assert from "node:assert/strict";
import fs from "node:fs/promises";
import { createPlayableFixtures } from "../../fixtures.js";
import { copyMedia, mediaPath, queryDb } from "../session-files.js";

// Start-up scans through the real window (plan e2e-coverage, removed, in git history: SHELL-3, SCAN-3). The
// scenario startup-roots holds two roots below the media directory, root-a (three PNGs, marked
// for the scan at start-up) and root-b (two PNGs, not marked); both are indexed before the window
// opens. Files added on disk show only after a scan: a restart scans the marked root, and
// "Rescan all" in the settings scans every root.

export const name = "startup";
export const tier = "core";
export const scenario = "startup-roots";

const SEEDED = 5;
// The roots as the settings list them, by name (the list's own order is not this spec's).
const roots = (snapshot) =>
  [...(snapshot.settings?.roots ?? [])].sort((a, b) => a.name.localeCompare(b.name));
const row = (snapshot, name) => snapshot.settings.roots.findIndex((root) => root.name === name);
const ROOT_A = "media/root-a";
const ROOT_B = "media/root-b";

// The settings on the scan page, whatever page they were left on.
async function openSettings(command) {
  const page = (await command("click", "@settings-button")).snapshot;
  assert.equal(page.view, "settings");
  const scan = (await command("click", "@settings-nav:scan")).snapshot;
  assert.equal(scan.settings.section, "scan");
  return scan;
}

async function backToGallery(command) {
  const back = (await command("keys", "Escape")).snapshot;
  assert.equal(back.view, "gallery");
  return back;
}

export const steps = Object.freeze([
  {
    name: "both roots are indexed and only root-a scans at start-up",
    async run(command) {
      const { idle, snapshot } = await command("probe");
      assert.equal(idle, true);
      assert.equal(snapshot.library.results, SEEDED);
      assert.equal(snapshot.library.scanRoots, 2);
      const page = await openSettings(command);
      assert.deepEqual(roots(page), [
        { name: ROOT_A, autoScan: true },
        { name: ROOT_B, autoScan: false }
      ]);
      await backToGallery(command);
    }
  },
  {
    name: "a restart scans the marked root only and indexes a new video with ffprobe",
    async run(command, context) {
      const manifest = await context.manifest();
      // A new PNG in each root and a new MP4 in the marked one, all inside the session scratch.
      await copyMedia(manifest, "root-a/root-a-1.png", "root-a/later.png");
      await copyMedia(manifest, "root-b/root-b-1.png", "root-b/later.png");
      const stash = mediaPath(manifest, "../stash");
      await fs.mkdir(stash, { recursive: true });
      await createPlayableFixtures(stash, "new");
      await copyMedia(manifest, "../stash/new-1.mp4", "root-a/new.mp4");
      const before = (await command("probe")).snapshot;
      assert.equal(before.library.results, SEEDED, "nothing is indexed before a scan");

      await context.restart();
      // The cached rows are the first page of the new launch; the start-up scan adds the two
      // files of root-a and leaves root-b's alone.
      const after = (await command("wait", "library.results", String(SEEDED + 2), "30000"))
        .snapshot;
      assert.equal(after.view, "gallery");
      assert.equal(after.operation?.name, "startup-scan");
      assert.equal(after.operation.running, false);
      assert.equal(after.operation.errorKey, null);
    }
  },
  {
    name: "Rescan all indexes the root that is not scanned at start-up",
    async run(command) {
      await openSettings(command);
      await command("click", "@button:settings.scan.rescanAll");
      const done = (await command("wait", "library.results", String(SEEDED + 3), "30000")).snapshot;
      assert.equal(done.operation?.name, "rescan");
      assert.equal(done.operation.errorKey, null);
      await command("wait", "operation.running", "false", "30000");
      await backToGallery(command);
    }
  },
  {
    name: "the start-up switch is kept and a root switched off is not scanned on restart",
    async run(command, context) {
      const page = await openSettings(command);
      const off = (await command("click", `@button:settings.scan.autoScan.${row(page, ROOT_A)}`))
        .snapshot;
      assert.deepEqual(roots(off), [
        { name: ROOT_A, autoScan: false },
        { name: ROOT_B, autoScan: false }
      ]);
      await copyMedia(await context.manifest(), "root-a/root-a-1.png", "root-a/after-off.png");
      await context.restart();
      const restarted = (await command("probe")).snapshot;
      assert.equal(restarted.library.results, SEEDED + 3, "no root scans at start-up");
      const again = await openSettings(command);
      assert.deepEqual(roots(again), [
        { name: ROOT_A, autoScan: false },
        { name: ROOT_B, autoScan: false }
      ]);
      await backToGallery(command);
    }
  },
  {
    name: "media.db holds what the scans indexed",
    async run(_command, context) {
      await context.halt();
      const manifest = await context.manifest();
      const rows = await queryDb(manifest, "SELECT path, kind FROM assets ORDER BY path");
      const media = mediaPath(manifest, ".");
      const relative = rows.map(({ path, kind }) => [path.slice(media.length + 1), kind]);
      assert.deepEqual(relative, [
        ["root-a/later.png", "image"],
        ["root-a/new.mp4", "video"],
        ["root-a/root-a-1.png", "image"],
        ["root-a/root-a-2.png", "image"],
        ["root-a/root-a-3.png", "image"],
        ["root-b/later.png", "image"],
        ["root-b/root-b-1.png", "image"],
        ["root-b/root-b-2.png", "image"]
      ]);
      const scanRoots = await queryDb(
        manifest,
        "SELECT path, auto_scan_on_startup AS auto FROM scan_roots ORDER BY path"
      );
      assert.deepEqual(
        scanRoots.map(({ path, auto }) => [path.slice(media.length + 1), auto]),
        [
          ["root-a", 0],
          ["root-b", 0]
        ]
      );
      await context.restart();
    }
  }
]);
