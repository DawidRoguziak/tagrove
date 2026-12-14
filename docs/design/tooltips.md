# Universal Tooltip Architecture (Design System v3)

> **Core Principle — Silent Until Needed:** Tooltips in Tagrove explain **behavior, scope, and shortcuts** everywhere a user could hesitate, yet remain **completely invisible at first glance**. Never clutter the interface with `?` help icons, inline instructional paragraphs, or redundant labels.

---

## 1. Philosophy & Design Bar

A first-time user opening Tagrove should see a calm, spacious media studio — not a wall of documentation. When their pointer pauses on any icon button, toggle, mode switch, truncated path, or power control (or when they Tab to it via keyboard), a crisp, precision tooltip answers *"what does this do?"* in under one second of reading.

- **Zero visual noise at rest:** No visible info badges (`?`), no permanent captions under every button, and no native OS `title="..."` tooltips (which lag, clash with darkroom surfaces, and cannot display shortcuts or structured hints).
- **Behavior-first clarity:** Explain *what happens* or *what stays safe* (e.g., `"Files on disk are never deleted"`), not just a rewording of the icon name.
- **Fluid toolbar scanning:** After the first tooltip opens, moving across neighboring controls hands off almost immediately (`100ms` warmup), matching the feel of Linear, Raycast, and Apple Photos.
- **Zero interference:** Tooltips never steal focus, never intercept clicks (`pointer-events: none` / zero GPUI hitbox), and vanish instantaneously on any click, wheel scroll, or keystroke.

---

## 2. Three-Tier Anatomy & Visual Specification

All tooltips share one opaque high-contrast surface (`tooltip-bg`) with a `1px` crisp rim (`tooltip-border`) and `shadow-md`. Because GPUI's renderer paints outer box-shadows beneath the full element box (`shadows_beneath`), tooltips are **always 100% opaque** — never translucent or `backdrop-filter: blur`.

| Property | Value | Token / Note |
| --- | --- | --- |
| Background | Opaque dark surface | `tooltip-bg` |
| Border | `1px solid` | `tooltip-border` |
| Corner radius | `6px` | `radius-sm` |
| Shadow | Popover elevation | `shadow-md` |
| Max width (Tiers 1 & 2) | `260px` | Wraps cleanly to ≤ 2 hint lines |
| Max width (Tier 3 paths) | `320px` | Mono path/filename overflow |
| Anchor gap | `6px` | Between trigger edge and tooltip edge |
| Viewport safety margin | `8px` | Clamped on all four window edges |
| Layering | Topmost (`layers.tooltip: 70` in `tokens.yaml`; HTML prototype `z-index: 120` above `.proto-bar`) | Renders above modals, popovers, and toasts |

### Tier 1 — Action + Optional Shortcut (Single Row)
Used for icon-only buttons and unmistakable actions with a shortcut.

```text
┌─────────────────────────────┐
│  Toggle fullscreen    [ F ] │
└─────────────────────────────┘
```

- **Padding:** `5px 8px` · **Gap:** `8px` (between label and keycap).
- **Label:** `Inter`, `12px / 16px`, weight `500`, color `tooltip-text`, `letter-spacing: 0`.
- **Keycap (`.kbd`, optional):** `JetBrains Mono`, `11px / 14px`, weight `500`, `height: 18px`, `padding: 0 5px`, `radius: 4px`, fill `rgba(255, 255, 255, 0.10)`, border `1px solid rgba(255, 255, 255, 0.16)`, text `tooltip-text` at 90% opacity.

### Tier 2 — Action + 1-Line Behavior Hint + Optional Shortcut (Two Rows)
Used when behavior, safety boundary, or hidden power syntax is not self-evident from the control's label or icon.

```text
┌────────────────────────────────────────────┐
│  Remove folder                             │
│  Unlinks from Tagrove — files stay intact  │
└────────────────────────────────────────────┘
```

```text
┌────────────────────────────────────────────┐
│  Search tags                    [ Ctrl K ] │
│  Prefix - to exclude, e.g. -blur           │
└────────────────────────────────────────────┘
```

