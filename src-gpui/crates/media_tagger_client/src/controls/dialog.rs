//! The dialog surface of `UiModal` in the look of design v2: a 24 px card on the
//! container step above the page, with a hairline edge, over a scrim, and its title in
//! the display family.

use crate::theme::{Rgba, Shadow, ThemeTokens, RADII, TYPOGRAPHY};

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
        background: roles.bg_surface,
        border: roles.border_default,
        radius: RADII.lg,
        shadows: tokens.shadows.lg,
        scrim: roles.scrim,
        title: roles.text_primary,
        title_size: TYPOGRAPHY.section_title.size,
        title_line_height: TYPOGRAPHY.section_title.line_height_px(),
        title_weight: TYPOGRAPHY.heading_weight,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn a_dialog_is_a_12_px_card_over_a_scrim() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let visuals = dialog_visuals(tokens);
            assert_eq!(visuals.background, roles.bg_surface);
            assert!(visuals.background.is_opaque());
            assert_eq!(visuals.border, roles.border_default);
            assert_eq!(visuals.radius, RADII.lg);
            assert_eq!(visuals.shadows, tokens.shadows.lg);
            assert_eq!(visuals.scrim, roles.scrim);
            assert_eq!(visuals.title, roles.text_primary);
            assert_eq!(
                (visuals.title_size, visuals.title_line_height),
                (
                    TYPOGRAPHY.section_title.size,
                    TYPOGRAPHY.section_title.line_height_px()
                )
            );
        }
    }
}
