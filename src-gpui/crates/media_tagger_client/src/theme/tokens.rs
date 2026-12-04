//! The values of design v2: the colour roles of the four palettes, copied from the
//! YAML of `docs/design/design-system-{indigo,primer,obsidian,teal-coral}.md`, and the
//! radii, shadows and motion of those files. The YAML is canonical: edit a colour there
//! and here together; `design_yaml_tests.rs` fails when the two differ.

use std::time::Duration;

use super::{
    ColorRoles, CubicBezier, Motion, Palette, Radii, Rgba, Shadow, Shadows, TextStep, ThemeColors,
    ThemeName, ThemeTokens, Typography,
};

const WHITE: Rgba = Rgba::hex(0xffffff);
const BLACK: Rgba = Rgba::hex(0x000000);

/// `colors.light` of `design-system-indigo.md`, with the palette's shared colours.
const INDIGO_LIGHT_ROLES: ColorRoles = ColorRoles {
    primary: Rgba::hex(0x3525cd),
    on_primary: Rgba::hex(0xffffff),
    primary_container: Rgba::hex(0x4f46e5),
    on_primary_container: Rgba::hex(0xdad7ff),
    secondary: Rgba::hex(0x855300),
    on_secondary: Rgba::hex(0xffffff),
    secondary_container: Rgba::hex(0xfea619),
    on_secondary_container: Rgba::hex(0x684000),
    tertiary: Rgba::hex(0x7e3000),
    on_tertiary: Rgba::hex(0xffffff),
    tertiary_container: Rgba::hex(0xa44100),
    on_tertiary_container: Rgba::hex(0xffd2be),
    error: Rgba::hex(0xba1a1a),
    on_error: Rgba::hex(0xffffff),
    error_container: Rgba::hex(0xffdad6),
    on_error_container: Rgba::hex(0x93000a),
    background: Rgba::hex(0xfcf8ff),
    on_background: Rgba::hex(0x1b1b24),
    surface: Rgba::hex(0xfcf8ff),
    surface_dim: Rgba::hex(0xdcd8e5),
    surface_bright: Rgba::hex(0xfcf8ff),
    surface_container_lowest: Rgba::hex(0xffffff),
    surface_container_low: Rgba::hex(0xf5f2ff),
    surface_container: Rgba::hex(0xf0ecf9),
    surface_container_high: Rgba::hex(0xeae6f4),
    surface_container_highest: Rgba::hex(0xe4e1ee),
    on_surface: Rgba::hex(0x1b1b24),
    surface_variant: Rgba::hex(0xe3e0f4),
    on_surface_variant: Rgba::hex(0x464555),
    outline: Rgba::hex(0x777587),
    outline_variant: Rgba::hex(0xc7c4d8),
    inverse_surface: Rgba::hex(0x302f39),
    inverse_on_surface: Rgba::hex(0xf3effc),
    inverse_primary: Rgba::hex(0xc3c0ff),
    accent: Rgba::hex(0xf59e0b),
    success: Rgba::hex(0x16a34a),
    warning: Rgba::hex(0xd97706),
    on_accent: Rgba::hex(0x1b1b24),
    on_success: Rgba::hex(0x1b1b24),
    on_warning: Rgba::hex(0x1b1b24),
};

