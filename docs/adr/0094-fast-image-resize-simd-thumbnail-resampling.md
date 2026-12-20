# 0094: SIMD thumbnail resampling with `fast_image_resize` (`Box`/`Bilinear`)

- Status: Accepted; partially supersedes [ADR 0006](0006-thumb-uri-scheme.md) (thumbnail crop and fit resampler)
- Date: 2026-12-20
- Areas: thumbnails, dependencies, performance, memory
- Related: [thumbnails](../subsystems/thumbnails.md), [testing](../development/testing.md#build-cost), [ADR 0006](0006-thumb-uri-scheme.md), [ADR 0020](0020-exif-orientation-and-legacy-thumbnail-adoption.md)

## Context

[ADR 0006](0006-thumb-uri-scheme.md) introduced IDCT-scaled JPEG decoding and switched tall-image thumbnail crops from Lanczos3 to `image::imageops::FilterType::Triangle`, while non-cropped images used `DynamicImage::thumbnail`. Both paths still ran scalar resampling in the `image` crate and allocated fresh scratch buffers on every thumbnail render. On high-resolution PNG, WebP, GIF, and scaled JPEG sources, software resampling remained a major share of thumbnail worker CPU time.

Code: `src-gpui/Cargo.toml`, `src-gpui/crates/media_tagger_core/Cargo.toml`, `src-gpui/crates/media_tagger_core/src/thumbs.rs` (`THUMB_RESIZER`, `MAX_RETAINED_RESIZER_BYTES`, `thumbnail_dimensions`, `simd_resize_bytes`, `resize_to_rgb8`).

## Options considered

1. **Keep scalar resampling in `image` (`Triangle` / `DynamicImage::thumbnail`).** Zero new dependencies, but leaves SIMD speedups and scratch-buffer reuse on the table. Rejected.
2. **Use `fast_image_resize = "6.2"` for SIMD thumbnail resampling with a thread-local `Resizer` and bounded scratch retention (chosen).** Pure Rust with runtime-dispatched SIMD (AVX2/SSE4.1/NEON), supports in-place source crop rectangles without an intermediate `crop_imm` copy, and exposes `size_of_internal_buffers()` / `reset_internal_buffers()` to bound worker memory.
3. **Bump `THUMB_CACHE_VERSION` from 3 to 4.** Would force every existing library to re-render all cached thumbnails even though `Box`/`Bilinear` produces visually equivalent 390 px thumbnails of the same source version. Rejected, matching [ADR 0006](0006-thumb-uri-scheme.md).

## Decision

- **Dependency (`src-gpui/Cargo.toml`, `src-gpui/crates/media_tagger_core/Cargo.toml`):** Add `fast_image_resize = "6.2"` (`6.2.0` in `Cargo.lock`, pinned to `>= 6.2.0` to include the fix for CVE-2026-139878 crop-box `u32` overflow). Enable `[profile.dev.package.fast_image_resize] opt-level = 2` alongside the other image crates so test builds stay fast.
- **Filter selection and geometry (`thumbs.rs`):**
  - `thumbnail_dimensions` preserves the exact aspect-preserving fit rounding of `image::DynamicImage::thumbnail`.
  - `simd_resize_bytes` passes any tall-image `top_biased_square_crop_rect` directly through `ResizeOptions::crop` (avoiding a separate cropped copy) with `use_alpha(false)`.
  - Uses `FilterType::Box` when downscaling by `>= 2×` on both axes (matching area averaging at roughly half the kernel width of bilinear) and `FilterType::Bilinear` for lighter downscales or upscales.
  - Operates directly on `Rgb8` (`U8x3`), `Rgba8` (`U8x4`, stripped to RGB after resize), and `Luma8` (`U8`, expanded to RGB after resize), converting other pixel layouts via `to_rgb8()` and falling back to `image` (`crop_imm` + `Triangle` / `DynamicImage::thumbnail`) only if `fast_image_resize` declines unusual parameters.
- **Bounded worker-thread scratch memory:** Each thumbnail worker reuses a thread-local `THUMB_RESIZER: RefCell<Resizer>`. Because `fast_image_resize` runs vertical convolution first for `u8` pixel types, internal buffer size scales with `src_w * dst_h * bpp` even when `src_h` is moderate; after every resize, if `resizer.size_of_internal_buffers() > MAX_RETAINED_RESIZER_BYTES` (`2 MiB`), `resizer.reset_internal_buffers()` releases the oversized scratch buffers.
- **Cache version unchanged:** `THUMB_CACHE_VERSION` stays `3`. Existing cached thumbnails remain valid without regeneration; newly rendered thumbnails use the SIMD resampler.

## Consequences

- Thumbnail resizing for PNG, WebP, GIF, and scaled JPEG sources runs with SIMD acceleration and zero per-thumbnail scratch allocation for typical sizes, while persistent scheduler worker threads retain at most `2 MiB` of internal resizer buffers per thread (`thumbs::tests::simd_resize_resets_large_internal_buffers_for_wide_images_and_retains_small_ones`).
- Tall-image crops no longer allocate an intermediate cropped image buffer before resizing.
- Existing libraries require no migration or thumbnail rebuild; newly rendered thumbnails may differ slightly in sub-pixel resampling detail from older `Triangle`/`thumbnail` outputs of the same source version.
- `fast_image_resize` is a crates.io dependency verified by `cargo xtask lock:sources` and `cargo xtask audit:rust`.
