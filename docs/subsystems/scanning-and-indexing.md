# Scanning and indexing

Implementation entry points: [scan use cases](../../src-gpui/crates/media_tagger_core/src/usecases/scan.rs), the scan methods of the [`Backend` port](../../src-gpui/crates/media_tagger_client/src/backend/core_backend.rs), [startup scan](../../src-gpui/crates/media_tagger_client/src/startup_scan.rs), [scan pipeline](../../src-gpui/crates/media_tagger_core/src/services/scan_service.rs), [discovery and metadata](../../src-gpui/crates/media_tagger_core/src/indexer.rs), [root normalization](../../src-gpui/crates/media_tagger_core/src/utils/paths.rs).

This page owns root discovery, fingerprints, incremental worker batches, partial scans, and generation cleanup. [Architecture](../architecture/system-overview.md#in-process-locking-policy) owns lock ordering, [database](database.md#library-revision-and-query-sessions) owns revision semantics, and [thumbnails](thumbnails.md) owns preview rendering.

## Root lifecycle

These `Backend` methods manage roots and start scans. The client runs each one on its executor, never on the UI thread:

| Operation | Current behavior |
| --- | --- |
| `add_scan_root(path)` | Normalizes the path, requires an existing directory, and inserts it into `scan_roots`. The insert is idempotent for the exact stored string. It does not scan or bump the library revision. |
| `list_scan_roots()` | Reads roots in database path order, then sorts directories with available filesystem creation times newest-first. Paths without a creation time follow those with one; ties and missing-time entries sort lexicographically. This is filesystem creation order, not database insertion order. |
| `scan_folder(path)` | Takes the scan lock, normalizes and validates the directory, persists the root, and scans only that root. Persistence happens before scanning, so a later scan error can leave the root registered. |
| `rescan_all_roots()` | Takes the scan lock, reads every stored root, and scans them sequentially. A root that no longer exists is skipped and makes the result partial. After reading the root list, no roots returns a complete zero-count summary without entering the scan pipeline or bumping the revision. |
| `remove_scan_root(path)` | Takes the combined workflow locks, then transactionally removes the root, its mappings, globally orphaned assets, stale failure rows, and orphan tags. It bumps the revision only if assets were removed, then best-effort deletes their recorded thumbnails. |

Removing an unknown root still runs global orphan cleanup. With no orphaned assets it removes no assets and leaves the revision unchanged. `RemoveRootSummary.removed_assets` counts committed asset deletions; `removed_thumbnails` counts successful file removals below the configured thumbnail root.

## Startup scanning

Each root has a persisted `auto_scan_on_startup` boolean, initially false. Adding the same root or manually scanning it preserves this preference. `list_scan_roots` returns `{ path, auto_scan_on_startup }` records in the existing display order. `set_scan_root_auto_scan(path, enabled)` changes an existing root's preference without scanning or bumping the library revision; it permits disabling an unavailable folder and rejects unregistered paths.

After database migration and recovery, the enabled paths are snapshotted for the launch into a `StartupScan` (`media_tagger_client::startup_scan`); the scan itself is the core `scan_service::scan_roots` under `with_scan_lock`. The first caller of `Backend::scan_startup_roots` atomically consumes the snapshot and runs the normal incremental pipeline on a background task of the executor, which nothing cancels. Calls during the scan wait for its result. Calls after completion replay the retained summary or error, including a worker panic. Only a launch snapshot with no enabled roots answers `None`. Failure consumes the snapshot too; a new process is required for another automatic attempt. Missing folders retain the existing skip/partial semantics. Completion is retained independently of progress events, so a caller can refresh even if it subscribed after the last event.

The adapter takes that snapshot at boot (`media_tagger_gpui::boot`) and hands it to the backend when it attaches the started core. The client runtime runs the startup scan as an operation of the settings runner, subscribed to the scan's progress before the call, so the scan section shows it and every other settings operation is refused until the scan and its refreshes have answered. The runner asks for those refreshes itself: after a scan that found work a failed library refresh or root listing becomes the scan line's error, and a failed scan keeps its own error ([settings operations](settings-operations.md)).

Checkbox changes, folder additions, Settings navigation, focus, and backup restores do not create another snapshot. Manual scans remain independent and Rescan all includes unchecked roots. A root includes its recursively discovered subdirectories, so overlapping configured roots retain normal discovery and ownership semantics.

## Path identity and discovery

`normalize_root_path` trims surrounding whitespace and removes trailing `/` except for the filesystem root `/`. The use case validates the resulting `PathBuf` with `exists()` and `is_dir()`.

The normalizer does not canonicalize `.` or `..`, resolve symlinks, expand relative paths, case-fold components, or obtain a canonical spelling. SQLite keys roots and assets by their stored text, so alternate spellings can become distinct root or asset identities.

Discovery recursively uses `WalkDir::new(root).follow_links(false)`. Entries that are not regular files are ignored, so symbolic-link entries are not indexed and linked directories are not traversed. An unreadable or otherwise failing walk entry increments `traversal_errors`, traversal continues where possible, and the discovery report becomes partial. A failure returned by the visitor itself is different: it aborts discovery and propagates as an error of the call.

On Unix, a supported file whose path is not valid UTF-8 (for example a Latin-1 name extracted from an old archive, or any file below a folder with such a name) is skipped before fingerprinting and counted as `non_utf8_skipped` in the discovery report. Asset paths are stored as UTF-8 text, so no asset row can exist for such a file and skipping it cannot hide a stale row: the skip does not make the root partial, does not count toward `failed` or the progress totals, and the file is never indexed ([ADR 0025](../adr/0025-non-utf8-paths-skip-and-prune-sweeps-gated-on-stale-mappings.md)).

Per-file warnings go to stderr as `[scan] warning: ...` lines: traversal errors, skipped non-UTF-8 paths, fingerprint failures and failed worker results, each naming the path. The log is non-blocking and capped at 20 lines per root (`MAX_LOGGED_SCAN_WARNINGS`); the rest are counted and summarized in one line when the root finishes. Logging never decides completeness; the counters below do.

Extensions are matched case-insensitively after lossy conversion to lowercase:

| Stored kind | Supported extensions |
| --- | --- |
| `image` | `jpg`, `jpeg`, `png`, `webp`, `bmp` |
| `gif` | `gif` |
| `video` | `mp4`, `mkv`, `webm`, `mov`, `avi` |

File contents and MIME signatures do not participate in kind detection. Unsupported files are invisible to the scan and do not contribute to progress totals.

## Fingerprints and extracted metadata

For every discovered supported file, the discovery thread reads filesystem metadata and forms a fingerprint from:

- `size_bytes`, cast from the metadata length to `i64`;
- `modified_at`, whole seconds since the Unix epoch; and
- `modified_at_ns`, the same timestamp in nanoseconds, capped at `i64::MAX`.

A pre-epoch modification time is treated as zero because `duration_since(UNIX_EPOCH)` falls back to its default duration. Incremental comparison uses the stored kind, size, and nanosecond timestamp. The seconds value remains the public/database `modified_at` used by ordering and thumbnail-failure markers. Thumbnail target identity and incremental comparison use the nanosecond fingerprint.

Changed and new images and GIFs receive a best-effort raw (non-EXIF-rotated) width and height from their header: JPEGs via `jpeg_decoder::Decoder::read_info` on a buffered stream (avoiding reading the full scan payload into memory) and other formats via `image::ImageReader`. Decode/header failure leaves both values absent but does not fail indexing. A changed or new picture of kind `image` also gets `is_animated` ([ADR 0067](../adr/0067-animated-webp-and-png-told-by-their-header-at-indexing.md), `indexer::animation_flag`): a PNG or WebP by its header (`media_header::read_is_animated`: a PNG's chunks are walked by their lengths to `acTL` or the first `IDAT`, at most 64; a WebP's first chunk is read), every other format `0`. A header that cannot be read leaves the flag NULL; like the dimensions it is optional metadata, so it changes neither `failed` nor the root's completeness. GIFs and videos get no flag (a GIF is always a candidate to play).

Rows without a flag (indexed before the column existed, restored from a bundle without it, or whose header could not be read) are filled by `usecases::assets::backfill_animation_flags_service`, which the client runs batch after batch after the startup scan, after every scan and after a restore (`media_tagger_client::animation_backfill`, one run at a time). A batch marks the rows of other formats `0` without reading a file, reads the headers of up to 512 PNG and WebP rows after a cursor outside a transaction, and writes them in one transaction, each only while the row has no flag and shows the fingerprint it was read for, so a row a scan changed meanwhile keeps the scan's value. It takes an operation permit and yields to user writes, but no workflow lock: a scan and the backfill do not wait for each other, and the maintenance gate keeps backup and restore out. A batch that made a picture animated bumps the revision in its transaction; a file that cannot be read stays NULL and is read again by the next run. Videos receive a best-effort duration in milliseconds from the thumbnail module: a pure-Rust single-file header parser reads ISO BMFF (`MP4`/`MOV` `moov`/`mvhd`), Matroska/WebM (`Segment`/`Info`/`Duration`), and single-RIFF AVI (`hdrl`/`strh`/`avih`) headers first; when the container header cannot be parsed unambiguously (e.g. fragmented MP4, OpenDML AVI, streaming WebM, or other formats), matching `ffprobe` candidates are tried, then ffmpeg stderr parsing is used as a fallback. Each tool invocation has a 12-second timeout. A missing tool, timeout, non-zero/invalid probe result, or unparseable duration leaves `duration_ms` absent and still does not fail indexing. Both the native header parser and the tool fallback read only single-file local containers, so a playlist, manifest or script named as a video gets no duration ([ADR 0028](../adr/0028-media-tools-open-only-the-file-they-are-given.md)). See [thumbnails](thumbnails.md) for the shared media-tool behavior.

## Incremental pipeline and limits

Each valid root is processed as one streaming pipeline:

1. A per-root generation is derived from the current Unix timestamp in nanoseconds, capped at `i64::MAX`; the root's zero-based position is added with saturation.
2. The discovery thread walks supported files, reads their fingerprints, and accumulates discovery batches of at most **512** files.
3. One SQL query per discovery batch fetches existing fingerprints by exact paths together with whether `asset_scan_roots` already maps each asset to the current root (`list_asset_fingerprints_for_root_paths`). An unchanged `(kind, size_bytes, modified_at_ns)` asset bypasses metadata probing and records its ID in an in-memory `SeenAssetIds` bitset; only unchanged assets missing a mapping for this root (for example, a newly added overlapping root) are queued for a mapping write (`touch_scan_root_assets`). Everything else enters the worker task queue.
4. The task queue is a bounded synchronous channel with capacity **1,024**. The scan starts `min(available_parallelism, 8)` workers, with a minimum of one; the current streaming call supplies an unknown/unbounded file count, so the discovered count does not reduce this number. Workers share the task receiver and inspect files concurrently. The result channel is also bounded, at **1,544** entries (`1,024 + 512 + 8`), so workers apply backpressure instead of accumulating unbounded metadata.
5. Missing root mappings are flushed when their accumulator reaches **512**, with a final flush after discovery; unchanged assets that already have a mapping for the root incur zero database writes. Successful changed/new results commit in transactions of at most **512** assets. Each changed upsert writes the asset metadata, exact nanosecond fingerprint, and `(asset_id, root_path, generation)` mapping, and records the asset ID in `SeenAssetIds`.

   Touch, batch and prune transactions are `BEGIN IMMEDIATE`. Before each one, the scan yields to pending user metadata writes (favorite, tags, groups) for at most 250 ms; see [database connection policy](database.md#database-location-and-connection-policy).
6. During discovery, ready worker results are drained so database writes and indexing overlap the walk. After discovery, the sender is closed, remaining missing-mapping touches and worker results are consumed, the last partial write batch is committed, and all workers are joined.
7. Only a complete root enters stale-mapping pruning: a read-only covering scan of `asset_scan_roots` (`list_scan_root_asset_ids`) diffs stored IDs against `SeenAssetIds` in memory, so a root with no vanished files takes no write lock and performs zero writes. Only vanished IDs are passed to `prune_scan_root_asset_ids`. After all supplied roots, any uncovered changed batch triggers one final revision bump, and `PRAGMA optimize` runs once if any database write occurred. An unchanged rescan performs zero database writes and leaves the library revision unchanged.

The whole scan uses one pooled connection. `scan_folder` and `rescan_all_roots` return the connection they used to register or list roots before the pipeline starts.

Changed-file batches throttle revision bumps (`ScanRevisionThrottle`):

- the first committed batch bumps inside its transaction;
- later batches bump at most once per second (`SCAN_REVISION_INTERVAL`);
- a prune that removes assets bumps in its own transaction;
- the final bump after all roots runs only if an unbumped changed batch remains (so an unchanged rescan leaves the revision untouched).

Touches do not bump because they change only root membership, which queries do not read. If the scan returns an error or panics after committing an unbumped batch, the writer bumps once on the way out (best effort). Query sessions and duplicate snapshots live only in process memory, so this keeps a running gallery from rebuilding its session on every batch without leaving it stale after the scan. With `MEDIATAGGER_PERF=1`, the `[perf] name=scan` line reports `revision_bumps`, `user_write_yields` and `yield_ms`.

`ScanSummary.indexed` includes both unchanged files verified for the root (with or without a missing-mapping touch) and changed/new files successfully written. It is therefore a processed-success count, not a count of newly inserted or materially changed rows.

## Root generations, overlap, and cleanup

`asset_scan_roots` is the ownership/membership relation between one asset and every root that has seen it. Its primary key is `(asset_id, root_path)`, and `last_seen_generation` records the generation when the mapping was inserted or last touched for that root. Both foreign keys cascade: deleting an asset removes all mappings, and deleting a root removes that root's mappings.

This relation makes overlapping roots safe. If both `/media` and `/media/photos` discover the same exact asset path, the single `assets` row receives two mappings (scanning a newly added overlapping root touches only the missing mapping without re-indexing the unchanged asset). Completing a later scan of one root diffs that root's stored mappings (`list_scan_root_asset_ids`) against the in-memory `SeenAssetIds` bitset and deletes only that root's vanished mappings via `prune_scan_root_asset_ids` ([ADR 0092](../adr/0092-zero-write-rescans-and-conditional-final-scan-revision.md)). The asset row is deleted only when no mapping from any root remains. Root removal follows the same orphan rule.

A root is complete only when all of these are true:

- `WalkDir` reported no traversal errors;
- every supported discovered file produced a fingerprint; and
- every queued changed/new file produced an indexed item.

For a complete root, the scan reads that root's mapped IDs (`list_scan_root_asset_ids`) and filters out every ID recorded in `SeenAssetIds` in memory. When no stale IDs remain, pruning takes no write lock and performs zero database writes. When stale IDs are found, `prune_scan_root_asset_ids` transactionally deletes only those mappings for that root; only when that deletes at least one mapping does it go on to delete globally orphaned assets, delete thumbnail failures for missing assets, remove orphan tags, and conditionally bump the revision when an asset row was removed. Those three sweeps read the whole library, so a complete root with no stale mapping skips them: such a prune cannot have orphaned anything, and its cost stays proportional to the root ([ADR 0025](../adr/0025-non-utf8-paths-skip-and-prune-sweeps-gated-on-stale-mappings.md)). An orphan that arose some other way (for example an unmapped legacy row) is removed by the next prune that does delete a mapping, or by root removal, which always sweeps. A revision failure rolls back that prune. `ScanSummary.removed` counts deleted asset rows, not stale mappings. For a partial root, pruning is skipped entirely, so older mappings and assets are preserved; successful missing-mapping touches and upserts from that same partial pass remain committed.

Complete-root pruning does not delete thumbnail files belonging to assets removed by a completed scan. In contrast, explicit root removal collects orphan thumbnail paths in its database transaction and tries to delete those files afterward.

## Progress and results

Scanning reports `ScanProgress` through the core's `ProgressSink`; the backend publishes it on the client's shared progress stream (`media_tagger_client::progress`), described with the [Backend port contract](../architecture/system-overview.md#the-backend-port-and-the-model-convention). Its fields are `{ phase, processed, total, message }`; delivery cannot fail an operation, and there is no request ID or sequence number.

| Phase | When it is emitted |
| --- | --- |
| `scan-empty` | Once when no roots are supplied, with zero counts. |
| `scan-skip` | Once for each missing/non-directory stored root; counts are the root position and number of roots. |
| `counting` | Every 100 discovered supported files while walking. Both `processed` and `total` are the current, still-growing discovered count. |
| `scanning` | While consuming changed-file results, every 100 processed files and at the end of the changed queue. `processed` includes unchanged touches plus completed changed tasks; `total` is the final supported-file discovery count. A root with no queued changes may emit no `scanning` event. |
| `cleanup` | Once after each valid root, reporting either completed cleanup and its removed count or partial completion and the warning count. |

`ScanSummary.completion` is `complete` unless at least one supplied root is invalid or at least one valid root is partial. `failed` adds invalid-root skips, traversal errors, fingerprint failures, and failed worker results; skipped non-UTF-8 paths are not failures. `removed` sums assets orphaned by complete-generation pruning. The call's result, not progress delivery, is the completion signal.

## Concurrency, failure, and commit boundaries

`scan_folder` and `rescan_all_roots` are blocking calls (traversal, probing, thread coordination, and SQLite work) that the client runs on its executor. Both hold the process-wide scan mutex for the entire workflow, so they cannot overlap another scan or a combined destructive operation. A lightbox delete does not queue behind a running scan; it is rejected at once with a busy-library message ([ADR 0022](../adr/0022-lightbox-delete-fails-fast-during-a-scan.md)). Root removal also holds the exclusive thumbnail lock because it deletes thumbnail files. Adding and listing roots take no workflow lock and can overlap a running scan. The broader lock order is documented in [system architecture](../architecture/system-overview.md).

The scan is not one database transaction. Missing-mapping touches, each changed write batch, each complete-root `SeenAssetIds` prune, the conditional final revision bump, and optimization (when any write occurred) have separate commit boundaries. Consequently:

- a warning-level traversal, fingerprint, or per-file indexing failure returns a successful partial summary; completed batches remain stored and stale cleanup for that root is skipped;
- a hard database, queue, worker-disconnect, thread-spawn, or worker-panic error fails the call; earlier transactions remain committed, later roots are not processed, and the final revision bump and optimization may not run;
- a final revision-bump failure can leave earlier touch/write transactions committed. Destructive prunes carry their own transactional bump. Changed write batches committed within a second of the previous bump do not, so the scan retries one bump on its error path;
- an optimization failure happens after the revision bump and turns the call into an error even though scan data and the new revision are already committed; and
- explicit root removal commits its database deletion and revision together before best-effort thumbnail deletions.

Errors reach the client as strings (`BackendError`). A call whose executor task panics is reported as `scan worker failed: ...` (manual scans) or `startup scan worker failed: ...`; internal scan-worker disconnection and panic paths of the pipeline have their own string messages. There is no rollback spanning SQLite, source metadata reads, external video tools, and thumbnail files.

## Known limitations

- Path normalization is string cleanup, not canonicalization. Relative paths, case variants, dot segments, symlinks, and aliases can produce duplicate logical roots or fail exact path/mapping comparisons.
- Root-prefix SQL escapes `%`, `_`, and `^`, but textual path aliases can still create distinct roots and mappings. Canonicalization is not part of scan-root normalization.
- Symlinked files and directories are intentionally absent from discovery; no option exposes follow-links behavior.
- Files with non-UTF-8 paths are never indexed. The only signal is a capped stderr warning; the scan summary and the Settings status do not mention them.
- Extension-only kind detection can admit corrupt or mislabeled files. Image dimensions and video duration are optional, and their probe failures do not contribute to `failed` or partial completion.
- A same-second file change clears its stored thumbnail reference through the precise scan fingerprint. Thumbnail-failure markers still use seconds, so a previous failure can remain current after that change; see [thumbnail limits](thumbnails.md#known-limitations).
- Generation values come from wall-clock time rather than a persistent monotonic sequence. The scan mutex prevents simultaneous scans in one process, but uniqueness is not enforced by SQLite.
- Scan pruning removes database rows but does not delete their thumbnail files. Reindexing a file whose whole-second modification time changed also clears the database thumbnail path without deleting the old file. Root removal does delete recorded thumbnails, but only best-effort after the database commit; failed deletions are not returned as errors.
- Progress is best effort, shared with other workflows, uncorrelated, and uneven for small or unchanged roots. Human-readable messages are not a stable API.
- The scan is not one transaction. Destructive prunes invalidate sessions atomically. Changed batches invalidate them at most one second later, or at the scan's end or failure. A hard failure can still leave an intentionally partial sequence of committed batches; there is no resume journal or cancellation mechanism.
- While a scan runs, an open gallery session can miss new rows, or show a changed row at its old position, for up to about one second.
- Current focused tests do not execute the full `scan_roots` pipeline with batch-boundary failures, worker panic/disconnect, or revision/optimization fault injection. Overlapping roots, a partial root that keeps its rows and the prune of a complete root are covered (`tests/core/backend_runtime.rs`).

## Safe change checklist

1. When adding a media type, update extension-to-kind detection, decide whether dimensions or duration apply, verify the client's kind handling (search, gallery chips, lightbox) and thumbnail behavior, and update the [Backend port contract](../architecture/system-overview.md#the-backend-port-and-the-model-convention) if the kind vocabulary changes.
2. Preserve one stable path-identity policy across normalization, asset upserts, exact batch lookups, root mappings, migration/backfill SQL, removal, and the client's path handling. Test filesystem roots, trailing separators, slash direction, case/alias behavior, and root names containing SQL wildcard characters.
3. Treat fingerprint changes as cache-invalidation changes. Keep incremental comparison, stored fields, thumbnail versioning, and thumbnail-failure versioning aligned; include a same-second/nanosecond-only modification test.
4. Preserve bounded backpressure and transactional batch sizes deliberately. If changing worker, queue, or batch limits, test zero/small inputs, more files than each boundary, slow workers, worker failure, and result-channel shutdown.
5. Keep discovery completeness explicit. Every new warning/failure source must either make the root partial or be documented as optional metadata; never run destructive generation pruning when any directory or supported file may have been missed. The one documented exception is a path that cannot be stored at all (non-UTF-8), because no row can exist for it.
6. For root-ownership changes, test parent/child and duplicate-spelling overlaps, rescanning each root in both orders, removing one root, removing the last root, and ensuring only globally orphaned assets/tags/failures are deleted.
7. Keep mutation and revision semantics aligned with [database persistence](database.md). Add fault tests at touch, upsert-batch, prune, revision, and optimize boundaries if those boundaries change.
8. Keep blocking work off the UI thread (on the client's executor), scan serialization under the shared lock helper, and the combined lock order as scan then exclusive thumbnail. Consider concurrent backend calls with unlocked add/list operations.
9. Keep progress phases and result fields synchronized with the core models, the `Backend` port (`media_tagger_client::backend`), the client's progress handling (`media_tagger_client::progress`, `settings/progress.rs`), and the [Backend port contract](../architecture/system-overview.md#the-backend-port-and-the-model-convention). Consumers must not depend on display messages.
10. Review thumbnail cleanup whenever scan pruning or root removal changes. Database orphan deletion and filesystem cleanup need separate assertions because they have different failure semantics.

### Relevant existing tests

- `src-gpui/crates/media_tagger_core/src/utils/paths.rs` covers whitespace trimming, trailing Unix separators, and filesystem-root preservation.
- `src-gpui/crates/media_tagger_core/src/media_header.rs` covers the header parser (APNG with and without enough frames, `acTL` after `IDAT`, a large `iCCP` skipped, the chunk limit, a cut header, WebP flag, `ANIM`, `VP8 ` and `VP8L`); `db/animation_flags.rs` covers the indexer's flag per format, the upsert keeping or replacing it, `preview_path` for 1, 0 and NULL, the column added to a database without it, the backfill's marking without a read, its fingerprint condition and its revision only for a `1` in the same transaction, and backup validation with and without the column; `usecases/assets.rs` runs the backfill to its end with a missing file; `backend_integration` (`animation_flag_backfill`) turns a session stale and refreshes it to the APNG's path.
- `src-gpui/crates/media_tagger_core/src/indexer.rs` covers case-insensitive supported extensions, recursive supported-file collection, success/failure (with its warning) for existing versus missing files, skipping non-UTF-8 file and folder names without a partial report, and the per-root warning cap.
- `src-gpui/crates/media_tagger_core/src/services/scan_service.rs` covers worker-count resolution, the empty summary, root validity, the older prefix-based stale cleanup helper, the revision throttle, the error-path bump, and a real scan of 20 files in batches of 8, three batches through `scan_roots_in_batches` (one checked-out connection, bump count bounded by elapsed seconds; the test also pins the production batch `SCAN_DB_BATCH_SIZE` of 512).
- `src-gpui/crates/media_tagger_core/src/usecases/scan.rs` also runs `scan_folder_service` and `rescan_all_roots_service` with a progress sink that checks they hold one connection.
- `src-gpui/crates/media_tagger_client/src/startup_scan.rs` covers the launch snapshot (only enabled roots, handed out once under contention), observers sharing the running scan and later callers replaying it, retained failures and worker panics without a retry, the first terminal result staying, and a launch with no enabled roots never scanning; `backend/core_tests.rs` covers the startup scan on the real core (launch snapshot, one scan for concurrent callers, replay).
- `src-gpui/crates/media_tagger_core/src/usecases/scan.rs` covers rejecting an invalid root, persisting a valid normalized root, explicit root removal deleting an orphan asset and its thumbnail, and, with a parent and a child root, that removing either deletes only the assets no other root maps (with their thumbnails), keeps the tags of the rest and bumps the revision only when it removed an asset. `db.rs` checks that a failed revision bump keeps the removed root, its mappings and its assets.
- `src-gpui/crates/media_tagger_core/src/db.rs` covers escaped root-prefix boundaries, both low-level thumbnail preservation and precise-fingerprint reference release, the prune's conditional revision bump and its rollback, and that a prune without a stale mapping skips the orphan sweeps while one with a stale mapping still runs them.
- `src-gpui/crates/media_tagger_core/src/thumbs.rs` covers ffprobe/ffmpeg duration parsing and related duration/seek edge cases; these are parser tests rather than live-tool scan integration.
- `src-gpui/crates/media_tagger_core/tests/core/backend_integration.rs` and `src-gpui/crates/media_tagger_core/tests/core/backend_e2e.rs` exercise scan-root persistence as part of library clear and data workflows. `backend_integration` (`scan_prune_with_non_utf8_names`) also runs the full `scan_roots` pipeline three times over a root holding a non-UTF-8 name: every scan is complete, the row and orphaned tag of a file deleted outside the app are pruned, and an unchanged rescan leaves an unrelated unmapped row alone.
- `src-gpui/crates/media_tagger_core/tests/core/backend_runtime.rs` runs a real scan across batch boundaries with overlapping roots, then a rescan with a missing root that reports partial. `a_partial_root_and_an_unreachable_root_keep_their_rows` makes roots with indexed, tagged rows partial: an unreadable subfolder (skipped when permissions are not enforced, as for root) and a root renamed away both report `Partial` with nothing removed and every row and tag kept, and once the root scans completely a deleted file is pruned.

Run the focused Rust unit tests plus the repository's backend integration suite after scanning changes. Tests that require actual filesystem traversal, timestamp resolution, permissions, symlinks, or media tools should assert the intended complete-versus-partial outcome.
