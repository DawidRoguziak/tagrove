//! The bulk dock (`BulkDock.tsx`, `GroupOrderBoard.tsx`, `GroupOrderModal.tsx`): the
//! floating panel at the bottom centre of the gallery in selection mode (ADR 0035).
//!
//! With nothing selected it is a small chip. With a selection it shows the tag field,
//! the favorite heart and the counter that clears the selection in one row, the
//! feedback of those controls under it, and two tabs: Tags (the tag-mode description)
//! and Group & order (the group key, Apply and the inline order board).
//!
//! The view only draws and forwards. What is written, and what a write published, is
//! decided by the runtime's bulk model
//! ([`Bulk`](media_tagger_client::bulk::Bulk)); the tab, the drafts and the larger
//! order view are the [`Dock`] state of the client crate, which this view owns and
//! loses with the gallery view, as the Solid component loses its signals. The order
//! boards (`board.rs`) draw only the rows near their visible part and keep the focus
//! on a grip while its tile moves.

mod board;

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    actions, anchored, canvas, deferred, div, prelude::*, px, AnyElement, App, ClickEvent, Context,
    Entity, FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent, Pixels, Point, Role,
    SharedString, Size, Subscription, Task, Window,
};
use media_tagger_client::{
    bulk::{
        layout::{dock as dock_layout, group, header, order_modal, tabs},
        BulkCommand, BulkView, CategorySwitch, Dock, DockEffect, DockTab, GroupSaveResult, TabKey,
        TagMode,
    },
    controls::{AlertTone, ButtonVariant, FocusRing, TooltipContent, TooltipPlacement},
    gallery::{Interaction, SelectionInput, TileRequest},
    i18n::{I18n, Language, Params},
    icons::IconName,
    overlay::{LayerId, ModalMotion, ModalPresence, ModalSize},
    probe::Busy,
    runtime::RuntimeInput,
    scenario::ScenarioDock,
    tagging::{SuggestionPlacement, TagEditorVariant},
    text::FieldChrome,
    theme::{CubicBezier, Theme, MOTION, RADII, TYPOGRAPHY},
};
use media_tagger_core::models::TagCategoryFilter;

use self::board::{BoardKind, BoardState};
use super::{
    gallery::{LineDown, LineUp, PageDown, PageUp, ScrollEnd, ScrollStart},
    tag_editor::{TagEditor, TagEditorEvent, TagEditorProps},
};
use crate::control::hooks::{self, Target};
use crate::ui::focus_visible;
use crate::{
    runtime::Runtime,
    thumbs::Thumbnails,
    ui::{
        alert::Alert,
        button::{keyed_focus_handle, Button},
        fonts,
        icon::Icon,
        layers::{self, LayerOptions},
        modal::{self, Modal, ModalEvent, ModalState},
        motion::effective_reduce_motion,
        scrollbar::{OverlayScrollbar, ScrollArea},
        segmented::{SegmentedControl, SegmentedEvent, SegmentedOption},
        text_input::{TextInput, TextInputEvent},
        theme::{self, color, fading_shadows, focus_ring, square_focus_ring, weight, RingBorder},
        tooltip::{TooltipExt, TooltipOptions},
    },
};

actions!(
    bulk_dock,
    [
        /// Arrow right on a tab.
        TabNext,
        /// Arrow left on a tab.
        TabPrevious,
        /// Home on a tab.
        TabFirst,
        /// End on a tab.
        TabLast,
        /// The arrow keys on the grip of an order tile.
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
    ]
);

/// The key context of a tab button and of the grip of an order tile.
pub const TAB_KEY_CONTEXT: &str = "BulkDockTab";
pub const HANDLE_KEY_CONTEXT: &str = "GroupOrderHandle";

/// Debug selectors and element ids (the `data-testid`s and ids of the Solid dock).
pub const PANEL_SELECTOR: &str = "bulk-action-panel";
pub const CHIP_SELECTOR: &str = "bulk-dock-chip";
pub const HEADER_SELECTOR: &str = "bulk-header-panel";
pub const NOTICE_SELECTOR: &str = "bulk-selection-cleared";
pub const TAG_INVALID_SELECTOR: &str = "bulk-tag-invalid";
pub const PARTIAL_SELECTOR: &str = "bulk-partial-result";
pub const FAVORITE_ID: &str = "bulk-favorite";
/// The line below the order dialog's title: the group's key and the count. Its tooltip
/// is the whole key.
pub const ORDER_SUMMARY_SELECTOR: &str = "bulk-order-summary";
pub const CLEAR_ID: &str = "bulk-clear-selection";
pub const SELECT_ALL_ID: &str = "bulk-select-all";
pub const EXIT_MODE_ID: &str = "bulk-exit-mode";
pub const RETRY_TAGS_ID: &str = "bulk-retry-tag-details";
pub const TAGS_PANEL_SELECTOR: &str = "bulk-tags-panel";
pub const GROUP_PANEL_SELECTOR: &str = "bulk-group-panel";
pub const GROUP_KEY_SELECTOR: &str = "bulk-group-key-input";
pub const GENERATE_KEY_ID: &str = "bulk-generate-group-key";
pub const APPLY_GROUP_ID: &str = "bulk-apply-group";
pub const RETRY_METADATA_ID: &str = "bulk-retry-metadata";
pub const ORDER_PANEL_SELECTOR: &str = "bulk-group-order-panel";
pub const OPEN_ORDER_MODAL_ID: &str = "bulk-open-order-modal";
pub const ORDER_MODAL_ID: &str = "bulk-order-modal";
pub const ORDER_MODAL_CLOSE_ID: &str = "bulk-order-close";
pub const ORDER_MODAL_CANCEL_ID: &str = "bulk-order-cancel";
pub const ORDER_MODAL_SAVE_ID: &str = "bulk-order-save";
pub const ORDER_MODAL_RESULT_SELECTOR: &str = "bulk-order-result";
pub const FAVORITE_FAILED_SELECTOR: &str = "bulk-favorite-failed";
pub const TAG_LOAD_FAILED_SELECTOR: &str = "bulk-tag-load-failed";
pub const TAG_SAVE_FAILED_SELECTOR: &str = "bulk-tag-save-failed";
pub const GROUP_CONFLICT_SELECTOR: &str = "bulk-group-conflict";
pub const GROUP_FAILED_SELECTOR: &str = "bulk-group-failed";
/// The category switch of the tag field (plan "tags v2"): the row, and in it the
/// segmented control (up to four categories) or the list's button, the list and its
/// options (`bulk-tag-category-option:none`, `bulk-tag-category-option:<id>`).
pub const CATEGORY_SWITCH_SELECTOR: &str = "bulk-tag-category";
pub const CATEGORY_BUTTON_ID: &str = "bulk-tag-category-button";
pub const CATEGORY_LIST_SELECTOR: &str = "bulk-tag-category-list";
/// How many options the category list shows before it scrolls.
pub const CATEGORY_LIST_ROWS: usize = 10;
/// The list's height cap: the rows (32 px buttons, 2 px apart), its 4 px padding and
/// its 1 px border.
const CATEGORY_LIST_MAX_HEIGHT: f32 = CATEGORY_LIST_ROWS as f32 * 32.0
    + (CATEGORY_LIST_ROWS - 1) as f32 * 2.0
    + 2.0 * 4.0
    + 2.0 * 1.0;
/// Width cap for the >4 category dropdown popover (aligned with Precision Studio popover
/// widths so long category names truncate cleanly instead of overflowing the 640 px dock).
pub const CATEGORY_LIST_MAX_WIDTH: f32 = 260.0;

/// The element id and debug selector of an option of the category list; also the
/// value of a segment of the segmented switch without the prefix.
pub fn category_option_id(category: Option<i64>) -> SharedString {
    format!("bulk-tag-category-option:{}", category_value(category)).into()
}

/// The value of the category switch's segment for `category`: `none` or the ID.
pub fn category_value(category: Option<i64>) -> SharedString {
    match category {
        None => "none".into(),
        Some(id) => id.to_string().into(),
    }
}

fn category_of_value(value: &str) -> Option<i64> {
    value.parse().ok()
}

pub use board::{
    grid_selector, handle_selector, insertion_line_selector, name_selector, tile_selector,
};

/// The arrow, Home and End keys of the tablist and the arrow keys of an order grip.
/// Both contexts lie inside the gallery's, whose own bindings of these keys scroll the
/// grid; the deeper context wins.
pub fn key_bindings() -> Vec<KeyBinding> {
    let tab = Some(TAB_KEY_CONTEXT);
    let handle = Some(HANDLE_KEY_CONTEXT);
    vec![
        KeyBinding::new("right", TabNext, tab),
        KeyBinding::new("left", TabPrevious, tab),
        KeyBinding::new("home", TabFirst, tab),
        KeyBinding::new("end", TabLast, tab),
        KeyBinding::new("left", MoveLeft, handle),
        KeyBinding::new("right", MoveRight, handle),
        KeyBinding::new("up", MoveUp, handle),
        KeyBinding::new("down", MoveDown, handle),
    ]
}

/// Binds the dock's keys. Part of `views::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

/// What the tag editor was last given: its props are rebuilt only when one of these
/// changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct EditorStamp {
    tags: Vec<String>,
    loading: bool,
    empty: bool,
    disabled: bool,
    removable: bool,
    language: Option<Language>,
    /// The category the field works in.
    category: Option<i64>,
    /// Tab and Shift+Tab in the field switch the category: there are categories.
    tab_cycles: bool,
}

/// Structural layout mode of the bulk dock: any change between modes animates the
/// dock's outer box smoothly (`150ms ease-out` when growing, `110ms ease-in` when
/// shrinking; `0ms` under reduced motion).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DockMode {
    expanded: bool,
    tab: DockTab,
    tall: bool,
    /// Inline order-board height bucket: `0` without an inline board, row count when
    /// it fits naturally, or `u32::MAX` once capped at `tall_height`.
    board_bucket: u32,
}

/// Which region receives a non-interactive surface veil while a dock transition runs
/// (keeps outer shadows intact at full opacity on the dock and all descendants).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DockVeil {
    None,
    Whole,
    Panel,
}

/// Active size transition between two [`DockMode`]s.
#[derive(Debug, Clone, Copy)]
struct DockTransition {
    from_size: (f32, f32),
    target_size: Option<(f32, f32)>,
    started_at: Instant,
    duration: Duration,
    easing: CubicBezier,
    veil: DockVeil,
}

