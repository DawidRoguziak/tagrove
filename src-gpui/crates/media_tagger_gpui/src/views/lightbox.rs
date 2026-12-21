//! The lightbox (`LightboxModal.tsx` and its parts): the selected asset over the
//! gallery, with the media stage, the action rail and the side panel.
//!
//! The view lives as long as the shell and draws nothing while no asset is selected.
//! What is selected, and every edit, is the runtime's lightbox model
//! ([`Lightbox`](media_tagger_client::lightbox::Lightbox)); this view only draws and
//! forwards. What an opening of the lightbox decides besides that (the side panel,
//! the fading controls, the delete confirmation, zoom and pan, Escape, the focus) is
//! a [`Session`] of the client crate, made when the lightbox opens and dropped when
//! it has faded out, as the Solid presence owner is. While it fades out the view
//! keeps drawing the last [`Shown`] values and takes no input.
//!
//! - `stage.rs`: the media column: the stage with the picture, the frame of an
//!   animated picture (epic E20) or the video, what floats over it, and the action
//!   rail.
//! - `video.rs`: the video (epic E21): its frame or poster, the control bar, the
//!   speed menu, the notice of a failed control and the error state with Retry.
//! - `sidebar.rs`: the side panel: header, media group, tags, Information and the
//!   inline delete confirmation.
//!
//! The picture is read and decoded off the UI thread by [`Originals`]. The dialog is
//! a modal layer of the layer stack through a [`ModalState`] with the lightbox's
//! motion; it draws itself, since its layout is not a dialog surface's.

mod sidebar;
mod stage;
mod video;

pub(crate) use stage::texture_bounds;

pub use video::{
    rate_option_selector, VIDEO_CONTROLS_SELECTOR, VIDEO_CONTROL_ERROR_CLOSE_ID,
    VIDEO_CONTROL_ERROR_SELECTOR, VIDEO_FRAME_SELECTOR, VIDEO_FULLSCREEN_ID, VIDEO_MUTE_ID,
    VIDEO_PLAYER_SELECTOR, VIDEO_PLAY_ID, VIDEO_RATE_ID, VIDEO_RATE_MENU_SELECTOR,
    VIDEO_RATE_SCRIM_SELECTOR, VIDEO_RETRY_ID, VIDEO_SEEK_SELECTOR, VIDEO_TIME_SELECTOR,
    VIDEO_VOLUME_SELECTOR,
};

use std::{
    cell::Cell,
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    actions, anchored, canvas, deferred, div, prelude::*, px, relative, AnyElement, App, Bounds,
    ClickEvent, ClipboardItem, Context, CursorStyle, DispatchPhase, Entity, FocusHandle, Focusable,
    KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Role, SharedString, Subscription, Task, WeakFocusHandle, Window,
};
use media_tagger_client::{
    gallery::{layout::thumbnail_key, TileRequest},
    i18n::{I18n, Language, Params},
    lightbox::{
        category_filter_query, is_narrow, layout, AddTag, DeleteNotice, Dismissal, FocusTarget,
        ImageRect, KeyOutcome, LightboxCommand, LightboxEvent, LoadState, MediaSource,
        NavigationStatus, Session, Shown, StageContent, StageCursor, StageKind, TagField,
        ViewerKey, Viewport, WindowFullscreen, DRAWER_ENTER, SIDEBAR_EXIT,
    },
    overlay::{LayerId, ModalMotion, ModalPresence, ModalSize},
    probe::Busy,
    runtime::RuntimeInput,
    scenario::ScenarioLightbox,
    shell::PRODUCT_NAME,
    shortcuts::{types_a_character, KeyContext, ShortcutCommand, SHORTCUTS},
    tagging::{SuggestionPlacement, TagEditorVariant},
    text::FieldChrome,
    theme::{Theme, MOTION},
};

use super::tag_editor::{RemoveLabel, TagEditor, TagEditorEvent, TagEditorProps};
use crate::{
    animations::{Animations, Owner},
    control::hooks,
    media::{animation::Fit, Originals},
    runtime::Runtime,
    thumbs::Thumbnails,
    ui::{
        button::Button,
        disclosure::{DisclosureEvent, DisclosureState},
        layers::{self, LayerOptions},
        modal::{self, Modal, ModalEvent, ModalState},
        motion,
        scrollbar::ScrollArea,
        text_input::{outside_text_input, TextInput, TextInputEvent},
        theme::{self, color, fading_shadows},
    },
    video::VideoPlayback,
};

actions!(
    lightbox,
    [
        /// Arrow left: the previous asset of the result.
        Previous,
        /// Arrow right: the next asset of the result.
        Next,
        /// F: fullscreen on and off.
        ToggleFullscreen,
        /// 0: the whole picture again.
        ResetZoom,
        /// Plus or the equals sign: one zoom step in.
        ZoomIn,
        /// Minus: one zoom step out.
        ZoomOut,
        /// Arrow left on the video's picture or its buttons: five seconds back.
        VideoSeekBackward,
        /// Arrow right on the video's picture or its buttons: five seconds on.
        VideoSeekForward,
    ]
);

/// Debug selectors and element ids (the `data-testid`s and ids of the Solid lightbox).
pub const BACKDROP_SELECTOR: &str = "lightbox-backdrop";
pub const DIALOG_SELECTOR: &str = "lightbox-dialog";
pub const MEDIA_COLUMN_SELECTOR: &str = "lightbox-media-column";
pub const STAGE_SELECTOR: &str = "lightbox-media-stage";
pub const IMAGE_SELECTOR: &str = "lightbox-image";
pub const PENDING_PREVIEW_SELECTOR: &str = "lightbox-pending-preview";
pub const VIDEO_POSTER_SELECTOR: &str = "lightbox-video-poster";
pub const DETAILS_LOADING_SELECTOR: &str = "lightbox-details-loading";
pub const DETAILS_ERROR_SELECTOR: &str = "lightbox-details-error";
pub const MEDIA_ERROR_SELECTOR: &str = "lightbox-media-error";
pub const MEDIA_LOADING_SELECTOR: &str = "lightbox-media-loading";
pub const DETAILS_NOTICE_SELECTOR: &str = "lightbox-details-notice";
pub const RETRY_DETAILS_ID: &str = "lightbox-retry-details";
pub const NAVIGATION_SELECTOR: &str = "lightbox-navigation-status";
pub const NAVIGATION_RETRY_ID: &str = "lightbox-navigation-retry";
pub const FAVORITE_FAILED_SELECTOR: &str = "lightbox-favorite-failed";
pub const GROUP_FAILED_SELECTOR: &str = "lightbox-group-failed";
pub const TRIGGER_ID: &str = "lightbox-sidebar-trigger-button";
pub const FLOATING_CLOSE_ID: &str = "lightbox-floating-close";
pub const RAIL_SELECTOR: &str = "lightbox-action-rail";
pub const SUMMARY_SELECTOR: &str = "lightbox-media-summary";
pub const PREV_ID: &str = "lightbox-prev";
pub const NEXT_ID: &str = "lightbox-next";
pub const ZOOM_BADGE_SELECTOR: &str = "lightbox-zoom-badge";
pub const FAVORITE_ID: &str = "lightbox-favorite";
pub const RESET_ZOOM_ID: &str = "lightbox-reset-zoom";
pub const FULLSCREEN_ID: &str = "lightbox-fullscreen";
pub const DELETE_ID: &str = "lightbox-delete-button";
pub const SIDEBAR_SELECTOR: &str = "lightbox-sidebar";
/// The file name in the side panel's header; its tooltip is the whole name.
pub const FILE_NAME_SELECTOR: &str = "lightbox-file-name";
pub const SIDEBAR_SCRIM_SELECTOR: &str = "lightbox-sidebar-scrim";
pub const SIDEBAR_CLOSE_ID: &str = "lightbox-sidebar-close-button";
pub const CLOSE_ID: &str = "lightbox-close";
pub const SIDEBAR_UPPER_SELECTOR: &str = "lightbox-sidebar-upper";
pub const GROUP_PANEL_SELECTOR: &str = "lightbox-media-group-panel";
pub const GROUP_TOGGLE_ID: &str = "lightbox-media-group-toggle";
pub const GROUP_PANEL_BODY_SELECTOR: &str = "lightbox-media-group-body";
pub const GROUP_KEY_SELECTOR: &str = "lightbox-media-group-key-input";
pub const GROUP_ORDER_SELECTOR: &str = "lightbox-media-group-order-input";
pub const COPY_GROUP_ID: &str = "lightbox-copy-media-group";
pub const GENERATE_GROUP_ID: &str = "lightbox-generate-media-group";
pub const APPLY_GROUP_ID: &str = "lightbox-apply-media-group";
pub const TAG_PANEL_SELECTOR: &str = "lightbox-tag-panel";
pub const TAG_COUNT_SELECTOR: &str = "lightbox-tag-count";
pub const TOGGLE_ALL_CATEGORIES_ID: &str = "lightbox-toggle-all-categories";
pub const CATEGORY_FILTER_SELECTOR: &str = "lightbox-category-filter";
pub const CATEGORY_FILTER_EMPTY_SELECTOR: &str = "lightbox-category-filter-empty";
pub const TAG_INVALID_SELECTOR: &str = "lightbox-tag-invalid";
/// The field of a category with its heading: `lightbox-tag-field:<id>` (plan "tags v2").
pub const TAG_FIELD_SELECTOR: &str = "lightbox-tag-field";
/// The heading of a category's field: `lightbox-tag-field-heading:<id>`.
pub const TAG_FIELD_HEADING_SELECTOR: &str = "lightbox-tag-field-heading";
/// The notice of a category's field that refused a tag of another field:
/// `lightbox-tag-elsewhere:<id>` (an invalid name there: `lightbox-tag-invalid:<id>`).
pub const TAG_ELSEWHERE_SELECTOR: &str = "lightbox-tag-elsewhere";
pub const TAG_DETAILS_LOADING_SELECTOR: &str = "lightbox-tag-details-loading";
pub const TAG_DETAILS_FAILED_SELECTOR: &str = "lightbox-tag-details-failed";
pub const RETRY_TAG_DETAILS_ID: &str = "lightbox-retry-tag-details";
pub const TAG_SAVING_SELECTOR: &str = "lightbox-tag-saving";
pub const TAG_FAILED_SELECTOR: &str = "lightbox-tag-failed";
pub const RETRY_TAGS_ID: &str = "lightbox-retry-tags";
pub const INFO_TOGGLE_ID: &str = "lightbox-info-toggle";
pub const INFO_PANEL_SELECTOR: &str = "lightbox-info-panel";
/// The Information section pinned at the foot of the side panel.
pub const INFO_SECTION_SELECTOR: &str = "lightbox-info-section";
pub const COPY_PATH_ID: &str = "lightbox-copy-path";
pub const CONFIRM_SELECTOR: &str = "lightbox-delete-confirm-dialog";
pub const CONFIRM_SCRIM_SELECTOR: &str = "lightbox-delete-confirm-scrim";
pub const CONFIRM_INPUT_SELECTOR: &str = "lightbox-delete-confirm-input";
pub const CONFIRM_ERROR_SELECTOR: &str = "lightbox-delete-confirm-error";
pub const CONFIRM_CANCEL_ID: &str = "lightbox-delete-cancel";
pub const CONFIRM_SUBMIT_ID: &str = "lightbox-delete-confirm";
/// The dialog of an accepted deletion's notice, its title, its text and its button.
pub const NOTICE_SELECTOR: &str = "lightbox-delete-notice";
pub const NOTICE_TITLE_SELECTOR: &str = "lightbox-delete-notice-title";
pub const NOTICE_TEXT_SELECTOR: &str = "lightbox-delete-notice-text";
pub const NOTICE_OK_ID: &str = "lightbox-delete-notice-ok";

/// The key context of the open dialog: a modal's and the lightbox's.
pub fn key_context() -> String {
    format!("{} {}", modal::KEY_CONTEXT, KeyContext::Lightbox.name())
}

