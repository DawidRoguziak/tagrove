---
name: "Tagrove Design System"
description: "Dual-mode (Light & Dark) desktop media and tag management design system built on Indigo Iris and Amber accents with Sora, Plus Jakarta Sans, and JetBrains Mono."
---

## Overview

Tagrove is a fast, local-first desktop media library and tagging workspace for organizing large collections of images, GIFs, and videos. The design system balances Google-inspired clarity and modular geometry with the calm focus required for visual browsing. Surfaces step cleanly across tonal tiers so media thumbnails remain the undisputed focal point, while interactive controls use crisp pill radii, restrained elevation, and high-contrast typography across both Light and Dark themes.

## Colors

The palette replaces flat emerald-on-charcoal with an **Indigo Iris** (`#3525CD` light / `#C3C0FF` dark, `#4F46E5` primary container) primary action color paired with warm **Amber** (`#F59E0B` / `#FFB95F`) for favorites, highlights, and media badges. Neutrals carry a subtle cool indigo undertone (`#FCF8FF` light surface, `#13121B` dark surface) to avoid harsh pure black or sterile gray.

- **Primary & Primary Container:** Drives active filter pills, primary search/apply buttons, and focus rings.
- **Secondary / Amber Accent:** Reserved for favorite stars/hearts, active media-type highlights, and status indicators.
- **Tonal Surfaces:** Nested containers step outward from `surface-container-lowest` to `surface-container-high` without heavy drop shadows.

```yaml
colors:
  accent: "#F59E0B"
  success: "#16A34A"
  warning: "#D97706"
  light:
    primary: "#3525CD"
    on-primary: "#FFFFFF"
    primary-container: "#4F46E5"
    on-primary-container: "#DAD7FF"
    secondary: "#855300"
    on-secondary: "#FFFFFF"
    secondary-container: "#FEA619"
    on-secondary-container: "#684000"
    tertiary: "#7E3000"
    on-tertiary: "#FFFFFF"
    tertiary-container: "#A44100"
    on-tertiary-container: "#FFD2BE"
    error: "#BA1A1A"
    on-error: "#FFFFFF"
    error-container: "#FFDAD6"
    on-error-container: "#93000A"
    background: "#FCF8FF"
    on-background: "#1B1B24"
    surface: "#FCF8FF"
    surface-dim: "#DCD8E5"
    surface-bright: "#FCF8FF"
    surface-container-lowest: "#FFFFFF"
    surface-container-low: "#F5F2FF"
    surface-container: "#F0ECF9"
    surface-container-high: "#EAE6F4"
    surface-container-highest: "#E4E1EE"
    on-surface: "#1B1B24"
    surface-variant: "#E3E0F4"
    on-surface-variant: "#464555"
    outline: "#777587"
    outline-variant: "#C7C4D8"
    inverse-surface: "#302F39"
    inverse-on-surface: "#F3EFFC"
    inverse-primary: "#C3C0FF"
  dark:
    primary: "#C3C0FF"
    on-primary: "#1D00A5"
    primary-container: "#4F46E5"
    on-primary-container: "#DAD7FF"
    secondary: "#FFB95F"
    on-secondary: "#472A00"
    secondary-container: "#EE9800"
    on-secondary-container: "#5B3800"
    tertiary: "#FFB695"
    on-tertiary: "#571F00"
    tertiary-container: "#A44100"
    on-tertiary-container: "#FFD2BE"
    error: "#FFB4AB"
    on-error: "#690005"
    error-container: "#93000A"
    on-error-container: "#FFDAD6"
    background: "#13121B"
    on-background: "#E4E1EE"
    surface: "#13121B"
    surface-dim: "#13121B"
    surface-bright: "#393842"
    surface-container-lowest: "#0E0D16"
    surface-container-low: "#1B1B24"
    surface-container: "#1F1F28"
    surface-container-high: "#2A2933"
    surface-container-highest: "#35343E"
    on-surface: "#E4E1EE"
    surface-variant: "#464555"
    on-surface-variant: "#C7C4D8"
    outline: "#918FA1"
    outline-variant: "#464555"
    inverse-surface: "#E4E1EE"
    inverse-on-surface: "#302F39"
    inverse-primary: "#4D44E3"
```

## Typography

Tagrove pairs **Sora** for crisp geometric headings and section titles, **Plus Jakarta Sans** for clean UI controls and body text, and **JetBrains Mono** for file paths, dimensions, item counts, and keyboard shortcuts (`Ctrl K`). Numeric readouts always use `tabular-nums` so counts and dimensions never jitter.

