# 0086: Docked 2-row gallery header, split settings, and lightbox popover inspector

- Status: Accepted (Gallery & Chrome implemented in Stage 3; Lightbox implemented in Stage 4; Settings Split-Pane implemented in Stage 5; Tags page & compact 460px Tag Editor implemented in Stage 6)
- Date: 2026-12-12
- Areas: GPUI interface, window decorations, gallery, search, bulk dock, lightbox, settings
- Related: [ADR 0069](0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md), [ADR 0070](0070-gpui-floating-header-and-rounded-window.md), [ADR 0075](0075-settings-show-one-page-at-a-time.md), [ADR 0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md), [gpui-architecture.md](../frontend/gpui-architecture.md), [library-query-and-gallery.md](../subsystems/library-query-and-gallery.md), [lightbox.md](../subsystems/lightbox.md), [settings-operations.md](../subsystems/settings-operations.md)

## Context

[ADR 0070](0070-gpui-floating-header-and-rounded-window.md) introduced a floating island header overlaid on the gallery viewport together with a rounded window shell (`WindowShape::ROUNDED`, `12px` radius + `10px` `client_inset`) and a covered-band abstraction (`GridGeometry::cover`) so scrolling, resize anchors, selection rectangles, and jumps skipped rows hidden beneath the island.

With Design System v3.1 (Precision Studio, [ADR 0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md)), the application shifts from floating glass/island chrome to crisp, docked desktop ergonomics:

1. **Gallery header & chrome.** A floating island with horizontal margins wastes vertical space above the first row, requires a separate `drag_strip` and `GridGeometry::cover` offset accounting across layout, scrollbar, timeline, and rectangle selection, and bundles `Settings` into a shared pill (`workspace-cluster`) alongside window controls.
2. **1:1 gallery density & direct hover actions.** Wide `16px` tile gaps and `24px` margins reduce gallery density, while requiring users to enter bulk mode or open the lightbox just to select or favorite a single item adds friction.
3. **Lightbox (Stage 4), Settings (Stage 5) & Tags / Tag Editor (Stage 6).** Stage 4 replaces the Lightbox's v2 chrome and sidebar-embedded delete confirmation with a darkroom stage, consolidated bottom Action Rail, integrated video bar, anchored Delete Confirmation popover, and `328px` disclosure-driven Inspector sidebar; Stage 5 replaces the three floating Settings cards with a full-height Split-Pane (`232px` grouped rail + `740px` fluid canvas), adds the Motion preference switch in Appearance, moves Language to a 2-column 11-language grid, and aligns all seven non-Tags settings pages to v3.1 action hierarchy; Stage 6 aligns the Tags page to the `740px` canvas (`+ New tag` as sole Primary CTA) and simplifies the Tag Editor from a `1088px` two-column modal with Light/Dark preview cards to a compact `460px` single-column Basic + `Advanced` disclosure modal with an anchored `260px` Delete Confirmation popover.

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

### Settings Split-Pane (Stage 5)

- **Full-height Split-Pane frame (`shell.rs`, `settings/{navigation,layout}.rs`, `views/settings.rs`).**
  - `shell::settings_header` and the three v2 floating cards (header card, navigation card, page card) are removed.
  - **Left navigation rail (`232px`, `bg_sidebar`, `border-r: border_subtle`):**
    - Top `44px` drag / double-click-maximize band with a `28px` Ghost `← Back to library` button (Tier 1 tooltip carrying the `Esc` shortcut hint).
    - Three grouped sections (`SettingsGroup`, D13): **General** (`Scan`, `Appearance`, `Language`), **Library** (`Tags`, `Duplicates`, `ImportExport`), **System** (`Danger`, `About`).
    - `32px` links (`RADII.sm: 6px`, `label_md`, `15px` icon); the active link renders `bg_elevated`, `1px border_subtle`, and a `2px` left `accent` bar; an inactive page with a running operation shows a quiet right spinner (`page_busy`) with a Tier 2 tooltip.
    - Applies explicit `rounded_tl`/`rounded_bl(px(shape.radius))` when `WindowShape::ROUNDED` is active.
  - **Right fluid canvas (`flex_1`, `bg_canvas`, `OverlayScrollbar`):**
    - Top `44px` drag / double-click-maximize bar with `chrome::window_controls_overlay(...)` placed top-right (rendered after the body so Tab flows Sidebar -> Page controls -> Window controls), and explicit `rounded_tr`/`rounded_br(px(shape.radius))` when `WindowShape::ROUNDED` is active.
    - Centered content column (`max-width: 740px`, `px: 40px`, `pt: 12px`, `pb: 64px`, `PAGE_TOP = 56px`): `page_title` (`20/26 600`) + `body_sm` description on the left, at most one `Primary` CTA on the right.
    - Grouped cards (`bg_surface`, `1px border_subtle`, `RADII.md: 8px`) separate rows with `1px border_subtle` hairlines and explicit `rounded_t`/`rounded_b(RADII.md)` on first/last rows.
    - Page switches jump immediately to the top ([ADR 0075](0075-settings-show-one-page-at-a-time.md)) and run a `110ms` cross-reveal (`opacity 0.6 -> 1`, `top +3px -> 0`) registering `hooks::busy_for(Busy::UiTransition, duration)` (`0ms` snap with zero `Busy::UiTransition` under `effective_reduce_motion(cx)`).
