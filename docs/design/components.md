# Component Specifications (Design System v3)

All components follow the **4px spacing grid**, the **Precision Studio radius ladder** (`4 / 6 / 8 / 12 / 9999px`), **zero `letter-spacing`** (pinned GPUI constraint), and **controlled state** semantics (`media_tagger_client::controls`).

> **GPUI Rendering Invariants (Apply to Every Component):**
> - **No `backdrop-filter: blur`:** Every floating surface (modals, popovers, menus, tooltips, Bulk Dock) uses opaque `bg-elevated` / `bg-surface` / `tooltip-bg` with crisp `1px` borders and elevation shadows.
> - **No outer shadows on translucent fills (`shadows_beneath`):** GPUI paints outer box-shadows beneath the full element box. Keep outer shadows strictly on opaque fills (`opacity: 1.0`).
> - **Universal `:focus-visible` rings:** Every focusable control renders a `2px` `accent` focus ring with `2px` outset on keyboard navigation only (ADR 0056; GPUI `ui::theme::focus_ring`).
> - **Zero Light/Dark preview cards:** Tags and controls preview **live in place** as you edit — never build duplicate Light/Dark theme preview panels or multi-size chip preview strips.

---

## 1. Buttons (`ui::button::Button`)

> **Rule:** Buttons are **rounded rectangles (`radius-sm: 6px`)**, NEVER full `9999px` pills. `radius-full` is reserved strictly for switches, status dots, slider thumbs, and circular tag icon discs.

### Sizes

| Size | Height | Padding X | Font | Icon Size | Gap | Radius |
| --- | --- | --- | --- | --- | --- | --- |
| `xs` | `24px` | `8px` | `label-xs` (`11px / 600`) | `12px` | `4px` | `4px` |
| `sm` | `28px` | `10px` | `label-sm` (`12px / 500`) | `14px` | `5px` | `6px` |
| `md` *(default)* | `32px` | `12px` | `label-md` (`13px / 500`) | `15px` | `6px` | `6px` |
| `lg` | `36px` | `16px` | `label-md` (`13px / 500`) | `16px` | `8px` | `6px` |

### Variants

| Variant | Rest Background | Border | Text | Hover | Active | Usage |
| --- | --- | --- | --- | --- | --- | --- |
| **Primary** | `accent` | `1px solid transparent` (+ `inset-shine`) | `on-accent` | `accent-hover` | `accent-hover` darkened | At most **one** per view/modal (`Search`, `Choose folder`, `+ New tag`, `Show in gallery`) |
| **Secondary** | `bg-elevated` | `1px solid border-default` | `text-primary` | `bg-hover`, `border-strong` | `bg-active` | Standard actions (`Rescan all`, `Cancel`, `Export`, `+ Add category`) |
| **Ghost** | `transparent` | `1px solid transparent` | `text-secondary` | `bg-hover`, `text-primary` | `bg-active` | Toolbar toggles, row actions (`Rescan`), `← Back`, icon buttons |
| **Ghost Active / Toggled** | `accent-subtle` | `1px solid accent-border` | `accent-text` *(or `favorite` w/ `favorite-border`)* | Stronger tint + border | — | Active toggles (`Favorites`, `Bulk actions`, `Inspector`) |
| **Danger Subtle (Row)** | `transparent` | `1px solid transparent` | `text-muted` | `danger-subtle`, `danger` text | `danger-subtle` | **List/row removals & Tag Editor footer** (`Remove`, `Delete tag`) — calm at rest, unmistakable on hover |
| **Danger Solid** | `danger-solid` | `1px solid transparent` (+ `inset-shine`) | `on-danger` | `danger-solid-hover` | `danger-solid-hover` darkened | **Confirmation popovers/modals & Danger Zone ONLY** (`Delete`, `Clear library`) |

- **Tactile Press Feedback:** HTML prototypes apply `transform: scale(0.985)` (`60ms ease-out`); GPUI uses active background darken + optional `1px` downward press nudge (GPUI does not scale layout quads).
- **Disabled Controls:** `opacity: 0.45`, `cursor: not-allowed`. When a disabled control has an explanatory tooltip (e.g., `"No custom icon set"`), GPUI `Button::disabled(true).tooltip(...)` works natively; HTML prototypes use `aria-disabled="true"` (styled identically to `:disabled`) so pointer events reach the tooltip engine.