impl DockTransition {
    fn current_size(&self, now: Instant, measured: Option<Size<Pixels>>) -> Option<(f32, f32)> {
        let target = self
            .target_size
            .or_else(|| measured.map(|size| (f32::from(size.width), f32::from(size.height))));
        let raw = if self.duration.is_zero() {
            1.0
        } else {
            (now.saturating_duration_since(self.started_at).as_secs_f32()
                / self.duration.as_secs_f32())
            .clamp(0.0, 1.0)
        };
        let eased = self.easing.sample(raw);
        match target {
            Some((to_w, to_h)) => Some((
                self.from_size.0 + (to_w - self.from_size.0) * eased,
                self.from_size.1 + (to_h - self.from_size.1) * eased,
            )),
            None => Some(self.from_size),
        }
    }
}

/// Outer `1px` border on each side of the bulk dock card.
const DOCK_BORDER_PX: f32 = dock_layout::BORDER_PX;

pub struct BulkDock {
    runtime: Entity<Runtime>,
    thumbnails: Entity<Thumbnails>,
    dock: Dock,
    editor: Entity<TagEditor>,
    editor_stamp: EditorStamp,
    /// The tag draft the editor's field was last known to show.
    seen_draft: String,
    /// The category switch with up to four categories, and the options it was last
    /// given (with the language of their labels).
    category_control: Entity<SegmentedControl>,
    category_options: (Vec<(Option<i64>, String)>, Option<Language>),
    /// The open list of the category switch with more than four categories.
    category_layer: Option<LayerId>,
    /// Popover open/close animation for the >4 category dropdown (`130ms`/`90ms`, `+4px -> 0`).
    category_presence: ModalPresence,
    category_started: Instant,
    category_timer: Option<Task<()>>,
    /// The scroll state of that list, which shows at most [`CATEGORY_LIST_ROWS`] options.
    category_scroll: ScrollArea,
    /// A tab stop per option of the open list, and the subscriptions that bring a
    /// focused option into view; both are emptied when the list closes.
    category_focus: Vec<FocusHandle>,
    category_focus_subscriptions: Vec<Subscription>,
    /// Where the last press outside the open category list closed it. The button's own
    /// mouse down turns it into `press_closed_category_list`, so the click that follows
    /// the press does not open the list again.
    category_closed_at: Option<Point<Pixels>>,
    /// The current press on the category button closed the open list.
    press_closed_category_list: bool,
    group_key: Entity<TextInput>,
    modal: Entity<ModalState>,
    /// The key and the order the larger view showed while it was open: its closing
    /// frame keeps them.
    modal_frame: (String, Vec<i64>),
    tab_focus: [FocusHandle; 2],
    /// "Sort in larger view": the focus goes back to it when the larger view closes.
    open_modal_focus: FocusHandle,
    /// The `×` exit-mode button on the collapsed `0`-selected chip.
    exit_mode_focus: FocusHandle,
    inline: BoardState,
    larger: BoardState,
    /// The scroll state of the expanded dock, which scrolls when the window is too low
    /// for it.
    surface_scroll: ScrollArea,
    /// The order tiles the frame being built draws: their thumbnails are asked for.
    board_tiles: Vec<TileRequest>,
    /// The size of the gallery's viewport, which the dock's own size follows.
    viewport: Option<Size<Pixels>>,
    /// What stands for the page's body: the focus of the gallery's grid, which a press
    /// on a part of the dock that cannot be focused gives the focus to.
    body_focus: FocusHandle,
    /// Container focus handle tracked on the dock's surface so collapsing from expanded
    /// (`>0` selection) back to the `0-sel` chip returns focus cleanly to `body_focus`.
    dock_focus: FocusHandle,
    language: Language,
    /// The dock steps of a comparison scenario that are still to be made.
    scripted: Option<ScenarioDock>,
    /// Last observed structural mode (`expanded`, `tab`, `tall`) for smooth size transitions.
    last_mode: Option<DockMode>,
    /// Last laid-out content size (inside the dock's 1px border) measured by `canvas`.
    measured_content: Rc<Cell<Option<Size<Pixels>>>>,
    /// Active size transition (`None` at rest — zero animation frames).
    transition: Option<DockTransition>,
    /// Mount/unmount presence state supplied by `GalleryView` (drives `fading_shadows`
    /// and disables selectors/interaction while sliding out on Bulk Mode OFF).
    mount_open: bool,
    mount_opacity: f32,
    _subscriptions: Vec<Subscription>,
}

