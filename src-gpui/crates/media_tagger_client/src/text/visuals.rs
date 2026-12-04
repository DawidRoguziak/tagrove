//! What a text field looks like in each state, from the theme tokens, in the look of
//! design v2: `rounded-md` (12), a 1px `outline_variant` edge, a 2px `primary` edge
//! while focused, the placeholder in `outline` (the fields of the mockups).

use crate::theme::{Rgba, Shadow, ThemeName, ThemeTokens, RADII};

/// The width of the caret in pixels (WebKit draws it one pixel wide).
pub const CARET_WIDTH: f32 = 1.0;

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
    /// time: it takes the colours of daisyUI's `.input:disabled`, 40 % of the base
    /// content for the text and 20 % for the placeholder.
    Framed,
    /// A field with a border of its own and more padding, as the tag list's filter
    /// (`px-3 py-2.5`): the edge is a border, focused `primary` with the focused edge
    /// inside it.
    Outlined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FieldState {
    pub focused: bool,
    pub disabled: bool,
}

/// Colours and measures of a field in one state. Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldVisuals {
    /// `surface_container_lowest` in the light mode, `surface_container` in the dark
    /// one; transparent for [`FieldChrome::Bare`].
    pub background: Rgba,
    /// A 1px border, drawn inside the field's bounds; only [`FieldChrome::Outlined`]
    /// has one. With a border, the inset shadows lie inside it (in the padding box), as
    /// CSS draws them.
    pub border: Option<Rgba>,
    pub text: Rgba,
    /// `outline`
    pub placeholder: Rgba,
    /// The caret has the colour of the text (`caret-color: auto`).
    pub caret: Rgba,
    /// The selection: `primary` with `on_primary` text.
    pub selection_background: Rgba,
    pub selection_text: Rgba,
    /// The edge and the focused edge, drawn as inset box shadows (the theme's `field`
    /// and `field_focus`). Empty for [`FieldChrome::Bare`] and for
    /// [`FieldChrome::Outlined`] at rest, whose edge is its border.
    pub shadows: &'static [Shadow],
    pub radius: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    /// `input:disabled` is drawn at 0.55. A [`FieldChrome::Framed`] field leaves that
    /// to its container.
    pub opacity: f32,
}

/// `px-3 py-2` of the mockups' fields.
const PADDING_Y: f32 = 8.0;
const PADDING_X: f32 = 12.0;
/// Tailwind `px-1`, the horizontal padding of the tag editor's inner field.
const BARE_PADDING_X: f32 = 4.0;
/// Tailwind `px-3 py-2.5` of an outlined field.
const OUTLINED_PADDING_X: f32 = 12.0;
const OUTLINED_PADDING_Y: f32 = 10.0;
/// `opacity` of `input:disabled`.
const DISABLED_OPACITY: f32 = 0.55;
/// daisyUI's `.input:disabled`: `color: color-mix(in oklab, var(--color-base-content)
/// 40%, transparent)`, and its placeholder `color: var(--color-base-content); opacity:
/// 0.2`.
pub const FRAMED_DISABLED_TEXT_PERCENT: u8 = 40;
pub const FRAMED_DISABLED_PLACEHOLDER_PERCENT: u8 = 20;

