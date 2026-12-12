//! `UiButton` and `UiIconButton` in the look of design v2 (plan new-design-v2, E4): pills
//! in four variants and round icon buttons, coloured from the palette's roles.

use super::FocusRing;
use crate::theme::{Rgba, Shadow, ThemeTokens, RADII, TYPOGRAPHY};

/// `variant` of `UiButton`. `Default` and `Secondary` look the same; `Secondary` is
/// what a button without a variant gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ButtonVariant {
    Default,
    Primary,
    #[default]
    Secondary,
    Ghost,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ButtonState {
    pub hovered: bool,
    pub disabled: bool,
}

/// Colours and measures of a button in one state. Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonVisuals {
    pub background: Rgba,
    /// The 1px border; the fill's colour where the variant has none, so every variant
    /// keeps the same size.
    pub border: Rgba,
    pub text: Rgba,
    pub shadows: &'static [Shadow],
    /// A disabled button is drawn at half opacity.
    pub opacity: f32,
    pub height: f32,
    /// 0 for an icon button.
    pub padding_x: f32,
    pub border_width: f32,
    /// [`RADII.full`]: a pill, or a circle for a square icon button. The adapter draws
    /// it at most half the shorter side.
    pub radius: f32,
    /// `label-md`: 12/16 at semibold.
    pub font_size: f32,
    pub font_weight: f32,
    /// Between an icon and the label.
    pub gap: f32,
    /// A 2px outline at 2px in `primary` (ADR 0056 decides when it shows).
    pub focus_ring: FocusRing,
}

const HEIGHT: f32 = 32.0;
/// `px-3.5` of buttons (migrated to ButtonSize in Stage 2a).
const PADDING_X: f32 = 14.0;

pub fn button_visuals(
    tokens: &ThemeTokens,
    variant: ButtonVariant,
    state: ButtonState,
) -> ButtonVisuals {
    let roles = &tokens.roles;
    // Hover never applies to a disabled button.
    let hovered = state.hovered && !state.disabled;
    let (background, border, text) = match variant {
        ButtonVariant::Primary => {
            let fill = if hovered {
                roles.accent_hover
            } else {
                roles.accent
            };
            (fill, fill, roles.on_accent)
        }
        ButtonVariant::Danger => {
            let fill = if hovered {
                roles.danger_solid_hover
            } else {
                roles.danger_solid
            };
            (fill, fill, roles.on_danger)
        }
        ButtonVariant::Ghost => {
            if hovered {
                (roles.bg_hover, roles.bg_hover, roles.text_primary)
            } else {
                (Rgba::TRANSPARENT, Rgba::TRANSPARENT, roles.text_secondary)
            }
        }
        ButtonVariant::Default | ButtonVariant::Secondary => (
            if hovered {
                roles.bg_hover
            } else {
                roles.bg_elevated
            },
            if hovered {
                roles.border_strong
            } else {
                roles.border_default
            },
            roles.text_primary,
        ),
    };
    ButtonVisuals {
        background,
        border,
        text,
        shadows: &[],
        opacity: if state.disabled { 0.5 } else { 1.0 },
        height: HEIGHT,
        padding_x: PADDING_X,
        border_width: 1.0,
        radius: RADII.full,
        font_size: TYPOGRAPHY.label_sm.size,
        font_weight: TYPOGRAPHY.weight_semibold,
        gap: 6.0,
        focus_ring: FocusRing {
            color: roles.accent,
            width: 2.0,
            offset: 2.0,
        },
    }
}

/// The large round icon button (`w-9 h-9`), the default.
pub const ICON_BUTTON_SIZE: f32 = 36.0;
/// The medium round icon button (`w-8 h-8`).
pub const ICON_BUTTON_SIZE_MEDIUM: f32 = 32.0;
/// The small round icon button of the floating toolbars (`w-7 h-7`).
pub const ICON_BUTTON_SIZE_SMALL: f32 = 28.0;
/// The icon inside.
pub const ICON_BUTTON_ICON_SIZE: f32 = 20.0;

/// What an icon button shows besides its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IconButtonKind {
    /// A secondary button.
    #[default]
    Plain,
    /// `active`: tinted primary; the heart is tinted with the favourite colour and filled.
    Active { heart: bool },
    /// `danger`: the icon in `error`, `error_container` under the pointer; `active`
    /// has no effect then.
    Danger,
}

