# 0082: Developer tooling in Rust (`cargo xtask`), without Bun and Node

- Status: Accepted; carried out to the end by plan tooling-in-rust (stage 7 removed `package.json`, `bun.lock`, `bunfig.toml`, `biome.json`, `.nvmrc` and the last JavaScript; `lint` and `format:check` went with Biome); its D6 "protected list of `CLAUDE.md`" superseded by [0087](0087-agent-configuration-is-local-and-not-versioned.md) (the list is in `docs/architecture/system-overview.md`)
- Date: 2026-12-06
- Areas: developer tooling, build, tests, packaging
- Related: plan tooling-in-rust (removed; in Git history), [setup and build](../development/setup-and-build.md#cargo-xtask), [testing](../development/testing.md#developer-commands), [ADR 0060](0060-one-cargo-workspace-with-the-core-in-src-gpui.md), [ADR 0061](0061-packages-ship-the-gpui-binary-with-git-sources-in-the-flatpak.md) (its "`package.json` carries the same value" superseded by D10), [ADR 0065](0065-test-build-profile-consolidated-test-binaries-and-nextest.md), [ADR 0073](0073-mutation-testing-only-inside-a-bubblewrap-sandbox.md), [ADR 0087](0087-agent-configuration-is-local-and-not-versioned.md)

## Context

The application is one Rust binary (ADR 0059 to 0061), but its developer commands still need Bun and Node: `package.json` names them, `scripts/*.mjs` builds the release and E2E binaries, wraps the development commands in mold and runs mutation testing, and `e2e/` holds the window driver, the session runner, its specs, seeds and measurements (about 12,500 lines of JavaScript). Every guard of those tools (identifier, title, target directory, lock, sandbox) therefore lives in a second language with a second toolchain and a second lockfile, and Rust tests read JavaScript files to keep the two in step.

## Options considered

1. **A Rust crate `xtask` in the one workspace, run as `cargo xtask <command>`.** One language and toolchain for the application and its tools; the guards can share Rust code with the application (`#[path]` modules). Costs a port of every script, done in stages.
2. **A separate Cargo workspace for xtask.** Rejected: a second `Cargo.lock` breaks "one workspace, one lockfile" (ADR 0060) and doubles the reviewed sources.
3. **Everything in Python.** Rejected: Python stays for the packaging, privacy and font tools, but the driver and runner talk to a Rust control surface and share constants with the client; a third language for them gains nothing.
4. **`just` or a Makefile in front of the scripts.** Rejected: it renames the commands but keeps Node for the driver and the runner, the bulk of the JavaScript.
5. **A `.cargo/config.toml` with `rustflags` or `[build]` settings** (mold as a linker setting). Rejected for the reasons of ADR 0065: changed fingerprints, and a checked-in file reaches the Docker and Flatpak builds.

## Decision

Option 1, landed in the stages of the plan; stage 0 adds the crate and the commands that need no port.

- **D1. `src-gpui/xtask/`**, a member of the one workspace, package and binary `xtask`, `publish = false`, version, edition and licence from the workspace. Not under `src-gpui/crates/`, which holds the application and is scanned as such (`release_profile.rs`, the mutation inputs, the review lenses).
- **D2. `/.cargo/config.toml` holds only `[alias] xtask = "run --manifest-path src-gpui/Cargo.toml --locked --quiet -p xtask --"`.** No `[build]`, `[target]`, `[env]` or `rustflags`. This supersedes the "there is no `.cargo/config.toml`" of ADR 0065; mold still runs only through the wrapper of the development commands. Every cargo below the root reads the file, the Flatpak build included, so a test of xtask and one of `packaging/tests` pin its exact content. The relative `--manifest-path` makes the alias work from the repository root only, as `bun run` did.
- **D3. Command names are the script names of `package.json`** (`cargo xtask test:all`, `cargo xtask gpui:control …`). One leading `--` after the command is dropped, so `cargo xtask test:e2e:gpui -- --spec x` keeps working. Arguments of a single-program command are appended to it; a sequence (`quality`, `test:all`, `test:tools`) takes none. An unknown command, or none, lists the commands on stderr and exits 64.
- **D4. The repository root is the working directory**, checked by markers (`src-gpui/Cargo.toml`, `rust-toolchain.toml`, `src-gpui/crates/media_tagger_gpui/src/identity.rs`); outside it xtask refuses with "run cargo xtask from the repository root". No variable or flag overrides it. Process tests run the binary with a fake checkout as its working directory.
- **D5. Dependencies only from packages already in `src-gpui/Cargo.lock`**; no tokio, no HTTP client (the locale generator calls `curl`), no `clap` (the messages are a tested contract). xtask does not depend on the application's crates at run time; `media_tagger_client` may be a dev-dependency for consistency tests.
- **D6. Guards move one to one**, with their conditions, order and messages; only command names in usage and help texts change. New guard files join the protected list of `CLAUDE.md` in the commit that creates them.
- **D7. Scenarios in two places** (`SCENARIOS` in the client and `src-gpui/xtask/data/scenarios.json`); the dead `gpui` steps of the scenario files and `timeline-steps.js` are removed, not ported.
- **D8. The locale contract is Rust** (`media_tagger_client/src/i18n/contract.rs`, std and serde_json only), shared with xtask through `#[path]`.
- **D9. Bun, `package.json` and Biome stay until the last stage.** A ported command's script is `cargo xtask <name> --`, so `bun run …` keeps working throughout: the trailing `--` stands for the one `bun run <name> -- …` drops, and arguments reach the command as they reached the script.
- **D10. One version:** `[workspace.package].version` of `src-gpui/Cargo.toml`. `package.json` no longer carries one; the tests that compared it now compare the workspace version with the client's and the adapter's `CARGO_PKG_VERSION` and with what the packages read.
- **D11. The window driver has no Node IPC channel:** a hidden `start --exit-with-stdin` replaces `process.once("disconnect")`, and the runner talks to the daemon in process over its Unix socket.
- **D12. Signals through handlers, never a blocked mask or `SIG_IGN`**, which a child would inherit through `exec`. While a child runs, xtask handles SIGINT with a handler that does nothing (the child gets the terminal's SIGINT through the process group and decides) and then passes the child's code on: its exit code, 128 + the signal number, or 127 when it could not start.

Checked by hand when stage 0 landed: `cargo run` replaces itself with xtask through `exec` (the shell that ran `cargo xtask` is xtask's parent, and xtask has the shell's PID), so signals and exit codes reach xtask directly and cargo holds no lock on `src-gpui/target` while a command runs; `cargo xtask test:rust` passes although nextest rebuilds the xtask binary that is running. `cargo run` hands xtask `CARGO`, `CARGO_HOME`, `RUSTUP_TOOLCHAIN` and an extended `LD_LIBRARY_PATH`, besides the variables of xtask's own package (`CARGO_PKG_*`, `CARGO_MANIFEST_DIR`, `CARGO_MANIFEST_PATH`, `CARGO_PRIMARY_PACKAGE`, `CARGO_CRATE_NAME`, `CARGO_BIN_NAME`), which xtask removes from every child.

## Consequences

- `cargo xtask <command>` runs from the repository root; `bun run <command>` keeps working until the last stage removes Bun.
- The workspace has four members. The Docker builds copy the xtask manifest and a stub `src/main.rs` before `cargo fetch --locked` (pinned by `test_the_docker_builds_fetch_with_every_workspace_member`), and `verify-release.py` requires the manifest in a release archive. xtask ships in no package, so `notices.py` does not list it.
- `rust:clippy` and `test:rust` cover xtask; `test:tools` runs its tests on their own.
- Later stages port the build scripts, the locale tools, the mutation runner (sandbox arguments byte for byte, ADR 0073), the E2E libraries, the driver and the runner, then remove `package.json`, `bun.lock`, `biome.json` and the JavaScript. The status lines of ADR 0073, 0074, 0053, 0063 and 0064 get their notes in the stage that removes the part they name.
