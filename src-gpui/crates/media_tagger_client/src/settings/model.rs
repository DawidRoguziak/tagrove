//! The settings model (`createSettings`, `createSettingsOperationRunner`,
//! `createScanSettings`, `createDangerZoneSettings`): the exclusive operation runner
//! and the operations of the scan, thumbnail and danger-zone sections. The operations
//! of the import/export and duplicate sections are in [`data`], on the same runner.
//!
//! # The runner
//!
//! One operation runs at a time. A command that starts one while another runs is
//! refused in the same turn, without a backend call and without changing anything
//! ([`Settings::is_locked`] is the synchronous lock of `operationLock`). An operation
//! marks its section as loading with its pending line, and, for the long ones, the
//! runner subscribes to the progress stream before the call is made
//! ([`SettingsCall::progress`]); the section accepts only the operation's own phases
//! ([`PhaseFilter`]) and only while the operation runs. Success is decided from the
//! command's result alone, never from a progress phase. A failure shows the
//! operation's error prefix with the backend's text.
//!
//! An operation ends after the refreshes its result calls for (the library, the scan
//! roots, or both): only then is its summary shown and the lock released. After a
//! success a failed refresh becomes the operation's error, as an `await` that rejects
//! does in the Solid action; after a failure the refreshes run for what may already
//! have been committed, and the original error stays.
//!
//! The startup scan is an operation of the runner as well: the runtime begins it at
//! start ([`Settings::begin_startup`]) and hands it the scan's answer
//! ([`Settings::startup_scanned`]). It then ends as a manual rescan does, after the
//! refreshes its result calls for; until then every other operation is refused.
//!
//! # Embedding
//!
//! The runtime owns the model. Library refreshes and the mutation barrier of "clear
//! library" are [`SettingsEffect::Library`] inputs the runtime applies in the same
//! turn; their answers come back as [`SettingsInput::Library`] for the tickets of
//! this model's range ([`Settings::owns`]). The scan roots belong to the runtime:
//! the model hands it every canonical list it read ([`SettingsEffect::Roots`]). The
//! folder dialog is the adapter's: [`Settings::take_folder_picker_request`] asks for
//! it and [`SettingsInput::FoldersPicked`] answers. The file dialogs of import and
//! export are the adapter's as well ([`Settings::take_path_dialog_request`],
//! [`SettingsInput::PathPicked`]).

use std::collections::VecDeque;

use media_tagger_core::models::{
    DbRootMapping, DeleteTagSummary, DuplicateGroup, DuplicateResolutionBatchInput,
    RenameTagSummary, ScanProgress, ScanRoot, ScanSummary, VideoToolStatus,
};

use super::{
    duplicates::{AppliedDuplicates, DuplicateChange, DuplicateScan, PendingDuplicateDelete},
    navigation::SettingsSection,
    progress::{PhaseFilter, ThumbnailCounts},
    scan::{added_paths, normalize_folder_selection},
    status::{OperationSection, ProgressEvent, SectionStatus, StatusMessage},
    tags::TagOperationOutcome,
    transfer::{BundleCounts, BundleInspection, CsvExported, CsvImported, PathDialogRequest},
};
use crate::{
    backend::BackendResult,
    i18n::Params,
    library::{LibraryEvent, LibraryInput, LibraryReset, RefreshError, Ticket},
    lightbox::LIGHTBOX_TICKET_BASE,
    model::Model,
};

mod data;
mod tag_ops;

/// The first ticket of the settings model's library commands. Its range ends where the
/// lightbox model's begins.
pub const SETTINGS_TICKET_BASE: u64 = 1 << 59;

/// Identifies one operation of the runner; replies and progress of another are
/// dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OperationId(u64);

impl OperationId {
    pub fn value(self) -> u64 {
        self.0
    }

    /// An ID of a range another model of the settings owns (the tags page's dialogs).
    pub(crate) const fn from_value(value: u64) -> Self {
        Self(value)
    }
}

/// What the sections ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsCommand {
    /// "Choose folder": the folder dialog, then every chosen folder added.
    PickFolder,
    /// The startup-scan switch of a root.
    SetAutoScan {
        path: String,
        enabled: bool,
    },
    RescanRoot(String),
    RescanAll,
    /// "Remove" on a root: opens the confirmation.
    RequestRemoveRoot(String),
    CancelRemoveRoot,
    ConfirmRemoveRoot,
    RenderAllThumbnails,
    RenderFailedThumbnails,
    /// "Render video and GIF thumbnails again": opens the confirmation.
    RequestRerenderVideoThumbnails,
    CancelRerenderVideoThumbnails,
    /// "Confirm" of the re-render confirmation: renders every video and GIF thumbnail
    /// again, on the runner like "Render all".
    RerenderVideoThumbnails,
    /// "Stop thumbnail render": outside the runner, for the render that runs.
    CancelThumbnailRender,
    OpenClearConfirm,
    CloseClearConfirm,
    /// "YES" in the clear confirmation.
    ConfirmClear,
    /// Reads whether ffmpeg and ffprobe were found, once.
    LoadVideoTools,
    /// "Export tags (ZIP)": a save dialog, then the export.
    ExportCsv,
    /// "Import tags (ZIP or CSV)": a file dialog, then the import behind the mutation barrier.
    ImportCsv,
    /// "Export DB + thumbnails": a save dialog, then the backup.
    ExportDbBundle,
    /// "Import DB + thumbnails": chooses and inspects the archive, maps its roots and
    /// opens the overwrite confirmation.
    ImportDbBundle,
    CancelImportDbOverwrite,
    /// "Confirm" of the overwrite confirmation: the restore, behind the mutation
    /// barrier.
    ConfirmImportDbOverwrite,
    /// "Start" of the duplicate section: opens the resolver and scans.
    StartDuplicates,
    /// "Open resolver" on the last-scan card: opens the resolver with the last scan's
    /// groups without starting a new scan.
    OpenDuplicateDialog,
    /// "Rescan" of the resolver.
    RescanDuplicates,
    CloseDuplicateDialog,
    /// "Save all" of the resolver with its staged changes. A batch with a delete opens
    /// the delete confirmation instead of running.
    SaveDuplicateChanges(Vec<DuplicateChange>),
    CancelDuplicateDelete,
    ConfirmDuplicateDelete,
    /// Renames tag `tag_id` from `from` to `to` (merging it into the tag named `to`
    /// when there is one), behind the mutation barrier. The tags page asks for it once
    /// its own confirmation was given.
    RenameTag {
        tag_id: i64,
        from: String,
        to: String,
    },
    /// Deletes tag `tag_id` (named `name`) from every asset, behind the mutation
    /// barrier.
    DeleteTag {
        tag_id: i64,
        name: String,
    },
}

