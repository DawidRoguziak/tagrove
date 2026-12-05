# 0081: Tag icons are 32 px

- Status: Accepted
- Date: 2026-12-05
- Areas: data safety, backup format, tags, interface, memory
- Related: [data safety and portability](../subsystems/data-safety-and-portability.md), [database](../subsystems/database.md), [search, tags and media groups](../subsystems/search-tags-and-media-groups.md), [GPUI architecture](../frontend/gpui-architecture.md), plan [tags v2](../plans/tags-v2/README.md), [ADR 0079](0079-tag-icons-are-exactly-64-px.md) (whose size this record replaces), [ADR 0050](0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md), [ADR 0077](0077-tag-definitions-on-the-backend-port.md)

## Context

[ADR 0079](0079-tag-icons-are-exactly-64-px.md) fixed the stored tag icon at exactly 64 by 64 pixels and made the header check before a decode, and the exact-size backup validation, the mechanism that keeps a hand-made backup from planting a giant picture. A chip draws an icon at 14 to 24 px (round, covering its disc), so a 64 px icon is always reduced and is four times the pixels and the memory of what is seen. 32 px is as sharp as the largest chip (24 px) needs on a display at the scale of 1, and it keeps the cache of decoded pictures small. The tag icons are not released yet (they exist only on the branch of tags v2), so no stored icon of 64 px has to stay valid.

## Options considered

1. **Keep 64 px.** Sharper at twice the scale, four times the pixels and the cache budget. Rejected by the request.
2. **32 px, with the mechanism of ADR 0079 unchanged (chosen).**
3. **Accept both sizes (32 and 64) in validation.** Adds a compatibility rule for data that was never released, and a budget for the larger size. Rejected.
4. **Re-encode a stored 64 px icon in the core at start-up.** A data change for a development profile only. Rejected: a 64 px icon in such a profile is refused by the interface and shows the placeholder disc until the user chooses the icon again.

## Decision

- `models::TAG_ICON_SIZE` is 32. `encode_tag_icon` still cuts the centred square and scales it with Lanczos3 to `TAG_ICON_SIZE`, and stores an RGBA PNG.
- Backup validation (`db/tag_definitions.rs`) requires an IHDR of exactly 32 by 32. A bundle with a 64 px icon is rejected as any other size is.
- The interface refuses, from the header and before any decode, a side of 0 or more than `TAG_ICON_SIZE` (`thumbs::decode_png_picture`). An icon refused or undecodable is remembered as failed in `tag_icons::TagIcons` until it is released, so no frame decodes it again and the chip keeps its disc; a 64 px icon left in a development or E2E profile by an earlier build ends here.
- **A texture with a border.** A chip draws an icon of at most 32 px at 14 to 24 px, which is larger than the picture on a display at twice the scale (an 18 px icon is 36 device pixels) or more, and the texture lies on a shared atlas page without a gap ([ADR 0050](0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md)). `decode_png_picture` therefore returns the icon with `thumbs::TAG_ICON_BORDER` (one) pixel of its own edge pixels on every side (`media_tagger_client::lightbox::with_edge_border`), and `ui::tag_chip::icon_element` paints it from a `canvas` with `Window::paint_image`: the visible bounds are the round icon's, the texture's bounds are larger by the border as drawn, as the lightbox's stage does. GPUI's `img` element cannot lay a texture out like that.
- **Budget.** A decoded icon is a texture of 34 by 34 pixels, 4,624 bytes (it was 16 KiB at 64 px). `tag_icons::DECODED_BUDGET` is lowered from 16 MiB to 4 MiB: about nine hundred icons, several times `MAX_VISIBLE_ICONS` (192) of one view. The client's cache of PNG bytes (4 MiB) is unchanged.

## Consequences

- Stored icons and backups are a quarter of the pixels; the 256 KiB byte limit of ADR 0076 stays.
- ADR 0079's size is replaced; its header check, its exact-size validation and its refusal in the interface stay as the mechanism. ADR 0077's "scales it to `TAG_ICON_SIZE` (64)" reads 32 now.
- A profile that holds an icon written before this change shows the placeholder disc for that tag, and a backup exported before it is refused at restore with the message "not 32x32 pixels"; neither is a released state.
- Tests: the broken-backup cases in `db/tag_definitions.rs` (33x32, 32x31, 64x64, zero and `u32::MAX` sides, a signature without a header), the encoder tests in `usecases/tags.rs` (32 by 32, alpha, centred square), the adapter's window tests of a refused icon (33, 64 and 512 px, once and not again), of the bordered 34 px texture and of the cache budget, and the window spec `tags-v2`, which reads the IHDR of the stored icon (32 by 32) from `media.db`.
