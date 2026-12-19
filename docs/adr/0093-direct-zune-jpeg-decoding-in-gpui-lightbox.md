# 0093: Direct zune-jpeg header inspection and whole-JPEG decoding in the GPUI lightbox

- Status: Accepted; partially supersedes [ADR 0051](0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md) (JPEG header inspection and in-budget whole-JPEG decode path)
- Date: 2026-12-19
- Areas: GPUI port, lightbox, decoding, performance
- Related: [lightbox](../subsystems/lightbox.md), [ADR 0046](0046-gpui-lightbox-reads-and-decodes-the-original-itself-within-a-budget.md), [ADR 0050](0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md), [ADR 0051](0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md)

## Context

[ADR 0051](0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md) routed every in-budget still picture (`DecodePlan::Whole`) through GPUI's `Image::to_image_data` and inspected JPEG headers through `image::ImageReader::with_format(..).into_decoder()`. For JPEGs — the most common high-resolution photo format in the lightbox — that path paid several avoidable copies and scalar passes:

- `image::codecs::jpeg::JpegDecoder` copies the entire compressed JPEG byte slice into an owned `Vec<u8>` even when only reading headers in `reduce::declared`.
- On a whole decode, `image` + GPUI performed an extra file copy, RGB-to-RGBA expansion, unblocked EXIF rotation, a scalar R↔B channel swap, and GPUI's `SmallVec::from_elem` full-frame clone (8 B/px peak).
- Meanwhile, `zune-core` and `zune-jpeg` are already built in `src-gpui/Cargo.lock` because `image` and GPUI depend on them.

## Options considered

1. **Keep routing JPEGs through `image::ImageReader` and GPUI's `Image::to_image_data` (ADR 0051).** Simpler, but keeps the redundant copies and slow unblocked EXIF turns on the hottest lightbox decode path. Rejected.
2. **Decode every format directly outside GPUI.** Larger surface area than needed; PNG, WebP, BMP, and GIF do not suffer the same JPEG-specific copies and already have dedicated reduced/animation paths. Rejected.
3. **Depend directly on `zune-core` and `zune-jpeg` in `media_tagger_gpui` for JPEG header inspection and in-budget whole decoding, with fallback to GPUI's decoder for uncommon color spaces (chosen).** Uses the exact same underlying JPEG decoder crate that `image`/GPUI uses, eliminates the redundant copies and unblocked turns, and keeps fallback safety.

## Decision

- **Direct dependencies (`src-gpui/crates/media_tagger_gpui/Cargo.toml`):** `media_tagger_gpui` declares direct dependencies on `zune-core` and `zune-jpeg` (with `x86` and `neon` SIMD features) at the exact versions already present in `src-gpui/Cargo.lock`.
- **JPEG header inspection (`reduce::declared` in `src-gpui/crates/media_tagger_gpui/src/media/reduce.rs`):** Inspects JPEG headers directly via `zune_jpeg::JpegDecoder::new_with_options(Cursor::new(bytes), options)` without copying the compressed buffer. `DecoderOptions` sets `set_strict_mode(false)` (matching `image`'s lenient parsing of restart markers and inter-segment bytes, ADR 0051) and raises `set_max_width(usize::MAX)` and `set_max_height(usize::MAX)` so sequential JPEGs larger than `zune-jpeg`'s default 16,384 px ceiling (up to `MAX_STREAMED_SIDE = 65,535`) whose SOF marker lies past `HEAD_BYTES` still declare their dimensions and route to `DecodePlan::Reduce(Reduction::Scaled)` instead of failing early.
- **Direct whole-JPEG decode (`reduce::decode_whole_jpeg`, called from `media::decode` on `DecodePlan::Whole`):**
  - Probes headers and EXIF orientation once with `zune-jpeg`.
  - For `ColorSpace::YCbCr` and `ColorSpace::RGB`: when no 90°/270° EXIF turn is needed, decodes directly to `ColorSpace::RGBA`, swaps R↔B in place, and applies flip/180° in place with zero second pixel allocation; when a quarter turn is needed, decodes compact 3-byte `ColorSpace::RGB` and fuses RGB→BGRA with a cache-blocked 32×32 transpose (`rgb_quarter_turn_to_bgra`).
  - For `ColorSpace::Luma`: decodes grayscale and expands directly into BGRA with EXIF orientation applied.
  - Wraps the resulting `Bitmap` directly in `RenderImage::new(vec![Frame::new(buffer)])`, avoiding GPUI's `SmallVec::from_elem` clone.
  - Returns `None` for uncommon color spaces (such as `CMYK` / `YCCK`) so `media::decode` falls back to GPUI's `Image::to_image_data`.
- **Unchanged formats:** PNG, BMP, WebP, and GIF keep ADR 0051's `declared` and `DecodePlan::Whole` / `FirstFrame` paths, and over-budget sequential JPEGs continue to use `jpeg-decoder` scaled decode (ADR 0050).

## Consequences

- In-budget JPEG opens avoid the extra compressed-buffer copy, the `SmallVec::from_elem` frame clone, and cache-unfriendly EXIF quarter-turn rotations.
- Header inspection uses the same `zune-jpeg` parser as whole decoding (preserving ADR 0051's single-parser invariant for JPEG) while supporting `> 16,384 px` dimensions so over-budget JPEGs with large metadata prefixes still reach scaled reduction (`reduce::tests::declared_accepts_jpegs_over_16384_px_so_decode_plan_reduces_them`).
- No new third-party crates enter `Cargo.lock`; `zune-core` and `zune-jpeg` match the pinned lockfile versions verified by `cargo xtask lock:sources`.
