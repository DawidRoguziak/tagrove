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
    canvas, div, prelude::*, px, AnyElement, ClickEvent, Context, Div, Entity, EventEmitter,
    FocusHandle, MouseButton, MouseDownEvent, Pixels, ScrollEvent, SharedString, Size,
    Subscription, Task, Window,
};
use media_tagger_client::{
    controls::{ButtonVariant, SliderRange},
    gallery::{
        layout::{self as gallery_layout, area, group_plates, media_group, thumbnail_key},
        scrollbar_visible,
        virtual_grid::IDLE_DELAY,
        GridEffect, GridGeometry, GridInput, LibraryRange, ScrollEdge, ScrollbarDrag,
        SelectionGesture, SelectionInput, TileRequest, TimelineEffect, TimelineInput,
        TimelineScrubber, VirtualGrid,
    },
    i18n::I18n,
    library::{QueryInput, Viewport},
    model::Model as _,
    overlay::LayerId,
    probe::Busy,
    runtime::{RuntimeInput, TILE_SIZE_MAX, TILE_SIZE_MIN, TILE_SIZE_STEP},
    shell::{
        count_chip, empty_state, identity, island, item_count, search_row, tools_row, EmptyState,
        PRODUCT_NAME,
    },
    shortcuts::KeyContext,
    theme::{Theme, RADII, TYPOGRAPHY},
    window_chrome::DragSurface,
};

pub use grid::{
    animation_selector, chip_selector, group_plate_selector, init, key_bindings, loader_selector,
    picture_selector, placeholder_selector, selection_mark_selector, tile_selector, GalleryEvent,
    LineDown, LineUp, PageDown, PageUp, ScrollEnd, ScrollStart, SelectAll, FOOTER_SELECTOR,
    LOAD_ERROR_SELECTOR, LOAD_RETRY_ID, SELECTION_RECTANGLE_SELECTOR, VIEWPORT_SELECTOR,
};
pub use position::{
    timeline_tick_selector, timeline_year_selector, SCROLLBAR_SELECTOR, SCROLLBAR_THUMB_SELECTOR,
    TIMELINE_LABEL_SELECTOR, TIMELINE_LAYER_SELECTOR, TIMELINE_MARKER_SELECTOR, TIMELINE_SELECTOR,
};
pub use selection::BULK_TOGGLE_ID;

use super::{
    bulk_dock::BulkDock,
    chrome::{self, drag_surface, no_drag},
    search::SearchBar,
};
use crate::{
    animations::{Animations, Owner, TileAnimation},
    control::hooks,
    runtime::{self, Runtime},
    thumbs::Thumbnails,
    ui::{
        button::Button,
        fonts,
        icon::Icon,
        layers,
        logo::logo,
        slider::{Slider, SliderEvent},
        theme::{self, box_shadows, color, weight},
    },
};

/// Element id of the settings button (`#open-settings-button`).
pub const OPEN_SETTINGS_ID: &str = "open-settings-button";
/// Debug selectors (`VisualTestContext::debug_bounds`).
pub const HEADER_SELECTOR: &str = "workspace-header";
pub const SEARCH_SLOT_SELECTOR: &str = "workspace-search-slot";
/// The logo and product name: part of the header's drag surface.
pub const IDENTITY_SELECTOR: &str = "workspace-identity";
pub const COUNT_SELECTOR: &str = "workspace-count";
pub const EMPTY_STATE_SELECTOR: &str = "gallery-empty-state";
/// The empty state's icon tile and the ring drawn around it.
pub const EMPTY_STATE_ICON_TILE_SELECTOR: &str = "gallery-empty-state-icon-tile";
pub const EMPTY_STATE_ICON_RING_SELECTOR: &str = "gallery-empty-state-icon-ring";
pub const EMPTY_STATE_TITLE_SELECTOR: &str = "gallery-empty-state-title";
pub const ADD_FIRST_FOLDER_ID: &str = "gallery-add-first-folder";

/// What the thumbnails were last told: the cache version of the rows, the range and
/// the pause flag. The tiles are collected again only when one of them changed.
type DemandStamp = (u64, Option<LibraryRange>, bool);

