# Tagrove Design System v3.1 — Precision Studio

> **Status:** Canonical design specification & interactive HTML prototypes implemented in Tagrove GPUI since [ADR 0085](../adr/0085-design-v3-precision-studio-tokens-inter-and-motion.md) and [ADR 0086](../adr/0086-docked-header-split-settings-and-lightbox-popover.md) (superseding Design v2, [ADR 0071](../adr/0071-design-v2-visual-system.md)).
> `tokens.yaml` is verified directly against `media_tagger_client::theme::tokens` by `media_tagger_client/src/theme/design_yaml_tests.rs`, so token values change here and in Rust together. The `kit` board (`--scenario kit`) renders every shared control in all four palettes and both modes. Where a prototype and the application differ, code and `tokens.yaml` win.

---

## 1. Design Philosophy: Precision Studio

Tagrove is a high-speed, local-first desktop media workspace for tens of thousands of images, GIFs, and videos. Its interface should feel like a **precision darkroom and studio instrument** (in the lineage of Linear, Raycast, Apple Photos, and Eagle) where a user looks at the screen and **immediately understands what every control does**:

1. **Media is the hero; chrome recedes.** Surfaces stay color-neutral across all 8 themes so photography and video retain accurate color perception without purple, cyan, or navy color casts. Every theme is mathematically verified for **WCAG AA/AAA** legibility (`text-primary ≥ 7:1`, `text-secondary` / `text-muted` / `accent` / `danger-solid` / subtle pills all `≥ 4.5:1`).
2. **Edge-to-edge structure, never floating boxes in a void.** Replace disconnected bordered islands with full-bleed structural zones (unified 2-tier studio header in Gallery, full-height split-pane in Settings) separated by crisp `1px` hairlines and distinct tonal steps in both Dark and Light modes.
3. **Disciplined geometry over pill fatigue.** Reserve `9999px` full-pill radii strictly for switches, status dots, and circular icon discs. Standard controls use an engineered desktop radius ladder (`4 / 6 / 8 / 12 px`).
4. **Clear, calm action hierarchy.** At most one primary accent CTA per context. Row-level destructive actions (`Remove`) stay quiet ghost controls until hovered; solid red (`danger-solid`) is reserved exclusively for confirmation popovers/modals and Danger Zone actions.
5. **Silent-until-needed progressive disclosure (Smart Tooltips & Calm Editors).** Never overwhelm the user with walls of inline helper prose, `?` icon clutter, or 820px power cockpits. Controls stay self-evident and quiet at rest; crisp **behavior + shortcut tooltips** appear on deliberate hover rest (`450ms` cold / `100ms` warm handoff) or keyboard focus. Complex editors — especially the **Tag Editor** — open in a compact, friendly **Basic mode (`460px`)** with a single live tag chip updating in place and an **Advanced** disclosure smoothly revealing power tools on demand.
6. **Crisp tactile motion (`60–150 ms`).** Short, interruptible, GPU-friendly transitions eliminate harsh jumps and preserve spatial orientation without ever slowing down rapid keyboard or pointer workflows.
7. **GPUI-native from day one.** Every rule respects the pinned GPUI engine: zero reliance on `letter-spacing`, zero reliance on CSS `backdrop-filter: blur()`, opaque surfaces under outer shadows (`shadows_beneath`), bundled `Inter` + `JetBrains Mono` fonts (variable 400 + static instances), rectangle-clipped scrollers, `UiLayers` Escape/focus handling, and deterministic E2E `busy_for` hooks.

---

## 2. What Changed from Design v2 → v3.1

