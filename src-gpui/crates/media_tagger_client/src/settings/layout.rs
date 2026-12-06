//! The measures of the settings page, in CSS pixels: design v2 (`docs/design/mockups/settings.html`,
//! plan new-design-v2 D6 and D17). The mockup shows the header, the navigation, the scan
//! section and the appearance section; the other sections take the same card and row
//! skeleton.

use crate::theme::{Rgba, Shadow, ThemeName, ThemeTokens};

/// The page: at most `max-w-6xl` wide and centred, `px-6`; the header above it is as
/// wide and the columns lie 24 px inside it.
pub const PAGE_MAX_WIDTH: f32 = 1152.0;
pub const PAGE_PADDING_X: f32 = 24.0;
/// Below the last section (`py-6`).
pub const PAGE_PADDING_BOTTOM: f32 = 24.0;

/// The navigation column beside the sections: `grid-cols-[240px_1fr] gap-6`.
pub const LAYOUT_GAP: f32 = 24.0;
pub const NAV_WIDTH: f32 = 240.0;

/// Where the page's two columns lie in a window `viewport_width` wide: the page is
/// centred and at most [`PAGE_MAX_WIDTH`] wide, its padding inside that width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns {
    /// The navigation's left edge, from the window's left edge.
    pub nav_left: f32,
    /// The sections' left edge, from the window's left edge.
    pub sections_left: f32,
    /// The room right of the sections, to the window's right edge.
    pub sections_right: f32,
}

pub fn columns(viewport_width: f32) -> Columns {
    let page = viewport_width.min(PAGE_MAX_WIDTH);
    let inset = ((viewport_width - page) / 2.0).max(0.0) + PAGE_PADDING_X;
    Columns {
        nav_left: inset,
        sections_left: inset + NAV_WIDTH + LAYOUT_GAP,
        sections_right: inset,
    }
}

/// The alpha of a `primary` tint (the current navigation link, the folder tile, the
/// chosen language): `primary/10` in the light mode, `primary/15` in the dark one.
pub const fn tint_percent(mode: ThemeName) -> u8 {
    match mode {
        ThemeName::Light => 10,
        ThemeName::Dark => 15,
    }
}

/// The fill of the header and of a section card: `surface_container_lowest` in the
/// light mode, `surface_container_low` in the dark one, so the fields and rows on
/// `surface_container` stand out in the dark.
pub const fn card_fill(tokens: &ThemeTokens) -> Rgba {
    match tokens.name {
        ThemeName::Light => tokens.roles.surface_container_lowest,
        ThemeName::Dark => tokens.roles.surface_container_low,
    }
}

/// The fill of a row inside a card (a scan path, an operation, a legal text):
/// `surface_container_low` in the light mode, `surface_container` in the dark one.
pub const fn row_fill(tokens: &ThemeTokens) -> Rgba {
    match tokens.name {
        ThemeName::Light => tokens.roles.surface_container_low,
        ThemeName::Dark => tokens.roles.surface_container,
    }
}

/// `shadow-sm` of the header and the cards: `0 1px 2px 0 rgb(0 0 0 / 0.05)`.
pub const CARD_SHADOW: [Shadow; 1] = [Shadow::drop(
    1.0,
    2.0,
    Rgba::hex(0x000000).with_alpha_percent(5),
)];

/// The navigation: a box of links on `surface_container_low`.
pub mod nav {
    use crate::theme::{TextStep, TYPOGRAPHY};

    /// `p-2 gap-1 rounded-lg border`.
    pub const PADDING: f32 = 8.0;
    pub const GAP: f32 = 4.0;
    pub const RADIUS: f32 = 16.0;
    /// From the top of the view: beside the first section. The navigation does not
    /// scroll with the page.
    pub const TOP: f32 = crate::shell::settings_header::BODY_TOP;
    /// A link: `gap-3 px-3.5 py-2.5 rounded-md`, `label-lg`, an 18 px icon.
    pub const LINK_GAP: f32 = 12.0;
    pub const LINK_PADDING_Y: f32 = 10.0;
    pub const LINK_PADDING_X: f32 = 14.0;
    pub const LINK_RADIUS: f32 = 12.0;
    pub const LINK_TEXT: TextStep = TYPOGRAPHY.label_lg;
    pub const ICON_SIZE: f32 = 18.0;
    /// A link's height: the label's line between the two paddings (the icon is
    /// smaller than the line).
    pub const LINK_HEIGHT: f32 = 20.0 + 2.0 * LINK_PADDING_Y;
    /// The fill of "Danger zone" under the pointer: `error_container/50`.
    pub const DANGER_HOVER_PERCENT: u8 = 50;
}

