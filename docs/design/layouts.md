# Screen Layouts & Spatial Architecture (Design System v3.1)

Every screen is engineered for a **frameless Linux desktop window** (minimum comfortable viewport `1024×680`, optimal `1440×900+`, scaling seamlessly to ultrawide `2560×1440`, with responsive drawer/compact fallbacks below `768px` and `640px`). Default theme across all specs and prototypes is **Indigo & Amber · Dark** (`indigo` + `dark`).

> **Typography & Craft Invariants:** Zero `letter-spacing` anywhere (matching pinned GPUI), single Primary CTA per screen or modal, opaque elevation surfaces (zero `backdrop-filter` blur), and silent-until-needed tooltips governed by [`tooltips.md`](tooltips.md).

---

## 1. Gallery Workspace (`gallery.html`)

Replaces the double-decker floating island with an **edge-to-edge 2-tier Precision Studio header** (`80px` total height) directly above a crisp full-bleed `1:1` square-tile media canvas.

```text
┌──────────────────────────────────────────────────────────────────────────────────┐
│ [Logo] Tagrove  │ [ Q  [tag] Search tags…   Ctrl K × ] [Search] │ ⚙ │ ─  □  ×   │ 44px Row 1
├──────────────────────────────────────────────────────────────────────────────────┤
│ [All|Images|GIF|Video] │ [🏷 Tag list] [♡ Favorites]   14,820 items │ [☑ Bulk] [⊞ ─●─] │ 36px Row 2
├──────────────────────────────────────────────────────────────────────────────────┤
│                                                                              │ │ │
│  ┌──────┐ ┌──────┐ ┌───────────────────┐ ┌──────┐ ┌──────┐ ┌──────┐          │T│S│ Full-bleed
│  │ 1:1  │ │      │ │ ┌──────┐ ┌──────┐ │ │      │ │      │ │      │          │i│c│ 1:1 Canvas
│  │ 8px  │ │      │ │ │grouped tiles  │ │ │      │ │      │ │      │          │m│r│ pad: 12px
│  └──────┘ └──────┘ │ └──────┘ └──────┘ │ └──────┘ └──────┘ └──────┘          │e│o│ gap: 8px
│                    └───────────────────┘ (4px outset group backplate)        │l│l│ right: 28px
│                                                                              │i│l│ (2 rails)
│               ┌──────────────────────────────────────────────────┐           │n│b│
│               │ [Type to add tag…]              [♡]  [ 4 × ]     │           │e│a│ Bulk Dock
│               │ Tags  |  Group & order               Select all  │           │ │r│ (640px max;
│               │ Category: [No cat][Loc][Light]  [alpine][dusk]   │           │ │ │  0-sel pill)
│               └──────────────────────────────────────────────────┘           │ │ │
└──────────────────────────────────────────────────────────────────────────────────┘
```

### Header Row 1 — Primary Bar (`44px`, `bg-surface`, `border-bottom: 1px solid border-subtle`)
- **Left zone:** `20px` Tagrove SVG logo + `Tagrove` wordmark (`14px / 600`, `text-primary`). Empty space across Row 1 acts as the window drag/double-click-maximize region.
- **Center zone:** Tokenized Search input (`height: 30px`, `min-width: 320px`, `max-width: 560px`, `flex: 1`) + compact Primary `Search` button (`height: 30px`, `radius-sm: 6px`).
  - **Anatomy (left → right):** `Search` icon (`14px`, `text-muted`) → completed token chips (`.tag-chip.sz-search`, `20px`, non-wrapping horizontal clip keeping ≥80px for input) → inline text input (`Tags: alpine dusk -blur…`) → `Ctrl K` keycap hint (hides while focused or non-empty) → **Clear (`×`)** ghost icon button (visible only when draft or filters are non-empty; clears draft and submits default query).
  - **Search Autocomplete Popover & Quiet Syntax Discoverability:** Focusing or typing opens the anchored popover (`min-width: 240px`, max height `288px` with overlay scrollbar) showing up to 8 fuzzy-matched tags (`.tag-icon-slot` or color dot, matched-character highlight, media count). At the popover's foot sits a **whisper-quiet single-line Syntax Strip** with clickable mini-chips (`-tag` exclude · `tags` untagged · `tags:N` count · `gN:` group) that insert the operator prefix without adding any permanent chrome to the resting header.
  - **Validation & Notice Strip:** When a submitted query fails grammar validation (`metaTagRequiresSolo`, `groupNameMissingValue`, `hasNoTagsInvalidCount`, `tagInvalidCharacters`) or a tag used in the active search was deleted/renamed (`search.notices.tagRemoved`), a compact single-line inline banner appears cleanly directly below Row 1 (dismisses on next draft edit).