### Icon Buttons & Window Controls
- **Standard Icon Button:** `28px × 28px` (`sm`, default) or `32px × 32px` (`md`), `radius-sm (6px)`, Ghost variant, `:focus-visible` ring, mandatory `aria-label` + tooltip.
- **Window Controls (`─`, `□`, `×`):** `28px × 28px`, `radius-sm (6px)`, `gap: 2px`, separated from app buttons (`Settings`) by a `16px × 1px` `border-default` vertical divider (`margin: 0 6px`). Close (`×`) hovers to `danger-solid` + `on-danger`.
- **Distinct Iconography Rule:** Never reuse the same glyph for unrelated actions:
  - Search clear: `×` (`X`), never a circular refresh arrow.
  - Lightbox reset zoom: `1:1` / frame-reset glyph (`Maximize2` / `Scan`).
  - Generate UUID: sparkles / dice / hash-plus glyph (`Sparkles` / `Dices`), never a refresh/undo arrow.

---

## 2. Text Inputs & Tokenized Search Bar (`ui::text_input::TextInput`)

### Standard Text Field
- **Height:** `32px` (`md`, default) or `30px` (`sm`, compact dialog fields).
- **Radius:** `6px` (`radius-sm`).
- **Surface:** `bg-input` (subtly recessed in Light themes, deep neutral in Dark), `1px solid border-default`.
- **Hover:** `border-strong`.
- **Focus:** `border-color: accent`, lifts to `bg-elevated` in Light mode, outer ring `0 0 0 2px accent-subtle` (GPUI: `ui::theme::focus_ring`).
- **Validation Error (`is-invalid`):** `border-color: danger`, outer ring `0 0 0 2px danger-subtle`, 1-line inline error message (`11.5px`, `danger`) directly below.

### Gallery Tokenized Search Bar
- **Height:** `30px` (single row, horizontally scrolling chips if overflowing).
- **Width:** Flexible centered track (`min 320px`, `max 560px`).
- **Anatomy (left → right):**
  1. Leading `Search` icon (`14px`, `text-muted`, `margin-left: 10px`).
  2. Active query `TagChip` tokens (`sz-search`, height `20px`).
  3. Inline text input (`Search tags…`).
  4. Shortcut keycap `Ctrl K` (`.kbd`, hides while focused or non-empty).
  5. Clear (`×`) ghost icon button (`22px × 22px`, visible only when non-empty).
  6. Adjacent `sm` Primary `Search` button (`height: 30px`, `radius-sm: 6px`).
- **Discoverability without clutter:** Syntax hints (`-tag` exclude · `tags:0` untagged · `g:` group) live inside the quiet footer strip of the focused Autocomplete Popover and in the search bar's Tier 2 tooltip — never permanently stamped under the header.

---

## 3. Tag Chips (`ui::tag_chip::TagChip`)

One unified component across all views (no separate `.rich-tag-chip` fork). Four canonical size classes:

| Class | CSS Class | Height | Radius | Padding X | Font | Circular Icon Slot | Usage |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Search** | `.sz-search` | `20px` | `4px` | `6px` | `label-xs` (`11px`) | `12px` disc | Gallery tokenized search bar |
| **Editor** | `.sz-editor` | `24px` | `5px` | `8px` | `label-sm` (`12px`) | `14px` disc | Lightbox & Bulk Dock tag editors, Meta-tag chips |
| **List** | `.sz-list` | `27px` | `6px` | `9px` | `label-sm` (`12px`) | `16px` disc | Tag List modal, Settings Tags table, **Tag Editor live header chip** |
| **Row** | `.sz-row` | `32px` | `6px` | `10px` | `label-md` (`13px`) | `18px` disc | Search autocomplete rows & large pickers |

- **Default (uncolored) tag:** `bg-elevated`, `1px solid border-default`, `text-primary`.
- **Negated search token (`-blur`):** `danger-subtle` fill, `1px solid danger-border`, `danger` text.
- **Custom RGBA Background & Text Colours (Tags v2):** Independently supports full `#RRGGBBAA` background and text colour (inheriting category colours if unset, else theme default). Preserves a subtle `1px` edge (`rgba(255,255,255,0.16)` in Dark / `rgba(0,0,0,0.12)` in Light) so custom chips never bleed into matching surfaces.
- **Circular Photo Icon Slot (`.tag-icon-slot`):** Fixed-width square circular disc (`12 / 14 / 16 / 18px`) inside the chip's left edge (`border-radius: 9999px`, `overflow: hidden`, subtle `1px` inner border). Always reserves its slot width so async icon decoding never shifts chip packing; displays a neutral translucent disc placeholder while decoding (`TagChipIcon::Placeholder`).
- **Live Inline Preview Rule:** In the Tag Editor header, a single `.tag-chip.sz-list` updates its label, background/text RGBA, category inheritance, and circular icon **in place at 60fps** (`0ms` while dragging sliders, `80ms ease-out` settle on discrete preset swatch clicks). Never render separate Light/Dark preview cards.
- **Dismiss (`×`):** `14px × 14px` hit target inside right edge (`opacity: 0.6 → 1.0` on hover, subtle hover backing).

