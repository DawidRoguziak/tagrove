//! The measures of the settings Split-Pane and its pages, in CSS pixels: Design System
//! v3.1 — Precision Studio (`docs/design/layouts.md` §3, `docs/design/components.md`,
//! `docs/design/motion.md`, ADR 0086).

use std::time::Duration;

use crate::theme::{Rgba, ThemeName, ThemeTokens, LAYOUT, MOTION};

/// Left navigation rail width (`232px`).
pub const SIDEBAR_WIDTH: f32 = LAYOUT.settings_sidebar_width;
/// Top window-drag / controls strip height (`44px`), shared by both sidebar and canvas.
pub const TOPBAR_HEIGHT: f32 = 44.0;
/// Centered content column max width inside the fluid right canvas (`740px`).
pub const CONTENT_MAX_WIDTH: f32 = LAYOUT.settings_content_max_width;
/// Horizontal padding around the content column inside the scrollable right canvas (`40px`).
pub const CONTENT_PADDING_X: f32 = LAYOUT.settings_content_padding_x;
/// Top padding above the page heading inside the scrollable right canvas (`12px`).
pub const CONTENT_PADDING_TOP: f32 = LAYOUT.settings_content_padding_top;
/// Bottom padding below the last section inside the scrollable right canvas (`64px`).
pub const PAGE_PADDING_BOTTOM: f32 = LAYOUT.settings_content_padding_bottom;
/// Where a page's content starts from the top of the window (`44 + 12 = 56px`).
pub const PAGE_TOP: f32 = TOPBAR_HEIGHT + CONTENT_PADDING_TOP;

/// Page-switch cross-reveal animation (`docs/design/motion.md` §2):
/// `110ms ease-out`, `opacity 0.6 -> 1.0`, `translateY(+3px -> 0)`.
pub const PAGE_TRANSITION_DURATION: Duration = MOTION.durations.snappy;
pub const PAGE_TRANSITION_START_OPACITY: f32 = 0.6;
pub const PAGE_TRANSITION_OFFSET_Y: f32 = 3.0;

/// The fill of a grouped card / surface (`bg_surface`).
pub const fn card_fill(tokens: &ThemeTokens) -> Rgba {
    tokens.roles.bg_surface
}

/// The fill of a nested row inside a card (`bg_sidebar` / `bg_elevated`).
pub const fn row_fill(tokens: &ThemeTokens) -> Rgba {
    match tokens.name {
        ThemeName::Light => tokens.roles.bg_sidebar,
        ThemeName::Dark => tokens.roles.bg_elevated,
    }
}

/// Left 232 px Split-Pane navigation rail (`bg_sidebar`, `1px` right `border_subtle`).
pub mod nav {
    use crate::theme::{TextStep, RADII, TYPOGRAPHY};

    /// Top drag strip (`44px`) holding the `← Back to library` button.
    pub const TOPBAR_HEIGHT: f32 = super::TOPBAR_HEIGHT;
    pub const TOPBAR_PADDING_X: f32 = 10.0;
    pub const BACK_HEIGHT: f32 = 28.0;
    pub const BACK_ICON_SIZE: f32 = 14.0;
    pub const BACK_GAP: f32 = 5.0;

    /// Scrollable navigation group area (`padding: 12px 10px 24px`).
    pub const PADDING_X: f32 = 10.0;
    pub const PADDING_TOP: f32 = 12.0;
    pub const PADDING_BOTTOM: f32 = 24.0;

    /// Uppercase group headings (`General`, `Library`, `System`).
    pub const GROUP_LABEL: TextStep = TYPOGRAPHY.label_xs;
    pub const GROUP_LABEL_PADDING_X: f32 = 10.0;
    pub const GROUP_LABEL_TOP_FIRST: f32 = 2.0;
    pub const GROUP_LABEL_TOP: f32 = 12.0;
    pub const GROUP_LABEL_BOTTOM: f32 = 5.0;

