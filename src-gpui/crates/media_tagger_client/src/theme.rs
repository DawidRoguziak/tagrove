//! Theme tokens of design v2 (`docs/design/`, plan new-design-v2) as Rust constants:
//! four palettes ([`Palette`]), each in a light and a dark mode ([`ThemeName`]), with
//! Material-3 colour roles ([`ColorRoles`]), and the radii, shadows, motion and type
//! scale shared by all of them.
//!
//! The colour YAML of `docs/design/design-system-*.md` is canonical:
//! `theme/design_yaml_tests.rs` reads it and fails when `theme/tokens.rs` differs.
//! [`ThemeColors`] keeps the older names of the Solid stylesheet until the screens
//! have moved to role names (D2); its colours are derived from the roles
//! ([`tokens::derive_colors`] holds the mapping).

mod tokens;

#[cfg(test)]
mod design_yaml_tests;

use std::time::Duration;

pub use tokens::{
    derive_colors, DARK, INDIGO_DARK, INDIGO_LIGHT, LIGHT, MOTION, OBSIDIAN_DARK, OBSIDIAN_LIGHT,
    PRIMER_DARK, PRIMER_LIGHT, RADII, TEAL_CORAL_DARK, TEAL_CORAL_LIGHT, TYPOGRAPHY,
};

/// An sRGB colour with alpha, 8 bits per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    /// 255 is opaque.
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    /// The opaque colour `0xRRGGBB` (`#rrggbb` in CSS).
    pub const fn hex(rgb: u32) -> Self {
        Self {
            r: (rgb >> 16) as u8,
            g: (rgb >> 8) as u8,
            b: rgb as u8,
            a: 0xff,
        }
    }

    /// This colour with the alpha `percent` / 100, rounded to 8 bits:
    /// `color-mix(in srgb, <colour> <percent>%, transparent)` and
    /// `rgb(r g b / <percent>%)` of an opaque colour.
    pub const fn with_alpha_percent(self, percent: u8) -> Self {
        Self {
            a: percent_of_255(percent),
            ..self
        }
    }

    /// `color-mix(in srgb, self <percent>%, other)` of two opaque colours, each channel
    /// rounded to 8 bits.
    pub const fn mix_srgb(self, percent: u8, other: Self) -> Self {
        const fn channel(a: u8, b: u8, percent: u8) -> u8 {
            let weighted = a as u32 * percent as u32 + b as u32 * (100 - percent as u32);
            ((weighted + 50) / 100) as u8
        }
        Self {
            r: channel(self.r, other.r, percent),
            g: channel(self.g, other.g, percent),
            b: channel(self.b, other.b, percent),
            a: 0xff,
        }
    }

    /// The lighter shade WebKit draws a scrollbar's thumb in under the pointer
    /// (`Color::lightened`): every channel times `min(1, v + 0.33) / v`, where `v` is the
    /// largest channel as 0..=1. Black has no such shade and stays black.
    pub fn lightened(self) -> Self {
        let largest = self.r.max(self.g).max(self.b);
        if largest == 0 {
            return self;
        }
        let v = f32::from(largest) / 255.0;
        let multiplier = (v + 0.33).min(1.0) / v;
        let channel = |value: u8| (f32::from(value) * multiplier).round().min(255.0) as u8;
        Self {
            r: channel(self.r),
            g: channel(self.g),
            b: channel(self.b),
            a: self.a,
        }
    }

    /// `0xRRGGBB`, without alpha.
    pub const fn to_rgb_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | self.b as u32
    }

    /// `0xRRGGBBAA`, the argument of `gpui::rgba`.
    pub const fn to_rgba_u32(self) -> u32 {
        (self.to_rgb_u32() << 8) | self.a as u32
    }

    pub const fn is_opaque(self) -> bool {
        self.a == 0xff
    }
}

/// `percent`% of 255, rounded half up (CSS keeps the exact value; 8 bits is what a
/// renderer draws).
const fn percent_of_255(percent: u8) -> u8 {
    ((255 * percent as u32 + 50) / 100) as u8
}

/// The mode of a theme, light or dark: the stored `theme` preference. Dark is the
/// default, as in the Solid frontend (`readInitialTheme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeName {
    Light,
    #[default]
    Dark,
}

impl ThemeName {
    pub const ALL: [Self; 2] = [Self::Light, Self::Dark];

    /// The value of the stored preference.
    pub const fn css_name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// The theme named exactly `name` (`readInitialTheme` accepts nothing else).
    pub fn from_css_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.css_name() == name)
    }
}

/// The colour palettes of design v2, one file each in `docs/design/`. Indigo is the
/// default (plan new-design-v2, D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Palette {
    /// Indigo + Amber.
    #[default]
    Indigo,
    /// GitHub Primer.
    Primer,
    /// Obsidian OLED.
    Obsidian,
    /// Teal Coral.
    TealCoral,
}

impl Palette {
    pub const ALL: [Self; 4] = [Self::Indigo, Self::Primer, Self::Obsidian, Self::TealCoral];

