import assert from "node:assert/strict";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { main } from "./measure.js";
import {
  descendants,
  fingerprintOf,
  fingerprintTree,
  frameStats,
  memoryOfTree,
  parseFrameLog,
  parseParent,
  parseProcStatus,
  parsePss,
  percentile
} from "./measure-support.js";

async function tree(t) {
  const root = await fs.mkdtemp(path.join(await fs.realpath(os.tmpdir()), "media-tagger-measure-test-"));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  await fs.mkdir(path.join(root, "a", "b"), { recursive: true });
  await fs.writeFile(path.join(root, "a", "one.png"), "1234");
  await fs.writeFile(path.join(root, "a", "b", "two.png"), "56");
  for (const file of ["a/one.png", "a/b/two.png"])
    await fs.utimes(path.join(root, file), new Date(1_600_000_000_000), new Date(1_600_000_000_000));
  return root;
}

test("a fingerprint counts files and bytes and does not depend on the listing order", async (t) => {
  const root = await tree(t);

  const first = await fingerprintTree(root);

  assert.equal(first.files, 2);
  assert.equal(first.bytes, "6");
  assert.match(first.sha256, /^[0-9a-f]{64}$/);
  assert.deepEqual(await fingerprintTree(root), first);
  const entries = [
    { relative: "a/one.png", size: 4n, mtimeNs: 1_600_000_000_000_000_000n },
    { relative: "a/b/two.png", size: 2n, mtimeNs: 1_600_000_000_000_000_000n }
  ];
  assert.deepEqual(fingerprintOf(entries), first);
  assert.deepEqual(fingerprintOf([...entries].reverse()), first);
});

test("a changed size, time or name and an added or removed file change the fingerprint", async (t) => {
  const root = await tree(t);
  const before = await fingerprintTree(root);
  const changed = async (change, undo) => {
    await change();
    const after = await fingerprintTree(root);
    assert.notEqual(after.sha256, before.sha256);
    await undo();
    assert.deepEqual(await fingerprintTree(root), before);
  };
  const one = path.join(root, "a", "one.png");
  const then = new Date(1_600_000_000_000);

  // Same size, later time: a rewrite in place.
  await changed(
    () => fs.utimes(one, then, new Date(1_600_000_001_000)),
    () => fs.utimes(one, then, then)
  );
  await changed(
    () => fs.rename(one, path.join(root, "a", "uno.png")),
    () => fs.rename(path.join(root, "a", "uno.png"), one)
  );
  await changed(
    () => fs.writeFile(path.join(root, "new.png"), ""),
    () => fs.rm(path.join(root, "new.png"))
  );
  await changed(
    async () => {
      await fs.writeFile(one, "12345");
      await fs.utimes(one, then, then);
    },
    async () => {
      await fs.writeFile(one, "1234");
      await fs.utimes(one, then, then);
    }
  );
});

test("a symbolic link is listed as a link and not followed", async (t) => {
  const root = await tree(t);
  const before = await fingerprintTree(root);
  await fs.symlink(path.join(root, "a"), path.join(root, "again"));

  const after = await fingerprintTree(root);

  assert.equal(after.files, before.files + 1);
});

test("the frame log is read line by line and a cut last line is dropped", () => {
  assert.deepEqual(parseFrameLog("1 1000 250\n2 17600 300\n"), [
    { frame: 1, startUs: 1000, tookUs: 250 },
    { frame: 2, startUs: 17600, tookUs: 300 }
  ]);
  assert.deepEqual(parseFrameLog(""), []);
  assert.equal(parseFrameLog("1 1000 250\n2 176").length, 1);
  assert.throws(() => parseFrameLog("1 1000 250\nframe two\n3 1 1\n"), /Line 2 of the frame log/);
  assert.throws(() => parseFrameLog("1 1000\n"), /Line 1 of the frame log/);
});

test("a percentile is the nearest rank", () => {
  const values = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
  assert.equal(percentile(values, 50), 5);
  assert.equal(percentile(values, 95), 10);
  assert.equal(percentile(values, 0), 1);
  assert.equal(percentile([7], 99), 7);
  assert.equal(percentile([], 50), null);
});

