//! What the shell shows around the views: the gallery header (`AppGalleryView.tsx`), the
//! settings page header (`AppSettingsView.tsx`) and the gallery's empty state
//! (`GalleryEmptyState.tsx`). Texts come from the shared locale files; measures are
//! the CSS pixels of `src/styles.css` and the Tailwind classes of those components.
//!
//! The header has slots that later epics fill: the search field and its toolbar
//! (media kind, favourites, tag list; E12, E13). The shell draws the identity, the
//! settings button, the window controls, the item count, the bulk-actions toggle and
//! the tile-size slider.

use crate::{
    i18n::{I18n, Params},
    runtime::AppRuntime,
};

/// The product name next to the logo. It is a brand, not a translated text: the Tauri
/// header writes it literally as well.
pub const PRODUCT_NAME: &str = "Tagrove";

/// The floating header (ADR 0070): an island over the top of the view, inset from
/// the window's sides and top, with rounded corners, a border and a shadow. What
/// lies under it scrolls under it.
pub mod island {
    /// The distance from the top of the view.
    pub const TOP: f32 = 10.0;
    /// The distance from the left and the right side of the settings page.
    pub const SIDE: f32 = 20.0;
    /// The gallery's island lies this far inside the tiles' columns on both sides,
    /// so that its edges do not run along the edges of the tiles.
    pub const TILE_INSET: f32 = 24.0;
    pub const RADIUS: f32 = 14.0;
    /// The width of the island's border, on each side.
    pub const BORDER: f32 = 1.0;
    /// The height of the gallery's island before it was measured: both rows at
    /// their minimum height, the line between them and the top and bottom borders.
    pub const ESTIMATED_HEIGHT: f32 =
        super::search_row::MIN_HEIGHT + super::tools_row::MIN_HEIGHT + 1.0 + 2.0 * BORDER;
    /// The line between the rows stops this far from the island's sides.
    pub const DIVIDER_INSET: f32 = 12.0;
    /// The pill shape of the controls inside the island.
    pub const PILL_RADIUS: f32 = 999.0;
}

/// The first row of the island: identity, search, settings and window buttons.
pub mod search_row {
    pub const MIN_HEIGHT: f32 = 44.0;
    pub const PADDING_Y: f32 = 4.0;
    pub const PADDING_X: f32 = 12.0;
    /// Between the identity (as wide as the logo and the name), the search field and
    /// the buttons: the same gap on both sides of the field.
    pub const COLUMN_GAP: f32 = 16.0;
    /// The settings button and the window controls.
    pub const ACTIONS_GAP: f32 = 8.0;
    /// The settings button: a round 32 px icon button.
    pub const SETTINGS_SIZE: f32 = 32.0;
}

/// `.workspace-identity`: logo and name.
pub mod identity {
    pub const LOGO_SIZE: f32 = 28.0;
    pub const GAP: f32 = 8.0;
    pub const FONT_SIZE: f32 = 16.0;
    pub const FONT_WEIGHT: f32 = 600.0;
    /// `letter-spacing: -0.02em` at 18 px.
    pub const LETTER_SPACING: f32 = -0.36;
}