    /// The value of the stored `palette` preference and the name of its design file
    /// (`docs/design/design-system-<name>.md`).
    pub const fn css_name(self) -> &'static str {
        match self {
            Self::Indigo => "indigo",
            Self::Primer => "primer",
            Self::Obsidian => "obsidian",
            Self::TealCoral => "teal-coral",
        }
    }

    /// The palette named exactly `name`.
    pub fn from_css_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|palette| palette.css_name() == name)
    }

    /// The tokens of this palette in `mode`.
    pub const fn tokens(self, mode: ThemeName) -> &'static ThemeTokens {
        ThemeTokens::of(self, mode)
    }

    /// The locale key of the palette's name (the palette cards of the settings page,
    /// the `kit` board's switcher).
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Indigo => "settings.palette.indigo",
            Self::Primer => "settings.palette.primer",
            Self::Obsidian => "settings.palette.obsidian",
            Self::TealCoral => "settings.palette.tealCoral",
        }
    }
}

#[cfg(test)]
mod palette_label_tests {
    use super::Palette;
    use crate::i18n::{I18n, Language};

    /// Every palette has a name of its own in every language.
    #[test]
    fn every_palette_is_named_in_every_language() {
        for language in Language::ALL {
            let i18n = I18n::new(language);
            let names: Vec<String> = Palette::ALL
                .iter()
                .map(|palette| i18n.t(palette.label_key()))
                .collect();
            for (palette, name) in Palette::ALL.iter().zip(&names) {
                assert_ne!(name, palette.label_key(), "{language:?}");
                assert!(!name.trim().is_empty(), "{language:?}");
            }
            let mut unique = names.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), names.len(), "{language:?}: {names:?}");
        }
    }
}

/// What the application draws with: a palette in a mode. The default is the default
/// palette in the dark mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Theme {
    pub palette: Palette,
    pub mode: ThemeName,
}

impl Theme {
    /// Every palette in both modes, light before dark.
    pub const ALL: [Self; 8] = {
        let mut all = [Self::new(Palette::Indigo, ThemeName::Light); 8];
        let mut index = 0;
        while index < 8 {
            all[index] = Self::new(Palette::ALL[index / 2], ThemeName::ALL[index % 2]);
            index += 1;
        }
        all
    };

    pub const fn new(palette: Palette, mode: ThemeName) -> Self {
        Self { palette, mode }
    }

    pub const fn tokens(self) -> &'static ThemeTokens {
        ThemeTokens::of(self.palette, self.mode)
    }
}

impl From<ThemeName> for Theme {
    /// `mode` in the default palette.
    fn from(mode: ThemeName) -> Self {
        Self::new(Palette::default(), mode)
    }
}

/// Everything that differs between the themes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeTokens {
    pub name: ThemeName,
    pub palette: Palette,
    /// The colour roles of the design system; new code reads these.
    pub roles: ColorRoles,
    /// The older colour names, derived from [`Self::roles`] (D2).
    pub colors: ThemeColors,
    pub shadows: Shadows,
}

impl ThemeTokens {
    /// The tokens of `palette` in `mode`.
    pub const fn of(palette: Palette, mode: ThemeName) -> &'static Self {
        match (palette, mode) {
            (Palette::Indigo, ThemeName::Light) => &INDIGO_LIGHT,
            (Palette::Indigo, ThemeName::Dark) => &INDIGO_DARK,
            (Palette::Primer, ThemeName::Light) => &PRIMER_LIGHT,
            (Palette::Primer, ThemeName::Dark) => &PRIMER_DARK,
            (Palette::Obsidian, ThemeName::Light) => &OBSIDIAN_LIGHT,
            (Palette::Obsidian, ThemeName::Dark) => &OBSIDIAN_DARK,
            (Palette::TealCoral, ThemeName::Light) => &TEAL_CORAL_LIGHT,
            (Palette::TealCoral, ThemeName::Dark) => &TEAL_CORAL_DARK,
        }
    }

    /// The tokens of [`Theme::ALL`], in that order.
    pub const ALL: [&'static Self; 8] = [
        &INDIGO_LIGHT,
        &INDIGO_DARK,
        &PRIMER_LIGHT,
        &PRIMER_DARK,
        &OBSIDIAN_LIGHT,
        &OBSIDIAN_DARK,
        &TEAL_CORAL_LIGHT,
        &TEAL_CORAL_DARK,
    ];

    pub const fn theme(&self) -> Theme {
        Theme::new(self.palette, self.name)
    }

    /// The colour of a favourite drawn on its own, as an icon or text on a surface
    /// (plan new-design-v2, D22): the shared `accent` reads too faintly on the light
    /// surfaces, so the light mode takes the palette's `secondary`. `accent` stays the
    /// fill of a favourite that lies on a background of its own.
    pub const fn favorite_ink(&self) -> Rgba {
        match self.name {
            ThemeName::Light => self.roles.secondary,
            ThemeName::Dark => self.roles.accent,
        }
    }

    /// The scrim behind a dialog, before its alpha: a dark neutral in both modes, the
    /// light mode's `inverse_surface` and the dark mode's `surface_container_lowest`.
    pub const fn scrim(&self) -> Rgba {
        match self.name {
            ThemeName::Light => self.roles.inverse_surface,
            ThemeName::Dark => self.roles.surface_container_lowest,
        }
    }

    /// The shadow of a floating island (the gallery's header, the bulk dock; plan
    /// new-design-v2, D11): Tailwind's `shadow-xl` in the dark mode and `shadow-lg` in
    /// the light one.
    pub const fn island_shadow(&self) -> &'static [Shadow] {
        const BLACK_10: Rgba = Rgba::hex(0x000000).with_alpha_percent(10);
        const XL: [Shadow; 2] = [
            Shadow::ambient(20.0, 25.0, -5.0, BLACK_10),
            Shadow::ambient(8.0, 10.0, -6.0, BLACK_10),
        ];
        const LG: [Shadow; 2] = [
            Shadow::ambient(10.0, 15.0, -3.0, BLACK_10),
            Shadow::ambient(4.0, 6.0, -4.0, BLACK_10),
        ];
        match self.name {
            ThemeName::Light => &LG,
            ThemeName::Dark => &XL,
        }
    }

    /// The opaque fill of a floating island: `surface_container` in the dark mode,
    /// `surface_container_lowest` in the light one (D11).
    pub const fn island_fill(&self) -> Rgba {
        match self.name {
            ThemeName::Light => self.roles.surface_container_lowest,
            ThemeName::Dark => self.roles.surface_container,
        }
    }
}

