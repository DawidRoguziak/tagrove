//! What the shell shows around the views: the gallery header, the settings page header
//! and the gallery's empty state. Texts come from the shared locale files; the gallery's
//! measures are those of design v2 (`docs/design/mockups/gallery-*.html`, plan
//! new-design-v2, D11 and D12), the settings header's still the CSS pixels of the
//! Tauri interface (E7 of that plan moves it).
//!
//! The header has slots that later epics fill: the search field and its toolbar
//! (media kind, favourites, tag list; E12, E13). The shell draws the identity, the
//! settings button, the window controls, the bulk-actions toggle and the tile-size
//! slider.

use crate::runtime::AppRuntime;

/// The product name next to the logo. It is a brand, not a translated text: the Tauri
/// header writes it literally as well.
pub const PRODUCT_NAME: &str = "Tagrove";

/// The floating header (ADR 0070): an island over the top of the view, inset from
/// the window's sides and top, with rounded corners, a border and a shadow. What
/// lies under it scrolls under it. Design v2 (D11): at most [`island::MAX_WIDTH`] wide
/// and centred; a narrower window keeps it inside the tiles' columns.
pub mod island {
    /// The distance from the top of the view.
    pub const TOP: f32 = 10.0;
    /// The gallery's island lies at least this far inside the tiles' columns on both
    /// sides, so that its edges do not run along the edges of the tiles.
    pub const TILE_INSET: f32 = 24.0;
    /// The gallery's island is never wider than this: half again the mockup's
    /// `max-w-5xl` (1024), so that the rows keep room between their groups in a wide
    /// window; a wider window centres it. The controls keep their sizes: the extra
    /// width is space between them.
    pub const MAX_WIDTH: f32 = 1536.0;
    /// `rounded-lg`.
    pub const RADIUS: f32 = 16.0;
    /// The width of the island's border, on each side.
    pub const BORDER: f32 = 1.0;
    /// `px-4 py-2` of the gallery's island.
    pub const PADDING_X: f32 = 16.0;
    pub const PADDING_Y: f32 = 8.0;
    /// `gap-1` between the rows, and again between the line and the tools row
    /// (`pt-1 border-t`).
    pub const ROW_GAP: f32 = 4.0;
    /// The line between the rows, across the island's content box.
    pub const DIVIDER: f32 = 1.0;
    /// The height of the gallery's island before it was measured: both rows at
    /// their minimum height, the gaps, the line, the padding and the borders.
    pub const ESTIMATED_HEIGHT: f32 = 2.0 * BORDER
        + 2.0 * PADDING_Y
        + super::search_row::MIN_HEIGHT
        + 2.0 * ROW_GAP
        + DIVIDER
        + super::tools_row::MIN_HEIGHT;
    /// The pill shape of the controls inside the island.
    pub const PILL_RADIUS: f32 = 999.0;

    /// The left edge and the width of the gallery's island over a tile area that starts
    /// `tiles_left` from the view's left edge and is `tiles_width` wide.
    pub fn span(tiles_left: f32, tiles_width: f32) -> (f32, f32) {
        let room = (tiles_width - 2.0 * TILE_INSET).max(0.0);
        let width = room.min(MAX_WIDTH);
        (tiles_left + TILE_INSET + (room - width) / 2.0, width)
    }
}

/// The first row of the island: identity, the search capsule and the cluster of the
/// settings button and the window buttons.
pub mod search_row {
    /// The search capsule's height: its 28 px Search button, `py-1` and the border.
    pub const MIN_HEIGHT: f32 = 38.0;
    /// `gap-4` between the identity, the search capsule and the cluster.
    pub const COLUMN_GAP: f32 = 16.0;
    /// The capsule is at most twice the mockup's `max-w-xl` (576) wide: in a wide
    /// window it fills the room between the identity and the cluster up to 1152 px.
    pub const SEARCH_MAX_WIDTH: f32 = 1152.0;
    /// The cluster: `p-0.5 gap-1 rounded-full border`, round 28 px buttons.
    pub const CLUSTER_PADDING: f32 = 2.0;
    pub const CLUSTER_GAP: f32 = 4.0;
    pub const SETTINGS_SIZE: f32 = 28.0;
    /// The icons of the cluster's buttons.
    pub const ICON_SIZE: f32 = 16.0;
}

/// The logo and the product name.
pub mod identity {
    pub const LOGO_SIZE: f32 = 28.0;
    /// `gap-2`.
    pub const GAP: f32 = 8.0;
    /// `card-title` in the interface family (`Inter`).
    pub const FONT_SIZE: f32 = crate::theme::TYPOGRAPHY.card_title.size;
    pub const FONT_WEIGHT: f32 = 600.0;
}

