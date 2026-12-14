# GPUI Implementation Handoff Guide (Design System v3.1)

This document bridges **Design System v3.1** (`docs/design/`) directly to Tagrove's Rust workspace (`src-gpui/`). Every contract below was verified against the live codebase (`media_tagger_client` + `media_tagger_gpui`) and implemented under [ADR 0085](../adr/0085-design-v3-precision-studio-tokens-inter-and-motion.md) and [ADR 0086](../adr/0086-docked-header-split-settings-and-lightbox-popover.md).

---

## 1. Architecture & Test Invariants (Must Preserve)

1. **Crate dependency direction:** `media_tagger_gpui` → `media_tagger_client` → `media_tagger_core` (enforced by `architecture_boundaries`). Pure tokens, color roles, layout metrics, tooltip warmup state machine, disclosure/modal timelines, and control visuals belong in `media_tagger_client`; GPUI drawing, `with_animation`, and `UiLayers` glue belong in `media_tagger_gpui`.
2. **Canonical YAML test lockstep:** `src-gpui/crates/media_tagger_client/src/theme/design_yaml_tests.rs` embeds `docs/design/tokens.yaml` directly and asserts parity with `media_tagger_client::theme::tokens` (including `#RRGGBBAA` alpha colors, structured `shadows.{sm,md,lg}` lists, `tag-chip-heights`, `radii`, `typography`, and `motion.{durations,delays,easings}`):
   - Always update `docs/design/tokens.yaml` and `media_tagger_client/src/theme/{mod,tokens}.rs` in the **same commit**.
   - Architectural visual-system changes require a new ADR (superseding [ADR 0085](../adr/0085-design-v3-precision-studio-tokens-inter-and-motion.md) or [ADR 0086](../adr/0086-docked-header-split-settings-and-lightbox-popover.md)) indexed in `docs/adr/README.md`.
3. **Zero personal data:** Never embed real user paths, personal media, or local DB data in tests, snapshots, or docs. Keep `cargo xtask privacy:check && cargo xtask test:privacy` passing.
4. **Lockfile & static font instances:** Always pass `--locked` to Cargo. Replacing `PlusJakartaSans` + `Sora` with `Inter` updates `src-gpui/crates/media_tagger_gpui/assets/fonts/`, `assets/fonts/instances.json`, `scripts/gpui-font-instances.py`, and `src-gpui/crates/media_tagger_gpui/src/ui/fonts.rs` via `cargo xtask gpui:fonts`.

---

## 2. Token Mapping: `tokens.yaml` → `media_tagger_client::theme`

Replace the v2 Material-3 role table (`surface_container_lowest..highest`, `on_primary_container`, etc.) with the clean Precision Studio `ColorRoles` struct (all 8 themes WCAG AA/AAA verified; default remains `Palette::Indigo` + `ThemeName::Dark`):