/// The folders "Choose folder" added: the roots before and after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderAddition {
    pub previous: Vec<String>,
    pub roots: Vec<ScanRoot>,
}

/// What removing a root removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemovedRoot {
    pub assets: usize,
    pub thumbnails: usize,
}

/// What clearing the library removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClearedLibrary {
    pub assets: usize,
    pub roots: usize,
    pub thumbnails: usize,
}

/// The answer of an operation's backend call.
#[derive(Debug, Clone)]
pub enum SettingsReply {
    FoldersAdded(BackendResult<FolderAddition>),
    AutoScanSaved(BackendResult<()>),
    Scanned(BackendResult<ScanSummary>),
    RootRemoved(BackendResult<RemovedRoot>),
    Thumbnails(BackendResult<ThumbnailCounts>),
    Cleared(BackendResult<ClearedLibrary>),
    RootsListed(BackendResult<Vec<ScanRoot>>),
    /// The rows a CSV export wrote.
    CsvExported(BackendResult<CsvExported>),
    CsvImported(BackendResult<CsvImported>),
    BundleExported(BackendResult<BundleCounts>),
    BundleInspected(BackendResult<BundleInspection>),
    BundleImported(BackendResult<BundleCounts>),
    DuplicatesFound(BackendResult<DuplicateScan>),
    DuplicatesApplied(BackendResult<AppliedDuplicates>),
    /// The duplicate scan that follows a batch.
    DuplicatesRescanned(BackendResult<DuplicateScan>),
    TagRenamed(BackendResult<RenameTagSummary>),
    TagDeleted(BackendResult<DeleteTagSummary>),
}

/// Whether ffmpeg and ffprobe were found (`VideoToolStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoTools {
    pub ffmpeg: bool,
    pub ffprobe: bool,
}

impl From<&VideoToolStatus> for VideoTools {
    fn from(status: &VideoToolStatus) -> Self {
        Self {
            ffmpeg: status.ffmpeg_available,
            ffprobe: status.ffprobe_available,
        }
    }
}

/// Commands, the dialog's answer, progress and backend replies.
#[derive(Debug)]
pub enum SettingsInput {
    Command(SettingsCommand),
    /// The folder dialog of `op` closed: the chosen paths, `None` when cancelled, or
    /// why it could not open.
    FoldersPicked {
        op: OperationId,
        result: Result<Option<Vec<String>>, String>,
    },
    /// The file dialog of `op` closed: the chosen path, `None` when cancelled, or why
    /// it could not open.
    PathPicked {
        op: OperationId,
        result: Result<Option<String>, String>,
    },
    /// A progress event that arrived while `op` was subscribed.
    Progress {
        op: OperationId,
        progress: ScanProgress,
    },
    Reply {
        op: OperationId,
        reply: SettingsReply,
    },
    /// `cancel_render_all_thumbnails` answered for the render `render`.
    ThumbnailCancelAnswered {
        render: OperationId,
        result: BackendResult<bool>,
    },
    VideoToolsLoaded(BackendResult<VideoTools>),
    /// An answer of the library to a command of this model.
    Library(LibraryEvent),
}

/// Which bulk thumbnail render a call runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbnailRender {
    /// `render_all_thumbnails`.
    All,
    /// `render_failed_thumbnails`.
    FailedOnly,
    /// `rerender_video_thumbnails`: every video and GIF thumbnail again.
    Rerender,
}

/// A backend call for the runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsCall {
    /// `list_scan_roots`, `add_scan_root` for each path, `list_scan_roots`;
    /// answered with [`SettingsReply::FoldersAdded`].
    AddFolders {
        op: OperationId,
        paths: Vec<String>,
    },
    SetAutoScan {
        op: OperationId,
        path: String,
        enabled: bool,
    },
    /// `scan_folder(path)`, or `rescan_all_roots` without one.
    Rescan {
        op: OperationId,
        path: Option<String>,
    },
    RemoveRoot {
        op: OperationId,
        path: String,
    },
    /// `render_all_thumbnails`, `render_failed_thumbnails` or
    /// `rerender_video_thumbnails`.
    RenderThumbnails {
        op: OperationId,
        mode: ThumbnailRender,
    },
    ClearLibrary {
        op: OperationId,
    },
    ListRoots {
        op: OperationId,
    },
    CancelThumbnailRender {
        render: OperationId,
    },
    LoadVideoTools,
    /// `export_tags_csv`; answered with [`SettingsReply::CsvExported`].
    ExportCsv {
        op: OperationId,
        path: String,
    },
    /// `import_tags_csv`, behind the mutation barrier.
    ImportCsv {
        op: OperationId,
        path: String,
    },
    /// `export_db_bundle`.
    ExportBundle {
        op: OperationId,
        path: String,
    },
    /// `inspect_db_bundle`.
    InspectBundle {
        op: OperationId,
        path: String,
    },
    /// `import_db_bundle`, behind the mutation barrier.
    ImportBundle {
        op: OperationId,
        path: String,
        mappings: Vec<DbRootMapping>,
    },
    /// `find_duplicate_assets`, with its progress.
    FindDuplicates {
        op: OperationId,
    },
    /// `apply_duplicate_resolution_batch`.
    ApplyDuplicates {
        op: OperationId,
        input: DuplicateResolutionBatchInput,
    },
    /// `find_duplicate_assets` after a batch; answered with
    /// [`SettingsReply::DuplicatesRescanned`]. Its progress is nobody's.
    RescanDuplicates {
        op: OperationId,
    },
    /// `rename_tag`, behind the mutation barrier.
    RenameTag {
        op: OperationId,
        tag_id: i64,
        name: String,
    },
    /// `delete_tag`, behind the mutation barrier.
    DeleteTag {
        op: OperationId,
        tag_id: i64,
    },
}

impl SettingsCall {
    /// The operation whose progress the runner subscribes to before the call.
    pub fn progress(&self) -> Option<OperationId> {
        match self {
            Self::Rescan { op, .. }
            | Self::RenderThumbnails { op, .. }
            | Self::ClearLibrary { op }
            | Self::FindDuplicates { op } => Some(*op),
            _ => None,
        }
    }
}