- **Padding:** `6px 9px` · **Row gap:** `2px`.
- **Row 1 (Title + Keycap):** `Inter`, `12px / 16px`, weight `600`, color `tooltip-text`, flex row with right-aligned optional keycap.
- **Row 2 (Behavior Hint):** `Inter`, `11.5px / 16px`, weight `400`, color `tooltip-text` at `76%` opacity, max 2 wrapped lines inside `260px`.

### Tier 3 — Live Dynamic State / Data Overflow
Used for truncated data (filenames, folder paths) and live interactive readouts.

- **Data overflow (truncated paths/names):** Single mono block (`JetBrains Mono`, `11.5px / 16px`, `max-width: 320px`, `word-break: break-all` only when a single path token exceeds `300px`). Shown **only** when the text is truncated or ellipsized.
- **Live state & drag readouts:** Updates in place while open without closing/re-opening (e.g., `Add to favorites` ↔ `Remove from favorites`, `Copy group key` → `Copied`, `Tile size · 180 px`, `Volume · 75%`).

---

## 3. Writing Rules & Exclusion Criteria

### Character Budgets & Voice
- **Label:** **≤ 28 characters**. Prefer crisp verb-first actions (`Toggle favorites`, `Generate UUID`, `Copy full path`) or clear state names (`Favorites only`).
- **Behavior hint:** **≤ 76 characters** (one plain sentence, never exceeding 2 wrapped lines at `260px`). State the *effect*, *scope*, or *safety guarantee* — never echo the label.
- **Shortcuts:** Always place shortcuts in the dedicated keycap slot (`F`, `Esc`, `Ctrl K`, `Ctrl V`, `0`, `Space`, `←`, `→`). Never append `(F)` inside the label string.
- **Dynamic toggles:** Describe the action that clicking will perform (`Add to favorites` when off, `Remove from favorites` when on) or the active state clearly (`Favorites only (active)`).

### When NOT to Show a Tooltip
1. **Self-evident text buttons with no shortcut and no hidden side effect:** `Cancel`, `Close`, `Save`, `Apply`, `All`, `Images`, `GIF`, `Video`, `Cancel scan`.
2. **Duplicate label tooltips:** A button visibly labeled `"Settings"` must not show a tooltip that only says `"Settings"`. Only add a tooltip if it adds a shortcut or behavior clarification, or if the button is icon-only.
3. **Static headings, section titles, and visible prose:** Never repeat already-visible text.
4. **Menu items with inline shortcuts:** Open dropdown/speed menus that already render full text and right-aligned shortcuts do not spawn secondary tooltips.
5. **Disabled controls without a reason:** Omit tooltips on disabled buttons **unless** the tooltip specifically explains *why* the action is unavailable (e.g., `"Select at least 2 items to create a group"`, `"No custom icon set"`).

---

## 4. Timing & Warmup State Machine

```text
               pointerenter (cold)                 450ms rest
  [ IDLE ] ─────────────────────────► [ WAITING_COLD ] ──────► [ OPEN ]
     ▲                                                           │  ▲
     │ 600ms cooldown expires         pointerleave (70ms fade)   │  │ 100ms warm handoff
     └────────────────────────── [ COOLDOWN ] ◄──────────────────┘  │
                                      │                             │
                                      └─── pointerenter (new) ──────┘
                                             [ WAITING_WARM ]

  ANY STATE ──(pointerdown | wheel | keydown | blur | inert)──► [ IDLE ] (0ms instant dismiss)
```