| v3.1 YAML Token | Recommended `ColorRoles` Field | Former v2 Role Replaced |
| --- | --- | --- |
| `bg-canvas` | `bg_canvas` | `background`, `surface` |
| `bg-sidebar` | `bg_sidebar` | `surface_container_low` |
| `bg-input` | `bg_input` | `surface_container_lowest` (now recessed in Light too!) |
| `bg-surface` | `bg_surface` | `surface_container` |
| `bg-elevated` | `bg_elevated` | `surface_container_high` |
| `bg-hover` | `bg_hover` | `surface_container_highest` |
| `bg-active` | `bg_active` | `surface_variant` |
| `border-subtle` / `border-default` / `border-strong` | `border_subtle` / `border_default` / `border_strong` | `outline_variant`, `outline` |
| `text-primary` / `text-secondary` / `text-muted` | `text_primary` / `text_secondary` / `text_muted` | `on_surface`, `on_surface_variant`, `outline` |
| `accent` / `accent-hover` / `accent-text` | `accent` / `accent_hover` / `accent_text` | `primary`, `primary_container` (`accent_text` separates high-contrast dark ink from solid CTA fill) |
| `accent-subtle` / `accent-border` / `on-accent` | `accent_subtle` / `accent_border` / `on_accent` | derived `with_alpha_percent`, `on_primary` |
| `favorite` / `favorite-subtle` / `favorite-border` | `favorite` / `favorite_subtle` / `favorite_border` | `secondary`, `accent` (explicit border removes CSS `color-mix`) |
| `success` / `success-subtle` · `warning` / `warning-subtle` | `success*`, `warning*` | `success`, `warning` |
| `danger` | `danger` | `error` (readable text/icon ink ONLY — never solid CTA background in Dark!) |
| `danger-solid` / `danger-solid-hover` / `on-danger` | `danger_solid` / `danger_solid_hover` / `on_danger` | `error` / `error_container` / `on_error` (always `≥ 4.5:1`) |
| `danger-subtle` / `danger-border` | `danger_subtle` / `danger_border` | `error_container` |
| `scrim` | `scrim` | `scrim` |
| `tooltip-bg` / `tooltip-border` / `tooltip-text` | `tooltip_bg` / `tooltip_border` / `tooltip_text` | `inverse_surface`, `inverse_on_surface` (always opaque!) |
| `inset-shine` | `inset_shine` | new (`1px` top inset highlight on primary / danger-solid CTAs) |
| `stage-bg` / `stage-control-{bg,hover,border,text}` | `stage_*` | hardcoded Lightbox darkroom colors (now theme-aware & opaque) |
| `stage-video-scrim` / `stage-video-text` | `stage_video_scrim` / `stage_video_text` | Lightbox dark-gradient video playback bar (always dark-palette) |

### Radii, Motion & Preferences (`media_tagger_client/src/theme/tokens.rs`)
- **`RADII`:** `{ xs: 4.0, sm: 6.0, md: 8.0, lg: 12.0, full: 9999.0 }`.
- **`TagChipSize` heights:** `Search = 20.0`, `Editor = 24.0`, `List = 27.0` (also Tag Editor pinned header), `Row = 32.0`.
- **`MOTION`:**
  - Durations: `press: 60ms`, `micro: 80ms`, `tooltip_enter: 90ms`, `tooltip_exit: 70ms`, `lightbox_enter: 90ms`, `lightbox_exit: 70ms`, `snappy: 110ms`, `popover_enter: 130ms`, `toast_enter: 140ms`, `panel: 150ms`, `disclosure_enter: 150ms`, `disclosure_exit: 110ms`, `idle_reveal: 120ms`, `idle_fade: 180ms`.
  - Delays: `tooltip_cold: 450ms`, `tooltip_warm: 100ms`, `tooltip_cooldown: 600ms`, `tooltip_focus: 200ms`, `lightbox_idle: 3000ms`, `long_press_preview: 500ms`.
  - Curves: `ease_out = CubicBezier { x1: 0.16, y1: 1.0, x2: 0.3, y2: 1.0 }`, `ease_in = CubicBezier { x1: 0.4, y1: 0.0, x2: 1.0, y2: 1.0 }`.
- **Reduced Motion Preference:** GPUI already exposes OS preference via **`cx.reduce_motion()`** (`ui/modal.rs:88`, `views/lightbox.rs:947`). Add an optional user override `MotionPreference { System, Reduce, Full }` (default `System`) to `FilePrefsStore` (`ui-preferences.json`) and `AppRuntime`, resolving `effective_reduce_motion = match pref { System => cx.reduce_motion(), Reduce => true, Full => false }`.

---

## 3. Font Migration Contract (`ui/fonts.rs`)

Verify `src-gpui/crates/media_tagger_gpui/src/ui/fonts.rs` invariants before swapping fonts:
- Pinned GPUI draws a variable TTF at its default instance (`VARIABLE_WEIGHT = 400.0`) and selects higher weights by matching `OS/2` weight across static instances cut by `scripts/gpui-font-instances.py` and indexed in `assets/fonts/instances.json`.
- **v3.1 trims bundled fonts from 9 files → 7 files:**
  - `VARIABLE_FACES` (400): `Inter.ttf`, `JetBrainsMono.ttf` (retire `PlusJakartaSans.ttf` and `Sora.ttf`).
  - `STATIC_FACES`: `Inter-500.ttf`, `Inter-600.ttf`, `Inter-700.ttf`, `JetBrainsMono-500.ttf`, `JetBrainsMono-600.ttf`.