---

## 4. Disclosure / Collapsible Section (`[data-disclosure]`)

Used for progressive disclosure in the **Tag Editor (`Basic → Advanced`)**, **Settings → Tags (category color drawer)**, **Settings → About (`License` & `Privacy notice`)**, and **Lightbox (`Information` accordion)**.

```text
┌───────────────────────────────────────────────────────────┐
│  ▸  Advanced                       2 meta-tags · Custom   │  ← 34px trigger
└───────────────────────────────────────────────────────────┘
```

- **Trigger (`.disclosure-trigger`):** Full-width interactive button, `height: 34px`, `padding: 0 10px`, `radius-sm (6px)`, `bg-sidebar` (or transparent hairline row in Lightbox Info), `border: 1px solid border-subtle`, hover `bg-hover` + `border-default`, crisp `:focus-visible` ring.
  - **Left:** `14px` chevron (`▸`) rotating `0deg → 90deg` (`110ms ease-out`) + title in `label-sm` (`12px / 600`).
  - **Right (optional summary badge, `.disclosure-summary`):** `mono-sm` (`11px`) concise summary of active hidden settings when collapsed (e.g., `2 meta-tags · Custom text` in `accent-text`, or muted `RGBA · Meta-tags` when default). Keeps power features discoverable without visual noise.
- **Panel Reveal (`.disclosure-panel`):**
  - **HTML Prototypes:** Smooth `grid-template-rows: 0fr → 1fr` + inner `opacity: 0 → 1` (`150ms ease-out` expand, `110ms ease-in` collapse; `0ms` under reduced motion).
  - **GPUI Implementation:** GPUI lacks CSS grid `0fr → 1fr` interpolation. Render the child block conditionally when expanded and animate `opacity: 0 → 1` + `translateY(-4px → 0)`, clipping the wrapper to `measured height × opacity` so the content below follows the reveal, via `with_animation(150ms, ease_out)` (or `0ms` under `cx.reduce_motion()`), registering `control::hooks::busy_for(Busy::UiTransition, 150ms)` on toggle so E2E waits for layout settle.

---

## 5. Compact Color Swatch Rail & Precision RGBA Picker (`ui::color_picker::ColorPicker`)

Designed specifically for the simplified two-tier Tag Editor and Category color drawer — **zero preview cards**.

### Tier 1 — Quick Swatch Rail (Tag Editor Basic Mode)
- **Header Row:** `Color` label (`label-sm`) on left + quiet Ghost `xs` `Reset` button (`Default (theme)`, disabled/muted when already default) on right.
- **Preset Grid (`.swatch-grid`):** All **16 curated GPUI `PRESETS`** (`media_tagger_client::controls::color_picker::PRESETS`) arranged in **2 tight rows of 8** (`height: 22px`, `radius-xs: 4px`, `gap: 5px`).
- **Active Swatch:** Crisp `2px` `accent` outer ring + `1px` contrasting inner hairline (`bg-surface`). Clicking a preset sets the tag's **Background** color and keeps readable contrast automatically (`Text colour` remains `Default (theme)` unless customized in Advanced).

### Tier 2 — Precision RGBA Studio (Inside `Advanced` Disclosure)
Maps 1-to-1 onto `media_tagger_gpui::src::ui::color_picker::ColorPicker` (`show_default(false)`):
- **Slot Switcher Row:** `.segmented` (`Background | Text colour`, each segment displaying a live `8px` color dot matching `SegmentedOption::dot`) + right-aligned `Default (theme)` `Secondary xs` button.
- **2D Saturation / Brightness Field:** Full width × `112px` height (compact, down from `128px`), `radius-sm (6px)`, `1px solid border-default`, `14px` high-contrast circular reticle (`2px solid #FFFFFF` + dark outer ring). GPUI renders pure hue under two 2-stop linear gradients.
- **Hue & Opacity Sliders:** `10px` track height, `radius-full`, `14px` white thumb with dark border. Alpha track paints clear → opaque gradient over `checkerboard` (`ui/checkerboard.rs`).
- **Hex Row:** `28px × 30px` checkerboard color swatch well + `#RRGGBBAA` `JetBrains Mono` input (`height: 30px`) with inline invalid-hex validation state (`is-invalid`).

