# 0065: Test build profile, consolidated test binaries and nextest

- Status: Accepted; its "there is no `.cargo/config.toml`" superseded by [0082](0082-developer-tooling-in-rust-cargo-xtask.md) (the repository's `.cargo/config.toml` holds only the `cargo xtask` alias; mold still runs only through the wrapper); its `scripts/cargo-dev.mjs` is the wrapper of `cargo xtask` (`src-gpui/xtask/src/cargo_dev.rs`) since 0082, with the same rule
- Date: 2026-11-30
- Areas: build, tests, developer tooling
- Related: [testing](../development/testing.md#test-runner) ("Test runner", "Build cost", "Test binaries"), [setup and build](../development/setup-and-build.md#prerequisites), [ADR 0060](0060-one-cargo-workspace-with-the-core-in-src-gpui.md)

## Context

Every test binary of the adapter and the client links the whole GPUI tree. After the cutover the three crates had 75 test binaries (one per file of `tests/`, plus the libraries), each up to 700 MB with full debug information. Measured on one 16-thread desktop host with `cargo test`:

- a cold build of every test binary: 75.3 s wall, 602 CPU-seconds, up to 9 GB of extra memory in use;
- a run on a warm build: 53.5 s wall (8.5 s core, 3.2 s client, 41.8 s adapter), with one test (`scenario_window`, 7 s) holding up its whole binary;
- touching one file of the core and building the tests again: 33.6 s wall, 301 CPU-seconds, 10.7 GB;
- the target directory: 43 GB after one cold test build.

Most of the cost was linking and writing debug information nobody read, and the serial binaries of `cargo test`.

## Options considered

1. **Leave the build as it is and only drop redundant tests.** Saves seconds of test time; the link cost stays.
2. **A dev profile for tests**: `debug = "line-tables-only"` for the workspace, no debug information for dependencies, `opt-level = 2` for the picture decoders and the bundled SQLite. Smaller binaries, faster links, faster hot loops; `debug-assertions` and `overflow-checks` stay on. Applies to `cargo run` and clippy too, which is fine: a full debugger build is one environment variable away.
3. **Few test binaries**: one directory harness per crate area (`core`, `client`, `gallery`, `lightbox`, `views`, `process`), measurements behind a feature `measure`, and `large_picture_memory` alone because its allocator counts the whole process.
4. **One single test binary for the adapter.** The fewest links, but every change relinks everything, file-local fixtures with the same names collide, and `large_picture_memory` and `million` cannot share a process with anything. Rejected.
5. **Sharing one `TempCore` between the client's port tests.** The client run takes about 3 s in total; sharing would couple the tests through one profile. Rejected.
6. **nextest as the default runner** (a process per test, every binary at once, groups and thread weights in `src-gpui/.config/nextest.toml`) versus **keeping `cargo test` as the default**. `cargo test` runs binaries one after another and the tests of a binary as threads of one process, so process-global state needs locks and the slowest test sets the pace. Keeping it was rejected; it remains the fallback.
7. **mold through `.cargo/config.toml`.** Rejected: the Flatpak generator writes `src-gpui/.cargo/config.toml` in its build, a checked-in file would travel into the Docker contexts and fail release builds without mold, and changed `rustflags` change every fingerprint, so dev, clippy and release builds would rebuild each other. Instead `scripts/cargo-dev.mjs` wraps the development commands in `mold -run` when mold is installed.

## Decision

Options 2, 3 and 6, and mold through the wrapper:

- `src-gpui/Cargo.toml` `[profile.dev]`: `debug = "line-tables-only"`, `[profile.dev.package."*"] debug = false`, `opt-level = 2` for `image`, `png`, `jpeg-decoder`, `zune-jpeg`, `zune-core`, `gif`, `image-webp`, `fdeflate`, `miniz_oxide`, `crc32fast`, `weezl`, `sha2` and `libsqlite3-sys`. The release profile is unchanged.
- The test binaries of [testing, "Test binaries"](../development/testing.md#test-binaries): 11 in a default build, the measurements built only with `--features measure`.
- `test:rust` (the whole workspace), `test:backend`, `test:client` and `test:gpui` run `cargo nextest run`; `test:all` runs `quality`, `test:rust` and `test:e2e:gpui`. `cargo test` keeps working, and the locks that keep `large_picture_memory` correct under it stay.
- `scripts/cargo-dev.mjs` runs `mold -run cargo <args>` when `mold` is on `PATH` and `TAGROVE_LINKER` is not `default`, and plain cargo otherwise. It is used by `test:*`, `rust:check` and `gpui:dev`, never by `build:release`, `gpui:build:e2e` or the packages; there is no `.cargo/config.toml` in the repository.

## Consequences

- Measured after the change: a cold build of every test binary in 41.0 s wall and 337 CPU-seconds with at most 3.4 GB of extra memory; a nextest run of the workspace in 20 s (18 s after the slow tests were rewritten); a relink after touching the core in 3.4 s and 18.5 CPU-seconds (9.1 with mold, same wall time); a target directory of 5.8 GB after a cold test build; the largest test binary 188 MB.
- Developers need cargo-nextest for the test scripts; mold is optional. Release builds, the E2E build and the packages need neither and link as before.
- A new integration test is a module of an existing harness (`tests/<name>/main.rs`), not a new file at the top of `tests/`. A test that measures wall-clock time or starts ffmpeg joins its `threads-required` filter in `nextest.toml`; a test that draws through the headless renderer joins the `renderer` group.
- Process-global state is isolated per test under nextest only; tests must still be correct under `cargo test`.
- Backtraces of a test keep file and line but no variable information; `CARGO_PROFILE_DEV_DEBUG=true` restores full debug information for one build.
- No doc tests run under nextest; the workspace has none, and a doc example would need `cargo test --doc`.
