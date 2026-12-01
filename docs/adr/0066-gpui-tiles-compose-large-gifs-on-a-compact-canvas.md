# 0066: A tile composes a large GIF or APNG on a compact canvas of its own

- Status: Accepted
- Date: 2026-12-01
- Areas: GPUI interface, animated pictures, memory
- Related: [GPUI architecture](../frontend/gpui-architecture.md#animated-pictures), [plan animation-decoder-memory](../plans/animation-decoder-memory/README.md), [ADR 0058](0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md), [ADR 0068](0068-gpui-animation-budgets-from-the-memory-the-machine-has.md)

## Context

A tile plays an animated picture only while its decoder fits the room of the tiles' decoders (128 MiB in ADR 0058). `image`'s animation decoders compose every frame on the file's whole canvas and hand out a copy of it: two pictures of the canvas, eight bytes a pixel, 16.6 MB for a GIF of 1920 × 1080. So about seven 1080p recordings played at once and the other tiles showed their thumbnails, while a tile shows the animation at most 340 CSS pixels wide. `image` 0.25 has no API to compose at a smaller size; `gif` 0.14 and `png` 0.18, already direct dependencies of the adapter, hand out raw frames (their rectangle, disposal, blending, transparency, palette).

## Options considered

1. **W0, keep `image`'s decoders**: exact, but 16.6 MB a 1080p decoder.
2. **W3, compose directly on a canvas of the tile's size**: a frame is mixed into blocks of the reduced canvas as `S + (1 − K) · old`, about 0.8 MB a 1080p decoder. Exact where a frame covers a block whole or not at all, but where it covers part of a block the rest is taken as the block's mean. Implemented and measured against `image`: on a GIF as optimisers write it (only the pixels that changed, the others transparent) a ball moving over a gradient left a visible trail, with errors up to 51/255. Rejected by the gate of the plan.
3. **W1, compose exactly at full size, one picture of colours**: four bytes a pixel, 8.3 MB a 1080p decoder.
4. **W2, compose exactly at full size, an index a pixel**: for a GIF whose frames all take the global palette, one byte of index and one bit of "drawn" a pixel (1.125 bytes), 2.3 MB a 1080p decoder; W1 for any other GIF and for an APNG.
5. **A parser of WebP's `ANMF` frames of our own**: `image-webp` 0.2 composes internally and hands out no raw frames; a parser of our own is new code over untrusted input. Not now.

## Decision

Options 4 and 3 together. A tile's decoder (`Fit::Cover`) of a GIF or an APNG whose canvas would take at least `COMPACT_FROM` (1 MiB) through `image` composes on a `CompactCanvas` (`media_tagger_client::animation`): indexes and a bit a pixel for a GIF without a palette of its own on any frame (the frame descriptors that `gif_frames_within` reads anyway say it), colours otherwise. Frames are composed pixel for pixel as `image` does (disposal to background and to previous, transparency, APNG's `over` and `source`, the default image outside the animation skipped, a frame cut at the canvas) and reduced with the same `AreaReducer`. `FrameSource::decoder_bytes` is what the room is charged: `CanvasKind::bytes` of the compact canvas, or `decoder_bytes` of the canvas for `image`'s decoders. Before a GIF's frames are read its decoder is weighed at the least it may hold (an indexed canvas), and again once it is open.

The lightbox's one decoder, small canvases and animated WebP keep `image`'s decoders.

## Consequences

- A 1080p GIF on a tile holds 2.3 MB (indexes) or 8.3 MB (colours) instead of 16.6 MB: within the 128 MiB of ADR 0058, 57 of 120 such tiles played in the measurement instead of about seven. The frames themselves are unchanged (the same reduction, the same frame budget).
- The composition is exact: `media::animation` tests compare every frame with `image`'s on whole frames, deltas, transparency, both disposals, interlacing, frames past the canvas, a local palette, APNG blending and disposal and a separate default image (at most 1/255 apart, the rounding of APNG's blending), and on an optimised GIF where W3 left its trail.
- A GIF whose descriptors gain a local palette between the scan and a stream's next play of the same file fails its decode, as a changed file did before; its tile shows the thumbnail.
- Holding the indexes needs a transient buffer of one frame's rectangle a step (`gif`'s), as `image` did; it is not charged to the room.
- Follow-up: animated WebP on a compact canvas needs raw frames from `image-webp` or a parser of our own.
