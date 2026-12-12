//! What a text field looks like in each state, from the theme tokens, in the look of
//! Design System v3.1 — Precision Studio (`docs/design-v3/components.md` §2):
//! `RADII.sm` (6 px), heights `32px` (`md`) / `30px` (`sm`), recessed `bg_input` (lifting
//! to `bg_elevated` on focus in Light mode), `1px border_default` → `border_strong` hover
//! → `accent` focus + `accent_subtle` ring, and `is_invalid` (`danger` + `danger_subtle` ring).

use crate::theme::{Rgba, Shadow, ThemeName, ThemeTokens, CONTROL_HEIGHTS, RADII};

/// The width of the caret in pixels (WebKit draws it one pixel wide).
pub const CARET_WIDTH: f32 = 1.0;

/// Canonical heights of a text field (`components.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FieldSize {
    /// `30px` compact dialog fields (`input-sm`).
    Sm,
    /// `32px` default desktop text field (`md`).
    #[default]
    Md,
}

impl FieldSize {
    pub const fn height(self) -> f32 {
        match self {
            Self::Sm => 30.0,
            Self::Md => CONTROL_HEIGHTS.md,
        }
    }
}

/// The frame around the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FieldChrome {
    /// A field of its own: background, edge and focused edge.
    #[default]
    Boxed,
    /// A field inside a container that draws the frame and the focus ring itself, as
    /// the tag editor does (`border-0 bg-transparent px-1 shadow-none`).
    Bare,
    /// The text of a daisyUI `.input` element, inside a container that draws that
    /// element's frame, focus outline and the 0.55 of `input:disabled` over both (the
    /// rename field of the duplicate resolver, `input input-sm`). The measures are
    /// those of [`FieldChrome::Bare`]. Disabled, the field does not dim itself a second
    /// time: it takes 40 % of the text ink and 20 % for the placeholder.
    Framed,
    /// A field with a border of its own and more padding, as the tag list's filter:
    /// the edge is a border, focused `accent` with the focus ring outside it.
    Outlined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FieldState {
    pub focused: bool,
    pub hovered: bool,
    pub invalid: bool,
    pub disabled: bool,
}

/// Colours and measures of a field in one state. Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldVisuals {
    /// `bg_input` (lifting to `bg_elevated` when focused in Light mode); transparent
    /// for [`FieldChrome::Bare`] and [`FieldChrome::Framed`].
    pub background: Rgba,
    /// A 1px border, drawn inside the field's bounds; only [`FieldChrome::Outlined`]
    /// has one.
    pub border: Option<Rgba>,
    pub text: Rgba,
    /// `text_muted`
    pub placeholder: Rgba,
    /// The caret has the colour of the text (`caret-color: auto`).
    pub caret: Rgba,
    /// The selection: `accent` with `on_accent` text.
    pub selection_background: Rgba,
    pub selection_text: Rgba,
    /// The 1px edge of [`FieldChrome::Boxed`] (drawn as an inset ring). `None` for
    /// [`FieldChrome::Bare`], [`FieldChrome::Framed`], and [`FieldChrome::Outlined`].
    pub shadow: Option<Shadow>,
    /// Outer 2px focus or validation ring (`accent_subtle` / `danger_subtle`).
    pub ring: Option<Shadow>,
    pub radius: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    /// `input:disabled` is drawn at 0.55. A [`FieldChrome::Framed`] field leaves that
    /// to its container.
    pub opacity: f32,
}

/// `px-3 py-2` of the fields.
const PADDING_Y: f32 = 8.0;
const PADDING_X: f32 = 12.0;
/// Tailwind `px-1`, the horizontal padding of the tag editor's inner field.
const BARE_PADDING_X: f32 = 4.0;
/// Tailwind `px-3 py-2.5` of an outlined field.
const OUTLINED_PADDING_X: f32 = 12.0;
const OUTLINED_PADDING_Y: f32 = 10.0;
/// `opacity` of `input:disabled`.
const DISABLED_OPACITY: f32 = 0.55;
pub const FRAMED_DISABLED_TEXT_PERCENT: u8 = 40;
pub const FRAMED_DISABLED_PLACEHOLDER_PERCENT: u8 = 20;