| Transition | Duration | Easing | Rule |
| --- | --- | --- | --- |
| **Cold hover delay** | `450ms` | — | Pointer must rest on the element; resets if pointer leaves before `450ms`. |
| **Warm handoff delay** | `100ms` | — | Active while another tooltip is open or within `600ms` cooldown of the last open tooltip. |
| **Warmup cooldown** | `600ms` | — | After leaving the last tooltipped element, returning to cold `450ms` delay. |
| **Keyboard `focus-visible`** | `200ms` | — | Triggers on Tab keyboard focus only (never on mouse click focus). Dismisses on `blur`, `Escape`, or any `keydown`. |
| **Enter animation (cold)** | `90ms` | `ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`) | `opacity: 0 → 1` + `3px` directional slide away from trigger along placement axis. |
| **Warm swap transition** | `0ms` position / `70ms` fade | `ease-out` | Snaps cleanly to the new anchor without distracting vertical bounce. |
| **Normal leave exit** | `70ms` | `ease-in` (`cubic-bezier(0.4, 0, 1, 1)`) | Cancelled immediately if pointer enters another tooltipped element. |
| **Instant dismiss** | `0ms` | — | On any `pointerdown` (any mouse button), `wheel` scroll, `keydown` (any key including lone modifiers), or when trigger unmounts / becomes `inert`. |
| **Reduced motion** | `0ms` | — | All enter/exit fades and `3px` slides collapse to `0ms`; warmup timing (`450ms` / `100ms` / `600ms`) stays identical. |

> **E2E Determinism:** Tooltips are non-structural hover feedback and **never** call `control::hooks::busy_for(...)`. E2E tests observe tooltip lifecycle strictly via ADR 0053 hooks (`tooltip_may_show`, `tooltip_drawn`, `tooltip_cancelled`).

---

## 5. Placement, Clamping & Nesting Rules

| Region / Trigger Location | Default `pos` | Auto-Flip Fallback |
| --- | --- | --- |
| Top headers, Gallery Tier 1 & Tier 2 toolbars, Window chrome | `bottom` | `top` |
| Bottom rails (Lightbox Action Rail, Video Bar, Bulk Dock, Modal footers) | `top` | `bottom` |
| Left navigation (Settings sidebar) | `right` | `bottom` |
| Right Inspector sidebar, Timeline rail, right-edge controls | `left` | `bottom` |

- **Collision clamping:** Compute preferred rect `6px` clear of the trigger's bounding box. If the tooltip violates the `8px` viewport margin on the primary axis, flip to the opposite side. Clamp the cross-axis strictly within `[8px, viewport - 8px]`.
- **Nested tooltipped elements:** The innermost interactive element with a tooltip owns the pointer (HTML: `event.target.closest('[data-tip]')`; GPUI: `.owns_pointer(true)` via `block_mouse_except_scroll()`). Moving from a card container onto a child favorite icon switches cleanly to the child's tooltip.
- **Active drag suppression:** While any mouse button is held down, normal hover tooltips never appear (GPUI `TooltipPresses::allows`). Only explicit active slider readouts (e.g., Tile Size slider while dragging) may display a Tier 3 value badge.

---

## 6. Complete App-Wide Tooltip Coverage Matrix

Synced across Gallery, Lightbox, Bulk Dock, Tag Editor, and all 8 Settings pages. Shortcuts match real GPUI keybindings (`F` = Fullscreen, `0` = Reset zoom, `Ctrl K` = Focus search, `Ctrl V` = Paste icon, `Esc` = Dismiss/Close, `Space` = Play/Pause).

### 6.1 Window Chrome & Navigation
| Control | Tier | Label | Behavior Hint | Kbd | Pos |
| --- | --- | --- | --- | --- | --- |
| Brand link (Gallery) | 1 | `Tagrove library` | — | — | `bottom` |
| Settings gear (`⚙`) | 1 | `Settings` | — | — | `bottom` |
| Window Minimize (`─`) | 1 | `Minimize` | — | — | `bottom` |
| Window Maximize / Restore (`□`) | 1 | `Maximize` / `Restore` | — | — | `bottom` |
| Window Close (`×`) | 1 | `Close window` | — | — | `bottom` |
| Settings `← Back to library` | 1 | `Back to library` | — | `Esc` | `right` |
| Settings sidebar busy spinner | 2 | `Operation running` | `Background task active in this section` | — | `right` |

