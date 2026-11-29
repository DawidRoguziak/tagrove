import assert from "node:assert/strict";
import path from "node:path";
import { queryDb } from "../session-files.js";

// BULK-2 of the E2E coverage plan (docs/plans/e2e-coverage): a group key, a keyboard reorder on
// the dock's inline board, Apply, the order in media.db, and the removal of the group by clearing
// the key. Scenario bulk-dock-group: the control seed's first three tiles selected, the dock on
// Group & order with the key "trip" typed and nothing saved.

const MEMBERS = ["control-playable.gif", "control-1.png", "control-2.png"];
const REORDERED = ["control-1.png", "control-playable.gif", "control-2.png"];
const GROUP_SQL =
  "SELECT path, media_group_key AS key, media_group_order AS position FROM assets WHERE media_group_key IS NOT NULL OR media_group_order IS NOT NULL ORDER BY media_group_order";

const dockOf = (snapshot) => snapshot.dock;

// The group columns of media.db with the application stopped, then the application again.
async function groupRows(context) {
  await context.halt();
  try {
    const rows = await queryDb(await context.manifest(), GROUP_SQL);
    return rows.map((row) => ({ file: path.basename(row.path), key: row.key, position: row.position }));
  } finally {
    await context.restart();
  }
}

export const name = "groups";
export const tier = "core";
export const scenario = "bulk-dock-group";
export const steps = [
  {
    name: "the dock shows the typed key and the board of the selected tiles",
    async run(command) {
      const { snapshot } = await command("probe");
      assert.equal(snapshot.selection.count, 3);
      assert.deepEqual(
        { tab: dockOf(snapshot).tab, groupKey: dockOf(snapshot).groupKey },
        { tab: "group", groupKey: "trip" }
      );
      assert.deepEqual(dockOf(snapshot).board, MEMBERS);
    }
  },
  {
    name: "a grip moved with the arrow keys reorders the board",
    async run(command) {
      const focused = (await command("click", "@button:bulk.order.grip.0")).snapshot;
      assert.ok(focused.focus.includes("GroupOrderHandle"), `${focused.focus}`);
      const right = (await command("keys", "Right")).snapshot;
      assert.deepEqual(dockOf(right).board, REORDERED);
      const edge = (await command("keys", "Right")).snapshot;
      assert.deepEqual(dockOf(edge).board, [REORDERED[0], REORDERED[2], REORDERED[1]]);
      const back = (await command("keys", "Left")).snapshot;
      assert.deepEqual(dockOf(back).board, REORDERED);
      assert.ok(back.focus.includes("GroupOrderHandle"), "the grip keeps the focus");
    }
  },
  {
    name: "Apply saves the key and the order in media.db",
    async run(command, context) {
      const applied = (await command("click", "@button:bulk.groupModal.applyGroup")).snapshot;
      assert.deepEqual(dockOf(applied).board, REORDERED);
      assert.deepEqual(applied.notices, []);
      const rows = await groupRows(context);
      assert.deepEqual(rows, [
        { file: "control-1.png", key: "trip", position: 1 },
        { file: "control-playable.gif", key: "trip", position: 2 },
        { file: "control-2.png", key: "trip", position: 3 }
      ]);
    }
  },
  {
    name: "after a restart the dock shows the saved group and order",
    async run(command) {
      await command("click", "@bulk-toggle");
      for (const tile of [0, 1, 2]) await command("click", `@tile:${tile}`);
      const { snapshot } = await command("click", "@button:bulk.dock.tabGroup");
      assert.equal(snapshot.selection.count, 3);
      assert.equal(dockOf(snapshot).groupKey, "trip");
      assert.deepEqual(dockOf(snapshot).board, REORDERED);
    }
  },
  {
    name: "clearing the key and applying removes the group",
    async run(command, context) {
      await command("click", "@field:group-key");
      await command("keys", "Control", "a");
      const cleared = (await command("keys", "Backspace")).snapshot;
      assert.equal(dockOf(cleared).groupKey, "");
      await command("click", "@button:bulk.panel.removeGroups");
      assert.deepEqual(await groupRows(context), []);
    }
  }
];
