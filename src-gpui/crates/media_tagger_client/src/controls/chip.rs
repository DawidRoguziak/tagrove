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
    /// Height of the dark pill badge (`18px`).
    pub height: f32,
    /// `px: 6px`
    pub padding_x: f32,
    /// `py: 0px` (centered inside `18px` height)
    pub padding_y: f32,
    /// `RADII.xs` (`4px`).
    pub radius: f32,
    /// `mono-sm`: 11/15 at semibold.
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: f32,
    /// Drawn in JetBrains Mono (`mono-sm`) for crisp media badges and video durations.
    pub mono: bool,
    /// The label is drawn in capitals (the badges' `uppercase`).
    pub uppercase: bool,
}

pub fn chip_visuals(tokens: &ThemeTokens, tone: ChipTone) -> ChipVisuals {
    let roles = &tokens.roles;
    let (background, text) = match tone {
        ChipTone::Video | ChipTone::Gif => (roles.stage_video_scrim, roles.stage_video_text),
        ChipTone::Default => (roles.bg_elevated, roles.text_secondary),
    };
    ChipVisuals {
        background,
        border: background,
        text,
        height: 18.0,
        padding_x: 6.0,
        padding_y: 0.0,
        radius: RADII.xs,
        font_size: TYPOGRAPHY.mono_sm.size,
        line_height: TYPOGRAPHY.mono_sm.line_height_px(),
        font_weight: TYPOGRAPHY.weight_semibold,
        mono: true,
        uppercase: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn each_tone_uses_its_container_role() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let video = chip_visuals(tokens, ChipTone::Video);
            assert_eq!(
                (video.background, video.border, video.text),
                (
                    roles.stage_video_scrim,
                    roles.stage_video_scrim,
                    roles.stage_video_text
                )
            );
            let gif = chip_visuals(tokens, ChipTone::Gif);
            assert_eq!(
                (gif.background, gif.border, gif.text),
                (
                    roles.stage_video_scrim,
                    roles.stage_video_scrim,
                    roles.stage_video_text
                )
            );
            let plain = chip_visuals(tokens, ChipTone::Default);
            assert_eq!(plain.background, roles.bg_elevated);
            assert_eq!(plain.text, roles.text_secondary);
            assert_eq!(
                (plain.height, plain.padding_x, plain.padding_y, plain.radius),
                (18.0, 6.0, 0.0, RADII.xs)
            );
            assert_eq!(
                (plain.font_size, plain.line_height, plain.font_weight),
                (11.0, 15.0, 600.0)
            );
            assert!(plain.mono && plain.uppercase && gif.uppercase && video.uppercase);
        }
    }
}