/// The column of sections (`flex-col gap-6`).
pub const SECTIONS_GAP: f32 = 24.0;

/// A section card: `rounded-lg border p-6 flex-col gap-4` with `shadow-sm`.
pub mod card {
    use crate::theme::{TextStep, TYPOGRAPHY};

    pub const PADDING: f32 = 24.0;
    pub const GAP: f32 = 16.0;
    pub const RADIUS: f32 = 16.0;
    pub const BORDER: f32 = 1.0;
    /// The heading: `headline-md` in the display family.
    pub const HEADING: TextStep = TYPOGRAPHY.heading_section;
    /// The description under it: `body-sm` in `on_surface_variant`.
    pub const DESCRIPTION: TextStep = TYPOGRAPHY.body_sm;
    /// Between the heading block and the action beside it (`gap-4`).
    pub const HEADER_GAP: f32 = 16.0;
    /// The scan section's text column.
    pub const SCAN_TEXT_MAX_WIDTH: f32 = 680.0;
    /// The highlight of the scan section opened by "Add first folder":
    /// `border-primary/60` with a 3 px ring of `primary/16`.
    pub const HIGHLIGHT_BORDER_PERCENT: u8 = 60;
    pub const HIGHLIGHT_RING: f32 = 3.0;
    pub const HIGHLIGHT_RING_PERCENT: u8 = 16;
    /// A label over a group of a card (`label-md`: "Attached scan paths", "Theme",
    /// "Palette"), 8 px above the group.
    pub const LABEL: TextStep = TYPOGRAPHY.label_md;
    pub const LABEL_GAP: f32 = 8.0;
}

/// The scan section's "Choose folder": a primary pill `px-5 py-2`, `label-lg`, an
/// 18 px `folder-plus` icon.
pub mod choose_folder {
    pub const HEIGHT: f32 = 36.0;
    pub const PADDING_X: f32 = 20.0;
    pub const ICON_SIZE: f32 = 18.0;
    pub const GAP: f32 = 8.0;
}

/// The scan section's root list.
pub mod roots {
    use crate::theme::{TextStep, TYPOGRAPHY};

    /// `flex-col gap-2`.
    pub const LIST_GAP: f32 = 8.0;
    /// A row: `gap-3 p-3 rounded-md border`.
    pub const ROW_GAP: f32 = 12.0;
    pub const ROW_PADDING: f32 = 12.0;
    pub const ROW_RADIUS: f32 = 12.0;
    /// The folder tile: `h-9 w-9 rounded-md bg-primary/10` with an 18 px icon in
    /// `primary`.
    pub const TILE_SIZE: f32 = 36.0;
    pub const TILE_RADIUS: f32 = 12.0;
    pub const ICON_SIZE: f32 = 18.0;
    /// The path: `mono-sm` in `on_surface`.
    pub const PATH: TextStep = TYPOGRAPHY.mono_sm;
    /// The row's actions (`gap-3`) and the switch's label (`body-sm`).
    pub const ACTIONS_GAP: f32 = 12.0;
    pub const SWITCH_TEXT: TextStep = TYPOGRAPHY.body_sm;
    /// Rescan and Remove: pills `px-3`, 28 px high.
    pub const ACTION_HEIGHT: f32 = 28.0;
    pub const ACTION_PADDING_X: f32 = 12.0;
    /// "No scan paths": a row's padding and radius.
    pub const EMPTY_PADDING: f32 = 12.0;
}

/// The scan section's footer: `pt-3 border-t`, the ffmpeg and ffprobe chips on the
/// left and the operations' pills on the right, the operations' descriptions below.
pub mod footer {
    use crate::theme::{TextStep, TYPOGRAPHY};

    pub const PADDING_TOP: f32 = 12.0;
    pub const GAP: f32 = 12.0;
    /// A tool chip: `gap-1.5 px-2.5 py-1 rounded-full`, `mono-sm`, an 8 px dot.
    pub const CHIP_GAP: f32 = 6.0;
    pub const CHIP_PADDING_X: f32 = 10.0;
    pub const CHIP_PADDING_Y: f32 = 4.0;
    pub const CHIP_TEXT: TextStep = TYPOGRAPHY.mono_sm;
    pub const DOT_SIZE: f32 = 8.0;
    /// The pills: `gap-2`, `px-4`.
    pub const ACTIONS_GAP: f32 = 8.0;
    pub const BUTTON_PADDING_X: f32 = 16.0;
    /// The descriptions under the footer: `body-sm`, 4 px apart.
    pub const NOTES_GAP: f32 = 4.0;
    pub const NOTE: TextStep = TYPOGRAPHY.body_sm;
}

