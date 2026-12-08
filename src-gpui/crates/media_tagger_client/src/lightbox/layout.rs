//! The measures of the lightbox, in CSS pixels: the look of design v2 (plan
//! new-design-v2, D19; `docs/design/mockups/media-detail.html`) over the layout and
//! behaviour the lightbox had before it (`LightboxModal.tsx` and its parts).

use super::media::StageKind;
use crate::theme::Rgba;

/// Tailwind's `sm` and `lg` breakpoints.
pub const BREAKPOINT_SM: f32 = 640.0;
pub const BREAKPOINT_LG: f32 = 1024.0;

/// The backdrop and the dialog on it.
pub mod shell {
    use super::{Rgba, StageKind, BREAKPOINT_LG, BREAKPOINT_SM};
    use crate::theme::{ThemeName, ThemeTokens};

    /// The stage behind a picture, which is the dialog's own fill:
    /// `surface_container_lowest` in the dark mode and `surface_container_low` in the
    /// light one, where the lowest container is white and a picture would melt into
    /// it (`main` of the mockup).
    pub const fn stage_fill(tokens: &ThemeTokens) -> Rgba {
        match tokens.name {
            ThemeName::Light => tokens.roles.surface_container_low,
            ThemeName::Dark => tokens.roles.surface_container_lowest,
        }
    }

    /// The theme's scrim (`ThemeTokens::scrim`) at 62 %.
    pub const BACKDROP_PERCENT: u8 = 62;
    /// The windowed dialog's corners (`RADII.lg`); a fullscreen dialog is square.
    pub const RADIUS: f32 = 16.0;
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

/// The video's surface: `--lightbox-video-surface` and the border of
/// `.lightbox-shell--video`.
pub mod video {
    use super::Rgba;
    use crate::theme::{Theme, ThemeName};

    /// The surface behind a video, dark in both modes: the palette's darkest
    /// container of the dark mode (the stylesheet had `#0b0b0b`).
    pub const fn surface(theme: Theme) -> Rgba {
        theme
            .palette
            .tokens(ThemeName::Dark)
            .roles
            .surface_container_lowest
    }

    /// The border of a windowed video's shell: the dark mode's `on_surface` at 14 %
    /// (the stylesheet had `rgb(240 240 232 / 0.14)`).
    pub const fn shell_border(theme: Theme) -> Rgba {
        theme
            .palette
            .tokens(ThemeName::Dark)
            .roles
            .on_surface
            .with_alpha_percent(14)
    }
    /// `pt-11`: the strip above a windowed video that keeps the floating buttons
    /// clear of the surface.
    pub const TOP_RESERVE: f32 = 44.0;
    /// The details notice sits above the player's controls: `bottom-[88px]`.
    pub const DETAILS_NOTICE_BOTTOM: f32 = 88.0;
}

/// The side panel (design v2, D19): 360 px with an `outline_variant` edge on its
/// left, padding and gaps of 24.
pub mod sidebar {
    use super::Rgba;
    use crate::theme::{TextStep, ThemeName, ThemeTokens, TYPOGRAPHY};

