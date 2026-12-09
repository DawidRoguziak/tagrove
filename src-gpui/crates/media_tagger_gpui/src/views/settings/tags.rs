//! The tags page of the settings (plan "tags v2", stage 7; ADR 0080): the categories card,
//! the card with the list of every tag, and the edit modal of one tag. The state is the
//! client's [`TagsPage`](media_tagger_client::settings::tags::TagsPage), embedded in the
//! application runtime; the view reads it and sends [`TagsCommand`]s.
//!
//! What the view keeps is what a view keeps: the text fields (the name filter, the two
//! "new" fields, and the rename field of the one category being renamed in its tile), the
//! list's scroll state, the focus
//! handles of the rows it drew, the pickers of the colours and the editor of the meta-tags
//! (made when the modal or a category's colours first open) and the two modals' state.
//!
//! # The list
//!
//! A GPUI `list` of 46 px rows with the total of the filtered list as its length. Only the
//! rows near the visible part are built. The visible rows are worked out from the list's
//! scroll offset every time the page is drawn ([`rows_in_view`]), sent to the model when
//! they change, and their icons are asked for in the same pass. A scroll of the list draws
//! the page again (the list's scroll handler), so a wheel turn or a drag of the bar reaches
//! the model. The list starts at its top again when the model counts a reset (a new
//! filter).
//!
//! # The modal
//!
//! One [`Modal`] of the large size, as high as its content up to `measures::editor_height`
//! (`Modal::max_height`), with no padding of its own: a header (pencil, title, media count,
//! ×), a body of two columns that scrolls as a whole when the content is taller (the
//! columns stack below `measures::EDITOR_STACK_BELOW`) and a footer with the actions.
//! While it fades out, the editor it showed is kept (`TagsState::last_editor`), so the
//! closing dialog does not change under the eye. The
//! pickers are the shared ones of `ui::color_picker`: a change is a draft in the model (the
//! preview shows it at once), a commit (the end of a drag, Enter in the hex field, a
//! swatch) writes it. The meta-tags are the lightbox's tag editor with its own
//! suggestions; an added or removed chip is a command, and the model keeps it as a draft
//! until the write answers.
//!
//! # Names for the window driver
//!
//! Every control has a stable element id that is also its debug selector: `tags-page:*` for
//! the page and `tag-editor:*` for the modal (listed in
//! `docs/subsystems/settings-operations.md`, "Tags page"). The driver's own `locate` names
//! are the allowlist of [`Target`]: buttons by their label key
//! (`button:settings.tags.list.newTag`, `button:settings.tags.editor.chooseIcon`, ...) and
//! fields by id (`field:tags-filter`, `field:tags-new-tag`, `field:tags-new-category`; the
//! meta-tag field is the tag editor's `field:lightbox-tag`).

use std::collections::{HashMap, HashSet};

use gpui::{
    div, list, prelude::*, px, AnyElement, App, ClickEvent, Context, Entity, FocusHandle,
    Focusable, ListAlignment, ListOffset, ListState, Role, SharedString, Subscription, Window,
};
use media_tagger_client::{
    controls::{
        category_badge_colors, color_picker::ColorPickerTexts, rgba_of, tag_chip_colors,
        ButtonVariant, FocusRing, SpinnerSize, TagChipSize,
    },
    i18n::{I18n, Language, Params},
    icons::IconName,
    library::TagStyle,
    overlay::{ModalSize, ModalSnapshot},
    runtime::RuntimeInput,
    settings::{
        layout::{self, tags as measures},
        status::StatusMessage,
        tags::{
            rows_in_view, ColorPair, ColorSlot, IconSource, ListState as ListShown, MergeConfirm,
            RowState, TagDeleteConfirm, TagEditor as TagModal, TagsCommand, TagsInput,
            TAG_ROW_HEIGHT,
        },
        OperationSection,
    },
    tagging::{SuggestionPlacement, TagEditorVariant},
    text::FieldChrome,
    theme::{Theme, ThemeName, RADII, TYPOGRAPHY},
};
use media_tagger_core::models::{TagCategory, TagCategoryFilter, TagCategoryMove, TagInfo};

use super::{card, description, group_label, heading, row, text_step, SettingsView};
use crate::{
    control::hooks::{self, Target},
    runtime::{self, Runtime},
    ui::{
        badge::Badge,
        button::Button,
        color_picker::{ColorPicker, ColorPickerCommit, ColorPickerEvent},
        focus_visible, fonts,
        modal::{self, Modal, ModalEvent, ModalState},
        scrollbar::{OverlayScrollbar, ScrollArea},
        segmented::{SegmentedControl, SegmentedEvent, SegmentedOption},
        spinner::Spinner,
        tag_chip::{icon_of, show_icons, TagChip, TagLook},
        text_input::{actions as field_actions, TextInput, TextInputEvent},
        theme::{self, color, focus_ring, weight, RingBorder},
        tooltip::TooltipExt,
        window_frame,
    },
    views::tag_editor::{RemoveLabel, TagEditor as MetaTagEditor, TagEditorEvent, TagEditorProps},
};

/// The page's two cards and the list.
pub const TAGS_SECTION_SELECTOR: &str = "tags-settings-section";
pub const CATEGORIES_CARD_SELECTOR: &str = "tags-page:categories";
pub const TAGS_CARD_SELECTOR: &str = "tags-page:tags";
pub const LIST_SELECTOR: &str = "tags-page:list";
/// The bordered box of the table (its header band and the list), the band, the filter bar
/// and the "N total" badge of the card's header.
pub const TABLE_SELECTOR: &str = "tags-page:table";
pub const TABLE_HEADER_SELECTOR: &str = "tags-page:table-header";
pub const FILTER_BAR_SELECTOR: &str = "tags-page:filter-bar";
pub const TOTAL_BADGE_SELECTOR: &str = "tags-page:total";
pub const LIST_EMPTY_SELECTOR: &str = "tags-page:list-empty";
pub const LIST_LOADER_SELECTOR: &str = "tags-page:list-loader";
pub const CATEGORIES_LOADER_SELECTOR: &str = "tags-page:categories-loader";
pub const CATEGORIES_NOTICE_SELECTOR: &str = "tags-page:categories-notice";
pub const LIST_NOTICE_SELECTOR: &str = "tags-page:list-notice";
pub const MAINTENANCE_NOTICE_SELECTOR: &str = "tags-page:maintenance";
pub const LIST_ERROR_SELECTOR: &str = "tags-page:list-error";
pub const CATEGORIES_ERROR_SELECTOR: &str = "tags-page:categories-error";

/// The fields and buttons of the page, by element id (also their debug selectors).
pub const NEW_CATEGORY_FIELD_ID: &str = "tags-page:category-new-name";
pub const ADD_CATEGORY_ID: &str = "tags-page:category-add";
pub const CATEGORIES_RETRY_ID: &str = "tags-page:categories-retry";
pub const CATEGORY_DELETE_CONFIRM_ID: &str = "tags-page:category-delete-confirm";
pub const CATEGORY_DELETE_CANCEL_ID: &str = "tags-page:category-delete-cancel";
pub const FILTER_FIELD_ID: &str = "tags-page:filter";
pub const CATEGORY_FILTER_SELECTOR: &str = "tags-page:category-filter";
pub const NEW_TAG_FIELD_ID: &str = "tags-page:new-name";
pub const NEW_TAG_ID: &str = "tags-page:new";
pub const LIST_RETRY_ID: &str = "tags-page:retry";

/// The key context of the edit modal's content (beside the modal's own): Ctrl+V and
/// Shift+Insert there are [`PasteIcon`].
pub const EDITOR_KEY_CONTEXT: &str = "TagEditorDialog";

gpui::actions!(
    tags_page,
    [
        /// Ctrl+V in the edit modal: the tag's icon from what the clipboard holds. In a
        /// text field of the modal the keys are the field's paste, which the modal takes
        /// in the capture phase when the clipboard holds a picture and no text.
        PasteIcon,
    ]
);

/// The keys of the edit modal.
pub fn key_bindings() -> Vec<gpui::KeyBinding> {
    let context = Some(EDITOR_KEY_CONTEXT);
    vec![
        gpui::KeyBinding::new("ctrl-v", PasteIcon, context),
        gpui::KeyBinding::new("shift-insert", PasteIcon, context),
    ]
}

/// What the clipboard holds as the source of an icon: its first picture, else its text
/// when that names one local file.
pub fn icon_source(item: Option<&gpui::ClipboardItem>) -> IconSource {
    let Some(item) = item else {
        return IconSource::Empty;
    };
    let picture = item.entries().iter().find_map(|entry| match entry {
        gpui::ClipboardEntry::Image(image) => Some(image),
        _ => None,
    });
    if let Some(image) = picture {
        let supported = matches!(
            image.format,
            gpui::ImageFormat::Png
                | gpui::ImageFormat::Jpeg
                | gpui::ImageFormat::Webp
                | gpui::ImageFormat::Gif
        );
        return IconSource::from_picture(supported, &image.bytes);
    }
    item.text()
        .map_or(IconSource::Empty, |text| IconSource::from_text(&text))
}

/// The edit modal and what it holds.
pub const EDITOR_DIALOG_ID: &str = "tag-editor";
pub const EDITOR_BODY_ID: &str = "tag-editor:body";
pub const EDITOR_NOTICE_SELECTOR: &str = "tag-editor:notice";
pub const EDITOR_MAINTENANCE_SELECTOR: &str = "tag-editor:maintenance";
pub const EDITOR_LOADER_SELECTOR: &str = "tag-editor:loader";
pub const EDITOR_NAME_ID: &str = "tag-editor:name";
pub const EDITOR_CATEGORY_SELECTOR: &str = "tag-editor:category";
pub const EDITOR_ICON_CHOOSE_ID: &str = "tag-editor:icon:choose";
pub const EDITOR_ICON_REMOVE_ID: &str = "tag-editor:icon:remove";
pub const EDITOR_TEXT_COLOR_SELECTOR: &str = "tag-editor:color:text";
pub const EDITOR_BACKGROUND_COLOR_SELECTOR: &str = "tag-editor:color:background";
/// The switch between the two colour slots, its two segments (`control:tag-color-slot-text`
/// and `-background`) and the button that chooses the theme's look for the slot shown.
pub const EDITOR_SLOT_SELECTOR: &str = "tag-editor:slot";
pub const EDITOR_COLOR_DEFAULT_ID: &str = "tag-editor:color-default";
/// The badge of the header with the number of media the tag has.
pub const EDITOR_MEDIA_COUNT_SELECTOR: &str = "tag-editor:media-count";
/// The label of the "Belongs here" box, which carries the hint as its tooltip.
pub const EDITOR_MEMBERS_LABEL_ID: &str = "tag-editor:members-label";
pub const EDITOR_PREVIEW_LIGHT_SELECTOR: &str = "tag-editor:preview:light";
pub const EDITOR_PREVIEW_DARK_SELECTOR: &str = "tag-editor:preview:dark";
pub const EDITOR_META_TAGS_SELECTOR: &str = "tag-editor:meta-tags";
pub const EDITOR_MEMBERS_SELECTOR: &str = "tag-editor:members";
/// The line that counts the members the dialog leaves out.
pub const EDITOR_MEMBERS_MORE_SELECTOR: &str = "tag-editor:members-more";
pub const EDITOR_SHOW_ID: &str = "tag-editor:show";
pub const EDITOR_DELETE_ID: &str = "tag-editor:delete";
pub const EDITOR_CLOSE_ID: &str = "tag-editor:close";
/// The × of the header.
pub const EDITOR_CLOSE_X_ID: &str = "tag-editor:close-x";
/// The Rename button beside the name field.
pub const EDITOR_RENAME_ID: &str = "tag-editor:rename";
/// The line of a rename or delete that runs on the settings runner.
pub const EDITOR_OPERATION_SELECTOR: &str = "tag-editor:operation";
/// The line of the tags section of the runner on the tags card: the last rename,
/// merge or delete.
pub const TAGS_STATUS_SELECTOR: &str = "tags-page:status";
/// The merge confirmation of a rename and the delete confirmation of a tag, drawn over
/// the modal.
pub const MERGE_CONFIRM_ID: &str = "tag-editor:merge-confirm";
pub const MERGE_CANCEL_ID: &str = "tag-editor:merge-cancel";
pub const MERGE_MESSAGE_SELECTOR: &str = "tag-editor:merge-message";
pub const TAG_DELETE_CONFIRM_ID: &str = "tag-editor:delete-confirm";
pub const TAG_DELETE_CANCEL_ID: &str = "tag-editor:delete-cancel";
pub const TAG_DELETE_MESSAGE_SELECTOR: &str = "tag-editor:delete-message";

/// The element id and debug selector of the row of the tag named `name`.
pub fn row_id(name: &str) -> SharedString {
    format!("tags-page:row:{name}").into()
}

/// The element id and debug selector of the edit button of the row of the tag named `name`.
pub fn row_edit_id(name: &str) -> SharedString {
    format!("tags-page:row-edit:{name}").into()
}

/// The element id and debug selector of the "Show in gallery" button of the row of the tag
/// named `name`.
pub fn row_gallery_id(name: &str) -> SharedString {
    format!("tags-page:row-gallery:{name}").into()
}

/// The element id and debug selector of the filter button of `filter`.
pub fn category_filter_id(filter: TagCategoryFilter) -> SharedString {
    match filter {
        TagCategoryFilter::All => "tags-page:category-filter:all".into(),
        TagCategoryFilter::Uncategorized => "tags-page:category-filter:none".into(),
        TagCategoryFilter::Category(id) => format!("tags-page:category-filter:{id}").into(),
    }
}

/// A control of a category's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryControl {
    /// The tile.
    Row,
    /// The name, shown as text; the field that renames it in place carries `Name`.
    Label,
    /// The in-place rename field, while the pencil has turned the label into one.
    Name,
    /// The pencil.
    Rename,
    Colors,
    Up,
    Down,
    Delete,
    /// The pickers of the default colours, while they are open.
    Pickers,
}

