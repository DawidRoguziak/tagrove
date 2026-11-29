// The input steps the gallery-timeline scenarios share (scenarios/gallery-timeline*.js): where
// the month timeline's rail lies in the 1440x900 window, and how each application is brought to
// the hover and to the keyboard focus the captures are about. Both windows are active in those
// captures (scenarios.js, "Activation").

// The rail in both applications at every tile size: 10 px wide, 24 px from the right edge of the
// window, from 4 px below the top of the gallery (y 97) to 4 px above the bottom of the window
// (`TIMELINE_WIDTH`, `TIMELINE_RIGHT` and `INSET` of the Solid gallery and of
// `media_tagger_client::gallery::timeline`).
export const TIMELINE_RAIL = Object.freeze({ left: 1406, width: 10, top: 101, height: 795 });

// The pointer rests at 40% of the rail's height, 2 px further down: 320 px below its top, which is
// 48.3 of the seed's 120 files, well inside the share of the 49th and not on the border between
// two files, so no rounding decides which month the label names. That file is the first of
// August 2022 (`timelineSeedFiles` of seed.js; seed.test.js keeps the two in step).
export const TIMELINE_HOVER_FRACTION = 0.4;
export const TIMELINE_HOVER_POINT = Object.freeze([
  String(TIMELINE_RAIL.left + TIMELINE_RAIL.width / 2),
  String(Math.round(TIMELINE_RAIL.top + TIMELINE_RAIL.height * TIMELINE_HOVER_FRACTION) + 2)
]);
export const TIMELINE_HOVER_MONTH = "August 2022";
// The month of the first tile, which the focused rail names at its marker.
export const TIMELINE_FIRST_MONTH = "December 2023";

// A blank part of the tools row, between the item count and the bulk button: nothing there has a
// hover state, a tooltip or a click handler.
const BLANK = Object.freeze(["700", "75"]);
// The 12 px gap between the first and the second tile column, beside the second row: inside the
// gallery and on no tile. The pointer is parked there, in both applications, in the captures that
// are not about a hover. It must not stay where a private display puts it at first, in the middle
// of the screen: the GPUI window knows the pointer is there and draws the tile under it hovered,
// while the WebView hears of a pointer only once it has moved. On the Tauri side the move also
// wakes WebKit's overlay scrollbar where the steps before it left it faded, so the capture, taken
// about a second later, shows it every time instead of only when those steps happened to be
// quick. compare.js checks that it does and fails the capture otherwise (gallery-bar.js).
export const TIMELINE_PARK_POINT = Object.freeze(["247", "460"]);
const label = (month) => `//*[@data-testid="gallery-timeline-label"][normalize-space(.)="${month}"]`;

// Tauri. A native click on the blank spot gives the GTK WebView the input focus, which makes the
// window the active one and leaves the application as it was; a native move then parks the
// pointer.
export const TAURI_TIMELINE_REST = Object.freeze([
  ["native", "click", ...BLANK],
  ["native", "move", ...TIMELINE_PARK_POINT]
]);

// Tauri: the native move rests the pointer on the rail.
export const TAURI_TIMELINE_HOVER = Object.freeze([
  ["native", "click", ...BLANK],
  ["native", "move", ...TIMELINE_HOVER_POINT],
  ["wait", label(TIMELINE_HOVER_MONTH)]
]);

// Tauri: after the native click on the tools row, Tab goes through the row's five tab stops (the
// media kind, favourites, the tag list, bulk actions, the tile size) and reaches the rail, which
// precedes the tiles in the DOM. The pointer is parked afterwards.
export const TAURI_TIMELINE_FOCUS = Object.freeze([
  ["native", "click", ...BLANK],
  ...Array.from({ length: 6 }, () => ["keys", "Tab"]),
  ["wait", '[role="slider"][aria-label="Timeline"]:focus-visible'],
  ["wait", label(TIMELINE_FIRST_MONTH)],
  ["native", "move", ...TIMELINE_PARK_POINT]
]);

// GPUI. The first input command of a launch makes the window the active one. The pointer is
// parked by way of a tile: the pinned GPUI draws the tile under the display's resting pointer
// hovered from the first frame on, but takes a hover style away only from an element a pointer
// move has told it is hovered (its hover state changes on a move, crates/gpui/src/elements/div.rs
// lines 2963 to 2974 of the pinned commit), so a move straight into the gap would leave that tile
// drawn hovered. The move onto a tile redraws the gallery, and the move off it clears that tile.
const GPUI_PARK = Object.freeze([
  ["move", "130", "460"],
  ["move", ...TIMELINE_PARK_POINT]
]);

// GPUI: the rail is there once the month sections of the first query are read.
export const GPUI_TIMELINE_REST = Object.freeze([
  ...GPUI_PARK,
  ["wait", "gallery.timeline.focused", "false"]
]);

// GPUI: the move rests the pointer on the rail, and the snapshot names the label it shows.
export const GPUI_TIMELINE_HOVER = Object.freeze([
  ["move", ...TIMELINE_HOVER_POINT],
  ["wait", "gallery.timeline.label", TIMELINE_HOVER_MONTH]
]);

// GPUI: with nothing focused, Tab goes through the title bar (the search field, refresh, Search,
// settings and the three window buttons), the five tab stops of the tools row and the position
// bar, and reaches the rail with the fourteenth press. The GPUI gallery always has its own
// position bar before the rail (ADR 0042); the WebView scrolls natively here and has none. The
// pointer is parked afterwards, as on the Tauri side: the focus ring stays through a pointer move,
// as WebKit's `:focus-visible` does (`ui::focus_visible`, ADR 0056), so the capture shows that.
export const GPUI_TIMELINE_FOCUS_TABS = 14;
export const GPUI_TIMELINE_FOCUS = Object.freeze([
  ...Array.from({ length: GPUI_TIMELINE_FOCUS_TABS }, () => ["keys", "Tab"]),
  ["wait", "gallery.timeline.focused", "true"],
  ...GPUI_PARK,
  ["wait", "gallery.timeline.focused", "true"],
  ["wait", "gallery.timeline.label", TIMELINE_FIRST_MONTH]
]);