/// `colors.dark` of `design-system-indigo.md`, with the palette's shared colours.
const INDIGO_DARK_ROLES: ColorRoles = ColorRoles {
    primary: Rgba::hex(0xc3c0ff),
    on_primary: Rgba::hex(0x1d00a5),
    primary_container: Rgba::hex(0x4f46e5),
    on_primary_container: Rgba::hex(0xdad7ff),
    secondary: Rgba::hex(0xffb95f),
    on_secondary: Rgba::hex(0x472a00),
    secondary_container: Rgba::hex(0xee9800),
    on_secondary_container: Rgba::hex(0x5b3800),
    tertiary: Rgba::hex(0xffb695),
    on_tertiary: Rgba::hex(0x571f00),
    tertiary_container: Rgba::hex(0xa44100),
    on_tertiary_container: Rgba::hex(0xffd2be),
    error: Rgba::hex(0xffb4ab),
    on_error: Rgba::hex(0x690005),
    error_container: Rgba::hex(0x93000a),
    on_error_container: Rgba::hex(0xffdad6),
    background: Rgba::hex(0x13121b),
    on_background: Rgba::hex(0xe4e1ee),
    surface: Rgba::hex(0x13121b),
    surface_dim: Rgba::hex(0x13121b),
    surface_bright: Rgba::hex(0x393842),
    surface_container_lowest: Rgba::hex(0x0e0d16),
    surface_container_low: Rgba::hex(0x1b1b24),
    surface_container: Rgba::hex(0x1f1f28),
    surface_container_high: Rgba::hex(0x2a2933),
    surface_container_highest: Rgba::hex(0x35343e),
    on_surface: Rgba::hex(0xe4e1ee),
    surface_variant: Rgba::hex(0x464555),
    on_surface_variant: Rgba::hex(0xc7c4d8),
    outline: Rgba::hex(0x918fa1),
    outline_variant: Rgba::hex(0x464555),
    inverse_surface: Rgba::hex(0xe4e1ee),
    inverse_on_surface: Rgba::hex(0x302f39),
    inverse_primary: Rgba::hex(0x4d44e3),
    accent: Rgba::hex(0xf59e0b),
    success: Rgba::hex(0x16a34a),
    warning: Rgba::hex(0xd97706),
    on_accent: Rgba::hex(0x1b1b24),
    on_success: Rgba::hex(0x1b1b24),
    on_warning: Rgba::hex(0x1b1b24),
};

/// `colors.light` of `design-system-primer.md`, with the palette's shared colours.
const PRIMER_LIGHT_ROLES: ColorRoles = ColorRoles {
    primary: Rgba::hex(0x0051ae),
    on_primary: Rgba::hex(0xffffff),
    primary_container: Rgba::hex(0x0969da),
    on_primary_container: Rgba::hex(0xecefff),
    secondary: Rgba::hex(0x006e2a),
    on_secondary: Rgba::hex(0xffffff),
    secondary_container: Rgba::hex(0x94f59e),
    on_secondary_container: Rgba::hex(0x00732c),
    tertiary: Rgba::hex(0x6731c3),
    on_tertiary: Rgba::hex(0xffffff),
    tertiary_container: Rgba::hex(0x804edd),
    on_tertiary_container: Rgba::hex(0xf6ecff),
    error: Rgba::hex(0xbd1023),
    on_error: Rgba::hex(0xffffff),
    error_container: Rgba::hex(0xffdad7),
    on_error_container: Rgba::hex(0x930016),
    background: Rgba::hex(0xf7f9ff),
    on_background: Rgba::hex(0x141c25),
    surface: Rgba::hex(0xf7f9ff),
    surface_dim: Rgba::hex(0xd2dbe6),
    surface_bright: Rgba::hex(0xf7f9ff),
    surface_container_lowest: Rgba::hex(0xffffff),
    surface_container_low: Rgba::hex(0xecf4ff),
    surface_container: Rgba::hex(0xe6effa),
    surface_container_high: Rgba::hex(0xe0e9f5),
    surface_container_highest: Rgba::hex(0xdae3ef),
    on_surface: Rgba::hex(0x141c25),
    surface_variant: Rgba::hex(0xdee2f2),
    on_surface_variant: Rgba::hex(0x424753),
    outline: Rgba::hex(0x727785),
    outline_variant: Rgba::hex(0xc2c6d6),
    inverse_surface: Rgba::hex(0x29313a),
    inverse_on_surface: Rgba::hex(0xe9f2fd),
    inverse_primary: Rgba::hex(0xadc6ff),
    accent: Rgba::hex(0x238636),
    success: Rgba::hex(0x1a7f37),
    warning: Rgba::hex(0xd97706),
    on_accent: WHITE,
    on_success: WHITE,
    on_warning: Rgba::hex(0x141c25),
};