- **Right zone:** `Settings` ghost icon button (`28×28`, `radius-sm`) → `16px` hairline vertical divider → Window controls (`─`, `□`, `×`, each `28×28`, `radius-sm`, Close hovers to `danger-solid` + `on-danger`). **Never merge Settings inside the window controls cluster.**

### Header Row 2 — Filter & View Strip (`36px`, `bg-sidebar`, `border-bottom: 1px solid border-subtle`)
- **Left zone:**
  - `Segmented Control`: `All | Images | GIF | Video` (`height: 26px`, `110ms` sliding active indicator, keyboard Arrow navigation).
  - `1px` vertical divider (`height: 14px`).
  - `Tag list` ghost button (`height: 26px`, tag icon + label; opens centered **Tag List Modal**).
  - `Favorites only` ghost toggle (`height: 26px`, heart icon + label; lights up in `favorite-subtle` + `favorite-border` + `favorite` ink when active).
- **Right zone:**
  - Result count readout (`14,820 items`, `mono-sm`, `text-muted`, `tabular-nums`).
  - `1px` vertical divider (`height: 14px`).
  - `Bulk actions` ghost toggle (`height: 26px`; toggles Selection Mode + Floating Bulk Dock).
  - Compact `Tile size` slider (`14px` grid icon + `88px` filled slider track, `140–340px` step `8px`, also controlled by `Ctrl + Wheel`; displays live pixel size in tooltip while hovering or dragging).

### Full-Bleed Media Grid (`1:1` Square Tiles)
- **Geometry:** Strict **`1:1` square tiles** (matches `media_tagger_client::gallery::geometry` O(1) virtualizer). Canvas padding: `12px` top/left/bottom, **`28px` right** (clears both right-edge navigation rails).
- **Corner radius & gutter:** `8px` (`radius-md`). Gutter: `8px` default (`6px` when tile `< 170px`, `10px` when tile `> 260px`).
- **Media-Group Backplates (`gallery::layout::group_plates`):** Consecutive loaded tiles sharing the same non-blank `media_group_key` sit on a unified backplate outset by **`4px`** around the contiguous run (`radius: 12px`, `accent-subtle` fill + `1px solid accent-border` hairline). A group crossing a row boundary renders separate aligned pieces per row.
- **At rest:** Clean, unobstructed media. Only persistent semantic badges appear:
  - Bottom-right frosted-dark chip for `GIF` or `VIDEO` (with duration `0:42`, `mono-sm`, `height: 18px`, `radius-xs: 4px`, opaque/high-opacity dark pill). Photos carry no badge.
  - Subtle top-right `favorite` heart marker (`8px` dot or crisp mini heart) if favorited.
- **On hover (`80ms` fade, zero scale/layout jump):** Crisp `1px` `border-strong` / `accent` edge highlight, top-left selection checkbox (`20×20`, `radius-xs: 4px`), and top-right favorite toggle (`24×24`). *(Note: quick hover checkbox & inline favorite toggle on gallery tiles are v3 progressive UX upgrades over current GPUI click-only hover; clicking a tile outside selection mode opens Lightbox immediately.)*
- **Selected state:** `2px solid accent` ring, solid `accent` top-left check badge (`on-accent` check), subtle `10%` `accent` wash. Unloaded placeholder slots inside a selected range display the `2px` ring without a check mark.
- **Selection Gestures (`views/gallery/selection.rs`):**
  - Click toggles individual tile (sets Shift anchor); `Shift+Click` selects inclusive range; `Ctrl+A` selects all results as a range (scales to 1M+ items without reading IDs).
  - **Marquee Drag Rectangle:** Holding `150ms` + moving `≥5px` draws an `accent`-bordered (`20%` `accent` fill) selection rectangle clipped below the header with automatic top/bottom edge scrolling; holding `Ctrl` adds to existing selection.
  - **Long Press (`500ms`):** Opens the pressed tile in Lightbox without leaving Selection Mode or clearing selection.
- **Loading, Error & End-of-Results States:**
  - Unloaded slots render calm pulsing `1:1` placeholders (`bg-surface`, still during fast-scroll demand pause).
  - Decoding thumbnails show a delayed centered spinner veil (`THUMBNAIL_LOADER`, never flashes for cached hits).
  - Failed query or range read displays a top-of-canvas `gallery.loadError` error banner with a focused `Retry` button (`QueryInput::RetryLoad`).
  - Final row is followed by a centered hairline **End-of-results** footer (`End of results · 14,820 items`, `mono-sm`, `text-muted`), plus `88px` extra bottom clearance when Selection Mode is active so the final row scrolls clear of the Bulk Dock.
