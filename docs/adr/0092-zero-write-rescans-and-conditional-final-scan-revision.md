# 0092: Zero-write unchanged rescans and conditional final scan revision bump

- Status: Accepted; partially supersedes [ADR 0002](0002-backend-write-priority-and-scan-revisions.md) (unconditional final scan revision bump)
- Date: 2026-12-19
- Areas: scanning, database, library revisions
- Related: [scanning and indexing](../subsystems/scanning-and-indexing.md), [database persistence](../subsystems/database.md), [ADR 0002](0002-backend-write-priority-and-scan-revisions.md), [ADR 0025](0025-non-utf8-paths-skip-and-prune-sweeps-gated-on-stale-mappings.md)

## Context

Under [ADR 0002](0002-backend-write-priority-and-scan-revisions.md), a scan recorded every unchanged file by updating `asset_scan_roots.last_seen_generation`, pruned complete roots by deleting mappings with `last_seen_generation < current_generation`, and unconditionally bumped the library revision in `ScanWriter::finish` after all roots completed.

On a large library where few or no files changed (including startup auto-scans), that forced two unnecessary costs:

- Every unchanged file wrote to `asset_scan_roots` on every rescan, creating SQLite write-lock traffic and WAL churn even when nothing on disk changed.
- The unconditional final revision bump invalidated every live query session and triggered a full gallery ID rebuild even after a zero-change rescan.

## Options considered

1. **Keep per-rescan `last_seen_generation` touches and the unconditional final bump (ADR 0002).** Simple, but makes unchanged rescans write-heavy and causes unnecessary gallery query rebuilds. Rejected.
2. **Track seen asset IDs in memory per complete root, touch only missing root mappings, and bump the final revision only when uncovered query-visible commits occurred (chosen).** Eliminates DB writes and query invalidations on unchanged rescans while keeping crash/error safety intact.

## Decision

- **Missing-mapping-only touches (`src-gpui/crates/media_tagger_core/src/services/scan_service.rs`):** During discovery (`dispatch_discovery_batch`), `db::list_asset_fingerprints_for_root_paths` returns each existing asset's fingerprint along with whether `(asset_id, root_path)` is already mapped in `asset_scan_roots`. Unchanged files whose mapping already exists perform no database write; only unchanged files missing their mapping for the current root are batched into `db::touch_scan_root_assets`.
- **In-memory `SeenAssetIds` diffing and pruning (`services/scan_service.rs`, `db/scan_membership.rs`):** Every seen asset ID (unchanged or newly upserted) is recorded in `SeenAssetIds` (a dense bitset for `0..=MAX_SEEN_BITSET_ID` where `MAX_SEEN_BITSET_ID = 32_000_000`, with a `HashSet<i64>` overflow). On a complete root scan, `db::list_scan_root_asset_ids` loads the root's current mapped IDs, stale IDs (`!seen_ids.contains(id)`) are computed in memory, and only when non-empty does `db::prune_scan_root_asset_ids` delete stale mappings and run the ADR 0025 orphan sweeps (bumping the revision in its transaction when assets are removed).
- **Conditional final revision bump (`ScanWriter::finish` in `services/scan_service.rs`):** `ScanWriter::finish` calls `db::bump_library_revision` only when `self.revisions.unbumped_commits` is `true` (a changed-file batch committed without bumping because it fell inside `SCAN_REVISION_INTERVAL`). A rescan with no query-visible changes leaves the library revision untouched, and `db::optimize` runs only when `total_db_writes > 0`.
- **Unchanged guarantees from ADR 0002:** Changed-file batches still bump on the first batch and at most once per `SCAN_REVISION_INTERVAL` (1 s), a prune that removes assets bumps inside its own transaction, and `ScanWriter::drop` still performs a best-effort bump on error or panic whenever `unbumped_commits` is `true`.

## Consequences

- Unchanged rescans perform zero database writes, emit zero revision bumps, and leave open gallery query sessions valid.
- Overlapping roots still create missing mappings for unchanged assets without bumping the library revision (the asset rows themselves did not change), and removing a file from one root only prunes the asset when no remaining root maps it (`unchanged_rescan_keeps_revision_and_handles_overlapping_roots_and_deletes`).
- New invariant: `SeenAssetIds::contains` must guard its bitset lookup with `(0..=MAX_SEEN_BITSET_ID).contains(&id)` matching `insert`, so overflow IDs `32_000_001..=32_000_063` in the boundary word are never misclassified as stale (`seen_asset_ids_handles_overflow_in_boundary_word`).
- No schema change: `asset_scan_roots` and `last_seen_generation` stay compatible with existing databases and backups.