    /// `grid-cols-[1fr_360px]` of `docs/design/mockups/media-detail.html`; a drawer
    /// is `min(360px, 100%)` of the dialog.
    pub const WIDTH: f32 = 360.0;
    /// `p-gutter-xl`.
    pub const PADDING: f32 = 24.0;
    /// `gap-gutter-xl` between header, scrolling part and confirmation.
    pub const GAP: f32 = 24.0;
    /// The header: `gap-gutter-sm pb-gutter-lg border-b`, the file name in
    /// `title-md` (16/24, 600).
    pub const HEADER_GAP: f32 = 8.0;
    pub const HEADER_PADDING_BOTTOM: f32 = 16.0;
    pub const TITLE: TextStep = TYPOGRAPHY.title;
    /// `gap-gutter-xs` between the header's round buttons, each `w-8 h-8`.
    pub const HEADER_BUTTON_GAP: f32 = 4.0;
    pub const BUTTON_SIZE: f32 = 32.0;
    /// The section headings: `label-lg` (14/20, 600).
    pub const HEADING: TextStep = TYPOGRAPHY.label_lg;
    /// The scrolling part: `gap-gutter-xl` between the sections, and room for the
    /// overlay scrollbar on the right.
    pub const SECTION_GAP: f32 = 24.0;
    pub const SCROLL_PADDING_RIGHT: f32 = 8.0;
    /// A section: `gap-gutter-md` between its heading and its rows, `gap-gutter-sm`
    /// inside a row.
    pub const SECTION_INNER_GAP: f32 = 12.0;
    pub const GROUP_GAP: f32 = 8.0;
    /// The group fields and Apply: 36 px; the copy and generate buttons are 36 px
    /// squares of radius 12 (`w-9 h-9 rounded-md`).
    pub const FIELD_HEIGHT: f32 = 36.0;
    pub const FIELD_BUTTON_SIZE: f32 = 36.0;
    pub const FIELD_BUTTON_RADIUS: f32 = 12.0;
    pub const FIELD_BUTTON_ICON: f32 = 18.0;
    /// The tag section: `gap-gutter-md`.
    pub const TAG_GAP: f32 = 12.0;
    /// The Information toggle: `border-t pt-gutter-lg`, the heading and a chevron.
    pub const INFO_TOGGLE_PADDING_TOP: f32 = 16.0;
    pub const INFO_CHEVRON_SIZE: f32 = 18.0;
    /// The drawer of a narrow window lies on the theme's scrim at 52 %.
    pub const SCRIM_PERCENT: u8 = 52;
    /// `max-h-[calc(100dvh-100px)]` of the confirmation's box.
    pub const CONFIRM_VIEWPORT_INSET: f32 = 100.0;

    /// Below Tailwind's `sm` (a phone-sized window) the panel and its confirmation
    /// keep the denser spacing the lightbox had before design v2, so that the drawer
    /// still holds the header and the whole confirmation at 320 x 360.
    pub const COMPACT_PADDING: f32 = 16.0;
    pub const COMPACT_GAP: f32 = 12.0;

    /// The panel's fill: `surface_container_low` in the dark mode and `surface` in the
    /// light one (`aside` of the mockup), a step off the stage either way.
    pub const fn fill(tokens: &ThemeTokens) -> Rgba {
        match tokens.name {
            ThemeName::Light => tokens.roles.surface,
            ThemeName::Dark => tokens.roles.surface_container_low,
        }
    }

    /// The width of the panel in a dialog `shell_width` wide.
    pub fn width(shell_width: f32) -> f32 {
        WIDTH.min(shell_width).max(0.0)
    }

    /// Whether a window `viewport_width` wide takes the denser spacing.
    pub fn compact(viewport_width: f32) -> bool {
        viewport_width < super::BREAKPOINT_SM
    }

    /// The panel's padding in a window `viewport_width` wide.
    pub fn padding(viewport_width: f32) -> f32 {
        if compact(viewport_width) {
            COMPACT_PADDING
        } else {
            PADDING
        }
    }

    /// The gap between header, scrolling part and confirmation.
    pub fn gap(viewport_width: f32) -> f32 {
        if compact(viewport_width) {
            COMPACT_GAP
        } else {
            GAP
        }
    }
}

/// The Information rows: `grid-cols-[100px_1fr] gap-y-2`, labels in `body-sm` and
/// values in `mono-sm`.
pub mod info {
    use crate::theme::{TextStep, TYPOGRAPHY};

    /// Between the toggle and the rows (`gap-gutter-sm`).
    pub const GAP: f32 = 8.0;
    pub const LABEL_WIDTH: f32 = 100.0;
    pub const ROW_GAP: f32 = 8.0;
    pub const LABEL: TextStep = TYPOGRAPHY.body_sm;
    pub const VALUE: TextStep = TYPOGRAPHY.mono_sm;
}

/// The delete confirmation: a card with an `error` edge on `error_container` at 30 %,
/// as the settings' danger zone (D17).
pub mod confirm {
    pub const GAP: f32 = 12.0;
    pub const PADDING: f32 = 16.0;
    pub const RADIUS: f32 = 12.0;
    pub const BORDER_PERCENT: u8 = 60;
    pub const BACKGROUND_PERCENT: u8 = 30;
    /// `body-sm`: 13/18.
    pub const DESCRIPTION_SIZE: f32 = 13.0;
    pub const DESCRIPTION_LINE_HEIGHT: f32 = 18.0 / 13.0;
    /// Between the label and the field; the field is as high as the panel's.
    pub const FIELD_GAP: f32 = 6.0;
    pub const FIELD_HEIGHT: f32 = 36.0;
    /// Between Cancel and Confirm.
    pub const BUTTON_GAP: f32 = 8.0;
    /// The denser box of a phone-sized window (`sidebar::compact`).
    pub const COMPACT_GAP: f32 = 8.0;
    pub const COMPACT_PADDING: f32 = 12.0;
}

/// The action rail: a pill (`rounded-full px-4 py-2 gap-gutter-sm`) of round 36 px
/// buttons, with thin dividers between favourite and reset, the summary, and
/// fullscreen and delete.
pub mod rail {
    use crate::theme::{TextStep, TYPOGRAPHY};

