//! `UiAlert`: an inline message with an optional title in Design System v3.1 — Precision Studio
//! (`docs/design-v3/components.md` §12): opaque `bg_elevated`, `1px border_default`, `3px` left
//! semantic accent bar (`accent` / `success` / `warning` / `danger`), `RADII.md` (8 px).

use crate::theme::{Rgba, ThemeTokens, RADII, TYPOGRAPHY};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AlertTone {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlertVisuals {
    /// Opaque `bg_elevated`.
    pub background: Rgba,
    /// `1px border_default`.
    pub border: Rgba,
    /// `3px` left semantic accent bar (`accent` / `success` / `warning` / `danger`).
    pub accent_bar: Rgba,
    pub accent_bar_width: f32,
    /// The title: `text_primary`.
    pub title: Rgba,
    /// The message: `text_secondary`.
    pub body: Rgba,
    /// `RADII.md` (8 px).
    pub radius: f32,
    /// `14px` horizontal padding.
    pub padding_x: f32,
    /// `10px` vertical padding.
    pub padding_y: f32,
    /// `body-sm`: `12/17`.
    pub font_size: f32,
    pub line_height: f32,
    pub title_weight: f32,
    /// Gap below a title (`2px`).
    pub title_gap: f32,
}

pub fn alert_visuals(tokens: &ThemeTokens, tone: AlertTone) -> AlertVisuals {
    let roles = &tokens.roles;
    let accent_bar = match tone {
        AlertTone::Info => roles.accent,
        AlertTone::Success => roles.success,
        AlertTone::Warning => roles.warning,
        AlertTone::Error => roles.danger,
    };
    AlertVisuals {
        background: roles.bg_elevated,
        border: roles.border_default,
        accent_bar,
        accent_bar_width: 3.0,
        title: roles.text_primary,
        body: roles.text_secondary,
        radius: RADII.md,
        padding_x: 14.0,
        padding_y: 10.0,
        font_size: TYPOGRAPHY.body_sm.size,
        line_height: TYPOGRAPHY.body_sm.line_height_px(),
        title_weight: TYPOGRAPHY.weight_semibold,
        title_gap: 2.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn alerts_use_elevated_surface_with_semantic_left_accent_bar() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            for (tone, expected_bar) in [
                (AlertTone::Info, roles.accent),
                (AlertTone::Success, roles.success),
                (AlertTone::Warning, roles.warning),
                (AlertTone::Error, roles.danger),
            ] {
                let visuals = alert_visuals(tokens, tone);
                assert_eq!(visuals.background, roles.bg_elevated);
                assert!(visuals.background.is_opaque());
                assert_eq!(visuals.border, roles.border_default);
                assert_eq!(visuals.accent_bar, expected_bar);
                assert_eq!(visuals.accent_bar_width, 3.0);
                assert_eq!(
                    (visuals.title, visuals.body),
                    (roles.text_primary, roles.text_secondary)
                );
                assert_eq!(
                    (
                        visuals.radius,
                        visuals.padding_x,
                        visuals.padding_y,
                        visuals.font_size,
                        visuals.line_height,
                    ),
                    (RADII.md, 14.0, 10.0, 12.0, 17.0)
                );
            }
        }
        assert_eq!(AlertTone::default(), AlertTone::Info);
    }
}
