//! `UiButton` and `UiIconButton` in the look of design v2 (plan new-design-v2, E4): pills
//! in four variants and round icon buttons, coloured from the palette's roles.

use super::FocusRing;
use crate::theme::{Rgba, Shadow, ThemeName, ThemeTokens, RADII, TYPOGRAPHY};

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
/// `px-3.5` of the design's pill buttons.
const PADDING_X: f32 = 14.0;
/// The alpha of a primary button under the pointer (`hover:opacity-90`).
const PRIMARY_HOVER_PERCENT: u8 = 90;
/// The state layer of a filled container under the pointer: its `on_*` colour at 8 %
/// over the fill (Material 3).
const STATE_LAYER_PERCENT: u8 = 8;

/// The fill of a secondary button: `surface_container_lowest` in the light mode,
/// `surface_container` in the dark one (the outlined pills of the mockups).
fn secondary_fill(tokens: &ThemeTokens) -> Rgba {
    match tokens.name {
        ThemeName::Light => tokens.roles.surface_container_lowest,
        ThemeName::Dark => tokens.roles.surface_container,
    }
}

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
                roles.primary.with_alpha_percent(PRIMARY_HOVER_PERCENT)
            } else {
                roles.primary
            };
            (fill, fill, roles.on_primary)
        }
        ButtonVariant::Danger => {
            let fill = if hovered {
                roles
                    .on_error_container
                    .mix_srgb(STATE_LAYER_PERCENT, roles.error_container)
            } else {
                roles.error_container
            };
            (fill, fill, roles.on_error_container)
        }
        ButtonVariant::Ghost => {
            if hovered {
                (
                    roles.surface_container_high,
                    roles.surface_container_high,
                    roles.on_surface,
                )
            } else {
                (
                    Rgba::TRANSPARENT,
                    Rgba::TRANSPARENT,
                    roles.on_surface_variant,
                )
            }
        }
        ButtonVariant::Default | ButtonVariant::Secondary => (
            if hovered {
                roles.surface_container_high
            } else {
                secondary_fill(tokens)
            },
            roles.outline_variant,
            roles.on_surface,
        ),
    };
    ButtonVisuals {
        background,
        border,
        text,
        // Elevation is told by the fill and the hairline (design system, "Elevation").
        shadows: &[],
        opacity: if state.disabled { 0.5 } else { 1.0 },
        height: HEIGHT,
        padding_x: PADDING_X,
        border_width: 1.0,
        radius: RADII.full,
        font_size: TYPOGRAPHY.label_md.size,
        font_weight: TYPOGRAPHY.weight_semibold,
        gap: 6.0,
        focus_ring: FocusRing {
            color: roles.primary,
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
            let tint = if heart {
                tokens.favorite_ink()
            } else {
                roles.primary
            };
            visuals.border = tint.with_alpha_percent(40);
            visuals.background = tint.with_alpha_percent(12);
            visuals.text = tint;
        }
        IconButtonKind::Danger => {
            if hovered {
                visuals.background = roles.error_container;
                visuals.border = roles.error_container;
                visuals.text = roles.on_error_container;
            } else {
                visuals.text = roles.error;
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
                (roles.primary, roles.primary, roles.on_primary)
            );
            assert!(primary.shadows.is_empty());
            assert_eq!(
                button_visuals(tokens, ButtonVariant::Primary, HOVER).background,
                roles.primary.with_alpha_percent(90)
            );

            let danger = button_visuals(tokens, ButtonVariant::Danger, REST);
            assert_eq!(
                (danger.background, danger.border, danger.text),
                (
                    roles.error_container,
                    roles.error_container,
                    roles.on_error_container
                )
            );
            let danger_hover = button_visuals(tokens, ButtonVariant::Danger, HOVER);
            assert_eq!(
                danger_hover.background,
                roles.on_error_container.mix_srgb(8, roles.error_container)
            );
            assert_ne!(danger_hover.background, danger.background);

            let ghost = button_visuals(tokens, ButtonVariant::Ghost, REST);
            assert_eq!(ghost.background, Rgba::TRANSPARENT);
            assert_eq!(ghost.border, Rgba::TRANSPARENT);
            assert_eq!(ghost.text, roles.on_surface_variant);
            let ghost_hover = button_visuals(tokens, ButtonVariant::Ghost, HOVER);
            assert_eq!(ghost_hover.background, roles.surface_container_high);
            assert_eq!(ghost_hover.text, roles.on_surface);

            let fill = match theme.mode {
                ThemeName::Light => roles.surface_container_lowest,
                ThemeName::Dark => roles.surface_container,
            };
            for variant in [ButtonVariant::Default, ButtonVariant::Secondary] {
                let secondary = button_visuals(tokens, variant, REST);
                assert_eq!(secondary.background, fill);
                assert_eq!(secondary.border, roles.outline_variant);
                assert_eq!(secondary.text, roles.on_surface);
                let hover = button_visuals(tokens, variant, HOVER);
                assert_eq!(hover.background, roles.surface_container_high);
                assert_eq!(hover.border, roles.outline_variant);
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
        assert_eq!(visuals.background, LIGHT.roles.primary);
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
        assert_eq!(visuals.focus_ring.color, DARK.roles.primary);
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
        assert_eq!(plain.background, DARK.roles.surface_container);

        let active = icon_button_visuals(&DARK, IconButtonKind::Active { heart: false }, REST);
        assert_eq!(active.border, DARK.roles.primary.with_alpha_percent(40));
        assert_eq!(active.background, DARK.roles.primary.with_alpha_percent(12));
        assert_eq!(active.text, DARK.roles.primary);

        // D22: the favourite is `secondary` in the light mode and `accent` in the dark.
        let heart = icon_button_visuals(&LIGHT, IconButtonKind::Active { heart: true }, REST);
        assert_eq!(heart.text, LIGHT.roles.secondary);
        assert_eq!(
            heart.background,
            LIGHT.roles.secondary.with_alpha_percent(12)
        );
        let dark_heart = icon_button_visuals(&DARK, IconButtonKind::Active { heart: true }, REST);
        assert_eq!(dark_heart.text, DARK.roles.accent);

        let hovered_active =
            icon_button_visuals(&LIGHT, IconButtonKind::Active { heart: true }, HOVER);
        assert_eq!(
            hovered_active.background, heart.background,
            "the tint wins on hover"
        );

        let danger = icon_button_visuals(&DARK, IconButtonKind::Danger, REST);
        assert_eq!(danger.text, DARK.roles.error);
        let danger_hover = icon_button_visuals(&DARK, IconButtonKind::Danger, HOVER);
        assert_eq!(
            (danger_hover.background, danger_hover.text),
            (DARK.roles.error_container, DARK.roles.on_error_container)
        );
    }
}
