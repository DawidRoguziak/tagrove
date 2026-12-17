# 0070: A floating header over the gallery and a rounded window with its own shadow

- Status: Partially superseded by [0086](0086-docked-header-split-settings-and-lightbox-popover.md) (floating header and `GridGeometry::cover`; rounded window shape remains accepted); its window shadow superseded by [0090](0090-the-window-shadow-fades-out-inside-its-margin.md)
- Date: 2026-12-01
- Areas: GPUI interface, window decorations, gallery
- Related: [gpui-architecture.md](../frontend/gpui-architecture.md), [library-query-and-gallery.md](../subsystems/library-query-and-gallery.md), plan floating-header (removed, in git history), [ADR 0042](0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md)

## Context

The gallery's header was a full-width bar above the grid, and the window a rectangle that draws its own decorations (`WindowDecorations::Client`). The interface should look like a modern desktop application: the header an island floating over the content, compact, with rounded controls, and the window rounded with a shadow, as macOS windows are. The header and the window controls kept the measures of the Tauri interface frozen at the cutover (E22); this departs from them on purpose.

GPUI clips `overflow_hidden` to a rectangle, not to rounded corners, and a deferred layer (the lightbox, a modal dialog) is drawn at window coordinates without its ancestors' clip. Linux compositors draw no shadow around a window that draws its own frame, and on X11 without a compositor the transparent pixels of a window are black; GPUI then reports server decorations (`Decorations::Server`).

## Options considered

1. **Header in the flow, with margins.** Looks like an island, but nothing scrolls under it. Kept for the settings page, whose page does not need it; rejected for the gallery, where the tiles should pass under the header.
2. **Header over the grid, the viewport unchanged.** Simplest, but the first visible index, a jump to an index, the resize anchor and a page would all count rows hidden under the header. Rejected.
3. **Header over the grid, the covered band known to the grid.** Chosen.
4. **Rounded corners without a shadow margin.** Less work, but the window melts into what is behind it, and full-window layers would still paint square corners. Rejected.
5. **Rounded corners with a shadow margin (`Window::set_client_inset`), as Zed does.** Chosen.

## Decision

- **Floating header.** The gallery's header is an absolute island `10` px from the top and 24 px inside the tiles' columns on both sides (44 px from the left, 58 px from the right), so its edges do not run along the tiles' edges; radius 14, a 1 px soft border and the `floating` shadow, opaque (GPUI has no backdrop blur). Two compact rows (44 and 36 px) with an inset line between them; the search field, the media kind control, the count chip, the settings and bulk buttons and the window buttons are pills or circles (`shell::island`). The favourites, tag list and settings buttons have no border and show their fill only under the pointer or when on (`Button::borderless`). The island takes the pointer (`block_mouse_except_scroll`) but not the wheel, which scrolls the grid under it. The strip above it moves the window, on the settings page too. The settings header is the same island in the page's flow. The island is drawn after the viewport, to lie above the grid, so the viewport is a `tab_group()`: Tab still visits the header before the position bar and the rail.
- **The covered band.** `GridGeometry::cover` is the band the island covers (its top plus its measured height; the measuring canvas lies inside the borders, so the two 1 px borders are added). `lead` includes it, so at the top of the result the first row lies 20 px below the island. Rows under the band are rendered and requested but are not in view: the first visible index, the resize anchor and a jump (`JumpToIndex`, the timeline) count from the band's bottom; a jump to the first row goes back to the top. A page (keys, the position bar) is what is in view. The position bar and the timeline run the viewport's whole height beside the island, which keeps clear of them; the selection rectangle is measured from the band's bottom and scrolls the grid when held against it.
- **Window shape.** `WindowShape::of(state, client_decorations, tiled)` in `window_chrome`: rounded (radius 12, a 10 px shadow margin) only for a window that draws its own frame and is neither maximised, fullscreen nor tiled on any edge; square otherwise. The window asks for a transparent background; the shell paints the window's box inside the margin with a 1 px outline and the `floating` shadow, sets the client inset every frame, and lays the resize grips over the margin (`rect_with_inset`). Full-window layers (the lightbox, modal dialogs) cover `ui::window_frame::content_bounds` with the window's radius.

## Consequences

- Window tests force the shape with `ui::window_frame::force_shape`, since the headless platform grants no client decorations; the window driver's Xvfb has no compositor, so its screenshots stay square. Rounded corners and the shadow need a real desktop (`testing.md`, "Manual checks on a real desktop").
- Nothing pictorial may reach a corner of the window, since clipping is rectangular: the tiles keep 20 px and 34 px from the sides, and full-window layers carry the radius themselves. A new full-window layer must use `content_bounds` and the radius.
- The window tests that pinned the Tauri measures of the header, the search field (input 41 px into the field, was 37), the settings header and the position bar now pin these.
- Anchored popovers still snap to the whole surface and can reach into the shadow margin; no case was found where that shows.
