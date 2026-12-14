//! The measures of the lightbox, in CSS pixels: Precision Studio (Design System v3.1,
//! `docs/design/layouts.md` §2 & `docs/design/prototypes/lightbox.html`).

use super::media::StageKind;
use crate::theme::Rgba;

/// Responsive breakpoints (`< 640px` compact, `>= 1024px` desktop).
pub const BREAKPOINT_SM: f32 = 640.0;
pub const BREAKPOINT_LG: f32 = 1024.0;

/// The backdrop and the dialog on it.
pub mod shell {
    use super::{Rgba, StageKind, BREAKPOINT_LG, BREAKPOINT_SM};
    use crate::theme::{ThemeTokens, RADII};

    /// The stage behind a picture, which is the dialog's own fill (`stage_bg`).
    pub const fn stage_fill(tokens: &ThemeTokens) -> Rgba {
        tokens.roles.stage_bg
    }

    /// The theme's scrim (`ThemeTokens::scrim`) at 62 %.
    pub const BACKDROP_PERCENT: u8 = 62;
    /// The windowed dialog's corners (`RADII.lg = 12px`); a fullscreen dialog is square.
    pub const RADIUS: f32 = RADII.lg;
    /// `w-[min(calc(100vw-40px),…)]` and `h-[min(calc(100dvh-40px),…)]`.
    pub const VIEWPORT_INSET: f32 = 40.0;
    pub const MAX_WIDTH: f32 = 1800.0;
    pub const MAX_WIDTH_SM: f32 = 1860.0;
    pub const MAX_WIDTH_LG: f32 = 1920.0;
    pub const MAX_HEIGHT: f32 = 1180.0;
    pub const MAX_HEIGHT_LG: f32 = 1280.0;

    /// The size of the windowed dialog in a window of this size.
    pub fn size(viewport_width: f32, viewport_height: f32) -> (f32, f32) {
        let max_width = if viewport_width >= BREAKPOINT_LG {
            MAX_WIDTH_LG
        } else if viewport_width >= BREAKPOINT_SM {
            MAX_WIDTH_SM
        } else {
            MAX_WIDTH
        };
        let max_height = if viewport_width >= BREAKPOINT_LG {
            MAX_HEIGHT_LG
        } else {
            MAX_HEIGHT
        };
        (
            (viewport_width - VIEWPORT_INSET).min(max_width).max(0.0),
            (viewport_height - VIEWPORT_INSET).min(max_height).max(0.0),
        )
    }

    /// The backdrop's padding: `p-5` for a video, `p-2 sm:p-5` otherwise.
    pub fn backdrop_padding(kind: StageKind, viewport_width: f32) -> f32 {
        if kind.is_video() || viewport_width >= BREAKPOINT_SM {
            20.0
        } else {
            8.0
        }
    }
}

/// The video's surface: dark `stage_bg` in both Light and Dark themes.
pub mod video {
    use super::Rgba;
    use crate::theme::{Theme, ThemeName};

    /// The surface behind a video, dark in both modes: the palette's dark `stage_bg`.
    pub const fn surface(theme: Theme) -> Rgba {
        theme.palette.tokens(ThemeName::Dark).roles.stage_bg
    }

    /// The border of a windowed video's shell: the dark mode's `text_primary` at 14 %.
    pub const fn shell_border(theme: Theme) -> Rgba {
        theme
            .palette
            .tokens(ThemeName::Dark)
            .roles
            .text_primary
            .with_alpha_percent(14)
    }
    /// Strip above a windowed video keeping the floating buttons clear of the surface.
    pub const TOP_RESERVE: f32 = 44.0;
    /// The details notice sits above the player's controls: `bottom-[88px]`.
    pub const DETAILS_NOTICE_BOTTOM: f32 = 88.0;
}

/// The collapsible right Inspector sidebar (Design v3.1): `328px` docked at `>= 768px`,
/// overlay drawer below `768px`, `46px` header, Media Group & Information disclosures.
pub mod sidebar {
    use super::Rgba;
    use crate::theme::{TextStep, ThemeTokens, CONTROL_HEIGHTS, LAYOUT, RADII, TYPOGRAPHY};

