# Screen Layouts & Spatial Architecture (Design System v3)

Every screen is designed for a **frameless Linux desktop window** (minimum comfortable viewport `1024×680`, optimal `1440×900+`, scales seamlessly to ultrawide `2560×1440`).

---

## 1. Gallery Workspace (`gallery.html`)

Replaces the double-decker floating island with an **edge-to-edge 2-tier Precision Studio header** (`80px` total height) directly above a crisp full-bleed media canvas.

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ [Logo] Tagrove   │   [ Q  [tag]  Search tags…        Ctrl K ] [Search] │ ⚙ │ ─ □ × │  44px (Row 1: Title & Search)
├──────────────────────────────────────────────────────────────────────────────┤
│ [ All | Images | GIF | Video ]  [🏷 Tag list]  [♡ Favorites]    14,820 items │ [☑ Select] [⊞ ──●──] │  36px (Row 2: Filter & Tools)
├──────────────────────────────────────────────────────────────────────────────┤
│                                                                            │ │
│   ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐                    │ │  Full-bleed Canvas
│   │ 8px  │ │      │ │      │ │      │ │      │ │      │                    │T│  padding: 12px
│   │ tile │ │      │ │      │ │      │ │      │ │      │                    │i│  gutter: 8px (6–10px)
│   └──────┘ └──────┘ └──────┘ └──────┘ └──────┘ └──────┘                    │m│  right rail: Timeline
│                                                                            │e│  + Overlay Scrollbar
│                  ┌──────────────────────────────────────────┐              │ │
│                  │ 4 selected │ [+ Tags…] [♡] [Group] [🗑] [×]│              │ │  Floating Bulk Dock
│                  └──────────────────────────────────────────┘              │ │  (only in selection mode)
└──────────────────────────────────────────────────────────────────────────────┘
```

### Header Row 1 — Primary Bar (`44px`, `bg-surface`, `border-bottom: 1px solid border-subtle`)
- **Left zone:** `20px` Tagrove SVG logo + `Tagrove` wordmark (`14px / 600`, `text-primary`) — acts as window drag handle across empty gaps.
- **Center zone:** Tokenized Search input (`height: 30px`, `max-width: 540px`, `flex: 1`) + compact Primary `Search` button (`height: 30px`, `radius-sm: 6px`). Clicking or pressing `Ctrl K` opens the **Search Autocomplete Popover** anchored directly underneath.
- **Right zone:** `Settings` ghost icon button (`28×28`, `radius-sm`) → `16px` hairline vertical divider → Window controls (`─`, `□`, `×`, each `28×28`, `radius-sm`). **Never merge Settings inside the window controls pill.**

### Header Row 2 — Filter & View Strip (`36px`, `bg-sidebar`, `border-bottom: 1px solid border-subtle`)
- **Left zone:**
  - `Segmented Control`: `All | Images | GIF | Video` (`height: 26px`, sliding active indicator)
  - `1px` vertical divider (`height: 14px`)
  - `Tag list` ghost button (`height: 26px`, tag icon + label; opens anchored **Tag List Popover**)
  - `Favorites` ghost toggle (`height: 26px`, heart icon + label; lights up in `favorite-subtle` + `favorite` icon when active)
- **Right zone:**
  - Subtle result count readout (`14,820 items`, `mono-sm`, `text-muted`, `tabular-nums`)
  - `1px` vertical divider (`height: 14px`)
  - `Select` / `Bulk actions` ghost toggle (`height: 26px`, activates Selection Mode + Bulk Dock)
  - Compact `Tile size` slider (`grid icon` + `88px` slider track)

### Media Grid Tiles
- **Corner radius:** `8px` (`radius-md`).
- **Grid gutter:** `8px` default (`6px` at small tile sizes, `10px` at large tile sizes).
- **At rest:** Clean, unobstructed media. Only persistent media-kind indicators appear when needed: tiny bottom-left frosted-dark chip for `GIF` or video duration (`0:42`, `mono-sm`, `height: 18px`, `radius-xs: 4px`, `rgba(8,9,12,0.72)`), and tiny top-right filled `favorite` heart dot/icon if favorited.
- **On hover (`80ms` fade):** Subtle inner border highlight (`1px inset rgba(255,255,255,0.18)`), top-left selection checkbox (`20×20`, `radius-xs: 4px`), top-right favorite toggle. Zero scale/layout jump!
- **When selected:** Crisp `2px solid accent` ring (inset/outline), solid `accent` top-left checkbox with white check, subtle `accent` tint wash (`8%`).

### Floating Bulk Dock (Selection Mode — `views/bulk_dock.rs`)
- Anchored `16px` from bottom center, `width: min(640px, calc(100% - 32px))`, **sized to content** (fixes v2's oversized empty vertical gap), `radius-lg (12px)`, `bg-elevated`, `1px solid border-strong`, `shadow-lg`.
- **Top header bar (`padding: 10px 12px`):** Quick `Type to add tag…` input (`flex: 1`, `height: 32px`) + `Favorite (♡)` icon toggle + selection count & clear pill (`3 ×`).
- **Tab strip (`Tags` | `Group & order`):** Clean underline / segmented switcher (`110ms` transition).
  - **`Tags` tab:** Category selector (segmented up to 4 categories, dropdown button when >4) + shared tag chips on selected items.
  - **`Group & order` tab:** Group key input + `Generate UUID (↻)` + `Apply group` button; below: compact `Group order` thumbnail cards (`1 filename… ⋮⋮`, drag/arrow reorder) + `Sort in larger view` button opening the `Order Media Board` modal.
- Enters with `150ms` slide-up (`+12px → 0`) + fade.

### Gallery Empty States & End-of-Results Footer
- **Empty library (`No folders attached`) / Empty search:** Centered compact stack inside full-bleed canvas: `44×44` icon tile (`bg-surface`, `border-subtle`, `radius-md: 8px`), `section-title` heading, 1-line `text-secondary` helper, and single Primary CTA (`Add first folder` / `Clear filters`).
- **End-of-results footer:** Subtle centered divider (`✓ End of results · 30 items`, `mono-sm`, `text-muted`) below the final grid row.

### Tag List Modal (`views/tag_list.rs`)
- Centered modal (`max-width: 500px`, `radius-lg: 12px`), triggered by `Tag list` in Row 2:
  - `Filter tags` input (`32px`)
  - Live counter bar: `Included: N · Excluded: M` (`mono-sm`)
  - Scrollable category-grouped tag chips (`size-list`) with **3-state click cycle**: Neutral → **Included** (`accent-subtle` + `accent-border`) → **Excluded** (`danger-subtle` + `danger-border`)
  - Footer: `Cancel` (Secondary) + `Apply` (Primary).

---

## 2. Lightbox Viewer (`lightbox.html`)

Visually **full-screen** (edge-to-edge darkroom stage + collapsible right Inspector column), while architecturally **remaining an overlay layer above `GalleryView`** inside `ShellView` (`ui::layers`). Closing Lightbox (`Esc` / `×`) returns instantaneously to the exact preserved Gallery scroll position, query, filters, and selection state.

```text
┌────────────────────────────────────────────────────────┬──────────────────────┐
│                                                        │ filename.jpg   [→][×]│ 46px
│                                                        ├──────────────────────┤
│                                                        │ MEDIA GROUP          │
│                                                        │ [Group key…] [📋][↻] │
│   [<]              [  MEDIA STAGE  ]              [>]  │ [Order     ] [Apply] │
│                  (click/wheel zoom & pan)              │                      │
│                                                        │ TAGGING     26 tags  │
│                                     ┌───────────────┐  │ [Filter categories…] │
│                                     │ Delete file?  │  │ ▾ General          2 │
│                                     │ [Cancel][Del] │  │   [wallpaper ×] +…   │
│                                     └───────┬───────┘  │ ▾ Locations        6 │
│          ┌──────────────────────────────────▼────┐     │   [alpine ×] […] +…  │
│          │ [♡] [↻]  1456×816 1.8 MB IMAGE │ [⛶][🗑]│     │ ▾ Lighting         6 │
│          └───────────────────────────────────────┘     │ ▸ Subjects         4 │
│                                                        ├──────────────────────┤
│                                                        │ Information        ⌄ │ (collapsed
└────────────────────────────────────────────────────────┴──────────────────────┘  by default)
                                                                  328px
