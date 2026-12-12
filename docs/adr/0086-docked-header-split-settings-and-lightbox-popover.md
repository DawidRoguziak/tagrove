# 0086: Docked 2-row gallery header, split settings, and lightbox popover inspector

- Status: Accepted (Gallery & Chrome implemented in Stage 3; Lightbox implemented in Stage 4; Settings section to follow in Stage 5)
- Date: 2026-12-12
- Areas: GPUI interface, window decorations, gallery, search, bulk dock, lightbox, settings
- Related: [ADR 0069](0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md), [ADR 0070](0070-gpui-floating-header-and-rounded-window.md), [ADR 0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md), [gpui-architecture.md](../frontend/gpui-architecture.md), [library-query-and-gallery.md](../subsystems/library-query-and-gallery.md), [lightbox.md](../subsystems/lightbox.md)

## Context

[ADR 0070](0070-gpui-floating-header-and-rounded-window.md) introduced a floating island header overlaid on the gallery viewport together with a rounded window shell (`WindowShape::ROUNDED`, `12px` radius + `10px` `client_inset`) and a covered-band abstraction (`GridGeometry::cover`) so scrolling, resize anchors, selection rectangles, and jumps skipped rows hidden beneath the island.

With Design System v3.1 (Precision Studio, [ADR 0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md)), the application shifts from floating glass/island chrome to crisp, docked desktop ergonomics:

1. **Gallery header & chrome.** A floating island with horizontal margins wastes vertical space above the first row, requires a separate `drag_strip` and `GridGeometry::cover` offset accounting across layout, scrollbar, timeline, and rectangle selection, and bundles `Settings` into a shared pill (`workspace-cluster`) alongside window controls.
2. **1:1 gallery density & direct hover actions.** Wide `16px` tile gaps and `24px` margins reduce gallery density, while requiring users to enter bulk mode or open the lightbox just to select or favorite a single item adds friction.
3. **Lightbox (Stage 4) & Settings (Stage 5).** Stage 4 replaces the Lightbox's v2 chrome and sidebar-embedded delete confirmation with a darkroom stage, consolidated bottom Action Rail, integrated video bar, anchored Delete Confirmation popover, and `328px` disclosure-driven Inspector sidebar; Stage 5 will complete the split-view Settings layout under this ADR.

## Options considered

1. **Keep the floating island header and `GridGeometry::cover`, re-skinning only colors and radii.** Preserves `cover` accounting, but fails the Precision Studio docked toolbar spec, keeps the awkward `drag_strip` above the island, and complicates scrollbar/timeline and selection-rectangle coordinates. Rejected.
2. **Replace the floating header with a full-width docked 2-row flex header (`44px` + `36px`) and remove `GridGeometry::cover`, while preserving `WindowShape::ROUNDED` and `resize_grips`.** Eliminates covered-band math across `VirtualGrid`, `GalleryView`, `selection.rs`, and `position.rs`; keeps rounded window corners by explicitly rounding the top corners of Row 1 when `WindowShape::ROUNDED` is active. Chosen.

## Decision

### Gallery header & window chrome (Stage 3)

- **Window chrome (`window_chrome.rs`, `views/chrome.rs`, `views/shell.rs`).**
  - Window control buttons (`─`, `□`, `×`) are `28×28px` with `RADII.sm (6px)` radius and `2px` gap (`Close` hovers to `danger_solid` + `on_danger`).
  - `Settings` (`28×28px` Ghost icon button) is separated from window controls by a vertical `1px × 16px` hairline (`border_default`, `mx: 6px`). The shared pill clusters (`workspace-cluster` and `settings-window-cluster`) are removed.
  - `chrome::window_controls_overlay(...)` is provided for full-bleed canvases (used by Stage 5 Settings top-right).
  - `WindowShape::ROUNDED` (`12px` radius, `10px` `client_inset`, `resize_grips`) from ADR 0070 is preserved unchanged. Because GPUI's `overflow_hidden` clips to a rectangle, Gallery Row 1 applies explicit `rounded_tl`/`rounded_tr(px(shape.radius))` whenever `shape.is_rounded()`.
- **Docked 2-row Gallery header (`shell::gallery_header`, `views/gallery.rs`, `views/search.rs`).**
  - `shell::island` and `drag_strip` are removed. `GalleryView` renders a full-width docked 2-row flex header directly above `workspace-viewport`:
    - **Row 1 (`44px`, `bg_surface`, `border-b: border_subtle`, `px: 12px`):** Left brand (`20px` palette logo + `Tagrove` `14px/600`), center search field (`30px`, `RADII.sm`, `320–560px`, `TagChipSize::Search`, `Ctrl K` hint hidden when focused or non-empty, `IconName::Close` clear button) + adjacent Primary `Search` button, right `Settings` + divider + window controls. Empty Row 1 space serves as the window drag / double-click maximize surface. Validation errors and `tagRemoved` notices render cleanly below Row 1.
    - **Row 2 (`36px`, `bg_sidebar`, `border-b: border_subtle`, `px: 12px`):** Left `26px` `SegmentedControl` (`All | Images | GIF | Video`), `14px` vertical divider, Ghost `Tag list`, Ghost toggle `Favorites only` (`GhostFavorite` when active); right `mono_sm` item count, divider, Ghost toggle `Bulk actions` (`GhostActive` when active), grid icon + `88px` `Tile size` slider with live Tier 3 drag tooltip.