/// An operation row of the import/export and the duplicate card: a description and its
/// actions in a row of the scan path's look.
pub mod operation {
    use crate::theme::{TextStep, TYPOGRAPHY};

    pub const GAP: f32 = 16.0;
    pub const PADDING: f32 = 12.0;
    pub const RADIUS: f32 = 12.0;
    pub const TEXT: TextStep = TYPOGRAPHY.body_sm;
    pub const ACTIONS_GAP: f32 = 8.0;
}

/// `SectionOperationStatus`: `grid gap-1`, the loading line `gap-2`, `body-sm`.
pub mod status {
    use crate::theme::{TextStep, TYPOGRAPHY};

    pub const GAP: f32 = 4.0;
    pub const LOADER_GAP: f32 = 8.0;
    pub const TEXT: TextStep = TYPOGRAPHY.body_sm;
}

/// The appearance section (plan new-design-v2, D6): two mode cards, then a row of four
/// palette cards. Both are cards of one look: `p-3 rounded-lg`, a 1 px
/// `outline_variant` edge, the chosen one a 2 px `primary` edge with a
/// `check-circle` in `primary`.
pub mod appearance {
    use crate::theme::{Rgba, TextStep, ThemeName, ThemeTokens, TYPOGRAPHY};

    /// Between the cards of a group (`gap-4`).
    pub const GAP: f32 = 16.0;
    pub const CARD_PADDING: f32 = 12.0;
    pub const CARD_RADIUS: f32 = 16.0;
    pub const CARD_GAP: f32 = 8.0;
    /// The edge of a card, and of the chosen one. The padding takes up the difference,
    /// so the content of both lies at the same place.
    pub const BORDER: f32 = 1.0;
    pub const CHECKED_BORDER: f32 = 2.0;
    /// The focus ring of a card: 2 px off its edge.
    pub const FOCUS_OUTLINE_OFFSET: f32 = 2.0;
    /// The label of a card (`label-lg`) and the check beside it.
    pub const LABEL: TextStep = TYPOGRAPHY.label_lg;
    pub const CHECK_SIZE: f32 = 18.0;
    /// The preview of a mode: 96 px high, `rounded-md border p-2.5 gap-2`, a 96 × 12
    /// `primary` pill over four tiles (`grid-cols-4 gap-1.5`, `rounded-sm`). Its
    /// colours are the mode's in the active palette: `surface`, `outline_variant`,
    /// `primary` and `surface_container_high`.
    pub const PREVIEW_HEIGHT: f32 = 96.0;
    pub const PREVIEW_RADIUS: f32 = 12.0;
    pub const PREVIEW_PADDING: f32 = 10.0;
    pub const PREVIEW_GAP: f32 = 8.0;
    pub const PREVIEW_BAR_WIDTH: f32 = 96.0;
    pub const PREVIEW_BAR_HEIGHT: f32 = 12.0;
    pub const PREVIEW_TILES: usize = 4;
    pub const PREVIEW_TILE_GAP: f32 = 6.0;
    pub const PREVIEW_TILE_RADIUS: f32 = 6.0;
    /// A palette card: the palette's logo and three swatches of the palette in the
    /// current mode (`primary`, `secondary`, `surface`), round, with an
    /// `outline_variant` edge.
    pub const LOGO_SIZE: f32 = 28.0;
    pub const SWATCH_SIZE: f32 = 16.0;
    pub const SWATCH_GAP: f32 = 4.0;

    /// The edge and the padding of a card: the chosen one's 2 px edge takes 1 px of its
    /// padding.
    pub const fn card_edge(checked: bool) -> (f32, f32) {
        if checked {
            (CHECKED_BORDER, CARD_PADDING)
        } else {
            (BORDER, CARD_PADDING + CHECKED_BORDER - BORDER)
        }
    }

    /// The fill of a card: the chosen one `surface_container_low` in the light mode,
    /// any other `surface_container_lowest`; every card `surface_container` in the
    /// dark mode.
    pub const fn card_fill(tokens: &ThemeTokens, checked: bool) -> Rgba {
        match (tokens.name, checked) {
            (ThemeName::Light, true) => tokens.roles.surface_container_low,
            (ThemeName::Light, false) => tokens.roles.surface_container_lowest,
            (ThemeName::Dark, _) => tokens.roles.surface_container,
        }
    }
}

