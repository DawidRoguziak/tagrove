//! The switch of the settings page in the look of design v2: a 36 × 20 pill track with
//! a 16 px round knob (the toggles of `docs/design/mockups/settings.html`).

use crate::theme::{Rgba, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SwitchState {
    pub checked: bool,
    pub disabled: bool,
}

/// Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitchVisuals {
    /// `h-5`
    pub height: f32,
    /// `w-9`
    pub width: f32,
    /// `border-2 border-transparent`: the knob sits this far inside the track.
    pub padding: f32,
    /// A pill.
    pub radius: f32,
    /// `h-4 w-4 rounded-full`
    pub knob_size: f32,
    pub knob_radius: f32,
    /// `primary` when checked, `surface_variant` when not.
    pub track: Rgba,
    /// `on_primary` when checked, `outline` when not.
    pub knob: Rgba,
    /// The knob sits at the end (checked) or the start.
    pub knob_at_end: bool,
    /// A disabled switch is drawn at 38 % (Material 3's disabled content).
    pub opacity: f32,
    /// A 2px `primary` outline at 2px.
    pub focus_ring: super::FocusRing,
}

const HEIGHT: f32 = 20.0;
const WIDTH: f32 = 36.0;
const PADDING: f32 = 2.0;

pub fn switch_visuals(tokens: &ThemeTokens, state: SwitchState) -> SwitchVisuals {
    let roles = &tokens.roles;
    let knob_size = HEIGHT - 2.0 * PADDING;
    let (track, knob) = if state.checked {
        (roles.primary, roles.on_primary)
    } else {
        (roles.surface_variant, roles.outline)
    };
    SwitchVisuals {
        height: HEIGHT,
        width: WIDTH,
        padding: PADDING,
        radius: HEIGHT / 2.0,
        knob_size,
        knob_radius: knob_size / 2.0,
        track,
        knob,
        knob_at_end: state.checked,
        opacity: if state.disabled { 0.38 } else { 1.0 },
        focus_ring: super::FocusRing {
            color: roles.primary,
            width: 2.0,
            offset: 2.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Theme, DARK};

    /// The toggles of the settings mockup: `h-5 w-9 rounded-full border-2
    /// border-transparent` with an `h-4 w-4 rounded-full` knob.
    #[test]
    fn the_switch_measures() {
        let visuals = switch_visuals(&DARK, SwitchState::default());
        assert_eq!(
            (visuals.height, visuals.width, visuals.padding),
            (20.0, 36.0, 2.0)
        );
        assert_eq!(
            (visuals.radius, visuals.knob_size, visuals.knob_radius),
            (10.0, 16.0, 8.0)
        );
    }

    /// On: `bg-primary` with an `on-primary` knob; off: `bg-surface-variant` with an
    /// `outline` knob.
    #[test]
    fn checked_is_primary_and_unchecked_is_the_surface_variant() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let on = switch_visuals(
                tokens,
                SwitchState {
                    checked: true,
                    disabled: false,
                },
            );
            assert_eq!((on.track, on.knob), (roles.primary, roles.on_primary));
            assert!(on.knob_at_end);
            assert_eq!(on.focus_ring.color, roles.primary);

            let off = switch_visuals(tokens, SwitchState::default());
            assert_eq!(
                (off.track, off.knob),
                (roles.surface_variant, roles.outline)
            );
            assert!(!off.knob_at_end);
            assert_eq!(off.opacity, 1.0);

            let disabled = switch_visuals(
                tokens,
                SwitchState {
                    checked: true,
                    disabled: true,
                },
            );
            assert_eq!(disabled.opacity, 0.38);
            assert_eq!(disabled.track, roles.primary);
        }
    }
}
