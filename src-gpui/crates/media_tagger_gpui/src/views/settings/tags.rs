//! The Tags & Categories settings page and compact `460px` Basic + Advanced Tag Editor
//! (Design System v3.1 — Precision Studio, `docs/design/layouts.md` §3, ADR 0080, ADR 0086).
//!
//! The model is [`TagsPage`](media_tagger_client::settings::tags::TagsPage), embedded in
//! the application runtime; the view reads it and sends [`TagsCommand`]s.
//!
//! # Layout & action hierarchy
//!
//! - Aligned to the `740px` Split-Pane canvas (`page_head`, `group_card`, `group_row`).
//! - Single Primary CTA on the page: **`+ New tag`** in `All tags` (`+ Add category` is
//!   `Secondary`; active category filter pills use `GhostActive`; row deletes use
//!   `DangerSubtle`).
//! - Category default colours expand in a shared [`Disclosure`] drawer beneath the category
//!   rows (`150ms`/`110ms` + `Busy::UiTransition`).
//! - Virtualized 5-column tag table (`46px` rows, `OverlayScrollbar`) with distinct
//!   [`EmptyState`] views for an empty library vs. filtered-empty (`Clear filters`).
//!
//! # Compact `460px` Tag Editor
//!
//! - `ModalSize::Small` (`460px`), `RADII.lg` (`12px`), `max-h: min(82vh, 680px)`, single
//!   column, pinned live header and `bg_sidebar` footer, internal `OverlayScrollbar` body.
//! - Pinned live header: one live [`TagChip`] (`TagChipSize::List`, `27px`) updating in
//!   place at `60fps` (`0ms` while typing or dragging sliders) + quiet mono usage [`Badge`]
//!   + `×`. Zero Light/Dark preview cards and zero 3-size icon preview strips.
//! - Tier 1 (Basic, fits without scrolling): Name + `Rename`, Category chips, 16-preset
//!   [`QuickSwatches`] + `Reset`, 1-row `44px` Icon well (`Choose image…`, `Remove`,
//!   `Ctrl+V` pill + capture-phase `PasteIcon`).
//! - Tier 2 (`Advanced` [`Disclosure`], collapsed by default, `@control:tag-editor-advanced`):
//!   Precision RGBA Studio (`Background | Text colour` segmented control + `Default (theme)` +
//!   `ColorPicker` without duplicate swatches, cancelling drags on slot switch/collapse),
//!   Meta-tags (`TagChipSize::Editor`), and Belongs here reverse-membership chips.
//! - Anchored `260px` Delete Confirmation popover (`layers::priority::MODAL_POPOVER`,
//!   `130ms`/`90ms` + `Busy::UiTransition`, `shadows_beneath`, `Esc` dismisses only the
//!   popover and restores focus to `Delete tag`).

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    anchored, canvas, deferred, div, list, point, prelude::*, px, Anchor, AnyElement, App, Bounds,
    ClickEvent, Context, Entity, FocusHandle, Focusable, ListAlignment, ListOffset, ListState,
    MouseButton, MouseDownEvent, Pixels, Point, Role, SharedString, Subscription, Task, Window,
};
use media_tagger_client::{
    controls::{
        category_badge_colors, color_picker::ColorPickerTexts, rgba_of, tag_chip_colors,
        ButtonSize, ButtonVariant, FocusRing, SpinnerSize, TagChipSize, TooltipContent,
        TooltipPlacement,
    },
    i18n::{I18n, Language, Params},
    icons::IconName,
    library::TagStyle,
    overlay::{LayerId, ModalMotion, ModalPresence, ModalSize, ModalSnapshot},
    probe::Busy,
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
    theme::{Rgba, Theme, MOTION, RADII, TYPOGRAPHY},
};
use media_tagger_core::models::{TagCategory, TagCategoryFilter, TagCategoryMove, TagInfo};

use super::{group_card, page_head, text_step, SettingsView};
use crate::{
    control::hooks::{self, Target},
    runtime::{self, Runtime},
    ui::{
        badge::Badge,
        button::Button,
        color_picker::{ColorPicker, ColorPickerCommit, ColorPickerEvent, QuickSwatches},
        disclosure::{Disclosure, DisclosureEvent, DisclosureState},
        empty_state::EmptyState,
        focus_visible, fonts,
        icon::Icon,
        layers::{self, LayerOptions},
        modal::{self, Modal, ModalEvent, ModalState},
        motion,
        scrollbar::{OverlayScrollbar, ScrollArea},
        segmented::{SegmentedControl, SegmentedEvent, SegmentedOption},
        spinner::Spinner,
        tag_chip::{icon_element, icon_of, show_icons, TagChip, TagLook},
        text_input::{actions as field_actions, TextInput, TextInputEvent},
        theme::{self, color, fading_shadows, focus_ring, weight, RingBorder},
        tooltip::TooltipExt,
    },
    views::tag_editor::{RemoveLabel, TagEditor as MetaTagEditor, TagEditorEvent, TagEditorProps},
};

/// The page's two sections and the list.
pub const TAGS_SECTION_SELECTOR: &str = "tags-settings-section";
pub const CATEGORIES_CARD_SELECTOR: &str = "tags-page:categories";
pub const CATEGORY_COLORS_DRAWER_SELECTOR: &str = "tags-page:category-colors-drawer";
pub const TAGS_CARD_SELECTOR: &str = "tags-page:tags";
pub const LIST_SELECTOR: &str = "tags-page:list";
/// The table wrapper (column header band + list), the band, the filter bar, and the
/// "N total" badge of the All-tags header.
pub const TABLE_SELECTOR: &str = "tags-page:table";
pub const TABLE_HEADER_SELECTOR: &str = "tags-page:table-header";
pub const FILTER_BAR_SELECTOR: &str = "tags-page:filter-bar";
pub const FILTER_CLEAR_ID: &str = "tags-page:filter-clear";
pub const TOTAL_BADGE_SELECTOR: &str = "tags-page:total";
pub const LIST_EMPTY_SELECTOR: &str = "tags-page:list-empty";
pub const LIST_CLEAR_FILTERS_ID: &str = "tags-page:list-clear-filters";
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

/// The compact `460px` Tag Editor modal and its controls.
pub const EDITOR_DIALOG_ID: &str = "tag-editor";
pub const EDITOR_BODY_ID: &str = "tag-editor:body";
pub const EDITOR_LIVE_CHIP_SELECTOR: &str = "tag-editor:live-chip";
pub const EDITOR_LIVE_CHIP_PULSE_SELECTOR: &str = "tag-editor:live-chip:paste-pulse";
pub const EDITOR_NOTICE_SELECTOR: &str = "tag-editor:notice";
pub const EDITOR_MAINTENANCE_SELECTOR: &str = "tag-editor:maintenance";
pub const EDITOR_LOADER_SELECTOR: &str = "tag-editor:loader";
pub const EDITOR_NAME_ID: &str = "tag-editor:name";
pub const EDITOR_CATEGORY_SELECTOR: &str = "tag-editor:category";
pub const EDITOR_BASIC_RESET_COLOR_ID: &str = "tag-editor:basic-color-reset";
pub const EDITOR_ICON_PREVIEW_SELECTOR: &str = "tag-editor:icon-preview";
pub const EDITOR_ICON_PASTE_KBD_ID: &str = "tag-editor:icon-paste-kbd";
pub const EDITOR_ICON_CHOOSE_ID: &str = "tag-editor:icon:choose";
pub const EDITOR_ICON_REMOVE_ID: &str = "tag-editor:icon:remove";
pub const EDITOR_ADVANCED_TRIGGER_ID: &str = "tag-editor:advanced";
pub const EDITOR_ADVANCED_PANEL_SELECTOR: &str = "tag-editor:advanced-panel";
pub const EDITOR_ADVANCED_SUMMARY_SELECTOR: &str = "tag-editor:advanced-summary";
pub const EDITOR_TEXT_COLOR_SELECTOR: &str = "tag-editor:color:text";
pub const EDITOR_BACKGROUND_COLOR_SELECTOR: &str = "tag-editor:color:background";
/// The switch between the two colour slots (`control:tag-color-slot-background` and
/// `-text`) and the button that chooses the theme's look for the slot shown.
pub const EDITOR_SLOT_SELECTOR: &str = "tag-editor:slot";
pub const EDITOR_COLOR_DEFAULT_ID: &str = "tag-editor:color-default";
/// The usage badge of the pinned live header (`N items`).
pub const EDITOR_MEDIA_COUNT_SELECTOR: &str = "tag-editor:media-count";
/// The label of the "Belongs here" box, which carries its Tier 2 tooltip.
pub const EDITOR_MEMBERS_LABEL_ID: &str = "tag-editor:members-label";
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
/// The merge confirmation modal of a rename, and the anchored delete popover of a tag.
pub const MERGE_CONFIRM_ID: &str = "tag-editor:merge-confirm";
pub const MERGE_CANCEL_ID: &str = "tag-editor:merge-cancel";
pub const MERGE_MESSAGE_SELECTOR: &str = "tag-editor:merge-message";
pub const TAG_DELETE_POPOVER_SELECTOR: &str = "tag-editor:delete-popover";
pub const TAG_DELETE_SCRIM_SELECTOR: &str = "tag-editor:delete-scrim";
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
    /// The row.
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

/// How many focus handles the page keeps before it lets go of the ones its last frames
/// did not draw.
const FOCUS_HANDLES_KEPT: usize = 200;

/// The focus handle a control needs, by what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum FocusKey {
    Row(i64),
    Member(i64),
    /// The pencil of a category's row.
    CategoryPencil(i64),
    /// The colour palette button of a category's row.
    CategoryColors(i64),
}

/// The pickers, quick swatches, disclosure, name field and meta-tag editor of the modal,
/// created when it first opens.
struct EditorParts {
    quick_swatches: Entity<QuickSwatches>,
    advanced: Entity<DisclosureState>,
    text: Entity<ColorPicker>,
    background: Entity<ColorPicker>,
    /// The colour slot shown inside Advanced (both pickers live on; only this one is
    /// drawn) and the segmented switch that chooses it (`Background | Text colour`).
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
    /// The footer's Delete tag trigger keeps this handle so closing the anchored delete
    /// popover restores focus directly to it.
    delete_focus: FocusHandle,
    /// The dialog opened (or moved to another tag) and has not yet put the focus on the
    /// name field.
    focus_name: bool,
    /// What the editor's props were made from: the chips, the language, whether it is
    /// disabled.
    meta_stamp: Option<(Vec<String>, Language, bool)>,
    /// The tag the meta-tag field was last synced for.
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

/// The category whose name is being edited inline, and the field that edits it.
struct CategoryRename {
    id: i64,
    input: Entity<TextInput>,
    /// Ends the rename when the keyboard moves the focus to another element; dropped with it.
    _blur: Subscription,
}

/// Active `80ms` discrete colour settle for the Tag Editor header's Live Tag Chip
/// (`docs/design/motion.md` §2: `0ms` during slider drag / typing / reduced motion).
#[derive(Clone, Copy)]
struct LiveChipColorAnim {
    tag_id: i64,
    from_bg: Rgba,
    to_bg: Rgba,
    from_text: Rgba,
    to_text: Rgba,
    started_at: Instant,
    animating: bool,
}

impl LiveChipColorAnim {
    fn mix(from: Rgba, to: Rgba, eased: f32) -> Rgba {
        let pct = (eased * 100.0).round().clamp(0.0, 100.0) as u8;
        let rgb = to.mix_srgb(pct, from);
        let a =
            ((u32::from(to.a) * u32::from(pct) + u32::from(from.a) * (100 - u32::from(pct)) + 50)
                / 100) as u8;
        Rgba { a, ..rgb }
    }

