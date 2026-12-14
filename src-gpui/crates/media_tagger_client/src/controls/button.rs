//! `UiButton` and `UiIconButton` in the look of Design System v3.1 — Precision Studio
//! (`docs/design/components.md` §1): rounded rectangles (`RADII.sm` 6 px; `RADII.xs` 4 px
//! for `xs`), typed sizes (`Xs`, `Sm`, `Md`, `Lg`), calm `DangerSubtle` and solid
//! `DangerSolid` destructive variants, `GhostActive` / `GhostFavorite` toggles, and
//! pressed/disabled states.

use super::FocusRing;
use crate::theme::{Rgba, Shadow, ThemeTokens, CONTROL_HEIGHTS, RADII, TYPOGRAPHY};

/// Size scale of a button (`docs/design/tokens.yaml` → `control-heights`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ButtonSize {
    /// `24px` height, `8px` px, `11/14 600` (`label-xs`), `12px` icon, `4px` gap, `4px` radius.
    Xs,
    /// `28px` height, `10px` px, `12/16 500` (`label-sm`), `14px` icon, `5px` gap, `6px` radius.
    Sm,
    /// `32px` height, `12px` px, `13/18 500` (`label-md`), `15px` icon, `6px` gap, `6px` radius.
    #[default]
    Md,
    /// `36px` height, `16px` px, `13/18 500` (`label-md`), `16px` icon, `8px` gap, `6px` radius.
    Lg,
}

impl ButtonSize {
    pub const fn height(self) -> f32 {
        match self {
            Self::Xs => CONTROL_HEIGHTS.xs,
            Self::Sm => CONTROL_HEIGHTS.sm,
            Self::Md => CONTROL_HEIGHTS.md,
            Self::Lg => CONTROL_HEIGHTS.lg,
        }
    }

    pub const fn padding_x(self) -> f32 {
        match self {
            Self::Xs => 8.0,
            Self::Sm => 10.0,
            Self::Md => 12.0,
            Self::Lg => 16.0,
        }
    }

    pub const fn font_size(self) -> f32 {
        match self {
            Self::Xs => TYPOGRAPHY.label_xs.size,
            Self::Sm => TYPOGRAPHY.label_sm.size,
            Self::Md | Self::Lg => TYPOGRAPHY.label_md.size,
        }
    }

    pub const fn font_weight(self) -> f32 {
        match self {
            Self::Xs => TYPOGRAPHY.weight_semibold,
            Self::Sm | Self::Md | Self::Lg => TYPOGRAPHY.weight_medium,
        }
    }

    pub const fn icon_size(self) -> f32 {
        match self {
            Self::Xs => 12.0,
            Self::Sm => 14.0,
            Self::Md => 15.0,
            Self::Lg => 16.0,
        }
    }

    pub const fn gap(self) -> f32 {
        match self {
            Self::Xs => 4.0,
            Self::Sm => 5.0,
            Self::Md => 6.0,
            Self::Lg => 8.0,
        }
    }

    pub const fn radius(self) -> f32 {
        match self {
            Self::Xs => RADII.xs,
            Self::Sm | Self::Md | Self::Lg => RADII.sm,
        }
    }
}

/// `variant` of `UiButton`. `Default` and `Secondary` look the same; `Secondary` is
/// what a button without a variant gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ButtonVariant {
    Default,
    Primary,
    #[default]
    Secondary,
    Ghost,
    /// Active toggle: `accent_subtle` + `accent_border` + `accent_text`.
    GhostActive,
    /// Active favorite toggle: `favorite_subtle` + `favorite_border` + `favorite`.
    GhostFavorite,
    /// Solid destructive CTA; kept as an alias of [`Self::DangerSolid`] for existing views.
    Danger,
    /// Calm row-level destructive action: transparent + `text_muted` at rest,
    /// `danger_subtle` + `danger` on hover/press.
    DangerSubtle,
    /// Solid destructive CTA (`danger_solid` + `inset_shine` + `on_danger`):
    /// confirmation popovers/modals and Danger Zone only.
    DangerSolid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ButtonState {
    pub hovered: bool,
    pub pressed: bool,
    pub disabled: bool,
}