/// The second row of the island: media kind, tag list, favourites, count, bulk
/// actions and tile size, in groups between thin dividers.
pub mod tools_row {
    /// The segmented control's height; the row's pills are as high.
    pub const MIN_HEIGHT: f32 = 26.0;
    /// The pills of the row (tag list, favourites, bulk actions).
    pub const PILL_HEIGHT: f32 = 26.0;
    /// `px-2` of the tag list and favourites pills, `px-3` of bulk actions.
    pub const QUIET_PILL_PADDING_X: f32 = 8.0;
    pub const PILL_PADDING_X: f32 = 12.0;
    /// The icon of a pill and its gap to the label (`gap-1`, `gap-1.5`).
    pub const PILL_ICON_SIZE: f32 = 16.0;
    pub const QUIET_PILL_GAP: f32 = 4.0;
    pub const PILL_GAP: f32 = 6.0;
    /// `gap-3` between the groups, `gap-1` inside the tag list and favourites group.
    pub const GAP: f32 = 12.0;
    pub const GROUP_GAP: f32 = 4.0;
    /// The vertical divider between groups: `h-3.5 w-px`.
    pub const DIVIDER_HEIGHT: f32 = 14.0;
    pub const DIVIDER_WIDTH: f32 = 1.0;
    /// The tile-size group: `gap-1.5`, the grid icon, the label and a 96 px slider.
    pub const TILE_SIZE_GAP: f32 = 6.0;
    pub const TILE_SIZE_ICON_SIZE: f32 = 16.0;
    pub const SLIDER_WIDTH: f32 = 96.0;
    pub const SLIDER_PADDING_Y: f32 = 4.0;
}

/// The text of the bulk-actions toggle and its accessible name, which says what a
/// click does (`TileSizeSlider.tsx`).
pub fn bulk_toggle_keys(selection_mode: bool) -> (&'static str, &'static str) {
    (
        "controls.bulkActions",
        if selection_mode {
            "controls.disableBulkActions"
        } else {
            "controls.enableBulkActions"
        },
    )
}

/// The settings page header: a floating island like the gallery's (ADR 0070).
pub mod settings_header {
    use crate::theme::{TextStep, TYPOGRAPHY};

    /// `mt-4`: from the top of the view. The strip above the header moves the window.
    pub const TOP: f32 = 16.0;
    /// `w-[calc(100%-48px)] max-w-6xl mx-auto`: 24 px from the window's sides, at
    /// most as wide as the page below it, centred.
    pub const SIDE: f32 = 24.0;
    pub const MAX_WIDTH: f32 = 1152.0;
    /// `rounded-lg border px-6 py-4`.
    pub const RADIUS: f32 = 16.0;
    pub const BORDER: f32 = 1.0;
    pub const PADDING_X: f32 = 24.0;
    pub const PADDING_Y: f32 = 16.0;
    /// `gap-4` between Back, the logo, the heading and the window buttons.
    pub const GAP: f32 = 16.0;
    pub const LOGO_SIZE: f32 = 28.0;
    /// The heading (`headline-lg` in the display family) over the description
    /// (`body-sm` in `on_surface_variant`).
    pub const HEADING: TextStep = TYPOGRAPHY.page_title;
    pub const DESCRIPTION: TextStep = TYPOGRAPHY.body_sm;
    /// Back: a pill with a 16 px arrow, `gap-1`.
    pub const BACK_ICON_SIZE: f32 = 16.0;
    pub const BACK_GAP: f32 = 4.0;
    /// The window buttons: round 28 px buttons in one pill (`p-0.5 gap-1 border`), as
    /// in the gallery's island.
    pub const CLUSTER_PADDING: f32 = 2.0;
    pub const CLUSTER_GAP: f32 = 4.0;
    /// The content's height: the heading's line over the description's (26 + 17), the
    /// tallest of the row.
    pub const CONTENT_HEIGHT: f32 = 43.0;
    /// The header's height, borders included.
    pub const HEIGHT: f32 = 2.0 * BORDER + 2.0 * PADDING_Y + CONTENT_HEIGHT;
    /// The page below the header (`py-6`).
    pub const BODY_PADDING_TOP: f32 = 24.0;
    /// Where the first section and the navigation start, from the top of the view.
    pub const BODY_TOP: f32 = TOP + HEIGHT + BODY_PADDING_TOP;
}

