# 0077: Tag definitions on the Backend port

- Status: Accepted
- Date: 2026-12-05
- Areas: Backend port, database, tags, data safety
- Related: [search, tags and media groups](../subsystems/search-tags-and-media-groups.md#tag-definitions-on-the-port), [database](../subsystems/database.md#reads-and-writes-of-definitions), [settings operations](../subsystems/settings-operations.md#tag-rename-merge-and-delete), plan [tags v2](../plans/tags-v2/README.md) (stage 2), [ADR 0076](0076-tag-definitions-schema-version-4-and-the-orphan-rule.md)

## Context

[ADR 0076](0076-tag-definitions-schema-version-4-and-the-orphan-rule.md) put the tables of tag definitions into the schema. The interface needs them through the `Backend` port: a tag with its category, colours, icon and meta-tags, a tags page that lists and edits them, and rename, merge and delete of a tag. The port changes are not additive: `set_asset_tags` gains a parameter and the tag list changes its item type, so every model and fake that touches them changes in the same commit. The decision also fixes rules other stages rely on: which writes bump the library revision, how an icon is made and versioned, and how rename and delete interact with the client's mutation barrier.

## Options considered

1. **Methods per operation on the port, SQL in `db/tag_catalog.rs`, one use-case file `usecases/tags.rs`.** Chosen.
2. **One generic "update tag" call carrying every field.** Fewer methods, but a half-valid request needs partial-failure rules, and the style, category, icon and links have different revision and validation rules. Rejected.
3. **The client reads icons from the file and sends bytes.** The client would decode pictures and the limits would live in two crates. Rejected: the core reads the chosen file, so the pixel and size limits are in one place.
4. **Bump the library revision on every definition write.** A style, category or icon write changes no query result, and a bump invalidates every query session and the page cache for nothing. Rejected.
5. **Icon version from `MAX(version) + 1` of `tag_icons` alone.** After the newest icon was cleared or merged away, the next icon would reuse a version, and a client cache keyed by tag and version could show a replaced picture. Rejected for the counter below.
6. **Rename and delete as several calls of the client.** A crash or a second writer between calls leaves half a merge. Rejected: each is one core transaction.

## Decision

- **Port surface.** `list_tags` returns `TagListPage { items: Vec<TagInfo>, total }` (was names); `TagInfo` is the `tags` row with `category_id`, `text_color`, `bg_color` (`0xRRGGBBAA`), `icon_version` and `has_links`. New methods: `list_tag_definitions`, `get_tag_definition`, `get_tag_links`, `create_tag`, `update_tag_style`, `set_tag_category`, `set_tag_icon(tag_id, path)`, `clear_tag_icon`, `get_tag_icons`, `set_tag_meta_tags`, `list_tag_categories`, `create_tag_category`, `update_tag_category`, `delete_tag_category`, `move_tag_category`, `rename_tag` and `delete_tag`. `set_asset_tags` gains `new_tags_category: Option<i64>`: a tag the write creates is put in that category in the same transaction; every current caller passes `None`. Refusals are `models::tag_errors` texts (`i18n:tags.errors.*`). Every method has a `fake_backend!` handler and a port test in `backend/core_tests.rs`.
- **A definition write defines the tag.** Style, category, icon and meta-tag writes upsert the tag's `tag_meta` row, so the tag outlives its last asset under the orphan rule of ADR 0076. `create_tag` makes the `tags` row and an empty `tag_meta` row; a name another tag has is `TAG_EXISTS`. A meta-tag named by `set_tag_meta_tags` that does not exist is created defined.
- **Revision rules.** Writes that change what a query returns bump `general` in their own transaction: a changed set of links (`set_tag_meta_tags`), `rename_tag` (also a merge) and `delete_tag`. Creating a tag, style, category, icon and category writes bump nothing; they change no query result and the client refreshes its `KnownTags` itself after them. A rename to the same name and an unchanged link set bump nothing.
- **Icons.** The core reads the chosen file (a regular file, at most `MAX_TAG_ICON_SOURCE_BYTES`, 32 MiB; the kind is checked before the open and the open never blocks, so a FIFO is refused), accepts PNG, JPEG, WebP and GIF (first frame), refuses more than `MAX_TAG_ICON_SOURCE_PIXELS` (40 megapixels) from the header before decoding, applies the EXIF orientation, cuts the centred square, scales it to `TAG_ICON_SIZE` (64) with Lanczos3 and stores an RGBA PNG of at most `MAX_TAG_ICON_BYTES` (256 KiB, the limit of ADR 0076). `get_tag_icons` takes at most `MAX_TAG_ICON_BATCH` (256) IDs. Decoding happens before a connection is taken.
- **The icon version never repeats.** A version is one above both `library_metadata.tag_icon_version` and the largest stored version, and the counter is written in the same transaction as the icon, so a version is not handed out twice in a library, also after an icon was cleared, merged away or its tag deleted. A client cache keyed by tag and version stays correct.
- **The extra index.** `idx_tag_icons_version` on `tag_icons(tag_id, version)` covers the icon version of a list of tags, so `list_tags` and `list_tag_definitions` never read icon bytes. It is created by `init_schema` with `IF NOT EXISTS`, like the tables of ADR 0076, and changes no existing table. `list_tags` and `list_tag_definitions` without a category filter cut the page from `tags` alone and join `tag_meta` only for the rows of the page.
- **Rename onto an existing name merges.** `rename_tag` to a name another tag has (without regard to case) moves the assignments to that tag, merges the definition by the canonical-merge rule of ADR 0076 (the tag that had the name wins every conflict; links that would become a self-link, repeat or close a cycle are dropped), recounts `tag_count` and deletes the renamed tag.
- **Rename and delete are single transactions in the mutation barrier.** Each is one immediate transaction on an ordinary pooled connection (not the user-write one). They rewrite assignments across the library like CSV import, so the client runs them inside its mutation barrier (plan stage 8), not as an ordinary interactive write; `delete_tag` also deletes the definition, icon and links explicitly.

## Consequences

- Every model and fake that listed tag names or called `set_asset_tags` changed in the same commit; the `Backend` fake records the new methods.
- The interface must refresh its known tags after the writes that bump nothing; a model that relies on the revision alone would miss a colour, category or icon change.
- A new write of a definition must call the define step and follow the revision rules above; tests in `db/tag_catalog.rs` pin each, the plan of the list queries and the unique icon versions.
- Schema: one extra index and one `library_metadata` key, both added by the idempotent `init_schema`; the schema stays at version 4 and a version-4 library from before the index gets it on the next start.
- Not decided here: the semantics of meta-tags in search (plan stage 3) and the tags page (stage 7).
