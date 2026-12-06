import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Mutation testing of the core and the client with cargo-mutants, only inside a bubblewrap
// sandbox under a systemd scope with resource limits (ADR 0073, docs/development/testing.md
// "Mutation testing", plan mutation-testing, removed, in git history).
//
// A mutant is deliberately broken code: a path guard that answers "yes", a cleanup that walks
// the wrong directory. The sandbox is what keeps that code away from real data: the process sees
// /usr and /etc read-only, the toolchain and the workspace read-only, nothing else of /home, no
// network, no session bus and no display. It may write only to src-gpui/target-mutants/, to a
// private /tmp in memory and to an empty HOME in memory. There is no option that runs
// cargo-mutants without it, and there is no --in-place.
//
//   node scripts/mutants.mjs sandbox-check     prove the sandbox (every run starts with it)
//   node scripts/mutants.mjs install           cargo-mutants into src-gpui/target-mutants/tools
//   node scripts/mutants.mjs run [options]     mutate what changed against main (default)
//     --all                 every mutant of the selected crates instead of the diff
//     --base <ref>          the diff's base: merge-base(<ref>, HEAD), default main
//     --crate core|client   only this crate (repeatable; default both)
//     --file <glob>         only files matching (repeatable; relative to src-gpui)
//     --jobs <n>            parallel builds of cargo-mutants (default 4)
//     --re <regex>          only mutants whose name (as --list shows it) matches (repeatable)
//     --shard <k/n>         only shard k of n (0-based), to split a long run
//     --list                list the mutants, run nothing

const currentFile = fileURLToPath(import.meta.url);
export const repoRoot = path.resolve(path.dirname(currentFile), "..");
export const workspace = path.join(repoRoot, "src-gpui");
export const scratch = path.join(workspace, "target-mutants");

export const CARGO_MUTANTS_VERSION = "27.1.0";
export const CRATES = { core: "media_tagger_core", client: "media_tagger_client" };
export const LIMITS = {
  memoryMax: "16G",
  tasksMax: 4096,
  cpuWeight: 20,
  ioWeight: 20,
  tmpBytes: 4 * 1024 ** 3,
  minFreeBytes: 50 * 1024 ** 3,
  maxScratchBytes: 80 * 1024 ** 3,
  buildJobs: 8
};
// Mount points inside the sandbox.
export const SANDBOX = {
  src: "/work/src",
  out: "/work/out",
  tools: "/work/out/tools",
  tmp: "/work/out/tmp",
  home: "/work/home",
  cargo: "/work/cargo",
  rustup: "/work/rustup"
};
// Files outside src-gpui that the crates' code and tests read through relative paths
// (include_str!("../../../../../LICENSE"), CARGO_MANIFEST_DIR/../../../e2e/gpui). cargo-mutants
// copies only the workspace into TMPDIR, so TMPDIR stands for the repository root: these entries
// are bound there read-only (run mode only). mutants.test.mjs fails when a crate reaches a
// repository path this list does not cover.
export const REPO_INPUTS = [
  "LICENSE",
  "PRIVACY.md",
  "package.json",
  "packaging/flatpak/publisher.json",
  "docs/design",
  "e2e/gpui"
];
const SYSTEM_DIRS = ["/bin", "/sbin", "/lib", "/lib64", "/lib32"];
const HIDDEN_IN_WORKSPACE = ["target", "target-e2e", "target-mutants", ".cargo"];

// What a host path is: "dir", "file", a symlink { link: target } or null when it is absent.
export function describePath(candidate) {
  try {
    const stat = fs.lstatSync(candidate);
    if (stat.isSymbolicLink()) return { link: fs.readlinkSync(candidate) };
    return stat.isDirectory() ? "dir" : "file";
  } catch {
    return null;
  }
}

// The toolchain channel of rust-toolchain.toml, so cargo inside the copy (which has no
// rust-toolchain.toml of its own) uses the same compiler.
export function toolchainChannel(text) {
  const match = /^\s*channel\s*=\s*"([^"]+)"/m.exec(text);
  if (!match) throw new Error("rust-toolchain.toml names no channel");
  return match[1];
}

export function hostPaths(env) {
  if (!env.HOME || !path.isAbsolute(env.HOME)) throw new Error("HOME must be an absolute path");
  return {
    home: env.HOME,
    cargoHome: env.CARGO_HOME || path.join(env.HOME, ".cargo"),
    rustupHome: env.RUSTUP_HOME || path.join(env.HOME, ".rustup")
  };
}

