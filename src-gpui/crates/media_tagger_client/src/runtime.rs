//! The application runtime (`createAppRuntime` of the Solid frontend): the state that lives
//! as long as the application, whatever view is shown.
//!
//! Views come and go: switching between the gallery and the settings page drops the
//! view that is left and every bit of state local to it (scroll position, focus,
//! hover). What must survive lives here: the current view, the theme, the palette
//! and the language, the tile size, the library model ([`Library`]: the query with its
//! session, page cache and applied filters, the canonical tags, the details cache,
//! the known tags and the metadata writes), the bulk selection ([`Selection`]), the
//! bulk model, the lightbox model ([`Lightbox`]: the selected asset), the startup
//! sequence and what it learned (the scan roots, the outcome of the startup scan).
//! Later epics hang their models (settings) next to these.
//!
//! The library is a model of its own, embedded here. The inputs of its query model
//! travel as [`RuntimeInput::Query`] and the query's effects as
//! [`RuntimeEffect::Query`], which the runner hands to [`run_query_effect`]; every
//! other input of the library travels as [`RuntimeInput::Library`] and its other
//! effects as [`RuntimeEffect::Library`] ([`run_library_effect`]). Both kinds of
//! input pass through the library, which empties its details cache when the query
//! epoch changes. A view sends `RuntimeInput::Query` (the gallery's viewport, Retry)
//! and reads the rows through [`AppRuntime::query`]; an editor sends
//! `RuntimeInput::Library` (details, pins, writes) and reads tags and details
//! through [`AppRuntime::library`].
//!
//! The search header's model ([`Search`]: the draft and the applied filters) and the
//! suggestion client ([`SuggestionClient`]) live here too, so a draft survives the
//! gallery view. A valid submit ([`RuntimeInput::Search`]) hands its filters to the
//! query ([`QueryInput::ApplyFilters`]) in the same turn. Suggestion searches are
//! [`RuntimeEffect::Suggest`], run on the executor with the index of the known tags
//! cached by the runner; a field reads its answers with
//! [`AppRuntime::take_suggestion_events_for`].
//!
//! The selection is embedded the same way: its inputs travel as
//! [`RuntimeInput::Selection`]. It reads the query model through ticketed reads,
//! which the runtime hands to the query in the same turn, and it is told the query's
//! epochs and session after every input the library took, before it gets the answers
//! to its reads; so a read that a refresh overtook is forgotten, not reported as a
//! failure. The answers to its tickets ([`Selection::owns`]) never show up in
//! [`AppRuntime::take_query_events`]. Its keepalive timer is the only selection
//! effect that reaches the runner ([`RuntimeEffect::SelectionKeepAlive`]).
//!
//! The bulk model ([`Bulk`]: the drafts and writes of the bulk dock) is embedded as
//! well. Its commands travel as [`RuntimeInput::Bulk`]. It reads the library and the
//! selection as they are and changes neither: what it asks of them is applied by the
//! runtime in the same turn, and after every input the runtime tells it to look again
//! ([`BulkInput::Sync`]) and hands it the answers to its own library tickets
//! ([`Bulk::owns`]) and every commit of a write. Only its reads of selected summaries
//! reach the runner ([`RuntimeEffect::BulkSummaries`]). The dock reads everything
//! through [`AppRuntime::bulk`] and the answers to its commands with
//! [`AppRuntime::take_bulk_events`].
//!
//! The lightbox model ([`Lightbox`]: the selected asset, its place in the result and
//! the edits made in the lightbox) is embedded the same way. Its commands travel as
//! [`RuntimeInput::Lightbox`]. Everything it asks for is an input of the library,
//! applied by the runtime in the same turn; the answers to its own tickets
//! ([`Lightbox::owns`]), of the library and of the query, never show up in
//! [`AppRuntime::take_library_events`] or [`AppRuntime::take_query_events`], and it
//! gets every commit of a write and a [`LightboxInput::Sync`] after every input. The
//! lightbox view reads it through [`AppRuntime::lightbox`] and the answers to its
//! commands with [`AppRuntime::take_lightbox_events`].
//!
//! [`AppRuntime`] is a model in the convention of [`crate::model`]: an input gives a new
//! state and effects, replies come back as inputs with the token they were started
//! with, and a reply that has been superseded changes nothing. State coming from
//! the backend is published only from the backend's answer. [`RuntimeRunner`] runs the
//! effects on an executor through the `Backend` port and the `PrefsStore`.
//!
//! # Start
//!
//! [`RuntimeInput::Start`] runs once per runtime (later starts are ignored), as
//! `createAppRuntime().start` does: it refreshes the library (the query model's
//! refresh, with its own owner ID and generations, and the known tags), joins the
//! startup scan
//! and lists the scan roots, all at once, and stores the start theme, palette and
//! language (the Solid frontend wrote theme and language to `localStorage` when it
//! booted). The startup scan is
//! single-flight in the backend as well (`scan_startup_roots` joins the one scan of the
//! launch); here it is requested once. Its outcome never blocks the window: while
//! it runs, [`AppRuntime::maintenance_loading`] is set; when it found work, or failed,
//! the library and the scan roots are refreshed again, and only after both answered
//! is the scan [`StartupScanPhase::Finished`]. A launch without work refreshes nothing.
//! The scan is an operation of the settings runner, which asks for those refreshes and
//! reads their answers ([`Settings::startup_scanned`]): after a scan that found work a
//! failed refresh is the scan line's error, as after a manual rescan.
//!
//! # Scan roots
//!
//! The runtime lists the roots at launch; a settings operation publishes every
//! canonical list it read ([`SettingsEffect::Roots`]). A list an operation published
//! supersedes a listing of the runtime that is still on its way (`rootsGeneration` of
//! `createScanSettings`): the launch's listing answering late never replaces the roots
//! of an operation that ran after it was asked for.

use std::{collections::HashMap, sync::Arc, time::Duration};

use media_tagger_core::models::{ScanRoot, ScanSummary};

use media_tagger_core::models::AnimationBackfill;

use crate::{
    animation_backfill::{BackfillRun, BackfillStep},
    backend::{Backend, BackendError, BackendResult},
    bulk::{Bulk, BulkCommand, BulkEffect, BulkEnv, BulkEvent, BulkInput, BulkView, SummaryLoad},
    gallery::selection::{QuerySnapshot, Selection, SelectionEffect, SelectionInput},
    i18n::Language,
    library::{
        run_library_effect, run_query_effect, AssetQuery, Library, LibraryEffect, LibraryEvent,
        LibraryInput, LibraryReset, Mutation, QueryConfig, QueryEffect, QueryEvent, QueryInput,
        Ticket, VocabularyInput,
    },
    lightbox::{
        Lightbox, LightboxCommand, LightboxEffect, LightboxEnv, LightboxEvent, LightboxInput,
        LightboxView,
    },
    model::{Dispatch, Model, RequestSlot, RequestToken, Runner, Tokens},
    prefs::{MotionPreference, Prefs, PrefsStore},
    progress,
    search::{
        run_suggestion_effect, serialize_tag_token,
        suggestions::SuggestionIndexCache,
        tag_list::{TagList, TagListEffect, TagListInput},
        EditorId, Search, SearchCommand, SuggestionClient, SuggestionEffect, SuggestionEvent,
        SuggestionInput,
    },
    settings::{
        duplicates::{AppliedDuplicates, DuplicateScan},
        model::{ClearedLibrary, FolderAddition, RemovedRoot, ThumbnailRender, VideoTools},
        progress::ThumbnailCounts,
        tags::{
            run_tags_call, TagOperationOutcome, TagsCall, TagsCommand, TagsEffect, TagsInput,
            TagsPage,
        },
        transfer::{BundleCounts, BundleInspection, CsvExported, CsvImported},
        FolderPickerRequest, OperationId, PathDialogRequest, Settings, SettingsCall,
        SettingsCommand, SettingsEffect, SettingsInput, SettingsReply, SettingsSection,
        SETTINGS_TICKET_BASE,
    },
    tag_icons::{run_tag_icons_effect, TagIcons, TagIconsEffect, TagIconsInput},
    theme::{Palette, Theme, ThemeName},
    tutorial::{Tutorial, TutorialInput},
};

#[cfg(test)]
mod tests;

/// Ticket range owned directly by [`AppRuntime`] (e.g. gallery tile quick-favorite
/// toggles), sitting directly below [`SETTINGS_TICKET_BASE`].
pub const RUNTIME_TICKET_BASE: u64 = 1 << 58;

/// The two views of the main window (`view` of `createAppRuntime`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Gallery,
    Settings,
}

/// The tile size of the gallery (`tileSizeService.ts`), in CSS pixels.
pub const DEFAULT_TILE_SIZE: u32 = 188;
pub const TILE_SIZE_MIN: u32 = 140;
pub const TILE_SIZE_MAX: u32 = 340;
pub const TILE_SIZE_STEP: u32 = 8;

/// `clampTileSize`: a size inside the slider's range. A value that is not a number
/// keeps `current`.
pub fn clamp_tile_size(next: f64, current: u32) -> u32 {
    if !next.is_finite() {
        return current;
    }
    next.round()
        .clamp(f64::from(TILE_SIZE_MIN), f64::from(TILE_SIZE_MAX)) as u32
}