/// The colour roles of one palette and mode, named as in the design system (Material 3):
/// the YAML of `docs/design/design-system-*.md`, `colors.light` or `colors.dark`, plus
/// the palette's shared `accent` (favourites), `success` and `warning`. The
/// `on_accent`, `on_success` and `on_warning` text colours are not in the YAML: each is
/// white or the palette's light `on_surface`, whichever reads better on the fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRoles {
    /// Primary actions: filled buttons, the active tab, focus rings, selection.
    pub primary: Rgba,
    /// Text and icons on `primary`.
    pub on_primary: Rgba,
    /// A quieter primary fill (the GIF badge).
    pub primary_container: Rgba,
    /// Text on `primary_container`.
    pub on_primary_container: Rgba,
    pub secondary: Rgba,
    pub on_secondary: Rgba,
    /// A quieter secondary fill (the video badge).
    pub secondary_container: Rgba,
    pub on_secondary_container: Rgba,
    pub tertiary: Rgba,
    pub on_tertiary: Rgba,
    pub tertiary_container: Rgba,
    pub on_tertiary_container: Rgba,
    pub error: Rgba,
    pub on_error: Rgba,
    pub error_container: Rgba,
    pub on_error_container: Rgba,
    pub background: Rgba,
    pub on_background: Rgba,
    /// The application background.
    pub surface: Rgba,
    pub surface_dim: Rgba,
    pub surface_bright: Rgba,
    pub surface_container_lowest: Rgba,
    pub surface_container_low: Rgba,
    /// `surface-container`, the middle step.
    pub surface_container: Rgba,
    pub surface_container_high: Rgba,
    pub surface_container_highest: Rgba,
    /// The default text colour.
    pub on_surface: Rgba,
    pub surface_variant: Rgba,
    /// Secondary text.
    pub on_surface_variant: Rgba,
    pub outline: Rgba,
    /// Hairline borders and dividers.
    pub outline_variant: Rgba,
    pub inverse_surface: Rgba,
    pub inverse_on_surface: Rgba,
    pub inverse_primary: Rgba,
    /// Favourites and highlights (shared by both modes of a palette).
    pub accent: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    /// Text on `accent` (not in the YAML).
    pub on_accent: Rgba,
    /// Text on `success` (not in the YAML).
    pub on_success: Rgba,
    /// Text on `warning` (not in the YAML).
    pub on_warning: Rgba,
}

