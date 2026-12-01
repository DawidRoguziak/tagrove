# 0067: Animated WebP and PNG files are told by their header when they are indexed

- Status: Accepted
- Date: 2026-12-01
- Areas: database, scanning, GPUI interface, animated pictures
- Related: [database](../subsystems/database.md), [scanning and indexing](../subsystems/scanning-and-indexing.md), [library query and gallery](../subsystems/library-query-and-gallery.md), [plan animation-detection](../plans/animation-detection/README.md), [ADR 0058](0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md)

## Context

A GIF tile plays from its summary's `preview_path`. An animated WebP or APNG has the kind `image` and no path in its summary, so its tile played only after the lightbox had read its original once in the session (`Animations::remember_animated`, ADR 0058). The parsers of the headers that tell such a file (`acTL`, `ANIM`, the VP8X flag) lived in the client, which the core may not import.

## Options considered

1. **A field `is_animated` in `AssetSummary`**: the only reader is the tile, which needs a path, not a flag; every literal of the model in tests and scenarios would change. Rejected.
2. **A column filled by the scan only**: the startup scan is off by default, so most libraries would keep no flag. Rejected.
3. **A new `performance_schema_version` whose `init_schema` reads every file**: reading files would block the start, and older builds and their backup validation would refuse the new value. Rejected.
4. **Telling GIFs by their frame count**: counting frames reads the whole file; a GIF stays a candidate as before. Rejected.
5. **A nullable column, the indexer, and a backfill in the background** (chosen).

## Decision

- `media_tagger_core::media_header` is the one parser of these headers: loop counts (`NETSCAPE2.0`, `acTL`, `ANIM`), `is_animated` of a head, and `read_is_animated` of a reader, which walks a PNG's chunks by their lengths (a large `iCCP` before `acTL` is skipped, not read; at most 64 chunks) and reads a WebP's first chunk. It is pure; the client and the adapter may import it besides `models` and `error` (`PORT_SHARED_CORE_MODULES` of `architecture_boundaries`).
- `assets.is_animated INTEGER CHECK(is_animated IN (0, 1))`, nullable, added by `init_schema` without a new `user_version` or `performance_schema_version`, with the partial index `idx_assets_animation_unprobed`. The indexer writes 1 or 0 for a PNG or WebP by its header, 0 for every other picture of kind `image`, NULL for `gif` and `video` and for a header it cannot read (optional metadata: neither a failure nor a partial root). An upsert without a value keeps the flag of a row whose file did not change.
- `preview_path` of summaries and details means "the tile can play from the original": the path of a GIF, a video (summaries only) and a picture of kind `image` with `is_animated = 1`.
- `usecases::assets::backfill_animation_flags_service`, one batch a call under an operation permit and no workflow lock: rows of other formats get 0 without a read; the headers of up to 512 PNG and WebP rows after a cursor are read outside a transaction and written in one, each only while the row shows the fingerprint it was read for and has no flag. A batch that made a picture animated bumps the revision in its transaction. The client's runtime runs it batch after batch (`media_tagger_client::animation_backfill`) after the startup scan, after every scan and after a restore, one run at a time, and refreshes the library after a run that found an animation.

## Consequences

- An animated WebP or APNG tile plays from its first showing once the index knows it; `remember_animated` stays the way for a row the backfill has not read yet.
- A file that cannot be read keeps NULL and is read again by the next run (one `open` a file and run).
- Backups: a bundle without the column restores (`init_schema` adds it, the backfill fills it); one with it is checked for 0, 1 and NULL. An older build ignores the column (its inserts name their columns); its upsert of a changed file leaves the flag as it was, so the flag may be stale there: a wrong "yes" is a tile whose decoder finds one frame (still), a wrong "no" a tile that waits for the lightbox. Harmless; a current build does not correct it (the flag is not NULL, and the row already shows the file's new fingerprint) until the file changes again.
