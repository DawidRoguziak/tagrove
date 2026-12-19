//! The gallery view (`AppGalleryView.tsx`): the workspace header and, below it, the
//! gallery: the virtual grid of tiles with the status footer, or the empty state
//! (`GalleryGrid.tsx`).
//!
//! The view is dropped when the settings page opens and made anew when it closes; it
//! keeps only what may be lost then (the slider entity, the drag gesture, the scroll
//! position). Everything else is read from the [`Runtime`], which also owns the
//! thumbnails.
//!
//! # The grid
//!
//! The grid does not use a GPUI scroll container: its scroll position is the logical
//! `f64` offset of [`VirtualGrid`], and only the rows in view (plus overscan) are
//! elements, each placed at `row top - offset`, a small number at any depth (ADR
//! 0042). Wheel and keys are inputs of that model; so is the measured size of the
//! viewport, which a `canvas` reports after layout. Rendering only reads: whatever
//! changes state (a scroll step, a measurement, the runtime's news, the idle timer)
//! goes through [`GalleryView::refresh`], which lays the grid out again, tells the
//! query model the viewport when it changed, tells the thumbnails the tiles in range
//! and asks for a redraw.
//!
//! # Selection mode
//!
//! The bulk-actions toggle of the tools row turns selection mode on and off. In it a
//! click on a tile toggles the tile instead of opening it, and a press that is held
//! and moved draws a rectangle (`selection.rs`). What is selected lives in the
//! runtime and survives the view; the gesture, its preview and the mode's layer in
//! the layer stack are the view's.
//!
//! While the mode is on, the bulk dock floats at the bottom centre of the viewport
//! (`bulk_dock.rs`, ADR 0035). It is made when the mode turns on and dropped when it
//! turns off or the view goes; a press or the wheel on it never reaches the grid.

mod grid;
mod position;
mod selection;

use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    canvas, div, prelude::*, px, relative, AnyElement, AnyView, Bounds, ClickEvent, Context,
    EdgesRefinement, Element, ElementId, Entity, EventEmitter, FocusHandle, Focusable as _,
    GlobalElementId, InspectorElementId, LayoutId, MouseButton, MouseDownEvent, Pixels, Position,
    ScrollEvent, SharedString, Size, SizeRefinement, StyleRefinement, Subscription, Task,
    WeakEntity, Window,
};
use media_tagger_client::{
    controls::{AlertTone, ButtonVariant, SliderRange, TooltipContent, TooltipPlacement},
    gallery::{
        layout::{
            self as gallery_layout, area, favorite_alert, group_plates, media_group, result_count,
            thumbnail_key,
        },
        scrollbar_visible,
        virtual_grid::IDLE_DELAY,
        GridEffect, GridGeometry, GridInput, GridLayout, GroupCount, GroupSpanCache, LibraryRange,
        ScrollEdge, ScrollbarDrag, SelectionGesture, SelectionInput, SelectionTransitions,
        TileRequest, TimelineEffect, TimelineInput, TimelineScrubber, VirtualGrid,
    },
    i18n::{I18n, Params},
    library::{QueryInput, Viewport},
    model::Model as _,
    overlay::{LayerId, ModalMotion, ModalPresence},
    probe::Busy,
    runtime::{RuntimeInput, TILE_SIZE_MAX, TILE_SIZE_MIN, TILE_SIZE_STEP},
    search::SearchCommand,
    shell::{
        empty_state, gallery_header, identity, search_row, tools_row, EmptyState, PRODUCT_NAME,
    },
    shortcuts::KeyContext,
    theme::{Theme, MOTION, TYPOGRAPHY},
    window_chrome::{DragSurface, CONTROL_RADIUS},
};

pub use grid::{
    animation_selector, chip_selector, favorite_indicator_selector, group_plate_selector, init,
    key_bindings, loader_selector, picture_selector, placeholder_selector, selection_mark_selector,
    tile_checkbox_selector, tile_favorite_selector, tile_selector, GalleryEvent, LineDown, LineUp,
    PageDown, PageUp, ScrollEnd, ScrollStart, SelectAll, FOOTER_SELECTOR, LOAD_ERROR_SELECTOR,
    LOAD_RETRY_ID, SELECTION_RECTANGLE_SELECTOR, VIEWPORT_SELECTOR,
};
pub use position::{
    timeline_tick_selector, timeline_year_selector, SCROLLBAR_SELECTOR, SCROLLBAR_THUMB_SELECTOR,
    TIMELINE_LABEL_SELECTOR, TIMELINE_LAYER_SELECTOR, TIMELINE_MARKER_SELECTOR, TIMELINE_SELECTOR,
};
pub use selection::BULK_TOGGLE_ID;

use super::{
    bulk_dock::BulkDock,
    chrome::{self, drag_surface, no_drag},
    search::{tools_divider, SearchBar},
};
use crate::{
    animations::{Animations, Owner, TileAnimation},
    control::hooks,
    runtime::{self, Runtime},
    thumbs::Thumbnails,
    ui::{
        alert::Alert,
        button::Button,
        empty_state::EmptyState as EmptyStateView,
        fonts,
        icon::Icon,
        layers,
        logo::logo,
        slider::{Slider, SliderEvent},
        theme::{self, color, weight},
        tooltip::{self, TooltipExt, TooltipOptions},
        window_frame,
    },
};

/// Element id of the settings button (`#open-settings-button`).
pub const OPEN_SETTINGS_ID: &str = "open-settings-button";
/// Debug selectors (`VisualTestContext::debug_bounds`).
pub const HEADER_SELECTOR: &str = "workspace-header";
pub const HEADER_ROW1_SELECTOR: &str = "workspace-header-row1";
pub const HEADER_ROW2_SELECTOR: &str = "workspace-header-row2";
pub const SEARCH_SLOT_SELECTOR: &str = "workspace-search-slot";
/// The logo and product name: part of the header's drag surface.
pub const IDENTITY_SELECTOR: &str = "workspace-identity";
pub const RESULT_COUNT_SELECTOR: &str = "gallery-result-count";
pub const EMPTY_STATE_SELECTOR: &str = "gallery-empty-state";
pub const ADD_FIRST_FOLDER_ID: &str = "gallery-add-first-folder";
pub const CLEAR_FILTERS_ID: &str = "gallery-clear-filters";
/// The alert of a failed tile favorite toggle ([`AppRuntime::gallery_favorite_failed`]).
///
/// [`AppRuntime::gallery_favorite_failed`]: media_tagger_client::runtime::AppRuntime::gallery_favorite_failed
pub const FAVORITE_FAILED_SELECTOR: &str = "gallery-favorite-failed";

/// What the thumbnails were last told: the cache version of the rows, the range and
/// the pause flag. The tiles are collected again only when one of them changed.
/// Enter/exit motion for mounting and unmounting the Floating Bulk Dock
/// (`150ms ease-out` / `110ms ease-in`, `+12px` slide).
const DOCK_MOUNT_MOTION: ModalMotion = ModalMotion {
    entrance: MOTION.durations.panel,
    exit: MOTION.durations.snappy,
    ease: MOTION.easings.out,
    exit_ease: MOTION.easings.ease_in,
    enter_slide_y: MOTION.distances.dock_slide_y,
};

type DemandStamp = (u64, Option<LibraryRange>, bool);

/// Stable scope ID used to keep `.cached()` grid tooltips and E2E targets alive
/// across cache-hit frames without double-recording on cache misses.
const GRID_CACHE_SCOPE: u64 = 1;

fn grid_cache_style() -> StyleRefinement {
    StyleRefinement {
        position: Some(Position::Absolute),
        inset: EdgesRefinement {
            top: Some(px(0.0).into()),
            left: Some(px(0.0).into()),
            ..Default::default()
        },
        size: SizeRefinement {
            width: Some(relative(1.0).into()),
            height: Some(relative(1.0).into()),
        },
        ..Default::default()
    }
}

