# 0095: In-process video container header parser for duration ahead of `ffprobe`

- Status: Accepted
- Date: 2026-12-20
- Areas: thumbnails, scanning, security, performance
- Related: [thumbnails](../subsystems/thumbnails.md), [testing](../development/testing.md#test-runner), [ADR 0028](0028-media-tools-open-only-the-file-they-are-given.md)

## Context

Indexing and video thumbnail rendering call `thumbs::probe_video_duration_ms` to determine each clip's duration (for metadata display and seek-point calculation). Previously, every video file spawned an external `ffprobe` subprocess (with an `ffmpeg` fallback), paying process creation, dynamic linking, and libavformat initialization overhead even when the container duration sits in a few dozen bytes of local header metadata.

At the same time, [ADR 0028](0028-media-tools-open-only-the-file-they-are-given.md) establishes a strict security invariant: media tools must open only the single local file they are given and never follow references, playlists, manifests, or URLs.

Code: `src-gpui/crates/media_tagger_core/src/video_duration.rs` (`probe_container_duration_ms`), `src-gpui/crates/media_tagger_core/src/thumbs.rs` (`probe_video_duration_ms`).

## Options considered

1. **Keep spawning `ffprobe` for every video.** Simple, but slow during large video scans and thumbnail bursts. Rejected.
2. **Add a third-party container demuxer crate (e.g. `symphonia` or `mp4parse`).** Adds dependency surface and maintenance for a task that only needs one header field across three common container families, with `ffprobe` already present as fallback. Rejected.
3. **Add a minimal, pure-Rust in-process header parser for MP4/MOV, MKV/WebM, and single-RIFF AVI with conservative fallback to `ffprobe`/`ffmpeg` (chosen).** Zero new dependencies, zero `unsafe` code, strictly bounded header reads on the single regular file, and exact fallback to ADR 0028's hardened `ffprobe`/`ffmpeg` path for everything else.

## Decision

- **In-process fast path (`src-gpui/crates/media_tagger_core/src/video_duration.rs`):** `thumbs::probe_video_duration_ms` calls `video_duration::probe_container_duration_ms(source_path)` before spawning `ffprobe`.
- **Supported containers:**
  - **ISO BMFF (`MP4` / `MOV`):** walks top-level boxes for `moov` and reads `mvhd` (`version 0` 32-bit and `version 1` 64-bit timescale/duration), rejecting fragmented files (`mvex`) so `ffprobe` handles fragment accumulation.
  - **Matroska / WebM:** reads the EBML header and `Segment` → `Info` (`TimestampScale` + `Duration` 4- or 8-byte float).
  - **Single-RIFF AVI:** reads `RIFF`/`AVI ` → `LIST`/`hdrl` (`strh` stream durations and `avih` fallback), rejecting OpenDML multi-RIFF (`dmlh` / trailing `RIFF` chunks) so `ffprobe` handles multi-RIFF totals.
- **Safety and ADR 0028 invariants:**
  - Pure safe Rust (no `unsafe` code, no new dependencies).
  - Opens only the single path given and requires `metadata.is_file()`; never parses or follows external paths, sibling files, playlists, manifests, or URLs (preserving [ADR 0028](0028-media-tools-open-only-the-file-they-are-given.md)).
  - Enforces strict iteration and bounds caps (`MAX_ISOBMFF_BOXES = 256`, `MAX_EBML_ELEMENTS = 128`, `MAX_RIFF_CHUNKS = 64`), checked offset arithmetic, and file-length clamping so crafted or malformed headers cannot loop or allocate unboundedly.
- **Fallback:** Whenever a file is unrecognized, fragmented, OpenDML multi-RIFF, streaming, or malformed, `probe_container_duration_ms` returns `None` and `probe_video_duration_ms` falls back to `ffprobe` (and then `ffmpeg`) with `LOCAL_VIDEO_INPUT_ARGS` unchanged.

## Consequences

- Standard local MP4, MOV, MKV, WebM, and AVI files resolve their duration in-process in microseconds without spawning `ffprobe`, cutting scan and video-thumbnail latency while preserving exact `ffprobe` fallback for edge-case containers.
- ADR 0028's reference-blocking invariant stays intact: reference fixtures (m3u, pls, HLS, EDL, DASH, `concat`, SDP) are rejected by the header check and then refused by `LOCAL_VIDEO_INPUT_ARGS` on fallback.
- Verified by unit tests in `video_duration.rs` (crafted, truncated, overflow, fragmented, OpenDML, and normal headers) and `video_duration::tests::native_parser_matches_ffprobe_across_generated_containers` (comparing in-process results against real `ffprobe` on generated MP4, MOV, MKV, WebM, and AVI clips, covered by the nextest ffmpeg overrides in `src-gpui/.config/nextest.toml`).
- No schema, IPC, or cache-version changes.