/// What the model asks of the runtime.
#[derive(Debug)]
pub enum SettingsEffect {
    /// A backend call for the runner.
    Call(SettingsCall),
    /// A command for the library, applied in the same turn. Boxed: a library input is
    /// several times the size of every other effect.
    Library(Box<LibraryInput>),
    /// The scan roots as the backend listed them.
    Roots(Vec<ScanRoot>),
    /// The startup-scan preference of `path` was saved.
    RootAutoScanSaved { path: String, enabled: bool },
    /// A tag rename or delete ended, after the identity reset it called for (when the
    /// barrier was granted) and before the library is read again: the tags page and the
    /// search follow it.
    TagOperation(TagOperationOutcome),
    /// A re-render of video and GIF thumbnails ended, whatever its result: files that
    /// keep their `thumb_version` token may have been replaced, so every decoded
    /// thumbnail picture is stale and the tiles must ask again.
    ThumbnailsReplaced,
}

/// The folder dialog an operation waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderPickerRequest {
    pub op: OperationId,
    /// The dialog's title (`settings.actions.dialogs.selectMediaFolder`).
    pub title_key: &'static str,
}

#[derive(Debug)]
enum Kind {
    Startup,
    PickFolder {
        selected: Vec<String>,
    },
    AutoScan {
        path: String,
        enabled: bool,
    },
    RemoveRoot,
    Rescan,
    Thumbnails {
        label_key: &'static str,
        mode: ThumbnailRender,
    },
    Clear {
        ticket: Ticket,
    },
    ExportCsv,
    /// The barrier's ticket and the chosen file, once the dialog answered.
    ImportCsv {
        barrier: Option<(Ticket, String)>,
    },
    ExportBundle,
    /// Choosing the archive of a restore and the folders of its roots.
    PickBundle {
        source: Option<String>,
        /// The roots that still need a folder.
        roots: VecDeque<String>,
        /// The root the open folder dialog asks about.
        mapping: Option<String>,
        mappings: Vec<DbRootMapping>,
    },
    RestoreBundle {
        ticket: Ticket,
        source: String,
        mappings: Vec<DbRootMapping>,
    },
    DuplicateScan,
    /// A batch with this many changes.
    ApplyDuplicates {
        changes: usize,
    },
    RenameTag {
        ticket: Ticket,
        tag_id: i64,
        from: String,
        to: String,
    },
    DeleteTag {
        ticket: Ticket,
        tag_id: i64,
        name: String,
    },
}

impl Kind {
    /// The name of the operation in the E2E probe (`operation.name`).
    const fn name(&self) -> &'static str {
        match self {
            Self::Startup => "startup-scan",
            Self::PickFolder { .. } => "add-folder",
            Self::AutoScan { .. } => "auto-scan",
            Self::RemoveRoot => "remove-root",
            Self::Rescan => "rescan",
            Self::Thumbnails { .. } => "thumbnails",
            Self::Clear { .. } => "clear-library",
            Self::ExportCsv => "export-csv",
            Self::ImportCsv { .. } => "import-csv",
            Self::ExportBundle => "export-backup",
            Self::PickBundle { .. } => "choose-backup",
            Self::RestoreBundle { .. } => "restore-backup",
            Self::DuplicateScan => "duplicate-scan",
            Self::ApplyDuplicates { .. } => "apply-duplicates",
            Self::RenameTag { .. } => "rename-tag",
            Self::DeleteTag { .. } => "delete-tag",
        }
    }
}

#[derive(Debug)]
enum Stage {
    /// Waiting for the runtime's answer of the startup scan.
    External,
    /// Waiting for the folder dialog.
    Dialog,
    /// Waiting for a file dialog of an import or export.
    PathDialog,
    /// Waiting for the mutation barrier.
    Barrier,
    /// Waiting for the backend call.
    Call,
    /// Waiting for the refreshes the result called for.
    Settling(Settling),
}

#[derive(Debug)]
struct Settling {
    library: Option<Ticket>,
    roots: bool,
    /// The duplicate scan after a batch is still out.
    duplicates: bool,
    /// A failed refresh becomes the operation's error (after a success).
    strict: bool,
    refresh_error: Option<String>,
    outcome: StatusMessage,
}

#[derive(Debug)]
struct Active {
    op: OperationId,
    kind: Kind,
    section: OperationSection,
    global: bool,
    filter: Option<PhaseFilter>,
    error_prefix: &'static str,
    stage: Stage,
}

/// How an operation starts.
struct Start {
    kind: Kind,
    section: OperationSection,
    pending: StatusMessage,
    error_prefix: &'static str,
    filter: Option<PhaseFilter>,
    global: bool,
}

/// The settings model.
#[derive(Debug)]
pub struct Settings {
    statuses: [SectionStatus; 5],
    active: Option<Active>,
    last_op: u64,
    last_ticket: u64,
    thumbnail_render: Option<OperationId>,
    cancel_pending: Option<OperationId>,
    remove_root_confirm: Option<String>,
    clear_confirm_open: bool,
    rerender_confirm_open: bool,
    picker_request: Option<FolderPickerRequest>,
    video_tools: Option<VideoTools>,
    video_tools_requested: bool,
    path_dialog_request: Option<PathDialogRequest>,
    pending_import: Option<PendingBundleImport>,
    duplicate_dialog_open: bool,
    pending_duplicate_delete: Option<PendingDuplicateDelete>,
    duplicates: DuplicateScan,
    duplicate_scan_generation: u64,
    /// The name and section of the operation that runs or ran last
    /// ([`Self::last_operation`]).
    last: Option<(&'static str, OperationSection)>,
}

/// The restore the overwrite confirmation asks about.
#[derive(Debug)]
struct PendingBundleImport {
    source: String,
    mappings: Vec<DbRootMapping>,
}

impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

fn refresh_error_text(error: &RefreshError) -> String {
    match error {
        RefreshError::Query(error) => error.to_string(),
        RefreshError::Vocabulary(error) => error.text().to_owned(),
    }
}

fn count_params(pairs: &[(&str, usize)]) -> Params {
    pairs.iter().fold(Params::new(), |params, (name, value)| {
        params.with(*name, value)
    })
}

impl Settings {
    pub fn new() -> Self {
        Self {
            statuses: OperationSection::ALL.map(SectionStatus::ready),
            active: None,
            last_op: 0,
            last_ticket: 0,
            thumbnail_render: None,
            cancel_pending: None,
            remove_root_confirm: None,
            clear_confirm_open: false,
            rerender_confirm_open: false,
            picker_request: None,
            video_tools: None,
            video_tools_requested: false,
            path_dialog_request: None,
            pending_import: None,
            duplicate_dialog_open: false,
            pending_duplicate_delete: None,
            duplicates: DuplicateScan::default(),
            duplicate_scan_generation: 0,
            last: None,
        }
    }