- **Seven settings pages (D4, D7, D8, D13):**
  - **Scan:** Primary `+ Choose folder`; root rows with `On startup` Switch, Ghost `Rescan`, and `DangerSubtle` `Remove` (opening flush confirmation modal with mono path); `>3` roots collapse under `Show more`/`Show less`; 0 roots render shared `EmptyState`; `Thumbnails & indexing` uses `Badge` pills for `ffmpeg`/`ffprobe`, `4px` progress bar, and `DangerSubtle` `Stop`.
  - **Appearance:** Light/Dark cards with dynamic active-palette window miniatures; 4 palette cards with palette logo and 3 swatches; **Motion** section with `SegmentedControl` (`System | Reduce | Full`) wired to `RuntimeInput::SetMotionPreference`.
  - **Language:** Combobox removed; all 11 languages render in a single 2-column grouped card (native label + English subtitle + `IconName::Check` for the active language, roving arrow/Home/End keyboard navigation, deterministic E2E targets `@control:settings-language-<code>`).
  - **Duplicate manager & Resolver (`views/settings/duplicates.rs`):** Page with Primary `Start` CTA and last scan summary; `780px` flush Resolver modal (`RADII.lg`, sticky header, `Badge` summary, `READY` badge, `72×54` preview, `30px` rename field, `IconName::Sparkles` on Generate UUID, `DangerSubtle`/`DangerSolid` delete toggle, flush delete confirmation modal).
  - **Import / Export (`views/settings/import_export.rs`):** Two grouped cards (`Metadata (ZIP / CSV)` with Primary Export + Secondary Import; `Full database backup` with Secondary Export + `DangerSubtle` Restore -> flush overwrite confirmation modal).
  - **Danger zone:** `danger_border` + `danger_subtle` card with `DangerSolid` `Clear library` -> flush confirmation modal.
  - **About:** Brand header, 3 metadata rows, external link buttons preserving `opener` ([ADR 0052](0052-gpui-about-links-open-through-an-opener-that-answers.md)) with full-width `Alert` fallback, and 2 legal sections (`License`, `Privacy`) migrated from private `disclosure_marker` to shared `ui::disclosure::Disclosure` while preserving `@button:settings.about.{fullLicense,privacy}`.

### Tags page & compact `460px` Basic + Advanced Tag Editor (Stage 6)

- **Tags page alignment (`views/settings/tags.rs`, `settings/layout.rs`, D13):**
  - Legacy v2 `settings/layout.rs` card/operation helpers and `views/settings.rs` v2 builders are removed; `Tags` aligns cleanly to the `740px` Split-Pane canvas with grouped hairline cards (`rounded_t`/`rounded_b(RADII.md)` on boundary rows).
  - Single Primary CTA on the page: **`+ New tag`** (`+ Add category` is `Secondary`, active category filter pills use `GhostActive`, category delete uses `DangerSubtle`).
  - Category colour editing expands beneath the category rows via shared `ui::disclosure::Disclosure` (`150ms`/`110ms` + `Busy::UiTransition`).
  - Virtualized 5-column tag table (`TagChipSize::List`, category badge, mono counts, `✎` / `↗`) pairs with distinct `EmptyState` views for empty library vs. filtered-empty (`Clear filters`).