    /// The row the pill sits in: `padding: 12px 16px 16px`.
    pub const ROW_PADDING_TOP: f32 = 12.0;
    pub const ROW_PADDING_X: f32 = 16.0;
    pub const ROW_PADDING_BOTTOM: f32 = 16.0;
    pub const ISLAND_GAP: f32 = 8.0;
    pub const ISLAND_PADDING_Y: f32 = 8.0;
    pub const ISLAND_PADDING_X: f32 = 16.0;
    pub const BUTTON_SIZE: f32 = 36.0;
    /// `h-5 w-px mx-1` in `outline_variant`.
    pub const DIVIDER_HEIGHT: f32 = 20.0;
    pub const DIVIDER_MARGIN_X: f32 = 4.0;
    /// The summary: `gap-gutter-sm px-2`, the numbers in `mono-sm` and the kind as a
    /// pill badge.
    pub const SUMMARY_GAP: f32 = 8.0;
    pub const SUMMARY_PADDING_X: f32 = 8.0;
    pub const SUMMARY_TEXT: TextStep = TYPOGRAPHY.mono_sm;
    /// `transition-opacity duration-200` of the rail and of the floating buttons.
    pub const FADE_MS: u64 = 200;
    /// `@media (max-width: 599px)`: up to this window width the rail is compact: the
    /// row's padding is 8, the island's gap and padding are 4, the summary takes a row
    /// of its own above the buttons, there are no dividers, and the two rows sit in a
    /// card of radius 16 rather than a pill.
    pub const COMPACT_MAX_WIDTH: f32 = 599.0;
    pub const COMPACT_ROW_PADDING: f32 = 8.0;
    pub const COMPACT_ISLAND_GAP: f32 = 4.0;
    pub const COMPACT_ISLAND_PADDING: f32 = 4.0;

    /// Whether the rail is compact in a window `viewport_width` wide.
    pub fn compact(viewport_width: f32) -> bool {
        viewport_width <= COMPACT_MAX_WIDTH
    }
}

/// What floats over the media column.
pub mod floating {
    /// The reopen and close buttons: `right-3 top-1.5 gap-2`, each a 32 px circle on
    /// `surface_container_high` at 90 % with an `outline_variant` edge.
    pub const CONTROLS_RIGHT: f32 = 12.0;
    pub const CONTROLS_TOP: f32 = 6.0;
    pub const CONTROLS_GAP: f32 = 8.0;
    pub const CONTROL_SIZE: f32 = 32.0;
    pub const CONTROL_FILL_PERCENT: u8 = 90;
    /// The favorite and group failures: `left-3 top-3 gap-2
    /// max-w-[min(28rem,calc(100%-6rem))]`.
    pub const ALERTS_INSET: f32 = 12.0;
    pub const ALERTS_GAP: f32 = 8.0;
    pub const ALERTS_MAX_WIDTH: f32 = 448.0;
    pub const ALERTS_SIDE_RESERVE: f32 = 96.0;
    /// The navigation notice: a card of radius 12 at the bottom left with the
    /// island's fill and shadow, its Retry 12 px after the text.
    pub const NOTICE_INSET: f32 = 12.0;
    pub const NOTICE_PADDING: f32 = 12.0;
    pub const NOTICE_RADIUS: f32 = 12.0;
    pub const NOTICE_BUTTON_MARGIN: f32 = 12.0;
    /// The details notice beside a shown medium: `left-4 bottom-4 gap-3 px-3 py-2`, a
    /// warning alert (`controls::alert_visuals`).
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

/// The media stage.
pub mod stage {
    /// The centred notices: `p-6` around, `px-5 py-4` inside, `gap-3` before a
    /// button; their colours are those of a warning or error alert
    /// (`controls::alert_visuals`).
    pub const NOTICE_MARGIN: f32 = 24.0;
    pub const NOTICE_PADDING_X: f32 = 20.0;
    pub const NOTICE_PADDING_Y: f32 = 16.0;
    pub const NOTICE_GAP: f32 = 12.0;
    /// The spinner while the details load: `h-[34px] w-[34px] border-[3px]`.
    pub const SPINNER_SIZE: f32 = 34.0;
    /// The GIF chip sits this far from the stage's top left corner.
    pub const CHIP_INSET: f32 = 12.0;
    /// The video placeholder: the poster is at most this share of the stage, with
    /// the label and the metadata lines under it.
    pub const POSTER_SHARE: f32 = 0.6;
    pub const PLACEHOLDER_GAP: f32 = 12.0;
    pub const PLACEHOLDER_LINE_GAP: f32 = 4.0;
    pub const PLACEHOLDER_TEXT_PERCENT: u8 = 72;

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

