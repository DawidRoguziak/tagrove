# 0079: Tag icons are exactly 64 px

- Status: Accepted
- Date: 2026-12-05
- Areas: data safety, backup format, tags, interface
- Related: [data safety and portability](../subsystems/data-safety-and-portability.md), [database](../subsystems/database.md), [search, tags and media groups](../subsystems/search-tags-and-media-groups.md), plan [tags v2](../plans/tags-v2/README.md) (stage 5), [ADR 0076](0076-tag-definitions-schema-version-4-and-the-orphan-rule.md), [ADR 0077](0077-tag-definitions-on-the-backend-port.md), [ADR 0081](0081-tag-icons-are-32-px.md) (supersedes the size)

## Context

[ADR 0076](0076-tag-definitions-schema-version-4-and-the-orphan-rule.md) accepts a tag icon in a backup when it is a PNG blob of at most 256 KiB, and keeps room for a larger icon size later. The interface decodes every icon it draws (`media_tagger_gpui/src/tag_icons.rs`) and budgets 16 KiB of pixels per icon. A PNG of a few hundred bytes can declare dimensions in the tens of thousands, so a hand-made backup could plant an icon whose decode exhausts memory when a chip draws it. The only writer of icons, `encode_tag_icon` ([ADR 0077](0077-tag-definitions-on-the-backend-port.md)), always stores exactly 64 by 64 pixels (`models::TAG_ICON_SIZE`).

## Options considered

1. **Check the declared size where the picture is decoded only.** Protects the interface, but the library keeps a broken icon that no screen can show. Not enough alone.
2. **Accept any size up to a pixel limit.** Keeps room for a larger icon later, but the decoded budget of the interface then has to follow the largest allowed size.
3. **Require exactly `TAG_ICON_SIZE` in backup validation and refuse a larger declared size before a decode.** Chosen.

## Decision

- Restore validation (`db/tag_definitions.rs`, called from `validate_backup_database`) refuses a bundle whose `tag_icons.png` does not start with a PNG signature and an `IHDR` chunk declaring exactly `TAG_ICON_SIZE` by `TAG_ICON_SIZE` pixels.
- The interface reads the PNG header before decoding a tag icon (`thumbs.rs`, `decode_png_picture`) and refuses a missing header or a side of 0 or more than `TAG_ICON_SIZE`; the chip keeps its placeholder.
- This narrows ADR 0076's backup rule; the 256 KiB byte limit stays.

## Consequences

- Every bundle the app writes passes, because the icon writer always resizes to the exact size. Bundles of versions 1-3 carry no icons.
- A future icon size is a format change: it needs a new ADR, a new size accepted by validation, and a decoded budget sized for it. ADR 0076's note about room for a larger icon size now applies to the byte limit only.
- Tests: the broken-backup cases in `db/tag_definitions.rs` (65x64, 64x63, zero and `u32::MAX` sides, a signature without a header) and the adapter's window test of a refused icon.
