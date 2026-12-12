//! The switch of the settings page in the look of Design System v3.1 — Precision Studio
//! (`docs/design-v3/components.md` §7): a 34 × 18 pill track with a 14 × 14 `#FFFFFF` thumb
//! sliding smoothly from `1px` to `17px` in `110ms ease-out`.

use crate::theme::{Rgba, Shadow, ThemeTokens, RADII};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SwitchState {
    pub checked: bool,
    pub hovered: bool,
    pub disabled: bool,
}

/// Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitchVisuals {
    /// `18px`
    pub height: f32,
    /// `34px`
    pub width: f32,
    /// `1px` border around the track.
    pub border_width: f32,
    /// `RADII.full` (pill).
    pub radius: f32,
    /// `14px × 14px` round thumb.
    pub knob_size: f32,
    pub knob_radius: f32,
    /// Thumb left inset inside the 1px border when unchecked (`1px`).
    pub knob_offset_off: f32,
    /// Thumb left inset inside the 1px border when checked (`17px`).
    pub knob_offset_on: f32,
    /// Current thumb left inset (`1px` off, `17px` on).
    pub knob_x: f32,
    /// Vertical inset inside the 1px border (`1px`).
    pub knob_y: f32,
    /// `accent` (`accent_hover` on hover) when checked, `bg_active` when off.
    pub track: Rgba,
    /// `border_default` (`border_strong` on hover) when off, `transparent` when on.
    pub border: Rgba,
    /// Always `#FFFFFF`.
    pub knob: Rgba,
    /// `shadows.sm` beneath the thumb.
    pub knob_shadows: &'static [Shadow],
    /// The knob sits at the end (checked) or the start.
    pub knob_at_end: bool,
    /// A disabled switch is drawn at 0.45 opacity.
    pub opacity: f32,
    /// A 2px `accent` outline at 2px.
    pub focus_ring: super::FocusRing,
}

const HEIGHT: f32 = 18.0;
const WIDTH: f32 = 34.0;
const BORDER_WIDTH: f32 = 1.0;
const KNOB_SIZE: f32 = 14.0;
const KNOB_INSET: f32 = 1.0;
const KNOB_OFFSET_ON: f32 = 17.0;
const DISABLED_OPACITY: f32 = 0.45;

pub fn switch_visuals(tokens: &ThemeTokens, state: SwitchState) -> SwitchVisuals {
    let roles = &tokens.roles;
    let hovered = state.hovered && !state.disabled;
    let (track, border) = if state.checked {
        (
            if hovered {
                roles.accent_hover
            } else {
                roles.accent
            },
            Rgba::TRANSPARENT,
        )
    } else {
        (
            roles.bg_active,
            if hovered {
                roles.border_strong
            } else {
                roles.border_default
            },
        )
    };
    SwitchVisuals {
        height: HEIGHT,
        width: WIDTH,
        border_width: BORDER_WIDTH,
        radius: RADII.full,
        knob_size: KNOB_SIZE,
        knob_radius: RADII.full,
        knob_offset_off: KNOB_INSET,
        knob_offset_on: KNOB_OFFSET_ON,
        knob_x: if state.checked {
            KNOB_OFFSET_ON
        } else {
            KNOB_INSET
        },
        knob_y: KNOB_INSET,
        track,
        border,
        knob: Rgba::hex(0xffffff),
        knob_shadows: tokens.shadows.sm,
        knob_at_end: state.checked,
        opacity: if state.disabled {
            DISABLED_OPACITY
        } else {
            1.0
        },
        focus_ring: super::FocusRing {
            color: roles.accent,
            width: 2.0,
            offset: 2.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Theme, DARK};

    #[test]
    fn the_switch_measures_follow_precision_studio() {
        let off = switch_visuals(&DARK, SwitchState::default());
        assert_eq!(
            (off.width, off.height, off.border_width, off.radius),
            (34.0, 18.0, 1.0, RADII.full)
        );
        assert_eq!(
            (off.knob_size, off.knob_radius, off.knob_y),
            (14.0, RADII.full, 1.0)
        );
        assert_eq!((off.knob_offset_off, off.knob_offset_on), (1.0, 17.0));
        assert_eq!(off.knob_x, 1.0);
        // Inner width is 34 - 2 = 32; 17 + 14 + 1 = 32.
        assert_eq!(
            off.knob_offset_on + off.knob_size + off.knob_offset_off,
            off.width - 2.0 * off.border_width
        );
    }

    #[test]
    fn track_and_thumb_colors_respond_to_checked_hover_and_disabled() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;

            let off = switch_visuals(tokens, SwitchState::default());
            assert_eq!(
                (off.track, off.border, off.knob),
                (roles.bg_active, roles.border_default, Rgba::hex(0xffffff))
            );
            assert!(!off.knob_at_end);
            assert_eq!(off.opacity, 1.0);
            assert_eq!(off.knob_shadows, tokens.shadows.sm);

            let off_hover = switch_visuals(
                tokens,
                SwitchState {
                    hovered: true,
                    ..SwitchState::default()
                },
            );
            assert_eq!(off_hover.border, roles.border_strong);

            let on = switch_visuals(
                tokens,
                SwitchState {
                    checked: true,
                    ..SwitchState::default()
                },
            );
            assert_eq!(
                (on.track, on.border, on.knob),
                (roles.accent, Rgba::TRANSPARENT, Rgba::hex(0xffffff))
            );
            assert!(on.knob_at_end);
            assert_eq!(on.knob_x, 17.0);
            assert_eq!(on.focus_ring.color, roles.accent);

            let on_hover = switch_visuals(
                tokens,
                SwitchState {
                    checked: true,
                    hovered: true,
                    disabled: false,
                },
            );
            assert_eq!(on_hover.track, roles.accent_hover);

            let disabled = switch_visuals(
                tokens,
                SwitchState {
                    checked: true,
                    hovered: true,
                    disabled: true,
                },
            );
            assert_eq!(disabled.opacity, 0.45);
            assert_eq!(disabled.track, roles.accent);
        }
    }
}
