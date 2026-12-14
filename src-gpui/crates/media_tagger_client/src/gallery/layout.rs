//! Measures and texts of what the grid draws: the area around the tiles, the tile, the
//! status footer and the load error banner, in Precision Studio v3.1
//! (`docs/design/layouts.md` §1, D11). Lengths are CSS pixels.

use std::time::Duration;

use media_tagger_core::models::AssetSummary;

use crate::{
    controls::ChipTone,
    i18n::{I18n, Params},
    lightbox::info::format_duration,
    theme::CubicBezier,
    thumbs::ThumbnailKey,
};

/// The gallery section around the grid (`12px` left/top/bottom, `28px` right for scrollbar + timeline).
pub mod area {
    use crate::gallery::timeline::{TIMELINE_RIGHT, TIMELINE_WIDTH};

    /// Canvas left padding (`12px`).
    pub const PADDING_LEFT: f32 = 12.0;
    /// Canvas top padding below the docked 2-row header (`12px`).
    pub const PADDING_TOP: f32 = 12.0;
    /// Right padding clearing both right-edge navigation rails (`18 + 10 = 28px`).
    pub const PADDING_RIGHT: f32 = TIMELINE_RIGHT + TIMELINE_WIDTH;
    /// One step of a wheel that reports lines, in pixels.
    pub const WHEEL_LINE: f32 = 20.0;
    /// One step of the Up and Down keys.
    pub const KEY_LINE: f64 = 40.0;
    /// What Page Up and Page Down keep in view of the page before: the viewport's
    /// height times this is the step.
    pub const PAGE_FRACTION: f64 = 0.875;
    /// In selection mode the result ends this far above the viewport's bottom, where
    /// the bulk dock floats (`88px`).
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

/// A tile (`RADII.md` 8 px) on `bg_surface` with a 1px `border_subtle` edge,
/// `accent` under the pointer, persistent media/favorite badges, and quiet hover actions.
pub mod tile {
    use crate::theme::RADII;

    /// Tile corner radius (`RADII.md` = `8px`).
    pub const RADIUS: f32 = RADII.md;
    /// The loader's veil: `bg_input` at 60 %.
    pub const LOADER_VEIL_PERCENT: u8 = 60;
    /// Bottom-right media badge (`GIF` / `VIDEO 0:42`) inset (`6px`).
    pub const CHIP_INSET: f32 = 6.0;
    /// The backplate of a media group reaches `+4px` beyond its tiles (`r = 12px`).
    pub const GROUP_PLATE_OUTSET: f32 = 4.0;
    pub const GROUP_PLATE_RADIUS: f32 = RADII.lg;
    /// A selected tile or slot: a 2px `accent` ring + `10%` accent wash.
    pub const SELECTION_RING_WIDTH: f32 = 2.0;
    pub const SELECTION_WASH_PERCENT: u8 = 10;
    /// Top-left checkbox / selection check badge (`20×20`, `r=4px`, `8px` inset).
    pub const SELECTION_MARK_INSET: f32 = 8.0;
    pub const SELECTION_MARK_SIZE: f32 = 20.0;
    pub const SELECTION_MARK_RADIUS: f32 = RADII.xs;
    pub const SELECTION_MARK_ICON_SIZE: f32 = 13.0;
    /// Top-right hover favorite button (`24×24`, `r=6px`, `8px` inset).
    pub const FAVORITE_BUTTON_SIZE: f32 = 24.0;
    pub const FAVORITE_BUTTON_RADIUS: f32 = RADII.sm;
    pub const FAVORITE_ICON_SIZE: f32 = 14.0;
    /// Resting favorite marker badge (`20×20` pill/badge at top-right when favorited).
    pub const FAVORITE_MARKER_SIZE: f32 = 20.0;
    pub const FAVORITE_MARKER_ICON_SIZE: f32 = 12.0;
    /// The rectangle of a drag selection: `accent` at 20 %.
    pub const SELECTION_RECTANGLE_FILL_PERCENT: u8 = 20;

