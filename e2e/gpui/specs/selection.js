import assert from "node:assert/strict";

// GAL-6 of the E2E coverage plan (docs/plans/e2e-coverage): the selection rectangle, Ctrl-click,
// Ctrl-drag and Escape in the middle of a drag, with the real pointer. The counts of the smaller
// gestures (quick clicks, long press, edge scrolling) are the window and client tests' business.
//
// The seven tiles of the control seed lie in one row of the 1440x900 window; a rectangle starts in
// the gap above the first tile (a press on a tile is a click until it has moved and been held, and
// `drag` releases too soon for that), and the tiles are located by name, not by pixel.

const bounds = async (command, name) => (await command("locate", name)).bounds;
const rounded = (value) => String(Math.round(value));

// A point in the padding above and left of the first tile: inside the gallery and on no tile.
async function gapStart(command) {
  const first = await bounds(command, "tile:0");
  return [rounded(first.x - 8), rounded(first.y - 8)];
}

// A rectangle from the gap to the middle of `tile`, with the modifiers (a `+` list) held.
async function rectangleTo(command, tile, modifiers = null) {
  const [x, y] = await gapStart(command);
  const end = await bounds(command, `tile:${tile}`);
  const to = [rounded(end.x + end.width / 2), rounded(end.y + end.height / 2)];
  const reply = await command("drag", x, y, ...to, ...(modifiers ? ["left", "200", modifiers] : []));
  return reply.snapshot;
}

const selectionOf = ({ selection }) => ({ mode: selection.mode, count: selection.count });

export const name = "selection";
export const tier = "core";
export const scenario = "gallery-default";
export const steps = [
  {
    name: "selection mode starts empty",
    async run(command) {
      const reply = await command("click", "@bulk-toggle");
      assert.deepEqual(selectionOf(reply.snapshot), { mode: true, count: 0 });
      assert.equal(reply.snapshot.selection.rectangle, null);
    }
  },
  {
    name: "clicks add and remove tiles, Ctrl-click adds one more",
    async run(command) {
      assert.equal((await command("click", "@tile:1")).snapshot.selection.count, 1);
      assert.equal((await command("click", "@tile:0")).snapshot.selection.count, 2);
      assert.equal((await command("click", "@tile:0")).snapshot.selection.count, 1);
      const ctrl = (await command("click", "@tile:3", "left", "1", "Control")).snapshot;
      assert.equal(ctrl.selection.count, 2);
      const cleared = (await command("keys", "Escape")).snapshot;
      assert.deepEqual(selectionOf(cleared), { mode: true, count: 0 });
    }
  },
  {
    name: "a rectangle selects the tiles it touches and the next one replaces it",
    async run(command) {
      // Tiles 0 and 1.
      assert.equal((await rectangleTo(command, 1)).selection.count, 2);
      // Tiles 0 to 3: the second rectangle replaces the first, so the count is 4, not 6.
      const wider = await rectangleTo(command, 3);
      assert.equal(wider.selection.count, 4, "the second rectangle replaced the first");
      assert.equal(wider.selection.rectangle, null, "no rectangle is left after the release");
      const narrower = await rectangleTo(command, 0);
      assert.equal(narrower.selection.count, 1, "a smaller rectangle replaces a bigger selection");
    }
  },
  {
    name: "Ctrl-drag keeps what was selected",
    async run(command) {
      await command("keys", "Escape");
      assert.equal((await command("click", "@tile:5")).snapshot.selection.count, 1);
      const kept = await rectangleTo(command, 1, "Control");
      assert.equal(kept.selection.count, 3, "tiles 0 and 1 joined tile 5");
      await command("keys", "Escape");
    }
  },
  {
    name: "Escape in the middle of a drag cancels the rectangle and the selection",
    async run(command) {
      assert.equal((await command("click", "@tile:5")).snapshot.selection.count, 1);
      const [x, y] = await gapStart(command);
      const end = await bounds(command, "tile:1");
      await command("move", x, y);
      // The button is released whatever happens from the press on, so a failure here leaves no
      // button held on the shared display for the specs after this one.
      let released;
      try {
        await command("press", x, y);
        // Straight to the middle of tile 1, out of the 48-pixel edge zone at the gallery's top: a
        // rectangle dragged there would scroll on animation frames and the window would never rest.
        // A move starts the rectangle only once the press was held for 150 ms (DRAG_HOLD_DELAY), so
        // small moves around that point repeat until it shows, whatever the round trips take. Away
        // from the edges a held rectangle asks for no frames, so each move answers once idle.
        const midX = Math.round(end.x + end.width / 2);
        const midY = Math.round(end.y + end.height / 2);
        let drawn = (await command("move", String(midX), String(midY))).snapshot;
        for (let attempt = 1; !drawn.selection.rectangle && attempt <= 10; attempt += 1) {
          await new Promise((resolve) => setTimeout(resolve, 50));
          drawn = (await command("move", String(midX + (attempt % 2)), String(midY))).snapshot;
        }
        assert.ok(drawn.selection.rectangle, "a rectangle is drawn while the button is held");
        const escaped = (await command("keys", "Escape")).snapshot;
        assert.equal(escaped.selection.rectangle, null, "Escape ends the rectangle");
        assert.equal(escaped.selection.count, 0, "and clears the selection");
        released = (await command("release")).snapshot;
      } finally {
        if (!released) await command("release").catch(() => {});
      }
      assert.deepEqual(selectionOf(released), { mode: true, count: 0 });
    }
  },
  {
    name: "the first click after leaving selection mode opens a tile",
    async run(command) {
      assert.equal((await rectangleTo(command, 1)).selection.count, 2);
      const off = (await command("click", "@bulk-toggle")).snapshot;
      assert.deepEqual(selectionOf(off), { mode: false, count: 0 });
      const opened = (await command("click", "@tile:2")).snapshot;
      assert.deepEqual(opened.dialogs, ["lightbox"]);
      assert.equal(opened.lightbox?.fileName, "control-2.png");
      const closed = (await command("keys", "Escape")).snapshot;
      assert.deepEqual(closed.dialogs, []);
    }
  }
];