    /// The operation that runs, or else the one that ran last: its name (as the E2E
    /// probe names it, `operation.name`) and its section, whose status holds its line
    /// and progress. `None` before the first operation.
    pub fn last_operation(&self) -> Option<(&'static str, OperationSection)> {
        self.last
    }

    /// Whether a ticket of the library belongs to this model.
    pub fn owns(ticket: Ticket) -> bool {
        (SETTINGS_TICKET_BASE..LIGHTBOX_TICKET_BASE).contains(&ticket.0)
    }

    /// `isOperationLocked`: an operation runs; every other one is refused.
    pub fn is_locked(&self) -> bool {
        self.active.is_some()
    }

    /// `setLoading` of the runner: an operation that counts as maintenance runs
    /// (every one except choosing a folder and saving a startup-scan switch).
    pub fn global_loading(&self) -> bool {
        self.active.as_ref().is_some_and(|active| active.global)
    }

    /// The operation that runs.
    pub fn active_operation(&self) -> Option<OperationId> {
        self.active.as_ref().map(|active| active.op)
    }

    /// The status of a section: loading, its line and its progress.
    pub fn status(&self, section: OperationSection) -> &SectionStatus {
        &self.statuses[section.index()]
    }

    /// Whether an operation shown on `page` is loading: the navigation marks that
    /// page's link while another page is shown.
    pub fn page_busy(&self, page: SettingsSection) -> bool {
        OperationSection::ALL
            .into_iter()
            .any(|section| section.page() == page && self.status(section).loading)
    }

    /// `thumbnailBulkRunning`: a bulk render runs; its Stop button is shown.
    pub fn thumbnail_render_running(&self) -> bool {
        self.thumbnail_render.is_some()
    }

    /// `cancelThumbnailRunning`: a stop request waits for its answer.
    pub fn cancel_thumbnail_pending(&self) -> bool {
        self.cancel_pending.is_some()
    }

    /// The root the remove confirmation asks about.
    pub fn remove_root_confirm(&self) -> Option<&str> {
        self.remove_root_confirm.as_deref()
    }

    pub fn clear_confirm_open(&self) -> bool {
        self.clear_confirm_open
    }

    /// The confirmation of "Render video and GIF thumbnails again" is open.
    pub fn rerender_confirm_open(&self) -> bool {
        self.rerender_confirm_open
    }

    /// The video tools, once read; a failed read shows both missing.
    pub fn video_tools(&self) -> Option<VideoTools> {
        self.video_tools
    }

    /// The folder dialog to open, once.
    pub fn take_folder_picker_request(&mut self) -> Option<FolderPickerRequest> {
        self.picker_request.take()
    }

    /// The folder dialog an operation waits for, without taking it.
    pub fn folder_picker_request(&self) -> Option<FolderPickerRequest> {
        self.picker_request
    }

    /// The file dialog of an import or export to open, once.
    pub fn take_path_dialog_request(&mut self) -> Option<PathDialogRequest> {
        self.path_dialog_request.take()
    }

    /// Whether an operation waits for the answer of its file dialog (asked for or open).
    pub fn path_dialog_pending(&self) -> bool {
        matches!(
            self.active,
            Some(Active {
                stage: Stage::PathDialog,
                ..
            })
        )
    }

    /// Whether the running operation has a file dialog open or may still ask for one:
    /// every import and export asks at its start, and the choosing of a restore asks
    /// again for the folder of each root once its archive was inspected. The adapter
    /// keeps one file dialog at a time, so another owner of a dialog waits for this to
    /// turn false.
    pub fn may_ask_for_path(&self) -> bool {
        self.path_dialog_request.is_some()
            || matches!(
                self.active,
                Some(Active {
                    stage: Stage::PathDialog,
                    ..
                }) | Some(Active {
                    kind: Kind::PickBundle { .. },
                    ..
                })
            )
    }

    /// The file dialog an import or export waits for, without taking it.
    pub fn path_dialog_request(&self) -> Option<&PathDialogRequest> {
        self.path_dialog_request.as_ref()
    }

    /// `pendingImportDbSourcePath`: the archive the overwrite confirmation asks about.
    pub fn pending_import_db_source(&self) -> Option<&str> {
        self.pending_import
            .as_ref()
            .map(|pending| pending.source.as_str())
    }

    /// The folders chosen for the roots of the archive that waits for confirmation.
    pub fn pending_import_db_mappings(&self) -> &[DbRootMapping] {
        self.pending_import
            .as_ref()
            .map_or(&[], |pending| pending.mappings.as_slice())
    }

    /// `duplicateDialogOpen`: the resolver is shown.
    pub fn duplicate_dialog_open(&self) -> bool {
        self.duplicate_dialog_open
    }

    /// The batch the delete confirmation asks about.
    pub fn pending_duplicate_delete(&self) -> Option<&PendingDuplicateDelete> {
        self.pending_duplicate_delete.as_ref()
    }

    /// The duplicate groups of the last scan.
    pub fn duplicate_groups(&self) -> &[DuplicateGroup] {
        &self.duplicates.groups
    }

    /// `assetCount`: the files in the groups of the last scan, as the backend counted
    /// them.
    pub fn duplicate_asset_count(&self) -> usize {
        self.duplicates.duplicate_assets
    }

    /// The library revision of the last scan; a batch names it.
    pub fn duplicate_scan_revision(&self) -> i64 {
        self.duplicates.revision
    }

    /// Advances with every scan result that replaced the groups. The resolver starts
    /// its form over when it changes.
    pub fn duplicate_scan_generation(&self) -> u64 {
        self.duplicate_scan_generation
    }

    /// Begins the startup scan as an operation of the scan section. `None` when
    /// another operation runs.
    pub fn begin_startup(&mut self) -> Option<OperationId> {
        let op = self.begin(Start {
            kind: Kind::Startup,
            section: OperationSection::Scan,
            pending: StatusMessage::key("settings.scan.startupPending"),
            error_prefix: "settings.actions.errorPrefix.rescan",
            filter: Some(PhaseFilter::Scan),
            global: true,
        })?;
        self.stage(Stage::External);
        Some(op)
    }

    /// Whether the startup scan is the operation that runs: its scan, or the refreshes
    /// after it.
    pub fn startup_running(&self) -> bool {
        matches!(
            self.active,
            Some(Active {
                kind: Kind::Startup,
                ..
            })
        )
    }