/// The language select: a field of the shared look (`text::field_visuals`), 36 px
/// high and at most 480 px wide, with a 16 px chevron 10 px from the right.
pub mod select {
    pub const HEIGHT: f32 = 36.0;
    pub const MAX_WIDTH: f32 = 480.0;
    pub const RADIUS: f32 = 12.0;
    pub const PADDING_X: f32 = 12.0;
    pub const PADDING_RIGHT: f32 = 34.0;
    pub const CHEVRON_SIZE: f32 = 16.0;
    pub const CHEVRON_RIGHT: f32 = 10.0;
    pub const FONT_SIZE: f32 = 13.0;
    /// The open list: `rounded-md p-1`, rows 32 px high and `rounded-sm`.
    pub const LIST_PADDING: f32 = 4.0;
    pub const LIST_OFFSET: f32 = 4.0;
    pub const OPTION_HEIGHT: f32 = 32.0;
    pub const OPTION_RADIUS: f32 = 6.0;
    /// The chevron's stroke, drawn at 1.8 on a 24-unit box in `on_surface_variant`.
    pub const CHEVRON_STROKE: f32 = 1.8;
}

/// The danger zone: a card with an `error` edge on `error_container/30`, its heading
/// in `error`.
pub mod danger {
    pub const FILL_PERCENT: u8 = 30;
    pub const HINT_MAX_WIDTH: f32 = 760.0;
}

/// The import/export and the duplicate card.
pub mod data {
    use crate::theme::{TextStep, TYPOGRAPHY};

    /// The warning under the import/export status: `body-sm` in `error`.
    pub const HINT: TextStep = TYPOGRAPHY.body_sm;
    /// The duplicate section's Start button and its last result: `gap-2`, `body-sm`.
    pub const START_GAP: f32 = 8.0;
    pub const RESULT: TextStep = TYPOGRAPHY.body_sm;
}

/// The duplicate resolver (`DuplicateResolverDialog.tsx`, `DuplicateGroupCard.tsx`,
/// `DuplicateAssetCard.tsx`) in the look of design v2: cards and fields of radius 12,
/// coloured from the roles.
pub mod resolver {
    use crate::theme::{Rgba, ThemeName, ThemeTokens};

    /// The radius of the group and asset cards, the preview, the badge and the field.
    pub const RADIUS: f32 = 12.0;
    /// The dialog: `grid h-[min(88vh,900px)] grid-rows-[auto_auto_auto_1fr] gap-3`.
    pub const HEIGHT_SHARE: f32 = 0.88;
    pub const MAX_HEIGHT: f32 = 900.0;
    pub const GAP: f32 = 12.0;

    /// The dialog's height, padding included, in a viewport `viewport_height` high.
    pub fn height(viewport_height: f32) -> f32 {
        (viewport_height * HEIGHT_SHARE).min(MAX_HEIGHT)
    }

    /// The header: heading over the summary (`grid gap-1`), the actions beside them
    /// (`gap-2`).
    pub const TITLE_GAP: f32 = 4.0;
    pub const ACTIONS_GAP: f32 = 8.0;
    /// The summary and the hint line: `label-md`'s 12/16 at the regular weight.
    pub const SMALL_SIZE: f32 = 12.0;
    /// The list: `overflow-auto pr-1`, each group `pb-2` below it. Rows are estimated
    /// at 360 px until they are measured, and two more than fit are kept drawn.
    pub const LIST_PADDING_RIGHT: f32 = 4.0;
    pub const ROW_GAP: f32 = 8.0;
    pub const ESTIMATED_ROW: f32 = 360.0;
    pub const OVERSCAN_ROWS: f32 = 2.0;
    /// How many files of a group one row of the list holds. A group with more is drawn
    /// as several rows that join into one card, so the cards built, their rename fields
    /// and the previews asked for depend on what is near the visible part and not on
    /// the size of the group.
    pub const ROW_ASSETS: usize = 8;
    /// "No duplicate groups found": a row of the settings page (`super::row_fill` with
    /// an `outline_variant` edge), `p-3`, `body-sm`.
    pub const EMPTY_PADDING: f32 = 12.0;

    /// A group card: `flex-col gap-2 p-3`, a row of the settings page
    /// (`super::row_fill`, `outline_variant` edge), or `border-primary/40
    /// bg-primary/10` once it is resolved.
    pub const GROUP_GAP: f32 = 8.0;
    pub const GROUP_PADDING: f32 = 12.0;
    pub const RESOLVED_BORDER_PERCENT: u8 = 40;
    pub const RESOLVED_FILL_PERCENT: u8 = 10;
    /// The group's name: `text-sm`.
    pub const GROUP_NAME_SIZE: f32 = 13.0;
    /// The "Ready" badge: a pill `border-primary/40 bg-primary/15 px-2 py-0.5`,
    /// `text-[10px] font-semibold uppercase` in `primary`.
    pub const BADGE_PADDING_X: f32 = 8.0;
    pub const BADGE_PADDING_Y: f32 = 2.0;
    pub const BADGE_SIZE: f32 = 10.0;
    pub const BADGE_LINE_HEIGHT: f32 = 1.5;
    pub const BADGE_TRACKING_EM: f32 = 0.12;
    pub const BADGE_FILL_PERCENT: u8 = 15;

