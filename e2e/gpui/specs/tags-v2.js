import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { plainPng } from "../seed.js";
import { mediaPath, queryDb } from "../session-files.js";

// Tags v2 (plan "tags v2", stage 11) through the real window: the Tags page of the settings with
// its modal (icon through the injectable file dialog, colours, category, meta-tag), a search for
// a meta-tag that finds the media of its members, the category buckets of the lightbox and of the
// bulk dock, and a rename, a merge and a delete with their confirmations. The scenario
// settings-tags is the control seed (a fresh temporary media root) tagged on its four PNGs:
//   control-1.png dana, cat    control-2.png eli    control-3.png blond    control-4.png dana
// with the categories People (id 1) and Traits (id 2), dana and eli in People, blond in Traits
// and the link dana -> blond. cat has no definition. media.db is read after `halt` at the end of
// each part; the icon file lies in the session's scratch root beside the media, never in it.

export const name = "tags-v2";
export const tier = "core";
export const scenario = "settings-tags";

const PEOPLE = 1;
const TRAITS = 2;
const ICON_FILE = "icons/dana.png";
const TEXT_COLOR = 0xff0000ff;
const BACKGROUND_COLOR = 0x112233cc;

const rgba = (value) => "#" + value.toString(16).padStart(8, "0");

// A target that a scroller of the page or of the modal may have clipped: the wheel turns until the last
// frame draws it.
async function reveal(command, target, { x = 720, y = 450 } = {}) {
  let lastError;
  for (let turn = 0; turn < 12; turn += 1) {
    try {
      await command("locate", target);
      return;
    } catch (error) {
      lastError = error;
      await command("wheel", String(x), String(y), "4");
    }
  }
  throw new Error(target + " was never drawn: " + lastError?.message);
}

async function clickIn(command, target, ...rest) {
  await reveal(command, target);
  return (await command("click", "@" + target, ...rest)).snapshot;
}

async function typeInto(command, target, text) {
  await clickIn(command, target);
  await command("keys", "Control", "a");
  await command("type", text);
}

async function openRow(command, tag) {
  const opened = await clickIn(command, "control:tags-row-" + tag);
  assert.equal(opened.layers.modal, true, "the modal of " + tag + " is open");
  return opened;
}

async function closeModal(command) {
  const closed = (await command("keys", "Escape")).snapshot;
  assert.equal(closed.layers.modal, false);
  return closed;
}

// Rows of the definitions in media.db, read with the application stopped; the application
// starts again on the same profile (in the gallery).
async function readDefinitions(context) {
  await context.halt();
  const manifest = await context.manifest();
  const ask = (sql) => queryDb(manifest, sql);
  const definitions = {
    categories: await ask("SELECT id, name FROM tag_categories ORDER BY position, id"),
    meta: await ask(
      "SELECT t.name AS tag, m.category_id AS category, m.text_color AS text, m.bg_color AS bg" +
        " FROM tag_meta m JOIN tags t ON t.id = m.tag_id ORDER BY t.name"
    ),
    icons: await ask(
      "SELECT t.name AS tag, hex(substr(i.png, 1, 8)) AS magic, hex(substr(i.png, 17, 8)) AS size," +
        " i.version AS version FROM tag_icons i JOIN tags t ON t.id = i.tag_id ORDER BY t.name"
    ),
    links: await ask(
      "SELECT t.name AS tag, m.name AS meta FROM tag_links l JOIN tags t ON t.id = l.tag_id" +
        " JOIN tags m ON m.id = l.meta_tag_id ORDER BY t.name, m.name"
    ),
    tagged: await ask(
      "SELECT a.file_name AS file, group_concat(t.name) AS tags FROM assets a" +
        " JOIN asset_tags x ON x.asset_id = a.id JOIN tags t ON t.id = x.tag_id" +
        " GROUP BY a.id ORDER BY a.file_name"
    ),
    names: (await ask("SELECT name FROM tags ORDER BY name")).map((row) => row.name)
  };
  await context.restart();
  return definitions;
}

