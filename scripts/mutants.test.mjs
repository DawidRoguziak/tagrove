import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import {
  bwrapArgs,
  CRATES,
  cargoMutantsArgs,
  exitCodeOf,
  hostPaths,
  LIMITS,
  lockIsStale,
  PROBE,
  PROBE_CHECKS,
  parseMissed,
  parseRunArgs,
  probeFailures,
  REPO_INPUTS,
  repoRoot,
  SANDBOX,
  scopeArgs,
  scratch,
  toolchainChannel,
  workspace
} from "./mutants.mjs";

const host = {
  home: "/srv/someone",
  cargoHome: "/srv/someone/.cargo",
  rustupHome: "/srv/someone/.rustup"
};
const merged = {
  "/bin": { link: "usr/bin" },
  "/sbin": { link: "usr/bin" },
  "/lib": { link: "usr/lib" },
  "/lib64": { link: "usr/lib" },
  [host.cargoHome]: "dir",
  [host.rustupHome]: "dir",
  [path.join(workspace, "target")]: "dir",
  [path.join(workspace, "target-mutants")]: "dir",
  "/etc/resolv.conf": { link: "../run/systemd/resolve/stub-resolv.conf" },
  "/run/systemd/resolve": "dir"
};
const describe = (candidate) => merged[candidate] ?? null;
const argsOf = (mode, extra = {}) =>
  bwrapArgs({ mode, host, channel: "1.98.0", env: { DISPLAY: ":0" }, describe, ...extra });

// Every (source, destination) pair of a bind flag.
function binds(args, flag) {
  const pairs = [];
  args.forEach((arg, i) => {
    if (arg === flag) pairs.push([args[i + 1], args[i + 2]]);
  });
  return pairs;
}
const envOf = (args) => Object.fromEntries(binds(args, "--setenv"));

for (const mode of ["check", "run", "install"]) {
  test(`${mode}: the only read-write bind is the scratch directory`, () => {
    const args = argsOf(mode);
    assert.deepEqual(binds(args, "--bind"), [[scratch, SANDBOX.out]]);
    assert.ok(!args.includes("--bind-try") && !args.includes("--dev-bind"));
    for (const [source] of binds(args, "--ro-bind")) {
      assert.notEqual(source, host.home, "the real HOME is never bound");
      assert.notEqual(source, repoRoot, "the repository root is never bound");
      assert.ok(source !== "/" && source !== "/home" && source !== "/run", source);
    }
  });

  test(`${mode}: namespaces, session and capabilities are cut off`, () => {
    const args = argsOf(mode);
    for (const flag of ["--unshare-all", "--die-with-parent", "--new-session", "--clearenv"]) {
      assert.ok(args.includes(flag), flag);
    }
    assert.deepEqual(args.slice(args.indexOf("--cap-drop"), args.indexOf("--cap-drop") + 2), [
      "--cap-drop",
      "ALL"
    ]);
    assert.equal(args.includes("--share-net"), mode === "install");
  });

  test(`${mode}: the environment points at the sandbox and carries no session`, () => {
    const env = envOf(argsOf(mode));
    assert.equal(env.HOME, SANDBOX.home);
    for (const name of ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"]) {
      assert.ok(env[name].startsWith(`${SANDBOX.home}/`), name);
    }
    assert.ok(env.TMPDIR.startsWith(`${SANDBOX.out}/`));
    for (const name of [
      "DISPLAY",
      "WAYLAND_DISPLAY",
      "DBUS_SESSION_BUS_ADDRESS",
      "SSH_AUTH_SOCK"
    ]) {
      assert.equal(env[name], undefined, name);
    }
    assert.equal(env.RUSTUP_TOOLCHAIN, "1.98.0");
  });
}