impl ColorRoles {
    /// The roles of the YAML with their names there (`on-primary`, `surface-container`,
    /// …); the shared colours are listed apart by [`Self::shared_entries`].
    pub const fn yaml_entries(&self) -> [(&'static str, Rgba); 34] {
        [
            ("primary", self.primary),
            ("on-primary", self.on_primary),
            ("primary-container", self.primary_container),
            ("on-primary-container", self.on_primary_container),
            ("secondary", self.secondary),
            ("on-secondary", self.on_secondary),
            ("secondary-container", self.secondary_container),
            ("on-secondary-container", self.on_secondary_container),
            ("tertiary", self.tertiary),
            ("on-tertiary", self.on_tertiary),
            ("tertiary-container", self.tertiary_container),
            ("on-tertiary-container", self.on_tertiary_container),
            ("error", self.error),
            ("on-error", self.on_error),
            ("error-container", self.error_container),
            ("on-error-container", self.on_error_container),
            ("background", self.background),
            ("on-background", self.on_background),
            ("surface", self.surface),
            ("surface-dim", self.surface_dim),
            ("surface-bright", self.surface_bright),
            ("surface-container-lowest", self.surface_container_lowest),
            ("surface-container-low", self.surface_container_low),
            ("surface-container", self.surface_container),
            ("surface-container-high", self.surface_container_high),
            ("surface-container-highest", self.surface_container_highest),
            ("on-surface", self.on_surface),
            ("surface-variant", self.surface_variant),
            ("on-surface-variant", self.on_surface_variant),
            ("outline", self.outline),
            ("outline-variant", self.outline_variant),
            ("inverse-surface", self.inverse_surface),
            ("inverse-on-surface", self.inverse_on_surface),
            ("inverse-primary", self.inverse_primary),
        ]
    }

    /// `accent`, `success` and `warning` with their names in the YAML.
    pub const fn shared_entries(&self) -> [(&'static str, Rgba); 3] {
        [
            ("accent", self.accent),
            ("success", self.success),
            ("warning", self.warning),
        ]
    }
}

/// The colour tokens under the older names of the Solid stylesheet, derived from
/// [`ColorRoles`] ([`derive_colors`] has the table). Field docs name the CSS custom
/// property the name comes from; E9 of plan new-design-v2 removes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColors {
    /// `--color-favorite`
    pub favorite: Rgba,
    /// `--color-primary`
    pub primary: Rgba,
    /// `--color-primary-text`: primary as readable text on the base colours.
    pub primary_text: Rgba,
    /// `--color-primary-content`: text on `primary`.
    pub primary_content: Rgba,
    /// `--color-secondary`
    pub secondary: Rgba,
    /// `--color-secondary-content`
    pub secondary_content: Rgba,
    /// `--color-accent`
    pub accent: Rgba,
    /// `--color-accent-content`
    pub accent_content: Rgba,
    /// `--color-neutral`
    pub neutral: Rgba,
    /// `--color-neutral-content`
    pub neutral_content: Rgba,
    /// `--color-base-100`
    pub base_100: Rgba,
    /// `--color-base-200`
    pub base_200: Rgba,
    /// `--color-base-300`
    pub base_300: Rgba,
    /// `--color-base-content`: the default text colour.
    pub base_content: Rgba,
    /// `--color-info`
    pub info: Rgba,
    /// `--color-info-content`
    pub info_content: Rgba,
    /// `--color-success`
    pub success: Rgba,
    /// `--color-success-content`
    pub success_content: Rgba,
    /// `--color-warning`
    pub warning: Rgba,
    /// `--color-warning-content`
    pub warning_content: Rgba,
    /// `--color-error`
    pub error: Rgba,
    /// `--color-error-content`
    pub error_content: Rgba,
    /// `--media-gif-bg`: the GIF chip.
    pub media_gif_bg: Rgba,
    /// `--media-gif-content`
    pub media_gif_content: Rgba,
    /// `--media-video-bg`: the video chip.
    pub media_video_bg: Rgba,
    /// `--media-video-content`
    pub media_video_content: Rgba,
    /// `--text-muted`
    pub text_muted: Rgba,
    /// `--border-soft`
    pub border_soft: Rgba,
    /// `--border-strong`
    pub border_strong: Rgba,
    /// `--gallery-group-bg`: the band behind a media group in the gallery.
    pub gallery_group_bg: Rgba,
    /// `--gallery-group-edge`
    pub gallery_group_edge: Rgba,
    /// `--bg-0`
    pub bg_0: Rgba,
    /// `--bg-1`: the application background.
    pub bg_1: Rgba,
    /// `--bg-2`
    pub bg_2: Rgba,
    /// `--surface-solid`
    pub surface_solid: Rgba,
    /// `--surface-muted`
    pub surface_muted: Rgba,
    /// `--surface-raised`
    pub surface_raised: Rgba,
    /// `--window-chrome-bg`: the header and the window controls.
    pub window_chrome_bg: Rgba,
    /// `--tagator-suggestion-active-bg`: the active suggestion and settings link.
    pub tagator_suggestion_active_bg: Rgba,
    /// `--tagator-suggestion-active-ring`
    pub tagator_suggestion_active_ring: Rgba,
}

impl ThemeColors {
    /// Every colour with the name of the CSS custom property it is named after.
    pub const fn css_entries(&self) -> [(&'static str, Rgba); 40] {
        [
            ("--color-favorite", self.favorite),
            ("--color-primary", self.primary),
            ("--color-primary-text", self.primary_text),
            ("--color-primary-content", self.primary_content),
            ("--color-secondary", self.secondary),
            ("--color-secondary-content", self.secondary_content),
            ("--color-accent", self.accent),
            ("--color-accent-content", self.accent_content),
            ("--color-neutral", self.neutral),
            ("--color-neutral-content", self.neutral_content),
            ("--color-base-100", self.base_100),
            ("--color-base-200", self.base_200),
            ("--color-base-300", self.base_300),
            ("--color-base-content", self.base_content),
            ("--color-info", self.info),
            ("--color-info-content", self.info_content),
            ("--color-success", self.success),
            ("--color-success-content", self.success_content),
            ("--color-warning", self.warning),
            ("--color-warning-content", self.warning_content),
            ("--color-error", self.error),
            ("--color-error-content", self.error_content),
            ("--media-gif-bg", self.media_gif_bg),
            ("--media-gif-content", self.media_gif_content),
            ("--media-video-bg", self.media_video_bg),
            ("--media-video-content", self.media_video_content),
            ("--text-muted", self.text_muted),
            ("--border-soft", self.border_soft),
            ("--border-strong", self.border_strong),
            ("--gallery-group-bg", self.gallery_group_bg),
            ("--gallery-group-edge", self.gallery_group_edge),
            ("--bg-0", self.bg_0),
            ("--bg-1", self.bg_1),
            ("--bg-2", self.bg_2),
            ("--surface-solid", self.surface_solid),
            ("--surface-muted", self.surface_muted),
            ("--surface-raised", self.surface_raised),
            ("--window-chrome-bg", self.window_chrome_bg),
            (
                "--tagator-suggestion-active-bg",
                self.tagator_suggestion_active_bg,
            ),
            (
                "--tagator-suggestion-active-ring",
                self.tagator_suggestion_active_ring,
            ),
        ]
    }

    /// The colour of a CSS custom property such as `--color-base-200`.
    pub fn by_css_name(&self, name: &str) -> Option<Rgba> {
        self.css_entries()
            .into_iter()
            .find_map(|(css_name, color)| (css_name == name).then_some(color))
    }
}

/// The colour token `name` (a CSS custom property such as `--color-base-200`) of
/// `theme`.
pub fn color_token(theme: Theme, name: &str) -> Option<Rgba> {
    theme.tokens().colors.by_css_name(name)
}

/// One layer of a CSS `box-shadow`, lengths in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub inset: bool,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Rgba,
}

impl Shadow {
    /// An outer shadow.
    pub const fn drop(offset_y: f32, blur: f32, color: Rgba) -> Self {
        Self {
            inset: false,
            offset_x: 0.0,
            offset_y,
            blur,
            spread: 0.0,
            color,
        }
    }