/// `getNextTileSizeByWheel`: one step smaller for a wheel turned down (positive
/// `delta_y`), one step larger for a wheel turned up, unchanged for no movement.
pub fn next_tile_size_by_wheel(current: u32, delta_y: f64) -> u32 {
    if delta_y == 0.0 || !delta_y.is_finite() {
        return current;
    }
    let step = f64::from(TILE_SIZE_STEP);
    let next = if delta_y > 0.0 {
        f64::from(current) - step
    } else {
        f64::from(current) + step
    };
    clamp_tile_size(next, current)
}

/// How the startup scan ended.
#[derive(Debug, Clone)]
pub enum StartupScanOutcome {
    /// The launch had no root with `auto_scan_on_startup`; nothing was scanned.
    NoWork,
    Scanned(ScanSummary),
    Failed(BackendError),
}

/// Where the startup scan of this runtime is.
#[derive(Debug, Clone, Default)]
pub enum StartupScanPhase {
    /// [`RuntimeInput::Start`] has not come yet.
    #[default]
    NotStarted,
    /// Waiting for `scan_startup_roots`.
    Scanning,
    /// The scan answered; the library and the scan roots are being refreshed.
    Refreshing(StartupScanOutcome),
    Finished(StartupScanOutcome),
}

impl StartupScanPhase {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Scanning | Self::Refreshing(_))
    }

    /// The outcome once the scan has finished.
    pub fn outcome(&self) -> Option<&StartupScanOutcome> {
        match self {
            Self::Finished(outcome) => Some(outcome),
            _ => None,
        }
    }
}

/// How the runtime starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RuntimeConfig {
    /// The start theme: stored, else dark (or the scenario's).
    pub theme: ThemeName,
    /// The start palette: stored, else Indigo (a scenario starts on Indigo).
    pub palette: Palette,
    /// The start language: stored, else the system's, else English.
    pub language: Language,
    /// The start motion preference: stored, else [`MotionPreference::System`].
    pub motion: MotionPreference,
    /// Whether the onboarding tutorial has already been completed/dismissed.
    /// `false` opens the tutorial modal on first launch.
    pub tutorial_completed: bool,
}

/// Commands, backend replies and preference saves.
#[derive(Debug)]
pub enum RuntimeInput {
    /// Runs the start sequence once; later starts are ignored.
    Start,
    OpenSettings,
    /// Back to the gallery; also ends the scan-section highlight.
    CloseSettings,
    /// "Add first folder": the settings page with the scan section highlighted.
    OpenFirstFolderSettings,
    /// A link of the settings navigation: the page it names is shown.
    ShowSettingsPage(SettingsSection),
    SetTheme(ThemeName),
    /// The palette of Precision Studio, stored and published like the theme.
    SetPalette(Palette),
    SetLanguage(Language),
    /// The motion preference (ADR 0085), stored and published like the theme.
    SetMotionPreference(MotionPreference),
    /// A command of the first-run onboarding tutorial modal.
    Tutorial(TutorialInput),
    /// The slider's value (`setTileSize`).
    SetTileSize(f64),
    /// Ctrl and the wheel over the gallery (`zoom`), with the wheel's `deltaY`.
    Zoom(f64),
    /// Toggles the favorite flag of one cached asset (gallery tile hover heart quick
    /// action) without opening the lightbox. The cached row follows only a write that
    /// succeeded; a refused or failed one sets [`AppRuntime::gallery_favorite_failed`].
    ToggleAssetFavorite(i64),
    /// Asks the backend for the library again with the applied filters and for the
    /// known tags ([`LibraryInput::Refresh`]); an earlier query refresh still running
    /// is superseded.
    RefreshLibrary,
    /// A command, a backend reply or a timer of the library's query model.
    Query(QueryInput),
    /// Any other command or backend reply of the library model: details, tag pins,
    /// metadata writes, the known tags, maintenance ([`RuntimeInput::library`]). Boxed:
    /// a reply with details or a bulk summary is several times the size of every
    /// other input.
    Library(Box<LibraryInput>),
    /// A command or the keepalive timer of the bulk selection. The query's state and
    /// the answers to the selection's reads are passed on by the runtime itself.
    Selection(SelectionInput),
    /// A command of the bulk dock, or the answer to a read of selected summaries. The
    /// answers to the bulk model's library tickets are passed on by the runtime itself.
    Bulk(BulkInput),
    /// A command of the lightbox. The answers to the lightbox model's reads and
    /// writes are passed on by the runtime itself.
    Lightbox(LightboxCommand),
    /// A command of the search header; a valid submit applies its filters to the
    /// query.
    Search(SearchCommand),
    /// A request or answer of the suggestion client.
    Suggestions(SuggestionInput),
    /// A demand of a view for tag icons, or the answer to a fetch of them. The
    /// vocabulary's icons are synced by the runtime itself.
    TagIcons(TagIconsInput),
    /// A command, page or timer of the tag list. Its Apply replaces the search
    /// field's text and submits it; the tag list hears back once the query that
    /// started has answered.
    TagList(TagListInput),
    /// A command of the settings page, the folder dialog's answer, or a reply or
    /// progress event of a settings operation. The answers of the library to the
    /// settings model's tickets are passed on by the runtime itself.
    Settings(SettingsInput),
    /// A command of the settings' tags page, a reply of its backend calls or one of its
    /// timers ([`TagsPage`]). The page is told when it is shown and hidden, and of a
    /// library reset, by the runtime itself; the answer of its icon dialog arrives as
    /// `SettingsInput::PathPicked` with an operation ID of its range.
    TagsPage(TagsInput),
    /// Lists the scan roots again; an earlier listing still running is superseded.
    RefreshScanRoots,
    ScanRootsLoaded {
        token: RequestToken,
        result: BackendResult<Vec<ScanRoot>>,
    },
    StartupScanFinished {
        result: BackendResult<Option<ScanSummary>>,
    },
    /// A batch of the backfill of animation flags answered
    /// ([`crate::animation_backfill`]).
    AnimationBackfilled {
        result: BackendResult<AnimationBackfill>,
    },
    /// A preference save ended; `Err` holds why it failed.
    PrefsSaved {
        result: Result<(), String>,
    },
}

impl RuntimeInput {
    /// `input` for the library model.
    pub fn library(input: LibraryInput) -> Self {
        Self::Library(Box::new(input))
    }

    /// Reads the known tags again after a tag definition was written (create, style,
    /// category, icon, meta-tags, categories): those writes bump no revision, so the
    /// vocabulary only learns of them from this input (ADR 0077).
    pub fn definitions_changed() -> Self {
        Self::library(LibraryInput::Vocabulary(
            VocabularyInput::RefreshAfterDefinitionWrite { ticket: None },
        ))
    }

    /// A command of the bulk dock.
    pub fn bulk(command: BulkCommand) -> Self {
        Self::Bulk(BulkInput::Command(command))
    }

    /// A command of the lightbox.
    pub fn lightbox(command: LightboxCommand) -> Self {
        Self::Lightbox(command)
    }

    /// A command of the settings page.
    pub fn settings(command: SettingsCommand) -> Self {
        Self::Settings(SettingsInput::Command(command))
    }
}

/// Work for the [`RuntimeRunner`].
#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeEffect {
    /// Work of the library's query model.
    Query(QueryEffect),
    /// Other work of the library model; never a [`LibraryEffect::Query`].
    Library(LibraryEffect),
    /// A search of the suggestion client.
    Suggest(SuggestionEffect),
    /// A fetch of tag icons.
    TagIcons(TagIconsEffect),
    /// A page or the click timer of the tag list; never its
    /// [`TagListEffect::ApplySearch`], which the runtime runs itself.
    TagList(TagListEffect),
    /// Send [`SelectionInput::KeepAliveDue`] with this token after `delay`.
    SelectionKeepAlive {
        token: RequestToken,
        delay: Duration,
    },
    /// `get_asset_summaries_by_ids` for the bulk model; answered with
    /// [`BulkInput::SummariesLoaded`].
    BulkSummaries(SummaryLoad),
    /// A backend call of a settings operation, after a progress subscription when
    /// the call reports progress ([`SettingsCall::progress`]).
    Settings(SettingsCall),
    /// A backend call of the tags page, answered with [`RuntimeInput::TagsPage`].
    TagsCall(TagsCall),
    /// Send [`TagsInput::TimerFired`] with this token after `delay`.
    TagsTimer {
        token: RequestToken,
        delay: Duration,
    },
    ListScanRoots(RequestToken),
    /// `scan_startup_roots`, with the progress of the startup operation forwarded to
    /// the settings model when it began.
    ScanStartupRoots {
        progress: Option<OperationId>,
    },
    /// `backfill_animation_flags` after this cursor, answered with
    /// [`RuntimeInput::AnimationBackfilled`].
    BackfillAnimationFlags {
        cursor: i64,
    },
    SavePrefs(Prefs),
}

