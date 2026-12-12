# GPUI Implementation Handoff Guide (for Future AI Agents)

This document bridges **Design System v3** (`docs/design-v3/`) directly to Tagrove's Rust workspace (`src-gpui/`). Follow this guide in order when implementing v3 in a dedicated follow-up epic.

---

## 1. Architecture & Test Invariants (Must Preserve)

1. **Crate dependency direction:** `media_tagger_gpui` → `media_tagger_client` → `media_tagger_core`. Pure tokens, layout metrics, control visuals, and state machines belong in `media_tagger_client`; GPUI drawing and `with_animation` glue belong in `media_tagger_gpui`.
2. **Canonical YAML test lockstep:** `src-gpui/crates/media_tagger_client/src/theme/design_yaml_tests.rs` parses YAML from `docs/design/design-system-*.md` and asserts parity with `media_tagger_client::theme::tokens`. When promoting v3 to production:
   - Either replace `docs/design/` with v3's `tokens.yaml` + update `design_yaml_tests.rs` to parse `tokens.yaml` directly, **and** update `media_tagger_client/src/theme/tokens.rs` in the same commit.
   - Write an ADR (e.g., superseding ADR 0071) documenting Design System v3.
3. **Zero personal data:** Never embed real user paths or private media in tests, snapshots, or docs. Keep `cargo xtask privacy:check` passing.
4. **Lockfile & fonts:** Adding `Inter` static font files updates `src-gpui/crates/media_tagger_gpui/assets/fonts/`, `scripts/gpui-font-instances.py`, and `src-gpui/crates/media_tagger_gpui/src/ui/fonts.rs` via `cargo xtask gpui:fonts`.

---

## 2. Token Mapping: `tokens.yaml` → `media_tagger_client::theme`

Replace the Material-3 role table (`surface_container_lowest..highest`, `on_primary_container`, etc.) or map cleanly onto a Precision Studio `ColorRoles` struct:

| v3 YAML Token | Recommended `ColorRoles` Field | Former v2 Role Replaced |
| --- | --- | --- |
| `bg-canvas` | `bg_canvas` | `background`, `surface` |
| `bg-sidebar` | `bg_sidebar` | `surface_container_low` |
| `bg-surface` | `bg_surface` | `surface_container` |
| `bg-elevated` | `bg_elevated` | `surface_container_high` |
| `bg-hover` | `bg_hover` | `surface_container_highest` |
| `bg-active` | `bg_active` | `surface_variant` |
| `bg-input` | `bg_input` | `surface_container_lowest` |
| `border-subtle` | `border_subtle` | `outline_variant` (lower alpha) |
| `border-default` | `border_default` | `outline_variant` |
| `border-strong` | `border_strong` | `outline` |
| `text-primary` | `text_primary` | `on_surface` |
| `text-secondary` | `text_secondary` | `on_surface_variant` |
| `text-muted` | `text_muted` | `outline` |
| `accent` / `accent-hover` | `accent` / `accent_hover` | `primary` / `primary_container` |
| `accent-subtle` / `accent-border` | `accent_subtle` / `accent_border` | derived `with_alpha_percent` |
| `on-accent` | `on_accent` | `on_primary` |
| `favorite` / `favorite-subtle` | `favorite` / `favorite_subtle` | `favorite_ink` / `secondary` |
| `danger` / `danger-hover` / `danger-subtle` / `danger-border` | `danger_*` | `error` / `error_container` |
| `success` / `warning` | `success`, `warning` (+ `*_subtle`) | `success`, `warning` |
| `scrim`, `tooltip-bg`, `tooltip-text` | `scrim`, `tooltip_bg`, `tooltip_text` | `scrim`, `inverse_surface`, `inverse_on_surface` |

### Radii & Motion Constants (`media_tagger_client/src/theme/tokens.rs`)
- `RADII`: `{ xs: 4.0, sm: 6.0, md: 8.0, lg: 12.0, full: 9999.0 }`.
- `MOTION`:
  - `micro`: `80ms`, `snappy`: `110ms`, `panel`: `150ms`, `lightbox_enter`: `90ms`, `lightbox_exit`: `70ms`.
  - `ease_out`: `CubicBezier { x1: 0.16, y1: 1.0, x2: 0.3, y2: 1.0 }`.
  - `ease_in`: `CubicBezier { x1: 0.4, y1: 0.0, x2: 1.0, y2: 1.0 }`.
- Add `reduced_motion: bool` preference to `FilePrefsStore` (`ui-preferences.json`) and `AppRuntime`.

