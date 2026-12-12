# 0071: Design v2: Material-3 colour roles in four palettes, and Sora with Plus Jakarta Sans

- Status: Accepted; superseded by [0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md)
- Date: 2026-12-04
- Areas: GPUI interface, theme, preferences, fonts, licences, packaging
- Related: [gpui-architecture.md](../frontend/gpui-architecture.md), [setup and build](../development/setup-and-build.md#the-gpui-adapter), [linux packaging](../development/linux-packaging.md), [design files](../design/README.md), plan new-design-v2 (removed, in git history) (D1–D22), [ADR 0047](0047-gpui-static-font-instances-for-font-weights.md), [ADR 0070](0070-gpui-floating-header-and-rounded-window.md), [ADR 0072](0072-search-field-chips-are-a-view-of-the-draft.md)

## Context

After the cutover (E22) the GPUI interface still drew the tokens of the removed Solid stylesheet: forty daisyUI-style colours (`base_100`, `text_muted`, `border_soft`, …) in one emerald palette, radii of 4 to 8 px, Inter, and a test (`theme/parity_tests.rs`) that pinned every value to the frozen `styles.css`. A new visual design (`docs/design/`: four design-system files with colour YAML, HTML mockups, a logo per palette) speaks Material-3 roles (`primary`, `on_surface`, `surface_container_*`, `outline_variant`, …), offers four palettes in a light and a dark mode, and sets the interface in Plus Jakarta Sans with Sora headings. Translating every role into the old names at each change would be a lasting source of mistakes, and the parity test protected a state that was being left on purpose.

## Options considered

1. **Keep the daisyUI names and map the new colours onto them.** No renames, but the names describe a stylesheet that no longer exists, several roles have no old name (containers, `inverse_*`, `on_*_container`), and every screen would need a translation table. Rejected; the names were derived from the roles only while the screens moved (D2) and are removed.
2. **Material-3 roles as the token model, one constant set per palette and mode, the design files' YAML as the source of truth.** Chosen.
3. **Material Symbols for the new icons of the mockups.** One consistent set, but a second icon style beside the application's own 1.8-stroke SVGs and another licence (Apache-2.0) in the notices; the mockups name the meaning of an icon, not its shape. Rejected (D9): the missing icons are drawn in the existing style.
4. **A translucent, blurred gallery island as in the mockups.** The pinned GPUI has no backdrop blur (ADR 0070), and a see-through island over moving tiles reads poorly. Rejected (D11): the island is opaque (`ThemeTokens::island_fill`) with a shadow per mode.

## Decision

- `media_tagger_client::theme`: a `Theme` is a `Palette` (`Indigo`, `Primer`, `Obsidian`, `TealCoral`) in a mode (`ThemeName`), and `ThemeTokens::of(palette, mode)` is one of eight constant sets in `theme/tokens.rs`. Colours are `ColorRoles`, named as in the design system, plus the palette's shared `accent`, `success` and `warning` and their `on_*` text colours. Radii are `RADII.sm` 6, `md` 12, `lg` 16, `xl` 24 and `full`; motion is 120 ms feedback, 220 ms entrance and 150 ms exit (the lightbox keeps its own). Views read these names directly; `ThemeColors`, its CSS-name lookup and the old radius names are removed.
- The colour YAML of `docs/design/design-system-*.md` is canonical. `theme/design_yaml_tests.rs` reads it with `include_str!` and fails when any role of any palette and mode differs from `tokens.rs`, and pins the radii, motion and type scale of the files; it replaces `parity_tests.rs`. A contrast test in `theme.rs` requires 4.5:1 for the text pairs in every palette and mode.
- The preference file `ui-preferences.json` gains the key `palette` (`indigo`, `primer`, `obsidian`, `teal-coral`). It is additive: a missing or unknown value means Indigo, and `theme` (`light`/`dark`, dark by default) is unchanged. Settings → Appearance shows the mode cards and the palette cards as two radio groups; the logo in the window follows the palette, and the packages' icon is the Indigo logo.
- Fonts: Plus Jakarta Sans (interface, static 500/600/700) and Sora (headings and the product name, static 600) replace Inter; JetBrains Mono stays (500/600). The static instances are made as ADR 0047 decided; this ADR replaces only its choice of families (Inter), and ADR 0047's status records that.
- Favourite contrast (D22): the shared `accent` reads too faintly as a standalone icon or text in the light mode (Indigo: 2.05:1 on `surface`), so a favourite drawn on its own takes the palette's `secondary` in the light mode (`ThemeTokens::favorite_ink`); `accent` stays as a fill on a background of its own and in the dark mode.

## Consequences

- A palette is changed in the design file and in `tokens.rs` together; the test fails otherwise. A new palette is a new `Palette` variant, two `ColorRoles` constants, a design file and a logo.
- The window tests pin roles, not stylesheet values; the `kit` scenario of the window driver shows every control in every palette and mode, and the probe reports the `palette`.
- Old preference files open unchanged on Indigo; nothing is migrated.
- The embedded fonts shrank from 2.66 MB to 1.05 MB; the notices list Plus Jakarta Sans and Sora instead of Inter.
- The differences from the Tauri interface now include its whole look ([gpui-architecture.md](../frontend/gpui-architecture.md#differences-from-the-former-interface)); layout, content and state keep their parity.