    /// Inspector width (`LAYOUT.lightbox_sidebar_width = 328px`).
    pub const WIDTH: f32 = LAYOUT.lightbox_sidebar_width;
    /// Header height (`46px`).
    pub const HEADER_HEIGHT: f32 = 46.0;
    pub const HEADER_PADDING_LEFT: f32 = 16.0;
    pub const HEADER_PADDING_RIGHT: f32 = 12.0;
    pub const HEADER_GAP: f32 = 8.0;
    pub const HEADER_BUTTON_GAP: f32 = 2.0;
    pub const BUTTON_SIZE: f32 = CONTROL_HEIGHTS.sm;
    pub const TITLE: TextStep = TYPOGRAPHY.label_md;
    /// Section headings (`11/14 600` uppercase muted).
    pub const HEADING: TextStep = TYPOGRAPHY.label_xs;
    /// Scrollable middle workspace padding & gaps.
    pub const PADDING_X: f32 = 14.0;
    pub const PADDING_TOP: f32 = 12.0;
    pub const PADDING_BOTTOM: f32 = 20.0;
    pub const PADDING: f32 = 14.0;
    pub const GAP: f32 = 0.0;
    pub const SECTION_GAP: f32 = 14.0;
    pub const SCROLL_PADDING_RIGHT: f32 = 8.0;
    pub const SECTION_INNER_GAP: f32 = 8.0;
    pub const GROUP_GAP: f32 = 6.0;
    pub const GROUP_BODY_PAD_TOP: f32 = 8.0;
    /// Compact studio fields inside Media Group (`30px`) and square buttons (`30×30`, `r=6`).
    pub const FIELD_HEIGHT: f32 = 30.0;
    pub const FIELD_BUTTON_SIZE: f32 = 30.0;
    pub const FIELD_BUTTON_RADIUS: f32 = RADII.sm;
    pub const FIELD_BUTTON_ICON: f32 = 15.0;
    /// Quick category filter height (`28px`).
    pub const FILTER_HEIGHT: f32 = 28.0;
    /// Tagging section gaps and bucket header height.
    pub const TAG_GAP: f32 = 8.0;
    pub const BUCKET_HEADER_HEIGHT: f32 = 30.0;
    pub const BUCKET_PADDING_X: f32 = 9.0;
    pub const BUCKET_BODY_PADDING_X: f32 = 8.0;
    pub const BUCKET_BODY_PADDING_Y: f32 = 6.0;
    /// Pinned bottom Information footer padding.
    pub const INFO_FOOTER_PADDING_X: f32 = 10.0;
    pub const INFO_FOOTER_PADDING_Y: f32 = 4.0;
    /// Drawer scrim opacity percentage (`52%`).
    pub const SCRIM_PERCENT: u8 = 52;
    /// Compact drawer horizontal padding (`16px` below `640px`).
    pub const COMPACT_PADDING: f32 = 16.0;

    /// The panel's fill (`bg_surface`).
    pub const fn fill(tokens: &ThemeTokens) -> Rgba {
        tokens.roles.bg_surface
    }

    /// The width of the panel in a dialog `shell_width` wide.
    pub fn width(shell_width: f32) -> f32 {
        WIDTH.min(shell_width).max(0.0)
    }

    /// Whether a window `viewport_width` wide takes compact spacing (`< 640px`).
    pub fn compact(viewport_width: f32) -> bool {
        viewport_width < super::BREAKPOINT_SM
    }

    /// Horizontal padding of the sidebar body in a window `viewport_width` wide.
    pub fn padding_x(viewport_width: f32) -> f32 {
        if compact(viewport_width) {
            COMPACT_PADDING
        } else {
            PADDING_X
        }
    }
}

/// The Information rows: 2-column table (`82px` label column + `mono_sm` values).
pub mod info {
    use crate::theme::{TextStep, TYPOGRAPHY};

