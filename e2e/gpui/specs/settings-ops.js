import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { mediaPath } from "../session-files.js";

// SCAN-1, MAINT-2, DUP-1, IMPEX-1 and RESTORE-1 of the E2E coverage plan
// (plan e2e-coverage, removed, in git history): the settings page's destructive and data operations through the real
// window, each on a fresh library of its own (`scenario`). The file and folder pickers are
// answered with `dialog` (ADR 0063), with paths in the session's scratch; the files are checked
// on disk. The control seed is seven files; the `duplicates` seed one more.

const SEEDED = 7;
const TAG = "csv-tag";
const TAGGED_TILE = 2;
const TAGGED_FILE = "control-2.png";

const mediaFiles = async (context) => {
  const root = mediaPath(await context.manifest(), ".");
  const entries = await fs.readdir(root, { recursive: true, withFileTypes: true });
  return entries
    .filter((entry) => entry.isFile())
    .map((entry) => path.relative(root, path.join(entry.parentPath, entry.name)))
    .sort();
};

// The settings on a page (the scan page unless named), whatever page they were left on.
async function openSettings(command, section = "scan") {
  const page = (await command("click", "@settings-button")).snapshot;
  assert.equal(page.view, "settings");
  return await goTo(command, section);
}
const goTo = async (command, section) =>
  (await command("click", `@settings-nav:${section}`)).snapshot;
const press = async (command, key) => (await command("click", `@button:${key}`)).snapshot;

async function clearLibrary(command) {
  await goTo(command, "danger");
  assert.deepEqual((await press(command, "settings.danger.clearLibrary")).dialogs, ["clear-library"]);
  const cleared = await press(command, "common.yes");
  assert.equal(cleared.library.results, 0);
  assert.equal(cleared.library.scanRoots, 0);
  return cleared;
}

// Tags one tile through the bulk dock and leaves the window on the gallery.
async function tagOneTile(command) {
  await command("click", "@bulk-toggle");
  await command("click", `@tile:${TAGGED_TILE}`);
  await command("click", "@field:dock-tag");
  await command("type", TAG);
  const saved = (await command("keys", "Enter")).snapshot;
  assert.equal(saved.dock.tagDraft, "", "the tag was saved and the draft emptied");
  assert.deepEqual(saved.notices, []);
}

// A search for the tag: the first Enter may take a suggestion, a later one applies the text. A
// picked suggestion is a chip (ADR 0072): Ctrl+A and BackSpace empty the input, and BackSpace in
// the empty input pulls the last chip back, so the pair repeats until the draft is empty.
async function searchTag(command) {
  await command("click", "@search-field");
  for (let round = 0; round < 32; round += 1) {
    await command("keys", "Control", "a");
    const { snapshot } = await command("keys", "BackSpace");
    if (snapshot.search.text === "") break;
  }
  await command("type", TAG);
  for (let attempt = 0; attempt < 3; attempt += 1) {
    const { snapshot } = await command("keys", "Enter");
    if (snapshot.search.applied.include.includes(TAG)) return snapshot;
  }
  throw new Error(`the search for ${TAG} was not applied`);
}

async function scratchFile(context, relative) {
  const target = mediaPath(await context.manifest(), `../${relative}`);
  await fs.mkdir(path.dirname(target), { recursive: true });
  return target;
}

// Adds the session's media folder back (a dialog answer) and indexes it.
async function indexMediaFolder(command) {
  await goTo(command, "scan");
  await command("dialog", "media");
  const added = await press(command, "settings.scan.chooseFolder");
  assert.equal(added.library.scanRoots, 1);
  const scanned = await press(command, "settings.scan.rescanAll");
  assert.equal(scanned.library.results, SEEDED);
}