// The bwrap arguments. mode: "check" and "run" see the tools read-only and have no network;
// "install" may write the tools and reaches the network. Nothing is bound read-write except the
// scratch directory; the real HOME, the repository root and /run do not exist inside.
export function bwrapArgs({ mode, host, channel, env = {}, describe = describePath }) {
  if (!["check", "run", "install"].includes(mode)) throw new Error(`unknown sandbox mode ${mode}`);
  const args = [
    "--unshare-all",
    ...(mode === "install" ? ["--share-net"] : []),
    "--die-with-parent",
    "--new-session",
    "--cap-drop",
    "ALL",
    "--clearenv",
    "--ro-bind",
    "/usr",
    "/usr"
  ];
  for (const dir of SYSTEM_DIRS) {
    const kind = describe(dir);
    if (typeof kind?.link === "string") args.push("--symlink", kind.link, dir);
    else if (kind === "dir") args.push("--ro-bind", dir, dir);
  }
  args.push("--ro-bind", "/etc", "/etc");
  if (mode === "install") args.push(...resolverArgs(describe));
  args.push("--proc", "/proc", "--dev", "/dev");
  args.push("--size", String(LIMITS.tmpBytes), "--tmpfs", "/tmp");
  args.push("--dir", "/work");
  args.push("--size", String(LIMITS.tmpBytes), "--tmpfs", SANDBOX.home);
  args.push("--ro-bind", workspace, SANDBOX.src);
  for (const name of HIDDEN_IN_WORKSPACE) {
    if (describe(path.join(workspace, name)) === "dir") {
      args.push("--tmpfs", path.posix.join(SANDBOX.src, name));
    }
  }
  args.push("--bind", scratch, SANDBOX.out);
  if (mode !== "install") args.push("--ro-bind", path.join(scratch, "tools"), SANDBOX.tools);
  if (mode === "run") {
    for (const entry of REPO_INPUTS) {
      const source = path.join(repoRoot, entry);
      if (describe(source)) args.push("--ro-bind", source, path.posix.join(SANDBOX.tmp, entry));
    }
  }
  const cargoBound = describe(host.cargoHome) === "dir";
  const rustupBound = describe(host.rustupHome) === "dir";
  if (cargoBound) args.push("--ro-bind", host.cargoHome, SANDBOX.cargo);
  if (rustupBound) args.push("--ro-bind", host.rustupHome, SANDBOX.rustup);

  const vars = {
    PATH: [
      `${SANDBOX.tools}/bin`,
      ...(cargoBound ? [`${SANDBOX.cargo}/bin`] : []),
      "/usr/local/bin",
      "/usr/bin"
    ].join(":"),
    HOME: SANDBOX.home,
    XDG_DATA_HOME: `${SANDBOX.home}/.local/share`,
    XDG_CONFIG_HOME: `${SANDBOX.home}/.config`,
    XDG_CACHE_HOME: `${SANDBOX.home}/.cache`,
    XDG_STATE_HOME: `${SANDBOX.home}/.local/state`,
    XDG_RUNTIME_DIR: `${SANDBOX.home}/run`,
    TMPDIR: SANDBOX.tmp,
    LANG: "C.UTF-8",
    TERM: env.TERM || "dumb",
    CARGO_HOME: mode === "install" ? `${SANDBOX.out}/install-cargo-home` : SANDBOX.cargo,
    CARGO_BUILD_JOBS: String(LIMITS.buildJobs),
    ...(mode === "install" ? {} : { CARGO_NET_OFFLINE: "true", NEXTEST_PROFILE: "mutants" }),
    ...(rustupBound ? { RUSTUP_HOME: SANDBOX.rustup, RUSTUP_TOOLCHAIN: channel } : {})
  };
  for (const [name, value] of Object.entries(vars)) args.push("--setenv", name, value);
  args.push("--chdir", SANDBOX.src);
  return args;
}

// DNS for the install: /etc/resolv.conf is often a link into /run, which the sandbox lacks.
function resolverArgs(describe) {
  const kind = describe("/etc/resolv.conf");
  if (typeof kind?.link !== "string") return [];
  const target = path.resolve("/etc", kind.link);
  if (!target.startsWith("/run/")) return [];
  const dir = path.dirname(target);
  return describe(dir) === "dir" ? ["--ro-bind", dir, dir] : [];
}

