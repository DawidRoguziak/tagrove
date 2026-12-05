import assert from "node:assert/strict";

// Appearance and language through the real window and a real restart (plan e2e-coverage, removed, in git history:
// LANG-4, ABOUT-4). The scenario gallery-default starts dark and in English on the control seed.

export const name = "appearance";
export const tier = "core";
export const scenario = "gallery-default";

const SEEDED = 7;

async function openSettings(command) {
  const page = (await command("click", "@settings-button")).snapshot;
  assert.equal(page.view, "settings");
  return page;
}

export const steps = Object.freeze([
  {
    name: "the light theme and Polish are chosen in the settings",
    async run(command) {
      const start = (await command("probe")).snapshot;
      assert.deepEqual([start.theme, start.language], ["dark", "en"]);
      await openSettings(command);
      await command("click", "@settings-nav:appearance");
      const light = (await command("click", "@theme-card:light")).snapshot;
      assert.equal(light.theme, "light");
      await command("click", "@settings-nav:language");
      const open = (await command("click", "@language-field")).snapshot;
      assert.equal(open.language, "en", "opening the list chooses nothing");
      // Polish follows English in languages.json: Down marks it, Enter picks it.
      await command("keys", "Down");
      const chosen = (await command("keys", "Enter")).snapshot;
      assert.equal(chosen.language, "pl");
      assert.equal(chosen.theme, "light");
    }
  },
  {
    name: "the theme and the language survive a restart",
    async run(command, context) {
      await context.restart();
      const restarted = (await command("probe")).snapshot;
      assert.equal(restarted.view, "gallery");
      assert.equal(restarted.theme, "light");
      assert.equal(restarted.language, "pl");
      assert.equal(restarted.library.results, SEEDED);
    }
  },
  {
    name: "each settings confirmation opens and Escape closes it",
    async run(command) {
      await openSettings(command);
      await command("click", "@settings-nav:danger");
      const clear = (await command("click", "@button:settings.danger.clearLibrary")).snapshot;
      assert.deepEqual(clear.dialogs, ["clear-library"]);
      assert.equal(clear.layers.modal, true);
      const cleared = (await command("keys", "Escape")).snapshot;
      assert.deepEqual(cleared.dialogs, []);
      assert.equal(cleared.view, "settings", "Escape closes the question, not the page");
      await command("click", "@settings-nav:scan");
      const remove = (await command("click", "@button:settings.scan.remove.0")).snapshot;
      assert.deepEqual(remove.dialogs, ["remove-root"]);
      const removed = (await command("keys", "Escape")).snapshot;
      assert.deepEqual(removed.dialogs, []);
      assert.equal(removed.view, "settings");
      assert.equal(removed.library.results, SEEDED, "nothing was cleared or removed");
      assert.equal(removed.library.scanRoots, 1);
      const back = (await command("keys", "Escape")).snapshot;
      assert.equal(back.view, "gallery");
      assert.equal(back.theme, "light");
    }
  }
]);