- **Empty States (2 distinct states):**
  - **No folders attached (First Run):** Centered stack (`44×44` icon tile, `section-title`, 1-line `text-secondary` helper, single Primary `Add first folder` CTA opening Settings → Scan).
  - **No results (Filtered Empty):** Centered stack (`Search` icon tile, `No matching media`, 1-line helper, single Primary `Clear filters` CTA).

### Right-Edge Navigation Rails (2 Distinct Controls)
- **Overlay Scrollbar (`GalleryScrollbar`):** `10px` hit strip (`6px` visual thumb, `8px` on hover, min height `32px`), inset `4px` from the right edge. Always shown whenever the grid scrolls.
- **Timeline Scrubber (`GalleryTimelineScrubber`):** `10px` rail inset `24px` from the right edge (clear of the scrollbar), rendered only when results span **≥2 months**. Displays thinned year ticks (`14px` spacing); hovering or dragging reveals year tick labels and a floating monospaced **Month Pill** (`2026 Dec`, `tooltip-bg` + `tooltip-border`) beside the pointer while holding thumbnail demand until release (`150ms` idle).

### Floating Bulk Dock (`views/bulk_dock.rs`, `max-width: 640px`)
> **Real-App Parity:** Tagrove's Bulk Dock owns **Tagging**, **Favorites**, and **Media Grouping & Reordering** — there is **no Bulk Delete** button.

- **Collapsed 0-Selection State:** When `Bulk actions` is toggled on with `0` items selected, a calm floating pill (`height: 36px`, `~148px` wide, `radius-lg: 12px`, `bg-elevated`, `border-strong`, `shadow-lg`) floats `16px` above bottom center: `Select items · 0` + close `×`. Never pops a huge empty drawer before anything is selected.
- **Expanded State (`≥1` selected, `150ms` slide-up + fade, `width: min(640px, calc(100% - 32px))`):**
  - **Top Row (`padding: 10px 12px`):** Quick tag input (`flex: 1`, `height: 30px`; autocomplete suggestions open **above** the input so the dock never clips them) + Bulk Favorite heart toggle (`♡`, filled in `favorite` ink only when every selected loaded item is favorited) + Selection count & clear pill (`4 ×`, `Esc` clears selection while keeping selection mode on).
  - **Shared Feedback Strip (conditional, directly under Top Row):** Visible across both tabs for invalid tag errors, tag-load failure + `Retry`, save failures, partial-write counts (`Updated M of N`), or range-selection notices (`Selection cleared` / `expired`).
  - **Tab Strip (`height: 34px`, `bg-surface`):** `Tags` | `Group & order` (keyboard Left/Right wrap) + right-aligned ghost `Select all` (`Ctrl+A`).
  - **`Tags` tab:**
    - Category selector for new tags: segmented control when ≤4 categories exist (`No category` + categories), switching to a compact dropdown menu button when `>4`.
    - **1 selected item:** Shows canonical assigned tags as removable `.tag-chip.sz-editor` chips (`Add or remove tags`).
    - **2+ selected items:** Add-only mode showing confirmation chips added during this selection + quiet 1-line mode note (`New tags are added to all selected items; existing tags stay.`).
  - **`Group & order` tab:**
    - Group key row: monospace `Group key` input + distinct-glyph **`Generate UUID`** icon button (sparkles/wand icon, never circular refresh) + Primary `Apply group` button (becomes `Remove from groups` when key is cleared).
    - Conditional **Group conflict warning** (`Alert` warning tone) when selected items span multiple groups or mix grouped/ungrouped items.
    - For multi-ID selections with a non-blank key: inline `Group order` thumbnail cards (`1 filename… ⋮⋮`, drag-to-reorder or Arrow keys on focused grip) + Secondary `Sort in larger view` button opening the **Order Media Board Modal** (`max-width: 820px`, larger `280px` virtualized cards, drag/Arrow reorder, `Cancel` + Primary `Save order`).

