//! Measures of the search field in the gallery header and of its suggestion popover,
//! in CSS pixels (Design System v3.1, `docs/design-v3/layouts.md` §1).

/// The search field box (`30px`, `RADII.sm`, `bg_input`) and its adjacent Primary
/// `Search` button (`gap: 6px`).
pub mod field {
    use crate::theme::RADII;

    /// Total height of the search box and adjacent Search button.
    pub const HEIGHT: f32 = 30.0;
    /// Corner radius (`RADII.sm`, `6px`).
    pub const RADIUS: f32 = RADII.sm;
    pub const GAP: f32 = 6.0;
    pub const PADDING_LEFT: f32 = 10.0;
    pub const PADDING_RIGHT: f32 = 4.0;
    pub const PADDING_Y: f32 = 0.0;
    /// The field's 1px border.
    pub const BORDER: f32 = 1.0;
    /// The leading magnifier icon (`14px`).
    pub const ICON_SIZE: f32 = 14.0;
    /// The bare input height inside the 1px border (`28 + 2*1 = 30px`).
    pub const INPUT_HEIGHT: f32 = 28.0;
    /// The clear button (`IconName::Close`): a 22px transparent button with a 13px icon.
    pub const CLEAR_SIZE: f32 = 22.0;
    pub const CLEAR_ICON_SIZE: f32 = 13.0;
    /// The Primary Search button (`30px`, adjacent to the field box).
    pub const SUBMIT_HEIGHT: f32 = 30.0;
    pub const SUBMIT_GAP: f32 = 6.0;
    pub const SUBMIT_FONT_SIZE: f32 = crate::theme::TYPOGRAPHY.label_md.size;

    /// Where the input's box starts, from the frame's left edge: border, padding,
    /// magnifier and gap.
    pub fn input_left() -> f32 {
        BORDER + PADDING_LEFT + ICON_SIZE + GAP
    }
}

/// A chip of the field (plan new-design-v2, D16; ADR 0072): the [`TagChip`]
/// (`crate::controls::TagChipSize::Search`: 18 px high, a 14 px icon, a 14 px × with a
/// 12 px cross). The chips stand 4 px apart and 4 px before the input, on one line that
/// never wraps.
pub mod chip {
    use crate::{
        controls::{tag_chip_border, tag_chip_colors, TagChipColors, TagChipSize},
        library::TagStyle,
        search::ChipKind,
        theme::{ColorRoles, Rgba, ThemeTokens},
    };

    /// Between two chips, and between the last chip and the input (`gap-1`).
    pub const ROW_GAP: f32 = 4.0;
    /// The input keeps this much room (`min-w-[80px]`); the chips before it give way
    /// and show their end.
    pub const INPUT_MIN_WIDTH: f32 = 80.0;

    /// The fill and the ink of a chip: a tag on `bg_elevated`, an excluded
    /// tag on `danger_subtle`, an operator on `bg_active` (in mono).
    pub fn colors(roles: &ColorRoles, kind: ChipKind) -> (Rgba, Rgba) {
        match kind {
            ChipKind::Tag => (roles.bg_elevated, roles.text_primary),
            ChipKind::NegatedTag => (roles.danger_subtle, roles.danger),
            ChipKind::Operator => (roles.bg_active, roles.text_secondary),
        }
    }

    /// The 1px border of a search chip (`danger_border` for negated tags,
    /// subtle translucent edge for custom-coloured tags, `border_default` otherwise).
    pub fn border(tokens: &ThemeTokens, kind: ChipKind, custom_background: bool) -> Rgba {
        match kind {
            ChipKind::NegatedTag => tokens.roles.danger_border,
            ChipKind::Tag => tag_chip_border(tokens, custom_background),
            ChipKind::Operator => tokens.roles.border_default,
        }
    }

    /// The colours a chip is drawn in: an included tag in its own colours (its `style`),
    /// everything else in the look of its kind. An excluded tag keeps the error look
    /// whatever colours the tag has, so an exclusion is never mistaken for an inclusion.
    pub fn tag_colors(roles: &ColorRoles, kind: ChipKind, style: TagStyle) -> TagChipColors {
        let themed = colors(roles, kind);
        match kind {
            ChipKind::Tag => tag_chip_colors(style, roles, themed, roles.bg_input),
            ChipKind::NegatedTag | ChipKind::Operator => TagChipColors {
                background: themed.0,
                text: themed.1,
                custom_background: false,
                custom_text: false,
            },
        }
    }

    /// A chip is 18 px high: one `label-sm` line and `py-0.5`.
    pub fn height() -> f32 {
        TagChipSize::Search.metrics().height
    }
}

/// The key hint: `px-1.5 py-0.5 rounded-[4px] bg-elevated mono-sm`.
pub mod shortcut_hint {
    use crate::theme::RADII;