test("frame statistics cover the frames between two probes", () => {
  const frames = [
    { frame: 1, startUs: 0, tookUs: 40_000 },
    { frame: 2, startUs: 100_000, tookUs: 2_000 },
    { frame: 3, startUs: 116_000, tookUs: 4_000 },
    { frame: 4, startUs: 132_000, tookUs: 20_000 },
    { frame: 5, startUs: 500_000, tookUs: 1_000 }
  ];

  assert.deepEqual(frameStats(frames, { after: 1, upTo: 4 }), {
    frames: 3,
    spanMs: 52,
    tookMs: { mean: 8.67, p50: 4, p95: 20, p99: 20, max: 20 },
    over: 1,
    intervalMs: { mean: 16, p50: 16, p95: 16, p99: 16, max: 16 }
  });
  assert.equal(frameStats(frames).frames, 5);
  assert.deepEqual(frameStats(frames, { after: 5 }), {
    frames: 0,
    spanMs: 0,
    tookMs: { mean: null, p50: null, p95: null, p99: null, max: null },
    over: 0,
    intervalMs: { mean: null, p50: null, p95: null, p99: null, max: null }
  });
});

test("the resident figures and the parent of a process are read from its proc files", () => {
  const status = parseProcStatus(
    "Name:\tmedia_tagger_gpui\nUmask:\t0022\nVmHWM:\t  412345 kB\nVmRSS:\t  398765 kB\nRssAnon:\t  300000 kB\nRssFile:\t   90000 kB\nRssShmem:\t    8765 kB\nVmSwap:\t       0 kB\nThreads:\t40\n"
  );
  assert.deepEqual(status, {
    name: "media_tagger_gpui",
    VmHWM: 412345,
    VmRSS: 398765,
    RssAnon: 300000,
    RssFile: 90000,
    RssShmem: 8765,
    VmSwap: 0
  });
  assert.equal(parsePss("Rss:  10 kB\nPss:                1234 kB\nPss_Dirty: 5 kB\n"), 1234);
  assert.equal(parsePss("Rss: 10 kB\n"), null);
  assert.equal(parseParent("4242 (Web Content) x) S 4100 4242 4242 0 -1"), 4100);
  assert.equal(parseParent("1 (init) S 0 1 1"), 0);
});

test("the memory of a process counts the processes it started and no others", async (t) => {
  const proc = await fs.mkdtemp(path.join(await fs.realpath(os.tmpdir()), "media-tagger-measure-proc-"));
  t.after(() => fs.rm(proc, { recursive: true, force: true }));
  const add = async (pid, parent, name, rss, pss) => {
    await fs.mkdir(path.join(proc, String(pid)));
    await fs.writeFile(path.join(proc, String(pid), "stat"), `${pid} (${name}) S ${parent} 1 1`);
    await fs.writeFile(path.join(proc, String(pid), "status"), `Name:\t${name}\nVmRSS:\t${rss} kB\n`);
    if (pss !== null) await fs.writeFile(path.join(proc, String(pid), "smaps_rollup"), `Pss:\t${pss} kB\n`);
  };
  await add(10, 1, "media_tagger", 200, 150);
  await add(11, 10, "WebKitWebProcess", 500, 400);
  await add(12, 11, "helper", 30, null);
  await add(20, 1, "other", 9000, 9000);
  await fs.mkdir(path.join(proc, "self"));

  const memory = await memoryOfTree(10, { procRoot: proc });

  assert.deepEqual(
    memory.processes.map(({ pid, name, VmRSS, Pss }) => [pid, name, VmRSS, Pss]),
    [
      [10, "media_tagger", 200, 150],
      [11, "WebKitWebProcess", 500, 400],
      [12, "helper", 30, null]
    ]
  );
  assert.equal(memory.totalRssKb, 730);
  assert.equal(memory.totalPssKb, 550);
  assert.deepEqual(descendants(new Map([[2, 1], [3, 2], [4, 1]]), 2), [2, 3]);
});

test("the command line reads a fingerprint and frame statistics and refuses anything else", async (t) => {
  const root = await tree(t);
  const log = path.join(root, "frames.log");
  await fs.writeFile(log, "1 0 1000\n2 16000 3000\n3 32000 2000\n");

  assert.equal((await main(["frames", log, "1", "3"])).frames, 2);
  assert.equal((await main(["frames", log])).frames, 3);
  assert.equal((await main(["fingerprint", path.join(root, "a")])).files, 2);
  for (const args of [[], ["frames"], ["frames", log, "one"], ["memory"], ["memory", "self"], ["scan", root]])
    await assert.rejects(() => main(args), /Usage: bun run measure|must be a whole number/, args.join(" "));
});
