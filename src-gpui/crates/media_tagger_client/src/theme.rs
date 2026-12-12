//! Theme tokens of Design System v3.1 — Precision Studio (`docs/design/tokens.yaml`,
//! ADR 0085) as Rust constants: four palettes ([`Palette`]), each in a light and a dark
//! mode ([`ThemeName`]), with Precision Studio colour roles ([`ColorRoles`]), structured
//! shadows ([`Shadows`]), and the radii, spacing, layout metrics, motion and type scale
//! shared by all of them.
//!
//! `docs/design/tokens.yaml` is canonical: `theme/design_yaml_tests.rs` reads it with
//! `include_str!` and fails when `theme/tokens.rs` differs.

mod tokens;

#[cfg(test)]
mod design_yaml_tests;

use std::time::Duration;

pub use tokens::{
    CONTROL_HEIGHTS, DARK, INDIGO_DARK, INDIGO_LIGHT, LAYOUT, LIGHT, MOTION, OBSIDIAN_DARK,
    OBSIDIAN_LIGHT, PRIMER_DARK, PRIMER_LIGHT, RADII, SPACING, TAG_CHIP_HEIGHTS, TEAL_CORAL_DARK,
    TEAL_CORAL_LIGHT, TYPOGRAPHY,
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

    /// The opaque colour `0xRRGGBB` (`#RRGGBB` in CSS).
    pub const fn hex(rgb: u32) -> Self {
        Self {
            r: (rgb >> 16) as u8,
            g: (rgb >> 8) as u8,
            b: rgb as u8,
            a: 0xff,
        }
    }

    /// The sRGB colour with alpha `0xRRGGBBAA` (`#RRGGBBAA`, matching `gpui::rgba`).
    #[allow(clippy::self_named_constructors)]
    pub const fn rgba(rgba: u32) -> Self {
        Self {
            r: (rgba >> 24) as u8,
            g: (rgba >> 16) as u8,
            b: (rgba >> 8) as u8,
            a: rgba as u8,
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

    /// Porter-Duff source-over composite of `self` over an opaque `background` in sRGB.
    pub const fn over(self, background: Self) -> Self {
        const fn channel(fg: u8, bg: u8, alpha: u8) -> u8 {
            let a = alpha as u32;
            let inv = 255 - a;
            ((fg as u32 * a + bg as u32 * inv + 127) / 255) as u8
        }
        Self {
            r: channel(self.r, background.r, self.a),
            g: channel(self.g, background.g, self.a),
            b: channel(self.b, background.b, self.a),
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
/// default.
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

    /// The theme named exactly `name`.
    pub fn from_css_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.css_name() == name)
    }
}

/// The four colour palettes of Precision Studio (`docs/design/tokens.yaml`). Indigo is
/// the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Palette {
    /// Indigo & Amber.
    #[default]
    Indigo,
    /// Primer.
    Primer,
    /// Obsidian.
    Obsidian,
    /// Teal & Coral.
    TealCoral,
}

impl Palette {
    pub const ALL: [Self; 4] = [Self::Indigo, Self::Primer, Self::Obsidian, Self::TealCoral];

    /// The value of the stored `palette` preference and the key under `palettes` in
    /// `docs/design/tokens.yaml`.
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

    /// The three preview swatches of this palette in `docs/design/tokens.yaml`.
    pub const fn swatches(self) -> [Rgba; 3] {
        match self {
            Self::Indigo => [
                Rgba::hex(0x5558e6),
                Rgba::hex(0xf59e0b),
                Rgba::hex(0x161820),
            ],
            Self::Primer => [
                Rgba::hex(0x1f6feb),
                Rgba::hex(0x3fb950),
                Rgba::hex(0x161b22),
            ],
            Self::Obsidian => [
                Rgba::hex(0x3b66f5),
                Rgba::hex(0xfb7185),
                Rgba::hex(0x08080b),
            ],
            Self::TealCoral => [
                Rgba::hex(0x14b8a6),
                Rgba::hex(0xfb7185),
                Rgba::hex(0x151d22),
            ],
        }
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
    /// The colour roles of Precision Studio.
    pub roles: ColorRoles,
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
}

/// The colour roles of one palette and mode, directly matching `palettes.<palette>.<mode>`
/// in `docs/design/tokens.yaml` (Design System v3.1 — Precision Studio, ADR 0085).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRoles {
    /// Main application / gallery canvas.
    pub bg_canvas: Rgba,
    /// Settings left rail, secondary chrome band (header row 2), modal footers.
    pub bg_sidebar: Rgba,
    /// Recessed input field, search bar, segmented track.
    pub bg_input: Rgba,
    /// Cards, row containers, primary header bar, modals.
    pub bg_surface: Rgba,
    /// Secondary buttons, active segmented thumb, popovers, bulk dock.
    pub bg_elevated: Rgba,
    /// Interactive hover fill.
    pub bg_hover: Rgba,
    /// Pressed / active track fill.
    pub bg_active: Rgba,
    /// Hairline dividers and quiet container edges.
    pub border_subtle: Rgba,
    /// Default control and card border.
    pub border_default: Rgba,
    /// Emphasised hover or active border.
    pub border_strong: Rgba,
    /// Primary text (WCAG AAA >= 7.0:1 on `bg_canvas` and `bg_surface`).
    pub text_primary: Rgba,
    /// Secondary body and helper text (WCAG AA >= 4.5:1).
    pub text_secondary: Rgba,
    /// Muted labels, timestamps and placeholders (WCAG AA >= 4.5:1).
    pub text_muted: Rgba,
    /// Solid primary CTA fill, active switch track, focus ring.
    pub accent: Rgba,
    /// Solid primary CTA hover / active fill.
    pub accent_hover: Rgba,
    /// High-contrast accent ink on surface, elevated and `accent_subtle`.
    pub accent_text: Rgba,
    /// Tinted accent fill for selected chips and active badges.
    pub accent_subtle: Rgba,
    /// Border of accent-tinted chips and active buttons.
    pub accent_border: Rgba,
    /// Text and icons on `accent` and `accent_hover` (>= 4.5:1).
    pub on_accent: Rgba,
    /// Favourite heart ink and icon on surface and `favorite_subtle`.
    pub favorite: Rgba,
    /// Tinted favourite fill.
    pub favorite_subtle: Rgba,
    /// Border of favourite-tinted toggles.
    pub favorite_border: Rgba,
    /// Success text and icon ink.
    pub success: Rgba,
    /// Tinted success fill.
    pub success_subtle: Rgba,
    /// Warning text and icon ink.
    pub warning: Rgba,
    /// Tinted warning fill.
    pub warning_subtle: Rgba,
    /// Readable danger ink/icon on surface, elevated and `danger_subtle`.
    pub danger: Rgba,
    /// Solid destructive CTA fill (always >= 4.5:1 with `on_danger`).
    pub danger_solid: Rgba,
    /// Solid destructive CTA hover fill (always >= 4.5:1 with `on_danger`).
    pub danger_solid_hover: Rgba,
    /// Tinted danger fill for negated tags and destructive alerts/buttons.
    pub danger_subtle: Rgba,
    /// Border of danger-tinted tags and buttons.
    pub danger_border: Rgba,
    /// Text and icons on `danger_solid` and `danger_solid_hover`.
    pub on_danger: Rgba,
    /// Modal backdrop scrim (with alpha baked in).
    pub scrim: Rgba,
    /// Opaque high-contrast tooltip fill.
    pub tooltip_bg: Rgba,
    /// Tooltip border.
    pub tooltip_border: Rgba,
    /// Tooltip primary text.
    pub tooltip_text: Rgba,
    /// 1px top specular highlight on solid primary / danger-solid CTAs.
    pub inset_shine: Rgba,
    /// Lightbox darkroom stage background.
    pub stage_bg: Rgba,
    /// Opaque floating control fill on the Lightbox stage.
    pub stage_control_bg: Rgba,
    /// Hover fill of floating controls on the Lightbox stage.
    pub stage_control_hover: Rgba,
    /// Border of floating controls on the Lightbox stage.
    pub stage_control_border: Rgba,
    /// Text and icon ink on floating Lightbox stage controls.
    pub stage_control_text: Rgba,
    /// Dark backdrop of the Lightbox video playback bar.
    pub stage_video_scrim: Rgba,
    /// Text and icon ink on the Lightbox video playback bar.
    pub stage_video_text: Rgba,
}

impl ColorRoles {
    /// Every colour role with its exact key in `docs/design/tokens.yaml`.
    pub const fn yaml_entries(&self) -> [(&'static str, Rgba); 44] {
        [
            ("bg-canvas", self.bg_canvas),
            ("bg-sidebar", self.bg_sidebar),
            ("bg-input", self.bg_input),
            ("bg-surface", self.bg_surface),
            ("bg-elevated", self.bg_elevated),
            ("bg-hover", self.bg_hover),
            ("bg-active", self.bg_active),
            ("border-subtle", self.border_subtle),
            ("border-default", self.border_default),
            ("border-strong", self.border_strong),
            ("text-primary", self.text_primary),
            ("text-secondary", self.text_secondary),
            ("text-muted", self.text_muted),
            ("accent", self.accent),
            ("accent-hover", self.accent_hover),
            ("accent-text", self.accent_text),
            ("accent-subtle", self.accent_subtle),
            ("accent-border", self.accent_border),
            ("on-accent", self.on_accent),
            ("favorite", self.favorite),
            ("favorite-subtle", self.favorite_subtle),
            ("favorite-border", self.favorite_border),
            ("success", self.success),
            ("success-subtle", self.success_subtle),
            ("warning", self.warning),
            ("warning-subtle", self.warning_subtle),
            ("danger", self.danger),
            ("danger-solid", self.danger_solid),
            ("danger-solid-hover", self.danger_solid_hover),
            ("danger-subtle", self.danger_subtle),
            ("danger-border", self.danger_border),
            ("on-danger", self.on_danger),
            ("scrim", self.scrim),
            ("tooltip-bg", self.tooltip_bg),
            ("tooltip-border", self.tooltip_border),
            ("tooltip-text", self.tooltip_text),
            ("inset-shine", self.inset_shine),
            ("stage-bg", self.stage_bg),
            ("stage-control-bg", self.stage_control_bg),
            ("stage-control-hover", self.stage_control_hover),
            ("stage-control-border", self.stage_control_border),
            ("stage-control-text", self.stage_control_text),
            ("stage-video-scrim", self.stage_video_scrim),
            ("stage-video-text", self.stage_video_text),
        ]
    }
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
    /// An outer shadow with explicit geometry.
    pub const fn new(offset_x: f32, offset_y: f32, blur: f32, spread: f32, color: Rgba) -> Self {
        Self {
            inset: false,
            offset_x,
            offset_y,
            blur,
            spread,
            color,
        }
    }

    /// An outer shadow (`0 <offset_y> <blur> 0`).
    pub const fn drop(offset_y: f32, blur: f32, color: Rgba) -> Self {
        Self::new(0.0, offset_y, blur, 0.0, color)
    }

    /// An outer shadow with a spread (`0 <offset_y> <blur> <spread>`).
    pub const fn ambient(offset_y: f32, blur: f32, spread: f32, color: Rgba) -> Self {
        Self::new(0.0, offset_y, blur, spread, color)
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

/// The structured elevation shadows of one theme, matching `shadows.{sm,md,lg}` in
/// `docs/design/tokens.yaml`. Layers are in CSS order (the first is drawn on top).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadows {
    /// Raised small controls (active segmented thumb, switch thumb, slider thumb).
    pub sm: &'static [Shadow],
    /// Floating surfaces (popovers, tooltips, floating dock, stage controls).
    pub md: &'static [Shadow],
    /// Modal dialogs.
    pub lg: &'static [Shadow],
}

/// Corner radii in CSS pixels (`radii` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii {
    /// 4px: kbd hint, micro badges, scrollbar thumb, search tag chips.
    pub xs: f32,
    /// 6px: buttons, text inputs, nav items, segmented thumb, tooltips.
    pub sm: f32,
    /// 8px: gallery tiles, cards, segmented shell, popovers, list rows.
    pub md: f32,
    /// 12px: modals, dialogs, floating bulk dock.
    pub lg: f32,
    /// 9999px: switch track/thumb, status dots, circular icon discs.
    pub full: f32,
}

/// Strict 4px spacing scale (`spacing` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    pub space_0: f32,
    pub space_1: f32,
    pub space_2: f32,
    pub space_3: f32,
    pub space_4: f32,
    pub space_5: f32,
    pub space_6: f32,
    pub space_8: f32,
    pub space_10: f32,
    pub space_12: f32,
}

/// Screen layout dimensions (`layout` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutMetrics {
    pub header_primary_height: f32,
    pub header_toolbar_height: f32,
    pub header_total_height: f32,
    pub header_padding_x: f32,
    pub gallery_inset_x: f32,
    pub gallery_inset_y: f32,
    pub gallery_gutter_default: f32,
    pub gallery_gutter_min: f32,
    pub gallery_gutter_max: f32,
    pub gallery_group_outset: f32,
    pub gallery_tile_aspect: &'static str,
    pub settings_sidebar_width: f32,
    pub settings_content_max_width: f32,
    pub settings_content_padding_x: f32,
    pub settings_content_padding_y: f32,
    pub lightbox_sidebar_width: f32,
    pub bulk_dock_bottom_offset: f32,
    pub bulk_dock_max_width: f32,
    pub tag_list_modal_width: f32,
    pub tag_editor_modal_width: f32,
    pub lightbox_delete_popover_width: f32,
}