pub struct GalleryView {
    runtime: Entity<Runtime>,
    thumbnails: Entity<Thumbnails>,
    /// The animations of the tiles in view (epic E20).
    animations: Entity<Animations>,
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
    /// The height of the floating header as last laid out; `None` before the first
    /// frame, when its estimate stands in.
    header_height: Option<f32>,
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
    /// The bulk dock, while selection mode is on.
    dock: Option<Entity<BulkDock>>,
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
        let search = cx.new(|cx| SearchBar::new(runtime.clone(), window, cx));
        let subscriptions = vec![
            cx.subscribe(&tile_size, |this, _, event, cx| {
                let SliderEvent::Input(value) = *event;
                this.runtime.update(cx, |runtime, cx| {
                    runtime.send(RuntimeInput::SetTileSize(value), cx)
                });
            }),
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
            // A picture arrived or failed: the tiles are drawn again.
            cx.observe(&thumbnails, |_, _, cx| cx.notify()),
            // A tile's animation moved to its next frame.
            cx.observe(&animations, |_, _, cx| cx.notify()),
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
        let mut view = Self {
            runtime,
            thumbnails,
            animations,
            scale: 1.0,
            search,
            settings_opener,
            tile_size,
            drag: Rc::default(),
            grid: VirtualGrid::new(),
            viewport_size: None,
            header_height: None,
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
            _subscriptions: subscriptions,
        };
        // Selection mode outlives the view: one made while it is on (back from the
        // settings page) takes its layer at once, and shows its dock.
        view.sync_selection_layer(window, cx);
        view.sync_dock(window, cx);
        view
    }

    /// The bulk dock, while selection mode is on.
    pub fn dock(&self) -> Option<&Entity<BulkDock>> {
        self.dock.as_ref()
    }