/// The lightbox's entries of the shortcut registry as GPUI bindings. A key that types
/// a character is bound outside a text field only.
pub fn key_bindings() -> Vec<KeyBinding> {
    SHORTCUTS
        .iter()
        .filter(|shortcut| {
            matches!(
                shortcut.context,
                KeyContext::Lightbox | KeyContext::VideoPlayer | KeyContext::VideoControl
            )
        })
        .filter_map(|shortcut| {
            let name = shortcut.context.name();
            let context = if types_a_character(shortcut.keystroke) {
                outside_text_input(name)
            } else {
                name.to_owned()
            };
            let context = Some(context.as_str());
            let keystroke = shortcut.keystroke;
            Some(match shortcut.command {
                ShortcutCommand::LightboxPrevious => KeyBinding::new(keystroke, Previous, context),
                ShortcutCommand::LightboxNext => KeyBinding::new(keystroke, Next, context),
                ShortcutCommand::LightboxToggleFullscreen => {
                    KeyBinding::new(keystroke, ToggleFullscreen, context)
                }
                ShortcutCommand::LightboxResetZoom => {
                    KeyBinding::new(keystroke, ResetZoom, context)
                }
                ShortcutCommand::LightboxZoomIn => KeyBinding::new(keystroke, ZoomIn, context),
                ShortcutCommand::LightboxZoomOut => KeyBinding::new(keystroke, ZoomOut, context),
                ShortcutCommand::VideoSeekBackward => {
                    KeyBinding::new(keystroke, VideoSeekBackward, context)
                }
                ShortcutCommand::VideoSeekForward => {
                    KeyBinding::new(keystroke, VideoSeekForward, context)
                }
                _ => return None,
            })
        })
        .collect()
}

/// Binds the lightbox's keys. Part of `views::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

/// What the tag editor was last given: its props are rebuilt only when one of these
/// changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct EditorStamp {
    tags: Vec<String>,
    disabled: bool,
    language: Option<Language>,
    /// The category's name, for a category's field.
    name: Option<String>,
}

/// The tag field of one category in the side panel (plan "tags v2"), below the
/// general one, in the categories' `position` order.
struct CategoryField {
    id: i64,
    editor: Entity<TagEditor>,
    stamp: EditorStamp,
    /// The draft the editor's field was last known to show.
    seen_draft: String,
    _subscription: Subscription,
}

/// Everything one frame draws, read once.
struct Frame {
    theme: Theme,
    i18n: I18n<'static>,
    shown: Shown,
    kind: StageKind,
    active: bool,
    fullscreen: bool,
    /// A video is shown in fullscreen: no padding, header, rail or side panel.
    video_fullscreen: bool,
    narrow: bool,
    sidebar_open: bool,
    sidebar_occupied: bool,
    sidebar_shift: f32,
    sidebar_opacity: f32,
    media_inert: bool,
    rail_opacity: f32,
    rail_visible: bool,
    controls_opacity: f32,
    /// The floating buttons are within the pointer's reach (`pointer-events`).
    controls_visible: bool,
    zoom: f64,
    is_zoomed: bool,
    confirm_open: bool,
    confirm_present: bool,
    confirm_opacity: f32,
    confirm_offset_y: f32,
    deleting: bool,
    can_confirm: bool,
    confirm_error: Option<String>,
    tag_invalid: bool,
    copy_confirmed: bool,
    can_copy: bool,
    copy_title: String,
    path_copy_confirmed: bool,
    can_copy_path: bool,
    content: StageContent,
    image_rect: Option<ImageRect>,
    stage_cursor: StageCursor,
    picture_cursor: StageCursor,
    /// The pointer of the whole window while the stage holds it (a drag).
    window_cursor: Option<StageCursor>,
    viewport_width: f32,
    viewport_height: f32,
    /// Where the window's own box starts and how round its corners are: the
    /// lightbox covers the window inside its shadow margin (ADR 0070).
    window_origin: gpui::Point<Pixels>,
    window_radius: f32,
    shell_width: f32,
    /// The radius inside the dialog's 1 px border: what lies against its edge rounds
    /// its corners by this much (0 in fullscreen).
    corner_radius: f32,
}

pub struct LightboxView {
    runtime: Entity<Runtime>,
    thumbnails: Entity<Thumbnails>,
    originals: Entity<Originals>,
    /// The animations of the window: the stage plays an animated picture in them
    /// and the grid under the lightbox pauses its tiles' (epic E20).
    animations: Entity<Animations>,
    modal: Entity<ModalState>,
    session: Option<Session>,
    shown: Option<Shown>,
    /// What was asked of the window's fullscreen. It outlives the session: the
    /// window may answer after the lightbox closed.
    window_fullscreen: WindowFullscreen,
    /// Looks at the window again while it owes an answer
    /// (`WindowFullscreen::look_again`).
    window_watch: Option<Task<()>>,
    /// Whether the window was fullscreen when the view last looked.
    window_was_fullscreen: bool,
    /// Asks the window for the other fullscreen state (`Window::toggle_fullscreen`).
    toggle_window: Rc<dyn Fn(&mut Window)>,
    /// The general "Tags" field: the tags without a category.
    editor: Entity<TagEditor>,
    editor_stamp: EditorStamp,
    /// The tag draft the editor's field was last known to show.
    seen_draft: String,
    /// The fields of the categories, in `position` order.
    category_fields: Vec<CategoryField>,
    group_key: Entity<TextInput>,
    group_order: Entity<TextInput>,
    category_filter: Entity<TextInput>,
    confirm_input: Entity<TextInput>,
    group_disclosure: Entity<DisclosureState>,
    info_disclosure: Entity<DisclosureState>,
    /// Tracks which asset the sidebar disclosures and category filter were last reset for.
    last_disclosure_asset: Option<i64>,
    /// Collapsible tagging bucket disclosures in the inspector sidebar (`Disclosure`).
    bucket_disclosures: HashMap<TagField, (Entity<DisclosureState>, Subscription)>,
    /// Buckets temporarily expanded by a matching quick-filter query (re-collapsed once
    /// the filter no longer matches or is cleared).
    filter_expanded_buckets: HashSet<TagField>,
    /// Save-failure floating toast stack (`140ms`/`100ms`, `+8px -> 0`).
    save_alerts_presence: ModalPresence,
    save_alerts_timer: Option<Task<()>>,
    save_alerts_snapshot: (bool, bool),
    /// Navigation notice floating toast (`140ms`/`100ms`, `+8px -> 0`).
    nav_notice_presence: ModalPresence,
    nav_notice_timer: Option<Task<()>>,
    nav_notice_snapshot: Option<(&'static str, bool)>,
    sidebar_close_focus: FocusHandle,
    trigger_focus: FocusHandle,
    delete_focus: FocusHandle,
    /// The side panel as a whole: what it contains has the focus or not. No tab stop.
    sidebar_focus: FocusHandle,
    /// Container focus handle for the anchored Delete Confirmation popover.
    confirm_popover_focus: FocusHandle,
    /// Layer registered in `ui::layers` while the Delete Confirmation popover is open.
    confirm_layer: Option<LayerId>,
    /// Popover open/close animation (`130ms`/`90ms`, `+4px -> 0`, `Busy::UiTransition`).
    confirm_presence: ModalPresence,
    confirm_timer: Option<Task<()>>,
    /// Tracks sidebar open transitions so structural changes register `Busy::UiTransition`.
    sidebar_was_open: bool,
    /// When the inspector collapsed to reveal the floating `[←]`/`[×]` pills (`110ms`
    /// fade-in, `0ms` under reduced motion).
    pills_fade_started: Option<Duration>,
    /// Where the Action Rail's delete button (`🗑`) was laid out for anchoring the popover.
    delete_button_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the Action Rail card was laid out so the popover clears Row 1 in compact mode.
    rail_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The scroll state of the side panel's middle workspace.
    sidebar_scroll: ScrollArea,
    /// When the view was made, on the executor's clock: the origin of every `now`.
    started: Instant,
    /// Draws again at the session's next deadline.
    timer: Option<Task<()>>,
    timer_at: Option<Duration>,
    /// The last pointer press found the floating buttons over the media faded.
    pressed_faded: bool,
    /// The last pointer press found the Action Rail faded.
    pressed_faded_rail: bool,
    /// Where the stage was last laid out in the window.
    stage_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The cursor the frame last drawn asked the whole window for, if it asked.
    window_cursor: Rc<Cell<Option<CursorStyle>>>,
    /// The steps of a comparison scenario that are still to be made.
    script: Option<ScenarioLightbox>,
    /// A comparison scenario opened this lightbox: its controls never fade and
    /// nothing takes the focus, as a capture of the Tauri window shows it.
    scripted: bool,
    /// The dialog that tells what an accepted deletion has to tell (`window.alert`
    /// in the Solid lightbox). It is the view's, not the session's: the lightbox
    /// closes with the deletion that the notice is about.
    notice_modal: Entity<ModalState>,
    /// The notices that wait to be read, the one the dialog shows first. The last
    /// one stays while its dialog fades out.
    notices: VecDeque<DeleteNotice>,
    notice_ok_focus: FocusHandle,
    /// What had the focus when the lightbox opened: where the focus goes when the
    /// lightbox closes, and so where it goes after a notice that was open by then.
    opener: Option<WeakFocusHandle>,
    language: Language,
    /// The video of the stage and what its controls keep.
    video: video::VideoParts,
    _subscriptions: Vec<Subscription>,
}

impl LightboxView {
    pub fn new(runtime: Entity<Runtime>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (i18n, language, thumbnails, animations, backend, executor) = {
            let runtime = runtime.read(cx);
            (
                runtime.i18n(),
                runtime.model().language(),
                runtime.thumbnails().clone(),
                runtime.animations().clone(),
                runtime.backend().clone(),
                runtime.executor().clone(),
            )
        };
        let player = crate::video::installed(cx);
        let playback = cx.new(|cx| VideoPlayback::new(backend, executor, player, cx));
        let originals = cx.new(|_| Originals::new());
        let modal = cx.new(|cx| ModalState::with_motion(ModalMotion::LIGHTBOX, cx));
        let editor = cx.new(|cx| {
            TagEditor::new(
                runtime.clone(),
                TagEditorProps {
                    variant: TagEditorVariant::Lightbox,
                    placement: SuggestionPlacement::default(),
                    disabled: true,
                    scope: Some(TagField::General.filter()),
                    ..TagEditorProps::default()
                },
                window,
                cx,
            )
        });
        let field = |cx: &mut Context<Self>, height: f32, window: &mut Window| {
            cx.new(|cx| {
                let mut input = TextInput::themed(window, cx);
                input.set_chrome(FieldChrome::Boxed, cx);
                input.set_height(Some(height), cx);
                input
            })
        };
        let group_key = field(cx, layout::sidebar::FIELD_HEIGHT, window);
        let group_order = field(cx, layout::sidebar::FIELD_HEIGHT, window);
        let category_filter = field(cx, layout::sidebar::FILTER_HEIGHT, window);
        let confirm_input = field(cx, layout::confirm::FIELD_HEIGHT, window);
        confirm_input.update(cx, |input, cx| input.set_chrome(FieldChrome::Boxed, cx));
        let group_disclosure = cx.new(|cx| DisclosureState::new(false, cx));
        let info_disclosure = cx.new(|cx| DisclosureState::new(false, cx));
        let sidebar_focus = cx.focus_handle();
        let confirm_popover_focus = cx.focus_handle();
        let dialog_focus = modal.focus_handle(cx);
        let notice_ok_focus = cx.focus_handle().tab_stop(true);
        let notice_modal = cx.new(|cx| {
            let mut modal = ModalState::new(cx);
            // A message dialog goes with its button or Escape, not with a press
            // beside it.
            modal.set_close_on_overlay_click(false);
            modal.set_initial_focus(Some(notice_ok_focus.clone()));
            modal
        });

        let subscriptions = vec![
            cx.on_focus_in(&sidebar_focus, window, |this, window, cx| {
                this.sidebar_focused(window, cx)
            }),
            cx.on_focus_in(&dialog_focus, window, |this, window, cx| {
                this.dialog_focused(window, cx)
            }),
            cx.observe_in(&runtime, window, |this, _, window, cx| {
                this.sync(window, cx)
            }),
            // The picture arrived or failed.
            cx.observe_in(&originals, window, |this, _, window, cx| {
                this.apply(window, cx);
                this.after_change(window, cx);
            }),
            // An animation of the stage moved to its next frame.
            cx.observe(&animations, |this, _, cx| {
                if this.session.is_some() {
                    cx.notify();
                }
            }),
            // The poster of a video arrived.
            cx.observe(&thumbnails, |this, thumbnails, cx| {
                if this.session.is_some() && thumbnails.read(cx).has_poster_demand() {
                    cx.notify();
                }
            }),
            cx.observe(&modal, |_, _, cx| cx.notify()),
            // The video's model answered or a frame arrived.
            cx.observe_in(&playback, window, |this, _, window, cx| {
                this.sync_video(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&modal, window, |this, _, event, window, cx| {
                if *event == ModalEvent::Dismiss {
                    this.escape(window, cx);
                }
            }),
            cx.observe(&notice_modal, |_, _, cx| cx.notify()),
            cx.subscribe_in(&notice_modal, window, |this, _, event, window, cx| {
                if *event == ModalEvent::Dismiss {
                    this.close_notice(window, cx);
                }
            }),
            cx.subscribe_in(&editor, window, |this, _, event, window, cx| {
                this.editor_event(TagField::General, event, window, cx)
            }),
            cx.subscribe_in(&group_key, window, |this, input, event, _, cx| {
                if *event != TextInputEvent::Changed {
                    return;
                }
                let text = input.read(cx).text().to_owned();
                if this
                    .shown
                    .as_ref()
                    .is_some_and(|shown| shown.group_key != text)
                {
                    this.command(LightboxCommand::SetMediaGroupKeyDraft(text), cx);
                }
            }),
            cx.subscribe_in(&group_order, window, |this, input, event, _, cx| {
                if *event != TextInputEvent::Changed {
                    return;
                }
                let text = input.read(cx).text().to_owned();
                if this
                    .shown
                    .as_ref()
                    .is_some_and(|shown| shown.group_order != text)
                {
                    this.command(LightboxCommand::SetMediaGroupOrderDraft(text), cx);
                }
            }),
            cx.observe(&group_disclosure, |_, _, cx| cx.notify()),
            cx.observe(&info_disclosure, |_, _, cx| cx.notify()),
            cx.subscribe_in(&info_disclosure, window, |this, _, event, window, cx| {
                let DisclosureEvent::Toggle(open) = *event;
                if let Some(session) = this.session.as_mut().filter(|s| s.is_active()) {
                    if session.info_open() != open {
                        session.toggle_info();
                    }
                }
                this.after_change(window, cx);
            }),
            cx.subscribe_in(&category_filter, window, |this, _, event, window, cx| {
                if *event == TextInputEvent::Changed {
                    this.sync_category_filter_expansion(window, cx);
                    cx.notify();
                }
            }),
            cx.subscribe_in(&confirm_input, window, |this, input, event, window, cx| {
                if *event != TextInputEvent::Changed {
                    return;
                }
                let text = input.read(cx).text().to_owned();
                if let Some(session) = &mut this.session {
                    session.set_confirm_text(text);
                }
                this.after_change(window, cx);
            }),
            cx.observe_window_bounds(window, |this, window, cx| this.window_changed(window, cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.pointer_released(cx);
                }
            }),
            // Every key of this window shows the controls, before anything takes it
            // (the capturing `keydown` listener of `createLightboxActivity`). A key
            // listener of the dialog would miss the keys a binding handles: GPUI runs
            // no key listener once an action took the keystroke.
            {
                let view = cx.weak_entity();
                let own_window = window.window_handle();
                cx.intercept_keystrokes(move |_, window, cx| {
                    if window.window_handle() == own_window {
                        view.update(cx, |view, cx| view.activity(window, cx)).ok();
                    }
                })
            },
        ];
        // A view that goes away with its window shows no poster any more.
        cx.on_release(|this: &mut Self, cx| {
            if let Some(layer) = this.confirm_layer.take() {
                layers::forget(layer, cx);
            }
            if let Some(layer) = this.video.rate_menu.take() {
                layers::forget(layer, cx);
            }
            this.thumbnails
                .update(cx, |thumbnails, _| thumbnails.sync_poster(None));
        })
        .detach();
        let mut view = Self {
            runtime,
            thumbnails,
            originals,
            animations,
            modal,
            session: None,
            shown: None,
            window_fullscreen: WindowFullscreen::new(),
            window_watch: None,
            window_was_fullscreen: window.is_fullscreen(),
            toggle_window: Rc::new(|window| window.toggle_fullscreen()),
            editor,
            editor_stamp: EditorStamp::default(),
            seen_draft: String::new(),
            category_fields: Vec::new(),
            group_key,
            group_order,
            category_filter,
            confirm_input,
            group_disclosure,
            info_disclosure,
            last_disclosure_asset: None,
            bucket_disclosures: HashMap::new(),
            filter_expanded_buckets: HashSet::new(),
            save_alerts_presence: ModalPresence::new(
                false,
                motion::effective_reduce_motion(cx),
                ModalMotion::TOAST,
                Duration::ZERO,
            ),
            save_alerts_timer: None,
            save_alerts_snapshot: (false, false),
            nav_notice_presence: ModalPresence::new(
                false,
                motion::effective_reduce_motion(cx),
                ModalMotion::TOAST,
                Duration::ZERO,
            ),
            nav_notice_timer: None,
            nav_notice_snapshot: None,
            sidebar_close_focus: cx.focus_handle().tab_stop(true),
            trigger_focus: cx.focus_handle().tab_stop(true),
            delete_focus: cx.focus_handle().tab_stop(true),
            sidebar_focus,
            confirm_popover_focus,
            confirm_layer: None,
            confirm_presence: ModalPresence::new(
                false,
                motion::effective_reduce_motion(cx),
                ModalMotion::POPOVER,
                Duration::ZERO,
            ),
            confirm_timer: None,
            sidebar_was_open: false,
            pills_fade_started: None,
            delete_button_bounds: Rc::default(),
            rail_bounds: Rc::default(),
            sidebar_scroll: ScrollArea::new(),
            started: cx.background_executor().now(),
            timer: None,
            timer_at: None,
            pressed_faded: false,
            pressed_faded_rail: false,
            stage_bounds: Rc::default(),
            window_cursor: Rc::default(),
            script: None,
            scripted: false,
            notice_modal,
            notices: VecDeque::new(),
            notice_ok_focus,
            opener: None,
            language,
            video: video::VideoParts::new(playback, cx),
            _subscriptions: subscriptions,
        };
        view.apply_texts(&i18n, cx);
        view.sync(window, cx);
        view
    }

    /// The session of the open lightbox; also while it fades out.
    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    /// What the lightbox draws of the model; the last values while it fades out.
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// Whether an asset is selected and the lightbox takes input.
    pub fn is_open(&self) -> bool {
        self.session.as_ref().is_some_and(Session::is_active)
    }

    /// The cursor the frame last drawn asked the whole window for
    /// (`Window::set_window_cursor_style`), which GPUI shows wherever the pointer is
    /// and whatever lies under it: the stage's while the picture is dragged. `None`:
    /// the frame asked for none, so what lies under the pointer decides.
    pub fn window_cursor(&self) -> Option<CursorStyle> {
        self.window_cursor.get()
    }

    /// The state of the dialog's layer and fade.
    pub fn modal(&self) -> &Entity<ModalState> {
        &self.modal
    }

    /// The loader of the shown picture.
    pub fn originals(&self) -> &Entity<Originals> {
        &self.originals
    }

    /// The video of the stage: its session model and its frames.
    pub fn video(&self) -> &Entity<VideoPlayback> {
        &self.video.playback
    }

    /// The focus handle of the video's picture (`KeyContext::VideoPlayer`).
    pub fn video_player_focus(&self) -> &FocusHandle {
        &self.video.player_focus
    }

    /// The focus handle of the video's play button (`KeyContext::VideoControl`).
    pub fn video_play_focus(&self) -> &FocusHandle {
        &self.video.play_focus
    }

    /// The focus handle of the video's seek bar.
    pub fn video_seek_focus(&self) -> &FocusHandle {
        &self.video.seek_focus
    }

    /// The focus handle of the video's speed button (`KeyContext::VideoControl`).
    pub fn video_rate_focus(&self) -> &FocusHandle {
        &self.video.rate_focus
    }

    /// The focus handle of a video speed menu option, in `PLAYBACK_RATES` order.
    pub fn video_rate_entry_focus(&self, index: usize) -> Option<&FocusHandle> {
        self.video.rate_entries.get(index)
    }

    /// Whether the video's speed menu is open.
    pub fn video_rate_menu_open(&self) -> bool {
        self.rate_menu_open()
    }

    /// The general tag editor of the side panel.
    pub fn editor(&self) -> &Entity<TagEditor> {
        &self.editor
    }

    /// The tag editor of a field of the side panel, once it is drawn.
    pub fn editor_of(&self, field: TagField) -> Option<&Entity<TagEditor>> {
        match field {
            TagField::General => Some(&self.editor),
            TagField::Category(id) => self
                .category_fields
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| &entry.editor),
        }
    }