    pub const RADIUS: f32 = RADII.xs;
    pub const PADDING_Y: f32 = 2.0;
    pub const PADDING_X: f32 = 6.0;
    /// `mono-sm`: 11/16.
    pub const FONT_SIZE: f32 = crate::theme::TYPOGRAPHY.mono_sm.size;
    pub const LINE_HEIGHT: f32 = 16.0;
    /// The hint of a platform that is not macOS; key names are not translated.
    pub const TEXT: &str = "Ctrl K";
}

/// One clickable syntax mini-chip in the quiet bottom bar of the search autocomplete
/// popover (`docs/design-v3/layouts.md` §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxHint {
    /// Short identifier for debug selectors and element IDs.
    pub id: &'static str,
    /// Monospace token shown on the mini-chip (`-tag`, `tags`, `tags:N`, `gN:`).
    pub label: &'static str,
    /// Prefix inserted into the search draft when clicked.
    pub insert: &'static str,
}

/// The quiet syntax quick-insert bar inside the search autocomplete popover.
pub const SYNTAX_HINTS: &[SyntaxHint] = &[
    SyntaxHint {
        id: "exclude",
        label: "-tag",
        insert: "-",
    },
    SyntaxHint {
        id: "untagged",
        label: "tags",
        insert: "tags",
    },
    SyntaxHint {
        id: "count",
        label: "tags:N",
        insert: "tags:",
    },
    SyntaxHint {
        id: "group",
        label: "gN:",
        insert: "gN:",
    },
];

/// The validation alert inside the island, below the tools row.
pub mod alert {
    /// Between the tools row and the alert (the island's row gap).
    pub const PADDING_TOP: f32 = 4.0;
}

/// The suggestion list below the input: a `rounded-md` popover on
/// `surface_container_lowest` (light) or `surface_container_low` (dark), the active row
/// `primary` at 12 %.
pub mod list {
    /// Between the capsule and the list.
    pub const GAP: f32 = 8.0;
    /// The list hangs below the input, which chips can make narrow: it is at least
    /// this wide.
    pub const MIN_WIDTH: f32 = 240.0;
    /// 288 px or 45 % of the window's height.
    pub const MAX_HEIGHT: f32 = 288.0;
    pub const MAX_HEIGHT_VIEWPORT_FRACTION: f32 = 0.45;
    /// `p-1.5`, `gap-0.5`.
    pub const PADDING: f32 = 6.0;
    pub const ITEM_GAP: f32 = 2.0;
    /// An option: `px-2.5 py-[7px]`, with the tag's icon before the text and a dot in
    /// the tag's colour after it.
    pub const OPTION_GAP: f32 = 8.0;
    pub const OPTION_ICON_SIZE: f32 = 16.0;
    pub const OPTION_DOT_SIZE: f32 = 8.0;
    pub const OPTION_PADDING_X: f32 = 10.0;
    pub const OPTION_PADDING_Y: f32 = 7.0;
    /// The active option's fill: `primary` at 12 %.
    pub const ACTIVE_FILL_PERCENT: u8 = 12;
    /// An option under the pointer: `on_surface` at 8 %.
    pub const HOVER_FILL_PERCENT: u8 = 8;

    /// The list's height limit in a window `viewport_height` tall.
    pub fn max_height(viewport_height: f32) -> f32 {
        MAX_HEIGHT.min(viewport_height * MAX_HEIGHT_VIEWPORT_FRACTION)
    }
}