/// Captures every input that changes what `GridBodyView` draws so unrelated runtime
/// notifications (search typing, lightbox playback, closed modals) skip rebuilding
/// the 72–135 gallery tiles.
#[derive(Clone, PartialEq)]
struct GridPaintStamp {
    theme: Theme,
    language: media_tagger_client::i18n::Language,
    reduce_motion: bool,
    load_failed: bool,
    empty: bool,
    query_version: u64,
    total: usize,
    selection_enabled: bool,
    selection_key: u64,
    layout: GridLayout,
    scroll_top_bits: u64,
    paused: bool,
    viewport_size: Option<Size<Pixels>>,
    hovered_tile: Option<(usize, u64)>,
    exiting_hover_active: bool,
    drag_preview: Option<(i64, i64, i64, i64)>,
    scale_bits: u32,
}

/// Thin `.cached()` child view that builds only the virtual grid body (group plates,
/// tiles, load error banner, status footer, drag selection rectangle) while keeping
/// `GalleryView` as the coordinator for header, scrollbar, timeline, and dock.
struct GridBodyView {
    gallery: WeakEntity<GalleryView>,
    renders: u64,
}

impl GridBodyView {
    fn new(gallery: WeakEntity<GalleryView>) -> Self {
        Self {
            gallery,
            renders: 0,
        }
    }
}

impl Render for GridBodyView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders = self.renders.saturating_add(1);
        let Some(gallery) = self.gallery.upgrade() else {
            return div().into_any_element();
        };
        let (children, keep_animating) =
            gallery.update(cx, |gallery, cx| gallery.render_grid_body(window, cx));
        if keep_animating {
            let weak = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                weak.update(cx, |_, cx| cx.notify()).ok();
            });
        }
        CachedScopeElement {
            scope: GRID_CACHE_SCOPE,
            child: div()
                .relative()
                .size_full()
                .children(children)
                .into_any_element(),
        }
        .into_any_element()
    }
}

/// Wraps a `.cached()` view's subtree so its tooltips and E2E targets are scoped to
/// `scope` during prepaint: fresh prepaints replace prior entries cleanly while cache
/// hits retain them via `retain_cached_scope` / `retain_cached_targets`.
struct CachedScopeElement {
    scope: u64,
    child: AnyElement,
}