### Tag List Modal (`views/tag_list.rs`, Centered `500px` Modal)
- Triggered by `Tag list` in Row 2. Centered modal (`max-width: 500px`, `radius-lg: 12px`, `bg-surface`, `border-default`, `shadow-lg`).
- **Header:** `Tag list` (`section-title`) + `×` close (`Esc`).
- **Body:**
  - Auto-focused `Filter tags` input (`32px`, search icon + clear `×`).
  - Live summary readout (`Included: N · Excluded: M`, `mono-sm`, `text-secondary`).
  - Virtualized scrollable **category-grouped tag list** (`Without category` first, then categories in `position` order; empty categories hidden; headers omitted when library has no categories). Chips use unified `.tag-chip.sz-list` (`27px`) with real Tags v2 colors and circular photo icons.
  - **Selection Semantics:** Single-click toggles Neutral ↔ **Included** (`accent-border` + `+` indicator / `accent-subtle` fill for uncolored tags); Double-click or `Shift+Enter`/`Shift+Space` toggles **Excluded** (`danger-border` + `−` indicator / `danger-subtle`).
- **Footer:** Quiet left-aligned interaction legend (`Click include · Double-click exclude`), right-aligned `Cancel` (Secondary) + `Apply` (Primary; replaces search expression with selected tags).

---

## 2. Lightbox Viewer (`lightbox.html`)

Visually **full-screen** (edge-to-edge darkroom stage + collapsible `328px` right Inspector column), while architecturally **remaining an overlay layer above `GalleryView`** inside `ShellView` (`ui::layers`). Closing Lightbox (`Esc` / `×`) returns instantaneously to the exact preserved Gallery scroll position, query, filters, and selection state.

```text
┌────────────────────────────────────────────────────────┬──────────────────────┐
│                                               [←] [×]  │ filename.jpg   [→][×]│ 46px
│                                         (when hidden)  ├──────────────────────┤
│                                                        │ ▸ Media group  None  │ (1-row compact
│                                                        ├──────────────────────┤  when unassigned)
│                  [  FULL-BLEED MEDIA STAGE  ]          │ TAGGING     26 tags  │
│                    (zero side-arrow gutters)           │ [Filter categories…] │
│                    (wheel/click zoom & pan)            │ ▾ General          2 │
│                                  ┌──────────────────┐  │   [wallpaper ×] +…   │
│                                  │ Delete file?     │  │ ▾ Locations        6 │
│                                  │ Type "Yes" [___] │  │   [alpine ×] […] +…  │
│                                  │ [Cancel][Confirm]│  │ ▾ Lighting         6 │
│                                  └────────┬─────────┘  │ ▸ Subjects         4 │
│            ┌──────────────────────────────▼─────────┐  ├──────────────────────┤
│            │ [♡] [⊡ 155%] │ [<  3 / 30  >] │ [⛶][🗑]│  │ Information        ⌄ │ (collapsed
└────────────┴────────────────────────────────────────┴──┴──────────────────────┘  by default)
                                                                  328px
```

### Darkroom Stage & Auto-Fade Chrome (`stage-bg`, zero permanent top bar, zero side arrows)
- **Stage surface:** Uses semantic `stage-bg` (`#06070A` dark / `#E8EBF0` light) with tight `18px–20px` horizontal margins — **no floating left/right arrows over the media canvas**, maximizing horizontal photo breathing room.
- **Collapsed-panel floating pills:** When the Inspector sidebar is hidden, compact top-right `[←]` (reopen panel) and `[×]` (close Lightbox) buttons (`32×32`, `radius-sm`, `stage-control-*`) fade in (`110ms`).
- **Idle Auto-Fade (`Activity`, 3s timeout):** The collapsed-panel top-right pills and bottom Action Rail gently fade out (`180ms` ease-in) after `3s` of inactivity and restore (`120ms` ease-out) on any pointer move, press, wheel, or key. Auto-fade pauses while hovering the Action Rail, while Delete Confirmation is open, or on touch input. Faded controls accept no pointer events and show no tooltips.
- **Zoom & Pan (`1×–12×`):** Wheel zooms anchored at pointer, click steps `1.25×` in, drag pans (`OpenHand` → `ClosedHand`), `+`/`=` & `-` step zoom, `0` resets. A quiet transient zoom pill (`155%`, `mono-sm`) appears next to the Reset button **only when `zoom > 100%`** (zero clutter at `100%` fit).
- **Stage Feedback & Error Overlays:**
  - **Save-failure alerts (top-left):** Floating error toast/cards for favorite or media-group persistence failures.
  - **Navigation notice (bottom-left above rail):** Quiet status pill for `resolving`, `missing` (`No longer in results — arrows continue from where it was`), or `failed` + `Retry`.
  - **Media loading & decode error:** Delayed centered spinner while decoding large originals; clean centered error state (`Could not display image` / `Could not play video`) on unreadable files.

### Bottom Floating Action Rail (`height: 38px`, `radius-md: 8px`, `bg-elevated`, `border-default`, `shadow-lg`)
`[ ♥  ⊞(Reset + transient zoom%) ] | [ <  3 / 30  > ] | [ ⛶(Fullscreen)  🗑(Delete) ]`