```

- **Clean Stage (no permanent top bar obstructing media):**
  - Left/right prev/next arrows (`36×36`, `radius-full`) switch items in **`0ms` instant**.
  - When the right panel is collapsed, compact top-right floating `[←]` (reopen) and `[×]` (close) buttons fade in (`110ms`).
- **Bottom Floating Action Rail (`height: 38px`, `radius-md: 8px`, `bg-elevated`, `border-default`, `shadow-lg`):**
  - Left to right: `Favorite (♡)`, `Reset zoom (↻)`, monospaced summary (`1456×816 · 1.8 MB`) + compact kind badge (`IMAGE` / `GIF` / `VIDEO`), `1px` vertical divider, `Fullscreen (⛶)`, and `Delete (🗑)`.
  - For videos, a slim overlay playback bar sits at the bottom edge of the video frame: seek scrubber track above a single control row (`Play/Pause`, `Mute` + inline `Volume` slider, `0:00 / 0:42` monospaced readout, clickable playback speed `1x`, and video fullscreen button).
- **Anchored Delete Confirmation Popover (NEW UX):**
  - Clicking `🗑` in the Action Rail opens a compact confirmation popover (`248px`, `radius-md: 8px`, `shadow-lg`) **anchored directly above the Delete button** (`150ms` slide-up + fade, pointer caret toward `🗑`) with the filename, `Cancel` (Secondary), and `Delete` (Solid Danger). Dismisses on `Esc` or outside click without obscuring the image or requiring sidebar scroll.
- **Collapsible Right Inspector Sidebar (`328px`, `bg-surface`, `border-left: 1px solid border-subtle`):**
  - **Header (`46px`):** Truncated filename (full name in tooltip) + `[→]` collapse panel + `[×]` close Lightbox.
  - **Scrollable Middle Workspace (`flex: 1`, `overflow-y: auto`):**
    - **Media group:** Compact 2-row block — Row 1: `Group key` input + `Copy` & `Generate UUID` square icon buttons; Row 2: `Order` input + compact Primary `Apply` button side-by-side (replaces the oversized full-width pill).
    - **Tagging (designed for many large categories):** Category/tag quick-filter input + `Collapse all` toggle, followed by collapsible category buckets (`General` + every category in `position` order). Each bucket header shows chevron + name + `mono-sm` tag count badge; its body merges the tag chips (`size-editor`, tight `4px` wrap) and inline `"Add to <Category>…"` input into one compact container so even 6–10 populated categories remain scannable and fast to edit.
  - **Pinned Bottom `Information` Accordion (collapsed by default):**
    - Sits pinned at the sidebar foot (`bg-sidebar`, `border-top: 1px solid border-subtle`).
    - Starts **collapsed by default** (`Information ⌄`) so Tagging gets maximum vertical room; clicking smoothly expands (`150ms`) the 2-column monospaced metadata grid (Format, Dimensions, File size, Modified, Path + Copy full path).

---

## 3. Settings Split-Pane (`settings.html`)

Eliminates all 3 floating cards and the empty bottom void. Uses a **full-height Split-Pane** matching Linear / Raycast / Notion.

```text
┌─────────────────────┬────────────────────────────────────────────────────────┐
│ [← Library]         │                                               [─ □ ×]  │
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
│ SYSTEM              │    THUMBNAILS & TOOLS                                  │
│   Danger zone       │    ● ffmpeg ready   ● ffprobe ready                    │
│   About             │    ┌──────────────────────────────────────────────┐    │
│                     │    │ Rescan all folders             [Rescan all]  │    │
│                     │    ├──────────────────────────────────────────────┤    │
│                     │    │ Generate missing thumbnails   [Render all]   │    │
│                     │    ├──────────────────────────────────────────────┤    │
│                     │    │ Retry failed previews       [Retry failed]   │    │
│                     │    └──────────────────────────────────────────────┘    │
└─────────────────────┴────────────────────────────────────────────────────────┘
        232px                     fluid canvas (content max-width: 740px)