    /// An outer shadow with a spread (`0 <offset_y> <blur> <spread>`); a negative spread
    /// keeps a soft shadow from showing beside the box.
    pub const fn ambient(offset_y: f32, blur: f32, spread: f32, color: Rgba) -> Self {
        Self {
            inset: false,
            offset_x: 0.0,
            offset_y,
            blur,
            spread,
            color,
        }
    }

    /// A ring of `width` drawn with `spread` (`0 0 0 <width>px`), inside the box when
    /// `inset`.
    pub const fn ring(inset: bool, width: f32, color: Rgba) -> Self {
        Self {
            inset,
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: width,
            color,
        }
    }
}

/// The box shadows of one theme; an empty list is `none`. Layers are in CSS order
/// (the first is drawn on top).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadows {
    /// `--field-shadow`: the border of text fields and selects.
    pub field: &'static [Shadow],
    /// `--field-shadow-focus`
    pub field_focus: &'static [Shadow],
    /// `--shadow-topbar`
    pub topbar: &'static [Shadow],
    /// `--shadow-surface`
    pub surface: &'static [Shadow],
    /// `--shadow-floating`
    pub floating: &'static [Shadow],
    /// `--shadow-popover`
    pub popover: &'static [Shadow],
    /// `--shadow-modal`
    pub modal: &'static [Shadow],
    /// `--shadow-control`
    pub control: &'static [Shadow],
    /// `--shadow-tile`
    pub tile: &'static [Shadow],
    /// `--shadow-tile-hover`
    pub tile_hover: &'static [Shadow],
    /// `--shadow-chip`
    pub chip: &'static [Shadow],
}

impl Shadows {
    /// Every shadow with the name of its CSS custom property.
    pub const fn css_entries(&self) -> [(&'static str, &'static [Shadow]); 11] {
        [
            ("--field-shadow", self.field),
            ("--field-shadow-focus", self.field_focus),
            ("--shadow-topbar", self.topbar),
            ("--shadow-surface", self.surface),
            ("--shadow-floating", self.floating),
            ("--shadow-popover", self.popover),
            ("--shadow-modal", self.modal),
            ("--shadow-control", self.control),
            ("--shadow-tile", self.tile),
            ("--shadow-tile-hover", self.tile_hover),
            ("--shadow-chip", self.chip),
        ]
    }
}

/// Corner radii in CSS pixels; the same in every theme. `sm` to `full` are the
/// design system's scale (`rounded`); the other fields are the older names, aliases on
/// that scale until the screens have moved (plan new-design-v2, E9).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii {
    /// Small controls: checkboxes, toggles, segments.
    pub sm: f32,
    /// Inputs and list rows (`DEFAULT` of the design system).
    pub md: f32,
    /// Cards, panels and gallery tiles.
    pub lg: f32,
    /// Dialogs.
    pub xl: f32,
    /// A pill: GPUI draws no radius larger than half the shorter side.
    pub full: f32,
    /// Old `--radius-selector`: `sm`.
    pub selector: f32,
    /// Old `--radius-field` (buttons, inputs, selects): `sm`.
    pub field: f32,
    /// Old `--radius-box` (cards, modals, alerts): `lg`.
    pub box_: f32,
    /// Old `--radius-tile` (gallery tiles and the media chip): `lg`.
    pub tile: f32,
    /// Old `--radius-control`: `sm`.
    pub control: f32,
    /// Old `--radius-surface`: `lg`.
    pub surface: f32,
    /// Old `--radius-panel`: `lg`.
    pub panel: f32,
}

/// A CSS `cubic-bezier(x1, y1, x2, y2)` easing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    /// CSS `linear`.
    pub const LINEAR: Self = Self {
        x1: 0.0,
        y1: 0.0,
        x2: 1.0,
        y2: 1.0,
    };
    /// CSS `ease-out`.
    pub const EASE_OUT: Self = Self {
        x1: 0.0,
        y1: 0.0,
        x2: 0.58,
        y2: 1.0,
    };

    /// The eased progress at `progress` (the x of the curve, clamped to 0..=1), as a
    /// browser computes a transition: the curve is solved for x and y is returned.
    pub fn sample(self, progress: f32) -> f32 {
        let x = progress.clamp(0.0, 1.0);
        if x == 0.0 || x == 1.0 {
            return x;
        }
        // B(t) = 3(1-t)²t·p1 + 3(1-t)t²·p2 + t³ for one coordinate.
        let curve = |t: f32, p1: f32, p2: f32| {
            let inverse = 1.0 - t;
            3.0 * inverse * inverse * t * p1 + 3.0 * inverse * t * t * p2 + t * t * t
        };
        // x(t) is monotonic for 0 <= x1, x2 <= 1, so bisection finds t.
        let (mut low, mut high) = (0.0_f32, 1.0_f32);
        let mut t = x;
        for _ in 0..32 {
            let at = curve(t, self.x1, self.x2);
            if (at - x).abs() < 1e-6 {
                break;
            }
            if at < x {
                low = t;
            } else {
                high = t;
            }
            t = (low + high) / 2.0;
        }
        curve(t, self.y1, self.y2)
    }
}