- **Compact `460px` Tag Editor (`views/settings/tags.rs`, `ui/{button,color_picker,disclosure}.rs`, D7/D8):**
  - Resized from `ModalSize::Large (1088px)` two-column to `ModalSize::Small (460px)` single-column (`RADII.lg`, `max-h: min(82vh, 680px)`, internal `OverlayScrollbar`). Legacy Light/Dark preview cards (`EDITOR_PREVIEW_LIGHT_SELECTOR`, `EDITOR_PREVIEW_DARK_SELECTOR`) and 3-size icon preview strip (`icon_preview_selector`) are removed.
  - **Pinned live header:** single live `TagChipSize::List (27px)` updating in place at 60 fps (`0ms` while typing or dragging sliders) + quiet mono usage `Badge` (`N items`) + `×`, with a `0px`-idle conditional status strip below the divider.
  - **Tier 1 (Basic, fits without scrolling):** Name + `Secondary sm` `Rename` (disabled when unchanged; collisions open a flush Merge Confirmation modal), wrapping Category chips with colour dots, 16-preset `2×8` `QuickSwatches` (sets `Background` only, preserving default text colour) + `Ghost xs` `Reset`, and a 1-row `44px` Icon well (`28×28` circular preview/placeholder, `Choose image…`, `Remove`, `Ctrl+V` pill + capture-phase `PasteIcon`).
  - **Tier 2 (`Advanced`, shared `ui::disclosure::Disclosure`, collapsed by default, `@control:tag-editor-advanced`):** dynamic right summary (`accent_text` when overrides exist, muted `RGBA · Meta-tags` otherwise); expands (`150ms`/`110ms` + `Busy::UiTransition`) to Precision RGBA Studio (`SegmentedControl` `Background | Text colour` starting on `Background` + `Default (theme)` + `ColorPicker` without duplicate swatches, calling `cancel_drag` on slot switch/collapse), Meta-tags (`TagChipSize::Editor`), and `Belongs here` member chips.
  - **Pinned `bg_sidebar` footer:** left `DangerSubtle` `Delete tag` opens an anchored `260px` Delete Confirmation popover (`layers::priority::MODAL_POPOVER`, `ModalMotion::POPOVER` `130ms`/`90ms` + `Busy::UiTransition`, `shadows_beneath`, media count + "Files on disk are never deleted", `Esc` closes only the popover and restores focus to `Delete tag`, `DangerSolid` confirms); right `Secondary sm` `Close` + `Primary sm` `Show in gallery`.

## Consequences

- [ADR 0070](0070-gpui-floating-header-and-rounded-window.md) is **partially superseded**: its floating header and `GridGeometry::cover` band are replaced by the docked 2-row header; its rounded window shape (`WindowShape::ROUNDED`, `12px` radius, `10px` `client_inset`, `resize_grips`) remains accepted and active.
- `GalleryView` no longer needs a `tab_group()` workaround or `header_height` measurement canvas because the docked header naturally precedes `workspace-viewport` in layout and Tab order.
- Any top-level view that renders an opaque header band touching the top edge of a rounded window must explicitly apply `rounded_tl`/`rounded_tr(px(shape.radius))` when `window_frame::shape(window, cx).is_rounded()`.
- `RuntimeInput::ToggleAssetFavorite(i64)` uses a dedicated runtime ticket range (`RUNTIME_TICKET_BASE = 1 << 58`) below `SETTINGS_TICKET_BASE` so direct tile favorite toggles settle without leaking into `AppRuntime::take_library_events` while still emitting `LibraryEvent::Committed` to all embedded models.
- `DeleteConfirm::locks_sidebar()` is removed; opening Delete Confirmation from the Action Rail never forces a collapsed sidebar or narrow drawer open, and Escape from the popover restores focus directly to `dialog_focus` ([ADR 0069](0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md)).
- The Media Group section exposes `@control:lightbox-media-group-toggle` so E2E tests and users can expand unassigned items cleanly while grouped items auto-expand on selection.
- `shell::settings_header` and the Language combobox are removed; the Language page exposes 11 deterministic `@control:settings-language-<code>` targets, while `Target::LanguageField` stays in `probe.rs` until Stage 7 updates the E2E `appearance` spec.
- Both Split-Pane columns (`sidebar` and `canvas`) explicitly round their outer corners (`rounded_tl`/`rounded_bl` on the rail, `rounded_tr`/`rounded_br` on the canvas) whenever `WindowShape::ROUNDED` is active.
- The Tags Editor exposes `@control:tag-editor-advanced` so Stage 7's `tags-v2` E2E spec can deterministically expand Tier 2 controls (Precision RGBA Studio, Meta-tags, Belongs here) without guessing scroll offsets; `QuickSwatches` owns Basic preset selection while Advanced `ColorPicker` hides duplicate swatches (`show_swatches = false`).
