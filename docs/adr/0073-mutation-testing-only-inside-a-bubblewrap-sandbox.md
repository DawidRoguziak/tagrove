# 0073: Mutation testing with cargo-mutants, only inside a bubblewrap sandbox

- Status: Accepted; its "`/review-changes` stays read-only" superseded by [ADR 0074](0074-mutation-pass-in-the-review-opt-in.md); its `scripts/mutants.mjs` (`bun run mutants`) is `cargo xtask mutants` (`src-gpui/xtask/src/mutants/`) since [0082](0082-developer-tooling-in-rust-cargo-xtask.md), with the same sandbox arguments (except `package.json` and `e2e/gpui`, which left `REPO_INPUTS` because no test of the core or the client reads them any more), probe and limits, pinned by the tests of xtask
- Date: 2026-12-04
- Areas: tests, developer tooling, data safety
- Related: [testing](../development/testing.md#mutation-testing) ("Mutation testing"), plan mutation-testing (removed, in git history), [ADR 0065](0065-test-build-profile-consolidated-test-binaries-and-nextest.md), `scripts/mutants.mjs`

## Context

Mutation testing breaks the code on purpose (an inverted condition, a function that returns a default) and runs the tests: a mutant no test notices marks logic the tests do not pin. For Rust the maintained tool is `cargo-mutants` (MIT, no RustSec advisory, version 27.1.0). Stryker, the usual name, has no Rust support.

The tests of the core and the client are safe because the code under test is correct: destructive paths work on `tempfile` roots and in-memory SQLite. A mutant is not correct. A path guard that answers "inside" (`thumb_service.rs`, `delete_thumbnail_files`), a cleanup with `remove_dir_all` (`backup_service.rs`), a profile resolver that drops the `XDG_DATA_HOME` a test passes, or a test whose data names `/tmp/a.png` (`db.rs`) can reach files of the user once it is mutated. A mutant can also loop, allocate without end or fill the disk.

## Options considered

1. **cargo-mutants on the host, trusting the tests.** Simple; one mutated guard away from deleting real data. Rejected.
2. **A Docker container.** Strong isolation, but the daemon runs as root (membership of `docker` is root), and an image with Rust 1.98, nextest and ffmpeg is one more thing to keep in step. Rejected.
3. **bubblewrap under a systemd user scope.** No root (user namespaces), already installed on the development host, and the sandbox sees only what is bound into it. Chosen.
4. **`--in-place`** (mutate the working tree). An interrupted run leaves broken code in the checkout. Rejected; the script refuses it.
5. **Excluding the path guards from mutation.** They are the code most worth mutating; the sandbox makes it safe. Rejected.

## Decision

`cargo-mutants` runs only through `scripts/mutants.mjs` (`bun run mutants`, `mutants:install`, `mutants:sandbox-check`); there is no option that runs it outside the sandbox.

- **What the sandbox sees** (`bwrapArgs`): `/usr` and `/etc` read-only, `~/.cargo` and `~/.rustup` read-only, `src-gpui/` read-only (its `target*` directories hidden), and a short list of repository files the crates read by relative paths (`REPO_INPUTS`, read-only). The rest of `/home`, `/run` and `/var` do not exist. It writes only to `src-gpui/target-mutants/` (ignored), a private 4 GiB `/tmp` in memory and an empty HOME in memory, with every `XDG_*` directory inside it. `--unshare-all` (no network, own PID namespace), `--clearenv` (no `DISPLAY`, `WAYLAND_DISPLAY`, `DBUS_SESSION_BUS_ADDRESS`, `SSH_AUTH_SOCK`), `--new-session`, `--die-with-parent`, `--cap-drop ALL`.
- **Resources**: a `systemd-run --user --scope` with `MemoryMax=16G`, `MemorySwapMax=0`, `TasksMax=4096`, `CPUWeight=20`, `IOWeight=20`; the script stops the run when less than 50 GiB stay free or `target-mutants` passes 80 GiB.
- **Proof before every run**: `sandbox-check` runs a probe of 19 checks inside the same sandbox (the repository and the real HOME are absent, the sources and the toolchain are read-only, no network, no session bus, PID 1 is bwrap, the scratch is writable, cargo and nextest run); any failure ends the run.
- **Scope**: `media_tagger_core` and `media_tagger_client` only, production code only (`src-gpui/.config/mutants.toml`), tests of the mutated crate only, nextest profile `mutants` (`fail-fast`). The GPUI adapter is out of scope: its tests start the binary with profiles and draw windows.
- **Install**: `cargo install --locked cargo-mutants --version 27.1.0` inside the sandbox with the network and an empty `CARGO_HOME` of its own, into `target-mutants/tools`; the build scripts of its dependencies never see HOME.
- **On demand**: by default the diff of the selected crates against `merge-base(main, HEAD)`, plus untracked files. Not part of `quality`, `test:all` or CI; `/review-changes` stays read-only.

## Consequences

- A mutant can damage only `src-gpui/target-mutants/` and memory of its own scope; the user's library, profiles and the checkout stay out of reach. `scripts/mutants.test.mjs` pins the bwrap and scope arguments and that `REPO_INPUTS` covers every repository file the two crates read; a new `include_str!` outside `src-gpui/` needs a line there.
- Cost measured on a 16-thread host: 48 mutants of `search/grammar.rs` in 2.5 minutes (peak 4.5 GiB, 3.1 GB on disk); 50 mutants of `backup_service.rs` with 4 jobs in 3.4 minutes (peak 5.3 GiB, 4.2 GB). A whole crate takes hours; `--file`, `--shard` and the diff mode keep runs short.
- Survivors need judgment: a changed size constant or a log line is noise, an unguarded branch is a missing test.
- Linux with bubblewrap and a systemd user session is required; elsewhere the script refuses to start.
