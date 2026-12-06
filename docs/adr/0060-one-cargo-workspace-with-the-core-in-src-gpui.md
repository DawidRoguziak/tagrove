# 0060: One Cargo workspace, `src-gpui/`, with the core as a member

- Status: Accepted; its `bun run lock:sources` is `cargo xtask lock:sources` since [0082](0082-developer-tooling-in-rust-cargo-xtask.md)
- Date: 2026-11-29
- Areas: build, workspace, dependencies, architecture tests
- Related: [setup and build](../development/setup-and-build.md), [testing](../development/testing.md), [system overview](../architecture/system-overview.md), supersedes the two-workspace part of [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md) and the Tauri adapter part of [ADR 0034](0034-tauri-independent-backend-core.md)

## Context

ADR 0036 put the GPUI port in a second Cargo workspace, `src-gpui/`, with its own `Cargo.lock`, while `media_tagger_core` stayed a member of the Tauri workspace `src-tauri/`; `scripts/gpui-lock-parity.py` kept both locks building the same core. Epic E22 removes the Tauri adapter, so the second workspace and the parity check lose their reason.

## Options considered

1. **`src-gpui/` as the one workspace, the core moved to `src-gpui/crates/media_tagger_core/`.** One lock, one set of commands; the guarded paths of the E2E harness (`src-gpui/target-e2e`, `gpui-build-e2e.mjs`) stay.
2. **`src-tauri/` kept as a workspace of the core alone.** Two locks and the parity check for no reason; rejected.
3. **A new workspace at the repository root (`Cargo.toml`, `crates/`).** Moves every guarded path of the harness and every document in an epic that is large already; possible later, separately; rejected for now.

## Decision

- `src-gpui/Cargo.toml` has the members `media_tagger_core`, `media_tagger_client` and `media_tagger_gpui`. `[workspace.dependencies]` gains the keys the core inherits (`anyhow`, `image`, `libc`, `rusqlite` with the ADR 0032 features, `serde`, `serde_json`, `tempfile`) with the specifications the Tauri workspace gave them. The core's integration targets moved from `src-tauri/tests/` to `src-gpui/crates/media_tagger_core/tests/` unchanged but for command paths; the core dev-depends on itself with `test-support`.
- `src-gpui/Cargo.lock` is the only lock. The membership added no package to it: only the dev-dependency entries `media_tagger_core` and `tempfile` of the core's own package entry.
- `scripts/gpui-lock-parity.py` became `scripts/lock-sources.py` (`bun run lock:sources`, part of `quality`) with its source check only: crates.io, Zed at the pinned `rev`, `PINNED_BY_ZED`, no `gpui-pre`/`gpui-component`. Its `reviewed_git_sources` is the one list the Flatpak generator emits Git sources from (ADR 0061).
- `architecture_boundaries` moved to the core's tests. It keeps the core rules (no GUI crate in the core manifest, `tauri*` included; `db` does not reach upper layers; `bootstrap` does not reach the use cases) and the client and adapter rules. The rules of the Tauri adapter left with it: `video/` does not import `commands/`, command handlers do not touch SQLite or the locks, `AppState` is managed last in `setup`, the Tauri workspace has no GPUI or Git dependency, and the IPC wire snapshot (registered commands, signatures, event names, DTO shapes).
- `rust:fmt`, `rust:clippy`, `rust:check`, `test:backend*` and `audit:rust` name `src-gpui/Cargo.toml` or `src-gpui/Cargo.lock`; `gpui:fmt`, `gpui:clippy`, `gpui:check`, `gpui:lock-parity` and `audit:gpui` are gone.

## Consequences

- One `cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core` runs the core's unit tests and every integration target.
- A core dependency change is a change of one lock; there is no parity to keep.
- The directory keeps its name `src-gpui/`; renaming it is a separate decision.
