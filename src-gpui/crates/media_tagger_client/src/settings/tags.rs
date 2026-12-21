//! The tags page of the settings (plan "tags v2", stage 7; ADR 0080): the categories
//! card, the list of every tag and the edit modal of one tag.
//!
//! [`TagsPage`] is a model in the convention of [`crate::model`], embedded in the
//! application runtime ([`crate::runtime::RuntimeInput::TagsPage`]). The view renders
//! from its accessors and sends [`TagsCommand`]s; backend calls are
//! [`TagsEffect::Call`], run by [`run_tags_call`]; what the page asks of the rest of
//! the application are the other [`TagsEffect`]s, which the runtime applies in the
//! same turn.
//!
//! # Showing the page
//!
//! The runtime sends [`TagsCommand::Show`] when the page becomes the one shown and
//! [`TagsCommand::Hide`] when it stops being shown (another page, or the settings
//! closed). Show reads the categories and marks every cached page of the list stale,
//! so counts changed in the gallery meanwhile are read again; the rows already cached
//! stay shown until then. Hide commits a colour waiting for its write, closes the
//! modal and the delete confirmation. Nothing is read while the page is hidden.
//!
//! # Writes
//!
//! Every write of the page is a metadata write through the port (ADR 0077): category
//! create, rename, colours, move and delete; tag create, colours, category, icon and
//! meta-tags. They run **one at a time** in the order asked, so two answers that each
//! carry the whole canonical tag never land out of order. A write waiting in the queue
//! is coalesced with a newer one of the same kind and target (colours, meta-tags, a
//! category's name and colours; any icon write of one tag replaces another). State is published only from the backend's answer:
//!
//! - every success sends [`TagsEffect::DefinitionsChanged`], which reads the known
//!   tags again (definition writes bump no revision the vocabulary could see);
//! - a tag's canonical [`TagInfo`] replaces the tag in every cached row and in the
//!   modal; a write that can move rows (create, category, meta-tags, a category
//!   deleted) marks the list stale;
//! - meta-tags also send [`TagsEffect::RefreshTagQuery`]: the core's sessions go
//!   stale through the general revision, but cached gallery pages would show the old
//!   result until the next read, so the runtime refreshes the query when its filter
//!   names tags;
//! - a refusal is shown where it was asked (the categories card, the list's "New tag",
//!   the modal) through [`StatusMessage::Failed`], whose detail is the core's
//!   `i18n:tags.errors.*` text translated by the view.
//!
//! # Renaming, merging and deleting a tag
//!
//! These rewrite assignments across the library, so they are not writes of the page
//! but operations of the settings runner behind the library's mutation barrier
//! (`settings::model`, `tag_ops`; plan tags v2, stage 8). The page validates and
//! confirms; then it asks the runtime for the operation ([`TagsEffect::RenameTag`],
//! [`TagsEffect::DeleteTag`]) and is told how it ended
//! ([`TagsInput::TagOperationEnded`]).
//!
//! - **Rename** ([`TagsCommand::RenameTag`], Enter in the modal's name field or its
//!   Rename button): a blank name or one the tag rule forbids is refused without a
//!   call, the same name does nothing. Otherwise the page asks the backend which tag
//!   has the new name (`find_tag_definition`) and reads the tag's own definition again.
//!   No tag: the rename goes ahead. Another tag: the merge confirmation names both
//!   tags and their media counts ([`TagsPage::merge_confirm`]); only its Confirm goes
//!   ahead.
//! - **Delete** ([`TagsCommand::RequestDeleteTag`]): the page reads the tag's
//!   definition again and the confirmation shows its media count
//!   ([`TagsPage::tag_delete_confirm`]).
//! - **Going ahead** commits a colour that waits and lets every queued write of the page
//!   go out first; the operation is asked for once none runs or waits. Until it ended
//!   the modal offers no other rename or delete ([`TagsPage::tag_operation_busy`]).
//! - **The end.** The operation's identity reset made the page forget what it read and
//!   any write it held (they named ids the operation may have deleted). When the modal
//!   was open on the tag at that moment, it opens again: on the tag that carries the
//!   assets after a rename or merge, on the tag itself after a failure, with the outcome
//!   as its line; after a delete it stays closed. A refusal of the runner (another
//!   operation runs) is the modal's line.
//!
//! # Colours
//!
//! The colour picker reports every change, a drag one per pointer move. A change is a
//! draft at once (the pickers and the live preview show it) and is written after
//! [`COLOR_WRITE_DELAY`] without a further change, or at once on
//! [`TagsCommand::CommitTagColors`] / [`TagsCommand::CommitCategoryColors`] (the
//! view sends it when a drag ends, on Enter in the hex field and on a swatch). Closing
//! the modal or hiding the page commits too. The draft goes when the stored colours
//! equal it.
//!
//! # The icon dialog
//!
//! "Choose image…" leaves a [`PathDialogRequest`] (`PathDialogKind::OpenFile`) that the
//! runtime hands the adapter with the settings' own ([`TagsPage::take_dialog_request`]);
//! its answer comes back as `SettingsInput::PathPicked` with an operation ID of this
//! page's range ([`TagsPage::owns_dialog`]), so the dialog, and the E2E driver's
//! `dialog` answers, are the same as for a CSV import. A cancelled dialog writes
//! nothing. Ctrl+V in the modal is [`TagsCommand::PasteIcon`] with what the clipboard
//! holds ([`IconSource`]): a picture's bytes or a file's path, written through the
//! queue; it is ignored while the dialog is open.
//!
//! Contract: `docs/subsystems/settings-operations.md` ("Tags page").

mod editor;
mod list;
mod paste;
#[cfg(test)]
mod tests;

pub use paste::{IconSource, MAX_PASTED_PICTURE_BYTES};

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};

use media_tagger_core::models::{
    tag_errors, DeleteTagSummary, RenameTagSummary, SetTagMetaTagsSummary, TagCategory,
    TagCategoryFilter, TagCategoryMove, TagDefinitionPage, TagDefinitionRow, TagInfo, TagLinks,
};

pub use editor::{with_slot, ColorPair, ColorSlot, TagEditor, MEMBERS_SHOWN};
pub use list::{
    rows_in_view, ListKey, ListState, RowState, TagRows, MAX_CACHED_PAGES, OVERSCAN_ROWS,
    TAG_PAGE_SIZE, TAG_ROW_HEIGHT,
};

use super::{
    model::OperationId,
    status::StatusMessage,
    transfer::{DialogTitle, PathDialogKind, PathDialogRequest},
};
use crate::{
    backend::{Backend, BackendResult},
    i18n::Params,
    library::{normalize_tags, TagStyle},
    model::{Dispatch, Model, RequestToken, Tokens},
    search::text::js_trim,
};

/// How long the name filter waits for the next key before the list is read.
pub const FILTER_DEBOUNCE: Duration = Duration::from_millis(250);
/// How long a colour change waits for the next one before it is written.
pub const COLOR_WRITE_DELAY: Duration = Duration::from_millis(400);
/// The first operation ID of this page's file dialogs; the settings runner's IDs count
/// from 1 and never reach it.
pub const TAGS_DIALOG_BASE: u64 = 1 << 62;
/// The title of the icon's file dialog.
pub const ICON_DIALOG_TITLE: &str = "settings.tags.editor.iconDialogTitle";
/// The modal's line when Ctrl+V found neither a picture nor a file on the clipboard.
pub const CLIPBOARD_NO_PICTURE: &str = "settings.tags.editor.clipboardNoPicture";
/// The modal's line when the clipboard's picture is in a format icons are not made from.
pub const CLIPBOARD_UNSUPPORTED: &str = "settings.tags.editor.clipboardUnsupported";

/// The error prefixes of the page's lines.
pub const CATEGORIES_LOAD_ERROR: &str = "settings.tags.categories.loadError";
pub const CATEGORY_SAVE_ERROR: &str = "settings.tags.categories.saveError";
pub const CREATE_TAG_ERROR: &str = "settings.tags.list.createError";
pub const EDITOR_LOAD_ERROR: &str = "settings.tags.editor.loadError";
pub const EDITOR_SAVE_ERROR: &str = "settings.tags.editor.saveError";
/// The interface's own refusals of a tag name, next to the core's `tags.errors.*`.
pub const EMPTY_NAME: &str = "tags.errors.emptyName";
pub const INVALID_NAME: &str = "tags.errors.invalidName";
/// The error prefixes of a rename (a merge) and of a delete, in the modal and on the
/// runner's line.
pub const RENAME_TAG_ERROR: &str = "settings.tags.operations.renameError";
pub const DELETE_TAG_ERROR: &str = "settings.tags.operations.deleteError";
/// The runner refused a rename or a delete: another settings operation runs.
pub const OPERATION_BUSY: &str = "settings.tags.operations.busy";

/// How a rename or a delete of the settings runner ended (see the module's
/// documentation).
#[derive(Debug, Clone, PartialEq)]
pub enum TagOperationOutcome {
    /// Tag `tag_id`, named `from`, was renamed; `summary.merged`: into another tag,
    /// `summary.tag`, which now carries its assets.
    Renamed {
        tag_id: i64,
        from: String,
        summary: RenameTagSummary,
    },
    /// Tag `tag_id`, named `name`, was deleted.
    Deleted {
        tag_id: i64,
        name: String,
        summary: DeleteTagSummary,
    },
    /// The barrier was refused or the call failed: the operation's error line.
    Failed { tag_id: i64, message: StatusMessage },
    /// The runner did not start it: another operation runs.
    Refused { tag_id: i64 },
}

