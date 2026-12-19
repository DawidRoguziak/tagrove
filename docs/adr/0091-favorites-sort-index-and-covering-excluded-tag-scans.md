# 0091: Partial favorites sort index, four-index group rebuild, and covering excluded-tag scans

- Status: Accepted
- Date: 2026-12-19
- Areas: database schema, query sessions, media groups, search
- Related: [database persistence](../subsystems/database.md), [library query and gallery](../subsystems/library-query-and-gallery.md), [ADR 0004](0004-trigger-maintained-gallery-sort-keys.md), [ADR 0026](0026-set-based-ranged-group-write-with-index-rebuild.md), [ADR 0078](0078-meta-tag-search-semantics.md)

## Context

[ADR 0004](0004-trigger-maintained-gallery-sort-keys.md) gave unfiltered gallery queries a covering scan over `idx_assets_sort_key`, while filtered queries loaded matching rows unordered and recomputed group bucket ordering in Rust. [ADR 0078](0078-meta-tag-search-semantics.md) expressed excluded-tag filters as `a.id NOT IN (SELECT asset_id FROM asset_tags WHERE tag_id IN (SELECT id FROM excluded))`.

Two common large-library queries still paid unnecessary cost at 1,000,000 assets:

- **Favorites-only queries** scanned `assets` by `is_favorite` and re-sorted all matching rows in Rust even though favorites share the same gallery order key as `idx_assets_sort_key`.
- **Excluded-tag-only and favorites+excluded-tag queries** evaluated SQLite `NOT IN` B-tree probes against every row during full-table scans and then re-sorted the surviving 600k–900k rows in Rust, even though almost all surviving rows are already in stored `idx_assets_sort_key` / `idx_assets_favorites_sort` order (only media groups whose newest matching member was excluded are displaced).

Meanwhile, adding a fourth `assets` index on the sort-key columns adds another index updated per row during large ranged media-group writes ([ADR 0026](0026-set-based-ranged-group-write-with-index-rebuild.md)).

## Options considered

1. **Keep ADR 0004 / ADR 0078 query execution unchanged.** Leaves favorites and excluded-tag scans doing full in-memory re-sorts and per-row SQLite `NOT IN` probes. Rejected.
2. **Add `idx_assets_favorites_sort` without including it in `GROUP_WRITE_INDEXES`.** Fast favorites queries, but large ranged group writes would maintain the favorites index row by row while rebuilding the other three, risking lock-hold regressions on heavily favorited libraries. Rejected.
3. **Add `idx_assets_favorites_sort`, include it in a four-entry `GROUP_WRITE_INDEXES`, and stream covering sort-key scans with a Rust `ExcludedIdSet` anti-join (chosen).** Preserves exact ADR 0004 filtered group ordering and ADR 0078 meta-tag closure semantics while avoiding redundant sorting and SQLite `NOT IN` probes.

## Decision

- **Partial covering favorites index (`src-gpui/crates/media_tagger_core/src/db/schema.rs`):** `init_schema` creates `idx_assets_favorites_sort` on `assets(sort_bucket_time DESC, sort_bucket_id DESC, sort_group_null_order, media_group_order, modified_at DESC, id DESC) WHERE is_favorite = 1`.
- **Four-index group-write rebuild (`db/schema.rs`, `db/mutations.rs`):** `GROUP_WRITE_INDEXES` expands from three to four entries (`idx_assets_group_normalized`, `idx_assets_group_bucket`, `idx_assets_sort_key`, `idx_assets_favorites_sort`). `with_group_write_indexes_rebuilt` drops, recreates, and restores `sqlite_stat1` rows for all four indexes inside the transaction whenever a ranged media-group write meets ADR 0026's rebuild threshold.
- **Covering sort-key scans and Rust `ExcludedIdSet` (`db/queries.rs`):**
  - When a filtered query has no included tags, no kind filter, and no meta filter (i.e. favorites-only, excluded-tags-only, or favorites + excluded tags), `filtered_order_query` selects `FilteredOrderStrategy::CoveringSortKey { has_groups }`.
  - SQL streams `ORDER BY sort_bucket_time DESC, ...` directly from `idx_assets_favorites_sort` (when `favorites_only`) or `idx_assets_sort_key` without a `NOT IN` predicate.
  - When excluded tags are present, a separate recursive-CTE query (`ExcludedIdQuery`) loads the excluded asset IDs of the meta-tag closure into `ExcludedIdSet` (a dense bitset covering `0..=MAX_BITSET_ASSET_ID` where `MAX_BITSET_ASSET_ID = 32_000_000`, with a `HashSet<i64>` overflow for negative or larger IDs), and the streaming loop skips matching IDs in Rust.
  - When `has_groups` is `false` (checked in O(1) via `idx_assets_group_bucket`), surviving rows are already in final order and build timeline sections in one pass. When `has_groups` is `true`, contiguous bucket runs whose surviving `(max_time, max_id)` match `(sort_bucket_time, sort_bucket_id)` stay in place; only buckets displaced by filtering are sorted and merged back in exact ADR 0004 order.
  - Queries with included tags, kind, or meta filters continue to use SQLite's uncorrelated `NOT IN` exclusion and `ZeroGroups` or `General` Rust ordering.

## Consequences

- Favorites-only and excluded-tag gallery queries stream from covering indexes and skip sorting untouched rows, while preserving bit-for-bit ADR 0004 filtered group order and ADR 0078 meta-tag closures.
- New invariant: `GROUP_WRITE_INDEXES` holds all four sort/group indexes (`db/schema.rs`); both `init_schema` and `with_group_write_indexes_rebuilt` share the same SQL constants.
- `ExcludedIdSet::contains` must guard its bitset lookup with `(0..=MAX_BITSET_ASSET_ID).contains(&id)` matching `insert`, so IDs `32_000_001..=32_000_063` in the boundary word probe `overflow` (covered by `db::queries::tests::excluded_id_set_handles_overflow_in_boundary_word`).
- Additive schema change: `SCHEMA_VERSION` and `performance_schema_version` are unchanged; existing backups remain compatible and receive `idx_assets_favorites_sort` on `init_schema`.
