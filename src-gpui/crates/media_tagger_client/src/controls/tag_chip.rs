//! `TagChip`: the one look of a tag as a chip, in four size classes (plan "tags v2",
//! stage 5). The search field, the tag editor of the lightbox and of the bulk dock, the
//! tag list window and the suggestion rows draw the same chip; this module holds its
//! measures and colours without a GUI, and the adapter (`media_tagger_gpui::ui::tag_chip`)
//! draws them.
//!
//! # Size classes
//!
//! | class | height | radius | icon | where |
//! | --- | --- | --- | --- | --- |
//! | [`TagChipSize::Search`] | 20 | 4 | 12 | the chips of the search field |
//! | [`TagChipSize::Editor`] | 24 | 5 | 14 | the tag editor (lightbox, bulk dock) |
//! | [`TagChipSize::List`] | 27 | 6 | 16 | the tag list modal, settings tags rows, live Tag Editor header |
//! | [`TagChipSize::Row`] | 32 | 6 | 18 | search autocomplete rows & large pickers |
//!
//! The height is the border box of a chip of one line. An icon never makes a chip
//! taller: [`TagChipMetrics::padding_y`] takes the room the icon needs from the
//! padding, so chips with and without icons stand in one row at one height.
//!
//! # Colours
//!
//! [`tag_chip_colors`] turns a tag's [`TagStyle`] (its own colours, else its category's)
//! into the fill and the ink of a chip. A tag without colours keeps the look the place
//! gives its chips (`themed`); a tag with a background and no text colour gets the more
//! readable of two theme inks over it ([`TagStyle::text_over`]), composed over the
//! surface the chip stands on, so it stays readable in the light and the dark theme.

use crate::{
    library::TagStyle,
    theme::{ColorRoles, Rgba, ThemeName, ThemeTokens, RADII, TAG_CHIP_HEIGHTS, TYPOGRAPHY},
};

/// How big a tag chip is drawn; see the module's table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagChipSize {
    Search,
    Editor,
    List,
    Row,
}

/// The measures of one size class, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TagChipMetrics {
    /// The border box of a chip of one line.
    pub height: f32,
    /// The round icon's diameter.
    pub icon: f32,
    /// The edge of the chip; it takes room from the box.
    pub border: f32,
    /// Before the label when there is no icon.
    pub padding_left: f32,
    /// After the label when there is no ×.
    pub padding_right: f32,
    /// After the label when there is a ×: the × sits closer to the edge.
    pub padding_right_removable: f32,
    /// Between the icon, the label and the ×.
    pub gap: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: f32,
    pub radius: f32,
    /// The × button and its cross.
    pub remove_size: f32,
    pub remove_icon_size: f32,
}

impl TagChipSize {
    pub const ALL: [Self; 4] = [Self::Search, Self::Editor, Self::List, Self::Row];

    pub fn metrics(self) -> TagChipMetrics {
        match self {
            // `sz-search`: 20px, r=4, icon=12, px=6, label-xs (11/14).
            Self::Search => TagChipMetrics {
                height: TAG_CHIP_HEIGHTS.search,
                icon: 12.0,
                border: 1.0,
                padding_left: 6.0,
                padding_right: 6.0,
                padding_right_removable: 4.0,
                gap: 4.0,
                font_size: TYPOGRAPHY.label_xs.size,
                line_height: TYPOGRAPHY.label_xs.line_height_px(),
                font_weight: TYPOGRAPHY.weight_medium,
                radius: RADII.xs,
                remove_size: 14.0,
                remove_icon_size: 10.0,
            },
            // `sz-editor`: 24px, r=5, icon=14, px=8, label-sm (12/16).
            Self::Editor => TagChipMetrics {
                height: TAG_CHIP_HEIGHTS.editor,
                icon: 14.0,
                border: 1.0,
                padding_left: 8.0,
                padding_right: 8.0,
                padding_right_removable: 5.0,
                gap: 5.0,
                font_size: TYPOGRAPHY.label_sm.size,
                line_height: TYPOGRAPHY.label_sm.line_height_px(),
                font_weight: TYPOGRAPHY.weight_medium,
                radius: 5.0,
                remove_size: 14.0,
                remove_icon_size: 12.0,
            },
            // `sz-list`: 27px, r=6, icon=16, px=9, label-sm (12/16).
            Self::List => TagChipMetrics {
                height: TAG_CHIP_HEIGHTS.list,
                icon: 16.0,
                border: 1.0,
                padding_left: 9.0,
                padding_right: 9.0,
                padding_right_removable: 6.0,
                gap: 5.0,
                font_size: TYPOGRAPHY.label_sm.size,
                line_height: TYPOGRAPHY.label_sm.line_height_px(),
                font_weight: TYPOGRAPHY.weight_medium,
                radius: RADII.sm,
                remove_size: 16.0,
                remove_icon_size: 12.0,
            },
            // `sz-row`: 32px, r=6, icon=18, px=10, label-md (13/18).
            Self::Row => TagChipMetrics {
                height: TAG_CHIP_HEIGHTS.row,
                icon: 18.0,
                border: 1.0,
                padding_left: 10.0,
                padding_right: 10.0,
                padding_right_removable: 6.0,
                gap: 6.0,
                font_size: TYPOGRAPHY.label_md.size,
                line_height: TYPOGRAPHY.label_md.line_height_px(),
                font_weight: TYPOGRAPHY.weight_medium,
                radius: RADII.sm,
                remove_size: 18.0,
                remove_icon_size: 14.0,
            },
        }
    }
}