/// The application runtime.
#[derive(Debug)]
pub struct AppRuntime {
    view: View,
    highlight_scan: bool,
    /// The page the settings show; kept while the application runs, so the settings
    /// open where they were left.
    settings_page: SettingsSection,
    theme: ThemeName,
    palette: Palette,
    language: Language,
    motion: MotionPreference,
    tutorial_completed: bool,
    tutorial: Tutorial,
    tile_size: u32,
    started: bool,
    tokens: Tokens,
    library: Library,
    selection: Selection,
    bulk: Bulk,
    lightbox: Lightbox,
    /// The library's answers and commits that belong to no embedded model.
    library_events: Vec<LibraryEvent>,
    /// Counter for runtime-owned mutation tickets ([`RUNTIME_TICKET_BASE`]).
    last_runtime_ticket: u64,
    /// In-flight single-tile favorite toggles (`asset_id -> (ticket, target_favorite)`),
    /// so rapid clicks toggle relative to the latest queued target.
    pending_favorites: HashMap<i64, (Ticket, bool)>,
    /// A single-tile favorite toggle was refused or failed: the gallery shows the
    /// lightbox's save-failure alert until the next toggle. Nothing else changed, as
    /// the cached row follows only a write that succeeded.
    favorite_failed: bool,
    search: Search,
    suggestions: SuggestionClient,
    tag_list: TagList,
    /// The icons of the tags in the vocabulary and the bytes of the ones fetched.
    tag_icons: TagIcons,
    /// The vocabulary version `tag_icons` was last synced with.
    tag_icons_synced: u64,
    /// The tag list's Apply waits for the query it started.
    tag_list_apply: bool,
    /// The answers to ticketed query reads of other callers than the selection.
    query_events: Vec<QueryEvent>,
    /// The settings page's operations, confirmations and video tools.
    settings: Settings,
    /// Re-renders of video and GIF thumbnails that ended since the adapter last asked
    /// ([`Self::take_thumbnail_flushes`]).
    thumbnail_flushes: usize,
    /// The tags page of the settings: categories, the list and the edit modal.
    tags_page: TagsPage,
    scan_roots: Vec<ScanRoot>,
    scan_roots_error: Option<BackendError>,
    scan_roots_request: RequestSlot,
    startup_scan: StartupScanPhase,
    /// The refreshes after the startup scan are the runtime's own: another operation
    /// held the settings runner when the runtime started.
    startup_refresh_own: bool,
    /// The backfill of animation flags ([`crate::animation_backfill`]).
    animation_backfill: BackfillRun,
    prefs_saving: bool,
    prefs_dirty: bool,
    prefs_error: Option<String>,
}

impl AppRuntime {
    pub fn new(config: RuntimeConfig) -> Self {
        let library = Library::new(QueryConfig::default());
        let selection = Selection::new(query_snapshot(&library));
        let bulk = Bulk::new(BulkEnv {
            library: &library,
            selection: &selection,
            settings_open: false,
        });
        let lightbox = Lightbox::new(LightboxEnv { library: &library });
        Self {
            view: View::default(),
            highlight_scan: false,
            settings_page: SettingsSection::default(),
            theme: config.theme,
            palette: config.palette,
            language: config.language,
            motion: config.motion,
            tutorial_completed: config.tutorial_completed,
            tutorial: Tutorial::new(!config.tutorial_completed),
            tile_size: DEFAULT_TILE_SIZE,
            started: false,
            tokens: Tokens::default(),
            library,
            selection,
            bulk,
            lightbox,
            library_events: Vec::new(),
            last_runtime_ticket: 0,
            pending_favorites: HashMap::new(),
            favorite_failed: false,
            search: Search::new(),
            suggestions: SuggestionClient::new(),
            tag_list: TagList::new(),
            tag_icons: TagIcons::new(),
            tag_icons_synced: 0,
            tag_list_apply: false,
            query_events: Vec::new(),
            settings: Settings::new(),
            thumbnail_flushes: 0,
            tags_page: TagsPage::new(),
            scan_roots: Vec::new(),
            scan_roots_error: None,
            scan_roots_request: RequestSlot::default(),
            startup_scan: StartupScanPhase::default(),
            startup_refresh_own: false,
            animation_backfill: BackfillRun::default(),
            prefs_saving: false,
            prefs_dirty: false,
            prefs_error: None,
        }
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// Whether the settings page highlights its scan section (opened through "Add first
    /// folder").
    pub fn highlight_scan(&self) -> bool {
        self.highlight_scan
    }

    /// The page the settings show: the one shown last, the scan page at first and
    /// after "Add first folder".
    pub fn settings_page(&self) -> SettingsSection {
        self.settings_page
    }

    pub fn theme(&self) -> ThemeName {
        self.theme
    }

    pub fn palette(&self) -> Palette {
        self.palette
    }

    /// What the application draws with: the palette in the theme's mode.
    pub fn active_theme(&self) -> Theme {
        Theme::new(self.palette, self.theme)
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn motion(&self) -> MotionPreference {
        self.motion
    }

    /// The first-run onboarding tutorial modal model.
    pub fn tutorial(&self) -> &Tutorial {
        &self.tutorial
    }

    /// Whether the user has completed or dismissed the onboarding tutorial.
    pub fn tutorial_completed(&self) -> bool {
        self.tutorial_completed
    }

    pub fn tile_size(&self) -> u32 {
        self.tile_size
    }

    pub fn is_started(&self) -> bool {
        self.started
    }

    /// The library's query model: the result's `total`, the cached rows by global
    /// index, the session and its load state.
    pub fn query(&self) -> &AssetQuery {
        self.library.query()
    }

    /// The library model: the canonical tags and details of assets, the known tags,
    /// and whether writes are pending.
    pub fn library(&self) -> &Library {
        &self.library
    }

    /// The bulk selection of the gallery: selection mode, what is selected, and
    /// whether a range is being read.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Everything the bulk dock shows: the bulk model together with the library and
    /// the selection it reads.
    pub fn bulk(&self) -> BulkView<'_> {
        BulkView {
            bulk: &self.bulk,
            library: &self.library,
            selection: &self.selection,
        }
    }

    /// The answers to the bulk dock's commands since the last call.
    pub fn take_bulk_events(&mut self) -> Vec<BulkEvent> {
        self.bulk.take_events()
    }

    /// Everything the lightbox shows: the lightbox model together with the library
    /// it reads. An asset is selected while the lightbox is open.
    pub fn lightbox(&self) -> LightboxView<'_> {
        LightboxView {
            lightbox: &self.lightbox,
            library: &self.library,
        }
    }

    /// The answers to the lightbox's commands since the last call.
    pub fn take_lightbox_events(&mut self) -> Vec<LightboxEvent> {
        self.lightbox.take_events()
    }

    /// The search header: the draft, the applied filters and the validation error.
    pub fn search(&self) -> &Search {
        &self.search
    }

    /// The suggestion client shared by every suggesting field.
    pub fn suggestions(&self) -> &SuggestionClient {
        &self.suggestions
    }

    /// The icons of tags: the cached PNG bytes by tag and version.
    pub fn tag_icons(&self) -> &TagIcons {
        &self.tag_icons
    }

    /// How many re-renders of video and GIF thumbnails ended since the last call. A
    /// re-render replaces thumbnail files under the same `thumb_version` token, so the
    /// adapter drops every decoded thumbnail picture and resets its pipeline
    /// ([`ThumbnailInput::Reset`]) when this is not zero, and the tiles ask again.
    /// Render all and Retry failed never raise it: they
    /// only publish thumbnails that did not exist.
    pub fn take_thumbnail_flushes(&mut self) -> usize {
        std::mem::take(&mut self.thumbnail_flushes)
    }

    /// The `(tag_id, version)` of the icons that are no longer wanted since the last
    /// call (another version, no icon, a reset), so the view can release what it
    /// decoded from them. A byte eviction of the cache is not one.
    pub fn take_released_tag_icons(&mut self) -> Vec<(i64, i64)> {
        self.tag_icons.take_released()
    }

    /// The `(tag_id, version)` of the icons whose bytes the client's cache evicted since
    /// the last call (their pictures stay).
    pub fn take_evicted_tag_icons(&mut self) -> Vec<(i64, i64)> {
        self.tag_icons.take_evicted()
    }

    /// The `(tag_id, version)` of the icons whose fetch failed since the last call.
    pub fn take_failed_tag_icons(&mut self) -> Vec<(i64, i64)> {
        self.tag_icons.take_failed()
    }

    /// The tag list: whether it is open, its pages, the choices and whether Apply
    /// runs.
    pub fn tag_list(&self) -> &TagList {
        &self.tag_list
    }

    /// The answers of the suggestion client to `editor` since the last call.
    pub fn take_suggestion_events_for(&mut self, editor: EditorId) -> Vec<SuggestionEvent> {
        self.suggestions.take_events_for(editor)
    }

    /// Whether the gallery shows its load error banner (`selection.error ??
    /// library.query.loadError`): a range of the selection could not be read, or the
    /// query or one of its pages failed. Retry sends [`QueryInput::RetryLoad`] and
    /// then [`SelectionInput::Retry`].
    pub fn gallery_load_failed(&self) -> bool {
        self.selection.error().is_some() || self.library.query().load_error().is_some()
    }