/// Disabled opacity shared across interactive controls (`components.md` §1).
pub const BUTTON_DISABLED_OPACITY: f32 = 0.45;

/// Colours and measures of a button in one state. Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonVisuals {
    pub background: Rgba,
    /// The 1px border (`Rgba::TRANSPARENT` where the variant has none, so every variant
    /// keeps the same box size).
    pub border: Rgba,
    pub text: Rgba,
    /// Optional 1px top inset highlight (`inset_shine`) on solid Primary / DangerSolid CTAs.
    pub inset_shine: Option<Rgba>,
    pub shadows: &'static [Shadow],
    /// A disabled button is drawn at 0.45 opacity.
    pub opacity: f32,
    pub height: f32,
    /// 0 for an icon button.
    pub padding_x: f32,
    pub border_width: f32,
    /// [`RADII.sm`] (6 px) by default, [`RADII.xs`] (4 px) for `Xs`.
    pub radius: f32,
    pub font_size: f32,
    pub font_weight: f32,
    /// Default icon side for the size class.
    pub icon_size: f32,
    /// Between an icon and the label.
    pub gap: f32,
    /// A 2px outline at 2px in `accent` (ADR 0056 decides when it shows).
    pub focus_ring: FocusRing,
}

/// Strengthens a translucent subtle tint slightly on hover/press without losing AA legibility.
fn stronger_tint(tint: Rgba, add_alpha: u8) -> Rgba {
    Rgba {
        a: tint.a.saturating_add(add_alpha),
        ..tint
    }
}

pub fn button_visuals(
    tokens: &ThemeTokens,
    variant: ButtonVariant,
    state: ButtonState,
) -> ButtonVisuals {
    button_visuals_for(tokens, variant, ButtonSize::Md, state)
}