| Area | Design v2 (Before) | Design v3.1 (Precision Studio) |
| --- | --- | --- |
| **Window chrome** | Floating rounded island (`16px` radius) with outer margins; Settings gear merged inside window controls pill | Full-width slim 2-tier bar (`44px` + `36px` = `80px`); Settings button cleanly separated from `- □ ×` window controls by a hairline divider |
| **Gallery grid** | Large `16px` rounded cards with `12–16px` gaps | Crisp `1:1` square tiles (`8px` radius, `8px` gutter, `12px` inset), subtle `+4px` media-group backplates, quiet hover actions, and `2px` accent selection ring |
| **Bulk workflow** | Always-expanded bottom bar | Collapsed `0-selection` pill (`Select items · 0`) expanding smoothly (`150ms`) into a `640px` 2-tab Bulk Dock (`Tags` + `Group & order` + `Favorite`, plus Order Media Board modal) |
| **Settings layout** | Three disconnected bordered cards (header, sidebar, content) floating over empty background | Full-height Split-Pane (`232px` sidebar + scrollable `740px` content column); `← Back` in sidebar top, window controls in top-right canvas corner |
| **Tag Editor** | Huge `820px+` two-column cockpit showing 5 redundant copies of the tag (including Light/Dark theme preview cards) and all power fields upfront | Calm single-column **`460px` Basic + Advanced dialog**: **zero** separate preview panels — only the single pinned live `TagChip` updating color/icon/name in place; Basic mode (Name, Category, 16 quick swatches, 1-row `Ctrl+V` Icon well) + smooth `150ms` **Advanced** disclosure (RGBA studio, Meta-tags, Belongs here) |
| **Discoverability & Tooltips** | Raw OS `title` strings (500ms sluggish delay, no shortcuts, no behavior hints) + scattered inline helper prose | Complete **Universal Tooltip Architecture** (`450ms` cold / `100ms` warm handoff, label + optional 1-line behavior effect + `kbd` badge, invisible at rest) |
| **Action hierarchy** | Solid bright crimson `Remove` pills repeated per row next to unstyled plain-text `Rescan` | Balanced compact controls: quiet secondary/ghost `Rescan`, subtle `DangerSubtle` `Remove` (red on hover only); single Primary CTA per view |
| **Color surfaces** | Saturated M3-tinted surfaces (lavender Light, navy Teal-Coral Dark) and collapsed OLED black (`#040406`) | WCAG AA/AAA-verified neutral studio ladders across all **4 palettes × Light/Dark (8 themes)** with distinct Light-mode `bg-input` / `bg-surface` / `bg-elevated` steps, separate `accent-text` & `danger-solid`, and Lightbox `stage-*` darkroom tokens |
| **Typography** | `Sora` (wide without `letter-spacing` in GPUI) + `Plus Jakarta Sans` + `JetBrains Mono` (9 font files) | **`Inter`** (400/500/600/700) + **`JetBrains Mono`** (400/500/600) (7 font files); tight desktop scale, `letter-spacing: 0` everywhere, `tabular-nums` |
| **Corner radii** | Pill buttons (`9999px`) almost everywhere + `16px` cards + `24px` dialogs | Precision ladder: `4px` micro/kbd, `6px` buttons/inputs/nav/tooltips, `8px` tiles/cards/popovers, `12px` modals/docks, `9999px` switches/dots/icon discs only |
| **Motion** | Nearly static (only modal opacity fade + segmented slide) | Full **Crisp Tactile Motion** choreography (`60ms` press, `80ms` micro, `90ms` tooltip/lightbox, `110ms` controls/exits, `150ms` panels/disclosures) layered cleanly with GPUI `cx.reduce_motion()` |

---

## 3. Specification Files