- Update `fonts::SANS = "Inter"`, alias or retire `fonts::DISPLAY = SANS` (removing `Sora`), and keep all `ui/fonts.rs` unit tests (`the_variable_fonts_are_the_faces_of_weight_400`, `each_static_face_says_the_family_and_the_weight_it_is_registered_for`, `the_registered_faces_are_the_instances_of_the_generator`) green.

---

## 4. Universal Tooltip Architecture in GPUI (`ui/tooltip.rs` & `tooltips.md`)

Be explicit about how pinned GPUI's native `.tooltip()` behaves vs v3.1's `tooltips.md` spec:
- **Native GPUI `.tooltip()` constraint:** Pinned GPUI's built-in `.tooltip()` always anchors at the **pointer coordinate** (offset by `offset_x/y`) and accepts a single static `Duration` via `.tooltip_show_delay(...)`. It does **not** natively anchor to element bounding boxes or run a cross-element warmup state machine.
- **Two clean GPUI implementation paths (pick Path A for full v3.1 craft; Path B if shipping incrementally):**
  - **Path A — Lightweight `TooltipHost` Layer (Recommended):** Store a single global `TooltipState` (warmup state machine in `media_tagger_client::controls::tooltip`: `Cold → Waiting(450ms) → Shown → Cooldown(600ms) → WarmWaiting(100ms)`) + `TooltipContent { label, hint: Option<String>, shortcut: Option<String> }` + element `Bounds<Pixels>` recorded in prepaint. Render one deferred overlay inside `ui::layers::root` (z-layer `tooltip: 70`, `pointer-events: none`, viewport-clamped `8px` margin, `90ms` fade+`3px` slide). Preserves `TitleKeeper` dynamic text, `TooltipPresses` click suppression, `cx.intercept_keystrokes` instant dismiss, `owns_pointer(true)` nesting isolation, and ADR 0053 hooks (`TOOLTIP_SELECTOR`, `hooks::tooltip_may_show/drawn/cancelled`).
  - **Path B — Upgraded Native `.tooltip()` (Zero new overlay):** Upgrade `ui/tooltip.rs::Tooltip` view to render structured `TooltipContent` (Tier 1 label + kbd badge, Tier 2 label + 1-line hint + kbd badge, opaque `tooltip-bg` + `tooltip-border` + `shadow-md`) with `TOOLTIP_SHOW_DELAY = 450ms` (or reading current warmup delay dynamically per frame from `TooltipWarmup` global before `.tooltip_show_delay(...)`). Remains cursor-anchored until Path A lands.
- **Guard test to update:** `ui/tooltip.rs` (`the_views_with_tooltips_are_the_ones_the_inventory_names`) enforces strict parity with `media_tagger_client::controls::TOOLTIP_SITES` + `ADDED_TOOLTIP_VIEWS`. Update that inventory whenever adding v3.1 tooltips across Gallery, Lightbox, Settings, and Tag Editor!

---

## 5. Module-by-Module Implementation Plan

