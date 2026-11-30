---
paths:
  - "src-gpui/crates/media_tagger_core/src/services/video_source_service.rs"
  - "src-gpui/crates/media_tagger_core/src/usecases/video.rs"
  - "src-gpui/crates/media_tagger_client/src/lightbox/**"
  - "src-gpui/crates/media_tagger_gpui/src/video/**"
  - "src-gpui/crates/media_tagger_gpui/src/views/lightbox.rs"
---

# Lightbox and video

Read `docs/subsystems/lightbox.md`.

- The lightbox model in the client (`lightbox/`) takes a ticket for every selection; a detail reply may replace the selection only if its ticket is still current. Navigation uses the query's `total` and the global index, wrapping modulo count; a failed page rolls back and shows Retry. Tag saves are serialized and coalesced by the model.
- Video: one libmpv player per process in the adapter (`media_tagger_gpui::video`), frames drawn by libmpv's software renderer into memory and shown as pictures of the window (ADR 0057); its session model and port are in the client (`lightbox::video`). The core authorizes the canonical path from the asset ID (`usecases/video.rs`, `services/video_source_service.rs`, `resolve_video_source` of the `Backend` port).
- `PLAYER_OPTIONS` and `SCRIPT_OPTIONS` (`video/player.rs` of the adapter) keep libmpv on the one authorized file: no playlist, manifest or script content is followed, no `yt-dlp` hook, no user mpv configuration (ADR 0028). Do not loosen them without a new ADR.
- The real libmpv is covered by the ignored `tests/measure/video_mpv.rs` of the adapter; the window tests use a scripted player. Xvfb screenshots of MP4 pixels are unreliable; audio/video sync and frame pace need a real desktop.