    /// A navigation item: `32px` height, `RADII.sm (6px)`, `label_md (13px)`, `15px` icon.
    pub const LINK_HEIGHT: f32 = 32.0;
    pub const LINK_PADDING_X: f32 = 10.0;
    pub const LINK_GAP: f32 = 9.0;
    pub const LINK_RADIUS: f32 = RADII.sm;
    pub const LINK_TEXT: TextStep = TYPOGRAPHY.label_md;
    pub const ICON_SIZE: f32 = 15.0;
    pub const GAP: f32 = 2.0;
    /// Active item left accent bar (`2px` wide, inset `7px` top/bottom).
    pub const ACCENT_BAR_WIDTH: f32 = 2.0;
    pub const ACCENT_BAR_INSET_Y: f32 = 7.0;
}

/// Grouped hairline cards and page rhythm (`docs/design/components.md` §9).
pub mod group_card {
    use crate::theme::{TextStep, RADII, TYPOGRAPHY};

    pub const RADIUS: f32 = RADII.md;
    pub const BORDER: f32 = 1.0;
    pub const ROW_PADDING_X: f32 = 16.0;
    pub const ROW_PADDING_Y: f32 = 12.0;
    pub const ROW_MIN_HEIGHT: f32 = 52.0;
    pub const ROW_GAP: f32 = 12.0;
    pub const PAGE_HEAD_GAP: f32 = 24.0;
    pub const SECTION_GAP: f32 = 28.0;
    pub const SECTION_HEAD_GAP: f32 = 10.0;
    pub const PAGE_TITLE: TextStep = TYPOGRAPHY.page_title;
    pub const PAGE_DESCRIPTION: TextStep = TYPOGRAPHY.body_sm;
    pub const SECTION_TITLE: TextStep = TYPOGRAPHY.label_xs;
    pub const ROW_TITLE: TextStep = TYPOGRAPHY.label_md;
    pub const ROW_DESCRIPTION: TextStep = TYPOGRAPHY.body_sm;
    pub const HIGHLIGHT_BORDER_PERCENT: u8 = 60;
    pub const HIGHLIGHT_RING: f32 = 3.0;
    pub const HIGHLIGHT_RING_PERCENT: u8 = 16;
}

/// The scan section's primary CTA ("Choose folder").
pub mod choose_folder {
    pub const HEIGHT: f32 = 28.0;
    pub const PADDING_X: f32 = 10.0;
    pub const ICON_SIZE: f32 = 14.0;
    pub const GAP: f32 = 5.0;
}

/// The scan section's attached folder rows.
pub mod roots {
    use crate::theme::{TextStep, RADII, TYPOGRAPHY};

    pub const ROW_GAP: f32 = 12.0;
    pub const ROW_PADDING_X: f32 = 16.0;
    pub const ROW_PADDING_Y: f32 = 10.0;
    /// Folder icon well (`30 × 30`, `RADII.sm`, `bg_elevated`, `border_subtle`).
    pub const TILE_SIZE: f32 = 30.0;
    pub const TILE_RADIUS: f32 = RADII.sm;
    pub const ICON_SIZE: f32 = 16.0;
    /// Monospace path (`mono_md`: `12/17`).
    pub const PATH: TextStep = TYPOGRAPHY.mono_md;
    pub const ACTIONS_GAP: f32 = 8.0;
    pub const SWITCH_TEXT: TextStep = TYPOGRAPHY.body_sm;
    pub const ACTION_HEIGHT: f32 = 28.0;
    pub const ACTION_PADDING_X: f32 = 10.0;
    pub const EXPAND_BAR_PADDING_Y: f32 = 6.0;
}

/// Status badges & operation rows in Scan settings.
pub mod footer {
    pub const BADGES_GAP: f32 = 6.0;
    pub const ACTIONS_GAP: f32 = 6.0;
}

/// Inline operation status block (`bg_surface`, `1px border_subtle`, `RADII.md`).
pub mod status {
    use crate::theme::{TextStep, RADII, TYPOGRAPHY};

    pub const MARGIN_TOP: f32 = 10.0;
    pub const PADDING_X: f32 = 14.0;
    pub const PADDING_Y: f32 = 10.0;
    pub const RADIUS: f32 = RADII.md;
    pub const GAP: f32 = 8.0;
    pub const LOADER_GAP: f32 = 8.0;
    pub const TEXT: TextStep = TYPOGRAPHY.body_sm;
}

