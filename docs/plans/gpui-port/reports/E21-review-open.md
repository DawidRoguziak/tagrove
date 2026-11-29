# E21 open review findings

Epic: E21 "Natywne wideo (libmpv) w oknie GPUI"
Date: 2026-11-29
Review base: e6f11ce64be75cb7641018eacfa7c192f0216283
Review rounds: 3 (13 findings confirmed and fixed, 0 rejected)

| id | priority | path:line | title | status |
| --- | --- | --- | --- | --- |
| r2-rust-1 | P3 | src-gpui/crates/media_tagger_gpui/src/video/render.rs:214 | Resize render publishes a frame before the session's file has drawn one, so the poster is replaced early | needs-runtime-check |

## r2-rust-1

Lens: review-rust. Confidence 62, origin: introduced.

Missing fact: what libmpv 2.6 software render does when `mpv_render_context_render` is called before any frame has been decoded for the loaded file, and after `stop` tears down the video output. It could return an error, render black, or repeat the previous video's last frame. A real-libmpv diagnostic would settle it: log every frame published between `open` and the first `UPDATE_FRAME`, and check whether it is all black.

### Trigger

Open any video in the GPUI lightbox. The worker queues `loadfile` asynchronously and sends `Opened` right away. The model then sends `RenderSize` (`render_size_effect` on `Opened`), so `set_size` sets `resized = true` before libmpv has decoded a frame of the new file.

### Impact

On `resized`, the render thread calls `mpv_render_context_render` even though `MPV_RENDER_UPDATE_FRAME` was not set. libmpv has no current frame at that point (first open, and after `stop`, which frees the current frame), so it may render an empty (black) picture. That picture is published under the new session; `VideoPlayback::take_frame` accepts it, `video_stage` draws it in place of the thumbnail poster, and `frame_drawn` sends `FrameShown`. Every open would then show a black stage instead of the poster until the first decoded frame, `firstFrame` becomes true and `Busy::Video` clears before a real frame exists, and `lightbox-video` pauses on that black frame. This breaks the documented contract (docs/subsystems/lightbox.md: the thumbnail is the poster until the first frame; E21 acceptance: poster visible until the first frame).

### Suggested fix

In `RenderContext::run`, keep a per-session flag `drawn`. Reset it when `TargetState.session` changes and set it when `mpv_render_context_update` reports `MPV_RENDER_UPDATE_FRAME`. On a `resized` wake with `!drawn`, skip the render and the publish, so only frames libmpv produced for this session's file reach the slot.

### Evidence

- render.rs:211-225: `let new_frame = flags & ...UPDATE_FRAME != 0; if !new_frame && !resized { continue; } ... surface.render(...); let (Some(session), Some(_)) = (session, size) else { continue }; frames.publish(surface.frame(session, width, height));` with no check that the session has had a frame.
- player.rs:527-530: `target.set_session(Some(session))` and `PlayerEvent::Opened` happen before `load_committed` queues `loadfile` with `command_async` (player.rs:569-571).
- model.rs:293: `effects.extend(self.render_size_effect())` on `Opened` leads to `set_render_size`, then render.rs:100-102 `state.resized = true`.
- playback.rs:211-221: `take_frame` accepts any well-formed frame whose session matches; views/lightbox/video.rs:537-592 shows the frame instead of the poster as soon as one exists; playback.rs:250-258 sends `FrameShown` on the first drawn frame.
- tests/video_mpv.rs:96-106: `wait_for_frame` takes the newest frame after sleeping 20 ms in a latest-wins slot, so an early empty frame is replaced before the "not black" assertion; the window tests use FakePlayer.

Counterevidence: libmpv behaviour was traced from memory of the mpv sources, not checked against the installed libmpv. If `mpv_render_context_render` returned an error with no frame, the frame would only be logged and dropped. If the video output survives `stop`, the published picture would be the previous video's last frame under the new session, which is also wrong.

Verifier: the code path is real and no guard was found; the libmpv runtime behaviour could not be verified.
