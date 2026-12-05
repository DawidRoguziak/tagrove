# 0076: Tag definitions, schema version 4 and the orphan rule

- Status: Accepted
- Date: 2026-12-05
- Areas: database, backup and restore, data safety
- Related: [database](../subsystems/database.md#tag-definitions-and-the-orphan-rule), [data safety](../subsystems/data-safety-and-portability.md#database-bundle-format), plan [tags v2](../plans/tags-v2/README.md) (stage 1), [ADR 0059](0059-release-profile-opens-the-tauri-library-without-migration.md), narrowed by [ADR 0079](0079-tag-icons-are-exactly-64-px.md) (icon size)

## Context

Tags v2 gives a tag a definition of its own: a category, text and background colours, an icon and meta-tags. Until now a tag was only a name (`tags`) and its assignments (`asset_tags`), and a tag without an asset was deleted in several places: the library-wide sweep `cleanup_orphan_tags` (after asset deletion, journaled file mutations, CSV import, scan-root removal, completed-scan pruning and the version-3 migration), the per-candidate delete of `set_asset_tags_in_tx`, and `clear_library_data`, which deleted every tag. A defined tag must outlive its last asset, or a user who defines `blond` before tagging anything with it loses the definition at the next sweep. An older build would run its own sweep on a newer library and silently delete such definitions.

`tags`, `asset_tags` and `assets` stay unchanged so that the three `ON CONFLICT(name)` writes and the backup checks of those tables stay as they are.

## Options considered

1. **New tables, `SCHEMA_VERSION` 4, one orphan predicate.** Chosen.
2. **New tables without a version bump.** An older build would open the library and its sweep would delete defined tags without assets with their definitions. Rejected.
3. **Columns on `tags`.** Changes an existing table, the backup checks of `tags` and every `ON CONFLICT(name)` write; the plan's rule is a migration tool for any change of an existing table. Rejected.
4. **Clear library deletes the definitions too.** "Clear library" removes the index (assets, assignments, failures, scan paths) and the thumbnails, which a scan rebuilds; the user interface promises exactly that ("removes its index, thumbnails and scan paths"). A definition is made by hand and no scan rebuilds it. Rejected: clear library uses the orphan rule like every other site, and deleting a definition stays a separate operation of the tags page (stage 8).

## Decision

- `init_schema` creates `tag_categories`, `tag_meta`, `tag_icons`, `tag_links` and the indexes `idx_tag_links_meta` and `idx_tag_meta_category` (`db/tag_definitions.rs`, `TAG_DEFINITION_SCHEMA_SQL`) with `CREATE … IF NOT EXISTS`, before any migration step, and records `user_version` 4 (`db::SCHEMA_VERSION`). No `performance_schema_version` step: there is nothing to backfill. A library of version 1, 2 or 3 (including the Tauri release's) upgrades in place; existing tags stay tags without a definition. `init_schema` and backup validation still refuse a `user_version` above 4, so an older build refuses a version-4 library and a version-4 backup. There is no way back.
- **The orphan rule.** A tag is deleted for lack of assets only when no asset carries it, it has no `tag_meta` row and no `tag_links` row names it on either side. It is one SQL predicate with two statements, `DELETE_ORPHAN_TAGS_SQL` (the sweep behind `cleanup_orphan_tags`) and `DELETE_ORPHAN_TAG_BY_ID_SQL` (the removed candidates of `set_asset_tags_in_tx`); every lookup is an index search. `clear_library_data` deletes the assignments, assets, failures and roots and then runs the sweep, so defined and linked tags, categories, icons and links survive it.
- **Canonicalization** (`canonicalize_tag_rows_in_tx`) moves the duplicate's definition onto the kept tag before deleting the duplicate (`merge_tag_definition_in_tx`): each of category, text and background colour is taken from the duplicate only where the kept tag has none; the duplicate's icon only when the kept tag has none; its links move unless they would become a self-link, repeat a link or close a cycle (`tag_link_would_cycle`). The kept tag wins every conflict.
- **Backup validation** accepts schema versions 1 to 4 (`BackupSchemaCompatibility::Version3` is new). The tag definition tables are optional: a backup has all four or none. When present: the created column declarations, primary keys, the unique `tag_categories(name)` with `NOCASE` and `tag_links` key, the foreign keys with their delete actions; integer ids, non-blank category names, integer positions, colours `NULL` or in `0..=0xFFFFFFFF`, icons that are PNG blobs no larger than `db::MAX_TAG_ICON_BYTES` (256 KiB, shared with the icon writer of stage 2) with a version of at least 1, no self-link, no cycle of links, and every `category_id` an existing category (`foreign_key_check` checks it too). An older backup gets the tables from `init_schema` in staging.

## Consequences

- Every new place that deletes tags must use the orphan rule's statements; `db::tag_definitions::tests::every_site_that_removes_tags_keeps_defined_and_linked_ones` covers every current site.
- The 256 KiB limit leaves room for a larger icon size later without a new schema version; the icon writer must stay below it.
- Before the first start of this version on a real library, export a backup from an older build: once the library is at version 4, an older build no longer opens it, and a version-4 backup cannot be restored by it.
- Tests: `db/tag_definitions.rs` (upgrade and idempotence from versions 1–3, a newer version refused, every orphan site, clear library keeps definitions, canonical merge, cycle check, index use, rejected backups), `services/backup_service.rs` (`a_backup_with_tag_definitions_round_trips`, version-1 and version-3 bundles restored with the new tables), `tests/core/tag_vocabulary.rs` (plan of the candidate delete), and `a_library_of_the_tauri_release_opens_unchanged` of the adapter (a version-3 library opens with its data unchanged at version 4).