    /// Whether the last favorite toggle of a gallery tile
    /// ([`RuntimeInput::ToggleAssetFavorite`]) was refused or failed; cleared by the
    /// next toggle.
    pub fn gallery_favorite_failed(&self) -> bool {
        self.favorite_failed
    }

    /// The answers to ticketed reads of the query model since the last call
    /// ([`AssetQuery::take_events`]), without the answers to the selection's own reads
    /// (tickets from `SELECTION_TICKET_BASE` up) and to the lightbox model's
    /// ([`LIGHTBOX_TICKET_BASE`](crate::lightbox::LIGHTBOX_TICKET_BASE) up to the bulk
    /// model's range).
    pub fn take_query_events(&mut self) -> Vec<QueryEvent> {
        std::mem::take(&mut self.query_events)
    }

    /// The answers to ticketed library commands and the commits of writes since the
    /// last call ([`Library::take_events`]), without the answers to the commands of
    /// the embedded models: the lightbox model's (tickets from
    /// [`LIGHTBOX_TICKET_BASE`](crate::lightbox::LIGHTBOX_TICKET_BASE) up) and the bulk
    /// model's (from [`BULK_TICKET_BASE`](crate::bulk::BULK_TICKET_BASE) up). A caller
    /// of its own ticketed commands chooses its tickets below both. Whoever owns the
    /// runtime takes the list after every input: nothing else empties it.
    pub fn take_library_events(&mut self) -> Vec<LibraryEvent> {
        std::mem::take(&mut self.library_events)
    }

    /// Whether the query's refresh is waiting for the backend.
    pub fn library_loading(&self) -> bool {
        self.library.query().query_pending()
    }

    /// The scan roots as the backend last listed them.
    pub fn scan_roots(&self) -> &[ScanRoot] {
        &self.scan_roots
    }

    pub fn scan_roots_error(&self) -> Option<&BackendError> {
        self.scan_roots_error.as_ref()
    }

    /// Whether a listing of the scan roots the runtime asked for is still on its way.
    pub fn scan_roots_loading(&self) -> bool {
        self.scan_roots_request.is_pending()
    }

    /// `hasScanRoots`: the gallery's empty state offers "Add first folder" without
    /// one.
    pub fn has_scan_roots(&self) -> bool {
        !self.scan_roots.is_empty()
    }

    pub fn startup_scan(&self) -> &StartupScanPhase {
        &self.startup_scan
    }

    /// `maintenanceLoading`: a maintenance operation runs: the startup scan with its
    /// refreshes, or a settings operation that counts as maintenance.
    pub fn maintenance_loading(&self) -> bool {
        self.startup_scan.is_running() || self.settings.global_loading()
    }

    /// The settings model: the operation runner, the section statuses, the
    /// confirmations and the video tools.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The tags page of the settings: its categories, list, modal and writes.
    pub fn tags_page(&self) -> &TagsPage {
        &self.tags_page
    }

    /// The folder dialog a settings operation waits for, once: the adapter opens it
    /// and answers with [`SettingsInput::FoldersPicked`].
    pub fn take_folder_picker_request(&mut self) -> Option<FolderPickerRequest> {
        self.settings.take_folder_picker_request()
    }

    /// The file dialog an import or export waits for, once: the adapter opens it and
    /// answers with [`SettingsInput::PathPicked`].
    ///
    /// The tags page's icon dialog comes the same way (its operation IDs are of its own
    /// range, [`TagsPage::owns_dialog`]), and its answer as well.
    pub fn take_path_dialog_request(&mut self) -> Option<PathDialogRequest> {
        self.settings
            .take_path_dialog_request()
            .or_else(|| self.tags_page.take_dialog_request())
    }

    /// Why the last preference save failed; `None` after one that succeeded. A
    /// failed save never undoes the change of the running session.
    pub fn prefs_error(&self) -> Option<&str> {
        self.prefs_error.as_deref()
    }

    /// The preferences this runtime stores: the current theme, palette, language, motion,
    /// and (once completed/dismissed) `tutorialCompleted: true`.
    pub fn prefs(&self) -> Prefs {
        let prefs = Prefs::default()
            .with_theme(self.theme)
            .with_palette(self.palette)
            .with_language(self.language)
            .with_motion(self.motion);
        if self.tutorial_completed {
            prefs.with_tutorial_completed(true)
        } else {
            prefs
        }
    }

    /// Whether `ticket` was issued directly by [`AppRuntime`].
    fn owns_runtime_ticket(ticket: Ticket) -> bool {
        (RUNTIME_TICKET_BASE..SETTINGS_TICKET_BASE).contains(&ticket.0)
    }

    fn next_runtime_ticket(&mut self) -> Ticket {
        self.last_runtime_ticket = self.last_runtime_ticket.wrapping_add(1);
        Ticket(RUNTIME_TICKET_BASE + self.last_runtime_ticket)
    }

    /// Hands `input` to the library model and wraps what it asks for.
    fn feed_library(&mut self, input: LibraryInput, effects: &mut Vec<RuntimeEffect>) {
        // A restored or cleared library may repeat a `(tag_id, version)` of the old one
        // with other bytes (both count from 1 per library), so the icons go with it.
        let replaces_icons = matches!(
            input,
            LibraryInput::Reset(LibraryReset::Restored | LibraryReset::Cleared)
                | LibraryInput::EndMaintenance {
                    reset: Some(LibraryReset::Restored | LibraryReset::Cleared),
                    ..
                }
        );
        if replaces_icons {
            self.reset_tag_icons();
        }
        // Every reset may have rewritten tags or definitions: the tags page reads again.
        let resets = matches!(
            input,
            LibraryInput::Reset(_) | LibraryInput::EndMaintenance { reset: Some(_), .. }
        );
        if resets {
            self.feed_tags_page(TagsInput::LibraryReset, effects);
        }
        effects.extend(
            self.library
                .handle(input)
                .into_iter()
                .map(|effect| match effect {
                    LibraryEffect::Query(effect) => RuntimeEffect::Query(effect),
                    effect => RuntimeEffect::Library(effect),
                }),
        );
        // After the reset above: the queue the reset drops is not sent when the
        // barrier comes down, and a write asked meanwhile is held back by it.
        let maintenance = self.library.maintenance_active();
        if maintenance != self.tags_page.maintenance() {
            self.feed_tags_page(TagsInput::Maintenance(maintenance), effects);
        }
    }

    /// Runs what the selection asked for and brings it in line with the library: its
    /// reads go to the query model in this turn, it is told the query's state before
    /// it gets the answers that came with it, and whatever that makes it ask for is
    /// run as well.
    fn drive_selection(
        &mut self,
        mut pending: Vec<SelectionEffect>,
        effects: &mut Vec<RuntimeEffect>,
    ) {
        loop {
            for effect in std::mem::take(&mut pending) {
                let read = match effect {
                    SelectionEffect::ReadIdRange { ticket, start, end } => {
                        QueryInput::ReadIdRange { ticket, start, end }
                    }
                    SelectionEffect::KeepSessionAlive { ticket, session_id } => {
                        QueryInput::KeepSessionAlive { ticket, session_id }
                    }
                    SelectionEffect::KeepAliveTimer { token, delay } => {
                        effects.push(RuntimeEffect::SelectionKeepAlive { token, delay });
                        continue;
                    }
                };
                self.feed_library(LibraryInput::Query(read), effects);
            }
            if self.library.is_disposed() {
                self.selection.handle(SelectionInput::Dispose);
            }
            // The epochs first: an answer that a refresh overtook belongs to a read
            // the selection has forgotten by then.
            let snapshot = query_snapshot(&self.library);
            pending.extend(self.selection.handle(SelectionInput::Sync(snapshot)));
            for event in self.library.take_query_events() {
                let input = match event {
                    QueryEvent::IdRangeRead { ticket, result } if Selection::owns(ticket) => {
                        SelectionInput::IdRangeRead { ticket, result }
                    }
                    QueryEvent::SessionKeptAlive { ticket, result } if Selection::owns(ticket) => {
                        SelectionInput::SessionKeptAlive { ticket, result }
                    }
                    other => {
                        self.query_events.push(other);
                        continue;
                    }
                };
                pending.extend(self.selection.handle(input));
            }
            if pending.is_empty() {
                break;
            }
        }
    }

    /// Hands `input` to the library model, then to the selection what changed for it.
    fn library_input(&mut self, input: LibraryInput) -> Vec<RuntimeEffect> {
        let mut effects = Vec::new();
        self.library_step(input, &mut effects);
        effects
    }

    /// [`Self::library_input`] into effects that are being collected.
    fn library_step(&mut self, input: LibraryInput, effects: &mut Vec<RuntimeEffect>) {
        self.feed_library(input, effects);
        self.drive_selection(Vec::new(), effects);
        // A reply may have been the library refresh the startup scan waits for.
        self.settle_startup_scan();
        self.sync_tag_list(effects);
    }