pub fn field_visuals(tokens: &ThemeTokens, chrome: FieldChrome, state: FieldState) -> FieldVisuals {
    let roles = &tokens.roles;
    let focused = state.focused && !state.disabled;
    let fill = match tokens.name {
        ThemeName::Light => roles.surface_container_lowest,
        ThemeName::Dark => roles.surface_container,
    };
    let (background, border, shadows, padding_x, padding_y) = match chrome {
        FieldChrome::Boxed => (
            fill,
            None,
            if focused {
                tokens.shadows.field_focus
            } else {
                tokens.shadows.field
            },
            PADDING_X,
            PADDING_Y,
        ),
        FieldChrome::Bare | FieldChrome::Framed => {
            (Rgba::TRANSPARENT, None, &[][..], BARE_PADDING_X, PADDING_Y)
        }
        FieldChrome::Outlined => {
            let (border, shadows) = if focused {
                (roles.primary, tokens.shadows.field_focus)
            } else {
                (roles.outline_variant, &[][..])
            };
            (
                fill,
                Some(border),
                shadows,
                OUTLINED_PADDING_X,
                OUTLINED_PADDING_Y,
            )
        }
    };
    let framed_disabled = chrome == FieldChrome::Framed && state.disabled;
    FieldVisuals {
        background,
        border,
        text: if framed_disabled {
            roles
                .on_surface
                .with_alpha_percent(FRAMED_DISABLED_TEXT_PERCENT)
        } else {
            roles.on_surface
        },
        placeholder: if framed_disabled {
            roles
                .on_surface
                .with_alpha_percent(FRAMED_DISABLED_PLACEHOLDER_PERCENT)
        } else {
            roles.outline
        },
        caret: roles.on_surface,
        selection_background: roles.primary,
        selection_text: roles.on_primary,
        shadows,
        radius: RADII.md,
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
        disabled: false,
    };
    const DISABLED: FieldState = FieldState {
        focused: false,
        disabled: true,
    };

    fn fill(tokens: &ThemeTokens) -> Rgba {
        match tokens.name {
            ThemeName::Light => tokens.roles.surface_container_lowest,
            ThemeName::Dark => tokens.roles.surface_container,
        }
    }

    /// The fields of the mockups: `px-3 py-2 rounded-md bg-surface-container-lowest
    /// dark:bg-surface-container border border-outline-variant text-on-surface
    /// placeholder:text-outline`.
    #[test]
    fn a_boxed_field_uses_the_roles_of_its_theme() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let visuals = field_visuals(tokens, FieldChrome::Boxed, FieldState::default());

            assert_eq!(visuals.background, fill(tokens));
            assert_eq!(visuals.border, None);
            assert_eq!(visuals.text, roles.on_surface);
            assert_eq!(visuals.caret, roles.on_surface);
            assert_eq!(visuals.placeholder, roles.outline);
            assert_eq!(visuals.selection_background, roles.primary);
            assert_eq!(visuals.selection_text, roles.on_primary);
            assert_eq!(visuals.shadows, tokens.shadows.field);
            assert_eq!(
                visuals.shadows,
                [Shadow::ring(true, 1.0, roles.outline_variant)]
            );
            assert_eq!(
                (visuals.radius, visuals.padding_x, visuals.padding_y),
                (12.0, 12.0, 8.0)
            );
            assert_eq!(visuals.opacity, 1.0);
        }
        assert_ne!(
            field_visuals(&LIGHT, FieldChrome::Boxed, FieldState::default()).background,
            field_visuals(&DARK, FieldChrome::Boxed, FieldState::default()).background
        );
    }

    /// `focus-visible:ring-2 focus-visible:ring-primary`: a 2px `primary` edge.
    #[test]
    fn focus_swaps_the_edge_for_a_two_pixel_primary_one() {
        let visuals = field_visuals(&DARK, FieldChrome::Boxed, FOCUSED);

        assert_eq!(visuals.shadows, DARK.shadows.field_focus);
        assert_eq!(
            visuals.shadows,
            [Shadow::ring(true, 2.0, DARK.roles.primary)]
        );
        assert_eq!(visuals.opacity, 1.0);
    }

    #[test]
    fn a_disabled_field_is_dimmed_and_never_shows_the_focused_edge() {
        let both = FieldState {
            focused: true,
            disabled: true,
        };
        for state in [DISABLED, both] {
            let visuals = field_visuals(&LIGHT, FieldChrome::Boxed, state);

            assert_eq!(visuals.opacity, 0.55);
            assert_eq!(visuals.shadows, LIGHT.shadows.field);
        }
    }

    /// The tag list's filter keeps its own border and padding (`px-3 py-2.5`).
    #[test]
    fn an_outlined_field_has_a_border_of_its_own() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let rest = field_visuals(tokens, FieldChrome::Outlined, FieldState::default());

            assert_eq!(rest.background, fill(tokens));
            assert_eq!(rest.border, Some(roles.outline_variant));
            assert!(rest.shadows.is_empty());
            assert_eq!(rest.placeholder, roles.outline);
            assert_eq!(
                (rest.radius, rest.padding_x, rest.padding_y),
                (12.0, 12.0, 10.0)
            );

            let focused = field_visuals(tokens, FieldChrome::Outlined, FOCUSED);
            assert_eq!(focused.border, Some(roles.primary));
            assert_eq!(focused.shadows, tokens.shadows.field_focus);

            let disabled = field_visuals(tokens, FieldChrome::Outlined, DISABLED);
            assert_eq!(disabled.border, rest.border);
            assert_eq!(disabled.opacity, 0.55);
        }
    }

    /// The rename field of the duplicate resolver: its frame carries the 0.55 of a
    /// disabled field, so the text inside is 40 % of the text colour once (0.22 in
    /// all), not 0.55 twice (0.30).
    #[test]
    fn a_framed_field_takes_the_disabled_colours_and_no_opacity() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let content = tokens.roles.on_surface;
            let bare = field_visuals(tokens, FieldChrome::Bare, FieldState::default());
            for state in [FieldState::default(), FOCUSED] {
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
            assert!(disabled.shadows.is_empty());
            // The inner field of the tag editor is a field of its own: 0.55.
            let bare_disabled = field_visuals(tokens, FieldChrome::Bare, DISABLED);
            assert_eq!(bare_disabled.opacity, 0.55);
            assert_eq!(bare_disabled.text, content);
        }
    }

    #[test]
    fn a_bare_field_draws_no_frame_in_any_state() {
        for state in [FieldState::default(), FOCUSED, DISABLED] {
            let visuals = field_visuals(&DARK, FieldChrome::Bare, state);

            assert_eq!(visuals.background, Rgba::TRANSPARENT);
            assert!(visuals.shadows.is_empty());
            assert_eq!(visuals.padding_x, 4.0);
            assert_eq!(visuals.text, DARK.roles.on_surface);
        }
    }
}