### 6.2 Gallery Header, Search & Tools
| Control | Tier | Label | Behavior Hint | Kbd | Pos |
| --- | --- | --- | --- | --- | --- |
| Search input bar | 2 | `Search by tags` | `Prefix - to exclude; use tags:0 for untagged` | `Ctrl K` | `bottom` |
| Search clear (`×`) | 1 | `Clear search` | — | — | `bottom` |
| Search submit (`Search`) | 1 | `Run search` | — | `Enter` | `bottom` |
| `Tag list` button | 2 | `Browse all tags` | `Click to include, double-click to exclude` | — | `bottom` |
| `Favorites` toggle | 2 | `Favorites only` / `Showing favorites only` | `Filter gallery to starred media` | — | `bottom` |
| `Bulk actions` toggle | 2 | `Bulk selection mode` | `Click or drag across tiles to select many` | — | `bottom` |
| Tile size slider | 3 | `Tile size · {N} px` | `Scroll with Ctrl+Wheel to resize` | — | `bottom` |
| Grid density icon (beside slider) | 1 | `Tile size` | — | — | `bottom` |

### 6.3 Gallery Grid, Timeline, Tag List & Bulk Dock
| Control | Tier | Label | Behavior Hint | Kbd | Pos |
| --- | --- | --- | --- | --- | --- |
| Tile hover checkbox | 2 | `Select item` / `Deselect item` | `Shift+Click for range, or drag marquee` | — | `top` |
| Tile hover favorite (`♥`) | 1 | `Add to favorites` / `Remove from favorites` | — | — | `top` |
| Media-group backplate badge | 2 | `Media group ({N} items)`, or `Media group ({N}+ items)` while a row next to the counted span is not loaded (a lower bound) | `Grouped items stay ordered together` | — | `top` |
| Timeline scrubber rail | 2 | `Jump to month` | `Drag along timeline to scrub by date` | — | `left` |
| Tag List modal close (`×`) | 1 | `Close tag list` | — | `Esc` | `bottom` |
| Tag List chip | 2 | `{tag} ({state})` | `Click to include · double-click to exclude` | — | `top` |
| Collapsed Bulk chip (`Select items · 0`) | 2 | `Bulk mode active` | `Click tiles to start selecting` | — | `top` |
| Collapsed Bulk exit (`×`) | 1 | `Exit bulk mode` | — | — | `top` |
| Bulk favorite toggle | 2 | `Favorite selected` / `Unfavorite selected` | `Applies to all selected items` | — | `top` |
| Bulk clear selection (`×`) | 1 | `Clear selection ({N})` | — | `Esc` | `top` |
| Bulk category selector | 2 | `Tag category` | `Filter suggestions to one tag category` | — | `top` |
| Bulk generate UUID button | 2 | `Generate group key` | `Create a fresh unique media group ID` | — | `top` |
| Bulk `Sort in larger view` | 2 | `Open order board` | `Drag or use arrow keys to arrange items` | — | `top` |
| Order board tile filename | 3 | `{file_name}` | `Drag or use arrow keys to reorder` | — | `top` |