    fn sample(&self, now: Instant, instant: bool) -> (Rgba, Rgba, bool) {
        if !self.animating || instant || MOTION.durations.micro.is_zero() {
            return (self.to_bg, self.to_text, false);
        }
        let elapsed = now.saturating_duration_since(self.started_at);
        let raw = (elapsed.as_secs_f32() / MOTION.durations.micro.as_secs_f32()).clamp(0.0, 1.0);
        let eased = MOTION.easings.out.sample(raw);
        (
            Self::mix(self.from_bg, self.to_bg, eased),
            Self::mix(self.from_text, self.to_text, eased),
            raw < 1.0,
        )
    }
}

/// What the page keeps of the tags page.
pub(super) struct TagsState {
    new_category: Entity<TextInput>,
    filter: Entity<TextInput>,
    new_tag: Entity<TextInput>,
    /// The one category being renamed inline.
    rename: Option<CategoryRename>,
    /// Where the last pointer press outside an inline category rename field closed it, so
    /// clicking that same category's rename pencil toggles closed instead of reopening.
    rename_closed_at: Option<(i64, Point<Pixels>)>,
    /// The category whose inline rename was closed by the current mouse press on its pencil.
    press_closed_rename: Option<i64>,
    /// The category whose default colours drawer is open.
    colors_open: Option<i64>,
    /// Last opened category `(id, name)` kept while the drawer fades out.
    colors_snapshot: Option<(i64, String)>,
    /// Shared `DisclosureState` driving the category colour drawer (`150ms`/`110ms` +
    /// `Busy::UiTransition`).
    category_colors_disclosure: Entity<DisclosureState>,
    category_parts: Option<CategoryParts>,
    list: ListState,
    list_bar: OverlayScrollbar,
    list_total: usize,
    list_width: f32,
    seen_resets: u64,
    seen_category_creations: u64,
    seen_tag_creations: u64,
    sent_viewport: Option<(usize, usize)>,
    focus: HashMap<FocusKey, FocusHandle>,
    focus_seen: HashSet<FocusKey>,
    modal: Entity<ModalState>,
    delete_modal: Entity<ModalState>,
    delete_snapshot: ModalSnapshot<String>,
    merge_modal: Entity<ModalState>,
    merge_snapshot: ModalSnapshot<Option<MergeConfirm>>,
    /// Anchored `260px` Tag Delete Confirmation popover state (`MODAL_POPOVER`,
    /// `130ms`/`90ms` + `Busy::UiTransition`).
    tag_delete_layer: Option<LayerId>,
    tag_delete_presence: ModalPresence,
    tag_delete_timer: Option<Task<()>>,
    tag_delete_origin: Instant,
    tag_delete_popover_focus: FocusHandle,
    tag_delete_cancel_focus: FocusHandle,
    delete_button_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    tag_delete_snapshot: ModalSnapshot<Option<TagDeleteConfirm>>,
    /// The editor the modal showed last, for the dialog that fades out.
    last_editor: Option<TagModal>,
    parts: Option<EditorParts>,
    live_chip_anim: Option<LiveChipColorAnim>,
    /// Tracks a `Ctrl+V` icon paste (`(tag_id, previous_icon_version)`) so a `120ms`
    /// accent pulse ring plays once the new icon version lands.
    icon_paste_pending: Option<(i64, Option<i64>)>,
    /// Active `120ms` accent pulse ring `(tag_id, started_at)` after `Ctrl+V` icon paste.
    icon_paste_pulse: Option<(i64, Instant)>,
    /// Internal scroll area for the Tag Editor category strip when `>8` categories exist.
    category_strip_scroll: ScrollArea,
    body_scroll: ScrollArea,
    language: Option<Language>,
}

/// Forgets any active non-modal/modal popover layers owned by `TagsState` when
/// `SettingsView` is released.
pub(super) fn cleanup_layers(view: &mut SettingsView, cx: &mut App) {
    if let Some(layer) = view.tags.tag_delete_layer.take() {
        layers::forget(layer, cx);
    }
}

fn compact_field(
    label: &str,
    placeholder: &str,
    height: f32,
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::themed(window, cx);
        input.set_chrome(FieldChrome::Boxed, cx);
        input.set_height(Some(height), cx);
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

impl TagsState {
    pub(super) fn new(
        runtime: &Entity<Runtime>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) -> (Self, Vec<Subscription>) {
        let i18n = &runtime.read(cx).i18n();
        let new_category = compact_field(
            &i18n.t("settings.tags.categories.newPlaceholder"),
            &i18n.t("settings.tags.categories.newPlaceholder"),
            measures::HEADER_FIELD_HEIGHT,
            window,
            cx,
        );
        let filter = compact_field(
            &i18n.t("settings.tags.list.filterLabel"),
            &i18n.t("settings.tags.list.filterPlaceholder"),
            measures::FILTER_FIELD_HEIGHT,
            window,
            cx,
        );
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
        let new_tag = compact_field(
            &i18n.t("settings.tags.list.newTag"),
            &i18n.t("settings.tags.list.newTagPlaceholder"),
            measures::HEADER_FIELD_HEIGHT,
            window,
            cx,
        );
        let modal = cx.new(ModalState::new);
        let delete_modal = cx.new(ModalState::new);
        let merge_modal = cx.new(ModalState::new);
        let category_colors_disclosure = cx.new(|cx| DisclosureState::new(false, cx));
        let list = ListState::new(0, ListAlignment::Top, px(measures::LIST_OVERDRAW));
        let view = cx.entity().downgrade();
        list.set_scroll_handler(move |_, _, cx| {
            view.update(cx, |_, cx| cx.notify()).ok();
        });
        let origin = cx.background_executor().now();
        let subscriptions = vec![
            cx.subscribe(&filter, |view, input, event, cx| {
                if *event == TextInputEvent::Changed {
                    let text = input.read(cx).text().to_owned();
                    let kept = view.runtime.read(cx).model().tags_page().filter_text() == text;
                    if !kept {
                        view.tags_command(TagsCommand::SetFilterText(text), cx);
                    }
                    cx.notify();
                }
            }),
            cx.observe(&category_colors_disclosure, |_, _, cx| cx.notify()),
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
        ];
        let state = Self {
            new_category,
            filter,
            new_tag,
            rename: None,
            rename_closed_at: None,
            press_closed_rename: None,
            colors_open: None,
            colors_snapshot: None,
            category_colors_disclosure,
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
            tag_delete_layer: None,
            tag_delete_presence: ModalPresence::new(
                false,
                motion::effective_reduce_motion(cx),
                ModalMotion::POPOVER,
                Duration::ZERO,
            ),
            tag_delete_timer: None,
            tag_delete_origin: origin,
            tag_delete_popover_focus: cx.focus_handle(),
            tag_delete_cancel_focus: cx.focus_handle().tab_stop(true),
            delete_button_bounds: Rc::default(),
            tag_delete_snapshot: ModalSnapshot::new(),
            last_editor: None,
            parts: None,
            live_chip_anim: None,
            icon_paste_pending: None,
            icon_paste_pulse: None,
            category_strip_scroll: ScrollArea::new(),
            body_scroll: ScrollArea::new(),
            language: Some(i18n.language()),
        };
        (state, subscriptions)
    }

    fn delete_now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.tag_delete_origin)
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
            roles.danger
        } else {
            roles.text_secondary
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
    let muted = color(theme.tokens().roles.text_secondary);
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
fn dot(value: Option<u32>, size: f32, theme: Theme) -> gpui::Div {
    let roles = &theme.tokens().roles;
    let dot = div()
        .flex_none()
        .size(px(size))
        .rounded(px(RADII.full))
        .border_1()
        .border_color(color(roles.border_strong));
    match value {
        Some(value) => dot.bg(color(rgba_of(value))),
        None => dot.border_color(color(roles.text_muted)),
    }
}

/// Compact section field label (`label_sm`, weight `600`, `text_primary`).
fn field_label(theme: Theme, text: impl Into<SharedString>) -> gpui::Div {
    text_step(TYPOGRAPHY.label_sm)
        .font_weight(weight(TYPOGRAPHY.weight_semibold))
        .text_color(color(theme.tokens().roles.text_primary))
        .child(text.into())
}

/// Builds the right-aligned summary text for the Tag Editor's `Advanced` disclosure bar.
/// Returns `(summary_text, has_active_overrides)`.
fn advanced_summary(
    editor: &TagModal,
    meta_count: usize,
    members_count: usize,
    i18n: &I18n<'_>,
) -> (String, bool) {
    let (text_color, bg_color) = editor.colors();
    let mut parts: Vec<String> = Vec::new();
    if meta_count > 0 {
        parts.push(
            i18n.t_with(
                "settings.tags.editor.advancedSummaryMetaTags",
                &Params::new()
                    .with_count(meta_count as i64)
                    .with("formattedCount", i18n.format_count(meta_count as i64)),
            ),
        );
    }
    if members_count > 0 {
        parts.push(
            i18n.t_with(
                "settings.tags.editor.advancedSummaryMembers",
                &Params::new()
                    .with_count(members_count as i64)
                    .with("formattedCount", i18n.format_count(members_count as i64)),
            ),
        );
    }
    if text_color.is_some() {
        parts.push(i18n.t("settings.tags.editor.advancedSummaryCustomText"));
    }
    if bg_color.is_some_and(|c| (c & 0xff) != 0xff) {
        parts.push(i18n.t("settings.tags.editor.advancedSummaryAlpha"));
    }
    if parts.is_empty() {
        (i18n.t("settings.tags.editor.advancedSummaryDefault"), false)
    } else {
        (parts.join(" · "), true)
    }
}

impl SettingsView {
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

    /// The category being renamed inline, if one is.
    pub fn tags_category_renaming(&self) -> Option<i64> {
        self.tags.rename.as_ref().map(|rename| rename.id)
    }

    /// The field that renames a category inline, while one is being renamed.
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

    /// Whether the anchored Tag Delete Confirmation popover is open.
    pub fn tag_delete_popover_open(&self) -> bool {
        self.tags.tag_delete_presence.is_open()
    }

    /// The shared `DisclosureState` driving the category colour drawer.
    pub fn category_colors_disclosure(&self) -> &Entity<DisclosureState> {
        &self.tags.category_colors_disclosure
    }

    /// The Basic-mode QuickSwatches of the modal, once it has opened.
    pub fn tag_editor_quick_swatches(&self) -> Option<&Entity<QuickSwatches>> {
        self.tags.parts.as_ref().map(|parts| &parts.quick_swatches)
    }

    /// The Advanced section disclosure state of the modal, once it has opened.
    pub fn tag_editor_advanced(&self) -> Option<&Entity<DisclosureState>> {
        self.tags.parts.as_ref().map(|parts| &parts.advanced)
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

    /// The footer's Delete tag button focus handle, once the modal has opened.
    pub fn tag_editor_delete_focus(&self) -> Option<&FocusHandle> {
        self.tags.parts.as_ref().map(|parts| &parts.delete_focus)
    }

    /// The colour slot the dialog shows the picker of inside Advanced, once it has opened.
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

    /// Synchronizes the anchored Tag Delete Confirmation popover's `ui::layers`
    /// registration and `130ms`/`90ms` `Busy::UiTransition` presence.
    fn sync_tag_delete_popover(
        &mut self,
        editor_open: bool,
        tag_delete_open: bool,
        tag_switched: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.tags.delete_now(cx);
        let reduced = motion::effective_reduce_motion(cx);
        self.tags.tag_delete_presence.set_reduced_motion(reduced);
        if editor_open && tag_delete_open && !tag_switched {
            if self.tags.tag_delete_layer.is_none() {
                let runtime = self.runtime.downgrade();
                let on_escape = move |_: &mut Window, cx: &mut App| {
                    runtime::send(
                        &runtime,
                        RuntimeInput::TagsPage(TagsInput::Command(TagsCommand::CancelDeleteTag)),
                        cx,
                    );
                };
                let mut options =
                    LayerOptions::modal(self.tags.tag_delete_popover_focus.clone(), on_escape);
                options.initial_focus = Some(self.tags.tag_delete_cancel_focus.clone());
                self.tags.tag_delete_layer = Some(layers::register(options, window, cx));
            }
            if let Some((generation, duration)) = self.tags.tag_delete_presence.set_open(true, now)
            {
                hooks::busy_for(Busy::UiTransition, duration);
                self.tags.tag_delete_timer = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(duration).await;
                    this.update_in(cx, |view, window, cx| {
                        if view.tags.tag_delete_presence.finish(generation) {
                            cx.notify();
                            window.refresh();
                        }
                    })
                    .ok();
                }));
            }
        } else {
            let dismiss_immediately = !editor_open || tag_switched;
            if let Some(layer) = self.tags.tag_delete_layer.take() {
                if dismiss_immediately {
                    if self
                        .tags
                        .tag_delete_popover_focus
                        .contains_focused(window, cx)
                    {
                        layers::focus_root(window, cx);
                    }
                    layers::forget(layer, cx);
                } else {
                    let restore = self.tags.parts.as_ref().map(|p| p.delete_focus.clone());
                    if self
                        .tags
                        .tag_delete_popover_focus
                        .contains_focused(window, cx)
                    {
                        if let Some(restore) = &restore {
                            window.focus(restore, cx);
                        } else {
                            layers::focus_root(window, cx);
                        }
                    }
                    layers::release(layer, restore, window, cx);
                }
            }
            if dismiss_immediately {
                self.tags.tag_delete_timer = None;
                self.tags.tag_delete_presence =
                    ModalPresence::new(false, reduced, ModalMotion::POPOVER, now);
            } else if let Some((generation, duration)) =
                self.tags.tag_delete_presence.set_open(false, now)
            {
                hooks::busy_for(Busy::UiTransition, duration);
                self.tags.tag_delete_timer = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(duration).await;
                    this.update_in(cx, |view, window, cx| {
                        if view.tags.tag_delete_presence.finish(generation) {
                            cx.notify();
                            window.refresh();
                        }
                    })
                    .ok();
                }));
            }
        }
    }

    /// Follows the model with the state the view keeps: texts after a language change,
    /// list length and scroll, creation field resets, inline category rename, category
    /// colour drawer, modals, anchored delete popover, and open Tag Editor parts.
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

        // Texts that are not rebuilt every frame follow language changes.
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
                parts.quick_swatches.update(cx, |swatches, cx| {
                    swatches.set_texts(picker_texts(&i18n, slot_key(ColorSlot::Background)), cx)
                });
                for (picker, slot) in [
                    (&parts.text, ColorSlot::Text),
                    (&parts.background, ColorSlot::Background),
                ] {
                    picker.update(cx, |picker, cx| {
                        picker.set_texts(picker_texts(&i18n, slot_key(slot)), cx)
                    });
                }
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
        }

        // The list: its length, and its top after a new filter.
        if total != self.tags.list_total {
            self.tags.list_total = total;
            self.tags.list_width = 0.0;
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

        // Inline category rename ends if its category disappears.
        if self
            .tags
            .rename
            .as_ref()
            .is_some_and(|rename| !categories.iter().any(|category| category.id == rename.id))
        {
            self.tags.rename = None;
            self.tags.rename_closed_at = None;
            self.tags.press_closed_rename = None;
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

        // Category default colours drawer.
        if self
            .tags
            .colors_open
            .is_some_and(|id| !categories.iter().any(|category| category.id == id))
        {
            self.tags.colors_open = None;
            self.tags.colors_snapshot = None;
            self.tags
                .category_colors_disclosure
                .update(cx, |state, cx| state.reset(false, cx));
        }
        if self.tags.colors_open.is_none() {
            if let Some(parts) = &self.tags.category_parts {
                for picker in [&parts.text, &parts.background] {
                    picker.update(cx, |picker, cx| picker.cancel_drag(cx));
                }
            }
        }
        if let Some(id) = self.tags.colors_open {
            if let Some(cat) = categories.iter().find(|c| c.id == id) {
                self.tags.colors_snapshot = Some((id, cat.name.clone()));
            }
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

        // Modals and anchored delete popover.
        let editor_open = editor.is_some();
        if let Some(editor) = &editor {
            self.tags.last_editor = Some(editor.clone());
        }
        if editor_open {
            self.ensure_editor_parts(&i18n, window, cx);
        } else if let Some(parts) = &self.tags.parts {
            for picker in [&parts.text, &parts.background] {
                picker.update(cx, |picker, cx| picker.cancel_drag(cx));
            }
        }
        let tag_switched = match (&editor, &self.tags.parts) {
            (Some(editor), Some(parts)) => parts
                .meta_tag_id
                .is_some_and(|prev| prev != editor.tag_id()),
            _ => false,
        };
        // Tear down the stacked delete popover layer before closing the parent Tag Editor
        // modal so the modal is the top layer when it releases and restores focus.
        if !editor_open || !tag_delete_open || tag_switched {
            self.sync_tag_delete_popover(editor_open, false, tag_switched, window, cx);
        }
        for (modal, open) in [
            (self.tags.modal.clone(), editor_open),
            (self.tags.delete_modal.clone(), delete_open),
            (self.tags.merge_modal.clone(), merge_open),
        ] {
            modal.update(cx, |modal, cx| {
                modal.set_close_on_escape(true, cx);
                if modal.is_open() != open {
                    modal.set_open(open, window, cx);
                }
            });
        }
        if editor_open && tag_delete_open {
            self.sync_tag_delete_popover(editor_open, tag_delete_open, tag_switched, window, cx);
        }

        if let (Some(editor), Some(parts)) = (&editor, &mut self.tags.parts) {
            let (text, background) = editor.colors();
            parts.quick_swatches.update(cx, |swatches, cx| {
                if swatches.value() != background {
                    swatches.set_value(background, cx);
                }
            });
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
                parts
                    .quick_swatches
                    .update(cx, |swatches, cx| swatches.reset(background, cx));
                parts.text.update(cx, |picker, cx| picker.reset(text, cx));
                parts
                    .background
                    .update(cx, |picker, cx| picker.reset(background, cx));
                // Opens calm in Basic mode (Advanced collapsed) with Background selected.
                parts
                    .advanced
                    .update(cx, |state, cx| state.reset(false, cx));
                parts.slot = ColorSlot::Background;
                parts.slot_control.update(cx, |control, cx| {
                    control.set_value(Some(slot_value(ColorSlot::Background).into()), cx)
                });
                parts.meta_tag_id = Some(editor.tag_id());
                parts.focus_name = true;
                self.tags
                    .body_scroll
                    .handle
                    .set_offset(point(px(0.), px(0.)));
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
                    empty_text: None,
                    loading_text: None,
                    disabled,
                    input_label: remove_i18n.t("settings.tags.editor.metaTags").into(),
                    list_label: remove_i18n.t("lightbox.taggingSuggestions").into(),
                    placeholder: remove_i18n
                        .t("settings.tags.editor.metaTagsPlaceholder")
                        .into(),
                    remove_label: Some(Rc::new(move |tag: &str| {
                        SharedString::from(
                            remove_i18n
                                .t_with("lightbox.removeTagAria", &Params::new().with("tag", tag)),
                        )
                    }) as RemoveLabel),
                    placement: SuggestionPlacement::default(),
                    scope: None,
                    category: None,
                    leading_icon: Some(IconName::Link),
                    tab_cycles: false,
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

    /// Creates the Tag Editor controls once when the modal first opens.
    fn ensure_editor_parts(
        &mut self,
        i18n: &I18n<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tags.parts.is_some() {
            return;
        }
        let quick_swatches = cx.new(|cx| {
            let mut swatches = QuickSwatches::new(
                picker_texts(i18n, slot_key(ColorSlot::Background)),
                None,
                cx,
            );
            swatches.set_fill_width(true, cx);
            swatches.set_control_prefix("tag-swatch");
            swatches
        });
        let advanced = cx.new(|cx| DisclosureState::new(false, cx));
        let make_picker = |slot: ColorSlot, window: &mut Window, cx: &mut Context<Self>| {
            let texts = picker_texts(i18n, slot_key(slot));
            cx.new(|cx| {
                let mut picker = ColorPicker::new(texts, None, window, cx);
                picker.set_control_prefix(match slot {
                    ColorSlot::Text => "tag-text",
                    ColorSlot::Background => "tag-background",
                });
                // Default (theme) lives beside the slot switch; preset swatches live in Basic.
                picker.set_show_default(false, cx);
                picker.set_show_swatches(false, cx);
                picker
            })
        };
        let text = make_picker(ColorSlot::Text, window, cx);
        let background = make_picker(ColorSlot::Background, window, cx);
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
            input.set_height(Some(measures::EDITOR_NAME_HEIGHT), cx);
            input.set_label(i18n.t("settings.tags.editor.name"), cx);
            input
        });
        let slot_control = cx.new(|cx| {
            SegmentedControl::new(
                i18n.t("settings.tags.editor.colorSlot"),
                Self::slot_options(i18n, (None, None)),
                Some(slot_value(ColorSlot::Background).into()),
                cx,
            )
        });
        let mut subscriptions = vec![
            // Live 60fps header chip & Rename button updates while typing.
            cx.subscribe(&name, |_, _, event: &TextInputEvent, cx| {
                if *event == TextInputEvent::Changed {
                    cx.notify();
                }
            }),
            cx.observe(&advanced, |_, _, cx| cx.notify()),
            cx.subscribe(&advanced, |view, _, event: &DisclosureEvent, cx| {
                if *event == DisclosureEvent::Toggle(false) {
                    if let Some(parts) = &view.tags.parts {
                        for picker in [&parts.text, &parts.background] {
                            picker.update(cx, |picker, cx| picker.cancel_drag(cx));
                        }
                    }
                }
            }),
            cx.subscribe(&quick_swatches, |view, _, event: &ColorPickerEvent, cx| {
                let ColorPickerEvent::Change(value) = *event;
                view.tags_command(
                    TagsCommand::SetTagColor {
                        slot: ColorSlot::Background,
                        value,
                    },
                    cx,
                );
            }),
            cx.subscribe(&quick_swatches, |view, _, _: &ColorPickerCommit, cx| {
                view.tags_command(TagsCommand::CommitTagColors, cx);
            }),
            cx.subscribe(&slot_control, |view, _, event: &SegmentedEvent, cx| {
                let SegmentedEvent::Change(value) = event;
                let slot = if value.as_ref() == slot_value(ColorSlot::Text) {
                    ColorSlot::Text
                } else {
                    ColorSlot::Background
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
                    editor.update(cx, |editor, cx| editor.set_draft("", window, cx));
                }
                TagEditorEvent::RemoveTag(name) => {
                    view.tags_command(TagsCommand::RemoveMetaTag(name.clone()), cx);
                }
                TagEditorEvent::DraftChanged(_) | TagEditorEvent::CycleScope { .. } => {}
            },
        ));
        let name_focus = name.read(cx).focus_handle(cx);
        self.tags
            .modal
            .update(cx, |modal, _| modal.set_initial_focus(Some(name_focus)));
        self.tags.parts = Some(EditorParts {
            quick_swatches,
            advanced,
            text,
            background,
            slot: ColorSlot::Background,
            slot_control,
            meta,
            name,
            close_focus: cx.focus_handle().tab_stop(true),
            delete_focus: cx.focus_handle().tab_stop(true),
            focus_name: false,
            name_stamp: None,
            meta_stamp: None,
            meta_tag_id: None,
            _subscriptions: subscriptions,
        });
    }

    /// The two segments of the colour slot switch (`Background | Text colour`), each with a
    /// live dot of its current colour.
    fn slot_options(i18n: &I18n<'_>, colors: ColorPair) -> Vec<SegmentedOption> {
        let (text, background) = colors;
        [
            (
                ColorSlot::Background,
                "settings.tags.editor.slotBackground",
                background,
            ),
            (ColorSlot::Text, "settings.tags.editor.slotText", text),
        ]
        .into_iter()
        .map(|(slot, key, value)| {
            SegmentedOption::new(slot_value(slot), i18n.t(key))
                .dot(value.map(rgba_of))
                .target(slot_target(slot))
        })
        .collect()
    }

    /// Switches the active Advanced colour picker slot, cancelling any active drag on the
    /// picker being hidden so a stray release can never mutate a hidden slot.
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

    /// "Default (theme)" inside Advanced: resets only the active slot.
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

    /// Basic-mode "Reset" colour button: clears custom background and text colour so the
    /// tag returns cleanly to its category/theme default. Because resetting disables the
    /// Reset button itself, move focus onto the dialog container so focus stays trapped
    /// inside `TagEditorDialog` instead of falling out to the shell.
    fn reset_editor_colors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tags_command(
            TagsCommand::SetTagColor {
                slot: ColorSlot::Background,
                value: None,
            },
            cx,
        );
        self.tags_command(
            TagsCommand::SetTagColor {
                slot: ColorSlot::Text,
                value: None,
            },
            cx,
        );
        self.tags_command(TagsCommand::CommitTagColors, cx);
        let modal_focus = self.tags.modal.focus_handle(cx);
        window.focus(&modal_focus, cx);
    }

    fn toggle_category_colors(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let closing = self.tags.colors_open == Some(id);
        if closing {
            if self
                .tags
                .category_colors_disclosure
                .read(cx)
                .panel_focus()
                .contains_focused(window, cx)
            {
                let button = self.focus_of(FocusKey::CategoryColors(id), window, cx);
                window.focus(&button, cx);
            }
            self.tags.colors_open = None;
            self.tags
                .category_colors_disclosure
                .update(cx, |state, cx| state.set_open(false, window, cx));
        } else {
            self.tags.colors_open = Some(id);
            self.tags
                .category_colors_disclosure
                .update(cx, |state, cx| state.set_open(true, window, cx));
        }
        self.sync_tags(window, cx);
        cx.notify();
    }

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

    /// Records whether the current left mouse press on category `id`'s rename pencil is the
    /// same press whose capture-phase `on_mouse_down_out` just closed that category's inline
    /// rename field.
    fn press_category_rename(&mut self, id: i64, event: &MouseDownEvent) {
        self.tags.press_closed_rename =
            (self.tags.rename_closed_at.take() == Some((id, event.position))).then_some(id);
    }

    /// Toggles inline rename for category `id`: clicking the active category's pencil closes
    /// it instead of reopening; clicking another category's pencil switches inline rename to it.
    fn click_category_rename(
        &mut self,
        id: i64,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, ClickEvent::Mouse(_)) && self.tags.press_closed_rename.take() == Some(id)
        {
            return;
        }
        if self
            .tags
            .rename
            .as_ref()
            .is_some_and(|rename| rename.id == id)
        {
            self.cancel_category_rename(id, window, cx);
            return;
        }
        self.start_category_rename(id, window, cx);
    }

    fn start_category_rename(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.tags.rename_closed_at = None;
        self.tags.press_closed_rename = None;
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
        // A focus that moves to another element of the window (Tab, Shift+Tab) cancels the
        // rename. A focus that leaves the window (`Alt+Tab` deactivates it, `window.blur`
        // leaves nothing focused) keeps the draft; pointer presses outside are `on_mouse_down_out`.
        let blur = cx.on_blur(&handle, window, move |view, window, cx| {
            if window.is_window_active()
                && window.focused(cx).is_some()
                && view
                    .tags
                    .rename
                    .as_ref()
                    .is_some_and(|rename| rename.id == id)
            {
                view.tags.rename = None;
                cx.notify();
            }
        });
        self.tags.rename = Some(CategoryRename {
            id,
            input,
            _blur: blur,
        });
        window.focus(&handle, cx);
        cx.notify();
    }

    fn apply_category_rename(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.tags.rename.take().filter(|rename| rename.id == id) else {
            return;
        };
        self.tags.rename_closed_at = None;
        self.tags.press_closed_rename = None;
        let name = rename.input.read(cx).text().to_owned();
        drop(rename);
        self.tags_command(TagsCommand::RenameCategory { id, name }, cx);
        self.focus_category_pencil(id, window, cx);
        cx.notify();
    }

    fn cancel_category_rename(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .tags
            .rename
            .as_ref()
            .is_some_and(|rename| rename.id == id)
        {
            self.tags.rename = None;
            self.tags.rename_closed_at = None;
            self.tags.press_closed_rename = None;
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

    fn clear_all_tag_filters(&mut self, cx: &mut Context<Self>) {
        self.tags
            .filter
            .update(cx, |input, cx| input.set_text("", cx));
        self.tags_command(TagsCommand::SetFilterText(String::new()), cx);
        self.tags_command(TagsCommand::SetCategoryFilter(TagCategoryFilter::All), cx);
    }

    fn keep_tag_rows_sized(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let width = f32::from(self.tags.list.viewport_bounds().size.width);
        if self.tags.list_total == 0 {
            return;
        }
        if width <= 0.0 {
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

    /// The Tags page aligned to the `740px` Split-Pane canvas.
    pub(super) fn tags_section(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.publish_tags_viewport(cx);
        self.keep_tag_rows_sized(window, cx);
        let maintenance = self.runtime.read(cx).model().tags_page().maintenance();
        div()
            .debug_selector(|| TAGS_SECTION_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .child(page_head(
                theme,
                i18n.t("settings.tags.heading"),
                i18n.t("settings.tags.description"),
                None,
            ))
            .children(maintenance.then(|| {
                div().mb(px(16.0)).child(notice_line(
                    MAINTENANCE_NOTICE_SELECTOR,
                    &StatusMessage::Key {
                        key: "settings.tags.maintenance",
                        params: Params::new(),
                    },
                    i18n,
                    theme,
                ))
            }))
            .child(self.categories_section(i18n, theme, window, cx))
            .child(self.tags_list_section(i18n, theme, window, cx))
            .into_any_element()
    }

    /// Categories section: uppercase header + subtitle + `Secondary` `+ Add category`,
    /// grouped hairline rows with `✎`, `🎨` (expanding shared [`Disclosure`] drawer below
    /// the list), `↑`/`↓`, and `DangerSubtle` `🗑`.
    fn categories_section(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let muted = color(roles.text_secondary);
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
        let drawer_present = self.tags.category_colors_disclosure.read(cx).is_present()
            && self.tags.colors_snapshot.is_some()
            && self.tags.category_parts.is_some();
        let renaming = self
            .tags
            .rename
            .as_ref()
            .map(|rename| (rename.id, rename.input.clone()));
        let count = categories.len();
        let pencils: Vec<FocusHandle> = categories
            .iter()
            .map(|(category, _)| self.focus_of(FocusKey::CategoryPencil(category.id), window, cx))
            .collect();
        let colors_buttons: Vec<FocusHandle> = categories
            .iter()
            .map(|(category, _)| self.focus_of(FocusKey::CategoryColors(category.id), window, cx))
            .collect();
        let hover_bg = color(roles.bg_hover);
        let rows: Vec<AnyElement> = categories
            .iter()
            .enumerate()
            .map(|(index, (category, (text, background)))| {
                let id = category.id;
                let first = index == 0;
                let last = index + 1 == count && !drawer_present;
                let is_open = open == Some(id);
                let editing = renaming
                    .as_ref()
                    .filter(|(renamed, _)| *renamed == id)
                    .map(|(_, input)| input.clone());
                let control = |control: CategoryControl| category_control_id(control, id);
                let icon_button =
                    |control_kind: CategoryControl, icon: IconName, aria_key: &str| {
                        Button::icon(control(control_kind), icon, i18n.t(aria_key))
                            .size(measures::CATEGORY_ACTION_SIZE)
                            .icon_size(measures::CATEGORY_ACTION_GLYPH)
                            .borderless(true)
                            .debug_selector(control(control_kind))
                            .theme(theme)
                    };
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
                        // Cancel inline rename on pointer clicks outside the input inside the
                        // window, without relying on `is_focused(window)` in `render()` (which
                        // would discard edits on OS window deactivation / `Alt+Tab`). A keyboard
                        // focus move is the blur subscription of `start_category_rename`.
                        .on_mouse_down_out(cx.listener(
                            move |view, event: &MouseDownEvent, _, cx| {
                                if view
                                    .tags
                                    .rename
                                    .as_ref()
                                    .is_some_and(|rename| rename.id == id)
                                {
                                    view.tags.rename_closed_at = Some((id, event.position));
                                    view.tags.rename = None;
                                    cx.notify();
                                }
                            },
                        ))
                        .child(hooks::target(
                            Target::Control(&format!("tags-category-{id}-rename-field")),
                            input,
                        ))
                        .into_any_element(),
                    None => text_step(TYPOGRAPHY.label_md)
                        .id(("tags-category-label", id as usize))
                        .debug_selector({
                            let selector = control(CategoryControl::Label);
                            move || selector.to_string()
                        })
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(weight(TYPOGRAPHY.weight_medium))
                        .text_color(color(roles.text_primary))
                        .child(category.name.clone())
                        .into_any_element(),
                };
                let buttons = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(measures::TILE_BUTTONS_GAP))
                    .child(
                        div()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |view, event, _, _| {
                                    view.press_category_rename(id, event)
                                }),
                            )
                            .child(hooks::target(
                                Target::Control(&format!("tags-category-{id}-rename")),
                                icon_button(
                                    CategoryControl::Rename,
                                    IconName::Pencil,
                                    "settings.tags.categories.rename",
                                )
                                .track_focus(&pencils[index])
                                .active(editing.is_some())
                                .tooltip_content(TooltipContent::tier1(
                                    i18n.t("tooltips.renameCategory"),
                                ))
                                .tooltip_placement(TooltipPlacement::Top)
                                .on_click(cx.listener(
                                    move |view, event, window, cx| {
                                        view.click_category_rename(id, event, window, cx)
                                    },
                                )),
                            )),
                    )
                    .child(
                        icon_button(
                            CategoryControl::Colors,
                            IconName::Palette,
                            "settings.tags.categories.colors",
                        )
                        .track_focus(&colors_buttons[index])
                        .active(is_open)
                        .tooltip_content(TooltipContent::tier2(
                            i18n.t("tooltips.categoryColors"),
                            i18n.t("tooltips.categoryColorsHint"),
                        ))
                        .tooltip_placement(TooltipPlacement::Top)
                        .on_click(cx.listener(
                            move |view, _, window, cx| view.toggle_category_colors(id, window, cx),
                        )),
                    )
                    .child(
                        icon_button(
                            CategoryControl::Up,
                            IconName::ChevronUp,
                            "settings.tags.categories.moveUp",
                        )
                        .disabled(index == 0)
                        .tooltip_content(TooltipContent::tier2(
                            i18n.t("tooltips.moveCategoryUp"),
                            i18n.t("tooltips.moveCategoryHint"),
                        ))
                        .tooltip_placement(TooltipPlacement::Top)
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
                        .tooltip_content(TooltipContent::tier2(
                            i18n.t("tooltips.moveCategoryDown"),
                            i18n.t("tooltips.moveCategoryHint"),
                        ))
                        .tooltip_placement(TooltipPlacement::Top)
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
                        .danger_subtle(true)
                        .tooltip_content(TooltipContent::tier2(
                            i18n.t("settings.tags.categories.delete"),
                            i18n.t("tooltips.deleteCategoryHint"),
                        ))
                        .tooltip_placement(TooltipPlacement::Top)
                        .on_click(self.tags_click(move || TagsCommand::RequestDeleteCategory(id))),
                    );
                div()
                    .debug_selector({
                        let selector = control(CategoryControl::Row);
                        move || selector.to_string()
                    })
                    .w_full()
                    .min_w_0()
                    .min_h(px(measures::CATEGORY_ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(measures::CATEGORY_ROW_GAP))
                    .px(px(measures::CATEGORY_ROW_PADDING_X))
                    .py(px(measures::CATEGORY_ROW_PADDING_Y))
                    .when(!first, |row| {
                        row.border_t_1().border_color(color(roles.border_subtle))
                    })
                    .when(first, |row| row.rounded_t(px(layout::group_card::RADIUS)))
                    .when(last, |row| row.rounded_b(px(layout::group_card::RADIUS)))
                    .hover(move |style| style.bg(hover_bg))
                    .child(dot(
                        background.or(*text),
                        measures::CATEGORY_DOT_SIZE,
                        theme,
                    ))
                    .child(name)
                    .child(buttons)
                    .into_any_element()
            })
            .collect();

        // Category default colour drawer below the list: animate the entire drawer (header +
        // pickers) together inside one height-clipped container driven by
        // `category_colors_disclosure` so closing collapses smoothly to 0px with zero 34px
        // header jump.
        let drawer = drawer_present
            .then(|| {
                let (cat_id, cat_name) = self.tags.colors_snapshot.clone()?;
                let parts = self.tags.category_parts.as_ref()?;
                let text_picker = parts.text.clone();
                let bg_picker = parts.background.clone();
                let is_this_open = open == Some(cat_id);
                let title = format!("{} · {}", i18n.t("tooltips.categoryColors"), cat_name);
                let view_handle = cx.entity().downgrade();
                let (
                    drawer_open,
                    drawer_animating,
                    drawer_opacity,
                    drawer_chevron_turn,
                    drawer_measured,
                    drawer_panel_focus,
                ) = {
                    let state = self.tags.category_colors_disclosure.read(cx);
                    (
                        state.is_open(),
                        state.is_animating(cx),
                        state.opacity(cx),
                        state.chevron_turn(cx),
                        state.measured_height(),
                        state.panel_focus().clone(),
                    )
                };
                if drawer_animating {
                    window.request_animation_frame();
                }
                let header_bar = div()
                    .id("tags-category-colors-disclosure")
                    .role(Role::Button)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(34.0))
                    .px(px(measures::CATEGORY_DRAWER_PADDING_X))
                    .cursor_pointer()
                    .hover({
                        let hover_bg = color(roles.bg_hover);
                        move |el| el.bg(hover_bg)
                    })
                    .on_click(move |_, window, cx| {
                        view_handle
                            .update(cx, |view, cx| {
                                view.toggle_category_colors(cat_id, window, cx)
                            })
                            .ok();
                    })
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(12.0)
                            .rotate_turns(drawer_chevron_turn)
                            .color(color(roles.text_muted)),
                    )
                    .child(
                        text_step(TYPOGRAPHY.label_md)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(weight(TYPOGRAPHY.weight_medium))
                            .text_color(color(roles.text_primary))
                            .child(title),
                    );
                let pickers_panel = div()
                    .relative()
                    .track_focus(&drawer_panel_focus)
                    .when(is_this_open, |el| {
                        el.debug_selector({
                            let selector = category_control_id(CategoryControl::Pickers, cat_id);
                            move || selector.to_string()
                        })
                    })
                    .w_full()
                    .px(px(measures::CATEGORY_DRAWER_PADDING_X))
                    .pb(px(measures::CATEGORY_DRAWER_PADDING_Y))
                    .pt(px(4.0))
                    .flex()
                    .flex_wrap()
                    .gap(px(16.0))
                    .children(
                        [
                            (ColorSlot::Background, bg_picker),
                            (ColorSlot::Text, text_picker),
                        ]
                        .map(|(slot, picker)| {
                            div()
                                .flex_1()
                                .min_w(px(measures::CATEGORY_PICKER_WIDTH))
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(field_label(theme, i18n.t(slot_key(slot))))
                                .child(picker)
                        }),
                    )
                    .when(!drawer_open, |panel| {
                        panel.child(
                            div()
                                .id("tags-category-colors-inert")
                                .debug_selector(|| "tags-category-colors-inert".to_owned())
                                .absolute()
                                .inset_0()
                                .occlude(),
                        )
                    });
                let measure_cell = drawer_measured.clone();
                let measure = canvas(
                    move |laid, _, _| {
                        let h = f32::from(laid.size.height);
                        if h > 0.0 {
                            measure_cell.set(Some(h));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0();
                let inner = div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(header_bar)
                    .child(pickers_panel)
                    .when(drawer_opacity < 1.0, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(color(roles.bg_sidebar))
                                .opacity(1.0 - drawer_opacity),
                        )
                    })
                    .child(measure);
                Some(
                    div()
                        .debug_selector(|| CATEGORY_COLORS_DRAWER_SELECTOR.to_owned())
                        .relative()
                        .w_full()
                        .flex()
                        .flex_col()
                        .border_t_1()
                        .border_color(color(roles.border_subtle))
                        .bg(color(roles.bg_sidebar))
                        .rounded_b(px(layout::group_card::RADIUS))
                        .when(
                            (drawer_animating || !drawer_open) && drawer_opacity < 1.0,
                            |el| {
                                let target = drawer_measured.get().unwrap_or(0.0);
                                el.h(px((target * drawer_opacity).round()))
                                    .overflow_hidden()
                            },
                        )
                        .child(inner),
                )
            })
            .flatten();

        let card_body: AnyElement = if !loaded && error.is_none() {
            div()
                .p(px(measures::EMPTY_PADDING))
                .child(loading_line(
                    "tags-page-categories-loading",
                    CATEGORIES_LOADER_SELECTOR,
                    i18n.t("settings.tags.categories.loading"),
                    theme,
                ))
                .into_any_element()
        } else if let Some(error) = &error {
            div()
                .p(px(measures::EMPTY_PADDING))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(measures::CONTROLS_GAP))
                .child(notice_line(CATEGORIES_ERROR_SELECTOR, error, i18n, theme))
                .child(
                    Button::new(CATEGORIES_RETRY_ID, i18n.t("settings.tags.list.retry"))
                        .variant(ButtonVariant::Secondary)
                        .button_size(ButtonSize::Sm)
                        .debug_selector(CATEGORIES_RETRY_ID)
                        .on_click(self.tags_click(|| TagsCommand::RetryCategories)),
                )
                .into_any_element()
        } else if rows.is_empty() {
            div()
                .p(px(measures::EMPTY_PADDING))
                .child(
                    text_step(layout::group_card::ROW_DESCRIPTION)
                        .text_color(muted)
                        .child(i18n.t("settings.tags.categories.empty")),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .children(rows)
                .children(drawer)
                .into_any_element()
        };

        // Secondary CTA so `+ New tag` stays the sole Primary CTA on the Tags page (D13).
        let add_bar =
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
                        .variant(ButtonVariant::Secondary)
                        .button_size(ButtonSize::Sm)
                        .leading_icon(IconName::Plus, measures::EDITOR_BUTTON_ICON)
                        .on_click(cx.listener(|view, _, _, cx| view.add_category(cx))),
                ));

        div()
            .debug_selector(|| CATEGORIES_CARD_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .mb(px(layout::group_card::SECTION_GAP))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .mb(px(layout::group_card::SECTION_HEAD_GAP))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(measures::HEADER_TEXT_MIN_WIDTH))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                text_step(layout::group_card::SECTION_TITLE)
                                    .font_family(fonts::SANS)
                                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                                    .text_color(color(roles.text_muted))
                                    .child(
                                        i18n.t("settings.tags.categories.heading").to_uppercase(),
                                    ),
                            )
                            .child(
                                text_step(layout::group_card::ROW_DESCRIPTION)
                                    .text_color(muted)
                                    .child(i18n.t("settings.tags.categories.description")),
                            ),
                    )
                    .child(add_bar),
            )
            .child(group_card(theme).child(card_body))
            .children(notice.as_ref().map(|notice| {
                div().mt(px(8.0)).child(notice_line(
                    CATEGORIES_NOTICE_SELECTOR,
                    notice,
                    i18n,
                    theme,
                ))
            }))
            .into_any_element()
    }

    /// All tags section: uppercase header + `N total` badge + sole `Primary` `+ New tag`,
    /// grouped card holding the filter bar (search + clear `×` + `GhostActive` category
    /// pills), 5-column virtualized tag table, and distinct `EmptyState` views.
    fn tags_list_section(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let muted = color(roles.text_muted);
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

        let filter_has_text = !self.tags.filter.read(cx).text().is_empty();

        // Active category filter pill uses `GhostActive` (never `Primary`, D13).
        let filter_button =
            |filter_value: TagCategoryFilter, label: String, dot_color: Option<u32>| {
                let chosen = filter == filter_value;
                Button::new(category_filter_id(filter_value), label)
                    .debug_selector(category_filter_id(filter_value))
                    .button_size(ButtonSize::Xs)
                    .height(measures::FILTER_PILL_HEIGHT)
                    .padding_x(measures::FILTER_PILL_PADDING_X)
                    .radius(RADII.sm)
                    .leading_dot(dot_color.map(rgba_of))
                    .variant(if chosen {
                        ButtonVariant::GhostActive
                    } else {
                        ButtonVariant::Secondary
                    })
                    .pressed(chosen)
                    .theme(theme)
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
            .flex_1()
            .flex_wrap()
            .items_center()
            .min_w_0()
            .gap(px(measures::FILTER_PILL_GAP))
            .child(filter_button(
                TagCategoryFilter::All,
                i18n.t("settings.tags.list.allCategories"),
                None,
            ))
            .child(filter_button(
                TagCategoryFilter::Uncategorized,
                i18n.t("settings.tags.list.uncategorized"),
                None,
            ))
            .children(categories.iter().map(|category| {
                filter_button(
                    TagCategoryFilter::Category(category.id),
                    category.name.clone(),
                    category.bg_color.or(category.text_color),
                )
            }));

        let filter_bar = div()
            .debug_selector(|| FILTER_BAR_SELECTOR.to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(measures::FILTER_BAR_GAP))
            .px(px(measures::FILTER_BAR_PADDING_X))
            .py(px(measures::FILTER_BAR_PADDING_Y))
            .bg(color(roles.bg_sidebar))
            .border_b_1()
            .border_color(color(roles.border_subtle))
            .rounded_t(px(layout::group_card::RADIUS))
            .child(
                div()
                    .flex_none()
                    .w(px(measures::FILTER_FIELD_WIDTH))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div().flex_1().min_w_0().child(hooks::target(
                            Target::Field("tags-filter"),
                            div()
                                .debug_selector(|| FILTER_FIELD_ID.to_owned())
                                .child(self.tags.filter.clone()),
                        )),
                    )
                    .when(filter_has_text, |wrap| {
                        let clear_label = i18n.t("settings.tags.list.clearFilter");
                        wrap.child(
                            Button::icon(FILTER_CLEAR_ID, IconName::Close, clear_label.clone())
                                .size(24.0)
                                .icon_size(12.0)
                                .borderless(true)
                                .debug_selector(FILTER_CLEAR_ID)
                                .theme(theme)
                                .tooltip_content(TooltipContent::tier1(clear_label))
                                .tooltip_placement(TooltipPlacement::Top)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.tags
                                        .filter
                                        .update(cx, |input, cx| input.set_text("", cx));
                                    view.tags_command(
                                        TagsCommand::SetFilterText(String::new()),
                                        cx,
                                    );
                                })),
                        )
                    }),
            )
            .child(filters);

        // Sole Primary CTA on the entire Tags page (D13).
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
                    .button_size(ButtonSize::Sm)
                    .leading_icon(IconName::Plus, measures::EDITOR_BUTTON_ICON)
                    .on_click(cx.listener(|view, _, _, cx| view.create_tag(cx))),
            ));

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
                    .variant(ButtonVariant::Secondary)
                    .button_size(ButtonSize::Sm)
                    .debug_selector(LIST_RETRY_ID)
                    .on_click(self.tags_click(|| TagsCommand::RetryList)),
            )
        };
        let error_line = |text: String| {
            div()
                .p(px(measures::EMPTY_PADDING))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(measures::CONTROLS_GAP))
                .child(
                    text_step(layout::status::TEXT)
                        .id(LIST_ERROR_SELECTOR)
                        .debug_selector(|| LIST_ERROR_SELECTOR.to_owned())
                        .role(Role::Alert)
                        .text_color(color(roles.danger))
                        .child(text),
                )
                .child(retry())
        };

        let column_header = |text: String| {
            text_step(measures::HEADER_TEXT)
                .font_weight(weight(TYPOGRAPHY.weight_semibold))
                .text_color(muted)
                .truncate()
                .child(text.to_uppercase())
        };
        let header = div()
            .debug_selector(|| TABLE_HEADER_SELECTOR.to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(measures::ROW_GAP))
            .h(px(measures::TABLE_HEADER_HEIGHT))
            .px(px(measures::ROW_PADDING_X))
            .bg(color(roles.bg_surface))
            .border_b_1()
            .border_color(color(roles.border_subtle))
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
                    .w(px(measures::COLUMN_MEDIA))
                    .text_right()
                    .child(column_header(i18n.t("settings.tags.list.columnMedia"))),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(measures::COLUMN_META))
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
            Shown::Loading => div()
                .p(px(measures::EMPTY_PADDING))
                .child(loading_line(
                    "tags-page-list-loading",
                    LIST_LOADER_SELECTOR,
                    i18n.t("settings.tags.list.loading"),
                    theme,
                ))
                .into_any_element(),
            Shown::Failed(text) => error_line(text).into_any_element(),
            Shown::Empty(false) => EmptyState::new(
                IconName::Tag,
                i18n.t("settings.tags.list.empty"),
                i18n.t("settings.tags.list.emptyDescription"),
            )
            .debug_selector(LIST_EMPTY_SELECTOR)
            .theme(theme)
            .into_any_element(),
            Shown::Empty(true) => EmptyState::new(
                IconName::Search,
                i18n.t("settings.tags.list.noMatches"),
                i18n.t("settings.tags.list.noMatchesDescription"),
            )
            .action(
                Button::new(LIST_CLEAR_FILTERS_ID, i18n.t("gallery.clearFilters"))
                    .variant(ButtonVariant::Secondary)
                    .button_size(ButtonSize::Sm)
                    .debug_selector(LIST_CLEAR_FILTERS_ID)
                    .theme(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.clear_all_tag_filters(cx))),
            )
            .debug_selector(LIST_EMPTY_SELECTOR)
            .theme(theme)
            .into_any_element(),
            Shown::Rows(total_rows) => {
                let rows = list(
                    self.tags.list.clone(),
                    cx.processor(|view: &mut Self, index: usize, window, cx| {
                        view.tag_row(index, window, cx)
                    }),
                )
                .size_full();
                div()
                    .debug_selector(|| TABLE_SELECTOR.to_owned())
                    .flex()
                    .flex_col()
                    .child(header)
                    .children(page_error.map(error_line))
                    .child(
                        div()
                            .id(LIST_SELECTOR)
                            .debug_selector(|| LIST_SELECTOR.to_owned())
                            .role(Role::List)
                            .aria_label(SharedString::from(i18n.t("settings.tags.list.heading")))
                            .relative()
                            .h(px(
                                (total_rows as f32 * TAG_ROW_HEIGHT).min(measures::LIST_HEIGHT)
                            ))
                            .overflow_hidden()
                            .rounded_b(px(layout::group_card::RADIUS))
                            .child(rows)
                            .child(self.tags.list_bar.element(&self.tags.list)),
                    )
                    .into_any_element()
            }
        };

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

        div()
            .debug_selector(|| TAGS_CARD_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .mb(px(layout::group_card::SECTION_GAP))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .mb(px(layout::group_card::SECTION_HEAD_GAP))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(measures::HEADER_TEXT_MIN_WIDTH))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                text_step(layout::group_card::SECTION_TITLE)
                                    .font_family(fonts::SANS)
                                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                                    .text_color(muted)
                                    .child(i18n.t("settings.tags.list.heading").to_uppercase()),
                            )
                            .children(total_badge),
                    )
                    .child(new_tag),
            )
            .child(group_card(theme).child(filter_bar).child(body))
            .children(notice.as_ref().map(|notice| {
                div()
                    .mt(px(8.0))
                    .child(notice_line(LIST_NOTICE_SELECTOR, notice, i18n, theme))
            }))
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
            .into_any_element()
    }

    /// One virtualized row (`46px`) of the 5-column All-tags table.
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
        let muted = color(roles.text_secondary);
        let last = index + 1 >= self.tags.list_total;
        let base = div()
            .w_full()
            .h(px(TAG_ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(measures::ROW_GAP))
            .px(px(measures::ROW_PADDING_X))
            .when(!last, |row| {
                row.border_b_1().border_color(color(roles.border_subtle))
            })
            .when(last, |row| row.rounded_b(px(layout::group_card::RADIUS)));
        match cell {
            Cell::Loading => base
                .child(
                    div()
                        .w(px(measures::SKELETON_WIDTH))
                        .h(px(measures::SKELETON_HEIGHT))
                        .rounded(px(RADII.sm))
                        .bg(color(roles.text_primary.with_alpha_percent(8))),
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
                    (roles.bg_elevated, roles.text_primary),
                    roles.bg_surface,
                );
                let chip = TagChip::new(
                    ("tags-page-chip", tag_id as usize),
                    tag.name.clone(),
                    TagChipSize::List,
                    colors,
                    theme,
                )
                .truncate(true)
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
                            category_badge_colors(colors, roles, roles.bg_surface);
                        div()
                            .flex()
                            .min_w_0()
                            .child(
                                text_step(TYPOGRAPHY.label_xs)
                                    .debug_selector({
                                        let selector =
                                            format!("tags-page:row-category:{}", tag.name);
                                        move || selector.clone()
                                    })
                                    .flex()
                                    .items_center()
                                    .h(px(measures::CATEGORY_BADGE_HEIGHT))
                                    .px(px(measures::CATEGORY_BADGE_PADDING_X))
                                    .rounded(px(RADII.xs))
                                    .border_1()
                                    .border_color(color(roles.border_subtle))
                                    .truncate()
                                    .font_weight(weight(TYPOGRAPHY.weight_medium))
                                    .bg(color(background))
                                    .text_color(color(ink))
                                    .child(name),
                            )
                            .into_any_element()
                    }
                    None => text_step(measures::COLUMN_TEXT)
                        .truncate()
                        .text_color(color(roles.text_muted))
                        .child(uncategorized)
                        .into_any_element(),
                };
                let id = row_id(&tag.name);
                let selector = id.clone();
                let hover = color(roles.bg_hover);
                let ring = FocusRing::base(tokens);
                let focused = focus_visible::ring_shows(&focus, window, cx);
                let actions = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(px(measures::TILE_BUTTONS_GAP))
                    .w(px(measures::COLUMN_ACTIONS))
                    .child(hooks::target(
                        Target::Control(&format!("tags-row-{}-edit", tag.name)),
                        Button::icon(
                            row_edit_id(&tag.name),
                            IconName::Pencil,
                            format!("{}: {}", i18n.t("settings.tags.list.edit"), tag.name),
                        )
                        .size(measures::ROW_ACTION_SIZE)
                        .icon_size(measures::ROW_ACTION_GLYPH)
                        .borderless(true)
                        .debug_selector(row_edit_id(&tag.name))
                        .theme(theme)
                        .owns_pointer(true)
                        .tooltip_content(TooltipContent::tier1(i18n.t("settings.tags.list.edit")))
                        .tooltip_placement(TooltipPlacement::Top)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.tags_command(TagsCommand::OpenEditor(tag_id), cx)
                        })),
                    ))
                    .child(hooks::target(
                        Target::Control(&format!("tags-row-{}-gallery", tag.name)),
                        Button::icon(
                            row_gallery_id(&tag.name),
                            IconName::ExternalLink,
                            format!(
                                "{}: {}",
                                i18n.t("settings.tags.list.showInGallery"),
                                tag.name
                            ),
                        )
                        .size(measures::ROW_ACTION_SIZE)
                        .icon_size(measures::ROW_ACTION_GLYPH)
                        .borderless(true)
                        .debug_selector(row_gallery_id(&tag.name))
                        .theme(theme)
                        .owns_pointer(true)
                        .tooltip_content(TooltipContent::tier2(
                            i18n.t("settings.tags.list.showInGallery"),
                            i18n.t("tooltips.showInGalleryHint"),
                        ))
                        .tooltip_placement(TooltipPlacement::Top)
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
                    .child(
                        text_step(TYPOGRAPHY.mono_sm)
                            .font_family(fonts::MONO)
                            .flex_none()
                            .w(px(measures::COLUMN_MEDIA))
                            .text_right()
                            .text_color(muted)
                            .child(i18n.format_count(row.media_count)),
                    )
                    .child(
                        text_step(TYPOGRAPHY.mono_sm)
                            .font_family(fonts::MONO)
                            .flex_none()
                            .w(px(measures::COLUMN_META))
                            .text_right()
                            .text_color(muted)
                            .child(i18n.format_count(row.meta_tag_count)),
                    )
                    .child(actions)
                    .when(focused, |row| {
                        row.child(focus_ring(
                            FocusRing {
                                offset: -ring.width,
                                ..ring
                            },
                            if last {
                                layout::group_card::RADIUS
                            } else {
                                0.0
                            },
                            RingBorder::NONE,
                        ))
                    });
                hooks::target(Target::Control(&format!("tags-row-{}", tag.name)), row)
                    .into_any_element()
            }
        }
    }

    /// Flush confirmation modal for deleting a category (`Tags inside stay, without a category`).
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
        let title = i18n.t("settings.tags.categories.deleteTitle");
        Modal::new("tags-page-category-delete-dialog", &self.tags.delete_modal)
            .label(title.clone())
            .size(ModalSize::Small)
            .flush(true)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(modal::header_band(theme, None, title, None, None))
                    .child(div().p(px(18.0)).child(super::confirm_text(theme, text)))
                    .child(
                        modal::footer_band(theme)
                            .child(
                                Button::new(CATEGORY_DELETE_CANCEL_ID, i18n.t("common.cancel"))
                                    .debug_selector(CATEGORY_DELETE_CANCEL_ID)
                                    .variant(ButtonVariant::Secondary)
                                    .button_size(ButtonSize::Sm)
                                    .on_click(
                                        self.tags_click(|| TagsCommand::CancelDeleteCategory),
                                    ),
                            )
                            .child(
                                Button::new(
                                    CATEGORY_DELETE_CONFIRM_ID,
                                    i18n.t("settings.tags.categories.delete"),
                                )
                                .debug_selector(CATEGORY_DELETE_CONFIRM_ID)
                                .variant(ButtonVariant::DangerSolid)
                                .button_size(ButtonSize::Sm)
                                .on_click(self.tags_click(|| TagsCommand::ConfirmDeleteCategory)),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Flush merge confirmation modal for renaming onto an existing tag.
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
        let title = i18n.t("settings.tags.operations.mergeTitle");
        Modal::new("tag-merge-dialog", &self.tags.merge_modal)
            .label(title.clone())
            .size(ModalSize::Small)
            .flush(true)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(modal::header_band(theme, None, title, None, None))
                    .child(
                        div()
                            .p(px(18.0))
                            .debug_selector(|| MERGE_MESSAGE_SELECTOR.to_owned())
                            .child(super::confirm_text(theme, text)),
                    )
                    .child(
                        modal::footer_band(theme)
                            .child(
                                Button::new(MERGE_CANCEL_ID, i18n.t("common.cancel"))
                                    .debug_selector(MERGE_CANCEL_ID)
                                    .variant(ButtonVariant::Secondary)
                                    .button_size(ButtonSize::Sm)
                                    .on_click(self.tags_click(|| TagsCommand::CancelTagMerge)),
                            )
                            .child(hooks::target(
                                Target::Button("settings.tags.operations.merge"),
                                Button::new(
                                    MERGE_CONFIRM_ID,
                                    i18n.t("settings.tags.operations.merge"),
                                )
                                .debug_selector(MERGE_CONFIRM_ID)
                                .variant(ButtonVariant::DangerSolid)
                                .button_size(ButtonSize::Sm)
                                .on_click(self.tags_click(|| TagsCommand::ConfirmTagMerge)),
                            )),
                    ),
            )
            .into_any_element()
    }

    /// Anchored `260px` Delete Confirmation popover (`layers::priority::MODAL_POPOVER`,
    /// `130ms`/`90ms` + `Busy::UiTransition`, `shadows_beneath`), positioned `8px` above
    /// the Tag Editor footer's `Delete tag` trigger.
    pub(super) fn tag_delete_popover(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.tags.tag_delete_presence.is_present() {
            return None;
        }
        let now = self.tags.delete_now(cx);
        let open = self.tags.tag_delete_presence.is_open();
        let opacity = self.tags.tag_delete_presence.opacity(now);
        let offset_y = self.tags.tag_delete_presence.translate_y(now);
        if !self.tags.tag_delete_presence.is_settled(now) {
            window.request_animation_frame();
        }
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
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let viewport = window.viewport_size();
        let anchor = self
            .tags
            .delete_button_bounds
            .get()
            .map(|bounds| {
                point(
                    bounds.origin.x,
                    bounds.origin.y - px(measures::DELETE_POPOVER_ANCHOR_GAP),
                )
            })
            .unwrap_or_else(|| {
                point(
                    (viewport.width - px(measures::DELETE_POPOVER_WIDTH)) * 0.5,
                    viewport.height * 0.75,
                )
            });

        let formatted_count = i18n.format_count(confirm.media_count);
        let message = i18n.t_with(
            "settings.tags.operations.deleteMessage",
            &Params::new()
                .with("name", &confirm.name)
                .with_count(confirm.media_count)
                .with("formattedCount", &formatted_count),
        );
        let title = i18n.t("settings.tags.operations.deleteTitle");

        let popover = div()
            .id(TAG_DELETE_POPOVER_SELECTOR)
            .debug_selector(|| TAG_DELETE_POPOVER_SELECTOR.to_owned())
            .role(Role::Dialog)
            .aria_label(SharedString::from(title.clone()))
            .track_focus(&self.tags.tag_delete_popover_focus)
            .occlude()
            .relative()
            .when(offset_y != 0.0, |el| el.top(px(offset_y)))
            .opacity(opacity)
            .w(px(measures::DELETE_POPOVER_WIDTH))
            .max_w(px((f32::from(viewport.width) - 16.0).max(0.0)))
            .flex()
            .flex_col()
            .gap(px(measures::DELETE_POPOVER_GAP))
            .px(px(measures::DELETE_POPOVER_PADDING_X))
            .py(px(measures::DELETE_POPOVER_PADDING_Y))
            .rounded(px(measures::DELETE_POPOVER_RADIUS))
            .border_1()
            .border_color(color(roles.border_strong))
            .bg(color(roles.bg_elevated))
            .shadow(fading_shadows(
                tokens.shadows.lg,
                roles.bg_elevated,
                opacity,
            ))
            // Deferred popover paints outside ancestors' text styles: set font explicitly.
            .font_family(fonts::SANS)
            .text_color(color(roles.text_primary))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                text_step(TYPOGRAPHY.label_md)
                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                    .text_color(color(roles.text_primary))
                    .child(title),
            )
            .child(
                text_step(TYPOGRAPHY.body_sm)
                    .debug_selector(|| TAG_DELETE_MESSAGE_SELECTOR.to_owned())
                    .text_color(color(roles.text_secondary))
                    .child(message),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .pt(px(2.0))
                    .child(
                        Button::new(TAG_DELETE_CANCEL_ID, i18n.t("common.cancel"))
                            .variant(ButtonVariant::Secondary)
                            .button_size(ButtonSize::Xs)
                            .track_focus(&self.tags.tag_delete_cancel_focus)
                            .debug_selector(TAG_DELETE_CANCEL_ID)
                            .theme(theme)
                            .on_click(self.tags_click(|| TagsCommand::CancelDeleteTag)),
                    )
                    .child(hooks::target(
                        Target::Button("settings.tags.operations.delete"),
                        Button::new(
                            TAG_DELETE_CONFIRM_ID,
                            i18n.t("settings.tags.operations.delete"),
                        )
                        .variant(ButtonVariant::DangerSolid)
                        .button_size(ButtonSize::Xs)
                        .debug_selector(TAG_DELETE_CONFIRM_ID)
                        .theme(theme)
                        .on_click(self.tags_click(|| TagsCommand::ConfirmDeleteTag)),
                    )),
            )
            .when(!open, |el| {
                el.child(
                    div()
                        .id("tag-delete-popover-inert")
                        .absolute()
                        .inset_0()
                        .occlude(),
                )
            });

        let mut layer = div();
        if open {
            let scrim = div()
                .id(TAG_DELETE_SCRIM_SELECTOR)
                .debug_selector(|| TAG_DELETE_SCRIM_SELECTOR.to_owned())
                .occlude()
                .w(viewport.width)
                .h(viewport.height)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, _, cx| {
                        cx.stop_propagation();
                        view.tags_command(TagsCommand::CancelDeleteTag, cx);
                    }),
                )
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            layer = layer.child(anchored().position(point(px(0.), px(0.))).child(scrim));
        }

        Some(
            deferred(
                layer.child(
                    anchored()
                        .position(anchor)
                        .anchor(Anchor::BottomLeft)
                        .snap_to_window()
                        .child(popover),
                ),
            )
            .with_priority(layers::priority::MODAL_POPOVER)
            .into_any_element(),
        )
    }

    /// Compact `460px` single-column Tag Editor modal (Basic + Advanced Disclosure).
    pub(super) fn tag_editor_dialog(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let muted = color(roles.text_secondary);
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
        let (
            live,
            categories,
            writing,
            maintenance,
            dialog_pending,
            members,
            members_total,
            members_hidden,
        ) = {
            let page = self.runtime.read(cx).model().tags_page();
            let editor = page.editor().cloned();
            let ref_editor = editor.as_ref().or(self.tags.last_editor.as_ref());
            let members: Vec<(TagInfo, TagStyle)> = ref_editor
                .map(|editor| {
                    editor
                        .members_shown()
                        .iter()
                        .map(|tag| (tag.clone(), page.style_of(tag)))
                        .collect()
                })
                .unwrap_or_default();
            let members_total = ref_editor.map_or(0, |editor| editor.members().len());
            let members_hidden = ref_editor.map_or(0, |editor| editor.members_hidden());
            (
                editor,
                page.categories().clone(),
                page.writing(),
                page.maintenance(),
                page.dialog_pending(),
                members,
                members_total,
                members_hidden,
            )
        };
        let open = live.is_some();
        let Some(editor) = live.or_else(|| self.tags.last_editor.clone()) else {
            return Modal::new("tag-editor-dialog", &self.tags.modal).into_any_element();
        };
        let parts = self.tags.parts.as_ref().map(|parts| {
            (
                parts.quick_swatches.clone(),
                parts.advanced.clone(),
                parts.text.clone(),
                parts.background.clone(),
                parts.meta.clone(),
                parts.name.clone(),
                parts.slot,
                parts.slot_control.clone(),
                parts.close_focus.clone(),
                parts.delete_focus.clone(),
            )
        });
        let height = measures::editor_height(f32::from(window.viewport_size().height));
        let editor_text = |key: &str| i18n.t(key);
        let ready = editor.tag().is_some() && !editor.is_loading() && editor.load_error().is_none();

        let draft_name_raw = parts
            .as_ref()
            .map(|(_, _, _, _, _, name, _, _, _, _)| name.read(cx).text().to_owned())
            .unwrap_or_default();
        let draft_name_trimmed = draft_name_raw.trim();

        // Status strip under the header divider (`0px` when idle).
        let (status, status_is_error) = if let Some(line) = &operation_line {
            (
                Some(loading_line(
                    "tag-editor-operation",
                    EDITOR_OPERATION_SELECTOR,
                    line.resolve(i18n),
                    theme,
                )),
                false,
            )
        } else if let Some(notice) = editor.notice() {
            (
                Some(notice_line(EDITOR_NOTICE_SELECTOR, notice, i18n, theme)),
                notice.error_key().is_some(),
            )
        } else if maintenance {
            (
                Some(notice_line(
                    EDITOR_MAINTENANCE_SELECTOR,
                    &StatusMessage::Key {
                        key: "settings.tags.maintenance",
                        params: Params::new(),
                    },
                    i18n,
                    theme,
                )),
                false,
            )
        } else {
            (None, false)
        };

        // Pinned live header + single-column Basic / Advanced body.
        let (header_left, body_content): (AnyElement, AnyElement) = if let Some(error) =
            editor.load_error()
        {
            (
                modal::title(theme, editor_text("settings.tags.editor.title")).into_any_element(),
                div()
                    .px(px(measures::EDITOR_BODY_PADDING_X))
                    .py(px(measures::EDITOR_BODY_PADDING_Y))
                    .child(notice_line(EDITOR_NOTICE_SELECTOR, error, i18n, theme))
                    .into_any_element(),
            )
        } else if editor.is_loading() || editor.tag().is_none() {
            (
                modal::title(theme, editor_text("settings.tags.editor.title")).into_any_element(),
                div()
                    .px(px(measures::EDITOR_BODY_PADDING_X))
                    .py(px(measures::EDITOR_BODY_PADDING_Y))
                    .child(loading_line(
                        "tag-editor-loading",
                        EDITOR_LOADER_SELECTOR,
                        editor_text("settings.tags.editor.loading"),
                        theme,
                    ))
                    .into_any_element(),
            )
        } else {
            let tag = editor.tag().cloned().expect("a loaded editor has its tag");
            let preview_style = editor.preview_style(&categories);
            let look = TagLook {
                style: preview_style,
                icon: tag.icon_version.map(|version| (tag.id, version)),
            };
            show_icons(&self.runtime, &[look], window, cx);
            let icons = self.runtime.read(cx).tag_icon_images().clone();
            let current_icon = icon_of(&look, icons.read(cx));

            // Live pinned header: single live `TagChipSize::List` (27px) + mono usage Badge.
            let live_label = if draft_name_trimmed.is_empty() {
                tag.name.clone()
            } else {
                draft_name_trimmed.to_owned()
            };
            let target_colors = tag_chip_colors(
                preview_style,
                roles,
                (roles.bg_elevated, roles.text_primary),
                roles.bg_surface,
            );
            let picker_dragging = self.tags.parts.as_ref().is_some_and(|p| {
                p.background.read(cx).is_dragging(cx) || p.text.read(cx).is_dragging(cx)
            });
            let instant_chip = picker_dragging || motion::effective_reduce_motion(cx);
            let chip_now = cx.background_executor().now();
            let (shown_bg, shown_text, chip_animating) = match self.tags.live_chip_anim.as_mut() {
                Some(anim) if anim.tag_id == tag.id => {
                    if anim.to_bg != target_colors.background || anim.to_text != target_colors.text
                    {
                        let (cur_bg, cur_text, _) = anim.sample(chip_now, instant_chip);
                        anim.from_bg = cur_bg;
                        anim.to_bg = target_colors.background;
                        anim.from_text = cur_text;
                        anim.to_text = target_colors.text;
                        anim.started_at = chip_now;
                        anim.animating = !instant_chip;
                    }
                    let sampled = anim.sample(chip_now, instant_chip);
                    if !sampled.2 {
                        anim.animating = false;
                    }
                    sampled
                }
                _ => {
                    self.tags.live_chip_anim = Some(LiveChipColorAnim {
                        tag_id: tag.id,
                        from_bg: target_colors.background,
                        to_bg: target_colors.background,
                        from_text: target_colors.text,
                        to_text: target_colors.text,
                        started_at: chip_now,
                        animating: false,
                    });
                    (target_colors.background, target_colors.text, false)
                }
            };
            if chip_animating {
                window.request_animation_frame();
            }
            let chip_colors = media_tagger_client::controls::TagChipColors {
                background: shown_bg,
                text: shown_text,
                ..target_colors
            };
            if let Some((pending_tag, prev_version)) = self.tags.icon_paste_pending {
                if pending_tag == tag.id && tag.icon_version != prev_version {
                    self.tags.icon_paste_pending = None;
                    if !motion::effective_reduce_motion(cx) {
                        self.tags.icon_paste_pulse = Some((tag.id, chip_now));
                    }
                } else if pending_tag != tag.id {
                    self.tags.icon_paste_pending = None;
                }
            }
            let paste_pulse_alpha = match self.tags.icon_paste_pulse {
                Some((pulse_tag, started_at))
                    if pulse_tag == tag.id && !motion::effective_reduce_motion(cx) =>
                {
                    let elapsed = chip_now.saturating_duration_since(started_at);
                    let pulse_duration = Duration::from_millis(120);
                    if elapsed < pulse_duration {
                        window.request_animation_frame();
                        let raw =
                            (elapsed.as_secs_f32() / pulse_duration.as_secs_f32()).clamp(0.0, 1.0);
                        Some((1.0 - MOTION.easings.out.sample(raw)).clamp(0.0, 1.0))
                    } else {
                        self.tags.icon_paste_pulse = None;
                        None
                    }
                }
                Some(_) => {
                    self.tags.icon_paste_pulse = None;
                    None
                }
                None => None,
            };
            let live_chip = TagChip::new(
                "tag-editor-live-chip",
                live_label,
                TagChipSize::List,
                chip_colors,
                theme,
            )
            .truncate(true)
            .icon(current_icon.clone())
            .icon_selector(format!("{EDITOR_LIVE_CHIP_SELECTOR}:icon"))
            .element()
            .relative()
            .debug_selector(|| EDITOR_LIVE_CHIP_SELECTOR.to_owned())
            .when_some(paste_pulse_alpha, |chip, alpha| {
                chip.child(
                    div()
                        .debug_selector(|| EDITOR_LIVE_CHIP_PULSE_SELECTOR.to_owned())
                        .absolute()
                        .top(px(-3.0))
                        .left(px(-3.0))
                        .right(px(-3.0))
                        .bottom(px(-3.0))
                        .rounded(px(TagChipSize::List.metrics().radius + 2.0))
                        .border_2()
                        .border_color(color(roles.accent))
                        .opacity(alpha),
                )
            });

            let media = editor.media_count().unwrap_or_default();
            let formatted_media = i18n.format_count(media);
            let usage_label = i18n.t_with(
                "gallery.resultCount",
                &Params::new()
                    .with_count(media)
                    .with("formattedCount", &formatted_media),
            );
            let usage_tip_title = i18n.t_with(
                "tooltips.tagUsageCount",
                &Params::new()
                    .with_count(media)
                    .with("formattedCount", &formatted_media),
            );
            let usage_badge = div()
                .id("tag-editor-media-badge")
                .flex_none()
                .tooltip_content(
                    TooltipContent::tier2(usage_tip_title, i18n.t("tooltips.tagUsageHint")),
                    TooltipPlacement::Bottom,
                    cx,
                )
                .child(
                    Badge::new(usage_label)
                        .icon(IconName::Image)
                        .theme(theme)
                        .debug_selector(EDITOR_MEDIA_COUNT_SELECTOR),
                );
            let header_left = div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(live_chip)
                .child(usage_badge)
                .into_any_element();

            // --- TIER 1: BASIC MODE ---
            // 1. Name (32px input + Secondary sm Rename, disabled when unchanged).
            let can_rename = editor.can_rename() && !renaming_locked;
            let name_changed = !draft_name_trimmed.is_empty() && draft_name_trimmed != tag.name;
            let name_sec = div()
                .flex()
                .flex_col()
                .gap(px(measures::EDITOR_SECTION_GAP))
                .child(field_label(theme, editor_text("settings.tags.editor.name")))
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
                                    |view, _: &field_actions::Confirm, _, cx| view.rename_tag(cx),
                                ))
                                .children(parts.as_ref().map(
                                    |(_, _, _, _, _, name, _, _, _, _)| {
                                        hooks::target(Target::Field("tag-name"), name.clone())
                                    },
                                )),
                        )
                        .child(hooks::target(
                            Target::Button("settings.tags.editor.rename"),
                            Button::new(
                                EDITOR_RENAME_ID,
                                editor_text("settings.tags.editor.rename"),
                            )
                            .debug_selector(EDITOR_RENAME_ID)
                            .variant(ButtonVariant::Secondary)
                            .button_size(ButtonSize::Sm)
                            .height(measures::EDITOR_NAME_HEIGHT)
                            .disabled(!can_rename || !name_changed)
                            .tooltip_content(TooltipContent::tier2_with_shortcut(
                                i18n.t("tooltips.renameTag"),
                                i18n.t("tooltips.renameTagHint"),
                                "Enter",
                            ))
                            .tooltip_placement(TooltipPlacement::Top)
                            .on_click(cx.listener(|view, _, _, cx| view.rename_tag(cx))),
                        )),
                );

            // 2. Category (wrapping chip strip: No category + categories with colour dot).
            let cat_choice = |category: Option<i64>, label: String, dot_color: Option<u32>| {
                let name = category.map_or_else(|| "none".to_owned(), |id| id.to_string());
                let chosen = tag.category_id == category;
                hooks::target(
                    Target::Control(&format!("tag-category-{name}")),
                    Button::new(category_choice_id(category), label)
                        .debug_selector(category_choice_id(category))
                        .button_size(ButtonSize::Xs)
                        .height(measures::FILTER_PILL_HEIGHT)
                        .padding_x(measures::FILTER_PILL_PADDING_X)
                        .radius(RADII.sm)
                        .leading_dot(dot_color.map(rgba_of))
                        .variant(if chosen {
                            ButtonVariant::GhostActive
                        } else {
                            ButtonVariant::Secondary
                        })
                        .pressed(chosen)
                        .theme(theme)
                        .on_click(self.tags_click(move || TagsCommand::SetTagCategory(category))),
                )
            };
            let category_pills_scroll = categories.len() > 8;
            let category_strip = div()
                .id(EDITOR_CATEGORY_SELECTOR)
                .debug_selector(|| EDITOR_CATEGORY_SELECTOR.to_owned())
                .role(Role::Group)
                .aria_label(SharedString::from(editor_text(
                    "settings.tags.editor.category",
                )))
                .flex()
                .flex_wrap()
                .gap(px(measures::FILTER_PILL_GAP))
                .child(cat_choice(
                    None,
                    editor_text("settings.tags.editor.noCategory"),
                    None,
                ))
                .children(categories.iter().map(|category| {
                    cat_choice(
                        Some(category.id),
                        category.name.clone(),
                        category.bg_color.or(category.text_color),
                    )
                }));
            let category_strip: AnyElement = if category_pills_scroll {
                let two_rows = 2.0 * measures::FILTER_PILL_HEIGHT + measures::FILTER_PILL_GAP + 4.0;
                div()
                    .id("tag-editor-category-scroll")
                    .relative()
                    .w_full()
                    .max_h(px(two_rows))
                    .track_scroll(&self.tags.category_strip_scroll.handle)
                    .overflow_y_scroll()
                    .pr(px(6.0))
                    .child(category_strip)
                    .child(self.tags.category_strip_scroll.bar_element())
                    .into_any_element()
            } else {
                category_strip.into_any_element()
            };
            let category_sec = div()
                .flex()
                .flex_col()
                .gap(px(measures::EDITOR_SECTION_GAP))
                .child(field_label(
                    theme,
                    editor_text("settings.tags.editor.category"),
                ))
                .child(category_strip);

            // 3. Color (Quick Swatches: 2x8 PRESETS + Ghost xs Reset).
            let (cur_text_color, cur_bg_color) = editor.colors();
            let has_any_custom_color = cur_text_color.is_some() || cur_bg_color.is_some();
            let color_sec = div()
                .flex()
                .flex_col()
                .gap(px(measures::EDITOR_SECTION_GAP))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(field_label(
                            theme,
                            editor_text("settings.tags.editor.colorSlot"),
                        ))
                        .child(hooks::target(
                            Target::Control("tag-swatch-reset"),
                            Button::new(
                                EDITOR_BASIC_RESET_COLOR_ID,
                                editor_text("settings.tags.editor.resetColor"),
                            )
                            .debug_selector(EDITOR_BASIC_RESET_COLOR_ID)
                            .variant(ButtonVariant::Ghost)
                            .button_size(ButtonSize::Xs)
                            .disabled(!has_any_custom_color)
                            .theme(theme)
                            .tooltip_content(TooltipContent::tier2(
                                i18n.t("tooltips.defaultThemeColor"),
                                i18n.t("tooltips.defaultThemeColorHint"),
                            ))
                            .tooltip_placement(TooltipPlacement::Top)
                            .on_click(cx.listener(
                                |view, _, window, cx| view.reset_editor_colors(window, cx),
                            )),
                        )),
                )
                .children(
                    parts
                        .as_ref()
                        .map(|(quick_swatches, ..)| quick_swatches.clone()),
                );

            // 4. Icon (1-row 44px well: 28x28 circular preview + status + Choose + Remove + Ctrl+V).
            let has_icon = tag.icon_version.is_some();
            let icon_thumb: AnyElement = match current_icon {
                Some(icon) => div()
                    .debug_selector(|| EDITOR_ICON_PREVIEW_SELECTOR.to_owned())
                    .relative()
                    .flex_none()
                    .size(px(measures::EDITOR_ICON_THUMB_SIZE))
                    .rounded_full()
                    .overflow_hidden()
                    .child(icon_element(
                        icon,
                        measures::EDITOR_ICON_THUMB_SIZE,
                        theme,
                        Some(format!("{EDITOR_ICON_PREVIEW_SELECTOR}:icon")),
                    ))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded_full()
                            .border_1()
                            .border_color(color(roles.border_default)),
                    )
                    .into_any_element(),
                None => div()
                    .debug_selector(|| EDITOR_ICON_PREVIEW_SELECTOR.to_owned())
                    .flex_none()
                    .size(px(measures::EDITOR_ICON_THUMB_SIZE))
                    .rounded_full()
                    .border_1()
                    .border_color(color(roles.border_strong))
                    .bg(color(roles.bg_surface))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Image)
                            .size(measures::EDITOR_ICON_PLACEHOLDER_GLYPH)
                            .color(color(roles.text_muted)),
                    )
                    .into_any_element(),
            };
            let kbd_pill = div()
                .id(EDITOR_ICON_PASTE_KBD_ID)
                .debug_selector(|| EDITOR_ICON_PASTE_KBD_ID.to_owned())
                .flex_none()
                .flex()
                .items_center()
                .h(px(measures::EDITOR_KBD_HEIGHT))
                .px(px(measures::EDITOR_KBD_PADDING_X))
                .rounded(px(RADII.xs))
                .border_1()
                .border_color(color(roles.border_default))
                .bg(color(roles.bg_elevated))
                .font_family(fonts::MONO)
                .text_size(px(TYPOGRAPHY.mono_sm.size))
                .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
                .font_weight(weight(TYPOGRAPHY.weight_medium))
                .text_color(color(roles.text_secondary))
                .tooltip_content(
                    TooltipContent::tier2_with_shortcut(
                        i18n.t("tooltips.pasteIcon"),
                        i18n.t("tooltips.pasteIconHint"),
                        "Ctrl V",
                    ),
                    TooltipPlacement::Top,
                    cx,
                )
                .child("Ctrl+V");
            let icon_sec = div()
                .flex()
                .flex_col()
                .gap(px(measures::EDITOR_SECTION_GAP))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(field_label(theme, editor_text("settings.tags.editor.icon")))
                        .child(kbd_pill),
                )
                .child(
                    div()
                        .min_h(px(measures::EDITOR_ICON_WELL_HEIGHT))
                        .px(px(measures::EDITOR_ICON_WELL_PADDING_X))
                        .py(px(measures::EDITOR_ICON_WELL_PADDING_Y))
                        .rounded(px(RADII.md))
                        .border_1()
                        .border_color(color(roles.border_subtle))
                        .bg(color(roles.bg_sidebar))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(icon_thumb)
                                .child(
                                    text_step(TYPOGRAPHY.body_sm)
                                        .truncate()
                                        .text_color(muted)
                                        .child(editor_text(if has_icon {
                                            "settings.tags.editor.iconActive"
                                        } else {
                                            "settings.tags.editor.iconEmpty"
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(measures::CONTROLS_GAP))
                                .child(hooks::target(
                                    Target::Button("settings.tags.editor.chooseIcon"),
                                    Button::new(
                                        EDITOR_ICON_CHOOSE_ID,
                                        editor_text("settings.tags.editor.chooseIcon"),
                                    )
                                    .debug_selector(EDITOR_ICON_CHOOSE_ID)
                                    .variant(ButtonVariant::Secondary)
                                    .button_size(ButtonSize::Xs)
                                    .disabled(dialog_pending)
                                    .theme(theme)
                                    .tooltip_content(TooltipContent::tier2(
                                        i18n.t("tooltips.pickIconImage"),
                                        i18n.t("tooltips.pickIconImageHint"),
                                    ))
                                    .tooltip_placement(TooltipPlacement::Top)
                                    .on_click(self.tags_click(|| TagsCommand::ChooseIcon)),
                                ))
                                .child(hooks::target(
                                    Target::Button("settings.tags.editor.removeIcon"),
                                    Button::new(
                                        EDITOR_ICON_REMOVE_ID,
                                        editor_text("settings.tags.editor.removeIcon"),
                                    )
                                    .debug_selector(EDITOR_ICON_REMOVE_ID)
                                    .variant(ButtonVariant::DangerSubtle)
                                    .button_size(ButtonSize::Xs)
                                    .disabled(!has_icon)
                                    .theme(theme)
                                    .tooltip_content(TooltipContent::tier1(i18n.t(if has_icon {
                                        "tooltips.removeIcon"
                                    } else {
                                        "tooltips.noCustomIcon"
                                    })))
                                    .tooltip_placement(TooltipPlacement::Top)
                                    .on_click(self.tags_click(|| TagsCommand::ClearIcon)),
                                )),
                        ),
                );

            // --- TIER 2: ADVANCED DISCLOSURE ---
            let meta_count = editor.meta_tags().len();
            let (adv_summary, adv_active) =
                advanced_summary(&editor, meta_count, members_total, i18n);

            let advanced_section = parts.as_ref().map(
                |(_, advanced_state, text_picker, bg_picker, meta, _, slot, slot_control, ..)| {
                    let (shown_picker, picker_selector) = match slot {
                        ColorSlot::Text => (text_picker, EDITOR_TEXT_COLOR_SELECTOR),
                        ColorSlot::Background => (bg_picker, EDITOR_BACKGROUND_COLOR_SELECTOR),
                    };
                    let is_default = shown_picker.read(cx).is_default();

                    // 2A. Precision RGBA Studio
                    let rgba_sec = div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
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
                                    .variant(ButtonVariant::Secondary)
                                    .button_size(ButtonSize::Xs)
                                    .pressed(is_default)
                                    .theme(theme)
                                    .on_click(cx.listener(
                                        |view, _, window, cx| {
                                            view.choose_editor_default(window, cx)
                                        },
                                    )),
                                )),
                        )
                        .child(
                            div()
                                .debug_selector(move || picker_selector.to_owned())
                                .child(shown_picker.clone()),
                        );

                    // 2B. Meta-tags
                    let meta_state = if meta_count == 0 {
                        editor_text("settings.tags.editor.metaTagsEmpty")
                    } else {
                        i18n.format_count(meta_count as i64)
                    };
                    let meta_sec = div()
                        .flex()
                        .flex_col()
                        .gap(px(measures::EDITOR_SECTION_GAP))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    field_label(
                                        theme,
                                        editor_text("settings.tags.editor.metaTags"),
                                    )
                                    .id("tag-editor-meta-label")
                                    .tooltip_content(
                                        TooltipContent::tier2(
                                            editor_text("settings.tags.editor.metaTags"),
                                            i18n.t("tooltips.metaTagsHint"),
                                        ),
                                        TooltipPlacement::Top,
                                        cx,
                                    ),
                                )
                                .child(
                                    text_step(TYPOGRAPHY.mono_sm)
                                        .font_family(fonts::MONO)
                                        .text_color(color(roles.text_muted))
                                        .child(meta_state),
                                ),
                        )
                        .child(
                            div()
                                .debug_selector(|| EDITOR_META_TAGS_SELECTOR.to_owned())
                                .child(meta.clone()),
                        );

                    // 2C. Belongs here (reverse membership)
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
                                (roles.bg_elevated, roles.text_primary),
                                roles.bg_sidebar,
                            );
                            let element_id = member_id(&member.name);
                            let selector = element_id.clone();
                            let ring = FocusRing::base(tokens);
                            let focused = focus_visible::ring_shows(&focus, window, cx);
                            TagChip::new(
                                ("tag-editor-member", id as usize),
                                member.name.clone(),
                                TagChipSize::Editor,
                                colors,
                                theme,
                            )
                            .icon(icon_of(&member_look, icons.read(cx)))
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
                                chip.child(focus_ring(ring, RADII.xs, RingBorder::NONE))
                            })
                            .into_any_element()
                        })
                        .collect();
                    let members_block = if member_chips.is_empty() {
                        text_step(TYPOGRAPHY.body_sm)
                            .text_color(color(roles.text_muted))
                            .text_right()
                            .child(editor_text("settings.tags.editor.membersEmpty"))
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .justify_end()
                                    .gap(px(5.0))
                                    .children(member_chips),
                            )
                            .when(members_hidden > 0, |block| {
                                block.child(
                                    text_step(TYPOGRAPHY.body_sm)
                                        .text_color(muted)
                                        .debug_selector(|| EDITOR_MEMBERS_MORE_SELECTOR.to_owned())
                                        .child(i18n.t_with(
                                            "settings.tags.editor.membersMore",
                                            &Params::new().with("count", members_hidden),
                                        )),
                                )
                            })
                            .into_any_element()
                    };
                    let belongs_sec = div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .px(px(measures::EDITOR_BELONGS_PADDING_X))
                        .py(px(measures::EDITOR_BELONGS_PADDING_Y))
                        .rounded(px(measures::EDITOR_BELONGS_RADIUS))
                        .border_1()
                        .border_color(color(roles.border_subtle))
                        .bg(color(roles.bg_sidebar))
                        .child(
                            field_label(theme, editor_text("settings.tags.editor.members"))
                                .id(EDITOR_MEMBERS_LABEL_ID)
                                .flex_none()
                                .tooltip_content(
                                    TooltipContent::tier2(
                                        editor_text("settings.tags.editor.members"),
                                        i18n.t("tooltips.belongsHereHint"),
                                    ),
                                    TooltipPlacement::Top,
                                    cx,
                                ),
                        )
                        .child(
                            div()
                                .debug_selector(|| EDITOR_MEMBERS_SELECTOR.to_owned())
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .justify_end()
                                .child(members_block),
                        );

                    let adv_body = div()
                        .pt(px(measures::EDITOR_ADV_TOP_PADDING))
                        .flex()
                        .flex_col()
                        .gap(px(measures::EDITOR_GAP))
                        .child(rgba_sec)
                        .child(div().w_full().h(px(1.0)).bg(color(roles.border_subtle)))
                        .child(meta_sec)
                        .child(belongs_sec);

                    Disclosure::new(
                        "tag-editor-advanced-disclosure",
                        advanced_state,
                        editor_text("settings.tags.editor.advanced"),
                    )
                    .summary(adv_summary, adv_active)
                    .summary_selector(EDITOR_ADVANCED_SUMMARY_SELECTOR)
                    .trigger_selector(EDITOR_ADVANCED_TRIGGER_ID)
                    .trigger_target("tag-editor-advanced")
                    .panel_selector(EDITOR_ADVANCED_PANEL_SELECTOR)
                    .tooltip_content(TooltipContent::tier2(
                        i18n.t("tooltips.advancedOptions"),
                        i18n.t("tooltips.advancedOptionsHint"),
                    ))
                    .tooltip_placement(TooltipPlacement::Top)
                    .theme(theme)
                    .child(adv_body)
                },
            );

            let body_content = div()
                .px(px(measures::EDITOR_BODY_PADDING_X))
                .py(px(measures::EDITOR_BODY_PADDING_Y))
                .flex()
                .flex_col()
                .gap(px(measures::EDITOR_GAP))
                .child(name_sec)
                .child(category_sec)
                .child(color_sec)
                .child(icon_sec)
                .children(advanced_section)
                .into_any_element();

            (header_left, body_content)
        };

        // Focus name field once loaded, unless user already moved focus elsewhere.
        if open && ready {
            if let Some(parts) = self.tags.parts.as_mut().filter(|parts| parts.focus_name) {
                parts.focus_name = false;
                cx.defer_in(window, |view, window, cx| {
                    view.focus_editor_name(window, cx)
                });
            }
        }

        let close_btn = modal::close_button(EDITOR_CLOSE_X_ID, theme, i18n.t("common.close"))
            .tooltip_content(TooltipContent::with_shortcut(i18n.t("common.close"), "Esc"))
            .tooltip_placement(TooltipPlacement::Bottom)
            .on_click(self.tags_click(|| TagsCommand::CloseEditor));
        let close_btn = match &parts {
            Some((_, _, _, _, _, _, _, _, close_focus, _)) => close_btn.track_focus(close_focus),
            None => close_btn,
        };

        // Transient save indicator sits inline in the fixed-height header so quick swatch
        // and category clicks never grow or shift the vertically centered modal.
        let saving_inline = (writing && ready && status.is_none()).then(|| {
            div().flex_none().whitespace_nowrap().child(loading_line(
                "tag-editor-saving",
                EDITOR_LOADER_SELECTOR,
                editor_text("settings.tags.editor.saving"),
                theme,
            ))
        });

        let header = div()
            .flex_none()
            .px(px(measures::EDITOR_HEADER_PADDING_X))
            .py(px(measures::EDITOR_HEADER_PADDING_Y))
            .border_b_1()
            .border_color(color(roles.border_subtle))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(header_left)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .children(saving_inline)
                    .child(hooks::target(Target::Button("common.close"), close_btn)),
            );

        let delete_bounds = self.tags.delete_button_bounds.clone();
        let mut delete_btn = Button::new(
            EDITOR_DELETE_ID,
            editor_text("settings.tags.editor.deleteTag"),
        )
        .debug_selector(EDITOR_DELETE_ID)
        .variant(ButtonVariant::DangerSubtle)
        .button_size(ButtonSize::Sm)
        .leading_icon(IconName::Trash, measures::EDITOR_BUTTON_ICON)
        .disabled(!editor.can_delete() || renaming_locked)
        .theme(theme)
        .tooltip_content(TooltipContent::tier2(
            editor_text("settings.tags.editor.deleteTag"),
            i18n.t("tooltips.deleteTagHint"),
        ))
        .tooltip_placement(TooltipPlacement::Top)
        .on_click(self.tags_click(|| TagsCommand::RequestDeleteTag));
        if let Some((_, _, _, _, _, _, _, _, _, delete_focus)) = &parts {
            delete_btn = delete_btn.track_focus(delete_focus);
        }
        let delete_trigger = div()
            .relative()
            .flex_none()
            .child(hooks::target(
                Target::Button("settings.tags.editor.deleteTag"),
                delete_btn,
            ))
            .child(
                canvas(
                    move |laid, _, _| delete_bounds.set(Some(laid)),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );

        let footer = modal::footer_band(theme)
            .flex_none()
            .justify_between()
            .child(delete_trigger)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(layout::confirm::BUTTONS_GAP))
                    .child(hooks::target(
                        Target::Control("tag-editor-close"),
                        Button::new(EDITOR_CLOSE_ID, i18n.t("common.close"))
                            .debug_selector(EDITOR_CLOSE_ID)
                            .variant(ButtonVariant::Secondary)
                            .button_size(ButtonSize::Sm)
                            .theme(theme)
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
                        .button_size(ButtonSize::Sm)
                        .disabled(!ready)
                        .theme(theme)
                        .tooltip_content(TooltipContent::tier2(
                            editor_text("settings.tags.editor.showInGallery"),
                            i18n.t("tooltips.showInGalleryHint"),
                        ))
                        .tooltip_placement(TooltipPlacement::Top)
                        .on_click(self.tags_click(|| TagsCommand::ShowInGallery)),
                    )),
            );

        let scroll = &self.tags.body_scroll;
        let scroller = div()
            .id(EDITOR_BODY_ID)
            .debug_selector(|| EDITOR_BODY_ID.to_owned())
            .w_full()
            .flex_auto()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll.handle)
            .flex()
            .flex_col()
            .child(body_content)
            .child(scroll.bar_element());

        Modal::new("tag-editor-dialog", &self.tags.modal)
            .label(i18n.t("settings.tags.editor.title"))
            .key_context(EDITOR_KEY_CONTEXT)
            .on_action(cx.listener(|view, _: &PasteIcon, _, cx| {
                let source = icon_source(cx.read_from_clipboard().as_ref());
                if source != IconSource::Empty {
                    let current = view
                        .runtime
                        .read(cx)
                        .model()
                        .tags_page()
                        .editor()
                        .and_then(|ed| ed.tag().map(|t| (t.id, t.icon_version)));
                    view.tags.icon_paste_pending = current;
                }
                view.tags_command(TagsCommand::PasteIcon(source), cx);
            }))
            // Capture-phase paste: an image-only clipboard pastes as the tag icon even
            // when a text field is focused; text stays the field's.
            .capture_action(cx.listener(|view, _: &field_actions::Paste, _, cx| {
                let item = cx.read_from_clipboard();
                let Some(item) = item.filter(|item| item.text().is_none()) else {
                    return;
                };
                let source = icon_source(Some(&item));
                if source != IconSource::Empty {
                    cx.stop_propagation();
                    let current = view
                        .runtime
                        .read(cx)
                        .model()
                        .tags_page()
                        .editor()
                        .and_then(|ed| ed.tag().map(|t| (t.id, t.icon_version)));
                    view.tags.icon_paste_pending = current;
                    view.tags_command(TagsCommand::PasteIcon(source), cx);
                }
            }))
            .size(ModalSize::Small)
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
                        div()
                            .flex_none()
                            .px(px(measures::EDITOR_STATUS_PADDING_X))
                            .py(px(measures::EDITOR_STATUS_PADDING_Y))
                            .border_b_1()
                            .border_color(color(roles.border_subtle))
                            .bg(color(if status_is_error {
                                roles.danger_subtle
                            } else {
                                roles.bg_sidebar
                            }))
                            .child(status)
                    }))
                    .child(scroller)
                    .child(footer),
            )
            .into_any_element()
    }
}
