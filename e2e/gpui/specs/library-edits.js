import assert from "node:assert/strict";
import fs from "node:fs/promises";
import { mediaPath, queryDb } from "../session-files.js";

// Edits of the real library through the real window (plan e2e-coverage, removed, in git history: GAL-13, SRCH-1,
// TAG-12, BULK-1, LB-3). The scenario gallery-default holds the control seed in a fresh
// temporary media root, in this order: control-playable.gif, control-1.png ... control-4.png,
// control-playable-1.mp4, control-playable-2.mp4. The deletion of the last step removes a file
// of that scratch root and nothing else.

export const name = "library-edits";
export const tier = "core";
export const scenario = "gallery-default";

const SEEDED = 7;
const LIGHTBOX_TAG = "lightbox-e2e";
const DOCK_TAG = "dock-e2e";
const DOOMED = "control-3.png";

async function openTile(command, index, fileName) {
  const open = (await command("click", `@tile:${index}`)).snapshot;
  assert.deepEqual(open.dialogs, ["lightbox"]);
  assert.equal(open.lightbox?.fileName, fileName);
  return open;
}

async function closeLightbox(command) {
  let snapshot = (await command("keys", "Escape")).snapshot;
  // A focused tag field takes the first Escape.
  if (snapshot.lightbox !== null) snapshot = (await command("keys", "Escape")).snapshot;
  assert.equal(snapshot.lightbox, null);
  return snapshot;
}

async function addTag(command, field, tag) {
  const focused = (await command("click", `@field:${field}`)).snapshot;
  assert.ok(focused.focus.includes("TextInput"), `the tag field has the focus: ${focused.focus}`);
  await command("type", tag);
  return (await command("keys", "Enter")).snapshot;
}

// Empties the search field: Ctrl+A and BackSpace empty its input, and a BackSpace in the empty
// input pulls the last chip back as text (ADR 0072), so the pair repeats until the draft is empty.
async function clearSearchField(command) {
  await command("click", "@search-field");
  for (let round = 0; round < 32; round += 1) {
    await command("keys", "Control", "a");
    const { snapshot } = await command("keys", "BackSpace");
    if (snapshot.search.text === "") return;
  }
  throw new Error("the search field did not empty");
}

async function search(command, text) {
  await clearSearchField(command);
  if (text) await command("type", text);
  // The search field picks its first suggestion on Enter once one has arrived; the Search
  // button submits the typed draft itself.
  const applied = (await command("click", "@button:workspace.search")).snapshot;
  assert.equal(applied.search.text, text);
  return applied;
}

// The media kind control is one segmented group: a click on its first option ("All")
// focuses it, the arrow keys move the choice; each choice applies at once. The group's
// middle can fall in the 2 px gap between two options, which takes no press.
async function chooseKind(command, kind) {
  const order = ["all", "image", "gif", "video"];
  const { bounds, center } = await command("locate", "button:search.mediaKind");
  let snapshot = (await command("click", String(bounds.x + 16), String(center.y))).snapshot;
  for (let moves = 0; moves < order.length && snapshot.search.kind !== kind; moves++) {
    const step = order.indexOf(kind) > order.indexOf(snapshot.search.kind) ? "Right" : "Left";
    snapshot = (await command("keys", step)).snapshot;
  }
  assert.equal(snapshot.search.kind, kind);
  return snapshot;
}