/// `colors.dark` of `design-system-primer.md`, with the palette's shared colours.
const PRIMER_DARK_ROLES: ColorRoles = ColorRoles {
    primary: Rgba::hex(0xadc6ff),
    on_primary: Rgba::hex(0x002e68),
    primary_container: Rgba::hex(0x0969da),
    on_primary_container: Rgba::hex(0xecefff),
    secondary: Rgba::hex(0x7cdb87),
    on_secondary: Rgba::hex(0x003912),
    secondary_container: Rgba::hex(0x02732d),
    on_secondary_container: Rgba::hex(0x95f69f),
    tertiary: Rgba::hex(0xd3bbff),
    on_tertiary: Rgba::hex(0x3f008d),
    tertiary_container: Rgba::hex(0x804edd),
    on_tertiary_container: Rgba::hex(0xf6ecff),
    error: Rgba::hex(0xffb3ae),
    on_error: Rgba::hex(0x68000c),
    error_container: Rgba::hex(0x930016),
    on_error_container: Rgba::hex(0xffdad7),
    background: Rgba::hex(0x0b141c),
    on_background: Rgba::hex(0xdae3ef),
    surface: Rgba::hex(0x0b141c),
    surface_dim: Rgba::hex(0x0b141c),
    surface_bright: Rgba::hex(0x313a43),
    surface_container_lowest: Rgba::hex(0x060f17),
    surface_container_low: Rgba::hex(0x141c25),
    surface_container: Rgba::hex(0x182029),
    surface_container_high: Rgba::hex(0x222b33),
    surface_container_highest: Rgba::hex(0x2d363e),
    on_surface: Rgba::hex(0xdae3ef),
    surface_variant: Rgba::hex(0x424753),
    on_surface_variant: Rgba::hex(0xc2c6d6),
    outline: Rgba::hex(0x8c909f),
    outline_variant: Rgba::hex(0x424753),
    inverse_surface: Rgba::hex(0xdae3ef),
    inverse_on_surface: Rgba::hex(0x29313a),
    inverse_primary: Rgba::hex(0x005bc0),
    accent: Rgba::hex(0x238636),
    success: Rgba::hex(0x1a7f37),
    warning: Rgba::hex(0xd97706),
    on_accent: WHITE,
    on_success: WHITE,
    on_warning: Rgba::hex(0x141c25),
};

/// `colors.light` of `design-system-obsidian.md`, with the palette's shared colours.
const OBSIDIAN_LIGHT_ROLES: ColorRoles = ColorRoles {
    primary: Rgba::hex(0x00236f),
    on_primary: Rgba::hex(0xffffff),
    primary_container: Rgba::hex(0x1e3a8a),
    on_primary_container: Rgba::hex(0x90a8ff),
    secondary: Rgba::hex(0xb32446),
    on_secondary: Rgba::hex(0xffffff),
    secondary_container: Rgba::hex(0xfe5e7a),
    on_secondary_container: Rgba::hex(0x63001e),
    tertiary: Rgba::hex(0x1d2b3e),
    on_tertiary: Rgba::hex(0xffffff),
    tertiary_container: Rgba::hex(0x334155),
    on_tertiary_container: Rgba::hex(0x9eadc5),
    error: Rgba::hex(0xb91c1c),
    on_error: Rgba::hex(0xffffff),
    error_container: Rgba::hex(0xffdad6),
    on_error_container: Rgba::hex(0x93000b),
    background: Rgba::hex(0xf5f5f7),
    on_background: Rgba::hex(0x111116),
    surface: Rgba::hex(0xf5f5f7),
    surface_dim: Rgba::hex(0xd5d5dc),
    surface_bright: Rgba::hex(0xffffff),
    surface_container_lowest: Rgba::hex(0xffffff),
    surface_container_low: Rgba::hex(0xefeff4),
    surface_container: Rgba::hex(0xe8e8ef),
    surface_container_high: Rgba::hex(0xe0e0e8),
    surface_container_highest: Rgba::hex(0xd7d7e0),
    on_surface: Rgba::hex(0x111116),
    surface_variant: Rgba::hex(0xe1e1ef),
    on_surface_variant: Rgba::hex(0x444651),
    outline: Rgba::hex(0x757682),
    outline_variant: Rgba::hex(0xc5c5d3),
    inverse_surface: Rgba::hex(0x1b1b21),
    inverse_on_surface: Rgba::hex(0xf2eff8),
    inverse_primary: Rgba::hex(0xb6c4ff),
    accent: Rgba::hex(0x9f1239),
    success: Rgba::hex(0x16a34a),
    warning: Rgba::hex(0xd97706),
    on_accent: WHITE,
    on_success: Rgba::hex(0x111116),
    on_warning: Rgba::hex(0x111116),
};

