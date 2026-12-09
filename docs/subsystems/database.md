# Database persistence

Implementation entry points: [schema and SQL](../../src-gpui/crates/media_tagger_core/src/db.rs), [connection pool](../../src-gpui/crates/media_tagger_core/src/services/db_pool.rs), [query manager](../../src-gpui/crates/media_tagger_core/src/services/asset_query_service.rs).

This page owns SQLite schema, migrations, derived fields, SQL filters/order, and revision transactions. [Architecture](../architecture/system-overview.md#in-process-locking-policy) owns startup and lock ordering, the [Backend port](../architecture/system-overview.md#the-backend-port-and-the-model-convention) and the core use cases own input validation, and [data safety](data-safety-and-portability.md) owns filesystem recovery. Query cache mechanics belong in [library query and gallery](library-query-and-gallery.md).

## Database location and connection policy

Each profile owns its `media.db`. `AppState.database` owns a `DatabaseRuntime` with admission, a connection pool, and query sessions. An operation enters admission once. Its cloneable `OperationPermit` stays with its connections and child workers; an idle pooled connection owns no permit. Dropping a checkout removes its SQLite progress callback before returning an autocommit connection to the pool.

The pool opens at most eight connections. Ordinary `connection()` checkouts may hold at most six at once. The other two are reserved for `user_write_connection()`, which the favorite, tag and media-group use cases (single and bulk) use. Both kinds wait at most five seconds for a free checkout and then fail with a busy error.

User writes also get priority over background writers ([ADR 0002](../adr/0002-backend-write-priority-and-scan-revisions.md)):

- While a user-write checkout is alive, it holds a ticket.
- Scan batches, touches, prunes and bulk thumbnail publications call `yield_to_user_writes()` before each transaction. They wait while any ticket exists, at most 250 ms per transaction.
- The user-write connection polls a busy write lock every millisecond within the usual five-second budget, instead of SQLite's default backoff, which reaches 100 ms naps and can miss every gap between back-to-back batches.
- Dropping the checkout restores the ordinary busy timeout before the connection returns to the idle pool.

`DatabaseRuntime::checked_out_connections()` reports current checkouts for tests and diagnostics. With `MEDIATAGGER_PERF=1`, `set_asset_favorite` and `set_asset_tags` log their pool wait and write time (`[perf] name=… pool_wait_ms=… write_ms=…`).

Maintenance closes admission, waits for admitted operations and their workers to finish, closes idle connections, clears query sessions, then takes the scan mutex and exclusive thumbnail lock. Already admitted work can open connections while maintenance is waiting. New work waits outside the workflow locks. Bundle services require a maintenance permit for live database access. Startup and isolated staging/fixtures use untracked connections.

Ordinary connections use WAL, `synchronous=NORMAL`, foreign keys, `temp_store=MEMORY`, a 64 MiB page-cache target, a 256 MiB mmap limit, and a five-second SQLite busy timeout (a user-write checkout keeps the five-second budget but polls every millisecond). The page cache grows only with use, and reads through mmap bypass it, so eight connections do not reserve eight full caches. File-mutation journals and source-mutation commits use separate `synchronous=FULL` connections that never enter the idle pool. Startup recovery also uses FULL. This durability choice follows [SQLite's synchronous documentation](https://www.sqlite.org/pragma.html#pragma_synchronous). Restore path staging selects `temp_store=FILE`; CSV staging uses a separate automatically deleted disk database with a 2 MiB page-cache target.

`db.rs` exposes the shared row types and compatibility API. SQL lives in `db/connections.rs`, `schema.rs`, `queries.rs`, `mutations.rs`, `scan_membership.rs`, `thumbnails.rs`, and `query_revisions.rs` (library revision markers). Services coordinate these SQL functions with explicit runtime permits and progress sinks. Every call is blocking: the client's `Backend` port runs it on its executor, never on the UI thread.

## Schema

`assets` is the central row for one indexed path.

| Column | Contract |
| --- | --- |
| `id` | `INTEGER PRIMARY KEY AUTOINCREMENT`; stable database identity used by mappings and the `Backend` port. |
| `path` | Required and globally unique. Source media remains outside app data. |
| `file_name` | `TEXT NOT NULL DEFAULT ''` in a created schema and in the legacy column addition; basename derived from `path`. A library that an earlier build migrated from the legacy shape keeps a nullable declaration ([ADR 0015](../adr/0015-restore-tolerates-unresolved-thumbnails-and-nullable-file-name.md)). Stored values are never null or blank. |
| `kind` | Required media kind (`image`, `gif`, or `video` in normal indexed data). |
| `size_bytes`, `modified_at` | Required source metadata. Thumbnail identity also includes source size and precise mtime; failure eligibility uses `record_version`. |
| `width`, `height`, `duration_ms` | Optional extracted media metadata. |
| `is_animated` | Optional `INTEGER CHECK(is_animated IN (0, 1))` ([ADR 0067](../adr/0067-animated-webp-and-png-told-by-their-header-at-indexing.md)): for kind `image`, `1` when a PNG or WebP declares an animation in its header (`acTL` with more than one frame, `ANIM` or the VP8X flag), `0` for a still one and every other format of the kind. NULL while unknown (a header that could not be read, a row indexed before the column) and for `gif` and `video`. Written by the indexer and by the backfill `backfill_animation_flags_service`; an upsert without a value keeps the flag of an unchanged file. A `1` puts the path in `preview_path`. |
| `thumb_path` | Optional path to a generated thumbnail. |
| `is_favorite` | Required integer boolean, default `0`. |
| `media_group_key`, `media_group_order` | Optional display key and optional numeric order within a group. |
| `fingerprint_mtime_ns` | Required nanosecond-resolution scan fingerprint, default `0`. |
| `tag_count` | Required denormalized count, default `0`. |
| `file_name_key` | Required lowercase filename lookup key, default `''`. |
| `media_group_key_normalized` | Optional lowercase, trimmed group lookup key. |
| `indexed_at` | Required Unix timestamp, defaulting to `unixepoch()`; refreshed by asset upsert. |
| `sort_bucket_time`, `sort_bucket_id`, `sort_group_null_order` | Derived ordering keys, maintained by triggers ([ADR 0004](../adr/0004-trigger-maintained-gallery-sort-keys.md)). For a group member they hold the whole group's newest `modified_at`, its highest ID, and `media_group_order IS NULL`; for a singleton `(modified_at, id, 0)`. `sort_bucket_id` is a unique integer bucket identity. Nullable only so `ALTER TABLE` can add them; the backfill fills every row. |
| `record_version` | Required monotonic file-record version, default `1`; increments when scan upsert changes source fingerprint fields and when an application rename changes path identity. Duplicate mutation inputs use it with the expected path as a compare-and-swap guard. |

The remaining tables are:

| Table | Columns and relationships |
| --- | --- |
| `tags` | `id INTEGER PRIMARY KEY AUTOINCREMENT`; `name TEXT NOT NULL UNIQUE COLLATE NOCASE`. Case-insensitive uniqueness prevents two tag rows that differ only by case. |
| `asset_tags` | Composite primary key `(asset_id, tag_id)`. Both columns are required foreign keys; deleting an asset or tag cascades to the mapping row. This is the many-to-many asset/tag relationship. |
| `scan_roots` | `path TEXT PRIMARY KEY` plus `auto_scan_on_startup INTEGER NOT NULL DEFAULT 0 CHECK(auto_scan_on_startup IN (0, 1))`. No creation timestamp is stored. |
| `asset_scan_roots` | Composite primary key `(asset_id, root_path)` plus required `last_seen_generation`. Both foreign keys cascade, so deletion of either the asset or root removes the mapping. One asset can remain owned by another overlapping root. |
| `thumbnail_failures` | One row per `asset_id`, with required `failure_count`, optional `last_error`, required `last_failed_at`, required `asset_modified_at`, and required `source_record_version`. It deliberately has no declared foreign key; database helpers remove orphaned and source-version-stale rows. |
| `library_metadata` | Integer values keyed by text. The reserved dependency namespace is `query_revision:`, described below. Other reserved rows are `revision` (initially `1`) and `performance_schema_version` (initially `0`, migrated to `4`). A `sort_keys_deferred` row exists only inside a bulk writer's transaction (see [ordering](#gallery-and-media-group-ordering)). It has no foreign-key relationships. SQLite `application_id` and `user_version` separately identify the application and complete schema generation; neither replaces these runtime/backfill rows. |
| `tag_categories` | `id INTEGER PRIMARY KEY AUTOINCREMENT`; `name TEXT NOT NULL UNIQUE COLLATE NOCASE` (display name, may hold spaces); `position INTEGER NOT NULL` (order of the category fields); `text_color`, `bg_color` nullable `INTEGER` (`0xRRGGBBAA`, the default of the category's tags). Schema version 4 ([tag definitions](#tag-definitions-and-the-orphan-rule)). |
| `tag_meta` | One row per *defined* tag: `tag_id INTEGER PRIMARY KEY` → `tags(id) ON DELETE CASCADE`; `category_id` nullable → `tag_categories(id) ON DELETE SET NULL`; nullable `text_color`, `bg_color` (`0xRRGGBBAA`, `NULL` = the look of the theme). |
| `tag_icons` | `tag_id INTEGER PRIMARY KEY` → `tag_meta(tag_id) ON DELETE CASCADE`; `png BLOB NOT NULL` (at most `db::MAX_TAG_ICON_BYTES`, 256 KiB, and a 32 by 32 PNG: backup validation reads the IHDR); `version INTEGER NOT NULL`. Separate from `tag_meta` so that listing tags reads no BLOB. |
| `tag_links` | `(tag_id, meta_tag_id)` primary key, both → `tags(id) ON DELETE CASCADE`, `CHECK (tag_id <> meta_tag_id)`: `tag_id` has the meta-tag `meta_tag_id`. Links never form a cycle. |
| `pending_file_operations` | Durable source-file recovery journal keyed by `(operation_id, asset_id)`, storing action, original/staging/final paths, and a `committed` flag set in the same transaction as asset mutation/revision. It deliberately survives asset deletion, scan-root removal, clear-library, and bundle restore, and is reconciled at startup; a committed delete's row is dropped only when its staging file is verifiably gone ([data safety](data-safety-and-portability.md#file-mutation-commit-and-recovery)). A bundle never contains rows (export and backup validation reject them); restore copies the live rows into the database it installs, so a row can name an `asset_id` and paths the restored library does not know ([ADR 0030](../adr/0030-restore-carries-the-live-file-mutation-journal.md)). |

Deleting an `assets` row automatically removes `asset_tags` and `asset_scan_roots`. Deleting a `scan_roots` row automatically removes its root mappings. Deleting a `tags` row removes its `tag_meta`, `tag_icons` and `tag_links` rows; deleting a category leaves its tags without a category. Tags are not deleted by cascade when their final asset mapping disappears; they are deleted only under the [orphan rule](#tag-definitions-and-the-orphan-rule): tag replacement deletes only removed candidate IDs the rule allows, and asset removal, imports, clear-library, and maintenance run the library-wide sweep. Thumbnail failures likewise require explicit cleanup because they are not foreign-keyed.

Schema version 2 adds the startup-scan preference to `scan_roots`. Initialization adds the column to older schemas with false for all existing roots and preserves values on repeated initialization. Preference writes neither scan nor bump the library revision. Root insertion uses conflict-do-nothing, preserving the existing flag; removing and adding a root again restores the false default.

Schema version 3 adds `thumbnail_failures.source_record_version`. Migration discards legacy failure markers because their precise source version cannot be established; assets and metadata remain intact. Versions 3 and 4 validate that column in a backup. New bundles preserve the startup-scan flag, including root remapping; old bundles migrate to false.

Schema version 4 adds the four tables of [tag definitions](#tag-definitions-and-the-orphan-rule) and changes no existing table ([ADR 0076](../adr/0076-tag-definitions-schema-version-4-and-the-orphan-rule.md)). `init_schema` creates them on an older library, whose tags stay tags without a definition. A build of version 3 or earlier refuses a version-4 library and backup; there is no way back. Backup validation accepts current version 4, identified versions 1 to 3, and the existing unmarked legacy format. Version 1 retains all previous structure/data checks and migrates only after staging validation. Versions 2 to 4 additionally validate the startup-scan preference's declared integer type, required column, and boolean values.

## Indexes

In addition to primary-key and unique indexes created by SQLite, initialization creates all of the following:

| Index | Definition / purpose |
| --- | --- |
| `idx_tags_normalized_name` | Non-unique `tags(lower(trim(name)))`; bounds legacy canonicalization lookups to matching rows. Created on every initialization when absent, including existing databases, without changing schema or backup versions. |
| `idx_thumbnail_failures_last_failed_at` | `thumbnail_failures(last_failed_at DESC)` |
| `idx_assets_file_name` | `assets(file_name COLLATE NOCASE)` |
| `idx_assets_gallery_kind_favorite` | `assets(kind, is_favorite, modified_at DESC, id DESC)` |
| `idx_assets_tag_count` | `assets(tag_count, modified_at DESC, id DESC)` |
| `idx_assets_group_normalized` | `assets(media_group_key_normalized, modified_at DESC, id DESC)` |
| `idx_assets_file_name_key` | `assets(file_name_key, modified_at DESC, id DESC)` |
| `idx_asset_tags_tag_asset` | `asset_tags(tag_id, asset_id)` |
| `idx_asset_scan_roots_generation` | `asset_scan_roots(root_path, last_seen_generation, asset_id)` |
| `idx_tag_links_meta` | `tag_links(meta_tag_id, tag_id)`; the links that name a tag as meta-tag (the orphan rule, and the meta-tag closure of stage 3 of the tags-v2 plan). |
| `idx_tag_meta_category` | `tag_meta(category_id)`; the tags of a category. |
| `idx_tag_icons_version` | `tag_icons(tag_id, version)`; covers the icon version, so a list of tags (`list_tags`, `list_tag_definitions`) reads it without the icon's bytes (`INDEXED BY` in `db/tag_catalog.rs`; a unit test pins the plan). `init_schema` drops and recreates it on every start, so a restored backup that holds another index of that name cannot make the `INDEXED BY` statements fail to prepare. |
| `idx_assets_sort_key` | `assets(sort_bucket_time DESC, sort_bucket_id DESC, sort_group_null_order, media_group_order, modified_at DESC, id DESC)`; the unfiltered gallery order is a covering scan of it. |
| `idx_assets_group_bucket` | Partial `assets(CAST(media_group_key AS TEXT), modified_at)` over grouped rows; bucket lookups for the sort-key triggers. |
| `idx_assets_animation_unprobed` | Partial `assets(id) WHERE kind = 'image' AND is_animated IS NULL`; the backfill of animation flags finds its rows by a bounded search, and costs nothing once every row has a flag. |

Every initialization drops `idx_assets_kind`, `idx_assets_modified_at`, `idx_tags_name`, `idx_asset_tags_tag`, and `idx_asset_tags_asset` if present. `idx_assets_modified_at` served no query; the other four duplicated the leading columns of a unique key or another index.

## In-place initialization, migrations, and backfills

There is no separate migration runner. `init_schema` is idempotent in-place initialization and uses `PRAGMA application_id`/`user_version` as a compatibility gate, not as a step-by-step migration ledger:

1. It creates all current tables, base indexes, and the two metadata rows when absent, then the tag definition tables and their indexes (before any later step, whose orphan sweeps read them).
2. It inspects `PRAGMA table_info(assets)` and independently adds legacy-missing `is_favorite`, `media_group_key`, `media_group_order`, `file_name`, `fingerprint_mtime_ns`, `tag_count`, `file_name_key`, `media_group_key_normalized`, and `record_version` columns, and the nullable `is_animated` with its partial index (no backfill in `init_schema`: reading files would hold up the start; the client runs `backfill_animation_flags` after it, [ADR 0067](../adr/0067-animated-webp-and-png-told-by-their-header-at-indexing.md)). The legacy `file_name` alteration adds `TEXT NOT NULL DEFAULT ''`, the created-schema declaration. It then creates `idx_assets_file_name` (earlier than the other query indexes) and checks on every start whether any `file_name` is null or blank (`trim` = `''`). The check is three index searches on `idx_assets_file_name` (`IS NULL`, the text range below `'!'` that holds every blank text value, and the BLOB range), so a filled library pays no table scan; it is a content check rather than a version gate, so blanks left by an import or a legacy restore are still repaired. Only when it finds a row does a transaction fill null or blank values with the basename extracted from either `\` or `/` paths.
3. When `performance_schema_version < 1`, it backfills blank `file_name_key` values with `lower(file_name)`, fills normalized group keys with `lower(trim(media_group_key))` for nonblank groups, recomputes every `tag_count` from `asset_tags`, and then records version `1`.
4. It creates the query-performance indexes.
5. When the version read at the beginning is below `2`, it backfills `asset_scan_roots` for every stored root. Matching uses the exact root path or an escaped descendant prefix with the stored root's slash style, and inserted mappings use generation `0`; it then records version `2`.
6. Below version `3`, one transaction rebuilds every `file_name_key` with Rust Unicode lowercase (writing, and holding in memory, only the rows whose key differs) and converts legacy delimiter-bearing tags into the same normalized tokens that CSV and search can represent. The tag rewrite runs only for assets that can change: those holding a tag that is not already one canonical token (`normalize_tags(parse_legacy_tags(name)) != [name]`) or any tag sharing `lower(trim(name))` with such a tag, plus those whose stored `tag_count` differs from their mapping count. For every other asset the rewrite is a no-op, so the result equals rewriting every asset. Its per-asset statements use `prepare_cached`. It repairs mappings/counts, removes orphan tags, conditionally bumps the library revision when visible data changed, and records version `3`.
7. Below version `4`, one transaction fills the sort-key columns for every row (singletons, then one aggregate per group bucket) and records version `4`. About 1.5 s for 1,000,000 assets in release. The same backfill runs if a committed `sort_keys_deferred` marker is found, which is then deleted.
8. It drops and recreates the six `assets_sort_key_*` triggers from canonical SQL, creates the sort-key indexes, and drops the redundant indexes. The trigger names are dropped first, before any other write, so a restored database cannot run a different body stored under those names.
9. It runs `PRAGMA optimize` and records the current application ID and schema version. Bundled SQLite 3.54 (`rusqlite` 0.41, ADR 0032) applies a temporary analysis limit (2000) inside `PRAGMA optimize`, so no `analysis_limit` is set.

`performance_schema_version` gates these derived-data and mapping backfills only. It is not a complete historical schema version: presence checks, `CREATE ... IF NOT EXISTS`, and index creation handle structural compatibility independently. Bundle validation permits markerless legacy databases only when the known core tables, columns, declared types, metadata rows, integrity, foreign keys, and stored value types are valid; future or foreign markers are rejected before migration.

For an identified schema, validation compares the `NOT NULL` flag and primary-key position of the checked columns with the created schema. `assets.file_name` is the one exception: it may be declared with or without `NOT NULL`, because earlier builds added it to a legacy table as nullable `TEXT` and SQLite cannot change that declaration afterwards. Its declared type must still be `TEXT`, it must not be part of the primary key, and every stored value must be non-blank text ([ADR 0015](../adr/0015-restore-tolerates-unresolved-thumbnails-and-nullable-file-name.md)). `assets.is_animated` is optional: a bundle of a build before it has no such column and is valid; when it is present every value must be NULL, 0 or 1. It changes neither `user_version` nor `performance_schema_version`, so an older build still validates and opens a newer library and ignores the column.

## Derived-field invariants

Application-mediated writes maintain these invariants:

- `file_name` is the final non-empty segment of `path`, accepting both slash styles. `file_name_key` uses Rust Unicode lowercase. Asset upsert, rename, mapped bundle import, duplicate lookup, and CSV import share that key; they do not compare full paths or file contents.
- `media_group_key` preserves trimmed display spelling. Its normalized lookup key is `lower(trim(media_group_key))`, or null for a blank/missing key. Single and bulk setters update both fields.
- Tag boundaries trim, Unicode-lowercase, remove empty values, and deduplicate in first-seen order. Whitespace (including U+FEFF), comma, semicolon, and control characters are invalid inside one tag; legacy stored names containing U+FEFF are not rewritten and pass backup validation. Replacement validates the asset, repairs mappings/counts and legacy spelling, cleans removed orphan candidates, and conditionally bumps revision in one IMMEDIATE transaction with bounded busy retry.
- `tag_count` is the number of assigned normalized tags. Query count filters read it directly; startup backfills repair older data from the mappings.
- `upsert_scanned_asset` clears a thumbnail reference when the precise fingerprint changes, including same-second edits. The same write increments `record_version`; thumbnail failures compare that source record version. See [thumbnail identity and limits](thumbnails.md#source-versions-cache-and-target-identity).

Root-prefix SQL escapes `%`, `_`, and `^` before using `LIKE ... ESCAPE '^'`. On Unix, discovery skips non-UTF-8 paths rather than storing a lossy identity; the skip is logged to stderr and does not make the root partial ([scanning](scanning-and-indexing.md#path-identity-and-discovery), [ADR 0025](../adr/0025-non-utf8-paths-skip-and-prune-sweeps-gated-on-stale-mappings.md)).

These are code invariants, not SQLite generated columns, checks, or triggers. Callers that issue ad hoc SQL or call low-level helpers with unnormalized values can violate them.

The sort-key columns are the exception: SQLite triggers maintain them for every write, including ad hoc SQL, fixtures, restore staging, and an older binary on the same database. Only a write to the derived columns themselves can make them inconsistent; `count_inconsistent_sort_keys` compares them with a full recomputation, and backup validation uses it.

## Tag vocabulary changes

The shared tag mutation captures assigned tag IDs after canonicalization and before
replacing mappings. Retained IDs leave the candidate set. Each remaining candidate
is deleted by primary key only when the [orphan rule](#tag-definitions-and-the-orphan-rule)
allows it: indexed lookups find no assignment, no definition and no link. Ordinary
single and bulk saves leave unrelated orphan tags alone.

`vocabulary_changed` tracks actual tag inserts, canonicalization renames/merges,
and candidate deletions inside the transaction. Bulk saves OR those flags. No
whole-vocabulary snapshot or count is needed. Assigning an existing name, removing
a still-shared name, count-only repairs, and canonical no-ops return false.
`changed`, query impact, and revision rules remain independent: a count repair still
invalidates all queries and increments revision without changing vocabulary.

## Tag definitions and the orphan rule

A tag with a `tag_meta` row is *defined*: created on the tags page, it exists before any asset carries it ([ADR 0076](../adr/0076-tag-definitions-schema-version-4-and-the-orphan-rule.md)). The tables, their SQL and the backup checks live in `db/tag_definitions.rs`.

- **Orphan rule.** A tag is deleted for lack of assets only when no asset carries it, it has no `tag_meta` row, and no `tag_links` row names it on either side. It is one predicate with two statements: `DELETE_ORPHAN_TAGS_SQL`, the sweep of `cleanup_orphan_tags` (asset deletion, journaled file mutations, CSV import, scan-root removal, completed-scan pruning, the version-3 migration, clear-library), and `DELETE_ORPHAN_TAG_BY_ID_SQL`, the removed candidates of tag replacement. Every lookup of both is an index search (`tests/core/tag_vocabulary.rs` and the unit tests pin the plan). Clear-library deletes assignments, assets, failures and roots and then sweeps, so defined and linked tags, categories, icons and links survive it.
- **Canonical merge.** When canonicalization merges a duplicate tag into the kept one, the duplicate's definition moves too (`merge_tag_definition_in_tx`): category and colours fill only the kept tag's empty fields, the icon moves only to a kept tag without one, and links move unless they would become a self-link, repeat a link, or close a cycle. The kept tag wins every conflict.
- **Cycles.** `tag_link_would_cycle` answers whether a link "A has meta-tag B" would close a cycle (A is B or is reachable from B); the merge and the link writer `set_tag_meta_tags` use it.
- **Colours** are `0xRRGGBBAA` in an `INTEGER` (`u32` in the models); `NULL` means the theme's look.

### Reads and writes of definitions

The port's tag-definition use cases (`usecases/tags.rs`, [ADR 0077](../adr/0077-tag-definitions-on-the-backend-port.md)) run their SQL in `db/tag_catalog.rs`; the port surface is in [search, tags and media groups](search-tags-and-media-groups.md#tag-definitions-on-the-port).

- **A list of tags** (`list_tags`, `list_tag_definitions`, `get_tag_links`) returns `TagInfo`: the `tags` row with its `tag_meta` fields, the icon version from the covering index `idx_tag_icons_version` and `has_links` (the tag has meta-tags or is one). `list_tag_definitions` adds the media count and the direct meta-tag count, computed for the page's rows only; its name filter is the literal substring of `list_tags` and its category filter is all, none or one category.
- **Every definition write defines the tag.** Setting colours, a category, an icon or meta-tags upserts the tag's `tag_meta` row, so the tag outlives its last asset. `create_tag` makes the `tags` row and an empty `tag_meta` row and refuses a name another tag has (`models::tag_errors::TAG_EXISTS`). A meta-tag named by `set_tag_meta_tags` that does not exist is created defined, so removing the link later does not leave it to the orphan sweep.
- **Links.** `set_tag_meta_tags` replaces the tag's set in one transaction; a self-link (`SELF_LINK`) or a link that `tag_link_would_cycle` reports (`LINK_CYCLE`) aborts the whole write.
- **Icons.** The use case reads at most 32 MiB from the chosen file, accepts PNG, JPEG, WebP and GIF (the first frame), refuses more than 40 megapixels from the header before decoding, applies the EXIF orientation, cuts the centred square, scales it to 32×32 (Lanczos3) and stores an RGBA PNG, never above `MAX_TAG_ICON_BYTES`. Each stored icon gets a version one above both the counter `library_metadata.tag_icon_version` and every stored version, so a version is never handed out twice in a library, also after an icon was cleared or merged away; a client cache keyed by tag and version stays correct.
- **Categories.** Names are trimmed, 1–64 characters without control characters, unique without regard to case; spaces inside are allowed. Positions stay dense (0, 1, 2, …): creating appends, moving swaps with the neighbour, deleting renumbers. Deleting a category sets its tags' `category_id` to `NULL` explicitly, without relying on the connection's foreign-key pragma.
- **Rename, merge and delete.** `rename_tag` keeps the tag's ID. When another tag already has the new name (without regard to case), the renamed tag merges into it: its assignments move (an asset that carried both keeps one, and `tag_count` is recounted for every asset that carried the renamed tag), its definition merges by the canonical-merge rule above (the tag that had the name wins every conflict) and the renamed tag is deleted. `delete_tag` removes the tag from every asset (recounting `tag_count`) and deletes its definition, icon and links explicitly. Each is one immediate transaction.
- **New tags in a category.** `set_asset_tags` with `new_tags_category` gives every tag the write creates a `tag_meta` row with that category in the same transaction; an existing tag keeps its category, and an unknown category refuses the write before anything changes.
- **Revisions.** Link changes, rename, merge and delete change what a query returns (a search expands a tag to the tags that have it as meta-tag, [meta-tags in filters](#filter-semantics)) and bump `general` in their transaction. Creating a tag, colours, category, icon and category writes change no query result and bump nothing; the client refreshes its known tags after them.

## Filter semantics

The primary gallery path normalizes filters in the asset use case (`normalize_query_filters` in `usecases/assets.rs`) and builds an ordered ID snapshot:

- All filter families combine with logical `AND`.
- Tag filters expand meta-tags ([ADR 0078](../adr/0078-meta-tag-search-semantics.md)). The *closure* of a tag `T` is `G(T) = {T} ∪ {A : A has a meta-tag in G(T)}`, transitively: with `dana → blond → light`, `G(light)` is all three. Each closure is a recursive CTE of the filtered statement (`meta_tag_closure_cte` and `filtered_order_query` in `db/queries.rs`), stepping through `idx_tag_links_meta`, so it is read in the session's read transaction.
- `tags_and` means the asset must match every requested tag: carry at least one tag of that tag's closure. The session query first resolves each name to its tag ID (`tags.name` is `COLLATE NOCASE`). A missing tag makes the result empty; two names for one tag are one condition. Each distinct tag adds `a.id IN (SELECT asset_id FROM asset_tags WHERE tag_id IN (SELECT id FROM included_k))`, ANDed and read through `idx_asset_tags_tag_asset`. One condition per tag is needed because closures overlap: the former count of matching assignments (`HAVING COUNT(*) = n`) missed an asset whose one tag is in two closures.
- `tags_not` means the asset must carry no tag of the closure of any requested tag. The resolved IDs seed one closure and become `a.id NOT IN (SELECT asset_id FROM asset_tags WHERE tag_id IN (SELECT id FROM excluded))`, an uncorrelated set built once. Unknown excluded names are dropped; if none resolve, the filter disappears.
- `favorites_only` requires `is_favorite = 1`; false adds no favorite predicate.
- A supported kind requires exact equality on `assets.kind`. The use case trims and lowercases kind and discards unsupported values, which therefore act like no kind filter.
- `HasNoTags { tag_count }` is historically named but means exact tag count for every non-negative value, including zero. The session query compares `assets.tag_count` directly.
- `GroupName` is an exact, case-insensitive, outer-whitespace-insensitive group match through `media_group_key_normalized`; it is not a substring search. A blank group name and a negative tag count are rejected by the use case.

Session pages clamp limit to 1–256 and clamp an offset beyond the end to the total. There is no second query implementation: the former `list_assets` OFFSET query was removed ([ADR 0009](../adr/0009-remove-list-assets-command.md)), and filter-semantics tests (`session_order_*` in `src-gpui/crates/media_tagger_core/src/db.rs`) run on the session order.

## Gallery and media-group ordering

The legacy and session queries use the same bucket ordering ([ADR 0004](../adr/0004-trigger-maintained-gallery-sort-keys.md)):

1. Every nonblank `media_group_key` (non-NULL and `trim(key) <> ''`) forms a group bucket, identified by `CAST(media_group_key AS TEXT)`, so a BLOB key and a TEXT key with the same bytes share one bucket. Every other asset forms its own singleton bucket.
2. Buckets sort by their newest member's `modified_at` descending, then their maximum asset ID descending.
3. Within a bucket, rows with a non-null `media_group_order` come before rows whose order is null.
4. Members then sort by `media_group_order` ascending, `modified_at` descending, and `id` descending.

This keeps the members returned by a query adjacent and positions the whole group by its newest matching member. Filtering happens before bucket statistics are calculated, so only members that pass the active filters affect the visible group's position.

How the session query computes it (`try_list_ordered_asset_ids_with_meta`):

- **No filter:** every member matches, so the stored whole-bucket keys are the answer. The query is `SELECT id FROM assets ORDER BY` the `idx_assets_sort_key` columns, a covering index scan with no temporary B-tree.
- **Any filter:** SQL returns matching rows with `(id, modified_at, sort_bucket_id, sort_group_null_order, media_group_order)` and no `ORDER BY`. Rust recomputes the newest matching `modified_at` and highest matching ID per `sort_bucket_id`, then sorts by the tuple above. NULL group order sorts first, and numbers compare by value as in SQLite (`-0.0` equals `0.0`).
- The order is identical to the former single-query implementation. `golden_order` in `src-gpui/crates/media_tagger_core/tests/core/backend_integration.rs` compares it with a verbatim copy of the old SQL for 19 filter combinations.

Maintenance of the stored keys:

- Six triggers (`SORT_KEY_TRIGGERS` in `db/schema.rs`) set a singleton's own keys on insert and update. They recompute a group bucket when a member joins, leaves, is deleted, or changes `modified_at` or `media_group_order`, and they write only rows whose keys change. Updates that do not change `id`, `modified_at`, `media_group_key`, or `media_group_order` do not fire them.
- A bucket recompute reads the whole bucket, so N per-row joins to one group would be O(N²). Bulk writers (`set_assets_media_group_bulk`, CSV import) therefore use `DeferredSortKeys`. It inserts the `sort_keys_deferred` marker, which turns the group triggers off. It records every changed row's old and new key, and before commit deletes the marker and recomputes each touched bucket once. Grouping 5,000 assets takes about 150 ms at 1M rows.
- A ranged group write (`set_selection_media_group_in_tx`, reached by `SelectionMutation::SetMediaGroup` in `services/selection_service.rs`) is set-based ([ADR 0026](../adr/0026-set-based-ranged-group-write-with-index-rebuild.md)). It stages the selected IDs and their one-based positions in `temp.selection_group_ids` and drops missing IDs and rows whose key and order already match. Under the same deferral, it computes the new bucket's `sort_bucket_time` and `sort_bucket_id` once over the bucket's final members and writes them itself, to the members outside the selection and together with the group fields. Only the buckets the rows leave are recomputed. When at least 20,000 rows change, and at least an eighth of the library, it drops `idx_assets_group_normalized`, `idx_assets_group_bucket` and `idx_assets_sort_key` (`GROUP_WRITE_INDEXES` in `db/schema.rs`, the same SQL `init_schema` uses), runs its update, recreates them in the same transaction, and restores their `sqlite_stat1` rows. Maintaining them costs about 2 µs per changed row and index; rebuilding one costs about 0.6 s per 1,000,000 rows. In the release diagnostic, grouping all 1,000,000 assets locks other writers out for about 4 s, against 13.8 s with the per-asset path. When a bucket's newest member or highest ID changes, its members outside the selection still get new keys row by row, as before. For a very large existing group this costs about 4 s per 1,000,000 members, and it is not measured.
- Statements that insert or delete `assets`, or update ordering columns, compile the triggers into their program. Hot loops must use `prepare_cached`, as the scan upsert does.

Summary materialization pads each chunk to 16, 64, or 256 placeholders (NULL never matches) so the cached statement is reused, and reconstructs the requested ID order after SQLite returns the rows.

## Library revision and query sessions

`library_metadata.revision` starts at `1` and is incremented with one SQL update. It records the global mutation revision, independent of database migration versions. Public query responses report this value from their read snapshot.

Query starts, cached starts, page reads, and position validation use one deferred SQLite read transaction for global revision, dependency markers, and materialized rows. Admission compares generations within a query owner (the client's query model) before assigning the process-wide request token, so reordered calls cannot replace a newer generation from the same owner. A remounted owner has an independent counter. Retaining an ID vector beyond the session memory budget rejects the query with an error; narrowing the filters can recover. Supersession and capacity do not change the database or its revisions. See [query admission and cache limits](library-query-and-gallery.md#backend-session-and-page-contract).

The reserved `query_revision:` namespace stores global revision values for `general`, `favorites`, `tag_count`, and `tag:<normalized-name>`. A session depends on general, favorites when filtered, every included/excluded tag (by the name its filter holds, not the members of its closure), and tag count under an exact-count filter. Its dependency revision is the maximum of these markers. Missing tag markers contribute zero. Exact parameterized lookups use batches of 500 keys, so punctuation never becomes a SQL wildcard.

General revision helpers atomically bump global revision and the general marker. Groups, scans, deletion, imports, restore, and clear retain full invalidation. Favorite mutations bump the favorites marker only when an existing value changes; single favorite no-ops and missing IDs still bump the global revision. Tag mutations report actual normalized set differences and whether any affected asset changed count. Bulk results union changed names and OR per-asset count changes. `bump_tag_revision`, the only writer of `tag:` markers, then widens the changed names by every meta-tag reachable from them over links (`widen_impact_to_meta_tags`): those are the tags whose closure holds a changed tag, so their markers are bumped too and the returned `TagQueryImpact` names them ([ADR 0078](../adr/0078-meta-tag-search-semantics.md)). A session of `blond` therefore goes stale when `dana`, which has the meta-tag `blond`, is written; link changes bump `general`. Any canonicalization or invariant repair uses full invalidation, including shared-tag repairs. Metadata, global revision, and affected markers commit together.

At the end of isolated initialization, one transaction replaces only the dependency namespace, setting the three fixed markers to the final global revision. Per-tag markers are created lazily and survive ordinary orphan cleanup. Startup and restore cannot retain sessions across this reset. No table, schema-version, or archive-format change is needed.

The ordered-ID query checks cooperative cancellation while building. Query-visible writes must commit their revision bump with the mutation. See [query session mechanics](library-query-and-gallery.md#backend-session-and-page-contract) for cache bounds, supersession, and invalidation; the [Backend port contract](../architecture/system-overview.md#the-backend-port-and-the-model-convention) defines returned states.

The following mutation families bump the revision:

| Mutation family | Bump behavior |
| --- | --- |
| Replace one asset's tags | In the same transaction when canonical tags changed or persisted tag invariants were repaired; missing IDs reject. A fully canonical no-op does not bump. |
| Bulk tag merge | In the same transaction, only when at least one existing asset changed; missing IDs are skipped and reported through canonical results. |
| Bulk favorite toggle | Reads all existing submitted IDs and writes one common target value in the same IMMEDIATE transaction. Bumps once for a nonempty processed set; duplicate/nonpositive IDs and missing rows do not produce extra updates or bumps. |
| Set one favorite | In the same IMMEDIATE transaction as the update, including a no-op or missing ID. |
| Set one media group | In the same IMMEDIATE transaction as the update, including a no-op or missing ID. |
| Bulk media-group set | Only when at least one existing row changed, inside the same transaction as the updates. |
| Ranged media-group set (selection spec) | Exactly once, only when at least one existing row changed, in the IMMEDIATE transaction that checked the session revision, after the bucket recompute (and index rebuild, if any). |
| Delete one asset | In the same transaction as the CAS deletion and orphan cleanup, after an existing source has moved to staging or absence has been confirmed. |
| Rename one asset | In the same transaction as the CAS path/version update, after staged filesystem installation. |
| Resolve duplicate batch | Exactly once in the transaction containing every CAS rename/delete and cleanup. A pre-commit rollback does not bump. |
| Remove a scan root | In the same transaction as root/orphan removal, only when orphaned assets were removed. |
| Non-empty scan/rescan | Inside the first committed changed-file batch, then inside later batches at most once per second, inside a prune that removed assets, and once more after all processed roots. If the scan fails or panics after an unbumped batch, it bumps once on the way out (best effort). An empty root list returns without a bump. |
| CSV import | A legacy single CSV: once for the whole file when at least one asset changed. A metadata archive: once when at least one asset or tag definition changed (a created or filled category, a created or filled tag, an icon, a link). Either way inside the transaction applying every row. |
| Clear library | Always after the database deletion sequence. |
| Tag meta-tags (`set_tag_meta_tags`) | In the same transaction, only when the tag's set of meta-tags changed. |
| Rename, merge or delete a tag | In the same transaction as the rewrite; a rename to the tag's own name does not bump. |
| Bundle restore | After installing and initializing the restored database; cached query state is also explicitly cleared. |

Thumbnail-path and thumbnail-failure writes, tag-definition writes other than links, rename and delete (creating a tag, colours, category, icon, categories) made directly from the tag editor or the Tags page, adding a scan root without scanning, and other metadata-neutral reads/maintenance do not bump the revision because they do not change filter membership or gallery order. Query-visible changes made directly through low-level `db.rs` helpers also do not bump automatically; the orchestrating use case or service owns that responsibility.

## Transaction boundaries

The following multi-statement database operations use a SQLite transaction: legacy filename backfill; staged single/batch file mutation with one revision bump; legacy low-level rename; bulk group updates; tag replacement; bulk tag merge; scan-root removal plus orphan pruning; batches of scan-root touches; completed-generation pruning; scan write batches of up to 512 assets; and thumbnail result groups (path compare-and-set plus failure marker per result). Scan batches, touches, prunes, thumbnail result groups and the staged file-mutation commit use `BEGIN IMMEDIATE`. Batch renames first move DB paths to operation-private temporary identities so SQLite uniqueness does not make ordered rename cycles implicit; filesystem source-target cycles are rejected before mutation to keep rollback deterministic.

Bulk thumbnail candidate reads use keyset pages with an explicit limit capped at 2,048 rows. Their coordinator sizes each page to accommodate the CPU-based submission window and, once that page drains, publishes its paths and failure markers in IMMEDIATE transactions of at most 256 results, yielding to user writes before each one. See [bulk thumbnail scheduling](thumbnails.md#bulk-render-retry-and-cancellation).

Single SQL statements are atomic individually. Tag replacement, bulk tag merge, single favorite/group setters, bulk media-group updates, and CSV import apply their conditional revision bump in the same transaction as the mutation (IMMEDIATE with bounded busy retry where writers contend). CSV parsing and validation complete before that transaction starts. Scan indexing throttles its bumps: query sessions and duplicate snapshots exist only in process memory, so committed rows only need to invalidate them soon, not in the same transaction. The first batch bumps at once, later batches at most once per second, and the end of the scan (success, error or panic) always bumps. A crash loses the sessions together with the process. Filesystem deletion, rename, thumbnail cleanup, bundle movement, and CSV parsing are outside SQLite transactions.

Bulk group transactions collect processed IDs in requested order from the rows read inside the transaction, including unchanged rows. The response carries those IDs so the client never infers successful writes from cached selection summaries. Selection summary reads reuse `list_asset_summaries_by_ids`; they require no migration or collection-wide materialization.

## Known limitations

- Schema initialization is not wrapped in one encompassing transaction. A failure can leave some tables, columns, indexes, or backfills applied while `performance_schema_version` still has its earlier value. Re-running initialization is intended to continue, but the version rows do not prove that every structural statement committed as one unit.
- The version-1 and version-2 backfills each perform multiple autocommit statements before updating their marker. The version read once near the start is reused for both decisions. There is no downgrade path, checksum, or migration history; a library at schema version 4 cannot be opened by an earlier build. `init_schema` rejects a future `user_version`; the separate performance backfill marker is not a complete schema compatibility check.
- Apart from the trigger-maintained sort keys, derived columns are maintained only by application code. There are no triggers or constraints checking `tag_count`, `file_name_key`, `media_group_key_normalized`, boolean range, non-negative sizes/counts, valid media kinds, finite group order, or path/root normalization. A database already at performance version `4` is not given a general derived-data rebuild.
- A library that an earlier build migrated from the legacy shape keeps `assets.file_name` declared without `NOT NULL`. Nothing rewrites the declaration; application writes, the startup blank-fill, and backup validation of stored values keep the column populated.
- `thumbnail_failures.asset_id` has no foreign key. Most deletion paths clean failures explicitly and read paths purge stale rows, but referential integrity is eventual and helper-dependent.
- Media-group ordering buckets use the case-preserving raw `media_group_key`, while group filtering uses the normalized key. Consequently, differently cased stored keys can match one group filter but form separate ordering buckets.
- A session snapshots IDs and order, not complete asset rows. If query-visible code changes a row without a successful revision bump, later pages can materialize changed summaries against the old ID order. Media-group single-item setters deliberately invalidate for no-ops and missing IDs; favorite setters bump globally but preserve dependency markers in those cases; tag replacement is no-op-aware and rejects missing IDs.
- The query-start snapshot covers revision, ordered IDs, and the first page, but the read transaction is deferred: a write that commits between registration and the first read can still be included, which is safe. A relevant mutation committing after the snapshot produces a later `stale` transition. Unrelated metadata edits preserve the session and appear in subsequent summary reads.
- The legacy delete-by-prefix helper combines cleanup statements without a surrounding transaction. Clear-library and journaled single/batch asset mutations use their own transactions.
- Database transactions cannot make filesystem workflows atomic. Safe file mutations stage on each source filesystem and use a durable journal plus rollback/recovery outcomes; final staged-delete and thumbnail cleanup remain post-commit work. Bundle restore separately uses its own staging and rollback attempts.
- The pool bounds checkout at five seconds per acquisition attempt and reports a busy failure when exhausted; user writes have two reserved checkouts. Maintenance closes admission, lets admitted operations and their children finish, then closes idle connections and clears sessions. A stalled admitted operation can stall maintenance without a timeout.
- User-write priority is cooperative. It covers the scan and bulk thumbnail publication. Other writers (on-demand thumbnail publication, CSV import, restore, file mutations) do not yield, and a background writer stops yielding after 250 ms per transaction.
- During a scan, a session can miss newly indexed rows or show a changed row at its old position for up to about one second, until the next throttled or final bump.

## Safe schema-change checklist

1. Update the current `CREATE TABLE IF NOT EXISTS` definition and add an idempotent compatibility path for existing databases. Do not assume changing the create statement migrates an installed database.
2. Decide whether the change is structural, a derived-data/performance backfill, or both. Add explicit version gating for one-time data work; do not reuse an existing `performance_schema_version` value with new meaning.
3. Preserve `foreign_keys = ON` on every connection. For a new relationship, specify nullability, uniqueness, cascade/restrict behavior, cleanup of existing orphans, and indexes for both join directions actually queried.
4. For a denormalized field, update every write path (single, bulk, scan, rename, CSV import, restore/migration) and provide a deterministic backfill. Test the stored value against the normalized source-of-truth relationship.
5. Re-evaluate AND/NOT/count/group semantics and the complete ordering tuple. Query changes must keep the session order equal to the legacy-SQL reference of `golden_order` in `backend_integration.rs`, unless the change is intended and the reference changes with it.
6. Decide whether each new mutation changes filter membership, group adjacency, or order. Put the mutation and revision increment in one transaction where possible; otherwise document the failure window. Update the [Backend port contract](../architecture/system-overview.md#the-backend-port-and-the-model-convention) when session invalidation behavior changes.
7. Consider WAL state and open pooled connections for backup/restore or database replacement changes. Checkpoint intentionally, invalidate query state at the correct point, and retain rollback behavior described in [data safety and portability](data-safety-and-portability.md).
8. Exercise migration from the oldest supported schema and repeat initialization to prove idempotence. Inspect `PRAGMA table_info`, `PRAGMA index_list`, metadata versions, foreign-key behavior, and derived-field values rather than testing only a fresh in-memory database.
9. Add focused `db.rs` unit tests for SQL semantics; file-backed integration tests for WAL, migration, constraints, and transaction rollback; query-manager tests for revision/cache behavior; and backend workflow tests when use cases or services own the transaction boundary.
10. Run formatting/checking plus the relevant Rust unit, integration, and backend workflow suites, then update this page and any affected architecture/Backend-port/subsystem references in the same change.

### Relevant existing tests

- `src-gpui/crates/media_tagger_core/src/db.rs` unit tests cover root-prefix safety, AND/NOT/kind and favorite filters, exact tag counts, exact case-insensitive group filtering, pagination and grouped ordering, legacy-column addition (including the `file_name` declaration and backup validation of both the migrated and the earlier nullable shape), the startup blank-`file_name` check (no table scan on a filled library, measured with a progress handler and checked with `EXPLAIN QUERY PLAN`, for both column shapes; fills of empty, space-only, BLOB, and NULL names still happen), the version-3 migration (only assets that can change are rewritten, with the same result as the previous rewrite of every asset on a mixed fixture), filename/thumbnail upsert behavior, tag search and merge, group mutations, failure-version cleanup, deletion, duplicate filename lookup, and rename persistence.
- `src-gpui/crates/media_tagger_core/src/db/tag_definitions.rs` tests cover the upgrade to schema version 4 from versions 1, 2 and 3 run twice (same objects as a created schema, data unchanged), the refusal of a newer version, the orphan rule at every site that deletes tags, clear-library keeping definitions, the canonical merge of definitions, the cycle check, index use of the orphan statements, and the backup checks of tag definitions.
- `src-gpui/crates/media_tagger_core/src/db/meta_tag_search_tests.rs` covers the closures of search (a transitive chain, a diamond, the exclusion of a closure, two included meta-tags with overlapping closures, names without regard to case, `tags:N` on direct tags only), the widened impact of single, bulk and selection tag writes with their markers, and the index searches of the filtered statement's plan. `services/asset_query_service.rs` (`a_meta_tag_session_follows_link_changes_and_member_writes`) covers a meta-tag session made stale by link changes and member writes and kept by an unrelated write. The ignored measurement `tests/measure/meta_tag_search.rs` (1M assets, 10,000 links) records the cost in ADR 0078.
- `src-gpui/crates/media_tagger_core/src/db/tag_catalog.rs` tests cover `TagInfo` in lists and the covering-index plan for the icon version, the tags page's filters, counts and paging, a created tag surviving the orphan sweep, style and category writes (no revision bump), unique icon versions after clear, meta-tag replacement with created defined meta-tags and the refused self-link and cycle (nothing written), dense category positions and a deleted category's tags left uncategorized, rename, merge (assignments, `tag_count`, definition and links) and delete, and new tags created in a category by `set_asset_tags`. `src-gpui/crates/media_tagger_core/src/usecases/tags.rs` tests cover the icon encoder on synthetic PNG, JPEG, WebP and GIF pictures (centred square, 32×32, alpha, first GIF frame) and its refusals (pixel limit from the header, other formats, broken data, file size, not a file).
- The window spec `tags-v2` (`src-gpui/xtask/src/e2e/specs/tags_v2.rs`, `cargo xtask test:e2e:gpui`) reads the rows the real application wrote after `halt`, with the SQL of its `read_definitions`: `tag_categories` in position order, `tag_meta` (category and both colours) of the defined tags, `tag_icons` (the PNG signature, a 32 by 32 IHDR and the version), `tag_links` and `asset_tags` after a rename, a merge and a delete. A tag a write created without a category (a new name in the lightbox's general field) has no `tag_meta` row there. `library-edits` reads `assets`, `asset_tags` and `tags` with an SQL that schema version 4 leaves valid, since it adds tables only.
- `src-gpui/crates/media_tagger_core/src/utils/tags.rs` tests lock down trimming, lowercasing, de-duplication, stable merge order, and CSV tag splitting.
- `src-gpui/crates/media_tagger_core/tests/core/backend_integration.rs` uses a file-backed database for asset/tag/query flow, distinct thumbnail collection, library clearing, transactional bulk tag merge, and bulk group replacement. Its `golden_order` module pins the gallery order (recorded lists plus a legacy-SQL reference over a random fixture), and `sort_key_maintenance` checks the trigger-maintained keys after random single, bulk, scan, delete, and raw-SQL writes and after a version-3 upgrade run twice.
- `src-gpui/crates/media_tagger_core/tests/measure/grid_baseline.rs` (ignored, release) measures rebuild times, scan contention, the version-4 upgrade backfill, the unfiltered query plan, bulk grouping at 1M rows, and the write-lock hold of ranged group writes at 100,000 and 1,000,000 rows.
- The ranged group write is compared with the per-asset path on a mixed fixture, on both index paths, field by field with SQLite types, index SQL, statistics and revision (`db.rs`, `ranged_group_write_matches_the_per_asset_path_with_and_without_an_index_rebuild`). A second test uses `test_support::commit_revision_bump_before_every_statement` to show that it holds the write lock from its first statement and bumps once. `selection_spec` in `backend_integration.rs` repeats the comparison through `apply_selection_mutation`, including a 24,000-row library that takes the rebuild path.
- `src-gpui/crates/media_tagger_core/tests/core/backend_e2e.rs` covers the database-level CSV merge/group/library-clear workflow across multiple helpers.
- Use-case/service tests in `usecases/scan.rs`, `services/scan_service.rs`, `services/csv_service.rs`, and `services/backup_service.rs` cover root persistence/removal, safe scan cleanup, CSV parsing and atomic publication, standalone bundle snapshots, legacy sidecar import, restore validation, restored database/thumbnail contents, restore of a legacy bundle without `file_name`, and restore of a backup taken from a library migrated from that shape.

Version-2 backup migration, directory-sync failures, transaction rollback, and simulated interrupted restore have focused regressions. They do not cover every historical schema or actual power loss. `services/asset_query_service.rs` has a focused unit-test module covering equal-key session reuse, inverted admission and independent owner generations, capacity rejection and narrower-query recovery, revision-stale pages, LRU/TTL eviction, clear semantics, and snapshot start results; `db.rs` covers cooperative ID-build cancellation plus favorite/group/bulk-group same-transaction revision bumps, and that a failed revision bump rolls back a file mutation with its journal flag and a root removal with its mappings. Thumbnail publication (on demand, render-all and retry) and clear-all leave the revision unchanged (`thumb_service.rs`, `tests/core/thumbnail_bulk.rs`, `tests/core/thumbnail_clear.rs`). Pool tests in `services/db_pool.rs` cover the ordinary-checkout limit and the user-write reserve, restoring the busy timeout after a user-write checkout, and the bounded yield. `src-gpui/crates/media_tagger_core/tests/core/backend_runtime.rs` checks a favorite write with every ordinary checkout held, and a favorite write against back-to-back background IMMEDIATE transactions. `services/scan_service.rs` tests the revision throttle, the error-path bump, and the bump count and single connection of a real scan of three batches (20 files in batches of 8).