impl TagOperationOutcome {
    /// The tag the operation was asked for.
    pub fn tag_id(&self) -> i64 {
        match self {
            Self::Renamed { tag_id, .. }
            | Self::Deleted { tag_id, .. }
            | Self::Failed { tag_id, .. }
            | Self::Refused { tag_id } => *tag_id,
        }
    }

    /// The name no tag has any more after a success: the renamed (or merged) tag's old
    /// name, the deleted tag's name.
    pub fn removed_name(&self) -> Option<&str> {
        match self {
            Self::Renamed { from, summary, .. } if !same_tag_name(from, &summary.tag.name) => {
                Some(from)
            }
            Self::Deleted { name, .. } => Some(name),
            _ => None,
        }
    }
}

/// What the merge confirmation says: the tag renamed and the tag it merges into, with
/// their media counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConfirm {
    pub from: String,
    pub from_count: i64,
    pub to: String,
    pub to_count: i64,
}

/// What the delete confirmation of a tag says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagDeleteConfirm {
    pub name: String,
    pub media_count: i64,
}

/// A rename or delete the page prepares or waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum OperationKind {
    Rename { to: String },
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OperationStage {
    /// The rename asked which tag has the new name and refreshed the source tag's media
    /// count; only replies to these requests count. A merge target waits for the fresh
    /// count before opening [`Self::ConfirmMerge`].
    Checking {
        find: RequestToken,
        count: Option<RequestToken>,
        target: Option<TagDefinitionRow>,
    },
    /// The merge confirmation is open: the tag that has the new name.
    ConfirmMerge(TagDefinitionRow),
    /// The delete read the tag's media count; only the reply to this request counts.
    Counting(RequestToken),
    /// The delete confirmation is open, with the media count.
    ConfirmDelete(i64),
    /// Going ahead: the page's own writes go out first.
    Flushing,
    /// Asked of the runner; waiting for its end.
    Running,
}

#[derive(Debug, Clone)]
struct TagOperation {
    tag_id: i64,
    /// The tag's name when the operation was asked for.
    name: String,
    kind: OperationKind,
    stage: OperationStage,
    /// The modal was open on the tag when the operation's reset came.
    reopen: bool,
}

/// What the view asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagsCommand {
    /// The page became the one shown (sent by the runtime).
    Show,
    /// The page stopped being shown (sent by the runtime).
    Hide,

    /// "Add category" with the name typed.
    CreateCategory {
        name: String,
    },
    RenameCategory {
        id: i64,
        name: String,
    },
    /// A picker of a category's default colours changed.
    SetCategoryColor {
        id: i64,
        slot: ColorSlot,
        value: Option<u32>,
    },
    /// Write the colours of category `id` that wait now (drag end, Enter, a swatch). A
    /// draft of another category is left to its own timer.
    CommitCategoryColors {
        id: i64,
    },
    MoveCategory {
        id: i64,
        direction: TagCategoryMove,
    },
    /// "Delete category": opens the confirmation.
    RequestDeleteCategory(i64),
    CancelDeleteCategory,
    ConfirmDeleteCategory,
    /// Read the categories again after a failed read.
    RetryCategories,

    /// The name filter's text (debounced).
    SetFilterText(String),
    /// The category filter: All, Uncategorized or one category (at once).
    SetCategoryFilter(TagCategoryFilter),
    /// The rows in view ([`rows_in_view`]).
    SetViewport {
        first: usize,
        count: usize,
    },
    /// Ask the failed pages again.
    RetryList,
    /// "New tag" with the name typed, in a category or none.
    CreateTag {
        name: String,
        category_id: Option<i64>,
    },

    /// Opens the modal of a tag (a row, a "Belongs here" chip).
    OpenEditor(i64),
    CloseEditor,
    SetTagCategory(Option<i64>),
    /// "Choose image…".
    ChooseIcon,
    /// "Remove" of the icon.
    ClearIcon,
    /// Ctrl+V in the modal: the icon from what the clipboard holds.
    PasteIcon(IconSource),
    /// A colour picker of the modal changed.
    SetTagColor {
        slot: ColorSlot,
        value: Option<u32>,
    },
    /// Write a tag colour that waits now.
    CommitTagColors,
    AddMetaTag(String),
    RemoveMetaTag(String),
    /// "Show in gallery" of the modal: the search becomes its tag and the settings close.
    ShowInGallery,
    /// "Show in gallery" of a row of the list, by the tag's name: the same search and the
    /// same close, with no editor open (an open one closes with the page).
    ShowTagInGallery(String),
    /// Rename the tag of the modal to the name typed (Enter in the name field, Rename).
    RenameTag(String),
    /// The merge confirmation's Merge and Cancel.
    ConfirmTagMerge,
    CancelTagMerge,
    /// "Delete tag": reads the media count and opens the confirmation.
    RequestDeleteTag,
    ConfirmDeleteTag,
    CancelDeleteTag,
}

/// A backend call of the page; answered with [`TagsInput::Reply`] and its token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagsCall {
    ListCategories {
        token: RequestToken,
    },
    CreateCategory {
        token: RequestToken,
        name: String,
    },
    UpdateCategory {
        token: RequestToken,
        id: i64,
        name: String,
        text_color: Option<u32>,
        bg_color: Option<u32>,
    },
    DeleteCategory {
        token: RequestToken,
        id: i64,
    },
    MoveCategory {
        token: RequestToken,
        id: i64,
        direction: TagCategoryMove,
    },
    ListTags {
        token: RequestToken,
        query: String,
        category: TagCategoryFilter,
        offset: i64,
        limit: i64,
    },
    CreateTag {
        token: RequestToken,
        name: String,
        category_id: Option<i64>,
    },
    GetDefinition {
        token: RequestToken,
        tag_id: i64,
    },
    GetLinks {
        token: RequestToken,
        tag_id: i64,
    },
    /// `find_tag_definition`: the tag a rename would merge into.
    FindTag {
        token: RequestToken,
        name: String,
    },
    UpdateStyle {
        token: RequestToken,
        tag_id: i64,
        text_color: Option<u32>,
        bg_color: Option<u32>,
    },
    SetCategory {
        token: RequestToken,
        tag_id: i64,
        category_id: Option<i64>,
    },
    SetIcon {
        token: RequestToken,
        tag_id: i64,
        path: String,
    },
    SetIconBytes {
        token: RequestToken,
        tag_id: i64,
        bytes: Arc<Vec<u8>>,
    },
    ClearIcon {
        token: RequestToken,
        tag_id: i64,
    },
    SetMetaTags {
        token: RequestToken,
        tag_id: i64,
        names: Vec<String>,
    },
}

/// The answer of a [`TagsCall`].
#[derive(Debug, Clone)]
pub enum TagsReply {
    Categories(BackendResult<Vec<TagCategory>>),
    Category(BackendResult<TagCategory>),
    /// How many tags the deleted category had.
    CategoryDeleted(BackendResult<usize>),
    Page(BackendResult<TagDefinitionPage>),
    Definition(BackendResult<Option<TagDefinitionRow>>),
    /// The tag that has a name, if any.
    Found(BackendResult<Option<TagDefinitionRow>>),
    Links(BackendResult<TagLinks>),
    /// A tag write (create, colours, category, icon).
    Tag(BackendResult<TagInfo>),
    MetaTags(BackendResult<SetTagMetaTagsSummary>),
}

/// Commands, replies, timers and the dialog's answer.
#[derive(Debug)]
pub enum TagsInput {
    Command(TagsCommand),
    Reply {
        token: RequestToken,
        reply: TagsReply,
    },
    /// A debounce timer of the page fired.
    TimerFired(RequestToken),
    /// The icon's file dialog closed: the chosen path, `None` when cancelled, or why
    /// it could not open.
    IconPicked {
        op: OperationId,
        result: Result<Option<String>, String>,
    },
    /// The library was reset (restored, cleared, tags rewritten): everything read is
    /// forgotten, and a shown page reads again.
    LibraryReset,
    /// The library's maintenance barrier went up or down. While it is up no write is
    /// sent (the core would park it and run it on the replaced library, with ids of
    /// the old one): the queue waits, and a reset at the end of the operation drops it.
    Maintenance(bool),
    /// The rename or delete the page asked for ended (after its reset).
    TagOperationEnded(TagOperationOutcome),
}

/// What the page asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagsEffect {
    Call(TagsCall),
    /// Send [`TagsInput::TimerFired`] with `token` after `delay`.
    Timer {
        token: RequestToken,
        delay: Duration,
    },
    /// A definition write succeeded: read the known tags again (ADR 0077).
    DefinitionsChanged,
    /// Meta-tags changed: refresh the gallery's query now when its filter names tags.
    RefreshTagQuery,
    /// Search for this tag and close the settings.
    ShowInGallery(String),
    /// Run the rename of tag `tag_id` from `from` to `to` as a settings operation.
    RenameTag {
        tag_id: i64,
        from: String,
        to: String,
    },
    /// Run the delete of tag `tag_id`, named `name`, as a settings operation.
    DeleteTag {
        tag_id: i64,
        name: String,
    },
}