/// `colors.dark` of `design-system-obsidian.md`, with the palette's shared colours.
const OBSIDIAN_DARK_ROLES: ColorRoles = ColorRoles {
    primary: Rgba::hex(0xb6c4ff),
    on_primary: Rgba::hex(0x05297a),
    primary_container: Rgba::hex(0x1e3a8a),
    on_primary_container: Rgba::hex(0x90a8ff),
    secondary: Rgba::hex(0xffb2ba),
    on_secondary: Rgba::hex(0x670020),
    secondary_container: Rgba::hex(0x940532),
    on_secondary_container: Rgba::hex(0xff9da8),
    tertiary: Rgba::hex(0xb9c7e0),
    on_tertiary: Rgba::hex(0x233144),
    tertiary_container: Rgba::hex(0x334155),
    on_tertiary_container: Rgba::hex(0x9eadc5),
    error: Rgba::hex(0xffb4ab),
    on_error: Rgba::hex(0x690005),
    error_container: Rgba::hex(0x93000b),
    on_error_container: Rgba::hex(0xffdad6),
    background: Rgba::hex(0x040406),
    on_background: Rgba::hex(0xe3e1ea),
    surface: Rgba::hex(0x040406),
    surface_dim: Rgba::hex(0x040406),
    surface_bright: Rgba::hex(0x1e1e28),
    surface_container_lowest: Rgba::hex(0x020203),
    surface_container_low: Rgba::hex(0x0a0a0e),
    surface_container: Rgba::hex(0x101016),
    surface_container_high: Rgba::hex(0x16161e),
    surface_container_highest: Rgba::hex(0x1e1e28),
    on_surface: Rgba::hex(0xe3e1ea),
    surface_variant: Rgba::hex(0x272733),
    on_surface_variant: Rgba::hex(0xc5c5d3),
    outline: Rgba::hex(0x8f909d),
    outline_variant: Rgba::hex(0x272733),
    inverse_surface: Rgba::hex(0xe3e1ea),
    inverse_on_surface: Rgba::hex(0x1b1b21),
    inverse_primary: Rgba::hex(0x4059aa),
    accent: Rgba::hex(0x9f1239),
    success: Rgba::hex(0x16a34a),
    warning: Rgba::hex(0xd97706),
    on_accent: WHITE,
    on_success: Rgba::hex(0x111116),
    on_warning: Rgba::hex(0x111116),
};

/// `colors.light` of `design-system-teal-coral.md`, with the palette's shared colours.
const TEAL_CORAL_LIGHT_ROLES: ColorRoles = ColorRoles {
    primary: Rgba::hex(0x005c55),
    on_primary: Rgba::hex(0xffffff),
    primary_container: Rgba::hex(0x0f766e),
    on_primary_container: Rgba::hex(0xa3faef),
    secondary: Rgba::hex(0xba0035),
    on_secondary: Rgba::hex(0xffffff),
    secondary_container: Rgba::hex(0xe21e49),
    on_secondary_container: Rgba::hex(0xfffbff),
    tertiary: Rgba::hex(0x005683),
    on_tertiary: Rgba::hex(0xffffff),
    tertiary_container: Rgba::hex(0x006fa8),
    on_tertiary_container: Rgba::hex(0xdbecff),
    error: Rgba::hex(0xba1a1a),
    on_error: Rgba::hex(0xffffff),
    error_container: Rgba::hex(0xffdad5),
    on_error_container: Rgba::hex(0x930009),
    background: Rgba::hex(0xf8f9ff),
    on_background: Rgba::hex(0x0b1c30),
    surface: Rgba::hex(0xf8f9ff),
    surface_dim: Rgba::hex(0xcbdbf5),
    surface_bright: Rgba::hex(0xf8f9ff),
    surface_container_lowest: Rgba::hex(0xffffff),
    surface_container_low: Rgba::hex(0xeff4ff),
    surface_container: Rgba::hex(0xe5eeff),
    surface_container_high: Rgba::hex(0xdce9ff),
    surface_container_highest: Rgba::hex(0xd3e4fe),
    on_surface: Rgba::hex(0x0b1c30),
    surface_variant: Rgba::hex(0xd9e5e2),
    on_surface_variant: Rgba::hex(0x3e4947),
    outline: Rgba::hex(0x6e7977),
    outline_variant: Rgba::hex(0xbdc9c6),
    inverse_surface: Rgba::hex(0x213145),
    inverse_on_surface: Rgba::hex(0xeaf1ff),
    inverse_primary: Rgba::hex(0x80d5cb),
    accent: Rgba::hex(0xe11d48),
    success: Rgba::hex(0x16a34a),
    warning: Rgba::hex(0xd97706),
    on_accent: WHITE,
    on_success: Rgba::hex(0x0b1c30),
    on_warning: Rgba::hex(0x0b1c30),
};