// The systemd scope around the sandbox: out of memory ends this run, not the desktop (the
// in-memory /tmp and HOME count against MemoryMax), and the desktop keeps priority for CPU and I/O.
export function scopeArgs(unit) {
  return [
    "--user",
    "--scope",
    "--quiet",
    "--collect",
    "--unit",
    unit,
    "-p",
    `MemoryMax=${LIMITS.memoryMax}`,
    "-p",
    "MemorySwapMax=0",
    "-p",
    `TasksMax=${LIMITS.tasksMax}`,
    "-p",
    `CPUWeight=${LIMITS.cpuWeight}`,
    "-p",
    `IOWeight=${LIMITS.ioWeight}`,
    "--"
  ];
}

export function parseRunArgs(argv) {
  const options = {
    all: false,
    base: "main",
    crates: [],
    files: [],
    res: [],
    jobs: 4,
    list: false,
    shard: null
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const value = () => {
      const next = argv[++i];
      if (next === undefined || next.startsWith("--")) throw new Error(`${arg} needs a value`);
      return next;
    };
    if (arg === "--all") options.all = true;
    else if (arg === "--list") options.list = true;
    else if (arg === "--base") options.base = value();
    else if (arg === "--file") options.files.push(value());
    else if (arg === "--re") options.res.push(value());
    else if (arg === "--shard") {
      const shard = value();
      const match = /^(\d+)\/(\d+)$/.exec(shard);
      if (!match || Number(match[1]) >= Number(match[2])) {
        throw new Error("--shard takes k/n with 0 <= k < n");
      }
      options.shard = shard;
    } else if (arg === "--jobs") {
      const jobs = Number(value());
      if (!Number.isInteger(jobs) || jobs < 1 || jobs > 8) throw new Error("--jobs takes 1 to 8");
      options.jobs = jobs;
    } else if (arg === "--crate") {
      const name = value();
      if (!CRATES[name]) {
        throw new Error(
          "--crate takes core or client; the GPUI adapter is out of scope (ADR 0073)"
        );
      }
      options.crates.push(name);
    } else if (arg === "--in-place") {
      throw new Error("--in-place is refused: mutants never touch the working tree (ADR 0073)");
    } else {
      throw new Error(`unknown option ${arg}`);
    }
  }
  if (options.crates.length === 0) options.crates = Object.keys(CRATES);
  return options;
}

export function cargoMutantsArgs(options, diffFile) {
  const args = [
    "mutants",
    "--dir",
    SANDBOX.src,
    "--config",
    `${SANDBOX.src}/.config/mutants.toml`,
    "--output",
    `${SANDBOX.out}/run`,
    "--jobs",
    String(options.jobs)
  ];
  for (const name of options.crates) args.push("--package", CRATES[name]);
  for (const glob of options.files) args.push("--file", glob);
  for (const re of options.res) args.push("--re", re);
  if (options.shard) args.push("--shard", options.shard);
  if (diffFile) args.push("--in-diff", diffFile);
  if (options.list) args.push("--list");
  return args;
}

// The sandbox probe: every line is "ok <name>" or "FAIL <name>". It runs as sh inside the
// sandbox, with the real paths it must not see passed in.
export const PROBE_CHECKS = [
  "repo-hidden",
  "home-hidden",
  "profiles-hidden",
  "run-hidden",
  "workspace-read-only",
  "usr-read-only",
  "etc-read-only",
  "toolchain-read-only",
  "tools-read-only",
  "no-network",
  "own-pid-namespace",
  "no-session-bus",
  "no-display",
  "sandbox-home",
  "scratch-writable",
  "tmp-writable",
  "home-writable",
  "cargo-runs",
  "nextest-runs"
];