    /// The delete confirmation's description is `body-sm`: 13 px on an 18 px line.
    #[test]
    fn the_confirmation_describes_in_body_sm() {
        let body_sm = crate::theme::TYPOGRAPHY.body_sm;
        assert_eq!(confirm::DESCRIPTION_SIZE, body_sm.size);
        let line = confirm::DESCRIPTION_SIZE * confirm::DESCRIPTION_LINE_HEIGHT;
        assert!((line - body_sm.line_height_px()).abs() < 1e-4, "{line}");
        assert!((line - 18.0).abs() < 1e-4, "{line}");
    }

    /// Design v2 (D19): the panel is 360 px wide beside the media from 768 px on, and
    /// a drawer of at most the dialog's width below that.
    #[test]
    fn the_drawer_is_never_wider_than_the_dialog() {
        assert_eq!(sidebar::WIDTH, 360.0);
        assert!(crate::lightbox::is_narrow(767.0) && !crate::lightbox::is_narrow(768.0));
        assert_eq!(sidebar::width(1400.0), 360.0);
        assert_eq!(sidebar::width(360.0), 360.0);
        assert_eq!((sidebar::padding(640.0), sidebar::gap(640.0)), (24.0, 24.0));
        assert_eq!((sidebar::padding(639.0), sidebar::gap(639.0)), (16.0, 12.0));
        assert_eq!(sidebar::width(300.0), 300.0);
        assert_eq!(floating::alerts_max_width(1060.0), 448.0);
        assert_eq!(floating::alerts_max_width(400.0), 304.0);
    }

    /// The stage and the panel are a step apart in both modes (the mockup's `main`
    /// and `aside`).
    #[test]
    fn the_stage_and_the_panel_take_the_mockups_containers() {
        use crate::theme::{Theme, ThemeName};

        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let (stage, panel) = match theme.mode {
                ThemeName::Light => (roles.surface_container_low, roles.surface),
                ThemeName::Dark => (roles.surface_container_lowest, roles.surface_container_low),
            };
            assert_eq!(shell::stage_fill(tokens), stage);
            assert_eq!(sidebar::fill(tokens), panel);
        }
        assert_eq!(shell::RADIUS, 16.0);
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
            assert_eq!(video::surface(theme), dark.surface_container_lowest);
            assert_eq!(
                video::shell_border(theme),
                dark.on_surface.with_alpha_percent(14)
            );
            assert_eq!(video::shell_border(theme).a, 36);
        }
        let indigo = Theme::new(Palette::Indigo, ThemeName::Light);
        assert_eq!(video::surface(indigo).to_rgb_u32(), 0x0e0d16);
    }

    /// `@media (max-width: 599px)`.
    #[test]
    fn the_rail_is_compact_up_to_599_pixels() {
        assert!(rail::compact(320.0));
        assert!(rail::compact(599.0));
        assert!(!rail::compact(600.0));
        assert!(!rail::compact(1440.0));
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