- **Left group:** `Favorite (♡)` icon toggle (lights up in `favorite` ink + filled heart when active) + `Reset zoom` icon button (distinct **fit/1:1 frame** icon — never circular refresh; disabled at `100%` or on videos; paired with transient `155%` badge when zoomed).
- **`1px` vertical divider (`height: 16px`).**
- **Center navigation cluster:** Compact `28×28` ghost Previous (`<`, `←`) and Next (`>`, `→`) buttons flanking a crisp monospaced tabular-nums position readout (`3 / 30`). Switching items is **`0ms` instant**. Hovering `3 / 30` reveals a quiet smart tooltip with the current item's summary metadata (`1456×816 · 1.8 MB · IMAGE`), keeping the rail calm while metadata stays one hover away (and expanded in Inspector `Information`).
- **`1px` vertical divider (`height: 16px`).**
- **Right group:** `Fullscreen (⛶)` toggle (`F` shortcut; omitted in video mode where the integrated video bar owns fullscreen so two fullscreen buttons never stack) + `Delete (🗑)` Ghost-Danger trigger.
- **Compact Rail (`< 640px`):** Wraps cleanly into a 2-row card (`radius-lg: 12px`) with `[ <  3 / 30  > ]` on Row 1 and action buttons on Row 2.

### Integrated Video Playback Overlay (`views/lightbox/video.rs`)
- Sits integrated over the bottom **`88px`** of the video frame on a smooth dark gradient (`rgba(0,0,0,0) → rgba(6,7,10,0.86)`) using dark-mode ink tokens in **both** Light and Dark themes for guaranteed legibility. The stage reserves `72px` bottom clearance so the video overlay sits cleanly above the bottom Action Rail (`[ < 3 / 30 > ]`) with zero overlap, and the video overlay never auto-fades.
- **Row 1:** Full-width interactive seek scrubber with filled `accent` progress track and hover time readout.
- **Row 2:** `Play/Pause` (`Space`) · `Mute` + inline `64px` `Volume` slider (`0–100%`) · `0:14 / 0:42` (`mono-sm`) · spacer · clickable **`1x` Speed Menu trigger** (opens upward non-modal popover with `0.5×, 0.75×, 1×, 1.25×, 1.5×, 2×`, `Esc` closes) · **`Video Fullscreen`** (`F`, hides sidebar, action rail, and window margins).

### Anchored Delete Confirmation Popover (`280px`, Safety + Speed)
- Clicking `🗑` opens a compact confirmation popover (`width: 280px`, `radius-md: 8px`, `bg-elevated`, `border-strong`, `shadow-lg`, `150ms` slide-up + fade) **anchored directly above `🗑`** — zero modal blackout or sidebar scrolling.
- **Preserves Mandatory Data-Safety Guard:** Displays exact filename, permanent disk-deletion warning, an **auto-focused confirmation input (`Type "Yes"`)**, conditional inline refusal error slot (`common.libraryBusy` during scan), `Cancel` (Secondary `xs`), and Solid Danger `Confirm` (`xs`, disabled until word matches; `Enter` submits, `Esc` dismisses).
- **Post-Delete Notice (`DeletionNotice`):** If deletion succeeded with a missing source or pending recovery cleanup, a compact centered notice modal (`OK`) appears above the closing Lightbox.

### Collapsible Right Inspector Sidebar (`328px` wide `≥768px`; Overlay Drawer `<768px`)
- **Header (`46px`):** Truncated filename (full name in tooltip) + `[→]` Collapse + `[×]` Close (`Esc`).
- **Scrollable Middle Workspace (`flex: 1`, `overflow-y: auto` with overlay scrollbar):**
  - **Media Group (Smart Compact Disclosure):**
    - When **Unassigned**, collapses into a single calm `34px` disclosure row (`MEDIA GROUP · Unassigned ▸`) so **Tagging** immediately owns the top of the sidebar with zero wasted vertical space.
    - When **Assigned** (or clicked open), expands smoothly (`150ms`) into the compact 2-row studio editor: Row 1 = monospace `Group key` input + `Copy` (`✓` confirmation for `1600ms`) + distinct-glyph `Generate UUID` (sparkles/wand); Row 2 = `Order` input (positive integer validation) + inline Primary `Apply`.
  - **Tagging (Hero Section, Multi-Category Ready):**
    - Header: `TAGGING` + total count (`26 tags`, `mono-sm`) + `Collapse all` / `Expand all` ghost toggle.
    - Quick-filter input (`Filter categories or tags…`, `28px`) when ≥2 categories exist.
    - Collapsible category buckets (`General` + categories in `position` order; flattens gracefully to one clean field when 0 categories exist). Each bucket merges `.tag-chip.sz-editor` (`24px`, real Tags v2 colors & circular photo icons) and an inline category-scoped autocomplete input (`Add to <Category>…`) into one compact container.
    - Inline feedback slots directly under the relevant field for `TagNotice::Elsewhere` (`“alpine” is in Locations`), invalid tag characters, saving status, and load/save failure `Alert` with `Retry`.