export const PROBE = `
check() { if eval "$2" >/dev/null 2>&1; then echo "ok $1"; else echo "FAIL $1"; fi; }
cannot_write() { ! ( : > "$1/.tagrove-probe" ) 2>/dev/null; }
can_write() { ( : > "$1/.tagrove-probe" ) && rm -f "$1/.tagrove-probe"; }
check repo-hidden '[ ! -e "$PROBE_REPO" ]'
check home-hidden '[ ! -e "$PROBE_HOME" ] && [ ! -e /home ]'
check profiles-hidden '[ ! -e "$PROBE_HOME/.local/share" ] && [ -z "$(ls -A "$XDG_DATA_HOME" 2>/dev/null)" ]'
check run-hidden '[ ! -e /run ] && [ ! -e /var ]'
check workspace-read-only 'cannot_write /work/src && cannot_write /work/src/crates'
check usr-read-only 'cannot_write /usr && cannot_write /usr/bin'
check etc-read-only 'cannot_write /etc'
check toolchain-read-only '{ [ ! -d /work/cargo ] || cannot_write /work/cargo; } && { [ ! -d /work/rustup ] || cannot_write /work/rustup; }'
check tools-read-only 'cannot_write /work/out/tools'
check no-network '[ "$(grep -c : /proc/net/dev)" = 1 ] && grep -q "lo:" /proc/net/dev'
check own-pid-namespace '[ "$(cat /proc/1/comm)" = bwrap ]'
check no-session-bus '[ -z "$DBUS_SESSION_BUS_ADDRESS" ] && [ -z "$SSH_AUTH_SOCK" ]'
check no-display '[ -z "$DISPLAY" ] && [ -z "$WAYLAND_DISPLAY" ] && [ ! -e /tmp/.X11-unix ]'
check sandbox-home '[ "$HOME" = /work/home ]'
check scratch-writable 'can_write /work/out && can_write "$TMPDIR"'
check tmp-writable 'can_write /tmp'
check home-writable 'can_write "$HOME"'
check cargo-runs 'cargo --version'
check nextest-runs 'cargo nextest --version'
`;

// The names that did not report "ok", in PROBE_CHECKS order.
export function probeFailures(output) {
  const ok = new Set(
    output
      .split("\n")
      .filter((line) => line.startsWith("ok "))
      .map((line) => line.slice(3).trim())
  );
  return PROBE_CHECKS.filter((name) => !ok.has(name));
}

// The exit code of this script for a finished child: its code, or 128 + the signal number.
export function exitCodeOf(result) {
  if (result.error) return 127;
  if (result.status !== null && result.status !== undefined) return result.status;
  const signals = { SIGHUP: 1, SIGINT: 2, SIGQUIT: 3, SIGKILL: 9, SIGTERM: 15 };
  return 128 + (signals[result.signal] ?? 0);
}

// ---------------------------------------------------------------------------------------------

function onPath(name) {
  for (const dir of (process.env.PATH ?? "").split(path.delimiter)) {
    if (!dir) continue;
    const candidate = path.join(dir, name);
    try {
      fs.accessSync(candidate, fs.constants.X_OK);
      return candidate;
    } catch {}
  }
  return null;
}

// One run at a time per checkout: the runs share src-gpui/target-mutants (copies, output, the
// mount points of REPO_INPUTS). The lock names its owner's PID; a lock whose owner is gone is
// stale and is taken over.
export function lockIsStale(text, isAlive) {
  const pid = Number.parseInt(text, 10);
  return !Number.isInteger(pid) || pid <= 0 || !isAlive(pid);
}

function processAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error.code === "EPERM";
  }
}

function acquireLock() {
  const lock = path.join(scratch, "active.lock");
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      fs.writeFileSync(lock, `${process.pid}\n`, { flag: "wx" });
      const release = () => {
        try {
          if (fs.readFileSync(lock, "utf8").trim() === String(process.pid)) fs.rmSync(lock);
        } catch {}
      };
      process.on("exit", release);
      return release;
    } catch (error) {
      if (error.code !== "EEXIST") throw error;
      const owner = fs.readFileSync(lock, "utf8");
      if (!lockIsStale(owner, processAlive)) {
        throw new Error(
          `another mutants run (PID ${owner.trim()}) holds ${path.relative(repoRoot, lock)}`
        );
      }
      fs.rmSync(lock, { force: true });
    }
  }
  throw new Error("cannot take the mutants lock");
}

// The survivors of missed.txt as records: "crates/x/src/a.rs:12:5: replace > with >= in f".
export function parseMissed(text) {
  return text
    .split("\n")
    .filter(Boolean)
    .map((line) => {
      const match = /^([^:]+):(\d+):(\d+): (.*)$/.exec(line);
      if (!match) return { path: null, line: null, column: null, mutation: line };
      return {
        path: `src-gpui/${match[1]}`,
        line: Number(match[2]),
        column: Number(match[3]),
        mutation: match[4]
      };
    });
}

function prepareScratch() {
  for (const dir of [scratch, path.join(scratch, "tools"), path.join(scratch, "tmp")]) {
    fs.mkdirSync(dir, { recursive: true });
  }
}