| Phase | Target Files | Key Changes |
| --- | --- | --- |
| **1. Tokens & Fonts** | `media_tagger_client/src/theme/*`, `media_tagger_gpui/assets/fonts/*`, `ui/fonts.rs`, `scripts/gpui-font-instances.py`, `prefs` | Bundle `Inter` + `JetBrains Mono` (7 files); implement v3.1 `ColorRoles`, `RADII`, `MOTION`, `TYPOGRAPHY`, structured `Shadow`s; wire `MotionPreference` + `cx.reduce_motion()`; update `design_yaml_tests.rs`. |
| **2. Shared Controls & Tooltips** | `media_tagger_client/src/controls/*`, `media_tagger_gpui/src/ui/{button,segmented,switch,slider,tag_chip,modal,tooltip,alert,text_input,color_picker}.rs` | Move buttons from `rounded_full` → `RADII.sm (6px)`; add `ButtonVariant::DangerSubtle` & `DangerSolid` using `danger_solid`; re-time existing `SegmentedControl::Highlight::Sliding` (`ui/segmented.rs:335`) to `110ms ease-out` + `reduce_motion`; add `110ms` thumb glide to `Switch`; add filled progress track to `Slider`; unify `TagChip` heights (`20/24/27/32px`) & `.tag-icon-slot`; add shared `Disclosure` primitive (`150ms`/`110ms` + `busy_for`); upgrade `Modal` (`RADII.lg 12px`, `150ms`/`110ms`, `6px` slide); implement `TooltipContent` + `TooltipWarmup` + update `TOOLTIP_SITES`. |
| **3. Window Chrome** | `media_tagger_client/src/window_chrome.rs`, `media_tagger_gpui/src/views/chrome.rs` | `28×28` (`6px` radius) window controls; explicit `1px × 16px` hairline divider separating `Settings` button from `- □ ×`; support top-right overlay mode for Settings split-pane. |
| **4. Gallery & Bulk Dock** | `media_tagger_gpui/src/views/{gallery.rs,gallery/grid.rs,search.rs,bulk_dock.rs,bulk_dock/board.rs,tag_list.rs}` | Full-width 2-tier bar (`44px` + `36px`); focused Search popover with quiet 1-line operator syntax strip (`-tag`, `tags`, `tags:N`, `gN:`) & real Clear (`×`) + Primary `Search`; `1:1` square tiles (`8px` radius, `8px` gutter, `+4px` group backplate); distinct Overlay Scrollbar + Timeline Scrubber rails; `500px` category-grouped Tag List modal; collapsed `0-selection` Bulk chip expanding (`150ms`) into `640px` Bulk Dock (`Tags` + `Group & order` + `Favorite` + Order Media Board — NO phantom Bulk Delete); first-run `No folders attached` & `No results` empty states. |
| **5. Settings Split-Pane & Simplified Tag Editor** | `media_tagger_gpui/src/views/{settings.rs,settings/*,tag_editor.rs}` | Full-height `232px` sidebar + scrollable `740px` canvas (default tab: **Scan settings**); grouped hairline rows with `DangerSubtle` `Remove`; dynamic **Appearance** theme cards + **Motion preference** selector; **Tags** single Primary CTA (`+ Add category` demoted to Secondary), collapsible category color drawer & category delete confirm; **radically simplified `460px` single-column Tag Editor** (delete Light/Dark preview panel & 3-size icon strip; keep single pinned live `TagChip` (`27px`) in header + Basic mode [Name+Rename w/ merge confirm, Category strip, 16-preset Color Swatch Rail + Reset, 1-row `Ctrl+V` Icon well] + smooth `150ms` **Advanced** disclosure [Background/Text precision RGBA studio, Meta-tags, Belongs here]); polished Duplicates (`READY` badge + batch delete confirm), Transfer (restore overwrite confirm), Danger Zone (clear confirm), and About (metadata + collapsible License/Privacy). |
| **6. Lightbox** | `media_tagger_gpui/src/views/{lightbox.rs,lightbox/*}` | Keep `LightboxView` mounted over `GalleryView` in `ShellView`; use `stage-*` darkroom tokens (works cleanly in both Light & Dark); **unobstructed photo stage with zero floating side arrows** (`16–20px` horizontal inset); consolidate Prev/Next `<` / `>` + `3 / 30` counter (w/ hover metadata tooltip) into the center of the bottom floating Action Rail (`[ ♥  ⊞ ] \| [ < 3 / 30 > ] \| [ ⛶  🗑 ]`) — preserve **ADR 0069** focus behavior so clicking `<`/`>` leaves focus on the Lightbox dialog for keyboard `←`/`→`; `3000ms` idle auto-fade (`120ms`/`180ms`) for floating chrome; integrated bottom-of-frame dark video playback bar (`88px`, positioned at the bottom of the video frame cleanly above the bottom action rail with `72px` bottom stage clearance and zero overlap) + upward Speed menu (no stacked duplicate fullscreen icons); distinct icons for Clear / Reset Zoom / Generate UUID; real shortcuts (`←`/`→`, `F`, `0`, `+`/`-`, `Space`, `Esc`); `328px` Inspector (compact Media Group, category-bucketed Tagging, collapsed `Information` accordion); `280px` anchored Delete confirmation popover with mandatory typed `"Yes"` + `DeletionNotice` dialog. |
| **7. E2E, Kit Board & Docs** | `probe.rs`, `control/hooks.rs`, `views/kit.rs`, `tests/*`, `docs/design/`, `docs/adr/` | Add `Busy::UiTransition` (or reuse `Busy::ModalFade` — NEVER `Busy::Animation`); update `kit` board for all 8 v3.1 themes & new primitives (Disclosure, Tooltips, DangerSubtle); run full verification matrix (`quality`, `test:rust`, `test:e2e:gpui`, `privacy:check`, `locale:check`). |