test("check and run see the tools read-only and stay offline; install writes its own CARGO_HOME", () => {
  for (const mode of ["check", "run"]) {
    const args = argsOf(mode);
    assert.ok(
      binds(args, "--ro-bind").some(
        ([s, d]) => s === path.join(scratch, "tools") && d === SANDBOX.tools
      )
    );
    assert.equal(envOf(args).CARGO_NET_OFFLINE, "true");
    assert.equal(envOf(args).CARGO_HOME, SANDBOX.cargo);
    assert.equal(envOf(args).NEXTEST_PROFILE, "mutants");
  }
  const install = argsOf("install");
  assert.ok(!binds(install, "--ro-bind").some(([, d]) => d === SANDBOX.tools));
  assert.ok(envOf(install).CARGO_HOME.startsWith(`${SANDBOX.out}/`));
  assert.ok(
    binds(install, "--ro-bind").some(([s]) => s === "/run/systemd/resolve"),
    "DNS"
  );
  assert.ok(!binds(argsOf("run"), "--ro-bind").some(([s]) => s.startsWith("/run")));
});

test("the toolchain and the workspace are bound read-only; build outputs inside are hidden", () => {
  const args = argsOf("run");
  const ro = binds(args, "--ro-bind");
  assert.ok(ro.some(([s, d]) => s === workspace && d === SANDBOX.src));
  assert.ok(ro.some(([s, d]) => s === host.cargoHome && d === SANDBOX.cargo));
  assert.ok(ro.some(([s, d]) => s === host.rustupHome && d === SANDBOX.rustup));
  const tmpfs = args.flatMap((arg, i) => (arg === "--tmpfs" ? [args[i + 1]] : []));
  assert.ok(tmpfs.includes(`${SANDBOX.src}/target`));
  assert.ok(
    tmpfs.includes(`${SANDBOX.src}/target-mutants`),
    "the scratch is not copied into itself"
  );
  assert.ok(!tmpfs.includes(`${SANDBOX.src}/target-e2e`), "an absent directory gets no mount");
  assert.ok(tmpfs.includes("/tmp") && tmpfs.includes(SANDBOX.home));
  assert.ok(binds(args, "--symlink").some(([s, d]) => s === "usr/bin" && d === "/bin"));
});

test("a real directory is bound read-only, a plain file is skipped, a link is recreated", () => {
  const split = {
    "/bin": "dir",
    "/lib": "dir",
    "/lib64": { link: "usr/lib" },
    "/etc/resolv.conf": "file"
  };
  const args = bwrapArgs({
    mode: "install",
    host,
    channel: "1.98.0",
    describe: (c) => split[c] ?? null
  });
  assert.ok(binds(args, "--ro-bind").some(([s, d]) => s === "/bin" && d === "/bin"));
  assert.ok(binds(args, "--ro-bind").some(([s, d]) => s === "/lib" && d === "/lib"));
  assert.ok(binds(args, "--symlink").some(([s, d]) => s === "usr/lib" && d === "/lib64"));
  assert.ok(
    args.every((arg) => typeof arg === "string"),
    "no non-string argument"
  );
});

test("run binds the repository inputs read-only where the copies look for them", () => {
  const all = (candidate) => (candidate.startsWith(repoRoot) ? "file" : describe(candidate));
  const run = bwrapArgs({ mode: "run", host, channel: "1.98.0", describe: all });
  for (const entry of REPO_INPUTS) {
    assert.ok(
      binds(run, "--ro-bind").some(
        ([s, d]) => s === path.join(repoRoot, entry) && d === `${SANDBOX.tmp}/${entry}`
      ),
      entry
    );
  }
  assert.equal(envOf(run).TMPDIR, SANDBOX.tmp);
  const check = bwrapArgs({ mode: "check", host, channel: "1.98.0", describe: all });
  assert.ok(!binds(check, "--ro-bind").some(([, d]) => d.startsWith(`${SANDBOX.tmp}/`)));
});

