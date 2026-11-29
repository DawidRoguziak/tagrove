---
paths:
  - "src-gpui/crates/media_tagger_core/src/db/mutations.rs"
  - "src-gpui/crates/media_tagger_core/src/utils/tags.rs"
  - "src-gpui/crates/media_tagger_client/src/search/**"
  - "src-gpui/crates/media_tagger_client/src/tagging.rs"
  - "src-gpui/crates/media_tagger_client/src/bulk/**"
  - "src-gpui/crates/media_tagger_client/src/library/tags.rs"
---

# Search, tags, bulk, media groups

Read `docs/subsystems/search-tags-and-media-groups.md` (it covers search grammar, selection gestures, and tag-write semantics).

- Search has separate draft and applied state. Only a submit applies filters. Operators `tags`, `tags:N`, and `gN:value` must be the only token. Quotes make a literal. The backend re-normalizes every filter.
- Tag rule (`utils/tags.rs` of the core; the client calls it through the backend adapter): trimmed, lowercased, and no whitespace (U+FEFF counts; legacy stored rows are split on read, not migrated; ADR 0033), comma, semicolon, or control characters. The backend decides.
- With one selected asset, edits replace its tags (`set_asset_tags`). With several, edits are add-only (`merge_asset_tags_bulk`).
- After a successful write, publish the canonical returned tags. Partial bulk results publish only acknowledged IDs.
- Bulk selection is a spec (ADR 0008): session ranges plus small `excluded`/`included` ID maps. Ranges ≤ 10,000 positions resolve to IDs at once and survive filters; larger ranges are never materialized in the client, are written through `apply_selection_mutation` (all or nothing, `stale` on a changed session) and are cleared with a notice when the session changes.
- A spec write takes the library-wide queue turn and drops every cached tag list and detail; never send a spec write outside that turn.
- If you change copy or accessible names, update the window tests, the driver's steps and the verify-mediatagger recipes.