// Tags of each file, sorted, from the "tagged" rows.
const tagsOf = (definitions) =>
  Object.fromEntries(
    definitions.tagged.map((row) => [row.file, row.tags.split(",").sort()])
  );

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
  const applied = (await command("click", "@button:workspace.search")).snapshot;
  assert.equal(applied.search.text, text);
  return applied;
}

async function openTile(command, index, fileName) {
  const open = (await command("click", "@tile:" + index)).snapshot;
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

// A tag typed into a field of the lightbox and saved with Enter.
async function addTag(command, field, tag) {
  const focused = (await command("click", "@field:" + field)).snapshot;
  assert.ok(focused.focus.includes("TextInput"), "the tag field has the focus: " + focused.focus);
  await command("type", tag);
  return (await command("keys", "Enter")).snapshot;
}

const bucket = (snapshot, category) =>
  snapshot.lightbox.asset.buckets.find((candidate) => candidate.category === category);
const bucketTags = (snapshot, category) => [...(bucket(snapshot, category)?.tags ?? [])].sort();

async function leaveSettingsIfOpen(command) {
  if ((await command("probe")).snapshot.view === "settings") await leaveSettings(command);
}

// Leaves the settings for the gallery.
async function leaveSettings(command) {
  let snapshot = (await command("keys", "Escape")).snapshot;
  if (snapshot.view === "settings") snapshot = (await command("keys", "Escape")).snapshot;
  assert.equal(snapshot.view, "gallery");
  return snapshot;
}

export const steps = Object.freeze([
  {
    name: "the Tags page lists the seeded tags and the modal of dana opens",
    async run(command) {
      const page = (await command("probe")).snapshot;
      assert.equal(page.view, "settings");
      assert.equal(page.settings.section, "tags");
      for (const tag of ["dana", "eli", "blond", "cat"])
        await command("locate", "control:tags-row-" + tag);
      const opened = await openRow(command, "dana");
      assert.deepEqual(opened.notices, []);
      await command("locate", "field:tag-name");
      await closeModal(command);
    }
  },
  {
    name: "an icon chosen through the file dialog and two colours are written for dana",
    async run(command, context) {
      const manifest = await context.manifest();
      const icon = mediaPath(manifest, "../" + ICON_FILE);
      await fs.mkdir(path.dirname(icon), { recursive: true });
      await fs.writeFile(icon, plainPng(64, [200, 60, 60]));
      await openRow(command, "dana");
      await command("dialog", ICON_FILE);
      assert.equal((await command("probe")).snapshot.dialogAnswers, 1);
      const chosen = await clickIn(command, "button:settings.tags.editor.chooseIcon");
      assert.equal(chosen.dialogAnswers, 0, "the icon dialog took the answer");
      assert.deepEqual(chosen.notices, []);
      await typeInto(command, "control:tag-text-hex", rgba(TEXT_COLOR));
      await command("keys", "Enter");
      // The modal draws the picker of one slot: the Background segment shows the second.
      await clickIn(command, "control:tag-color-slot-background");
      await typeInto(command, "control:tag-background-hex", rgba(BACKGROUND_COLOR));
      const colored = (await command("keys", "Enter")).snapshot;
      assert.deepEqual(colored.notices, []);
      await closeModal(command);
    }
  },
  {
    name: "cat gets the category People and the meta-tag eli",
    async run(command) {
      await openRow(command, "cat");
      const assigned = await clickIn(command, "control:tag-category-" + PEOPLE);
      assert.deepEqual(assigned.notices, []);
      await clickIn(command, "field:lightbox-tag");
      await command("type", "eli");
      const linked = (await command("keys", "Enter")).snapshot;
      assert.deepEqual(linked.notices, []);
      await closeModal(command);
    }
  },
  {
    name: "media.db holds the categories, tag_meta, the icon, the colours and the links",
    async run(command, context) {
      const db = await readDefinitions(context);
      assert.deepEqual(db.categories, [
        { id: PEOPLE, name: "People" },
        { id: TRAITS, name: "Traits" }
      ]);
      assert.deepEqual(db.meta, [
        { tag: "blond", category: TRAITS, text: null, bg: null },
        { tag: "cat", category: PEOPLE, text: null, bg: null },
        { tag: "dana", category: PEOPLE, text: TEXT_COLOR, bg: BACKGROUND_COLOR },
        { tag: "eli", category: PEOPLE, text: null, bg: null }
      ]);
      assert.equal(db.icons.length, 1);
      assert.equal(db.icons[0].tag, "dana");
      assert.equal(db.icons[0].magic, "89504E470D0A1A0A");
      assert.equal(db.icons[0].size, "0000002000000020", "the icon is 32 x 32");
      assert.ok(db.icons[0].version >= 1);
      assert.deepEqual(db.links, [
        { tag: "cat", meta: "eli" },
        { tag: "dana", meta: "blond" }
      ]);
    }
  }
  ,
  {
    name: "searching a meta-tag finds the media of its members",
    async run(command) {
      const gallery = (await command("probe")).snapshot;
      assert.equal(gallery.view, "gallery");
      // blond is on control-3 only; dana (control-1, control-4) has it as a meta-tag.
      const blond = await search(command, "blond");
      assert.equal(blond.library.results, 3);
      // eli is on control-2; cat (control-1) has it as a meta-tag.
      assert.equal((await search(command, "eli")).library.results, 2);
      // Excluding a meta-tag hides its members too.
      assert.equal((await search(command, "-blond")).library.results, 7 - 3);
      assert.equal((await search(command, "")).library.results, 7);
    }
  },
  {
    name: "the lightbox has a field for each category and sorts what it saves into its bucket",
    async run(command) {
      const open = await openTile(command, 1, "control-1.png");
      assert.deepEqual(bucketTags(open, null), []);
      assert.deepEqual(bucketTags(open, PEOPLE), ["cat", "dana"]);
      assert.deepEqual(bucketTags(open, TRAITS), []);
      assert.deepEqual(
        open.lightbox.asset.buckets.map((entry) => entry.name),
        [null, "People", "Traits"]
      );
      // A new name typed into the field of People is a new tag of People.
      const gus = await addTag(command, "lightbox-tag-" + PEOPLE, "gus");
      assert.deepEqual(bucketTags(gus, PEOPLE), ["cat", "dana", "gus"]);
      // A new name in the general field stays general.
      const plain = await addTag(command, "lightbox-tag", "plain");
      assert.deepEqual(bucketTags(plain, null), ["plain"]);
      // The exact name of a tag of People typed into the general field goes to its own bucket.
      const eli = await addTag(command, "lightbox-tag", "eli");
      assert.deepEqual(bucketTags(eli, PEOPLE), ["cat", "dana", "eli", "gus"]);
      assert.deepEqual(bucketTags(eli, null), ["plain"]);
      // A tag of Traits does not go into the field of People.
      const refused = await addTag(command, "lightbox-tag-" + PEOPLE, "blond");
      assert.deepEqual(bucketTags(refused, PEOPLE), ["cat", "dana", "eli", "gus"]);
      assert.deepEqual(bucketTags(refused, TRAITS), []);
      assert.ok(
        refused.notices.some((notice) => notice.source === "lightbox"),
        "the refusal is a notice of the lightbox: " + JSON.stringify(refused.notices)
      );
      await closeLightbox(command);
    }
  }
  ,
  {
    name: "Next and Previous keep working after the open medium leaves the results",
    async run(command) {
      // blond finds control-1 (dana), control-3 (blond) and control-4 (dana).
      assert.equal((await search(command, "blond")).library.results, 3);
      const open = await openTile(command, 0, "control-1.png");
      const index = bucket(open, PEOPLE).tags.indexOf("dana");
      assert.ok(index >= 0, "dana is a chip of People");
      const removed = (
        await command("click", "@control:lightbox-tag-" + PEOPLE + "-remove-" + index)
      ).snapshot;
      assert.ok(!bucketTags(removed, PEOPLE).includes("dana"));
      assert.equal(removed.lightbox.fileName, "control-1.png", "the medium stays open");
      const next = (await command("keys", "Right")).snapshot;
      assert.ok(
        ["control-3.png", "control-4.png"].includes(next.lightbox?.fileName),
        "Next goes to a result: " + next.lightbox?.fileName
      );
      const again = (await command("keys", "Right")).snapshot;
      assert.ok(again.lightbox?.fileName !== next.lightbox?.fileName, "a second Next moves on");
      const back = (await command("keys", "Left")).snapshot;
      assert.equal(back.lightbox?.fileName, next.lightbox?.fileName);
      await closeLightbox(command);
      const closed = (await command("probe")).snapshot;
      assert.equal(closed.library.results, 2, "control-1 left the results of blond");
      assert.equal((await search(command, "")).library.results, 7);
    }
  },
  {
    name: "the bulk dock tags two tiles in a category",
    async run(command) {
      await command("click", "@bulk-toggle");
      for (const index of [2, 4]) {
        const { center } = await command("locate", "tile:" + index);
        await command("modclick", "Control", String(center.x), String(center.y));
      }
      const selected = (await command("probe")).snapshot;
      assert.equal(selected.selection.count, 2);
      assert.equal(selected.dock.tab, "tags");
      assert.equal(selected.dock.tagCategory, null);
      // The category switch is a segmented control (two categories): its first option is the
      // tags without a category, the arrow keys move to People.
      const { bounds, center } = await command("locate", "control:bulk-category-switch");
      await command("click", String(bounds.x + 16), String(center.y));
      const chosen = (await command("keys", "Right")).snapshot;
      assert.equal(chosen.dock.tagCategory, PEOPLE);
      await command("click", "@field:dock-tag");
      await command("type", "hank");
      const saved = (await command("keys", "Enter")).snapshot;
      assert.equal(saved.dock.tagDraft, "", "the write is saved");
      assert.deepEqual(saved.notices, []);
    }
  }
  ,
  {
    name: "with more than four categories the dock lists them and Tab reaches the options",
    async run(command) {
      await command("click", "@settings-button");
      await command("click", "@settings-nav:tags");
      for (const category of ["Places", "Things", "Moods"]) {
        await clickIn(command, "field:tags-new-category");
        await command("type", category);
        const added = (await command("keys", "Enter")).snapshot;
        assert.deepEqual(added.notices, []);
      }
      await leaveSettings(command);
      let dock = (await command("probe")).snapshot.dock;
      if (dock === null) {
        await command("click", "@bulk-toggle");
        for (const index of [2, 4]) {
          const { center } = await command("locate", "tile:" + index);
          await command("modclick", "Control", String(center.x), String(center.y));
        }
        dock = (await command("probe")).snapshot.dock;
      }
      assert.equal(dock.tab, "tags");
      // Five categories: a button with a list in place of the segmented control.
      await command("locate", "control:bulk-category-button");
      const opened = (await command("click", "@control:bulk-category-button")).snapshot;
      assert.equal(opened.dock.tagCategory, dock.tagCategory);
      await command("locate", "control:bulk-category-option-none");
      // Tab moves the focus from the button into the options in the deferred list.
      const tabbed = (await command("keys", "Tab")).snapshot;
      const picked = (await command("keys", "Enter")).snapshot;
      // The focus went into the list on the chosen option (the tags without a category) and
      // Tab reached the next one, People.
      assert.equal(dock.tagCategory, null);
      assert.equal(
        picked.dock.tagCategory,
        PEOPLE,
        "Enter chose the option Tab reached; focus after Tab: " + tabbed.focus
      );
    }
  },
  {
    name: "a rename, a merge and a delete of a tag each ask first",
    async run(command) {
      await leaveSettingsIfOpen(command);
      await command("click", "@settings-button");
      await command("click", "@settings-nav:tags");
      // A free name renames at once.
      await openRow(command, "cat");
      await typeInto(command, "field:tag-name", "kit");
      const renamed = await clickIn(command, "button:settings.tags.editor.rename");
      assert.equal(renamed.operation.name, "rename-tag");
      assert.equal(renamed.operation.errorKey, null);
      if (renamed.layers.modal) await closeModal(command);
      // The page is longer than the window once the categories fill three rows of tiles.
      await reveal(command, "control:tags-row-kit");
      await assert.rejects(command("locate", "control:tags-row-cat"));

      // A name that is taken asks to merge; Escape gives it up.
      await openRow(command, "kit");
      await typeInto(command, "field:tag-name", "eli");
      await clickIn(command, "button:settings.tags.editor.rename");
      await command("locate", "button:settings.tags.operations.merge");
      const declined = (await command("keys", "Escape")).snapshot;
      assert.equal(declined.layers.modal, true, "Escape closed only the confirmation");
      await assert.rejects(command("locate", "button:settings.tags.operations.merge"));
      await command("locate", "control:tags-row-kit");
      await clickIn(command, "button:settings.tags.editor.rename");
      const merged = await clickIn(command, "button:settings.tags.operations.merge");
      assert.equal(merged.operation.name, "rename-tag");
      assert.equal(merged.operation.errorKey, null);
      if ((await command("probe")).snapshot.layers.modal) await closeModal(command);
      await assert.rejects(command("locate", "control:tags-row-kit"));

      // A delete asks first as well; Escape gives it up.
      await openRow(command, "blond");
      await clickIn(command, "button:settings.tags.editor.deleteTag");
      await command("locate", "button:settings.tags.operations.delete");
      await command("keys", "Escape");
      await assert.rejects(command("locate", "button:settings.tags.operations.delete"));
      await command("locate", "control:tags-row-blond");
      await clickIn(command, "button:settings.tags.editor.deleteTag");
      const deleted = await clickIn(command, "button:settings.tags.operations.delete");
      assert.equal(deleted.operation.name, "delete-tag");
      assert.equal(deleted.operation.errorKey, null);
      assert.equal(deleted.layers.modal, false, "the modal of a deleted tag is closed");
      await assert.rejects(command("locate", "control:tags-row-blond"));
    }
  },
  {
    name: "a row's edit button opens its modal and its gallery button searches the tag",
    async run(command) {
      await leaveSettingsIfOpen(command);
      await command("click", "@settings-button");
      await command("click", "@settings-nav:tags");
      // The pencil of a row opens the modal like the row itself.
      const opened = await clickIn(command, "control:tags-row-dana-edit");
      assert.equal(opened.layers.modal, true, "the modal of dana is open");
      await closeModal(command);
      // Show in gallery needs no modal: the search becomes the tag and the settings close.
      const shown = await clickIn(command, "control:tags-row-dana-gallery");
      assert.equal(shown.view, "gallery");
      assert.equal(shown.layers.modal, false);
      assert.equal(shown.search.text.trim(), "dana");
    }
  },
  {
    name: "media.db holds the renamed, merged and deleted tags and what the lightbox and dock wrote",
    async run(command, context) {
      const db = await readDefinitions(context);
      assert.deepEqual(db.names, ["dana", "eli", "gus", "hank", "plain"]);
      assert.deepEqual(
        db.meta.map((row) => [row.tag, row.category]),
        [
          ["dana", PEOPLE],
          ["eli", PEOPLE],
          ["gus", PEOPLE],
          ["hank", PEOPLE]
        ]
      );
      // The merge dropped the link cat -> eli (a self-link) and the delete the link dana -> blond.
      assert.deepEqual(db.links, []);
      assert.deepEqual(tagsOf(db), {
        "control-1.png": ["eli", "gus", "plain"],
        "control-2.png": ["eli", "hank"],
        "control-4.png": ["dana", "hank"]
      });
      assert.equal(db.icons.length, 1);
      assert.equal(db.icons[0].tag, "dana");
      assert.equal(
        db.categories.map((category) => category.name).join(","),
        "People,Traits,Places,Things,Moods"
      );
    }
  }
]);