/// Shared control heights (`control-heights` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlHeights {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
}

/// Tag chip heights across contexts (`tag-chip-heights` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TagChipHeights {
    pub search: f32,
    pub editor: f32,
    pub list: f32,
    pub row: f32,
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
    /// Precision Studio `ease-out`: `cubic-bezier(0.16, 1, 0.3, 1)`.
    pub const EASE_OUT: Self = Self {
        x1: 0.16,
        y1: 1.0,
        x2: 0.3,
        y2: 1.0,
    };
    /// Precision Studio `ease-in`: `cubic-bezier(0.4, 0, 1, 1)`.
    pub const EASE_IN: Self = Self {
        x1: 0.4,
        y1: 0.0,
        x2: 1.0,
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

/// Crisp Tactile Motion durations (`motion.durations` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionDurations {
    pub instant: Duration,
    pub press: Duration,
    pub micro: Duration,
    pub tooltip_enter: Duration,
    pub tooltip_exit: Duration,
    pub lightbox_enter: Duration,
    pub lightbox_exit: Duration,
    pub snappy: Duration,
    pub popover_enter: Duration,
    pub toast_enter: Duration,
    pub panel: Duration,
    pub disclosure_enter: Duration,
    pub disclosure_exit: Duration,
    pub idle_reveal: Duration,
    pub idle_fade: Duration,
    pub spinner: Duration,
}

