//! The active theme as a GPUI global, and the conversions from the client's tokens to
//! GPUI values. The tokens themselves are `media_tagger_client::theme`.
//!
//! The active theme is a palette in a mode (`Theme`). Every control reads it when it
//! renders, unless it is given one (the `kit` board draws both modes side by side).
//! [`set_active`] redraws every window; a text field made with `TextInput::themed`
//! follows it as well.

use gpui::{
    div, point, prelude::*, px, relative, rgba, App, BoxShadow, Div, FontWeight, Global, Hsla,
};

/// The application background (`bg_canvas`) of `theme`.
pub fn background(theme: Theme) -> Hsla {
    color(theme.tokens().roles.bg_canvas)
}
use media_tagger_client::{
    controls::FocusRing,
    theme::{Rgba, Shadow, Theme, TYPOGRAPHY},
};

use super::fonts;

/// The theme the application draws with: the palette and the mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActiveTheme(pub Theme);

impl Global for ActiveTheme {}

/// Sets the default theme unless one is set. Part of `ui::init`.
pub fn init(cx: &mut App) {
    if !cx.has_global::<ActiveTheme>() {
        cx.set_global(ActiveTheme::default());
    }
}

/// The active theme; the default palette in the dark mode before [`init`].
pub fn active(cx: &App) -> Theme {
    cx.try_global::<ActiveTheme>()
        .map(|theme| theme.0)
        .unwrap_or_default()
}

/// Switches the theme of every window; a bare mode takes the default palette.
pub fn set_active(theme: impl Into<Theme>, cx: &mut App) {
    let theme = theme.into();
    if cx.try_global::<ActiveTheme>().map(|active| active.0) == Some(theme) {
        return;
    }
    cx.set_global(ActiveTheme(theme));
    cx.refresh_windows();
}

pub fn color(color: Rgba) -> Hsla {
    rgba(color.to_rgba_u32()).into()
}

pub fn box_shadow(shadow: &Shadow) -> BoxShadow {
    BoxShadow {
        color: color(shadow.color),
        offset: point(px(shadow.offset_x), px(shadow.offset_y)),
        blur_radius: px(shadow.blur),
        spread_radius: px(shadow.spread),
        inset: shadow.inset,
    }
}

pub fn box_shadows(shadows: &[Shadow]) -> Vec<BoxShadow> {
    shadows.iter().map(box_shadow).collect()
}

/// The shadows of an element filled with `fill` and drawn at `opacity`. CSS draws an
/// outer `box-shadow` only outside the border box, while GPUI draws it beneath the whole
/// element (`fs_shadow` of its renderer has no hole), so a fill that lets the
/// background through would show the shadow inside. Such an element keeps only its
/// inset shadows: a faint edge outside it is lost instead of its colour inside.
pub fn shadows_beneath(shadows: &[Shadow], fill: Rgba, opacity: f32) -> Vec<BoxShadow> {
    let see_through = fill.a < u8::MAX || opacity < 1.0;
    shadows
        .iter()
        .filter(|shadow| shadow.inset || !see_through)
        .map(box_shadow)
        .collect()
}

/// Smoothly ramped shadows for an opaque floating surface (`Modal`, `Popover`, Lightbox
/// shell) fading in or out via `.opacity(opacity)`.
///
/// Unlike [`shadows_beneath`], which drops outer shadows abruptly while `opacity < 1.0`
/// and snaps them back in at `opacity == 1.0` (causing a visible bright rim around modal
/// edges during the fade), this keeps inset shadows intact and scales each outer
/// shadow's alpha by `opacity.clamp(0.0, 1.0)`. Combined with GPUI's own
/// `element_opacity` multiplication in `paint_shadows`, outer shadows ramp smoothly as
/// `opacity^2` from `0% -> 100%` — negligible behind low-opacity fills and seamless at
/// rest with zero snap-in. Translucent fills (`fill.a < 255`) still keep inset shadows
/// only.
pub fn fading_shadows(shadows: &[Shadow], fill: Rgba, opacity: f32) -> Vec<BoxShadow> {
    let factor = opacity.clamp(0.0, 1.0);
    shadows
        .iter()
        .filter(|shadow| shadow.inset || (fill.a == u8::MAX && factor > 0.0))
        .map(|shadow| {
            let mut out = box_shadow(shadow);
            if !shadow.inset && factor < 1.0 {
                out.color.a *= factor;
            }
            out
        })
        .collect()
}

pub fn weight(weight: f32) -> FontWeight {
    FontWeight(weight)
}