impl Element for CachedScopeElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        tooltip::enter_cached_scope(self.scope, window, cx);
        hooks::enter_cached_targets(self.scope);
        self.child.prepaint(window, cx);
        hooks::exit_cached_targets();
        tooltip::exit_cached_scope(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

pub struct GalleryView {
    runtime: Entity<Runtime>,
    thumbnails: Entity<Thumbnails>,
    /// The animations of the tiles in view (epic E20).
    animations: Entity<Animations>,
    /// Last tile-animation epoch applied to `grid_body` (ignores lightbox-only ticks).
    seen_tile_anim_epoch: u64,
    /// Cached child view that renders the virtual tile grid.
    grid_body: Entity<GridBodyView>,
    /// Last stamp notified to `grid_body`.
    grid_paint_stamp: Option<GridPaintStamp>,
    /// Keeps `grid_body` stepping while a 90 ms tile selection ring fades in.
    selection_anim_until: Option<Instant>,
    /// The window's scale factor as the last frame drew it: a tile's animation is
    /// decoded at the tile's size in device pixels.
    scale: f32,
    /// The search field and its tools; made and dropped with the view.
    search: Entity<SearchBar>,
    settings_opener: FocusHandle,
    tile_size: Entity<Slider>,
    drag: Rc<Cell<DragSurface>>,
    /// The scroll state of the grid.
    grid: VirtualGrid,
    /// The size of the scrolling viewport as last laid out; `None` before the first
    /// frame.
    viewport_size: Option<Size<Pixels>>,
    /// Currently hovered tile `(index, generation)` for 80ms opacity-only hover quick
    /// actions (checkbox + heart).
    hovered_tile: Option<(usize, u64)>,
    /// Tile `(index, left_at)` whose hover quick actions are fading out over `80ms`.
    exiting_hover_tile: Option<(usize, Instant)>,
    hover_generation: u64,
    /// The grid layout and scroll position the hover was last checked against. The
    /// hover is kept by index and GPUI rewrites it only on a pointer move, so a scroll,
    /// a zoom or a resize without one would leave the quick actions on the tile that
    /// now sits at the old index: any change of either forgets the hover.
    hover_placement: Option<(GridLayout, f64)>,
    last_query_epoch: u64,
    /// When the view was made, on the executor's clock: scroll steps are timed from
    /// it, so tests time them with the test clock.
    started: Instant,
    /// Ends the fast-scroll pause; replaced by every step that keeps it paused.
    idle_timer: Option<Task<()>>,
    /// The scroll steps that moved the grid, slow ones included, and the timer that
    /// ends the motion [`IDLE_DELAY`] after the last of them: while it runs, no
    /// tile animation starts (`Self::sync_animations`). Replaced by every step.
    motion: u64,
    moving: Option<u64>,
    motion_timer: Option<Task<()>>,
    /// The assets whose tile animations the grid last asked to play.
    animating: HashSet<i64>,
    /// The viewport the query model was last told, with the page-failure epoch it
    /// was told at: a new epoch publishes the same range again.
    published: (Option<Viewport>, u64),
    demand: Option<DemandStamp>,
    /// The grid's focus: keys scroll while it, or anything else in the view, has it.
    grid_focus: FocusHandle,
    /// The position bar: its focus, its drag and where it was last laid out.
    scrollbar_focus: FocusHandle,
    scrollbar_drag: Option<ScrollbarDrag>,
    scrollbar_bounds: position::LastBounds,
    /// The month timeline: its state, its focus, where it was last laid out and
    /// whether the pointer is over it (the year labels show then).
    timeline: TimelineScrubber,
    timeline_focus: FocusHandle,
    timeline_bounds: position::LastBounds,
    timeline_hovered: bool,
    /// Selection mode: the pointer gesture on the grid, what it was last told of the
    /// runtime and the layout, its long-press timer and whether its next animation
    /// frame is scheduled.
    gesture: SelectionGesture,
    gesture_stamp: selection::GestureStamp,
    long_press_timer: Option<Task<()>>,
    gesture_frame_pending: bool,
    /// Where the viewport was last laid out in the window: pointer positions of a
    /// gesture are relative to it.
    viewport_origin: Rc<Cell<Option<gpui::Point<Pixels>>>>,
    /// Set by a primary press on a control inside the viewport (the banner's Retry),
    /// which starts no gesture.
    control_pressed: Rc<Cell<bool>>,
    /// The layer of selection mode in the window's layer stack, while the mode is on.
    selection_layer: Option<LayerId>,
    /// The bulk dock, while selection mode is on (or while sliding out on exit).
    dock: Option<Entity<BulkDock>>,
    dock_presence: ModalPresence,
    dock_timer: Option<Task<()>>,
    group_spans: GroupSpanCache,
    pub(super) selection_transitions: SelectionTransitions,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<GalleryEvent> for GalleryView {}

impl GalleryView {
    /// `settings_opener` is the settings button's focus handle; the shell keeps it, so
    /// the focus can go back to the button of the next gallery view.
    pub fn new(
        runtime: Entity<Runtime>,
        settings_opener: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (size, label) = {
            let runtime = runtime.read(cx);
            (
                runtime.model().tile_size(),
                runtime.i18n().t("controls.tileSize"),
            )
        };
        let tile_size = cx.new(|cx| {
            Slider::new(
                SliderRange::with_step(
                    f64::from(TILE_SIZE_MIN),
                    f64::from(TILE_SIZE_MAX),
                    f64::from(TILE_SIZE_STEP),
                ),
                f64::from(size),
                label,
                cx,
            )
        });
        let thumbnails = runtime.read(cx).thumbnails().clone();
        let animations = runtime.read(cx).animations().clone();
        let seen_tile_anim_epoch = animations.read(cx).tile_epoch();
        let weak_self = cx.weak_entity();
        let grid_body = cx.new(|_| GridBodyView::new(weak_self));
        let search = cx.new(|cx| SearchBar::new(runtime.clone(), window, cx));
        let subscriptions = vec![
            cx.subscribe(&tile_size, |this, _, event, cx| {
                let SliderEvent::Input(value) = *event;
                this.runtime.update(cx, |runtime, cx| {
                    runtime.send(RuntimeInput::SetTileSize(value), cx)
                });
            }),
            // Keep the live Tier 3 drag tooltip in sync when the slider starts or ends a drag.
            cx.observe(&tile_size, |_, _, cx| cx.notify()),
            cx.observe_in(&runtime, window, |this, runtime, window, cx| {
                let (size, label) = {
                    let runtime = runtime.read(cx);
                    (
                        runtime.model().tile_size(),
                        runtime.i18n().t("controls.tileSize"),
                    )
                };
                this.tile_size.update(cx, |slider, cx| {
                    slider.set_value(f64::from(size), cx);
                    slider.set_label(label, cx);
                });
                this.sync_selection_layer(window, cx);
                this.sync_dock(window, cx);
                this.refresh(cx);
            }),
            // A picture arrived or failed: only the cached tile grid redraws.
            cx.observe(&thumbnails, |this, _, cx| {
                this.grid_body.update(cx, |_, cx| cx.notify());
            }),
            // A tile's animation moved to its next frame (lightbox-only ticks are ignored).
            cx.observe(&animations, |this, animations, cx| {
                let epoch = animations.read(cx).tile_epoch();
                if epoch != this.seen_tile_anim_epoch {
                    this.seen_tile_anim_epoch = epoch;
                    this.grid_body.update(cx, |_, cx| cx.notify());
                }
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.window_deactivated(cx);
                }
            }),
            // A gallery that goes away wants no page and no thumbnail any more, holds
            // no gesture and leaves no layer behind. Its selection work goes with it,
            // held or released: a press, a range read on its way and a failed range
            // with its Retry (the cleanup of `createGridHandlers`' effects sends
            // `rectangle-cancel` on unmount whether a gesture is held or not). The
            // selection itself stays; outside selection mode the model ignores this.
            cx.on_release(|this, cx| {
                this.runtime.update(cx, |runtime, cx| {
                    runtime.send(
                        RuntimeInput::Selection(SelectionInput::Interact(
                            media_tagger_client::gallery::Interaction::RectangleCancel,
                        )),
                        cx,
                    )
                });
                if let Some(layer) = this.selection_layer.take() {
                    layers::forget(layer, cx);
                }
                if this.published.0.is_some() {
                    this.runtime.update(cx, |runtime, cx| {
                        runtime.send(RuntimeInput::Query(QueryInput::SetViewport(None)), cx)
                    });
                }
                this.thumbnails
                    .update(cx, |thumbnails, _| thumbnails.sync(Vec::new(), false));
                this.animations
                    .update(cx, |animations, cx| animations.sync_tiles(Vec::new(), cx));
            }),
        ];
        let (page_failure_epoch, gesture_stamp) = {
            let model = runtime.read(cx).model();
            (
                model.query().page_failure_epoch(),
                selection::GestureStamp {
                    mode: model.selection().enabled(),
                    query_epoch: model.query().query_epoch(),
                    layout: None,
                },
            )
        };
        let selection_open = gesture_stamp.mode;
        let reduced = crate::ui::motion::effective_reduce_motion(cx);
        let mut dock_presence =
            ModalPresence::new(selection_open, reduced, DOCK_MOUNT_MOTION, Duration::ZERO);
        if selection_open {
            // Returning from Settings with selection mode already on shows the dock settled.
            dock_presence.finish(dock_presence.generation());
        }
        let mut view = Self {
            runtime,
            thumbnails,
            animations,
            seen_tile_anim_epoch,
            grid_body,
            grid_paint_stamp: None,
            selection_anim_until: None,
            scale: 1.0,
            search,
            settings_opener,
            tile_size,
            drag: Rc::default(),
            grid: VirtualGrid::new(),
            viewport_size: None,
            hovered_tile: None,
            exiting_hover_tile: None,
            hover_generation: 0,
            hover_placement: None,
            last_query_epoch: gesture_stamp.query_epoch,
            started: cx.background_executor().now(),
            idle_timer: None,
            motion: 0,
            moving: None,
            motion_timer: None,
            animating: HashSet::new(),
            published: (None, page_failure_epoch),
            demand: None,
            grid_focus: cx.focus_handle(),
            scrollbar_focus: cx.focus_handle().tab_stop(true),
            scrollbar_drag: None,
            scrollbar_bounds: Rc::default(),
            timeline: TimelineScrubber::new(),
            timeline_focus: cx.focus_handle().tab_stop(true),
            timeline_bounds: Rc::default(),
            timeline_hovered: false,
            gesture: SelectionGesture::new(),
            gesture_stamp,
            long_press_timer: None,
            gesture_frame_pending: false,
            viewport_origin: Rc::default(),
            control_pressed: Rc::default(),
            selection_layer: None,
            dock: None,
            dock_presence,
            dock_timer: None,
            group_spans: GroupSpanCache::default(),
            selection_transitions: SelectionTransitions::default(),
            _subscriptions: subscriptions,
        };
        // Selection mode outlives the view: one made while it is on (back from the
        // settings page) takes its layer at once, and shows its dock.
        view.sync_selection_layer(window, cx);
        view.sync_dock(window, cx);
        view
    }

    /// How many times the cached tile grid has rendered (for tests and benchmarks).
    pub fn grid_renders(&self, cx: &App) -> u64 {
        self.grid_body.read(cx).renders
    }

    fn current_grid_paint_stamp(&self, cx: &App) -> GridPaintStamp {
        let runtime = self.runtime.read(cx);
        let model = runtime.model();
        let query = model.query();
        let selection = model.selection();
        let drag_preview = self.gesture.preview().map(|preview| {
            let r = preview.rectangle;
            (
                r.left.to_bits() as i64,
                r.top.to_bits() as i64,
                r.width.to_bits() as i64,
                r.height.to_bits() as i64,
            )
        });
        GridPaintStamp {
            theme: theme::active(cx),
            language: model.language(),
            reduce_motion: crate::ui::motion::effective_reduce_motion(cx),
            load_failed: model.gallery_load_failed(),
            empty: empty_state(model).is_some(),
            query_version: query.version(),
            total: query.total(),
            selection_enabled: selection.enabled(),
            selection_key: selection.key(),
            layout: *self.grid.layout(),
            scroll_top_bits: self.grid.scroll_top().to_bits(),
            paused: self.grid.paused(),
            viewport_size: self.viewport_size,
            hovered_tile: self.hovered_tile,
            exiting_hover_active: self.exiting_hover_tile.is_some(),
            drag_preview,
            scale_bits: self.scale.to_bits(),
        }
    }

    /// Notifies `grid_body` only when a grid-relevant input changed since the last
    /// render, keeping the tile subtree cached across unrelated UI updates.
    pub(super) fn sync_grid_cache(&mut self, cx: &mut Context<Self>) {
        let stamp = self.current_grid_paint_stamp(cx);
        if self.grid_paint_stamp.as_ref() != Some(&stamp) {
            self.grid_paint_stamp = Some(stamp);
            self.grid_body.update(cx, |_, cx| cx.notify());
        }
    }

    /// The bulk dock, while selection mode is on.
    pub fn dock(&self) -> Option<&Entity<BulkDock>> {
        self.dock.as_ref().filter(|_| self.dock_presence.is_open())
    }

    /// Whether the bulk dock mount/unmount transition is currently running.
    pub fn dock_mount_animating(&self, cx: &App) -> bool {
        self.dock_presence.is_present() && !self.dock_presence.is_settled(self.now(cx))
    }

    /// Shows the bulk dock while selection mode is on, animating enter (`150ms`) and
    /// exit (`110ms`) with `dock_slide_y` (`12px`) and `Busy::UiTransition`.
    fn sync_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let enabled = self.selection_enabled(cx);
        let now = self.now(cx);
        let reduced = crate::ui::motion::effective_reduce_motion(cx);
        self.dock_presence.set_reduced_motion(reduced);
        if enabled && self.dock.is_none() {
            let runtime = self.runtime.clone();
            let viewport = self.viewport_size;
            // The grid stands for the page's body to the dock.
            let grid_focus = self.grid_focus.clone();
            self.dock = Some(cx.new(|cx| {
                let mut dock = BulkDock::new(runtime, grid_focus, window, cx);
                if let Some(size) = viewport {
                    dock.set_viewport(size, cx);
                }
                dock
            }));
        }
        if let Some((generation, duration)) = self.dock_presence.set_open(enabled, now) {
            crate::control::hooks::busy_for(Busy::UiTransition, duration);
            self.dock_timer = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update_in(cx, |view, window, cx| {
                    if view.dock_presence.finish(generation) {
                        if !view.dock_presence.is_present() {
                            view.dock = None;
                        }
                        cx.notify();
                        window.refresh();
                    }
                })
                .ok();
            }));
        }
        let open = self.dock_presence.is_open();
        let opacity = self.dock_presence.opacity(now);
        if let Some(dock) = &self.dock {
            dock.update(cx, |dock, cx| {
                dock.set_mount_state(open, opacity, window, cx);
            });
        }
        if !enabled && !self.dock_presence.is_present() {
            self.dock = None;
        }
    }

    /// The search header.
    pub fn search(&self) -> &Entity<SearchBar> {
        &self.search
    }

    /// The pointer gesture of selection mode.
    pub fn gesture(&self) -> &SelectionGesture {
        &self.gesture
    }

    /// The gesture asked for an animation frame that has not come yet (edge
    /// scrolling of a held rectangle).
    pub fn gesture_frame_requested(&self) -> bool {
        self.gesture_frame_pending
    }

    pub fn tile_size_slider(&self) -> &Entity<Slider> {
        &self.tile_size
    }

    /// The scroll state of the grid.
    pub fn grid(&self) -> &VirtualGrid {
        &self.grid
    }

    /// The focus handle of the grid's viewport.
    pub fn grid_focus(&self) -> &FocusHandle {
        &self.grid_focus
    }

    /// The focus handle of the position bar.
    pub fn scrollbar_focus(&self) -> &FocusHandle {
        &self.scrollbar_focus
    }

    /// The state of the month timeline.
    pub fn timeline(&self) -> &TimelineScrubber {
        &self.timeline
    }

    /// The focus handle of the month timeline.
    pub fn timeline_focus(&self) -> &FocusHandle {
        &self.timeline_focus
    }

    fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.started)
    }

    /// Brings the grid in line with the runtime and the measured viewport, tells the
    /// query model and the thumbnails what changed for them, and asks for a redraw.
    /// Everything that changes what the grid shows ends here; rendering only reads.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (
            total,
            tile_size,
            load_failed,
            selection_mode,
            page_failure_epoch,
            query_epoch,
            version,
        ) = {
            let model = self.runtime.read(cx).model();
            let query = model.query();
            (
                query.total(),
                model.tile_size(),
                model.gallery_load_failed(),
                model.selection().enabled(),
                query.page_failure_epoch(),
                query.query_epoch(),
                query.version(),
            )
        };
        if query_epoch != self.last_query_epoch {
            self.last_query_epoch = query_epoch;
            self.hovered_tile = None;
            self.exiting_hover_tile = None;
            self.selection_transitions.reset();
        }
        if let Some(size) = self.viewport_size {
            let width = gallery_layout::tile_area_width(f32::from(size.width));
            self.grid.handle(GridInput::Layout {
                geometry: GridGeometry {
                    width: f64::from(width),
                    viewport: f64::from(f32::from(size.height)),
                    lead: f64::from(gallery_layout::lead(load_failed)),
                    trail: f64::from(gallery_layout::trail(total > 0, selection_mode)),
                },
                count: total,
                tile_size: f64::from(tile_size),
            });
        }
        let placement = (*self.grid.layout(), self.grid.scroll_top());
        if self.hover_placement != Some(placement) {
            self.hover_placement = Some(placement);
            self.hovered_tile = None;
            self.exiting_hover_tile = None;
        }

        // The timeline follows the session's sections and the grid's position.
        let mut timeline_effects = Vec::new();
        {
            let sections = self.runtime.read(cx).model().query().sections();
            if sections != self.timeline.sections() {
                let sections = sections.to_vec();
                timeline_effects.extend(self.timeline.handle(TimelineInput::Sections(sections)));
            }
        }
        let first_visible = self
            .grid
            .range()
            .map(|range| range.visible_start_index)
            .unwrap_or(0);
        timeline_effects.extend(self.timeline.handle(TimelineInput::View {
            total,
            viewport: self.grid.geometry().viewport,
            first_visible,
        }));
        // A rail or bar that is no longer drawn gets no release and no pointer leave:
        // what a drag or a hover on it held ends here (the timeline ends its own drag
        // and asks to resume demand), as the Solid parts' cleanup does on unmount.
        for effect in timeline_effects {
            if effect == TimelineEffect::ResumeDemand {
                self.grid_input(GridInput::ResumeDemand, cx);
            }
        }
        if !self.timeline.visible() {
            self.timeline_hovered = false;
        }
        if !scrollbar_visible(
            self.grid.layout().count,
            self.grid.min_offset(),
            self.grid.max_offset(),
        ) {
            self.scrollbar_drag = None;
        }
        self.sync_gesture(cx);

        let viewport = self.grid.viewport();
        if self.published != (viewport, page_failure_epoch) {
            self.published = (viewport, page_failure_epoch);
            self.runtime.update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::Query(QueryInput::SetViewport(viewport)), cx)
            });
        }

        let range = self.grid.range();
        let paused = self.grid.paused();
        let stamp = (version, range, paused);
        if self.demand != Some(stamp) {
            self.demand = Some(stamp);
            let tiles = match range {
                Some(range) => {
                    let query = self.runtime.read(cx).model().query();
                    (range.start_index..=range.end_index)
                        .filter_map(|index| {
                            query.asset_at(index).map(|asset| TileRequest {
                                key: thumbnail_key(asset),
                                visible: range.is_visible(index),
                            })
                        })
                        .collect()
                }
                None => Vec::new(),
            };
            self.thumbnails
                .update(cx, |thumbnails, _| thumbnails.sync(tiles, paused));
        }
        self.sync_animations(cx);
        self.sync_grid_cache(cx);
        cx.notify();
    }

    /// The animated pictures among the tiles in view play once scrolling has
    /// stopped (`ScrollIdle`): a fast scroll pauses them all and asks for no decode,
    /// and while a slower one goes on, the tiles that played keep playing as long as
    /// they stay in view, but none that came into view starts. A GIF and an animated
    /// WebP or APNG play from their summary's path (the index tells the latter by
    /// their header, ADR 0067); a picture the index has not read yet plays once the
    /// lightbox read its original (epic E20).
    fn sync_animations(&mut self, cx: &mut Context<Self>) {
        let side = (self.grid.layout().size as f32 * self.scale)
            .round()
            .max(1.0) as u32;
        let moving = self.moving.is_some();
        let mut tiles: Vec<TileAnimation> = match self.grid.range() {
            Some(range) if !self.grid.paused() => {
                let query = self.runtime.read(cx).model().query();
                let animations = self.animations.read(cx);
                (range.visible_start_index..=range.visible_end_index)
                    .filter_map(|index| {
                        let asset = query.asset_at(index)?;
                        let path = match asset.kind.as_str() {
                            "gif" => std::path::PathBuf::from(asset.preview_path.as_ref()?),
                            // Animated by its header (`is_animated`, ADR 0067), or
                            // found to be by the lightbox before the backfill read it.
                            "image" => match &asset.preview_path {
                                Some(path) => std::path::PathBuf::from(path),
                                None => animations.animated_path(asset.id)?.to_owned(),
                            },
                            _ => return None,
                        };
                        Some(TileAnimation {
                            asset_id: asset.id,
                            path,
                            version: asset.thumb_version.clone(),
                            area: (side, side),
                        })
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        if moving {
            tiles.retain(|tile| self.animating.contains(&tile.asset_id));
        }
        self.animating = tiles.iter().map(|tile| tile.asset_id).collect();
        self.animations
            .update(cx, |animations, cx| animations.sync_tiles(tiles, cx));
    }

    /// Applies a scroll input and starts the timer it asks for.
    fn scroll(&mut self, input: GridInput, cx: &mut Context<Self>) {
        self.grid_input(input, cx);
        self.refresh(cx);
    }

    /// Hands `input` to the grid and starts the timers it asks for, without a
    /// refresh.
    fn grid_input(&mut self, input: GridInput, cx: &mut Context<Self>) {
        let step = matches!(
            input,
            GridInput::ScrollBy { .. }
                | GridInput::ScrollTo { .. }
                | GridInput::ScrollToEdge { .. }
        );
        let before = self.grid.scroll_top();
        let effects = self.grid.handle(input);
        if step && self.grid.scroll_top() != before {
            self.moved(cx);
        }
        for effect in effects {
            let GridEffect::IdleTimer { token, delay } = effect;
            hooks::busy_for(Busy::ScrollIdle, delay);
            self.idle_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                this.update(cx, |this, cx| {
                    this.grid.handle(GridInput::IdleElapsed(token));
                    this.refresh(cx);
                })
                .ok();
            }));
        }
    }

    /// A scroll step moved the grid: the motion ends `IDLE_DELAY` after the last
    /// step, however slow, and the tiles in view play from then on.
    fn moved(&mut self, cx: &mut Context<Self>) {
        self.motion += 1;
        let motion = self.motion;
        self.moving = Some(motion);
        hooks::busy_for(Busy::ScrollIdle, IDLE_DELAY);
        self.motion_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(IDLE_DELAY).await;
            this.update(cx, |this, cx| {
                if this.moving == Some(motion) {
                    this.moving = None;
                    this.refresh(cx);
                }
            })
            .ok();
        }));
    }

    /// The viewport was laid out at `size`.
    fn measured(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        if self.viewport_size != Some(size) {
            self.viewport_size = Some(size);
            if let Some(dock) = &self.dock {
                dock.update(cx, |dock, cx| dock.set_viewport(size, cx));
            }
            self.refresh(cx);
        }
    }

    /// The wheel over the gallery: with Ctrl it changes the tile size, otherwise it
    /// scrolls. GPUI's delta is how far the content moves, so its sign is the
    /// opposite of a DOM wheel event's `deltaY`.
    fn on_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(area::WHEEL_LINE));
        let delta_y = -f64::from(f32::from(delta.y));
        if event.modifiers.control {
            if delta_y != 0.0 {
                self.runtime.update(cx, |runtime, cx| {
                    runtime.send(RuntimeInput::Zoom(delta_y), cx)
                });
            }
            return;
        }
        let at = self.now(cx);
        self.scroll(GridInput::ScrollBy { delta: delta_y, at }, cx);
    }

    fn scroll_to_edge(&mut self, edge: ScrollEdge, cx: &mut Context<Self>) {
        let at = self.now(cx);
        self.scroll(GridInput::ScrollToEdge { edge, at }, cx);
    }

    fn scroll_by(&mut self, delta: f64, cx: &mut Context<Self>) {
        let at = self.now(cx);
        self.scroll(GridInput::ScrollBy { delta, at }, cx);
    }

    fn page(&self) -> f64 {
        self.grid.visible_height() * area::PAGE_FRACTION
    }

    fn header(
        &self,
        total: usize,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let runtime = self.runtime.downgrade();
        let shape = window_frame::shape(window, cx);
        let tile_px = self.runtime.read(cx).model().tile_size();
        let slider_dragging = self.tile_size.read(cx).is_dragging();

        let identity = div()
            .id(IDENTITY_SELECTOR)
            .debug_selector(|| IDENTITY_SELECTOR.to_owned())
            .tooltip_content(
                TooltipContent::tier1(i18n.t("tooltips.brandLibrary")),
                TooltipPlacement::Bottom,
                cx,
            )
            .flex()
            .flex_none()
            .self_stretch()
            .items_center()
            .gap(px(identity::GAP))
            .text_size(px(identity::FONT_SIZE))
            .line_height(px(TYPOGRAPHY.card_title.line_height_px()))
            .font_family(fonts::SANS)
            .font_weight(weight(identity::FONT_WEIGHT))
            .text_color(color(roles.text_primary))
            .child(logo(theme.palette, identity::LOGO_SIZE))
            .child(PRODUCT_NAME);

        let open_settings = {
            let runtime = runtime.clone();
            Button::icon(
                OPEN_SETTINGS_ID,
                media_tagger_client::icons::IconName::Settings,
                i18n.t("topBar.openSettings"),
            )
            .variant(ButtonVariant::Ghost)
            .tooltip_content(TooltipContent::tier1(i18n.t("tooltips.settings")))
            .tooltip_placement(TooltipPlacement::Bottom)
            .size(search_row::SETTINGS_SIZE)
            .icon_size(search_row::ICON_SIZE)
            .radius(CONTROL_RADIUS)
            .track_focus(&self.settings_opener)
            .on_click(move |_, _, cx| runtime::send(&runtime, RuntimeInput::OpenSettings, cx))
        };

        let right_controls = no_drag(
            div()
                .id("workspace-right-controls")
                .flex()
                .flex_none()
                .items_center(),
        )
        .child(
            div()
                .id("open-settings-slot")
                .debug_selector(|| OPEN_SETTINGS_ID.to_owned())
                .child(hooks::target(hooks::Target::SettingsButton, open_settings)),
        )
        .child(chrome::window_controls_divider(theme))
        .child(chrome::window_controls(
            i18n,
            theme,
            chrome::window_state(window),
        ));

        // Row 1 (44px, bg_surface, border_subtle): empty space acts as window drag /
        // double-click maximize strip. Explicit top corner radius when `WindowShape::ROUNDED`
        // is active because `overflow_hidden` clips to a rectangle in GPUI (D10).
        let row1 = drag_surface(
            div()
                .debug_selector(|| HEADER_ROW1_SELECTOR.to_owned())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(search_row::COLUMN_GAP))
                .h(px(gallery_header::ROW1_HEIGHT))
                .px(px(gallery_header::PADDING_X))
                .bg(color(roles.bg_surface))
                .border_b_1()
                .border_color(color(roles.border_subtle))
                .when(shape.is_rounded(), |row| {
                    row.rounded_tl(px(shape.radius))
                        .rounded_tr(px(shape.radius))
                }),
            &self.drag,
        )
        .child(identity)
        .child(
            div()
                .id("workspace-search-slot")
                .debug_selector(|| SEARCH_SLOT_SELECTOR.to_owned())
                .flex()
                .flex_1()
                .justify_center()
                .min_w_0()
                .child(self.search.clone()),
        )
        .child(right_controls);

        let validation = self
            .search
            .update(cx, |search, cx| search.validation(i18n, window, cx))
            .map(|strip| {
                div()
                    .px(px(gallery_header::PADDING_X))
                    .py(px(4.0))
                    .bg(color(roles.bg_surface))
                    .border_b_1()
                    .border_color(color(roles.border_subtle))
                    .child(strip)
            });

        let tile_size_value = i18n.t_with(
            "tooltips.tileSizeValue",
            &Params::new().with("size", tile_px.to_string()),
        );
        let tile_size = div()
            .flex()
            .items_center()
            .gap(px(tools_row::TILE_SIZE_GAP))
            .child(
                div()
                    .id("tile-size-icon")
                    .flex()
                    .items_center()
                    .tooltip_content(
                        TooltipContent::tier1(i18n.t("controls.tileSize")),
                        TooltipPlacement::Bottom,
                        cx,
                    )
                    .child(
                        Icon::new(media_tagger_client::icons::IconName::Grid)
                            .size(tools_row::TILE_SIZE_ICON_SIZE)
                            .color(color(roles.text_secondary)),
                    ),
            )
            .child(
                div()
                    .id("tile-size-slider")
                    .flex()
                    .items_center()
                    .w(px(tools_row::SLIDER_WIDTH))
                    .py(px(tools_row::SLIDER_PADDING_Y))
                    .tooltip_with_options(
                        TooltipContent::live(
                            tile_size_value,
                            Some(i18n.t("tooltips.tileSizeHint")),
                        ),
                        TooltipOptions::new(TooltipPlacement::Bottom)
                            .live_drag(slider_dragging)
                            .focus_handle(self.tile_size.focus_handle(cx)),
                        cx,
                    )
                    .child(self.tile_size.clone()),
            );

        // Row 2 (36px, bg_sidebar, border_subtle): left filter controls, right count +
        // bulk toggle + tile size slider.
        let row2 = div()
            .debug_selector(|| HEADER_ROW2_SELECTOR.to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tools_row::GAP))
            .min_h(px(gallery_header::ROW2_HEIGHT))
            .px(px(gallery_header::PADDING_X))
            .py(px(4.0))
            .bg(color(roles.bg_sidebar))
            .border_b_1()
            .border_color(color(roles.border_subtle))
            // Media kind, divider, tag list, favorites only.
            .children(self.search.read(cx).tools(i18n, theme, cx))
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(tools_row::GAP))
                    .child(
                        div()
                            .debug_selector(|| RESULT_COUNT_SELECTOR.to_owned())
                            .font_family(fonts::MONO)
                            .text_size(px(TYPOGRAPHY.mono_sm.size))
                            .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
                            .text_color(color(roles.text_muted))
                            .whitespace_nowrap()
                            .child(result_count(i18n, total)),
                    )
                    .child(tools_divider(theme))
                    .child(hooks::target(
                        hooks::Target::BulkToggle,
                        self.bulk_toggle(i18n, cx),
                    ))
                    .child(tile_size),
            );

        div()
            .debug_selector(|| HEADER_SELECTOR.to_owned())
            .flex_none()
            .flex()
            .flex_col()
            .child(row1)
            .children(validation)
            .child(row2)
            .into_any_element()
    }

    fn empty_state(
        &self,
        state: EmptyState,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
    ) -> AnyElement {
        use media_tagger_client::shell::empty_state as layout;
        let height = (f32::from(window.viewport_size().height) - layout::VIEWPORT_INSET).max(0.0);
        let runtime = self.runtime.downgrade();
        let mut stack = EmptyStateView::new(
            state.icon(),
            i18n.t(state.title_key()),
            i18n.t(state.description_key()),
        )
        .theme(theme)
        .debug_selector(EMPTY_STATE_SELECTOR);
        if let Some(key) = state.action_key() {
            let button = match state {
                EmptyState::NoFolders => {
                    Button::new(ADD_FIRST_FOLDER_ID, SharedString::from(i18n.t(key)))
                        .variant(ButtonVariant::Primary)
                        .debug_selector(ADD_FIRST_FOLDER_ID)
                        .on_click(move |_, _, cx| {
                            runtime::send(&runtime, RuntimeInput::OpenFirstFolderSettings, cx)
                        })
                }
                EmptyState::NoResults => {
                    Button::new(CLEAR_FILTERS_ID, SharedString::from(i18n.t(key)))
                        .variant(ButtonVariant::Primary)
                        .debug_selector(CLEAR_FILTERS_ID)
                        .on_click(move |_, _, cx| {
                            runtime::send(&runtime, RuntimeInput::Search(SearchCommand::Clear), cx)
                        })
                }
            };
            stack = stack.action(button);
        }
        div()
            .w_full()
            .min_h(px(height))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(stack)
            .into_any_element()
    }
}

