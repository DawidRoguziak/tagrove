---
paths:
  - "src-gpui/crates/media_tagger_core/src/app/**"
  - "src-gpui/crates/media_tagger_core/src/usecases/**"
  - "src-gpui/crates/media_tagger_core/src/error.rs"
  - "src-gpui/crates/media_tagger_core/src/lib.rs"
  - "src-gpui/crates/media_tagger_core/Cargo.toml"
  - "src-gpui/crates/media_tagger_gpui/src/boot.rs"
  - "src-gpui/crates/media_tagger_gpui/src/lib.rs"
  - "src-gpui/crates/media_tagger_gpui/src/profile.rs"
  - "src-gpui/crates/media_tagger_gpui/src/identity.rs"
  - "src-gpui/crates/media_tagger_gpui/build.rs"
  - "src-gpui/crates/media_tagger_core/src/models.rs"
  - "src-gpui/crates/media_tagger_core/src/services/progress.rs"
---

# Backend bootstrap, state, locks, profiles

Read `docs/architecture/system-overview.md` (startup order, locking policy, profiles, security surface).

- Profiles: release `com.example.mediatagger` (the user's library, ADR 0059) and the publisher's `appId` only in a release build; dev `.gpui.dev` and E2E `.gpui.e2e` in every build; the Tauri `.dev`/`.e2e` never. `build.rs` and `profile.rs` share the rule in `src/identity.rs`. Never change an identifier: the user's existing library would look empty.
- `instance.lock` (per profile) is acquired before `media.db` opens.
- Startup order (`media_tagger_gpui::run`, `lib.rs` and `boot.rs`): identifier guard → scenario guard → control guard → display check → app-data directory → `boot::start`: `create_dir_all` → `InstanceLock::acquire` → `bootstrap::open_storage` (restore recovery → best-effort sweep of abandoned backup temporaries (ADR 0016) → `thumbs/` → DB + `init_schema` + FULL sync → pending file-op recovery → scan-root snapshot) → `resolve_ffmpeg_path` (the executable's directory, then `/usr/bin/ffmpeg`, then `PATH`) → `start_workers` (startup fails if a worker fails to spawn) → preferences → `CoreBackend` → video player → window. `app/bootstrap.rs` imports nothing from `usecases` (`bootstrap_does_not_import_usecases`). Tests: `app::bootstrap::tests`, `tests/process/startup.rs` of the adapter.
- Lock order is fixed: maintenance gate → `scan_lock` → exclusive `thumb_lock`. Ordinary work takes an operation permit first. Use the helpers in `app/locks.rs` (`with_scan_and_thumb_lock`, `with_database_maintenance`; thumbnail work enters with `with_thumb_operation`, a permit only, and takes `thumb_read_section` per short section, never while waiting for the scheduler). Never enter maintenance while holding a lower lock, because that deadlocks.
- Workflow locks are taken inside the blocking task of a use case. Locks recover from poisoning with `into_inner`.
- Validation, the `app/locks.rs` helpers and `db::` calls live in `usecases/*`; the client reaches them only through `backend/core_backend.rs`, the adapter only through `boot.rs` (`architecture_boundaries` of the core).
- The settings model's runner is a UI convenience, not a backend safety boundary: backend calls run on the executor and can overlap.
- Security surface: no IPC and no web content; links open through `opener.rs` (`https` only); the lightbox decodes originals itself within a budget; the E2E control surface exists only in the E2E build. Review these together when you change any of them.
