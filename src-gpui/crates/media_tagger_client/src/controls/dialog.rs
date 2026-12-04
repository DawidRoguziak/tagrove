//! The dialog surface of `UiModal` in the look of design v2: a 24 px card on the
//! container step above the page, with a hairline edge, over a scrim, and its title in
//! the display family.

use crate::theme::{Rgba, Shadow, ThemeName, ThemeTokens, RADII, TYPOGRAPHY};

/// Colours and measures of a dialog. Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogVisuals {
    /// `surface_container_lowest` in the light mode, `surface_container_low` in the
    /// dark one.
    pub background: Rgba,
    /// The 1px edge: `outline_variant`.
    pub border: Rgba,
    /// `rounded-xl` (24).
    pub radius: f32,
    pub shadows: &'static [Shadow],
    /// The backdrop: the theme's scrim at 58 %.
    pub scrim: Rgba,
    /// The title: `headline-md` (Sora 20/28 at the heading weight) in `on_surface`.
    pub title: Rgba,
    pub title_size: f32,
    pub title_line_height: f32,
    pub title_weight: f32,
}

/// The alpha of the scrim behind a dialog.
pub const SCRIM_PERCENT: u8 = 58;

pub fn dialog_visuals(tokens: &ThemeTokens) -> DialogVisuals {
    let roles = &tokens.roles;
    DialogVisuals {
        background: match tokens.name {
            ThemeName::Light => roles.surface_container_lowest,
            ThemeName::Dark => roles.surface_container_low,
        },
        border: roles.outline_variant,
        radius: RADII.xl,
        shadows: tokens.shadows.modal,
        scrim: tokens.scrim().with_alpha_percent(SCRIM_PERCENT),
        title: roles.on_surface,
        title_size: TYPOGRAPHY.heading_section.size,
        title_line_height: TYPOGRAPHY.heading_section.line_height_px(),
        title_weight: TYPOGRAPHY.heading_weight,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn a_dialog_is_a_24_px_card_over_a_scrim() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let visuals = dialog_visuals(tokens);
            let background = match theme.mode {
                ThemeName::Light => roles.surface_container_lowest,
                ThemeName::Dark => roles.surface_container_low,
            };
            assert_eq!(visuals.background, background);
            assert!(visuals.background.is_opaque());
            assert_eq!(visuals.border, roles.outline_variant);
            assert_eq!(visuals.radius, 24.0);
            assert_eq!(visuals.shadows, tokens.shadows.modal);
            assert_eq!(visuals.scrim, tokens.scrim().with_alpha_percent(58));
            assert_eq!(visuals.title, roles.on_surface);
            assert_eq!(
                (visuals.title_size, visuals.title_line_height),
                (20.0, 28.0)
            );
        }
    }
}