pub fn field_visuals(tokens: &ThemeTokens, chrome: FieldChrome, state: FieldState) -> FieldVisuals {
    let roles = &tokens.roles;
    let focused = state.focused && !state.disabled;
    let hovered = state.hovered && !state.disabled;
    let invalid = state.invalid && !state.disabled;
    let fill = if focused && tokens.name == ThemeName::Light {
        roles.bg_elevated
    } else {
        roles.bg_input
    };
    let (edge, ring) = if invalid {
        (
            roles.danger,
            Some(Shadow::ring(false, 2.0, roles.danger_subtle)),
        )
    } else if focused {
        (
            roles.accent,
            Some(Shadow::ring(false, 2.0, roles.accent_subtle)),
        )
    } else if hovered {
        (roles.border_strong, None)
    } else {
        (roles.border_default, None)
    };
    let (background, border, shadow, ring, padding_x, padding_y) = match chrome {
        FieldChrome::Boxed => (
            fill,
            None,
            Some(Shadow::ring(true, 1.0, edge)),
            ring,
            PADDING_X,
            PADDING_Y,
        ),
        FieldChrome::Bare | FieldChrome::Framed => (
            Rgba::TRANSPARENT,
            None,
            None,
            None,
            BARE_PADDING_X,
            PADDING_Y,
        ),
        FieldChrome::Outlined => (
            fill,
            Some(edge),
            None,
            ring,
            OUTLINED_PADDING_X,
            OUTLINED_PADDING_Y,
        ),
    };
    let framed_disabled = chrome == FieldChrome::Framed && state.disabled;
    FieldVisuals {
        background,
        border,
        text: if framed_disabled {
            roles
                .text_primary
                .with_alpha_percent(FRAMED_DISABLED_TEXT_PERCENT)
        } else {
            roles.text_primary
        },
        placeholder: if framed_disabled {
            roles
                .text_primary
                .with_alpha_percent(FRAMED_DISABLED_PLACEHOLDER_PERCENT)
        } else {
            roles.text_muted
        },
        caret: roles.text_primary,
        selection_background: roles.accent,
        selection_text: roles.on_accent,
        shadow,
        ring,
        radius: RADII.sm,
        padding_x,
        padding_y,
        opacity: if state.disabled && !framed_disabled {
            DISABLED_OPACITY
        } else {
            1.0
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Theme, DARK, LIGHT};

    const FOCUSED: FieldState = FieldState {
        focused: true,
        hovered: false,
        invalid: false,
        disabled: false,
    };
    const HOVERED: FieldState = FieldState {
        focused: false,
        hovered: true,
        invalid: false,
        disabled: false,
    };
    const INVALID: FieldState = FieldState {
        focused: false,
        hovered: false,
        invalid: true,
        disabled: false,
    };
    const DISABLED: FieldState = FieldState {
        focused: false,
        hovered: false,
        invalid: false,
        disabled: true,
    };

    #[test]
    fn field_sizes_match_v3_heights() {
        assert_eq!(FieldSize::Md.height(), 32.0);
        assert_eq!(FieldSize::Sm.height(), 30.0);
        assert_eq!(FieldSize::default(), FieldSize::Md);
    }

    #[test]
    fn a_boxed_field_uses_the_roles_of_its_theme() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let visuals = field_visuals(tokens, FieldChrome::Boxed, FieldState::default());

            assert_eq!(visuals.background, roles.bg_input);
            assert_eq!(visuals.border, None);
            assert_eq!(visuals.text, roles.text_primary);
            assert_eq!(visuals.caret, roles.text_primary);
            assert_eq!(visuals.placeholder, roles.text_muted);
            assert_eq!(visuals.selection_background, roles.accent);
            assert_eq!(visuals.selection_text, roles.on_accent);
            assert_eq!(
                visuals.shadow,
                Some(Shadow::ring(true, 1.0, roles.border_default))
            );
            assert_eq!(visuals.ring, None);
            assert_eq!(
                (visuals.radius, visuals.padding_x, visuals.padding_y),
                (RADII.sm, 12.0, 8.0)
            );
            assert_eq!(visuals.opacity, 1.0);
        }
        assert_ne!(
            field_visuals(&LIGHT, FieldChrome::Boxed, FieldState::default()).background,
            field_visuals(&DARK, FieldChrome::Boxed, FieldState::default()).background
        );
    }

    #[test]
    fn hover_focus_and_invalid_states_update_edge_fill_and_ring() {
        let hovered = field_visuals(&DARK, FieldChrome::Boxed, HOVERED);
        assert_eq!(
            hovered.shadow,
            Some(Shadow::ring(true, 1.0, DARK.roles.border_strong))
        );
        assert_eq!(hovered.ring, None);

        let dark_focused = field_visuals(&DARK, FieldChrome::Boxed, FOCUSED);
        assert_eq!(dark_focused.background, DARK.roles.bg_input);
        assert_eq!(
            dark_focused.shadow,
            Some(Shadow::ring(true, 1.0, DARK.roles.accent))
        );
        assert_eq!(
            dark_focused.ring,
            Some(Shadow::ring(false, 2.0, DARK.roles.accent_subtle))
        );

        // Light mode lifts to bg_elevated on focus.
        let light_focused = field_visuals(&LIGHT, FieldChrome::Boxed, FOCUSED);
        assert_eq!(light_focused.background, LIGHT.roles.bg_elevated);
        assert_eq!(
            light_focused.shadow,
            Some(Shadow::ring(true, 1.0, LIGHT.roles.accent))
        );
        assert_eq!(
            light_focused.ring,
            Some(Shadow::ring(false, 2.0, LIGHT.roles.accent_subtle))
        );

        let invalid = field_visuals(&DARK, FieldChrome::Boxed, INVALID);
        assert_eq!(
            invalid.shadow,
            Some(Shadow::ring(true, 1.0, DARK.roles.danger))
        );
        assert_eq!(
            invalid.ring,
            Some(Shadow::ring(false, 2.0, DARK.roles.danger_subtle))
        );
    }

    #[test]
    fn a_disabled_field_is_dimmed_and_never_shows_the_focused_or_invalid_edge() {
        let both = FieldState {
            focused: true,
            hovered: true,
            invalid: true,
            disabled: true,
        };
        for state in [DISABLED, both] {
            let visuals = field_visuals(&LIGHT, FieldChrome::Boxed, state);

            assert_eq!(visuals.opacity, 0.55);
            assert_eq!(visuals.background, LIGHT.roles.bg_input);
            assert_eq!(
                visuals.shadow,
                Some(Shadow::ring(true, 1.0, LIGHT.roles.border_default))
            );
            assert_eq!(visuals.ring, None);
        }
    }

    #[test]
    fn an_outlined_field_has_a_border_of_its_own() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let rest = field_visuals(tokens, FieldChrome::Outlined, FieldState::default());

            assert_eq!(rest.background, roles.bg_input);
            assert_eq!(rest.border, Some(roles.border_default));
            assert_eq!(rest.shadow, None);
            assert_eq!(rest.ring, None);
            assert_eq!(rest.placeholder, roles.text_muted);
            assert_eq!(
                (rest.radius, rest.padding_x, rest.padding_y),
                (RADII.sm, 12.0, 10.0)
            );

            let hovered = field_visuals(tokens, FieldChrome::Outlined, HOVERED);
            assert_eq!(hovered.border, Some(roles.border_strong));

            let focused = field_visuals(tokens, FieldChrome::Outlined, FOCUSED);
            assert_eq!(focused.border, Some(roles.accent));
            assert_eq!(focused.shadow, None);
            assert_eq!(
                focused.ring,
                Some(Shadow::ring(false, 2.0, roles.accent_subtle))
            );

            let invalid = field_visuals(tokens, FieldChrome::Outlined, INVALID);
            assert_eq!(invalid.border, Some(roles.danger));
            assert_eq!(
                invalid.ring,
                Some(Shadow::ring(false, 2.0, roles.danger_subtle))
            );

            let disabled = field_visuals(tokens, FieldChrome::Outlined, DISABLED);
            assert_eq!(disabled.border, rest.border);
            assert_eq!(disabled.opacity, 0.55);
        }
    }

    #[test]
    fn a_framed_field_takes_the_disabled_colours_and_no_opacity() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let content = tokens.roles.text_primary;
            let bare = field_visuals(tokens, FieldChrome::Bare, FieldState::default());
            for state in [FieldState::default(), FOCUSED, INVALID] {
                assert_eq!(field_visuals(tokens, FieldChrome::Framed, state), bare);
            }

            let disabled = field_visuals(tokens, FieldChrome::Framed, DISABLED);
            assert_eq!(disabled.opacity, 1.0);
            assert_eq!(disabled.text, content.with_alpha_percent(40));
            assert_eq!(disabled.placeholder, content.with_alpha_percent(20));
            assert_eq!(
                (disabled.background, disabled.padding_x, disabled.padding_y),
                (bare.background, bare.padding_x, bare.padding_y)
            );
            assert_eq!(disabled.shadow, None);
            let bare_disabled = field_visuals(tokens, FieldChrome::Bare, DISABLED);
            assert_eq!(bare_disabled.opacity, 0.55);
            assert_eq!(bare_disabled.text, content);
        }
    }

    #[test]
    fn a_bare_field_draws_no_frame_in_any_state() {
        for state in [FieldState::default(), FOCUSED, HOVERED, INVALID, DISABLED] {
            let visuals = field_visuals(&DARK, FieldChrome::Bare, state);

            assert_eq!(visuals.background, Rgba::TRANSPARENT);
            assert_eq!(visuals.shadow, None);
            assert_eq!(visuals.ring, None);
            assert_eq!(visuals.padding_x, 4.0);
            assert_eq!(visuals.text, DARK.roles.text_primary);
        }
    }
}