    /// The categories whose fields the side panel has, in their order.
    pub fn category_field_ids(&self) -> Vec<i64> {
        self.category_fields.iter().map(|entry| entry.id).collect()
    }

    pub fn group_key_input(&self) -> &Entity<TextInput> {
        &self.group_key
    }

    pub fn group_order_input(&self) -> &Entity<TextInput> {
        &self.group_order
    }

    /// The field of the delete confirmation.
    pub fn confirm_input(&self) -> &Entity<TextInput> {
        &self.confirm_input
    }

    /// The focus handle of an element the session sends the focus to.
    pub fn focus_handle_of(&self, target: FocusTarget, cx: &App) -> FocusHandle {
        match target {
            FocusTarget::SidebarClose => self.sidebar_close_focus.clone(),
            FocusTarget::SidebarTrigger => self.trigger_focus.clone(),
            FocusTarget::Shell => self.modal.focus_handle(cx),
            FocusTarget::ConfirmInput => self.confirm_input.focus_handle(cx),
            FocusTarget::DeleteButton => self.delete_focus.clone(),
            FocusTarget::TagInput => self.editor.focus_handle(cx),
        }
    }

    /// The scroll state of the side panel's middle workspace, with its bar.
    pub fn sidebar_scroll(&self) -> &ScrollArea {
        &self.sidebar_scroll
    }

    /// Whether the Media Group disclosure is currently expanded.
    pub fn group_disclosure_open(&self, cx: &App) -> bool {
        self.group_disclosure.read(cx).is_open()
    }

    /// Whether the Information disclosure is currently expanded.
    pub fn info_disclosure_open(&self, cx: &App) -> bool {
        self.info_disclosure.read(cx).is_open()
    }

    /// Whether the focus is on something inside the side panel.
    pub fn sidebar_has_focus(&self, window: &Window, cx: &App) -> bool {
        self.sidebar_focus.contains_focused(window, cx)
    }

    /// The focus came into the side panel. A panel that slides out takes none
    /// (`inert` on the closed `LightboxToolbar`): its controls are drawn until the
    /// slide has ended, and Tab would stop on them. The focus goes on to the reopen
    /// button, where a collapse with the keyboard puts it.
    fn sidebar_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self
            .session
            .as_ref()
            .is_some_and(|session| session.is_active() && !session.sidebar_visible());
        if closed {
            window.focus(&self.trigger_focus, cx);
        }
    }