/// The appearance section: two mode cards, four palette cards, and the Motion selector.
pub mod appearance {
    use crate::theme::{Rgba, TextStep, ThemeTokens, RADII, TYPOGRAPHY};

    pub const GAP: f32 = 12.0;
    pub const PALETTE_GAP: f32 = 10.0;
    pub const CARD_PADDING: f32 = 12.0;
    pub const CARD_RADIUS: f32 = RADII.md;
    pub const CARD_GAP: f32 = 8.0;
    pub const BORDER: f32 = 1.0;
    pub const CHECKED_BORDER: f32 = 2.0;
    pub const FOCUS_OUTLINE_OFFSET: f32 = 2.0;
    pub const LABEL: TextStep = TYPOGRAPHY.label_md;
    pub const CHECK_SIZE: f32 = 15.0;
    /// Mini-window preview (`82px` high, `RADII.sm`, dynamic active-palette colors).
    pub const PREVIEW_HEIGHT: f32 = 82.0;
    pub const PREVIEW_RADIUS: f32 = RADII.sm;
    pub const PREVIEW_PADDING: f32 = 8.0;
    pub const PREVIEW_GAP: f32 = 6.0;
    pub const PREVIEW_BAR_WIDTH: f32 = 96.0;
    pub const PREVIEW_BAR_HEIGHT: f32 = 9.0;
    pub const PREVIEW_BAR_RADIUS: f32 = 3.0;
    pub const PREVIEW_TILES: usize = 4;
    pub const PREVIEW_TILE_GAP: f32 = 5.0;
    pub const PREVIEW_TILE_RADIUS: f32 = 3.0;
    /// Palette card: palette logo and three 10 px swatches.
    pub const LOGO_SIZE: f32 = 24.0;
    pub const SWATCH_SIZE: f32 = 10.0;
    pub const SWATCH_GAP: f32 = 4.0;

    /// The edge and the padding of a card: the chosen one's 2 px edge takes 1 px of its
    /// padding, so the content does not shift.
    pub const fn card_edge(checked: bool) -> (f32, f32) {
        if checked {
            (CHECKED_BORDER, CARD_PADDING)
        } else {
            (BORDER, CARD_PADDING + CHECKED_BORDER - BORDER)
        }
    }

    /// The fill of a card (`bg_elevated` when selected, `bg_surface` at rest).
    pub const fn card_fill(tokens: &ThemeTokens, checked: bool) -> Rgba {
        if checked {
            tokens.roles.bg_elevated
        } else {
            tokens.roles.bg_surface
        }
    }
}

/// The 11-language 2-column grid in a single grouped card (`docs/design/layouts.md` §3).
pub mod language {
    use crate::theme::{TextStep, TYPOGRAPHY};

    pub const COLUMNS: usize = 2;
    pub const CELL_MIN_HEIGHT: f32 = 46.0;
    pub const CELL_PADDING_X: f32 = 14.0;
    pub const CELL_PADDING_Y: f32 = 10.0;
    pub const CELL_GAP: f32 = 10.0;
    pub const CHECK_SIZE: f32 = 15.0;
    pub const NATIVE: TextStep = TYPOGRAPHY.label_md;
    pub const SUBTITLE: TextStep = TYPOGRAPHY.body_sm;
}

/// The danger zone: explicit `danger_border` card with `danger_subtle` tint.
pub mod danger {
    pub const HINT_MAX_WIDTH: f32 = 560.0;
}

/// Import/Export and Duplicate page typography.
pub mod data {
    use crate::theme::{TextStep, TYPOGRAPHY};

    pub const HINT: TextStep = TYPOGRAPHY.body_sm;
    pub const RESULT: TextStep = TYPOGRAPHY.mono_md;
}

/// The duplicate resolver modal (`max-width: 780px`, `RADII.lg`, sticky header).
pub mod resolver {
    use crate::theme::{Rgba, ThemeTokens, RADII};

    /// Maximum modal width (`780px`, `docs/design/layouts.md` §3).
    pub const MAX_WIDTH: f32 = 780.0;
    /// Card radius (`RADII.md = 8px`).
    pub const RADIUS: f32 = RADII.md;
    /// Dialog height share (`84%` capped at `900px`).
    pub const HEIGHT_SHARE: f32 = 0.84;
    pub const MAX_HEIGHT: f32 = 900.0;
    pub const GAP: f32 = 0.0;