function preflight() {
  const missing = ["bwrap", "systemd-run", "systemctl"].filter((name) => !onPath(name));
  if (missing.length) {
    throw new Error(`missing ${missing.join(", ")}: mutants never run without the sandbox`);
  }
  prepareScratch();
  const free = freeBytes();
  if (free < LIMITS.minFreeBytes) {
    throw new Error(`only ${gib(free)} GiB free on the scratch file system (need 50 GiB)`);
  }
}

function freeBytes() {
  const stats = fs.statfsSync(scratch);
  return stats.bavail * stats.bsize;
}

function scratchBytes() {
  const result = spawnSync("du", ["-sb", scratch], { encoding: "utf8" });
  return Number.parseInt(result.stdout, 10) || 0;
}

const gib = (bytes) => (bytes / 1024 ** 3).toFixed(1);

function sandboxCommand(mode, command) {
  const host = hostPaths(process.env);
  const channel = toolchainChannel(
    fs.readFileSync(path.join(repoRoot, "rust-toolchain.toml"), "utf8")
  );
  const unit = `tagrove-mutants-${mode}-${process.pid}`;
  const args = [
    ...scopeArgs(unit),
    "bwrap",
    ...bwrapArgs({ mode, host, channel, env: process.env })
  ];
  return { unit, host, args: [...args, ...command] };
}

function sandboxCheck() {
  preflight();
  const { args } = sandboxCommand("check", [
    "/usr/bin/env",
    `PROBE_REPO=${repoRoot}`,
    `PROBE_HOME=${hostPaths(process.env).home}`,
    "/bin/sh",
    "-c",
    PROBE
  ]);
  const result = spawnSync("systemd-run", args, { encoding: "utf8" });
  const output = (result.stdout ?? "") + (result.stderr ?? "");
  const failures = probeFailures(output);
  process.stdout.write(output);
  if (result.status !== 0 || failures.length) {
    throw new Error(`the sandbox check failed: ${failures.join(", ") || `exit ${result.status}`}`);
  }
  console.log(`mutants: the sandbox holds (${PROBE_CHECKS.length} checks)`);
}

function runInSandbox(mode, command, { watch = false } = {}) {
  const { unit, args } = sandboxCommand(mode, command);
  return new Promise((resolve) => {
    const child = spawn("systemd-run", args, { stdio: "inherit" });
    let stopped = null;
    const stop = (reason) => {
      if (stopped) return;
      stopped = reason;
      console.error(`mutants: stopping: ${reason}`);
      spawnSync("systemctl", ["--user", "stop", `${unit}.scope`]);
      child.kill("SIGTERM");
    };
    const timer = watch
      ? setInterval(() => {
          if (freeBytes() < LIMITS.minFreeBytes) stop("less than 50 GiB free on the disk");
          else if (scratchBytes() > LIMITS.maxScratchBytes) stop("target-mutants passed 80 GiB");
        }, 30_000)
      : null;
    const interrupt = () => stop("interrupted");
    process.on("SIGINT", interrupt);
    process.on("SIGTERM", interrupt);
    child.on("exit", (status, signal) => {
      if (timer) clearInterval(timer);
      process.off("SIGINT", interrupt);
      process.off("SIGTERM", interrupt);
      resolve(stopped ? 75 : exitCodeOf({ status, signal }));
    });
    child.on("error", () => resolve(127));
  });
}

async function install() {
  preflight();
  acquireLock();
  const code = await runInSandbox("install", [
    "cargo",
    "install",
    "--locked",
    "cargo-mutants",
    "--version",
    CARGO_MUTANTS_VERSION,
    "--root",
    SANDBOX.tools
  ]);
  if (code === 0)
    console.log(
      `mutants: cargo-mutants ${CARGO_MUTANTS_VERSION} in ${path.join(scratch, "tools/bin")}`
    );
  return code;
}

function git(args) {
  const result = spawnSync("git", args, {
    cwd: repoRoot,
    encoding: "utf8",
    maxBuffer: 256 * 1024 ** 2
  });
  if (result.status !== 0 && !(args[0] === "diff" && result.status === 1)) {
    throw new Error(`git ${args.join(" ")}: ${result.stderr.trim()}`);
  }
  return result.stdout;
}