pub fn button_visuals_for(
    tokens: &ThemeTokens,
    variant: ButtonVariant,
    size: ButtonSize,
    state: ButtonState,
) -> ButtonVisuals {
    let roles = &tokens.roles;
    // Hover and press never apply to a disabled button.
    let pressed = state.pressed && !state.disabled;
    let hovered = state.hovered && !state.disabled;
    let (background, border, text, inset_shine, shadows) = match variant {
        ButtonVariant::Primary => {
            let fill = if pressed || hovered {
                roles.accent_hover
            } else {
                roles.accent
            };
            (
                fill,
                Rgba::TRANSPARENT,
                roles.on_accent,
                Some(roles.inset_shine),
                tokens.shadows.sm,
            )
        }
        ButtonVariant::Danger | ButtonVariant::DangerSolid => {
            let fill = if pressed || hovered {
                roles.danger_solid_hover
            } else {
                roles.danger_solid
            };
            (
                fill,
                Rgba::TRANSPARENT,
                roles.on_danger,
                Some(roles.inset_shine),
                tokens.shadows.sm,
            )
        }
        ButtonVariant::DangerSubtle => {
            if pressed || hovered {
                (
                    roles.danger_subtle,
                    Rgba::TRANSPARENT,
                    roles.danger,
                    None,
                    &[] as &[Shadow],
                )
            } else {
                (
                    Rgba::TRANSPARENT,
                    Rgba::TRANSPARENT,
                    roles.text_muted,
                    None,
                    &[] as &[Shadow],
                )
            }
        }
        ButtonVariant::Ghost => {
            if pressed {
                (
                    roles.bg_active,
                    Rgba::TRANSPARENT,
                    roles.text_primary,
                    None,
                    &[] as &[Shadow],
                )
            } else if hovered {
                (
                    roles.bg_hover,
                    Rgba::TRANSPARENT,
                    roles.text_primary,
                    None,
                    &[] as &[Shadow],
                )
            } else {
                (
                    Rgba::TRANSPARENT,
                    Rgba::TRANSPARENT,
                    roles.text_secondary,
                    None,
                    &[] as &[Shadow],
                )
            }
        }
        ButtonVariant::GhostActive => {
            let (bg, edge) = if pressed {
                (stronger_tint(roles.accent_subtle, 24), roles.accent)
            } else if hovered {
                (stronger_tint(roles.accent_subtle, 14), roles.accent_border)
            } else {
                (roles.accent_subtle, roles.accent_border)
            };
            (bg, edge, roles.accent_text, None, &[] as &[Shadow])
        }
        ButtonVariant::GhostFavorite => {
            let (bg, edge) = if pressed {
                (stronger_tint(roles.favorite_subtle, 24), roles.favorite)
            } else if hovered {
                (
                    stronger_tint(roles.favorite_subtle, 14),
                    roles.favorite_border,
                )
            } else {
                (roles.favorite_subtle, roles.favorite_border)
            };
            (bg, edge, roles.favorite, None, &[] as &[Shadow])
        }
        ButtonVariant::Default | ButtonVariant::Secondary => {
            let (bg, edge) = if pressed {
                (roles.bg_active, roles.border_strong)
            } else if hovered {
                (roles.bg_hover, roles.border_strong)
            } else {
                (roles.bg_elevated, roles.border_default)
            };
            (bg, edge, roles.text_primary, None, tokens.shadows.sm)
        }
    };
    ButtonVisuals {
        background,
        border,
        text,
        inset_shine,
        shadows,
        opacity: if state.disabled {
            BUTTON_DISABLED_OPACITY
        } else {
            1.0
        },
        height: size.height(),
        padding_x: size.padding_x(),
        border_width: 1.0,
        radius: size.radius(),
        font_size: size.font_size(),
        font_weight: size.font_weight(),
        icon_size: size.icon_size(),
        gap: size.gap(),
        focus_ring: FocusRing {
            color: roles.accent,
            width: 2.0,
            offset: 2.0,
        },
    }
}

/// The small standard icon button (`28 × 28`), the Precision Studio default (`sm`).
pub const ICON_BUTTON_SIZE_SMALL: f32 = CONTROL_HEIGHTS.sm;
/// The medium standard icon button (`32 × 32`, `md`).
pub const ICON_BUTTON_SIZE_MEDIUM: f32 = CONTROL_HEIGHTS.md;
/// Default icon button side (`28 × 28`, `sm`).
pub const ICON_BUTTON_SIZE: f32 = ICON_BUTTON_SIZE_SMALL;
/// Default icon side inside an icon button (`15 px`).
pub const ICON_BUTTON_ICON_SIZE: f32 = 15.0;

/// What an icon button shows besides its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IconButtonKind {
    /// A ghost icon button (`transparent` at rest, `bg_hover` on hover, `bg_active` on press).
    #[default]
    Plain,
    /// `active`: tinted `accent_subtle` / `accent_border` / `accent_text`; the heart uses
    /// `favorite_subtle` / `favorite_border` / `favorite`.
    Active { heart: bool },
    /// `danger`: red `danger` icon at rest, `danger_subtle` + `danger_border` on hover.
    Danger,
    /// `danger_subtle`: calm `text_muted` icon at rest, `danger` + `danger_subtle` on hover/press.
    DangerSubtle,
}

/// `UiIconButton`: a square `RADII.sm` (6 px) icon button without horizontal padding.
pub fn icon_button_visuals(
    tokens: &ThemeTokens,
    kind: IconButtonKind,
    state: ButtonState,
) -> ButtonVisuals {
    icon_button_visuals_for(tokens, kind, ButtonSize::Sm, state)
}