/// The element id and debug selector of a control of the row of category `id`.
pub fn category_control_id(control: CategoryControl, id: i64) -> SharedString {
    let name = match control {
        CategoryControl::Row => return format!("tags-page:category:{id}").into(),
        CategoryControl::Label => "label",
        CategoryControl::Name => "name",
        CategoryControl::Rename => "rename",
        CategoryControl::Colors => "colors",
        CategoryControl::Up => "up",
        CategoryControl::Down => "down",
        CategoryControl::Delete => "delete",
        CategoryControl::Pickers => "pickers",
    };
    format!("tags-page:category:{id}:{name}").into()
}

/// The element id and debug selector of the category choice of the modal: `None` is "No
/// category".
pub fn category_choice_id(category: Option<i64>) -> SharedString {
    match category {
        None => "tag-editor:category:none".into(),
        Some(id) => format!("tag-editor:category:{id}").into(),
    }
}

/// The element id and debug selector of the "Belongs here" chip of the tag named `name`.
pub fn member_id(name: &str) -> SharedString {
    format!("tag-editor:member:{name}").into()
}

/// The debug selector of the preview chip of the icon, at `size` (`search`, `editor`,
/// `list`), and of its icon.
pub fn icon_preview_selector(size: &str) -> String {
    format!("tag-editor:icon:preview:{size}")
}

/// How many focus handles the page keeps before it lets go of the ones its last frames
/// did not draw.
const FOCUS_HANDLES_KEPT: usize = 200;

/// The focus handle a control needs, by what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum FocusKey {
    Row(i64),
    Member(i64),
    /// The pencil of a category's tile.
    CategoryPencil(i64),
}

/// The pickers, the name field and the meta-tag editor of the modal, made when it first
/// opens.
struct EditorParts {
    text: Entity<ColorPicker>,
    background: Entity<ColorPicker>,
    /// The colour the dialog shows a picker for (both pickers live on; only this one is
    /// drawn) and the switch that chooses it.
    slot: ColorSlot,
    slot_control: Entity<SegmentedControl>,
    meta: Entity<MetaTagEditor>,
    name: Entity<TextInput>,
    /// The tag and the stored name the name field was last given: a text being typed
    /// stays until the tag or its stored name changes.
    name_stamp: Option<(i64, String)>,
    /// The header's close button keeps this handle, so the view knows when the focus is
    /// on it.
    close_focus: FocusHandle,
    /// The dialog opened (or moved to another tag) and has not yet put the focus on the
    /// name field: the tag loads after the dialog opens, the name field is drawn only
    /// once it has, and the layer's initial focus found it missing. See
    /// `SettingsView::focus_editor_name`.
    focus_name: bool,
    /// What the editor's props were made from: the chips, the language, whether it is
    /// disabled.
    meta_stamp: Option<(Vec<String>, Language, bool)>,
    /// The tag the meta-tag field was last synced for: its unsent text belongs to that
    /// tag only, so another tag (or the same one opened again) starts with an empty field.
    meta_tag_id: Option<i64>,
    _subscriptions: Vec<Subscription>,
}

/// The two pickers of a category's default colours, shared by the rows (one is open at
/// a time).
struct CategoryParts {
    text: Entity<ColorPicker>,
    background: Entity<ColorPicker>,
    _subscriptions: Vec<Subscription>,
}

/// The category whose name is being edited in its tile, and the field that edits it.
///
/// The edit ends when the field no longer has the focus (`SettingsView::tags_section` looks
/// at every frame): a click elsewhere or a Tab out cancels it.
struct CategoryRename {
    id: i64,
    input: Entity<TextInput>,
}

/// What the page keeps of the tags page.
pub(super) struct TagsState {
    new_category: Entity<TextInput>,
    filter: Entity<TextInput>,
    new_tag: Entity<TextInput>,
    /// The one category being renamed in its tile (the pencil makes the field, Enter or
    /// Escape or a loss of focus ends it).
    rename: Option<CategoryRename>,
    /// The category whose default colours are open.
    colors_open: Option<i64>,
    category_parts: Option<CategoryParts>,
    list: ListState,
    list_bar: OverlayScrollbar,
    /// The length the list was last given, and the width it had when the row heights were
    /// last given (the list forgets them when its width changes).
    list_total: usize,
    list_width: f32,
    seen_resets: u64,
    seen_category_creations: u64,
    seen_tag_creations: u64,
    /// The rows in view the model was last told.
    sent_viewport: Option<(usize, usize)>,
    focus: HashMap<FocusKey, FocusHandle>,
    /// The keys of the handles asked for since the last frame began.
    focus_seen: HashSet<FocusKey>,
    modal: Entity<ModalState>,
    delete_modal: Entity<ModalState>,
    delete_snapshot: ModalSnapshot<String>,
    merge_modal: Entity<ModalState>,
    merge_snapshot: ModalSnapshot<Option<MergeConfirm>>,
    tag_delete_modal: Entity<ModalState>,
    tag_delete_snapshot: ModalSnapshot<Option<TagDeleteConfirm>>,
    /// The editor the modal showed last, for the dialog that fades out.
    last_editor: Option<TagModal>,
    parts: Option<EditorParts>,
    body_scroll: ScrollArea,
    language: Option<Language>,
}

fn field(
    label: &str,
    placeholder: &str,
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::themed(window, cx);
        input.set_chrome(FieldChrome::Boxed, cx);
        input.set_height(Some(measures::FIELD_HEIGHT), cx);
        input.set_label(label.to_owned(), cx);
        input.set_placeholder(placeholder.to_owned(), cx);
        input
    })
}

fn picker_texts(i18n: &I18n<'_>, label_key: &str) -> ColorPickerTexts {
    let mut texts = ColorPickerTexts::new(i18n);
    texts.label = i18n.t(label_key);
    texts
}

fn slot_key(slot: ColorSlot) -> &'static str {
    match slot {
        ColorSlot::Text => "settings.tags.editor.textColor",
        ColorSlot::Background => "settings.tags.editor.backgroundColor",
    }
}

/// The value of a segment of the colour slot switch.
fn slot_value(slot: ColorSlot) -> &'static str {
    match slot {
        ColorSlot::Text => "text",
        ColorSlot::Background => "background",
    }
}

/// The E2E control id of the segment of `slot` (`control:tag-color-slot-<slot>`).
fn slot_target(slot: ColorSlot) -> String {
    format!("tag-color-slot-{}", slot_value(slot))
}

/// What a confirmation of the tags page shows and sends.
struct ConfirmDialog {
    id: &'static str,
    modal: Entity<ModalState>,
    title: String,
    message: String,
    message_selector: &'static str,
    confirm_id: &'static str,
    confirm_key: &'static str,
    confirm: TagsCommand,
    cancel_id: &'static str,
    cancel: TagsCommand,
}

impl TagsState {
    pub(super) fn new(
        runtime: &Entity<Runtime>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) -> (Self, Vec<Subscription>) {
        let i18n = &runtime.read(cx).i18n();
        let new_category = field(
            &i18n.t("settings.tags.categories.newPlaceholder"),
            &i18n.t("settings.tags.categories.newPlaceholder"),
            window,
            cx,
        );
        let filter = field(
            &i18n.t("settings.tags.list.filterLabel"),
            &i18n.t("settings.tags.list.filterPlaceholder"),
            window,
            cx,
        );
        // The page keeps its filter while the settings are closed: the field shows it
        // again. The field's change handler ignores a text the model already has.
        let kept_filter = runtime
            .read(cx)
            .model()
            .tags_page()
            .filter_text()
            .to_owned();
        if !kept_filter.is_empty() {
            filter.update(cx, |input, cx| input.set_text(&kept_filter, cx));
        }
        filter.update(cx, |input, cx| {
            input.set_leading_icon(Some(IconName::Search), cx)
        });
        let new_tag = field(
            &i18n.t("settings.tags.list.newTag"),
            &i18n.t("settings.tags.list.newTagPlaceholder"),
            window,
            cx,
        );
        let modal = cx.new(ModalState::new);
        let delete_modal = cx.new(ModalState::new);
        let merge_modal = cx.new(ModalState::new);
        let tag_delete_modal = cx.new(ModalState::new);
        let list = ListState::new(0, ListAlignment::Top, px(measures::LIST_OVERDRAW));
        // A scroll of the list draws the page again: the rows in view and their icons
        // are worked out there.
        let view = cx.entity().downgrade();
        list.set_scroll_handler(move |_, _, cx| {
            view.update(cx, |_, cx| cx.notify()).ok();
        });
        let subscriptions = vec![
            cx.subscribe(&filter, |view, input, event, cx| {
                if *event == TextInputEvent::Changed {
                    let text = input.read(cx).text().to_owned();
                    let kept = view.runtime.read(cx).model().tags_page().filter_text() == text;
                    if !kept {
                        view.tags_command(TagsCommand::SetFilterText(text), cx);
                    }
                }
            }),
            // A tag icon arrived: the rows and the chips draw it.
            cx.observe(&runtime.read(cx).tag_icon_images().clone(), |_, _, cx| {
                cx.notify()
            }),
            cx.subscribe_in(&modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.tags_command(TagsCommand::CloseEditor, cx);
                }
            }),
            cx.subscribe_in(&delete_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.tags_command(TagsCommand::CancelDeleteCategory, cx);
                }
            }),
            cx.subscribe_in(&merge_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.tags_command(TagsCommand::CancelTagMerge, cx);
                }
            }),
            cx.subscribe_in(&tag_delete_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.tags_command(TagsCommand::CancelDeleteTag, cx);
                }
            }),
        ];
        let state = Self {
            new_category,
            filter,
            new_tag,
            rename: None,
            colors_open: None,
            category_parts: None,
            list,
            list_bar: OverlayScrollbar::new(),
            list_total: 0,
            list_width: 0.0,
            seen_resets: 0,
            seen_category_creations: 0,
            seen_tag_creations: 0,
            sent_viewport: None,
            focus: HashMap::new(),
            focus_seen: HashSet::new(),
            modal,
            delete_modal,
            delete_snapshot: ModalSnapshot::new(),
            merge_modal,
            merge_snapshot: ModalSnapshot::new(),
            tag_delete_modal,
            tag_delete_snapshot: ModalSnapshot::new(),
            last_editor: None,
            parts: None,
            body_scroll: ScrollArea::new(),
            language: Some(i18n.language()),
        };
        (state, subscriptions)
    }
}

/// A line of a status: muted, or in the error colour for a refusal.
fn notice_line(
    id: &'static str,
    message: &StatusMessage,
    i18n: &I18n<'_>,
    theme: Theme,
) -> AnyElement {
    let roles = &theme.tokens().roles;
    let failed = message.error_key().is_some();
    text_step(layout::status::TEXT)
        .id(id)
        .debug_selector(move || id.to_owned())
        .role(if failed { Role::Alert } else { Role::Status })
        .text_color(color(if failed {
            roles.error
        } else {
            roles.on_surface_variant
        }))
        .child(message.resolve(i18n))
        .into_any_element()
}

/// A line that says something is on its way.
fn loading_line(
    id: &'static str,
    selector: &'static str,
    text: String,
    theme: Theme,
) -> AnyElement {
    let muted = color(theme.tokens().roles.on_surface_variant);
    text_step(layout::status::TEXT)
        .id(id)
        .debug_selector(move || selector.to_owned())
        .role(Role::Status)
        .flex()
        .items_center()
        .gap(px(layout::status::LOADER_GAP))
        .text_color(muted)
        .child(
            Spinner::new((id, 0usize), SpinnerSize::ExtraSmall)
                .color(muted)
                .theme(theme),
        )
        .child(text)
        .into_any_element()
}

/// A round swatch of a default colour (an empty ring for the theme's look).
fn dot(value: Option<u32>, theme: Theme) -> gpui::Div {
    let roles = &theme.tokens().roles;
    let dot = div()
        .flex_none()
        .size(px(measures::CATEGORY_SWATCH))
        .rounded(px(RADII.full))
        .border_1()
        .border_color(color(roles.outline_variant));
    match value {
        Some(value) => dot.bg(color(rgba_of(value))),
        None => dot,
    }
}

impl SettingsView {
    /// The model of the tags page: the shown state.
    fn tags_click(
        &self,
        command: impl Fn() -> TagsCommand + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let runtime = self.runtime.downgrade();
        move |_, _, cx| {
            runtime::send(
                &runtime,
                RuntimeInput::TagsPage(TagsInput::Command(command())),
                cx,
            )
        }
    }

