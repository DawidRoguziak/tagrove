//! Measures and texts of what the grid draws: the area around the tiles, the tile, the
//! status footer and the load error banner, in the look of design v2 (plan
//! new-design-v2, D13). Lengths are CSS pixels.

use std::time::Duration;

use media_tagger_core::models::AssetSummary;

use crate::{
    controls::ChipTone,
    i18n::{I18n, Params},
    theme::CubicBezier,
    thumbs::ThumbnailKey,
};

/// The gallery section around the grid.
pub mod area {
    use crate::gallery::timeline::{TIMELINE_RIGHT, TIMELINE_WIDTH};

    /// `px-page-margin` (24): the window is never narrower than its 1000 px minimum.
    pub const PADDING_LEFT: f32 = 24.0;
    /// Between the floating header and the first row at the top of the result.
    pub const PADDING_TOP: f32 = 24.0;
    /// The right padding that keeps every column clear of the timeline rail, with or
    /// without a rail; it is the page margin too (`TIMELINE_RIGHT` 14 +
    /// `TIMELINE_WIDTH` 10).
    pub const PADDING_RIGHT: f32 = TIMELINE_RIGHT + TIMELINE_WIDTH;
    /// One step of a wheel that reports lines, in pixels.
    pub const WHEEL_LINE: f32 = 20.0;
    /// One step of the Up and Down keys.
    pub const KEY_LINE: f64 = 40.0;
    /// What Page Up and Page Down keep in view of the page before: the viewport's
    /// height times this is the step.
    pub const PAGE_FRACTION: f64 = 0.875;
    /// In selection mode the result ends this far above the viewport's bottom, where
    /// the bulk dock floats.
    pub const BULK_PADDING_BOTTOM: f32 = 88.0;
}

/// What scrolls below the last row: the status footer of a result that has rows and,
/// in selection mode, the room of the bulk dock.
pub fn trail(has_rows: bool, selection_mode: bool) -> f32 {
    if !has_rows {
        return 0.0;
    }
    footer::HEIGHT
        + if selection_mode {
            area::BULK_PADDING_BOTTOM
        } else {
            0.0
        }
}

/// A tile: `rounded-lg` on `surface_container` with a 1px `outline_variant` edge,
/// `primary` under the pointer.
pub mod tile {
    /// The loader's veil: `surface_container_lowest` at 60 %.
    pub const LOADER_VEIL_PERCENT: u8 = 60;
    /// The media chip: `right-2.5 bottom-2.5`.
    pub const CHIP_INSET: f32 = 10.0;
    /// The backplate of a media group reaches this far beyond its tiles.
    pub const GROUP_PLATE_OUTSET: f32 = 6.0;
    /// The backplate's fill: `primary` at 16 %.
    pub const GROUP_PLATE_FILL_PERCENT: u8 = 16;
    /// A selected tile or slot: a 2px `primary` ring.
    pub const SELECTION_RING_WIDTH: f32 = 2.0;
    /// The check mark of a selected tile: a 22 px `primary` circle, `left-2.5 top-2.5`.
    pub const SELECTION_MARK_INSET: f32 = 10.0;
    pub const SELECTION_MARK_SIZE: f32 = 22.0;
    pub const SELECTION_MARK_ICON_SIZE: f32 = 22.0;
    /// The rectangle of a drag selection: `primary` at 20 %.
    pub const SELECTION_RECTANGLE_FILL_PERCENT: u8 = 20;
}

/// `animate-pulse` of a slot whose asset is not loaded:
/// `pulse 2s cubic-bezier(0.4, 0, 0.6, 1) infinite`, opacity 1 → 0.5 → 1.
pub const PLACEHOLDER_PULSE: Duration = Duration::from_secs(2);
pub const PLACEHOLDER_PULSE_EASE: CubicBezier = CubicBezier {
    x1: 0.4,
    y1: 0.0,
    x2: 0.6,
    y2: 1.0,
};

/// The opacity of a pulsing placeholder at `progress` (0..=1) of one period.
pub fn placeholder_pulse_opacity(progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    // Each half of the keyframes is eased on its own.
    let half = if progress < 0.5 {
        progress * 2.0
    } else {
        (1.0 - progress) * 2.0
    };
    1.0 - 0.5 * PLACEHOLDER_PULSE_EASE.sample(half)
}

/// The end of the result: a rule with a mark, the heading and the count.
pub mod footer {
    /// `py-4`, the 40 px mark, the 28 px heading line and the 16 px count line, with
    /// two `gap-2`.
    pub const HEIGHT: f32 = 132.0;
    pub const PADDING_Y: f32 = 16.0;
    pub const PADDING_X: f32 = 20.0;
    pub const GAP: f32 = 8.0;
    /// The rule with the mark: `max-w-sm gap-4`.
    pub const RULE_MAX_WIDTH: f32 = 384.0;
    pub const RULE_GAP: f32 = 16.0;
    /// A 40 px circle with a 20 px icon.
    pub const MARK_SIZE: f32 = 40.0;
    pub const MARK_ICON_SIZE: f32 = 20.0;
    /// `headline-md` in the display family.
    pub const TITLE: crate::theme::TextStep = crate::theme::TYPOGRAPHY.heading_section;
    /// `mono-sm`.
    pub const COUNT: crate::theme::TextStep = crate::theme::TYPOGRAPHY.mono_sm;
    pub const DOT_SIZE: f32 = 6.0;
}