    fn feed_bulk(&mut self, input: BulkInput) -> Vec<BulkEffect> {
        let env = BulkEnv {
            library: &self.library,
            selection: &self.selection,
            settings_open: self.view == View::Settings,
        };
        self.bulk.handle(input, env)
    }

    fn feed_lightbox(&mut self, input: LightboxInput) -> Vec<LightboxEffect> {
        self.lightbox.handle(
            input,
            LightboxEnv {
                library: &self.library,
            },
        )
    }

    /// Runs what the bulk model and the lightbox model asked for and brings both in
    /// line with the library and the selection, until neither asks for anything
    /// more: their commands for the library and the selection are applied in this
    /// turn, each gets the answers to its own tickets and every commit in the order
    /// they were published, and then both look at their neighbours again. The
    /// library's other answers are kept for [`Self::take_library_events`], the
    /// query's for [`Self::take_query_events`].
    fn drive_models(
        &mut self,
        mut bulk: Vec<BulkEffect>,
        mut lightbox: Vec<LightboxEffect>,
        effects: &mut Vec<RuntimeEffect>,
    ) {
        loop {
            let mut settings_fed = false;
            for effect in std::mem::take(&mut bulk) {
                match effect {
                    BulkEffect::Library(input) => self.library_step(*input, effects),
                    BulkEffect::Selection(input) => {
                        let asked = self.selection.handle(input);
                        self.drive_selection(asked, effects);
                    }
                    BulkEffect::LoadSummaries(load) => {
                        effects.push(RuntimeEffect::BulkSummaries(load));
                    }
                }
            }
            for effect in std::mem::take(&mut lightbox) {
                match effect {
                    LightboxEffect::Library(input) => self.library_step(*input, effects),
                }
            }
            if self.library.is_disposed() {
                self.feed_bulk(BulkInput::Dispose);
                self.feed_lightbox(LightboxInput::Dispose);
            }
            for event in self.library.take_events() {
                let ticket = match &event {
                    LibraryEvent::DetailsLoaded { ticket, .. }
                    | LibraryEvent::MutationSettled { ticket, .. }
                    | LibraryEvent::Refreshed { ticket, .. }
                    | LibraryEvent::VocabularySettled { ticket, .. }
                    | LibraryEvent::Idle { ticket }
                    | LibraryEvent::MaintenanceReady { ticket }
                    | LibraryEvent::MaintenanceRejected { ticket, .. } => Some(*ticket),
                    LibraryEvent::Committed(_) => None,
                };
                if ticket.is_some_and(Self::owns_runtime_ticket) {
                    if let LibraryEvent::MutationSettled { ticket, result } = event {
                        let before = self.pending_favorites.len();
                        self.pending_favorites
                            .retain(|_, (pending, _)| *pending != ticket);
                        let is_latest = self.pending_favorites.len() < before;
                        if is_latest && result.is_err() {
                            self.favorite_failed = true;
                        }
                    }
                    continue;
                }
                if ticket.is_some_and(Bulk::owns) {
                    bulk.extend(self.feed_bulk(BulkInput::Library(event)));
                    continue;
                }
                if ticket.is_some_and(Lightbox::owns) {
                    lightbox.extend(self.feed_lightbox(LightboxInput::Library(event)));
                    continue;
                }
                if ticket.is_some_and(Settings::owns) {
                    let asked = self.settings.handle(SettingsInput::Library(event));
                    self.run_settings(asked, effects);
                    settings_fed = true;
                    continue;
                }
                if let LibraryEvent::Committed(commit) = &event {
                    bulk.extend(self.feed_bulk(BulkInput::Committed(commit.clone())));
                    lightbox.extend(self.feed_lightbox(LightboxInput::Committed(commit.clone())));
                }
                self.library_events.push(event);
            }
            // The selection took its own answers; the lightbox model's are among the
            // rest.
            for event in std::mem::take(&mut self.query_events) {
                let ticket = match &event {
                    QueryEvent::AssetRead { ticket, .. }
                    | QueryEvent::PositionResolved { ticket, .. }
                    | QueryEvent::IdRangeRead { ticket, .. }
                    | QueryEvent::SessionKeptAlive { ticket, .. } => *ticket,
                };
                if Lightbox::owns(ticket) {
                    lightbox.extend(self.feed_lightbox(LightboxInput::Query(event)));
                } else {
                    self.query_events.push(event);
                }
            }
            bulk.extend(self.feed_bulk(BulkInput::Sync));
            lightbox.extend(self.feed_lightbox(LightboxInput::Sync));
            if bulk.is_empty() && lightbox.is_empty() && !settings_fed {
                break;
            }
        }
    }

    /// Hands `input` to the tag list and runs what it asks for: its Apply here, its
    /// pages and timer through the runner.
    fn feed_tag_list(&mut self, input: TagListInput, effects: &mut Vec<RuntimeEffect>) {
        for effect in self.tag_list.handle(input) {
            match effect {
                TagListEffect::ApplySearch(filter_input) => {
                    self.apply_tag_list_search(filter_input, effects);
                }
                effect => effects.push(RuntimeEffect::TagList(effect)),
            }
        }
    }

    /// `onApplySearch` of the tag list: `search.applyInput`. A valid input starts the
    /// query and the tag list waits for it; an invalid one is shown under the header
    /// and counts as applied, as the Solid submit returns without an error.
    fn apply_tag_list_search(&mut self, filter_input: String, effects: &mut Vec<RuntimeEffect>) {
        match self.search.handle(SearchCommand::ApplyInput(filter_input)) {
            Some(filters) => {
                self.tag_list_apply = true;
                effects.extend(
                    self.library_input(LibraryInput::Query(QueryInput::ApplyFilters(filters))),
                );
            }
            None => self.feed_tag_list(TagListInput::ApplySettled { ok: true }, effects),
        }
    }

    /// Gives the tag list the current known tags, and answers its Apply once the query
    /// is no longer pending: ok unless the query failed to start.
    fn sync_tag_list(&mut self, effects: &mut Vec<RuntimeEffect>) {
        let known_tags = self.library.known_tags().clone();
        self.feed_tag_list(TagListInput::SetVocabulary(known_tags), effects);
        if self.tag_list_apply && !self.library.query().query_pending() {
            self.tag_list_apply = false;
            let ok = self.library.query().load_error().is_none();
            self.feed_tag_list(TagListInput::ApplySettled { ok }, effects);
        }
    }

    /// Hands `input` to the tags page and applies what it asks of the runtime: its
    /// backend calls and timers through the runner, the vocabulary's refresh, the
    /// query's refresh and "Show in gallery" in this turn.
    fn feed_tags_page(&mut self, input: TagsInput, effects: &mut Vec<RuntimeEffect>) {
        for effect in self.tags_page.handle(input) {
            match effect {
                TagsEffect::Call(call) => effects.push(RuntimeEffect::TagsCall(call)),
                TagsEffect::Timer { token, delay } => {
                    effects.push(RuntimeEffect::TagsTimer { token, delay });
                }
                TagsEffect::DefinitionsChanged => self.library_step(
                    LibraryInput::Vocabulary(VocabularyInput::RefreshAfterDefinitionWrite {
                        ticket: None,
                    }),
                    effects,
                ),
                TagsEffect::RefreshTagQuery => {
                    // The core's sessions are stale through the general revision, but
                    // cached pages would show the old result until the next read.
                    let filters = self.library.query().filters();
                    if !filters.include.is_empty() || !filters.exclude.is_empty() {
                        self.library_step(LibraryInput::Query(QueryInput::Refresh), effects);
                    }
                }
                TagsEffect::ShowInGallery(name) => {
                    let input = serialize_tag_token(&name, false);
                    if let Some(filters) = self.search.handle(SearchCommand::ApplyInput(input)) {
                        self.library_step(
                            LibraryInput::Query(QueryInput::ApplyFilters(filters)),
                            effects,
                        );
                    }
                    self.close_settings();
                }
                TagsEffect::RenameTag { tag_id, from, to } => self.start_tag_operation(
                    tag_id,
                    SettingsCommand::RenameTag { tag_id, from, to },
                    effects,
                ),
                TagsEffect::DeleteTag { tag_id, name } => self.start_tag_operation(
                    tag_id,
                    SettingsCommand::DeleteTag { tag_id, name },
                    effects,
                ),
            }
        }
    }

    /// Starts a rename or delete of the tags page on the settings runner; a runner that
    /// another operation holds refuses it, and the page is told so.
    fn start_tag_operation(
        &mut self,
        tag_id: i64,
        command: SettingsCommand,
        effects: &mut Vec<RuntimeEffect>,
    ) {
        if self.settings.is_locked() {
            self.feed_tags_page(
                TagsInput::TagOperationEnded(TagOperationOutcome::Refused { tag_id }),
                effects,
            );
            return;
        }
        let asked = self.settings.handle(SettingsInput::Command(command));
        self.run_settings(asked, effects);
    }

