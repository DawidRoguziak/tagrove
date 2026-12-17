# Flat (black or uniform) video and GIF thumbnails

Status: proposed (2026-12-17). Standalone plan, not a port epic.

## Goal

A video or GIF thumbnail that comes out flat (almost all black, a white flash, one colour),
because the clip fades in or starts on a title card, is replaced by the first frame further
on that is not flat. When every frame tried is flat, the thumbnail stays the frame we take
today.
Settings gain an action that renders every video and GIF thumbnail again.

## How it works today

- `thumb_scheduler.rs::process_thumbnail_task`: a video gets up to three ffmpeg attempts
  (`Keyframe` at `resolve_video_seek_seconds(duration)`, `Exact` at the same seek,
  `Exact` at 0 s) and keeps the first one that publishes a target. Images and GIFs go
  through `thumbs::create_image_thumb`, so a GIF is its **first frame**.
- `publish_thumbnail` never replaces an existing target (an existing target wins).
- Identity: `thumb_target` = SHA-256(`THUMB_CACHE_VERSION` = 3, path, size, mtime_ns).
  A recorded path that is not the current target is a *legacy* reference, which the
  worker adopts (moves) when the current rules draw the same picture
  (`adopt_legacy_thumbnail`, ADR 0020) and redraws otherwise.
- Bulk: `render_all_thumbnails` (skips existing current targets),
  `render_failed_thumbnails`, `cancel_render_all_thumbnails`; settings buttons
  `settings.thumbnails.renderAllThumbnails` / `retryFailedThumbnails` / `stopThumbnailRender`.

## Decisions (to confirm)

### 1. What a rejected frame is: one "flat frame" detector in the core

Decided 2026-12-17: reject at **80 %**, and not only dark frames but any **uniform** frame
(black, white flash, a single colour).

`thumbs::is_flat_frame(&RgbImage) -> bool`, pure and unit-tested:

- per pixel Rec.601 luma `Y = 0.299R + 0.587G + 0.114B`, collected in a 256-bin histogram;
- a frame is flat when at least `FLAT_FRAME_SHARE` = **0.80** of its pixels fall inside one
  luma window of `FLAT_LUMA_WINDOW` = 25 levels (any position, a sliding sum over the
  histogram). A black frame is the window [0, 24], a white flash [231, 255], a single
  colour any window, so one rule covers all three.
- Pixels of one luma but different colour (red beside green of equal luma) count as flat;
  that is rare and its only cost is a later frame or the fallback. Record it as a known
  limitation; a chroma check can come later if it shows up.
- Letterboxed frames: bars cover about 25–40 %, below 80 %, so they pass.
- The detector always runs on the **390 px thumbnail** (already in memory for a GIF, the
  decoded JPEG for a video), so it costs about 1 ms; it never decodes an original.

Rejected: ffmpeg `blackframe` + `metadata=select` filter chain in one pass. Faster on
long GOPs, but depends on filters in each packaged ffmpeg (Flatpak, AppImage, native),
covers only black, cannot be shared with GIFs and is hard to test with the fake tools.
Record in the ADR.

### 2. Video: step forward, give up at the end

The existing attempts stay the first step and their result is kept as the **fallback**
(the frame we use today). Only when it is flat:

1. candidate seeks from the first seek `s0` to the end: `s0 + (D - s0) * k / 8`,
   `k = 1..=7` (D = duration; seven points, the last one at about 7/8 of the clip);
   unknown duration: 2, 5, 15, 30, 60, 120 s (a seek past the end gives no frame and ends
   the search);
2. each candidate is one ffmpeg run in `Keyframe` mode (fast; a candidate without a
   frame is skipped, not retried in `Exact`), into a **separate temporary file**
   (`<stem>.probe.tmp.jpg`), decoded and checked;
3. the first non-flat candidate is published as the target; when all are flat (or the
   search budget runs out) the fallback is published;
4. budget: at most 7 extra runs and `VIDEO_DARK_SEARCH_BUDGET` (start: 60 s) for the whole
   search, on top of the existing 45 s per attempt.