---

## 6. Pinned GPUI Pitfalls & Exact Equivalents

- **No `backdrop-filter: blur`:** Never rely on frosted blur for legibility. Every floating overlay (`BulkDock`, `Lightbox` controls, `Popover`, `Modal`, `Tooltip`) uses opaque `bg-elevated`, `tooltip-bg`, or `stage-control-bg` + `1px` border + structured shadow.
- **No `letter-spacing`:** Type sizes in `tokens.yaml` are tuned for `letter-spacing: 0`. Never require tracking adjustments on uppercase micro-labels.
- **`shadows_beneath` (`ui/theme.rs:77`):** GPUI paints outer `box-shadow` behind the entire element box (no CSS border-box hole). Elements with `fill.a < 255` or `opacity < 1.0` strip outer shadows. Opaque floating surfaces that fade (tooltips, modals, popovers) use `fading_shadows` instead, which scales outer shadows by the opacity. Keep floating surfaces opaque at rest and avoid outer shadows on translucent fills.
- **`overflow_hidden` clips to rectangle:** For rounded grouped containers where rows highlight on hover, apply `rounded_t(RADII.md)` on first row and `rounded_b(RADII.md)` on last row, matching `docs/frontend/gpui-architecture.md`.
- **No CSS `grid-template-rows: 0fr → 1fr` or `::after` carets:** For Disclosures (Tag Editor Advanced, Lightbox Information, About Legal), animate opacity + subtle `4px` y-offset or measured height inside an `overflow_hidden` div (`150ms`/`110ms` + `busy_for`), and render anchored popovers cleanly with `1px` `border-default` + `shadow-md` (no rotated CSS pseudo-element arrow).
- **Fixed inner width when sliding docked Lightbox Sidebar:** In docked mode (`>= 768px`), clip an outer flex slot sliding `328px ↔ 0px` (`150ms` ease-out / `110ms` ease-in + `Busy::UiTransition`, full opacity) around a fixed `328px` `.flex_none()` inner panel so sidebar text never reflows mid-slide; in narrow drawer mode (`< 768px`), animate `right` slide + opacity over a scrim.
- **E2E `Busy` separation:** Call `hooks::busy_for(Busy::ModalFade | Busy::UiTransition, duration)` on structural transitions (modal, popover, bulk dock, lightbox, inspector, disclosure). Never pass `Busy::Animation` (reserved for GIF/WebP/APNG media decoding), and never call `busy_for` on hover fades or Lightbox idle hides.
- **`UiLayers` focus & inert fading (`ui/layers.rs`):** Register every modal and dismissible popover (including Tag Editor, Tag List, Delete Popover, Speed Menu) with `ui::layers::register` so `Escape` closes top-down, `Tab` wraps inside modals, closing dialogs are `inert` via `fading_containers`, and focus restores cleanly.
- **Static font instances:** Run `cargo xtask gpui:fonts` whenever weights change; GPUI renders variable fonts only at weight 400.