/// Animation timing. Motion never animates geometry, only opacity and colours
/// (docs/frontend/gpui-architecture.md).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// `state-change`: hover, press and colour changes.
    pub feedback: Duration,
    /// `surface-enter`: fading in.
    pub entrance: Duration,
    /// `surface-exit`: fading out.
    pub exit: Duration,
    /// The curve of `feedback` (`ease-out`).
    pub feedback_ease: CubicBezier,
    /// The curve of `entrance` (`cubic-bezier(0.2, 0, 0, 1)`), also used for the
    /// lightbox's backdrop.
    pub ease: CubicBezier,
    /// The curve of `exit` (`cubic-bezier(0.3, 0, 1, 1)`).
    pub exit_ease: CubicBezier,
    /// `--modal-entrance` of the lightbox backdrop, which replaces `entrance` there.
    pub lightbox_entrance: Duration,
    /// `--modal-exit` of the lightbox backdrop.
    pub lightbox_exit: Duration,
}

/// A step of the type scale: size in CSS pixels and line height as a multiple of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStep {
    pub size: f32,
    pub line_height: f32,
}

impl TextStep {
    /// The step of `size` with a line of `line_height` pixels, as the design system
    /// gives them (`body-sm`: 13/18).
    pub const fn px(size: f32, line_height: f32) -> Self {
        Self {
            size,
            line_height: line_height / size,
        }
    }

    /// The line height in CSS pixels.
    pub fn line_height_px(self) -> f32 {
        self.size * self.line_height
    }
}

/// Fonts and the type scale of design v2 (`docs/design/design-system-*.md`,
/// "Typography"; plan new-design-v2, D7 and D8). The named steps (`label_sm` …
/// `mono_sm`) are the design system's styles; the older Tailwind names (`xs` … `xxl`,
/// `h1_size`, `h2_size`) stay until the screens adopt the named steps, with the
/// values of the step they correspond to where there is one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    /// The family of the interface (Plus Jakarta Sans), in fallback order. The adapter
    /// registers the bundled fonts (`ui::fonts`).
    pub sans: &'static [&'static str],
    /// The family of headings and the product name (Sora), in fallback order.
    pub display: &'static [&'static str],
    /// Paths, dimensions, counts and shortcuts (JetBrains Mono).
    pub mono: &'static [&'static str],
    /// The size of `1rem`.
    pub root_size: f32,
    /// The line height of the window's root text style, as a multiple of its size.
    pub root_line_height: f32,
    /// The size of ordinary text: `body-sm`.
    pub body_size: f32,
    /// `text-xs`: `label-md`'s 12/16.
    pub xs: TextStep,
    /// `text-sm`: `body-sm`'s 13/18.
    pub sm: TextStep,
    /// `text-base`: `body-sm`'s 13/18.
    pub base: TextStep,
    /// `text-lg`, 18/28: no step of the design system, kept for the dialog headings
    /// until their screens move to `title` or `heading_section`.
    pub lg: TextStep,
    /// `text-xl`: `headline-md`'s 20/28.
    pub xl: TextStep,
    /// `text-2xl`: `headline-lg`'s 24/32.
    pub xxl: TextStep,
    /// `label-sm`, 11/14 at semibold: badges.
    pub label_sm: TextStep,
    /// `label-md`, 12/16 at semibold: labels.
    pub label_md: TextStep,
    /// `label-lg`, 14/20 at semibold: navigation links, buttons.
    pub label_lg: TextStep,
    /// `body-sm`, 13/18 at regular: ordinary text.
    pub body_sm: TextStep,
    /// `body-md`, 14/20 at regular.
    pub body_md: TextStep,
    /// `title-md`, 16/24 at semibold: titles inside a surface.
    pub title: TextStep,
    /// `headline-md`, 20/28 at the heading weight in the display family: the heading of
    /// a section.
    pub heading_section: TextStep,
    /// `headline-lg`, 24/32 at the heading weight in the display family: the heading of
    /// a page.
    pub heading_page: TextStep,
    /// `mono-sm`, 12/16 at medium in the mono family.
    pub mono_sm: TextStep,
    /// The size of a page heading (`h1`): `heading_page`.
    pub h1_size: f32,
    /// The size of a dialog heading (`h2`, `h3`), 18: kept until the dialogs move to
    /// the named steps.
    pub h2_size: f32,
    /// The weight of every heading, drawn in the display family.
    pub heading_weight: f32,
    /// Medium.
    pub weight_medium: f32,
    /// Semibold.
    pub weight_semibold: f32,
    /// Bold.
    pub weight_bold: f32,
}

#[cfg(test)]
mod tests {
    use super::{color_token, Palette, Rgba, Theme, ThemeName, ThemeTokens};

    #[test]
    fn colours_pack_as_rrggbb_and_rrggbbaa() {
        let color = Rgba::hex(0x141618);

        assert_eq!(
            color,
            Rgba {
                r: 0x14,
                g: 0x16,
                b: 0x18,
                a: 0xff
            }
        );
        assert_eq!(color.to_rgb_u32(), 0x141618);
        assert_eq!(color.to_rgba_u32(), 0x141618ff);
        assert!(color.is_opaque());
        assert_eq!(color.with_alpha_percent(25).to_rgba_u32(), 0x14161840);
        assert!(!Rgba::TRANSPARENT.is_opaque());
    }