- **Removal of `GridGeometry::cover` (`gallery/virtual_grid.rs`, `views/gallery/{selection,position}.rs`).**
  - `GridGeometry::cover` is removed. Because `workspace-viewport` starts directly below the `80px` docked header, the full viewport height is visible, `VirtualGrid::visible_height()` equals `geometry.viewport`, and scrollbar, timeline rail, load-error banner, and selection rectangles all operate in direct viewport coordinates without subtracting a covered band.
- **1:1 Gallery Grid, hover quick actions, Search popover, Tag List & Bulk Dock.**
  - Tiles use `RADII.md (8px)`, canvas padding `12px` left/top and `28px` right (holding the `10px` scrollbar at `4px` right and `10px` timeline at `18px` right), dynamic gap (`6px` for `tile < 170`, `8px` default, `10px` for `tile > 260`), and `+4px` (`r=12px`) group backplates.
  - Persistent bottom-right badges show `GIF` or `VIDEO M:SS` (`AssetSummary::duration_ms`) in `18px` `r=4px` `mono_sm` pills; favorited tiles show a persistent top-right favorite indicator. Hover quick actions fade in over `80ms` opacity-only (without `busy_for`, zero scale/translate): top-left `20×20` checkbox (enters Bulk Mode and selects outside selection mode; toggles inside) and top-right `24×24` heart (`RuntimeInput::ToggleAssetFavorite(id)` -> `Mutation::SetFavorite`), both stopping propagation so Lightbox does not open.
  - Empty states use `ui::empty_state::EmptyState` (`NoFolders` -> `Add first folder`, `NoResults` -> `Clear filters` via `SearchCommand::Clear`). The end-of-results footer is a single `48px` centered hairline (`End of results · N items`, `mono_sm`).
  - Search autocomplete popover adds a quiet bottom syntax bar (`-tag`, `tags`, `tags:N`, `gN:`) and `130ms` entrance (`Busy::UiTransition`). Tag List modal uses `500px` width, flush header/footer bands, `32px` filter input, and quiet footer legend. Bulk Dock renders a `36px` `r=12px` pill (`Select items · 0` + `×`) at 0 selected, expanding smoothly (`150ms`, `Busy::UiTransition`, `max-width: 640px`) at `>= 1` selected with `32px` header buttons, `Select all`, and `IconName::Sparkles` for Generate UUID.

### Lightbox: Darkroom stage, Action Rail, Video Bar, Delete Popover & 328px Inspector (Stage 4)

- **Darkroom stage & auto-fade (`lightbox/{layout,presentation,session}.rs`, `views/lightbox.rs`, `views/lightbox/stage.rs`).**
  - The stage uses `stage_bg` and floating darkroom controls use `stage_control_*` tokens for high contrast in both Light and Dark themes. Side stage arrows are omitted; horizontal margins are `20px` (`16px` compact `< 640px`), top margin `18px`, and bottom clearance `72px` (`18px` top gap + `38px` rail + `16px` bottom gap).
  - Modal motion uses `90ms ease-out` open, `70ms ease-in` close, and `0ms` prev/next asset switches. Auto-fade activates after `3000ms` of inactivity (`120ms ease-out` reveal / `180ms ease-in` fade-out, without `busy_for`), pauses while hovering the Action Rail or while the Delete Popover is open, and omits tooltips / ignores pointer clicks while faded.
- **Consolidated Bottom Action Rail (`views/lightbox/stage.rs`, D12).**
  - Single `38px` floating pill (`RADII.md: 8px`, `bg_elevated`, `1px border_default`, `shadows.lg` via `shadows_beneath`): Left `[Favorite (♡), Reset zoom (IconName::ResetZoom, disabled at 100% or on video), transient zoom badge 155% (mono_sm, shown only when zoom > 100%)]` | `1×16px` divider | Center `[‹ (28×28), counter "3 / 30" (mono_sm tabular-nums, Tier 3 tooltip with W×H · size · KIND), › (28×28)]` | `1×16px` divider | Right `[Fullscreen (hidden in video mode), Delete (DangerSubtle)]`. Below `640px`, it wraps into a 2-row `RADII.lg (12px)` card with `[‹ 3 / 30 ›]` on row 1 and actions on row 2.
  - Clicking `<`/`>` preserves [ADR 0069](0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md): pointer clicks return focus to `dialog_focus` so `←`/`→` navigation keys keep working immediately.
