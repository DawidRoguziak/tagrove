//! `UiChip`: a small pill label, as the media kind on a gallery tile (design v2, D13).

use crate::theme::{Rgba, ThemeTokens, RADII, TYPOGRAPHY};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ChipTone {
    #[default]
    Default,
    Video,
    Gif,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChipVisuals {
    pub background: Rgba,
    /// The 1px edge; the fill's colour, so a chip has no visible edge of its own.
    pub border: Rgba,
    pub text: Rgba,
    /// `px-2.5`
    pub padding_x: f32,
    /// `py-0.5`
    pub padding_y: f32,
    /// A pill.
    pub radius: f32,
    /// `label-sm`: 11/14 at semibold.
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: f32,
    /// The label is drawn in capitals (the badges' `uppercase`).
    pub uppercase: bool,
}

pub fn chip_visuals(tokens: &ThemeTokens, tone: ChipTone) -> ChipVisuals {
    let roles = &tokens.roles;
    let (background, text) = match tone {
        ChipTone::Video => (roles.secondary_container, roles.on_secondary_container),
        ChipTone::Gif => (roles.primary_container, roles.on_primary_container),
        ChipTone::Default => (roles.surface_container_high, roles.on_surface_variant),
    };
    ChipVisuals {
        background,
        border: background,
        text,
        padding_x: 10.0,
        padding_y: 2.0,
        radius: RADII.full,
        font_size: TYPOGRAPHY.label_sm.size,
        line_height: TYPOGRAPHY.label_sm.line_height_px(),
        font_weight: TYPOGRAPHY.weight_semibold,
        uppercase: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    /// The badges of the gallery mockups: `px-2.5 py-0.5 rounded-full font-label
    /// text-label-sm`, GIF on `primary-container`, video on `secondary-container`.
    #[test]
    fn each_tone_uses_its_container_role() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let video = chip_visuals(tokens, ChipTone::Video);
            assert_eq!(
                (video.background, video.border, video.text),
                (
                    roles.secondary_container,
                    roles.secondary_container,
                    roles.on_secondary_container
                )
            );
            let gif = chip_visuals(tokens, ChipTone::Gif);
            assert_eq!(
                (gif.background, gif.border, gif.text),
                (
                    roles.primary_container,
                    roles.primary_container,
                    roles.on_primary_container
                )
            );
            let plain = chip_visuals(tokens, ChipTone::Default);
            assert_eq!(plain.background, roles.surface_container_high);
            assert_eq!(plain.text, roles.on_surface_variant);
            assert_eq!(
                (plain.padding_x, plain.padding_y, plain.radius),
                (10.0, 2.0, RADII.full)
            );
            assert_eq!(
                (plain.font_size, plain.line_height, plain.font_weight),
                (11.0, 14.0, 600.0)
            );
            assert!(plain.uppercase && gif.uppercase && video.uppercase);
        }
    }
}