    /// A rename or delete ended (after its identity reset, before the library is read
    /// again): a search that names a tag that is gone is cleared with a notice, and the
    /// tags page is told.
    fn tag_operation_ended(
        &mut self,
        outcome: TagOperationOutcome,
        effects: &mut Vec<RuntimeEffect>,
    ) {
        if let Some(name) = outcome.removed_name().map(str::to_owned) {
            if let Some(filters) = self.search.clear_removed_tag(&name) {
                self.library_step(
                    LibraryInput::Query(QueryInput::ApplyFilters(filters)),
                    effects,
                );
            }
        }
        self.feed_tags_page(TagsInput::TagOperationEnded(outcome), effects);
    }

    /// Tells the tags page whether it is the page shown.
    fn sync_tags_page(&mut self, effects: &mut Vec<RuntimeEffect>) {
        let shown = self.view == View::Settings && self.settings_page == SettingsSection::Tags;
        if shown != self.tags_page.is_visible() {
            let command = if shown {
                TagsCommand::Show
            } else {
                TagsCommand::Hide
            };
            self.feed_tags_page(TagsInput::Command(command), effects);
        }
    }

    fn close_settings(&mut self) {
        self.view = View::Gallery;
        self.highlight_scan = false;
        self.settings.page_left();
    }

    /// Forgets every icon and makes the next turn sync the model again, also when the
    /// vocabulary is the same one: a refresh that reads equal tags bumps no version.
    fn reset_tag_icons(&mut self) {
        self.tag_icons.handle(TagIconsInput::Reset);
        self.tag_icons_synced = u64::MAX;
    }

    /// Tells the icons model the vocabulary once it was replaced.
    fn sync_tag_icons(&mut self, effects: &mut Vec<RuntimeEffect>) {
        let version = self.library.vocabulary().version();
        if version == self.tag_icons_synced {
            return;
        }
        self.tag_icons_synced = version;
        let tags = Arc::clone(self.library.vocabulary().tags());
        effects.extend(
            self.tag_icons
                .handle(TagIconsInput::Sync(tags))
                .into_iter()
                .map(RuntimeEffect::TagIcons),
        );
    }

    fn refresh_library(&mut self) -> Vec<RuntimeEffect> {
        self.library_input(LibraryInput::Refresh { ticket: None })
    }

    fn refresh_scan_roots(&mut self) -> RuntimeEffect {
        RuntimeEffect::ListScanRoots(self.scan_roots_request.begin(&mut self.tokens))
    }

    /// Saves the preferences, one save at a time: a change while a save runs is saved
    /// after it, with the values current then, so an older save never lands last.
    fn save_prefs(&mut self) -> Vec<RuntimeEffect> {
        if self.prefs_saving {
            self.prefs_dirty = true;
            return Vec::new();
        }
        self.prefs_saving = true;
        vec![RuntimeEffect::SavePrefs(self.prefs())]
    }

    /// Ends the startup scan once the refreshes after it have answered: the settings
    /// runner's operation has ended (it shows the outcome in the scan section and
    /// releases its lock itself), or, when the refreshes are the runtime's own, the
    /// library and the roots have answered.
    fn settle_startup_scan(&mut self) {
        if !matches!(self.startup_scan, StartupScanPhase::Refreshing(_))
            || self.settings.startup_running()
        {
            return;
        }
        if self.startup_refresh_own
            && (self.library.refreshing() || self.scan_roots_request.is_pending())
        {
            return;
        }
        if let StartupScanPhase::Refreshing(outcome) = std::mem::take(&mut self.startup_scan) {
            self.startup_scan = StartupScanPhase::Finished(outcome);
        }
    }

    /// Hands `input` to the settings model and applies what it asks of the runtime.
    /// Whether the backfill of animation flags is on its way.
    pub fn animation_backfill_running(&self) -> bool {
        self.animation_backfill.is_running()
    }

    /// Asks for a run of the backfill of animation flags.
    fn request_animation_backfill(&mut self, effects: &mut Vec<RuntimeEffect>) {
        let step = self.animation_backfill.request();
        self.animation_backfill_step(step, effects);
    }

    fn animation_backfill_step(&mut self, step: BackfillStep, effects: &mut Vec<RuntimeEffect>) {
        match step {
            BackfillStep::Batch(cursor) => {
                effects.push(RuntimeEffect::BackfillAnimationFlags { cursor })
            }
            BackfillStep::Done { refresh: true } => effects.extend(self.refresh_library()),
            BackfillStep::Done { refresh: false } | BackfillStep::Wait => {}
        }
    }

    fn settings_input(&mut self, input: SettingsInput) -> Vec<RuntimeEffect> {
        let mut effects = Vec::new();
        // A scan or a restore that went through may leave rows without a flag.
        if let SettingsInput::Reply {
            reply: SettingsReply::Scanned(Ok(_)) | SettingsReply::BundleImported(Ok(_)),
            ..
        } = &input
        {
            self.request_animation_backfill(&mut effects);
        }
        let asked = self.settings.handle(input);
        self.run_settings(asked, &mut effects);
        effects
    }

    /// Applies the settings model's effects: its library commands in this turn, the
    /// scan roots it read, and its backend calls for the runner.
    fn run_settings(&mut self, asked: Vec<SettingsEffect>, effects: &mut Vec<RuntimeEffect>) {
        for effect in asked {
            match effect {
                SettingsEffect::Call(call) => effects.push(RuntimeEffect::Settings(call)),
                SettingsEffect::Library(input) => self.library_step(*input, effects),
                SettingsEffect::Roots(roots) => {
                    self.scan_roots = roots;
                    self.scan_roots_error = None;
                    // A listing of the runtime that is still out was asked for before
                    // the operation read this list: its answer must not replace it.
                    self.scan_roots_request.cancel();
                }
                SettingsEffect::RootAutoScanSaved { path, enabled } => {
                    for root in &mut self.scan_roots {
                        if root.path == path {
                            root.auto_scan_on_startup = enabled;
                        }
                    }
                }
                SettingsEffect::TagOperation(outcome) => self.tag_operation_ended(outcome, effects),
                SettingsEffect::ThumbnailsReplaced => self.thumbnail_flushes += 1,
            }
        }
        // The operation that ended may have been the startup scan, or its list of
        // roots the one the startup scan waited for.
        self.settle_startup_scan();
    }
}

impl Model for AppRuntime {
    type Input = RuntimeInput;
    type Effect = RuntimeEffect;

    fn handle(&mut self, input: RuntimeInput) -> Vec<RuntimeEffect> {
        let (mut effects, bulk, lightbox) = match input {
            RuntimeInput::Bulk(input) => (Vec::new(), self.feed_bulk(input), Vec::new()),
            RuntimeInput::Lightbox(command) => (
                Vec::new(),
                Vec::new(),
                self.feed_lightbox(LightboxInput::Command(command)),
            ),
            input => (self.apply(input), Vec::new(), Vec::new()),
        };
        // Whatever the input changed, the bulk model and the lightbox model look at
        // it in the same turn.
        self.drive_models(bulk, lightbox, &mut effects);
        self.sync_tags_page(&mut effects);
        self.sync_tag_icons(&mut effects);
        effects
    }
}