- **Pinned Bottom `Information` Disclosure (`[data-disclosure]`, collapsed by default):**
  - Pinned at sidebar foot (`bg-sidebar`, `border-top: 1px solid border-subtle`, `40px` trigger `Information ⌄`).
  - Smoothly expands (`150ms`) a 2-column monospaced metadata table matching `lightbox/info.rs` (`Type`, `Dimensions`, `Duration` for video, `Size`, `Path` + `Copy full path` button with `1600ms` confirmation).

### Real Lightbox Keyboard Shortcuts (`media_tagger_client::shortcuts`)

| Key | Scope | Action |
| --- | --- | --- |
| `←` / `→` | Stage / Dialog | Previous / Next item (`0ms`); seeks `±5s` when video player or control is focused |
| `F` | Outside text inputs | Toggle Fullscreen (image or video) |
| `0` | Image / GIF (outside inputs) | Reset zoom & pan to fit |
| `+` / `=` / `-` | Image / GIF (outside inputs) | Zoom in / Zoom out |
| `Space` | Video (outside inputs) | Play / Pause video |
| `Esc` | Layered stack | Speed menu → Fullscreen → Delete popover → Narrow drawer → Focus out of field → Close Lightbox |

---

## 3. Settings Split-Pane & Compact Tag Editor (`settings.html`)

Eliminates floating cards and empty bottom voids using a **full-height Split-Pane** matching Linear / Raycast / Notion. Single Primary CTA per page, zero `letter-spacing`.

```text
┌─────────────────────┬────────────────────────────────────────────────────────┐
│ [← Back to library] │                                               [─ □ ×]  │ 44px
│                     │                                                        │
│ Settings            │    Scan settings                  [ + Choose folder ]  │
│                     │    Manage indexed folders and thumbnail generation.    │
│ GENERAL             │                                                        │
│ ▸ Scan settings     │    ATTACHED FOLDERS                                    │
│   Appearance        │    ┌──────────────────────────────────────────────┐    │
│   Language          │    │ 📁 /media/photos/2026   [●] Startup  Rescan 🗑│    │
│                     │    ├──────────────────────────────────────────────┤    │
│ LIBRARY             │    │ 📁 /media/gifs          [○] Startup  Rescan 🗑│    │
│   Tags              │    ├──────────────────────────────────────────────┤    │
│   Duplicate manager │    │ 📁 /media/videos        [○] Startup  Rescan 🗑│    │
│   Import / Export   │    └──────────────────────────────────────────────┘    │
│                     │                                                        │
│ SYSTEM              │    THUMBNAILS & INDEXING   ● ffmpeg ready ● ffprobe    │
│   Danger zone       │    ┌──────────────────────────────────────────────┐    │
│   About             │    │ Rescan all folders             [Rescan all]  │    │
│                     │    ├──────────────────────────────────────────────┤    │
│                     │    │ Generate missing thumbnails   [Render all]   │    │
│                     │    ├──────────────────────────────────────────────┤    │
│                     │    │ Retry failed previews       [Retry failed]   │    │
│                     │    └──────────────────────────────────────────────┘    │
└─────────────────────┴────────────────────────────────────────────────────────┘
        232px                     fluid canvas (content max-width: 740px)
```

### Split-Pane Frame
- **Left Navigation Rail (`232px`, `bg-sidebar`, `border-right: 1px solid border-subtle`):**
  - Top `44px` drag region with compact `← Back to library` ghost button (`height: 28px`, `Esc` tooltip).
  - 3 nav groups (`padding: 8px 12px`): **General** (`Scan settings` default, `Appearance`, `Language`), **Library** (`Tags`, `Duplicate manager`, `Import / Export`), **System** (`Danger zone`, `About`).
  - Nav items: `height: 32px`, `radius-sm (6px)`, `padding: 0 10px`, `label-md (13px)`. Active item uses `bg-elevated`, `text-primary`, `1px solid border-subtle`, and crisp `2px` left `accent` bar. Any inactive nav item whose section has a running background operation displays a quiet right-aligned spinner (`Settings::page_busy`).
