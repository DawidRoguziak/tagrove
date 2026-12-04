//! `UiAlert`: an inline message with an optional title, tinted by its tone (design v2).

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
    /// An error takes `error_container`. Info and warning are a tint of their colour
    /// over the surface (`primary` at 12 %, `warning` at 16 %): a full container would
    /// shout for a message that only informs.
    pub background: Rgba,
    /// The 1px edge: the fill's colour for an error, the tint's colour at 40 % (info)
    /// or 50 % (warning).
    pub border: Rgba,
    /// The title: `on_error_container` for an error, `on_surface` otherwise.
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
            roles.primary.with_alpha_percent(12),
            roles.primary.with_alpha_percent(40),
            roles.on_surface,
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
    fn an_error_takes_its_container_and_info_and_warning_a_tint() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let error = alert_visuals(tokens, AlertTone::Error);
            assert_eq!(
                (error.background, error.border),
                (roles.error_container, roles.error_container)
            );
            assert_eq!(
                (error.title, error.body),
                (roles.on_error_container, roles.on_error_container)
            );
            let info = alert_visuals(tokens, AlertTone::Info);
            assert_eq!(info.background, roles.primary.with_alpha_percent(12));
            assert_eq!(info.border, roles.primary.with_alpha_percent(40));
            assert_eq!(
                (info.title, info.body),
                (roles.on_surface, roles.on_surface)
            );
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