impl BulkDock {
    /// `body_focus` is the focus of the gallery's grid, inside the gallery's key
    /// context and outside the dock.
    pub fn new(
        runtime: Entity<Runtime>,
        body_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (i18n, language, thumbnails) = {
            let runtime = runtime.read(cx);
            (
                runtime.i18n(),
                runtime.model().language(),
                runtime.thumbnails().clone(),
            )
        };
        let editor = cx.new(|cx| {
            TagEditor::new(
                runtime.clone(),
                TagEditorProps {
                    variant: TagEditorVariant::Bulk,
                    placement: SuggestionPlacement::Above,
                    disabled: true,
                    scope: Some(TagCategoryFilter::Uncategorized),
                    ..TagEditorProps::default()
                },
                window,
                cx,
            )
        });
        let group_key = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            input.set_chrome(FieldChrome::Boxed, cx);
            input.set_height(Some(group::INPUT_HEIGHT), cx);
            input.set_placeholder(i18n.t("bulk.groupModal.groupKeyPlaceholder"), cx);
            input.set_label(i18n.t("bulk.groupModal.groupKeyAria"), cx);
            input
        });
        let open_modal_focus = cx.focus_handle().tab_stop(true);
        let modal = cx.new(|cx| {
            let mut modal = ModalState::new(cx);
            modal.set_restore_focus(Some(open_modal_focus.clone()));
            modal
        });
        let category_control = cx.new(|cx| {
            SegmentedControl::new(
                i18n.t("bulk.tagCategory.label"),
                Vec::new(),
                Some(category_value(None)),
                cx,
            )
        });
        let subscriptions = vec![
            cx.subscribe_in(&category_control, window, |this, _, event, window, cx| {
                let SegmentedEvent::Change(value) = event;
                this.select_category(category_of_value(value), window, cx);
            }),
            cx.subscribe_in(&editor, window, |this, _, event, window, cx| {
                this.editor_event(event, window, cx)
            }),
            cx.subscribe_in(&group_key, window, |this, input, event, window, cx| {
                if *event != TextInputEvent::Changed {
                    return;
                }
                let text = input.read(cx).text().to_owned();
                let effects = this.with_view(cx, |dock, view| {
                    (text != view.group_key_draft()).then(|| dock.set_group_key(text))
                });
                this.run(effects.unwrap_or_default(), window, cx);
            }),
            cx.subscribe_in(&modal, window, |this, _, event, window, cx| {
                if *event == ModalEvent::Dismiss {
                    this.with_view(cx, |dock, view| dock.close_order_modal(view));
                    this.sync(window, cx);
                }
            }),
            cx.observe_in(&runtime, window, |this, _, window, cx| {
                this.sync(window, cx)
            }),
            // A picture of an order tile arrived.
            cx.observe(&thumbnails, |_, thumbnails, cx| {
                if thumbnails.read(cx).has_board_demand() {
                    cx.notify();
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.cancel_drags(cx);
                }
            }),
        ];
        // The boards go with the dock: their thumbnails are no longer asked for. An open
        // category list leaves no layer behind, and the inert flag is cleared on release.
        cx.on_release(|this: &mut Self, cx| {
            layers::set_inert(&this.dock_focus, false, cx);
            this.thumbnails
                .update(cx, |thumbnails, _| thumbnails.sync_board(Vec::new()));
            if let Some(layer) = this.category_layer.take() {
                layers::forget(layer, cx);
            }
        })
        .detach();
        let mut dock = Self {
            runtime,
            thumbnails,
            dock: Dock::new(),
            editor,
            editor_stamp: EditorStamp::default(),
            seen_draft: String::new(),
            category_control,
            category_options: (Vec::new(), None),
            category_layer: None,
            category_presence: ModalPresence::new(
                false,
                effective_reduce_motion(cx),
                ModalMotion::POPOVER,
                Duration::ZERO,
            ),
            category_started: cx.background_executor().now(),
            category_timer: None,
            category_scroll: ScrollArea::new(),
            category_focus: Vec::new(),
            category_focus_subscriptions: Vec::new(),
            category_closed_at: None,
            press_closed_category_list: false,
            group_key,
            modal,
            modal_frame: (String::new(), Vec::new()),
            tab_focus: [
                cx.focus_handle().tab_stop(true),
                cx.focus_handle().tab_stop(false),
            ],
            open_modal_focus,
            exit_mode_focus: cx.focus_handle().tab_stop(true),
            inline: BoardState::new(),
            larger: BoardState::new(),
            surface_scroll: ScrollArea::new(),
            board_tiles: Vec::new(),
            viewport: None,
            body_focus,
            dock_focus: cx.focus_handle(),
            language,
            scripted: None,
            last_mode: None,
            measured_content: Rc::default(),
            transition: None,
            mount_open: true,
            mount_opacity: 1.0,
            _subscriptions: subscriptions,
        };
        dock.sync(window, cx);
        dock
    }

    /// Whether the bulk dock is currently animating a size transition.
    pub fn is_animating(&self) -> bool {
        self.transition.is_some()
    }

    /// Updates mount/unmount opacity and logical openness supplied by `GalleryView`.
    /// When closing (`open` flips to `false`), moves focus back to `body_focus` if the
    /// dock subtree is focused and marks `dock_focus` inert for Tab traversal; clears
    /// inert when reopened.
    pub fn set_mount_state(
        &mut self,
        open: bool,
        opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_open = self.mount_open;
        self.mount_open = open;
        self.mount_opacity = opacity.clamp(0.0, 1.0);
        if was_open != open {
            layers::set_inert(&self.dock_focus, !open, cx);
            if !open {
                self.close_category_list(window, cx);
                self.cancel_drags(cx);
                if self.dock_focus.contains_focused(window, cx) {
                    window.focus(&self.body_focus, cx);
                }
            }
            cx.notify();
        }
    }

    fn category_now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.category_started)
    }

    /// Whether the >4 category dropdown popover is currently animating in or out.
    pub fn category_list_animating(&self, cx: &App) -> bool {
        self.category_presence.is_present()
            && !self.category_presence.is_settled(self.category_now(cx))
    }

    /// Whether the >4 category dropdown popover is currently drawn (open or fading out).
    pub fn category_list_present(&self) -> bool {
        self.category_presence.is_present()
    }

    fn sync_category_presence(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.category_now(cx);
        self.category_presence
            .set_reduced_motion(effective_reduce_motion(cx));
        if let Some((generation, duration)) = self.category_presence.set_open(open, now) {
            hooks::busy_for(Busy::UiTransition, duration);
            self.category_timer = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update_in(cx, |view, window, cx| {
                    if view.category_presence.finish(generation) {
                        cx.notify();
                        window.refresh();
                    }
                })
                .ok();
            }));
        }
    }

    /// When the dock collapses (`>0` selection to the `0`-selected chip) while the focus
    /// is inside it, the focused control is no longer drawn: the focus goes to the
    /// gallery's grid, inside the gallery's key context, rather than to the root. Called
    /// before [`Self::sync_transition`] records `mode`, while the previous mode is known.
    fn release_focus_on_collapse(&self, mode: DockMode, window: &mut Window, cx: &mut App) {
        if self.last_mode.is_some_and(|prev| prev.expanded)
            && !mode.expanded
            && self.dock_focus.contains_focused(window, cx)
        {
            window.focus(&self.body_focus, cx);
        }
    }

    /// Detects structural layout transitions (`0 <-> >=1`, `Tags <-> Group & order`,
    /// inline order board `shown.tall`) and starts a smooth size transition with
    /// `Busy::UiTransition` (`150ms ease-out` when growing, `110ms ease-in` when
    /// shrinking; `0ms` under reduced motion).
    fn sync_transition(&mut self, mode: DockMode, cx: &App) {
        let Some(prev) = self.last_mode else {
            self.last_mode = Some(mode);
            return;
        };
        if prev == mode {
            return;
        }
        self.last_mode = Some(mode);
        let now = cx.background_executor().now();
        let current_size = self
            .transition
            .and_then(|tr| tr.current_size(now, self.measured_content.get()))
            .or_else(|| {
                self.measured_content
                    .get()
                    .map(|size| (f32::from(size.width), f32::from(size.height)))
            });
        // Drop the previous mode's measured size so frame 0 captures the new mode's
        // natural target size before interpolating.
        self.measured_content.set(None);
        if effective_reduce_motion(cx) {
            self.transition = None;
            return;
        }
        let Some(from_size) = current_size else {
            self.transition = None;
            return;
        };
        let growing = if prev.expanded != mode.expanded {
            mode.expanded
        } else if prev.tall != mode.tall {
            mode.tall
        } else if prev.board_bucket != mode.board_bucket {
            mode.board_bucket > prev.board_bucket
        } else {
            mode.tab == DockTab::Group
        };
        let (duration, easing) = if growing {
            (MOTION.durations.panel, MOTION.easings.out)
        } else {
            (MOTION.durations.snappy, MOTION.easings.ease_in)
        };
        let veil = if prev.expanded != mode.expanded {
            DockVeil::Whole
        } else if prev.tab != mode.tab {
            DockVeil::Panel
        } else {
            DockVeil::None
        };
        self.transition = Some(DockTransition {
            from_size,
            target_size: None,
            started_at: now,
            duration,
            easing,
            veil,
        });
        hooks::busy_for(Busy::UiTransition, duration);
    }

    /// Samples the active dock size transition for this frame. Returns
    /// `Some((content_width, content_height, veil, veil_opacity))` while animating and
    /// schedules the next frame; clears the transition and returns `None` once settled
    /// (zero frames at rest).
    fn sample_transition(
        &mut self,
        now: Instant,
        window: &mut Window,
        cx: &App,
    ) -> Option<(f32, f32, DockVeil, f32)> {
        if effective_reduce_motion(cx) {
            self.transition = None;
            return None;
        }
        let mut tr = self.transition?;
        if let Some(measured) = self.measured_content.get() {
            tr.target_size = Some((f32::from(measured.width), f32::from(measured.height)));
        }
        let raw = if tr.duration.is_zero() {
            1.0
        } else {
            (now.saturating_duration_since(tr.started_at).as_secs_f32() / tr.duration.as_secs_f32())
                .clamp(0.0, 1.0)
        };
        if raw >= 1.0 {
            self.transition = None;
            return None;
        }
        self.transition = Some(tr);
        let eased = tr.easing.sample(raw);
        let (cur_w, cur_h) = match tr.target_size {
            Some((to_w, to_h)) => (
                tr.from_size.0 + (to_w - tr.from_size.0) * eased,
                tr.from_size.1 + (to_h - tr.from_size.1) * eased,
            ),
            None => tr.from_size,
        };
        window.request_animation_frame();
        Some((cur_w, cur_h, tr.veil, (1.0 - eased).clamp(0.0, 1.0)))
    }

    /// The dock's own state: the tab, the drafts, the larger view.
    pub fn dock(&self) -> &Dock {
        &self.dock
    }

    /// The tag editor of the header row.
    pub fn editor(&self) -> &Entity<TagEditor> {
        &self.editor
    }

    /// The segmented category switch (shown with one to four categories).
    pub fn category_control(&self) -> &Entity<SegmentedControl> {
        &self.category_control
    }

    /// The position of the option of the open category list that has the focus.
    pub fn category_option_focused(&self, window: &Window) -> Option<usize> {
        self.category_focus
            .iter()
            .position(|handle| handle.is_focused(window))
    }

    /// Whether the list of the category switch (more than four categories) is open.
    pub fn category_list_open(&self) -> bool {
        self.category_layer.is_some()
    }

    /// The category switch: the tag field suggests from `category` and creates new
    /// names in it; an open list closes.
    pub fn select_category(
        &mut self,
        category: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dock.select_tag_category(category);
        self.close_category_list(window, cx);
        self.apply(window, cx);
        cx.notify();
    }

    /// A press outside the open list closes it and remembers where, for the button.
    fn press_out_of_category_list(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.category_layer.is_some() {
            self.category_closed_at = Some(event.position);
        }
        self.close_category_list(window, cx);
    }

    /// A press on the category button: the list's press-out handler runs first (capture
    /// phase), so a press it closed the list with is the one recorded there.
    fn press_category_button(&mut self, event: &MouseDownEvent) {
        self.press_closed_category_list = self.category_closed_at.take() == Some(event.position);
    }

    /// A click on the category button opens or closes the list; one whose press
    /// already closed the list leaves it closed.
    fn click_category_button(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, ClickEvent::Mouse(_))
            && std::mem::take(&mut self.press_closed_category_list)
        {
            return;
        }
        self.toggle_category_list(window, cx);
    }

    fn toggle_category_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.category_layer.is_some() {
            self.close_category_list(window, cx);
            return;
        }
        let view = cx.entity().downgrade();
        let count = self.category_options.0.len();
        self.category_focus = (0..count)
            .map(|_| cx.focus_handle().tab_stop(true))
            .collect();
        self.category_focus_subscriptions = self
            .category_focus
            .iter()
            .enumerate()
            .map(|(index, handle)| {
                cx.on_focus(handle, window, move |this, _, cx| {
                    this.category_scroll.handle.scroll_to_item(index);
                    cx.notify();
                })
            })
            .collect();
        // The chosen category is in view when the list opens.
        let current = self.dock.tag_category();
        if let Some(index) = self
            .category_options
            .0
            .iter()
            .position(|(category, _)| *category == current)
        {
            self.category_scroll.handle.scroll_to_item(index);
        }
        self.category_layer = Some(layers::register(
            LayerOptions::nonmodal(move |window, cx| {
                view.update(cx, |view, cx| view.close_category_list(window, cx))
                    .ok();
            }),
            window,
            cx,
        ));
        // The list is drawn deferred, so its stops come last in the window's tab order and
        // Tab from the button would skip it: the focus goes into the list, to the chosen
        // option, and Tab and Shift+Tab walk the options from there. Closing the list gives
        // the focus back to what had it (`layers::release`).
        let current_handle = self
            .category_options
            .0
            .iter()
            .position(|(category, _)| *category == current)
            .and_then(|index| self.category_focus.get(index));
        if let Some(handle) = current_handle {
            window.focus(handle, cx);
        }
        self.sync_category_presence(true, window, cx);
        cx.notify();
    }

    fn close_category_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(layer) = self.category_layer.take() {
            self.category_focus.clear();
            self.category_focus_subscriptions.clear();
            layers::release(layer, None, window, cx);
            self.sync_category_presence(false, window, cx);
            cx.notify();
        }
    }

    /// The group key field of the group tab.
    pub fn group_key_input(&self) -> &Entity<TextInput> {
        &self.group_key
    }

    /// The scroll state of the expanded dock, with its bar.
    pub fn surface_scroll(&self) -> &ScrollArea {
        &self.surface_scroll
    }

    /// The scroll state and the overlay bar of an order board.
    pub fn board_scroll(&self, larger: bool) -> (&gpui::ScrollHandle, &OverlayScrollbar) {
        let board = if larger { &self.larger } else { &self.inline };
        (&board.scroll, &board.scroll_bar)
    }

    /// The state of the larger order view's dialog.
    pub fn order_modal(&self) -> &Entity<ModalState> {
        &self.modal
    }

    /// The focus handle of a tab button.
    pub fn tab_focus(&self, tab: DockTab) -> &FocusHandle {
        &self.tab_focus[tab.index()]
    }

    /// The focus handle of "Sort in larger view", which gets the focus back when the
    /// larger view closes.
    pub fn open_order_modal_focus(&self) -> &FocusHandle {
        &self.open_modal_focus
    }

    /// The focus handle of the `×` exit-mode button on the collapsed `0`-selected chip.
    pub fn exit_mode_focus(&self) -> &FocusHandle {
        &self.exit_mode_focus
    }

    /// Whether the window's focus currently lies inside the dock's focus subtree.
    pub fn contains_focused(&self, window: &Window, cx: &App) -> bool {
        self.dock_focus.contains_focused(window, cx)
    }

    /// The focus handle of the grip of `asset_id` in the inline board (`larger`: in the
    /// larger view), once its tile was drawn.
    pub fn handle_focus(&self, larger: bool, asset_id: i64) -> Option<&FocusHandle> {
        let state = if larger { &self.larger } else { &self.inline };
        state.handles.get(&asset_id)
    }

    /// The gallery's viewport was laid out at `size`.
    pub fn set_viewport(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        if self.viewport != Some(size) {
            self.viewport = Some(size);
            cx.notify();
        }
    }

    fn send(&self, input: RuntimeInput, cx: &mut Context<Self>) {
        self.runtime
            .update(cx, |runtime, cx| runtime.send(input, cx));
    }

    /// Runs `f` with the dock's state and what the bulk model shows now.
    fn with_view<R>(&mut self, cx: &App, f: impl FnOnce(&mut Dock, &BulkView<'_>) -> R) -> R {
        let runtime = self.runtime.read(cx);
        let view = runtime.model().bulk();
        f(&mut self.dock, &view)
    }

    fn run(&mut self, effects: Vec<DockEffect>, window: &mut Window, cx: &mut Context<Self>) {
        for effect in effects {
            match effect {
                DockEffect::Bulk(command) => self.send(RuntimeInput::bulk(command), cx),
                DockEffect::Selection(input) => self.send(RuntimeInput::Selection(input), cx),
                // A comparison scenario shows what a capture of the Tauri window shows,
                // and that has no focus ring and no caret.
                DockEffect::FocusTagInput if self.scripted.is_some() => {}
                DockEffect::FocusTagInput => {
                    // One frame later, when the field is drawn enabled again; not at
                    // all when the selection changed or the field is disabled by then.
                    let key = self.runtime.read(cx).model().selection().key();
                    cx.on_next_frame(window, move |this, window, cx| {
                        let due = this.with_view(cx, |_, view| {
                            view.selection_key() == key && !Dock::tag_controls_disabled(view)
                        });
                        if due {
                            let focus = this.editor.focus_handle(cx);
                            window.focus(&focus, cx);
                        }
                    });
                }
                DockEffect::FocusTab(tab) => window.focus(&self.tab_focus[tab.index()], cx),
            }
        }
        cx.notify();
    }

    fn editor_event(
        &mut self,
        event: &TagEditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let effects = match event {
            TagEditorEvent::DraftChanged(text) => {
                self.seen_draft.clone_from(text);
                self.dock.set_tag_draft(text.clone());
                Vec::new()
            }
            TagEditorEvent::AddTag(tag) => self.with_view(cx, |dock, view| dock.add_tag(tag, view)),
            TagEditorEvent::RemoveTag(tag) => self.dock.remove_tag(tag),
            TagEditorEvent::CycleScope { forward } => {
                // As a choice on the switch: the field's scope follows in `apply`, so an
                // open suggestion list searches again in the new category.
                let categories: Vec<i64> = {
                    let runtime = self.runtime.read(cx);
                    let vocabulary = runtime.model().library().vocabulary();
                    vocabulary
                        .categories()
                        .iter()
                        .map(|category| category.id)
                        .collect()
                };
                if self.dock.cycle_tag_category(*forward, &categories) {
                    self.close_category_list(window, cx);
                }
                Vec::new()
            }
        };
        self.run(effects, window, cx);
        self.apply(window, cx);
    }

    /// Brings the dock in line with the runtime: the model's answers, then what the
    /// child entities show.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let events = self
            .runtime
            .update(cx, |runtime, _| runtime.take_bulk_events());
        let mut effects = self.with_view(cx, |dock, view| dock.sync(view, &events));
        effects.extend(self.scripted_steps(cx));
        self.apply(window, cx);
        self.run(effects, window, cx);
    }

    /// The dock steps of a comparison scenario, made as its Tauri steps make them: the
    /// tag, the tab and the group key at once, the larger view once the inline board
    /// is there.
    fn scripted_steps(&mut self, cx: &mut Context<Self>) -> Vec<DockEffect> {
        let mut effects = Vec::new();
        if self.scripted.is_none() {
            let Some(script) = self
                .runtime
                .update(cx, |runtime, _| runtime.take_scripted_dock())
            else {
                return effects;
            };
            self.scripted = Some(script);
            if let Some(tag) = script.tag {
                effects.extend(self.with_view(cx, |dock, view| dock.add_tag(tag, view)));
            }
            self.dock.select_tab(script.tab);
            if let Some(key) = script.group_key {
                effects.extend(self.dock.set_group_key(key.to_owned()));
            }
        }
        match self.scripted {
            Some(script) if script.order_modal => {
                let opened = self.with_view(cx, |dock, view| {
                    let ready =
                        Dock::has_order_panel(view) && !Dock::open_order_modal_disabled(view);
                    if ready {
                        dock.open_order_modal(view);
                    }
                    ready
                });
                if opened {
                    self.scripted = Some(ScenarioDock {
                        order_modal: false,
                        ..script
                    });
                    // Opening changed what the dock derives: look again.
                    effects.extend(self.with_view(cx, |dock, view| dock.sync(view, &[])));
                }
            }
            _ => {}
        }
        effects
    }

    /// Gives the segmented category switch the categories (`None` first: the tags
    /// without one) and the dock's choice.
    fn apply_category_switch(
        &mut self,
        i18n: I18n<'static>,
        language: Language,
        cx: &mut Context<Self>,
    ) {
        let options: Vec<(Option<i64>, String)> = {
            let runtime = self.runtime.read(cx);
            let categories = runtime.model().library().vocabulary().categories();
            std::iter::once((None, i18n.t("bulk.tagCategory.none")))
                .chain(
                    categories
                        .iter()
                        .map(|category| (Some(category.id), category.name.clone())),
                )
                .collect()
        };
        let value = category_value(self.dock.tag_category());
        let stamp = (options, Some(language));
        let changed = stamp != self.category_options;
        if changed {
            self.category_options = stamp;
        }
        let options = changed.then(|| {
            self.category_options
                .0
                .iter()
                .map(|(category, label)| {
                    SegmentedOption::new(category_value(*category), label.clone())
                })
                .collect::<Vec<_>>()
        });
        self.category_control.update(cx, |control, cx| {
            if let Some(options) = options {
                control.set_label(i18n.t("bulk.tagCategory.label"), cx);
                control.set_options(options, cx);
            }
            control.set_value(Some(value), cx);
        });
    }

    /// The category switch under the tag field: nothing without categories, the
    /// segmented control for up to four, a button with a list for more.
    fn category_switch(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let options = &self.category_options.0;
        let switch = CategorySwitch::for_count(options.len().saturating_sub(1));
        if switch == CategorySwitch::None {
            return None;
        }
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let label = i18n.t("bulk.tagCategory.label");
        let mount_open = self.mount_open;
        let row = div()
            .id(CATEGORY_SWITCH_SELECTOR)
            .when(mount_open, |el| {
                el.debug_selector(|| CATEGORY_SWITCH_SELECTOR.to_owned())
            })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(header::GAP))
            .text_size(px(TYPOGRAPHY.label_sm.size))
            .text_color(color(roles.text_secondary))
            .child(label.clone());
        if switch == CategorySwitch::Segmented {
            let focus_handle = {
                let control = self.category_control.read(cx);
                control
                    .selected()
                    .and_then(|index| control.focus_handle(index).cloned())
            };
            let mut opts = TooltipOptions::new(TooltipPlacement::Top);
            if let Some(handle) = focus_handle {
                opts = opts.focus_handle(handle);
            }
            return Some(
                row.child(hooks::target(
                    Target::Control("bulk-category-switch"),
                    div()
                        .id("bulk-category-segmented")
                        .tooltip_with_options(
                            TooltipContent::tier2(
                                i18n.t("tooltips.tagCategory"),
                                i18n.t("tooltips.tagCategoryHint"),
                            ),
                            opts,
                            cx,
                        )
                        .child(self.category_control.clone()),
                ))
                .into_any_element(),
            );
        }
        let current = self.dock.tag_category();
        let current_label = options
            .iter()
            .find(|(category, _)| *category == current)
            .map_or_else(String::new, |(_, label)| label.clone());
        let open = self.category_layer.is_some();
        let mut button = Button::new(CATEGORY_BUTTON_ID, current_label)
            .variant(ButtonVariant::Ghost)
            .truncate(true)
            .max_width(CATEGORY_LIST_MAX_WIDTH)
            .inert(!mount_open)
            .tooltip_content(TooltipContent::tier2(
                i18n.t("tooltips.tagCategory"),
                i18n.t("tooltips.tagCategoryHint"),
            ))
            .tooltip_placement(TooltipPlacement::Top)
            .theme(theme);
        if mount_open {
            button = button
                .debug_selector(CATEGORY_BUTTON_ID)
                .on_click(cx.listener(|this, event, window, cx| {
                    if this.mount_open {
                        this.click_category_button(event, window, cx);
                    }
                }));
        }
        let list = self.category_presence.is_present().then(|| {
            let now = self.category_now(cx);
            let opacity = self.category_presence.opacity(now);
            let offset_y = self.category_presence.translate_y(now);
            if !self.category_presence.is_settled(now) {
                window.request_animation_frame();
            }
            let focus = &self.category_focus;
            let options = options
                .iter()
                .enumerate()
                .map(|(index, (category, label))| {
                    let category = *category;
                    let mut button = Button::new(category_option_id(category), label.clone())
                        .variant(ButtonVariant::Ghost)
                        .theme(theme)
                        .full_width(true)
                        .truncate(true)
                        .pressed(category == current)
                        .tooltip_content(TooltipContent::tier1(label.clone()))
                        .tooltip_placement(TooltipPlacement::Right)
                        .inert(!open);
                    if open {
                        if let Some(handle) = focus.get(index) {
                            button = button.track_focus(handle);
                        }
                        button = button
                            .debug_selector(category_option_id(category))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_category(category, window, cx)
                            }));
                    }
                    hooks::target(
                        Target::Control(&format!(
                            "bulk-category-option-{}",
                            category_value(category)
                        )),
                        button,
                    )
                });
            // Above the field, as its suggestions: the dock sits at the window's foot. The
            // list hangs from the button's top-left corner, so it never covers the button.
            div().absolute().top_0().left_0().child(
                deferred(
                    anchored()
                        .anchor(gpui::Anchor::BottomLeft)
                        .snap_to_window()
                        .child(
                            div()
                                .id(CATEGORY_LIST_SELECTOR)
                                .when(open, |el| {
                                    el.debug_selector(|| CATEGORY_LIST_SELECTOR.to_owned())
                                        .occlude()
                                        .on_mouse_down_out(cx.listener(
                                            |this, event, window, cx| {
                                                this.press_out_of_category_list(event, window, cx)
                                            },
                                        ))
                                })
                                .role(Role::ListBox)
                                .aria_label(SharedString::from(label))
                                .relative()
                                .when(offset_y != 0.0, |el| el.top(px(offset_y)))
                                .opacity(opacity)
                                .track_scroll(&self.category_scroll.handle)
                                .overflow_x_hidden()
                                .overflow_y_scroll()
                                .max_h(px(CATEGORY_LIST_MAX_HEIGHT))
                                .max_w(px(CATEGORY_LIST_MAX_WIDTH))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .p(px(4.0))
                                .rounded(px(RADII.md))
                                .border_1()
                                .border_color(color(roles.border_subtle))
                                .bg(color(roles.bg_elevated))
                                .shadow(fading_shadows(
                                    tokens.shadows.md,
                                    roles.bg_elevated,
                                    opacity,
                                ))
                                .font_family(fonts::SANS)
                                .children(options)
                                .child(self.category_scroll.bar_element()),
                        ),
                )
                .with_priority(crate::ui::layers::priority::POPOVER),
            )
        });
        Some(
            row.child(
                div()
                    .relative()
                    .child(
                        div()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event, _, _| this.press_category_button(event)),
                            )
                            .child(hooks::target(
                                Target::Control("bulk-category-button"),
                                button,
                            )),
                    )
                    .children(list),
            )
            .into_any_element(),
        )
    }

    /// Gives the tag editor, the group key field and the larger view's dialog what the
    /// model and the dock say now.
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (i18n, language) = {
            let runtime = self.runtime.read(cx);
            (runtime.i18n(), runtime.model().language())
        };
        let language_changed = std::mem::replace(&mut self.language, language) != language;

        let (viewport_width, viewport_height) = self
            .viewport
            .map(|size| (f32::from(size.width), f32::from(size.height)))
            .unwrap_or_else(|| {
                let size = window.viewport_size();
                (f32::from(size.width), f32::from(size.height))
            });
        let (mode, stamp, group_draft, group_disabled, modal_open, modal_blocked) =
            self.with_view(cx, |dock, view| {
                let mode = view.tag_mode();
                let tall = dock.tall(view);
                let (_, board_bucket) = dock_layout::inline_board_sizing(
                    dock.inline_order().len(),
                    tall,
                    viewport_width,
                    viewport_height,
                );
                (
                    DockMode {
                        expanded: Dock::expanded(view),
                        tab: dock.tab(),
                        tall,
                        board_bucket,
                    },
                    EditorStamp {
                        tags: Dock::displayed_tags(view).to_vec(),
                        loading: view.tag_details_loading(),
                        empty: mode == TagMode::None,
                        disabled: Dock::tag_controls_disabled(view),
                        removable: mode == TagMode::Single,
                        language: Some(language),
                        category: dock.tag_category(),
                        tab_cycles: !view.library.vocabulary().categories().is_empty(),
                    },
                    view.group_key_draft().to_owned(),
                    Dock::group_controls_disabled(view),
                    dock.order_modal_open(view),
                    dock.modal_locked(view),
                )
            });
        self.release_focus_on_collapse(mode, window, cx);
        self.sync_transition(mode, cx);

        if stamp != self.editor_stamp {
            let remove_i18n = i18n;
            let props = TagEditorProps {
                leading_icon: None,
                variant: TagEditorVariant::Bulk,
                tags: stamp.tags.clone(),
                empty_text: stamp
                    .empty
                    .then(|| i18n.t("bulk.panel.selectItemsPrompt").into()),
                loading_text: stamp
                    .loading
                    .then(|| i18n.t("bulk.panel.loadingTags").into()),
                disabled: stamp.disabled,
                input_label: i18n.t("bulk.tagModal.addTag").into(),
                list_label: i18n.t("bulk.tagModal.suggestions").into(),
                placeholder: i18n.t("bulk.tagModal.tagInputPlaceholder").into(),
                remove_label: stamp.removable.then(|| {
                    Rc::new(move |tag: &str| {
                        SharedString::from(remove_i18n.t_with(
                            "bulk.tagModal.removeTagAria",
                            &Params::new().with("tag", tag),
                        ))
                    }) as super::tag_editor::RemoveLabel
                }),
                placement: SuggestionPlacement::Above,
                scope: Some(match stamp.category {
                    None => TagCategoryFilter::Uncategorized,
                    Some(id) => TagCategoryFilter::Category(id),
                }),
                category: None,
                tab_cycles: stamp.tab_cycles,
            };
            self.editor_stamp = stamp;
            self.editor
                .update(cx, |editor, cx| editor.set_props(props, window, cx));
        }
        if self.dock.tag_draft() != self.seen_draft {
            self.seen_draft = self.dock.tag_draft().to_owned();
            let draft = self.seen_draft.clone();
            self.editor
                .update(cx, |editor, cx| editor.set_draft(&draft, window, cx));
        }
        self.apply_category_switch(i18n, language, cx);

        self.group_key.update(cx, |input, cx| {
            if input.text() != group_draft {
                input.set_text(&group_draft, cx);
            }
            input.set_disabled(group_disabled, window, cx);
            if language_changed {
                input.set_placeholder(i18n.t("bulk.groupModal.groupKeyPlaceholder"), cx);
                input.set_label(i18n.t("bulk.groupModal.groupKeyAria"), cx);
            }
        });

        if modal_open {
            self.modal_frame = (group_draft, self.dock.modal_order().to_vec());
        }
        self.modal.update(cx, |modal, cx| {
            modal.set_close_on_escape(!modal_blocked, cx);
            modal.set_close_on_overlay_click(!modal_blocked);
            if modal.is_open() != modal_open {
                modal.set_open(modal_open, window, cx);
            }
        });
        if !modal_open {
            self.larger.drag.cancel();
        }
        cx.notify();
    }

    fn command(&mut self, command: BulkCommand, cx: &mut Context<Self>) {
        self.send(RuntimeInput::bulk(command), cx);
    }

    fn select_tab(&mut self, tab: DockTab, window: &mut Window, cx: &mut Context<Self>) {
        self.dock.select_tab(tab);
        self.sync(window, cx);
    }

    fn tab_key(&mut self, from: DockTab, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let effects = self.dock.tab_key(from, key);
        self.run(effects, window, cx);
        self.sync(window, cx);
    }

    fn alert(
        id: &'static str,
        tone: AlertTone,
        title: Option<String>,
        message: String,
        theme: Theme,
    ) -> Alert {
        let alert = Alert::new(id, message).tone(tone).theme(theme);
        match title {
            Some(title) => alert.title(title),
            None => alert,
        }
    }

    /// The collapsed `0`-selected dock: a compact `36px` pill (`Select items · 0` + `×`
    /// exit button, `RADII.lg`, `bg_elevated`, `border_strong`).
    fn chip(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let open = self.mount_open;
        let roles = &theme.tokens().roles;
        let mut close = Button::icon(EXIT_MODE_ID, IconName::Close, i18n.t("bulk.dock.closeMode"))
            .size(dock_layout::CHIP_CLOSE_SIZE)
            .icon_size(12.0)
            .transparent(true)
            .owns_pointer(true)
            .inert(!open)
            .tooltip_content(TooltipContent::tier1(i18n.t("bulk.dock.closeMode")))
            .tooltip_placement(TooltipPlacement::Top);
        if open {
            close = close
                .track_focus(&self.exit_mode_focus)
                .debug_selector(EXIT_MODE_ID)
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.mount_open {
                        this.send(RuntimeInput::Selection(SelectionInput::ToggleMode), cx);
                    }
                }));
        }
        div()
            .id(CHIP_SELECTOR)
            .when(open, |el| {
                el.debug_selector(|| CHIP_SELECTOR.to_owned())
                    .tooltip_content(
                        TooltipContent::tier2(
                            i18n.t("tooltips.bulkModeActive"),
                            i18n.t("tooltips.bulkModeActiveHint"),
                        ),
                        TooltipPlacement::Top,
                        cx,
                    )
            })
            .flex()
            .items_center()
            .justify_center()
            .gap(px(dock_layout::CHIP_GAP))
            .h(px(dock_layout::CHIP_HEIGHT))
            .px(px(dock_layout::CHIP_PADDING_X))
            .text_size(px(dock_layout::CHIP_FONT_SIZE))
            .text_color(color(roles.text_secondary))
            .child(
                Icon::new(IconName::BulkActions)
                    .size(dock_layout::CHIP_ICON_SIZE)
                    .color(color(roles.text_secondary)),
            )
            .child(
                div()
                    .whitespace_nowrap()
                    .child(i18n.t("bulk.dock.collapsedHint")),
            )
            .child(
                div()
                    .font_family(fonts::MONO)
                    .text_size(px(TYPOGRAPHY.mono_sm.size))
                    .text_color(color(roles.text_muted))
                    .child("· 0"),
            )
            .child(close)
    }

    /// The counter that clears the selection (`.bulk-dock-count`).
    fn counter(
        &self,
        count: usize,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let roles = &theme.tokens().roles;
        let label = SharedString::from(i18n.t_with(
            "bulk.dock.clearSelectionAria",
            &Params::new().with_count(count as i64),
        ));
        let id = gpui::ElementId::from(CLEAR_ID);
        let focus = keyed_focus_handle(&id, window, cx);
        let focus_visible = focus_visible::ring_shows(&focus, window, cx);
        let disabled = count == 0;
        let inert = !self.mount_open;
        // Hovered, the counter warns as the lightbox's delete button does: the error
        // container with its own text colour, for the count and the cross alike.
        let (hover_fill, hover_text) = (roles.danger_subtle, roles.danger);
        let group = SharedString::from(format!("{CLEAR_ID}-group"));
        // `.bulk-dock-count`: the cross of the counter.
        let cross = Icon::new(IconName::Close)
            .size(header::COUNT_ICON_SIZE)
            .heavy(true)
            .color(color(roles.accent_text));
        // Disabled or inert, the counter has no hover: neither its fill nor its cross reacts.
        let cross = if disabled || inert {
            cross
        } else {
            cross.group_hover_color(group.clone(), color(hover_text))
        };
        let button = div()
            .id(id)
            .when(!disabled && !inert, |button| button.group(group))
            .when(!inert, |button| {
                button.debug_selector(|| CLEAR_ID.to_owned())
            })
            .role(Role::Button)
            .aria_label(label.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(header::COUNT_GAP))
            .h(px(header::COUNT_HEIGHT))
            .min_w(px(header::COUNT_MIN_WIDTH))
            .px(px(header::COUNT_PADDING_X))
            .rounded(px(RADII.sm))
            .border_1()
            // Also while it is disabled, as a tooltip (after `.border_1()` so BorderOutset
            // captures the 1px border width).
            .when(!inert, |button| {
                button.tooltip_with_options(
                    TooltipContent::with_shortcut(label.as_ref(), "Esc"),
                    {
                        let opts = TooltipOptions::new(TooltipPlacement::Top);
                        if disabled {
                            opts
                        } else {
                            opts.focus_handle(focus.clone())
                        }
                    },
                    cx,
                )
            })
            .border_color(color(roles.border_subtle))
            .bg(color(roles.bg_hover))
            .text_color(color(roles.accent_text))
            .font_family(fonts::MONO)
            .text_size(px(header::COUNT_FONT_SIZE))
            .font_weight(weight(TYPOGRAPHY.weight_semibold))
            .child(count.to_string())
            .child(cross);
        if disabled {
            return button
                .opacity(header::COUNT_DISABLED_OPACITY)
                .cursor_not_allowed()
                .into_any_element();
        }
        if inert {
            return button.into_any_element();
        }
        button
            .track_focus(&focus)
            .cursor_pointer()
            .hover(move |style| {
                style
                    .bg(color(hover_fill))
                    .text_color(color(hover_text))
                    .border_color(gpui::transparent_black())
            })
            .when(focus_visible, |button| {
                button.child(focus_ring(
                    FocusRing::base(theme.tokens()),
                    RADII.sm,
                    RingBorder::all(1.0),
                ))
            })
            .on_click(cx.listener(|this, _, window, cx| {
                if !this.mount_open {
                    return;
                }
                let effects = this.dock.clear_selection();
                this.run(effects, window, cx);
            }))
            .into_any_element()
    }

    /// The tablist: the selected tab is its one tab stop.
    fn tablist(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.mount_open;
        let roles = &theme.tokens().roles;
        let selected = self.dock.tab();
        for tab in DockTab::ALL {
            let handle = &mut self.tab_focus[tab.index()];
            *handle = handle.clone().tab_stop(open && tab == selected);
        }
        let keyboard = focus_visible::is_visible(window, cx);
        let buttons = DockTab::ALL.map(|tab| {
            let is_selected = tab == selected;
            let focus = &self.tab_focus[tab.index()];
            let focus_visible = open && keyboard && focus.is_focused(window);
            let text_primary = roles.text_primary;
            hooks::target(
                Target::Button(tab.label_key()),
                div()
                    .id(tab.test_id())
                    .when(open, |el| {
                        el.debug_selector(move || tab.test_id().to_owned())
                    })
                    .role(Role::Tab)
                    .aria_selected(is_selected)
                    .key_context(TAB_KEY_CONTEXT)
                    .when(open, |el| el.track_focus(focus))
                    .relative()
                    .flex_none()
                    .px(px(tabs::PADDING_X))
                    .py(px(tabs::PADDING_Y))
                    .border_b_2()
                    .border_color(if is_selected {
                        color(roles.accent)
                    } else {
                        gpui::transparent_black()
                    })
                    .text_color(color(if is_selected {
                        roles.accent_text
                    } else {
                        roles.text_secondary
                    }))
                    .text_size(px(tabs::FONT_SIZE))
                    .when(open, |button| {
                        button
                            .cursor_pointer()
                            .when(!is_selected, |button| {
                                button.hover(move |style| style.text_color(color(text_primary)))
                            })
                            .when(focus_visible, |button| {
                                // `.bulk-dock-tab` has no radius and a border under it only.
                                button.child(square_focus_ring(
                                    FocusRing::base(theme.tokens()),
                                    RingBorder::bottom(tabs::INDICATOR),
                                ))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.mount_open {
                                    this.select_tab(tab, window, cx);
                                }
                            }))
                            .on_action(cx.listener(move |this, _: &TabNext, window, cx| {
                                if this.mount_open {
                                    this.tab_key(tab, TabKey::Right, window, cx);
                                }
                            }))
                            .on_action(cx.listener(move |this, _: &TabPrevious, window, cx| {
                                if this.mount_open {
                                    this.tab_key(tab, TabKey::Left, window, cx);
                                }
                            }))
                            .on_action(cx.listener(move |this, _: &TabFirst, window, cx| {
                                if this.mount_open {
                                    this.tab_key(tab, TabKey::Home, window, cx);
                                }
                            }))
                            .on_action(cx.listener(move |this, _: &TabLast, window, cx| {
                                if this.mount_open {
                                    this.tab_key(tab, TabKey::End, window, cx);
                                }
                            }))
                    })
                    .child(i18n.t(tab.label_key())),
            )
        });
        let mut select_all = Button::new(SELECT_ALL_ID, i18n.t("bulk.dock.selectAll"))
            .variant(ButtonVariant::Ghost)
            .height(26.0)
            .padding_x(8.0)
            .text_size(TYPOGRAPHY.label_sm.size)
            .inert(!open)
            .tooltip_content(TooltipContent::with_shortcut(
                i18n.t("bulk.dock.selectAll"),
                "Ctrl A",
            ))
            .tooltip_placement(TooltipPlacement::Top);
        if open {
            select_all = select_all
                .debug_selector(SELECT_ALL_ID)
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.mount_open {
                        this.send(
                            RuntimeInput::Selection(SelectionInput::Interact(
                                Interaction::SelectAll,
                            )),
                            cx,
                        );
                    }
                }));
        }
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            // The tablist's own line; the selected tab's line lies on it.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(tabs::RULE))
                    .bg(color(roles.border_subtle)),
            )
            .child(
                div()
                    .id("bulk-dock-tabs")
                    .role(Role::TabList)
                    .aria_label(SharedString::from(i18n.t("bulk.panel.ariaLabel")))
                    .flex()
                    .flex_none()
                    .gap(px(tabs::GAP))
                    .children(buttons),
            )
            .child(select_all)
            .into_any_element()
    }

    /// The feedback of the header's controls, shown on either tab.
    fn feedback(&self, i18n: &I18n<'_>, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let roles = &theme.tokens().roles;
        let (favorite_failed, details_failed, tag_failed, partial) = {
            let runtime = self.runtime.read(cx);
            let view = runtime.model().bulk();
            (
                view.favorite_failed(),
                view.tag_details_failed(),
                view.tag_save_failed(),
                view.partial_result().filter(|partial| partial.is_partial()),
            )
        };
        let save_failed = || Some(i18n.t("bulk.panel.saveFailedTitle"));
        let mut feedback: Vec<AnyElement> = Vec::new();
        if favorite_failed {
            feedback.push(
                Self::alert(
                    FAVORITE_FAILED_SELECTOR,
                    AlertTone::Error,
                    save_failed(),
                    i18n.t("bulk.favorite.failed"),
                    theme,
                )
                .debug_selector(FAVORITE_FAILED_SELECTOR)
                .into_any_element(),
            );
        }
        if self.dock.tag_invalid() {
            feedback.push(
                Self::alert(
                    TAG_INVALID_SELECTOR,
                    AlertTone::Error,
                    None,
                    i18n.t("search.errors.tagInvalidCharacters"),
                    theme,
                )
                .debug_selector(TAG_INVALID_SELECTOR)
                .into_any_element(),
            );
        }
        if details_failed {
            let mut retry_btn = Button::new(RETRY_TAGS_ID, i18n.t("bulk.panel.retryTagDetails"))
                .inert(!self.mount_open);
            if self.mount_open {
                retry_btn = retry_btn
                    .debug_selector(RETRY_TAGS_ID)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.mount_open {
                            this.command(BulkCommand::RetryTagDetails, cx);
                        }
                    }));
            }
            feedback.push(
                Self::alert(
                    TAG_LOAD_FAILED_SELECTOR,
                    AlertTone::Error,
                    Some(i18n.t("bulk.panel.tagLoadFailedTitle")),
                    i18n.t("bulk.panel.tagLoadFailed"),
                    theme,
                )
                .debug_selector(TAG_LOAD_FAILED_SELECTOR)
                .child(retry_btn)
                .into_any_element(),
            );
        }
        if tag_failed {
            feedback.push(
                Self::alert(
                    TAG_SAVE_FAILED_SELECTOR,
                    AlertTone::Error,
                    save_failed(),
                    i18n.t("bulk.panel.tagSaveFailed"),
                    theme,
                )
                .debug_selector(TAG_SAVE_FAILED_SELECTOR)
                .into_any_element(),
            );
        }
        if let Some(partial) = partial {
            feedback.push(
                div()
                    .id(PARTIAL_SELECTOR)
                    .debug_selector(|| PARTIAL_SELECTOR.to_owned())
                    .role(Role::Status)
                    .text_color(color(roles.text_primary))
                    .child(
                        i18n.t_with(
                            "bulk.panel.partialResult",
                            &Params::new()
                                .with("processed", partial.processed)
                                .with("requested", partial.requested),
                        ),
                    )
                    .into_any_element(),
            );
        }
        feedback
    }

    /// The group tab: the key row, its feedback and the inline order board.
    fn group_panel(
        &mut self,
        capped_tall: bool,
        inline_board_height: Option<f32>,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let roles = &theme.tokens().roles;
        struct Shown {
            controls_disabled: bool,
            apply_disabled: bool,
            apply_label: &'static str,
            apply_variant: ButtonVariant,
            prominent_generate: bool,
            conflicting: bool,
            group_failed: bool,
            metadata_loading: bool,
            metadata_failed: bool,
            order_panel: bool,
            modal_open: bool,
            open_disabled: bool,
            order_locked: bool,
        }
        let shown = self.with_view(cx, |dock, view| Shown {
            controls_disabled: Dock::group_controls_disabled(view),
            apply_disabled: Dock::apply_group_disabled(view),
            apply_label: Dock::apply_group_label_key(view),
            apply_variant: Dock::apply_group_variant(view),
            prominent_generate: Dock::normalized_group_key(view).is_empty()
                && !Dock::any_selected_has_group(view),
            conflicting: view.has_conflicting_groups(),
            group_failed: view.group_failed(),
            metadata_loading: view.metadata_loading(),
            metadata_failed: view.metadata_failed(),
            order_panel: Dock::has_order_panel(view),
            modal_open: dock.order_modal_open(view),
            open_disabled: Dock::open_order_modal_disabled(view),
            order_locked: Dock::order_locked(view),
        });

        let open = self.mount_open;
        let generate_btn: AnyElement = if shown.prominent_generate {
            let mut button = Button::new(GENERATE_KEY_ID, i18n.t("tooltips.generateGroupKey"))
                .variant(ButtonVariant::Secondary)
                .height(group::INPUT_HEIGHT)
                .leading_icon(IconName::Sparkles, 14.0)
                .gap(6.0)
                .tooltip_content(TooltipContent::tier2(
                    i18n.t("tooltips.generateGroupKey"),
                    i18n.t("tooltips.generateGroupKeyHint"),
                ))
                .tooltip_placement(TooltipPlacement::Top)
                .inert(!open)
                .disabled(shown.controls_disabled);
            if open {
                button = button.debug_selector(GENERATE_KEY_ID).on_click(cx.listener(
                    |this, _, window, cx| {
                        if !this.mount_open {
                            return;
                        }
                        let effects = this.dock.generate_group_key();
                        this.run(effects, window, cx);
                    },
                ));
            }
            button.into_any_element()
        } else {
            let mut button = Button::new(GENERATE_KEY_ID, "")
                .variant(ButtonVariant::Secondary)
                .height(group::KEY_BUTTON_TRACK)
                .padding_x(0.0)
                .full_width(true)
                .leading_icon(IconName::Sparkles, 15.0)
                .gap(0.0)
                .aria_label(i18n.t("bulk.groupModal.generateGroupAria"))
                .tooltip_content(TooltipContent::tier2(
                    i18n.t("tooltips.generateGroupKey"),
                    i18n.t("tooltips.generateGroupKeyHint"),
                ))
                .tooltip_placement(TooltipPlacement::Top)
                .inert(!open)
                .disabled(shown.controls_disabled);
            if open {
                button = button.debug_selector(GENERATE_KEY_ID).on_click(cx.listener(
                    |this, _, window, cx| {
                        if !this.mount_open {
                            return;
                        }
                        let effects = this.dock.generate_group_key();
                        this.run(effects, window, cx);
                    },
                ));
            }
            div()
                .flex()
                .flex_none()
                .w(px(group::KEY_BUTTON_TRACK))
                .child(button)
                .into_any_element()
        };

        let mut apply_btn = Button::new(APPLY_GROUP_ID, i18n.t(shown.apply_label))
            .variant(shown.apply_variant)
            .inert(!open)
            .disabled(shown.apply_disabled);
        if open {
            apply_btn = apply_btn
                .debug_selector(APPLY_GROUP_ID)
                .on_click(cx.listener(|this, _, window, cx| {
                    if !this.mount_open {
                        return;
                    }
                    let effects = this.with_view(cx, |dock, view| dock.apply_group(view));
                    this.run(effects, window, cx);
                }));
        }

        let key_row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(group::ROW_GAP))
            .child(
                div()
                    .when(open, |el| {
                        el.debug_selector(|| GROUP_KEY_SELECTOR.to_owned())
                    })
                    .flex_1()
                    .min_w_0()
                    .child(hooks::target(
                        Target::Field("group-key"),
                        self.group_key.clone(),
                    )),
            )
            .child(generate_btn)
            .child(hooks::target(Target::Button(shown.apply_label), apply_btn));

        let mut panel = div()
            .id(GROUP_PANEL_SELECTOR)
            .when(open, |el| {
                el.debug_selector(|| GROUP_PANEL_SELECTOR.to_owned())
            })
            .role(Role::TabPanel)
            .flex()
            .flex_col()
            .when(capped_tall, |el| el.flex_1().min_h_0())
            .when(!capped_tall, |el| el.flex_none())
            .gap(px(group::GAP))
            .child(key_row);
        if shown.conflicting {
            panel = panel.child(
                Self::alert(
                    GROUP_CONFLICT_SELECTOR,
                    AlertTone::Warning,
                    Some(i18n.t("bulk.panel.groupConflictTitle")),
                    i18n.t("bulk.panel.groupConflictDescription"),
                    theme,
                )
                .debug_selector(GROUP_CONFLICT_SELECTOR),
            );
        }
        if shown.group_failed {
            panel = panel.child(
                Self::alert(
                    GROUP_FAILED_SELECTOR,
                    AlertTone::Error,
                    Some(i18n.t("bulk.panel.saveFailedTitle")),
                    i18n.t("bulk.panel.groupSaveFailed"),
                    theme,
                )
                .debug_selector(GROUP_FAILED_SELECTOR),
            );
        }
        if shown.metadata_loading {
            panel = panel.child(
                div()
                    .id("bulk-metadata-loading")
                    .role(Role::Status)
                    .flex_none()
                    .child(i18n.t("common.loading")),
            );
        }
        if shown.metadata_failed {
            let mut retry_btn =
                Button::new(RETRY_METADATA_ID, i18n.t("gallery.retry")).inert(!open);
            if open {
                retry_btn = retry_btn
                    .debug_selector(RETRY_METADATA_ID)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.mount_open {
                            this.command(BulkCommand::RetryMetadata, cx);
                        }
                    }));
            }
            panel = panel.child(
                Self::alert(
                    "bulk-metadata-failed",
                    AlertTone::Error,
                    Some(i18n.t("bulk.panel.metadataFailed")),
                    String::new(),
                    theme,
                )
                .child(retry_btn),
            );
        }
        if !shown.order_panel {
            self.inline.drag.cancel();
            return panel.into_any_element();
        }

        let heading = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(group::ROW_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(TYPOGRAPHY.body_md.size))
                            .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
                            .font_family(fonts::SANS)
                            .font_weight(weight(TYPOGRAPHY.heading_weight))
                            .child(i18n.t("bulk.panel.orderHeading")),
                    )
                    .child(
                        div()
                            .text_size(px(TYPOGRAPHY.label_sm.size))
                            .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
                            .text_color(color(roles.text_secondary))
                            .child(i18n.t("bulk.panel.orderDescription")),
                    ),
            )
            .child({
                let mut open_modal_btn =
                    Button::new(OPEN_ORDER_MODAL_ID, i18n.t("bulk.orderModal.open"))
                        .text_size(TYPOGRAPHY.label_sm.size)
                        .tooltip_content(TooltipContent::tier2(
                            i18n.t("tooltips.openOrderBoard"),
                            i18n.t("tooltips.openOrderBoardHint"),
                        ))
                        .tooltip_placement(TooltipPlacement::Top)
                        .inert(!open)
                        .disabled(shown.open_disabled);
                if open {
                    open_modal_btn = open_modal_btn
                        .track_focus(&self.open_modal_focus)
                        .debug_selector(OPEN_ORDER_MODAL_ID)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if !this.mount_open {
                                return;
                            }
                            this.with_view(cx, |dock, view| dock.open_order_modal(view));
                            this.sync(window, cx);
                        }));
                }
                open_modal_btn
            });
        // The larger view and the inline board are never shown together.
        let board = if shown.modal_open {
            self.inline.drag.cancel();
            div().flex_none().into_any_element()
        } else {
            let order = self.dock.inline_order().to_vec();
            self.board(
                BoardKind::Inline,
                &order,
                shown.order_locked,
                inline_board_height,
                i18n,
                theme,
                window,
                cx,
            )
        };
        panel
            .child(
                div()
                    .debug_selector(|| ORDER_PANEL_SELECTOR.to_owned())
                    .flex()
                    .flex_col()
                    .when(capped_tall, |el| {
                        el.flex_1().min_h(px(group::ORDER_PANEL_MIN_HEIGHT))
                    })
                    .when(!capped_tall, |el| el.flex_none())
                    .gap(px(group::ROW_GAP))
                    .child(heading)
                    .child(board),
            )
            .into_any_element()
    }

    /// The content of the larger order view (`GroupOrderModal`).
    fn order_modal_content(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let roles = &theme.tokens().roles;
        let open = self.modal.read(cx).is_open();
        let (blocked, save_disabled) = self.with_view(cx, |dock, view| {
            (dock.modal_locked(view), dock.modal_save_disabled(view))
        });
        let saving = self.dock.modal_saving();
        let result = self.dock.modal_result();
        // The closing frame keeps the key and the order it had while open.
        let (key, order) = self.modal_frame.clone();
        let summary = format!(
            "{key} · {}",
            i18n.t_with(
                "bulk.panel.selectedItems",
                &Params::new().with_count(order.len() as i64)
            )
        );
        let close_x = modal::close_button(ORDER_MODAL_CLOSE_ID, theme, i18n.t("common.close"))
            .disabled(blocked)
            .on_click(cx.listener(|this, _, window, cx| {
                this.with_view(cx, |dock, view| dock.close_order_modal(view));
                this.sync(window, cx);
            }));
        let header = modal::header_band(
            theme,
            Some(IconName::Group),
            i18n.t("bulk.orderModal.title"),
            None,
            Some(close_x),
        );
        let subheader = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.0))
            .child(
                div()
                    .id(ORDER_SUMMARY_SELECTOR)
                    .debug_selector(|| ORDER_SUMMARY_SELECTOR.to_owned())
                    .min_w_0()
                    .truncate()
                    .text_size(px(TYPOGRAPHY.body_md.size))
                    .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
                    .text_color(color(roles.text_secondary))
                    // The whole key in mono, which the line may cut short.
                    .tooltip_content(TooltipContent::mono(key.clone()), TooltipPlacement::Top, cx)
                    .child(summary),
            )
            .child(
                div()
                    .text_size(px(TYPOGRAPHY.label_sm.size))
                    .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
                    .text_color(color(roles.text_secondary))
                    .child(i18n.t("bulk.orderModal.instructions")),
            );
        let board = self.board(
            BoardKind::Larger,
            &order,
            blocked || !open,
            None,
            i18n,
            theme,
            window,
            cx,
        );
        let outcome = match result {
            Some(GroupSaveResult::Failed | GroupSaveResult::Ignored) => Some(
                Self::alert(
                    ORDER_MODAL_RESULT_SELECTOR,
                    AlertTone::Error,
                    Some(i18n.t("bulk.panel.saveFailedTitle")),
                    i18n.t("bulk.panel.groupSaveFailed"),
                    theme,
                )
                .debug_selector(ORDER_MODAL_RESULT_SELECTOR),
            ),
            Some(GroupSaveResult::Partial(partial)) => Some(
                Self::alert(
                    ORDER_MODAL_RESULT_SELECTOR,
                    AlertTone::Warning,
                    Some(
                        i18n.t_with(
                            "bulk.panel.partialResult",
                            &Params::new()
                                .with("processed", partial.processed)
                                .with("requested", partial.requested),
                        ),
                    ),
                    i18n.t("bulk.orderModal.partial"),
                    theme,
                )
                .debug_selector(ORDER_MODAL_RESULT_SELECTOR),
            ),
            Some(GroupSaveResult::Saved) | None => None,
        };
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(order_modal::GAP))
            .px(px(18.0))
            .py(px(14.0))
            .overflow_hidden()
            .child(subheader)
            .child(board)
            .children(outcome);
        let footer = modal::footer_band(theme)
            .child(
                Button::new(ORDER_MODAL_CANCEL_ID, i18n.t("common.cancel"))
                    .debug_selector(ORDER_MODAL_CANCEL_ID)
                    .disabled(blocked)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.with_view(cx, |dock, view| dock.close_order_modal(view));
                        this.sync(window, cx);
                    })),
            )
            .child(
                Button::new(
                    ORDER_MODAL_SAVE_ID,
                    i18n.t(if saving {
                        "bulk.groupModal.applyInProgress"
                    } else {
                        "bulk.orderModal.save"
                    }),
                )
                .variant(ButtonVariant::Primary)
                .debug_selector(ORDER_MODAL_SAVE_ID)
                .disabled(save_disabled)
                .on_click(cx.listener(|this, _, window, cx| {
                    let effects = this.with_view(cx, |dock, view| dock.save_order_modal(view));
                    this.run(effects, window, cx);
                })),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(body)
            .child(footer)
            .into_any_element()
    }
}