    /// `scan_startup_roots` answered (`scanOnStartup` of `createScanSettings`). A
    /// launch without work ends at once with an empty line and refreshes nothing. A
    /// scan that found work ends with its summary once the library and the roots are
    /// read again, and a refresh that fails then is the operation's error; a failed
    /// scan refreshes both as well, for the batches it committed, and keeps its own
    /// error whatever the refreshes answer.
    pub fn startup_scanned(
        &mut self,
        result: &BackendResult<Option<ScanSummary>>,
    ) -> Vec<SettingsEffect> {
        let waiting = matches!(
            self.active,
            Some(Active {
                kind: Kind::Startup,
                stage: Stage::External,
                ..
            })
        );
        if !waiting {
            return Vec::new();
        }
        match result {
            Ok(None) => {
                self.finish(StatusMessage::Text(String::new()));
                Vec::new()
            }
            Ok(Some(summary)) => {
                self.settle(true, true, true, StatusMessage::scan_summary(summary))
            }
            Err(error) => {
                let message = self.failure(error.text());
                self.settle(true, true, false, message)
            }
        }
    }

    fn next_ticket(&mut self) -> Ticket {
        self.last_ticket += 1;
        Ticket(SETTINGS_TICKET_BASE + self.last_ticket)
    }

    fn begin(&mut self, start: Start) -> Option<OperationId> {
        if self.active.is_some() {
            return None;
        }
        self.last_op += 1;
        let op = OperationId(self.last_op);
        self.statuses[start.section.index()] = SectionStatus {
            loading: true,
            message: start.pending,
            progress: None,
        };
        self.last = Some((start.kind.name(), start.section));
        self.active = Some(Active {
            op,
            kind: start.kind,
            section: start.section,
            global: start.global,
            filter: start.filter,
            error_prefix: start.error_prefix,
            stage: Stage::Call,
        });
        Some(op)
    }

    fn stage(&mut self, stage: Stage) {
        if let Some(active) = self.active.as_mut() {
            active.stage = stage;
        }
    }

    /// `setSectionMessage`: a new line, without progress.
    fn set_message(&mut self, section: OperationSection, message: StatusMessage) {
        let status = &mut self.statuses[section.index()];
        status.message = message;
        status.progress = None;
    }

    /// Ends the operation with `message` and releases the lock.
    fn finish(&mut self, message: StatusMessage) {
        let Some(active) = self.active.take() else {
            return;
        };
        if matches!(active.kind, Kind::Thumbnails { .. }) {
            self.thumbnail_render = None;
            self.cancel_pending = None;
        }
        let status = &mut self.statuses[active.section.index()];
        status.message = message;
        status.progress = None;
        status.loading = false;
    }

    /// Ends the operation and releases the lock; the section's line stays what it was.
    fn finish_keeping_line(&mut self) {
        if let Some(active) = self.active.take() {
            self.statuses[active.section.index()].loading = false;
        }
    }

    /// Ends the operation with its error prefix and `detail`.
    fn fail(&mut self, detail: impl Into<String>) {
        let Some(prefix) = self.active.as_ref().map(|active| active.error_prefix) else {
            return;
        };
        self.finish(StatusMessage::failed(prefix, detail));
    }

    /// Asks for the refreshes a result calls for and ends the operation once they
    /// answered.
    fn settle(
        &mut self,
        library: bool,
        roots: bool,
        strict: bool,
        outcome: StatusMessage,
    ) -> Vec<SettingsEffect> {
        let Some(op) = self.active_operation() else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        let library = library.then(|| {
            let ticket = self.next_ticket();
            effects.push(SettingsEffect::Library(Box::new(LibraryInput::Refresh {
                ticket: Some(ticket),
            })));
            ticket
        });
        if roots {
            effects.push(SettingsEffect::Call(SettingsCall::ListRoots { op }));
        }
        self.stage(Stage::Settling(Settling {
            library,
            roots,
            duplicates: false,
            strict,
            refresh_error: None,
            outcome,
        }));
        self.try_settle();
        effects
    }

    fn try_settle(&mut self) {
        let Some(Active {
            stage: Stage::Settling(settling),
            error_prefix,
            ..
        }) = self.active.as_mut()
        else {
            return;
        };
        if settling.library.is_some() || settling.roots || settling.duplicates {
            return;
        }
        let message = match (settling.strict, settling.refresh_error.take()) {
            (true, Some(error)) => StatusMessage::failed(error_prefix, error),
            _ => std::mem::replace(&mut settling.outcome, StatusMessage::Text(String::new())),
        };
        self.finish(message);
    }

    fn settling(&mut self) -> Option<&mut Settling> {
        match self.active.as_mut() {
            Some(Active {
                stage: Stage::Settling(settling),
                ..
            }) => Some(settling),
            _ => None,
        }
    }