/// The gallery's empty state, centred below the island.
pub mod empty_state {
    /// The height the state is centred in is the window's minus this.
    pub const VIEWPORT_INSET: f32 = 180.0;
    pub const MAX_WIDTH: f32 = 540.0;
    pub const PADDING: f32 = 28.0;
    pub const GAP: f32 = 12.0;
    /// The icon tile: 64 px with a 32 px icon, `primary` at 10 % with a ring of
    /// `primary` at 15 %.
    pub const ICON_TILE_SIZE: f32 = 64.0;
    pub const ICON_TILE_MARGIN_BOTTOM: f32 = 4.0;
    pub const ICON_SIZE: f32 = 32.0;
    pub const ICON_TILE_FILL_PERCENT: u8 = 10;
    pub const ICON_TILE_RING_PERCENT: u8 = 15;
    /// The ring lies outside the tile and takes no room; its radius is the tile's
    /// (`RADII.lg`) plus its width.
    pub const ICON_TILE_RING_WIDTH: f32 = 1.0;
    /// `headline-lg` in the display family.
    pub const TITLE: crate::theme::TextStep = crate::theme::TYPOGRAPHY.page_title;
    /// `body-md`, at most 420 px wide.
    pub const DESCRIPTION_MAX_WIDTH: f32 = 420.0;
    pub const DESCRIPTION: crate::theme::TextStep = crate::theme::TYPOGRAPHY.body_md;
}

/// What the gallery shows when it has nothing to list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyState {
    /// No scan root yet: "Add first folder" opens the scan settings.
    NoFolders,
    /// Roots exist and the result is empty.
    NoResults,
}

impl EmptyState {
    pub fn title_key(self) -> &'static str {
        match self {
            Self::NoFolders => "gallery.noFoldersTitle",
            Self::NoResults => "gallery.noResultsTitle",
        }
    }

    pub fn description_key(self) -> &'static str {
        match self {
            Self::NoFolders => "gallery.noFoldersDescription",
            Self::NoResults => "gallery.noResultsDescription",
        }
    }

    /// The action button's text, for the state that has one.
    pub fn action_key(self) -> Option<&'static str> {
        match self {
            Self::NoFolders => Some("gallery.addFirstFolder"),
            Self::NoResults => None,
        }
    }

    /// The icon of the tile: a folder without roots, the magnifier otherwise.
    pub fn icon(self) -> crate::icons::IconName {
        match self {
            Self::NoFolders => crate::icons::IconName::Folder,
            Self::NoResults => crate::icons::IconName::Search,
        }
    }
}

/// The empty state the gallery shows, or `None` when it has assets to list (the grid
/// of epic E09). Like the Solid gallery it decides from the result's `total` and the
/// scan roots known so far.
pub fn empty_state(runtime: &AppRuntime) -> Option<EmptyState> {
    if runtime.query().total() > 0 {
        return None;
    }
    Some(if runtime.has_scan_roots() {
        EmptyState::NoResults
    } else {
        EmptyState::NoFolders
    })
}

#[cfg(test)]
mod tests {
    use super::{empty_state, EmptyState};
    use crate::{
        i18n::{I18n, Language, Params},
        icons::IconName,
        library::QueryInput,
        model::Model,
        runtime::{AppRuntime, RuntimeConfig, RuntimeEffect, RuntimeInput},
        theme::ThemeName,
    };
    use media_tagger_core::models::{ScanRoot, StartAssetQueryResult};

    /// The settings header's content is its heading over its description, and the
    /// page starts below it.
    #[test]
    fn the_settings_header_holds_its_heading_and_description() {
        use super::settings_header as header;
        assert_eq!(
            header::CONTENT_HEIGHT,
            header::HEADING.line_height_px() + header::DESCRIPTION.line_height_px()
        );
        assert_eq!(header::HEIGHT, 77.0);
        assert_eq!(header::BODY_TOP, 117.0);
    }

    fn runtime() -> AppRuntime {
        AppRuntime::new(RuntimeConfig {
            theme: ThemeName::Dark,
            palette: Default::default(),
            language: Language::En,
            motion: Default::default(),
        })
    }

    /// The icon tile keeps the measures of the empty state on the v3.1 radius scale.
    #[test]
    fn the_icon_tile_of_the_empty_state_keeps_its_measures() {
        use super::empty_state as layout;
        assert_eq!(crate::theme::RADII.lg, 12.0);
        assert_eq!((layout::TITLE.size, layout::DESCRIPTION.size), (20.0, 13.0));
        assert_eq!(
            (
                layout::ICON_TILE_SIZE,
                layout::ICON_TILE_MARGIN_BOTTOM,
                layout::ICON_SIZE,
                layout::ICON_TILE_FILL_PERCENT,
                layout::ICON_TILE_RING_PERCENT,
                layout::ICON_TILE_RING_WIDTH,
            ),
            (64.0, 4.0, 32.0, 10, 15, 1.0)
        );
    }