    /// Shows the bulk dock exactly while selection mode is on
    /// (`selection.enabled ? <BulkDock/> : null`).
    fn sync_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (self.selection_enabled(cx), self.dock.is_some()) {
            (true, false) => {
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
            (false, true) => self.dock = None,
            _ => {}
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
        let (total, tile_size, load_failed, selection_mode, page_failure_epoch, version) = {
            let model = self.runtime.read(cx).model();
            let query = model.query();
            (
                query.total(),
                model.tile_size(),
                model.gallery_load_failed(),
                model.selection().enabled(),
                query.page_failure_epoch(),
                query.version(),
            )
        };
        if let Some(size) = self.viewport_size {
            let width = gallery_layout::tile_area_width(f32::from(size.width));
            self.grid.handle(GridInput::Layout {
                geometry: GridGeometry {
                    width: f64::from(width),
                    viewport: f64::from(f32::from(size.height)),
                    lead: f64::from(self.cover() + gallery_layout::lead(load_failed)),
                    trail: f64::from(gallery_layout::trail(total > 0, selection_mode)),
                    cover: f64::from(self.cover()),
                },
                count: total,
                tile_size: f64::from(tile_size),
            });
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

    /// The band at the top of the viewport the floating header covers: its distance
    /// from the top and its height.
    pub fn cover(&self) -> f32 {
        island::TOP + self.header_height.unwrap_or(island::ESTIMATED_HEIGHT)
    }

    /// The floating header was laid out `height` high.
    fn header_measured(&mut self, height: f32, cx: &mut Context<Self>) {
        if self.header_height != Some(height) {
            self.header_height = Some(height);
            self.refresh(cx);
        }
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
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let model = self.runtime.read(cx).model();
        let runtime = self.runtime.downgrade();

        let identity = div()
            .debug_selector(|| IDENTITY_SELECTOR.to_owned())
            .flex()
            .flex_none()
            .self_stretch()
            .items_center()
            .gap(px(identity::GAP))
            .text_size(px(identity::FONT_SIZE))
            .line_height(px(TYPOGRAPHY.title.line_height_px()))
            .font_family(fonts::DISPLAY)
            .font_weight(weight(identity::FONT_WEIGHT))
            .text_color(color(roles.on_surface))
            .child(logo(theme.palette, identity::LOGO_SIZE))
            .child(PRODUCT_NAME);

        let open_settings = {
            let runtime = runtime.clone();
            Button::icon(
                OPEN_SETTINGS_ID,
                media_tagger_client::icons::IconName::Settings,
                i18n.t("topBar.openSettings"),
            )
            .tooltip(i18n.t("topBar.openSettings"))
            .size(search_row::SETTINGS_SIZE)
            .icon_size(search_row::ICON_SIZE)
            .borderless(true)
            .track_focus(&self.settings_opener)
            .on_click(move |_, _, cx| runtime::send(&runtime, RuntimeInput::OpenSettings, cx))
        };

        // The settings button and the window buttons: round 28 px buttons in one pill.
        let cluster = no_drag(
            div()
                .id("workspace-cluster")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(search_row::CLUSTER_GAP))
                .p(px(search_row::CLUSTER_PADDING))
                .rounded(px(RADII.full))
                .border_1()
                .border_color(color(roles.outline_variant))
                .bg(color(roles.surface_container_low)),
        )
        .child(
            div()
                .id("open-settings-slot")
                .debug_selector(|| OPEN_SETTINGS_ID.to_owned())
                .child(hooks::target(hooks::Target::SettingsButton, open_settings)),
        )
        .child(chrome::window_controls(
            i18n,
            theme,
            chrome::window_state(window),
            false,
        ));

        let search = drag_surface(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(search_row::COLUMN_GAP))
                .min_h(px(search_row::MIN_HEIGHT)),
            &self.drag,
        )
        .child(identity)
        .child(
            no_drag(
                div()
                    .id("workspace-search-slot")
                    .debug_selector(|| SEARCH_SLOT_SELECTOR.to_owned())
                    .flex()
                    .flex_1()
                    .justify_center()
                    .min_w_0(),
            )
            .child(self.search.clone()),
        )
        .child(cluster);

        // The item count: a dot and the count in mono, without a chip.
        let count = div()
            .debug_selector(|| COUNT_SELECTOR.to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(count_chip::GAP))
            .font_family(fonts::MONO)
            .text_size(px(TYPOGRAPHY.mono_sm.size))
            .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
            .font_weight(weight(TYPOGRAPHY.weight_medium))
            .text_color(color(roles.on_surface_variant))
            .child(
                div()
                    .size(px(count_chip::DOT_SIZE))
                    .flex_none()
                    .rounded_full()
                    .bg(color(roles.accent)),
            )
            .child(item_count(i18n, model.query().total()));

        let tile_size = div()
            .flex()
            .items_center()
            .gap(px(tools_row::TILE_SIZE_GAP))
            .child(
                Icon::new(media_tagger_client::icons::IconName::Grid)
                    .size(tools_row::TILE_SIZE_ICON_SIZE)
                    .color(color(roles.on_surface_variant)),
            )
            .child(
                div()
                    .text_size(px(TYPOGRAPHY.label_md.size))
                    .line_height(px(TYPOGRAPHY.label_md.line_height_px()))
                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                    .text_color(color(roles.on_surface_variant))
                    .child(i18n.t("controls.tileSize")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .w(px(tools_row::SLIDER_WIDTH))
                    .py(px(tools_row::SLIDER_PADDING_Y))
                    .child(self.tile_size.clone()),
            );

        let tools = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tools_row::GAP))
            .min_h(px(tools_row::MIN_HEIGHT))
            // Media kind, the tag list and favourites, then the count.
            .children(self.search.read(cx).tools(i18n, theme, cx))
            .child(super::search::tools_divider(theme))
            .child(count)
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(px(tools_row::GAP))
                    .child(hooks::target(
                        hooks::Target::BulkToggle,
                        self.bulk_toggle(i18n, cx),
                    ))
                    .child(tile_size),
            );

        // The line between the rows, across the island's content box (`border-t`).
        let divider = div()
            .h(px(island::DIVIDER))
            .bg(color(roles.outline_variant));