    fn command(&mut self, command: SettingsCommand) -> Vec<SettingsEffect> {
        match command {
            SettingsCommand::PickFolder => {
                let Some(op) = self.begin(Start {
                    kind: Kind::PickFolder {
                        selected: Vec::new(),
                    },
                    section: OperationSection::Scan,
                    pending: StatusMessage::key("settings.actions.pending.waitFolderSelection"),
                    error_prefix: "settings.actions.errorPrefix.addFolder",
                    filter: None,
                    global: false,
                }) else {
                    return Vec::new();
                };
                self.stage(Stage::Dialog);
                self.picker_request = Some(FolderPickerRequest {
                    op,
                    title_key: "settings.actions.dialogs.selectMediaFolder",
                });
                Vec::new()
            }
            SettingsCommand::SetAutoScan { path, enabled } => {
                let Some(op) = self.begin(Start {
                    kind: Kind::AutoScan {
                        path: path.clone(),
                        enabled,
                    },
                    section: OperationSection::Scan,
                    pending: StatusMessage::key("settings.scan.savingAutoScan"),
                    error_prefix: "settings.scan.saveAutoScanError",
                    filter: None,
                    global: false,
                }) else {
                    return Vec::new();
                };
                vec![SettingsEffect::Call(SettingsCall::SetAutoScan {
                    op,
                    path,
                    enabled,
                })]
            }
            SettingsCommand::RescanRoot(path) => self.rescan(Some(path)),
            SettingsCommand::RescanAll => self.rescan(None),
            SettingsCommand::RequestRemoveRoot(path) => {
                if !self.is_locked() {
                    self.remove_root_confirm = Some(path);
                }
                Vec::new()
            }
            SettingsCommand::CancelRemoveRoot => {
                if !self.is_locked() {
                    self.remove_root_confirm = None;
                }
                Vec::new()
            }
            SettingsCommand::ConfirmRemoveRoot => {
                if self.is_locked() {
                    return Vec::new();
                }
                let Some(path) = self.remove_root_confirm.take() else {
                    return Vec::new();
                };
                let Some(op) = self.begin(Start {
                    kind: Kind::RemoveRoot,
                    section: OperationSection::Scan,
                    pending: StatusMessage::key_with(
                        "settings.actions.pending.removeFolder",
                        Params::new().with("path", &path),
                    ),
                    error_prefix: "settings.actions.errorPrefix.removeFolder",
                    filter: None,
                    global: true,
                }) else {
                    return Vec::new();
                };
                vec![SettingsEffect::Call(SettingsCall::RemoveRoot { op, path })]
            }
            SettingsCommand::RenderAllThumbnails => self.render_thumbnails(ThumbnailRender::All),
            SettingsCommand::RenderFailedThumbnails => {
                self.render_thumbnails(ThumbnailRender::FailedOnly)
            }
            SettingsCommand::RequestRerenderVideoThumbnails => {
                if !self.is_locked() {
                    self.rerender_confirm_open = true;
                }
                Vec::new()
            }
            SettingsCommand::CancelRerenderVideoThumbnails => {
                if !self.is_locked() {
                    self.rerender_confirm_open = false;
                }
                Vec::new()
            }
            SettingsCommand::RerenderVideoThumbnails => {
                // Only the confirmation starts it.
                if self.is_locked() || !std::mem::take(&mut self.rerender_confirm_open) {
                    return Vec::new();
                }
                self.render_thumbnails(ThumbnailRender::Rerender)
            }
            SettingsCommand::CancelThumbnailRender => {
                let Some(render) = self.thumbnail_render else {
                    return Vec::new();
                };
                if self.cancel_pending.is_some() {
                    return Vec::new();
                }
                self.cancel_pending = Some(render);
                vec![SettingsEffect::Call(SettingsCall::CancelThumbnailRender {
                    render,
                })]
            }
            SettingsCommand::OpenClearConfirm => {
                if !self.is_locked() {
                    self.clear_confirm_open = true;
                }
                Vec::new()
            }
            SettingsCommand::CloseClearConfirm => {
                if !self.is_locked() {
                    self.clear_confirm_open = false;
                }
                Vec::new()
            }
            SettingsCommand::ConfirmClear => {
                if self.is_locked() {
                    return Vec::new();
                }
                self.clear_confirm_open = false;
                let ticket = Ticket(SETTINGS_TICKET_BASE + self.last_ticket + 1);
                if self
                    .begin(Start {
                        kind: Kind::Clear { ticket },
                        section: OperationSection::Danger,
                        pending: StatusMessage::key("settings.actions.pending.clearLibrary"),
                        error_prefix: "settings.actions.errorPrefix.clearLibrary",
                        filter: Some(PhaseFilter::LibraryClear),
                        global: true,
                    })
                    .is_none()
                {
                    return Vec::new();
                }
                self.last_ticket += 1;
                self.stage(Stage::Barrier);
                vec![SettingsEffect::Library(Box::new(
                    LibraryInput::BeginMaintenance { ticket },
                ))]
            }
            SettingsCommand::LoadVideoTools => {
                if std::mem::replace(&mut self.video_tools_requested, true) {
                    return Vec::new();
                }
                vec![SettingsEffect::Call(SettingsCall::LoadVideoTools)]
            }
            SettingsCommand::ExportCsv => self.export_csv(),
            SettingsCommand::ImportCsv => self.import_csv(),
            SettingsCommand::ExportDbBundle => self.export_bundle(),
            SettingsCommand::ImportDbBundle => self.pick_bundle(),
            SettingsCommand::CancelImportDbOverwrite => self.cancel_import_db_overwrite(),
            SettingsCommand::ConfirmImportDbOverwrite => self.confirm_import_db_overwrite(),
            SettingsCommand::StartDuplicates => {
                if self.is_locked() {
                    return Vec::new();
                }
                self.duplicate_dialog_open = true;
                self.scan_duplicates()
            }
            SettingsCommand::OpenDuplicateDialog => {
                if !self.duplicate_groups().is_empty() && !self.is_locked() {
                    self.duplicate_dialog_open = true;
                }
                Vec::new()
            }
            SettingsCommand::RescanDuplicates => self.scan_duplicates(),
            SettingsCommand::CloseDuplicateDialog => {
                if !self.is_locked() {
                    self.duplicate_dialog_open = false;
                }
                Vec::new()
            }
            SettingsCommand::SaveDuplicateChanges(changes) => self.save_duplicate_changes(changes),
            SettingsCommand::CancelDuplicateDelete => self.cancel_duplicate_delete(),
            SettingsCommand::ConfirmDuplicateDelete => self.confirm_duplicate_delete(),
            SettingsCommand::RenameTag { tag_id, from, to } => self.rename_tag(tag_id, from, to),
            SettingsCommand::DeleteTag { tag_id, name } => self.delete_tag(tag_id, name),
        }
    }

    fn rescan(&mut self, path: Option<String>) -> Vec<SettingsEffect> {
        let (pending, error_prefix) = match &path {
            Some(path) => (
                StatusMessage::key_with(
                    "settings.actions.pending.rescanFolder",
                    Params::new().with("path", path),
                ),
                "settings.actions.errorPrefix.rescanFolder",
            ),
            None => (
                StatusMessage::key("settings.actions.pending.rescanAll"),
                "settings.actions.errorPrefix.rescan",
            ),
        };
        let Some(op) = self.begin(Start {
            kind: Kind::Rescan,
            section: OperationSection::Scan,
            pending,
            error_prefix,
            filter: Some(PhaseFilter::Scan),
            global: true,
        }) else {
            return Vec::new();
        };
        vec![SettingsEffect::Call(SettingsCall::Rescan { op, path })]
    }

