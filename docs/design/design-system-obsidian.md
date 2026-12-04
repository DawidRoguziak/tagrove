---
name: "Tagrove Design System (Obsidian OLED)"
description: "Ultra-dark OLED Obsidian & Deep Cobalt / Crimson design system with pitch-dark cinema-grade surfaces, paired with high-contrast Slate Light mode, Sora, Plus Jakarta Sans, and JetBrains Mono."
---

## Overview

Tagrove is a fast, local-first desktop media library and tagging workspace for organizing large collections of images, GIFs, and videos. This **Obsidian OLED** theme pushes dark mode to true cinema-grade pitch (`#040406` background, `#0A0A0E`–`#16161E` containers) so bright photography and video frames float effortlessly in a near-zero-glare darkroom, paired with deep **Royal Cobalt** (`#00236F` / `#B6C4FF`) and **Crimson Ruby** (`#B32446` / `#FFB2BA`) accents.

## Colors

The palette pairs **Royal Cobalt** (`#00236F` light / `#B6C4FF` dark, `#1E3A8A` primary container) with **Crimson Ruby** (`#B32446` / `#FFB2BA`) for favorites, highlights, and media badges. Dark mode uses true **OLED Obsidian** surfaces (`#040406` → `#16161E`) with subtle `#272733` hairline borders.

- **Primary & Primary Container:** Drives active filter pills, primary search/apply buttons, and focus rings.
- **Secondary / Crimson Ruby:** Reserved for favorite stars/hearts, active media-type highlights, and status indicators.
- **Tonal Surfaces:** Nested containers step outward from `surface-container-lowest` (`#020203`) to `surface-container-high` (`#16161E`) without heavy drop shadows.

```yaml
colors:
  accent: "#9F1239"
  success: "#16A34A"
  warning: "#D97706"
  light:
    primary: "#00236F"
    on-primary: "#FFFFFF"
    primary-container: "#1E3A8A"
    on-primary-container: "#90A8FF"
    secondary: "#B32446"
    on-secondary: "#FFFFFF"
    secondary-container: "#FE5E7A"
    on-secondary-container: "#63001E"
    tertiary: "#1D2B3E"
    on-tertiary: "#FFFFFF"
    tertiary-container: "#334155"
    on-tertiary-container: "#9EADC5"
    error: "#B91C1C"
    on-error: "#FFFFFF"
    error-container: "#FFDAD6"
    on-error-container: "#93000B"
    background: "#F5F5F7"
    on-background: "#111116"
    surface: "#F5F5F7"
    surface-dim: "#D5D5DC"
    surface-bright: "#FFFFFF"
    surface-container-lowest: "#FFFFFF"
    surface-container-low: "#EFEFF4"
    surface-container: "#E8E8EF"
    surface-container-high: "#E0E0E8"
    surface-container-highest: "#D7D7E0"
    on-surface: "#111116"
    surface-variant: "#E1E1EF"
    on-surface-variant: "#444651"
    outline: "#757682"
    outline-variant: "#C5C5D3"
    inverse-surface: "#1B1B21"
    inverse-on-surface: "#F2EFF8"
    inverse-primary: "#B6C4FF"
  dark:
    primary: "#B6C4FF"
    on-primary: "#05297A"
    primary-container: "#1E3A8A"
    on-primary-container: "#90A8FF"
    secondary: "#FFB2BA"
    on-secondary: "#670020"
    secondary-container: "#940532"
    on-secondary-container: "#FF9DA8"
    tertiary: "#B9C7E0"
    on-tertiary: "#233144"
    tertiary-container: "#334155"
    on-tertiary-container: "#9EADC5"
    error: "#FFB4AB"
    on-error: "#690005"
    error-container: "#93000B"
    on-error-container: "#FFDAD6"
    background: "#040406"
    on-background: "#E3E1EA"
    surface: "#040406"
    surface-dim: "#040406"
    surface-bright: "#1E1E28"
    surface-container-lowest: "#020203"
    surface-container-low: "#0A0A0E"
    surface-container: "#101016"
    surface-container-high: "#16161E"
    surface-container-highest: "#1E1E28"
    on-surface: "#E3E1EA"
    surface-variant: "#272733"
    on-surface-variant: "#C5C5D3"
    outline: "#8F909D"
    outline-variant: "#272733"
    inverse-surface: "#E3E1EA"
    inverse-on-surface: "#1B1B21"
    inverse-primary: "#4059AA"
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

Desktop layouts use a **Fluid Grid** anchored by a compact floating island header (with integrated tokenized search, segmented media tabs, and global actions). Media galleries use responsive CSS Grid columns (`grid-cols-2 sm:grid-cols-4 lg:grid-cols-6 xl:grid-cols-7`) with `12px`–`16px` gutters so thumbnails breathe. Every spacing value follows a strict `4px` / `8px` grid.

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

Hierarchy relies primarily on **tonal surface steps** (`surface` → `surface-container-low` → `surface-container` → `surface-container-high`) paired with `1px` low-contrast `outline-variant` borders. In Dark Mode, true OLED pitch (`#040406`) maximizes media contrast while crisp `1px` hairline borders keep the floating island distinct.

## Shapes

Friendly modular geometry softens technical density: media cards and settings panels use `16px` (`rounded-lg`), inputs and list rows use `12px` (`rounded-md`), and filter chips, action buttons, and floating toolbars use full pill radii (`9999px`).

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

Interactions feel immediate and tactile. Hover states, pill toggles, and tag chips transition within `120ms` using `transform`, `opacity`, and color only.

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

Copy is concise, technical, and direct. Headings and buttons use **sentence case** (`Scan settings`, `Choose folder`, `Render thumbnails`). Item counts (`30,255 items`), file dimensions (`1456×816`), and file sizes (`1.8 MB`) always render in `JetBrains Mono` with `tabular-nums`.

## Components

Component implementations live as individual HTML sticker sheet files in `components/`.

- **Button** → `@components/button.html` — `button-primary`, `button-icon`, `button-with-icon`
- **Card** → `@components/card.html` — `card-elevated`, `card-action`, `card-interactive`, `card-interactive-2`
- **Chip** → `@components/chip.html` — `chip-action`, `chip-input`, `chip-with-icon`
- **Input Field** → `@components/input-field.html` — `input-field-text`, `input-field-icon`
- **Toggle** → `@components/toggle.html` — `toggle-standard`, `toggle-label`, `toggle-description`
- **Typography** → `@components/typography.html` — `typography-display`, `typography-body`, `typography-label`