// cargo-mutants copies only src-gpui; a crate that reads a repository file by a relative path
// fails its baseline build or tests unless REPO_INPUTS covers the file.
test("REPO_INPUTS covers every repository file the core and the client read", () => {
  const reached = new Set();
  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.name.endsWith(".rs")) scan(full);
    }
  };
  const scan = (file) => {
    const text = fs.readFileSync(file, "utf8");
    for (const [, relative] of text.matchAll(/include_(?:str|bytes)!\(\s*"([^"]+)"/g)) {
      const target = path.resolve(path.dirname(file), relative);
      if (!target.startsWith(workspace + path.sep)) reached.add(path.relative(repoRoot, target));
    }
    if (/CARGO_MANIFEST_DIR"\)\)\.join\("\.\.\/\.\.\/\.\."\)/.test(text)) {
      for (const [, relative] of text.matchAll(
        /(?:repository_root\(\)|\broot)\.join\("([^"]+)"\)/g
      )) {
        reached.add(relative);
      }
    }
  };
  for (const crate of Object.values(CRATES)) walk(path.join(workspace, "crates", crate));
  assert.ok(reached.has("LICENSE") && reached.has("e2e/gpui/seed.js"), "the scan finds them");
  for (const file of reached) {
    assert.ok(
      REPO_INPUTS.some((entry) => file === entry || file.startsWith(`${entry}/`)),
      `${file} is read by a crate but not in REPO_INPUTS`
    );
  }
});

test("without rustup there is no RUSTUP_HOME and no toolchain override", () => {
  const args = bwrapArgs({ mode: "run", host, channel: "1.98.0", describe: () => null });
  assert.equal(envOf(args).RUSTUP_HOME, undefined);
  assert.equal(envOf(args).RUSTUP_TOOLCHAIN, undefined);
  assert.ok(!envOf(args).PATH.includes(SANDBOX.cargo));
});

test("an unknown sandbox mode is refused", () => {
  assert.throws(() => bwrapArgs({ mode: "host", host, channel: "1.98.0", describe }), /unknown/);
});

test("the systemd scope carries the memory, task, CPU and I/O limits", () => {
  const args = scopeArgs("tagrove-mutants-run-1");
  assert.deepEqual(args.slice(0, 2), ["--user", "--scope"]);
  for (const property of [
    `MemoryMax=${LIMITS.memoryMax}`,
    "MemorySwapMax=0",
    `TasksMax=${LIMITS.tasksMax}`,
    `CPUWeight=${LIMITS.cpuWeight}`,
    `IOWeight=${LIMITS.ioWeight}`
  ]) {
    assert.ok(args.includes(property), property);
  }
  assert.equal(args.at(-1), "--");
});

test("run options: defaults, and --in-place, the adapter and unknown options are refused", () => {
  assert.deepEqual(parseRunArgs([]), {
    all: false,
    base: "main",
    crates: ["core", "client"],
    files: [],
    res: [],
    jobs: 4,
    list: false,
    shard: null
  });
  assert.equal(parseRunArgs(["--shard", "0/10"]).shard, "0/10");
  assert.throws(() => parseRunArgs(["--shard", "10/10"]), /k\/n/);
  assert.throws(() => parseRunArgs(["--shard", "1"]), /k\/n/);
  const options = parseRunArgs(["--crate", "core", "--file", "src/db.rs", "--jobs", "3", "--list"]);
  assert.deepEqual(
    [options.crates, options.files, options.jobs, options.list],
    [["core"], ["src/db.rs"], 3, true]
  );
  assert.throws(() => parseRunArgs(["--in-place"]), /refused/);
  assert.throws(() => parseRunArgs(["--crate", "gpui"]), /out of scope/);
  assert.throws(() => parseRunArgs(["--crate", "media_tagger_gpui"]), /out of scope/);
  assert.throws(() => parseRunArgs(["-p", "media_tagger_gpui"]), /unknown option/);
  assert.throws(() => parseRunArgs(["--jobs", "0"]), /1 to 8/);
  assert.throws(() => parseRunArgs(["--base"]), /needs a value/);
});

