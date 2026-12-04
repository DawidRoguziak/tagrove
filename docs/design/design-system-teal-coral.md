---
name: "Tagrove Design System (Teal & Coral)"
description: "Dual-mode (Light & Dark) desktop media and tag management design system built on Nordic Teal and Coral Rose accents over clean Slate neutrals with Sora, Plus Jakarta Sans, and JetBrains Mono."
---

## Overview

Tagrove is a fast, local-first desktop media library and tagging workspace for organizing large collections of images, GIFs, and videos. This alternative theme pairs crisp **Nordic Teal** primary actions with **Coral Rose** editorial highlights over cool, neutral **Slate** surfaces—keeping media thumbnails completely color-accurate while giving controls a sharp, modern studio-tool feel across both Light and Dark modes.

## Colors

The palette uses **Nordic Teal** (`#005C55` light / `#80D5CB` dark, `#0F766E` primary container) for primary actions, active filters, and focus rings, paired with **Coral Rose** (`#E11D48` / `#FFB3B6`) for favorites, highlights, and media badges. Neutrals use clean cool **Slate** (`#F8F9FF` light surface, `#031427` dark surface) so photos pop with zero purple or warm cast.

- **Primary & Primary Container:** Drives active filter pills, primary search/apply buttons, and focus rings.
- **Secondary / Coral Accent:** Reserved for favorite stars/hearts, active media-type highlights, and status indicators.
- **Tonal Surfaces:** Nested containers step outward from `surface-container-lowest` to `surface-container-high` without heavy drop shadows.

```yaml
colors:
  accent: "#E11D48"
  success: "#16A34A"
  warning: "#D97706"
  light:
    primary: "#005C55"
    on-primary: "#FFFFFF"
    primary-container: "#0F766E"
    on-primary-container: "#A3FAEF"
    secondary: "#BA0035"
    on-secondary: "#FFFFFF"
    secondary-container: "#E21E49"
    on-secondary-container: "#FFFBFF"
    tertiary: "#005683"
    on-tertiary: "#FFFFFF"
    tertiary-container: "#006FA8"
    on-tertiary-container: "#DBECFF"
    error: "#BA1A1A"
    on-error: "#FFFFFF"
    error-container: "#FFDAD5"
    on-error-container: "#930009"
    background: "#F8F9FF"
    on-background: "#0B1C30"
    surface: "#F8F9FF"
    surface-dim: "#CBDBF5"
    surface-bright: "#F8F9FF"
    surface-container-lowest: "#FFFFFF"
    surface-container-low: "#EFF4FF"
    surface-container: "#E5EEFF"
    surface-container-high: "#DCE9FF"
    surface-container-highest: "#D3E4FE"
    on-surface: "#0B1C30"
    surface-variant: "#D9E5E2"
    on-surface-variant: "#3E4947"
    outline: "#6E7977"
    outline-variant: "#BDC9C6"
    inverse-surface: "#213145"
    inverse-on-surface: "#EAF1FF"
    inverse-primary: "#80D5CB"
  dark:
    primary: "#80D5CB"
    on-primary: "#003733"
    primary-container: "#0F766E"
    on-primary-container: "#A3FAEF"
    secondary: "#FFB3B6"
    on-secondary: "#68001A"
    secondary-container: "#CC003C"
    on-secondary-container: "#FFDCDC"
    tertiary: "#93CCFF"
    on-tertiary: "#003351"
    tertiary-container: "#006FA8"
    on-tertiary-container: "#DBECFF"
    error: "#FFB4AB"
    on-error: "#690004"
    error-container: "#930009"
    on-error-container: "#FFDAD5"
    background: "#031427"
    on-background: "#D3E4FE"
    surface: "#031427"
    surface-dim: "#031427"
    surface-bright: "#2A3A4F"
    surface-container-lowest: "#000F21"
    surface-container-low: "#0B1C30"
    surface-container: "#102034"
    surface-container-high: "#1B2B3F"
    surface-container-highest: "#26364A"
    on-surface: "#D3E4FE"
    surface-variant: "#3E4947"
    on-surface-variant: "#BDC9C6"
    outline: "#889391"
    outline-variant: "#3E4947"
    inverse-surface: "#D3E4FE"
    inverse-on-surface: "#213145"
    inverse-primary: "#006A63"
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