/// `colors.dark` of `design-system-teal-coral.md`, with the palette's shared colours.
const TEAL_CORAL_DARK_ROLES: ColorRoles = ColorRoles {
    primary: Rgba::hex(0x80d5cb),
    on_primary: Rgba::hex(0x003733),
    primary_container: Rgba::hex(0x0f766e),
    on_primary_container: Rgba::hex(0xa3faef),
    secondary: Rgba::hex(0xffb3b6),
    on_secondary: Rgba::hex(0x68001a),
    secondary_container: Rgba::hex(0xcc003c),
    on_secondary_container: Rgba::hex(0xffdcdc),
    tertiary: Rgba::hex(0x93ccff),
    on_tertiary: Rgba::hex(0x003351),
    tertiary_container: Rgba::hex(0x006fa8),
    on_tertiary_container: Rgba::hex(0xdbecff),
    error: Rgba::hex(0xffb4ab),
    on_error: Rgba::hex(0x690004),
    error_container: Rgba::hex(0x930009),
    on_error_container: Rgba::hex(0xffdad5),
    background: Rgba::hex(0x031427),
    on_background: Rgba::hex(0xd3e4fe),
    surface: Rgba::hex(0x031427),
    surface_dim: Rgba::hex(0x031427),
    surface_bright: Rgba::hex(0x2a3a4f),
    surface_container_lowest: Rgba::hex(0x000f21),
    surface_container_low: Rgba::hex(0x0b1c30),
    surface_container: Rgba::hex(0x102034),
    surface_container_high: Rgba::hex(0x1b2b3f),
    surface_container_highest: Rgba::hex(0x26364a),
    on_surface: Rgba::hex(0xd3e4fe),
    surface_variant: Rgba::hex(0x3e4947),
    on_surface_variant: Rgba::hex(0xbdc9c6),
    outline: Rgba::hex(0x889391),
    outline_variant: Rgba::hex(0x3e4947),
    inverse_surface: Rgba::hex(0xd3e4fe),
    inverse_on_surface: Rgba::hex(0x213145),
    inverse_primary: Rgba::hex(0x006a63),
    accent: Rgba::hex(0xe11d48),
    success: Rgba::hex(0x16a34a),
    warning: Rgba::hex(0xd97706),
    on_accent: WHITE,
    on_success: Rgba::hex(0x0b1c30),
    on_warning: Rgba::hex(0x0b1c30),
};