/// A write of the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Write {
    CreateCategory {
        name: String,
    },
    /// `None` keeps the stored name or colours, read when the write is sent.
    UpdateCategory {
        id: i64,
        name: Option<String>,
        colors: Option<ColorPair>,
    },
    DeleteCategory {
        id: i64,
        name: String,
    },
    MoveCategory {
        id: i64,
        direction: TagCategoryMove,
    },
    CreateTag {
        name: String,
        category_id: Option<i64>,
    },
    TagStyle {
        tag_id: i64,
        colors: ColorPair,
    },
    TagCategory {
        tag_id: i64,
        category_id: Option<i64>,
    },
    TagIcon {
        tag_id: i64,
        path: String,
    },
    /// The icon from a picture pasted from the clipboard.
    TagIconBytes {
        tag_id: i64,
        bytes: Arc<Vec<u8>>,
    },
    ClearIcon {
        tag_id: i64,
    },
    MetaTags {
        tag_id: i64,
        names: Vec<String>,
    },
}

impl Write {
    /// The tag whose icon the write sets or removes.
    fn icon_target(&self) -> Option<i64> {
        match self {
            Self::TagIcon { tag_id, .. }
            | Self::TagIconBytes { tag_id, .. }
            | Self::ClearIcon { tag_id } => Some(*tag_id),
            _ => None,
        }
    }
}

/// What a request was for.
#[derive(Debug, Clone)]
enum Pending {
    Categories,
    Page {
        key: ListKey,
        page: usize,
    },
    Definition {
        tag_id: i64,
    },
    Links {
        tag_id: i64,
    },
    /// Which tag has the name a rename of `tag_id` asks for.
    FindTag {
        tag_id: i64,
    },
    /// The media count of `tag_id` for its delete confirmation.
    DeleteCount {
        tag_id: i64,
    },
    Write(Write),
}

/// The tags page.
#[derive(Debug, Default)]
pub struct TagsPage {
    visible: bool,
    tokens: Tokens,
    pending: HashMap<RequestToken, Pending>,
    categories: Arc<Vec<TagCategory>>,
    categories_loaded: bool,
    categories_error: Option<StatusMessage>,
    categories_notice: Option<StatusMessage>,
    category_draft: Option<(i64, ColorPair)>,
    category_timer: Option<RequestToken>,
    delete_confirm: Option<i64>,
    category_creations: u64,
    filter_text: String,
    filter_timer: Option<RequestToken>,
    rows: TagRows,
    list_notice: Option<StatusMessage>,
    tag_creations: u64,
    editor: Option<TagEditor>,
    tag_color_timer: Option<RequestToken>,
    queue: VecDeque<Write>,
    in_flight: Option<RequestToken>,
    dialog_request: Option<PathDialogRequest>,
    dialog_waiting: Option<(OperationId, i64)>,
    last_dialog: u64,
    /// The library's maintenance barrier is up: no write is sent.
    maintenance: bool,
    /// The rename or delete prepared or waited for.
    tag_operation: Option<TagOperation>,
}

/// Whether two tag names match under Unicode lowercase folding (consistent with core
/// `canonical_key`).
fn same_tag_name(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

/// Whether two name lists hold the same names, whatever their order and Unicode case: the
/// core answers meta-tags sorted by name, the draft keeps the order they were typed in.
fn same_names(left: &[String], right: &[String]) -> bool {
    fn sorted(names: &[String]) -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|name| name.to_lowercase()).collect();
        names.sort_unstable();
        names
    }
    left.len() == right.len() && sorted(left) == sorted(right)
}