```

### Left Navigation Rail (`232px`, `bg-sidebar`, `border-right: 1px solid border-subtle`)
- Top area (`44px` height, window drag region): compact `← Back to library` ghost button (`height: 28px`, `Esc` hint).
- Grouped navigation list (`padding: 8px 12px`):
  - **General:** `Scan settings`, `Appearance`, `Language`
  - **Library:** `Tags`, `Duplicate manager`, `Import / Export`
  - **System:** `Danger zone` (muted text at rest, subtle danger icon), `About`
- Nav items: `height: 32px`, `radius-sm (6px)`, `padding: 0 10px`, `label-md (13px)`. Active item uses `bg-elevated`, `text-primary`, `1px solid border-subtle`, and a crisp `2px` left `accent` bar (or clean tonal fill).

### Right Content Canvas (`flex: 1`, `bg-canvas`, full-height scrollable)
- Sticky top-right overlay strip (`height: 44px`, drag handle) holds only the Window Controls (`─ □ ×`) — zero wasted full-width Settings banner!
- Centered content column (`max-width: 740px`, `padding: 12px 40px 48px`):
  - **Single Page Header:** `page-title` (`20px / 600`) + `body-sm` description (`text-secondary`) on the left, optional single Primary CTA (`+ Choose folder`, `+ New tag`) on the right.
  - **Scan settings fix:**
    - Attached folders live inside ONE grouped list container separated by `1px` hairlines.
    - Each row: folder icon (`16px`), monospace truncated path (`flex: 1`), compact `On startup` switch, Ghost `Rescan` button, and **Ghost-Danger `Remove` button** (muted icon/label at rest → `danger-subtle` + `danger` on hover).
    - Below: **Thumbnails & indexing** grouped rows where EVERY button (`Rescan all`, `Render thumbnails`, `Retry failed`) sits right-aligned on the same row as its title + 1-line description! Status badges (`ffmpeg`, `ffprobe`) sit cleanly in the section header.
  - **Appearance:** Theme selector (2 rich live mini-window cards: Light / Dark) + Palette selector (4 compact cards with Tagrove palette logo, 3 dots, name, active `accent` ring) + Motion toggle (`Reduce motion`).
  - **Tags & Categories (`settings/tags.rs`):**
    - **Categories group:** Inline `New category…` + `+ Add category` header; ordered grouped list where each category shows its custom colour dot, name, and compact icon actions: **Rename (`✎`)**, **Colour picker (`🎨`, supports category text/background colour)**, **Move up (`↑`)**, **Move down (`↓`)**, and calm Ghost-Danger **Delete (`🗑`)** (with confirmation). Order directly drives Lightbox category field order.
    - **All tags table:** Header with total count badge (`N total`) + inline `Name of new tag…` + `+ New tag`; filter bar (`Filter by name…` + scrollable/wrapping Category filter pills: `All categories`, `Uncategorized`, + each category); 5-column table: **Tag** (real full-coloured + circular photo icon `TagChip`), **Category**, **Media** (`tabular-nums`), **Meta-tags** (`tabular-nums`), **Actions** (`Edit ✎` + `Show in gallery ↗`).
    - **Two-Column Edit Tag Modal (`820px`, `radius-lg: 12px`):**
      - Header: `Edit tag` + `Media with this tag: N` badge + `×` close.
      - **Left column (Identity & Hierarchy):** `Name` + `Rename` (with merge-on-collision notice), `Category` selector chips (`No category` + all categories, scrollable when many), `Icon` studio (PNG/JPEG/WebP/GIF, center-square crop, `Ctrl+V` clipboard paste, **3 live chip size previews** (`Search` / `Editor` / `List`), `Choose image…`, calm Ghost-Danger `Remove`), `Meta-tags` chip editor + count + search input, and `Belongs here` reverse-membership display.
      - **Right column (Full RGBA Colour Studio):** Segmented **`Text colour | Background`** slot switcher + `Default (theme)` reset, interactive 2D Saturation/Brightness field, Hue spectrum slider, Alpha checkerboard slider, colour swatch well + `#RRGGBBAA` hex input, 16 quick swatches, and **dual side-by-side Live Preview (`Light background` + `Dark background`)** showing the exact custom-coloured chip with its icon on both modes simultaneously.
      - **Footer:** Calm Ghost-Danger `Delete tag` with an **anchored confirmation popover** right above it (left), `Close` + Primary `Show in gallery` (right).
  - **Duplicate manager & Duplicate Resolver Modal (`settings/duplicates.rs`):**
    - Page header with `Find duplicates` CTA + summary list of detected duplicate groups (`Resolve` opens the modal).
    - **Duplicate Resolver Modal (`max-width: 820px`, `radius-lg: 12px`):** Sticky header with `Duplicate resolver`, compact summary badge (`1 group · 2 assets`), `Save all` (Primary when queue non-empty), `Discard changes`, `Rescan`, `Close`. Inside: grouped duplicate blocks separated cleanly (zero box-in-box clutter); each asset row shows thumbnail (`72×54`, `radius-sm: 6px`), monospace full path, pending action status pill (`Pending: none / rename / delete`), inline rename input, `Generate UUID`, `Queue rename`, and calm Ghost-Danger `Queue delete` (highlights soft danger tint when queued).
  - **Import / Export:** Two cleanly separated groups — **Metadata (ZIP / CSV)** (`Export ZIP`, `Import file`) and **Full database backup** (`Export backup`, calm Ghost-Danger `Restore backup` with overwrite confirmation).
  - **Language, Danger zone, About:** Grouped-row grammar; Danger Zone keeps explicit `danger-border` container and Solid Danger `Clear library` with confirmation.

### Additional Audited Overlays (Gallery)
- **Tag List Modal (`views/tag_list.rs`):** Filter input + category-grouped list of `TagChip`s (including `Uncategorized`) with **3-state tri-toggle** (`Neutral` → `+ Include` → `- Exclude`) and `Apply` / `Cancel`.
- **Bulk Dock (`views/bulk_dock.rs` + `board.rs`):** Two-tab floating bottom panel (**Tags** tab with category selector, shared tag editor, and favorite toggle; **Media Group** tab with group key, UUID generator, `Apply`, and **Order Media Board modal** for reordering items in the group).
