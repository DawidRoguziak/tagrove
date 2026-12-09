# 0084: The metadata export is a ZIP of CSV files with the tag definitions

- Status: Accepted
- Date: 2026-12-09
- Areas: data safety, import and export, tags, backup format
- Related: [data safety and portability](../subsystems/data-safety-and-portability.md), [search, tags and media groups](../subsystems/search-tags-and-media-groups.md), plan [csv-tag-definitions](../plans/csv-tag-definitions/README.md), plan [tags v2](../plans/tags-v2/README.md) (whose decision "CSV: the format does not change. The backup carries the definitions." this record supersedes), [ADR 0017](0017-export-target-validated-before-creating-folders.md), [ADR 0076](0076-tag-definitions-schema-version-4-and-the-orphan-rule.md), [ADR 0078](0078-meta-tag-search-semantics.md), [ADR 0081](0081-tag-icons-are-32-px.md)

## Context

The export of the settings page wrote one CSV of five columns (`file_name,tags,favorite,media_group_key,media_group_order`). Tags v2 added definitions to the library (categories, colours, a tag's category, icons, meta-tags and tags defined without media, ADR 0076) and the plan of tags v2 left the CSV unchanged: only the database bundle carried definitions, together with everything else (paths, roots, thumbnails). A user who wants to move the *vocabulary* to another library, whose media sit elsewhere, had no way to do it. A flat CSV cannot hold icons, a tag without media, a category with its colours or a link between two tags.

## Options considered

1. **One CSV with a record-type column.** Keeps one text file, but mixes five shapes in one header, makes every row carry empty columns, cannot hold PNG bytes without base64 in cells, and breaks the old five-column format that other tools read. Rejected.
2. **A definitions file next to the CSV (a sidecar).** Two files can be separated, renamed or edited out of step, and the icons still need a place. The import would have to find the pair. Rejected.
3. **A ZIP archive of CSV files plus the icons as PNG files (chosen).** One file to move, each table keeps a plain header, `assets.csv` stays byte for byte the old format, and the safe ZIP reader and writer of the backup already exist (no new dependency).
4. **A subset of the database bundle.** Reuses the bundle, but ties the file to a schema version and to restore semantics (a full replacement), the opposite of "fill gaps".

## Decision

- **The export is a ZIP archive** `tags-export-<time>.zip` with `manifest.json` (`format` `io.github.mediatagger.tags-export`, `version` 1, `exported_at`), `assets.csv` (the old five columns, unchanged), `categories.csv`, `tags.csv`, `meta_tags.csv` and `icons/<n>.png`. Colours are `#RRGGBBAA`. Tags and links are written for the *defined* tags only; names are validated by the tag rule on import. The format is in `services/tag_transfer/format.rs` and the data-safety page.
- **The import detects the format by content**: the signature `PK\x03\x04` is an archive, any other content is the legacy single CSV, which behaves exactly as before. The service name and the port stay (`export_tags_csv`, `import_tags_csv`); the summaries gain fields (`categories_created`, `categories_updated`, `tags_created`, `tags_updated`, `icons_set`, `links_added`, `links_skipped` on import; `categories`, `tags`, `icons`, `links` on export).
- **The file only fills gaps.** A value the library has wins; nothing is removed. Missing categories, tags (also without media), colours, categories of tags, icons and links are added; a link that would close a cycle with the library is skipped and counted. `assets.csv` keeps its old semantics (tags are added, favorite and group overwrite) so an archive and a legacy CSV behave alike.
- **Safety.** The whole archive is parsed and validated into a temporary database before any live work (a bad manifest, header, colour, name, picture or limit rejects the document); then one bounded-retry IMMEDIATE transaction (`db::import_metadata`) applies categories, tags, icons, links and `assets.csv`, sweeps orphans and bumps the library revision once if anything changed. The export reads one SQLite snapshot (one read transaction), writes a unique temporary file, **re-parses it with the import parser** and compares the counts before the atomic publish; the target validation of ADR 0017 is unchanged. The archive is opened by the safe opener extracted from the backup (`services/zip_archive.rs`), with limits far below a backup's (4 GiB archive, 2,000,003 entries, 256 MiB per definition CSV, 1 MiB per icon, 8 GiB unpacked in all, every read bounded).
- The icon encoder moves to `services/tag_icon.rs` (the use case re-exports it), so the services use the same normalization to 32 px as the icon chosen from a file without depending on `usecases`.

## Consequences

- The export is no longer a text file a spreadsheet opens directly; the CSV files are inside the archive, and a legacy CSV is still accepted. The dialog extensions and texts of the interface follow in the client and adapter stages of the plan.
- New invariants: a document is validated whole before the live database is touched; a second import of the same file changes nothing and leaves the revision; the export reads back with the import parser. Tests: `services/tag_transfer/`, `db/tag_import.rs`, `tests/core/tag_transfer.rs`.
- The backup behaviour is unchanged (the shared opener takes the archive subject for its messages, "Backup archive" for a bundle).
- Compatibility: archives carry a `version`; an older build refuses a newer one. No schema change, no migration.
- A legacy tag name with U+FEFF cannot be imported and is left out of `tags.csv` and the links.
- Follow-up: the Backend port summaries in the client, the dialog filters and texts, the locale keys and the window specs (plan stages 3 and 4).