    /// An asset card: `gap-3 p-2.5` with an `outline_variant` edge on
    /// [`asset_fill`], two columns (`150px minmax(0,1fr)`) from 768 px (`md`).
    pub const ASSET_GAP: f32 = 12.0;
    pub const ASSET_PADDING: f32 = 10.0;
    pub const TWO_COLUMNS_FROM: f32 = 768.0;
    /// The preview: 150 px on `surface_container_high` with an `outline_variant`
    /// edge, its loader on `surface_container` at 60 %.
    pub const PREVIEW_SIZE: f32 = 150.0;
    pub const LOADER_VEIL_PERCENT: u8 = 60;

    /// The fill of an asset card inside its group: the page's card fill
    /// (`super::card_fill`), `surface_container_lowest` in the light mode and
    /// `surface_container_low` in the dark one.
    pub const fn asset_fill(tokens: &ThemeTokens) -> Rgba {
        super::card_fill(tokens)
    }

    /// The fill of a rename field: the shared field's (`text::field_visuals`),
    /// `surface_container_lowest` in the light mode and `surface_container` in the
    /// dark one.
    pub const fn input_fill(tokens: &ThemeTokens) -> Rgba {
        match tokens.name {
            ThemeName::Light => tokens.roles.surface_container_lowest,
            ThemeName::Dark => tokens.roles.surface_container,
        }
    }
    /// The details column: `grid content-start gap-2.5`, lines `text-xs`.
    pub const DETAILS_GAP: f32 = 10.0;
    /// The rename field: 40 px high, `px-3`, 12 px text, a 1 px `outline_variant`
    /// edge on [`input_fill`] and, while it has the focus, a 2 px outline in
    /// `primary` 2 px off the edge. Disabled it keeps the 0.55 opacity of
    /// `input:disabled` over the frame and the text, and the text is 40 % of
    /// `on_surface` (`text::FieldChrome::Framed`): 0.22 in all.
    pub const INPUT_HEIGHT: f32 = 40.0;
    pub const INPUT_PADDING_X: f32 = 12.0;
    pub const INPUT_FONT_SIZE: f32 = 12.0;
    pub const INPUT_OUTLINE_WIDTH: f32 = 2.0;
    pub const INPUT_OUTLINE_OFFSET: f32 = 2.0;
    pub const INPUT_DISABLED_OPACITY: f32 = 0.55;
    pub const BUTTONS_GAP: f32 = 8.0;
}

/// The About section.
pub mod about {
    use crate::theme::{TextStep, TYPOGRAPHY};

    /// The product name: `title-md` in the display family.
    pub const NAME: TextStep = TYPOGRAPHY.title;
    /// The metadata list: `gap-x-5 gap-y-2`, `body-sm`, the values in mono.
    pub const LIST_GAP_X: f32 = 20.0;
    pub const LIST_GAP_Y: f32 = 8.0;
    pub const TEXT_SIZE: f32 = 13.0;
    pub const LINKS_GAP: f32 = 8.0;
    /// The address of a link that could not be opened: `grid gap-2 text-sm
    /// text-error` with the message and a `w-full text-sm` `input`, which has the
    /// frame of every `input` of the stylesheet.
    pub const FALLBACK_GAP: f32 = 8.0;
    /// A folding text: a row of the page (`super::row_fill`, `outline_variant`
    /// edge, radius 12), `p-3`, its text `mt-3 max-h-80 text-xs`.
    pub const DETAILS_PADDING: f32 = 12.0;
    pub const DETAILS_RADIUS: f32 = 12.0;
    pub const DETAILS_TEXT_MARGIN_TOP: f32 = 12.0;
    pub const DETAILS_TEXT_MAX_HEIGHT: f32 = 320.0;
    pub const DETAILS_TEXT_SIZE: f32 = 12.0;
    /// The `<summary>` disclosure marker WebKit draws before the label (`list-style:
    /// disclosure-closed`/`disclosure-open`): a filled triangle in an 11 px tall box,
    /// 10 px wide when closed, and the label 15 px after the marker's start.
    pub const MARKER_WIDTH: f32 = 15.0;
    pub const MARKER_HEIGHT: f32 = 11.0;
    pub const MARKER_TRIANGLE: f32 = 10.0;
}

/// The heading of a dialog: `headline-md` in the display family (design v2, the title of
/// `controls::dialog_visuals`).
pub mod dialog {
    pub const HEADING_SIZE: f32 = 20.0;
    pub const HEADING_LINE_HEIGHT: f32 = 28.0;
}