/// The load error banner above the grid (`role="alert"`): `error_container`,
/// `rounded-md`, `body-sm` text and a secondary pill Retry.
pub mod error_banner {
    pub const PADDING_X: f32 = 16.0;
    pub const PADDING_Y: f32 = 8.0;
    pub const GAP: f32 = 12.0;
    pub const MARGIN_BOTTOM: f32 = 12.0;
    /// The Retry pill: 28 px high.
    pub const BUTTON_HEIGHT: f32 = 28.0;
    /// The banner's height: the button, the padding and the 1 px border.
    pub const HEIGHT: f32 = BUTTON_HEIGHT + 2.0 * PADDING_Y + 2.0;
    /// What the banner adds above the grid.
    pub const LEAD: f32 = HEIGHT + MARGIN_BOTTOM;
}

/// What scrolls above the first row: the section's top padding and, while the load
/// failed, the error banner.
pub fn lead(load_failed: bool) -> f32 {
    area::PADDING_TOP + if load_failed { error_banner::LEAD } else { 0.0 }
}

/// The width the tiles fill in a viewport `viewport_width` wide.
pub fn tile_area_width(viewport_width: f32) -> f32 {
    (viewport_width - area::PADDING_LEFT - area::PADDING_RIGHT).max(0.0)
}

/// The chip in a tile's corner: videos and GIFs show static thumbnails and say what
/// they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaBadge {
    Video,
    Gif,
}

impl MediaBadge {
    /// The badge of an asset of `kind` (`AssetSummary::kind`); images have none.
    pub fn of_kind(kind: &str) -> Option<Self> {
        match kind {
            "video" => Some(Self::Video),
            "gif" => Some(Self::Gif),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Video => "gallery.videoChip",
            Self::Gif => "gallery.gifChip",
        }
    }

    pub fn tone(self) -> ChipTone {
        match self {
            Self::Video => ChipTone::Video,
            Self::Gif => ChipTone::Gif,
        }
    }
}

/// The picture a tile of `asset` shows.
pub fn thumbnail_key(asset: &AssetSummary) -> ThumbnailKey {
    ThumbnailKey::new(asset.id, asset.thumb_version.clone())
}

/// The media group of an asset, when it has one (`media_group_key?.trim()`).
pub fn media_group(asset: &AssetSummary) -> Option<&str> {
    asset
        .media_group_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
}

/// The backplates of one row: for every run of adjacent lanes whose assets share a
/// media group, its first and last lane. `groups` holds the group of each lane, in
/// lane order.
pub fn group_plates<'a>(groups: impl IntoIterator<Item = Option<&'a str>>) -> Vec<(usize, usize)> {
    let mut plates: Vec<(usize, usize)> = Vec::new();
    let mut previous: Option<&str> = None;
    for (lane, group) in groups.into_iter().enumerate() {
        match (group, plates.last_mut()) {
            (Some(key), Some(last)) if previous == Some(key) && last.1 + 1 == lane => {
                last.1 = lane;
            }
            (Some(_), _) => plates.push((lane, lane)),
            (None, _) => {}
        }
        previous = group;
    }
    plates
}