- **Right Content Canvas (`flex: 1`, `bg-canvas`, full-height scrollable):**
  - Sticky top-right `44px` drag strip holding only Window Controls (`─`, `□`, `×`, `28×28`, `radius-sm`).
  - Centered content column **`max-width: 740px`** (`padding: 12px 40px 64px`): single `page-title` (`20px / 600`) + `body-sm` description on left, optional single Primary CTA on right.

### All 8 Settings Pages
1. **Scan settings (default tab):**
   - Primary `+ Choose folder` CTA.
   - Grouped hairline list of **Attached folders**: `16px` folder icon, truncated monospace path (full path in tooltip), `On startup` switch, Ghost `Rescan`, and Ghost-Danger `Remove` (opens confirmation dialog displaying exact mono path; original files stay untouched). Collapses `>3` roots behind `Show more (N)` / `Show less`; shows calm empty state when 0 roots attached.
   - **Thumbnails & indexing** grouped rows (`Rescan all`, `Render thumbnails`, `Retry failed`) right-aligned beside title + 1-line description; `ffmpeg` / `ffprobe` status badges in section header (including unavailable warning state); inline operation status + determinate progress bar + Ghost-Danger `Stop render` while active.
2. **Appearance:**
   - **Theme selector:** Light & Dark mini-window cards whose previews dynamically reflect the **active palette's** accent and surface tokens (with accent `CheckCircle` on active).
   - **Palette selector:** 4 compact cards (`Indigo & Amber` default, `Primer`, `Obsidian`, `Teal & Coral`) with Tagrove palette logo, 3 swatch dots, name, and `CheckCircle`.
   - **Motion:** `Reduce motion` toggle (`System / Reduce / Full` mapped in GPUI `FilePrefsStore`).
3. **Language:**
   - All **11 supported languages** (`English, Polski, Français, Deutsch, Italiano, Español, Русский, 中文, 日本語, 한국어, Čeština`) in a compact **2-column selectable grid** inside one grouped container — all 11 visible above the fold without scrolling, each showing native label + English subtitle + accent check.
4. **Tags & Categories (`settings/tags.rs`):**
   - **Categories:** Inline `New category…` + **Secondary** `+ Add category` (preserving single-Primary-CTA rule); full-width ordered rows (`color dot`, name, compact actions: `✎` inline rename [`Enter` saves, `Esc`/blur cancels], `🎨` expandable compact color drawer below list, `↑`/`↓` Lightbox bucket order, Ghost-Danger `🗑` opening confirmation dialog noting `"Tags become Uncategorized"`).
   - **All tags table:** Header with mono `N total` badge + inline `Name of new tag…` + **Primary** `+ New tag`; filter bar (`Filter by name…` with search icon & clear `×` + wrapping category filter pills); 5-column virtualized table (`Tag` using unified `.tag-chip.sz-list` `27px`, category-tinted `Category` pill or muted `Uncategorized`, right-aligned mono `Media`, `Meta-tags`, `Actions`: `✎` Edit + `↗` Show in gallery). Entire row clicks through to Tag Editor (`✎`/`↗` stop propagation). Distinct empty vs filtered-empty (`Clear filters`) states.
