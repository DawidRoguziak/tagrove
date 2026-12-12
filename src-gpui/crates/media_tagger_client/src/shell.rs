//! What the shell shows around the views: the docked 2-row gallery header, the settings
//! page header and the gallery's empty state. Texts come from the shared locale files;
//! the gallery's measures follow Design System v3.1 — Precision Studio
//! (`docs/design-v3/layouts.md` §1, ADR 0086).

use crate::runtime::AppRuntime;

/// The product name next to the logo. It is a brand, not a translated text.
pub const PRODUCT_NAME: &str = "Tagrove";

/// The docked edge-to-edge 2-row gallery header (Design v3.1, ADR 0086):
/// Row 1 (`44px`, `bg_surface`, bottom `border_subtle`) + Row 2 (`36px`, `bg_sidebar`,
/// bottom `border_subtle`) = `80px` total height in normal flex flow above the grid.
pub mod gallery_header {
    /// Row 1 height (`44px`), including its 1 px bottom border.
    pub const ROW1_HEIGHT: f32 = 44.0;
    /// Row 2 height (`36px`), including its 1 px bottom border.
    pub const ROW2_HEIGHT: f32 = 36.0;
    /// Total height of the docked 2-row header (`80px`).
    pub const TOTAL_HEIGHT: f32 = ROW1_HEIGHT + ROW2_HEIGHT;
    /// Horizontal padding of both header rows (`12px`).
    pub const PADDING_X: f32 = 12.0;
    /// Hairline border width (`1px`).
    pub const BORDER: f32 = 1.0;
}

/// Row 1 of the docked gallery header: brand identity, centered search bar + submit,
/// and Settings separated from the window controls by a vertical divider.
pub mod search_row {
    /// Row 1 height (`44px`).
    pub const MIN_HEIGHT: f32 = super::gallery_header::ROW1_HEIGHT;
    /// Horizontal gap between the left, center, and right zones (`12px`).
    pub const COLUMN_GAP: f32 = 12.0;
    /// Centered search track width bounds (`320–560px`).
    pub const SEARCH_MIN_WIDTH: f32 = 320.0;
    pub const SEARCH_MAX_WIDTH: f32 = 560.0;
    /// Settings ghost icon button (`28×28`, `RADII.sm`, `15px` icon).
    pub const SETTINGS_SIZE: f32 = 28.0;
    pub const ICON_SIZE: f32 = 15.0;
}

/// The logo and the product name in Row 1 (`20px` palette logo + `Tagrove` `14px/600`).
pub mod identity {
    pub const LOGO_SIZE: f32 = 20.0;
    /// `gap-2`.
    pub const GAP: f32 = 8.0;
    /// `card-title` (`14px / 600`) in the interface family (`Inter`).
    pub const FONT_SIZE: f32 = crate::theme::TYPOGRAPHY.card_title.size;
    pub const FONT_WEIGHT: f32 = 600.0;
}

/// Row 2 of the docked gallery header (`36px`, `bg_sidebar`): media kind segmented
/// control, Tag list, Favorites only on the left; item count, Bulk actions, and Tile
/// size slider on the right.
pub mod tools_row {
    /// Row 2 height (`36px`).
    pub const HEIGHT: f32 = super::gallery_header::ROW2_HEIGHT;
    /// Interactive control height inside Row 2 (`26px`).
    pub const MIN_HEIGHT: f32 = 26.0;
    pub const PILL_HEIGHT: f32 = 26.0;
    /// Horizontal padding of Row 2 ghost buttons (`8px`).
    pub const QUIET_PILL_PADDING_X: f32 = 8.0;
    pub const PILL_PADDING_X: f32 = 8.0;
    /// Icon side and label gap of Row 2 ghost buttons (`14px` icon, `5px` gap).
    pub const PILL_ICON_SIZE: f32 = 14.0;
    pub const QUIET_PILL_GAP: f32 = 5.0;
    pub const PILL_GAP: f32 = 5.0;
    /// Gaps between tool groups (`8px`) and within a group (`4px`).
    pub const GAP: f32 = 8.0;
    pub const GROUP_GAP: f32 = 4.0;
    /// Vertical divider between tool groups (`1px × 14px`).
    pub const DIVIDER_HEIGHT: f32 = 14.0;
    pub const DIVIDER_WIDTH: f32 = 1.0;
    /// Tile-size group: `6px` gap, `14px` grid icon, and `88px` filled slider.
    pub const TILE_SIZE_GAP: f32 = 6.0;
    pub const TILE_SIZE_ICON_SIZE: f32 = 14.0;
    pub const SLIDER_WIDTH: f32 = 88.0;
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

    /// The action button's text: `Add first folder` for `NoFolders`, `Clear filters` for `NoResults`.
    pub fn action_key(self) -> Option<&'static str> {
        match self {
            Self::NoFolders => Some("gallery.addFirstFolder"),
            Self::NoResults => Some("gallery.clearFilters"),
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

    /// The docked 2-row gallery header measures (Design v3.1, ADR 0086).
    #[test]
    fn the_docked_gallery_header_keeps_v3_measures() {
        use super::{gallery_header, identity, search_row, tools_row};
        assert_eq!(gallery_header::ROW1_HEIGHT, 44.0);
        assert_eq!(gallery_header::ROW2_HEIGHT, 36.0);
        assert_eq!(gallery_header::TOTAL_HEIGHT, 80.0);
        assert_eq!(gallery_header::PADDING_X, 12.0);
        assert_eq!(identity::LOGO_SIZE, 20.0);
        assert_eq!(identity::FONT_SIZE, 14.0);
        assert_eq!(
            (search_row::SEARCH_MIN_WIDTH, search_row::SEARCH_MAX_WIDTH),
            (320.0, 560.0)
        );
        assert_eq!(tools_row::SLIDER_WIDTH, 88.0);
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
        assert_eq!(
            EmptyState::NoResults.action_key(),
            Some("gallery.clearFilters")
        );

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