```yaml
typography:
  display-md:
    fontFamily: "Sora"
    fontSize: 36px
    fontWeight: 600
    lineHeight: 44px
    letterSpacing: -0.5px
  display-md-mobile:
    fontFamily: "Sora"
    fontSize: 28px
    fontWeight: 600
    lineHeight: 36px
    letterSpacing: -0.25px
  headline-lg:
    fontFamily: "Sora"
    fontSize: 24px
    fontWeight: 600
    lineHeight: 32px
    letterSpacing: -0.25px
  headline-md:
    fontFamily: "Sora"
    fontSize: 20px
    fontWeight: 600
    lineHeight: 28px
    letterSpacing: 0px
  title-md:
    fontFamily: "Plus Jakarta Sans"
    fontSize: 16px
    fontWeight: 600
    lineHeight: 24px
    letterSpacing: 0px
  body-md:
    fontFamily: "Plus Jakarta Sans"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: 0px
  body-sm:
    fontFamily: "Plus Jakarta Sans"
    fontSize: 13px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: 0px
  label-lg:
    fontFamily: "Plus Jakarta Sans"
    fontSize: 14px
    fontWeight: 600
    lineHeight: 20px
    letterSpacing: 0.1px
  label-md:
    fontFamily: "Plus Jakarta Sans"
    fontSize: 12px
    fontWeight: 600
    lineHeight: 16px
    letterSpacing: 0.2px
  label-sm:
    fontFamily: "Plus Jakarta Sans"
    fontSize: 11px
    fontWeight: 600
    lineHeight: 14px
    letterSpacing: 0.3px
  mono-sm:
    fontFamily: "JetBrains Mono"
    fontSize: 12px
    fontWeight: 500
    lineHeight: 16px
    letterSpacing: 0px
```

## Layout & Spacing

Desktop layouts use a **Fluid Grid** anchored by a persistent 64px top bar (with integrated tokenized search and global actions) and a 48px secondary filter toolbar. Media galleries use responsive CSS Grid columns (`grid-cols-2 sm:grid-cols-4 lg:grid-cols-6 xl:grid-cols-7`) with `12px`–`16px` gutters so thumbnails breathe. Settings and Inspector views use a fixed `260px`–`340px` sidebar paired with a fluid main canvas. Every spacing value follows a strict `4px` / `8px` grid.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 12px
  gutter-lg: 16px
  gutter-xl: 24px
  section: 32px
  page-margin: 24px
```

## Elevation & Depth

Hierarchy relies primarily on **tonal surface steps** (`surface` → `surface-container-low` → `surface-container` → `surface-container-high`) paired with `1px` low-contrast `outline-variant` borders. In Light Mode, floating toolbars, autocomplete menus, and active cards use soft, diffused ambient shadows (`0 8px 24px -4px rgba(27, 27, 36, 0.08)`). In Dark Mode, elevation is communicated by lighter container steps and crisp `1px` hairline borders rather than heavy shadows.

## Shapes

Friendly modular geometry softens technical density: media cards and settings panels use `16px` (`rounded-lg`), inputs and list rows use `12px` (`rounded-md`), and filter chips, action buttons, and floating toolbars use full pill radii (`9999px`). Nested elements step their corner radius down by the container padding.

```yaml
rounded:
  sm: 6px
  DEFAULT: 12px
  md: 12px
  lg: 16px
  xl: 24px
  full: 9999px
```

## Motion & Micro-interaction

Interactions feel immediate and tactile. Hover states, pill toggles, and tag chips transition within `120ms` using `transform`, `opacity`, and color only. Inspector drawers and modal overlays enter over `220ms` with a smooth deceleration curve and exit in `150ms`. Thumbnail grids never animate layout properties on hover—only subtle `scale(1.015)` or border highlight.

```yaml
motion:
  state-change:
    duration: 120ms
    delay: 0ms
    timingFunction: ease-out
  surface-enter:
    duration: 220ms
    delay: 0ms
    timingFunction: cubic-bezier(0.2, 0, 0, 1)
  surface-exit:
    duration: 150ms
    delay: 0ms
    timingFunction: cubic-bezier(0.3, 0, 1, 1)
```

## Voice & Content Strategy

Copy is concise, technical, and direct. Headings and buttons use **sentence case** (`Scan settings`, `Choose folder`, `Render thumbnails`). Action labels name the exact outcome (`Rescan all`, `Apply group`, `Add tag`) rather than generic verbs. Item counts (`30,255 items`), file dimensions (`1456×816`), and file sizes (`1.8 MB`) always render in `JetBrains Mono` with `tabular-nums`.

## Components

Component implementations live as individual HTML sticker sheet files in
`components/`. Each file contains the canonical, styled HTML components with
`<!-- COMPONENT: name -->` comment markers. Read each file before use.

- **Button** → `@components/button.html` — `button-primary`, `button-icon`, `button-with-icon`
- **Card** → `@components/card.html` — `card-elevated`, `card-action`, `card-interactive`, `card-interactive-2`
- **Chip** → `@components/chip.html` — `chip-action`, `chip-input`, `chip-with-icon`
- **Input Field** → `@components/input-field.html` — `input-field-text`, `input-field-icon`
- **Toggle** → `@components/toggle.html` — `toggle-standard`, `toggle-label`, `toggle-description`
- **Typography** → `@components/typography.html` — `typography-display`, `typography-body`, `typography-label`