impl AppRuntime {
    /// Applies every input except the ones of the bulk model and the lightbox model.
    fn apply(&mut self, input: RuntimeInput) -> Vec<RuntimeEffect> {
        match input {
            // Handled by `Model::handle`.
            RuntimeInput::Bulk(_) | RuntimeInput::Lightbox(_) => Vec::new(),
            RuntimeInput::Start => {
                if self.started {
                    return Vec::new();
                }
                self.started = true;
                self.startup_scan = StartupScanPhase::Scanning;
                let progress = self.settings.begin_startup();
                let mut effects = self.refresh_library();
                effects.push(RuntimeEffect::ScanStartupRoots { progress });
                effects.push(self.refresh_scan_roots());
                effects.extend(self.save_prefs());
                // `createScanSettings` reads the video tools once, when the runtime is
                // made; here when it starts.
                effects.extend(
                    self.settings_input(SettingsInput::Command(SettingsCommand::LoadVideoTools)),
                );
                effects
            }
            RuntimeInput::OpenSettings => {
                self.view = View::Settings;
                Vec::new()
            }
            RuntimeInput::CloseSettings => {
                self.close_settings();
                Vec::new()
            }
            RuntimeInput::OpenFirstFolderSettings => {
                self.highlight_scan = true;
                self.settings_page = SettingsSection::Scan;
                self.view = View::Settings;
                Vec::new()
            }
            RuntimeInput::ShowSettingsPage(page) => {
                self.settings_page = page;
                Vec::new()
            }
            RuntimeInput::SetTheme(theme) => {
                if theme == self.theme {
                    return Vec::new();
                }
                self.theme = theme;
                self.save_prefs()
            }
            RuntimeInput::SetPalette(palette) => {
                if palette == self.palette {
                    return Vec::new();
                }
                self.palette = palette;
                self.save_prefs()
            }
            RuntimeInput::SetLanguage(language) => {
                if language == self.language {
                    return Vec::new();
                }
                self.language = language;
                self.save_prefs()
            }
            RuntimeInput::SetMotionPreference(motion) => {
                if motion == self.motion {
                    return Vec::new();
                }
                self.motion = motion;
                self.save_prefs()
            }
            RuntimeInput::Tutorial(input) => {
                self.tutorial.handle(input);
                if matches!(input, TutorialInput::Dismiss) && !self.tutorial_completed {
                    self.tutorial_completed = true;
                    self.save_prefs()
                } else {
                    Vec::new()
                }
            }
            RuntimeInput::SetTileSize(size) => {
                self.tile_size = clamp_tile_size(size, self.tile_size);
                Vec::new()
            }
            RuntimeInput::Zoom(delta_y) => {
                self.tile_size = next_tile_size_by_wheel(self.tile_size, delta_y);
                Vec::new()
            }
            RuntimeInput::ToggleAssetFavorite(asset_id) => {
                let current = self
                    .pending_favorites
                    .get(&asset_id)
                    .map(|&(_, favorite)| favorite)
                    .or_else(|| {
                        self.library
                            .query()
                            .cached_asset(asset_id)
                            .map(|row| row.is_favorite)
                    })
                    .or_else(|| {
                        self.library
                            .cached_details(asset_id)
                            .map(|details| details.summary.is_favorite)
                    });
                let Some(current) = current else {
                    return Vec::new();
                };
                let favorite = !current;
                self.favorite_failed = false;
                let ticket = self.next_runtime_ticket();
                self.pending_favorites.insert(asset_id, (ticket, favorite));
                self.library_input(LibraryInput::Mutate {
                    ticket,
                    mutation: Mutation::SetFavorite { asset_id, favorite },
                })
            }
            RuntimeInput::RefreshLibrary => self.refresh_library(),
            RuntimeInput::Query(input) => self.library_input(LibraryInput::Query(input)),
            RuntimeInput::Library(input) => self.library_input(*input),
            RuntimeInput::Selection(input) => {
                let pending = self.selection.handle(input);
                let mut effects = Vec::new();
                self.drive_selection(pending, &mut effects);
                self.settle_startup_scan();
                effects
            }
            RuntimeInput::Search(command) => match self.search.handle(command) {
                Some(filters) => {
                    self.library_input(LibraryInput::Query(QueryInput::ApplyFilters(filters)))
                }
                None => Vec::new(),
            },
            RuntimeInput::Suggestions(input) => self
                .suggestions
                .handle(input)
                .into_iter()
                .map(RuntimeEffect::Suggest)
                .collect(),
            RuntimeInput::TagList(input) => {
                let mut effects = Vec::new();
                let known_tags = self.library.known_tags().clone();
                self.feed_tag_list(TagListInput::SetVocabulary(known_tags), &mut effects);
                self.feed_tag_list(input, &mut effects);
                effects
            }
            RuntimeInput::TagIcons(input) => self
                .tag_icons
                .handle(input)
                .into_iter()
                .map(RuntimeEffect::TagIcons)
                .collect(),
            RuntimeInput::Settings(SettingsInput::PathPicked { op, result })
                if TagsPage::owns_dialog(op) =>
            {
                let mut effects = Vec::new();
                self.feed_tags_page(TagsInput::IconPicked { op, result }, &mut effects);
                effects
            }
            RuntimeInput::Settings(SettingsInput::Command(
                SettingsCommand::ExportCsv
                | SettingsCommand::ImportCsv
                | SettingsCommand::ExportDbBundle
                | SettingsCommand::ImportDbBundle,
            )) if self.tags_page.dialog_pending() => {
                // The adapter keeps one file dialog at a time.
                Vec::new()
            }
            RuntimeInput::Settings(input) => self.settings_input(input),
            RuntimeInput::TagsPage(TagsInput::Command(TagsCommand::ChooseIcon))
                if self.settings.may_ask_for_path() =>
            {
                Vec::new()
            }
            RuntimeInput::TagsPage(input) => {
                let mut effects = Vec::new();
                self.feed_tags_page(input, &mut effects);
                effects
            }
            RuntimeInput::RefreshScanRoots => vec![self.refresh_scan_roots()],
            RuntimeInput::ScanRootsLoaded { token, result } => {
                if !self.scan_roots_request.finish(token) {
                    return Vec::new();
                }
                match result {
                    Ok(roots) => {
                        self.scan_roots = roots;
                        self.scan_roots_error = None;
                    }
                    Err(error) => self.scan_roots_error = Some(error),
                }
                self.settle_startup_scan();
                Vec::new()
            }
            RuntimeInput::StartupScanFinished { result } => {
                if !matches!(self.startup_scan, StartupScanPhase::Scanning) {
                    return Vec::new();
                }
                let mut effects = Vec::new();
                // The settings runner's operation asks for the refreshes its answer
                // calls for and ends once they answered.
                let by_runner = self.settings.startup_running();
                let asked = self.settings.startup_scanned(&result);
                let outcome = match result {
                    Ok(None) => StartupScanOutcome::NoWork,
                    Ok(Some(summary)) => StartupScanOutcome::Scanned(summary),
                    Err(error) => StartupScanOutcome::Failed(error),
                };
                let refreshes = !matches!(outcome, StartupScanOutcome::NoWork);
                self.startup_scan = StartupScanPhase::Refreshing(outcome);
                if !by_runner && refreshes {
                    // Another operation held the runner at start: the same refreshes,
                    // without a line of the scan section.
                    self.startup_refresh_own = true;
                    effects.extend(self.refresh_library());
                    effects.push(self.refresh_scan_roots());
                }
                self.run_settings(asked, &mut effects);
                // After the refreshes: rows the launch left without a flag.
                self.request_animation_backfill(&mut effects);
                effects
            }
            RuntimeInput::AnimationBackfilled { result } => {
                let mut effects = Vec::new();
                let step = self.animation_backfill.answered(&result);
                self.animation_backfill_step(step, &mut effects);
                effects
            }
            RuntimeInput::PrefsSaved { result } => {
                self.prefs_saving = false;
                self.prefs_error = result.err();
                if std::mem::take(&mut self.prefs_dirty) {
                    self.save_prefs()
                } else {
                    Vec::new()
                }
            }
        }
    }
}

/// What the selection is told of the library: the query's epochs, session and total,
/// and the identity epoch of the tag state.
fn query_snapshot(library: &Library) -> QuerySnapshot {
    let query = library.query();
    QuerySnapshot {
        query_epoch: query.query_epoch(),
        identity_epoch: library.tags().epoch(),
        failure_epoch: query.page_failure_epoch(),
        session_id: query.session_id(),
        total: query.total(),
    }
}

/// Runs the runtime's effects through the backend port and the preference store.
pub struct RuntimeRunner {
    backend: Arc<dyn Backend>,
    prefs: Arc<dyn PrefsStore>,
    /// The search index of the known tags, built again only for a new vocabulary.
    suggestion_index: Arc<SuggestionIndexCache>,
}

impl RuntimeRunner {
    pub fn new(backend: Arc<dyn Backend>, prefs: Arc<dyn PrefsStore>) -> Self {
        Self {
            backend,
            prefs,
            suggestion_index: Arc::new(SuggestionIndexCache::new()),
        }
    }
}

/// The input that hands a settings operation's backend result back to it.
fn reply<T: 'static>(
    op: OperationId,
    wrap: fn(BackendResult<T>) -> SettingsReply,
) -> impl FnOnce(BackendResult<T>) -> RuntimeInput + Send + 'static {
    move |result| {
        RuntimeInput::Settings(SettingsInput::Reply {
            op,
            reply: wrap(result),
        })
    }
}

impl RuntimeRunner {
    /// Forwards the backend's progress to the settings operation `op` until the
    /// subscription is dropped.
    fn forward_progress(
        &self,
        op: OperationId,
        dispatch: &Dispatch<RuntimeInput>,
    ) -> progress::ProgressSubscription {
        progress::forward(self.backend.as_ref(), dispatch.sender(), move |progress| {
            RuntimeInput::Settings(SettingsInput::Progress { op, progress })
        })
    }

