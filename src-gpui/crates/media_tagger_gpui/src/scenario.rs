//! Deterministic start states for the window driver (`cargo xtask gpui:control start --scenario`).
//!
//! `--scenario <id>` starts the application in a state of
//! `media_tagger_client::scenario`. Only the isolated E2E profile accepts it: a scenario
//! presets what the user's own preferences decide in every other profile, and the
//! harness that asks for one always runs the E2E build on a private display with
//! scratch app data. The guard runs before the display check, so a refused scenario
//! touches neither a display nor the disk.
//!
//! A scenario with media ([`Seed::Control`], [`Seed::Duplicates`], [`Seed::Timeline`],
//! [`Seed::Broken`], [`Seed::Tags`]; [`Seed::StartupRoots`] adds its two subfolders as two roots, one with the
//! startup scan on)
//! indexes the directory the harness seeded and named in
//! `MEDIATAGGER_GPUI_SCENARIO_MEDIA`: [`seed_library`] adds it as the one scan root and scans it
//! before the window opens, so the first query already lists the assets. The media
//! group of [`Seed::Timeline`] is written there as well.

use std::{
    collections::HashMap,
    ffi::OsString,
    fmt::{Display, Formatter},
    path::Path,
};

use media_tagger_client::{
    backend::{AssetQueryRequest, Backend},
    bulk::build_bulk_media_group_assignments,
    runtime::DEFAULT_TILE_SIZE,
    scenario::{
        self, Scenario, ScenarioClick, ScenarioDefinitions, ScenarioDock, ScenarioLightbox,
        ScenarioSearch, ScenarioSettings, ScenarioTagList, ScenarioTags, Seed,
        SCENARIO_MEDIA_VARIABLE, STARTUP_ROOT_MARKED, STARTUP_ROOT_UNMARKED,
    },
    theme::ThemeName,
};
use media_tagger_core::models::StartAssetQueryResult;

use crate::profile::{self, Profile};

/// What the main window shows first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartState {
    pub theme: ThemeName,
    pub screen: StartScreen,
    /// The media the library starts with.
    pub seed: Seed,
    /// The tile size of the gallery.
    pub tile_size: u32,
    /// The clicks the gallery starts with, in selection mode, once their tiles are
    /// loaded; none: selection mode stays off.
    pub selection: &'static [ScenarioClick],
    /// Tags given to tiles of the seeded library before the window opens.
    pub tags: &'static [ScenarioTags],
    /// The search header the gallery starts with.
    pub search: Option<ScenarioSearch>,
    /// The tag list, open with its choices.
    pub tag_list: Option<ScenarioTagList>,
    /// What happens in the bulk dock once the clicks are made.
    pub dock: Option<ScenarioDock>,
    /// The lightbox, open on a tile.
    pub lightbox: Option<ScenarioLightbox>,
    /// The settings page, open.
    pub settings: Option<ScenarioSettings>,
    /// Whether the first-run onboarding tutorial starts open.
    pub tutorial: bool,
}

impl Default for StartState {
    /// The application's own start: the stored theme decides, the library is what the
    /// profile holds, and tiles have their default size.
    fn default() -> Self {
        Self {
            theme: ThemeName::default(),
            screen: StartScreen::default(),
            seed: Seed::Empty,
            tile_size: DEFAULT_TILE_SIZE,
            selection: &[],
            tags: &[],
            search: None,
            tag_list: None,
            dock: None,
            lightbox: None,
            settings: None,
            tutorial: false,
        }
    }
}

/// The view of the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartScreen {
    /// The application's own start.
    #[default]
    Main,
    /// The board of every shared control in both themes (`--scenario kit`).
    Kit,
}

