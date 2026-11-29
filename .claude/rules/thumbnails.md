---
paths:
  - "src-gpui/crates/media_tagger_core/src/thumbs.rs"
  - "src-gpui/crates/media_tagger_core/src/services/thumb_*.rs"
  - "src-gpui/crates/media_tagger_core/src/app/bootstrap.rs"
  - "src-gpui/crates/media_tagger_core/src/usecases/thumbs.rs"
  - "src-gpui/crates/media_tagger_core/src/db/thumbnails.rs"
  - "src-gpui/crates/media_tagger_client/src/thumbs.rs"
  - "src-gpui/crates/media_tagger_gpui/src/thumbs.rs"
---

# Thumbnails

Read `docs/subsystems/thumbnails.md`.

- Cache key = SHA-256 of (`THUMB_CACHE_VERSION`, path, size, nanosecond mtime). Every DB write is a compare-and-set on that source version. If the key changes, or the renderer would produce a materially different picture, bump the version and plan cleanup (equivalent resampling or a nearby video keyframe did not bump it; ADR 0006).
- A rendered thumbnail is served only after the version-checked DB update succeeds. A rejected version answers 404 and stays retryable.
- `assets.thumb_path` is untrusted. Before deleting a file, canonicalize the path, reject symlinks and non-files, and require it to stay inside the thumbnail root.
- Locks: render and on-demand thumbnail requests take the `thumb_lock` read guard per short section (never while a render runs or a source file is checked), `clear_all_thumbnails` takes the write guard, and bulk cancel takes no lock (it only sets a flag).
- On-demand thumbnails are requested through the `Backend` port by asset ID and version (`request_thumbnail`: `Ready`, `NotFound`, `Unavailable`, `BadRequest`), never by path, and decoded off the UI thread (`media_tagger_client::thumbs`, `media_tagger_gpui::thumbs`).
- Visible thumbnail jobs are `Interactive` (LIFO) ahead of High (prefetch, FIFO) and Low (bulk); a tile whose prefetch has not arrived promotes the queued job when it scrolls into view (ADR 0021).
- Animated pictures play on tiles as reduced frames within one frame budget (ADR 0058); the thumbnail itself stays static.
- Startup: `app::bootstrap::resolve_ffmpeg_path` picks ffmpeg (the executable's directory first) and `app::bootstrap::start_workers` starts the scheduler (startup fails if a worker fails to spawn) and builds `AppState`.
- Every ffmpeg/ffprobe run on a library video passes `LOCAL_VIDEO_INPUT_ARGS` (`-protocol_whitelist file` and a format list of single-file containers), so a manifest or script named as a video is not followed (ADR 0028).
