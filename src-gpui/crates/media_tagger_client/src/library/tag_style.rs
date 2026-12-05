//! How a tag looks: the colours it resolves to, and the readable text colour over a
//! background that is not opaque.
//!
//! Colours are `0xRRGGBBAA` (the storage format of `tag_meta` and `tag_categories`);
//! `None` is the theme's own look.
//!
//! # Which colour wins
//!
//! The background is the tag's, else the category's, else `None`. The text colour is
//! the tag's, else, only when the tag has no background of its own, the category's,
//! else `None`: a category's text colour was chosen for the category's background, so
//! a tag that sets its own background does not inherit it.
//!
//! # Readable text
//!
//! A tag that has a background and no text colour (`text_color` `None` with a
//! `bg_color`, see [`TagStyle::text_is_computed`]) gets one computed from contrast: [`readable_text_color`] composites the background over
//! the surface the chip is drawn on, so the same chip stays readable on the light and
//! on the dark theme, then picks from the two candidates the one with the higher
//! WCAG contrast ratio. The functions are pure; the view supplies the surface and the
//! candidates from the theme.

use media_tagger_core::models::{TagCategory, TagInfo};

/// Opaque black, `0xRRGGBBAA`.
pub const BLACK: u32 = 0x0000_00ff;
/// Opaque white, `0xRRGGBBAA`.
pub const WHITE: u32 = 0xffff_ffff;

/// The colours a tag resolves to; `None` is the theme's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TagStyle {
    pub text_color: Option<u32>,
    pub bg_color: Option<u32>,
}

impl TagStyle {
    /// The style of `tag` in its `category` (ignored when it is not the tag's): the
    /// background is the tag's, else the category's; the text colour is the tag's, else
    /// the category's only when the tag has no background of its own. A tag with its
    /// own background and no text colour resolves to `text_color: None` with a
    /// `bg_color`: its text is computed from contrast, see
    /// [`text_is_computed`](Self::text_is_computed).
    pub fn resolve(tag: &TagInfo, category: Option<&TagCategory>) -> Self {
        let category = category.filter(|category| Some(category.id) == tag.category_id);
        Self {
            text_color: tag.text_color.or_else(|| {
                category
                    .filter(|_| tag.bg_color.is_none())
                    .and_then(|category| category.text_color)
            }),
            bg_color: tag
                .bg_color
                .or_else(|| category.and_then(|category| category.bg_color)),
        }
    }

    /// Whether the text colour is computed from contrast over the background (a
    /// background and no text colour) rather than set or the theme's.
    pub fn text_is_computed(&self) -> bool {
        self.text_color.is_none() && self.bg_color.is_some()
    }

    /// Whether the theme's look applies: no colour at all.
    pub fn is_themed(&self) -> bool {
        self.text_color.is_none() && self.bg_color.is_none()
    }

    /// The text colour to draw with over `surface`: the resolved one, else, when there
    /// is a background, the more readable of `light` and `dark` over it; `None` when the
    /// theme's text colour applies.
    pub fn text_over(&self, surface: u32, light: u32, dark: u32) -> Option<u32> {
        match (self.text_color, self.bg_color) {
            (Some(text), _) => Some(text),
            (None, Some(bg)) => Some(readable_text_color(bg, surface, light, dark)),
            (None, None) => None,
        }
    }
}

/// `color` drawn over the opaque `surface`, as red, green and blue. The alpha of
/// `surface` is ignored.
pub fn composite_over(color: u32, surface: u32) -> [u8; 3] {
    let alpha = f64::from(color & 0xff) / 255.0;
    let blend = |shift: u32| {
        let top = f64::from((color >> shift) & 0xff);
        let under = f64::from((surface >> shift) & 0xff);
        (top * alpha + under * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [blend(24), blend(16), blend(8)]
}

/// WCAG relative luminance of an sRGB colour, 0 (black) to 1 (white).
pub fn relative_luminance(rgb: [u8; 3]) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

/// WCAG contrast ratio of two luminances, 1 (none) to 21 (black on white).
pub fn contrast_ratio(a: f64, b: f64) -> f64 {
    let (light, dark) = if a >= b { (a, b) } else { (b, a) };
    (light + 0.05) / (dark + 0.05)
}

/// The text colour, `light` or `dark`, with the higher contrast over `bg` drawn on
/// `surface` (the background is composited over the surface, a candidate that is not
/// opaque over that). A tie keeps `dark`.
pub fn readable_text_color(bg: u32, surface: u32, light: u32, dark: u32) -> u32 {
    let ground = composite_over(bg, surface);
    let ground_luminance = relative_luminance(ground);
    let contrast = |candidate: u32| {
        let seen = composite_over(candidate, pack(ground));
        contrast_ratio(relative_luminance(seen), ground_luminance)
    };
    if contrast(light) > contrast(dark) {
        light
    } else {
        dark
    }
}

/// [`readable_text_color`] with [`WHITE`] and [`BLACK`] as the candidates.
pub fn black_or_white_over(bg: u32, surface: u32) -> u32 {
    readable_text_color(bg, surface, WHITE, BLACK)
}

/// An opaque `0xRRGGBBAA` from red, green and blue.
fn pack(rgb: [u8; 3]) -> u32 {
    (u32::from(rgb[0]) << 24) | (u32::from(rgb[1]) << 16) | (u32::from(rgb[2]) << 8) | 0xff
}

#[cfg(test)]
mod tests;