/// Crisp Tactile Motion delays (`motion.delays` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionDelays {
    pub tooltip_cold: Duration,
    pub tooltip_warm: Duration,
    pub tooltip_cooldown: Duration,
    pub tooltip_focus: Duration,
    pub lightbox_idle: Duration,
    pub long_press_preview: Duration,
}

/// Crisp Tactile Motion easings (`motion.easings` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionEasings {
    pub out: CubicBezier,
    pub ease_in: CubicBezier,
    pub linear: CubicBezier,
}

/// Crisp Tactile Motion travel distances (`motion.distances` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionDistances {
    pub tooltip_slide_y: f32,
    pub popover_slide_y: f32,
    pub modal_slide_y: f32,
    pub toast_slide_y: f32,
    pub dock_slide_y: f32,
    pub sidebar_slide_x: f32,
    pub press_scale: f32,
}

/// Complete motion tokens (`motion` in `docs/design/tokens.yaml`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub durations: MotionDurations,
    pub delays: MotionDelays,
    pub easings: MotionEasings,
    pub distances: MotionDistances,
}

/// A step of the type scale: size in CSS pixels and line height as a multiple of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStep {
    pub size: f32,
    pub line_height: f32,
}

impl TextStep {
    /// The step of `size` with a line of `line_height` pixels (`body-md`: 13/19).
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

/// Fonts and the Precision Studio type scale (`typography` in `docs/design/tokens.yaml`).
///
/// Note on Stage 1a -> 1b transition: `sans` and `display` stay aligned with the
/// bundled font files registered in `media_tagger_gpui::ui::fonts` (`Plus Jakarta Sans`
/// and `Sora`) during Stage 1a so font registration tests stay green; Stage 1b switches
/// `sans` to `Inter` and removes `display`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    /// The interface UI family, in fallback order.
    pub sans: &'static [&'static str],
    /// Legacy heading family kept aligned with `ui/fonts.rs` until Stage 1b retires Sora.
    pub display: &'static [&'static str],
    /// Paths, dimensions, counts and shortcuts (`JetBrains Mono`).
    pub mono: &'static [&'static str],
    /// The size of `1rem`.
    pub root_size: f32,
    /// The line height of the window's root text style, as a multiple of its size.
    pub root_line_height: f32,
    /// The size of ordinary text (`body-md`: 13 px).
    pub body_size: f32,
    /// `page-title`: 20/26 at semibold (600).
    pub page_title: TextStep,
    /// `section-title`: 15/20 at semibold (600).
    pub section_title: TextStep,
    /// `card-title`: 14/20 at semibold (600).
    pub card_title: TextStep,
    /// `body-md`: 13/19 at regular (400).
    pub body_md: TextStep,
    /// `body-sm`: 12/17 at regular (400).
    pub body_sm: TextStep,
    /// `label-md`: 13/18 at medium (500).
    pub label_md: TextStep,
    /// `label-sm`: 12/16 at medium (500).
    pub label_sm: TextStep,
    /// `label-xs`: 11/14 at semibold (600).
    pub label_xs: TextStep,
    /// `mono-md`: 12/17 at regular (400), tabular numbers.
    pub mono_md: TextStep,
    /// `mono-sm`: 11/15 at medium (500), tabular numbers.
    pub mono_sm: TextStep,
    /// Heading weight (600).
    pub heading_weight: f32,
    /// Medium (500).
    pub weight_medium: f32,
    /// Semibold (600).
    pub weight_semibold: f32,
    /// Bold (700).
    pub weight_bold: f32,
}

