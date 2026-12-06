// The statistics of the GPUI frame log, for `specs/scale.js` (docs/development/testing.md,
// "Measurements on a real library"). The tools of a measurement session (`fingerprint`,
// `frames`, `memory`) are `cargo xtask measure` since stage 4 of the plan
// docs/plans/tooling-in-rust/README.md; this file keeps only what the JavaScript spec of the
// scale tier still imports and goes with it (stage 6b).

// ---- The GPUI frame log -----------------------------------------------------------------------

// A line is "<frame> <start in µs of the Unix time> <µs the UI thread took>"
// (media_tagger_client::probe::frame_log_line). A last line that was cut while the
// application was still writing is dropped; any other malformed line is an error.
export function parseFrameLog(text) {
  const lines = text.split("\n");
  const complete = text.endsWith("\n");
  const frames = [];
  lines.forEach((line, index) => {
    if (line === "") return;
    const match = /^(\d+) (\d+) (\d+)$/.exec(line);
    if (!match) {
      if (index === lines.length - 1 && !complete) return;
      throw new Error(`Line ${index + 1} of the frame log is not a frame: ${JSON.stringify(line)}`);
    }
    frames.push({ frame: Number(match[1]), startUs: Number(match[2]), tookUs: Number(match[3]) });
  });
  return frames;
}

// The nearest-rank percentile of numbers sorted upwards.
export function percentile(sorted, share) {
  if (sorted.length === 0) return null;
  const rank = Math.ceil((share / 100) * sorted.length);
  return sorted[Math.min(sorted.length, Math.max(1, rank)) - 1];
}

const round = (value, digits = 2) => (value === null ? null : Number(value.toFixed(digits)));

function spread(values) {
  const sorted = [...values].sort((a, b) => a - b);
  if (sorted.length === 0) return { mean: null, p50: null, p95: null, p99: null, max: null };
  return {
    mean: round(sorted.reduce((sum, value) => sum + value, 0) / sorted.length),
    p50: round(percentile(sorted, 50)),
    p95: round(percentile(sorted, 95)),
    p99: round(percentile(sorted, 99)),
    max: round(sorted[sorted.length - 1])
  };
}

// The frames after `after` up to and with `upTo`, as two snapshots' `frames` name them: how
// many, how long the UI thread took for each (ms) and how far their starts lie apart (ms).
// `overMs` counts the frames that took longer than one refresh of a 60 Hz display.
export function frameStats(frames, { after = 0, upTo = Number.POSITIVE_INFINITY, overMs = 16.7 } = {}) {
  const chosen = frames.filter(({ frame }) => frame > after && frame <= upTo);
  const took = chosen.map(({ tookUs }) => tookUs / 1000);
  const intervals = chosen.slice(1).map((frame, index) => (frame.startUs - chosen[index].startUs) / 1000);
  const spanMs = chosen.length
    ? (chosen[chosen.length - 1].startUs + chosen[chosen.length - 1].tookUs - chosen[0].startUs) / 1000
    : 0;
  return {
    frames: chosen.length,
    spanMs: round(spanMs, 1),
    tookMs: spread(took),
    over: took.filter((value) => value > overMs).length,
    intervalMs: spread(intervals)
  };
}
