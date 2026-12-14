# 0049: The GPUI scrollers besides the gallery share one overlay scrollbar, modelled on the bar WebKitGTK was seen to draw

- Status: Accepted; its measures and colours (strip, thumb widths, the line around the thumb) superseded by [0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md); timings and press rules stand
- Date: 2026-11-27
- Areas: GPUI port, frontend conventions, settings, search, lightbox, bulk dock
- Related: [frontend conventions](../frontend/gpui-architecture.md), [GPUI interface](../frontend/gpui-architecture.md#differences-from-the-former-interface), [testing](../development/testing.md#gpui-workspace), [ADR 0042](0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md) (the gallery keeps its own position bar; nothing of it changes here), [ADR 0039](0039-gpui-overlay-layers-and-controls.md)

## Context

The pinned GPUI ships no scrollbar. The gallery draws its own position bar ([ADR 0042](0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md)); every other scroller of the GPUI interface scrolled by wheel and keys and showed no position. In the Tauri interface each of them is an `overflow: auto` element, and WebKitGTK draws its overlay scrollbar over it. `src/styles.css` gives `.gallery-scroll` and `.panel-scroll` `scrollbar-width: thin` and `scrollbar-color: var(--border-strong) transparent`; the `::-webkit-scrollbar` rules beside them do not take effect in the WebKitGTK the application runs on (no layout space is taken and the bar is not the 8 px one they describe).

The bar was looked at before anything was built, in the E2E build of the Tauri interface (WebKitGTK 2.54.2, `bun run app:control`, private Xvfb display, 2026-11-27), on the settings page (`.gallery-scroll`) and on the unfolded licence text inside it (`overflow-auto`, no class), by screenshots of the display and pixel reads:

| Asked | Observed |
| --- | --- |
| Three wheel steps on the page, then screenshots every 0.35 s | The thumb was at 92% when the wheel command returned, full until 2.3 s after it, then 83%, 50%, 33%, 20%, 8%, 4% and gone 4.9 s after it: a rest of two seconds after the scroll ended and a fade that fits an ease-out cubic over three seconds |
| A pointer move inside the page, away from the bar | The bar showed, as after a scroll |
| The pointer resting in the bar's strip for four seconds | The bar was gone: resting there does not keep it |
| A pointer move inside the nested licence text, the page's bar hidden | The text's bar showed, the page's did not |
| The thumb with the pointer elsewhere | 3 px wide, 3 px from the right edge, with a 1 px line around it; colour `--border-strong` in both themes (the nested text inherits `scrollbar-color`) |
| The pointer in the strip | Thumb 8 px wide, 6 px from the edge, and a 1 px outline of the track from 6 px below the top to 6 px above the bottom; under the pointer the thumb is lighter (`#2c2e31` became `rgb(120,125,133)`, `#ccd7d0` became `rgb(242,255,247)`), which is WebKit's `Color::lightened()` |
| Where the strip ends | The bar widened with the pointer 18 px from the edge and not 22 px from it; `GalleryGrid.tsx` measured 21 px |
| The thumb's length | 368 px of an 888 px track for a 900 px viewport over about 2,170 px of content; 28 px on the licence text, whose share is under 3% |
| A primary press on the track at y = 560 and at y = 700 | The thumb's middle went to the pointer both times: a jump, not a page step (GTK's `gtk-primary-button-warps-slider`, on by default) |
| A drag of the thumb by 100 px | The thumb moved 100 px |
| Tab to the Back button, a press on the track, then Enter | The page went back: the press had left the focus on the button |
| The line around the thumb | Darker than what is under it in the dark theme (`#141618` became `#101213`), lighter in the light theme (`#f4f6f5` became `#f8faf9`) |

Two of these contradict what the work was asked to assume: the bar shows on a pointer move anywhere over the scroller, not only over its strip, and it does not stay while the pointer rests in the strip; and the rest is two seconds followed by a long fade, not about one second. The observation was followed.

Not observed: the time the bar takes to appear (one sample, 92% some tenths of a second after the event, fits an ease-out cubic over one second and rules out an instant appearance), the tag list's scroller, which sets no `scrollbar-color` and is outside `.gallery-scroll` (its thumb has WebKit's default colour), and the minimum length of a thumb with `scrollbar-width: thin`.

Constraints of the pinned GPUI:

- A redraw is a frame of the whole window, so a bar that animates costs whole frames.
- An element of our own cannot record a debug selector (`Window::record_debug_bounds` is `pub(crate)`, `crates/gpui/src/window.rs` line 1091).
- A `div` measures what it can scroll from the layout boxes of all its children, the absolutely placed ones included (`crates/gpui/src/elements/div.rs`: the `child_min`/`child_max` loop of `Div::prepaint`, lines 2087 to 2114, and the padding added to it in lines 2560 to 2590).
- A `list` estimates the height of rows it has not measured (`ListState::reset_with_uniform_height`), and offers the calls a scrollbar needs (`max_offset_for_scrollbar`, `set_offset_from_scrollbar`, `scrollbar_drag_started`; `crates/gpui/src/elements/list.rs` lines 746 to 800).

## Options considered