    /// The dialog's height in a viewport `viewport_height` high.
    pub fn height(viewport_height: f32) -> f32 {
        (viewport_height * HEIGHT_SHARE).min(MAX_HEIGHT)
    }

    pub const HEADER_PADDING_X: f32 = 18.0;
    pub const HEADER_PADDING_Y: f32 = 14.0;
    pub const HINT_PADDING_X: f32 = 18.0;
    pub const HINT_PADDING_Y: f32 = 10.0;
    pub const BODY_PADDING_X: f32 = 18.0;
    pub const BODY_PADDING_Y: f32 = 14.0;
    pub const TITLE_GAP: f32 = 10.0;
    pub const ACTIONS_GAP: f32 = 6.0;
    pub const SMALL_SIZE: f32 = 12.0;
    /// The largest share of the path row the pending pill may take; a long staged
    /// rename ellipsizes inside it so the path keeps the rest.
    pub const PENDING_MAX_SHARE: f32 = 0.5;

    pub const LIST_PADDING_RIGHT: f32 = 4.0;
    pub const ROW_GAP: f32 = 10.0;
    pub const ESTIMATED_ROW: f32 = 240.0;
    pub const OVERSCAN_ROWS: f32 = 2.0;
    /// Maximum files per virtual list row so very large groups stay lazy.
    pub const ROW_ASSETS: usize = 8;
    pub const EMPTY_PADDING: f32 = 16.0;

    pub const GROUP_GAP: f32 = 8.0;
    pub const GROUP_PADDING: f32 = 12.0;
    pub const GROUP_NAME_SIZE: f32 = 12.0;
    /// The "READY" badge (`RADII.xs`, `mono_sm`, accent tint).
    pub const BADGE_RADIUS: f32 = RADII.xs;
    pub const BADGE_PADDING_X: f32 = 7.0;
    pub const BADGE_PADDING_Y: f32 = 2.0;
    pub const BADGE_SIZE: f32 = 10.0;
    pub const BADGE_LINE_HEIGHT: f32 = 1.5;

    pub const ASSET_GAP: f32 = 12.0;
    pub const ASSET_PADDING: f32 = 10.0;
    pub const TWO_COLUMNS_FROM: f32 = 640.0;
    /// Asset thumbnail preview (`72 × 54`, `RADII.sm`).
    pub const PREVIEW_WIDTH: f32 = 72.0;
    pub const PREVIEW_HEIGHT: f32 = 54.0;
    pub const PREVIEW_RADIUS: f32 = RADII.sm;
    pub const LOADER_VEIL_PERCENT: u8 = 60;

    pub const fn asset_fill(tokens: &ThemeTokens) -> Rgba {
        super::card_fill(tokens)
    }

    pub const fn input_fill(tokens: &ThemeTokens) -> Rgba {
        tokens.roles.bg_input
    }

    pub const DETAILS_GAP: f32 = 8.0;
    /// Compact rename field (`30px` high, `RADII.sm = 6px`, `12px` mono text).
    pub const INPUT_HEIGHT: f32 = 30.0;
    pub const INPUT_RADIUS: f32 = RADII.sm;
    pub const INPUT_PADDING_X: f32 = 10.0;
    pub const INPUT_FONT_SIZE: f32 = 12.0;
    pub const INPUT_OUTLINE_WIDTH: f32 = 2.0;
    pub const INPUT_OUTLINE_OFFSET: f32 = 2.0;
    pub const INPUT_DISABLED_OPACITY: f32 = 0.55;
    pub const BUTTONS_GAP: f32 = 6.0;
}

/// The About section.
pub mod about {
    use crate::theme::{TextStep, RADII, TYPOGRAPHY};