    /// Runs a backend call of a settings operation. A call that reports progress is
    /// subscribed first; the subscription ends when the call returns, before its
    /// reply is sent.
    fn run_settings_call(&self, call: SettingsCall, dispatch: &Dispatch<RuntimeInput>) {
        let subscription = call
            .progress()
            .map(|op| self.forward_progress(op, dispatch));
        let backend = Arc::clone(&self.backend);
        match call {
            SettingsCall::AddFolders { op, paths } => dispatch.call(
                "add_scan_root",
                move || {
                    let previous = backend
                        .list_scan_roots()?
                        .into_iter()
                        .map(|root| root.path)
                        .collect();
                    for path in paths {
                        backend.add_scan_root(path)?;
                    }
                    let roots = backend.list_scan_roots()?;
                    Ok(FolderAddition { previous, roots })
                },
                reply(op, SettingsReply::FoldersAdded),
            ),
            SettingsCall::SetAutoScan { op, path, enabled } => dispatch.call(
                "set_scan_root_auto_scan",
                move || backend.set_scan_root_auto_scan(path, enabled),
                reply(op, SettingsReply::AutoScanSaved),
            ),
            SettingsCall::Rescan { op, path } => dispatch.call(
                "scan",
                move || {
                    let _subscription = subscription;
                    match path {
                        Some(path) => backend.scan_folder(path),
                        None => backend.rescan_all_roots(),
                    }
                },
                reply(op, SettingsReply::Scanned),
            ),
            SettingsCall::RemoveRoot { op, path } => dispatch.call(
                "remove_scan_root",
                move || {
                    backend.remove_scan_root(path).map(|summary| RemovedRoot {
                        assets: summary.removed_assets,
                        thumbnails: summary.removed_thumbnails,
                    })
                },
                reply(op, SettingsReply::RootRemoved),
            ),
            SettingsCall::RenderThumbnails { op, mode } => dispatch.call(
                "thumbnail render",
                move || {
                    let _subscription = subscription;
                    let summary = match mode {
                        ThumbnailRender::FailedOnly => backend.render_failed_thumbnails(),
                        ThumbnailRender::All => backend.render_all_thumbnails(),
                        ThumbnailRender::Rerender => backend.rerender_video_thumbnails(),
                    };
                    summary.map(|summary| ThumbnailCounts::from(&summary))
                },
                reply(op, SettingsReply::Thumbnails),
            ),
            SettingsCall::ClearLibrary { op } => dispatch.call(
                "clear_library_data",
                move || {
                    let _subscription = subscription;
                    backend.clear_library_data().map(|summary| ClearedLibrary {
                        assets: summary.removed_assets,
                        roots: summary.removed_roots,
                        thumbnails: summary.removed_thumbnails,
                    })
                },
                reply(op, SettingsReply::Cleared),
            ),
            SettingsCall::ListRoots { op } => dispatch.call(
                "list_scan_roots",
                move || backend.list_scan_roots(),
                reply(op, SettingsReply::RootsListed),
            ),
            SettingsCall::CancelThumbnailRender { render } => dispatch.call(
                "cancel_render_all_thumbnails",
                move || backend.cancel_render_all_thumbnails(),
                move |result| {
                    RuntimeInput::Settings(SettingsInput::ThumbnailCancelAnswered {
                        render,
                        result,
                    })
                },
            ),
            SettingsCall::LoadVideoTools => dispatch.call(
                "get_video_tool_status",
                move || {
                    backend
                        .get_video_tool_status()
                        .map(|status| VideoTools::from(&status))
                },
                |result| RuntimeInput::Settings(SettingsInput::VideoToolsLoaded(result)),
            ),
            SettingsCall::ExportCsv { op, path } => dispatch.call(
                "export_tags_csv",
                move || {
                    backend
                        .export_tags_csv(path)
                        .map(|summary| CsvExported::from(&summary))
                },
                reply(op, SettingsReply::CsvExported),
            ),
            SettingsCall::RenameTag { op, tag_id, name } => dispatch.call(
                "rename_tag",
                move || backend.rename_tag(tag_id, name),
                reply(op, SettingsReply::TagRenamed),
            ),
            SettingsCall::DeleteTag { op, tag_id } => dispatch.call(
                "delete_tag",
                move || backend.delete_tag(tag_id),
                reply(op, SettingsReply::TagDeleted),
            ),
            SettingsCall::ImportCsv { op, path } => dispatch.call(
                "import_tags_csv",
                move || {
                    backend
                        .import_tags_csv(path)
                        .map(|summary| CsvImported::from(&summary))
                },
                reply(op, SettingsReply::CsvImported),
            ),
            SettingsCall::ExportBundle { op, path } => dispatch.call(
                "export_db_bundle",
                move || {
                    backend
                        .export_db_bundle(path)
                        .map(|summary| BundleCounts::from(&summary))
                },
                reply(op, SettingsReply::BundleExported),
            ),
            SettingsCall::InspectBundle { op, path } => dispatch.call(
                "inspect_db_bundle",
                move || backend.inspect_db_bundle(path).map(BundleInspection::from),
                reply(op, SettingsReply::BundleInspected),
            ),
            SettingsCall::ImportBundle { op, path, mappings } => dispatch.call(
                "import_db_bundle",
                move || {
                    backend
                        .import_db_bundle(path, mappings)
                        .map(|summary| BundleCounts::from(&summary))
                },
                reply(op, SettingsReply::BundleImported),
            ),
            SettingsCall::FindDuplicates { op } => dispatch.call(
                "find_duplicate_assets",
                move || {
                    let _subscription = subscription;
                    backend.find_duplicate_assets().map(DuplicateScan::from)
                },
                reply(op, SettingsReply::DuplicatesFound),
            ),
            SettingsCall::ApplyDuplicates { op, input } => dispatch.call(
                "apply_duplicate_resolution_batch",
                move || {
                    backend
                        .apply_duplicate_resolution_batch(input)
                        .map(|summary| AppliedDuplicates::from(&summary))
                },
                reply(op, SettingsReply::DuplicatesApplied),
            ),
            SettingsCall::RescanDuplicates { op } => dispatch.call(
                "find_duplicate_assets",
                move || backend.find_duplicate_assets().map(DuplicateScan::from),
                reply(op, SettingsReply::DuplicatesRescanned),
            ),
        }
    }
}

impl Runner<AppRuntime> for RuntimeRunner {
    fn run(&mut self, effect: RuntimeEffect, dispatch: &Dispatch<RuntimeInput>) {
        match effect {
            RuntimeEffect::Query(effect) => {
                run_query_effect(&self.backend, effect, dispatch, RuntimeInput::Query);
            }
            RuntimeEffect::Library(effect) => {
                run_library_effect(&self.backend, effect, dispatch, RuntimeInput::library);
            }
            RuntimeEffect::Suggest(effect) => {
                run_suggestion_effect(
                    &self.suggestion_index,
                    effect,
                    dispatch,
                    RuntimeInput::Suggestions,
                );
            }
            RuntimeEffect::TagIcons(effect) => {
                run_tag_icons_effect(&self.backend, effect, dispatch, RuntimeInput::TagIcons);
            }
            RuntimeEffect::TagList(effect) => match effect {
                TagListEffect::LoadPage {
                    token,
                    query,
                    offset,
                    limit,
                } => {
                    let backend = Arc::clone(&self.backend);
                    dispatch.call(
                        "list_tags",
                        move || backend.list_tags(query, offset, limit),
                        move |result| {
                            RuntimeInput::TagList(TagListInput::PageLoaded { token, result })
                        },
                    );
                }
                TagListEffect::ClickTimer { token, delay } => {
                    dispatch.after(
                        delay,
                        RuntimeInput::TagList(TagListInput::ClickTimerFired(token)),
                    );
                }
                // The runtime applies the search itself (`AppRuntime::feed_tag_list`).
                TagListEffect::ApplySearch(_) => {}
            },
            RuntimeEffect::SelectionKeepAlive { token, delay } => {
                dispatch.after(
                    delay,
                    RuntimeInput::Selection(SelectionInput::KeepAliveDue(token)),
                );
            }
            RuntimeEffect::BulkSummaries(load) => {
                let backend = Arc::clone(&self.backend);
                let ids = load.ids.clone();
                dispatch.call(
                    "get_asset_summaries_by_ids",
                    move || backend.get_asset_summaries_by_ids(ids),
                    move |result| RuntimeInput::Bulk(BulkInput::SummariesLoaded { load, result }),
                );
            }
            RuntimeEffect::ListScanRoots(token) => {
                let backend = Arc::clone(&self.backend);
                dispatch.call(
                    "list_scan_roots",
                    move || backend.list_scan_roots(),
                    move |result| RuntimeInput::ScanRootsLoaded { token, result },
                );
            }
            RuntimeEffect::ScanStartupRoots { progress } => {
                // Subscribed before the call, so no event of the scan is missed.
                let subscription = progress.map(|op| self.forward_progress(op, dispatch));
                let backend = Arc::clone(&self.backend);
                dispatch.call(
                    "scan_startup_roots",
                    move || {
                        let _subscription = subscription;
                        backend.scan_startup_roots()
                    },
                    |result| RuntimeInput::StartupScanFinished { result },
                );
            }
            RuntimeEffect::BackfillAnimationFlags { cursor } => {
                let backend = Arc::clone(&self.backend);
                dispatch.call(
                    "backfill_animation_flags",
                    move || backend.backfill_animation_flags(cursor),
                    |result| RuntimeInput::AnimationBackfilled { result },
                );
            }
            RuntimeEffect::Settings(call) => self.run_settings_call(call, dispatch),
            RuntimeEffect::TagsCall(call) => {
                run_tags_call(&self.backend, call, dispatch, RuntimeInput::TagsPage);
            }
            RuntimeEffect::TagsTimer { token, delay } => {
                dispatch.after(delay, RuntimeInput::TagsPage(TagsInput::TimerFired(token)));
            }
            RuntimeEffect::SavePrefs(prefs) => {
                let store = Arc::clone(&self.prefs);
                dispatch.call(
                    "save preferences",
                    move || Ok(store.save(&prefs).map_err(|error| error.to_string())),
                    |result: BackendResult<Result<(), String>>| RuntimeInput::PrefsSaved {
                        result: result.unwrap_or_else(|error| Err(error.text().to_owned())),
                    },
                );
            }
        }
    }
}