---

## 3. Module-by-Module Implementation Plan

| Phase | Target Files | Changes |
| --- | --- | --- |
| **1. Tokens & Fonts** | `media_tagger_client/src/theme/*`, `media_tagger_gpui/assets/fonts/*`, `ui/fonts.rs`, `scripts/gpui-font-instances.py` | Bundle `Inter` (400/500/600/700) + `JetBrainsMono` (400/500/600); retire `Sora` & `PlusJakartaSans`; implement v3 `ColorRoles`, `RADII`, `MOTION`, `TYPOGRAPHY`. |
| **2. Shared Controls** | `media_tagger_client/src/controls/*`, `media_tagger_gpui/src/ui/{button,segmented,switch,slider,tag_chip,modal,tooltip,alert,text_input}.rs` | Switch buttons from `rounded_full` to `RADII.sm` (6px); add `ButtonVariant::DangerSubtle`; add sliding indicator animation to `SegmentedControl` (`110ms`); add thumb glide to `Switch` (`110ms`); update `Modal` to `RADII.lg` (12px) with `6px` slide+fade (`150ms`/`110ms`). |
| **3. Window Chrome** | `media_tagger_client/src/window_chrome.rs`, `media_tagger_gpui/src/views/chrome.rs` | Rectangular `28×28` (`6px` radius) window controls; explicit divider separating `Settings` button from `- □ ×`; support top-right overlay mode for Settings split-pane. |
| **4. Gallery Workspace** | `media_tagger_gpui/src/views/{gallery.rs,gallery/grid.rs,search.rs,bulk_dock.rs,tag_list.rs}` | Replace floating island with full-width 2-tier bar (`44px` + `36px`); update tile radius to `8px` and gutter to `8px`; add `80ms` hover overlay fade and `150ms` Bulk Dock slide-up + `busy_for`. |
| **5. Settings Split-Pane** | `media_tagger_gpui/src/views/{settings.rs,settings/*}` | Remove floating header/sidebar/content cards; implement full-height `232px` sidebar + scrollable `740px` centered canvas; convert Scan Settings & Tools to grouped hairline rows with `DangerSubtle` Remove button; update Appearance cards (add Reduce Motion toggle) and Two-Column Tag Edit Modal. |
| **6. Lightbox** | `media_tagger_gpui/src/views/{lightbox.rs,lightbox/*}` | Keep `LightboxView` mounted as an overlay layer over `GalleryView` in `ShellView` (preserves Gallery state) while styling full-screen; refine bottom Action Rail (`8px` radius) and attach **anchored Delete confirmation popover** directly above `DELETE_ID` (`ui::layers` + `150ms`/`110ms` + `busy_for`); compact Media Group (`Order` + `Apply` inline); add collapsible category buckets + category filter for large multi-category tagging; keep `Information` accordion collapsed by default at sidebar foot; `90ms` enter / `70ms` exit; `0ms` prev/next. |
| **7. Kit Board & Tests** | `views/kit.rs`, `tests/*`, `docs/design/` | Update `kit` board to render all 8 v3 themes and new control variants; update headless render tests & E2E scenarios (`cargo xtask quality`, `test:rust`, `test:e2e:gpui`). |

---

## 4. Pinned GPUI Pitfalls to Respect

- **No `backdrop-filter: blur`:** Never rely on frosted glass blur for legibility. Every floating overlay (`BulkDock`, `Lightbox` controls, `Popover`, `Modal`) uses opaque or high-opacity `bg-elevated` + `1px solid border-default` + `shadow-md/lg`.
- **No `letter-spacing`:** Type sizes in `tokens.yaml` are chosen for `letter-spacing: 0`. Never require tracking adjustments for legibility.
- **`overflow_hidden` clips to rectangle:** For rounded grouped containers where rows highlight on hover, apply `rounded_t(RADII.md)` on first row and `rounded_b(RADII.md)` on last row (or inset box shadows), matching `docs/frontend/gpui-architecture.md`.
- **Outer shadow under translucent fills:** Keep shadows only on opaque containers (`bg-surface`, `bg-elevated`).
- **E2E `busy_for`:** Register `control::hooks::busy_for(Busy::Animation, duration)` on every structural transition (modal, popover, bulk dock, lightbox, inspector sidebar), and skip `busy_for` on hover fades and idle hides.
- **Static font instances:** Run `cargo xtask gpui:fonts` whenever weights change; GPUI renders variable fonts only at weight 400.
