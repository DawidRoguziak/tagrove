---
paths:
  - "src-gpui/crates/media_tagger_client/src/library/**"
  - "src-gpui/crates/media_tagger_client/src/gallery/**"
  - "src-gpui/crates/media_tagger_gpui/src/views/gallery.rs"
  - "src-gpui/crates/media_tagger_core/src/services/asset_query_service.rs"
---

# Library query and gallery

Read `docs/subsystems/library-query-and-gallery.md`.

- Backend query sessions return pages of `AssetSummary` (no tags or byte size). The client's page cache stores summaries verbatim and never fabricates detail fields; details come from the details cache.
- `total` is the grid's count; the cache holds only some pages, so never treat it as the global result list. At most 24 pages are kept, with one request per page offset at a time. Only `Ready` replies for the current generation are accepted; `Stale` schedules one debounced refresh.
- ID ranges come from `get_asset_query_id_range` (`AssetIdRange::Ready(Vec<i64>)` or `Stale`), never through pages, and a range is rejected whole rather than truncated.
- A refresh passes the first visible index as the anchor; the `Ready` result carries that page and its `offset`.
- The scale target is up to 1,000,000 results: the grid keeps one logical `f64` offset and a byte-bounded picture cache (ADR 0042); the fast-scroll pause suspends page demand and asks for cached thumbnails only.
- Invalidation is decided by the query-impact rule (`none` / `tags` / `all`).
- Timeline sections (`{ t: yyyymm UTC, start, count }`) come from the session (ADR 0007). The rail sits beside the position bar, never replaces it, and holds demand while dragging.
