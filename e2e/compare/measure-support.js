import { createHash } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";

// Helpers of a measurement session of the real windows (docs/development/testing.md,
// "Measuring both applications on a real library"): the fingerprint that shows a media
// directory was not changed, the statistics of the GPUI frame log, and the memory of a
// process with its children. Nothing here starts or drives an application.

// ---- Fingerprint of a directory tree ----------------------------------------------------------

// One line a file: its path below the root, its size in bytes and its modification time in
// nanoseconds. A symbolic link is listed as a link and never followed.
export function fingerprintLine({ relative, size, mtimeNs, link = false }) {
  return `${link ? "l" : "f"}\t${relative}\t${size}\t${mtimeNs}`;
}

// Files, bytes and one hash over the sorted lines: a file that was added, removed, renamed,
// resized or rewritten changes it. Contents are not read.
export function fingerprintOf(entries) {
  const lines = entries.map(fingerprintLine).sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  const hash = createHash("sha256");
  for (const line of lines) hash.update(`${line}\n`);
  return {
    files: entries.length,
    bytes: entries.reduce((sum, entry) => sum + BigInt(entry.size), 0n).toString(),
    sha256: hash.digest("hex")
  };
}

export async function listTree(root) {
  const base = await fs.realpath(root);
  const entries = [];
  const pending = [base];
  while (pending.length) {
    const directory = pending.pop();
    for (const entry of await fs.readdir(directory, { withFileTypes: true })) {
      const full = path.join(directory, entry.name);
      if (entry.isDirectory()) {
        pending.push(full);
        continue;
      }
      const stat = await fs.lstat(full, { bigint: true });
      entries.push({
        relative: path.relative(base, full),
        size: stat.size,
        mtimeNs: stat.mtimeNs,
        link: entry.isSymbolicLink()
      });
    }
  }
  return entries;
}

export const fingerprintTree = async (root) => fingerprintOf(await listTree(root));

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

// ---- Memory of a process and its children -----------------------------------------------------

const KB_FIELDS = ["VmRSS", "VmHWM", "RssAnon", "RssFile", "RssShmem", "VmSwap"];

// /proc/<pid>/status: the name and the resident figures in kB.
export function parseProcStatus(text) {
  const status = { name: null };
  for (const line of text.split("\n")) {
    const match = /^(\w+):\s+(.*)$/.exec(line);
    if (!match) continue;
    if (match[1] === "Name") status.name = match[2].trim();
    else if (KB_FIELDS.includes(match[1])) status[match[1]] = Number.parseInt(match[2], 10);
  }
  return status;
}

// /proc/<pid>/smaps_rollup: the proportional set size in kB, where shared pages count by their
// share; null when the file has no such line.
export function parsePss(text) {
  const match = /^Pss:\s+(\d+) kB$/m.exec(text);
  return match ? Number(match[1]) : null;
}

// The parent of a process from /proc/<pid>/stat, whose second field may hold spaces and
// brackets.
export function parseParent(stat) {
  const rest = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
  const parent = Number(rest[1]);
  return Number.isInteger(parent) ? parent : null;
}

// `root` and every process below it, parents first.
export function descendants(parents, root) {
  const found = [];
  const pending = [root];
  while (pending.length) {
    const pid = pending.shift();
    found.push(pid);
    for (const [child, parent] of parents) if (parent === pid) pending.push(child);
  }
  return found;
}

// The resident memory of `pid` and of every process it started, read from `procRoot`.
export async function memoryOfTree(pid, { procRoot = "/proc" } = {}) {
  const parents = new Map();
  for (const name of await fs.readdir(procRoot)) {
    if (!/^\d+$/.test(name)) continue;
    try {
      parents.set(Number(name), parseParent(await fs.readFile(path.join(procRoot, name, "stat"), "utf8")));
    } catch {
      // The process ended while the table was read.
    }
  }
  const processes = [];
  for (const member of descendants(parents, pid)) {
    try {
      const status = parseProcStatus(await fs.readFile(path.join(procRoot, String(member), "status"), "utf8"));
      const pss = await fs
        .readFile(path.join(procRoot, String(member), "smaps_rollup"), "utf8")
        .then(parsePss, () => null);
      processes.push({ pid: member, ...status, Pss: pss });
    } catch {
      // Gone in the meantime.
    }
  }
  const sum = (field) => processes.reduce((total, process) => total + (process[field] ?? 0), 0);
  return { processes, totalRssKb: sum("VmRSS"), totalPssKb: sum("Pss") };
}