pub fn icon_button_visuals_for(
    tokens: &ThemeTokens,
    kind: IconButtonKind,
    size: ButtonSize,
    state: ButtonState,
) -> ButtonVisuals {
    let roles = &tokens.roles;
    let hovered = (state.hovered || state.pressed) && !state.disabled;
    let variant = match kind {
        IconButtonKind::Plain => ButtonVariant::Ghost,
        IconButtonKind::Active { heart: false } => ButtonVariant::GhostActive,
        IconButtonKind::Active { heart: true } => ButtonVariant::GhostFavorite,
        IconButtonKind::Danger | IconButtonKind::DangerSubtle => ButtonVariant::DangerSubtle,
    };
    let mut visuals = button_visuals_for(tokens, variant, size, state);
    visuals.padding_x = 0.0;
    visuals.icon_size = if size == ButtonSize::Sm {
        ICON_BUTTON_ICON_SIZE
    } else {
        size.icon_size()
    };
    if kind == IconButtonKind::Danger {
        visuals.text = roles.danger;
        if hovered {
            visuals.background = roles.danger_subtle;
            visuals.border = roles.danger_border;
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
        pressed: false,
        disabled: false,
    };
    const HOVER: ButtonState = ButtonState {
        hovered: true,
        pressed: false,
        disabled: false,
    };
    const PRESSED: ButtonState = ButtonState {
        hovered: true,
        pressed: true,
        disabled: false,
    };

    #[test]
    fn each_variant_uses_the_roles_of_precision_studio() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;

            let primary = button_visuals(tokens, ButtonVariant::Primary, REST);
            assert_eq!(
                (primary.background, primary.border, primary.text),
                (roles.accent, Rgba::TRANSPARENT, roles.on_accent)
            );
            assert_eq!(primary.inset_shine, Some(roles.inset_shine));
            assert_eq!(primary.shadows, tokens.shadows.sm);
            assert_eq!(
                button_visuals(tokens, ButtonVariant::Primary, HOVER).background,
                roles.accent_hover
            );
            assert_eq!(
                button_visuals(tokens, ButtonVariant::Primary, PRESSED).background,
                roles.accent_hover
            );

            for variant in [ButtonVariant::Danger, ButtonVariant::DangerSolid] {
                let danger = button_visuals(tokens, variant, REST);
                assert_eq!(
                    (danger.background, danger.border, danger.text),
                    (roles.danger_solid, Rgba::TRANSPARENT, roles.on_danger)
                );
                assert_eq!(danger.inset_shine, Some(roles.inset_shine));
                assert_eq!(danger.shadows, tokens.shadows.sm);
                let hover = button_visuals(tokens, variant, HOVER);
                assert_eq!(hover.background, roles.danger_solid_hover);
                let pressed = button_visuals(tokens, variant, PRESSED);
                assert_eq!(pressed.background, roles.danger_solid_hover);
            }

            let danger_subtle = button_visuals(tokens, ButtonVariant::DangerSubtle, REST);
            assert_eq!(
                (
                    danger_subtle.background,
                    danger_subtle.border,
                    danger_subtle.text
                ),
                (Rgba::TRANSPARENT, Rgba::TRANSPARENT, roles.text_muted)
            );
            assert_eq!(danger_subtle.inset_shine, None);
            assert!(danger_subtle.shadows.is_empty());
            let danger_subtle_hover = button_visuals(tokens, ButtonVariant::DangerSubtle, HOVER);
            assert_eq!(
                (danger_subtle_hover.background, danger_subtle_hover.text),
                (roles.danger_subtle, roles.danger)
            );
            let icon_subtle_rest = icon_button_visuals(tokens, IconButtonKind::DangerSubtle, REST);
            assert_eq!(
                (icon_subtle_rest.background, icon_subtle_rest.text),
                (Rgba::TRANSPARENT, roles.text_muted)
            );
            let icon_subtle_hover =
                icon_button_visuals(tokens, IconButtonKind::DangerSubtle, HOVER);
            assert_eq!(
                (icon_subtle_hover.background, icon_subtle_hover.text),
                (roles.danger_subtle, roles.danger)
            );

            let ghost = button_visuals(tokens, ButtonVariant::Ghost, REST);
            assert_eq!(ghost.background, Rgba::TRANSPARENT);
            assert_eq!(ghost.border, Rgba::TRANSPARENT);
            assert_eq!(ghost.text, roles.text_secondary);
            let ghost_hover = button_visuals(tokens, ButtonVariant::Ghost, HOVER);
            assert_eq!(ghost_hover.background, roles.bg_hover);
            assert_eq!(ghost_hover.text, roles.text_primary);
            let ghost_pressed = button_visuals(tokens, ButtonVariant::Ghost, PRESSED);
            assert_eq!(ghost_pressed.background, roles.bg_active);
            assert_eq!(ghost_pressed.text, roles.text_primary);

            let ghost_active = button_visuals(tokens, ButtonVariant::GhostActive, REST);
            assert_eq!(
                (
                    ghost_active.background,
                    ghost_active.border,
                    ghost_active.text
                ),
                (roles.accent_subtle, roles.accent_border, roles.accent_text)
            );
            let ghost_favorite = button_visuals(tokens, ButtonVariant::GhostFavorite, REST);
            assert_eq!(
                (
                    ghost_favorite.background,
                    ghost_favorite.border,
                    ghost_favorite.text
                ),
                (roles.favorite_subtle, roles.favorite_border, roles.favorite)
            );

            for variant in [ButtonVariant::Default, ButtonVariant::Secondary] {
                let secondary = button_visuals(tokens, variant, REST);
                assert_eq!(secondary.background, roles.bg_elevated);
                assert_eq!(secondary.border, roles.border_default);
                assert_eq!(secondary.text, roles.text_primary);
                assert_eq!(secondary.shadows, tokens.shadows.sm);
                let hover = button_visuals(tokens, variant, HOVER);
                assert_eq!(hover.background, roles.bg_hover);
                assert_eq!(hover.border, roles.border_strong);
                let pressed = button_visuals(tokens, variant, PRESSED);
                assert_eq!(pressed.background, roles.bg_active);
                assert_eq!(pressed.border, roles.border_strong);
            }
        }
        assert_eq!(ButtonVariant::default(), ButtonVariant::Secondary);
    }

    #[test]
    fn a_disabled_button_is_dimmed_and_ignores_hover_and_press() {
        let disabled = ButtonState {
            hovered: true,
            pressed: true,
            disabled: true,
        };
        let visuals = button_visuals(&LIGHT, ButtonVariant::Primary, disabled);

        assert_eq!(visuals.opacity, 0.45);
        assert_eq!(visuals.background, LIGHT.roles.accent);
    }

    #[test]
    fn button_sizes_follow_the_precision_studio_scale() {
        let specs = [
            (
                ButtonSize::Xs,
                (24.0, 8.0, 11.0, 600.0, 12.0, 4.0, RADII.xs),
            ),
            (
                ButtonSize::Sm,
                (28.0, 10.0, 12.0, 500.0, 14.0, 5.0, RADII.sm),
            ),
            (
                ButtonSize::Md,
                (32.0, 12.0, 13.0, 500.0, 15.0, 6.0, RADII.sm),
            ),
            (
                ButtonSize::Lg,
                (36.0, 16.0, 13.0, 500.0, 16.0, 8.0, RADII.sm),
            ),
        ];
        for (size, expected) in specs {
            let visuals = button_visuals_for(&DARK, ButtonVariant::Secondary, size, REST);
            assert_eq!(
                (
                    visuals.height,
                    visuals.padding_x,
                    visuals.font_size,
                    visuals.font_weight,
                    visuals.icon_size,
                    visuals.gap,
                    visuals.radius,
                ),
                expected,
                "{size:?}"
            );
        }
        assert_eq!(ButtonSize::default(), ButtonSize::Md);
        let default = button_visuals(&DARK, ButtonVariant::Secondary, REST);
        assert_eq!(default.focus_ring.color, DARK.roles.accent);
        assert_eq!(
            (default.focus_ring.width, default.focus_ring.offset),
            (2.0, 2.0)
        );
    }

    #[test]
    fn active_ghost_buttons_strengthen_their_tint_on_hover_and_press() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            for (variant, subtle) in [
                (ButtonVariant::GhostActive, roles.accent_subtle),
                (ButtonVariant::GhostFavorite, roles.favorite_subtle),
            ] {
                let rest = button_visuals(tokens, variant, REST).background;
                let hover = button_visuals(tokens, variant, HOVER).background;
                let pressed = button_visuals(tokens, variant, PRESSED).background;
                assert_eq!(rest, subtle, "{variant:?} rest");
                assert_eq!(hover.a, subtle.a.saturating_add(14), "{variant:?} hover");
                assert_eq!(
                    pressed.a,
                    subtle.a.saturating_add(24),
                    "{variant:?} pressed"
                );
                assert!(rest.a < hover.a && hover.a < pressed.a, "{variant:?}");
                assert_eq!(
                    (hover.r, hover.g, hover.b),
                    (subtle.r, subtle.g, subtle.b),
                    "{variant:?} keeps the hue"
                );
            }
        }
    }

    #[test]
    fn icon_buttons_draw_their_glyph_at_the_size_class_default() {
        let icon_size =
            |size| icon_button_visuals_for(&DARK, IconButtonKind::Plain, size, REST).icon_size;
        assert_eq!(icon_size(ButtonSize::Xs), 12.0);
        assert_eq!(icon_size(ButtonSize::Sm), ICON_BUTTON_ICON_SIZE);
        assert_eq!(ICON_BUTTON_ICON_SIZE, 15.0);
        assert_eq!(icon_size(ButtonSize::Md), 15.0);
        assert_eq!(icon_size(ButtonSize::Lg), 16.0);
        assert_eq!(
            icon_button_visuals(&DARK, IconButtonKind::Plain, REST).icon_size,
            ICON_BUTTON_ICON_SIZE
        );
    }

    #[test]
    fn icon_buttons_are_rounded_squares_with_6px_radius() {
        assert_eq!(
            [
                ICON_BUTTON_SIZE_SMALL,
                ICON_BUTTON_SIZE_MEDIUM,
                ICON_BUTTON_SIZE
            ],
            [28.0, 32.0, 28.0]
        );
        let plain = icon_button_visuals(&DARK, IconButtonKind::Plain, REST);
        assert_eq!((plain.height, plain.padding_x), (28.0, 0.0));
        assert_eq!(plain.radius, RADII.sm);
        assert_eq!(plain.background, Rgba::TRANSPARENT);
        let plain_md = icon_button_visuals_for(&DARK, IconButtonKind::Plain, ButtonSize::Md, REST);
        assert_eq!((plain_md.height, plain_md.radius), (32.0, RADII.sm));

        let active = icon_button_visuals(&DARK, IconButtonKind::Active { heart: false }, REST);
        assert_eq!(active.border, DARK.roles.accent_border);
        assert_eq!(active.background, DARK.roles.accent_subtle);
        assert_eq!(active.text, DARK.roles.accent_text);

        let heart = icon_button_visuals(&LIGHT, IconButtonKind::Active { heart: true }, REST);
        assert_eq!(heart.text, LIGHT.roles.favorite);
        assert_eq!(heart.background, LIGHT.roles.favorite_subtle);
        assert_eq!(heart.border, LIGHT.roles.favorite_border);

        let danger = icon_button_visuals(&DARK, IconButtonKind::Danger, REST);
        assert_eq!(danger.text, DARK.roles.danger);
        assert_eq!(danger.background, Rgba::TRANSPARENT);
        let danger_hover = icon_button_visuals(&DARK, IconButtonKind::Danger, HOVER);
        assert_eq!(
            (
                danger_hover.background,
                danger_hover.border,
                danger_hover.text
            ),
            (
                DARK.roles.danger_subtle,
                DARK.roles.danger_border,
                DARK.roles.danger
            )
        );
    }
}