/// The two confirmations: `flex-col gap-2.5`, the description `body-sm`, the remove
/// dialog's path in `mono-sm` in a row of the page (`px-3 py-2`, radius 12,
/// `surface_container` with an `outline_variant` edge), buttons `gap-2`.
pub mod confirm {
    use crate::theme::{TextStep, TYPOGRAPHY};

    pub const GAP: f32 = 10.0;
    pub const DESCRIPTION: TextStep = TYPOGRAPHY.body_sm;
    pub const PATH_PADDING_X: f32 = 12.0;
    pub const PATH_PADDING_Y: f32 = 8.0;
    pub const PATH_RADIUS: f32 = 12.0;
    pub const PATH: TextStep = TYPOGRAPHY.mono_sm;
    pub const BUTTONS_GAP: f32 = 8.0;
}

/// The tags page: the categories card, the list of every tag and the edit modal of one.
pub mod tags {
    use crate::theme::{TextStep, TYPOGRAPHY};

    /// Between the blocks of a card (a field row, a notice, a list) and between the
    /// controls of a row.
    pub const GAP: f32 = 12.0;
    pub const CONTROLS_GAP: f32 = 8.0;
    /// A text field of the page: 36 px high, as the pills beside it.
    pub const FIELD_HEIGHT: f32 = 36.0;
    pub const FIELD_MIN_WIDTH: f32 = 200.0;
    pub const FIELD_MAX_WIDTH: f32 = 360.0;

    /// The width of the new-category and new-tag fields of a card's header.
    pub const HEADER_FIELD_WIDTH: f32 = 220.0;
    /// The title and description of a card's header keep at least this width; the fields
    /// beside them wrap under the title when the card is narrower than both together.
    pub const HEADER_TEXT_MIN_WIDTH: f32 = 260.0;

    /// A category's tile: a bordered box with the colour dot, the name and the five
    /// icon buttons (28 px squares, 16 px glyphs).
    pub const CATEGORY_TILE_PADDING: f32 = 10.0;
    pub const CATEGORY_TILE_GAP: f32 = 12.0;
    pub const CATEGORY_TILE_HEIGHT: f32 = 48.0;
    pub const CATEGORY_ACTION_HEIGHT: f32 = 28.0;
    pub const CATEGORY_ICON_SIZE: f32 = 28.0;
    pub const CATEGORY_ICON_GLYPH: f32 = 16.0;
    /// Between the icon buttons of a tile and of a row's actions.
    pub const TILE_BUTTONS_GAP: f32 = 4.0;
    /// The field that renames a category in its tile.
    pub const CATEGORY_RENAME_FIELD_HEIGHT: f32 = 32.0;
    /// The dot of a tile: the category's text colour, else its background colour, else
    /// an empty ring.
    pub const CATEGORY_SWATCH: f32 = 14.0;
    /// The tiles lie in two columns while each of them is at least this wide, else in
    /// one ([`category_columns`]).
    pub const CATEGORY_TILE_MIN_WIDTH: f32 = 340.0;
    /// The pickers of a category's colours, under the grid: two columns of this width.
    pub const CATEGORY_PICKER_WIDTH: f32 = 280.0;

    /// The filter bar: a bordered box around the name filter and the category chips.
    pub const FILTER_BAR_PADDING: f32 = 8.0;
    pub const FILTER_BAR_RADIUS: f32 = 12.0;
    /// The name filter keeps this much width before the chips wrap under it.
    pub const FILTER_FIELD_MIN_WIDTH: f32 = 220.0;

    /// The table: a header band of this height over the list of rows.
    pub const TABLE_HEADER_HEIGHT: f32 = 40.0;
    pub const TABLE_RADIUS: f32 = 12.0;
    /// The side of the icon buttons of a row's actions (and their glyphs).
    pub const ROW_ACTION_SIZE: f32 = 28.0;
    pub const ROW_ACTION_GLYPH: f32 = 16.0;
    /// The Actions column: the two buttons and room for the header's word.
    pub const COLUMN_ACTIONS: f32 = 72.0;

