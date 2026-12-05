---
paths:
  - "src-gpui/crates/media_tagger_core/src/services/asset_mutation_service.rs"
  - "src-gpui/crates/media_tagger_core/src/app/bootstrap.rs"
  - "src-gpui/crates/media_tagger_core/src/services/backup_service.rs"
  - "src-gpui/crates/media_tagger_core/src/services/csv_service.rs"
  - "src-gpui/crates/media_tagger_core/src/usecases/import_export.rs"
  - "src-gpui/crates/media_tagger_core/src/usecases/assets.rs"
---

# Destructive operations, CSV, backup/restore

Read `docs/subsystems/data-safety-and-portability.md`. For a restore change, also read `database.md`, `settings-operations.md`, and `testing.md`.

- Deleting or renaming a source file stages it as a hidden `.mediatagger-*.pending` sibling and writes the `pending_file_operations` journal with a FULL-sync connection. The DB transaction is the commit point. Startup recovery reconciles the journal.
- Results keep `deleted`, `missing`, and `cleanup_pending` distinct. Never collapse them.
- Thumbnail cleanup is best effort and runs after commit.
- Cleanup of a committed delete never blocks startup: on any failure recovery logs, keeps the journal row and the file, and continues; drop the row only when the staging file is verifiably gone (ADR 0013).
- Bundle export/import run under the maintenance gate. Restore is staged and recovered at startup.
- Startup recovery order lives in `app::bootstrap::open_storage`: restore recovery → sweep of backup temporaries → `thumbs/` → DB + `init_schema` (FULL sync) → pending file-op recovery → snapshots. Nothing opens `media.db` before restore recovery; `app::bootstrap::tests` pins that on a temporary profile and checks that the sweep, the pending file-op recovery and the snapshots all run, but the order of pending file-op recovery relative to the FULL-sync pragma and the snapshots is enforced only by the code.
- In the client, CSV import, restore, clear-library, and tag rename, merge and delete (the Tags page) run inside the library's mutation barrier.
- Test destructive paths with lower-layer edge cases on temporary media only, then a session on a disposable profile.