    fn render_thumbnails(&mut self, mode: ThumbnailRender) -> Vec<SettingsEffect> {
        let (pending, error_prefix, label_key, filter) = match mode {
            ThumbnailRender::FailedOnly => (
                "settings.actions.pending.retryFailedThumbs",
                "settings.actions.errorPrefix.retryThumbs",
                "settings.actions.summary.failedRetryLabel",
                PhaseFilter::Thumbnails,
            ),
            ThumbnailRender::All => (
                "settings.actions.pending.renderAllThumbs",
                "settings.actions.errorPrefix.renderThumbs",
                "settings.actions.summary.allThumbnailsLabel",
                PhaseFilter::Thumbnails,
            ),
            ThumbnailRender::Rerender => (
                "settings.actions.pending.rerenderThumbs",
                "settings.actions.errorPrefix.rerenderThumbs",
                "settings.actions.summary.rerenderThumbnailsLabel",
                PhaseFilter::ThumbnailsRerender,
            ),
        };
        let Some(op) = self.begin(Start {
            kind: Kind::Thumbnails { label_key, mode },
            section: OperationSection::Scan,
            pending: StatusMessage::key(pending),
            error_prefix,
            filter: Some(filter),
            global: true,
        }) else {
            return Vec::new();
        };
        self.thumbnail_render = Some(op);
        vec![SettingsEffect::Call(SettingsCall::RenderThumbnails {
            op,
            mode,
        })]
    }

    fn folders_picked(
        &mut self,
        op: OperationId,
        result: Result<Option<Vec<String>>, String>,
    ) -> Vec<SettingsEffect> {
        let waiting = matches!(
            &self.active,
            Some(Active { op: active, stage: Stage::Dialog, .. }) if *active == op
        );
        if !waiting {
            return Vec::new();
        }
        if self.picker_request.is_some_and(|request| request.op == op) {
            self.picker_request = None;
        }
        let selection = match result {
            Err(error) => {
                self.fail(error);
                return Vec::new();
            }
            Ok(selection) => normalize_folder_selection(selection),
        };
        let Some(paths) = selection else {
            self.finish(StatusMessage::key(
                "settings.actions.summary.folderSelectionCancelled",
            ));
            return Vec::new();
        };
        if let Some(Active {
            kind: Kind::PickFolder { selected },
            ..
        }) = self.active.as_mut()
        {
            selected.clone_from(&paths);
        }
        self.stage(Stage::Call);
        vec![SettingsEffect::Call(SettingsCall::AddFolders { op, paths })]
    }

    fn reply(&mut self, op: OperationId, reply: SettingsReply) -> Vec<SettingsEffect> {
        if self.active_operation() != Some(op) {
            return Vec::new();
        }
        if let SettingsReply::RootsListed(result) = reply {
            let Some(settling) = self.settling().filter(|settling| settling.roots) else {
                return Vec::new();
            };
            settling.roots = false;
            let effects = match result {
                Ok(roots) => vec![SettingsEffect::Roots(roots)],
                Err(error) => {
                    settling
                        .refresh_error
                        .get_or_insert(error.text().to_owned());
                    Vec::new()
                }
            };
            self.try_settle();
            return effects;
        }
        if let SettingsReply::DuplicatesRescanned(result) = reply {
            self.duplicates_rescanned(result);
            return Vec::new();
        }
        if !matches!(
            self.active.as_ref().map(|active| &active.stage),
            Some(Stage::Call)
        ) {
            return Vec::new();
        }
        match reply {
            SettingsReply::CsvExported(result) => self.csv_exported(result),
            SettingsReply::CsvImported(result) => self.csv_imported(result),
            SettingsReply::BundleExported(result) => self.bundle_exported(result),
            SettingsReply::BundleInspected(result) => self.bundle_inspected(op, result),
            SettingsReply::BundleImported(result) => self.bundle_imported(result),
            SettingsReply::DuplicatesFound(result) => self.duplicates_found(result),
            SettingsReply::DuplicatesApplied(result) => self.duplicates_applied(op, result),
            SettingsReply::TagRenamed(result) => self.tag_renamed(result),
            SettingsReply::TagDeleted(result) => self.tag_deleted(result),
            SettingsReply::DuplicatesRescanned(_) => Vec::new(),
            SettingsReply::FoldersAdded(result) => match result {
                Ok(addition) => {
                    let selected = match self.active.as_ref().map(|active| &active.kind) {
                        Some(Kind::PickFolder { selected }) => selected.clone(),
                        _ => Vec::new(),
                    };
                    let added = added_paths(&addition.previous, &addition.roots);
                    let skipped = selected.len().saturating_sub(added.len());
                    self.finish(StatusMessage::FoldersAdded {
                        selected,
                        added,
                        skipped,
                    });
                    vec![SettingsEffect::Roots(addition.roots)]
                }
                Err(error) => {
                    self.fail(error.text());
                    Vec::new()
                }
            },
            SettingsReply::AutoScanSaved(result) => match result {
                Ok(()) => {
                    let Some(Kind::AutoScan { path, enabled }) =
                        self.active.as_ref().map(|active| &active.kind)
                    else {
                        return Vec::new();
                    };
                    let effect = SettingsEffect::RootAutoScanSaved {
                        path: path.clone(),
                        enabled: *enabled,
                    };
                    self.finish(StatusMessage::key("settings.scan.autoScanSaved"));
                    vec![effect]
                }
                Err(error) => {
                    // The switch shows the saved value again once the canonical
                    // roots are read.
                    let prefix = "settings.scan.saveAutoScanError";
                    self.settle(
                        false,
                        true,
                        false,
                        StatusMessage::failed(prefix, error.text()),
                    )
                }
            },
            SettingsReply::Scanned(result) => match result {
                Ok(summary) => self.settle(true, true, true, StatusMessage::scan_summary(&summary)),
                Err(error) => {
                    // Batches committed before the failure already changed the library.
                    let message = self.failure(error.text());
                    self.settle(true, true, false, message)
                }
            },
            SettingsReply::RootRemoved(result) => match result {
                Ok(removed) => self.settle(
                    true,
                    true,
                    true,
                    StatusMessage::key_with(
                        "settings.actions.summary.removedRoot",
                        count_params(&[
                            ("assets", removed.assets),
                            ("thumbnails", removed.thumbnails),
                        ]),
                    ),
                ),
                Err(error) => {
                    self.fail(error.text());
                    Vec::new()
                }
            },
            SettingsReply::Thumbnails(result) => {
                let (label_key, mode) = match self.active.as_ref().map(|active| &active.kind) {
                    Some(Kind::Thumbnails { label_key, mode }) => (*label_key, *mode),
                    _ => (
                        "settings.actions.summary.allThumbnailsLabel",
                        ThumbnailRender::All,
                    ),
                };
                // A re-render replaces files under the same version token, so its
                // end tells the pictures to go whatever the result: a failed or
                // cancelled one may have replaced some already.
                let replaced = (mode == ThumbnailRender::Rerender)
                    .then_some(SettingsEffect::ThumbnailsReplaced);
                let mut effects = match result {
                    Ok(counts) => self.settle(
                        true,
                        false,
                        true,
                        StatusMessage::ThumbnailSummary { label_key, counts },
                    ),
                    Err(error) => {
                        self.fail(error.text());
                        Vec::new()
                    }
                };
                effects.splice(0..0, replaced);
                effects
            }
            SettingsReply::Cleared(result) => {
                let Some(Kind::Clear { ticket }) = self.active.as_ref().map(|active| &active.kind)
                else {
                    return Vec::new();
                };
                // The library is reset before the barrier comes down, whatever the
                // result: a failed clear may have committed part of its work.
                let mut effects = vec![SettingsEffect::Library(Box::new(
                    LibraryInput::EndMaintenance {
                        ticket: *ticket,
                        reset: Some(LibraryReset::Cleared),
                    },
                ))];
                effects.extend(match result {
                    Ok(cleared) => self.settle(
                        false,
                        true,
                        true,
                        StatusMessage::key_with(
                            "settings.actions.summary.libraryCleared",
                            count_params(&[
                                ("assets", cleared.assets),
                                ("roots", cleared.roots),
                                ("thumbnails", cleared.thumbnails),
                            ]),
                        ),
                    ),
                    Err(error) => {
                        let message = self.failure(error.text());
                        self.settle(true, true, false, message)
                    }
                });
                effects
            }
            SettingsReply::RootsListed(_) => Vec::new(),
        }
    }

