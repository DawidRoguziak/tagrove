---
name: tauri-rust-tests
description: Write and fix Rust tests for Tagrove's Cargo workspace src-gpui (core crate media_tagger_core, client media_tagger_client, GPUI adapter media_tagger_gpui) - #[cfg(test)] unit tests beside usecases/services/db code, tempfile and in-memory SQLite fixtures, db::test_support, the core's test-support feature, the integration binary in src-gpui/crates/media_tagger_core/tests/core, Backend port tests in the client's backend/core_tests.rs. Use whenever a task touches Rust tests.
---

# Rust tests in Tagrove (workspace `src-gpui/`)

Read `tauri-test-strategy` first if the layer is not decided. Owning docs:
`docs/development/testing.md` ("Core tests", "GPUI workspace"), plus the subsystem page for the
code under test.

## 1. Where tests go

- **Core unit tests**: a `#[cfg(test)] mod tests` beside the code in
  `src-gpui/crates/media_tagger_core/src/` (`usecases/`, `services/`, `db/`, `app/bootstrap.rs`,
  `indexer.rs`, `thumbs.rs`, ...): helpers, parsing/normalization, SQL semantics, validation, error
  texts, scheduler behavior, use-case branches.
- **Core integration tests**: the modules of the one binary `src-gpui/crates/media_tagger_core/tests/core/`
  (`main.rs` declares them) against the public API: `architecture_boundaries`, `backend_e2e`
  (Rust-only), `backend_integration`, `backend_runtime`, `tag_vocabulary`, `thumbnail_bulk`,
  `thumbnail_clear`; shared helpers in `tests/core/support.rs`. Add to an existing module before
  creating a new one (a new file needs a `mod` line in `main.rs`; never a new top-level `tests/*.rs`,
  which would be a binary of its own); multi-module transactions belong in `backend_integration`.
  Ignored measurements go to `tests/measure/` (feature `measure`).
- **Port tests**: a use case the interface calls gets a test in
  `media_tagger_client/src/backend/core_tests.rs` on the real core with a temporary profile
  (`TempCore`); a new port method also needs a line in `fake_backend!`.
- **Models**: client tests with `FakeBackend` and `ManualExecutor` (feature `test-support`).
- **Views**: window tests of the adapter (`media_tagger_gpui/tests/<gallery|lightbox|views>/*_window.rs`,
  `*_ported.rs`, helpers in that binary's `support.rs`) on GPUI's test platform; see
  `docs/frontend/gpui-architecture.md` and `docs/development/testing.md` ("Test binaries").
- The core's `test_support.rs` (the `AppState` builders `app_state`/`app_state_at`/`app_state_over`,
  `new_asset`, and the ADR 0028 fixtures) compiles under
  `cfg(any(test, feature = "test-support"))`; the core dev-depends on itself with that feature.
  Adding a dependency or feature changes `Cargo.lock` and needs the user's approval.

## 2. Fixtures and isolation

- `tempfile::tempdir()`, held for the whole test. Never write into the repo, a fixed path, or real
  app data (`~/.local/share/com.example.mediatagger*`).
- Database-only: `Connection::open_in_memory()`. File-backed: `tempdir()/media.db` +
  `db::open_connection` + `db::init_schema`.
- Scan roots, media, backup/ZIP fixtures and restore destinations live under the temp dir; for
  destructive code assert both the DB result and which files survived. No personal media or private
  paths (public repo).
- Tests run in parallel (nextest: a process per test; the `cargo test` fallback: threads of one
  process): no shared DB, scan root, output filename or mutable global.
- A write that changes query results must bump the library revision in the same transaction; assert
  it (`db/query_revisions.rs`).

## 3. Commands

```bash
cargo xtask test:rust                                  # the whole workspace (nextest)
cargo nextest run --manifest-path src-gpui/Cargo.toml --locked -p <crate> -E 'test(<name>)'
cargo xtask test:backend                               # core: unit tests and the binary `core` (nextest)
# cargo test stays the fallback runner:
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core <name>
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core --test core backend_integration::<name>
cargo xtask test:client
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui --test <gallery|lightbox|views|process> <module>::<name>
# ignored diagnostics: -- --ignored --nocapture --test-threads=1
# measurements (core and gpui): --features measure --test measure <name> -- --ignored --nocapture
# nextest: one process per test, config src-gpui/.config/nextest.toml (docs/development/testing.md "Test runner");
# a new wall-clock or ffmpeg test joins its threads-required filter there
```

## 4. Review checklist

- The lowest layer that proves the behavior; fixtures in temp dirs; no sleeps where a deterministic
  hook exists; error texts compared where they are a contract; `cargo xtask rust:clippy` clean.
