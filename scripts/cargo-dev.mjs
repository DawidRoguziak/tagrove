import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Runs cargo for the development commands of package.json (test:*, rust:check, gpui:dev),
// linking with mold when it is installed: `mold -run cargo <args>`. mold links the large test
// binaries with about half the CPU and less memory than the default rust-lld, at the same wall
// time (ADR 0065, docs/development/testing.md "Build cost"). TAGROVE_LINKER=default turns it off.
//
// It changes no Cargo configuration and no fingerprint: the one .cargo/config.toml holds only
// the cargo xtask alias (ADR 0082), so a build with and without mold shares one target directory. build:release, gpui:build:e2e and
// the packages never go through this script and always link with the toolchain's default.

const currentFile = fileURLToPath(import.meta.url);

// The first executable file called `name` in the directories of `pathValue`, or null.
export function findOnPath(name, pathValue, isExecutable = executableFile) {
  for (const directory of (pathValue ?? "").split(path.delimiter)) {
    if (directory === "") continue;
    const candidate = path.join(directory, name);
    if (isExecutable(candidate)) return candidate;
  }
  return null;
}

function executableFile(candidate) {
  try {
    fs.accessSync(candidate, fs.constants.X_OK);
    return fs.statSync(candidate).isFile();
  } catch {
    return false;
  }
}

// The command to run for `cargo <args>`: mold wraps cargo when `which("mold")` finds it and
// TAGROVE_LINKER is not "default"; otherwise plain cargo with the same arguments.
export function cargoCommand(args, env, which) {
  if (env.TAGROVE_LINKER !== "default") {
    const mold = which("mold");
    if (mold) return { command: mold, args: ["-run", "cargo", ...args], linker: "mold" };
  }
  return { command: "cargo", args: [...args], linker: "default" };
}

// The exit code of this script for a finished child: its code, or 128 + the signal number.
export function exitCodeOf(result) {
  if (result.error) return 127;
  if (result.status !== null) return result.status;
  const signals = { SIGHUP: 1, SIGINT: 2, SIGQUIT: 3, SIGKILL: 9, SIGTERM: 15 };
  return 128 + (signals[result.signal] ?? 0);
}

if (process.argv[1] && path.resolve(process.argv[1]) === currentFile) {
  const { command, args } = cargoCommand(process.argv.slice(2), process.env, (name) =>
    findOnPath(name, process.env.PATH)
  );
  const result = spawnSync(command, args, { stdio: "inherit" });
  if (result.error) console.error(`cargo-dev: cannot run ${command}: ${result.error.message}`);
  process.exit(exitCodeOf(result));
}