/// Styles `root`, a window's root element, in `theme`: the font, size, line height and
/// colours of `:root` and `body` (`text_primary` on `bg_canvas`). A bare mode takes the
/// default palette.
pub fn app_root(root: Div, theme: impl Into<Theme>) -> Div {
    let roles = &theme.into().tokens().roles;
    root.size_full()
        .font_family(fonts::SANS)
        .text_size(px(TYPOGRAPHY.body_size))
        .line_height(relative(TYPOGRAPHY.root_line_height))
        .text_color(color(roles.text_primary))
        .bg(color(roles.bg_canvas))
}

/// The widths of the borders of the element a [`focus_ring`] is drawn around, in
/// pixels. An element without a border is [`RingBorder::NONE`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RingBorder {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl RingBorder {
    pub const NONE: Self = Self::all(0.0);

    /// The same border on every side (`border`).
    pub const fn all(width: f32) -> Self {
        Self {
            top: width,
            right: width,
            bottom: width,
            left: width,
        }
    }

    /// A border on the top edge only (`border-t`).
    pub const fn top(width: f32) -> Self {
        Self {
            top: width,
            ..Self::NONE
        }
    }

    /// A border on the bottom edge only (`border-b-2`).
    pub const fn bottom(width: f32) -> Self {
        Self {
            bottom: width,
            ..Self::NONE
        }
    }
}

/// The debug selector of the ring [`focus_ring`] draws, unless its caller gives it
/// another. One element has the keyboard focus at a time, so one ring is drawn.
pub const FOCUS_RING_SELECTOR: &str = "focus-ring";

/// The `:focus-visible` outline of an element with corner radius `radius` and the
/// borders `border`, as a child that the element must be `relative` for. It draws
/// outside the element and takes no input.
///
/// A CSS outline is measured from the border box. An absolutely placed child is laid
/// out from the padding box, inside the borders, so each side is moved out by the
/// border under it; without that the ring of a bordered element lies that much closer
/// than the outline. `radius` is the element's own, of its border box.
pub fn focus_ring(ring: FocusRing, radius: f32, border: RingBorder) -> Div {
    let outset = ring.outset();
    let frame = div()
        .debug_selector(|| FOCUS_RING_SELECTOR.to_owned())
        .absolute()
        .top(px(-(outset + border.top)))
        .left(px(-(outset + border.left)))
        .right(px(-(outset + border.right)))
        .bottom(px(-(outset + border.bottom)))
        .rounded(px(radius + outset))
        .border_color(color(ring.color));
    if ring.width >= 2.0 {
        frame.border_2()
    } else {
        frame.border_1()
    }
}

/// [`focus_ring`] for an element without a corner radius: the outline of a square box
/// has square corners.
pub fn square_focus_ring(ring: FocusRing, border: RingBorder) -> Div {
    focus_ring(ring, -ring.outset(), border)
}

#[cfg(test)]
mod tests {
    use media_tagger_client::theme::{Rgba, Shadow, LIGHT};

    use super::{fading_shadows, shadows_beneath};

    #[test]
    fn a_see_through_element_keeps_only_its_inset_shadows() {
        let roles = LIGHT.roles;
        let outer = LIGHT.shadows.sm;
        assert!(!outer.is_empty() && outer.iter().all(|shadow| !shadow.inset));
        assert_eq!(shadows_beneath(outer, roles.accent, 1.0).len(), outer.len());
        assert!(shadows_beneath(outer, roles.accent.with_alpha_percent(12), 1.0).is_empty());
        assert!(shadows_beneath(outer, roles.accent, 0.5).is_empty());
        assert!(shadows_beneath(outer, Rgba::TRANSPARENT, 1.0).is_empty());

        let ring = [Shadow::ring(true, 1.0, roles.border_default)];
        assert_eq!(shadows_beneath(&ring, Rgba::TRANSPARENT, 0.5).len(), 1);
    }

    #[test]
    fn fading_shadows_ramps_opaque_outer_shadows_smoothly_without_snap() {
        let roles = LIGHT.roles;
        let outer = LIGHT.shadows.lg;
        assert!(fading_shadows(outer, roles.bg_surface, 0.0).is_empty());
        let mid = fading_shadows(outer, roles.bg_surface, 0.5);
        let full = fading_shadows(outer, roles.bg_surface, 1.0);
        assert_eq!(mid.len(), full.len());
        for (m, f) in mid.iter().zip(&full) {
            assert!(
                (m.color.a - f.color.a * 0.5).abs() < 1e-5,
                "mid shadow alpha should scale linearly with opacity"
            );
        }
        assert!(fading_shadows(outer, roles.bg_surface.with_alpha_percent(50), 0.5).is_empty());
    }
}