5. **Compact Progressive-Disclosure Tag Editor (`max-width: 460px`, `radius-lg: 12px`, `max-height: min(82vh, 680px)`):**
   > **Hard Design Rule:** **ZERO** separate Light/Dark theme preview cards and **ZERO** 3-size icon preview strips. The single pinned live tag chip in the header updates at `60fps` in place as you edit.
   - **Pinned Live Header (`padding: 14px 18px`, `border-bottom: 1px solid border-subtle`):** Single live `.tag-chip.sz-list` (`27px`) updating name, background/text color, category inheritance, and circular icon in real time + quiet mono usage badge (`142 items` + image icon) + transient inline `Saving…` spinner/label (keeps modal height fixed at `0px` shift during quick swatch/category saves) + `×` close (`Esc`). Conditional slim inline status/notice strip directly beneath header divider for errors, maintenance, or long operations (`0px` when idle).
   - **Tier 1 — Basic Mode (default open, zero scroll):**
     - **Name:** Auto-focused `32px` input + `Rename` (`Secondary sm`, quiet until edited; `Enter` applies; collision opens **Merge Confirmation** dialog naming both tags, media counts, and target-keeps-style note).
     - **Category:** Wrapping chip strip (`No category` + categories in field order with color dot; max 2 rows + subtle scroll if `>8`).
     - **Color (Quick Swatches):** All 16 GPUI `PRESETS` in 2 tight rows of 8 (`22px` height, `5px` gap) + right-aligned `Reset` (`Default (theme)`). Sets Background color with automatic WCAG-readable text contrast (`Text colour` stays `Default (theme)` unless customized in Advanced).
     - **Icon (1-row well):** `44px` inset row (`bg-sidebar`, `radius-md`) with `28×28` circular icon preview (or dashed placeholder), `Choose image…` (`Secondary xs`), `Remove` (`Danger Subtle xs`), and right-aligned `Ctrl+V` kbd pill (capture-phase paste works anywhere in dialog when clipboard holds image-only).
   - **Progressive Disclosure Bar (`[data-disclosure]`, `height: 34px`, collapsed by default):** Rotating `▸` chevron (`110ms`) + `Advanced` + right-aligned active-state summary (`2 meta-tags · Custom text` or muted `RGBA · Meta-tags`). Smooth `150ms ease-out` expand / `110ms` collapse (`0ms` reduced motion, GPUI `Busy::UiTransition`).
   - **Tier 2 — Advanced Section:**
     - **Precision RGBA Studio:** Segmented `Background | Text colour` switcher (with live color dots) + `Default (theme)` reset, `112px` 2D SV field, `10px` Hue & Alpha checkerboard sliders, swatch well + `#RRGGBBAA` hex input with inline validation.
     - **Meta-tags:** Count + removable `.tag-chip.sz-editor` chips + inline `"Add meta-tag…"` input preventing self-links and cycles.
     - **Belongs here:** Clickable reverse-membership tag chips switching directly to that tag (`+N more` overflow, or quiet `"None"`).
   - **Pinned Footer:** Left Ghost-Danger `Delete tag` with anchored confirmation popover (`260px`, live media count + `"Files on disk are never deleted"`); Right `Close` (`Secondary sm`) + `Show in gallery` (`Primary sm`).
6. **Duplicate manager & Resolver Modal (`max-width: 780px`):**
   - Page shows Primary `Find duplicates`, last-scan summary (`N groups · M files` + `Open resolver`), and inline status/progress bar.
   - Resolver modal features sticky header (`Save all` disabled until valid staged changes, `Discard changes`, `Rescan`, `Close`), inline validation banner, virtualized group cards with `READY` accent badge when resolved, asset rows (`72×54` thumb, mono path, pending status pill, inline rename input, distinct-glyph `Generate UUID`, `Queue rename`, `Queue delete`/`Unmark delete`, conditional `Clear action`), and nested Delete Confirmation modal when batch includes deletes.
7. **Import / Export:**
   - Two grouped sections: **Metadata (ZIP / CSV)** (`Export ZIP` Primary, `Import file` Secondary) and **Full database backup** (`Export backup` Secondary, `Restore backup` Ghost-Danger opening Overwrite Confirmation dialog) + inline operation status/summary block.
8. **Danger zone:**
   - Explicit `danger-border` card with subtle `danger-subtle` tint, `"Files on disk remain untouched"` reassurance, Solid Danger `Clear library` opening confirmation modal + inline status/progress block.
9. **About:**
   - Brand header + build metadata rows (`Version`, `Publisher`, `License`), external link buttons (`Source code`, `Report issue` with fallback copy-URL alert), local-first safety note, and two collapsible legal disclosures (`License (GPL)` & `Privacy notice`) reusing `[data-disclosure]`.

---

## 4. Responsive Breakpoints & State Coverage Matrix

| Breakpoint | Gallery | Lightbox | Settings |
| --- | --- | --- | --- |
| **`≥ 1440px` (Optimal)** | 6+ square columns; full 2-tier header; 2 right rails | Stage + `328px` Inspector column; single-row Action Rail | `232px` nav rail + `740px` centered canvas |
| **`1024px` (Minimum Desktop)** | 4–5 square columns; search flexes down to `320px` | Stage + `328px` Inspector column; single-row Action Rail | `232px` nav rail + fluid padded canvas |
| **`< 768px` (Narrow)** | Row 2 wraps cleanly; Bulk Dock `calc(100% - 32px)` | Inspector becomes overlay drawer with `scrim`, closed by default | Nav rail compresses or collapses cleanly |
| **`< 640px` (Compact)** | Single-row compact controls | Compact 2-row Action Rail card (`radius-lg`); `16px` drawer padding | Single-column compact rows |

All hover, focus-visible, loading, empty, error, confirmation, and tooltip interactions follow [`components.md`](components.md), [`tooltips.md`](tooltips.md), and [`motion.md`](motion.md).
