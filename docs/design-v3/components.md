# Component Specifications (Design System v3)

All components follow the **4px spacing grid**, the **Precision Studio radius ladder** (`4 / 6 / 8 / 12 / 9999px`), and **controlled state** semantics (`media_tagger_client::controls`).

---

## 1. Buttons

> **Rule:** Buttons are **rounded rectangles (`radius-sm: 6px`)**, NEVER full `9999px` pills. Only circular utility icon triggers (like Lightbox stage nav arrows) may use `radius-full`.

### Sizes

| Size | Height | Padding X | Font | Icon Size | Gap | Radius |
| --- | --- | --- | --- | --- | --- | --- |
| `xs` | `24px` | `8px` | `label-xs` (11px/600) | `12px` | `4px` | `4px` |
| `sm` | `28px` | `10px` | `label-sm` (12px/500) | `14px` | `6px` | `6px` |
| `md` (default) | `32px` | `12px` | `label-md` (13px/500) | `15px` | `6px` | `6px` |
| `lg` | `36px` | `16px` | `label-md` (13px/500) | `16px` | `8px` | `6px` |

### Variants

| Variant | Background (Rest) | Border | Text | Hover | Active | Usage |
| --- | --- | --- | --- | --- | --- | --- |
| **Primary** | `accent` | `1px solid transparent` (+ subtle top inner shine in Dark) | `on-accent` | `accent-hover` | `accent-hover` (92% brightness) | At most **one** per view/modal (`Search`, `Choose folder`, `Save tag`) |
| **Secondary** | `bg-elevated` | `1px solid border-default` | `text-primary` | `bg-hover`, `border-strong` | `bg-active` | Standard tool/settings actions (`Rescan all`, `Cancel`, `Export`) |
| **Ghost** | `transparent` | `none` | `text-secondary` | `bg-hover`, `text-primary` | `bg-active` | Toolbar toggles, row secondary actions (`Rescan`), `← Back`, icon buttons |
| **Ghost Active / Toggled** | `accent-subtle` | `1px solid accent-border` | `accent` (or `favorite` for Favorites) | `accent-subtle` + stronger border | — | Active toggles (`Favorites only`, `Bulk actions`, `Inspector`) |
| **Danger Subtle (Row)** | `transparent` | `none` | `text-secondary` (or `text-muted`) | `danger-subtle`, `danger` text | `danger-subtle` | **List/row removals** (`Remove` scan path, `Delete` icon in table) — calm at rest, unmistakable on hover |
| **Danger Solid** | `danger` | `1px solid transparent` | `on-danger` | `danger-hover` | `danger-hover` | **Confirmation modals & Danger Zone only** (`Delete 12 items`, `Clear library`) |

### Icon Buttons & Window Controls
- **Standard Icon Button:** `28px × 28px` (`sm`) or `32px × 32px` (`md`), `radius-sm (6px)`, Ghost variant.
- **Window Controls (`-`, `□`, `×`):** `28px × 28px` (`radius-sm: 6px`), `gap: 2px`, separated from app buttons (`Settings`) by a `16px` tall `1px` `border-default` vertical divider with `8px` margin on each side. Close (`×`) hovers to `danger` bg + `on-danger` icon.

---

## 2. Text Inputs & Tokenized Search Bar

### Standard Text Field
- **Height:** `32px` (`md`) or `36px` (`lg`).
- **Radius:** `6px` (`radius-sm`).
- **Surface:** `bg-input`, `1px solid border-default`.
- **Hover:** `border-strong`.
- **Focus:** `border-color: accent`, outer ring `0 0 0 2px accent-subtle` (GPUI: `ui::theme::focus_ring` with `accent`).
- **Typography:** `body-md` (`13px / 400`), placeholder in `text-muted`.

### Gallery Tokenized Search Bar
- **Height:** `32px` (expands smoothly if chips wrap, max 2 rows before horizontal scroll).
- **Width:** Flexible centered track (`min 320px`, `max 560px`).
- **Anatomy (left → right):**
  1. Leading `Search` icon (`14px`, `text-muted`, `margin-left: 10px`)
  2. Active query `TagChip` tokens (`size: Search`, height `20px`)
  3. Inline text input (`Tags: landscape portrait -blur`)
  4. Keyboard shortcut hint `Ctrl K` (`mono-sm`, `height: 20px`, `padding: 0 5px`, `radius: 4px`, `bg-surface`, `border: 1px solid border-subtle`, `text-muted`) — hides when focused or non-empty
  5. Clear button (`×`, `20px × 20px` ghost) when non-empty
  6. Compact integrated Refresh / Submit icon button or adjacent `sm` Primary `Search` button (`height: 32px`, `radius-sm: 6px`).

---

## 3. Tag Chips (`ui::tag_chip::TagChip`)

Preserves all 4 size classes from `media_tagger_client::controls::TagChipSize`, refined to crisp Precision Studio radii (not chunky bubbles):

| Class | Height | Radius | Padding X | Font | Icon Slot | Usage |
| --- | --- | --- | --- | --- | --- | --- |
| **Search** | `20px` | `4px` | `6px` | `label-xs` (11px) | `12px` disc | Inside Gallery Search field |
| **Editor** | `24px` | `5px` | `8px` | `label-sm` (12px) | `14px` disc | Lightbox & Bulk Dock tag editors |
| **List** | `26px` | `6px` | `8px` | `label-sm` (12px) | `16px` disc | Tag List popover / picker grid |
| **Row** | `34px` | `6px` | `10px` | `label-md` (13px) | `18px` disc | Settings → Tags table & search autocomplete rows |

