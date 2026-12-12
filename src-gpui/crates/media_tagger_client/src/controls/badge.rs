//! Status badges (`docs/design-v3/components.md` §12): `22px` height, `RADII.xs` (4 px),
//! `mono_sm` (`11/15 500`), `bg_elevated`, `1px border_subtle`, `text_secondary`, with an
//! optional `6px` semantic dot or `12px` leading icon.

use crate::theme::{Rgba, ThemeTokens, RADII, TYPOGRAPHY};

/// Optional semantic tone for a badge's `6px` leading status dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BadgeTone {
    Accent,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeVisuals {
    pub background: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    /// Optional `6px` circular semantic status dot colour.
    pub dot: Option<Rgba>,
    pub height: f32,
    pub padding_x: f32,
    pub gap: f32,
    pub radius: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: f32,
    pub icon_size: f32,
    pub dot_size: f32,
}

pub fn badge_visuals(tokens: &ThemeTokens, tone: Option<BadgeTone>) -> BadgeVisuals {
    let roles = &tokens.roles;
    let dot = tone.map(|tone| match tone {
        BadgeTone::Accent => roles.accent,
        BadgeTone::Success => roles.success,
        BadgeTone::Warning => roles.warning,
        BadgeTone::Danger => roles.danger,
    });
    BadgeVisuals {
        background: roles.bg_elevated,
        border: roles.border_subtle,
        text: roles.text_secondary,
        dot,
        height: 22.0,
        padding_x: 8.0,
        gap: 6.0,
        radius: RADII.xs,
        font_size: TYPOGRAPHY.mono_sm.size,
        line_height: TYPOGRAPHY.mono_sm.line_height_px(),
        font_weight: TYPOGRAPHY.weight_medium,
        icon_size: 12.0,
        dot_size: 6.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn badge_measures_and_semantic_dots_follow_precision_studio() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;

            let plain = badge_visuals(tokens, None);
            assert_eq!(
                (plain.background, plain.border, plain.text, plain.dot),
                (
                    roles.bg_elevated,
                    roles.border_subtle,
                    roles.text_secondary,
                    None
                )
            );
            assert_eq!(
                (
                    plain.height,
                    plain.padding_x,
                    plain.gap,
                    plain.radius,
                    plain.font_size,
                    plain.line_height,
                    plain.font_weight,
                    plain.icon_size,
                    plain.dot_size,
                ),
                (22.0, 8.0, 6.0, RADII.xs, 11.0, 15.0, 500.0, 12.0, 6.0)
            );

            assert_eq!(
                badge_visuals(tokens, Some(BadgeTone::Accent)).dot,
                Some(roles.accent)
            );
            assert_eq!(
                badge_visuals(tokens, Some(BadgeTone::Success)).dot,
                Some(roles.success)
            );
            assert_eq!(
                badge_visuals(tokens, Some(BadgeTone::Warning)).dot,
                Some(roles.warning)
            );
            assert_eq!(
                badge_visuals(tokens, Some(BadgeTone::Danger)).dot,
                Some(roles.danger)
            );
        }
    }
}