/// The older colour names of [`ThemeColors`] (the daisyUI-style tokens of the removed
/// Solid stylesheet), derived from the roles of one palette and mode so that every
/// screen takes the palette at once while it still reads the old names (plan
/// new-design-v2, D2). The screens move to role names stage by stage; E9 removes
/// [`ThemeColors`]. "Card" is the surface of panels, cards and the window chrome:
/// `surface_container_lowest` in the light mode and `surface_container` in the dark one.
///
/// | Old name | Role |
/// | --- | --- |
/// | `favorite` | `accent` |
/// | `primary`, `primary_text` | `primary` |
/// | `primary_content` | `on_primary` |
/// | `secondary`, `secondary_content` | `secondary`, `on_secondary` |
/// | `accent`, `accent_content` | `accent`, `on_accent` |
/// | `neutral`, `neutral_content` | light: `inverse_surface`, `inverse_on_surface`; dark: `surface_container_lowest`, `on_surface` |
/// | `base_100`, `bg_2`, `surface_solid`, `window_chrome_bg` | card |
/// | `base_200`, `bg_0`, `bg_1` | `surface` (the application background) |
/// | `base_300`, `surface_raised` | `surface_container_high` |
/// | `surface_muted` | `surface_container_low` |
/// | `base_content` | `on_surface` |
/// | `text_muted` | `on_surface_variant` |
/// | `border_soft`, `border_strong`, `gallery_group_edge` | `outline_variant` |
/// | `info`, `info_content` | `tertiary`, `on_tertiary` |
/// | `success`, `warning` and their `*_content` | `success`, `warning`, `on_success`, `on_warning` |
/// | `error`, `error_content` | `error`, `on_error` |
/// | `media_gif_bg`, `media_gif_content` | `primary_container`, `on_primary_container` |
/// | `media_video_bg`, `media_video_content` | `secondary_container`, `on_secondary_container` |
/// | `gallery_group_bg` | `primary` at 16 % alpha |
/// | `tagator_suggestion_active_bg` | `primary` mixed 14 % over card |
/// | `tagator_suggestion_active_ring` | `primary` |
///
/// `neutral` is dark in both modes, as daisyUI's was: it is the backdrop of dialogs,
/// the scrim of the lightbox's side panel and the background of a fullscreen video,
/// and the dark mode's `inverse_surface` is light.
///
/// `border_strong` stays `outline_variant` like `border_soft` (the two were equal in
/// the stylesheet too): `outline` drew every field, scrollbar thumb and hovered tile
/// with a heavy line.
pub const fn derive_colors(roles: &ColorRoles, mode: ThemeName) -> ThemeColors {
    let (card, neutral, neutral_content) = match mode {
        ThemeName::Light => (
            roles.surface_container_lowest,
            roles.inverse_surface,
            roles.inverse_on_surface,
        ),
        ThemeName::Dark => (
            roles.surface_container,
            roles.surface_container_lowest,
            roles.on_surface,
        ),
    };
    ThemeColors {
        favorite: roles.accent,
        primary: roles.primary,
        primary_text: roles.primary,
        primary_content: roles.on_primary,
        secondary: roles.secondary,
        secondary_content: roles.on_secondary,
        accent: roles.accent,
        accent_content: roles.on_accent,
        neutral,
        neutral_content,
        base_100: card,
        base_200: roles.surface,
        base_300: roles.surface_container_high,
        base_content: roles.on_surface,
        info: roles.tertiary,
        info_content: roles.on_tertiary,
        success: roles.success,
        success_content: roles.on_success,
        warning: roles.warning,
        warning_content: roles.on_warning,
        error: roles.error,
        error_content: roles.on_error,
        media_gif_bg: roles.primary_container,
        media_gif_content: roles.on_primary_container,
        media_video_bg: roles.secondary_container,
        media_video_content: roles.on_secondary_container,
        text_muted: roles.on_surface_variant,
        border_soft: roles.outline_variant,
        border_strong: roles.outline_variant,
        gallery_group_bg: roles.primary.with_alpha_percent(16),
        gallery_group_edge: roles.outline_variant,
        bg_0: roles.surface,
        bg_1: roles.surface,
        bg_2: card,
        surface_solid: card,
        surface_muted: roles.surface_container_low,
        surface_raised: roles.surface_container_high,
        window_chrome_bg: card,
        tagator_suggestion_active_bg: roles.primary.mix_srgb(14, card),
        tagator_suggestion_active_ring: roles.primary,
    }
}