    /// Colors for the dark scrim quick-action overlays drawn over a tile's photo.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct OverlayColors {
        pub checkbox_scrim: crate::theme::Rgba,
        pub checkbox_border: crate::theme::Rgba,
        pub favorite_scrim: crate::theme::Rgba,
        pub favorite_scrim_hover: crate::theme::Rgba,
        pub favorite_active_icon: crate::theme::Rgba,
        pub favorite_idle_icon: crate::theme::Rgba,
    }

    /// Derives dark-scrim overlay colors for a tile from `theme`.
    ///
    /// The favorited heart sits over the dark `stage_video_scrim` pill in both light
    /// and dark modes, so it uses the palette's dark-mode `favorite` role to maintain
    /// WCAG >= 3:1 non-text contrast across all 8 themes.
    pub fn overlay_colors(theme: crate::theme::Theme) -> OverlayColors {
        let roles = &theme.tokens().roles;
        let dark_roles = &crate::theme::Theme::new(theme.palette, crate::theme::ThemeName::Dark)
            .tokens()
            .roles;
        OverlayColors {
            checkbox_scrim: roles.stage_video_scrim.with_alpha_percent(55),
            checkbox_border: roles.stage_video_text.with_alpha_percent(72),
            favorite_scrim: roles.stage_video_scrim,
            favorite_scrim_hover: roles.stage_video_scrim.with_alpha_percent(94),
            favorite_active_icon: dark_roles.favorite,
            favorite_idle_icon: roles.stage_video_text,
        }
    }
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

/// The end of the result: centered single-line hairline `End of results · N items` (`mono_sm`).
pub mod footer {
    /// `py: 16px` around one `15px` (`mono-sm`) line -> `47px` (rounded up to `48px`).
    pub const HEIGHT: f32 = 48.0;
    pub const PADDING_Y: f32 = 16.0;
    pub const PADDING_X: f32 = 12.0;
    pub const GAP: f32 = 12.0;
    /// Maximum width of the centered hairline rule row.
    pub const RULE_MAX_WIDTH: f32 = 420.0;
    /// `mono-sm` (`11/15`).
    pub const TEXT: crate::theme::TextStep = crate::theme::TYPOGRAPHY.mono_sm;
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

/// The alert of a failed tile favorite toggle (`lightbox.favoriteSaveFailed`), floating
/// over the grid's bottom-left corner as the lightbox's save-failure alerts float over its
/// stage. While the bulk dock is shown, the alert stands on top of it, whatever its height.
pub mod favorite_alert {
    /// Distance from the viewport's left and bottom edges (`12px`).
    pub const INSET: f32 = 12.0;
    /// Distance from the top of the bulk dock, while the dock is shown (`8px`).
    pub const DOCK_GAP: f32 = 8.0;
    /// The alert's widest extent, as the lightbox's floating alerts (`448px`).
    pub const MAX_WIDTH: f32 = 448.0;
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