test("cargo-mutants runs on the sandbox's paths with the project's config", () => {
  const args = cargoMutantsArgs(
    parseRunArgs(["--crate", "client"]),
    "/work/out/run-input/diff.patch"
  );
  assert.equal(args[0], "mutants");
  const value = (flag) => args[args.indexOf(flag) + 1];
  assert.equal(value("--dir"), SANDBOX.src);
  assert.equal(value("--config"), `${SANDBOX.src}/.config/mutants.toml`);
  assert.ok(value("--output").startsWith(`${SANDBOX.out}/`));
  assert.equal(value("--package"), CRATES.client);
  assert.equal(value("--in-diff"), "/work/out/run-input/diff.patch");
  assert.ok(!args.includes("--in-place"));
  const filtered = cargoMutantsArgs(parseRunArgs(["--re", "parse_filter_tags"]), null);
  assert.equal(filtered[filtered.indexOf("--re") + 1], "parse_filter_tags");
  assert.ok(!cargoMutantsArgs(parseRunArgs(["--all"]), null).includes("--in-diff"));
});

test("the config cargo-mutants is given exists in the workspace", () => {
  assert.ok(fs.existsSync(path.join(workspace, ".config/mutants.toml")));
});

test("the probe reports every check and a missing line counts as a failure", () => {
  for (const name of PROBE_CHECKS) assert.ok(PROBE.includes(`check ${name} `), name);
  const all = PROBE_CHECKS.map((name) => `ok ${name}`).join("\n");
  assert.deepEqual(probeFailures(all), []);
  assert.deepEqual(probeFailures(all.replace("ok repo-hidden", "FAIL repo-hidden")), [
    "repo-hidden"
  ]);
  assert.deepEqual(probeFailures(all.replace("ok no-network\n", "")), ["no-network"]);
});

test("the channel comes from rust-toolchain.toml", () => {
  assert.equal(toolchainChannel('[toolchain]\nchannel = "1.98.0"\n'), "1.98.0");
  assert.match(
    toolchainChannel(fs.readFileSync(path.join(repoRoot, "rust-toolchain.toml"), "utf8")),
    /^\d/
  );
  assert.throws(() => toolchainChannel("[toolchain]\n"), /no channel/);
});

test("hostPaths needs an absolute HOME and honours CARGO_HOME and RUSTUP_HOME", () => {
  assert.throws(() => hostPaths({}), /absolute/);
  assert.throws(() => hostPaths({ HOME: "relative" }), /absolute/);
  assert.deepEqual(hostPaths({ HOME: "/h" }), {
    home: "/h",
    cargoHome: "/h/.cargo",
    rustupHome: "/h/.rustup"
  });
  assert.equal(hostPaths({ HOME: "/h", CARGO_HOME: "/c", RUSTUP_HOME: "/r" }).rustupHome, "/r");
});

test("a lock is stale when its owner is gone or it names no process", () => {
  assert.equal(
    lockIsStale("4242\n", () => true),
    false
  );
  assert.equal(
    lockIsStale("4242\n", () => false),
    true
  );
  assert.equal(
    lockIsStale("", () => true),
    true
  );
  assert.equal(
    lockIsStale("not a pid", () => true),
    true
  );
});

test("parseMissed turns missed.txt into repository paths with line, column and mutation", () => {
  assert.deepEqual(
    parseMissed("crates/media_tagger_core/src/db.rs:12:5: replace > with >= in f\nodd line\n"),
    [
      {
        path: "src-gpui/crates/media_tagger_core/src/db.rs",
        line: 12,
        column: 5,
        mutation: "replace > with >= in f"
      },
      { path: null, line: null, column: null, mutation: "odd line" }
    ]
  );
  assert.deepEqual(parseMissed(""), []);
});

test("exitCodeOf passes the code through and maps a signal or a spawn error", () => {
  assert.equal(exitCodeOf({ status: 2, signal: null }), 2);
  assert.equal(exitCodeOf({ status: null, signal: "SIGTERM" }), 143);
  assert.equal(exitCodeOf({ status: null, signal: null, error: new Error("ENOENT") }), 127);
});