// The diff of the Rust sources of the selected crates against merge-base(base, HEAD), with the
// paths relative to src-gpui, plus untracked new files, written into the scratch directory.
function writeDiff(options) {
  const base = git(["merge-base", options.base, "HEAD"]).trim();
  const roots = options.crates.map((name) => `src-gpui/crates/${CRATES[name]}/src`);
  let diff = git(["diff", "--relative=src-gpui", base, "--", ...roots]);
  const untracked = git(["ls-files", "--others", "--exclude-standard", "--", ...roots])
    .split("\n")
    .filter((file) => file.endsWith(".rs"));
  for (const file of untracked) {
    const relative = path.relative("src-gpui", file);
    const result = spawnSync("git", ["diff", "--no-index", "--", "/dev/null", relative], {
      cwd: workspace,
      encoding: "utf8"
    });
    diff += result.stdout;
  }
  const dir = path.join(scratch, "run-input");
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "diff.patch"), diff);
  return { base, empty: diff.trim() === "", file: `${SANDBOX.out}/run-input/diff.patch` };
}

function summary(options, base, code) {
  const out = path.join(scratch, "run", "mutants.out");
  const read = (name) => {
    try {
      return fs.readFileSync(path.join(out, name), "utf8");
    } catch {
      return "";
    }
  };
  const lines = (name) => read(name).split("\n").filter(Boolean).length;
  const record = {
    exit_code: code,
    mode: options.all ? "all" : "diff",
    base,
    crates: options.crates.map((name) => CRATES[name]),
    files: options.files,
    caught: lines("caught.txt"),
    missed: lines("missed.txt"),
    timeout: lines("timeout.txt"),
    unviable: lines("unviable.txt"),
    survivors: parseMissed(read("missed.txt")),
    output: path.relative(repoRoot, out)
  };
  writeSummary(record);
  console.log(
    `mutants: caught ${record.caught}, missed ${record.missed}, timeout ${record.timeout}, unviable ${record.unviable}`
  );
  if (record.missed) {
    console.log(`mutants: survivors (no test noticed them), ${record.output}/missed.txt:`);
    process.stdout.write(read("missed.txt"));
  }
}

// src-gpui/target-mutants/run/summary.json: what /review-changes --mutants and /deep-review read.
function writeSummary(record) {
  fs.mkdirSync(path.join(scratch, "run"), { recursive: true });
  fs.writeFileSync(
    path.join(scratch, "run", "summary.json"),
    `${JSON.stringify(record, null, 2)}\n`
  );
}

async function run(argv) {
  const options = parseRunArgs(argv);
  preflight();
  acquireLock();
  sandboxCheck();
  if (!fs.existsSync(path.join(scratch, "tools/bin/cargo-mutants"))) {
    throw new Error("cargo-mutants is not installed: bun run mutants:install");
  }
  let diffFile = null;
  let base = null;
  fs.rmSync(path.join(scratch, "run", "summary.json"), { force: true });
  if (!options.all) {
    const diff = writeDiff(options);
    base = diff.base;
    if (diff.empty) {
      writeSummary({
        exit_code: 0,
        mode: "diff",
        base,
        crates: options.crates.map((name) => CRATES[name]),
        files: options.files,
        caught: 0,
        missed: 0,
        timeout: 0,
        unviable: 0,
        survivors: [],
        output: null
      });
      console.log(
        `mutants: no Rust change of ${options.crates.join(", ")} against ${options.base}`
      );
      return 0;
    }
    console.log(`mutants: the diff against ${options.base} (${diff.base.slice(0, 10)})`);
    diffFile = diff.file;
  }
  fs.rmSync(path.join(scratch, "tmp"), { recursive: true, force: true });
  fs.mkdirSync(path.join(scratch, "tmp"), { recursive: true });
  // mold as in cargo xtask's cargo_dev.rs (ADR 0065), when the sandbox sees it (only /usr is there).
  const mold = process.env.TAGROVE_LINKER !== "default" && onPath("mold");
  const cargo = mold?.startsWith("/usr/") ? [mold, "-run", "cargo"] : ["cargo"];
  const code = await runInSandbox("run", [...cargo, ...cargoMutantsArgs(options, diffFile)], {
    watch: true
  });
  if (!options.list) summary(options, base, code);
  return code;
}

if (process.argv[1] && path.resolve(process.argv[1]) === currentFile) {
  const [command, ...rest] = process.argv.slice(2);
  const commands = {
    "sandbox-check": async () => {
      sandboxCheck();
      return 0;
    },
    install: () => install(),
    run: () => run(rest)
  };
  if (!commands[command] || (command !== "run" && rest.length)) {
    console.error("usage: node scripts/mutants.mjs sandbox-check | install | run [options]");
    process.exit(64);
  }
  commands[command]().then(
    (code) => process.exit(code),
    (error) => {
      console.error(`mutants: ${error.message}`);
      process.exit(1);
    }
  );
}