    /// The focus came into the dialog. A lightbox that fades out takes none (`inert`
    /// on the closing shell): its controls are drawn until the fade has ended, and
    /// Tab would stop on them. The focus goes back to the window's root, where the
    /// closing dialog left it.
    fn dialog_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fading = self
            .session
            .as_ref()
            .is_some_and(|session| !session.is_active());
        if fading && self.dialog_focus(cx).contains_focused(window, cx) {
            layers::focus_root(window, cx);
        }
    }

    /// The focused element left the window's frame, and the shell let the focus fall
    /// back to the window's root. When that element was a control of this dialog
    /// that is disabled or gone by now (the heart while its write runs, Apply, the
    /// confirmation's field during a deletion), the root is the wrong place: it is
    /// outside the dialog's key context, so the arrows and the viewer's keys would
    /// reach nothing until Tab brought the focus back. The keys of the Solid
    /// lightbox are the window's, whatever is focused; here the dialog takes the
    /// focus while the lightbox is the top layer.
    pub fn focus_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        if self
            .confirm_layer
            .is_some_and(|layer| layers::is_top(layer, cx))
        {
            window.focus(&self.confirm_popover_focus, cx);
        } else if self
            .video
            .rate_menu
            .is_some_and(|layer| layers::is_top(layer, cx))
        {
            window.focus(&self.video.rate_menu_focus, cx);
        } else if self.is_top(cx) {
            self.focus_dialog(window, cx);
        }
    }

    /// The dialog's own focus handle: in the lightbox's key context, where the arrows
    /// go to the previous and next result and no control or field holds them.
    fn dialog_focus(&self, cx: &App) -> FocusHandle {
        self.modal.focus_handle(cx)
    }

    /// Gives the focus to the dialog itself.
    fn focus_dialog(&self, window: &mut Window, cx: &mut App) {
        let dialog = self.dialog_focus(cx);
        window.focus(&dialog, cx);
    }

    /// A left press inside the dialog, after its controls had it. A press that no
    /// control took (the stage, the picture, a text, a blank part of the side panel, a
    /// disabled button) takes the focus out of a field or a control, as a press on a
    /// part of the page that cannot be focused does in a browser; the dialog gets it,
    /// so the arrows go to the previous and next result again; so does a press beside
    /// the video while a control of the video has the focus. A press on the video
    /// leaves the focus on its player, whose arrows seek (ADR 0088): a press on the
    /// picture is marked by the picture (`player_pressed`), and the bar and the
    /// sliders give the focus themselves and go no further.
    fn dialog_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on_player = std::mem::take(&mut self.video.player_pressed);
        if !self.session.as_ref().is_some_and(Session::is_active) {
            return;
        }
        if on_player {
            self.focus_video_player(window, cx);
        } else if !window.default_prevented() || self.video_control_focused(window) {
            self.focus_dialog(window, cx);
        }
    }

    /// Space on the dialog itself flips the pause of the video: the focus a press on
    /// the picture or a control of the bar leaves. A held key repeats nothing.
    fn dialog_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() || keystroke.key != "space" {
            return;
        }
        if !self.dialog_focus(cx).is_focused(window) {
            return;
        }
        let top = self.is_top(cx);
        let video = self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.kind().is_video());
        let enabled = self
            .session
            .as_ref()
            .is_some_and(|session| session.keyboard_enabled(top));
        if !(video && enabled) {
            return;
        }
        cx.stop_propagation();
        if !event.is_held {
            self.toggle_pause(cx);
        }
    }

    /// Whether a text field of the side panel has the focus: a tag editor's, the
    /// category filter, or a field of the media group.
    fn side_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.editor.focus_handle(cx).is_focused(window)
            || self
                .category_fields
                .iter()
                .any(|entry| entry.editor.focus_handle(cx).is_focused(window))
            || self.group_key.focus_handle(cx).is_focused(window)
            || self.group_order.focus_handle(cx).is_focused(window)
            || self.category_filter.focus_handle(cx).is_focused(window)
    }

    /// The notice the dialog shows: that of an accepted deletion that had one (a
    /// missing source, a pending cleanup), until it is closed.
    pub fn notice(&self, cx: &App) -> Option<&DeleteNotice> {
        self.notices
            .front()
            .filter(|_| self.notice_modal.read(cx).is_open())
    }

    /// Replaces what asks the window for the other fullscreen state. GPUI's test
    /// window turns fullscreen within the call; a test's stand-in can answer later
    /// or never, as a window manager does.
    pub fn set_window_toggle(&mut self, toggle: impl Fn(&mut Window) + 'static) {
        self.toggle_window = Rc::new(toggle);
    }

    /// The state of the notice's dialog.
    pub fn notice_modal(&self) -> &Entity<ModalState> {
        &self.notice_modal
    }

    /// The focus handle of the notice's OK button.
    pub fn notice_ok_focus(&self) -> &FocusHandle {
        &self.notice_ok_focus
    }

    /// The clock every call of the session is made with: the time since the view was
    /// made, on the executor's clock. Public so that tests can ask the session what it
    /// shows now.
    pub fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.started)
    }

    fn command(&self, command: LightboxCommand, cx: &mut Context<Self>) {
        self.runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::lightbox(command), cx)
        });
    }

    fn is_top(&self, cx: &App) -> bool {
        self.modal
            .read(cx)
            .layer()
            .is_some_and(|layer| layers::is_top(layer, cx))
    }

    /// Brings the view in line with the runtime: the answers to its deletions, then
    /// what is selected.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        self.open_scripted(cx);
        let events = self
            .runtime
            .update(cx, |runtime, _| runtime.take_lightbox_events());
        let had_no_events = events.is_empty();
        for event in events {
            let LightboxEvent::DeleteSettled { request, result } = event;
            let notice = match &mut self.session {
                Some(session) => session.delete_settled(request, &result, now),
                None => DeleteNotice::of(&result),
            };
            if let Some(notice) = notice {
                self.announce(notice, window, cx);
            }
        }
        let (shown, language) = {
            let model = self.runtime.read(cx).model();
            (Shown::of(&model.lightbox()), model.language())
        };
        if had_no_events
            && shown.is_none()
            && self.session.is_none()
            && self.shown.is_none()
            && language == self.language
            && !self.modal.read(cx).is_present()
            && !self.notice_modal.read(cx).is_present()
            && self.notices.is_empty()
        {
            return;
        }
        match shown {
            Some(shown) => {
                if !self.is_open() {
                    self.open_session(window, cx);
                }
                if let Some(session) = &mut self.session {
                    session.set_reduced_motion(motion::effective_reduce_motion(cx));
                    session.sync(&shown, now);
                    // An image's fullscreen does not follow the selection to a video.
                    let adopt = self.window_fullscreen.look_again(now).is_none();
                    if session.sync_fullscreen(shown.kind(), window.is_fullscreen(), adopt) {
                        self.request_window_fullscreen(window, cx);
                    }
                }
                self.shown = Some(shown);
            }
            None => self.close_session(window, cx),
        }
        self.apply(window, cx);
        self.after_change(window, cx);
    }

    /// The click of a comparison scenario on its tile, once the tile's row is there.
    fn open_scripted(&mut self, cx: &mut Context<Self>) {
        if self.scripted {
            return;
        }
        let Some(script) = self
            .runtime
            .update(cx, |runtime, _| runtime.take_scripted_lightbox())
        else {
            return;
        };
        let asset = self
            .runtime
            .read(cx)
            .model()
            .query()
            .asset_at(script.index)
            .cloned();
        let Some(asset) = asset else {
            return;
        };
        self.scripted = true;
        self.script = Some(script);
        self.command(
            LightboxCommand::Select {
                asset: Box::new(asset),
                index: Some(script.index),
            },
            cx,
        );
    }

    fn open_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let width = f32::from(window.viewport_size().width);
        let mut session = Session::new(
            is_narrow(width),
            crate::ui::motion::effective_reduce_motion(cx),
            false,
            now,
        );
        if self.scripted {
            session.pin_controls();
        }
        self.sidebar_was_open = session.sidebar().open();
        self.pills_fade_started = None;
        self.session = Some(session);
        self.opener = window.focused(cx).map(|focused| focused.downgrade());
        self.last_disclosure_asset = None;
        self.bucket_disclosures.clear();
        self.filter_expanded_buckets.clear();
        self.save_alerts_timer = None;
        self.save_alerts_snapshot = (false, false);
        self.save_alerts_presence = ModalPresence::new(
            false,
            motion::effective_reduce_motion(cx),
            ModalMotion::TOAST,
            now,
        );
        self.nav_notice_timer = None;
        self.nav_notice_snapshot = None;
        self.nav_notice_presence = ModalPresence::new(
            false,
            motion::effective_reduce_motion(cx),
            ModalMotion::TOAST,
            now,
        );
        self.category_filter
            .update(cx, |input, cx| input.set_text("", cx));
        // The new session's viewer knows no viewport: a lightbox reopened while the
        // old one still fades out has its stage where it was, so the stage reports
        // its bounds again.
        self.stage_bounds.set(None);
        self.delete_button_bounds.set(None);
        self.rail_bounds.set(None);
        self.seen_draft.clear();
        self.editor
            .update(cx, |editor, cx| editor.set_draft("", window, cx));
        self.confirm_input
            .update(cx, |input, cx| input.set_text("", cx));
        if let Some(layer) = self.confirm_layer.take() {
            layers::release(layer, None, window, cx);
        }
        self.confirm_timer = None;
        self.confirm_presence = ModalPresence::new(
            false,
            motion::effective_reduce_motion(cx),
            ModalMotion::POPOVER,
            now,
        );
        self.modal
            .update(cx, |modal, cx| modal.set_open(true, window, cx));
        // A new opening plays its animation from the first frame, also over a
        // lightbox that still fades out with the same picture.
        self.animations
            .update(cx, |animations, cx| animations.stop(Owner::Lightbox, cx));
    }

    /// The lightbox closed logically: it fades out showing what it showed last.
    fn close_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        // Move focus off the immediately unmounting confirm popover before dropping its
        // layer; forget the layer without scheduling a restore into the closing lightbox
        // so `self.modal.set_open(false)` restores focus directly to the opener (Gallery).
        if self.confirm_popover_focus.contains_focused(window, cx) {
            layers::focus_root(window, cx);
        }
        if let Some(layer) = self.confirm_layer.take() {
            layers::forget(layer, cx);
        }
        if self.video.rate_menu_focus.contains_focused(window, cx) {
            layers::focus_root(window, cx);
        }
        if let Some(layer) = self.video.rate_menu.take() {
            layers::forget(layer, cx);
        }
        self.video.rate_timer = None;
        self.video.rate_presence = ModalPresence::new(
            false,
            motion::effective_reduce_motion(cx),
            ModalMotion::POPOVER,
            now,
        );
        self.confirm_timer = None;
        self.confirm_presence = ModalPresence::new(
            false,
            motion::effective_reduce_motion(cx),
            ModalMotion::POPOVER,
            now,
        );
        self.scripted = false;
        self.script = None;
        let Some(session) = &mut self.session else {
            return;
        };
        if !session.is_active() {
            return;
        }
        if session.deactivate(window.is_fullscreen(), now) {
            self.request_window_fullscreen(window, cx);
        }
        self.thumbnails
            .update(cx, |thumbnails, _| thumbnails.sync_poster(None));
        self.modal
            .update(cx, |modal, cx| modal.set_open(false, window, cx));
        self.animations
            .update(cx, |animations, cx| animations.pause(Owner::Lightbox, cx));
    }

    /// The fade-out has ended: the session, the shown values and the picture go.
    fn retire(&mut self, cx: &mut Context<Self>) {
        if self.session.is_none() && self.shown.is_none() {
            return;
        }
        if let Some(layer) = self.confirm_layer.take() {
            layers::forget(layer, cx);
        }
        if let Some(layer) = self.video.rate_menu.take() {
            layers::forget(layer, cx);
        }
        self.video.rate_timer = None;
        self.confirm_timer = None;
        self.scripted = false;
        self.script = None;
        self.session = None;
        self.shown = None;
        self.last_disclosure_asset = None;
        self.bucket_disclosures.clear();
        self.filter_expanded_buckets.clear();
        self.save_alerts_timer = None;
        self.save_alerts_snapshot = (false, false);
        self.nav_notice_timer = None;
        self.nav_notice_snapshot = None;
        self.timer = None;
        self.timer_at = None;
        self.stage_bounds.set(None);
        self.delete_button_bounds.set(None);
        self.rail_bounds.set(None);
        self.originals
            .update(cx, |originals, cx| originals.show(None, cx));
        self.animations.update(cx, |animations, cx| {
            animations.stop(Owner::Lightbox, cx);
            animations.set_covered(false, cx);
        });
    }

    /// Announces what an accepted deletion has to tell. The Solid lightbox calls
    /// `window.alert`, which Tauri's dialog plugin replaces by a message dialog of
    /// the toolkit that does not wait for its answer (`tauri-plugin-dialog`,
    /// `guest-js/init.ts`): a window above the application with the window's title
    /// (the product's name in a release), the text and one OK button, while the
    /// lightbox closes beneath it. Here it is a dialog of the layer stack with the
    /// product's name, the same text and the same button: it lies above
    /// whatever is open, OK has the focus, and Enter, Space and Escape close it. When
    /// it is closed the focus goes where the closing lightbox would have put it.
    fn announce(&mut self, notice: DeleteNotice, window: &mut Window, cx: &mut Context<Self>) {
        if !self.notice_modal.read(cx).is_open() {
            // The one that faded out last.
            self.notices.clear();
        }
        self.notices.push_back(notice);
        let restore = self.opener.as_ref().and_then(WeakFocusHandle::upgrade);
        self.notice_modal.update(cx, |modal, cx| {
            modal.set_restore_focus(restore);
            modal.set_open(true, window, cx);
        });
        cx.notify();
    }

    /// OK or Escape in the notice: the next notice, if another deletion left one,
    /// else the dialog closes.
    fn close_notice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notices.len() > 1 {
            self.notices.pop_front();
        } else {
            self.notice_modal
                .update(cx, |modal, cx| modal.set_open(false, window, cx));
        }
        cx.notify();
    }

    /// The dialog of the notice; nothing while there is none.
    fn notice_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(notice) = self.notices.front() else {
            return div().into_any_element();
        };
        let i18n = self.runtime.read(cx).i18n();
        let theme = theme::active(cx);
        let text = notice.text(&i18n);
        // The toolkit's dialog is titled with the window it belongs to, which in a
        // release is the product's name. (GPUI tells a window's title on macOS only.)
        let title = PRODUCT_NAME;
        Modal::new(NOTICE_SELECTOR, &self.notice_modal)
            .label(text.clone())
            .size(ModalSize::Small)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(layout::confirm::GAP))
                    .child(
                        modal::title(theme, title)
                            .debug_selector(|| NOTICE_TITLE_SELECTOR.to_owned()),
                    )
                    .child(
                        div()
                            .debug_selector(|| NOTICE_TEXT_SELECTOR.to_owned())
                            .text_size(px(layout::confirm::DESCRIPTION_SIZE))
                            .line_height(relative(layout::confirm::DESCRIPTION_LINE_HEIGHT))
                            .text_color(color(theme.tokens().roles.text_primary))
                            .child(text),
                    )
                    .child(
                        div().flex().justify_end().child(
                            Button::new(NOTICE_OK_ID, i18n.t("common.ok"))
                                .debug_selector(NOTICE_OK_ID)
                                .theme(theme)
                                .track_focus(&self.notice_ok_focus)
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.close_notice(window, cx)
                                    }),
                                ),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// The fixed texts of the fields, in the runtime's language.
    fn apply_texts(&mut self, i18n: &I18n<'_>, cx: &mut Context<Self>) {
        self.group_key.update(cx, |input, cx| {
            input.set_placeholder(i18n.t("lightbox.mediaGroupKeyPlaceholder"), cx);
            input.set_label(i18n.t("lightbox.mediaGroupKeyAria"), cx);
        });
        self.group_order.update(cx, |input, cx| {
            input.set_placeholder(i18n.t("lightbox.mediaGroupOrderPlaceholder"), cx);
            input.set_label(i18n.t("lightbox.mediaGroupOrderAria"), cx);
        });
        self.category_filter.update(cx, |input, cx| {
            input.set_placeholder(i18n.t("lightbox.filterCategoriesPlaceholder"), cx);
            input.set_label(i18n.t("lightbox.filterCategoriesAria"), cx);
        });
        let word = Params::new().with("value", i18n.t("lightbox.deleteConfirm.confirmWord"));
        self.confirm_input.update(cx, |input, cx| {
            input.set_placeholder(
                i18n.t_with("lightbox.deleteConfirm.typeYesPlaceholder", &word),
                cx,
            );
            input.set_label(
                i18n.t_with("lightbox.deleteConfirm.typeYesLabel", &word),
                cx,
            );
        });
    }

    /// Gives the picture loader, the thumbnails, the viewer, the tag editor and the
    /// fields what the model and the session say now.
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (i18n, language) = {
            let runtime = self.runtime.read(cx);
            (runtime.i18n(), runtime.model().language())
        };
        if std::mem::replace(&mut self.language, language) != language {
            self.apply_texts(&i18n, cx);
        }
        self.sync_video(window, cx);
        let (Some(shown), Some(session)) = (self.shown.clone(), self.session.as_mut()) else {
            return;
        };
        let active = session.is_active();
        let kind = shown.kind();
        let summary = &shown.selected.summary;

        if active {
            let source = MediaSource::of(&shown.selected);
            self.originals
                .update(cx, |originals, cx| originals.show(source, cx));
            let poster = kind.is_video().then(|| TileRequest {
                key: thumbnail_key(summary),
                visible: true,
            });
            self.thumbnails
                .update(cx, |thumbnails, _| thumbnails.sync_poster(poster));
        }
        self.sync_animation(window, cx);
        let content = self.stage_content(&shown, cx);
        if let Some(session) = &mut self.session {
            let controls = session.controls_mut();
            controls.set_mounted(content.is_picture());
            if content.is_picture() {
                if let Some((width, height)) = self.originals.read(cx).size() {
                    controls.loaded(f64::from(width), f64::from(height));
                }
            }
        }
        let scripted_confirm = self.run_script(&shown, content, cx);

        if self.session.is_none() {
            return;
        }
        let asset_id = shown.selected.id();
        if self.last_disclosure_asset != Some(asset_id) {
            self.last_disclosure_asset = Some(asset_id);
            let has_group = shown
                .selected
                .summary
                .media_group_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty())
                || !shown.group_key.trim().is_empty();
            self.group_disclosure
                .update(cx, |state, cx| state.reset(has_group, cx));
            self.info_disclosure
                .update(cx, |state, cx| state.reset(false, cx));
            self.category_filter
                .update(cx, |input, cx| input.set_text("", cx));
        } else if let Some(session) = self.session.as_ref() {
            let info_open = session.info_open();
            if self.info_disclosure.read(cx).is_open() != info_open {
                self.info_disclosure
                    .update(cx, |state, cx| state.set_open(info_open, window, cx));
            }
        }
        let deleting = self
            .session
            .as_ref()
            .is_some_and(|session| session.confirm().deleting());
        let confirm_text = self
            .session
            .as_ref()
            .map_or_else(String::new, |session| session.confirm().text().to_owned());
        self.confirm_input.update(cx, |input, cx| {
            if input.text() != confirm_text {
                input.set_text(&confirm_text, cx);
            }
            input.set_disabled(deleting || !active, window, cx);
        });
        self.sync_confirm_layer(scripted_confirm, window, cx);
        self.sync_stage_toasts(&shown, active, window, cx);
        self.sync_sidebar_transition(cx);
        self.apply_tag_fields(&shown, active, language, i18n, window, cx);
        self.sync_category_filter_expansion(window, cx);
        if self.session.is_none() {
            return;
        }
        self.group_key.update(cx, |input, cx| {
            if input.text() != shown.group_key {
                input.set_text(&shown.group_key, cx);
            }
            input.set_disabled(!active, window, cx);
        });
        self.group_order.update(cx, |input, cx| {
            if input.text() != shown.group_order {
                input.set_text(&shown.group_order, cx);
            }
            input.set_disabled(!active, window, cx);
        });
        self.category_filter.update(cx, |input, cx| {
            input.set_disabled(!active, window, cx);
        });
    }

    /// Synchronizes the anchored Delete Confirmation popover's `ui::layers` registration
    /// and `130ms`/`90ms` `Busy::UiTransition` presence with `Session::confirm()`.
    /// `scripted_open` is `true` only on the frame `run_script` opens the popover for a
    /// caret-free scenario capture; any subsequent user-initiated open registers a modal
    /// layer and focuses the confirmation input immediately.
    fn sync_confirm_layer(
        &mut self,
        scripted_open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now(cx);
        let (active, open, deleting) = self.session.as_ref().map_or((false, false, false), |s| {
            (s.is_active(), s.confirm().is_open(), s.confirm().deleting())
        });
        let reduced = motion::effective_reduce_motion(cx);
        self.confirm_presence.set_reduced_motion(reduced);
        if active && open {
            if self.confirm_layer.is_none() {
                let view = cx.entity().downgrade();
                let on_escape = move |window: &mut Window, cx: &mut App| {
                    view.update(cx, |this, cx| this.close_delete_confirm(window, cx))
                        .ok();
                };
                let mut options = if scripted_open {
                    LayerOptions::nonmodal(on_escape)
                } else {
                    let mut opts =
                        LayerOptions::modal(self.confirm_popover_focus.clone(), on_escape);
                    opts.initial_focus = Some(self.confirm_input.focus_handle(cx));
                    opts
                };
                options.close_on_escape = !deleting;
                self.confirm_layer = Some(layers::register(options, window, cx));
                if !scripted_open && !deleting {
                    let input_focus = self.confirm_input.focus_handle(cx);
                    window.focus(&input_focus, cx);
                }
            } else if let Some(layer) = self.confirm_layer {
                layers::set_close_on_escape(layer, !deleting, cx);
            }
            if let Some((generation, duration)) = self.confirm_presence.set_open(true, now) {
                hooks::busy_for(Busy::UiTransition, duration);
                self.confirm_timer = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(duration).await;
                    this.update_in(cx, |view, window, cx| {
                        if view.confirm_presence.finish(generation) {
                            cx.notify();
                            window.refresh();
                        }
                    })
                    .ok();
                }));
            }
        } else {
            if let Some(layer) = self.confirm_layer.take() {
                let restore = active.then(|| self.dialog_focus(cx));
                if self.confirm_popover_focus.contains_focused(window, cx) && active {
                    self.focus_dialog(window, cx);
                }
                layers::release(layer, restore, window, cx);
            }
            if !active {
                self.confirm_timer = None;
                self.confirm_presence =
                    ModalPresence::new(false, reduced, ModalMotion::POPOVER, now);
            } else if let Some((generation, duration)) = self.confirm_presence.set_open(false, now)
            {
                hooks::busy_for(Busy::UiTransition, duration);
                self.confirm_timer = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(duration).await;
                    this.update_in(cx, |view, window, cx| {
                        if view.confirm_presence.finish(generation) {
                            cx.notify();
                            window.refresh();
                        }
                    })
                    .ok();
                }));
            }
        }
    }

    /// Returns (creating if needed) the `DisclosureState` for a tagging category bucket.
    pub(super) fn bucket_disclosure(
        &mut self,
        field: TagField,
        cx: &mut Context<Self>,
    ) -> Entity<DisclosureState> {
        if let Some((state, _)) = self.bucket_disclosures.get(&field) {
            return state.clone();
        }
        let state = cx.new(|cx| DisclosureState::new(true, cx));
        let sub = cx.observe(&state, |_, _, cx| cx.notify());
        self.bucket_disclosures.insert(field, (state.clone(), sub));
        state
    }

    /// Synchronizes temporary auto-expansion of collapsed category buckets matching the
    /// quick-filter query, restoring those buckets once the filter no longer matches.
    fn sync_category_filter_expansion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.clone() else {
            return;
        };
        let query =
            category_filter_query(shown.buckets.len(), self.category_filter.read(cx).text());
        if query.is_empty() {
            let to_collapse: Vec<TagField> = self.filter_expanded_buckets.drain().collect();
            for field in to_collapse {
                if let Some((state, _)) = self.bucket_disclosures.get(&field) {
                    state.update(cx, |s, cx| s.set_open(false, window, cx));
                }
            }
            return;
        }
        let i18n = self.runtime.read(cx).i18n();
        for bucket in &shown.buckets {
            let title = match bucket.field {
                TagField::General => i18n.t("lightbox.generalCategory"),
                TagField::Category(_) => bucket.name.clone().unwrap_or_default(),
            };
            if bucket.matches_filter(&title, &query) {
                let state = self.bucket_disclosure(bucket.field, cx);
                if !state.read(cx).is_open() {
                    self.filter_expanded_buckets.insert(bucket.field);
                    state.update(cx, |s, cx| s.set_open(true, window, cx));
                }
            } else if self.filter_expanded_buckets.remove(&bucket.field) {
                if let Some((state, _)) = self.bucket_disclosures.get(&bucket.field) {
                    state.update(cx, |s, cx| s.set_open(false, window, cx));
                }
            }
        }
    }

    /// Synchronizes the `140ms`/`100ms` enter/exit transitions for Lightbox stage save-failure
    /// toasts and navigation notices.
    fn sync_stage_toasts(
        &mut self,
        shown: &Shown,
        active: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now(cx);
        let reduced = motion::effective_reduce_motion(cx);

        let save_open = active && (shown.favorite_failed || shown.group_failed);
        if save_open {
            self.save_alerts_snapshot = (shown.favorite_failed, shown.group_failed);
        }
        self.save_alerts_presence.set_reduced_motion(reduced);
        if let Some((generation, duration)) = self.save_alerts_presence.set_open(save_open, now) {
            hooks::busy_for(Busy::UiTransition, duration);
            self.save_alerts_timer = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update_in(cx, |view, window, cx| {
                    if view.save_alerts_presence.finish(generation) {
                        if !view.save_alerts_presence.is_present() {
                            view.save_alerts_snapshot = (false, false);
                        }
                        cx.notify();
                        window.refresh();
                    }
                })
                .ok();
            }));
        }
        if !self.save_alerts_presence.is_present() {
            self.save_alerts_snapshot = (false, false);
        }

        let nav_current = active
            .then(|| shown.navigation.notice_key())
            .flatten()
            .map(|key| (key, shown.navigation == NavigationStatus::Failed));
        let nav_open = nav_current.is_some();
        if let Some(snapshot) = nav_current {
            self.nav_notice_snapshot = Some(snapshot);
        }
        self.nav_notice_presence.set_reduced_motion(reduced);
        if let Some((generation, duration)) = self.nav_notice_presence.set_open(nav_open, now) {
            hooks::busy_for(Busy::UiTransition, duration);
            self.nav_notice_timer = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update_in(cx, |view, window, cx| {
                    if view.nav_notice_presence.finish(generation) {
                        if !view.nav_notice_presence.is_present() {
                            view.nav_notice_snapshot = None;
                        }
                        cx.notify();
                        window.refresh();
                    }
                })
                .ok();
            }));
        }
        if !self.nav_notice_presence.is_present() {
            self.nav_notice_snapshot = None;
        }
    }

    /// Registers `Busy::UiTransition` when the inspector opens or closes (`150ms` in /
    /// `110ms` out in both docked and narrow drawer modes; `0ms` under reduced motion).
    fn sync_sidebar_transition(&mut self, cx: &App) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let open = session.sidebar().open();
        if open == self.sidebar_was_open {
            return;
        }
        self.sidebar_was_open = open;
        if motion::effective_reduce_motion(cx) {
            self.pills_fade_started = None;
            return;
        }
        if open {
            self.pills_fade_started = None;
        } else {
            self.pills_fade_started = Some(self.now(cx));
        }
        let duration = if open { DRAWER_ENTER } else { SIDEBAR_EXIT };
        hooks::busy_for(Busy::UiTransition, duration);
    }

    /// Toggles the anchored Delete Confirmation popover above `🗑`.
    pub(super) fn toggle_delete_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_session(window, cx, |session, now| {
            if session.confirm().is_open() {
                session.close_delete_confirm(now);
            } else {
                session.open_delete_confirm(now);
            }
        });
    }

    /// Closes the anchored Delete Confirmation popover (`Cancel` or `Esc`) and restores
    /// focus to `dialog_focus` (ADR 0069).
    pub(super) fn close_delete_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_session(window, cx, |session, now| {
            session.close_delete_confirm(now);
        });
    }

    /// Gives the tag fields of the side panel their chips, texts and drafts: the
    /// general field, then one field per category (plan "tags v2"), made and dropped
    /// as the categories come and go. Each field's props are rebuilt only when its
    /// stamp changed.
    fn apply_tag_fields(
        &mut self,
        shown: &Shown,
        active: bool,
        language: Language,
        i18n: I18n<'static>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_category_fields(shown, window, cx);
        let disabled = shown.tag_editing_disabled || !active;
        let props = |stamp: &EditorStamp, field: TagField| {
            let (input_label, placeholder) = match &stamp.name {
                None => (
                    i18n.t("lightbox.addTag"),
                    i18n.t("lightbox.tagInputPlaceholder"),
                ),
                Some(name) => {
                    let params = Params::new().with("category", name);
                    (
                        i18n.t_with("lightbox.addCategoryTag", &params),
                        i18n.t_with("lightbox.categoryTagPlaceholder", &params),
                    )
                }
            };
            TagEditorProps {
                leading_icon: None,
                variant: TagEditorVariant::Lightbox,
                tags: stamp.tags.clone(),
                empty_text: None,
                loading_text: None,
                disabled: stamp.disabled,
                input_label: input_label.into(),
                list_label: i18n.t("lightbox.taggingSuggestions").into(),
                placeholder: placeholder.into(),
                remove_label: Some(Rc::new(move |tag: &str| {
                    SharedString::from(
                        i18n.t_with("lightbox.removeTagAria", &Params::new().with("tag", tag)),
                    )
                }) as RemoveLabel),
                placement: SuggestionPlacement::default(),
                scope: Some(field.filter()),
                category: field.category(),
                tab_cycles: false,
            }
        };
        let general = EditorStamp {
            tags: shown
                .buckets
                .first()
                .map_or_else(|| shown.tags.clone(), |bucket| bucket.tags.clone()),
            disabled,
            language: Some(language),
            name: None,
        };
        if general != self.editor_stamp {
            let props = props(&general, TagField::General);
            self.editor_stamp = general;
            self.editor
                .update(cx, |editor, cx| editor.set_props(props, window, cx));
        }
        let draft = self
            .session
            .as_ref()
            .map_or("", |session| session.draft_in(TagField::General));
        if draft != self.seen_draft {
            self.seen_draft = draft.to_owned();
            let draft = self.seen_draft.clone();
            self.editor
                .update(cx, |editor, cx| editor.set_draft(&draft, window, cx));
        }
        let buckets = shown.buckets.iter().skip(1);
        for (entry, bucket) in self.category_fields.iter_mut().zip(buckets) {
            let stamp = EditorStamp {
                tags: bucket.tags.clone(),
                disabled,
                language: Some(language),
                name: bucket.name.clone(),
            };
            if stamp != entry.stamp {
                let props = props(&stamp, bucket.field);
                entry.stamp = stamp;
                entry
                    .editor
                    .update(cx, |editor, cx| editor.set_props(props, window, cx));
            }
            let draft = self
                .session
                .as_ref()
                .map_or("", |session| session.draft_in(bucket.field));
            if draft != entry.seen_draft {
                entry.seen_draft = draft.to_owned();
                let draft = entry.seen_draft.clone();
                entry
                    .editor
                    .update(cx, |editor, cx| editor.set_draft(&draft, window, cx));
            }
        }
    }

    /// Makes the fields of the categories `shown` has and drops the others, in the
    /// categories' order; a field that stays keeps its editor, with its focus and
    /// draft.
    fn sync_category_fields(&mut self, shown: &Shown, window: &mut Window, cx: &mut Context<Self>) {
        let wanted: Vec<i64> = shown
            .buckets
            .iter()
            .filter_map(|bucket| bucket.field.category())
            .collect();
        if wanted
            .iter()
            .eq(self.category_fields.iter().map(|entry| &entry.id))
        {
            return;
        }
        let mut old = std::mem::take(&mut self.category_fields);
        for id in wanted {
            let entry = match old.iter().position(|entry| entry.id == id) {
                Some(at) => old.remove(at),
                None => self.category_field(id, window, cx),
            };
            self.category_fields.push(entry);
        }
        cx.notify();
    }

    /// A new field for the category `id`.
    fn category_field(
        &self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> CategoryField {
        let field = TagField::Category(id);
        let editor = cx.new(|cx| {
            TagEditor::new(
                self.runtime.clone(),
                TagEditorProps {
                    variant: TagEditorVariant::Lightbox,
                    placement: SuggestionPlacement::default(),
                    disabled: true,
                    scope: Some(field.filter()),
                    category: Some(id),
                    ..TagEditorProps::default()
                },
                window,
                cx,
            )
        });
        let subscription = cx.subscribe_in(&editor, window, move |this, _, event, window, cx| {
            this.editor_event(field, event, window, cx)
        });
        CategoryField {
            id,
            editor,
            stamp: EditorStamp::default(),
            seen_draft: String::new(),
            _subscription: subscription,
        }
    }

    /// Plays the animation of the stage's picture while the lightbox is active, holds
    /// it while the lightbox fades out and drops it with its source; the grid's tiles
    /// pause while a lightbox is there (epic E20).
    fn sync_animation(&mut self, window: &Window, cx: &mut Context<Self>) {
        let active = self.session.as_ref().is_some_and(Session::is_active);
        let animated = {
            let originals = self.originals.read(cx);
            originals
                .is_animated()
                .then(|| originals.source().cloned())
                .flatten()
        };
        // The frames are reduced to the window's size: the stage is never larger,
        // and the animation does not start again when the side panel opens.
        let scale = window.scale_factor();
        let viewport = window.viewport_size();
        let area = (
            (f32::from(viewport.width) * scale).round().max(1.0) as u32,
            (f32::from(viewport.height) * scale).round().max(1.0) as u32,
        );
        let covered = self.session.is_some();
        self.animations.update(cx, |animations, cx| {
            animations.set_covered(covered, cx);
            match animated {
                Some(source) if active => {
                    let path = std::path::Path::new(&source.path);
                    if !matches!(source.kind, StageKind::Gif) {
                        animations.remember_animated(source.asset_id, path);
                    }
                    animations.play(Owner::Lightbox, path, area, Fit::Contain, cx);
                }
                Some(_) => animations.pause(Owner::Lightbox, cx),
                None => animations.stop(Owner::Lightbox, cx),
            }
        });
    }

    /// What the stage draws for `shown` now.
    fn stage_content(&self, shown: &Shown, cx: &App) -> StageContent {
        let originals = self.originals.read(cx);
        let source = MediaSource::of(&shown.selected);
        // A picture that belongs to another source is not this asset's.
        let load = if originals.source() == source.as_ref() {
            originals.state()
        } else {
            LoadState::Loading
        };
        StageContent::of(
            shown.kind(),
            source.is_some(),
            shown.asset_details_failed,
            load,
        )
    }

    /// The steps of a comparison scenario after its click, made as its Tauri steps
    /// make them: once the details are read and the picture is on the stage. Returns
    /// `true` when this step opened the delete confirmation for a caret-free capture.
    fn run_script(&mut self, shown: &Shown, content: StageContent, cx: &mut Context<Self>) -> bool {
        let now = self.now(cx);
        let (Some(script), Some(session)) = (self.script, self.session.as_mut()) else {
            return false;
        };
        if !session.is_active() || shown.tag_editing_disabled {
            return false;
        }
        let zooms = script.zoom_in > 0 || script.drag != (0, 0);
        if zooms {
            let Some(viewport) = session.controls().viewport() else {
                return false;
            };
            if !content.is_picture() {
                return false;
            }
            let controls = session.controls_mut();
            for _ in 0..script.zoom_in {
                controls.zoom_in();
            }
            if script.drag != (0, 0) {
                let x = viewport.left + viewport.width / 2.0;
                let y = viewport.top + viewport.height / 2.0;
                if controls.pointer_down(true, x, y, now) {
                    controls
                        .pointer_move(x + f64::from(script.drag.0), y + f64::from(script.drag.1));
                    controls.pointer_up(now);
                }
            }
        } else if !shown.kind().is_video() && !content.is_picture() {
            return false;
        }
        let mut scripted_confirm = false;
        if let Some(word) = script.delete_confirm {
            session.open_delete_confirm(now);
            session.set_confirm_text(word);
            // The scenario gives nothing the focus.
            session.focus_requests(now);
            scripted_confirm = true;
        }
        self.script = None;
        cx.notify();
        scripted_confirm
    }

    /// After anything changed: the focus the session asks for, the timer for its next
    /// deadline, and a redraw.
    fn after_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        // The bounds observer can run before the window knows its new state.
        self.settle_window_fullscreen(window, cx);
        if let Some(session) = &mut self.session {
            let requests = session.focus_requests(now);
            if !requests.is_empty() {
                let generation = session.generation();
                cx.on_next_frame(window, move |this, window, cx| {
                    let current = this.session.as_ref().is_some_and(|session| {
                        session.is_active() && session.generation() == generation
                    });
                    if !current {
                        return;
                    }
                    for target in &requests {
                        let handle = this.focus_handle_of(*target, cx);
                        window.focus(&handle, cx);
                    }
                });
            }
        }
        self.arm_timer(window, cx);
        cx.notify();
    }

    /// Sets one timer for the session's next deadline, unless one is set that fires
    /// no later.
    fn arm_timer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let deadline = self
            .session
            .as_ref()
            .and_then(|session| session.deadline(now));
        let Some(deadline) = deadline else {
            self.timer = None;
            self.timer_at = None;
            return;
        };
        if self.timer_at.is_some_and(|at| at > now && at <= deadline) {
            return;
        }
        self.timer_at = Some(deadline);
        let wait = deadline.saturating_sub(now);
        self.timer = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update_in(cx, |this, window, cx| {
                this.timer_at = None;
                this.after_change(window, cx);
            })
            .ok();
        }));
    }

    /// The session asked for the window to be toggled: the window is asked for what
    /// the lightbox shows now, unless it still owes the answer to an earlier request;
    /// then [`Self::settle_window_fullscreen`] asks once it has answered.
    fn request_window_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let wanted = self.session.as_ref().is_some_and(Session::is_fullscreen);
        if self
            .window_fullscreen
            .request(wanted, window.is_fullscreen(), now)
        {
            (self.toggle_window)(window);
        }
        self.watch_window(window, cx);
    }

    /// Looks at the window again while it owes the answer to a request. Nothing
    /// tells the view that the window's fullscreen state changed: on X11 GPUI
    /// reads it when the window manager changes the property and calls no
    /// callback, and the bounds observer belongs to another event, which may come
    /// first or not at all; a refusal is no event on either platform
    /// (`WINDOW_ANSWER_TIMEOUT`). Without this an answer would be seen when
    /// something else next happens to the lightbox, which after it closed can be
    /// later than the request is remembered.
    fn watch_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(at) = self.window_fullscreen.look_again(now) else {
            self.window_watch = None;
            return;
        };
        if self.window_watch.is_some() {
            return;
        }
        let wait = at.saturating_sub(now);
        self.window_watch = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update_in(cx, |this, window, cx| {
                this.window_watch = None;
                if window.is_fullscreen() == this.window_was_fullscreen {
                    // No answer yet: the request is kept or forgotten, and
                    // nothing is drawn.
                    this.settle_window_fullscreen(window, cx);
                } else {
                    this.window_changed(window, cx);
                }
            })
            .ok();
        }));
    }

    /// The window answered a request the lightbox has left behind (it went
    /// fullscreen after the lightbox stopped being so, or the other way round): it is
    /// toggled once more. Also with no session: the lightbox may have closed since.
    /// Not for ever: a request the window has not answered within
    /// `WINDOW_ANSWER_TIMEOUT` is forgotten, so a window the user makes fullscreen
    /// later stays so.
    fn settle_window_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        if self
            .window_fullscreen
            .window_changed(window.is_fullscreen(), now)
        {
            (self.toggle_window)(window);
        }
        self.watch_window(window, cx);
    }

    /// The window's bounds changed, or it was found in another fullscreen state
    /// than when the view last looked.
    fn window_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        self.window_was_fullscreen = window.is_fullscreen();
        self.settle_window_fullscreen(window, cx);
        let kind = self.shown.as_ref().map(Shown::kind);
        if let (Some(session), Some(kind)) = (&mut self.session, kind) {
            if session.is_active() {
                session.set_narrow(is_narrow(f32::from(window.viewport_size().width)), now);
                session.set_reduced_motion(crate::ui::motion::effective_reduce_motion(cx));
                let adopt = self.window_fullscreen.look_again(now).is_none();
                if session.sync_fullscreen(kind, window.is_fullscreen(), adopt) {
                    self.request_window_fullscreen(window, cx);
                }
            }
            self.after_change(window, cx);
        }
    }

    /// The stage was laid out at `bounds`.
    fn stage_measured(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = &mut self.session {
            session.controls_mut().set_viewport(Viewport {
                left: f64::from(f32::from(bounds.origin.x)),
                top: f64::from(f32::from(bounds.origin.y)),
                width: f64::from(f32::from(bounds.size.width)),
                height: f64::from(f32::from(bounds.size.height)),
            });
        }
        self.apply(window, cx);
        cx.notify();
    }

    // ----- exits -----

    /// Escape, with the lightbox as the top layer.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        // Escape in a field of the side panel takes the focus out of it first: the
        // arrows go to the previous and next result then, and the next Escape goes on.
        // An open confirmation and fullscreen still go first, as before.
        let field_first = self.session.as_ref().is_some_and(|session| {
            session.is_active() && !session.confirm().is_open() && !session.is_fullscreen()
        });
        if field_first && self.side_field_focused(window, cx) {
            self.focus_dialog(window, cx);
            self.after_change(window, cx);
            return;
        }
        // So does Escape on the video's player or a control of its bar (ADR 0088),
        // after the speed menu (a layer of its own) and the video's fullscreen.
        if field_first && self.video_control_focused(window) {
            self.focus_dialog(window, cx);
            self.after_change(window, cx);
            return;
        }
        let Some(session) = &mut self.session else {
            return;
        };
        match session.escape(window.is_fullscreen(), now) {
            Dismissal::LeftFullscreen { toggle_window } => {
                if toggle_window {
                    self.request_window_fullscreen(window, cx);
                }
            }
            Dismissal::Close => self.command(LightboxCommand::Close, cx),
            Dismissal::Nothing | Dismissal::ConfirmClosed | Dismissal::SidebarClosed => {}
        }
        self.apply(window, cx);
        self.after_change(window, cx);
    }

    fn backdrop_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let top = self.is_top(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        if session.backdrop_pressed(top, now) == Dismissal::Close {
            self.command(LightboxCommand::Close, cx);
        }
        self.after_change(window, cx);
    }

    /// The close buttons.
    fn close(&mut self, cx: &mut Context<Self>) {
        if self.session.as_ref().is_some_and(Session::may_close) {
            self.command(LightboxCommand::Close, cx);
        }
    }

    // ----- the session's inputs -----

    /// Runs `change` on the active session and brings the view in line with it.
    fn update_session(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Session, Duration),
    ) {
        let now = self.now(cx);
        if let Some(session) = self.session.as_mut().filter(|session| session.is_active()) {
            change(session, now);
        }
        self.apply(window, cx);
        self.after_change(window, cx);
    }

    fn key(&mut self, key: ViewerKey, window: &mut Window, cx: &mut Context<Self>) {
        let top = self.is_top(cx);
        let kind = self.shown.as_ref().map(Shown::kind);
        let (Some(session), Some(kind)) = (&mut self.session, kind) else {
            cx.propagate();
            return;
        };
        match session.key(key, kind, top, window.is_fullscreen()) {
            KeyOutcome::Ignored => {
                cx.propagate();
                return;
            }
            KeyOutcome::Handled => {}
            KeyOutcome::Previous => self.command(LightboxCommand::Previous, cx),
            KeyOutcome::Next => self.command(LightboxCommand::Next, cx),
            KeyOutcome::ToggleWindowFullscreen => self.request_window_fullscreen(window, cx),
        }
        self.after_change(window, cx);
    }

    /// The fullscreen button of the action rail.
    fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kind = self.shown.as_ref().map(Shown::kind);
        let (Some(session), Some(kind)) = (&mut self.session, kind) else {
            return;
        };
        if session.toggle_fullscreen(kind, window.is_fullscreen())
            == KeyOutcome::ToggleWindowFullscreen
        {
            self.request_window_fullscreen(window, cx);
        }
        self.after_change(window, cx);
    }

    fn editor_event(
        &mut self,
        field: TagField,
        event: &TagEditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(shown)) = (&mut self.session, &self.shown) else {
            return;
        };
        match event {
            TagEditorEvent::DraftChanged(text) => {
                match field {
                    TagField::General => self.seen_draft.clone_from(text),
                    TagField::Category(id) => {
                        if let Some(entry) =
                            self.category_fields.iter_mut().find(|entry| entry.id == id)
                        {
                            entry.seen_draft.clone_from(text);
                        }
                    }
                }
                session.set_draft_in(field, text.clone());
            }
            TagEditorEvent::AddTag(tag) => {
                let added = {
                    let known = self.runtime.read(cx).model().library().vocabulary();
                    session.add_tag_in(field, tag, shown, |name| {
                        known.info_by_name(name).map(|info| info.category_id)
                    })
                };
                let command = match added {
                    AddTag::Save(tags) => Some(LightboxCommand::SaveTags(tags)),
                    AddTag::SaveIn { tags, category } => {
                        Some(LightboxCommand::SaveTagsIn { tags, category })
                    }
                    AddTag::Nothing | AddTag::Invalid | AddTag::Refused => None,
                };
                if let Some(command) = command {
                    let generation = session.generation();
                    self.command(command, cx);
                    if !self.scripted {
                        // One frame later, when the field shows the cleared draft; not
                        // for another asset and not once the lightbox closed.
                        cx.on_next_frame(window, move |this, window, cx| {
                            let current = this.session.as_ref().is_some_and(|session| {
                                session.is_active() && session.generation() == generation
                            });
                            let Some(editor) = this.editor_of(field).filter(|_| current) else {
                                return;
                            };
                            if !editor.read(cx).editing_disabled() {
                                let focus = editor.focus_handle(cx);
                                window.focus(&focus, cx);
                            }
                        });
                    }
                }
            }
            TagEditorEvent::RemoveTag(tag) => {
                if let Some(tags) = session.remove_tag(tag, shown) {
                    self.command(LightboxCommand::SaveTags(tags), cx);
                }
            }
            // The lightbox has a field per category; Tab moves between them.
            TagEditorEvent::CycleScope { .. } => {}
        }
        self.apply(window, cx);
        self.after_change(window, cx);
    }

    /// The copy button of the group name.
    fn copy_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        if let Some(request) = session.begin_copy() {
            cx.write_to_clipboard(ClipboardItem::new_string(request.text.clone()));
            session.finish_copy(&request, true, now);
        }
        self.after_change(window, cx);
    }

    /// The "Copy full path" button of the Information section (`1600ms` confirmation).
    pub(super) fn copy_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        if let Some(path) = session.copy_path(now) {
            cx.write_to_clipboard(ClipboardItem::new_string(path));
        }
        self.after_change(window, cx);
    }

    /// Confirm of the delete confirmation.
    pub(super) fn submit_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let word = self
            .runtime
            .read(cx)
            .i18n()
            .t("lightbox.deleteConfirm.confirmWord");
        let request = self
            .session
            .as_mut()
            .and_then(|session| session.submit_delete(&word, now));
        if let Some(request) = request {
            self.command(LightboxCommand::DeleteSelected { request }, cx);
        }
        self.apply(window, cx);
        self.after_change(window, cx);
    }

    // ----- pointer and activity -----

    fn activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        let before = session.controls_visible(now);
        session.input(now);
        if before != session.controls_visible(now) {
            cx.notify();
        }
        self.arm_timer(window, cx);
    }

    fn pointer_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        let before = session.controls_visible(now);
        let before_rail = session.rail_visible(now);
        self.pressed_faded = !before;
        self.pressed_faded_rail = !before_rail;
        // A press GPUI made of a touch (`pointerType === "touch"` in
        // `createLightboxActivity`): the controls stay from then on.
        session.pointer_pressed(window.last_input_was_touch(), now);
        if before != session.controls_visible(now) || before_rail != session.rail_visible(now) {
            cx.notify();
        }
        self.arm_timer(window, cx);
    }

    /// Whether a click on a floating button over the media (reopen, close) counts.
    /// The faded buttons are out of the pointer's reach (`pointer-events: none` in
    /// `LightboxModal.tsx`): a press that finds them faded shows them, as any press
    /// does, and its click is not theirs. The keyboard activates a focused one
    /// whether or not it is shown.
    fn floating_click_counts(&self, event: &ClickEvent) -> bool {
        matches!(event, ClickEvent::Keyboard(_)) || !self.pressed_faded
    }

    /// Whether a click on an Action Rail button counts: faded-out rail buttons ignore
    /// pointer clicks (revealing the rail instead) while keyboard activation still works.
    pub(super) fn rail_click_counts(&self, event: &ClickEvent) -> bool {
        matches!(event, ClickEvent::Keyboard(_)) || !self.pressed_faded_rail
    }

    fn pointer_moved(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
        let before = session.controls_visible(now);
        session.pointer_moved(x, y, now);
        let dragged = session
            .controls_mut()
            .pointer_move(f64::from(x), f64::from(y));
        if dragged || before != session.controls_visible(now) {
            cx.notify();
        }
        self.arm_timer(window, cx);
    }

    fn pointer_released(&mut self, cx: &mut Context<Self>) {
        let now = self.now(cx);
        if let Some(session) = &mut self.session {
            if session.controls().is_dragging() {
                session.controls_mut().pointer_up(now);
                cx.notify();
            }
        }
    }

    /// Listens to the pointer of the whole window while the lightbox is drawn: its
    /// movement and presses show the controls, and a drag of the picture goes on and
    /// ends outside the stage.
    ///
    /// While the stage holds the pointer (`cursor`, a drag) the window is asked for
    /// the stage's cursor, as an element that captured the pointer keeps its own in
    /// the webview. GPUI takes a cursor for the whole window with a frame and for
    /// that frame only, and prefers it to the cursor of whatever lies under the
    /// pointer (`Window::set_window_cursor_style`; `Frame::clear` and
    /// `Frame::cursor_style` in `crates/gpui/src/window.rs` of the pinned commit,
    /// lines 1134 and 1154 to 1167). So nothing is to be taken back: the frame after
    /// the release, and every frame without the lightbox, asks for none. GPUI's own
    /// pointer capture (`Window::capture_pointer`) keeps a hitbox hovered and does
    /// not hide the cursors of the hitboxes drawn above it.
    fn pointer_listeners(
        &self,
        cursor: Option<StageCursor>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let asked = self.window_cursor.clone();
        let cursor = cursor.map(stage::window_cursor_style);
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if let Some(cursor) = cursor {
                    window.set_window_cursor_style(cursor);
                    asked.set(Some(cursor));
                }
                let moved = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        moved
                            .update(cx, |view, cx| view.pointer_moved(event, window, cx))
                            .ok();
                    }
                });
                let pressed = view.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        pressed
                            .update(cx, |view, cx| view.pointer_pressed(window, cx))
                            .ok();
                    }
                });
                let released = view.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        released
                            .update(cx, |view, cx| view.pointer_released(cx))
                            .ok();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// Reads everything one frame draws.
    fn frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Frame> {
        let now = self.now(cx);
        let shown = self.shown.clone()?;
        let content = self.stage_content(&shown, cx);
        let i18n = self.runtime.read(cx).i18n();
        let fading = self.modal.read(cx).is_fading(cx);
        let window_box = crate::ui::window_frame::content_bounds(window, cx);
        let window_radius = crate::ui::window_frame::shape(window, cx).radius;
        let (viewport_width, viewport_height) = (
            f32::from(window_box.size.width),
            f32::from(window_box.size.height),
        );
        let session = self.session.as_mut()?;
        let confirm_animating = matches!(
            self.confirm_presence.phase(),
            media_tagger_client::overlay::Phase::Opening
                | media_tagger_client::overlay::Phase::Closing
        );
        let rate_animating = matches!(
            self.video.rate_presence.phase(),
            media_tagger_client::overlay::Phase::Opening
                | media_tagger_client::overlay::Phase::Closing
        );
        let toasts_animating =
            !self.save_alerts_presence.is_settled(now) || !self.nav_notice_presence.is_settled(now);
        if session.animate(now) || fading || confirm_animating || rate_animating || toasts_animating
        {
            window.request_animation_frame();
        }
        let fullscreen = session.is_fullscreen();
        let shell_width = if fullscreen {
            viewport_width
        } else {
            layout::shell::size(viewport_width, viewport_height).0
        };
        let pills_fade = match self.pills_fade_started {
            Some(start) if !session.sidebar().open() && !motion::effective_reduce_motion(cx) => {
                let raw = (now.saturating_sub(start).as_secs_f32() / SIDEBAR_EXIT.as_secs_f32())
                    .clamp(0.0, 1.0);
                if raw >= 1.0 {
                    self.pills_fade_started = None;
                    1.0
                } else {
                    window.request_animation_frame();
                    MOTION.easings.out.sample(raw)
                }
            }
            _ => {
                self.pills_fade_started = None;
                1.0
            }
        };
        let word = i18n.t("lightbox.deleteConfirm.confirmWord");
        Some(Frame {
            theme: theme::active(cx),
            kind: shown.kind(),
            active: session.is_active(),
            fullscreen,
            video_fullscreen: session.video_fullscreen(),
            narrow: session.sidebar().narrow(),
            sidebar_open: session.sidebar().open(),
            sidebar_occupied: session.sidebar().occupied(now),
            sidebar_shift: session.sidebar_shift(now),
            sidebar_opacity: session.sidebar_opacity(now),
            media_inert: session.media_inert(),
            rail_opacity: session.rail_opacity(now),
            rail_visible: session.rail_visible(now),
            controls_opacity: session.controls_opacity(now) * pills_fade,
            controls_visible: session.controls_visible(now),
            zoom: session.controls().zoom(),
            is_zoomed: session.controls().is_zoomed(),
            confirm_open: session.confirm().is_open(),
            confirm_present: self.confirm_presence.is_present(),
            confirm_opacity: self.confirm_presence.opacity(now),
            confirm_offset_y: self.confirm_presence.translate_y(now),
            deleting: session.confirm().deleting(),
            can_confirm: session.confirm().can_confirm(&word),
            confirm_error: session.confirm().error_text(&i18n),
            tag_invalid: session.tag_invalid(),
            copy_confirmed: session.clipboard().confirmed(now),
            can_copy: session.clipboard().can_copy(),
            copy_title: i18n.t(session.clipboard().title_key(now)),
            path_copy_confirmed: session.path_clipboard().confirmed(now),
            can_copy_path: session.path_clipboard().can_copy(),
            content,
            image_rect: session.controls().image_rect(),
            stage_cursor: session.controls().stage_cursor(),
            picture_cursor: session.controls().picture_cursor(),
            window_cursor: session.controls().window_cursor(),
            viewport_width,
            viewport_height,
            window_origin: window_box.origin,
            window_radius,
            shell_width,
            corner_radius: if fullscreen || session.video_fullscreen() {
                0.0
            } else {
                layout::shell::RADIUS - 1.0
            },
            i18n,
            shown,
        })
    }
}

