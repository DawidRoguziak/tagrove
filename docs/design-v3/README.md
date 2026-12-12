# Tagrove Design System v3 — Precision Studio

> **Status:** Design specification & interactive HTML prototypes (staging for separate GPUI implementation).
> The active GPUI application currently implements **Design v2** in `docs/design/` (tested by `media_tagger_client::theme::design_yaml_tests`). Do not overwrite `docs/design/` until v3 implementation updates `media_tagger_client::theme::tokens` in lockstep.

---

## 1. Design Philosophy: Precision Studio

Tagrove is a high-speed, local-first desktop media workspace for tens of thousands of images, GIFs, and videos. Its interface should feel like a **precision darkroom and studio instrument** (in the lineage of Linear, Raycast, Apple Photos, and Eagle):

1. **Media is the hero; chrome recedes.** Surfaces stay color-neutral so photography and video retain accurate color perception without purple, cyan, or navy color casts.
2. **Edge-to-edge structure, never floating boxes in a void.** Replace disconnected bordered islands with full-bleed structural zones (unified 2-tier studio header in Gallery, full-height split-pane in Settings) separated by crisp `1px` hairlines and legible tonal steps.
3. **Disciplined geometry over pill fatigue.** Reserve `9999px` full-pill radii for toggles, status dots, and icon circles. Standard controls use a tight, engineered radius ladder (`4 / 6 / 8 / 12 px`).
4. **Clear, calm action hierarchy.** Only one primary accent CTA per context. Row-level destructive actions (`Remove`) stay quiet ghost controls until hovered; solid red is reserved exclusively for confirmation modals and Danger Zone actions.
5. **Crisp tactile motion (`70–160 ms`).** Short, interruptible, GPU-friendly transitions give immediate physical feedback ("feels smooth") without ever delaying keyboard or pointer workflows.
6. **GPUI-native from day one.** Every rule respects the pinned GPUI engine: zero reliance on `letter-spacing`, zero reliance on CSS `backdrop-filter: blur()`, static bundled font weights (`Inter` + `JetBrains Mono`), rectangle-clipped scrollers, and deterministic E2E busy hooks.

---

## 2. What Changed from Design v2 → v3

| Area | Design v2 (Before) | Design v3 (Precision Studio) |
| --- | --- | --- |
| **Window chrome** | Floating rounded island (`16px` radius) with outer margins; Settings gear merged inside window controls pill | Full-width slim 2-tier bar (`44px` + `36px` = `80px`); Settings button cleanly separated from `- □ ×` window controls by a hairline divider |
| **Gallery grid** | Large `16px` rounded cards with `12–16px` gaps | Crisp `8px` tile radius, `8px` default gutter, `12px` canvas inset; subtle hover actions and crisp `2px` selection ring |
| **Settings layout** | Three disconnected bordered cards (header, sidebar, content) floating over empty background | Full-height Split-Pane (`232px` sidebar + scrollable content column, `max-width: 740px`); `← Back` in sidebar top, window controls in top-right canvas corner |
| **Action hierarchy** | Solid bright crimson `Remove` pills repeated per row next to unstyled plain-text `Rescan` | Balanced compact controls: quiet secondary/ghost `Rescan`, subtle ghost-danger `Remove` (red on hover only); helper copy attached directly to its control group |
| **Color surfaces** | Saturated M3-tinted surfaces (lavender Light, navy Teal-Coral Dark) and collapsed OLED black (`#040406`) relying on thick grey borders | Color-accurate neutral studio ladders across all **4 palettes × Light/Dark (8 themes)** with legible surface elevation and subtle alpha-calibrated hairlines |
| **Typography** | `Sora` (wide without `letter-spacing` in GPUI) + `Plus Jakarta Sans` + `JetBrains Mono`; duplicate large headings in Settings | **`Inter`** (400/500/600/700) + **`JetBrains Mono`** (400/500/600); tighter desktop scale, single page title per view, `tabular-nums` everywhere |
| **Corner radii** | Pill buttons (`9999px`) almost everywhere + `16px` cards + `24px` dialogs | Precision ladder: `4px` micro/kbd, `6px` buttons/inputs/nav, `8px` tiles/cards/popovers, `12px` modals/docks, `9999px` switches/dots only |
| **Motion** | Nearly static (only modal opacity fade) | Full **Crisp Tactile Motion** choreography (`80ms` micro, `110ms` controls/exits, `150ms` panels/modals) with `reduced-motion` support |

---

## 3. Specification Files

| File | Purpose |
| --- | --- |
| [`tokens.yaml`](tokens.yaml) | **Canonical machine-readable tokens**: all 4 palettes (`indigo`, `primer`, `obsidian`, `teal-coral`) × `light`/`dark`, semantic roles, surface ladders, typography, spacing, radii, elevation, z-layers, and motion timings. |
| [`components.md`](components.md) | Pixel-exact component specifications: buttons, inputs, tokenized search, tag chips (4 sizes), segmented controls, switches, sliders, tooltips, scrollbars, popovers, alerts/toasts, modals, and color picker. |
| [`layouts.md`](layouts.md) | Screen-by-screen architecture and measurements: Gallery, Bulk Dock, Tag List, Lightbox, Settings Split-Pane (all 8 tabs), and Two-Column Tag Edit Modal. |
| [`motion.md`](motion.md) | Crisp Tactile Motion system: durations, easing curves, choreography table per interaction, reduced-motion rules, and GPUI `with_animation` + E2E `busy_for` implementation contracts. |
| [`gpui-handoff.md`](gpui-handoff.md) | Direct engineering guide for an AI agent porting v3 to `media_tagger_client` and `media_tagger_gpui`: file-by-file map, `ColorRoles` migration, font generation, GPUI traps, and verification checklist. |

---

## 4. Interactive HTML Prototypes

Open any file in [`prototypes/`](prototypes/) directly in a desktop browser (no build step required). All prototypes share the live **8-theme switcher** (4 palettes × Light/Dark) and a **Reduced Motion** toggle, persisted across pages.

| Prototype | What to Inspect & Test |
| --- | --- |
| [`prototypes/index.html`](prototypes/index.html) | **Design System Hub & Motion Playground** — surface elevation ladder, all 8 themes side-by-side, typography scale, full component sticker sheet (every state), and interactive motion sandboxes. |
| [`prototypes/gallery.html`](prototypes/gallery.html) | **Gallery Workspace** — full-width 2-tier studio header, tokenized search with live tag autocomplete (`Ctrl K`), sliding segmented media tabs, Tag List popover, Favorites toggle, live Tile Size slider, Bulk Selection mode + sliding bottom Bulk Dock, hover/selected tile states, and timeline rail. |
| [`prototypes/lightbox.html`](prototypes/lightbox.html) | **Lightbox Viewer** — darkroom media stage, floating top/bottom action controls, image zoom controls & video player bar toggle, smooth sliding right Inspector Sidebar (metadata, media group, tag editor), and destructive Delete Confirmation modal. |
| [`prototypes/settings.html`](prototypes/settings.html) | **Split-Pane Settings** — full-height navigation switching live across all 8 tabs (**Scan settings**, **Appearance** with instant theme switching, **Tags** with interactive Two-Column Tag Edit Modal & color picker, **Duplicate manager**, **Import / Export**, **Language**, **Danger zone**, **About**). |