    #[test]
    fn alpha_and_mixing_round_to_the_nearest_step() {
        let black = Rgba::hex(0x000000);
        let white = Rgba::hex(0xffffff);

        assert_eq!(black.with_alpha_percent(12).a, 31, "30.6");
        assert_eq!(black.with_alpha_percent(28).a, 71, "71.4");
        assert_eq!(black.with_alpha_percent(100).a, 255);
        assert_eq!(black.with_alpha_percent(0).a, 0);
        assert_eq!(
            white.mix_srgb(50, black),
            Rgba::hex(0x808080),
            "127.5 rounds up"
        );
        assert_eq!(white.mix_srgb(100, black), white);
        assert_eq!(white.mix_srgb(0, black), black);
    }

    #[test]
    fn theme_names_round_trip_and_dark_is_the_default() {
        for theme in ThemeName::ALL {
            assert_eq!(ThemeName::from_css_name(theme.css_name()), Some(theme));
        }
        assert_eq!(ThemeName::from_css_name("Dark"), None);
        assert_eq!(ThemeName::from_css_name("solarized"), None);
        assert_eq!(ThemeName::default(), ThemeName::Dark);
    }

    #[test]
    fn palettes_round_trip_and_indigo_is_the_default() {
        for palette in Palette::ALL {
            assert_eq!(Palette::from_css_name(palette.css_name()), Some(palette));
        }
        assert_eq!(
            Palette::ALL.map(Palette::css_name),
            ["indigo", "primer", "obsidian", "teal-coral"]
        );
        assert_eq!(Palette::from_css_name("Indigo"), None);
        assert_eq!(Palette::from_css_name("teal_coral"), None);
        assert_eq!(Palette::from_css_name(""), None);
        assert_eq!(Palette::default(), Palette::Indigo);
        assert_eq!(
            Theme::default(),
            Theme::new(Palette::Indigo, ThemeName::Dark)
        );
        assert_eq!(
            Theme::from(ThemeName::Light),
            Theme::new(Palette::Indigo, ThemeName::Light)
        );
    }

    #[test]
    fn every_theme_has_its_own_tokens() {
        assert_eq!(Theme::ALL.len(), 8);
        for (index, theme) in Theme::ALL.into_iter().enumerate() {
            let tokens = theme.tokens();
            assert_eq!((tokens.palette, tokens.name), (theme.palette, theme.mode));
            assert_eq!(tokens.theme(), theme);
            assert_eq!(tokens, ThemeTokens::ALL[index]);
            assert_eq!(tokens, theme.palette.tokens(theme.mode));
            for other in &Theme::ALL[index + 1..] {
                assert_ne!(other.tokens().roles, tokens.roles, "{theme:?} {other:?}");
            }
        }
        assert_eq!(super::LIGHT, *Theme::from(ThemeName::Light).tokens());
        assert_eq!(super::DARK, *Theme::from(ThemeName::Dark).tokens());
    }

    /// WCAG relative luminance of an opaque colour.
    fn luminance(color: Rgba) -> f64 {
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    }