### 6.4 Lightbox Stage, Action Rail, Video Bar & Inspector
| Control | Tier | Label | Behavior Hint | Kbd | Pos |
| --- | --- | --- | --- | --- | --- |
| Floating Reopen Inspector | 1 | `Show inspector` | — | — | `left` |
| Floating Close Lightbox (`×`) | 1 | `Close preview` | — | `Esc` | `left` |
| Rail Favorite (`♥`) | 1 | `Add to favorites` / `Remove from favorites` | — | — | `top` |
| Rail Reset zoom (`1:1`) | 2 | `Reset zoom` | `Scroll or press + / - to zoom image` | `0` | `top` |
| Rail Prev (`‹`) / Next (`›`) | 1 | `Previous item` / `Next item` | — | `←` / `→` | `top` |
| Rail Position counter (`3 / 30`) | 3 | `{W}×{H} · {size} · {KIND}` | `Browse items with arrows or ← / →` | — | `top` |
| Rail Fullscreen | 1 | `Fullscreen` / `Exit fullscreen` | — | `F` | `top` |
| Rail Delete (`🗑`) | 2 | `Delete from disk` | `Permanently removes file after confirmation` | — | `top` |
| Video Play / Pause | 1 | `Play` / `Pause` | — | `Space` | `top` |
| Video Mute / Unmute | 1 | `Mute` / `Unmute` | — | — | `top` |
| Video Volume slider | 3 | `Volume · {N}%` | — | — | `top` |
| Video Seek bar | 3 | `Seek · {mm:ss}` | `Arrow keys seek ±5s when focused` | `←` / `→` | `top` |
| Video Speed button (`1×`) | 2 | `Playback speed` | `Choose 0.5× to 2× playback rate` | — | `top` |
| Video Fullscreen | 1 | `Video fullscreen` / `Exit fullscreen` | — | `F` | `top` |
| Inspector filename (when truncated) | 3 | `{file_name}` | — | — | `bottom` |
| Inspector Collapse panel | 1 | `Hide inspector` | — | — | `bottom` |
| Inspector Close (`×`) | 1 | `Close preview` | — | `Esc` | `bottom` |
| Group Copy key | 2 | `Copy group key` / `Copied` | `Paste onto another item to link them` | — | `top` |
| Group Generate UUID | 2 | `Generate group key` | `Create a new unique media group ID` | — | `top` |
| Group Order input | 2 | `Group position` | `Positive number controlling display order` | — | `top` |
| Collapse / Expand all categories | 1 | `Collapse all categories` / `Expand all` | — | — | `left` |
| Tag chip remove (`×`) | 1 | `Remove "{tag}"` | — | — | `top` |
| Information `Copy full path` | 2 | `Copy file path` / `Copied` | `Copy absolute path to clipboard` | — | `left` |

### 6.5 Settings Pages & Simplified Tag Editor
| Control | Tier | Label | Behavior Hint | Kbd | Pos |
| --- | --- | --- | --- | --- | --- |
| Scan root path (when truncated) | 3 | `{full_path}` | — | — | `top` |
| Scan `On startup` switch | 2 | `Scan on startup` | `Automatically check this folder at launch` | — | `top` |
| Scan `Rescan` row button | 2 | `Rescan folder` | `Index new, changed, or removed files` | — | `top` |
| Scan `Remove` row button | 2 | `Remove folder` | `Unlinks from Tagrove — files stay on disk` | — | `top` |
| `ffmpeg` / `ffprobe` status badges | 2 | `Video thumbnail support` | `Used for video previews and duration info` | — | `top` |
| Category `✎` button | 1 | `Rename category` | — | — | `top` |
| Category `🎨` button | 2 | `Category colours` | `Default colours inherited by tags inside` | — | `top` |
| Category `↑` / `↓` buttons | 2 | `Move category up` / `down` | `Sets bucket order in Lightbox sidebar` | — | `top` |
| Category `🗑` button | 2 | `Delete category` | `Tags inside move to Uncategorized` | — | `top` |
| Tag table `✎` button | 1 | `Edit tag` | — | — | `top` |
| Tag table `↗` button | 2 | `Show in gallery` | `Close settings and search for this tag` | — | `top` |
| Tag Editor usage badge | 2 | `{N} media items` | `Items currently tagged with this tag` | — | `bottom` |
| Tag Editor `Rename` button | 2 | `Rename tag` | `Matching an existing tag merges them` | `Enter` | `top` |
| Tag Editor `Reset` color button | 2 | `Default theme colour` | `Clear custom colour and use theme/category` | — | `top` |
| Tag Editor Icon `Ctrl+V` pill | 2 | `Paste icon from clipboard` | `Press Ctrl+V anywhere in this dialog` | `Ctrl V` | `top` |
| Tag Editor `Choose image…` | 2 | `Pick icon image` | `PNG, JPEG, WebP, or GIF — center-cropped` | — | `top` |
| Tag Editor `Remove` icon | 1 | `Remove icon` (disabled: `No custom icon set`) | — | — | `top` |
| Tag Editor `Advanced` toggle | 2 | `Advanced options` | `Custom RGBA, opacity, and meta-tag links` | — | `top` |
| Tag Editor `Meta-tags` label | 2 | `Meta-tags` | `Searching a meta-tag also matches this tag` | — | `top` |
| Tag Editor `Belongs here` label | 2 | `Belongs here` | `Tags that imply this tag — click to edit` | — | `top` |
| Tag Editor `Delete tag` | 2 | `Delete tag` | `Removes tag links — media files stay safe` | — | `top` |
| Tag Editor `Show in gallery` | 2 | `Show in gallery` | `Close settings and filter by this tag` | — | `top` |
| Duplicate `Generate UUID` | 2 | `Generate UUID name` | `Unique filename keeping original extension` | — | `top` |
| Transfer `Export ZIP` | 2 | `Export portable ZIP` | `CSVs, tag colours, and PNG icons` | — | `top` |
| Transfer `Import file` | 2 | `Import tags & definitions` | `Merges Tagrove ZIP or CSV into library` | — | `top` |
| Transfer `Export backup` | 2 | `Full database backup` | `Snapshot of SQLite library and roots` | — | `top` |
| Transfer `Restore backup` | 2 | `Restore database backup` | `Replaces library — asks confirmation first` | — | `top` |