use gpui::App;

impl GalleryView {
    /// The gallery without assets: the load error banner, if any, above the empty
    /// state, inside the section's paddings.
    fn empty_body(
        &self,
        state: EmptyState,
        load_failed: bool,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
    ) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .pt(px(area::PADDING_TOP))
            .pl(px(area::PADDING_LEFT))
            .pr(px(area::PADDING_RIGHT))
            .when(load_failed, |body| {
                body.child(
                    self.load_error(i18n, theme)
                        .mb(px(gallery_layout::error_banner::MARGIN_BOTTOM)),
                )
            })
            .child(self.empty_state(state, i18n, theme, window))
            .into_any_element()
    }

    fn load_error(&self, i18n: &I18n<'_>, theme: Theme) -> gpui::Stateful<gpui::Div> {
        let runtime = self.runtime.downgrade();
        let grid_focus = self.grid_focus.clone();
        let control_pressed = self.control_pressed.clone();
        grid::load_error_banner(i18n, theme, control_pressed, move |_, window, cx| {
            // The banner leaves with the retry and its button with it: the focus goes
            // to the grid instead of nowhere, so the scroll keys work at once.
            window.focus(&grid_focus, cx);
            // The failed pages of the query, then the range the selection could not
            // read (`library.query.retryLoad(); selection.retry()`).
            runtime::send(&runtime, RuntimeInput::Query(QueryInput::RetryLoad), cx);
            runtime::send(&runtime, RuntimeInput::Selection(SelectionInput::Retry), cx)
        })
    }

    /// The alert of a tile favorite toggle that was refused or failed, shown until the
    /// next toggle (enter `140ms`, exit `100ms`); [`Self::bottom_stack`] places it. It
    /// takes the pointer, so a press on it starts no selection gesture; the wheel still
    /// scrolls the grid.
    fn favorite_failure(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let failed = self.runtime.read(cx).model().gallery_favorite_failed();
        let alert = failed.then(|| {
            Alert::new(
                FAVORITE_FAILED_SELECTOR,
                i18n.t("lightbox.favoriteSaveFailed"),
            )
            .tone(AlertTone::Error)
            .title(i18n.t("lightbox.saveFailedTitle"))
            .theme(theme)
            .debug_selector(FAVORITE_FAILED_SELECTOR)
        });
        let slot = Alert::animated_slot("gallery-favorite-failed-slot", alert, window, cx)?;
        Some(
            div()
                .max_w(px(favorite_alert::MAX_WIDTH))
                .block_mouse_except_scroll()
                .child(slot)
                .into_any_element(),
        )
    }

    /// The bulk dock, centred above the viewport's bottom edge, while it is present
    /// (also while it slides out).
    fn dock_row(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dock = self
            .dock
            .clone()
            .filter(|_| self.dock_presence.is_present())?;
        let now = self.now(cx);
        let open = self.dock_presence.is_open();
        let opacity = self.dock_presence.opacity(now);
        if !self.dock_presence.is_settled(now) {
            window.request_animation_frame();
        }
        let slide_y = (1.0 - opacity) * MOTION.distances.dock_slide_y;
        dock.update(cx, |dock, cx| {
            dock.set_mount_state(open, opacity, window, cx)
        });
        Some(
            div()
                .pb(px((media_tagger_client::bulk::layout::dock::MARGIN
                    - slide_y)
                    .max(0.0)))
                .opacity(opacity)
                .flex()
                .justify_center()
                .child(dock)
                .into_any_element(),
        )
    }

    /// What floats at the viewport's bottom, in one bottom-anchored column: the favorite
    /// failure alert at the left and, below it, the bulk dock. The alert so stands on top
    /// of the dock at the dock's real height, and `favorite_alert::INSET` above the
    /// bottom edge without it. The column takes no input: only the alert and the dock
    /// cover the grid.
    fn bottom_stack(alert: Option<AnyElement>, dock: Option<AnyElement>) -> Option<AnyElement> {
        if alert.is_none() && dock.is_none() {
            return None;
        }
        let alert_gap = if dock.is_some() {
            favorite_alert::DOCK_GAP
        } else {
            favorite_alert::INSET
        };
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .flex_col()
                .when_some(alert, |column, alert| {
                    column.child(
                        div()
                            .flex()
                            .pl(px(area::PADDING_LEFT))
                            .pr(px(area::PADDING_RIGHT))
                            .pb(px(alert_gap))
                            .child(alert),
                    )
                })
                .children(dock)
                .into_any_element(),
        )
    }

    /// Renders the cached tile grid subtree and reports whether a short tile-local
    /// animation (hover exit fade or selection ring entrance) needs another frame.
    fn render_grid_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, bool) {
        let theme = theme::active(cx);
        let (i18n, load_failed) = {
            let runtime = self.runtime.read(cx);
            (runtime.i18n(), runtime.model().gallery_load_failed())
        };
        let (elements, anim_active) = self.grid_body(load_failed, &i18n, theme, window, cx);
        self.grid_paint_stamp = Some(self.current_grid_paint_stamp(cx));
        (elements, anim_active)
    }

    /// The rendered rows, the footer and the load error banner, each placed relative
    /// to the top of the viewport.
    fn grid_body(
        &mut self,
        load_failed: bool,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> (Vec<AnyElement>, bool) {
        let now = cx.background_executor().now();
        let reduce_motion = crate::ui::motion::effective_reduce_motion(cx);
        let mut keep_animating = false;
        let exiting_hover = match self.exiting_hover_tile {
            Some((exit_idx, started_at)) if !reduce_motion => {
                let raw = (now.saturating_duration_since(started_at).as_secs_f32()
                    / MOTION.durations.micro.as_secs_f32())
                .clamp(0.0, 1.0);
                if raw >= 1.0 {
                    self.exiting_hover_tile = None;
                    None
                } else {
                    window.request_animation_frame();
                    keep_animating = true;
                    Some((exit_idx, 1.0 - MOTION.easings.out.sample(raw)))
                }
            }
            _ => {
                self.exiting_hover_tile = None;
                None
            }
        };
        let model = self.runtime.read(cx).model();
        let query = model.query();
        let selection = model.selection();
        let selection_mode = selection.enabled();
        // What a tile shows while a rectangle is dragged over it, and what is
        // selected otherwise; a slot without an asset follows the ranges only.
        let selected = |index: usize, asset_id: Option<i64>| {
            selection_mode
                && self
                    .gesture
                    .is_preview_selected(index, selection.is_selected(index, asset_id))
        };
        let thumbnails = self.thumbnails.read(cx);
        let animations = self.animations.read(cx);
        let layout = *self.grid.layout();
        let size = layout.size as f32;
        let gap = layout.gap as f32;
        let stride = layout.stride as f32;
        let paused = self.grid.paused();
        let allow_selection_anim = selection_mode && !reduce_motion && !paused;
        let (mut next_visible_selected, frame_selection_anim) =
            self.selection_transitions.begin_frame(
                now,
                allow_selection_anim,
                selection.count(),
                query.total(),
                selection.busy(),
            );
        let mut elements: Vec<AnyElement> = Vec::new();
        let mut tiles: Vec<AnyElement> = Vec::new();

        if let Some(rows) = self.grid.rows() {
            // Clear stale hover state if the hovered tile scrolled outside visible rows
            // (off-screen overscan rows do not attach `on_hover`).
            if let Some((hovered_index, _)) = self.hovered_tile {
                let hovered_visible = layout.columns > 0
                    && (rows.visible_first..=rows.visible_last)
                        .contains(&(hovered_index / layout.columns));
                if !hovered_visible {
                    self.hovered_tile = None;
                }
            }
            let tile_texts = grid::TileTexts::from_i18n(i18n);
            let query_version = query.version();
            let plate_visible_first = rows.visible_first.saturating_sub(1);
            let plate_visible_last = rows.visible_last.saturating_add(1);
            for row in rows.first..=rows.last {
                let row_visible = (rows.visible_first..=rows.visible_last).contains(&row);
                // Media-group backplates extend `4px` beyond their row, so keep tooltips
                // active on the immediately adjacent rows whose rim can peek into view.
                let plate_visible = (plate_visible_first..=plate_visible_last).contains(&row);
                let y = self.grid.row_y(row) as f32;
                let first = row * layout.columns;
                let lanes = layout.columns.min(layout.count.saturating_sub(first));
                let assets: Vec<_> = (0..lanes)
                    .map(|lane| query.asset_at(first + lane))
                    .collect();
                let outset = gallery_layout::tile::GROUP_PLATE_OUTSET;
                for (from, to) in
                    group_plates(assets.iter().map(|asset| asset.and_then(media_group)))
                {
                    let group_total = if plate_visible {
                        if let Some(key) = assets[from].and_then(media_group) {
                            self.group_spans.group_total(
                                query_version,
                                layout.count,
                                key,
                                first + from,
                                first + to,
                                |idx| query.asset_at(idx).map(media_group),
                            )
                        } else {
                            GroupCount::exact(to - from + 1)
                        }
                    } else {
                        GroupCount::exact(to - from + 1)
                    };
                    elements.push(
                        grid::group_plate(
                            first + from,
                            to - from + 1,
                            group_total,
                            size,
                            gap,
                            plate_visible,
                            i18n,
                            &tile_texts,
                            theme,
                            cx,
                        )
                        .left(px(area::PADDING_LEFT + from as f32 * stride - outset))
                        .top(px(y - outset))
                        .into_any_element(),
                    );
                }
                for (lane, asset) in assets.into_iter().enumerate() {
                    let index = first + lane;
                    let x = area::PADDING_LEFT + lane as f32 * stride;
                    tiles.push(match asset {
                        Some(asset) => {
                            let asset_id = asset.id;
                            let (hovered, hover_generation) = if row_visible {
                                match self.hovered_tile {
                                    Some((hovered_index, generation)) if hovered_index == index => {
                                        (true, generation)
                                    }
                                    _ => (false, 0),
                                }
                            } else {
                                (false, 0)
                            };
                            let hover_exit_opacity = if row_visible {
                                exiting_hover
                                    .filter(|(exit_idx, _)| *exit_idx == index && !hovered)
                                    .map(|(_, opacity)| opacity)
                            } else {
                                None
                            };
                            let is_selected = selected(index, Some(asset_id));
                            let animate_selection = self.selection_transitions.observe_tile(
                                &mut next_visible_selected,
                                asset_id,
                                is_selected,
                                now,
                                frame_selection_anim,
                            );
                            if animate_selection && !reduce_motion {
                                self.selection_anim_until = Some(now + Duration::from_millis(100));
                            }
                            let on_hover: Option<grid::HoverHandler> = row_visible.then(|| {
                                Box::new(cx.listener(move |this, is_hovered: &bool, _, cx| {
                                    let reduce = crate::ui::motion::effective_reduce_motion(cx);
                                    if *is_hovered {
                                        let prev = this.hovered_tile.map(|(i, _)| i);
                                        if prev != Some(index) {
                                            if let Some(prev_idx) = prev {
                                                if !reduce {
                                                    this.exiting_hover_tile = Some((
                                                        prev_idx,
                                                        cx.background_executor().now(),
                                                    ));
                                                }
                                            }
                                            if this
                                                .exiting_hover_tile
                                                .is_some_and(|(i, _)| i == index)
                                            {
                                                this.exiting_hover_tile = None;
                                            }
                                            this.hover_generation =
                                                this.hover_generation.wrapping_add(1);
                                            this.hovered_tile =
                                                Some((index, this.hover_generation));
                                            this.grid_body.update(cx, |_, cx| cx.notify());
                                        }
                                    } else if this.hovered_tile.map(|(i, _)| i) == Some(index) {
                                        this.hovered_tile = None;
                                        if !reduce {
                                            this.exiting_hover_tile =
                                                Some((index, cx.background_executor().now()));
                                        }
                                        this.grid_body.update(cx, |_, cx| cx.notify());
                                    }
                                })) as grid::HoverHandler
                            });
                            let on_click: Option<grid::ClickHandler> = row_visible.then(|| {
                                Box::new(cx.listener(
                                    move |this, event: &ClickEvent, window, cx| {
                                        this.tile_clicked(asset_id, index, event, window, cx)
                                    },
                                )) as grid::ClickHandler
                            });
                            let on_checkbox_click: Option<grid::ClickHandler> =
                                (row_visible && (is_selected || hovered)).then(|| {
                                    Box::new(cx.listener(move |this, event: &ClickEvent, _, cx| {
                                        this.tile_checkbox_clicked(asset_id, index, event, cx)
                                    })) as grid::ClickHandler
                                });
                            let on_favorite_click: Option<grid::ClickHandler> =
                                (row_visible && (asset.is_favorite || hovered)).then(|| {
                                    Box::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.tile_favorite_clicked(asset_id, cx)
                                    })) as grid::ClickHandler
                                });
                            hooks::target(
                                hooks::Target::Tile(index),
                                grid::tile(
                                    grid::TileParams {
                                        asset,
                                        index,
                                        size,
                                        picture: thumbnails.picture(&thumbnail_key(asset)),
                                        animation: animations.frame(Owner::Tile(asset_id)),
                                        selected: is_selected,
                                        animate_selection,
                                        interactive: row_visible,
                                        hovered,
                                        hover_generation,
                                        hover_exit_opacity,
                                        i18n,
                                        texts: &tile_texts,
                                        theme,
                                        on_hover,
                                        on_click,
                                        on_checkbox_click,
                                        on_favorite_click,
                                    },
                                    cx,
                                )
                                .left(px(x))
                                .top(px(y)),
                            )
                            .into_any_element()
                        }
                        None => div()
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .size(px(size))
                            .child(grid::placeholder(
                                index,
                                size,
                                !paused && !crate::ui::motion::effective_reduce_motion(cx),
                                selected(index, None),
                                theme,
                            ))
                            .into_any_element(),
                    });
                }
            }
        } else {
            self.hovered_tile = None;
        }
        self.selection_transitions
            .finish_frame(next_visible_selected);
        // Backplates lie behind every tile.
        elements.append(&mut tiles);

        if load_failed {
            let width = self
                .viewport_size
                .map(|size| gallery_layout::tile_area_width(f32::from(size.width)))
                .unwrap_or_default();
            elements.push(
                self.load_error(i18n, theme)
                    .absolute()
                    .left(px(area::PADDING_LEFT))
                    .top(px(self.grid.lead_y() as f32 + area::PADDING_TOP))
                    .w(px(width))
                    .into_any_element(),
            );
        }
        elements.push(
            grid::status_footer(query.total(), i18n, theme)
                .top(px(self.grid.trail_y() as f32))
                .into_any_element(),
        );
        // The rectangle of a drag selection, above everything of the grid.
        if let Some(preview) = self.gesture.preview() {
            let rectangle = preview.rectangle;
            elements.push(
                grid::selection_rectangle(rectangle.width as f32, rectangle.height as f32, theme)
                    .left(px(rectangle.left as f32))
                    .top(px(rectangle.top as f32))
                    .into_any_element(),
            );
        }
        if let Some(until) = self.selection_anim_until {
            if now < until {
                keep_animating = true;
            } else {
                self.selection_anim_until = None;
            }
        }
        (elements, keep_animating)
    }
}