    pub const GAP: f32 = 6.0;
    pub const LABEL_WIDTH: f32 = 82.0;
    pub const ROW_GAP: f32 = 6.0;
    pub const CONTENT_PADDING_X: f32 = 6.0;
    pub const CONTENT_PADDING_TOP: f32 = 8.0;
    pub const CONTENT_PADDING_BOTTOM: f32 = 10.0;
    pub const LABEL: TextStep = TYPOGRAPHY.body_sm;
    pub const VALUE: TextStep = TYPOGRAPHY.mono_sm;
}

/// Anchored Delete Confirmation Popover (`280px`, positioned `8px` above `🗑`).
pub mod confirm {
    use crate::theme::{LAYOUT, RADII, TYPOGRAPHY};

    /// Popover width (`LAYOUT.lightbox_delete_popover_width = 280px`).
    pub const WIDTH: f32 = LAYOUT.lightbox_delete_popover_width;
    /// Vertical gap above the delete button (`8px`).
    pub const ANCHOR_GAP: f32 = 8.0;
    pub const RADIUS: f32 = RADII.md;
    pub const PADDING_X: f32 = 14.0;
    pub const PADDING_Y: f32 = 12.0;
    pub const GAP: f32 = 10.0;
    /// `body-md`: 13/19 (used for notice modal and readable confirmation descriptions).
    pub const DESCRIPTION_SIZE: f32 = TYPOGRAPHY.body_md.size;
    pub const DESCRIPTION_LINE_HEIGHT: f32 = TYPOGRAPHY.body_md.line_height;
    /// Compact popover body copy (`body-sm`: 12/17).
    pub const POPOVER_DESC_SIZE: f32 = TYPOGRAPHY.body_sm.size;
    pub const POPOVER_DESC_LINE_HEIGHT: f32 =
        TYPOGRAPHY.body_sm.size * TYPOGRAPHY.body_sm.line_height;
    /// Between the label and the field (`4px`); `30px` compact input (`input-sm`).
    pub const FIELD_GAP: f32 = 4.0;
    pub const FIELD_HEIGHT: f32 = 30.0;
    /// Between Cancel and Confirm (`8px`).
    pub const BUTTON_GAP: f32 = 8.0;
}

/// Consolidated bottom Action Rail (`38px`, `RADII.md = 8px`, `bg_elevated`, `border_default`,
/// `shadows.lg`): `[ ♥ ⊞ 155% ] | [ ‹ 3 / 30 › ] | [ ⛶ 🗑 ]`.
/// Compact layout below `640px`: 2-row card (`RADII.lg = 12px`) with nav on row 1, actions on row 2.
pub mod rail {
    use crate::theme::{TextStep, CONTROL_HEIGHTS, MOTION, RADII, TYPOGRAPHY};

    /// Rail card height in single-row mode (`38px`).
    pub const HEIGHT: f32 = 38.0;
    /// Outer row clearance so the stage reserves `72px` below media (`18 + 38 + 16 = 72`).
    pub const ROW_PADDING_TOP: f32 = 18.0;
    pub const ROW_PADDING_X: f32 = 16.0;
    pub const ROW_PADDING_BOTTOM: f32 = 16.0;
    pub const ISLAND_GAP: f32 = 4.0;
    pub const ISLAND_PADDING_X: f32 = 8.0;
    pub const ISLAND_PADDING_Y: f32 = 4.0;
    pub const RADIUS: f32 = RADII.md;
    pub const COMPACT_RADIUS: f32 = RADII.lg;
    /// Standard icon button side (`28×28`, `RADII.sm = 6px`).
    pub const BUTTON_SIZE: f32 = CONTROL_HEIGHTS.sm;
    /// Vertical separator `1px × 16px`.
    pub const DIVIDER_HEIGHT: f32 = 16.0;
    pub const DIVIDER_MARGIN_X: f32 = 2.0;
    /// Center navigation cluster (`[ ‹ 3 / 30 › ]`).
    pub const NAV_CLUSTER_GAP: f32 = 2.0;
    pub const COUNTER_MIN_WIDTH: f32 = 52.0;
    pub const COUNTER_HEIGHT: f32 = 26.0;
    pub const COUNTER_PADDING_X: f32 = 6.0;
    pub const SUMMARY_TEXT: TextStep = TYPOGRAPHY.mono_sm;
    /// Transient zoom badge (`155%`, visible only when `zoom > 100%`).
    pub const ZOOM_BADGE_HEIGHT: f32 = 20.0;
    pub const ZOOM_BADGE_PADDING_X: f32 = 6.0;
    /// Auto-fade reveal (`120ms ease-out`) and fade-out (`180ms ease-in`).
    pub const FADE_REVEAL_MS: u64 = MOTION.durations.idle_reveal.as_millis() as u64;
    pub const FADE_OUT_MS: u64 = MOTION.durations.idle_fade.as_millis() as u64;
    /// Compact 2-row card below `640px`.
    pub const COMPACT_MAX_WIDTH: f32 = 639.0;
    pub const COMPACT_ROW_PADDING: f32 = 8.0;
    pub const COMPACT_ISLAND_GAP: f32 = 4.0;
    pub const COMPACT_ISLAND_PADDING_X: f32 = 8.0;
    pub const COMPACT_ISLAND_PADDING_Y: f32 = 6.0;