---

## 7. GPUI Implementation Contract

### Pinned GPUI Reality Check
Pinned GPUI's built-in `StatefulInteractiveElement::tooltip(...)` has two hard behaviors:
1. It positions the tooltip view **relative to the pointer's hot spot** (`offset_x`, `offset_y`), not anchored to the trigger element's edges.
2. It schedules each tooltip with a single fixed `tooltip_show_delay(Duration)` — there is no built-in cross-element warmup or keyboard `focus_visible` trigger.

Tagrove's existing `src-gpui/crates/media_tagger_gpui/src/ui/tooltip.rs` already solves three subtle GPUI gaps that v3 **must preserve**:
- `TitleKeeper`: keeps live tooltip content in element state so dynamic text updates in place every frame.
- `TooltipPresses` (`PointerPresses` global): suppresses waiting and visible tooltips on any mouse press or held button until the pointer moves and rests again.
- `cx.intercept_keystrokes`: dismisses tooltips on any keystroke, including lone modifiers.
- **ADR 0053 E2E hooks:** `TOOLTIP_SELECTOR`, `tooltip_selector(&text)`, `hooks::tooltip_may_show`, `hooks::tooltip_drawn`, `hooks::tooltip_cancelled`.

### Shared Client Model (`media_tagger_client::controls::tooltip`)
1. **Structured content:** Introduce `TooltipContent { label: SharedString, hint: Option<SharedString>, shortcut: Option<SharedString>, mono_overflow: bool }` alongside existing `text_tooltip(...)` as a Tier 1 convenience wrapper.
2. **Visual tokens:** Extend `TooltipVisuals` with `background: roles.tooltip_bg`, `border: roles.tooltip_border`, `text: roles.tooltip_text`, `hint_text: roles.tooltip_text.with_alpha_percent(76)`, `kbd_bg`, `kbd_border`, `max_width: 260.0` (`320.0` when `mono_overflow`).
3. **Pure warmup state machine (`TooltipWarmup`):** Lives in `media_tagger_client` (zero GPUI deps, unit-tested with synthetic durations): tracks `cold_delay (450ms)`, `warm_delay (100ms)`, `cooldown (600ms)`, and `last_closed_at`, returning the exact `Duration` to wait for the next hover.

### Adapter Architecture Options (Recommended vs. Incremental)

| Capability | Option A — `TooltipHost` Overlay in `ui::layers` *(Recommended)* | Option B — Upgrade Existing `ui/tooltip.rs` *(Incremental Fallback)* |
| --- | --- | --- |
| 3-Tier Anatomy (label + hint + kbd) | Yes | Yes |
| Opaque `tooltip_bg` + `tooltip_border` + `shadows_beneath` | Yes | Yes |
| `450ms` cold → `100ms` warm handoff (`600ms` cooldown) | **Yes** (single global timer driven by `TooltipWarmup`) | No (fixed `450ms` per element) |
| Element-anchored placement (`top/bottom/left/right` + flip/clamp) | **Yes** (bounds recorded on prepaint → `deferred(anchored())`) | No (cursor-anchored `offset_x/y`) |
| `90ms` fade + `3px` slide (`0ms` reduced motion) | **Yes** (`with_animation`, zero `busy_for`) | Instant appear |
| Keyboard `focus_visible` (`200ms`) tooltips | **Yes** | No (pointer-only) |
| Preserves `TitleKeeper`, `TooltipPresses`, `intercept_keystrokes`, ADR 0053 hooks, `owns_pointer(true)` | Yes | Yes |