export const steps = Object.freeze([
  {
    name: "the lightbox favorites and tags a picture",
    async run(command) {
      await openTile(command, 1, "control-1.png");
      const favorite = (await command("click", "@button:lightbox.favorite.add")).snapshot;
      assert.equal(favorite.lightbox.asset.favorite, true);
      const tagged = await addTag(command, "lightbox-tag", LIGHTBOX_TAG);
      assert.deepEqual(tagged.lightbox.asset.tags, [LIGHTBOX_TAG]);
      await closeLightbox(command);
    }
  },
  {
    name: "the dock tags two Ctrl-clicked tiles and a search finds exactly them",
    async run(command) {
      const mode = (await command("click", "@bulk-toggle")).snapshot;
      assert.equal(mode.selection.mode, true);
      for (const index of [2, 4]) {
        const { center } = await command("locate", `tile:${index}`);
        await command("modclick", "Control", String(center.x), String(center.y));
      }
      const selected = (await command("probe")).snapshot;
      assert.equal(selected.selection.count, 2);
      assert.equal(selected.dock?.tab, "tags");
      const tagged = await addTag(command, "dock-tag", DOCK_TAG);
      assert.equal(tagged.dock.tagDraft, "", "the field clears once the write is saved");
      const off = (await command("click", "@bulk-toggle")).snapshot;
      assert.equal(off.selection.mode, false);
      const found = await search(command, DOCK_TAG);
      assert.equal(found.library.results, 2);
      assert.deepEqual(found.search.applied.include, [DOCK_TAG]);
      await openTile(command, 0, "control-2.png");
      const next = (await command("keys", "Right")).snapshot;
      assert.equal(next.lightbox.fileName, "control-4.png");
      assert.deepEqual(next.lightbox.asset.tags, [DOCK_TAG]);
      await closeLightbox(command);
    }
  },
  {
    name: "tags, media kind and favorites filter the real library",
    async run(command) {
      assert.equal((await search(command, LIGHTBOX_TAG)).library.results, 1);
      assert.equal((await search(command, `-${DOCK_TAG}`)).library.results, SEEDED - 2);
      // A token followed by a space is a chip; its × takes the token out of the draft and
      // searches at once (ADR 0072).
      assert.equal((await search(command, `-${DOCK_TAG} `)).library.results, SEEDED - 2);
      const removed = (await command("click", "@button:search.removeToken.0")).snapshot;
      assert.equal(removed.search.text, "");
      assert.deepEqual(removed.search.applied.exclude, []);
      assert.equal(removed.library.results, SEEDED);
      assert.equal((await search(command, "")).library.results, SEEDED);
      const favorites = (await command("click", "@button:search.favoritesOnly.enable")).snapshot;
      assert.equal(favorites.search.favoritesOnly, true);
      assert.equal(favorites.library.results, 1);
      const every = (await command("click", "@button:search.favoritesOnly.disable")).snapshot;
      assert.equal(every.search.favoritesOnly, false);
      assert.equal(every.library.results, SEEDED);
      assert.equal((await chooseKind(command, "video")).library.results, 2);
      assert.equal((await chooseKind(command, "gif")).library.results, 1);
      assert.equal((await chooseKind(command, "image")).library.results, 4);
      assert.equal((await chooseKind(command, "all")).library.results, SEEDED);
    }
  },
  {
    name: "the lightbox and dock writes survive a restart and are in media.db",
    async run(command, context) {
      await context.halt();
      const manifest = await context.manifest();
      const rows = await queryDb(
        manifest,
        `SELECT a.file_name AS file, a.is_favorite AS favorite, group_concat(t.name) AS tags
           FROM assets a LEFT JOIN asset_tags at ON at.asset_id = a.id
           LEFT JOIN tags t ON t.id = at.tag_id
          GROUP BY a.id HAVING favorite = 1 OR tags IS NOT NULL ORDER BY a.file_name`
      );
      assert.deepEqual(rows, [
        { file: "control-1.png", favorite: 1, tags: LIGHTBOX_TAG },
        { file: "control-2.png", favorite: 0, tags: DOCK_TAG },
        { file: "control-4.png", favorite: 0, tags: DOCK_TAG }
      ]);
      await context.restart();
      const restarted = await openTile(command, 1, "control-1.png");
      assert.deepEqual(restarted.lightbox.asset.tags, [LIGHTBOX_TAG]);
      assert.equal(restarted.lightbox.asset.favorite, true);
      await closeLightbox(command);
    }
  },
  {
    name: "favorites only drops a picture the lightbox un-favorites",
    async run(command) {
      const favorites = (await command("click", "@button:search.favoritesOnly.enable")).snapshot;
      assert.equal(favorites.library.results, 1);
      await openTile(command, 0, "control-1.png");
      const removed = (await command("click", "@button:lightbox.favorite.remove")).snapshot;
      assert.equal(removed.lightbox?.asset.favorite ?? false, false);
      const closed = removed.lightbox === null ? removed : await closeLightbox(command);
      assert.equal(closed.library.results, 0, "the un-favorited picture left the filter");
      const every = (await command("click", "@button:search.favoritesOnly.disable")).snapshot;
      assert.equal(every.library.results, SEEDED);
    }
  },
  {
    name: "a favorited, tagged and grouped picture is deleted with the typed word",
    async run(command, context) {
      const manifest = await context.manifest();
      const file = mediaPath(manifest, DOOMED);
      await fs.access(file);
      await openTile(command, 3, DOOMED);
      const favorite = (await command("click", "@button:lightbox.favorite.add")).snapshot;
      assert.equal(favorite.lightbox.asset.favorite, true);
      const tagged = await addTag(command, "lightbox-tag", "doomed");
      assert.deepEqual(tagged.lightbox.asset.tags, ["doomed"]);
      await command("click", "@field:lightbox-group-key");
      await command("type", "e2e-group");
      await command("click", "@field:lightbox-group-order");
      await command("type", "2");
      const grouped = (await command("click", "@button:common.apply")).snapshot;
      assert.deepEqual(grouped.lightbox.asset.group, { key: "e2e-group", order: 2 });

      const asked = (await command("click", "@button:lightbox.deleteMedia")).snapshot;
      assert.equal(asked.lightbox.confirm.open, true);
      assert.ok(asked.dialogs.includes("delete-asset"), `${asked.dialogs}`);
      const typed = (await command("type", "Yes")).snapshot;
      assert.equal(typed.lightbox.confirm.typedOk, true);
      const deleted = (await command("click", "@button:lightbox.deleteConfirm.confirm")).snapshot;
      assert.ok(!deleted.dialogs.includes("delete-asset"), `${deleted.dialogs}`);
      if (deleted.lightbox !== null) await closeLightbox(command);
      const after = (await command("wait", "library.results", String(SEEDED - 1))).snapshot;
      assert.equal(after.lightbox, null);
      await assert.rejects(fs.access(file), { code: "ENOENT" }, "the file left the media root");
      const left = (await fs.readdir(mediaPath(manifest, "."))).sort();
      assert.equal(left.length, SEEDED - 1);
      assert.ok(!left.includes(DOOMED));
    }
  }
]);