    /// D11, widened by half: at most 1536 px wide and centred over the tiles; a
    /// narrower tile area keeps the island 24 px inside its columns (ADR 0070).
    #[test]
    fn the_island_is_capped_at_1536_and_centred_or_inset_in_a_narrow_window() {
        use super::island::{span, ESTIMATED_HEIGHT, MAX_WIDTH, TILE_INSET};
        assert_eq!(MAX_WIDTH, 1.5 * 1024.0);
        // A 2048 px window: 2000 px of tiles from x = 24, the island centred.
        assert_eq!(
            span(24.0, 2000.0),
            (24.0 + (2000.0 - 1536.0) / 2.0, MAX_WIDTH)
        );
        assert_eq!(span(24.0, 2000.0).0, 256.0);
        // A 1440 px window: 1392 px of tiles, the island 24 px inside them.
        assert_eq!(span(24.0, 1392.0), (48.0, 1344.0));
        // The 1000 px minimum: 952 px of tiles, the island 24 px inside them.
        assert_eq!(
            span(24.0, 952.0),
            (24.0 + TILE_INSET, 952.0 - 2.0 * TILE_INSET)
        );
        // Exactly at the cap.
        assert_eq!(span(0.0, 1584.0), (24.0, 1536.0));
        assert_eq!(span(0.0, 10.0), (24.0, 0.0));
        // Border, padding, the 38 px search row, gap, line, gap, the 26 px tools row.
        assert_eq!(ESTIMATED_HEIGHT, 2.0 + 16.0 + 38.0 + 4.0 + 1.0 + 4.0 + 26.0);
    }

    #[test]
    fn the_empty_state_depends_on_roots_and_total() {
        let mut runtime = runtime();
        assert_eq!(empty_state(&runtime), Some(EmptyState::NoFolders));
        assert_eq!(EmptyState::NoFolders.icon(), IconName::Folder);
        assert_eq!(
            EmptyState::NoFolders.action_key(),
            Some("gallery.addFirstFolder")
        );

        let effects = runtime.handle(RuntimeInput::RefreshScanRoots);
        let token = match &effects[..] {
            [RuntimeEffect::ListScanRoots(token)] => *token,
            other => panic!("unexpected effects {other:?}"),
        };
        runtime.handle(RuntimeInput::ScanRootsLoaded {
            token,
            result: Ok(vec![ScanRoot {
                path: "/media".into(),
                auto_scan_on_startup: false,
            }]),
        });
        assert_eq!(empty_state(&runtime), Some(EmptyState::NoResults));
        assert_eq!(EmptyState::NoResults.action_key(), None);

        let effects = runtime.handle(RuntimeInput::RefreshLibrary);
        let generation = match &effects[..] {
            // The refresh also reads the known tags.
            [RuntimeEffect::Query(crate::library::QueryEffect::Start(request)), RuntimeEffect::Library(_)] => {
                request.generation
            }
            other => panic!("unexpected effects {other:?}"),
        };
        runtime.handle(RuntimeInput::Query(QueryInput::Started {
            generation,
            result: Ok(StartAssetQueryResult::Ready {
                session_id: 1,
                revision: 1,
                total: 3,
                offset: 0,
                items: Vec::new(),
            }),
        }));
        assert_eq!(empty_state(&runtime), None);
    }

    #[test]
    fn the_bulk_toggle_says_what_a_click_does() {
        use super::bulk_toggle_keys;
        assert_eq!(
            bulk_toggle_keys(true),
            ("controls.bulkActions", "controls.disableBulkActions")
        );
        assert_eq!(
            bulk_toggle_keys(false),
            ("controls.bulkActions", "controls.enableBulkActions")
        );
        let english = I18n::new(Language::En);
        for selection_mode in [true, false] {
            let (text, name) = bulk_toggle_keys(selection_mode);
            for key in [text, name] {
                assert!(english.resolve(key, &Params::new()).is_some(), "{key}");
            }
        }
    }

    #[test]
    fn every_shell_text_exists_in_english() {
        let english = I18n::new(Language::En);
        for key in [
            "topBar.openSettings",
            "controls.tileSize",
            "common.back",
            "settings.page.heading",
            "settings.page.description",
            "window.controls",
            "window.minimize",
            "window.maximize",
            "window.restore",
            "window.close",
        ]
        .into_iter()
        .chain(
            [EmptyState::NoFolders, EmptyState::NoResults]
                .iter()
                .flat_map(|state| {
                    [
                        Some(state.title_key()),
                        Some(state.description_key()),
                        state.action_key(),
                    ]
                    .into_iter()
                    .flatten()
                }),
        ) {
            assert!(english.resolve(key, &Params::new()).is_some(), "{key}");
        }
    }
}