impl Render for LightboxView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Textures of pictures dropped since the last frame.
        self.originals
            .update(cx, |originals, cx| originals.release_textures(window, cx));
        let video_frame = self.video.playback.update(cx, |playback, cx| {
            playback.release_textures(window, cx);
            playback.frame_drawn()
        });
        // Textures of animation frames dropped since the last frame; the gallery,
        // drawn in the same frame, gives the same answer once.
        let animation_frame = self
            .animations
            .update(cx, |animations, cx| animations.drawn(window, cx));
        if video_frame || animation_frame {
            crate::control::hooks::media_frame_drawn();
        }
        // Nothing is asked of the window's cursor until this frame's paint asks.
        self.window_cursor.set(None);
        // Drawn after the lightbox, which may still be there, and so above it.
        let notice = self.notice_dialog(cx);
        if !self.modal.read(cx).is_present() {
            self.retire(cx);
            return div().child(notice).into_any_element();
        }
        let Some(frame) = self.frame(window, cx) else {
            return div().child(notice).into_any_element();
        };
        let tokens = frame.theme.tokens();
        let roles = &tokens.roles;
        let opacity = self.modal.read(cx).opacity(cx);
        let focus_handle = self.modal.focus_handle(cx);
        let video = frame.kind.is_video();
        let name = frame.shown.selected.summary.file_name.clone();

        let media_column = self.media_column(&frame, window, cx);
        // A video in fullscreen hides the side panel, which keeps its choice.
        let sidebar = if frame.video_fullscreen {
            Vec::new()
        } else {
            self.sidebar(&frame, window, cx)
        };

        let layout_row = div()
            .relative()
            .size_full()
            .flex()
            .overflow_hidden()
            .child(media_column)
            .children(sidebar);

        let (shell_width, shell_height) =
            layout::shell::size(frame.viewport_width, frame.viewport_height);
        let dialog = div()
            .id(DIALOG_SELECTOR)
            .debug_selector(|| DIALOG_SELECTOR.to_owned())
            .relative()
            .overflow_hidden()
            .key_context(key_context().as_str())
            .track_focus(&focus_handle)
            // Tab follows the order of the Solid DOM, not the drawing order: the stage,
            // the action rail and the side panel are tab groups, and the stops of a
            // group come after the stops beside it. The floating buttons, which must be
            // drawn above the stage and so after the rail, are beside those groups and
            // come first, as they do in `LightboxModal.tsx`. The dialog is a group too,
            // which keeps this order its own.
            .tab_group()
            // A press inside the dialog never reaches the backdrop.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.dialog_pressed(window, cx);
                    cx.stop_propagation();
                }),
            )
            .map(|dialog| {
                // The dialog's own fill is the stage's: the media column draws none,
                // and the side panel rounds the corners it lies against.
                if frame.video_fullscreen {
                    dialog
                        .size_full()
                        .bg(color(layout::video::surface(frame.theme)))
                } else if frame.fullscreen {
                    dialog.size_full().bg(color(if video {
                        layout::video::surface(frame.theme)
                    } else {
                        layout::shell::stage_fill(tokens)
                    }))
                } else {
                    let dialog_bg = if video {
                        layout::video::surface(frame.theme)
                    } else {
                        layout::shell::stage_fill(tokens)
                    };
                    dialog
                        .w(px(shell_width))
                        .h(px(shell_height))
                        .rounded(px(layout::shell::RADIUS))
                        .border_1()
                        .shadow(fading_shadows(tokens.shadows.lg, dialog_bg, opacity))
                        .map(|dialog| {
                            if video {
                                dialog
                                    .border_color(color(layout::video::shell_border(frame.theme)))
                                    .bg(color(dialog_bg))
                            } else {
                                dialog
                                    .border_color(color(roles.border_subtle))
                                    .bg(color(dialog_bg))
                            }
                        })
                }
            })
            .when(frame.active, |dialog| {
                dialog
                    .role(Role::Dialog)
                    .aria_label(SharedString::from(frame.i18n.t_with(
                        "lightbox.previewDialog",
                        &Params::new().with("name", &name),
                    )))
                    .on_scroll(cx.listener(|this, _, window, cx| this.activity(window, cx)))
                    .on_key_down(cx.listener(Self::dialog_key))
                    .on_action(cx.listener(|this, _: &Previous, window, cx| {
                        this.key(ViewerKey::Previous, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &Next, window, cx| {
                        this.key(ViewerKey::Next, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ToggleFullscreen, window, cx| {
                        this.key(ViewerKey::ToggleFullscreen, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ResetZoom, window, cx| {
                        this.key(ViewerKey::ResetZoom, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                        this.key(ViewerKey::ZoomIn, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                        this.key(ViewerKey::ZoomOut, window, cx)
                    }))
            })
            .child(layout_row)
            .when(frame.active, |dialog| {
                dialog.child(self.pointer_listeners(frame.window_cursor, cx))
            })
            // Fading out: still drawn, no longer interactive (`inert`).
            .when(!frame.active, |dialog| {
                dialog.child(div().id("lightbox-inert").absolute().inset_0().occlude())
            });

        let dialog = dialog.opacity(opacity);
        let mut scrim = color(
            roles
                .scrim
                .with_alpha_percent(layout::shell::BACKDROP_PERCENT),
        );
        scrim.a *= opacity.clamp(0.0, 1.0);
        // Keep the backdrop scrim as an independent sibling layer (fading only its own
        // alpha) so `dialog` fades cleanly on its own without parent-opacity stacking
        // across the scrim and dialog shadows (matching `ui::modal::Modal`).
        let backdrop = div()
            .absolute()
            .inset_0()
            .rounded(px(frame.window_radius))
            .bg(scrim)
            .when(frame.active, |backdrop| {
                backdrop.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.backdrop_pressed(window, cx)),
                )
            });
        let overlay = div()
            .id(BACKDROP_SELECTOR)
            .debug_selector(|| BACKDROP_SELECTOR.to_owned())
            .relative()
            .occlude()
            .w(px(frame.viewport_width))
            .h(px(frame.viewport_height))
            .rounded(px(frame.window_radius))
            .flex()
            .items_center()
            .justify_center()
            .p(px(if frame.fullscreen {
                0.0
            } else {
                layout::shell::backdrop_padding(frame.kind, frame.viewport_width)
            }))
            .child(backdrop)
            .child(dialog);
        let delete_popover = self.delete_popover(&frame, window, cx);
        div()
            .child(
                deferred(anchored().position(frame.window_origin).child(overlay))
                    .with_priority(crate::ui::layers::priority::LIGHTBOX),
            )
            .children(delete_popover)
            .child(notice)
            .into_any_element()
    }
}

/// A canvas that reports where the stage was laid out.
fn measure_stage(
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    view: gpui::WeakEntity<LightboxView>,
) -> AnyElement {
    let known = bounds.get();
    canvas(
        move |laid_out, window, cx| {
            if known != Some(laid_out) {
                bounds.set(Some(laid_out));
                window.defer(cx, move |window, cx| {
                    view.update(cx, |view, cx| view.stage_measured(laid_out, window, cx))
                        .ok();
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}