/// `UiIconButton`: a round button without horizontal padding. An active one keeps its
/// tint on hover.
pub fn icon_button_visuals(
    tokens: &ThemeTokens,
    kind: IconButtonKind,
    state: ButtonState,
) -> ButtonVisuals {
    let roles = &tokens.roles;
    let hovered = state.hovered && !state.disabled;
    let mut visuals = button_visuals(tokens, ButtonVariant::Secondary, state);
    visuals.height = ICON_BUTTON_SIZE;
    visuals.padding_x = 0.0;
    match kind {
        IconButtonKind::Plain => {}
        IconButtonKind::Active { heart } => {
            if heart {
                visuals.border = roles.favorite_border;
                visuals.background = roles.favorite_subtle;
                visuals.text = roles.favorite;
            } else {
                visuals.border = roles.accent_border;
                visuals.background = roles.accent_subtle;
                visuals.text = roles.accent_text;
            }
        }
        IconButtonKind::Danger => {
            if hovered {
                visuals.background = roles.danger_subtle;
                visuals.border = roles.danger_border;
                visuals.text = roles.danger;
            } else {
                visuals.text = roles.danger;
            }
        }
    }
    visuals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Theme, DARK, LIGHT};

    const REST: ButtonState = ButtonState {
        hovered: false,
        disabled: false,
    };
    const HOVER: ButtonState = ButtonState {
        hovered: true,
        disabled: false,
    };

    /// The pills of the mockups (`docs/design/mockups`): primary `bg-primary
    /// text-on-primary hover:opacity-90`; secondary `bg-surface-container-lowest
    /// dark:bg-surface-container border-outline-variant text-on-surface
    /// hover:bg-surface-container-high`; ghost `text-on-surface-variant
    /// hover:bg-surface-container-high`; danger `bg-error-container
    /// text-on-error-container`.
    #[test]
    fn each_variant_uses_the_roles_of_the_design() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;

            let primary = button_visuals(tokens, ButtonVariant::Primary, REST);
            assert_eq!(
                (primary.background, primary.border, primary.text),
                (roles.accent, roles.accent, roles.on_accent)
            );
            assert!(primary.shadows.is_empty());
            assert_eq!(
                button_visuals(tokens, ButtonVariant::Primary, HOVER).background,
                roles.accent_hover
            );

            let danger = button_visuals(tokens, ButtonVariant::Danger, REST);
            assert_eq!(
                (danger.background, danger.border, danger.text),
                (roles.danger_solid, roles.danger_solid, roles.on_danger)
            );
            let danger_hover = button_visuals(tokens, ButtonVariant::Danger, HOVER);
            assert_eq!(danger_hover.background, roles.danger_solid_hover);
            assert_ne!(danger_hover.background, danger.background);

            let ghost = button_visuals(tokens, ButtonVariant::Ghost, REST);
            assert_eq!(ghost.background, Rgba::TRANSPARENT);
            assert_eq!(ghost.border, Rgba::TRANSPARENT);
            assert_eq!(ghost.text, roles.text_secondary);
            let ghost_hover = button_visuals(tokens, ButtonVariant::Ghost, HOVER);
            assert_eq!(ghost_hover.background, roles.bg_hover);
            assert_eq!(ghost_hover.text, roles.text_primary);

            for variant in [ButtonVariant::Default, ButtonVariant::Secondary] {
                let secondary = button_visuals(tokens, variant, REST);
                assert_eq!(secondary.background, roles.bg_elevated);
                assert_eq!(secondary.border, roles.border_default);
                assert_eq!(secondary.text, roles.text_primary);
                let hover = button_visuals(tokens, variant, HOVER);
                assert_eq!(hover.background, roles.bg_hover);
                assert_eq!(hover.border, roles.border_strong);
            }
        }
        assert_eq!(ButtonVariant::default(), ButtonVariant::Secondary);
    }

    #[test]
    fn a_disabled_button_is_dimmed_and_ignores_hover() {
        let disabled_hover = ButtonState {
            hovered: true,
            disabled: true,
        };
        let visuals = button_visuals(&LIGHT, ButtonVariant::Primary, disabled_hover);

        assert_eq!(visuals.opacity, 0.5);
        assert_eq!(visuals.background, LIGHT.roles.accent);
    }

    #[test]
    fn buttons_are_pills_with_label_md_text() {
        let visuals = button_visuals(&DARK, ButtonVariant::Secondary, REST);

        assert_eq!(
            (visuals.height, visuals.padding_x, visuals.radius),
            (32.0, 14.0, RADII.full)
        );
        assert_eq!(
            (visuals.font_size, visuals.font_weight),
            (12.0, TYPOGRAPHY.weight_semibold)
        );
        assert_eq!(visuals.focus_ring.color, DARK.roles.accent);
        assert_eq!(
            (visuals.focus_ring.width, visuals.focus_ring.offset),
            (2.0, 2.0)
        );
    }

    #[test]
    fn icon_buttons_are_round_and_tinted_when_active() {
        assert_eq!(
            [
                ICON_BUTTON_SIZE_SMALL,
                ICON_BUTTON_SIZE_MEDIUM,
                ICON_BUTTON_SIZE
            ],
            [28.0, 32.0, 36.0]
        );
        let plain = icon_button_visuals(&DARK, IconButtonKind::Plain, REST);
        assert_eq!((plain.height, plain.padding_x), (36.0, 0.0));
        assert_eq!(plain.radius, RADII.full);
        assert_eq!(plain.background, DARK.roles.bg_elevated);

        let active = icon_button_visuals(&DARK, IconButtonKind::Active { heart: false }, REST);
        assert_eq!(active.border, DARK.roles.accent_border);
        assert_eq!(active.background, DARK.roles.accent_subtle);
        assert_eq!(active.text, DARK.roles.accent_text);

        let heart = icon_button_visuals(&LIGHT, IconButtonKind::Active { heart: true }, REST);
        assert_eq!(heart.text, LIGHT.roles.favorite);
        assert_eq!(heart.background, LIGHT.roles.favorite_subtle);
        assert_eq!(heart.border, LIGHT.roles.favorite_border);
        let dark_heart = icon_button_visuals(&DARK, IconButtonKind::Active { heart: true }, REST);
        assert_eq!(dark_heart.text, DARK.roles.favorite);

        let hovered_active =
            icon_button_visuals(&LIGHT, IconButtonKind::Active { heart: true }, HOVER);
        assert_eq!(
            hovered_active.background, heart.background,
            "the tint wins on hover"
        );

        let danger = icon_button_visuals(&DARK, IconButtonKind::Danger, REST);
        assert_eq!(danger.text, DARK.roles.danger);
        let danger_hover = icon_button_visuals(&DARK, IconButtonKind::Danger, HOVER);
        assert_eq!(
            (danger_hover.background, danger_hover.text),
            (DARK.roles.danger_subtle, DARK.roles.danger)
        );
    }
}
