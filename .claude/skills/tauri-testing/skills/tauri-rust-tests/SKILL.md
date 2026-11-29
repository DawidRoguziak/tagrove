---
name: tauri-rust-tests
description: Write and fix Rust tests for Tagrove's Cargo workspace src-gpui (core crate media_tagger_core, client media_tagger_client, GPUI adapter media_tagger_gpui) - #[cfg(test)] unit tests beside usecases/services/db code, tempfile and in-memory SQLite fixtures, db::test_support, the core's test-support feature, the integration targets in src-gpui/crates/media_tagger_core/tests, Backend port tests in the client's backend/core_tests.rs. Use whenever a task touches Rust tests.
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
- **Core integration targets**: `src-gpui/crates/media_tagger_core/tests/*.rs` against the public
  API: `architecture_boundaries`, `backend_e2e` (Rust-only), `backend_integration`,
  `backend_runtime`, `grid_baseline`, `tag_save_benchmark`, `tag_vocabulary`, `thumbnail_bulk`,
  `thumbnail_clear`; shared helpers in `tests/support/`. Add to an existing target before creating
  a new one; multi-module transactions belong in `backend_integration`.
- **Port tests**: a use case the interface calls gets a test in
  `media_tagger_client/src/backend/core_tests.rs` on the real core with a temporary profile
  (`TempCore`); a new port method also needs a line in `fake_backend!`.
- **Models**: client tests with `FakeBackend` and `ManualExecutor` (feature `test-support`).
- **Views**: window tests of the adapter (`media_tagger_gpui/tests/*_window.rs`, `*_ported.rs`) on
  GPUI's test platform; see `docs/frontend/gpui-architecture.md`.
- The ADR 0028 fixtures in the core's `test_support.rs` compile under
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
- Cargo runs tests in parallel: no shared DB, scan root, output filename or mutable global.
- A write that changes query results must bump the library revision in the same transaction; assert
  it (`db/query_revisions.rs`).

## 3. Commands

```bash
bun run test:backend                                   # core: unit tests and every target
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core <name>
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core --test backend_integration <name>
bun run test:client
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui --test <target> <name>
# ignored diagnostics: -- --ignored --nocapture --test-threads=1
```

## 4. Review checklist

- The lowest layer that proves the behavior; fixtures in temp dirs; no sleeps where a deterministic
  hook exists; error texts compared where they are a contract; `bun run rust:clippy` clean.