    fn contrast(a: Rgba, b: Rgba) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The design system's text pairs reach 4.5:1 in every palette and mode: `on_surface`
    /// on the surface and every container step, `on_surface_variant` on the surface,
    /// each `on_*` on its own fill, and the older names the screens still read (text
    /// on the three bases, muted text on the first two, every `*-content` on its fill).
    /// The YAML is canonical, so a pair below 4.5:1 is listed in `KNOWN_BELOW` and
    /// reported rather than changed here. A listed pair that starts to pass fails the
    /// test, so the list cannot go stale.
    #[test]
    fn every_text_colour_meets_4_5_to_1_on_its_surfaces_in_every_palette() {
        const KNOWN_BELOW: &[(&str, &str, &str)] = &[];
        let mut failures = Vec::new();
        for tokens in ThemeTokens::ALL {
            let theme = format!("{} {}", tokens.palette.css_name(), tokens.name.css_name());
            let roles = &tokens.roles;
            let colors = &tokens.colors;
            let mut pairs: Vec<(&str, Rgba, &str, Rgba)> = Vec::new();
            for (surface, fill) in [
                ("surface", roles.surface),
                ("surface-container-lowest", roles.surface_container_lowest),
                ("surface-container-low", roles.surface_container_low),
                ("surface-container", roles.surface_container),
                ("surface-container-high", roles.surface_container_high),
                ("surface-container-highest", roles.surface_container_highest),
            ] {
                pairs.push(("on-surface", roles.on_surface, surface, fill));
            }
            for (text, fg, fill_name, fill) in [
                (
                    "on-surface-variant",
                    roles.on_surface_variant,
                    "surface",
                    roles.surface,
                ),
                (
                    "on-background",
                    roles.on_background,
                    "background",
                    roles.background,
                ),
                ("on-primary", roles.on_primary, "primary", roles.primary),
                (
                    "on-secondary",
                    roles.on_secondary,
                    "secondary",
                    roles.secondary,
                ),
                ("on-tertiary", roles.on_tertiary, "tertiary", roles.tertiary),
                ("on-error", roles.on_error, "error", roles.error),
                (
                    "on-primary-container",
                    roles.on_primary_container,
                    "primary-container",
                    roles.primary_container,
                ),
                (
                    "on-secondary-container",
                    roles.on_secondary_container,
                    "secondary-container",
                    roles.secondary_container,
                ),
                (
                    "on-error-container",
                    roles.on_error_container,
                    "error-container",
                    roles.error_container,
                ),
                (
                    "inverse-on-surface",
                    roles.inverse_on_surface,
                    "inverse-surface",
                    roles.inverse_surface,
                ),
                ("on-accent", roles.on_accent, "accent", roles.accent),
                ("on-success", roles.on_success, "success", roles.success),
                ("on-warning", roles.on_warning, "warning", roles.warning),
            ] {
                pairs.push((text, fg, fill_name, fill));
            }
            for text in ["--color-base-content", "--color-primary-text"] {
                for surface in ["--color-base-100", "--color-base-200", "--color-base-300"] {
                    let fg = colors.by_css_name(text).expect(text);
                    pairs.push((
                        text,
                        fg,
                        surface,
                        colors.by_css_name(surface).expect(surface),
                    ));
                }
            }
            for surface in ["--color-base-100", "--color-base-200"] {
                let fill = colors.by_css_name(surface).expect(surface);
                pairs.push(("--text-muted", colors.text_muted, surface, fill));
            }
            for (text, fill) in [
                ("--color-primary-content", "--color-primary"),
                ("--color-secondary-content", "--color-secondary"),
                ("--color-accent-content", "--color-accent"),
                ("--color-neutral-content", "--color-neutral"),
                ("--color-info-content", "--color-info"),
                ("--color-success-content", "--color-success"),
                ("--color-warning-content", "--color-warning"),
                ("--color-error-content", "--color-error"),
                ("--media-gif-content", "--media-gif-bg"),
                ("--media-video-content", "--media-video-bg"),
            ] {
                let fg = colors.by_css_name(text).expect(text);
                pairs.push((text, fg, fill, colors.by_css_name(fill).expect(fill)));
            }

            for (text, fg, surface, bg) in pairs {
                assert!(
                    fg.is_opaque() && bg.is_opaque(),
                    "{theme}: {text} on {surface}"
                );
                let ratio = contrast(fg, bg);
                let known = KNOWN_BELOW
                    .iter()
                    .any(|&(t, a, b)| t == theme && a == text && b == surface);
                match (ratio >= 4.5, known) {
                    (true, false) | (false, true) => {}
                    (false, false) => {
                        failures.push(format!("{theme}: {text} on {surface}: {ratio:.2}:1"))
                    }
                    (true, true) => failures.push(format!(
                        "{theme}: {text} on {surface} passes now ({ratio:.2}:1): drop it from KNOWN_BELOW"
                    )),
                }
            }
        }
        assert!(
            failures.is_empty(),
            "contrast below 4.5:1:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn colour_tokens_are_found_by_their_css_name() {
        assert_eq!(
            color_token(ThemeName::Dark.into(), "--color-base-200"),
            Some(Rgba::hex(0x13121b))
        );
        assert_eq!(
            color_token(ThemeName::Light.into(), "--color-base-200"),
            Some(Rgba::hex(0xfcf8ff))
        );
        assert_eq!(color_token(ThemeName::Dark.into(), "--color-base"), None);
        assert_eq!(color_token(ThemeName::Dark.into(), ""), None);
    }

    #[test]
    fn easing_curves_start_at_zero_end_at_one_and_follow_their_shape() {
        use super::{CubicBezier, MOTION};

        for curve in [
            CubicBezier::LINEAR,
            CubicBezier::EASE_OUT,
            MOTION.ease,
            MOTION.feedback_ease,
            MOTION.exit_ease,
        ] {
            assert_eq!(curve.sample(0.0), 0.0);
            assert_eq!(curve.sample(1.0), 1.0);
            assert_eq!(curve.sample(-1.0), 0.0);
            assert_eq!(curve.sample(2.0), 1.0);
            let mut previous = 0.0;
            for step in 1..=20 {
                let value = curve.sample(step as f32 / 20.0);
                assert!(value >= previous, "{curve:?} monotonic at {step}");
                previous = value;
            }
        }
        assert!((CubicBezier::LINEAR.sample(0.3) - 0.3).abs() < 1e-4);
        // ease-out and the entrance's cubic-bezier(0.2, 0, 0, 1) run ahead of linear,
        // the exit's cubic-bezier(0.3, 0, 1, 1) behind it.
        assert!(CubicBezier::EASE_OUT.sample(0.5) > 0.5);
        assert!(MOTION.ease.sample(0.5) > 0.8);
        assert!(MOTION.exit_ease.sample(0.5) < 0.4);
    }

    #[test]
    fn css_names_are_unique() {
        for tokens in ThemeTokens::ALL {
            let mut names: Vec<&str> = tokens
                .colors
                .css_entries()
                .iter()
                .map(|(name, _)| *name)
                .chain(tokens.shadows.css_entries().iter().map(|(name, _)| *name))
                .collect();
            let count = names.len();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), count, "{:?}", tokens.theme());
        }
    }

    /// D11: `shadow-xl` dark, `shadow-lg` light, on an opaque island fill.
    #[test]
    fn an_island_takes_the_shadow_and_fill_of_its_mode() {
        for tokens in ThemeTokens::ALL {
            let (offset, fill) = match tokens.name {
                ThemeName::Light => (10.0, tokens.roles.surface_container_lowest),
                ThemeName::Dark => (20.0, tokens.roles.surface_container),
            };
            assert_eq!(tokens.island_shadow()[0].offset_y, offset);
            assert_eq!(tokens.island_shadow().len(), 2);
            assert_eq!(tokens.island_fill(), fill);
            assert!(fill.is_opaque());
        }
    }
}