    /// Formats the badge label for `asset`: `GIF` for GIFs, and `VIDEO 0:42` (or `VIDEO`
    /// when duration is missing/non-positive) for videos.
    pub fn label_for(self, i18n: &I18n<'_>, duration_ms: Option<i64>) -> String {
        let base = i18n.t(self.label_key());
        match self {
            Self::Video => match duration_ms.filter(|&ms| ms > 0) {
                Some(ms) => format!("{base} {}", format_duration(Some(ms))),
                None => base,
            },
            Self::Gif => base,
        }
    }
}

/// Centered single-line end-of-results text: `End of results · 14,820 items`.
pub fn end_of_results_line(i18n: &I18n<'_>, total: usize) -> String {
    format!(
        "{} \u{00b7} {}",
        i18n.t("gallery.endOfResults"),
        result_count(i18n, total)
    )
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
    fn the_default_window_lays_out_tiles_with_v3_padding_and_dynamic_gap() {
        // 1440 px wide: 12 px left + 28 px right (scrollbar + timeline) = 1400 px of tiles.
        assert_eq!(
            (super::area::PADDING_LEFT, super::area::PADDING_RIGHT),
            (12.0, 28.0)
        );
        let width = tile_area_width(1440.0);
        assert_eq!(width, 1400.0);
        let layout = grid_layout(f64::from(width), 188.0, GRID_GAP, 7);
        assert_eq!((layout.columns, layout.size, layout.rows), (7, 193.0, 1));
        let small = grid_layout(
            f64::from(width),
            140.0,
            crate::gallery::grid_gap_for_tile(140.0),
            10,
        );
        assert_eq!((small.columns, small.size, small.rows), (9, 150.0, 2));
        let large = grid_layout(
            f64::from(width),
            340.0,
            crate::gallery::grid_gap_for_tile(340.0),
            7,
        );
        assert_eq!((large.columns, large.size, large.rows), (4, 342.0, 2));
    }

    #[test]
    fn the_error_banner_adds_its_height_and_margin_above_the_grid() {
        assert_eq!(lead(false), 12.0);
        assert_eq!(error_banner::HEIGHT, 46.0);
        assert_eq!(lead(true), 70.0);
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
    fn the_footer_fits_its_mono_line_and_padding() {
        assert!(footer::HEIGHT >= footer::TEXT.line_height_px() + 2.0 * footer::PADDING_Y);
        let english = I18n::new(Language::En);
        assert_eq!(
            super::end_of_results_line(&english, 14_820),
            "End of results · 14,820 items"
        );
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
        assert_eq!(
            MediaBadge::Video.label_for(&english, Some(42_000)),
            "Video 0:42"
        );
        assert_eq!(MediaBadge::Video.label_for(&english, None), "Video");
        // A zero or negative duration is no duration: no "Video -" chip.
        assert_eq!(MediaBadge::Video.label_for(&english, Some(0)), "Video");
        assert_eq!(MediaBadge::Video.label_for(&english, Some(-5)), "Video");
        assert_eq!(MediaBadge::Gif.label_for(&english, Some(5_000)), "GIF");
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

    #[test]
    fn tile_overlay_favorite_heart_meets_non_text_contrast_in_every_theme() {
        use crate::{
            library::tag_style::{
                composite_over, contrast_ratio, relative_luminance, BLACK, WHITE,
            },
            theme::{Palette, Rgba, Theme, ThemeName},
        };
        let to_u32 = |c: Rgba| {
            (u32::from(c.r) << 24) | (u32::from(c.g) << 16) | (u32::from(c.b) << 8) | u32::from(c.a)
        };
        for palette in Palette::ALL {
            for mode in [ThemeName::Dark, ThemeName::Light] {
                let theme = Theme::new(palette, mode);
                let colors = super::tile::overlay_colors(theme);
                for backdrop in [BLACK, WHITE] {
                    let ground = composite_over(to_u32(colors.favorite_scrim), backdrop);
                    let ground_lum = relative_luminance(ground);
                    let active_rgb = [
                        colors.favorite_active_icon.r,
                        colors.favorite_active_icon.g,
                        colors.favorite_active_icon.b,
                    ];
                    let idle_rgb = [
                        colors.favorite_idle_icon.r,
                        colors.favorite_idle_icon.g,
                        colors.favorite_idle_icon.b,
                    ];
                    let active_ratio = contrast_ratio(relative_luminance(active_rgb), ground_lum);
                    let idle_ratio = contrast_ratio(relative_luminance(idle_rgb), ground_lum);
                    assert!(
                        active_ratio >= 3.0,
                        "{palette:?} {mode:?} active heart contrast {active_ratio:.2} < 3.0"
                    );
                    assert!(
                        idle_ratio >= 3.0,
                        "{palette:?} {mode:?} idle heart contrast {idle_ratio:.2} < 3.0"
                    );
                }
            }
        }
    }
}