Implementation: `thumbs::create_video_thumb` gets a variant that writes to a given
temporary path without publishing; a new `thumbs::render_video_thumb(ffmpeg, task,
DarkSearch)` holds the whole loop (today's three attempts + search) and returns which
frame won (`First`, `Later { seek }`, `FallbackDark`), and `process_thumbnail_task`
calls only it. Every run still passes `LOCAL_VIDEO_INPUT_ARGS` (ADR 0028).

### 3. GIF: the first frame that is not flat

`create_image_thumb` for a GIF source uses `image::codecs::gif::GifDecoder::into_frames`:
frame 1 is scaled/cropped as today (fallback); when flat, the next frames are composited,
scaled and checked, and the first non-flat one wins. Bounds: `GIF_DARK_SEARCH_FRAMES`
(start: 300 frames) and the same `MAX_DECODE_PIXELS` per frame; then the fallback.
Animated WebP/APNG stay as they are (out of scope; the same helper can take them later).

### 4. Existing thumbnails: only through the manual action

Decided 2026-12-17: **no cache version bump.** `THUMB_CACHE_VERSION` stays 3, so existing
thumbnails are served as they are. New renders (on demand, Render all, Retry failed) use
the search from points 2 and 3. A non-flat first frame is drawn exactly as today, so only
the thumbnails that would have been flat differ; existing flat ones change only through the
action in point 5. The rule in `.claude/rules/thumbnails.md` ("a materially different
picture bumps the version") is deliberately not followed here; the ADR records why (the
user chose a manual action over re-checking every legacy reference).

### 5. Settings: "Render video and GIF thumbnails again"

Decided 2026-12-17: it renders **every** video and GIF thumbnail, not only flat ones.

- New button in the Thumbnails section beside the two existing ones;
  key `settings.thumbnails.rerenderAnimatedThumbnails` ("Render video and GIF
  thumbnails again"), its status, progress (`progress.thumbsRerender*`) and error keys,
  in all 11 locales. Confirmation dialog (it can take long on a big library).
- Port: additive method `rerender_video_thumbnails(&self) -> BackendResult<ThumbnailRenderSummary>`,
  `CoreBackend` impl, line in `fake_backend!`, test in `backend/core_tests.rs`.
  The Stop button and `cancel_render_all_thumbnails` work for it (same coordinator, a
  third mode `ForceVideo`, same "one bulk operation at a time" rule).
- Core: `render_video_thumbnails_service`: keyset pages over `kind IN ('video','gif')`,
  tasks with `force: true`, which ignore an existing target and the failure memory.
- Replacing a current target: a forced render writes its temporary file and **renames over**
  the target (atomic on one file system); the token does not change, so when the
  operation ends the settings model emits a runtime event and the adapter's `Thumbnails`
  drops its decoded pictures and pipeline entries (`PictureCache::clear` + textures),
  so tiles ask again.
- Scheduler: `force` is part of the task. A forced task that meets a queued normal job
  of the same target upgrades it; one that meets a running normal job waits for its result
  and is submitted again (test both).
- Summary gains `later_frame` and `flat_fallback` counts (additive fields) so the status
  line can say "N thumbnails got a later frame, M stayed flat".

### 6. ADR

New ADR (next free number, 0089 at the time of writing): flat-frame rule (80 %, 25-level
luma window), video search and GIF search, no cache version bump (manual action instead),
forced re-render that replaces a current target, rejected `blackframe` alternative.
Update `docs/subsystems/thumbnails.md` (video rendering, GIF rendering, cache identity,
bulk section, known limitations, safe-change checklist), `settings-operations.md`,
the port table in `system-overview.md`, ADR index.

## Stages (one commit each)

1. **Detector + GIF search** (core): `is_flat_frame`, GIF frame search. Unit tests with
   synthetic pictures: all black, all white, one colour, 79/80/81 % in one window,
   letterbox, dark scene with a bright object, GIF black→red, GIF all black (fallback =
   frame 1), GIF frame budget.
2. **Video search** (core): `render_video_thumb` with the loop and budget. Tests with the
   system ffmpeg (skip when missing, as today): lavfi `color=black:d=3` + `color=red:d=3`
   concat → red thumbnail; white intro; all-black clip → fallback; unknown duration;
   fake-tool tests for the run count, the budget and that every run carries
   `LOCAL_VIDEO_INPUT_ARGS`; `thumbnail_bulk.rs` integration with a black-intro MP4 and GIF.
3. **Forced re-render** (core + port): service, `force` in the scheduler (upgrade /
   resubmit), rename-over publication, cancellation, summary counts; `core_tests.rs` port test.
4. **Settings UI + client**: command, confirmation, progress/status, runtime event that
   flushes pictures; client tests with `FakeBackend` + `ManualExecutor`, window test in
   `tests/views/settings_ported.rs`, 11 locales (`cargo xtask locale:check`).
5. **Docs + ADR**, then `cargo xtask test:all` and a `/verify-mediatagger` session with a
   seeded black-intro MP4 and GIF (screenshot of the tiles before/after the action).

## Decided 2026-12-17

- Reject threshold 80 %; uniform frames of any brightness, not only dark.
- No cache version bump; existing thumbnails change only through the manual action.
- The action renders every video and GIF thumbnail.