- **Default (uncolored) tag:** `bg-elevated`, `1px solid border-default`, `text-primary`.
- **Negated search tag (`-dog`):** `danger-subtle` fill, `1px solid danger-border`, `danger` text.
- **Custom RGBA Text & Background colours (Tags v2):** A tag can independently customize **both** its full `Background` colour (`#RRGGBBAA`) and its `Text colour` (`#RRGGBBAA`), or leave either at `Default (theme)`. When custom colours are set, `tag_chip_colors` paints the tag's full RGBA background and custom text colour cleanly while preserving a subtle `1px` edge (`rgba(255,255,255,0.16)` in Dark / `rgba(0,0,0,0.12)` in Light).
- **Circular Photo/Image Icon (Tags v2):** A tag may carry a cropped center-square PNG/JPEG/WebP/GIF icon (`13px` / `16px` / `18px` circular disc inside the chip's left edge, reserved with a fixed-width slot so decoding never shifts chip packing).
- **Dismiss (`×`):** `14px × 14px` hover target inside right edge (`opacity: 0.65 → 1.0` on hover).

---

## 4. Segmented Control (`All | Images | GIF | Video`)

- **Shell:** Height `28px`, `padding: 2px`, `radius-md (8px)`, `bg-input`, `1px solid border-subtle`.
- **Items:** Height `24px`, `padding: 0 10px`, `radius-sm (6px)`, `label-sm (12px / 500)`.
- **Active indicator:** Floating `bg-elevated` pill with `1px solid border-default` and `shadow-sm`, text `text-primary` (`weight: 600`). Glides smoothly across tabs (`110ms ease-out`).
- **Inactive items:** `text-secondary` → `text-primary` on hover (`80ms`).

---

## 5. Switch (Toggle)

- **Track:** `34px × 18px`, `radius-full (9999px)`.
  - Off: `bg-active`, `1px solid border-default`.
  - On: `accent`, `1px solid transparent`.
- **Thumb:** `14px × 14px`, `radius-full`, `#FFFFFF` with subtle `shadow-sm`.
- **Travel:** `2px` inset left (`Off`) → `18px` (`On`), `110ms ease-out`.

---

## 6. Slider (Tile Size, Video Scrubber, Color Picker)

- **Track:** `4px` height, `radius-full`, `bg-active`; filled range in `accent`.
- **Thumb:** `12px × 12px` (`14px` on hover/drag), `radius-full`, `bg-surface` (Light) or `#F4F5F8` (Dark), `2px solid accent`, `shadow-sm`.
- **Gallery Tile Size slider:** Compact `96px` track width beside a subtle grid icon (`14px`, `text-muted`), showing current pixel size in tooltip on drag.

---

## 7. Settings Rows & Cards (Grouped List Pattern)

Instead of wrapping every setting in thick standalone boxes floating in empty space:
- **Section Group:** Clean section label (`label-xs`, uppercase/muted or `section-title` 15px) + single grouped container (`bg-surface`, `1px solid border-subtle`, `radius-md: 8px`, `overflow: hidden`).
- **Rows inside Group:** Separated by `1px solid border-subtle` horizontal hairlines (NOT nested boxes with gaps!). Padding `12px 16px`, minimum height `52px`.
- **Helper descriptions:** Placed directly under the label or section title in `body-sm` (`text-secondary`) — never orphaned at the bottom of a card below unrelated buttons.

---

## 8. Modals, Popovers, Tooltips & Alerts

- **Popovers (Search autocomplete, Tag List, dropdowns):** `bg-elevated`, `1px solid border-default`, `radius-md (8px)`, `shadow-md`, `padding: 6px`. Enter: `130ms` opacity + `translateY(-4px → 0)`.
- **Modals / Dialogs:** Centered over `scrim`, `bg-surface`, `1px solid border-default`, `radius-lg (12px)`, `shadow-lg`.
  - Header: `padding: 16px 20px`, `border-bottom: 1px solid border-subtle`, `section-title` + close `×` ghost button.
  - Body: `padding: 20px`.
  - Footer: `padding: 12px 20px`, `border-top: 1px solid border-subtle`, `bg-sidebar`, right-aligned `Cancel` (Secondary) + Primary/Danger Solid CTA.
- **Tooltips:** `tooltip-bg`, `tooltip-text`, `body-sm (12px)`, `padding: 5px 8px`, `radius-sm (6px)`, `shadow-md`, optional right-aligned `kbd` hint.
- **Status Badges (e.g., `ffmpeg: available`):** `height: 22px`, `padding: 0 8px`, `radius-xs (4px)`, `mono-sm (11px)`, `bg-elevated`, `1px solid border-subtle`, `6px` circular status dot (`success` / `warning` / `danger`).
- **Overlay Scrollbar:** `6px` thumb (`8px` on hover), `radius-xs (4px)`, `rgba(140, 148, 164, 0.35)` → `0.6` on hover, fades gently when idle.
- **Alerts / Toasts:** `bg-elevated`, `1px solid border-default`, `3px` left semantic accent bar (`success` / `warning` / `danger` / `accent`), `radius-md (8px)`, `shadow-md`, `padding: 10px 14px`.