const INDIGO_LIGHT_COLORS: ThemeColors = derive_colors(&INDIGO_LIGHT_ROLES, ThemeName::Light);
const INDIGO_DARK_COLORS: ThemeColors = derive_colors(&INDIGO_DARK_ROLES, ThemeName::Dark);
const PRIMER_LIGHT_COLORS: ThemeColors = derive_colors(&PRIMER_LIGHT_ROLES, ThemeName::Light);
const PRIMER_DARK_COLORS: ThemeColors = derive_colors(&PRIMER_DARK_ROLES, ThemeName::Dark);
const OBSIDIAN_LIGHT_COLORS: ThemeColors = derive_colors(&OBSIDIAN_LIGHT_ROLES, ThemeName::Light);
const OBSIDIAN_DARK_COLORS: ThemeColors = derive_colors(&OBSIDIAN_DARK_ROLES, ThemeName::Dark);
const TEAL_CORAL_LIGHT_COLORS: ThemeColors =
    derive_colors(&TEAL_CORAL_LIGHT_ROLES, ThemeName::Light);
const TEAL_CORAL_DARK_COLORS: ThemeColors = derive_colors(&TEAL_CORAL_DARK_ROLES, ThemeName::Dark);

/// The shadows of one theme, resolved against its colours; `floating` and `popover`
/// differ between the modes.
macro_rules! shadows {
    ($roles:expr, $colors:expr, $floating:expr, $popover:expr) => {
        Shadows {
            // A field's edge (`border-outline-variant`) and, focused, a 2px `primary`
            // edge in its place, both inside the field (design v2, E4).
            field: &[Shadow::ring(true, 1.0, $roles.outline_variant)],
            field_focus: &[Shadow::ring(true, 2.0, $roles.primary)],
            topbar: &[Shadow::drop(1.0, 0.0, $colors.border_soft)],
            surface: &[],
            floating: $floating,
            popover: $popover,
            modal: &[Shadow::drop(16.0, 48.0, BLACK.with_alpha_percent(28))],
            control: &[Shadow::drop(1.0, 2.0, BLACK.with_alpha_percent(8))],
            tile: &[],
            tile_hover: &[Shadow::ring(false, 1.0, $colors.border_strong)],
            chip: &[],
        }
    };
}

/// The light mode: floating toolbars and menus take the design system's soft ambient
/// shadow, `0 8px 24px -4px` of the palette's ink (`on_surface`) at 8 %.
macro_rules! light_tokens {
    ($palette:expr, $roles:expr, $colors:expr) => {
        ThemeTokens {
            name: ThemeName::Light,
            palette: $palette,
            roles: $roles,
            colors: $colors,
            shadows: shadows!(
                $roles,
                $colors,
                &[Shadow::ambient(
                    8.0,
                    24.0,
                    -4.0,
                    $roles.on_surface.with_alpha_percent(8)
                )],
                &[Shadow::ambient(
                    8.0,
                    24.0,
                    -4.0,
                    $roles.on_surface.with_alpha_percent(8)
                )]
            ),
        }
    };
}

/// The dark mode: elevation is told by the container steps and hairline borders, so
/// the drop shadows stay modest.
macro_rules! dark_tokens {
    ($palette:expr, $roles:expr, $colors:expr) => {
        ThemeTokens {
            name: ThemeName::Dark,
            palette: $palette,
            roles: $roles,
            colors: $colors,
            shadows: shadows!(
                $roles,
                $colors,
                &[Shadow::drop(4.0, 16.0, BLACK.with_alpha_percent(12))],
                &[Shadow::drop(8.0, 24.0, BLACK.with_alpha_percent(20))]
            ),
        }
    };
}

/// Indigo, light.
pub const INDIGO_LIGHT: ThemeTokens =
    light_tokens!(Palette::Indigo, INDIGO_LIGHT_ROLES, INDIGO_LIGHT_COLORS);

/// Indigo, dark.
pub const INDIGO_DARK: ThemeTokens =
    dark_tokens!(Palette::Indigo, INDIGO_DARK_ROLES, INDIGO_DARK_COLORS);

/// Primer, light.
pub const PRIMER_LIGHT: ThemeTokens =
    light_tokens!(Palette::Primer, PRIMER_LIGHT_ROLES, PRIMER_LIGHT_COLORS);

/// Primer, dark.
pub const PRIMER_DARK: ThemeTokens =
    dark_tokens!(Palette::Primer, PRIMER_DARK_ROLES, PRIMER_DARK_COLORS);

