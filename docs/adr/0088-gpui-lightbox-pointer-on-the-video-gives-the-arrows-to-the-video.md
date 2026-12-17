# 0088: A pointer press on the video gives the arrows to the video

- Status: Accepted
- Date: 2026-12-16
- Areas: lightbox, video, keyboard and focus
- Related: [lightbox](../subsystems/lightbox.md#the-video), [GPUI architecture](../frontend/gpui-architecture.md#keyboard-and-focus), partially supersedes [0069](0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md), ADR 0056

## Context

ADR 0069 answered a real trap: after a click on the video or a tag field, nothing but Tab took the focus away, so the arrows "stopped working" for the results. It fixed that in two ways at once: a press on a part of the dialog that no control takes gives the focus to the dialog, and a press on the video (the picture, the seek bar, a slider or a button of the bar) never focuses the video at all.

The first part is what was asked for. The second went further than asked and is now the bug: a user who clicks the seek bar and presses Arrow right expects the video to jump forward, and the lightbox shows the next result instead (`track_pressed` and `player_clicked` in `src-gpui/crates/media_tagger_gpui/src/views/lightbox/video.rs` call `focus_dialog`; `dialog_pressed` in `views/lightbox.rs` moves a focused video control's focus to the dialog). The seek bar reached by Tab has a second fault: its arrows move it by a thousandth of the duration (`SEEK_KEY_STEP`), 0.06 s of a one-minute video, while its tooltip promises "Arrow keys seek ±5s when focused" (`docs/design/tooltips.md`).

## Options considered

1. **Keep ADR 0069 as it is.** The arrows always page through results after a pointer; a user who wants to seek with the keys has to Tab to the player. This is the reported bug.
2. **Return to the Solid behaviour: the pressed control keeps the focus and its own keys.** The seek bar's arrows would move it, the volume slider's would change the volume, the speed button's would do nothing. Three different meanings of the arrows for presses a user sees as "clicked the video", and the speed button would swallow them.
3. **A pointer press anywhere on the video gives the focus to the player** (`KeyContext::VideoPlayer`): the arrows seek by five seconds and Space and Enter toggle the pause, whatever part of the video was pressed. The way out of ADR 0069 stays: a press on any other part of the dialog, or Escape, gives the focus to the dialog, and the arrows go to the results again.

## Decision

Option 3, in `views/lightbox.rs` and `views/lightbox/video.rs` of the adapter:

- A left press on the video's picture, the seek bar, the volume slider or a button of the bar gives the focus to the player (`player_focus`), not to the dialog and not to the pressed control. The press does what it did before (pause, seek, volume, mute, speed menu, fullscreen). A speed menu closed by a pointer gives the focus back to the player.
- On the player Arrow left and right seek by `SEEK_STEP` (5 s), as they do when Tab reaches it.
- A press inside the dialog outside the video that no control takes still gives the focus to the dialog (`dialog_pressed`, ADR 0069), also when the player or a control of the bar has it.
- Escape on the player or a control of the bar gives the focus to the dialog first, after the speed menu and the video's fullscreen and unless a delete confirmation is open; the next Escape closes the lightbox, as Escape in a field of the side panel does.
- The seek bar reached by Tab takes Arrow left and right as five seconds back and on (`PlayerCommand::SeekRelative`), as its tooltip says; Page Up, Page Down, Home and End keep their steps. The volume slider reached by Tab keeps its own arrows (±1).
- The rest of ADR 0069 holds: the tag and group fields, Space on the dialog, Enter keeping the focus in a tag field.

## Consequences

- After a click on the video the arrows seek; after a click beside it (the stage around the picture, the side panel's blank part, a text) or Escape they page through results. The player shows no focus ring after a pointer (ADR 0056).
- Closing the lightbox from a focused video control takes two Escapes, as from a field.
- The volume slider is no longer moved by the arrows after a press on it; Tab still reaches it with its keys.
- The picture marks its own press (`player_pressed`), which the dialog's press reads, so a press on the picture keeps the player's focus and a press on anything else that prevented the default does not.
- Tested by the window tests of `tests/lightbox/video_window.rs`: `a_press_on_the_seek_bar_gives_the_arrows_to_the_video` (replaces `a_press_on_the_seek_bar_leaves_the_arrows_to_the_results`), `the_seek_bar_focused_by_tab_seeks_five_seconds` (replaces `the_seek_bar_focused_by_tab_keeps_its_arrows`), `the_arrows_seek_on_the_player_and_navigate_elsewhere` (a click on the picture or a bar button now seeks; Escape gives the arrows back), the speed-menu test (a pointer choice leaves the focus on the player), `escape_closes_the_speed_menu_then_fullscreen_then_the_lightbox` (`tests/lightbox/video_ported.rs`), and the E2E spec `video` (VID-2).