/// Splits `value` into runs at the highlighted byte ranges (`renderHighlightedMatch`):
/// `(text, highlighted)` in order. Ranges are clamped to the text and to character
/// boundaries; overlapping ones are merged.
pub fn highlight_runs<'a>(
    value: &'a str,
    ranges: &[std::ops::Range<usize>],
) -> Vec<(&'a str, bool)> {
    let mut sorted: Vec<_> = ranges.to_vec();
    sorted.sort_by_key(|range| range.start);
    let floor = |mut at: usize| {
        at = at.min(value.len());
        while !value.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let mut runs = Vec::new();
    let mut cursor = 0;
    for range in sorted {
        let start = floor(range.start).max(cursor);
        let end = floor(range.end);
        if start > cursor {
            runs.push((&value[cursor..start], false));
        }
        if end > start {
            runs.push((&value[start..end], true));
        }
        cursor = cursor.max(end);
    }
    if cursor < value.len() {
        runs.push((&value[cursor..], false));
    }
    runs
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::{field, highlight_runs, list};

    #[test]
    fn the_input_starts_31_pixels_into_the_field() {
        // The border, 10 px left padding, 14 px magnifier and 6 px gap.
        assert_eq!(field::ICON_SIZE, 14.0);
        assert_eq!(field::input_left(), 1.0 + 10.0 + 14.0 + 6.0);
        // The search field and adjacent Search button share the 30 px height.
        assert_eq!(
            field::INPUT_HEIGHT + 2.0 * (field::PADDING_Y + field::BORDER),
            field::HEIGHT
        );
        assert_eq!(field::SUBMIT_HEIGHT, field::HEIGHT);
    }

    #[test]
    fn a_chip_is_a_20_pixel_chip_with_a_14_pixel_remove_button() {
        use super::chip;
        use crate::{search::ChipKind, theme::Theme};
        let metrics = crate::controls::TagChipSize::Search.metrics();
        assert_eq!(chip::height(), 20.0);
        assert_eq!(metrics.font_size, 11.0);
        assert_eq!(
            metrics.line_height + 2.0 * metrics.padding_y(false) + 2.0 * metrics.border,
            20.0
        );
        assert!(metrics.remove_size <= chip::height());
        // The chip fits the input's line.
        assert!(chip::height() <= field::INPUT_HEIGHT);
        for theme in [
            Theme::from(crate::theme::ThemeName::Light),
            Theme::from(crate::theme::ThemeName::Dark),
        ] {
            let roles = &theme.tokens().roles;
            assert_eq!(
                chip::colors(roles, ChipKind::Tag),
                (roles.bg_elevated, roles.text_primary)
            );
            assert_eq!(
                chip::colors(roles, ChipKind::NegatedTag),
                (roles.danger_subtle, roles.danger)
            );
            assert_eq!(
                chip::colors(roles, ChipKind::Operator).1,
                roles.text_secondary
            );
        }
    }

    /// A tag's colours show on its chip; an exclusion keeps the error look whatever
    /// colours the tag has, and an operator is no tag.
    #[test]
    fn an_excluded_tag_keeps_its_error_look_and_an_included_one_takes_its_colours() {
        use super::chip;
        use crate::{library::TagStyle, search::ChipKind, theme::Theme};
        let style = TagStyle {
            text_color: Some(0x11_22_33_ff),
            bg_color: Some(0xaa_bb_cc_ff),
        };
        for theme in [
            Theme::from(crate::theme::ThemeName::Light),
            Theme::from(crate::theme::ThemeName::Dark),
        ] {
            let roles = &theme.tokens().roles;
            let included = chip::tag_colors(roles, ChipKind::Tag, style);
            assert_eq!(included.background, crate::controls::rgba_of(0xaa_bb_cc_ff));
            assert_eq!(included.text, crate::controls::rgba_of(0x11_22_33_ff));
            for kind in [ChipKind::NegatedTag, ChipKind::Operator] {
                let colors = chip::tag_colors(roles, kind, style);
                let (fill, ink) = chip::colors(roles, kind);
                assert_eq!((colors.background, colors.text), (fill, ink));
                assert!(!colors.custom_background && !colors.custom_text);
            }
            let plain = chip::tag_colors(roles, ChipKind::Tag, TagStyle::default());
            assert_eq!(
                (plain.background, plain.text),
                chip::colors(roles, ChipKind::Tag)
            );
        }
    }

    #[test]
    fn the_key_hint_is_a_20_pixel_pill_in_mono() {
        use super::shortcut_hint::{FONT_SIZE, LINE_HEIGHT, PADDING_Y};
        assert_eq!(LINE_HEIGHT + 2.0 * PADDING_Y, 20.0);
        assert_eq!(FONT_SIZE, 11.0);
    }

    #[test]
    fn runs_cover_the_text_once() {
        assert_eq!(
            highlight_runs("scatter", &[1..4]),
            [("s", false), ("cat", true), ("ter", false)]
        );
        assert_eq!(highlight_runs("cat", &[]), [("cat", false)]);
        assert_eq!(
            highlight_runs("cart", &[3..4, 0..2, 1..2]),
            [("ca", true), ("r", false), ("t", true)]
        );
        assert_eq!(highlight_runs("żółw", &[1..3, 0..99]), [("żółw", true)]);
    }

    #[test]
    fn a_range_ending_inside_a_character_is_clamped_down_to_its_start() {
        // "ż" is two bytes.
        assert_eq!(highlight_runs("żab", &[0..1]), [("żab", false)]);
        assert_eq!(highlight_runs("żab", &[0..2]), [("ż", true), ("ab", false)]);
        // A start inside the character moves down to it, so the character is covered.
        assert_eq!(highlight_runs("żab", &[1..3]), [("ża", true), ("b", false)]);
    }

    #[test]
    fn the_list_is_at_most_288_pixels_or_45_percent_of_the_window() {
        assert_eq!(list::max_height(1000.0), 288.0);
        assert_eq!(list::max_height(600.0), 270.0);
    }
}