/// Obsidian, light.
pub const OBSIDIAN_LIGHT: ThemeTokens = light_tokens!(
    Palette::Obsidian,
    OBSIDIAN_LIGHT_ROLES,
    OBSIDIAN_LIGHT_COLORS
);

/// Obsidian, dark.
pub const OBSIDIAN_DARK: ThemeTokens =
    dark_tokens!(Palette::Obsidian, OBSIDIAN_DARK_ROLES, OBSIDIAN_DARK_COLORS);

/// TealCoral, light.
pub const TEAL_CORAL_LIGHT: ThemeTokens = light_tokens!(
    Palette::TealCoral,
    TEAL_CORAL_LIGHT_ROLES,
    TEAL_CORAL_LIGHT_COLORS
);

/// TealCoral, dark.
pub const TEAL_CORAL_DARK: ThemeTokens = dark_tokens!(
    Palette::TealCoral,
    TEAL_CORAL_DARK_ROLES,
    TEAL_CORAL_DARK_COLORS
);

/// The default palette's light tokens.
pub const LIGHT: ThemeTokens = INDIGO_LIGHT;

/// The default palette's dark tokens.
pub const DARK: ThemeTokens = INDIGO_DARK;

/// `rounded` of the design system; the older names are aliases on the new scale
/// until the screens have moved (plan new-design-v2, E9).
pub const RADII: Radii = Radii {
    sm: 6.0,
    md: 12.0,
    lg: 16.0,
    xl: 24.0,
    full: 9999.0,
    selector: 6.0,
    field: 6.0,
    control: 6.0,
    box_: 16.0,
    tile: 16.0,
    surface: 16.0,
    panel: 16.0,
};

/// `motion` of the design system (plan new-design-v2, D20); the lightbox keeps its
/// own timings.
pub const MOTION: Motion = Motion {
    feedback: Duration::from_millis(120),
    entrance: Duration::from_millis(220),
    exit: Duration::from_millis(150),
    feedback_ease: CubicBezier::EASE_OUT,
    ease: CubicBezier {
        x1: 0.2,
        y1: 0.0,
        x2: 0.0,
        y2: 1.0,
    },
    exit_ease: CubicBezier {
        x1: 0.3,
        y1: 0.0,
        x2: 1.0,
        y2: 1.0,
    },
    lightbox_entrance: Duration::from_millis(75),
    lightbox_exit: Duration::from_millis(50),
};

pub const TYPOGRAPHY: Typography = Typography {
    sans: &[
        "Plus Jakarta Sans",
        "-apple-system",
        "BlinkMacSystemFont",
        "SF Pro Text",
        "Segoe UI Variable Text",
        "Segoe UI",
        "Noto Sans",
        "sans-serif",
    ],
    display: &["Sora", "Plus Jakarta Sans", "Noto Sans", "sans-serif"],
    mono: &["JetBrains Mono", "Noto Sans Mono", "monospace"],
    root_size: 16.0,
    root_line_height: 1.5,
    body_size: 13.0,
    // The older names, at the values of the design system's step where one corresponds.
    xs: TextStep::px(12.0, 16.0),
    sm: TextStep::px(13.0, 18.0),
    base: TextStep::px(13.0, 18.0),
    lg: TextStep::px(18.0, 28.0),
    xl: TextStep::px(20.0, 28.0),
    xxl: TextStep::px(24.0, 32.0),
    // The design system's steps (D8).
    label_sm: TextStep::px(11.0, 14.0),
    label_md: TextStep::px(12.0, 16.0),
    label_lg: TextStep::px(14.0, 20.0),
    body_sm: TextStep::px(13.0, 18.0),
    body_md: TextStep::px(14.0, 20.0),
    title: TextStep::px(16.0, 24.0),
    heading_section: TextStep::px(20.0, 28.0),
    heading_page: TextStep::px(24.0, 32.0),
    mono_sm: TextStep::px(12.0, 16.0),
    h1_size: 24.0,
    h2_size: 18.0,
    heading_weight: 600.0,
    weight_medium: 500.0,
    weight_semibold: 600.0,
    weight_bold: 700.0,
};