- **Recommendation:** Implement **Option A** during Phase 2 of the GPUI v3 epic: mount one zero-hitbox `TooltipHost` at the top of `ui::layers::root`, feed it hover/focus target bounds + `TitleKeeper` cell + `TooltipContent`, and drive its timer with `TooltipWarmup`. If an intermediate PR ships tokens before `TooltipHost`, **Option B** immediately delivers the 3-tier visuals and `450ms` delay with zero API churn for view callers.
- **Inventory Guard Test (`ui/tooltip.rs`):** When expanding tooltip coverage across views, update `TOOLTIP_SITES` / `ADDED_TOOLTIP_VIEWS` so `the_views_with_tooltips_are_the_ones_the_inventory_names` stays green.

---

## 8. HTML Prototype Smart Tooltip Engine (`shared.css` + `shared.js`)

All 4 v3 prototypes (`index.html`, `gallery.html`, `lightbox.html`, `settings.html`) share one zero-dependency smart tooltip engine mounted automatically by `TagroveV3`:

### Declarative HTML Attributes
```html
<!-- Tier 1: Action + Shortcut -->
<button class="icon-btn"
        data-tip="Fullscreen"
        data-tip-kbd="F"
        data-tip-pos="top"
        aria-label="Fullscreen">…</button>

<!-- Tier 2: Action + Behavior Hint + Shortcut -->
<input class="input"
       data-tip="Search by tags"
       data-tip-desc="Prefix - to exclude; use tags:0 for untagged"
       data-tip-kbd="Ctrl K"
       data-tip-pos="bottom" />

<!-- Tier 3: Truncated Mono Path Overflow -->
<div class="path-text"
     data-tip="/media/photos/2026/alpine-expedition"
     data-tip-mono="true"
     data-tip-pos="top">/media/photos/2026/alpine-expedition</div>
```

- **`data-tip`** *(required)*: Primary label (Tier 1/2) or overflow value (Tier 3). Empty string suppresses the tooltip.
- **`data-tip-desc`** *(optional)*: 1-line behavior hint (Tier 2).
- **`data-tip-kbd`** *(optional)*: Shortcut keycap badge (e.g., `Ctrl K`, `F`, `Esc`).
- **`data-tip-pos`** *(optional)*: Preferred side `bottom` (default), `top`, `left`, or `right`; auto-flips on viewport collision.
- **`data-tip-mono`** *(optional)*: `"true"` renders `data-tip` in `JetBrains Mono` up to `320px` wide (for paths/filenames).
- **Automatic legacy `title` upgrade:** On pointer hover or focus, any remaining native `title="..."` attribute is automatically migrated to `data-tip` and stripped from `title` so the browser's OS tooltip never appears or double-fires.
- **Disabled controls in HTML:** Native `<button disabled>` suppresses pointer events in browsers. To show a "why disabled" tooltip in HTML prototypes, either use `aria-disabled="true"` (styled identically to `:disabled` in `shared.css`) or place `data-tip` on an inline wrapper span. (In GPUI, `Button::disabled(true).tooltip(...)` works directly without wrappers.)
- **Live JS API:**
  - `TagroveV3.refreshTooltip(el)` — updates the currently visible tooltip's text/hint/kbd in place (e.g., slider drag readouts or toggle state flips).
  - `TagroveV3.showLiveTooltip(el, label, desc?)` — shows/updates a live Tier 3 readout immediately during active slider drag.
  - `TagroveV3.hideTooltip(instant = true)` — programmatically dismisses the active tooltip.