- **Integrated Video Bar (`lightbox/video/controls.rs`, `views/lightbox/video.rs`, D12).**
  - Embedded in the bottom `88px` of the video frame over `stage_video_scrim` + `stage_video_text` in both Light and Dark themes, strictly above the `72px` bottom clearance reserved for the Action Rail (zero overlap), and never auto-fades.
  - Row 1 renders the full-width seek slider (`accent` fill + live Tier 3 time tooltip). Row 2 renders Play/Pause (`Space`), Mute + inline `64px` Volume slider (live Tier 3 percent tooltip), `mono_sm` time, Speed button (`1×`, opening an upward `130ms`/`90ms` + `+4px -> 0` Speed menu with `Busy::UiTransition` on `layers::priority::LIGHTBOX_POPOVER`), and the single `Video Fullscreen` button (`F`, preserving `@button:lightbox.fullscreen`/`.exitFullscreen`).
- **Anchored Delete Confirmation Popover (`lightbox/delete_confirm.rs`, `views/lightbox/{stage,sidebar}.rs`, D12).**
  - Delete confirmation is removed from the Inspector sidebar together with `DeleteConfirm::locks_sidebar()`. Opening Delete no longer opens or locks a collapsed sidebar/drawer.
  - A `280px` anchored popover (`RADII.md: 8px`, `bg_elevated`, `border_strong`, `shadows.lg` via `shadows_beneath`, `ModalMotion::POPOVER` `130ms`/`90ms` + `Busy::UiTransition`, layer `layers::priority::LIGHTBOX_POPOVER`) opens `8px` above the Action Rail `🗑` button. All safety invariants remain: filename and permanent disk deletion warning, auto-focus on the `"Yes"` input one frame after open (skipped in scripted scenarios), Solid Danger `Confirm` disabled until match, `common.libraryBusy` refusal slot, `Enter` submit, `Esc` closing only the popover and restoring `dialog_focus` via `ui::layers::release`, and `DeletionNotice` modal unchanged.
- **328px Inspector Sidebar (`views/lightbox/sidebar.rs`, `lightbox/layout.rs`).**
  - Fixed `328px` docked column (`>= 768px`, instant width + `110ms` content fade, never animating column width per frame) or overlay drawer (`< 768px`, slide + opacity `150ms`/`110ms` + `Busy::UiTransition`).
  - `46px` header with truncated filename (Tier 3 mono tooltip), `[→]` collapse, and `[×]` close.
  - **Media Group:** shared `ui::disclosure::Disclosure` (`@control:lightbox-media-group-toggle`), collapsed by default (`Media group · Unassigned`) for unassigned assets and expanded automatically when switching to a grouped asset; contains key input, `Copy` (`✓` `1600ms`), `Generate UUID` (`IconName::Sparkles`), `Order`, and Primary `Apply`.
  - **Tagging:** header with pluralized `N tags` counter and `Collapse all`/`Expand all` toggle (`>= 1` category), quick category filter (`>= 2` categories), collapsible category buckets with `TagChipSize::Editor (24px)`, `TagNotice::Elsewhere`, and save error alerts.
  - **Information:** pinned at the sidebar foot outside the scroll area on shared `ui::disclosure::Disclosure` (`DisclosureStyle::Flush`, collapsed by default) with a 2-column mono metadata table (Tier 3 mono path tooltip) and `Copy full path` (`1600ms` confirmation).

### Settings (Stage 5, pending)

- **Settings (Stage 5):** Split-view Settings layout with `chrome::window_controls_overlay(...)` on the canvas top-right will be documented here when Stage 5 lands.

## Consequences

- [ADR 0070](0070-gpui-floating-header-and-rounded-window.md) is **partially superseded**: its floating header and `GridGeometry::cover` band are replaced by the docked 2-row header; its rounded window shape (`WindowShape::ROUNDED`, `12px` radius, `10px` `client_inset`, `resize_grips`) remains accepted and active.
- `GalleryView` no longer needs a `tab_group()` workaround or `header_height` measurement canvas because the docked header naturally precedes `workspace-viewport` in layout and Tab order.
- Any top-level view that renders an opaque header band touching the top edge of a rounded window must explicitly apply `rounded_tl`/`rounded_tr(px(shape.radius))` when `window_frame::shape(window, cx).is_rounded()`.
- `RuntimeInput::ToggleAssetFavorite(i64)` uses a dedicated runtime ticket range (`RUNTIME_TICKET_BASE = 1 << 58`) below `SETTINGS_TICKET_BASE` so direct tile favorite toggles settle without leaking into `AppRuntime::take_library_events` while still emitting `LibraryEvent::Committed` to all embedded models.
- `DeleteConfirm::locks_sidebar()` is removed; opening Delete Confirmation from the Action Rail never forces a collapsed sidebar or narrow drawer open, and Escape from the popover restores focus directly to `dialog_focus` ([ADR 0069](0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md)).
- The Media Group section exposes `@control:lightbox-media-group-toggle` so E2E tests and users can expand unassigned items cleanly while grouped items auto-expand on selection.
