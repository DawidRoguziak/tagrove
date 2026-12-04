//! `UiAlert`: an inline message with an optional title, on the container role of its
//! tone (design v2).

use crate::theme::{Rgba, ThemeTokens, RADII, TYPOGRAPHY};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AlertTone {
    #[default]
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlertVisuals {
    /// The tone's container: `tertiary_container` (info), `error_container` (error);
    /// the palette has no warning container, so a warning is `warning` at 16 %.
    pub background: Rgba,
    /// The 1px edge: the fill's colour for a container, `warning` at 50 % for a warning.
    pub border: Rgba,
    /// The title: `on_*_container` (`on_surface` for a warning).
    pub title: Rgba,
    /// The message, in the title's colour.
    pub body: Rgba,
    /// `rounded-md` (12).
    pub radius: f32,
    /// `px-3.5`
    pub padding_x: f32,
    /// `py-3`
    pub padding_y: f32,
    /// `label-md`'s size.
    pub font_size: f32,
    /// `leading-5`
    pub line_height: f32,
    pub title_weight: f32,
    /// `mt-0.5` of the message below a title.
    pub title_gap: f32,
}

pub fn alert_visuals(tokens: &ThemeTokens, tone: AlertTone) -> AlertVisuals {
    let roles = &tokens.roles;
    let (background, border, text) = match tone {
        AlertTone::Info => (
            roles.tertiary_container,
            roles.tertiary_container,
            roles.on_tertiary_container,
        ),
        AlertTone::Error => (
            roles.error_container,
            roles.error_container,
            roles.on_error_container,
        ),
        AlertTone::Warning => (
            roles.warning.with_alpha_percent(16),
            roles.warning.with_alpha_percent(50),
            roles.on_surface,
        ),
    };
    AlertVisuals {
        background,
        border,
        title: text,
        body: text,
        radius: RADII.md,
        padding_x: 14.0,
        padding_y: 12.0,
        font_size: TYPOGRAPHY.label_md.size,
        line_height: 20.0,
        title_weight: TYPOGRAPHY.weight_semibold,
        title_gap: 2.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn each_tone_takes_its_container_role() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            for (tone, fill, text) in [
                (
                    AlertTone::Info,
                    roles.tertiary_container,
                    roles.on_tertiary_container,
                ),
                (
                    AlertTone::Error,
                    roles.error_container,
                    roles.on_error_container,
                ),
            ] {
                let visuals = alert_visuals(tokens, tone);
                assert_eq!((visuals.background, visuals.border), (fill, fill));
                assert_eq!((visuals.title, visuals.body), (text, text));
            }
            let warning = alert_visuals(tokens, AlertTone::Warning);
            assert_eq!(warning.background, roles.warning.with_alpha_percent(16));
            assert_eq!(warning.border, roles.warning.with_alpha_percent(50));
            assert_eq!(
                (warning.title, warning.body),
                (roles.on_surface, roles.on_surface)
            );
            assert_eq!(warning.radius, RADII.md);
        }
        assert_eq!(AlertTone::default(), AlertTone::Info);
    }
}