---

## 6. Segmented Control (`ui::segmented::SegmentedControl`)

- **Shell (`.segmented`):** `height: 28px`, `padding: 2px`, `radius-md (8px)`, `bg-input`, `1px solid border-subtle`.
- **Items (`.segmented-btn`):** `height: 22px`, `padding: 0 10px`, `radius-sm (6px)`, `label-sm` (`12px / 500`), optional `8px` leading color dot (`.seg-dot`, filled or empty ring for `Default`).
- **Active Indicator (`.segmented-indicator`):** Opaque `bg-elevated` pill with `1px solid border-default` and `shadow-sm`, active text `text-primary` (`weight: 600`). Glides smoothly across tabs (`110ms ease-out`, `0ms` reduced motion; re-timing GPUI's existing `Highlight::Sliding` from `220ms` → `110ms`).
- **Keyboard:** Single tab stop on the active segment; `←` / `→` arrows wrap focus and switch active segment (`UiSegmented` key context).

---

## 7. Switch (`ui::switch::Switch`)

- **Track (`.switch`):** `34px × 18px`, `radius-full (9999px)`.
  - Off: `bg-active`, `1px solid border-default` (hovers to `border-strong`).
  - On: `accent`, `1px solid transparent` (hovers to `accent-hover`).
- **Thumb:** `14px × 14px`, `radius-full`, `#FFFFFF` with `shadow-sm`.
- **Travel:** `1px` inset left (`Off`) → `17px` (`On`), `110ms ease-out` (no overshoot). Subtle tactile thumb widening (`14px → 16px`) on active pointer press in HTML prototypes.
- **Keyboard & Focus:** Tab stop, `Space` / `Enter` toggles, crisp `2px` `:focus-visible` ring.

---

## 8. Slider (`ui::slider::Slider`)

- **Track (`.slider`):** `4px` height, `radius-full`, `bg-active` base with filled **`accent` progress range** from `0%` to current value (`--slider-pct` in CSS; painted fill bar in GPUI).
- **Thumb:** `12px × 12px` (`14px` on hover/drag), `radius-full`, `bg-surface` (Light) / `#F4F5F8` (Dark), `2px solid accent`, `shadow-sm`, `:focus-visible` ring.
- **Gallery Tile Size Slider:** Compact `88px` width beside a `14px` grid density icon (`text-muted`); triggers live Tier 3 tooltip readout (`Tile size · 180 px`) while hovering or dragging.

---

## 9. Grouped Settings Cards & Operation Progress

### Grouped Hairline List (`.group-card` + `.group-row`)
- **Container:** `bg-surface`, `1px solid border-subtle`, `radius-md (8px)`. Danger variant uses `border-color: danger-border` + subtle `danger-subtle` header tint.
- **Rows:** Separated by `1px solid border-subtle` horizontal hairlines (never nested floating boxes!). `padding: 12px 16px`, `min-height: 52px`.
- **GPUI Corner Clipping Rule:** Because GPUI's `overflow_hidden` clips to a rectangle, interactive rows apply `rounded_t(RADII.md)` on the first row and `rounded_b(RADII.md)` on the last row so row hover highlights never poke out past rounded card corners.

### Operation Progress Bar (`.progress-bar`)
Used in Settings (`Scan settings`, `Duplicate manager`, `Import / Export`, `Danger zone`) when a background operation is running:
- **Track:** `4px` height, `radius-full`, `bg-active`, `overflow: hidden`.
- **Fill:** `accent` (`success` when complete, `danger-solid` on failure), transitions smoothly (`110ms ease-out`) on determinate updates; subtle linear sweep when indeterminate (paused under reduced motion).
- **Inline Status Row:** `12px` spinner + 1-line status message + right-aligned mono counter (`142 / 380`) + optional Ghost-Danger `Stop` button.

---

## 10. Popovers, Menus, Confirmation Popovers & Modals (`ui::layers`)

All overlays register with `ui::layers` (`Escape` dismisses only the top layer; modals trap `Tab` and restore focus on close; `Busy::ModalFade` / `Busy::UiTransition` signals E2E settle).

- **Popovers (`.popover` — Autocomplete, Speed Menu):** Opaque `bg-elevated`, `1px solid border-default`, `radius-md (8px)`, `shadow-md`, `padding: 6px`. Enter: `130ms ease-out` opacity + `4px` vertical settle; Exit: `90ms ease-in` (`ModalMotion::POPOVER`).
- **Menus (`.menu` + `.menu-item`):** Compact vertical list (`min-width: 140px`, `padding: 4px`). Each `.menu-item` is `height: 28px`, `padding: 0 8px`, `radius-xs (4px)`, `label-sm`, hover `bg-hover`, active/selected shows leading `accent-text` check + right-aligned `.kbd` shortcut if any. `.menu-divider` is `1px solid border-subtle` with `margin: 4px 0`.
- **Anchored Confirmation Popover (`.confirm-popover`):** Used for **Lightbox Delete** (`280px`, includes auto-focused typed `"Yes"` input + disabled-until-matched Solid Danger `Delete` button) and **Tag Editor Delete** (`260px`, shows live media count + `"Files on disk are never deleted"`). Anchored directly above the danger trigger (`8px` gap), opaque `bg-elevated`, `1px solid border-default`, `radius-md (8px)`, `shadow-lg`, `padding: 12px 14px` — zero rotated `::after` carets (GPUI-clean).
- **Modals / Dialogs (`.modal-backdrop` + `.modal-dialog`):** Centered over `scrim`, opaque `bg-surface`, `1px solid border-default`, `radius-lg (12px)`, `shadow-lg`. Enter: `150ms ease-out` (`+6px → 0` + opacity); Exit: `110ms ease-in`.
  - Header: `padding: 14px 18px`, `border-bottom: 1px solid border-subtle`, `section-title` (`15px / 600`) + close `×` icon button.
  - Body: `padding: 18px`.
  - Footer: `padding: 12px 18px`, `border-top: 1px solid border-subtle`, `bg-sidebar`, right-aligned `Secondary` + `Primary`/`Danger Solid` CTA (optional left-aligned `Danger Subtle` trigger in Tag Editor).

---

## 11. Tooltips (Summary)

Full architecture, warmup state machine, writing budgets, GPUI contract, and app-wide coverage matrix live in [`tooltips.md`](tooltips.md).

- **Silent at rest:** Zero visible `?` badges or redundant prose; native `title="..."` attributes are banned.
- **3 compact tiers:** Action + optional `.kbd` (`max 260px`), Action + 1-line behavior hint + optional `.kbd` (`max 260px`), or live dynamic / mono overflow (`max 320px`).
- **Warmup timing:** `450ms` cold delay → `100ms` warm handoff (`600ms` cooldown) → `90ms ease-out` enter (`+3px` slide) / `70ms ease-in` leave / `0ms` instant dismiss on `pointerdown`, `wheel`, `keydown`, or `blur`; `200ms` on keyboard `:focus-visible`.

---

## 12. Status Badges, Alerts, Toasts, Empty States & Scrollbars

- **Status Badges (`.status-badge` — `ffmpeg`, `ffprobe`, usage counts):** `height: 22px`, `padding: 0 8px`, `radius-xs (4px)`, `mono-sm (11px)`, `bg-elevated`, `1px solid border-subtle`, `text-secondary`, optional `6px` semantic dot (`success` / `warning` / `danger`) or `12px` leading icon.
- **Inline Alerts (`.alert` — `ui::alert::Alert`):** Opaque `bg-elevated`, `1px solid border-default`, `3px` left semantic accent bar (`accent` / `success` / `warning` / `danger`), `radius-md (8px)`, `padding: 10px 14px`, optional bold title + body message + inline `Secondary xs` action (e.g., `Retry`).
- **Toasts (`.toast`):** Floating bottom-right stack (`max 3` visible, `gap: 8px`), opaque `bg-elevated`, `1px solid border-default`, `3px` left semantic bar (`info` / `success` / `warning` / `danger`), `14px` semantic icon, `12px / 500` message, `shadow-md`. Enter `140ms ease-out` (`+8px → 0`), auto-dismiss `2600ms`, exit `100ms ease-in`.
- **Empty States (`.empty-state`):** Centered vertical stack (`max-width: 340px`, `padding: 48px 24px`), `44px × 44px` icon well (`bg-elevated`, `1px solid border-subtle`, `radius-md`, `20px` icon in `text-secondary`), `section-title` (`15px / 600`), 1-line `body-sm` guidance (`text-secondary`), and **one** clear CTA (`Add first folder` or `Clear filters`).
- **Overlay Scrollbar:** `8px` hit track with `4px` (`6px` on hover) rounded thumb (`text-secondary` at `40%` → `64%` on hover or drag; the border is `bg-canvas` at `20%` in Dark, `bg-elevated` at `40%` in Light), fades gently when idle without shifting layout width.
