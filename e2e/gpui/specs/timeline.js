import assert from "node:assert/strict";
import { timelineSeedFiles } from "../seed.js";

// GAL-10 of the E2E coverage plan (docs/plans/e2e-coverage): the month timeline's keys land on
// the months of the files' real modification times. The `timeline` seed has 115 files in 30 UTC
// months of 2021 to 2023 and five without a date; the labels are computed here from the seed, and
// the application read the same times from the files it indexed.

const MONTH = new Intl.DateTimeFormat("en-US", { month: "long", year: "numeric", timeZone: "UTC" });
const NO_DATE = "No date";
// The seed's months, newest first, as the rail labels them; then the section without a date.
const datedMonths = [];
for (const file of timelineSeedFiles()) {
  if (file.month === 0) continue;
  const label = MONTH.format(new Date(Date.UTC(Math.floor(file.month / 100), (file.month % 100) - 1, 15)));
  if (datedMonths.at(-1)?.label !== label)
    datedMonths.push({ label, year: Math.floor(file.month / 100) });
}
const first = datedMonths[0];
const last = datedMonths.at(-1);
// PageDown from the newest month: the first listed month of the next older year.
const nextYear = datedMonths.find((month) => month.year < first.year);
const afterNextYear = datedMonths[datedMonths.indexOf(nextYear) + 1];

const timelineOf = (snapshot) => snapshot.gallery?.timeline;

export const name = "timeline";
export const tier = "core";
export const scenario = "gallery-timeline";
export const steps = [
  {
    name: "the rail spans every month and the undated section",
    async run(command) {
      const { snapshot } = await command("probe");
      assert.equal(snapshot.library.results, 120);
      const rail = timelineOf(snapshot);
      assert.equal(rail?.months, datedMonths.length + 1, JSON.stringify(rail));
      assert.equal(rail.focused, false);
      assert.equal(snapshot.gallery.scrollTop, 0);
    }
  },
  {
    name: "a click focuses the rail and moves the gallery",
    async run(command) {
      const clicked = (await command("click", "@timeline-rail")).snapshot;
      assert.equal(timelineOf(clicked).focused, true);
      assert.ok(clicked.gallery.scrollTop > 0, "the click jumped into the library");
      // Off the rail: the label then names the month of the focused rail, not of the pointer.
      const parked = (await command("move", "247", "460")).snapshot;
      assert.equal(timelineOf(parked).focused, true, "a pointer move leaves the focus alone");
      assert.ok(
        [...datedMonths.map((month) => month.label), NO_DATE].includes(timelineOf(parked).label),
        `the label names a seeded month: ${timelineOf(parked).label}`
      );
    }
  },
  {
    name: "End lands on the undated section at the end of the gallery",
    async run(command) {
      const { snapshot } = await command("keys", "End");
      assert.equal(timelineOf(snapshot).label, NO_DATE);
      assert.equal(snapshot.gallery.scrollTop, snapshot.gallery.maxScroll);
    }
  },
  {
    name: "ArrowUp from there lands on the oldest dated month",
    async run(command) {
      const { snapshot } = await command("keys", "ArrowUp");
      assert.equal(timelineOf(snapshot).label, last.label);
    }
  },
  {
    name: "Home lands on the newest month at the top",
    async run(command) {
      const { snapshot } = await command("keys", "Home");
      assert.equal(timelineOf(snapshot).label, first.label);
      assert.ok(snapshot.gallery.scrollTop <= 40, `the top of the gallery: ${snapshot.gallery.scrollTop}`);
    }
  },
  {
    name: "PageDown lands on the first month of the next older year",
    async run(command) {
      const { snapshot } = await command("keys", "PageDown");
      assert.equal(timelineOf(snapshot).label, nextYear.label);
      assert.ok(snapshot.gallery.scrollTop > 0);
    }
  },
  {
    name: "ArrowDown moves one month on and PageUp returns to the year's start",
    async run(command) {
      const down = (await command("keys", "ArrowDown")).snapshot;
      assert.equal(timelineOf(down).label, afterNextYear.label);
      const up = (await command("keys", "PageUp")).snapshot;
      assert.equal(timelineOf(up).label, nextYear.label);
    }
  }
];