1. **Leave the scrollers without a bar.** The gap handed to E22: no position, and no way to scroll a long page with the pointer alone.
2. **A bar per view, like the gallery's.** The gallery's bar is a tab stop with keys, a slider for a million rows; ten copies of pointer handling for plain scrollers would drift apart.
3. **A dependency (`gpui-component`, Zed's `ui` crate).** [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md) allows GPUI from the Zed repository only and no component crate.
4. **A classic bar that takes layout space.** Not what the webview shows, and every layout copied from the Solid classes would move.
5. **One overlay primitive: the rules in the client crate, one element in `ui/` that reads a scroll handle.** Chosen.
6. **Show the bar only for the strip and a recent scroll, with a one-second rest.** What was asked for; cheaper in frames. Rejected for the observation above: the reference shows the bar on any pointer move over the scroller.
7. **Keep a bar's state in the window's element state only.** No field in the view, but a test could not read what was drawn (no debug selector for an element of our own).

## Decision

- `media_tagger_client::controls::scrollbar` holds the rules. `ScrollbarMetrics` and `ScrollbarDrag` moved there from `gallery::scrollbar`, which re-exports them and keeps `ScrollbarMetrics::new` with the position bar's inset and minimum thumb; the gallery's behaviour and tests are unchanged. `OverlayScrollbar` is the visibility state machine over a clock the caller supplies: `activity(now)` (a scroll, a pointer move over the scroller), `drag_started`/`drag_ended`, `opacity(now)` and `deadline(now)`, which is `NextFrame` while the bar appears or fades, `At(time)` while it rests and `None` while it is hidden or its thumb is held. The times are `OVERLAY_APPEAR` 1 s, `OVERLAY_HOLD` 2 s and `OVERLAY_FADE` 3 s, both curves an ease-out cubic; only the opacity changes. `overlay_bar_layout` gives the strip (21 px), the track (6 px inset) and the thumb (viewport's share of the track, at least 28 px; 3 px wide, 8 px in the strip), `overlay_scrollbar_visuals` the colours (`--border-strong`, its lightened shade under the pointer, the line around it).
- `media_tagger_gpui::ui::scrollbar` draws it. A view keeps an `OverlayScrollbar` beside the scroller's `ScrollHandle` and adds `bar.element(&handle)` as the scroller's last child; for a `list` the element follows it in its parent. `ScrollArea` pairs a handle with a bar for a scroller that is not always drawn and puts it back to its top when it goes. The element has no size and no inset, paints at the bounds the scroll state reports, and inserts two hitboxes: the scroller (pointer moves) and the strip (`BlockMouseExceptScroll`: the wheel still scrolls, nothing under the strip is hovered or pressed).
- A press in the strip is the bar's whatever the button: it calls `prevent_default` and stops the event, so no element is pressed and the focus stays. The primary button on the thumb starts a drag; beside it, it jumps so that the thumb's middle is under the pointer and drags on. The bar has no focus handle, no key and no accessibility node.
- Of two scrollers under the pointer the smaller, which is the inner one, shows its bar for a move.
- One timer per bar waits for the end of the rest and asks the model again when it wakes, so moves during the rest start no timer and draw no frame. It belongs to the `OverlayScrollbar` and is also dropped by the first frame drawn without the element (a guard in the element's window state). A hidden bar asks for no frame and holds no timer.
- A scroll that belongs to a start state shows no bar: the navigation click of a comparison scenario calls `OverlayScrollbar::rest`, so a GPUI capture never holds a bar. The Tauri captures of the settings scenarios do hold WebKit's bar, because they are taken within its rest after the driver's click; a GPUI run made before `rest` existed drew the thumb in the same colour, width and place and with the same lower end, to the pixel, and shorter by the header's share. A transient part of a Tauri capture is not copied into a start state, as with the GTK tooltip of `tag-list-modal`.
- A press at the very end of a `list`'s track asks the list for its end by name (`scroll_to_end`), because the end of an estimated height is not the end once the last rows are measured.

## Consequences

- Every scroller below `views/` has a bar; a unit test of `ui::scrollbar` counts scrollers and bars per file and fails for a new scroller without one. The inventory and what each stands for in the Solid sources is in [frontend conventions](../frontend/gpui-architecture.md).
- The right 21 px of a scroller whose content scrolls take no press and show no hover or tooltip of what lies there, as in the webview. Content that fits has no strip.
- A pointer that moves over a scroller costs up to a second of frames while the bar appears and about two and a half while it fades. The tag list's frame keeps its time: redraw 0.94 ms, scroll 2.05 ms, hover 1.61 ms on average before and after (release build, 1,000 to 20,000 tags, `tests/tag_list_window.rs`, `frame_time`).
- Known differences from the webview, listed in [parity](../frontend/gpui-architecture.md#differences-from-the-former-interface): the settings page's bar spans the scrolling body, not the sticky header above it; the tag list's thumb has the colour of the other bars; the resolver's thumb is as exact as the list's estimate of unmeasured rows; the user's GTK settings (`gtk-overlay-scrolling`, `gtk-primary-button-warps-slider`) are not read; a middle or secondary press on the track does nothing (WebKit's theme code swaps the jump and the page step for them; not observed).
- The lightened thumb is hard to see in the light theme (near white on a near-white surface). It is what the webview draws and was kept.
- Follow-up for E22: look at the bar on a real display with a real pointer (the fade, the strip under a touchpad), and decide whether the GTK settings are to be read.
