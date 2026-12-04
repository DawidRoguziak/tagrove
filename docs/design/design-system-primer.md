---
name: "Tagrove Design System (GitHub Primer)"
description: "Dual-mode (Light & Dark) desktop media and tag management design system inspired by GitHub Primer: crisp Primer Blue and Emerald Green accents on neutral charcoal-slate surfaces with Sora, Plus Jakarta Sans, and JetBrains Mono."
---

## Overview

Tagrove is a fast, local-first desktop media library and tagging workspace for organizing large collections of images, GIFs, and videos. This alternative theme adapts **GitHub Primer**'s developer-tool clarity: crisp neutral charcoal-slate surfaces in Dark Mode, clean high-contrast paper surfaces in Light Mode, **Primer Blue** (`#0051AE` / `#ADC6FF`) for primary actions, and **Primer Green** (`#006E2A` / `#7CDB87`) for active highlights and status badges.

## Colors

The palette pairs **Primer Blue** (`#0051AE` light / `#ADC6FF` dark, `#0969DA` primary container) with **Primer Green** (`#006E2A` / `#7CDB87`) for favorites, highlights, and media badges, over neutral **GitHub Slate** (`#F7F9FF` light surface, `#0B141C` dark surface) with crisp `1px` hairline borders.

- **Primary & Primary Container:** Drives active filter pills, primary search/apply buttons, and focus rings.
- **Secondary / Primer Green:** Reserved for favorite stars/hearts, active media-type highlights, and status indicators.
- **Tonal Surfaces:** Nested containers step outward from `surface-container-lowest` to `surface-container-high` without heavy drop shadows.

```yaml
colors:
  accent: "#238636"
  success: "#1A7F37"
  warning: "#D97706"
  light:
    primary: "#0051AE"
    on-primary: "#FFFFFF"
    primary-container: "#0969DA"
    on-primary-container: "#ECEFFF"
    secondary: "#006E2A"
    on-secondary: "#FFFFFF"
    secondary-container: "#94F59E"
    on-secondary-container: "#00732C"
    tertiary: "#6731C3"
    on-tertiary: "#FFFFFF"
    tertiary-container: "#804EDD"
    on-tertiary-container: "#F6ECFF"
    error: "#BD1023"
    on-error: "#FFFFFF"
    error-container: "#FFDAD7"
    on-error-container: "#930016"
    background: "#F7F9FF"
    on-background: "#141C25"
    surface: "#F7F9FF"
    surface-dim: "#D2DBE6"
    surface-bright: "#F7F9FF"
    surface-container-lowest: "#FFFFFF"
    surface-container-low: "#ECF4FF"
    surface-container: "#E6EFFA"
    surface-container-high: "#E0E9F5"
    surface-container-highest: "#DAE3EF"
    on-surface: "#141C25"
    surface-variant: "#DEE2F2"
    on-surface-variant: "#424753"
    outline: "#727785"
    outline-variant: "#C2C6D6"
    inverse-surface: "#29313A"
    inverse-on-surface: "#E9F2FD"
    inverse-primary: "#ADC6FF"
  dark:
    primary: "#ADC6FF"
    on-primary: "#002E68"
    primary-container: "#0969DA"
    on-primary-container: "#ECEFFF"
    secondary: "#7CDB87"
    on-secondary: "#003912"
    secondary-container: "#02732D"
    on-secondary-container: "#95F69F"
    tertiary: "#D3BBFF"
    on-tertiary: "#3F008D"
    tertiary-container: "#804EDD"
    on-tertiary-container: "#F6ECFF"
    error: "#FFB3AE"
    on-error: "#68000C"
    error-container: "#930016"
    on-error-container: "#FFDAD7"
    background: "#0B141C"
    on-background: "#DAE3EF"
    surface: "#0B141C"
    surface-dim: "#0B141C"
    surface-bright: "#313A43"
    surface-container-lowest: "#060F17"
    surface-container-low: "#141C25"
    surface-container: "#182029"
    surface-container-high: "#222B33"
    surface-container-highest: "#2D363E"
    on-surface: "#DAE3EF"
    surface-variant: "#424753"
    on-surface-variant: "#C2C6D6"
    outline: "#8C909F"
    outline-variant: "#424753"
    inverse-surface: "#DAE3EF"
    inverse-on-surface: "#29313A"
    inverse-primary: "#005BC0"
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

Hierarchy relies primarily on **tonal surface steps** (`surface` → `surface-container-low` → `surface-container` → `surface-container-high`) paired with `1px` low-contrast `outline-variant` borders. In Light Mode, floating toolbars, autocomplete menus, and active cards use soft, diffused ambient shadows. In Dark Mode, elevation is communicated by lighter container steps and crisp `1px` hairline borders rather than heavy shadows.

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