/// `gallery.resultCount` with the count formatted for the language.
pub fn result_count(i18n: &I18n<'_>, total: usize) -> String {
    let count = i64::try_from(total).unwrap_or(i64::MAX);
    i18n.t_with(
        "gallery.resultCount",
        &Params::new()
            .with_count(count)
            .with("formattedCount", i18n.format_count(count)),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        error_banner, footer, group_plates, lead, media_group, placeholder_pulse_opacity,
        result_count, tile_area_width, trail, MediaBadge,
    };
    use crate::{
        controls::ChipTone,
        gallery::{grid_layout, GRID_GAP},
        i18n::{I18n, Language, Params},
    };
    use media_tagger_core::models::AssetSummary;

    #[test]
    fn the_default_window_shows_six_columns_of_the_default_tile_size() {
        // 1440 px wide: 24 px on each side (the right one holds the timeline), 1392 px
        // of tiles 16 px apart.
        assert_eq!(
            (super::area::PADDING_LEFT, super::area::PADDING_RIGHT),
            (24.0, 24.0)
        );
        let width = tile_area_width(1440.0);
        assert_eq!(width, 1392.0);
        let layout = grid_layout(f64::from(width), 188.0, GRID_GAP, 7);
        assert_eq!((layout.columns, layout.size, layout.rows), (6, 218.0, 2));
        let small = grid_layout(f64::from(width), 140.0, GRID_GAP, 7);
        assert_eq!((small.columns, small.size, small.rows), (9, 140.0, 1));
        let large = grid_layout(f64::from(width), 340.0, GRID_GAP, 7);
        assert_eq!((large.columns, large.size, large.rows), (3, 453.0, 3));
    }

    #[test]
    fn the_error_banner_adds_its_height_and_margin_above_the_grid() {
        assert_eq!(lead(false), 24.0);
        assert_eq!(error_banner::HEIGHT, 46.0);
        assert_eq!(lead(true), 82.0);
    }

    #[test]
    fn selection_mode_leaves_room_for_the_dock_below_the_footer() {
        assert_eq!(trail(true, false), footer::HEIGHT);
        assert_eq!(trail(true, true), footer::HEIGHT + 88.0);
        // The empty state has no footer and nothing below it.
        assert_eq!(trail(false, false), 0.0);
        assert_eq!(trail(false, true), 0.0);
    }

    #[test]
    fn the_footer_is_as_high_as_its_content() {
        let content = footer::MARK_SIZE
            + footer::GAP
            + footer::TITLE.line_height_px()
            + footer::GAP
            + footer::COUNT.line_height_px();
        assert_eq!(footer::HEIGHT, content + 2.0 * footer::PADDING_Y);
    }

    #[test]
    fn videos_and_gifs_have_a_chip_and_images_none() {
        assert_eq!(MediaBadge::of_kind("image"), None);
        assert_eq!(MediaBadge::of_kind(""), None);
        let english = I18n::new(Language::En);
        for (kind, badge, tone, text) in [
            ("video", MediaBadge::Video, ChipTone::Video, "Video"),
            ("gif", MediaBadge::Gif, ChipTone::Gif, "GIF"),
        ] {
            assert_eq!(MediaBadge::of_kind(kind), Some(badge));
            assert_eq!(badge.tone(), tone);
            assert_eq!(english.t(badge.label_key()), text);
        }
    }

    #[test]
    fn backplates_join_adjacent_tiles_of_one_group() {
        assert_eq!(
            group_plates([Some("a"), Some("a"), None, Some("a"), Some("b"), Some("b")]),
            [(0, 1), (3, 3), (4, 5)]
        );
        assert_eq!(group_plates([None, None]), []);
        assert_eq!(group_plates([Some("a")]), [(0, 0)]);
    }

    #[test]
    fn the_result_count_uses_the_plural_and_the_digit_grouping_of_the_language() {
        let english = I18n::new(Language::En);
        assert_eq!(result_count(&english, 1), "1 item");
        assert_eq!(result_count(&english, 1_000_000), "1,000,000 items");
        let polish = I18n::new(Language::Pl);
        assert_ne!(result_count(&polish, 2), result_count(&polish, 5));
        for key in ["gallery.endOfResults", "gallery.loadError", "gallery.retry"] {
            assert!(english.resolve(key, &Params::new()).is_some(), "{key}");
        }
    }

    #[test]
    fn the_pulse_fades_in_and_out_symmetrically_around_the_half_period() {
        let eased = |half: f32| 1.0 - 0.5 * super::PLACEHOLDER_PULSE_EASE.sample(half);
        assert!((placeholder_pulse_opacity(0.25) - eased(0.5)).abs() < 1e-6);
        assert!((placeholder_pulse_opacity(0.25) - placeholder_pulse_opacity(0.75)).abs() < 1e-6);
        assert!((placeholder_pulse_opacity(0.1) - placeholder_pulse_opacity(0.9)).abs() < 1e-6);
    }

    #[test]
    fn a_media_group_is_the_trimmed_key_and_a_blank_one_is_none() {
        let asset = |key: Option<&str>| AssetSummary {
            id: 1,
            file_name: "a.png".into(),
            preview_path: None,
            kind: "image".into(),
            modified_at: 0,
            width: None,
            height: None,
            duration_ms: None,
            thumb_version: "v".into(),
            is_favorite: false,
            media_group_key: key.map(str::to_owned),
            media_group_order: None,
        };
        assert_eq!(media_group(&asset(Some("  g1 "))), Some("g1"));
        assert_eq!(media_group(&asset(Some("   "))), None);
        assert_eq!(media_group(&asset(Some(""))), None);
        assert_eq!(media_group(&asset(None)), None);
    }

    #[test]
    fn a_placeholder_pulses_between_full_and_half_opacity() {
        assert_eq!(placeholder_pulse_opacity(0.0), 1.0);
        assert!((placeholder_pulse_opacity(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(placeholder_pulse_opacity(1.0), 1.0);
        let quarter = placeholder_pulse_opacity(0.25);
        assert!(quarter < 1.0 && quarter > 0.5, "{quarter}");
    }
}