export const name = "settings-ops";
export const tier = "core";
export const scenario = "gallery-default";
export const steps = [
  {
    name: "removing the scan folder asks first, empties the library and keeps the files",
    async run(command, context) {
      const page = await openSettings(command);
      assert.equal(page.settings.roots.length, 1);
      const asked = await press(command, "settings.scan.remove.0");
      assert.deepEqual(asked.dialogs, ["remove-root"]);
      const declined = await press(command, "common.cancel");
      assert.deepEqual(declined.dialogs, []);
      assert.equal(declined.library.results, SEEDED);
      assert.equal(declined.library.scanRoots, 1);
      await press(command, "settings.scan.remove.0");
      const removed = await press(command, "common.remove");
      assert.equal(removed.operation.name, "remove-root");
      assert.equal(removed.operation.errorKey, null);
      assert.equal(removed.library.results, 0);
      assert.equal(removed.library.scanRoots, 0);
      assert.deepEqual(removed.settings.roots, []);
      assert.equal((await mediaFiles(context)).length, SEEDED, "the files stay on disk");
    }
  },
  {
    name: "clearing the library asks first and empties it with the typed Yes, files stay",
    async run(command, context) {
      await command("scenario", "gallery-default");
      await openSettings(command, "danger");
      const asked = await press(command, "settings.danger.clearLibrary");
      assert.deepEqual(asked.dialogs, ["clear-library"]);
      const declined = await press(command, "common.no");
      assert.deepEqual(declined.dialogs, []);
      assert.equal(declined.library.results, SEEDED);
      await press(command, "settings.danger.clearLibrary");
      const cleared = await press(command, "common.yes");
      assert.equal(cleared.operation.name, "clear-library");
      assert.equal(cleared.operation.errorKey, null);
      assert.equal(cleared.library.results, 0);
      assert.equal(cleared.library.scanRoots, 0);
      assert.equal((await mediaFiles(context)).length, SEEDED, "the files stay on disk");
    }
  },
  {
    name: "a CSV export imports back into a library that was cleared and indexed again",
    async run(command, context) {
      await command("scenario", "gallery-default");
      await tagOneTile(command);
      const csv = await scratchFile(context, "exports/tags.csv");
      await openSettings(command, "import-export");
      await command("dialog", "exports/tags.csv");
      const exported = await press(command, "settings.importExport.exportCsv");
      assert.equal(exported.operation.name, "export-csv");
      assert.equal(exported.operation.errorKey, null);
      assert.match(await fs.readFile(csv, "utf8"), new RegExp(`^${TAGGED_FILE},${TAG},0,,`, "m"));

      await clearLibrary(command);
      await indexMediaFolder(command);
      await goTo(command, "import-export");
      await command("dialog", "exports/tags.csv");
      const imported = await press(command, "settings.importExport.importCsv");
      assert.equal(imported.operation.name, "import-csv");
      assert.equal(imported.operation.errorKey, null);
      await command("keys", "Escape");
      const found = await searchTag(command);
      assert.equal(found.library.results, 1, "the tag is back on one file");
    }
  },
  {
    name: "a backup restores the library it was made of after a confirmation",
    async run(command, context) {
      await command("scenario", "gallery-default");
      await tagOneTile(command);
      await scratchFile(context, "exports/backup.zip");
      await openSettings(command, "import-export");
      await command("dialog", "exports/backup.zip");
      const exported = await press(command, "settings.importExport.exportDbBundle");
      assert.equal(exported.operation.name, "export-backup");
      assert.equal(exported.operation.errorKey, null);

      await clearLibrary(command);
      await goTo(command, "import-export");
      // The archive, then the folder of its one scan root.
      await command("dialog", "exports/backup.zip", "media");
      const chosen = await press(command, "settings.importExport.importDbBundle");
      assert.deepEqual(chosen.dialogs, ["restore-confirm"]);
      assert.equal(chosen.library.results, 0, "nothing is restored before the confirmation");
      const restored = await press(command, "common.confirm");
      assert.equal(restored.operation.name, "restore-backup");
      assert.equal(restored.operation.errorKey, null);
      assert.equal(restored.library.results, SEEDED);
      assert.equal(restored.library.scanRoots, 1);
      await command("keys", "Escape");
      assert.equal((await searchTag(command)).library.results, 1, "the tag came back");
    }
  },
  {
    name: "the duplicates resolver renames and deletes only after the confirmation",
    async run(command, context) {
      await command("scenario", "duplicates-resolver");
      const resolver = (await command("probe")).snapshot;
      assert.deepEqual(resolver.dialogs, ["duplicates"]);
      assert.equal(resolver.library.results, SEEDED + 1);
      const before = await mediaFiles(context);
      assert.equal(before.filter((file) => file.endsWith("control-1.png")).length, 2);

      await command("click", "@field:duplicate-rename-0");
      await command("keys", "Control", "a");
      await command("type", "renamed.png");
      await press(command, "settings.duplicates.queueRename.0");
      await press(command, "settings.duplicates.queueDelete.1");
      const asked = await press(command, "settings.duplicates.saveAll");
      assert.deepEqual(asked.dialogs, ["duplicates", "duplicate-delete"]);
      const cancelled = await press(command, "common.cancel");
      assert.deepEqual(cancelled.dialogs, ["duplicates"]);
      assert.deepEqual(await mediaFiles(context), before, "Cancel changes nothing on disk");

      await press(command, "settings.duplicates.saveAll");
      const applied = await press(command, "common.confirm");
      assert.equal(applied.operation.name, "apply-duplicates");
      assert.equal(applied.operation.errorKey, null);
      assert.equal(applied.library.results, SEEDED);
      const after = await mediaFiles(context);
      assert.equal(after.length, SEEDED);
      assert.equal(after.filter((file) => file.endsWith("control-1.png")).length, 0);
      assert.equal(after.filter((file) => path.basename(file) === "renamed.png").length, 1);
    }
  }
];
