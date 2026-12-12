//! The dialog surface of `UiModal` in Design System v3.1 — Precision Studio
//! (`docs/design-v3/components.md` §10): `RADII.lg` (12 px), `bg_surface`, `1px border_default`,
//! `shadows.lg`, header `14px 18px` with `section_title` (15/20 600), footer `12px 18px` on
//! `bg_sidebar`.

use crate::theme::{Rgba, Shadow, ThemeTokens, RADII, TYPOGRAPHY};

/// Colours and measures of a dialog. Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogVisuals {
    /// `bg_surface` (always opaque).
    pub background: Rgba,
    /// The 1px edge: `border_default`.
    pub border: Rgba,
    /// `RADII.lg` (12 px).
    pub radius: f32,
    pub shadows: &'static [Shadow],
    /// The backdrop: the theme's `scrim`.
    pub scrim: Rgba,
    /// The title: `section-title` (`Inter` 15/20 at weight 600) in `text_primary`.
    pub title: Rgba,
    pub title_size: f32,
    pub title_line_height: f32,
    pub title_weight: f32,
    /// Header band: `14px 18px`, `border_subtle` bottom hairline.
    pub header_padding_y: f32,
    pub header_padding_x: f32,
    pub header_border: Rgba,
    /// Body band padding: `18px`.
    pub body_padding: f32,
    /// Footer band: `12px 18px` on `bg_sidebar`, `border_subtle` top hairline.
    pub footer_padding_y: f32,
    pub footer_padding_x: f32,
    pub footer_background: Rgba,
    pub footer_border: Rgba,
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
        header_padding_y: 14.0,
        header_padding_x: 18.0,
        header_border: roles.border_subtle,
        body_padding: 18.0,
        footer_padding_y: 12.0,
        footer_padding_x: 18.0,
        footer_background: roles.bg_sidebar,
        footer_border: roles.border_subtle,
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
                (
                    visuals.title_size,
                    visuals.title_line_height,
                    visuals.title_weight
                ),
                (15.0, 20.0, 600.0)
            );
            assert_eq!(
                (
                    visuals.header_padding_y,
                    visuals.header_padding_x,
                    visuals.header_border
                ),
                (14.0, 18.0, roles.border_subtle)
            );
            assert_eq!(visuals.body_padding, 18.0);
            assert_eq!(
                (
                    visuals.footer_padding_y,
                    visuals.footer_padding_x,
                    visuals.footer_background,
                    visuals.footer_border,
                ),
                (12.0, 18.0, roles.bg_sidebar, roles.border_subtle)
            );
        }
    }
}