impl TagChipMetrics {
    /// The room between the border and the icon: the icon is centred in the height.
    fn icon_inset(&self) -> f32 {
        ((self.height - self.icon) / 2.0).max(0.0)
    }

    /// The padding before the first thing of the chip: with an icon, the room that
    /// centres it in the height (the border counts), else [`Self::padding_left`].
    pub fn padding_left(&self, has_icon: bool) -> f32 {
        if has_icon {
            (self.icon_inset() - self.border).max(0.0)
        } else {
            self.padding_left
        }
    }

    /// The padding after the last thing of the chip.
    pub fn padding_right(&self, removable: bool) -> f32 {
        if removable {
            self.padding_right_removable
        } else {
            self.padding_right
        }
    }

    /// The vertical padding that makes a chip of one line [`Self::height`] tall: the
    /// icon, when it is taller than the line, takes its room from the padding.
    pub fn padding_y(&self, has_icon: bool) -> f32 {
        let content = if has_icon {
            self.line_height.max(self.icon)
        } else {
            self.line_height
        };
        ((self.height - 2.0 * self.border - content) / 2.0).max(0.0)
    }

    /// The width of everything but the label: the paddings, the border, the icon and
    /// the × with the gaps next to them.
    pub fn chrome_width(&self, has_icon: bool, removable: bool) -> f32 {
        let mut width = self.padding_left(has_icon) + self.padding_right(removable);
        width += 2.0 * self.border;
        if has_icon {
            width += self.icon + self.gap;
        }
        if removable {
            width += self.remove_size + self.gap;
        }
        width
    }

    /// The border box of a chip whose label is `text_width` wide on one line.
    pub fn chip_width(&self, text_width: f32, has_icon: bool, removable: bool) -> f32 {
        text_width + self.chrome_width(has_icon, removable)
    }

    /// The height of the border box around `text_height` of label (one line or
    /// several): never less than [`Self::height`].
    pub fn chip_height(&self, text_height: f32, has_icon: bool) -> f32 {
        let content = if has_icon {
            text_height.max(self.icon)
        } else {
            text_height
        };
        (content + 2.0 * self.padding_y(has_icon) + 2.0 * self.border).max(self.height)
    }

    /// The icon is drawn in a chip that has one; the placeholder keeps its place.
    pub fn icon_size(&self) -> f32 {
        self.icon
    }
}

/// The fill and the ink of a tag chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagChipColors {
    pub background: Rgba,
    pub text: Rgba,
    /// The tag's own colours decided the fill or the ink (not the theme's look).
    pub custom_background: bool,
    pub custom_text: bool,
}

/// The colour of `0xRRGGBBAA`.
pub fn rgba_of(value: u32) -> Rgba {
    Rgba {
        r: (value >> 24) as u8,
        g: (value >> 16) as u8,
        b: (value >> 8) as u8,
        a: value as u8,
    }
}

/// The inks a computed text colour is chosen from, light first: the theme's primary ink
/// (`text_primary`) and its contrasting canvas colour (`bg_canvas`), ordered by luminance.
pub fn text_candidates(roles: &ColorRoles) -> (Rgba, Rgba) {
    let luminance = |color: Rgba| crate::library::relative_luminance([color.r, color.g, color.b]);
    let (a, b) = (roles.text_primary, roles.bg_canvas);
    if luminance(a) >= luminance(b) {
        (a, b)
    } else {
        (b, a)
    }
}