#[cfg(test)]
mod tests {
    use super::{Palette, Rgba, Theme, ThemeName, ThemeTokens};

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

        let alpha = Rgba::rgba(0x4f46e51a);
        assert_eq!(
            alpha,
            Rgba {
                r: 0x4f,
                g: 0x46,
                b: 0xe5,
                a: 0x1a
            }
        );
        assert_eq!(alpha.to_rgba_u32(), 0x4f46e51a);
        assert!(!alpha.is_opaque());
        assert_eq!(Rgba::rgba(0x141618ff), color);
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

        assert_eq!(Rgba::rgba(0x00000000).over(white), white);
        assert_eq!(Rgba::rgba(0x123456ff).over(white), Rgba::hex(0x123456));
        assert_eq!(Rgba::rgba(0x00000080).over(white), Rgba::hex(0x7f7f7f));
    }

    #[test]
    fn mixing_weighs_both_colours_and_rounds_each_channel() {
        // 25 % of #204080 and 75 % of #ff8000, a channel at a time:
        // 32 x .25 + 255 x .75 = 199.25, 64 x .25 + 128 x .75 = 112, 128 x .25 = 32.
        assert_eq!(
            Rgba::hex(0x204080).mix_srgb(25, Rgba::hex(0xff8000)),
            Rgba::hex(0xc77020)
        );
        // 85 x .6 + 170 x .4 = 119, 10 x .6 + 3 x .4 = 7.2, 1 x .6 + 0 = 0.6.
        assert_eq!(
            Rgba::hex(0x550a01).mix_srgb(60, Rgba::hex(0xaa0300)),
            Rgba::hex(0x770701)
        );
        assert!(Rgba::hex(0x204080)
            .mix_srgb(25, Rgba::hex(0xff8000))
            .is_opaque());
    }

    /// WebKit's `Color::lightened`: the largest channel goes up by 0.33 of the range
    /// (to the top at most) and the others by the same factor.
    #[test]
    fn a_lightened_colour_raises_its_largest_channel_by_a_third_of_the_range() {
        assert_eq!(Rgba::hex(0x000000).lightened(), Rgba::hex(0x000000));
        assert_eq!(
            Rgba::TRANSPARENT.lightened(),
            Rgba::TRANSPARENT,
            "black keeps its alpha"
        );

        // 128 / 255 + 0.33 is 0.832, short of the top: 128 becomes 212 (212.1), and
        // 64 and 32 follow by the same factor, 1.657: 106 (106.1) and 53 (53.0).
        let middle = Rgba::hex(0x804020).lightened();
        assert_eq!(middle, Rgba::hex(0xd46a35));
        assert!(middle.is_opaque());

        // 192 / 255 + 0.33 is above 1: 192 becomes 255 and the others by 255 / 192:
        // 128 becomes 170 and 64 becomes 85.
        assert_eq!(Rgba::hex(0xc08040).lightened(), Rgba::hex(0xffaa55));
        assert_eq!(Rgba::hex(0xffffff).lightened(), Rgba::hex(0xffffff));

        // The alpha stays.
        let translucent = Rgba::hex(0x804020).with_alpha_percent(50);
        assert_eq!(translucent.a, 128);
        assert_eq!(
            translucent.lightened(),
            Rgba::hex(0xd46a35).with_alpha_percent(50)
        );
        assert_eq!(translucent.lightened().a, 128);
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

    /// Precision Studio v3.1 WCAG contrast guarantees across all 8 themes:
    /// - AAA (>= 7.0:1): `text_primary` on `bg_canvas` and `bg_surface`.
    /// - AA (>= 4.5:1): `text_primary` on `bg_sidebar`/`bg_input`/`bg_elevated`/`bg_hover`;
    ///   `text_secondary` and `text_muted` on `bg_canvas`/`bg_surface`/`bg_elevated`/`bg_sidebar`;
    ///   `on_accent` on `accent` and `accent_hover`;
    ///   `on_danger` on `danger_solid` and `danger_solid_hover`;
    ///   `accent_text`, `favorite` and `danger` on their `*-subtle` pills composited over
    ///   `bg_surface`;
    ///   `tooltip_text` on `tooltip_bg`;
    ///   `stage_control_text` on `stage_control_bg`/`stage_control_hover`;
    ///   `stage_video_text` on `stage_video_scrim` composited over `stage_bg`.
    #[test]
    fn every_text_colour_meets_wcag_aa_and_aaa_in_every_palette() {
        let mut failures = Vec::new();
        for tokens in ThemeTokens::ALL {
            let theme = format!("{} {}", tokens.palette.css_name(), tokens.name.css_name());
            let r = &tokens.roles;

            let aaa_pairs = [
                ("text-primary", r.text_primary, "bg-canvas", r.bg_canvas),
                ("text-primary", r.text_primary, "bg-surface", r.bg_surface),
            ];
            for (text, fg, surface, bg) in aaa_pairs {
                assert!(
                    fg.is_opaque() && bg.is_opaque(),
                    "{theme}: {text} on {surface}"
                );
                let ratio = contrast(fg, bg);
                if ratio < 7.0 {
                    failures.push(format!(
                        "{theme}: {text} on {surface}: {ratio:.2}:1 (expected >= 7.0:1 AAA)"
                    ));
                }
            }

            let aa_pairs = [
                ("text-primary", r.text_primary, "bg-sidebar", r.bg_sidebar),
                ("text-primary", r.text_primary, "bg-input", r.bg_input),
                ("text-primary", r.text_primary, "bg-elevated", r.bg_elevated),
                ("text-primary", r.text_primary, "bg-hover", r.bg_hover),
                ("text-secondary", r.text_secondary, "bg-canvas", r.bg_canvas),
                (
                    "text-secondary",
                    r.text_secondary,
                    "bg-surface",
                    r.bg_surface,
                ),
                (
                    "text-secondary",
                    r.text_secondary,
                    "bg-elevated",
                    r.bg_elevated,
                ),
                (
                    "text-secondary",
                    r.text_secondary,
                    "bg-sidebar",
                    r.bg_sidebar,
                ),
                ("text-muted", r.text_muted, "bg-canvas", r.bg_canvas),
                ("text-muted", r.text_muted, "bg-surface", r.bg_surface),
                ("text-muted", r.text_muted, "bg-elevated", r.bg_elevated),
                ("text-muted", r.text_muted, "bg-sidebar", r.bg_sidebar),
                ("on-accent", r.on_accent, "accent", r.accent),
                ("on-accent", r.on_accent, "accent-hover", r.accent_hover),
                ("on-danger", r.on_danger, "danger-solid", r.danger_solid),
                (
                    "on-danger",
                    r.on_danger,
                    "danger-solid-hover",
                    r.danger_solid_hover,
                ),
                (
                    "accent-text",
                    r.accent_text,
                    "accent-subtle over bg-surface",
                    r.accent_subtle.over(r.bg_surface),
                ),
                (
                    "favorite",
                    r.favorite,
                    "favorite-subtle over bg-surface",
                    r.favorite_subtle.over(r.bg_surface),
                ),
                (
                    "danger",
                    r.danger,
                    "danger-subtle over bg-surface",
                    r.danger_subtle.over(r.bg_surface),
                ),
                ("tooltip-text", r.tooltip_text, "tooltip-bg", r.tooltip_bg),
                (
                    "stage-control-text",
                    r.stage_control_text,
                    "stage-control-bg",
                    r.stage_control_bg,
                ),
                (
                    "stage-control-text",
                    r.stage_control_text,
                    "stage-control-hover",
                    r.stage_control_hover,
                ),
                (
                    "stage-video-text",
                    r.stage_video_text,
                    "stage-video-scrim over stage-bg",
                    r.stage_video_scrim.over(r.stage_bg),
                ),
            ];
            for (text, fg, surface, bg) in aa_pairs {
                assert!(
                    fg.is_opaque() && bg.is_opaque(),
                    "{theme}: {text} on {surface}"
                );
                let ratio = contrast(fg, bg);
                if ratio < 4.5 {
                    failures.push(format!(
                        "{theme}: {text} on {surface}: {ratio:.2}:1 (expected >= 4.5:1 AA)"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "contrast failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn easing_curves_start_at_zero_end_at_one_and_follow_their_shape() {
        use super::{CubicBezier, MOTION};

        for curve in [
            CubicBezier::LINEAR,
            CubicBezier::EASE_OUT,
            CubicBezier::EASE_IN,
            MOTION.easings.out,
            MOTION.easings.ease_in,
            MOTION.easings.linear,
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
        assert!(MOTION.easings.out.sample(0.5) > 0.8);
        assert!(MOTION.easings.ease_in.sample(0.5) < 0.4);
    }
}
