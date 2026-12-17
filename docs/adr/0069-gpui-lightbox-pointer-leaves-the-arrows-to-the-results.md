# 0069: In the lightbox a pointer leaves the arrows to the results

- Status: Accepted; its press on the video (the picture, a slider or a button of the bar) superseded by [0088](0088-gpui-lightbox-pointer-on-the-video-gives-the-arrows-to-the-video.md) (a press on the video gives the arrows to the video)
- Date: 2026-12-01
- Areas: lightbox, video, keyboard and focus
- Related: [lightbox](../subsystems/lightbox.md#the-video), [GPUI architecture](../frontend/gpui-architecture.md#keyboard-and-focus), ADR 0056

## Context

The lightbox took its keys from the Solid lightbox, where a press on a native video control or a range input focused it, and the focused element kept the arrows. Ported as they were, they trapped the keyboard. A press on the seek bar or the volume slider focused the slider, whose arrows then moved it. A click on the picture focused the player, and a press on a button of the bar focused the button, whose arrows then seeked. After Enter added a tag, the field kept the focus and the arrows moved its caret. Nothing but Tab moved the focus back: a press on a blank part of the dialog moved nothing, and Escape in the field closed the whole lightbox. Users saw arrows that "stopped working" after scrubbing a video or adding a tag.

## Options considered

1. **Keep the keys of the focused element** (the Solid behaviour). Faithful, but the arrows, which page through results and are the lightbox's main key, are lost after any pointer interaction with the video or the tag field, with no visible way back.
2. **Bind the arrows to the lightbox everywhere**, ahead of the controls. Breaks the sliders and the seek keys for keyboard users and the caret keys of the text fields.
3. **A pointer leaves the focus on the dialog; Tab still focuses the controls**, and the focus can be taken out of a field with Escape or a press beside it.

## Decision

Option 3, in `views/lightbox.rs` and `views/lightbox/video.rs` of the adapter:

- A left press inside the dialog that no control took (`!window.default_prevented()`) gives the focus to the dialog (`LightboxView::dialog_pressed`), as a press on the blank part of the bulk dock gives it to the grid.
- A press on the video's picture, a button of its bar or a slider gives the focus to the dialog, not to the control. A speed menu opened or closed by a pointer press gives its focus back to the dialog, one opened and closed by keys gives it back to the speed button.
- Space on the dialog itself toggles the video's pause (`dialog_key`), so a click on the picture followed by Space still pauses.
- Escape in a field of the side panel (the tag editor, the media group's key and order) gives the focus to the dialog first, unless a delete confirmation is open or the lightbox is fullscreen; the next Escape goes on as before.
- After Enter adds a tag, the field keeps the focus for the next tag.

## Consequences

- The arrows go to the previous and next result after any pointer interaction with the lightbox except a press on a text field. The keys of the player, the bar's buttons and the sliders are reached with Tab only.
- Closing the lightbox from a focused side-panel field takes two Escapes.
- Tested by the window tests `escape_or_a_press_beside_the_tag_field_gives_the_arrows_back_to_the_results` (`tests/lightbox/lightbox_ported.rs`), `a_press_on_the_seek_bar_leaves_the_arrows_to_the_results`, `the_seek_bar_focused_by_tab_keeps_its_arrows`, `the_arrows_seek_on_the_player_and_navigate_elsewhere` and `the_speed_menu_closes_with_escape_or_a_press_beside_it_and_sets_the_rate` (`tests/lightbox/video_window.rs`).