    /// The error line of the running operation.
    fn failure(&self, detail: &str) -> StatusMessage {
        let prefix = self
            .active
            .as_ref()
            .map_or("settings.actions.errorPrefix.rescan", |active| {
                active.error_prefix
            });
        StatusMessage::failed(prefix, detail)
    }

    /// The call an operation makes once its mutation barrier is granted, with the
    /// barrier's ticket; `None` unless the operation waits for a barrier.
    fn barrier_call(&self) -> Option<(Ticket, SettingsCall)> {
        let active = self
            .active
            .as_ref()
            .filter(|active| matches!(active.stage, Stage::Barrier))?;
        let op = active.op;
        match &active.kind {
            Kind::Clear { ticket } => Some((*ticket, SettingsCall::ClearLibrary { op })),
            Kind::ImportCsv {
                barrier: Some((ticket, path)),
            } => Some((
                *ticket,
                SettingsCall::ImportCsv {
                    op,
                    path: path.clone(),
                },
            )),
            Kind::RestoreBundle {
                ticket,
                source,
                mappings,
            } => Some((
                *ticket,
                SettingsCall::ImportBundle {
                    op,
                    path: source.clone(),
                    mappings: mappings.clone(),
                },
            )),
            Kind::RenameTag {
                ticket, tag_id, to, ..
            } => Some((
                *ticket,
                SettingsCall::RenameTag {
                    op,
                    tag_id: *tag_id,
                    name: to.clone(),
                },
            )),
            Kind::DeleteTag { ticket, tag_id, .. } => Some((
                *ticket,
                SettingsCall::DeleteTag {
                    op,
                    tag_id: *tag_id,
                },
            )),
            _ => None,
        }
    }

    fn library_event(&mut self, event: LibraryEvent) -> Vec<SettingsEffect> {
        let barrier = self.barrier_call();
        let barrier_ticket = barrier.as_ref().map(|(ticket, _)| *ticket);
        match event {
            LibraryEvent::MaintenanceReady { ticket } if barrier_ticket == Some(ticket) => {
                let Some((_, call)) = barrier else {
                    return Vec::new();
                };
                self.stage(Stage::Call);
                vec![SettingsEffect::Call(call)]
            }
            LibraryEvent::MaintenanceRejected { ticket, error }
                if barrier_ticket == Some(ticket) =>
            {
                // The operation never ran. The library is read again all the same (and
                // the roots, for the operations that can change them), then its error
                // is shown.
                let roots = !matches!(
                    self.active.as_ref().map(|active| &active.kind),
                    Some(Kind::ImportCsv { .. } | Kind::RenameTag { .. } | Kind::DeleteTag { .. })
                );
                let message = self.failure(&error.to_string());
                let mut effects = self.tag_operation_failed(&message);
                effects.extend(self.settle(true, roots, false, message));
                effects
            }
            LibraryEvent::Refreshed { ticket, result } => {
                let Some(settling) = self
                    .settling()
                    .filter(|settling| settling.library == Some(ticket))
                else {
                    return Vec::new();
                };
                settling.library = None;
                if let Err(error) = result {
                    settling
                        .refresh_error
                        .get_or_insert_with(|| refresh_error_text(&error));
                }
                self.try_settle();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

impl Model for Settings {
    type Input = SettingsInput;
    type Effect = SettingsEffect;

    fn handle(&mut self, input: SettingsInput) -> Vec<SettingsEffect> {
        match input {
            SettingsInput::Command(command) => self.command(command),
            SettingsInput::FoldersPicked { op, result } => self.folders_picked(op, result),
            SettingsInput::PathPicked { op, result } => self.path_picked(op, result),
            SettingsInput::Progress { op, progress } => {
                if let Some(active) = self.active.as_ref().filter(|active| active.op == op) {
                    if active
                        .filter
                        .is_some_and(|filter| filter.accepts(&progress.phase))
                    {
                        let status = &mut self.statuses[active.section.index()];
                        let progress = ProgressEvent(progress);
                        status.message = StatusMessage::Progress(progress.clone());
                        status.progress = Some(progress);
                    }
                }
                Vec::new()
            }
            SettingsInput::Reply { op, reply } => self.reply(op, reply),
            SettingsInput::ThumbnailCancelAnswered { render, result } => {
                if self.thumbnail_render == Some(render) {
                    let message = match result {
                        Ok(true) => StatusMessage::key("settings.actions.summary.stopRequested"),
                        Ok(false) => {
                            StatusMessage::key("settings.actions.summary.noThumbRenderRunning")
                        }
                        Err(error) => StatusMessage::Failed {
                            prefix: "settings.actions.errorPrefix.cancelThumbRender",
                            detail: error.text().to_owned(),
                            raw: true,
                        },
                    };
                    self.set_message(OperationSection::Scan, message);
                }
                if self.cancel_pending == Some(render) {
                    self.cancel_pending = None;
                }
                Vec::new()
            }
            SettingsInput::VideoToolsLoaded(result) => {
                self.video_tools = Some(result.unwrap_or(VideoTools {
                    ffmpeg: false,
                    ffprobe: false,
                }));
                Vec::new()
            }
            SettingsInput::Library(event) => self.library_event(event),
        }
    }
}