        // Reports the island's height after layout, applied after this frame. An
        // absolute child is laid out from the padding box, inside the borders, so the
        // canvas is the island less its top and bottom borders.
        let measure = {
            let view = cx.entity().downgrade();
            let known = self.header_height;
            canvas(
                move |bounds, window, cx| {
                    let height = f32::from(bounds.size.height) + 2.0 * island::BORDER;
                    if known != Some(height) {
                        window.defer(cx, move |_, cx| {
                            view.update(cx, |view, cx| view.header_measured(height, cx))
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
        };

        // The floating island (ADR 0070, design v2 D11): over the grid, which scrolls
        // under it. It takes the pointer from what lies beneath, but not the wheel: the
        // wheel over it scrolls the grid.
        self.across_island(
            div()
                .debug_selector(|| HEADER_SELECTOR.to_owned())
                .absolute()
                .top(px(island::TOP)),
        )
        .flex()
        .flex_col()
        .gap(px(island::ROW_GAP))
        .px(px(island::PADDING_X))
        .py(px(island::PADDING_Y))
        .rounded(px(island::RADIUS))
        .bg(color(tokens.island_fill()))
        .border_1()
        .border_color(color(roles.outline_variant))
        .shadow(box_shadows(tokens.island_shadow()))
        .block_mouse_except_scroll()
        .child(measure)
        .child(search)
        .child(divider)
        .child(tools)
        .children(self.search.read(cx).validation(i18n, cx))
        .into_any_element()
    }

    /// Where the floating header lies: its left edge in the viewport and its width,
    /// at most `island::MAX_WIDTH` and centred over the tiles (D11). `None` before the
    /// viewport was measured, when the island spans the tiles' columns less the inset.
    pub fn island_span(&self) -> Option<(f32, f32)> {
        self.viewport_size.map(|size| {
            island::span(
                area::PADDING_LEFT,
                gallery_layout::tile_area_width(f32::from(size.width)),
            )
        })
    }

    /// Places `element` across the island's span.
    fn across_island(&self, element: Div) -> Div {
        match self.island_span() {
            Some((left, width)) => element.left(px(left)).w(px(width)),
            None => element
                .left(px(area::PADDING_LEFT + island::TILE_INSET))
                .right(px(area::PADDING_RIGHT + island::TILE_INSET)),
        }
    }

    fn empty_state(
        &self,
        state: EmptyState,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
    ) -> AnyElement {
        use media_tagger_client::shell::empty_state as layout;
        let roles = &theme.tokens().roles;
        let height = (f32::from(window.viewport_size().height) - layout::VIEWPORT_INSET).max(0.0);
        let runtime = self.runtime.downgrade();
        div()
            .debug_selector(|| EMPTY_STATE_SELECTOR.to_owned())
            .mx_auto()
            .w_full()
            .max_w(px(layout::MAX_WIDTH))
            .min_h(px(height))
            .p(px(layout::PADDING))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(layout::GAP))
            .text_center()
            .child(
                div()
                    .debug_selector(|| EMPTY_STATE_ICON_TILE_SELECTOR.to_owned())
                    .mb(px(layout::ICON_TILE_MARGIN_BOTTOM))
                    .size(px(layout::ICON_TILE_SIZE))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(RADII.lg))
                    .bg(color(
                        roles
                            .primary
                            .with_alpha_percent(layout::ICON_TILE_FILL_PERCENT),
                    ))
                    .relative()
                    // The ring is drawn around the tile, not beneath it: the fill is
                    // translucent and a shadow would show through it.
                    .child(
                        div()
                            .debug_selector(|| EMPTY_STATE_ICON_RING_SELECTOR.to_owned())
                            .absolute()
                            .top(px(-layout::ICON_TILE_RING_WIDTH))
                            .left(px(-layout::ICON_TILE_RING_WIDTH))
                            .right(px(-layout::ICON_TILE_RING_WIDTH))
                            .bottom(px(-layout::ICON_TILE_RING_WIDTH))
                            .rounded(px(RADII.lg + layout::ICON_TILE_RING_WIDTH))
                            .border_1()
                            .border_color(color(
                                roles
                                    .primary
                                    .with_alpha_percent(layout::ICON_TILE_RING_PERCENT),
                            )),
                    )
                    .child(
                        Icon::new(state.icon())
                            .size(layout::ICON_SIZE)
                            .color(color(roles.primary)),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| EMPTY_STATE_TITLE_SELECTOR.to_owned())
                    .text_size(px(layout::TITLE.size))
                    .line_height(px(layout::TITLE.line_height_px()))
                    .font_family(fonts::DISPLAY)
                    .font_weight(weight(TYPOGRAPHY.heading_weight))
                    .text_color(color(roles.on_surface))
                    .child(i18n.t(state.title_key())),
            )
            .child(
                div()
                    .max_w(px(layout::DESCRIPTION_MAX_WIDTH))
                    .text_size(px(layout::DESCRIPTION.size))
                    .line_height(px(layout::DESCRIPTION.line_height_px()))
                    .text_color(color(roles.on_surface_variant))
                    .child(i18n.t(state.description_key())),
            )
            .when_some(state.action_key(), |element, key| {
                element.child(
                    Button::new(ADD_FIRST_FOLDER_ID, SharedString::from(i18n.t(key)))
                        .variant(ButtonVariant::Primary)
                        .debug_selector(ADD_FIRST_FOLDER_ID)
                        .on_click(move |_, _, cx| {
                            runtime::send(&runtime, RuntimeInput::OpenFirstFolderSettings, cx)
                        }),
                )
            })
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
            .pt(px(self.cover() + area::PADDING_TOP))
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

    /// The rendered rows, the footer and the load error banner, each placed relative
    /// to the top of the viewport.
    fn grid_body(
        &self,
        load_failed: bool,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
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
        let mut elements: Vec<AnyElement> = Vec::new();
        let mut tiles: Vec<AnyElement> = Vec::new();

        if let Some(rows) = self.grid.rows() {
            for row in rows.first..=rows.last {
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
                    elements.push(
                        grid::group_plate(to - from + 1, size, gap, theme)
                            .debug_selector(move || grid::group_plate_selector(first + from))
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
                            hooks::target(
                                hooks::Target::Tile(index),
                                grid::tile(
                                    asset,
                                    index,
                                    size,
                                    thumbnails.picture(&thumbnail_key(asset)),
                                    animations.frame(Owner::Tile(asset_id)),
                                    selected(index, Some(asset_id)),
                                    i18n,
                                    theme,
                                    cx.listener(move |this, event: &ClickEvent, window, cx| {
                                        this.tile_clicked(asset_id, index, event, window, cx)
                                    }),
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
                                !paused,
                                selected(index, None),
                                theme,
                            ))
                            .into_any_element(),
                    });
                }
            }
        }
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
                    .top(px(self.grid.lead_y() as f32
                        + self.cover()
                        + area::PADDING_TOP))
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
                    // The gesture measures from the bottom of the floating header.
                    .top(px(rectangle.top as f32 + self.cover()))
                    .into_any_element(),
            );
        }
        elements
    }
}