    pub const LOGO_SIZE: f32 = 32.0;
    pub const BRAND_GAP: f32 = 12.0;
    pub const NAME: TextStep = TYPOGRAPHY.page_title;
    pub const TEXT_SIZE: f32 = 13.0;
    pub const LINKS_GAP: f32 = 8.0;
    pub const FALLBACK_GAP: f32 = 8.0;
    pub const LEGAL_GAP: f32 = 8.0;
    pub const DETAILS_PADDING: f32 = 12.0;
    pub const DETAILS_RADIUS: f32 = RADII.sm;
    pub const DETAILS_TEXT_MARGIN_TOP: f32 = 8.0;
    pub const DETAILS_TEXT_MAX_HEIGHT: f32 = 260.0;
    pub const DETAILS_TEXT_SIZE: f32 = 12.0;
}

/// The heading of a dialog: `section-title` (`15/20`).
pub mod dialog {
    pub const HEADING_SIZE: f32 = 15.0;
    pub const HEADING_LINE_HEIGHT: f32 = 20.0;
}

/// Confirmation modal measures.
pub mod confirm {
    use crate::theme::{TextStep, RADII, TYPOGRAPHY};

    pub const GAP: f32 = 12.0;
    pub const DESCRIPTION: TextStep = TYPOGRAPHY.body_sm;
    pub const PATH_PADDING_X: f32 = 12.0;
    pub const PATH_PADDING_Y: f32 = 8.0;
    pub const PATH_RADIUS: f32 = RADII.sm;
    pub const PATH: TextStep = TYPOGRAPHY.mono_sm;
    pub const BUTTONS_GAP: f32 = 8.0;
}

/// Tags & Categories page (`740px` Split-Pane canvas) and compact `460px` Basic +
/// Advanced Tag Editor (`docs/design/layouts.md` §3, `docs/design/components.md`).
pub mod tags {
    use crate::theme::{TextStep, RADII, TYPOGRAPHY};

    pub const GAP: f32 = 10.0;
    pub const CONTROLS_GAP: f32 = 6.0;
    /// Inline add-category / add-tag field (`180px × 28px`, paired with `ButtonSize::Sm`).
    pub const HEADER_FIELD_WIDTH: f32 = 180.0;
    pub const HEADER_FIELD_HEIGHT: f32 = 28.0;
    pub const HEADER_TEXT_MIN_WIDTH: f32 = 220.0;

    /// Category rows inside the Categories grouped card (`min_h: 44px`, `14px 8px`).
    pub const CATEGORY_ROW_HEIGHT: f32 = 44.0;
    pub const CATEGORY_ROW_PADDING_X: f32 = 14.0;
    pub const CATEGORY_ROW_PADDING_Y: f32 = 8.0;
    pub const CATEGORY_ROW_GAP: f32 = 10.0;
    pub const CATEGORY_DOT_SIZE: f32 = 10.0;
    pub const CATEGORY_ACTION_SIZE: f32 = 28.0;
    pub const CATEGORY_ACTION_GLYPH: f32 = 14.0;
    pub const TILE_BUTTONS_GAP: f32 = 4.0;
    pub const CATEGORY_RENAME_FIELD_HEIGHT: f32 = 28.0;
    pub const CATEGORY_DRAWER_PADDING_X: f32 = 14.0;
    pub const CATEGORY_DRAWER_PADDING_Y: f32 = 12.0;
    pub const CATEGORY_PICKER_WIDTH: f32 = 280.0;

    /// All-tags filter bar (`bg_sidebar`, `14px 10px`, `204px` search + wrapping pills).
    pub const FILTER_BAR_PADDING_X: f32 = 14.0;
    pub const FILTER_BAR_PADDING_Y: f32 = 10.0;
    pub const FILTER_BAR_GAP: f32 = 10.0;
    pub const FILTER_FIELD_WIDTH: f32 = 204.0;
    pub const FILTER_FIELD_HEIGHT: f32 = 28.0;
    pub const FILTER_PILL_HEIGHT: f32 = 24.0;
    pub const FILTER_PILL_PADDING_X: f32 = 9.0;
    pub const FILTER_PILL_GAP: f32 = 5.0;
    pub const FILTER_DOT_SIZE: f32 = 8.0;