/// The second row of the island: media kind, favourites, tag list, count, bulk
/// actions and tile size.
pub mod tools_row {
    pub const MIN_HEIGHT: f32 = 36.0;
    pub const PADDING_Y: f32 = 2.0;
    pub const PADDING_X: f32 = 12.0;
    pub const GAP: f32 = 8.0;
    /// `.workspace-sizing`: bulk toggle and tile size, pushed to the right.
    pub const SIZING_GAP: f32 = 16.0;
    /// The tile-size group: `gap-3 border-l pl-4`, slider `w-28 py-3`.
    pub const TILE_SIZE_GAP: f32 = 12.0;
    pub const TILE_SIZE_PADDING_LEFT: f32 = 16.0;
    pub const SLIDER_WIDTH: f32 = 112.0;
    pub const SLIDER_PADDING_Y: f32 = 8.0;
    /// The bulk-actions toggle: `gap-2` between its icon and its label. The icon is
    /// 20 px: the `h-4 w-4` the toggle gives `UiIcon` loses to the icon's own
    /// `h-5 w-5`, which comes later in the stylesheet.
    pub const BULK_TOGGLE_GAP: f32 = 8.0;
    pub const BULK_TOGGLE_ICON_SIZE: f32 = 20.0;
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

/// `.workspace-count`: the item count chip.
pub mod count_chip {
    pub const GAP: f32 = 8.0;
    pub const PADDING_Y: f32 = 2.0;
    pub const PADDING_X: f32 = 10.0;
    /// A pill, like the other controls of the island.
    pub const RADIUS: f32 = super::island::PILL_RADIUS;
    pub const FONT_SIZE: f32 = 12.0;
    pub const DOT_SIZE: f32 = 6.0;
}

/// The settings page header: a floating island like the gallery's (ADR 0070).
pub mod settings_header {
    pub const PADDING_Y: f32 = 8.0;
    pub const PADDING_X: f32 = 12.0;
    pub const GAP: f32 = 16.0;
    pub const LOGO_SIZE: f32 = 28.0;
    /// The heading block: `border-l pl-4`.
    pub const HEADING_PADDING_LEFT: f32 = 16.0;
    /// `text-2xl leading-tight`.
    pub const HEADING_SIZE: f32 = 24.0;
    pub const HEADING_LINE_HEIGHT: f32 = 1.25;
    /// `mt-0.5 text-xs`.
    pub const DESCRIPTION_MARGIN_TOP: f32 = 2.0;
    /// The back button's arrow. Its `h-4 w-4` loses to the `h-5 w-5` of `UiIcon`
    /// itself, which the generated stylesheet lists later, so the arrow is 20 px.
    pub const BACK_ICON_SIZE: f32 = 20.0;
    /// `gap-2` on the back button, in place of the button's own 6 px.
    pub const BACK_GAP: f32 = 8.0;
    /// The page below the header (`pt-5`).
    pub const BODY_PADDING_TOP: f32 = 20.0;
}

/// The gallery section around the grid and the empty state, below the island.
pub const GALLERY_PADDING_TOP: f32 = 20.0;

/// `GalleryEmptyState`.
pub mod empty_state {
    /// `min-h-[calc(100dvh-180px)]`: the height the state is centred in is the window's
    /// minus this.
    pub const VIEWPORT_INSET: f32 = 180.0;
    pub const MAX_WIDTH: f32 = 540.0;
    pub const PADDING: f32 = 28.0;
    pub const GAP: f32 = 12.0;
    /// The icon tile: `mb-1 h-16 w-16` with a 32 px icon, `bg-primary/10 ring-primary/15`.
    pub const ICON_TILE_SIZE: f32 = 64.0;
    pub const ICON_TILE_MARGIN_BOTTOM: f32 = 4.0;
    pub const ICON_SIZE: f32 = 32.0;
    pub const ICON_TILE_FILL_PERCENT: u8 = 10;
    pub const ICON_TILE_RING_PERCENT: u8 = 15;
    /// `ring-1` is a box shadow: it lies outside the 64 px tile and takes no room. The
    /// corners of a spread shadow are the element's radius plus the spread, so the ring
    /// around the `rounded-[var(--radius-control)]` tile has a radius of 6 + 1 px.
    pub const ICON_TILE_RING_WIDTH: f32 = 1.0;
    /// `text-2xl leading-tight`.
    pub const TITLE_SIZE: f32 = 24.0;
    pub const TITLE_LINE_HEIGHT: f32 = 1.25;
    /// `max-w-[420px] text-sm leading-[1.45]`. `src/styles.css` sets `--text-sm` to
    /// 13 px, not Tailwind's default 14 px.
    pub const DESCRIPTION_MAX_WIDTH: f32 = 420.0;
    pub const DESCRIPTION_SIZE: f32 = crate::theme::TYPOGRAPHY.sm.size;
    pub const DESCRIPTION_LINE_HEIGHT: f32 = 1.45;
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

/// `workspace.itemCount` with the count formatted for the language.
pub fn item_count(i18n: &I18n<'_>, total: usize) -> String {
    let count = i64::try_from(total).unwrap_or(i64::MAX);
    i18n.t_with(
        "workspace.itemCount",
        &Params::new()
            .with_count(count)
            .with("formattedCount", i18n.format_count(count)),
    )
}

#[cfg(test)]
mod tests {
    use super::{empty_state, item_count, EmptyState};
    use crate::{
        i18n::{I18n, Language, Params},
        icons::IconName,
        library::QueryInput,
        model::Model,
        runtime::{AppRuntime, RuntimeConfig, RuntimeEffect, RuntimeInput},
        theme::ThemeName,
    };
    use media_tagger_core::models::{ScanRoot, StartAssetQueryResult};

    fn runtime() -> AppRuntime {
        AppRuntime::new(RuntimeConfig {
            theme: ThemeName::Dark,
            palette: Default::default(),
            language: Language::En,
        })
    }

    #[test]
    fn the_count_uses_the_plural_and_the_digit_grouping_of_the_language() {
        let english = I18n::new(Language::En);
        assert_eq!(item_count(&english, 0), "0 items");
        assert_eq!(item_count(&english, 1), "1 item");
        assert_eq!(item_count(&english, 12345), "12,345 items");

        let polish = I18n::new(Language::Pl);
        assert_ne!(item_count(&polish, 2), item_count(&polish, 5));
        assert!(item_count(&polish, 5).starts_with('5'));
    }

    /// The icon tile of the Solid `GalleryEmptyState.tsx`, as it stood at the cutover (E22):
    /// `mb-1 grid h-16 w-16 place-items-center rounded-[var(--radius-control)] bg-primary/10
    /// text-primary-text ring-1 ring-primary/15`, the icon `className="h-8 w-8"` and
    /// `--radius-control: 6px;` in the stylesheet.
    #[test]
    fn the_icon_tile_of_the_empty_state_keeps_the_copied_classes() {
        use super::empty_state as layout;
        assert_eq!(crate::theme::RADII.control, 6.0);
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