impl From<Scenario> for StartState {
    fn from(scenario: Scenario) -> Self {
        Self {
            theme: scenario.theme,
            screen: StartScreen::Main,
            seed: scenario.seed,
            tile_size: scenario.tile_size,
            selection: scenario.selection,
            tags: scenario.tags,
            search: scenario.search,
            tag_list: scenario.tag_list,
            dock: scenario.dock,
            lightbox: scenario.lightbox,
            settings: scenario.settings,
            tutorial: scenario.tutorial,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScenarioError {
    /// A scenario was requested on a profile other than the isolated E2E one.
    NotE2e {
        identifier: &'static str,
    },
    Unknown(String),
    /// A scenario with media was started without the seeded directory.
    MediaUnset,
    /// The seeded directory is not one, or its path is not UTF-8.
    MediaInvalid,
    /// The backend refused to index the seeded directory.
    SeedFailed(String),
}

impl Display for ScenarioError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotE2e { identifier } => write!(
                f,
                "Refusing a scenario on profile {identifier}. Scenarios start only on the \
                 isolated E2E profile {}.",
                profile::E2E.identifier
            ),
            Self::Unknown(id) => {
                let known: Vec<_> = scenario::SCENARIOS
                    .iter()
                    .map(|s| s.id)
                    .chain([scenario::KIT])
                    .collect();
                write!(f, "unknown scenario {id:?}; known: {}", known.join(", "))
            }
            Self::MediaUnset => write!(
                f,
                "this scenario needs seeded media: {SCENARIO_MEDIA_VARIABLE} is not set"
            ),
            Self::MediaInvalid => write!(
                f,
                "{SCENARIO_MEDIA_VARIABLE} does not name a directory with a UTF-8 path"
            ),
            Self::SeedFailed(reason) => {
                write!(f, "cannot index the scenario's media: {reason}")
            }
        }
    }
}

impl std::error::Error for ScenarioError {}

/// The start state of `profile`: the default one, or the one of the named scenario.
/// The profile is checked first, so a build of another profile does not even say which
/// scenarios exist.
pub fn start_state(profile: Profile, scenario: Option<&str>) -> Result<StartState, ScenarioError> {
    let Some(id) = scenario else {
        return Ok(StartState::default());
    };
    if profile != profile::E2E {
        return Err(ScenarioError::NotE2e {
            identifier: profile.identifier,
        });
    }
    if id == scenario::KIT {
        return Ok(StartState {
            screen: StartScreen::Kit,
            ..StartState::default()
        });
    }
    scenario::find(id)
        .map(StartState::from)
        .ok_or_else(|| ScenarioError::Unknown(id.to_owned()))
}