    /// 5-column virtualized tag table inside the All-tags grouped card.
    pub const TABLE_HEADER_HEIGHT: f32 = 32.0;
    pub const ROW_PADDING_X: f32 = 14.0;
    pub const ROW_GAP: f32 = 10.0;
    pub const ROW_ACTION_SIZE: f32 = 28.0;
    pub const ROW_ACTION_GLYPH: f32 = 14.0;
    pub const CATEGORY_BADGE_HEIGHT: f32 = 22.0;
    pub const CATEGORY_BADGE_PADDING_X: f32 = 8.0;
    pub const COLUMN_CATEGORY: f32 = 136.0;
    pub const COLUMN_MEDIA: f32 = 64.0;
    pub const COLUMN_META: f32 = 74.0;
    pub const COLUMN_ACTIONS: f32 = 72.0;
    pub const LIST_ROWS: f32 = 10.0;
    pub const LIST_HEIGHT: f32 = LIST_ROWS * super::super::tags::TAG_ROW_HEIGHT;
    pub const LIST_OVERDRAW: f32 = 3.0 * super::super::tags::TAG_ROW_HEIGHT;
    pub const COLUMN_TEXT: TextStep = TYPOGRAPHY.body_sm;
    pub const HEADER_TEXT: TextStep = TYPOGRAPHY.label_xs;
    pub const SKELETON_WIDTH: f32 = 140.0;
    pub const SKELETON_HEIGHT: f32 = 14.0;
    pub const EMPTY_PADDING: f32 = 14.0;

    /// Compact 1-column Tag Editor modal (`ModalSize::Small` = `460px`, `max-h: min(82vh, 680px)`).
    pub const EDITOR_HEIGHT_SHARE: f32 = 0.82;
    pub const EDITOR_MAX_HEIGHT: f32 = 680.0;
    pub const EDITOR_HEADER_PADDING_X: f32 = 18.0;
    pub const EDITOR_HEADER_PADDING_Y: f32 = 14.0;
    pub const EDITOR_STATUS_PADDING_X: f32 = 18.0;
    pub const EDITOR_STATUS_PADDING_Y: f32 = 8.0;
    pub const EDITOR_BODY_PADDING_X: f32 = 18.0;
    pub const EDITOR_BODY_PADDING_Y: f32 = 16.0;
    pub const EDITOR_GAP: f32 = 14.0;
    pub const EDITOR_SECTION_GAP: f32 = 6.0;
    pub const EDITOR_NAME_HEIGHT: f32 = 32.0;
    pub const EDITOR_ICON_WELL_HEIGHT: f32 = 44.0;
    pub const EDITOR_ICON_WELL_PADDING_X: f32 = 10.0;
    pub const EDITOR_ICON_WELL_PADDING_Y: f32 = 7.0;
    pub const EDITOR_ICON_THUMB_SIZE: f32 = 28.0;
    pub const EDITOR_ICON_PLACEHOLDER_GLYPH: f32 = 14.0;
    pub const EDITOR_BUTTON_ICON: f32 = 14.0;
    pub const EDITOR_KBD_HEIGHT: f32 = 18.0;
    pub const EDITOR_KBD_PADDING_X: f32 = 5.0;
    pub const EDITOR_ADV_TOP_PADDING: f32 = 12.0;
    pub const EDITOR_BELONGS_PADDING_X: f32 = 10.0;
    pub const EDITOR_BELONGS_PADDING_Y: f32 = 8.0;
    pub const EDITOR_BELONGS_RADIUS: f32 = RADII.sm;

    /// Anchored Tag Delete Confirmation popover (`260px`, `8px` above `Delete tag`).
    pub const DELETE_POPOVER_WIDTH: f32 = 260.0;
    pub const DELETE_POPOVER_ANCHOR_GAP: f32 = 8.0;
    pub const DELETE_POPOVER_PADDING_X: f32 = 14.0;
    pub const DELETE_POPOVER_PADDING_Y: f32 = 12.0;
    pub const DELETE_POPOVER_GAP: f32 = 8.0;
    pub const DELETE_POPOVER_RADIUS: f32 = RADII.md;

    pub fn editor_height(viewport_height: f32) -> f32 {
        (viewport_height * EDITOR_HEIGHT_SHARE).min(EDITOR_MAX_HEIGHT)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        appearance, dialog, group_card, language, nav, resolver, tags, CONTENT_MAX_WIDTH,
        CONTENT_PADDING_TOP, CONTENT_PADDING_X, PAGE_PADDING_BOTTOM, PAGE_TOP,
        PAGE_TRANSITION_DURATION, SIDEBAR_WIDTH, TOPBAR_HEIGHT,
    };
    use crate::theme::{RADII, TYPOGRAPHY};