    /// Whether the rail uses the compact 2-row layout (`< 640px`).
    pub fn compact(viewport_width: f32) -> bool {
        viewport_width <= COMPACT_MAX_WIDTH
    }
}

/// What floats over the media column.
pub mod floating {
    use crate::theme::RADII;

    /// Floating reopen & close pills (`32×32`, `RADII.sm = 6px`, `stage_control_*`).
    pub const CONTROLS_RIGHT: f32 = 14.0;
    pub const CONTROLS_TOP: f32 = 14.0;
    pub const CONTROLS_GAP: f32 = 6.0;
    pub const CONTROL_SIZE: f32 = 32.0;
    pub const CONTROL_RADIUS: f32 = RADII.sm;
    /// The favorite and group failures.
    pub const ALERTS_INSET: f32 = 12.0;
    pub const ALERTS_GAP: f32 = 8.0;
    pub const ALERTS_MAX_WIDTH: f32 = 448.0;
    pub const ALERTS_SIDE_RESERVE: f32 = 96.0;
    /// The navigation notice: sits bottom-left above the action rail.
    pub const NOTICE_INSET: f32 = 12.0;
    pub const NOTICE_BOTTOM: f32 = 76.0;
    pub const NOTICE_PADDING: f32 = 12.0;
    pub const NOTICE_RADIUS: f32 = RADII.md;
    pub const NOTICE_BUTTON_MARGIN: f32 = 12.0;
    /// The details notice beside a shown medium.
    pub const DETAILS_NOTICE_INSET: f32 = 16.0;
    pub const DETAILS_NOTICE_GAP: f32 = 12.0;
    pub const DETAILS_NOTICE_PADDING_X: f32 = 12.0;
    pub const DETAILS_NOTICE_PADDING_Y: f32 = 8.0;

    /// The width the failure alerts may take in a media column `column_width` wide.
    pub fn alerts_max_width(column_width: f32) -> f32 {
        ALERTS_MAX_WIDTH
            .min(column_width - ALERTS_SIDE_RESERVE)
            .max(0.0)
    }
}

/// The media stage: unobstructed darkroom canvas with zero side arrows (`16–20px` horizontal margin).
pub mod stage {
    /// Horizontal margin around media on normal viewports (`20px`, `16px` compact).
    pub const MARGIN_X: f32 = 20.0;
    pub const COMPACT_MARGIN_X: f32 = 16.0;
    /// Top breathing room above media (`18px`).
    pub const MARGIN_TOP: f32 = 18.0;
    /// Reserved bottom clearance above the Action Rail (`72px` total with rail row).
    pub const BOTTOM_CLEARANCE: f32 = 72.0;
    /// Centred notices.
    pub const NOTICE_MARGIN: f32 = 24.0;
    pub const NOTICE_PADDING_X: f32 = 20.0;
    pub const NOTICE_PADDING_Y: f32 = 16.0;
    pub const NOTICE_GAP: f32 = 12.0;
    /// The spinner while the details load.
    pub const SPINNER_SIZE: f32 = 34.0;
    /// The video placeholder.
    pub const POSTER_SHARE: f32 = 0.6;
    pub const PLACEHOLDER_GAP: f32 = 12.0;
    pub const PLACEHOLDER_LINE_GAP: f32 = 4.0;
    pub const PLACEHOLDER_TEXT_PERCENT: u8 = 72;

