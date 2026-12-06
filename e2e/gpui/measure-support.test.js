import assert from "node:assert/strict";
import { test } from "node:test";
import { frameStats, parseFrameLog, percentile } from "./measure-support.js";

// The frame statistics only; the fingerprint, the memory and the command line are tested in
// src-gpui/xtask/src/measure/tests.rs.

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