    #[test]
    fn split_pane_keeps_v3_precision_studio_measures() {
        assert_eq!(SIDEBAR_WIDTH, 232.0);
        assert_eq!(TOPBAR_HEIGHT, 44.0);
        assert_eq!(CONTENT_MAX_WIDTH, 740.0);
        assert_eq!(CONTENT_PADDING_X, 40.0);
        assert_eq!(CONTENT_PADDING_TOP, 12.0);
        assert_eq!(PAGE_PADDING_BOTTOM, 64.0);
        assert_eq!(PAGE_TOP, 56.0);
        assert_eq!(PAGE_TRANSITION_DURATION, Duration::from_millis(110));
        assert_eq!(nav::LINK_HEIGHT, 32.0);
        assert_eq!(nav::LINK_RADIUS, RADII.sm);
        assert_eq!(nav::ICON_SIZE, 15.0);
        assert_eq!(group_card::RADIUS, RADII.md);
        assert_eq!(language::COLUMNS, 2);
        assert_eq!(resolver::MAX_WIDTH, 780.0);
        assert_eq!(
            (resolver::PREVIEW_WIDTH, resolver::PREVIEW_HEIGHT),
            (72.0, 54.0)
        );
    }

    #[test]
    fn a_dialog_heading_is_the_dialog_title() {
        let title = crate::controls::dialog_visuals(&crate::theme::DARK);
        assert_eq!(dialog::HEADING_SIZE, title.title_size);
        assert_eq!(dialog::HEADING_LINE_HEIGHT, title.title_line_height);
        assert_eq!(
            (dialog::HEADING_SIZE, dialog::HEADING_LINE_HEIGHT),
            (
                TYPOGRAPHY.section_title.size,
                TYPOGRAPHY.section_title.line_height_px()
            )
        );
    }

    #[test]
    fn the_rename_field_dims_its_text_and_frame_once() {
        assert_eq!(resolver::INPUT_FONT_SIZE, TYPOGRAPHY.label_sm.size);
        assert_eq!(resolver::INPUT_DISABLED_OPACITY, 0.55);
        let text = f32::from(crate::text::FRAMED_DISABLED_TEXT_PERCENT) / 100.0;
        assert!((text * resolver::INPUT_DISABLED_OPACITY - 0.22).abs() < 1e-6);
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn the_resolver_takes_its_share_of_a_small_viewport_and_stops_at_its_maximum() {
        assert!(close(resolver::height(500.0), 420.0));
        assert!(close(resolver::height(1000.0), 840.0));
        assert_eq!(resolver::height(1200.0), 900.0);
        assert_eq!(resolver::height(4000.0), 900.0);
    }

    #[test]
    fn the_edit_modal_takes_its_share_of_a_small_viewport_and_stops_at_its_maximum() {
        use crate::overlay::ModalSize;
        assert_eq!(ModalSize::Small.width(1440.0), 460.0);
        assert!(close(tags::editor_height(600.0), 492.0));
        assert!(close(tags::editor_height(800.0), 656.0));
        assert_eq!(tags::editor_height(900.0), 680.0);
        assert_eq!(tags::editor_height(4000.0), 680.0);
        assert_eq!(tags::DELETE_POPOVER_WIDTH, 260.0);
    }

    #[test]
    fn the_tag_list_is_ten_rows_high() {
        assert_eq!(
            tags::LIST_HEIGHT,
            10.0 * crate::settings::tags::TAG_ROW_HEIGHT
        );
        assert_eq!(tags::LIST_HEIGHT, 460.0);
    }

    #[test]
    fn a_chosen_card_keeps_its_content_in_place() {
        let (border, padding) = appearance::card_edge(false);
        let (checked_border, checked_padding) = appearance::card_edge(true);
        assert_eq!((border, checked_border), (1.0, 2.0));
        assert_eq!(border + padding, checked_border + checked_padding);
        assert_eq!(checked_padding, appearance::CARD_PADDING);
    }
}