impl Render for GalleryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::active(cx);
        let (i18n, empty, load_failed, total) = {
            let runtime = self.runtime.read(cx);
            let model = runtime.model();
            (
                runtime.i18n(),
                empty_state(model),
                model.gallery_load_failed(),
                model.query().total(),
            )
        };
        let scale = window.scale_factor();
        if scale != self.scale {
            self.scale = scale;
            self.sync_animations(cx);
            let weak_grid = self.grid_body.downgrade();
            window.defer(cx, move |_, cx| {
                weak_grid.update(cx, |_, cx| cx.notify()).ok();
            });
        }
        let header = self.header(total, &i18n, theme, window, cx);
        let body = match empty {
            Some(state) => {
                vec![self.empty_body(state, load_failed, &i18n, theme, window)]
            }
            None => {
                // Keep tooltips and E2E targets of the cached tile grid alive on
                // cache-hit frames; a cache miss clears and refreshes them in prepaint.
                tooltip::retain_cached_scope(GRID_CACHE_SCOPE, window, cx);
                hooks::retain_cached_targets(GRID_CACHE_SCOPE);
                // The position bar and the month timeline first: their tab stops come
                // before the banner's Retry, as in the Solid DOM. Nothing of the grid
                // lies under them (the tile area keeps clear of the right 34 px).
                // Both run the viewport's whole height, beside the floating header,
                // which lies inside the tiles' columns.
                let mut body: Vec<AnyElement> = Vec::new();
                body.extend(self.scrollbar(&i18n, theme, window, cx));
                body.extend(self.timeline_rail(&i18n, theme, window, cx));
                body.push(
                    AnyView::from(self.grid_body.clone())
                        .cached(grid_cache_style())
                        .into_any_element(),
                );
                body
            }
        };
        let favorite_failure = self.favorite_failure(&i18n, theme, window, cx);
        let bottom_stack = Self::bottom_stack(favorite_failure, self.dock_row(window, cx));
        let drag_selecting = self.gesture.dragging();
        // Reports the viewport's size after layout. A new size is applied after this
        // frame, since nothing may change state while a frame is drawn.
        let measure = {
            let view = cx.entity().downgrade();
            let known = self.viewport_size;
            let origin = self.viewport_origin.clone();
            canvas(
                move |bounds, window, cx| {
                    origin.set(Some(bounds.origin));
                    if known != Some(bounds.size) {
                        let size = bounds.size;
                        window.defer(cx, move |_, cx| {
                            view.update(cx, |view, cx| view.measured(size, cx)).ok();
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        div()
            .key_context(KeyContext::Gallery.name())
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            // A modal dialog drawn from the header (the tag list) leaves the grid alone:
            // its keys do not scroll or select what lies under it.
            .on_action(cx.listener(|this, _: &ScrollStart, _, cx| {
                if !layers::has_modal(cx) {
                    this.scroll_to_edge(ScrollEdge::Start, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &ScrollEnd, _, cx| {
                if !layers::has_modal(cx) {
                    this.scroll_to_edge(ScrollEdge::End, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| {
                if !layers::has_modal(cx) {
                    let page = this.page();
                    this.scroll_by(-page, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| {
                if !layers::has_modal(cx) {
                    let page = this.page();
                    this.scroll_by(page, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &LineUp, _, cx| {
                if !layers::has_modal(cx) {
                    this.scroll_by(-area::KEY_LINE, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &LineDown, _, cx| {
                if !layers::has_modal(cx) {
                    this.scroll_by(area::KEY_LINE, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                if !layers::has_modal(cx) {
                    this.select_all(window, cx)
                }
            }))
            .child(header)
            .child(
                div()
                    .id("workspace-viewport")
                    .debug_selector(|| VIEWPORT_SELECTOR.to_owned())
                    .track_focus(&self.grid_focus)
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .on_scroll(cx.listener(Self::on_wheel))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            window.focus(&this.grid_focus, cx);
                            this.selection_press(event, window, cx);
                        }),
                    )
                    // `cursor-crosshair` while a rectangle is dragged.
                    .when(drag_selecting, |viewport| viewport.cursor_crosshair())
                    .child(measure)
                    .child(self.selection_listeners(cx))
                    .children(body)
                    // The favorite failure alert and the dock, stacked at the bottom.
                    .children(bottom_stack),
            )
    }
}