    /// The list: ten rows of [`media_tagger_client::settings::TAG_ROW_HEIGHT`] in a box
    /// of its own with a scrollbar; the header names the columns.
    pub const LIST_ROWS: f32 = 10.0;
    pub const LIST_HEIGHT: f32 = LIST_ROWS * super::super::tags::TAG_ROW_HEIGHT;
    /// Rows kept drawn beyond the visible part.
    pub const LIST_OVERDRAW: f32 = 3.0 * super::super::tags::TAG_ROW_HEIGHT;
    pub const ROW_PADDING_X: f32 = 16.0;
    pub const ROW_GAP: f32 = 12.0;
    /// The badge of a row's category: a small pill (its colours are
    /// `controls::category_badge_colors`).
    pub const CATEGORY_BADGE_PADDING_X: f32 = 8.0;
    pub const CATEGORY_BADGE_PADDING_Y: f32 = 2.0;
    /// The chip of a row takes at most this share of the row's width.
    pub const CHIP_MAX_SHARE: f32 = 0.45;
    pub const COLUMN_CATEGORY: f32 = 150.0;
    /// Media and Meta-tags: mono numbers, right-aligned.
    pub const COLUMN_COUNT: f32 = 88.0;
    pub const COLUMN_TEXT: TextStep = TYPOGRAPHY.body_sm;
    pub const HEADER_TEXT: TextStep = TYPOGRAPHY.label_md;
    /// A row that is on its way: a bar of this width and height.
    pub const SKELETON_WIDTH: f32 = 140.0;
    pub const SKELETON_HEIGHT: f32 = 14.0;
    pub const EMPTY_PADDING: f32 = 12.0;

    /// The edit modal: as high as its content up to `min(90vh, 860px)` (`Modal::max_height`);
    /// its header and footer stay and its body scrolls between them when the content is
    /// taller.
    pub const EDITOR_HEIGHT_SHARE: f32 = 0.9;
    pub const EDITOR_MAX_HEIGHT: f32 = 860.0;
    pub const EDITOR_GAP: f32 = 16.0;
    pub const EDITOR_SECTION_GAP: f32 = 8.0;
    /// The dialog is three bands (header, body, footer) separated by hairlines; the
    /// bands and the two columns of the body pad themselves, as the dialog has no
    /// padding of its own.
    pub const EDITOR_BAND_PADDING_X: f32 = 24.0;
    pub const EDITOR_BAND_PADDING_Y: f32 = 14.0;
    pub const EDITOR_COLUMN_PADDING: f32 = 24.0;
    /// The two columns of the body (the fields; the colours and the preview) stack, the
    /// fields first, when the dialog is narrower than this. The dialog is as wide as
    /// `ModalSize::Large` makes it, so this is the window width of about 910 px.
    pub const EDITOR_STACK_BELOW: f32 = 820.0;
    /// The side of the icons of the footer's buttons.
    pub const EDITOR_BUTTON_ICON: f32 = 16.0;
    /// The live preview: two boxes side by side, each on the surface of one mode.
    pub const PREVIEW_PADDING: f32 = 12.0;
    pub const PREVIEW_RADIUS: f32 = 12.0;
    pub const PREVIEW_GAP: f32 = 8.0;
    /// The chips of the icon's preview (the sizes of the places a chip is drawn).
    pub const ICON_PREVIEW_GAP: f32 = 12.0;

    /// The columns of a card's inner width the category tiles lie in: two while each is at
    /// least [`CATEGORY_TILE_MIN_WIDTH`] wide, else one.
    pub fn category_columns(card_inner_width: f32) -> usize {
        if card_inner_width >= 2.0 * CATEGORY_TILE_MIN_WIDTH + CATEGORY_TILE_GAP {
            2
        } else {
            1
        }
    }

    /// The inner width of a card of the settings page in a window `viewport_width` wide:
    /// the sections' column less the card's padding and edges.
    pub fn card_inner_width(viewport_width: f32) -> f32 {
        let columns = super::columns(viewport_width);
        viewport_width
            - columns.sections_left
            - columns.sections_right
            - 2.0 * (super::card::PADDING + super::card::BORDER)
    }

    /// Whether the body of the edit modal, in a dialog `dialog_width` wide, stacks its two
    /// columns.
    pub fn editor_stacked(dialog_width: f32) -> bool {
        dialog_width < EDITOR_STACK_BELOW
    }

    /// The height of the edit modal in a viewport `viewport_height` high.
    pub fn editor_height(viewport_height: f32) -> f32 {
        (viewport_height * EDITOR_HEIGHT_SHARE).min(EDITOR_MAX_HEIGHT)
    }
}

#[cfg(test)]
mod tests {
    use super::{appearance, columns, dialog, nav, resolver, tags, Columns};
    use crate::theme::TYPOGRAPHY;

    /// A dialog's heading is the dialog title of design v2.
    #[test]
    fn a_dialog_heading_is_the_dialog_title() {
        let title = crate::controls::dialog_visuals(&crate::theme::DARK);
        assert_eq!(dialog::HEADING_SIZE, title.title_size);
        assert_eq!(dialog::HEADING_LINE_HEIGHT, title.title_line_height);
        assert_eq!(
            (dialog::HEADING_SIZE, dialog::HEADING_LINE_HEIGHT),
            (
                TYPOGRAPHY.heading_section.size,
                TYPOGRAPHY.heading_section.line_height_px()
            )
        );
    }

