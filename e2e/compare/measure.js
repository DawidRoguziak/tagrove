#!/usr/bin/env node
import fs from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { fingerprintTree, frameStats, memoryOfTree, parseFrameLog } from "./measure-support.js";

// The read-only tools of a measurement session (docs/development/testing.md, "Measuring both
// applications on a real library"). They read a directory listing, a frame log or /proc and
// print JSON; they start nothing and write nothing.
const help = `Usage: bun run measure <command>
  fingerprint <directory>        Files, bytes and a hash over path, size and modification time
                                 of every file below the directory (contents are not read)
  frames <frame log> [after] [upTo]
                                 Statistics of the GPUI frame log for the frames after
                                 <after> up to <upTo>, as two probes' "frames" name them
  memory <pid>                   Resident and proportional memory of a process and of every
                                 process it started`;

const whole = (text, name) => {
  if (!/^\d{1,15}$/.test(text ?? "")) throw new Error(`${name} must be a whole number\n${help}`);
  return Number(text);
};

export async function main([command, ...args]) {
  if (command === "fingerprint" && args.length === 1) return fingerprintTree(args[0]);
  if (command === "frames" && args.length >= 1 && args.length <= 3) {
    const frames = parseFrameLog(await fs.readFile(args[0], "utf8"));
    return frameStats(frames, {
      after: args[1] === undefined ? 0 : whole(args[1], "after"),
      upTo: args[2] === undefined ? Number.POSITIVE_INFINITY : whole(args[2], "upTo")
    });
  }
  if (command === "memory" && args.length === 1) return memoryOfTree(whole(args[0], "pid"));
  throw new Error(help);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  main(process.argv.slice(2)).then(
    (value) => console.log(JSON.stringify(value, null, 2)),
    (error) => {
      console.error(String(error.message ?? error));
      process.exitCode = 1;
    }
  );
}