| File | Purpose |
| --- | --- |
| [`tokens.yaml`](tokens.yaml) | **Canonical machine-readable tokens (v3.1)**: default `indigo`/`dark`, all 4 palettes × `light`/`dark` (WCAG AA/AAA verified), `accent-text`, `danger-solid`, `favorite-border`, `tooltip-border`, Lightbox `stage-*`, structured shadows, typography, layout metrics, radii, z-layers, and motion timings/delays. |
| [`components.md`](components.md) | Pixel-exact component specifications: buttons, inputs, tokenized search, unified `TagChip` (4 sizes: `20/24/27/32px`), segmented controls, switches, filled sliders, Disclosure/Accordion, compact Color Swatch Rail + expandable RGBA picker, menus, popovers, alerts/toasts, modals, and empty states. |
| [`tooltips.md`](tooltips.md) | **Universal Tooltip Architecture**: silent-until-needed philosophy, 3 compact tiers, writing rules & character budgets, `450ms → 100ms` warmup state machine, placement/clamping, GPUI `TooltipHost` vs native fallback contract, and complete app-wide tooltip inventory. |
| [`layouts.md`](layouts.md) | Screen-by-screen architecture and measurements: Gallery (`1:1` tiles, media-group backplates, `500px` category-grouped Tag List modal, `640px` Bulk Dock + Order Board), Lightbox (`328px` Inspector, darkroom auto-fade, integrated video bar, `280px` anchored Delete popover w/ `"Yes"`), Settings Split-Pane (all 8 tabs), and simplified `460px` Basic+Advanced Tag Editor. |
| [`motion.md`](motion.md) | Crisp Tactile Motion system: durations, delays, easing curves, choreography table per interaction (including Tooltip Warmup, Basic→Advanced Disclosure, and 60fps Live Tag Chip updates), `MotionPreference` + `cx.reduce_motion()`, and GPUI `with_animation` + `Busy::ModalFade`/`Busy::UiTransition` contracts. |
| [`gpui-handoff.md`](gpui-handoff.md) | Direct engineering blueprint for porting v3.1 to `media_tagger_client` and `media_tagger_gpui`: `ColorRoles` migration, font bundling (`Inter` + `JetBrains Mono`), `ui/tooltip.rs` & `TOOLTIP_SITES` evolution, `UiLayers` & `shadows_beneath` rules, simplified Tag Editor migration, and verification checklist. |
| `logo-{indigo,primer,obsidian,teal-coral}.svg` | Palette logo SVGs; kept byte-identical to `src-gpui/crates/media_tagger_gpui/assets/logo/` (verified by `ui/logo.rs`). |

---

## 4. Interactive HTML Prototypes

Open any file in [`prototypes/`](prototypes/) directly in a desktop browser (no build step required). All prototypes share the default **`Indigo & Amber · Dark`** theme, live **8-theme switcher**, **Reduced Motion** toggle, and the **Smart Tooltip Engine** (`450ms` cold / `100ms` warm handoff), persisted across pages.

| Prototype | What to Inspect & Test |
| --- | --- |
| [`prototypes/index.html`](prototypes/index.html) | **Design System Hub & Interactive Studio** — clickable 8-theme matrix strip (all 4×2 themes side-by-side), live surface ladder with hex + WCAG readouts, typography & radius specimens, full component sticker sheet, **Smart Tooltip Warmup Playground**, and **Motion & Basic→Advanced Tag Chip Sandbox**. |
| [`prototypes/gallery.html`](prototypes/gallery.html) | **Gallery Workspace** — full-width 2-tier bar, tokenized search with syntax strip (`Ctrl K`), sliding media tabs, `500px` category-grouped Tag List modal, Favorites toggle, live Tile Size slider, `1:1` square grid with media-group backplates, Timeline scrubber, empty states, and Bulk Mode (`0-selection` pill → `640px` Bulk Dock + Order Media Board). |
| [`prototypes/lightbox.html`](prototypes/lightbox.html) | **Lightbox Viewer** — unobstructed edge-to-edge darkroom stage (zero floating side arrows), consolidated bottom Action Rail with centered `[ <  3 / 30  > ]` nav & hover metadata tooltip, 3s idle auto-fade, real shortcuts (`←`/`→`, `F`, `0`, `+`/`-`, `Space`, `Esc`), integrated video playback bar with Speed menu, `328px` Inspector Sidebar (compact Media Group, category-bucketed Tagging, collapsed `Information` accordion), and `280px` anchored Delete confirmation popover with typed `"Yes"`. |
| [`prototypes/settings.html`](prototypes/settings.html) | **Split-Pane Settings & Simplified Tag Editor** — full-height `232px` rail + `740px` canvas across all 8 tabs (defaulting to **Scan settings**), live dynamic **Appearance** cards, **Tags** with the new **`460px` Basic + Advanced Tag Editor** (zero Light/Dark preview panels, live header `TagChip`, `Ctrl+V` icon paste, smooth Advanced disclosure), **Duplicate manager** + Resolver, **Import / Export** + restore confirm, **Language**, **Danger zone** + confirm, and **About** with collapsible License/Privacy. |