impl Render for GalleryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::active(cx);
        let (i18n, empty, load_failed) = {
            let runtime = self.runtime.read(cx);
            (
                runtime.i18n(),
                empty_state(runtime.model()),
                runtime.model().gallery_load_failed(),
            )
        };
        // Textures of pictures the cache dropped since the last frame.
        self.thumbnails
            .update(cx, |thumbnails, cx| thumbnails.release_textures(window, cx));
        // And of the tiles' animation frames; a frame that only moved an animation
        // is no work for the E2E control surface.
        if self
            .animations
            .update(cx, |animations, cx| animations.drawn(window, cx))
        {
            hooks::media_frame_drawn();
        }
        let scale = window.scale_factor();
        if scale != self.scale {
            self.scale = scale;
            self.sync_animations(cx);
        }
        let header = self.header(&i18n, theme, window, cx);
        let body = match empty {
            Some(state) => {
                vec![self.empty_body(state, load_failed, &i18n, theme, window)]
            }
            None => {
                // The position bar and the month timeline first: their tab stops come
                // before the banner's Retry, as in the Solid DOM. Nothing of the grid
                // lies under them (the tile area keeps clear of the right 34 px).
                // Both run the viewport's whole height, beside the floating header,
                // which lies inside the tiles' columns.
                let mut body: Vec<AnyElement> = Vec::new();
                body.extend(self.scrollbar(&i18n, theme, window, cx));
                body.extend(self.timeline_rail(&i18n, theme, window, cx));
                body.extend(self.grid_body(load_failed, &i18n, theme, cx));
                body
            }
        };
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
        // The strip above the floating header, across the tiles' columns, moves the
        // window, as the header does. It lies over the rows under the covered band, so it
        // keeps the press as the island does; the wheel still scrolls the grid.
        let drag_strip = drag_surface(
            div()
                .absolute()
                .top_0()
                // Across the tiles' columns, beside the island too: the margins hold the
                // position bar and the timeline, which start 4 px below the top.
                .left(px(area::PADDING_LEFT))
                .right(px(area::PADDING_RIGHT))
                .h(px(island::TOP))
                .block_mouse_except_scroll(),
            &self.drag,
        );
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
            .child(
                div()
                    .id("workspace-viewport")
                    .debug_selector(|| VIEWPORT_SELECTOR.to_owned())
                    .track_focus(&self.grid_focus)
                    // The header is drawn after the viewport, to lie above the grid;
                    // the group keeps the viewport's stops (bar, rail, Retry) after
                    // the header's in the Tab order.
                    .tab_group()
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
                    // The dock, centred above the viewport's bottom edge. The strip
                    // around it takes no input: only the dock itself covers the grid.
                    .children(self.dock.clone().map(|dock| {
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(media_tagger_client::bulk::layout::dock::MARGIN))
                            .flex()
                            .justify_center()
                            .child(dock)
                    })),
            )
            .child(drag_strip)
            .child(header)
    }
}