impl TagsPage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the page is the one shown.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Whether the library is under maintenance: changes made here wait for its end.
    pub fn maintenance(&self) -> bool {
        self.maintenance
    }

    /// Whether an operation ID is one of this page's file dialogs.
    pub fn owns_dialog(op: OperationId) -> bool {
        op.value() >= TAGS_DIALOG_BASE
    }

    // The categories card.

    /// The categories in field order, as the backend last listed them.
    pub fn categories(&self) -> &Arc<Vec<TagCategory>> {
        &self.categories
    }

    /// Whether the categories were read since the page was shown or reset.
    pub fn categories_loaded(&self) -> bool {
        self.categories_loaded
    }

    /// Why the categories could not be read (with Retry).
    pub fn categories_error(&self) -> Option<&StatusMessage> {
        self.categories_error.as_ref()
    }

    /// The card's line: the last category write's outcome.
    pub fn categories_notice(&self) -> Option<&StatusMessage> {
        self.categories_notice.as_ref()
    }

    pub fn category(&self, id: i64) -> Option<&TagCategory> {
        self.categories.iter().find(|category| category.id == id)
    }

    /// The colours a category's pickers show: the draft, else the stored ones.
    pub fn category_colors(&self, id: i64) -> ColorPair {
        match self.category_draft {
            Some((draft, colors)) if draft == id => colors,
            _ => self.category(id).map_or((None, None), |category| {
                (category.text_color, category.bg_color)
            }),
        }
    }

    /// The category the delete confirmation asks about.
    pub fn delete_confirm(&self) -> Option<&TagCategory> {
        self.delete_confirm.and_then(|id| self.category(id))
    }

    /// Counts the categories created; the view empties its name field when it grows.
    pub fn category_creations(&self) -> u64 {
        self.category_creations
    }

    // The tags card.

    /// The name filter as typed.
    pub fn filter_text(&self) -> &str {
        &self.filter_text
    }

    /// The category filter applied.
    pub fn category_filter(&self) -> TagCategoryFilter {
        self.rows.key().category
    }

    /// The list: its rows by index, its total and state, and its scroll resets.
    pub fn rows(&self) -> &TagRows {
        &self.rows
    }

    /// The card's line: the last "New tag"'s outcome.
    pub fn list_notice(&self) -> Option<&StatusMessage> {
        self.list_notice.as_ref()
    }

    /// Counts the tags created; the view empties its name field when it grows.
    pub fn tag_creations(&self) -> u64 {
        self.tag_creations
    }

    /// The colours `tag` resolves to with the page's categories (a row's chip).
    pub fn style_of(&self, tag: &TagInfo) -> TagStyle {
        TagStyle::resolve(tag, tag.category_id.and_then(|id| self.category(id)))
    }

    // The modal.

    /// The modal of the tag being edited.
    pub fn editor(&self) -> Option<&TagEditor> {
        self.editor.as_ref()
    }

    /// The live preview's style of the modal.
    pub fn editor_preview_style(&self) -> TagStyle {
        self.editor
            .as_ref()
            .map_or_else(TagStyle::default, |editor| {
                editor.preview_style(&self.categories)
            })
    }

    /// Whether a write runs or waits.
    pub fn writing(&self) -> bool {
        self.in_flight.is_some() || !self.queue.is_empty()
    }

    /// Whether the icon dialog was asked for and has not answered.
    pub fn dialog_pending(&self) -> bool {
        self.dialog_waiting.is_some()
    }

    /// The icon dialog to open, once.
    pub fn take_dialog_request(&mut self) -> Option<PathDialogRequest> {
        self.dialog_request.take()
    }

    /// The icon dialog that waits to be opened, without taking it.
    pub fn dialog_request(&self) -> Option<&PathDialogRequest> {
        self.dialog_request.as_ref()
    }

    // Rename, merge and delete.

    /// Whether a rename or a delete is prepared, confirmed or running: the modal offers
    /// no other.
    pub fn tag_operation_busy(&self) -> bool {
        self.tag_operation.is_some()
    }

    /// Whether a rename or a delete was confirmed and is on its way to the runner or
    /// runs there.
    pub fn tag_operation_running(&self) -> bool {
        self.tag_operation.as_ref().is_some_and(|operation| {
            matches!(
                operation.stage,
                OperationStage::Flushing | OperationStage::Running
            )
        })
    }

    /// The merge confirmation, while it is open.
    pub fn merge_confirm(&self) -> Option<MergeConfirm> {
        let operation = self.tag_operation.as_ref()?;
        let OperationStage::ConfirmMerge(target) = &operation.stage else {
            return None;
        };
        let from_count = self
            .editor
            .as_ref()
            .filter(|editor| editor.tag_id == operation.tag_id)
            .and_then(TagEditor::media_count)
            .unwrap_or_default();
        Some(MergeConfirm {
            from: operation.name.clone(),
            from_count,
            to: target.tag.name.clone(),
            to_count: target.media_count,
        })
    }

    /// The delete confirmation of the modal's tag, while it is open.
    pub fn tag_delete_confirm(&self) -> Option<TagDeleteConfirm> {
        let operation = self.tag_operation.as_ref()?;
        let OperationStage::ConfirmDelete(media_count) = operation.stage else {
            return None;
        };
        Some(TagDeleteConfirm {
            name: operation.name.clone(),
            media_count,
        })
    }

    fn issue(&mut self, pending: Pending) -> RequestToken {
        let token = self.tokens.issue();
        self.pending.insert(token, pending);
        token
    }

    fn timer(&mut self, delay: Duration, effects: &mut Vec<TagsEffect>) -> RequestToken {
        let token = self.tokens.issue();
        effects.push(TagsEffect::Timer { token, delay });
        token
    }

    fn load_categories(&mut self, effects: &mut Vec<TagsEffect>) {
        self.pending
            .retain(|_, pending| !matches!(pending, Pending::Categories));
        let token = self.issue(Pending::Categories);
        effects.push(TagsEffect::Call(TagsCall::ListCategories { token }));
    }

    /// Asks for the list's pages in view.
    fn demand(&mut self, effects: &mut Vec<TagsEffect>) {
        if !self.visible {
            return;
        }
        let tokens = &mut self.tokens;
        let asked = self.rows.demand(|| tokens.issue());
        let key = self.rows.key().clone();
        for (token, page) in asked {
            self.pending.insert(
                token,
                Pending::Page {
                    key: key.clone(),
                    page,
                },
            );
            effects.push(TagsEffect::Call(TagsCall::ListTags {
                token,
                query: key.query.clone(),
                category: key.category,
                offset: i64::try_from(TagRows::offset(page)).unwrap_or(i64::MAX),
                limit: TAG_PAGE_SIZE as i64,
            }));
        }
    }

    /// The write that runs now.
    fn in_flight_write(&self) -> Option<&Write> {
        match self.pending.get(&self.in_flight?)? {
            Pending::Write(write) => Some(write),
            _ => None,
        }
    }

    fn outstanding(&self, matches: impl Fn(&Write) -> bool) -> bool {
        self.queue.iter().any(&matches) || self.in_flight_write().is_some_and(matches)
    }

    /// The category the newest queued or running write sets for a tag, `None` when no
    /// write of that kind is outstanding.
    fn outstanding_tag_category(&self, tag_id: i64) -> Option<Option<i64>> {
        self.queue
            .iter()
            .rev()
            .chain(self.in_flight_write())
            .find_map(|write| match write {
                Write::TagCategory {
                    tag_id: id,
                    category_id,
                } if *id == tag_id => Some(*category_id),
                _ => None,
            })
    }

    /// The name the newest queued or running write gives a category, `None` when no
    /// write renames it.
    fn outstanding_category_name(&self, id: i64) -> Option<&str> {
        self.queue
            .iter()
            .rev()
            .chain(self.in_flight_write())
            .find_map(|write| match write {
                Write::UpdateCategory {
                    id: target,
                    name: Some(name),
                    ..
                } if *target == id => Some(name.as_str()),
                _ => None,
            })
    }

    /// Queues a write, coalesced with a waiting one of the same kind and target.
    fn enqueue(&mut self, write: Write) {
        let same = self
            .queue
            .iter_mut()
            .find(|queued| match (&**queued, &write) {
                (Write::TagStyle { tag_id: a, .. }, Write::TagStyle { tag_id: b, .. })
                | (Write::TagCategory { tag_id: a, .. }, Write::TagCategory { tag_id: b, .. })
                | (Write::MetaTags { tag_id: a, .. }, Write::MetaTags { tag_id: b, .. })
                | (Write::UpdateCategory { id: a, .. }, Write::UpdateCategory { id: b, .. }) => {
                    a == b
                }
                // An icon chosen, pasted or removed replaces one of the same tag that
                // waits: repeated pastes send only the last picture.
                (queued, write) => queued
                    .icon_target()
                    .is_some_and(|tag_id| write.icon_target() == Some(tag_id)),
            });
        match (same, write) {
            (
                Some(Write::UpdateCategory { name, colors, .. }),
                Write::UpdateCategory {
                    name: new_name,
                    colors: new_colors,
                    ..
                },
            ) => {
                if new_name.is_some() {
                    *name = new_name;
                }
                if new_colors.is_some() {
                    *colors = new_colors;
                }
            }
            (Some(queued), write) => *queued = write,
            (None, write) => self.queue.push_back(write),
        }
    }

    /// Sends the next write when none runs.
    fn pump_writes(&mut self, effects: &mut Vec<TagsEffect>) {
        // Under maintenance a write would wait in the core and then run on a library
        // that may have been replaced meanwhile.
        while self.in_flight.is_none() && !self.maintenance {
            let Some(write) = self.queue.pop_front() else {
                return;
            };
            let token = self.tokens.issue();
            let call = match &write {
                Write::CreateCategory { name } => TagsCall::CreateCategory {
                    token,
                    name: name.clone(),
                },
                Write::UpdateCategory { id, name, colors } => {
                    // A category deleted meanwhile has nothing left to update.
                    let Some(stored) = self.category(*id) else {
                        continue;
                    };
                    let (text_color, bg_color) =
                        colors.unwrap_or((stored.text_color, stored.bg_color));
                    TagsCall::UpdateCategory {
                        token,
                        id: *id,
                        name: name.clone().unwrap_or_else(|| stored.name.clone()),
                        text_color,
                        bg_color,
                    }
                }
                Write::DeleteCategory { id, .. } => TagsCall::DeleteCategory { token, id: *id },
                Write::MoveCategory { id, direction } => TagsCall::MoveCategory {
                    token,
                    id: *id,
                    direction: *direction,
                },
                Write::CreateTag { name, category_id } => TagsCall::CreateTag {
                    token,
                    name: name.clone(),
                    category_id: *category_id,
                },
                Write::TagStyle { tag_id, colors } => TagsCall::UpdateStyle {
                    token,
                    tag_id: *tag_id,
                    text_color: colors.0,
                    bg_color: colors.1,
                },
                Write::TagCategory {
                    tag_id,
                    category_id,
                } => TagsCall::SetCategory {
                    token,
                    tag_id: *tag_id,
                    category_id: *category_id,
                },
                Write::TagIcon { tag_id, path } => TagsCall::SetIcon {
                    token,
                    tag_id: *tag_id,
                    path: path.clone(),
                },
                Write::TagIconBytes { tag_id, bytes } => TagsCall::SetIconBytes {
                    token,
                    tag_id: *tag_id,
                    bytes: Arc::clone(bytes),
                },
                Write::ClearIcon { tag_id } => TagsCall::ClearIcon {
                    token,
                    tag_id: *tag_id,
                },
                Write::MetaTags { tag_id, names } => TagsCall::SetMetaTags {
                    token,
                    tag_id: *tag_id,
                    names: names.clone(),
                },
            };
            self.pending.insert(token, Pending::Write(write));
            self.in_flight = Some(token);
            effects.push(TagsEffect::Call(call));
        }
    }

    // Categories.

    fn category_name(&mut self, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            self.categories_notice = Some(StatusMessage::FailedKey {
                prefix: CATEGORY_SAVE_ERROR,
                key: "tags.errors.categoryName",
                params: Params::new(),
            });
            return None;
        }
        Some(name.to_owned())
    }

    fn upsert_category(&mut self, category: TagCategory) {
        let mut categories = (*self.categories).clone();
        match categories.iter_mut().find(|known| known.id == category.id) {
            Some(known) => *known = category,
            None => categories.push(category),
        }
        categories.sort_by_key(|category| category.position);
        self.categories = Arc::new(categories);
    }

    fn set_category_color(
        &mut self,
        id: i64,
        slot: ColorSlot,
        value: Option<u32>,
        effects: &mut Vec<TagsEffect>,
    ) {
        if self.category(id).is_none() {
            return;
        }
        if self.category_draft.is_some_and(|(draft, _)| draft != id) {
            self.commit_category_colors();
        }
        let colors = with_slot(self.category_colors(id), slot, value);
        self.category_draft = Some((id, colors));
        self.category_timer = Some(self.timer(COLOR_WRITE_DELAY, effects));
    }

    /// Writes the category colours that wait for their timer.
    fn commit_category_colors(&mut self) {
        if self.category_timer.take().is_none() {
            return;
        }
        let Some((id, colors)) = self.category_draft else {
            return;
        };
        let stored = self
            .category(id)
            .map(|category| (category.text_color, category.bg_color));
        let outstanding = self.outstanding(|write| {
            matches!(write, Write::UpdateCategory { id: queued, colors: Some(_), .. } if *queued == id)
        });
        if stored == Some(colors) && !outstanding {
            self.category_draft = None;
            return;
        }
        self.categories_notice = None;
        self.enqueue(Write::UpdateCategory {
            id,
            name: None,
            colors: Some(colors),
        });
    }

    // The list.

    fn apply_filter(&mut self) {
        self.filter_timer = None;
        let key = ListKey {
            query: js_trim(&self.filter_text).to_owned(),
            category: self.rows.key().category,
        };
        self.rows.set_key(key);
    }

    fn create_tag(&mut self, name: &str, category_id: Option<i64>) {
        let trimmed = js_trim(name);
        let refused = |key: &'static str| StatusMessage::FailedKey {
            prefix: CREATE_TAG_ERROR,
            key,
            params: Params::new(),
        };
        if trimmed.is_empty() {
            self.list_notice = Some(refused(EMPTY_NAME));
            return;
        }
        let Some(name) = normalize_tags(vec![trimmed.to_owned()]).pop() else {
            self.list_notice = Some(refused(INVALID_NAME));
            return;
        };
        self.list_notice = None;
        self.enqueue(Write::CreateTag { name, category_id });
    }

    // The modal.

    fn open_editor(&mut self, tag_id: i64, effects: &mut Vec<TagsEffect>) {
        self.close_editor();
        self.editor = Some(TagEditor::loading(tag_id));
        let token = self.issue(Pending::Definition { tag_id });
        effects.push(TagsEffect::Call(TagsCall::GetDefinition { token, tag_id }));
        let token = self.issue(Pending::Links { tag_id });
        effects.push(TagsEffect::Call(TagsCall::GetLinks { token, tag_id }));
    }

    fn close_editor(&mut self) {
        self.commit_tag_colors();
        // A confirmation lies over the modal and goes with it; a confirmed operation
        // runs on.
        if !self.tag_operation_running() {
            self.tag_operation = None;
        }
        self.editor = None;
        self.pending.retain(|_, pending| {
            !matches!(
                pending,
                Pending::Definition { .. }
                    | Pending::Links { .. }
                    | Pending::FindTag { .. }
                    | Pending::DeleteCount { .. }
            )
        });
    }

    fn reload_definition(&mut self, effects: &mut Vec<TagsEffect>) -> Option<RequestToken> {
        let tag_id = self.editor.as_ref().map(TagEditor::tag_id)?;
        let token = self.issue(Pending::Definition { tag_id });
        effects.push(TagsEffect::Call(TagsCall::GetDefinition { token, tag_id }));
        Some(token)
    }

    /// The modal when its tag is loaded.
    fn loaded_editor(&mut self) -> Option<&mut TagEditor> {
        self.editor
            .as_mut()
            .filter(|editor| editor.row.is_some() && editor.links.is_some())
    }

    fn set_tag_color(
        &mut self,
        slot: ColorSlot,
        value: Option<u32>,
        effects: &mut Vec<TagsEffect>,
    ) {
        let Some(editor) = self.loaded_editor() else {
            return;
        };
        editor.color_draft = Some(with_slot(editor.colors(), slot, value));
        self.tag_color_timer = Some(self.timer(COLOR_WRITE_DELAY, effects));
    }

    /// Writes the tag colours that wait for their timer.
    fn commit_tag_colors(&mut self) {
        if self.tag_color_timer.take().is_none() {
            return;
        }
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let (tag_id, stored) = (editor.tag_id, editor.stored_colors());
        let Some(colors) = editor.color_draft else {
            return;
        };
        let outstanding = self.outstanding(
            |write| matches!(write, Write::TagStyle { tag_id: queued, .. } if *queued == tag_id),
        );
        if let Some(editor) = self.editor.as_mut() {
            if colors == stored && !outstanding {
                editor.color_draft = None;
                return;
            }
            editor.notice = None;
        }
        self.enqueue(Write::TagStyle { tag_id, colors });
    }

    fn edit_meta_tags(
        &mut self,
        change: impl FnOnce(&str, &mut Vec<String>) -> Result<(), StatusMessage>,
    ) {
        let Some(editor) = self.loaded_editor() else {
            return;
        };
        let own = editor.name().unwrap_or_default().to_owned();
        let mut names = editor.meta_tags();
        let before = names.clone();
        if let Err(notice) = change(&own, &mut names) {
            editor.notice = Some(notice);
            return;
        }
        if names == before {
            return;
        }
        editor.notice = None;
        editor.meta_draft = Some(names.clone());
        let tag_id = editor.tag_id;
        self.enqueue(Write::MetaTags { tag_id, names });
    }

    /// Starts a rename of the modal's tag to `raw` (see the module's documentation).
    fn request_rename(&mut self, raw: &str, effects: &mut Vec<TagsEffect>) {
        if self.tag_operation.is_some() {
            return;
        }
        let Some(editor) = self.loaded_editor() else {
            return;
        };
        let refused = |key: &'static str| StatusMessage::FailedKey {
            prefix: RENAME_TAG_ERROR,
            key,
            params: Params::new(),
        };
        let trimmed = js_trim(raw);
        if trimmed.is_empty() {
            editor.notice = Some(refused(EMPTY_NAME));
            return;
        }
        let Some(to) = normalize_tags(vec![trimmed.to_owned()]).pop() else {
            editor.notice = Some(refused(INVALID_NAME));
            return;
        };
        let name = editor.name().unwrap_or_default().to_owned();
        editor.notice = None;
        if same_tag_name(&to, &name) {
            return;
        }
        let tag_id = editor.tag_id;
        let find_token = self.issue(Pending::FindTag { tag_id });
        effects.push(TagsEffect::Call(TagsCall::FindTag {
            token: find_token,
            name: to.clone(),
        }));
        // The merge confirmation shows the tag's media count as it is now.
        let count_token = self.reload_definition(effects);
        self.tag_operation = Some(TagOperation {
            tag_id,
            name,
            kind: OperationKind::Rename { to },
            stage: OperationStage::Checking {
                find: find_token,
                count: count_token,
                target: None,
            },
            reopen: false,
        });
    }

    /// Reads the media count of the modal's tag for its delete confirmation.
    fn request_delete(&mut self, effects: &mut Vec<TagsEffect>) {
        if self.tag_operation.is_some() {
            return;
        }
        let Some(editor) = self.loaded_editor() else {
            return;
        };
        editor.notice = None;
        let (tag_id, name) = (editor.tag_id, editor.name().unwrap_or_default().to_owned());
        let token = self.issue(Pending::DeleteCount { tag_id });
        self.tag_operation = Some(TagOperation {
            tag_id,
            name,
            kind: OperationKind::Delete,
            stage: OperationStage::Counting(token),
            reopen: false,
        });
        effects.push(TagsEffect::Call(TagsCall::GetDefinition { token, tag_id }));
    }

    /// A confirmation's Confirm (or a rename without one): the page's waiting colours
    /// are committed and its writes go out before the operation is asked for
    /// ([`Self::pump_tag_operation`]).
    fn go_ahead(&mut self, confirmed: impl Fn(&OperationStage) -> bool) {
        if !self
            .tag_operation
            .as_ref()
            .is_some_and(|operation| confirmed(&operation.stage))
        {
            return;
        }
        self.commit_tag_colors();
        self.commit_category_colors();
        if let Some(operation) = self.tag_operation.as_mut() {
            operation.stage = OperationStage::Flushing;
        }
    }

    /// A refusal of the operation before it ran: shown in the modal of its tag.
    fn drop_operation(&mut self, notice: StatusMessage) {
        let Some(operation) = self.tag_operation.take() else {
            return;
        };
        if let Some(editor) = self.editor_of(operation.tag_id) {
            editor.notice = Some(notice);
        }
    }

    /// Asks for the confirmed operation once none of the page's writes runs or waits.
    fn pump_tag_operation(&mut self, effects: &mut Vec<TagsEffect>) {
        if self.writing() || self.maintenance {
            return;
        }
        let Some(operation) = self
            .tag_operation
            .as_mut()
            .filter(|operation| operation.stage == OperationStage::Flushing)
        else {
            return;
        };
        operation.stage = OperationStage::Running;
        let (tag_id, name) = (operation.tag_id, operation.name.clone());
        effects.push(match &operation.kind {
            OperationKind::Rename { to } => TagsEffect::RenameTag {
                tag_id,
                from: name,
                to: to.clone(),
            },
            OperationKind::Delete => TagsEffect::DeleteTag { tag_id, name },
        });
    }

    /// The operation the page asked for ended.
    fn operation_ended(&mut self, outcome: TagOperationOutcome, effects: &mut Vec<TagsEffect>) {
        let tag_id = outcome.tag_id();
        let Some(operation) = self.tag_operation.take_if(|operation| {
            operation.tag_id == tag_id && operation.stage == OperationStage::Running
        }) else {
            return;
        };
        let reopen = |page: &mut Self, tag_id: i64, effects: &mut Vec<TagsEffect>| {
            if operation.reopen && page.visible && page.editor.is_none() {
                page.open_editor(tag_id, effects);
            }
        };
        match outcome {
            TagOperationOutcome::Renamed { from, summary, .. } => {
                let key = if summary.merged {
                    "settings.tags.operations.mergedShort"
                } else {
                    "settings.tags.operations.renamedShort"
                };
                reopen(self, summary.tag.id, effects);
                if let Some(editor) = self.editor_of(summary.tag.id) {
                    editor.notice = Some(StatusMessage::key_with(
                        key,
                        Params::new()
                            .with("from", from)
                            .with("to", &summary.tag.name),
                    ));
                }
            }
            TagOperationOutcome::Deleted { .. } => {}
            TagOperationOutcome::Failed { message, .. } => {
                reopen(self, tag_id, effects);
                if let Some(editor) = self.editor_of(tag_id) {
                    editor.notice = Some(message);
                }
            }
            TagOperationOutcome::Refused { .. } => {
                let prefix = match operation.kind {
                    OperationKind::Rename { .. } => RENAME_TAG_ERROR,
                    OperationKind::Delete => DELETE_TAG_ERROR,
                };
                if let Some(editor) = self.editor_of(tag_id) {
                    editor.notice = Some(StatusMessage::FailedKey {
                        prefix,
                        key: OPERATION_BUSY,
                        params: Params::new(),
                    });
                }
            }
        }
    }

    fn command(&mut self, command: TagsCommand, effects: &mut Vec<TagsEffect>) {
        match command {
            TagsCommand::Show => {
                if !self.visible {
                    self.visible = true;
                    self.load_categories(effects);
                    self.rows.invalidate();
                }
            }
            TagsCommand::Hide => {
                if self.visible {
                    self.visible = false;
                    self.commit_category_colors();
                    self.close_editor();
                    self.delete_confirm = None;
                    if self.filter_timer.is_some() {
                        self.apply_filter();
                    }
                }
            }
            TagsCommand::CreateCategory { name } => {
                if let Some(name) = self.category_name(&name) {
                    self.categories_notice = None;
                    self.enqueue(Write::CreateCategory { name });
                }
            }
            TagsCommand::RenameCategory { id, name } => {
                let Some(stored) = self.category(id).map(|category| category.name.clone()) else {
                    return;
                };
                if let Some(name) = self.category_name(&name) {
                    // Against the newest name asked for: a change back to the stored
                    // one while the first write waits is a write of its own.
                    let current = self.outstanding_category_name(id).unwrap_or(&stored);
                    if name != current {
                        self.categories_notice = None;
                        self.enqueue(Write::UpdateCategory {
                            id,
                            name: Some(name),
                            colors: None,
                        });
                    }
                }
            }
            TagsCommand::SetCategoryColor { id, slot, value } => {
                self.set_category_color(id, slot, value, effects);
            }
            TagsCommand::CommitCategoryColors { id } => {
                if self.category_draft.is_some_and(|(draft, _)| draft == id) {
                    self.commit_category_colors();
                }
            }
            TagsCommand::MoveCategory { id, direction } => {
                if self.category(id).is_some() {
                    self.categories_notice = None;
                    self.enqueue(Write::MoveCategory { id, direction });
                }
            }
            TagsCommand::RequestDeleteCategory(id) => {
                if self.category(id).is_some() {
                    self.delete_confirm = Some(id);
                }
            }
            TagsCommand::CancelDeleteCategory => self.delete_confirm = None,
            TagsCommand::ConfirmDeleteCategory => {
                let Some(id) = self.delete_confirm.take() else {
                    return;
                };
                let Some(name) = self.category(id).map(|category| category.name.clone()) else {
                    return;
                };
                if self.category_draft.is_some_and(|(draft, _)| draft == id) {
                    self.category_draft = None;
                    self.category_timer = None;
                }
                self.categories_notice = None;
                self.enqueue(Write::DeleteCategory { id, name });
            }
            TagsCommand::RetryCategories => self.load_categories(effects),
            TagsCommand::SetFilterText(text) => {
                self.filter_text = text;
                self.filter_timer = Some(self.timer(FILTER_DEBOUNCE, effects));
            }
            TagsCommand::SetCategoryFilter(category) => {
                self.filter_timer = None;
                self.rows.set_key(ListKey {
                    query: js_trim(&self.filter_text).to_owned(),
                    category,
                });
            }
            TagsCommand::SetViewport { first, count } => self.rows.set_viewport(first, count),
            TagsCommand::RetryList => self.rows.retry(),
            TagsCommand::CreateTag { name, category_id } => self.create_tag(&name, category_id),
            TagsCommand::OpenEditor(tag_id) => self.open_editor(tag_id, effects),
            TagsCommand::CloseEditor => self.close_editor(),
            TagsCommand::SetTagCategory(category_id) => {
                let Some(editor) = self.loaded_editor() else {
                    return;
                };
                let tag_id = editor.tag_id;
                let stored = editor.tag().map(|tag| tag.category_id);
                // Against the newest category asked for, like the rename above.
                let current = self.outstanding_tag_category(tag_id).or(stored);
                if current == Some(category_id) {
                    return;
                }
                if let Some(editor) = self.loaded_editor() {
                    editor.notice = None;
                }
                self.enqueue(Write::TagCategory {
                    tag_id,
                    category_id,
                });
            }
            TagsCommand::ChooseIcon => {
                if self.dialog_waiting.is_some() {
                    return;
                }
                let Some(tag_id) = self.loaded_editor().map(|editor| editor.tag_id) else {
                    return;
                };
                self.last_dialog += 1;
                let op = OperationId::from_value(TAGS_DIALOG_BASE + self.last_dialog);
                self.dialog_request = Some(PathDialogRequest {
                    op,
                    kind: PathDialogKind::OpenFile {
                        extensions: &["png"],
                    },
                    title: DialogTitle::Key(ICON_DIALOG_TITLE),
                });
                self.dialog_waiting = Some((op, tag_id));
            }
            TagsCommand::PasteIcon(source) => {
                // The file dialog's answer is the icon the user is choosing now.
                if self.dialog_waiting.is_some() {
                    return;
                }
                let Some(editor) = self.loaded_editor() else {
                    return;
                };
                let tag_id = editor.tag_id;
                editor.notice = match &source {
                    IconSource::Bytes(_) | IconSource::Path(_) => None,
                    IconSource::TooLarge => Some(StatusMessage::failed(
                        EDITOR_SAVE_ERROR,
                        tag_errors::ICON_FILE_TOO_LARGE,
                    )),
                    IconSource::Unsupported => Some(StatusMessage::key(CLIPBOARD_UNSUPPORTED)),
                    IconSource::Empty => Some(StatusMessage::key(CLIPBOARD_NO_PICTURE)),
                };
                match source {
                    IconSource::Bytes(bytes) => self.enqueue(Write::TagIconBytes {
                        tag_id,
                        bytes: Arc::new(bytes),
                    }),
                    IconSource::Path(path) => self.enqueue(Write::TagIcon { tag_id, path }),
                    IconSource::TooLarge | IconSource::Unsupported | IconSource::Empty => {}
                }
            }
            TagsCommand::ClearIcon => {
                let Some(editor) = self.loaded_editor() else {
                    return;
                };
                if editor.tag().is_some_and(|tag| tag.icon_version.is_some()) {
                    editor.notice = None;
                    let tag_id = editor.tag_id;
                    self.enqueue(Write::ClearIcon { tag_id });
                }
            }
            TagsCommand::SetTagColor { slot, value } => self.set_tag_color(slot, value, effects),
            TagsCommand::CommitTagColors => self.commit_tag_colors(),
            TagsCommand::AddMetaTag(raw) => self.edit_meta_tags(|own, names| {
                let trimmed = js_trim(&raw);
                if trimmed.is_empty() {
                    return Ok(());
                }
                let Some(name) = normalize_tags(vec![trimmed.to_owned()]).pop() else {
                    return Err(StatusMessage::FailedKey {
                        prefix: EDITOR_SAVE_ERROR,
                        key: INVALID_NAME,
                        params: Params::new(),
                    });
                };
                if same_tag_name(&name, own) {
                    return Err(StatusMessage::failed(
                        EDITOR_SAVE_ERROR,
                        tag_errors::SELF_LINK,
                    ));
                }
                if !names.iter().any(|known| same_tag_name(known, &name)) {
                    names.push(name);
                }
                Ok(())
            }),
            TagsCommand::RemoveMetaTag(name) => self.edit_meta_tags(|_, names| {
                let target = js_trim(&name).to_lowercase();
                names.retain(|known| known.to_lowercase() != target);
                Ok(())
            }),
            TagsCommand::ShowInGallery => {
                let Some(name) = self
                    .loaded_editor()
                    .and_then(|editor| editor.name().map(str::to_owned))
                else {
                    return;
                };
                self.close_editor();
                effects.push(TagsEffect::ShowInGallery(name));
            }
            TagsCommand::ShowTagInGallery(name) => {
                let name = js_trim(&name);
                if name.is_empty() {
                    return;
                }
                self.close_editor();
                effects.push(TagsEffect::ShowInGallery(name.to_owned()));
            }
            TagsCommand::RenameTag(name) => self.request_rename(&name, effects),
            TagsCommand::ConfirmTagMerge => {
                self.go_ahead(|stage| matches!(stage, OperationStage::ConfirmMerge(_)));
            }
            TagsCommand::RequestDeleteTag => self.request_delete(effects),
            TagsCommand::ConfirmDeleteTag => {
                self.go_ahead(|stage| matches!(stage, OperationStage::ConfirmDelete(_)));
            }
            TagsCommand::CancelTagMerge | TagsCommand::CancelDeleteTag => {
                if !self.tag_operation_running() {
                    self.tag_operation = None;
                }
            }
        }
    }

    fn fired(&mut self, token: RequestToken) {
        if self.filter_timer == Some(token) {
            self.apply_filter();
        } else if self.tag_color_timer == Some(token) {
            // Committed as if the view had asked: the timer is the one waiting.
            self.commit_tag_colors();
        } else if self.category_timer == Some(token) {
            self.commit_category_colors();
        }
    }

    fn icon_picked(&mut self, op: OperationId, result: Result<Option<String>, String>) {
        if self.dialog_waiting.map(|(waiting, _)| waiting) != Some(op) {
            return;
        }
        let Some((_, tag_id)) = self.dialog_waiting.take() else {
            return;
        };
        self.dialog_request = None;
        match result {
            Ok(Some(path)) => {
                if let Some(editor) = self
                    .editor
                    .as_mut()
                    .filter(|editor| editor.tag_id == tag_id)
                {
                    editor.notice = None;
                }
                self.enqueue(Write::TagIcon { tag_id, path });
            }
            Ok(None) => {}
            Err(error) => {
                if let Some(editor) = self
                    .editor
                    .as_mut()
                    .filter(|editor| editor.tag_id == tag_id)
                {
                    editor.notice = Some(StatusMessage::Failed {
                        prefix: EDITOR_SAVE_ERROR,
                        detail: error,
                        raw: true,
                    });
                }
            }
        }
    }

    fn library_reset(&mut self, effects: &mut Vec<TagsEffect>) {
        // The reset of the operation the page asked for: it is told how it ended next,
        // and opens the modal again if it was open on the tag now.
        let editing = self.editor.as_ref().map(TagEditor::tag_id);
        self.tag_operation = self
            .tag_operation
            .take()
            .filter(|operation| operation.stage == OperationStage::Running)
            .map(|operation| TagOperation {
                reopen: editing == Some(operation.tag_id),
                ..operation
            });
        self.pending.clear();
        self.queue.clear();
        self.in_flight = None;
        self.categories = Arc::new(Vec::new());
        self.categories_loaded = false;
        self.categories_error = None;
        self.categories_notice = None;
        self.category_draft = None;
        self.category_timer = None;
        self.delete_confirm = None;
        self.rows.clear();
        self.list_notice = None;
        self.editor = None;
        self.tag_color_timer = None;
        self.dialog_request = None;
        self.dialog_waiting = None;
        if self.visible {
            self.load_categories(effects);
        }
    }

    /// Puts a tag's canonical definition wherever the page shows it.
    fn publish_tag(&mut self, tag: &TagInfo) {
        self.rows.patch(tag);
        if let Some(editor) = &mut self.editor {
            editor.patch(tag);
        }
    }

    /// The modal of `tag_id`, if it is the one open.
    fn editor_of(&mut self, tag_id: i64) -> Option<&mut TagEditor> {
        self.editor
            .as_mut()
            .filter(|editor| editor.tag_id == tag_id)
    }

    fn reply(&mut self, token: RequestToken, reply: TagsReply, effects: &mut Vec<TagsEffect>) {
        let Some(pending) = self.pending.remove(&token) else {
            return;
        };
        match (pending, reply) {
            (Pending::Categories, TagsReply::Categories(result)) => match result {
                Ok(categories) => {
                    self.categories = Arc::new(categories);
                    self.categories_loaded = true;
                    self.categories_error = None;
                    if let TagCategoryFilter::Category(id) = self.rows.key().category {
                        if self.category(id).is_none() {
                            self.command(
                                TagsCommand::SetCategoryFilter(TagCategoryFilter::All),
                                effects,
                            );
                        }
                    }
                }
                Err(error) => {
                    self.categories_error =
                        Some(StatusMessage::failed(CATEGORIES_LOAD_ERROR, error.text()));
                }
            },
            (Pending::Page { key, page }, TagsReply::Page(result)) => {
                self.rows.answer(&key, page, token, result);
            }
            (Pending::Definition { tag_id }, TagsReply::Definition(result)) => {
                if self.editor_of(tag_id).is_none() {
                    return;
                }
                let rename_waiting = self.tag_operation.as_ref().is_some_and(|operation| {
                    operation.tag_id == tag_id
                        && matches!(
                            operation.stage,
                            OperationStage::Checking {
                                count: Some(waiting),
                                ..
                            } if waiting == token
                        )
                });
                match result {
                    Ok(Some(row)) => {
                        if let Some(editor) = self.editor_of(tag_id) {
                            editor.row = Some(row);
                        }
                        if rename_waiting {
                            if let Some(operation) = self.tag_operation.as_mut() {
                                if let OperationStage::Checking { count, target, .. } =
                                    &mut operation.stage
                                {
                                    *count = None;
                                    if let Some(target) = target.take() {
                                        operation.stage = OperationStage::ConfirmMerge(target);
                                    }
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        if let Some(editor) = self.editor_of(tag_id) {
                            editor.load_error = Some(StatusMessage::failed(
                                EDITOR_LOAD_ERROR,
                                tag_errors::TAG_NOT_FOUND,
                            ));
                        }
                        if rename_waiting {
                            self.drop_operation(StatusMessage::failed(
                                RENAME_TAG_ERROR,
                                tag_errors::TAG_NOT_FOUND,
                            ));
                        }
                    }
                    Err(error) => {
                        let text = error.text().to_owned();
                        if let Some(editor) = self.editor_of(tag_id) {
                            editor.load_error =
                                Some(StatusMessage::failed(EDITOR_LOAD_ERROR, &text));
                        }
                        if rename_waiting {
                            self.drop_operation(StatusMessage::failed(RENAME_TAG_ERROR, text));
                        }
                    }
                }
            }
            (Pending::FindTag { tag_id }, TagsReply::Found(result)) => {
                let checking = self.tag_operation.as_ref().is_some_and(|operation| {
                    operation.tag_id == tag_id
                        && matches!(
                            operation.stage,
                            OperationStage::Checking { find, .. } if find == token
                        )
                });
                if !checking {
                    return;
                }
                match result {
                    Ok(Some(target)) if target.tag.id != tag_id => {
                        if let Some(operation) = self.tag_operation.as_mut() {
                            let count_ready = matches!(
                                operation.stage,
                                OperationStage::Checking { count: None, .. }
                            );
                            if count_ready {
                                operation.stage = OperationStage::ConfirmMerge(target);
                            } else if let OperationStage::Checking {
                                target: pending_target,
                                ..
                            } = &mut operation.stage
                            {
                                *pending_target = Some(target);
                            }
                        }
                    }
                    // The name is the tag's own: nothing to rename.
                    Ok(Some(_)) => self.tag_operation = None,
                    Ok(None) => self.go_ahead(|stage| {
                        matches!(stage, OperationStage::Checking { find, .. } if *find == token)
                    }),
                    Err(error) => {
                        self.drop_operation(StatusMessage::failed(RENAME_TAG_ERROR, error.text()));
                    }
                }
            }
            (Pending::DeleteCount { tag_id }, TagsReply::Definition(result)) => {
                let counting = self.tag_operation.as_ref().is_some_and(|operation| {
                    operation.tag_id == tag_id && operation.stage == OperationStage::Counting(token)
                });
                if !counting {
                    return;
                }
                match result {
                    Ok(Some(row)) => {
                        let media_count = row.media_count;
                        if let Some(editor) = self.editor_of(tag_id) {
                            editor.row = Some(row);
                        }
                        if let Some(operation) = self.tag_operation.as_mut() {
                            operation.stage = OperationStage::ConfirmDelete(media_count);
                        }
                    }
                    Ok(None) => self.drop_operation(StatusMessage::failed(
                        DELETE_TAG_ERROR,
                        tag_errors::TAG_NOT_FOUND,
                    )),
                    Err(error) => {
                        self.drop_operation(StatusMessage::failed(DELETE_TAG_ERROR, error.text()));
                    }
                }
            }
            (Pending::Links { tag_id }, TagsReply::Links(result)) => {
                let Some(editor) = self.editor_of(tag_id) else {
                    return;
                };
                match result {
                    Ok(links) => editor.links = Some(Arc::new(links)),
                    Err(error) => {
                        editor.load_error =
                            Some(StatusMessage::failed(EDITOR_LOAD_ERROR, error.text()));
                    }
                }
            }
            (Pending::Write(write), reply) => {
                if self.in_flight == Some(token) {
                    self.in_flight = None;
                }
                self.write_answered(write, reply, effects);
            }
            _ => {}
        }
    }

    fn write_answered(&mut self, write: Write, reply: TagsReply, effects: &mut Vec<TagsEffect>) {
        match (write, reply) {
            (Write::CreateCategory { name }, TagsReply::Category(result)) => match result {
                Ok(category) => {
                    self.upsert_category(category);
                    self.category_creations += 1;
                    self.categories_notice = Some(StatusMessage::key_with(
                        "settings.tags.categories.created",
                        Params::new().with("name", name),
                    ));
                    effects.push(TagsEffect::DefinitionsChanged);
                }
                Err(error) => {
                    self.categories_notice =
                        Some(StatusMessage::failed(CATEGORY_SAVE_ERROR, error.text()));
                }
            },
            (Write::UpdateCategory { id, .. }, TagsReply::Category(result)) => {
                let waiting = self.category_timer.is_some()
                    || self.outstanding(|write| {
                        matches!(write, Write::UpdateCategory { id: queued, colors: Some(_), .. } if *queued == id)
                    });
                let drafted = self
                    .category_draft
                    .filter(|(draft, _)| *draft == id && !waiting)
                    .map(|(_, colors)| colors);
                match result {
                    Ok(category) => {
                        if drafted == Some((category.text_color, category.bg_color)) {
                            self.category_draft = None;
                        }
                        self.upsert_category(category);
                        effects.push(TagsEffect::DefinitionsChanged);
                    }
                    Err(error) => {
                        if drafted.is_some() {
                            self.category_draft = None;
                        }
                        self.categories_notice =
                            Some(StatusMessage::failed(CATEGORY_SAVE_ERROR, error.text()));
                    }
                }
            }
            (Write::DeleteCategory { id, name }, TagsReply::CategoryDeleted(result)) => {
                match result {
                    Ok(count) => {
                        let categories = self
                            .categories
                            .iter()
                            .filter(|category| category.id != id)
                            .cloned()
                            .collect();
                        self.categories = Arc::new(categories);
                        self.categories_notice = Some(StatusMessage::key_with(
                            "settings.tags.categories.deleted",
                            Params::new().with("name", name).with("count", count),
                        ));
                        if self.rows.key().category == TagCategoryFilter::Category(id) {
                            self.command(
                                TagsCommand::SetCategoryFilter(TagCategoryFilter::All),
                                effects,
                            );
                        }
                        // Positions close up, and the tags of the category lost it.
                        self.load_categories(effects);
                        self.rows.invalidate();
                        self.reload_definition(effects);
                        effects.push(TagsEffect::DefinitionsChanged);
                    }
                    Err(error) => {
                        self.categories_notice =
                            Some(StatusMessage::failed(CATEGORY_SAVE_ERROR, error.text()));
                    }
                }
            }
            (Write::MoveCategory { .. }, TagsReply::Categories(result)) => match result {
                Ok(categories) => {
                    self.categories = Arc::new(categories);
                    effects.push(TagsEffect::DefinitionsChanged);
                }
                Err(error) => {
                    self.categories_notice =
                        Some(StatusMessage::failed(CATEGORY_SAVE_ERROR, error.text()));
                }
            },
            (Write::CreateTag { .. }, TagsReply::Tag(result)) => match result {
                Ok(tag) => {
                    self.tag_creations += 1;
                    self.list_notice = Some(StatusMessage::key_with(
                        "settings.tags.list.created",
                        Params::new().with("name", &tag.name),
                    ));
                    self.rows.invalidate();
                    effects.push(TagsEffect::DefinitionsChanged);
                    // The page may have been left while the answer was on its way: the
                    // modal belongs to the page that asked for it.
                    if self.visible {
                        self.open_editor(tag.id, effects);
                    }
                }
                Err(error) => {
                    self.list_notice = Some(StatusMessage::failed(CREATE_TAG_ERROR, error.text()));
                }
            },
            (Write::TagStyle { tag_id, .. }, TagsReply::Tag(result)) => {
                let waiting = self.tag_color_timer.is_some()
                    || self.outstanding(
                        |write| matches!(write, Write::TagStyle { tag_id: queued, .. } if *queued == tag_id),
                    );
                match result {
                    Ok(tag) => {
                        self.publish_tag(&tag);
                        effects.push(TagsEffect::DefinitionsChanged);
                        if let Some(editor) = self.editor_of(tag_id) {
                            if !waiting
                                && editor.color_draft == Some((tag.text_color, tag.bg_color))
                            {
                                editor.color_draft = None;
                            }
                        }
                    }
                    Err(error) => {
                        if let Some(editor) = self.editor_of(tag_id) {
                            if !waiting {
                                editor.color_draft = None;
                            }
                            editor.notice =
                                Some(StatusMessage::failed(EDITOR_SAVE_ERROR, error.text()));
                        }
                    }
                }
            }
            (
                write @ (Write::TagCategory { .. }
                | Write::TagIcon { .. }
                | Write::TagIconBytes { .. }
                | Write::ClearIcon { .. }),
                TagsReply::Tag(result),
            ) => {
                let (Write::TagCategory { tag_id, .. }
                | Write::TagIcon { tag_id, .. }
                | Write::TagIconBytes { tag_id, .. }
                | Write::ClearIcon { tag_id }) = write
                else {
                    return;
                };
                match result {
                    Ok(tag) => {
                        self.publish_tag(&tag);
                        // A row may leave or join the category filter.
                        if matches!(write, Write::TagCategory { .. }) {
                            self.rows.invalidate();
                        }
                        effects.push(TagsEffect::DefinitionsChanged);
                    }
                    Err(error) => {
                        if let Some(editor) = self.editor_of(tag_id) {
                            editor.notice =
                                Some(StatusMessage::failed(EDITOR_SAVE_ERROR, error.text()));
                        }
                    }
                }
            }
            (Write::MetaTags { tag_id, .. }, TagsReply::MetaTags(result)) => {
                let waiting = self.outstanding(
                    |write| matches!(write, Write::MetaTags { tag_id: queued, .. } if *queued == tag_id),
                );
                match result {
                    Ok(summary) => {
                        self.publish_tag(&summary.tag);
                        self.rows
                            .patch_meta_tag_count(tag_id, summary.meta_tags.len());
                        if let Some(editor) = self.editor_of(tag_id) {
                            if let Some(row) = &mut editor.row {
                                row.meta_tag_count =
                                    i64::try_from(summary.meta_tags.len()).unwrap_or(i64::MAX);
                            }
                            let names: Vec<String> = summary
                                .meta_tags
                                .iter()
                                .map(|tag| tag.name.clone())
                                .collect();
                            if let Some(links) = &mut editor.links {
                                Arc::make_mut(links).meta_tags = summary.meta_tags;
                            }
                            if !waiting
                                && editor
                                    .meta_draft
                                    .as_ref()
                                    .is_some_and(|draft| same_names(draft, &names))
                            {
                                editor.meta_draft = None;
                            }
                        }
                        // New meta-tags are new rows, and other rows' links changed.
                        self.rows.invalidate();
                        effects.push(TagsEffect::DefinitionsChanged);
                        effects.push(TagsEffect::RefreshTagQuery);
                    }
                    Err(error) => {
                        if let Some(editor) = self.editor_of(tag_id) {
                            if !waiting {
                                editor.meta_draft = None;
                            }
                            editor.notice =
                                Some(StatusMessage::failed(EDITOR_SAVE_ERROR, error.text()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl Model for TagsPage {
    type Input = TagsInput;
    type Effect = TagsEffect;

    fn handle(&mut self, input: TagsInput) -> Vec<TagsEffect> {
        let mut effects = Vec::new();
        match input {
            TagsInput::Command(command) => self.command(command, &mut effects),
            TagsInput::Reply { token, reply } => self.reply(token, reply, &mut effects),
            TagsInput::TimerFired(token) => self.fired(token),
            TagsInput::IconPicked { op, result } => self.icon_picked(op, result),
            TagsInput::LibraryReset => self.library_reset(&mut effects),
            TagsInput::Maintenance(on) => self.maintenance = on,
            TagsInput::TagOperationEnded(outcome) => self.operation_ended(outcome, &mut effects),
        }
        self.demand(&mut effects);
        self.pump_writes(&mut effects);
        self.pump_tag_operation(&mut effects);
        effects
    }
}

/// Runs one backend call of a [`TagsPage`] through the port. `wrap` turns its answer
/// into an input of the model that owns the inbox.
pub fn run_tags_call<I, W>(
    backend: &Arc<dyn Backend>,
    call: TagsCall,
    dispatch: &Dispatch<I>,
    wrap: W,
) where
    I: Send + 'static,
    W: Fn(TagsInput) -> I + Send + 'static,
{
    let backend = Arc::clone(backend);
    let answer =
        move |token: RequestToken, reply: TagsReply| wrap(TagsInput::Reply { token, reply });
    match call {
        TagsCall::ListCategories { token } => dispatch.call(
            "list_tag_categories",
            move || backend.list_tag_categories(),
            move |result| answer(token, TagsReply::Categories(result)),
        ),
        TagsCall::CreateCategory { token, name } => dispatch.call(
            "create_tag_category",
            move || backend.create_tag_category(name, None, None),
            move |result| answer(token, TagsReply::Category(result)),
        ),
        TagsCall::UpdateCategory {
            token,
            id,
            name,
            text_color,
            bg_color,
        } => dispatch.call(
            "update_tag_category",
            move || backend.update_tag_category(id, name, text_color, bg_color),
            move |result| answer(token, TagsReply::Category(result)),
        ),
        TagsCall::DeleteCategory { token, id } => dispatch.call(
            "delete_tag_category",
            move || backend.delete_tag_category(id),
            move |result| answer(token, TagsReply::CategoryDeleted(result)),
        ),
        TagsCall::MoveCategory {
            token,
            id,
            direction,
        } => dispatch.call(
            "move_tag_category",
            move || backend.move_tag_category(id, direction),
            move |result| answer(token, TagsReply::Categories(result)),
        ),
        TagsCall::ListTags {
            token,
            query,
            category,
            offset,
            limit,
        } => dispatch.call(
            "list_tag_definitions",
            move || backend.list_tag_definitions(query, category, offset, limit),
            move |result| answer(token, TagsReply::Page(result)),
        ),
        TagsCall::CreateTag {
            token,
            name,
            category_id,
        } => dispatch.call(
            "create_tag",
            move || backend.create_tag(name, category_id),
            move |result| answer(token, TagsReply::Tag(result)),
        ),
        TagsCall::GetDefinition { token, tag_id } => dispatch.call(
            "get_tag_definition",
            move || backend.get_tag_definition(tag_id),
            move |result| answer(token, TagsReply::Definition(result)),
        ),
        TagsCall::FindTag { token, name } => dispatch.call(
            "find_tag_definition",
            move || backend.find_tag_definition(name),
            move |result| answer(token, TagsReply::Found(result)),
        ),
        TagsCall::GetLinks { token, tag_id } => dispatch.call(
            "get_tag_links",
            move || backend.get_tag_links(tag_id),
            move |result| answer(token, TagsReply::Links(result)),
        ),
        TagsCall::UpdateStyle {
            token,
            tag_id,
            text_color,
            bg_color,
        } => dispatch.call(
            "update_tag_style",
            move || backend.update_tag_style(tag_id, text_color, bg_color),
            move |result| answer(token, TagsReply::Tag(result)),
        ),
        TagsCall::SetCategory {
            token,
            tag_id,
            category_id,
        } => dispatch.call(
            "set_tag_category",
            move || backend.set_tag_category(tag_id, category_id),
            move |result| answer(token, TagsReply::Tag(result)),
        ),
        TagsCall::SetIcon {
            token,
            tag_id,
            path,
        } => dispatch.call(
            "set_tag_icon",
            move || backend.set_tag_icon(tag_id, path),
            move |result| answer(token, TagsReply::Tag(result)),
        ),
        TagsCall::SetIconBytes {
            token,
            tag_id,
            bytes,
        } => dispatch.call(
            "set_tag_icon_bytes",
            // The queue's copy is let go when the write ends; the port takes its own.
            move || backend.set_tag_icon_bytes(tag_id, Arc::unwrap_or_clone(bytes)),
            move |result| answer(token, TagsReply::Tag(result)),
        ),
        TagsCall::ClearIcon { token, tag_id } => dispatch.call(
            "clear_tag_icon",
            move || backend.clear_tag_icon(tag_id),
            move |result| answer(token, TagsReply::Tag(result)),
        ),
        TagsCall::SetMetaTags {
            token,
            tag_id,
            names,
        } => dispatch.call(
            "set_tag_meta_tags",
            move || backend.set_tag_meta_tags(tag_id, names),
            move |result| answer(token, TagsReply::MetaTags(result)),
        ),
    }
}