    /// The disabled rename field: 12 px text at 40 % of `on_surface` under the frame's
    /// 0.55 (`input:disabled`).
    #[test]
    fn the_rename_field_dims_its_text_and_frame_once() {
        assert_eq!(resolver::INPUT_FONT_SIZE, TYPOGRAPHY.label_md.size);
        assert_eq!(resolver::INPUT_DISABLED_OPACITY, 0.55);
        let text = f32::from(crate::text::FRAMED_DISABLED_TEXT_PERCENT) / 100.0;
        assert!((text * resolver::INPUT_DISABLED_OPACITY - 0.22).abs() < 1e-6);
    }

    /// The `primary` tint of the current link, the folder tile and the chosen language
    /// (`settings.html`: `bg-light-primary/10 dark:bg-dark-primary/15`): a faint wash
    /// in each mode, a little stronger in the dark one.
    #[test]
    fn the_primary_tint_is_ten_percent_light_and_fifteen_dark() {
        use crate::theme::ThemeName;
        assert_eq!(
            (
                super::tint_percent(ThemeName::Light),
                super::tint_percent(ThemeName::Dark)
            ),
            (10, 15)
        );
    }

    /// The page is centred and at most 1152 px wide; narrower, its columns keep the
    /// page padding from the window's edges.
    #[test]
    fn the_columns_are_centred_in_a_wide_window_and_padded_in_a_narrow_one() {
        assert_eq!(
            columns(1000.0),
            Columns {
                nav_left: 24.0,
                sections_left: 288.0,
                sections_right: 24.0,
            }
        );
        assert_eq!(columns(1152.0), columns(1000.0));
        // 1440: (1440 - 1152) / 2 = 144 beside the page.
        assert_eq!(
            columns(1440.0),
            Columns {
                nav_left: 168.0,
                sections_left: 432.0,
                sections_right: 168.0,
            }
        );
    }

    /// The category tiles lie in two columns while the card is wide enough for two of
    /// [`tags::CATEGORY_TILE_MIN_WIDTH`], and in one below; the card's width follows the
    /// window's through the page's columns.
    #[test]
    fn the_category_tiles_take_two_columns_in_a_wide_card_and_one_in_a_narrow_one() {
        let two = 2.0 * tags::CATEGORY_TILE_MIN_WIDTH + tags::CATEGORY_TILE_GAP;
        assert_eq!(tags::category_columns(two), 2);
        assert_eq!(tags::category_columns(two - 1.0), 1);
        // 1280: the page is 1152 wide; the sections 840 less the card's 50.
        assert_eq!(tags::card_inner_width(1280.0), 790.0);
        assert_eq!(tags::category_columns(tags::card_inner_width(1280.0)), 2);
        assert_eq!(tags::category_columns(tags::card_inner_width(900.0)), 1);
    }

    /// The edit modal's columns stack below 820 px of dialog: the Large dialog is that
    /// narrow in a window under about 910 px, and not in the one of the tests (1280).
    #[test]
    fn the_edit_modal_stacks_its_columns_in_a_narrow_dialog() {
        use crate::overlay::ModalSize;
        assert!(tags::editor_stacked(819.0));
        assert!(!tags::editor_stacked(820.0));
        assert!(tags::editor_stacked(ModalSize::Large.width(900.0)));
        assert!(!tags::editor_stacked(ModalSize::Large.width(930.0)));
        assert!(!tags::editor_stacked(ModalSize::Large.width(1280.0)));
    }

    /// A link is its label's line between the paddings, and the label is `label-lg`.
    #[test]
    fn a_navigation_link_is_as_high_as_its_label_line_and_paddings() {
        assert_eq!(nav::LINK_TEXT.line_height_px(), 20.0);
        assert_eq!(nav::LINK_HEIGHT, 40.0);
        assert!(nav::ICON_SIZE <= nav::LINK_TEXT.line_height_px());
    }

    /// The chosen card's 2 px edge takes 1 px of the padding, so a card's content does
    /// not move when it is chosen.
    #[test]
    fn a_chosen_card_keeps_its_content_in_place() {
        let (border, padding) = appearance::card_edge(false);
        let (checked_border, checked_padding) = appearance::card_edge(true);
        assert_eq!((border, checked_border), (1.0, 2.0));
        assert_eq!(border + padding, checked_border + checked_padding);
        assert_eq!(checked_padding, appearance::CARD_PADDING);
    }
}