    /// Horizontal stage margin for `viewport_width` (`16px` below 640px, `20px` otherwise).
    pub fn margin_x(viewport_width: f32) -> f32 {
        if viewport_width < super::BREAKPOINT_SM {
            COMPACT_MARGIN_X
        } else {
            MARGIN_X
        }
    }

    /// The largest box of the poster in a stage of this size.
    pub fn poster_box(stage_width: f32, stage_height: f32) -> (f32, f32) {
        (
            (stage_width * POSTER_SHARE).max(0.0),
            (stage_height * POSTER_SHARE).max(0.0),
        )
    }

    /// The poster of an asset `width` x `height` (16:9 without stored dimensions)
    /// fitted into [`poster_box`].
    pub fn poster_size(
        width: Option<i64>,
        height: Option<i64>,
        stage_width: f32,
        stage_height: f32,
    ) -> (f32, f32) {
        let (width, height) = match (width, height) {
            (Some(width), Some(height)) if width > 0 && height > 0 => (width as f32, height as f32),
            _ => (16.0, 9.0),
        };
        let (box_width, box_height) = poster_box(stage_width, stage_height);
        let scale = (box_width / width).min(box_height / height);
        (width * scale, height * scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::RADII;

    #[test]
    fn the_dialog_keeps_twenty_pixels_around_itself_up_to_its_largest_size() {
        assert_eq!(shell::size(1440.0, 900.0), (1400.0, 860.0));
        assert_eq!(shell::size(3840.0, 2160.0), (1920.0, 1280.0));
        assert_eq!(shell::size(900.0, 1400.0), (860.0, 1180.0));
        assert_eq!(shell::size(600.0, 500.0), (560.0, 460.0));
        assert_eq!(shell::size(20.0, 20.0), (0.0, 0.0));
        assert_eq!(shell::backdrop_padding(StageKind::Image, 1440.0), 20.0);
        assert_eq!(shell::backdrop_padding(StageKind::Image, 600.0), 8.0);
        assert_eq!(shell::backdrop_padding(StageKind::Video, 600.0), 20.0);
    }

    /// The delete confirmation's description is `body-md`: 13 px on a 19 px line.
    #[test]
    fn the_confirmation_describes_in_body_md() {
        let body_md = crate::theme::TYPOGRAPHY.body_md;
        assert_eq!(confirm::DESCRIPTION_SIZE, body_md.size);
        let line = confirm::DESCRIPTION_SIZE * confirm::DESCRIPTION_LINE_HEIGHT;
        assert!((line - body_md.line_height_px()).abs() < 1e-4, "{line}");
        assert!((line - 19.0).abs() < 1e-4, "{line}");
        assert_eq!(confirm::WIDTH, 280.0);
        assert_eq!(confirm::ANCHOR_GAP, 8.0);
        assert_eq!(confirm::RADIUS, RADII.md);
    }

    /// The popover's description is `body-sm`: 12 px on a 17 px line (a pixel height,
    /// not the token's ratio).
    #[test]
    fn the_popover_describes_in_body_sm() {
        let body_sm = crate::theme::TYPOGRAPHY.body_sm;
        assert_eq!(confirm::POPOVER_DESC_SIZE, body_sm.size);
        let line = confirm::POPOVER_DESC_LINE_HEIGHT;
        assert!((line - body_sm.line_height_px()).abs() < 1e-4, "{line}");
        assert!((line - 17.0).abs() < 1e-4, "{line}");
    }

    /// Design v3.1: the inspector is 328 px wide beside the media from 768 px on, and
    /// a drawer of at most the dialog's width below that.
    #[test]
    fn the_drawer_is_never_wider_than_the_dialog() {
        assert_eq!(sidebar::WIDTH, 328.0);
        assert_eq!(sidebar::HEADER_HEIGHT, 46.0);
        assert!(crate::lightbox::is_narrow(767.0) && !crate::lightbox::is_narrow(768.0));
        assert_eq!(sidebar::width(1400.0), 328.0);
        assert_eq!(sidebar::width(328.0), 328.0);
        assert_eq!(sidebar::padding_x(640.0), 14.0);
        assert_eq!(sidebar::padding_x(639.0), 16.0);
        assert_eq!(sidebar::width(300.0), 300.0);
        assert_eq!(floating::alerts_max_width(1060.0), 448.0);
        assert_eq!(floating::alerts_max_width(400.0), 304.0);
    }

    /// The stage uses `stage_bg` and the inspector uses `bg_surface` across all 8 themes.
    #[test]
    fn the_stage_and_the_panel_take_the_mockups_containers() {
        use crate::theme::Theme;

        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            assert_eq!(shell::stage_fill(tokens), roles.stage_bg);
            assert_eq!(sidebar::fill(tokens), roles.bg_surface);
        }
        assert_eq!(shell::RADIUS, RADII.lg);
        assert_eq!(rail::HEIGHT, 38.0);
        assert_eq!(rail::RADIUS, RADII.md);
        assert_eq!(rail::COMPACT_RADIUS, RADII.lg);
        assert_eq!(
            rail::ROW_PADDING_TOP + rail::HEIGHT + rail::ROW_PADDING_BOTTOM,
            stage::BOTTOM_CLEARANCE
        );
    }

    #[test]
    fn the_poster_keeps_the_assets_shape_inside_its_box() {
        let close = |(width, height): (f32, f32), expected: (f32, f32)| {
            assert!(
                (width - expected.0).abs() < 0.01 && (height - expected.1).abs() < 0.01,
                "{width} x {height} is not {expected:?}"
            );
        };
        close(
            stage::poster_size(Some(160), Some(90), 1000.0, 1000.0),
            (600.0, 337.5),
        );
        close(
            stage::poster_size(Some(90), Some(160), 1000.0, 800.0),
            (270.0, 480.0),
        );
        close(
            stage::poster_size(None, Some(90), 1600.0, 900.0),
            (960.0, 540.0),
        );
    }

    #[test]
    fn the_video_surface_is_dark_in_both_modes() {
        use crate::theme::{Palette, Theme, ThemeName};

        for theme in Theme::ALL {
            let dark = theme.palette.tokens(ThemeName::Dark).roles;
            assert_eq!(video::surface(theme), dark.stage_bg);
            assert_eq!(
                video::shell_border(theme),
                dark.text_primary.with_alpha_percent(14)
            );
            assert_eq!(video::shell_border(theme).a, 36);
        }
        let indigo = Theme::new(Palette::Indigo, ThemeName::Light);
        assert_eq!(video::surface(indigo).to_rgb_u32(), 0x06070a);
    }

    /// Compact 2-row Action Rail below `640px`.
    #[test]
    fn the_rail_is_compact_below_640_pixels() {
        assert!(rail::compact(320.0));
        assert!(rail::compact(639.0));
        assert!(!rail::compact(640.0));
        assert!(!rail::compact(1440.0));
        assert_eq!(stage::margin_x(639.0), 16.0);
        assert_eq!(stage::margin_x(640.0), 20.0);
    }

    #[test]
    fn a_poster_without_a_usable_stored_size_is_sixteen_by_nine() {
        for (width, height) in [
            (Some(0), Some(90)),
            (Some(160), Some(0)),
            (Some(-160), Some(90)),
            (Some(160), Some(-90)),
            (Some(0), Some(0)),
            (Some(160), None),
        ] {
            let (poster_width, poster_height) = stage::poster_size(width, height, 1600.0, 900.0);
            assert!(
                (poster_width - 960.0).abs() < 0.01 && (poster_height - 540.0).abs() < 0.01,
                "{width:?} x {height:?} gives {poster_width} x {poster_height}"
            );
        }
    }
}