/// Gives the library the media of `seed` before the window opens. `media` is the
/// value of [`SCENARIO_MEDIA_VARIABLE`]: the directory the harness seeded. It becomes
/// the library's one scan root and is scanned. [`Seed::Empty`] touches nothing.
///
/// The tag definitions of the seed ([`Seed::definitions`]) are made next, before any tile is
/// tagged: the categories in order, then the defined tags with their categories, then the
/// links, so a tag written on a tile keeps the category it was defined with.
///
/// Then `tags` are set on their tiles: the unfiltered library is read once and each
/// entry's tile, by its index there, gets its tags. The media group of the seed ([`Seed::group`]) is written
/// from the same read, with the orders 1 to n the bulk dock gives its board.
///
/// Only a start state of the E2E profile carries a seed ([`start_state`]), and this
/// runs before the event loop exists, so the scan blocks no UI thread.
pub fn seed_library(
    seed: Seed,
    media: Option<OsString>,
    tags: &[ScenarioTags],
    backend: &dyn Backend,
) -> Result<(), ScenarioError> {
    seed_media(seed, media, backend)?;
    let failed = |reason: String| ScenarioError::SeedFailed(reason);
    if let Some(definitions) = seed.definitions() {
        seed_definitions(definitions, backend)?;
    }
    let group = seed.group();
    if tags.is_empty() && group.is_none() {
        return Ok(());
    }
    let items = match backend
        .start_asset_query(AssetQueryRequest::new("gpui-scenario-seed", 1))
        .map_err(|error| failed(error.text().to_owned()))?
    {
        StartAssetQueryResult::Ready { items, .. } => items,
        other => return Err(failed(format!("the library is not ready: {other:?}"))),
    };
    for entry in tags {
        let asset = items
            .get(entry.index)
            .ok_or_else(|| failed(format!("no tile {} to tag", entry.index)))?;
        backend
            .set_asset_tags(
                asset.id,
                entry.tags.iter().map(|tag| (*tag).to_owned()).collect(),
                None,
            )
            .map_err(|error| failed(error.text().to_owned()))?;
    }
    if let Some(group) = group {
        let ids = group
            .tiles
            .iter()
            .map(|index| {
                items
                    .get(*index)
                    .map(|asset| asset.id)
                    .ok_or_else(|| failed(format!("no tile {index} to group")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        backend
            .set_assets_media_group_bulk(
                build_bulk_media_group_assignments(&ids, true),
                Some(group.key.to_owned()),
            )
            .map_err(|error| failed(error.text().to_owned()))?;
    }
    Ok(())
}

/// Makes the categories, the defined tags and the links of a seed.
fn seed_definitions(
    definitions: ScenarioDefinitions,
    backend: &dyn Backend,
) -> Result<(), ScenarioError> {
    let failed = |error: media_tagger_client::backend::BackendError| {
        ScenarioError::SeedFailed(error.text().to_owned())
    };
    let mut categories = HashMap::new();
    for category in definitions.categories {
        let made = backend
            .create_tag_category(category.name.to_owned(), None, None)
            .map_err(failed)?;
        categories.insert(category.name, made.id);
    }
    let mut ids = Vec::new();
    for tag in definitions.tags {
        let category_id = match tag.category {
            Some(name) => Some(*categories.get(name).ok_or_else(|| {
                ScenarioError::SeedFailed(format!("no category {name:?} for tag {:?}", tag.name))
            })?),
            None => None,
        };
        let made = backend
            .create_tag(tag.name.to_owned(), category_id)
            .map_err(failed)?;
        ids.push(made.id);
    }
    for (tag, id) in definitions.tags.iter().zip(ids) {
        if tag.meta_tags.is_empty() {
            continue;
        }
        backend
            .set_tag_meta_tags(
                id,
                tag.meta_tags
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect(),
            )
            .map_err(failed)?;
    }
    Ok(())
}

/// The directory the harness seeded: set, a directory, and UTF-8.
fn seeded_directory(media: Option<OsString>) -> Result<String, ScenarioError> {
    let media = media
        .filter(|media| !media.is_empty())
        .ok_or(ScenarioError::MediaUnset)?;
    if !Path::new(&media).is_dir() {
        return Err(ScenarioError::MediaInvalid);
    }
    media.into_string().map_err(|_| ScenarioError::MediaInvalid)
}

fn seed_media(
    seed: Seed,
    media: Option<OsString>,
    backend: &dyn Backend,
) -> Result<(), ScenarioError> {
    match seed {
        Seed::Empty => Ok(()),
        // The harness wrote the seed's files, the duplicate in its subfolder included.
        Seed::Control | Seed::Duplicates | Seed::Timeline | Seed::Broken | Seed::Tags => {
            let media = seeded_directory(media)?;
            backend
                .scan_folder(media)
                .map(|_| ())
                .map_err(|error| ScenarioError::SeedFailed(error.text().to_owned()))
        }
        // Two roots below the directory; scanning a folder adds it as a root. Only the
        // first starts with its startup scan on (a new root starts with it off).
        Seed::StartupRoots => {
            let media = seeded_directory(media)?;
            let failed = |error: media_tagger_client::backend::BackendError| {
                ScenarioError::SeedFailed(error.text().to_owned())
            };
            let mut roots = Vec::new();
            for name in [STARTUP_ROOT_MARKED, STARTUP_ROOT_UNMARKED] {
                let root = Path::new(&media).join(name);
                if !root.is_dir() {
                    return Err(ScenarioError::MediaInvalid);
                }
                let root = root
                    .into_os_string()
                    .into_string()
                    .map_err(|_| ScenarioError::MediaInvalid)?;
                backend.scan_folder(root.clone()).map_err(failed)?;
                roots.push(root);
            }
            backend
                .set_scan_root_auto_scan(roots.remove(0), true)
                .map_err(failed)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use media_tagger_client::{
        backend::{fake::Call, BackendError, FakeBackend},
        runtime::{DEFAULT_TILE_SIZE, TILE_SIZE_MAX, TILE_SIZE_MIN},
        scenario::{Seed, SCENARIOS},
        theme::ThemeName,
    };
    use media_tagger_core::models::{ScanCompletion, ScanSummary};

    use super::{seed_library, start_state, ScenarioError, StartScreen, StartState};
    use crate::profile::{DEV, E2E};

    fn scanned() -> ScanSummary {
        ScanSummary {
            completion: ScanCompletion::Complete,
            indexed: 7,
            removed: 0,
            failed: 0,
        }
    }

    #[test]
    fn without_a_scenario_every_profile_starts_in_the_default_state() {
        for profile in [DEV, E2E] {
            assert_eq!(start_state(profile, None), Ok(StartState::default()));
        }
        assert_eq!(StartState::default().theme, ThemeName::Dark);
    }

    #[test]
    fn the_e2e_profile_starts_in_every_catalogued_scenario() {
        for scenario in SCENARIOS {
            assert_eq!(
                start_state(E2E, Some(scenario.id)),
                Ok(StartState {
                    theme: scenario.theme,
                    screen: StartScreen::Main,
                    seed: scenario.seed,
                    tile_size: scenario.tile_size,
                    selection: scenario.selection,
                    tags: scenario.tags,
                    search: scenario.search,
                    tag_list: scenario.tag_list,
                    dock: scenario.dock,
                    lightbox: scenario.lightbox,
                    settings: scenario.settings,
                    tutorial: scenario.tutorial,
                }),
                "{}",
                scenario.id
            );
        }
        assert_eq!(
            start_state(E2E, Some("shell-empty-light")).map(|state| state.theme),
            Ok(ThemeName::Light)
        );
    }

    #[test]
    fn the_e2e_profile_starts_on_the_kit_board() {
        assert_eq!(
            start_state(E2E, Some("kit")).map(|state| state.screen),
            Ok(StartScreen::Kit)
        );
        assert_eq!(StartState::default().screen, StartScreen::Main);
    }

    #[test]
    fn the_dev_profile_refuses_every_scenario_before_looking_it_up() {
        for id in ["shell-empty", "kit", "no-such-scenario"] {
            let error = start_state(DEV, Some(id)).expect_err("refused");

            assert_eq!(
                error,
                ScenarioError::NotE2e {
                    identifier: DEV.identifier
                }
            );
            let message = error.to_string();
            assert!(
                message.starts_with(
                    "Refusing a scenario on profile com.example.mediatagger.gpui.dev."
                ),
                "{message}"
            );
            assert!(message.contains(E2E.identifier), "{message}");
        }
    }

    #[test]
    fn an_unknown_scenario_is_refused_with_the_known_ids() {
        let error = start_state(E2E, Some("no-such-scenario")).expect_err("refused");

        assert_eq!(error, ScenarioError::Unknown("no-such-scenario".to_owned()));
        let message = error.to_string();
        assert!(message.contains("\"no-such-scenario\""), "{message}");
        assert!(
            message.contains("shell-empty, shell-empty-light, gallery-default"),
            "{message}"
        );
        assert!(message.ends_with(", kit"), "{message}");
    }

    #[test]
    fn the_gallery_scenarios_start_with_the_control_seed_at_their_tile_size() {
        for (id, tile_size) in [
            ("gallery-default", DEFAULT_TILE_SIZE),
            ("gallery-tiles-small", TILE_SIZE_MIN),
            ("gallery-tiles-large", TILE_SIZE_MAX),
        ] {
            let start = start_state(E2E, Some(id)).expect("a scenario of the E2E profile");
            assert_eq!(start.seed, Seed::Control, "{id}");
            assert_eq!(start.tile_size, tile_size, "{id}");
            assert_eq!(start.screen, StartScreen::Main, "{id}");
        }
        let default = StartState::default();
        assert_eq!(
            (default.seed, default.tile_size),
            (Seed::Empty, DEFAULT_TILE_SIZE)
        );
    }

    #[test]
    fn the_selection_scenario_starts_with_its_clicks_and_every_other_start_without() {
        let start = start_state(E2E, Some("gallery-selection")).expect("a scenario of E2E");
        assert_eq!(start.seed, Seed::Control);
        assert_eq!(start.tile_size, DEFAULT_TILE_SIZE);
        assert_eq!(
            start.selection,
            &media_tagger_client::scenario::GALLERY_SELECTION_CLICKS[..]
        );
        assert!(StartState::default().selection.is_empty());
        assert!(start_state(E2E, Some("gallery-default"))
            .expect("a scenario of E2E")
            .selection
            .is_empty());
    }

    #[test]
    fn the_control_seed_scans_the_seeded_directory_as_the_one_root() {
        let media = tempfile::tempdir().expect("tempdir");
        let backend = FakeBackend::new();
        backend.on_scan_folder(|_| Ok(scanned()));

        seed_library(
            Seed::Control,
            Some(OsString::from(media.path())),
            &[],
            &backend,
        )
        .expect("seeded");

        assert_eq!(
            backend.calls(),
            [Call::ScanFolder {
                path: media.path().to_str().expect("UTF-8").to_owned()
            }]
        );
    }

    #[test]
    fn the_startup_roots_seed_adds_two_roots_and_marks_only_the_first() {
        let media = tempfile::tempdir().expect("tempdir");
        for name in ["root-a", "root-b"] {
            std::fs::create_dir(media.path().join(name)).expect("root");
        }
        let backend = FakeBackend::new();
        backend.on_scan_folder(|_| Ok(scanned()));
        backend.on_set_scan_root_auto_scan(|_, _| Ok(()));

        seed_library(
            Seed::StartupRoots,
            Some(OsString::from(media.path())),
            &[],
            &backend,
        )
        .expect("seeded");

        let root = |name: &str| media.path().join(name).to_str().expect("UTF-8").to_owned();
        assert_eq!(
            backend.calls(),
            [
                Call::ScanFolder {
                    path: root("root-a")
                },
                Call::ScanFolder {
                    path: root("root-b")
                },
                Call::SetScanRootAutoScan {
                    path: root("root-a"),
                    enabled: true
                },
            ]
        );
    }

    #[test]
    fn the_startup_roots_seed_without_its_subfolders_is_refused() {
        let media = tempfile::tempdir().expect("tempdir");
        let backend = FakeBackend::new();
        assert_eq!(
            seed_library(
                Seed::StartupRoots,
                Some(OsString::from(media.path())),
                &[],
                &backend
            ),
            Err(ScenarioError::MediaInvalid)
        );
        assert!(backend.calls().is_empty());
    }

    #[test]
    fn scenario_tags_go_to_the_tiles_of_the_unfiltered_library() {
        use media_tagger_client::scenario::SEARCH_SUGGESTION_TAGS;
        use media_tagger_core::models::{
            AssetSummary, SetAssetTagsSummary, StartAssetQueryResult, TagQueryImpact,
        };
        let media = tempfile::tempdir().expect("tempdir");
        let backend = FakeBackend::new();
        let row = |id: i64| AssetSummary {
            id,
            file_name: format!("{id}.png"),
            preview_path: None,
            kind: "image".into(),
            modified_at: 0,
            width: None,
            height: None,
            duration_ms: None,
            thumb_version: format!("{id:016x}"),
            is_favorite: false,
            media_group_key: None,
            media_group_order: None,
        };
        backend
            .on_scan_folder(|_| Ok(scanned()))
            .on_start_asset_query(move |_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: 2,
                    offset: 0,
                    items: vec![row(40), row(10)],
                })
            })
            .on_set_asset_tags(|asset_id, tags, _| {
                Ok(SetAssetTagsSummary {
                    vocabulary_changed: true,
                    query_impact: TagQueryImpact::None,
                    asset_id,
                    changed: true,
                    tags,
                    revision: 2,
                })
            });

        seed_library(
            Seed::Control,
            Some(OsString::from(media.path())),
            &SEARCH_SUGGESTION_TAGS,
            &backend,
        )
        .expect("seeded");

        let tagged: Vec<_> = backend
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::SetAssetTags { asset_id, tags, .. } => Some((asset_id, tags)),
                _ => None,
            })
            .collect();
        assert_eq!(
            tagged,
            [(40, vec!["camera".into(), "car".into(), "cat".into()])]
        );
    }

    fn rows(ids: &[i64]) -> Vec<media_tagger_core::models::AssetSummary> {
        ids.iter()
            .map(|id| media_tagger_core::models::AssetSummary {
                id: *id,
                file_name: format!("{id}.png"),
                preview_path: None,
                kind: "image".into(),
                modified_at: 0,
                width: None,
                height: None,
                duration_ms: None,
                thumb_version: format!("{id:016x}"),
                is_favorite: false,
                media_group_key: None,
                media_group_order: None,
            })
            .collect()
    }

    /// A backend whose scan succeeds and whose unfiltered library lists `ids`.
    fn library(ids: &'static [i64]) -> FakeBackend {
        use media_tagger_core::models::StartAssetQueryResult;
        let backend = FakeBackend::new();
        backend
            .on_scan_folder(|_| Ok(scanned()))
            .on_start_asset_query(move |_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: ids.len(),
                    offset: 0,
                    items: rows(ids),
                })
            });
        backend
    }

    #[test]
    fn the_timeline_seed_scans_the_directory_and_groups_its_second_and_third_tile() {
        use media_tagger_client::{backend::MediaGroupUpdate, scenario::TIMELINE_GROUP};
        use media_tagger_core::models::BulkMediaGroupSummary;
        let media = tempfile::tempdir().expect("tempdir");
        // The IDs are not the indexes plus one.
        let backend = library(&[40, 10, 30, 20]);
        backend.on_set_assets_media_group_bulk(|updates, media_group_key| {
            Ok(BulkMediaGroupSummary {
                processed_asset_ids: updates.iter().map(|update| update.asset_id).collect(),
                processed_assets: updates.len(),
                updated_assets: updates.len(),
                media_group_key,
            })
        });

        seed_library(
            Seed::Timeline,
            Some(OsString::from(media.path())),
            &[],
            &backend,
        )
        .expect("seeded");

        let calls = backend.calls();
        assert_eq!(
            calls.first(),
            Some(&Call::ScanFolder {
                path: media.path().to_str().expect("UTF-8").to_owned()
            }),
            "the scan comes first"
        );
        // The tiles by their index in the unfiltered library, with the orders 1 and 2 the
        // bulk dock gives the two it lists.
        assert_eq!(
            (TIMELINE_GROUP.tiles, TIMELINE_GROUP.key),
            (&[1, 2][..], "trip")
        );
        assert_eq!(
            calls.last(),
            Some(&Call::SetAssetsMediaGroupBulk {
                updates: vec![
                    MediaGroupUpdate {
                        asset_id: 10,
                        media_group_order: Some(1.0),
                    },
                    MediaGroupUpdate {
                        asset_id: 30,
                        media_group_order: Some(2.0),
                    },
                ],
                media_group_key: Some("trip".to_owned()),
            })
        );
        assert_eq!(calls.len(), 3, "{calls:?}");
    }

    #[test]
    fn a_timeline_library_without_the_tiles_of_its_group_fails_the_start() {
        let media = tempfile::tempdir().expect("tempdir");
        let backend = library(&[40, 10]);

        let error = seed_library(
            Seed::Timeline,
            Some(OsString::from(media.path())),
            &[],
            &backend,
        )
        .expect_err("refused");

        assert_eq!(
            error,
            ScenarioError::SeedFailed("no tile 2 to group".to_owned())
        );
        assert!(
            !backend
                .calls()
                .iter()
                .any(|call| matches!(call, Call::SetAssetsMediaGroupBulk { .. })),
            "half a group is never written"
        );
    }

    #[test]
    fn a_refused_group_write_fails_the_start() {
        let media = tempfile::tempdir().expect("tempdir");
        let backend = library(&[40, 10, 30]);
        backend.on_set_assets_media_group_bulk(|_, _| {
            Err(BackendError::rejected("i18n:common.libraryBusy"))
        });

        let error = seed_library(
            Seed::Timeline,
            Some(OsString::from(media.path())),
            &[],
            &backend,
        )
        .expect_err("refused");

        assert_eq!(
            error,
            ScenarioError::SeedFailed("i18n:common.libraryBusy".to_owned())
        );
    }

    #[test]
    fn only_the_timeline_seed_writes_a_media_group() {
        let media = tempfile::tempdir().expect("tempdir");
        for seed in [Seed::Control, Seed::Duplicates] {
            let backend = library(&[40, 10, 30]);
            seed_library(seed, Some(OsString::from(media.path())), &[], &backend).expect("seeded");
            // No read of the library either: nothing needs a tile.
            assert_eq!(backend.calls().len(), 1, "{seed:?}");
        }
        assert_eq!(
            seed_library(Seed::Timeline, None, &[], &FakeBackend::new()),
            Err(ScenarioError::MediaUnset)
        );
    }

    #[test]
    fn the_tags_seed_defines_categories_tags_and_links_before_it_tags_the_tiles() {
        use media_tagger_client::scenario::SETTINGS_TAGS_TILES;
        use media_tagger_core::models::{
            SetAssetTagsSummary, SetTagMetaTagsSummary, TagCategory, TagInfo, TagQueryImpact,
        };
        let media = tempfile::tempdir().expect("tempdir");
        let backend = library(&[40, 10, 30, 20, 50]);
        backend
            .on_create_tag_category(|name, _, _| {
                Ok(TagCategory {
                    id: if name == "People" { 1 } else { 2 },
                    name,
                    position: 1,
                    text_color: None,
                    bg_color: None,
                })
            })
            .on_create_tag(|name, category_id| {
                let id = match name.as_str() {
                    "dana" => 11,
                    "eli" => 12,
                    _ => 13,
                };
                Ok(TagInfo {
                    category_id,
                    ..TagInfo::plain(id, name)
                })
            })
            .on_set_tag_meta_tags(|tag_id, meta_tags| {
                Ok(SetTagMetaTagsSummary {
                    tag: TagInfo::plain(tag_id, "dana"),
                    meta_tags: meta_tags
                        .into_iter()
                        .map(|name| TagInfo::plain(13, name))
                        .collect(),
                    vocabulary_changed: false,
                    revision: 5,
                })
            })
            .on_set_asset_tags(|asset_id, tags, _| {
                Ok(SetAssetTagsSummary {
                    vocabulary_changed: true,
                    query_impact: TagQueryImpact::None,
                    asset_id,
                    changed: true,
                    tags,
                    revision: 6,
                })
            });

        seed_library(
            Seed::Tags,
            Some(OsString::from(media.path())),
            &SETTINGS_TAGS_TILES,
            &backend,
        )
        .expect("seeded");

        let calls = backend.calls();
        let summary: Vec<String> = calls
            .iter()
            .filter_map(|call| match call {
                Call::CreateTagCategory { name, .. } => Some(format!("category {name}")),
                Call::CreateTag { name, category_id } => {
                    Some(format!("tag {name} {category_id:?}"))
                }
                Call::SetTagMetaTags { tag_id, meta_tags } => {
                    Some(format!("link {tag_id} {meta_tags:?}"))
                }
                Call::SetAssetTags { asset_id, tags, .. } => {
                    Some(format!("asset {asset_id} {tags:?}"))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            summary,
            [
                "category People",
                "category Traits",
                "tag dana Some(1)",
                "tag eli Some(1)",
                "tag blond Some(2)",
                "link 11 [\"blond\"]",
                "asset 10 [\"dana\", \"cat\"]",
                "asset 30 [\"eli\"]",
                "asset 20 [\"blond\"]",
                "asset 50 [\"dana\"]",
            ]
        );
    }

    #[test]
    fn the_empty_seed_touches_nothing() {
        let backend = FakeBackend::new();

        seed_library(Seed::Empty, None, &[], &backend).expect("nothing to do");
        seed_library(Seed::Empty, Some(OsString::from("/nowhere")), &[], &backend)
            .expect("nothing to do");

        assert!(backend.calls().is_empty());
    }

    #[test]
    fn a_seed_without_its_directory_is_refused_before_the_backend_is_called() {
        let backend = FakeBackend::new();
        let missing = tempfile::tempdir().expect("tempdir").path().join("gone");

        assert_eq!(
            seed_library(Seed::Control, None, &[], &backend),
            Err(ScenarioError::MediaUnset)
        );
        assert_eq!(
            seed_library(Seed::Control, Some(OsString::new()), &[], &backend),
            Err(ScenarioError::MediaUnset)
        );
        assert_eq!(
            seed_library(Seed::Control, Some(missing.into_os_string()), &[], &backend),
            Err(ScenarioError::MediaInvalid)
        );
        assert!(backend.calls().is_empty());
        assert!(ScenarioError::MediaUnset
            .to_string()
            .contains("MEDIATAGGER_GPUI_SCENARIO_MEDIA"));
    }

    #[test]
    fn a_refused_scan_fails_the_start() {
        let media = tempfile::tempdir().expect("tempdir");
        let backend = FakeBackend::new();
        backend.on_scan_folder(|_| Err(BackendError::rejected("i18n:common.libraryBusy")));

        let error = seed_library(
            Seed::Control,
            Some(OsString::from(media.path())),
            &[],
            &backend,
        )
        .expect_err("refused");

        assert_eq!(
            error,
            ScenarioError::SeedFailed("i18n:common.libraryBusy".to_owned())
        );
    }
}