/// Subtle 1px edge for custom-coloured chips (`rgba(255,255,255,0.16)` Dark /
/// `rgba(0,0,0,0.12)` Light) so they never bleed into matching surfaces.
pub const CUSTOM_CHIP_BORDER_DARK: Rgba = Rgba::rgba(0xffff_ff29);
pub const CUSTOM_CHIP_BORDER_LIGHT: Rgba = Rgba::rgba(0x0000_001f);

/// The 1px border of a chip: `border_default` for default chips, or the subtle translucent
/// edge for custom-coloured chips (`components.md` §3).
pub fn tag_chip_border(tokens: &ThemeTokens, custom_background: bool) -> Rgba {
    if custom_background {
        match tokens.name {
            ThemeName::Dark => CUSTOM_CHIP_BORDER_DARK,
            ThemeName::Light => CUSTOM_CHIP_BORDER_LIGHT,
        }
    } else {
        tokens.roles.border_default
    }
}

/// The colours and 1px border of a default (uncoloured) tag chip:
/// `bg_elevated` + `1px border_default` + `text_primary`.
pub fn default_tag_chip_colors(roles: &ColorRoles) -> (TagChipColors, Rgba) {
    (
        TagChipColors {
            background: roles.bg_elevated,
            text: roles.text_primary,
            custom_background: false,
            custom_text: false,
        },
        roles.border_default,
    )
}

/// The colours and 1px border of a negated search tag chip (`-tag`):
/// `danger_subtle` + `1px danger_border` + `danger`.
pub fn negated_tag_chip_colors(roles: &ColorRoles) -> (TagChipColors, Rgba) {
    (
        TagChipColors {
            background: roles.danger_subtle,
            text: roles.danger,
            custom_background: false,
            custom_text: false,
        },
        roles.danger_border,
    )
}

/// The colours of a chip of a tag with `style`. `themed` is the look of a chip without
/// colours in its place; `surface` is what the chip is drawn on, which the computed
/// ink is composed over. Colours that are not opaque are drawn as they are.
pub fn tag_chip_colors(
    style: TagStyle,
    roles: &ColorRoles,
    themed: (Rgba, Rgba),
    surface: Rgba,
) -> TagChipColors {
    let (light, dark) = text_candidates(roles);
    let text = style
        .text_over(
            surface.to_rgba_u32(),
            light.to_rgba_u32(),
            dark.to_rgba_u32(),
        )
        .map(rgba_of);
    TagChipColors {
        background: style.bg_color.map_or(themed.0, rgba_of),
        text: text.unwrap_or(themed.1),
        custom_background: style.bg_color.is_some(),
        custom_text: text.is_some(),
    }
}

/// How much of its text colour a category's badge takes as its fill, when the category
/// has a text colour and no background (and the accent's share when it has neither).
pub const CATEGORY_BADGE_TINT_PERCENT: u8 = 18;

/// The fill and the ink of the badge that names a tag's category in the tags page's list
/// (`colors` is the category's text colour and background):
///
/// - a background: the fill is that background and the ink is the category's text colour,
///   or, with none, the more readable of the theme's two inks over it
///   ([`tag_chip_colors`]);
/// - only a text colour: the ink is that colour and the fill the same colour at
///   [`CATEGORY_BADGE_TINT_PERCENT`];
/// - no colours: the accent tone, the `primary` ink on `primary` at the same share.
///
/// `surface` is what the badge stands on.
pub fn category_badge_colors(
    colors: (Option<u32>, Option<u32>),
    roles: &ColorRoles,
    surface: Rgba,
) -> (Rgba, Rgba) {
    let (text, background) = colors;
    let accent = roles.accent_text;
    let chip = tag_chip_colors(
        TagStyle {
            text_color: text,
            bg_color: background,
        },
        roles,
        (
            accent.with_alpha_percent(CATEGORY_BADGE_TINT_PERCENT),
            accent,
        ),
        surface,
    );
    let fill = match (text, background) {
        (Some(text), None) => rgba_of(text).with_alpha_percent(CATEGORY_BADGE_TINT_PERCENT),
        _ => chip.background,
    };
    (fill, chip.text)
}

#[cfg(test)]
mod tests;