    pub(super) fn tags_command(&self, command: TagsCommand, cx: &mut Context<Self>) {
        self.runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::TagsPage(TagsInput::Command(command)), cx)
        });
    }

    /// The name filter's field.
    pub fn tags_filter_input(&self) -> &Entity<TextInput> {
        &self.tags.filter
    }

    /// The "new tag" field.
    pub fn tags_new_tag_input(&self) -> &Entity<TextInput> {
        &self.tags.new_tag
    }

    /// The "new category" field.
    pub fn tags_new_category_input(&self) -> &Entity<TextInput> {
        &self.tags.new_category
    }

    /// The category being renamed in its tile, if one is.
    pub fn tags_category_renaming(&self) -> Option<i64> {
        self.tags.rename.as_ref().map(|rename| rename.id)
    }

    /// The field that renames a category in its tile, while one is being renamed.
    pub fn tags_category_rename_input(&self) -> Option<&Entity<TextInput>> {
        self.tags.rename.as_ref().map(|rename| &rename.input)
    }

    /// The list of tags.
    pub fn tags_list(&self) -> &ListState {
        &self.tags.list
    }

    /// The overlay bar of the list.
    pub fn tags_list_scrollbar(&self) -> &OverlayScrollbar {
        &self.tags.list_bar
    }

    /// The scroll state of the modal's body, with its bar.
    pub fn tag_editor_scroll(&self) -> &ScrollArea {
        &self.tags.body_scroll
    }

    /// The modal's state.
    pub fn tag_editor_modal(&self) -> &Entity<ModalState> {
        &self.tags.modal
    }

    /// The confirmation of a category's deletion.
    pub fn category_delete_modal(&self) -> &Entity<ModalState> {
        &self.tags.delete_modal
    }

    /// The merge confirmation of a rename.
    pub fn tag_merge_modal(&self) -> &Entity<ModalState> {
        &self.tags.merge_modal
    }

    /// The delete confirmation of a tag.
    pub fn tag_delete_modal(&self) -> &Entity<ModalState> {
        &self.tags.tag_delete_modal
    }

    /// The pickers of the modal: text, then background; once it has opened.
    pub fn tag_editor_pickers(&self) -> Option<[&Entity<ColorPicker>; 2]> {
        self.tags
            .parts
            .as_ref()
            .map(|parts| [&parts.text, &parts.background])
    }

    /// The header's close button, once the modal has opened.
    pub fn tag_editor_close_focus(&self) -> Option<&FocusHandle> {
        self.tags.parts.as_ref().map(|parts| &parts.close_focus)
    }

    /// The colour slot the dialog shows the picker of, once it has opened.
    pub fn tag_editor_slot(&self) -> Option<ColorSlot> {
        self.tags.parts.as_ref().map(|parts| parts.slot)
    }

    /// The modal's colour slot switch, once it has opened.
    pub fn tag_editor_slot_control(&self) -> Option<&Entity<SegmentedControl>> {
        self.tags.parts.as_ref().map(|parts| &parts.slot_control)
    }

    /// The modal's name field, once it has opened.
    pub fn tag_editor_name(&self) -> Option<&Entity<TextInput>> {
        self.tags.parts.as_ref().map(|parts| &parts.name)
    }

    /// The modal's meta-tag editor, once it has opened.
    pub fn tag_editor_meta(&self) -> Option<&Entity<MetaTagEditor>> {
        self.tags.parts.as_ref().map(|parts| &parts.meta)
    }

    /// The pickers of the open category's default colours: text, then background.
    pub fn category_pickers(&self) -> Option<[&Entity<ColorPicker>; 2]> {
        self.tags
            .category_parts
            .as_ref()
            .map(|parts| [&parts.text, &parts.background])
    }

    /// The category whose default colours are open.
    pub fn category_colors_open(&self) -> Option<i64> {
        self.tags.colors_open
    }

    /// The focus handle of the row of the tag `tag_id`, once it was drawn.
    pub fn tags_row_focus(&self, tag_id: i64) -> Option<&FocusHandle> {
        self.tags.focus.get(&FocusKey::Row(tag_id))
    }

    /// The focus handle of the member chip of the tag `tag_id` in the edit modal.
    pub fn tags_member_focus(&self, tag_id: i64) -> Option<&FocusHandle> {
        self.tags.focus.get(&FocusKey::Member(tag_id))
    }

    /// How many focus handles the tags page keeps.
    pub fn tags_focus_count(&self) -> usize {
        self.tags.focus.len()
    }

    /// Lets go of the focus handles that the last frame did not draw, except the one
    /// that has the focus. While the dialog is up none is let go: the handle it returns
    /// the focus to may belong to a row the list does not draw at the moment.
    fn prune_focus(&mut self, window: &Window, cx: &Context<Self>) {
        let seen = std::mem::take(&mut self.tags.focus_seen);
        if self.tags.modal.read(cx).is_present() {
            self.tags.focus_seen = seen;
            return;
        }
        self.tags
            .focus
            .retain(|key, handle| seen.contains(key) || handle.is_focused(window));
    }

    /// Follows the model with the state the view keeps: the texts after a language
    /// change, the list's length and scroll, the fields a creation empties, the rename
    /// fields, the modals and the pickers and editor of the open modal.
    pub(super) fn sync_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prune_focus(window, cx);
        let i18n = self.runtime.read(cx).i18n();
        let (editor, categories, total, resets, category_creations, tag_creations, delete_open) = {
            let page = self.runtime.read(cx).model().tags_page();
            let total = match page.rows().state() {
                ListShown::Rows(total) => total,
                _ => 0,
            };
            (
                page.editor().cloned(),
                page.categories().clone(),
                total,
                page.rows().scroll_resets(),
                page.category_creations(),
                page.tag_creations(),
                page.delete_confirm().is_some(),
            )
        };
        let (merge_open, tag_delete_open, renaming_locked) = {
            let model = self.runtime.read(cx).model();
            let page = model.tags_page();
            (
                page.merge_confirm().is_some(),
                page.tag_delete_confirm().is_some(),
                page.tag_operation_busy() || model.settings().is_locked(),
            )
        };

        // The texts that are not drawn every frame follow the language.
        if self.tags.language != Some(i18n.language()) {
            self.tags.language = Some(i18n.language());
            for (input, label, placeholder) in [
                (
                    &self.tags.new_category,
                    "settings.tags.categories.newPlaceholder",
                    "settings.tags.categories.newPlaceholder",
                ),
                (
                    &self.tags.filter,
                    "settings.tags.list.filterLabel",
                    "settings.tags.list.filterPlaceholder",
                ),
                (
                    &self.tags.new_tag,
                    "settings.tags.list.newTag",
                    "settings.tags.list.newTagPlaceholder",
                ),
            ] {
                input.update(cx, |input, cx| {
                    input.set_label(i18n.t(label), cx);
                    input.set_placeholder(i18n.t(placeholder), cx);
                });
            }
            if let Some(parts) = &self.tags.parts {
                parts.name.update(cx, |input, cx| {
                    input.set_label(i18n.t("settings.tags.editor.name"), cx)
                });
                parts.slot_control.update(cx, |control, cx| {
                    control.set_label(i18n.t("settings.tags.editor.colorSlot"), cx)
                });
            }
            if let Some(parts) = &self.tags.category_parts {
                for (picker, slot) in [
                    (&parts.text, ColorSlot::Text),
                    (&parts.background, ColorSlot::Background),
                ] {
                    picker.update(cx, |picker, cx| {
                        picker.set_texts(picker_texts(&i18n, slot_key(slot)), cx)
                    });
                }
            }
            if let Some(parts) = &self.tags.parts {
                for (picker, slot) in [
                    (&parts.text, ColorSlot::Text),
                    (&parts.background, ColorSlot::Background),
                ] {
                    picker.update(cx, |picker, cx| {
                        picker.set_texts(picker_texts(&i18n, slot_key(slot)), cx)
                    });
                }
            }
        }

        // The list: its length, and its top after a new filter.
        if total != self.tags.list_total {
            self.tags.list_total = total;
            self.tags.list_width = 0.0;
            // A new total (a tag was created or deleted) keeps the top row; a new
            // filter goes to the top below.
            let top = self.tags.list.logical_scroll_top();
            self.tags
                .list
                .reset_with_uniform_height(total, px(TAG_ROW_HEIGHT));
            self.tags.list.scroll_to(top);
        }
        if resets != self.tags.seen_resets {
            self.tags.seen_resets = resets;
            self.tags.list.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
        }
        if tag_creations != self.tags.seen_tag_creations {
            self.tags.seen_tag_creations = tag_creations;
            self.tags
                .new_tag
                .update(cx, |input, cx| input.set_text("", cx));
        }
        if category_creations != self.tags.seen_category_creations {
            self.tags.seen_category_creations = category_creations;
            self.tags
                .new_category
                .update(cx, |input, cx| input.set_text("", cx));
        }

        // The category being renamed goes with its category; its field follows the language.
        if self
            .tags
            .rename
            .as_ref()
            .is_some_and(|rename| !categories.iter().any(|category| category.id == rename.id))
        {
            self.tags.rename = None;
        }
        if let Some(rename) = &self.tags.rename {
            let label = i18n.t("settings.tags.categories.nameLabel");
            let current = rename
                .input
                .read(cx)
                .label()
                .is_some_and(|current| current.as_ref() == label.as_str());
            if !current {
                rename
                    .input
                    .update(cx, |input, cx| input.set_label(label, cx));
            }
        }

        // The default colours of one category.
        if self
            .tags
            .colors_open
            .is_some_and(|id| !categories.iter().any(|category| category.id == id))
        {
            self.tags.colors_open = None;
        }
        if self.tags.colors_open.is_none() {
            if let Some(parts) = &self.tags.category_parts {
                for picker in [&parts.text, &parts.background] {
                    picker.update(cx, |picker, cx| picker.cancel_drag(cx));
                }
            }
        }
        if let Some(id) = self.tags.colors_open {
            self.ensure_category_parts(&i18n, window, cx);
            let (text, background) = self
                .runtime
                .read(cx)
                .model()
                .tags_page()
                .category_colors(id);
            if let Some(parts) = &self.tags.category_parts {
                for (picker, value) in [(&parts.text, text), (&parts.background, background)] {
                    picker.update(cx, |picker, cx| {
                        if picker.value() != value {
                            picker.set_value(value, cx);
                        }
                    });
                }
            }
        }

        // The modals.
        let editor_open = editor.is_some();
        if let Some(editor) = &editor {
            self.tags.last_editor = Some(editor.clone());
        }
        if editor_open {
            self.ensure_editor_parts(&i18n, window, cx);
        } else if let Some(parts) = &self.tags.parts {
            // A drag that began in the modal ends with it: its release may come after
            // the fade-out, when no picker listens.
            for picker in [&parts.text, &parts.background] {
                picker.update(cx, |picker, cx| picker.cancel_drag(cx));
            }
        }
        let locked = false;
        for (modal, open) in [
            (self.tags.modal.clone(), editor_open),
            (self.tags.delete_modal.clone(), delete_open),
            (self.tags.merge_modal.clone(), merge_open),
            (self.tags.tag_delete_modal.clone(), tag_delete_open),
        ] {
            modal.update(cx, |modal, cx| {
                modal.set_close_on_escape(!locked, cx);
                if modal.is_open() != open {
                    modal.set_open(open, window, cx);
                }
            });
        }
        if let (Some(editor), Some(parts)) = (&editor, &mut self.tags.parts) {
            let (text, background) = editor.colors();
            for (picker, value) in [(&parts.text, text), (&parts.background, background)] {
                picker.update(cx, |picker, cx| {
                    if picker.value() != value {
                        picker.set_value(value, cx);
                    }
                });
            }
            let options = Self::slot_options(&i18n, (text, background));
            parts.slot_control.update(cx, |control, cx| {
                if control.options() != options.as_slice() {
                    control.set_options(options, cx);
                }
            });
            // The field shows the stored name when the tag or its stored name changes,
            // and keeps a name being typed otherwise (a refused rename leaves it to
            // correct).
            let name = editor.name().unwrap_or_default().to_owned();
            let stamp = (editor.tag_id(), name.clone());
            if parts.name_stamp.as_ref() != Some(&stamp) {
                parts.name_stamp = Some(stamp);
                parts.name.update(cx, |input, cx| {
                    if input.text() != name {
                        input.set_text(&name, cx);
                    }
                });
            }
            let read_only = !editor.can_rename() || renaming_locked;
            parts.name.update(cx, |input, cx| {
                if input.is_read_only() != read_only {
                    input.set_read_only(read_only, cx);
                }
            });
            if parts.meta_tag_id != Some(editor.tag_id()) {
                // The pickers are reused for another tag, and the dialog opens on the
                // text colour.
                for picker in [&parts.text, &parts.background] {
                    picker.update(cx, |picker, cx| picker.cancel_drag(cx));
                }
                parts.slot = ColorSlot::Text;
                parts.slot_control.update(cx, |control, cx| {
                    control.set_value(Some(slot_value(ColorSlot::Text).into()), cx)
                });
                parts.meta_tag_id = Some(editor.tag_id());
                parts.focus_name = true;
                parts
                    .meta
                    .update(cx, |meta, cx| meta.set_draft("", window, cx));
            }
            let chips = editor.meta_tags();
            let disabled = editor.is_loading() || editor.load_error().is_some();
            let stamp = (chips.clone(), i18n.language(), disabled);
            if parts.meta_stamp.as_ref() != Some(&stamp) {
                parts.meta_stamp = Some(stamp);
                let remove_i18n = i18n;
                let props = TagEditorProps {
                    variant: TagEditorVariant::Lightbox,
                    tags: chips,
                    // The dialog says it beside the label.
                    empty_text: None,
                    loading_text: None,
                    disabled,
                    input_label: remove_i18n.t("settings.tags.editor.metaTags").into(),
                    list_label: remove_i18n.t("lightbox.taggingSuggestions").into(),
                    placeholder: remove_i18n
                        .t("settings.tags.editor.metaTagsPlaceholder")
                        .into(),
                    remove_label: Some(std::rc::Rc::new(move |tag: &str| {
                        SharedString::from(
                            remove_i18n
                                .t_with("lightbox.removeTagAria", &Params::new().with("tag", tag)),
                        )
                    }) as RemoveLabel),
                    placement: SuggestionPlacement::default(),
                    // A meta-tag can be any tag.
                    scope: None,
                    category: None,
                    leading_icon: Some(IconName::Link),
                };
                parts
                    .meta
                    .update(cx, |editor, cx| editor.set_props(props, window, cx));
            }
        } else if let Some(parts) = &mut self.tags.parts {
            parts.meta_tag_id = None;
            parts.name_stamp = None;
        }
    }

    /// Makes the pickers, the name field and the meta-tag editor of the modal.
    fn ensure_editor_parts(
        &mut self,
        i18n: &I18n<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tags.parts.is_some() {
            return;
        }
        let make = |slot: ColorSlot, window: &mut Window, cx: &mut Context<Self>| {
            let texts = picker_texts(i18n, slot_key(slot));
            cx.new(|cx| {
                let mut picker = ColorPicker::new(texts, None, window, cx);
                picker.set_control_prefix(match slot {
                    ColorSlot::Text => "tag-text",
                    ColorSlot::Background => "tag-background",
                });
                // The dialog draws "Default (theme)" beside the slot switch.
                picker.set_show_default(false, cx);
                picker
            })
        };
        let text = make(ColorSlot::Text, window, cx);
        let background = make(ColorSlot::Background, window, cx);
        let meta = cx.new(|cx| {
            MetaTagEditor::new(
                self.runtime.clone(),
                TagEditorProps {
                    variant: TagEditorVariant::Lightbox,
                    disabled: true,
                    ..TagEditorProps::default()
                },
                window,
                cx,
            )
        });
        let name = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            input.set_chrome(FieldChrome::Boxed, cx);
            input.set_height(Some(measures::FIELD_HEIGHT), cx);
            input.set_label(i18n.t("settings.tags.editor.name"), cx);
            input
        });
        let slot_control = cx.new(|cx| {
            SegmentedControl::new(
                i18n.t("settings.tags.editor.colorSlot"),
                Self::slot_options(i18n, (None, None)),
                Some(slot_value(ColorSlot::Text).into()),
                cx,
            )
        });
        let mut subscriptions =
            vec![
                cx.subscribe(&slot_control, |view, _, event: &SegmentedEvent, cx| {
                    let SegmentedEvent::Change(value) = event;
                    let slot = if value.as_ref() == slot_value(ColorSlot::Background) {
                        ColorSlot::Background
                    } else {
                        ColorSlot::Text
                    };
                    view.set_editor_slot(slot, cx);
                }),
            ];
        for (picker, slot) in [
            (&text, ColorSlot::Text),
            (&background, ColorSlot::Background),
        ] {
            subscriptions.push(cx.subscribe(
                picker,
                move |view, _, event: &ColorPickerEvent, cx| {
                    let ColorPickerEvent::Change(value) = *event;
                    view.tags_command(TagsCommand::SetTagColor { slot, value }, cx);
                },
            ));
            subscriptions.push(cx.subscribe(picker, |view, _, _: &ColorPickerCommit, cx| {
                view.tags_command(TagsCommand::CommitTagColors, cx);
            }));
        }
        subscriptions.push(cx.subscribe_in(
            &meta,
            window,
            |view, editor, event: &TagEditorEvent, window, cx| match event {
                TagEditorEvent::AddTag(name) => {
                    let name = name.trim().to_owned();
                    if !name.is_empty() {
                        view.tags_command(TagsCommand::AddMetaTag(name), cx);
                    }
                    // The chip is the model's draft at once; the field is empty again.
                    editor.update(cx, |editor, cx| editor.set_draft("", window, cx));
                }
                TagEditorEvent::RemoveTag(name) => {
                    view.tags_command(TagsCommand::RemoveMetaTag(name.clone()), cx);
                }
                TagEditorEvent::DraftChanged(_) => {}
            },
        ));
        // The dialog opens on the name: the header's close button comes first in the
        // tree, and the focus starts where the editing does.
        let name_focus = name.read(cx).focus_handle(cx);
        self.tags
            .modal
            .update(cx, |modal, _| modal.set_initial_focus(Some(name_focus)));
        self.tags.parts = Some(EditorParts {
            text,
            background,
            slot: ColorSlot::Text,
            slot_control,
            meta,
            name,
            close_focus: cx.focus_handle().tab_stop(true),
            focus_name: false,
            name_stamp: None,
            meta_stamp: None,
            meta_tag_id: None,
            _subscriptions: subscriptions,
        });
    }

    /// The two segments of the colour slot switch, each with a dot of its current colour.
    fn slot_options(i18n: &I18n<'_>, colors: ColorPair) -> Vec<SegmentedOption> {
        let (text, background) = colors;
        [
            (ColorSlot::Text, "settings.tags.editor.slotText", text),
            (
                ColorSlot::Background,
                "settings.tags.editor.slotBackground",
                background,
            ),
        ]
        .into_iter()
        .map(|(slot, key, value)| {
            SegmentedOption::new(slot_value(slot), i18n.t(key))
                .dot(value.map(rgba_of))
                .target(slot_target(slot))
        })
        .collect()
    }

    /// The colour slot the dialog shows the picker of. The picker it leaves ends a drag
    /// it may hold: nothing would draw its release.
    fn set_editor_slot(&mut self, slot: ColorSlot, cx: &mut Context<Self>) {
        let Some(parts) = self.tags.parts.as_mut() else {
            return;
        };
        if parts.slot == slot {
            return;
        }
        let hidden = match parts.slot {
            ColorSlot::Text => parts.text.clone(),
            ColorSlot::Background => parts.background.clone(),
        };
        hidden.update(cx, |picker, cx| picker.cancel_drag(cx));
        parts.slot = slot;
        parts.slot_control.update(cx, |control, cx| {
            control.set_value(Some(slot_value(slot).into()), cx)
        });
        cx.notify();
    }

    /// The name field takes the focus when the tag has loaded, the way the dialog opens on
    /// it. The dialog opens before its tag is read, so the layer's initial focus (one frame
    /// after it opens) finds no name field and falls back to the first tab stop, the
    /// header's ×. The focus moves only from the dialog's container, from that ×, or from
    /// outside the dialog (a chip that was replaced by the new tag): a control the user
    /// moved the focus to keeps it.
    fn focus_editor_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parts) = self.tags.parts.as_ref() else {
            return;
        };
        let modal = self.tags.modal.read(cx);
        if !modal.is_open() {
            return;
        }
        let container = modal.focus_handle(cx);
        let focused = window.focused(cx);
        let inside = container.contains_focused(window, cx);
        let on_a_control = focused
            .as_ref()
            .is_some_and(|focused| *focused != container && *focused != parts.close_focus);
        if inside && on_a_control {
            return;
        }
        let name = parts.name.read(cx).focus_handle(cx);
        window.focus(&name, cx);
    }

    /// "Default (theme)": the slot shown takes the theme's look.
    fn choose_editor_default(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parts) = self.tags.parts.as_ref() else {
            return;
        };
        let shown = match parts.slot {
            ColorSlot::Text => parts.text.clone(),
            ColorSlot::Background => parts.background.clone(),
        };
        shown.update(cx, |picker, cx| picker.choose_default(window, cx));
    }

    /// Makes the pickers of a category's default colours.
    fn ensure_category_parts(
        &mut self,
        i18n: &I18n<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tags.category_parts.is_some() {
            return;
        }
        let make = |slot: ColorSlot, window: &mut Window, cx: &mut Context<Self>| {
            let texts = picker_texts(i18n, slot_key(slot));
            cx.new(|cx| ColorPicker::new(texts, None, window, cx))
        };
        let text = make(ColorSlot::Text, window, cx);
        let background = make(ColorSlot::Background, window, cx);
        let mut subscriptions = Vec::new();
        for (picker, slot) in [
            (&text, ColorSlot::Text),
            (&background, ColorSlot::Background),
        ] {
            subscriptions.push(cx.subscribe(
                picker,
                move |view, _, event: &ColorPickerEvent, cx| {
                    let ColorPickerEvent::Change(value) = *event;
                    if let Some(id) = view.tags.colors_open {
                        view.tags_command(TagsCommand::SetCategoryColor { id, slot, value }, cx);
                    }
                },
            ));
            subscriptions.push(cx.subscribe(picker, |view, _, _: &ColorPickerCommit, cx| {
                if let Some(id) = view.tags.colors_open {
                    view.tags_command(TagsCommand::CommitCategoryColors { id }, cx);
                }
            }));
        }
        self.tags.category_parts = Some(CategoryParts {
            text,
            background,
            _subscriptions: subscriptions,
        });
    }

    /// The focus handle of a row or a member chip: the same one in every frame it is
    /// drawn, which is what keeps a focus on it (and the dialog's way back to it).
    ///
    /// The list draws its rows without a render of the page, so the handles of the rows
    /// that left the view are let go when their number passes [`FOCUS_HANDLES_KEPT`]
    /// as well, with the same exceptions.
    fn focus_of(&mut self, key: FocusKey, window: &Window, cx: &mut Context<Self>) -> FocusHandle {
        if self.tags.focus.len() >= FOCUS_HANDLES_KEPT && !self.tags.focus.contains_key(&key) {
            self.prune_focus(window, cx);
        }
        self.tags.focus_seen.insert(key);
        self.tags
            .focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// The pencil of a category's tile: its name becomes a field with the focus and the
    /// text selected. Another category's edit ends (one is edited at a time); the pencil
    /// of the tile being edited starts it over.
    fn start_category_rename(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self
            .runtime
            .read(cx)
            .model()
            .tags_page()
            .categories()
            .iter()
            .find(|category| category.id == id)
            .map(|category| category.name.clone())
        else {
            return;
        };
        let label = self
            .runtime
            .read(cx)
            .i18n()
            .t("settings.tags.categories.nameLabel");
        let input = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            input.set_chrome(FieldChrome::Boxed, cx);
            input.set_height(Some(measures::CATEGORY_RENAME_FIELD_HEIGHT), cx);
            input.set_label(label, cx);
            input.set_text(&name, cx);
            input.select_all(cx);
            input
        });
        let handle = input.read(cx).focus_handle(cx);
        self.tags.rename = Some(CategoryRename { id, input });
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Enter in the rename field: the name typed is asked for, the tile shows a name again
    /// (the stored one until the write answers) and the focus returns to its pencil.
    fn apply_category_rename(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.tags.rename.take().filter(|rename| rename.id == id) else {
            return;
        };
        let name = rename.input.read(cx).text().to_owned();
        drop(rename);
        self.tags_command(TagsCommand::RenameCategory { id, name }, cx);
        self.focus_category_pencil(id, window, cx);
        cx.notify();
    }

    /// Escape in the rename field: nothing is asked for and the focus returns to the
    /// pencil.
    fn cancel_category_rename(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .tags
            .rename
            .as_ref()
            .is_some_and(|rename| rename.id == id)
        {
            self.tags.rename = None;
            self.focus_category_pencil(id, window, cx);
            cx.notify();
        }
    }

    fn focus_category_pencil(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let pencil = self.focus_of(FocusKey::CategoryPencil(id), window, cx);
        window.focus(&pencil, cx);
    }

    fn add_category(&mut self, cx: &mut Context<Self>) {
        let name = self.tags.new_category.read(cx).text().to_owned();
        self.tags_command(TagsCommand::CreateCategory { name }, cx);
    }

    /// Enter in the modal's name field or its Rename button. A read-only field (a tag
    /// that is not loaded, an operation that runs) renames nothing.
    fn rename_tag(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.tags.parts.as_ref().map(|parts| parts.name.clone()) else {
            return;
        };
        let (name, read_only) = {
            let input = input.read(cx);
            (input.text().to_owned(), input.is_read_only())
        };
        if !read_only {
            self.tags_command(TagsCommand::RenameTag(name), cx);
        }
    }

    fn create_tag(&mut self, cx: &mut Context<Self>) {
        let name = self.tags.new_tag.read(cx).text().to_owned();
        let category_id = match self.runtime.read(cx).model().tags_page().category_filter() {
            TagCategoryFilter::Category(id) => Some(id),
            _ => None,
        };
        self.tags_command(TagsCommand::CreateTag { name, category_id }, cx);
    }

    /// Gives the list the height of its rows again once it has a width: a §list§ forgets
    /// the heights it was given when its first layout, or a new width, changes the width
    /// it measures for, and without them it counts the rows it has not drawn as nothing,
    /// so its scroll range (and its bar) would cover the rows drawn only.
    fn keep_tag_rows_sized(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let width = f32::from(self.tags.list.viewport_bounds().size.width);
        if self.tags.list_total == 0 {
            return;
        }
        if width <= 0.0 {
            // Not laid out yet: look again in the next frame.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        } else if width != self.tags.list_width {
            self.tags.list_width = width;
            let top = self.tags.list.logical_scroll_top();
            self.tags
                .list
                .reset_with_uniform_height(self.tags.list_total, px(TAG_ROW_HEIGHT));
            self.tags.list.scroll_to(top);
        }
    }

    /// Tells the model which rows the list shows when that changed.
    fn publish_tags_viewport(&mut self, cx: &mut Context<Self>) {
        let offset = -f32::from(self.tags.list.scroll_px_offset_for_scrollbar().y);
        let view = rows_in_view(offset, measures::LIST_HEIGHT);
        if self.tags.sent_viewport != Some(view) {
            self.tags.sent_viewport = Some(view);
            self.tags_command(
                TagsCommand::SetViewport {
                    first: view.0,
                    count: view.1,
                },
                cx,
            );
        }
    }

    /// The tags page: an introduction, the categories card and the card with the list.
    pub(super) fn tags_section(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A rename whose field lost the focus (a click elsewhere, a Tab out) is cancelled
        // before the page is drawn; the pencil gave the field the focus when it made it.
        if self
            .tags
            .rename
            .as_ref()
            .is_some_and(|rename| !rename.input.read(cx).focus_handle(cx).is_focused(window))
        {
            self.tags.rename = None;
        }
        self.publish_tags_viewport(cx);
        self.keep_tag_rows_sized(window, cx);
        let maintenance = self.runtime.read(cx).model().tags_page().maintenance();
        div()
            .debug_selector(|| TAGS_SECTION_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .gap(px(layout::SECTIONS_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(heading(theme, i18n.t("settings.tags.heading")))
                    .child(description(theme, i18n.t("settings.tags.description"))),
            )
            .children(maintenance.then(|| {
                notice_line(
                    MAINTENANCE_NOTICE_SELECTOR,
                    &StatusMessage::Key {
                        key: "settings.tags.maintenance",
                        params: Params::new(),
                    },
                    i18n,
                    theme,
                )
            }))
            .child(self.categories_card(i18n, theme, window, cx))
            .child(self.tags_card(i18n, theme, window, cx))
            .into_any_element()
    }

    /// The categories card: the title and the "new category" field in the header, the
    /// categories as tiles, one per row and as wide as the card, and the colour pickers of
    /// the open category under the list.
    fn categories_card(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let muted = color(roles.on_surface_variant);
        let (categories, loaded, error, notice) = {
            let page = self.runtime.read(cx).model().tags_page();
            let categories: Vec<(TagCategory, ColorPair)> = page
                .categories()
                .iter()
                .map(|category| (category.clone(), page.category_colors(category.id)))
                .collect();
            (
                categories,
                page.categories_loaded(),
                page.categories_error().cloned(),
                page.categories_notice().cloned(),
            )
        };
        let open = self.tags.colors_open;
        let renaming = self
            .tags
            .rename
            .as_ref()
            .map(|rename| (rename.id, rename.input.clone()));
        let count = categories.len();
        // The pencil of a tile keeps its focus handle, so the focus can go back to it when
        // the rename ends.
        let pencils: Vec<FocusHandle> = categories
            .iter()
            .map(|(category, _)| self.focus_of(FocusKey::CategoryPencil(category.id), window, cx))
            .collect();
        let tiles: Vec<AnyElement> = categories
            .iter()
            .enumerate()
            .map(|(index, (category, (text, background)))| {
                let id = category.id;
                let is_open = open == Some(id);
                let editing = renaming
                    .as_ref()
                    .filter(|(renamed, _)| *renamed == id)
                    .map(|(_, input)| input.clone());
                let control = |control: CategoryControl| category_control_id(control, id);
                let icon_button = |control_kind: CategoryControl, icon: IconName, key: &str| {
                    let label = i18n.t(key);
                    Button::icon(control(control_kind), icon, label.clone())
                        .size(measures::CATEGORY_ICON_SIZE)
                        .icon_size(measures::CATEGORY_ICON_GLYPH)
                        .debug_selector(control(control_kind))
                        .tooltip(label)
                };
                // The name, or the field that renames it in place.
                let name: AnyElement = match editing.clone() {
                    Some(input) => div()
                        .id(("tags-category-name", id as usize))
                        .debug_selector({
                            let selector = control(CategoryControl::Name);
                            move || selector.to_string()
                        })
                        .flex_1()
                        .min_w_0()
                        .on_action(cx.listener(
                            move |view, _: &field_actions::Confirm, window, cx| {
                                view.apply_category_rename(id, window, cx)
                            },
                        ))
                        .on_action(cx.listener(
                            move |view, _: &field_actions::Cancel, window, cx| {
                                view.cancel_category_rename(id, window, cx)
                            },
                        ))
                        .child(hooks::target(
                            Target::Control(&format!("tags-category-{id}-rename-field")),
                            input,
                        ))
                        .into_any_element(),
                    None => text_step(TYPOGRAPHY.label_lg)
                        .id(("tags-category-label", id as usize))
                        .debug_selector({
                            let selector = control(CategoryControl::Label);
                            move || selector.to_string()
                        })
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(weight(TYPOGRAPHY.weight_semibold))
                        .text_color(color(roles.on_surface))
                        .child(category.name.clone())
                        .into_any_element(),
                };
                let buttons = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(measures::TILE_BUTTONS_GAP))
                    .child(hooks::target(
                        Target::Control(&format!("tags-category-{id}-rename")),
                        icon_button(
                            CategoryControl::Rename,
                            IconName::Pencil,
                            "settings.tags.categories.rename",
                        )
                        .track_focus(&pencils[index])
                        .pressed(editing.is_some())
                        .on_click(cx.listener(
                            move |view, _, window, cx| view.start_category_rename(id, window, cx),
                        )),
                    ))
                    .child(
                        icon_button(
                            CategoryControl::Colors,
                            IconName::Palette,
                            "settings.tags.categories.colors",
                        )
                        .pressed(is_open)
                        .on_click(cx.listener(
                            move |view, _, window, cx| {
                                view.tags.colors_open = if is_open { None } else { Some(id) };
                                view.sync_tags(window, cx);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        icon_button(
                            CategoryControl::Up,
                            IconName::ChevronUp,
                            "settings.tags.categories.moveUp",
                        )
                        .disabled(index == 0)
                        .on_click(self.tags_click(move || {
                            TagsCommand::MoveCategory {
                                id,
                                direction: TagCategoryMove::Up,
                            }
                        })),
                    )
                    .child(
                        icon_button(
                            CategoryControl::Down,
                            IconName::ChevronDown,
                            "settings.tags.categories.moveDown",
                        )
                        .disabled(index + 1 == count)
                        .on_click(self.tags_click(move || {
                            TagsCommand::MoveCategory {
                                id,
                                direction: TagCategoryMove::Down,
                            }
                        })),
                    )
                    .child(
                        icon_button(
                            CategoryControl::Delete,
                            IconName::Trash,
                            "settings.tags.categories.delete",
                        )
                        .variant(ButtonVariant::Danger)
                        .tint(Some(roles.error))
                        .on_click(self.tags_click(move || TagsCommand::RequestDeleteCategory(id))),
                    );
                div()
                    .debug_selector({
                        let selector = control(CategoryControl::Row);
                        move || selector.to_string()
                    })
                    .w_full()
                    .min_w_0()
                    .h(px(measures::CATEGORY_TILE_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(measures::CATEGORY_TILE_GAP))
                    .px(px(measures::CATEGORY_TILE_PADDING))
                    .rounded(px(layout::operation::RADIUS))
                    .border_1()
                    .border_color(color(roles.outline_variant))
                    .bg(color(layout::row_fill(tokens)))
                    .child(dot(text.or(*background), theme))
                    .child(name)
                    .child(buttons)
                    .into_any_element()
            })
            .collect();

        // The pickers of the open category's colours, under the tiles and as wide as the
        // card, named by the category.
        let pickers = open
            .and_then(|id| categories.iter().find(|(category, _)| category.id == id))
            .zip(self.tags.category_parts.as_ref())
            .map(|((category, _), parts)| {
                row(theme)
                    .debug_selector({
                        let selector = category_control_id(CategoryControl::Pickers, category.id);
                        move || selector.to_string()
                    })
                    .flex()
                    .flex_col()
                    .gap(px(measures::CONTROLS_GAP))
                    .p(px(measures::CATEGORY_TILE_PADDING))
                    .child(
                        text_step(TYPOGRAPHY.label_lg)
                            .font_weight(weight(TYPOGRAPHY.weight_semibold))
                            .text_color(color(roles.on_surface))
                            .child(category.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(layout::card::GAP))
                            .children(
                                [
                                    (ColorSlot::Text, parts.text.clone()),
                                    (ColorSlot::Background, parts.background.clone()),
                                ]
                                .map(|(slot, picker)| {
                                    div()
                                        .w(px(measures::CATEGORY_PICKER_WIDTH))
                                        .flex()
                                        .flex_col()
                                        .gap(px(layout::card::LABEL_GAP))
                                        .child(group_label(theme, i18n.t(slot_key(slot))))
                                        .child(picker)
                                }),
                            ),
                    )
            });

        let list = if !loaded && error.is_none() {
            loading_line(
                "tags-page-categories-loading",
                CATEGORIES_LOADER_SELECTOR,
                i18n.t("settings.tags.categories.loading"),
                theme,
            )
        } else if let Some(error) = &error {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(measures::CONTROLS_GAP))
                .child(notice_line(CATEGORIES_ERROR_SELECTOR, error, i18n, theme))
                .child(
                    Button::new(CATEGORIES_RETRY_ID, i18n.t("settings.tags.list.retry"))
                        .debug_selector(CATEGORIES_RETRY_ID)
                        .on_click(self.tags_click(|| TagsCommand::RetryCategories)),
                )
                .into_any_element()
        } else if tiles.is_empty() {
            row(theme)
                .p(px(measures::EMPTY_PADDING))
                .child(
                    text_step(layout::roots::SWITCH_TEXT)
                        .text_color(muted)
                        .child(i18n.t("settings.tags.categories.empty")),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(measures::CATEGORY_TILE_GAP))
                .children(tiles)
                .into_any_element()
        };

        let add =
            div()
                .flex()
                .flex_none()
                .max_w_full()
                .items_center()
                .gap(px(measures::CONTROLS_GAP))
                .child(
                    div()
                        .id("tags-page-category-new")
                        .w(px(measures::HEADER_FIELD_WIDTH))
                        .min_w_0()
                        .debug_selector(|| NEW_CATEGORY_FIELD_ID.to_owned())
                        .on_action(cx.listener(|view, _: &field_actions::Confirm, _, cx| {
                            view.add_category(cx)
                        }))
                        .child(hooks::target(
                            Target::Field("tags-new-category"),
                            self.tags.new_category.clone(),
                        )),
                )
                .child(hooks::target(
                    Target::Button("settings.tags.categories.add"),
                    Button::new(ADD_CATEGORY_ID, i18n.t("settings.tags.categories.add"))
                        .debug_selector(ADD_CATEGORY_ID)
                        .variant(ButtonVariant::Primary)
                        .leading_icon(IconName::Plus, measures::EDITOR_BUTTON_ICON)
                        .height(measures::FIELD_HEIGHT)
                        .on_click(cx.listener(|view, _, _, cx| view.add_category(cx))),
                ));

        card(theme)
            .debug_selector(|| CATEGORIES_CARD_SELECTOR.to_owned())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(layout::card::HEADER_GAP))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(measures::HEADER_TEXT_MIN_WIDTH))
                            .flex()
                            .flex_col()
                            .child(heading(theme, i18n.t("settings.tags.categories.heading")))
                            .child(description(
                                theme,
                                i18n.t("settings.tags.categories.description"),
                            )),
                    )
                    .child(add),
            )
            .child(list)
            .children(pickers)
            .children(
                notice
                    .as_ref()
                    .map(|notice| notice_line(CATEGORIES_NOTICE_SELECTOR, notice, i18n, theme)),
            )
            .into_any_element()
    }

    fn tags_card(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let muted = color(roles.on_surface_variant);
        enum Shown {
            Loading,
            Failed(String),
            Empty(bool),
            Rows(usize),
        }
        let (categories, filter, shown, page_error, notice) = {
            let page = self.runtime.read(cx).model().tags_page();
            let load_error = |error: &media_tagger_client::backend::BackendError| {
                StatusMessage::failed("settings.tags.list.loadError", error.text()).resolve(i18n)
            };
            let shown = match page.rows().state() {
                ListShown::Loading => Shown::Loading,
                ListShown::Failed(error) => Shown::Failed(load_error(error)),
                ListShown::Empty { filtered } => Shown::Empty(filtered),
                ListShown::Rows(total) => Shown::Rows(total),
            };
            (
                page.categories().clone(),
                page.category_filter(),
                shown,
                page.rows().error().map(load_error),
                page.list_notice().cloned(),
            )
        };

        // The chosen chip is filled with the accent, as the category choice of the modal.
        let filter_button = |filter_value: TagCategoryFilter, label: String| {
            let chosen = filter == filter_value;
            Button::new(category_filter_id(filter_value), label)
                .debug_selector(category_filter_id(filter_value))
                .height(measures::CATEGORY_ACTION_HEIGHT)
                .padding_x(layout::roots::ACTION_PADDING_X)
                .variant(if chosen {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .pressed(chosen)
                .on_click(self.tags_click(move || TagsCommand::SetCategoryFilter(filter_value)))
        };
        let filters = div()
            .id(CATEGORY_FILTER_SELECTOR)
            .debug_selector(|| CATEGORY_FILTER_SELECTOR.to_owned())
            .role(Role::Group)
            .aria_label(SharedString::from(
                i18n.t("settings.tags.list.categoryFilter"),
            ))
            .flex()
            .flex_wrap()
            .items_center()
            .min_w_0()
            .gap(px(measures::CONTROLS_GAP))
            .child(filter_button(
                TagCategoryFilter::All,
                i18n.t("settings.tags.list.allCategories"),
            ))
            .child(filter_button(
                TagCategoryFilter::Uncategorized,
                i18n.t("settings.tags.list.uncategorized"),
            ))
            .children(categories.iter().map(|category| {
                filter_button(
                    TagCategoryFilter::Category(category.id),
                    category.name.clone(),
                )
            }));
        // One bordered box: the name filter grows, the chips follow it and wrap under it
        // when the card is narrow.
        let filter_bar = div()
            .debug_selector(|| FILTER_BAR_SELECTOR.to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(measures::GAP))
            .p(px(measures::FILTER_BAR_PADDING))
            .rounded(px(measures::FILTER_BAR_RADIUS))
            .border_1()
            .border_color(color(roles.outline_variant))
            .child(
                div()
                    .flex_1()
                    .min_w(px(measures::FILTER_FIELD_MIN_WIDTH))
                    .child(hooks::target(
                        Target::Field("tags-filter"),
                        div()
                            .debug_selector(|| FILTER_FIELD_ID.to_owned())
                            .child(self.tags.filter.clone()),
                    )),
            )
            .child(filters);

        let new_tag = div()
            .flex()
            .flex_none()
            .max_w_full()
            .items_center()
            .gap(px(measures::CONTROLS_GAP))
            .child(
                div()
                    .id("tags-page-new")
                    .w(px(measures::HEADER_FIELD_WIDTH))
                    .min_w_0()
                    .debug_selector(|| NEW_TAG_FIELD_ID.to_owned())
                    .on_action(
                        cx.listener(|view, _: &field_actions::Confirm, _, cx| view.create_tag(cx)),
                    )
                    .child(hooks::target(
                        Target::Field("tags-new-tag"),
                        self.tags.new_tag.clone(),
                    )),
            )
            .child(hooks::target(
                Target::Button("settings.tags.list.newTag"),
                Button::new(NEW_TAG_ID, i18n.t("settings.tags.list.newTag"))
                    .debug_selector(NEW_TAG_ID)
                    .variant(ButtonVariant::Primary)
                    .leading_icon(IconName::Plus, measures::EDITOR_BUTTON_ICON)
                    .height(measures::FIELD_HEIGHT)
                    .on_click(cx.listener(|view, _, _, cx| view.create_tag(cx))),
            ));

        // "N total": the length of the list the filters leave, once it is known.
        let total_badge = match shown {
            Shown::Rows(total) => Some(
                Badge::new(i18n.t_with(
                    "settings.tags.list.total",
                    &Params::new().with("count", i18n.format_count(total as i64)),
                ))
                .debug_selector(TOTAL_BADGE_SELECTOR)
                .theme(theme),
            ),
            _ => None,
        };

        let retry = || {
            hooks::target(
                Target::Button("settings.tags.list.retry"),
                Button::new(LIST_RETRY_ID, i18n.t("settings.tags.list.retry"))
                    .debug_selector(LIST_RETRY_ID)
                    .on_click(self.tags_click(|| TagsCommand::RetryList)),
            )
        };
        let error_line = |text: String| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(measures::CONTROLS_GAP))
                .child(
                    text_step(layout::status::TEXT)
                        .id(LIST_ERROR_SELECTOR)
                        .debug_selector(|| LIST_ERROR_SELECTOR.to_owned())
                        .role(Role::Alert)
                        .text_color(color(roles.error))
                        .child(text),
                )
                .child(retry())
        };
        let empty_box = |text: String| {
            row(theme)
                .debug_selector(|| LIST_EMPTY_SELECTOR.to_owned())
                .p(px(measures::EMPTY_PADDING))
                .child(
                    text_step(layout::roots::SWITCH_TEXT)
                        .text_color(muted)
                        .child(text),
                )
        };
        let column_header = |text: String| {
            text_step(measures::HEADER_TEXT)
                .font_weight(weight(TYPOGRAPHY.weight_semibold))
                .text_color(muted)
                .truncate()
                .child(text)
        };
        // The band over the rows, on `surface_container`, with a line under it.
        let header = div()
            .debug_selector(|| TABLE_HEADER_SELECTOR.to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(measures::ROW_GAP))
            .h(px(measures::TABLE_HEADER_HEIGHT))
            .px(px(measures::ROW_PADDING_X))
            .bg(color(roles.surface_container))
            .border_b_1()
            .border_color(color(roles.outline_variant))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(column_header(i18n.t("settings.tags.list.columnName"))),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(measures::COLUMN_CATEGORY))
                    .child(column_header(i18n.t("settings.tags.list.columnCategory"))),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(measures::COLUMN_COUNT))
                    .text_right()
                    .child(column_header(i18n.t("settings.tags.list.columnMedia"))),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(measures::COLUMN_COUNT))
                    .text_right()
                    .child(column_header(i18n.t("settings.tags.list.columnMetaTags"))),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(measures::COLUMN_ACTIONS))
                    .text_right()
                    .child(column_header(i18n.t("settings.tags.list.columnActions"))),
            );

        let body: AnyElement = match shown {
            Shown::Loading => loading_line(
                "tags-page-list-loading",
                LIST_LOADER_SELECTOR,
                i18n.t("settings.tags.list.loading"),
                theme,
            ),
            Shown::Failed(text) => error_line(text).into_any_element(),
            Shown::Empty(filtered) => empty_box(i18n.t(if filtered {
                "settings.tags.list.noMatches"
            } else {
                "settings.tags.list.empty"
            }))
            .into_any_element(),
            Shown::Rows(total_rows) => {
                let rows = list(
                    self.tags.list.clone(),
                    cx.processor(|view: &mut Self, index: usize, window, cx| {
                        view.tag_row(index, window, cx)
                    }),
                )
                .size_full();
                // One bordered box: the header band, then the rows.
                div()
                    .debug_selector(|| TABLE_SELECTOR.to_owned())
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(measures::TABLE_RADIUS))
                    .border_1()
                    .border_color(color(roles.outline_variant))
                    .child(header)
                    .children(
                        page_error.map(|text| error_line(text).p(px(measures::EMPTY_PADDING))),
                    )
                    .child(
                        div()
                            .id(LIST_SELECTOR)
                            .debug_selector(|| LIST_SELECTOR.to_owned())
                            .role(Role::List)
                            .aria_label(SharedString::from(i18n.t("settings.tags.list.heading")))
                            .relative()
                            // As high as its rows, up to ten of them.
                            .h(px(
                                (total_rows as f32 * TAG_ROW_HEIGHT).min(measures::LIST_HEIGHT)
                            ))
                            .overflow_hidden()
                            .child(rows)
                            // A `list` takes no children: the bar follows it.
                            .child(self.tags.list_bar.element(&self.tags.list)),
                    )
                    .into_any_element()
            }
        };

        // The runner's line of the last rename, merge or delete (not its ready line).
        let operation_status = {
            let status = self
                .runtime
                .read(cx)
                .model()
                .settings()
                .status(OperationSection::Tags);
            (status.loading || status.message != StatusMessage::Ready(OperationSection::Tags))
                .then(|| status.clone())
        };

        card(theme)
            .debug_selector(|| TAGS_CARD_SELECTOR.to_owned())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(layout::card::HEADER_GAP))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(measures::HEADER_TEXT_MIN_WIDTH))
                            .flex()
                            .items_center()
                            .gap(px(measures::GAP))
                            .child(heading(theme, i18n.t("settings.tags.list.heading")))
                            .children(total_badge),
                    )
                    .child(new_tag),
            )
            .children(
                notice
                    .as_ref()
                    .map(|notice| notice_line(LIST_NOTICE_SELECTOR, notice, i18n, theme)),
            )
            .children(operation_status.map(|status| {
                div()
                    .debug_selector(|| TAGS_STATUS_SELECTOR.to_owned())
                    .child(super::status_block(
                        "tags-page-status",
                        "tags-page:status-loader",
                        &status,
                        i18n,
                        theme,
                    ))
            }))
            .child(filter_bar)
            .child(body)
            .into_any_element()
    }

    /// One row of the list: the tag's chip, its category badge, its counts and the two
    /// actions; a skeleton while its page is on its way. A line under it tells it from the
    /// next one.
    fn tag_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        enum Cell {
            Ready(
                Box<media_tagger_core::models::TagDefinitionRow>,
                TagStyle,
                Option<(String, ColorPair)>,
            ),
            Loading,
            Failed,
        }
        let theme = theme::active(cx);
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let i18n = self.runtime.read(cx).i18n();
        let cell = {
            let page = self.runtime.read(cx).model().tags_page();
            match page.rows().row(index) {
                RowState::Ready(row) => {
                    let category = row
                        .tag
                        .category_id
                        .and_then(|id| page.categories().iter().find(|category| category.id == id))
                        .map(|category| (category.name.clone(), page.category_colors(category.id)));
                    Cell::Ready(Box::new(row.clone()), page.style_of(&row.tag), category)
                }
                RowState::Loading => Cell::Loading,
                RowState::Failed => Cell::Failed,
            }
        };
        let muted = color(roles.on_surface_variant);
        let last = index + 1 >= self.tags.list_total;
        let base = div()
            .w_full()
            .h(px(TAG_ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(measures::ROW_GAP))
            .px(px(measures::ROW_PADDING_X))
            .when(!last, |row| {
                row.border_b_1().border_color(color(roles.outline_variant))
            });
        match cell {
            Cell::Loading => base
                .child(
                    div()
                        .w(px(measures::SKELETON_WIDTH))
                        .h(px(measures::SKELETON_HEIGHT))
                        .rounded(px(RADII.sm))
                        .bg(color(roles.on_surface.with_alpha_percent(8))),
                )
                .into_any_element(),
            Cell::Failed => base
                .child(
                    text_step(measures::COLUMN_TEXT)
                        .text_color(muted)
                        .child(i18n.t("settings.tags.list.loadError")),
                )
                .into_any_element(),
            Cell::Ready(row, style, category) => {
                let tag: &TagInfo = &row.tag;
                let tag_id = tag.id;
                let focus = self.focus_of(FocusKey::Row(tag_id), window, cx);
                let look = TagLook {
                    style,
                    icon: tag.icon_version.map(|version| (tag.id, version)),
                };
                show_icons(&self.runtime, &[look], window, cx);
                let icon = {
                    let icons = self.runtime.read(cx).tag_icon_images().clone();
                    icon_of(&look, icons.read(cx))
                };
                let colors = tag_chip_colors(
                    style,
                    roles,
                    (roles.surface_container_high, roles.on_surface),
                    layout::row_fill(tokens),
                );
                // The chip has no frame of its own: the row's line is the only one.
                let chip = TagChip::new(
                    ("tags-page-chip", tag_id as usize),
                    tag.name.clone(),
                    TagChipSize::List,
                    colors,
                    theme,
                )
                .icon(icon)
                .icon_selector(format!("tags-page:row-icon:{}", tag.name))
                .element();
                let uncategorized = i18n.t("settings.tags.list.uncategorized");
                let category_text = category
                    .as_ref()
                    .map_or_else(|| uncategorized.clone(), |(name, _)| name.clone());
                let label = i18n.t_with(
                    "settings.tags.list.rowLabel",
                    &Params::new()
                        .with("name", &tag.name)
                        .with("category", &category_text)
                        .with("media", i18n.format_count(row.media_count))
                        .with("metaTags", i18n.format_count(row.meta_tag_count)),
                );
                let category_cell: AnyElement = match category {
                    Some((name, colors)) => {
                        let (background, ink) =
                            category_badge_colors(colors, roles, layout::row_fill(tokens));
                        div()
                            .flex()
                            .min_w_0()
                            .child(
                                text_step(TYPOGRAPHY.label_sm)
                                    .debug_selector({
                                        let selector =
                                            format!("tags-page:row-category:{}", tag.name);
                                        move || selector.clone()
                                    })
                                    .px(px(measures::CATEGORY_BADGE_PADDING_X))
                                    .py(px(measures::CATEGORY_BADGE_PADDING_Y))
                                    .rounded(px(RADII.full))
                                    .truncate()
                                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                                    .bg(color(background))
                                    .text_color(color(ink))
                                    .child(name),
                            )
                            .into_any_element()
                    }
                    None => text_step(measures::COLUMN_TEXT)
                        .truncate()
                        .text_color(muted)
                        .child(uncategorized)
                        .into_any_element(),
                };
                let id = row_id(&tag.name);
                let selector = id.clone();
                let hover = color(roles.surface_container);
                let ring = FocusRing::base(tokens);
                let focused = focus_visible::ring_shows(&focus, window, cx);
                // The actions take the pointer, so a click on one is not a click on the row.
                let action = |id: SharedString, icon: IconName, key: &str| {
                    let text = i18n.t(key);
                    Button::icon(id.clone(), icon, format!("{text}: {}", tag.name))
                        .size(measures::ROW_ACTION_SIZE)
                        .icon_size(measures::ROW_ACTION_GLYPH)
                        .debug_selector(id)
                        .tooltip(text)
                        .owns_pointer(true)
                };
                let actions = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(px(measures::TILE_BUTTONS_GAP))
                    .w(px(measures::COLUMN_ACTIONS))
                    .child(hooks::target(
                        Target::Control(&format!("tags-row-{}-edit", tag.name)),
                        action(
                            row_edit_id(&tag.name),
                            IconName::Pencil,
                            "settings.tags.list.edit",
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.tags_command(TagsCommand::OpenEditor(tag_id), cx)
                        })),
                    ))
                    .child(hooks::target(
                        Target::Control(&format!("tags-row-{}-gallery", tag.name)),
                        action(
                            row_gallery_id(&tag.name),
                            IconName::ExternalLink,
                            "settings.tags.list.showInGallery",
                        )
                        .on_click({
                            let name = tag.name.clone();
                            cx.listener(move |view, _, _, cx| {
                                view.tags_command(TagsCommand::ShowTagInGallery(name.clone()), cx)
                            })
                        }),
                    ));
                let row = base
                    .id(id)
                    .debug_selector(move || selector.to_string())
                    .role(Role::Button)
                    .aria_label(SharedString::from(label))
                    .track_focus(&focus)
                    .relative()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.tags_command(TagsCommand::OpenEditor(tag_id), cx)
                    }))
                    .child(div().flex_1().min_w_0().flex().child(chip))
                    .child(
                        div()
                            .flex_none()
                            .w(px(measures::COLUMN_CATEGORY))
                            .child(category_cell),
                    )
                    .children([row.media_count, row.meta_tag_count].map(|count| {
                        text_step(TYPOGRAPHY.mono_sm)
                            .font_family(fonts::MONO)
                            .flex_none()
                            .w(px(measures::COLUMN_COUNT))
                            .text_right()
                            .text_color(muted)
                            .child(i18n.format_count(count))
                    }))
                    .child(actions)
                    .when(focused, |row| {
                        row.child(focus_ring(
                            ring,
                            0.0,
                            RingBorder {
                                bottom: if last { 0.0 } else { 1.0 },
                                ..RingBorder::NONE
                            },
                        ))
                    });
                hooks::target(Target::Control(&format!("tags-row-{}", tag.name)), row)
                    .into_any_element()
            }
        }
    }

    /// The confirmation of a category's deletion.
    pub(super) fn category_delete_dialog(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self
            .runtime
            .read(cx)
            .model()
            .tags_page()
            .delete_confirm()
            .map(|category| category.name.clone());
        let name = self
            .tags
            .delete_snapshot
            .update(current.is_some(), || current.unwrap_or_default())
            .clone();
        let text = i18n.t_with(
            "settings.tags.categories.deleteMessage",
            &Params::new().with("name", &name),
        );
        Modal::new("tags-page-category-delete-dialog", &self.tags.delete_modal)
            .label(i18n.t("settings.tags.categories.deleteTitle"))
            .size(ModalSize::Small)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(layout::confirm::GAP))
                    .child(modal::title(
                        theme,
                        i18n.t("settings.tags.categories.deleteTitle"),
                    ))
                    .child(super::confirm_text(theme, text))
                    .child(
                        super::confirm_buttons()
                            .child(
                                Button::new(
                                    CATEGORY_DELETE_CONFIRM_ID,
                                    i18n.t("settings.tags.categories.delete"),
                                )
                                .debug_selector(CATEGORY_DELETE_CONFIRM_ID)
                                .variant(ButtonVariant::Danger)
                                .on_click(self.tags_click(|| TagsCommand::ConfirmDeleteCategory)),
                            )
                            .child(
                                Button::new(CATEGORY_DELETE_CANCEL_ID, i18n.t("common.cancel"))
                                    .debug_selector(CATEGORY_DELETE_CANCEL_ID)
                                    .on_click(
                                        self.tags_click(|| TagsCommand::CancelDeleteCategory),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The merge confirmation of a rename: the tag renamed and the tag that has the
    /// name, with their media counts. Drawn over the edit modal.
    pub(super) fn tag_merge_dialog(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.runtime.read(cx).model().tags_page().merge_confirm();
        let confirm = self
            .tags
            .merge_snapshot
            .update(current.is_some(), || current)
            .clone()
            .unwrap_or(MergeConfirm {
                from: String::new(),
                from_count: 0,
                to: String::new(),
                to_count: 0,
            });
        let text = i18n.t_with(
            "settings.tags.operations.mergeMessage",
            &Params::new()
                .with("from", &confirm.from)
                .with("fromCount", i18n.format_count(confirm.from_count))
                .with("to", &confirm.to)
                .with("toCount", i18n.format_count(confirm.to_count)),
        );
        self.confirm_dialog(
            ConfirmDialog {
                id: "tag-merge-dialog",
                modal: self.tags.merge_modal.clone(),
                title: i18n.t("settings.tags.operations.mergeTitle"),
                message: text,
                message_selector: MERGE_MESSAGE_SELECTOR,
                confirm_id: MERGE_CONFIRM_ID,
                confirm_key: "settings.tags.operations.merge",
                confirm: TagsCommand::ConfirmTagMerge,
                cancel_id: MERGE_CANCEL_ID,
                cancel: TagsCommand::CancelTagMerge,
            },
            i18n,
            theme,
        )
    }

    /// The delete confirmation of a tag, with its media count read again. Drawn over the
    /// edit modal.
    pub(super) fn tag_delete_dialog(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self
            .runtime
            .read(cx)
            .model()
            .tags_page()
            .tag_delete_confirm();
        let confirm = self
            .tags
            .tag_delete_snapshot
            .update(current.is_some(), || current)
            .clone()
            .unwrap_or(TagDeleteConfirm {
                name: String::new(),
                media_count: 0,
            });
        let text = i18n.t_with(
            "settings.tags.operations.deleteMessage",
            &Params::new()
                .with("name", &confirm.name)
                .with("count", i18n.format_count(confirm.media_count)),
        );
        self.confirm_dialog(
            ConfirmDialog {
                id: "tag-delete-dialog",
                modal: self.tags.tag_delete_modal.clone(),
                title: i18n.t("settings.tags.operations.deleteTitle"),
                message: text,
                message_selector: TAG_DELETE_MESSAGE_SELECTOR,
                confirm_id: TAG_DELETE_CONFIRM_ID,
                confirm_key: "settings.tags.operations.delete",
                confirm: TagsCommand::ConfirmDeleteTag,
                cancel_id: TAG_DELETE_CANCEL_ID,
                cancel: TagsCommand::CancelDeleteTag,
            },
            i18n,
            theme,
        )
    }

    /// A small confirmation of the tags page: title, message, a danger button and
    /// Cancel.
    fn confirm_dialog(&self, dialog: ConfirmDialog, i18n: &I18n<'_>, theme: Theme) -> AnyElement {
        let ConfirmDialog {
            id,
            modal,
            title,
            message,
            message_selector,
            confirm_id,
            confirm_key,
            confirm,
            cancel_id,
            cancel,
        } = dialog;
        Modal::new(id, &modal)
            .label(title.clone())
            .size(ModalSize::Small)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(layout::confirm::GAP))
                    .child(modal::title(theme, title))
                    .child(
                        div()
                            .debug_selector(move || message_selector.to_owned())
                            .child(super::confirm_text(theme, message)),
                    )
                    .child(
                        super::confirm_buttons()
                            .child(hooks::target(
                                Target::Button(confirm_key),
                                Button::new(confirm_id, i18n.t(confirm_key))
                                    .debug_selector(confirm_id)
                                    .variant(ButtonVariant::Danger)
                                    .on_click(self.tags_click(move || confirm.clone())),
                            ))
                            .child(
                                Button::new(cancel_id, i18n.t("common.cancel"))
                                    .debug_selector(cancel_id)
                                    .on_click(self.tags_click(move || cancel.clone())),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The edit modal of one tag. It draws the editor it showed last while it fades out.
    pub(super) fn tag_editor_dialog(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let muted = color(roles.on_surface_variant);
        // A dialog that is gone builds nothing: the editor it showed last is let go
        // once its fade-out settled.
        if !self.tags.modal.read(cx).is_present() {
            self.tags.last_editor = None;
            return Modal::new("tag-editor-dialog", &self.tags.modal).into_any_element();
        }
        let (operation_line, renaming_locked) = {
            let model = self.runtime.read(cx).model();
            let page = model.tags_page();
            (
                page.tag_operation_running().then(|| {
                    model
                        .settings()
                        .status(OperationSection::Tags)
                        .message
                        .clone()
                }),
                page.tag_operation_busy() || model.settings().is_locked(),
            )
        };
        let (live, categories, writing, maintenance, dialog_pending, members, members_hidden) = {
            let page = self.runtime.read(cx).model().tags_page();
            let editor = page.editor().cloned();
            let members: Vec<(TagInfo, TagStyle)> = editor
                .as_ref()
                .or(self.tags.last_editor.as_ref())
                .map(|editor| {
                    editor
                        .members_shown()
                        .iter()
                        .map(|tag| (tag.clone(), page.style_of(tag)))
                        .collect()
                })
                .unwrap_or_default();
            let members_hidden = editor
                .as_ref()
                .or(self.tags.last_editor.as_ref())
                .map_or(0, |editor| editor.members_hidden());
            (
                editor,
                page.categories().clone(),
                page.writing(),
                page.maintenance(),
                page.dialog_pending(),
                members,
                members_hidden,
            )
        };
        let open = live.is_some();
        let Some(editor) = live.or_else(|| self.tags.last_editor.clone()) else {
            return Modal::new("tag-editor-dialog", &self.tags.modal).into_any_element();
        };
        let parts = self.tags.parts.as_ref().map(|parts| {
            (
                parts.text.clone(),
                parts.background.clone(),
                parts.meta.clone(),
                parts.name.clone(),
                parts.slot,
                parts.slot_control.clone(),
            )
        });
        let height = measures::editor_height(f32::from(window.viewport_size().height));
        let dialog_width = ModalSize::Large.width(f32::from(
            window_frame::content_bounds(window, cx).size.width,
        ));
        let stacked = measures::editor_stacked(dialog_width);
        let editor_text = |key: &str| i18n.t(key);
        let hint = |text: String| {
            text_step(layout::card::DESCRIPTION)
                .text_color(muted)
                .child(text)
        };
        // A section: its label, "trailing" (a hint or a state) at the right of the same
        // line, then what the caller adds.
        let section = |label: String, trailing: Option<AnyElement>| {
            div()
                .flex()
                .flex_col()
                .gap(px(measures::EDITOR_SECTION_GAP))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(measures::CONTROLS_GAP))
                        .child(group_label(theme, label))
                        .children(trailing),
                )
        };
        let rule = || {
            div()
                .flex_none()
                .w_full()
                .h(px(1.))
                .bg(color(roles.outline_variant))
        };
        let band = || {
            div()
                .flex_none()
                .px(px(measures::EDITOR_BAND_PADDING_X))
                .py(px(measures::EDITOR_BAND_PADDING_Y))
        };

        // The line under the header: a rename or delete that runs, the last outcome or
        // refusal, or that a write runs.
        let status = if let Some(line) = &operation_line {
            Some(loading_line(
                "tag-editor-operation",
                EDITOR_OPERATION_SELECTOR,
                line.resolve(i18n),
                theme,
            ))
        } else if let Some(notice) = editor.notice() {
            Some(notice_line(EDITOR_NOTICE_SELECTOR, notice, i18n, theme))
        } else if maintenance {
            Some(notice_line(
                EDITOR_MAINTENANCE_SELECTOR,
                &StatusMessage::Key {
                    key: "settings.tags.maintenance",
                    params: Params::new(),
                },
                i18n,
                theme,
            ))
        } else if writing {
            Some(loading_line(
                "tag-editor-saving",
                EDITOR_LOADER_SELECTOR,
                editor_text("settings.tags.editor.saving"),
                theme,
            ))
        } else {
            None
        };

        // The body: one message, or the two columns (the fields; the colours and the
        // preview).
        let content: Result<(Vec<AnyElement>, Vec<AnyElement>), AnyElement> =
            if let Some(error) = editor.load_error() {
                Err(notice_line(EDITOR_NOTICE_SELECTOR, error, i18n, theme))
            } else if editor.is_loading() || editor.tag().is_none() {
                Err(loading_line(
                    "tag-editor-loading",
                    EDITOR_LOADER_SELECTOR,
                    editor_text("settings.tags.editor.loading"),
                    theme,
                ))
            } else {
                let tag = editor.tag().cloned().expect("a loaded editor has its tag");
                let preview_style = editor.preview_style(&categories);
                let look = TagLook {
                    style: preview_style,
                    icon: tag.icon_version.map(|version| (tag.id, version)),
                };
                show_icons(&self.runtime, &[look], window, cx);
                let icons = self.runtime.read(cx).tag_icon_images().clone();
                let mut left: Vec<AnyElement> = Vec::new();
                let mut right: Vec<AnyElement> = Vec::new();

                // Name: Enter or Rename renames (a merge after a confirmation).
                let can_rename = editor.can_rename() && !renaming_locked;
                left.push(
                    section(editor_text("settings.tags.editor.name"), None)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(measures::CONTROLS_GAP))
                                .child(
                                    div()
                                        .id(EDITOR_NAME_ID)
                                        .debug_selector(|| EDITOR_NAME_ID.to_owned())
                                        .flex_1()
                                        .min_w_0()
                                        .on_action(cx.listener(
                                            |view, _: &field_actions::Confirm, _, cx| {
                                                view.rename_tag(cx)
                                            },
                                        ))
                                        .children(parts.as_ref().map(|(_, _, _, name, _, _)| {
                                            hooks::target(Target::Field("tag-name"), name.clone())
                                        })),
                                )
                                .child(hooks::target(
                                    Target::Button("settings.tags.editor.rename"),
                                    Button::new(
                                        EDITOR_RENAME_ID,
                                        editor_text("settings.tags.editor.rename"),
                                    )
                                    .debug_selector(EDITOR_RENAME_ID)
                                    .height(measures::FIELD_HEIGHT)
                                    .disabled(!can_rename)
                                    .on_click(cx.listener(|view, _, _, cx| view.rename_tag(cx))),
                                )),
                        )
                        .child(hint(editor_text("settings.tags.editor.nameHint")))
                        .into_any_element(),
                );

                // Category: "No category" and every category, the chosen one filled with
                // the accent.
                let choice = |category: Option<i64>, label: String| {
                    let name = category.map_or_else(|| "none".to_owned(), |id| id.to_string());
                    let chosen = tag.category_id == category;
                    hooks::target(
                        Target::Control(&format!("tag-category-{name}")),
                        Button::new(category_choice_id(category), label)
                            .debug_selector(category_choice_id(category))
                            .height(measures::CATEGORY_ACTION_HEIGHT)
                            .padding_x(layout::roots::ACTION_PADDING_X)
                            .variant(if chosen {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Secondary
                            })
                            .pressed(chosen)
                            .on_click(
                                self.tags_click(move || TagsCommand::SetTagCategory(category)),
                            ),
                    )
                };
                left.push(
                    section(editor_text("settings.tags.editor.category"), None)
                        .child(
                            div()
                                .id(EDITOR_CATEGORY_SELECTOR)
                                .debug_selector(|| EDITOR_CATEGORY_SELECTOR.to_owned())
                                .role(Role::Group)
                                .aria_label(SharedString::from(editor_text(
                                    "settings.tags.editor.category",
                                )))
                                .flex()
                                .flex_wrap()
                                .gap(px(measures::CONTROLS_GAP))
                                .child(choice(None, editor_text("settings.tags.editor.noCategory")))
                                .children(categories.iter().map(|category| {
                                    choice(Some(category.id), category.name.clone())
                                })),
                        )
                        .into_any_element(),
                );

                // Icon: the picture at three sizes of chip and its two buttons, in one row.
                let surface = roles.surface;
                let previews = [
                    ("search", TagChipSize::Search),
                    ("editor", TagChipSize::Editor),
                    ("list", TagChipSize::List),
                ]
                .into_iter()
                .enumerate()
                .map(|(index, (size_name, size))| {
                    let colors = tag_chip_colors(
                        preview_style,
                        roles,
                        (roles.surface_container_high, roles.on_surface),
                        surface,
                    );
                    let selector = icon_preview_selector(size_name);
                    div()
                        .debug_selector({
                            let selector = selector.clone();
                            move || selector
                        })
                        .child(
                            TagChip::new(
                                ("tag-editor-icon-preview", index),
                                tag.name.clone(),
                                size,
                                colors,
                                theme,
                            )
                            .icon(icon_of(&look, icons.read(cx)))
                            .icon_selector(format!("{selector}:icon"))
                            .element(),
                        )
                })
                .collect::<Vec<_>>();
                left.push(
                    section(
                        editor_text("settings.tags.editor.icon"),
                        Some(hint(editor_text("settings.tags.editor.iconHint")).into_any_element()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(measures::CONTROLS_GAP))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(measures::CONTROLS_GAP))
                                    .children(previews),
                            )
                            .child(hooks::target(
                                Target::Button("settings.tags.editor.chooseIcon"),
                                Button::new(
                                    EDITOR_ICON_CHOOSE_ID,
                                    editor_text("settings.tags.editor.chooseIcon"),
                                )
                                .debug_selector(EDITOR_ICON_CHOOSE_ID)
                                .disabled(dialog_pending)
                                .on_click(self.tags_click(|| TagsCommand::ChooseIcon)),
                            ))
                            .child(hooks::target(
                                Target::Button("settings.tags.editor.removeIcon"),
                                Button::new(
                                    EDITOR_ICON_REMOVE_ID,
                                    editor_text("settings.tags.editor.removeIcon"),
                                )
                                .debug_selector(EDITOR_ICON_REMOVE_ID)
                                .disabled(tag.icon_version.is_none())
                                .on_click(self.tags_click(|| TagsCommand::ClearIcon)),
                            )),
                    )
                    .into_any_element(),
                );

                // Meta-tags: the state beside the label, the chips and the field with its
                // suggestions.
                let meta_count = editor.meta_tags().len();
                let meta_state = if meta_count == 0 {
                    editor_text("settings.tags.editor.metaTagsEmpty")
                } else {
                    i18n.format_count(meta_count as i64)
                };
                left.push(
                    section(
                        editor_text("settings.tags.editor.metaTags"),
                        Some(hint(meta_state).into_any_element()),
                    )
                    .child(
                        div()
                            .debug_selector(|| EDITOR_META_TAGS_SELECTOR.to_owned())
                            .children(parts.as_ref().map(|(_, _, meta, _, _, _)| meta.clone())),
                    )
                    .child(hint(editor_text("settings.tags.editor.metaTagsHint")))
                    .into_any_element(),
                );

                // "Belongs here": the tags that have this one as a meta-tag, in a box.
                let member_looks: Vec<TagLook> = members
                    .iter()
                    .map(|(member, style)| TagLook {
                        style: *style,
                        icon: member.icon_version.map(|version| (member.id, version)),
                    })
                    .collect();
                show_icons(&self.runtime, &member_looks, window, cx);
                let member_chips: Vec<AnyElement> = members
                    .iter()
                    .map(|(member, style)| {
                        let id = member.id;
                        let focus = self.focus_of(FocusKey::Member(id), window, cx);
                        let member_look = TagLook {
                            style: *style,
                            icon: member.icon_version.map(|version| (member.id, version)),
                        };
                        let colors = tag_chip_colors(
                            *style,
                            roles,
                            (roles.surface_container_high, roles.on_surface),
                            surface,
                        );
                        let element_id = member_id(&member.name);
                        let selector = element_id.clone();
                        let ring = FocusRing::base(tokens);
                        let focused = focus_visible::ring_shows(&focus, window, cx);
                        TagChip::new(
                            ("tag-editor-member", id as usize),
                            member.name.clone(),
                            TagChipSize::List,
                            colors,
                            theme,
                        )
                        .icon(icon_of(&member_look, icons.read(cx)))
                        .border_color(Some(if colors.custom_background {
                            colors.background
                        } else {
                            roles.outline_variant
                        }))
                        .element()
                        .debug_selector(move || selector.to_string())
                        .role(Role::Button)
                        .aria_label(SharedString::from(i18n.t_with(
                            "settings.tags.editor.editMember",
                            &Params::new().with("name", &member.name),
                        )))
                        .track_focus(&focus)
                        .relative()
                        .cursor_pointer()
                        .on_click(self.tags_click(move || TagsCommand::OpenEditor(id)))
                        .when(focused, |chip| {
                            chip.child(focus_ring(ring, RADII.md, RingBorder::NONE))
                        })
                        .into_any_element()
                    })
                    .collect();
                let members_block = if member_chips.is_empty() {
                    hint(editor_text("settings.tags.editor.membersEmpty"))
                        .text_right()
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(measures::CONTROLS_GAP))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_end()
                                .gap(px(measures::CONTROLS_GAP))
                                .children(member_chips),
                        )
                        .when(members_hidden > 0, |block| {
                            block.child(
                                hint(i18n.t_with(
                                    "settings.tags.editor.membersMore",
                                    &Params::new().with("count", members_hidden),
                                ))
                                .debug_selector(|| EDITOR_MEMBERS_MORE_SELECTOR.to_owned()),
                            )
                        })
                        .into_any_element()
                };
                left.push(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(measures::EDITOR_GAP))
                        .p(px(measures::PREVIEW_PADDING))
                        .rounded(px(measures::PREVIEW_RADIUS))
                        .border_1()
                        .border_color(color(roles.outline_variant))
                        .bg(color(roles.surface_container_low))
                        .child(
                            // The hint of the box is the tooltip of its label.
                            group_label(theme, editor_text("settings.tags.editor.members"))
                                .id(EDITOR_MEMBERS_LABEL_ID)
                                .flex_none()
                                .text_tooltip(editor_text("settings.tags.editor.membersHint"), cx),
                        )
                        .child(
                            div()
                                .debug_selector(|| EDITOR_MEMBERS_SELECTOR.to_owned())
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .justify_end()
                                .child(members_block),
                        )
                        .into_any_element(),
                );

                // Colours: the switch between the slots and "Default (theme)" on one line,
                // then the picker of the slot shown.
                if let Some((text, background, _, _, slot, slot_control)) = &parts {
                    let (shown, selector) = match slot {
                        ColorSlot::Text => (text, EDITOR_TEXT_COLOR_SELECTOR),
                        ColorSlot::Background => (background, EDITOR_BACKGROUND_COLOR_SELECTOR),
                    };
                    let is_default = shown.read(cx).is_default();
                    right.push(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(measures::CONTROLS_GAP))
                            .child(
                                div()
                                    .debug_selector(|| EDITOR_SLOT_SELECTOR.to_owned())
                                    .child(slot_control.clone()),
                            )
                            .child(hooks::target(
                                Target::Control("tag-color-default"),
                                Button::new(
                                    EDITOR_COLOR_DEFAULT_ID,
                                    i18n.t("controls.colorPicker.default"),
                                )
                                .debug_selector(EDITOR_COLOR_DEFAULT_ID)
                                .height(measures::CATEGORY_ACTION_HEIGHT)
                                .padding_x(layout::roots::ACTION_PADDING_X)
                                .variant(if is_default {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                })
                                .pressed(is_default)
                                .on_click(cx.listener(
                                    |view, _, window, cx| view.choose_editor_default(window, cx),
                                )),
                            ))
                            .into_any_element(),
                    );
                    right.push(
                        div()
                            .debug_selector(move || selector.to_owned())
                            .child(shown.clone())
                            .into_any_element(),
                    );
                }
                right.push(rule().into_any_element());

                // The live preview on a light and on a dark surface, side by side.
                let boxes = [
                    (
                        ThemeName::Light,
                        EDITOR_PREVIEW_LIGHT_SELECTOR,
                        "settings.tags.editor.previewLight",
                    ),
                    (
                        ThemeName::Dark,
                        EDITOR_PREVIEW_DARK_SELECTOR,
                        "settings.tags.editor.previewDark",
                    ),
                ]
                .map(|(mode, selector, key)| {
                    let mode_theme = Theme::new(theme.palette, mode);
                    let r = &mode_theme.tokens().roles;
                    let colors = tag_chip_colors(
                        preview_style,
                        r,
                        (r.surface_container_high, r.on_surface),
                        r.surface,
                    );
                    div()
                        .debug_selector(move || selector.to_owned())
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(measures::PREVIEW_GAP))
                        .p(px(measures::PREVIEW_PADDING))
                        .rounded(px(measures::PREVIEW_RADIUS))
                        .border_1()
                        .border_color(color(r.outline_variant))
                        .bg(color(r.surface))
                        .child(
                            text_step(layout::card::DESCRIPTION)
                                .text_color(color(r.on_surface_variant))
                                .child(i18n.t(key)),
                        )
                        .child(
                            div()
                                .debug_selector(move || format!("{selector}:chip"))
                                .child(
                                    TagChip::new(
                                        ("tag-editor-preview", mode as usize),
                                        tag.name.clone(),
                                        TagChipSize::List,
                                        colors,
                                        mode_theme,
                                    )
                                    .icon(icon_of(&look, icons.read(cx)))
                                    .border_color(Some(if colors.custom_background {
                                        colors.background
                                    } else {
                                        r.outline_variant
                                    }))
                                    .element(),
                                ),
                        )
                });
                right.push(
                    section(
                        editor_text("settings.tags.editor.preview").to_uppercase(),
                        None,
                    )
                    .child(div().flex().gap(px(measures::PREVIEW_GAP)).children(boxes))
                    .into_any_element(),
                );
                Ok((left, right))
            };

        let ready = editor.tag().is_some() && !editor.is_loading();

        // The header: the pencil, the title, the media count and the close button.
        let badge = ready.then(|| {
            let media = editor.media_count().unwrap_or_default();
            Badge::new(
                i18n.t_with(
                    "settings.tags.editor.mediaCount",
                    &Params::new()
                        .with_count(media)
                        .with("count", i18n.format_count(media)),
                ),
            )
            .icon(IconName::Image)
            .theme(theme)
            .debug_selector(EDITOR_MEDIA_COUNT_SELECTOR)
            .into_any_element()
        });
        let close = modal::close_button(EDITOR_CLOSE_X_ID, theme, i18n.t("common.close"))
            .on_click(self.tags_click(|| TagsCommand::CloseEditor));
        let close = match self.tags.parts.as_ref() {
            Some(parts) => close.track_focus(&parts.close_focus),
            None => close,
        };
        // The tag has loaded and the name field is drawn: the focus goes to it, unless the
        // user has put it somewhere else in the meantime (once the frame is done).
        if open && ready {
            if let Some(parts) = self.tags.parts.as_mut().filter(|parts| parts.focus_name) {
                parts.focus_name = false;
                cx.defer_in(window, |view, window, cx| {
                    view.focus_editor_name(window, cx)
                });
            }
        }
        let header = band()
            .border_b_1()
            .border_color(color(roles.outline_variant))
            .child(modal::header(
                theme,
                Some(IconName::Pencil),
                i18n.t("settings.tags.editor.title"),
                badge,
                Some(close),
            ));

        let footer = band()
            .border_t_1()
            .border_color(color(roles.outline_variant))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(layout::confirm::BUTTONS_GAP))
            .child(hooks::target(
                Target::Button("settings.tags.editor.deleteTag"),
                Button::new(
                    EDITOR_DELETE_ID,
                    editor_text("settings.tags.editor.deleteTag"),
                )
                .debug_selector(EDITOR_DELETE_ID)
                .variant(ButtonVariant::Danger)
                .leading_icon(IconName::Trash, measures::EDITOR_BUTTON_ICON)
                .disabled(!editor.can_delete() || renaming_locked)
                .on_click(self.tags_click(|| TagsCommand::RequestDeleteTag)),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(layout::confirm::BUTTONS_GAP))
                    .child(hooks::target(
                        Target::Control("tag-editor-close"),
                        Button::new(EDITOR_CLOSE_ID, i18n.t("common.close"))
                            .debug_selector(EDITOR_CLOSE_ID)
                            .on_click(self.tags_click(|| TagsCommand::CloseEditor)),
                    ))
                    .child(hooks::target(
                        Target::Button("settings.tags.editor.showInGallery"),
                        Button::new(
                            EDITOR_SHOW_ID,
                            editor_text("settings.tags.editor.showInGallery"),
                        )
                        .debug_selector(EDITOR_SHOW_ID)
                        .variant(ButtonVariant::Primary)
                        .leading_icon(IconName::Image, measures::EDITOR_BUTTON_ICON)
                        .disabled(!ready)
                        .on_click(self.tags_click(|| TagsCommand::ShowInGallery)),
                    )),
            );

        // Sections of a column are told apart by hairlines.
        let column = |sections: Vec<AnyElement>, separated: bool| {
            let mut children: Vec<AnyElement> = Vec::new();
            for (index, section) in sections.into_iter().enumerate() {
                if separated && index > 0 {
                    children.push(rule().into_any_element());
                }
                children.push(section);
            }
            div()
                .flex()
                .flex_col()
                .gap(px(measures::EDITOR_GAP))
                .p(px(measures::EDITOR_COLUMN_PADDING))
                .when(stacked, |column| column.w_full())
                .when(!stacked, |column| column.flex_1().min_w_0())
                .children(children)
        };
        let body: AnyElement = match content {
            Err(message) => div()
                .p(px(measures::EDITOR_COLUMN_PADDING))
                .child(message)
                .into_any_element(),
            Ok((left, right)) => div()
                .flex()
                .flex_grow_1()
                .when(stacked, |columns| columns.flex_col())
                .child(column(left, true))
                .child(
                    column(right, false)
                        .border_color(color(roles.outline_variant))
                        .when(stacked, |column| column.border_t_1())
                        .when(!stacked, |column| column.border_l_1()),
                )
                .into_any_element(),
        };

        let scroll = &self.tags.body_scroll;
        let scroller = div()
            .id(EDITOR_BODY_ID)
            .debug_selector(|| EDITOR_BODY_ID.to_owned())
            .w_full()
            // As high as the columns, and no higher than the dialog leaves: the scroller
            // is the item of the dialog's column that takes the room that is left.
            .flex_auto()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll.handle)
            .flex()
            .flex_col()
            .child(body)
            // The bar is the scroller's last child.
            .child(scroll.bar_element());
        Modal::new("tag-editor-dialog", &self.tags.modal)
            .label(i18n.t("settings.tags.editor.title"))
            .key_context(EDITOR_KEY_CONTEXT)
            .on_action(cx.listener(|view, _: &PasteIcon, _, cx| {
                let source = icon_source(cx.read_from_clipboard().as_ref());
                view.tags_command(TagsCommand::PasteIcon(source), cx);
            }))
            // A text field's paste, before the field: a picture with no text is the icon;
            // text stays the field's.
            .capture_action(cx.listener(|view, _: &field_actions::Paste, _, cx| {
                let item = cx.read_from_clipboard();
                let Some(item) = item.filter(|item| item.text().is_none()) else {
                    return;
                };
                let source = icon_source(Some(&item));
                if source != IconSource::Empty {
                    cx.stop_propagation();
                    view.tags_command(TagsCommand::PasteIcon(source), cx);
                }
            }))
            .size(ModalSize::Large)
            .flush(true)
            .max_height(height)
            .theme(theme)
            .child(
                div()
                    .debug_selector(|| EDITOR_DIALOG_ID.to_owned())
                    .w_full()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(header)
                    .children(status.map(|status| {
                        band()
                            .py(px(measures::CONTROLS_GAP))
                            .border_b_1()
                            .border_color(color(roles.outline_variant))
                            .child(status)
                    }))
                    .child(scroller)
                    .child(footer),
            )
            .into_any_element()
    }
}