impl Render for BulkDock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::active(cx);
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let i18n = self.runtime.read(cx).i18n();
        struct Shown {
            expanded: bool,
            tall: bool,
            count: usize,
            notice: Option<&'static str>,
            favorites: bool,
            favorite_label: &'static str,
            favorite_disabled: bool,
            tags_description: &'static str,
        }
        let shown = self.with_view(cx, |dock, view| Shown {
            expanded: Dock::expanded(view),
            tall: dock.tall(view),
            count: view.selected_count(),
            notice: view.selection_notice().map(Dock::notice_description_key),
            favorites: view.all_selected_favorites(),
            favorite_label: Dock::favorite_label_key(view),
            favorite_disabled: Dock::favorite_disabled(view),
            tags_description: Dock::tags_description_key(view),
        });
        let (viewport_width, viewport_height) = self
            .viewport
            .map(|size| (f32::from(size.width), f32::from(size.height)))
            .unwrap_or_else(|| {
                let size = window.viewport_size();
                (f32::from(size.width), f32::from(size.height))
            });

        self.board_tiles.clear();
        // The larger view: drawn over the window while it is open or fading out,
        // whatever the dock shows.
        let window_size = window.viewport_size();
        let modal_content = if self.modal.read(cx).is_present() {
            Some(self.order_modal_content(&i18n, theme, window, cx))
        } else {
            self.larger.drag.cancel();
            None
        };
        // In a box of no size: the dialog draws itself over the window, and the dock's
        // column must not keep a gap for it.
        let modal = Modal::new(ORDER_MODAL_ID, &self.modal)
            .label(i18n.t("bulk.orderModal.title"))
            .size(ModalSize::XLarge)
            .flush(true)
            .max_width(order_modal::MAX_WIDTH)
            .height(order_modal::height(
                f32::from(window_size.height),
                ModalSize::overlay_padding(f32::from(window_size.width)),
            ))
            .theme(theme)
            .children(modal_content);

        let now = cx.background_executor().now();
        let (inline_board_height, board_bucket) = dock_layout::inline_board_sizing(
            self.dock.inline_order().len(),
            shown.tall,
            viewport_width,
            viewport_height,
        );
        let capped_tall = shown.tall && inline_board_height.is_none();
        let mode = DockMode {
            expanded: shown.expanded,
            tab: self.dock.tab(),
            tall: shown.tall,
            board_bucket,
        };
        self.release_focus_on_collapse(mode, window, cx);
        self.sync_transition(mode, cx);
        let animated = self.sample_transition(now, window, cx);

        let content_measure = {
            let bounds = self.measured_content.clone();
            canvas(
                move |laid_out, _, _| bounds.set(Some(laid_out.size)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
        };

        let open = self.mount_open;
        let surface = div()
            .id("bulk-dock")
            .track_focus(&self.dock_focus)
            .when(open, |el| {
                el.debug_selector(|| PANEL_SELECTOR.to_owned()).occlude()
            })
            .aria_label(SharedString::from(i18n.t("bulk.panel.ariaLabel")))
            .key_context("BulkDock")
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .flex_none()
            .max_h(px(dock_layout::max_height(viewport_height)))
            .border_1()
            .border_color(color(roles.border_strong))
            .bg(color(roles.bg_elevated))
            // Keep full shadow during internal size transitions (`mount_opacity == 1.0`),
            // and ramp smoothly during Bulk Mode enter/exit fade (`fading_shadows`).
            .shadow(fading_shadows(
                tokens.shadows.lg,
                roles.bg_elevated,
                self.mount_opacity,
            ))
            // A press or the wheel on the dock is none on the grid beneath it (only while
            // logically open; while fading out the dock is non-interactive). A press that
            // no control of the dock took (a blank part, a text, a disabled button) takes
            // the focus out of the dock's field, as a press on a part of the page that
            // cannot be focused does in the webview. There the body gets the focus and
            // the gallery's keys go on working, since its listeners on the window accept
            // the body. Here the grid stands for the body: the window's root is outside
            // the gallery's key context, so no key of the gallery would match from it.
            // The press goes no further, so the grid does not get it as a press of its
            // own.
            .when(open, |el| {
                el.on_mouse_down(MouseButton::Left, {
                    let body_focus = self.body_focus.clone();
                    move |_, window, cx| {
                        if !window.default_prevented() {
                            window.focus(&body_focus, cx);
                        }
                        cx.stop_propagation();
                    }
                })
                .on_scroll(|_, _, cx| cx.stop_propagation())
                // With the focus in the dock, the scroll keys are not the grid's.
                .on_action(|_: &ScrollStart, _, _| {})
                .on_action(|_: &ScrollEnd, _, _| {})
                .on_action(|_: &PageUp, _, _| {})
                .on_action(|_: &PageDown, _, _| {})
                .on_action(|_: &LineUp, _, _| {})
                .on_action(|_: &LineDown, _, _| {})
                .child(self.drag_listeners(cx))
            });

        if !shown.expanded {
            self.flush_board_tiles(cx);
            let whole_veil = animated.and_then(|(_, _, veil, opacity)| {
                (veil == DockVeil::Whole && opacity > 0.0).then(|| {
                    div()
                        .absolute()
                        .inset_0()
                        .bg(color(roles.bg_elevated))
                        .opacity(opacity)
                })
            });
            let chip_box = div()
                .relative()
                .flex_none()
                .child(self.chip(&i18n, theme, cx))
                .children(whole_veil)
                .child(content_measure);
            return surface
                .rounded(px(dock_layout::CHIP_RADIUS))
                .when_some(animated, |dock, (w, h, _, _)| {
                    dock.justify_center()
                        .w(px((w + DOCK_BORDER_PX).round()))
                        .h(px((h + DOCK_BORDER_PX).round()))
                        .overflow_hidden()
                })
                .child(chip_box)
                .child(div().absolute().size_0().child(modal))
                .into_any_element();
        }

        let favorite_tooltip_title = i18n.t(if shown.favorites {
            "tooltips.unfavoriteSelected"
        } else {
            "tooltips.favoriteSelected"
        });
        let mut favorite_btn =
            Button::icon(FAVORITE_ID, IconName::Heart, i18n.t(shown.favorite_label))
                .variant(if shown.favorites {
                    ButtonVariant::GhostFavorite
                } else {
                    ButtonVariant::Ghost
                })
                .size(header::HEART_WIDTH)
                .height(header::HEART_HEIGHT)
                .radius(RADII.sm)
                .tooltip_content(TooltipContent::tier2(
                    favorite_tooltip_title,
                    i18n.t("tooltips.favoriteSelectedHint"),
                ))
                .tooltip_placement(TooltipPlacement::Top)
                .active(shown.favorites)
                .pressed(shown.favorites)
                .inert(!open)
                .disabled(shown.favorite_disabled);
        if open {
            favorite_btn = favorite_btn
                .debug_selector(FAVORITE_ID)
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.mount_open {
                        this.command(BulkCommand::ToggleFavorite, cx);
                    }
                }));
        }
        let header = div()
            .when(open, |el| el.debug_selector(|| HEADER_SELECTOR.to_owned()))
            .flex()
            .flex_none()
            .items_start()
            .gap(px(header::GAP))
            .child(div().flex_1().min_w_0().child(self.editor.clone()))
            .child(favorite_btn)
            .child(self.counter(shown.count, &i18n, theme, window, cx));
        // A choice of the switch writes nothing: it stays usable while the field waits.
        let category_switch = self.category_switch(&i18n, theme, window, cx);

        let panel = match self.dock.tab() {
            DockTab::Tags => {
                self.inline.drag.cancel();
                div()
                    .id(TAGS_PANEL_SELECTOR)
                    .when(open, |el| {
                        el.debug_selector(|| TAGS_PANEL_SELECTOR.to_owned())
                    })
                    .role(Role::TabPanel)
                    .flex_none()
                    .text_size(px(TYPOGRAPHY.label_sm.size))
                    .line_height(gpui::relative(1.625))
                    .text_color(color(roles.text_secondary))
                    .child(i18n.t(shown.tags_description))
                    .into_any_element()
            }
            DockTab::Group => {
                self.group_panel(capped_tall, inline_board_height, &i18n, theme, window, cx)
            }
        };
        let panel = if let Some((_, _, DockVeil::Panel, opacity)) =
            animated.filter(|(_, _, _, opacity)| *opacity > 0.0)
        {
            div()
                .relative()
                .flex()
                .flex_col()
                .when(capped_tall, |el| el.flex_1().min_h_0())
                .when(!capped_tall, |el| el.flex_none())
                .child(panel)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(color(roles.bg_elevated))
                        .opacity(opacity),
                )
                .into_any_element()
        } else {
            panel
        };
        self.flush_board_tiles(cx);

        let content_width = (dock_layout::expanded_width(viewport_width) - DOCK_BORDER_PX).max(0.0);
        let content_max_height =
            (dock_layout::max_height(viewport_height) - DOCK_BORDER_PX).max(0.0);
        let content_tall_height =
            (dock_layout::tall_height(viewport_height) - DOCK_BORDER_PX).max(0.0);
        let scroller_max_height = if shown.tall {
            content_tall_height
        } else {
            content_max_height
        };
        let scroller = div()
            .id("bulk-dock-scroll")
            .w_full()
            .when(capped_tall, |el| el.flex_1().min_h_0())
            .when(!capped_tall, |el| el.max_h(px(scroller_max_height)))
            .track_scroll(&self.surface_scroll.handle)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(dock_layout::GAP))
            .p(px(dock_layout::PADDING))
            .children(Alert::animated_slot(
                "bulk-dock-notice-slot",
                shown.notice.map(|description| {
                    Self::alert(
                        NOTICE_SELECTOR,
                        AlertTone::Warning,
                        Some(i18n.t("bulk.panel.selectionClearedTitle")),
                        i18n.t(description),
                        theme,
                    )
                    .debug_selector(NOTICE_SELECTOR)
                }),
                window,
                cx,
            ))
            .child(header)
            .children(category_switch)
            .children(self.feedback(&i18n, theme, cx))
            .child(self.tablist(&i18n, theme, window, cx))
            .child(panel)
            .child(self.surface_scroll.bar_element());

        let whole_veil = animated.and_then(|(_, _, veil, opacity)| {
            (veil == DockVeil::Whole && opacity > 0.0).then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .bg(color(roles.bg_elevated))
                    .opacity(opacity)
            })
        });
        let content_box = div()
            .relative()
            .flex_none()
            .w(px(content_width))
            .when(capped_tall, |el| el.h(px(content_tall_height)))
            .max_h(px(scroller_max_height))
            .flex()
            .flex_col()
            .child(scroller)
            .children(whole_veil)
            .child(content_measure);

        surface
            .rounded(px(RADII.lg))
            .when_some(animated, |dock, (w, h, _, _)| {
                dock.w(px((w + DOCK_BORDER_PX).round()))
                    .h(px((h + DOCK_BORDER_PX).round()))
                    .overflow_hidden()
            })
            .child(content_box)
            .child(div().absolute().size_0().child(modal))
            .into_any_element()
    }
}

/// A canvas that reports where it was laid out; used to learn a board's box.
pub(super) fn measure(
    bounds: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
    view: gpui::WeakEntity<BulkDock>,
) -> impl IntoElement {
    let known = bounds.get();
    canvas(
        move |laid_out, window, cx| {
            bounds.set(Some(laid_out));
            // The first layout, or a new size: the board is drawn again for it.
            if known.map(|known| known.size) != Some(laid_out.size) {
                window.defer(cx, move |_, cx| {
                    view.update(cx, |_, cx| cx.notify()).ok();
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
