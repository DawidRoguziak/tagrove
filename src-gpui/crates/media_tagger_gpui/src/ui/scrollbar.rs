//! The overlay scrollbar of every scroller besides the gallery: what WebKitGTK draws
//! over an `overflow: auto` element of the Solid interface. GPUI ships no scrollbar
//! (ADR 0049); the gallery has its own position bar (`views/gallery/position.rs`,
//! ADR 0042).
//!
//! A view keeps one [`OverlayScrollbar`] beside the scroll state of a scroller and adds
//! [`OverlayScrollbar::element`] as the scroller's **last child** (or, for a `list`,
//! right after it in the same parent). The element takes no layout space: it reads where
//! the scroller was laid out from the scroll state and paints over its right edge.
//!
//! When the bar shows, where its thumb lies and what a press or a drag scrolls to are
//! decided by `media_tagger_client::controls::scrollbar`; this file draws the result
//! and turns pointer events into its inputs:
//!
//! - a scroll of the content (seen as a changed offset when the frame is drawn) and a
//!   pointer move over the scroller show the bar; of two scrollers under the pointer
//!   the inner one shows its bar;
//! - the strip at the right edge belongs to the bar while the content scrolls: a
//!   press there never reaches what lies under it and never moves the focus, a press
//!   on the thumb drags it, a press beside it jumps there and drags on; the wheel
//!   still scrolls the content;
//! - the bar is no tab stop, has no focus handle and no key.
//!
//! While the bar is at rest one timer waits for the fade; while it appears or fades
//! it asks for the next frame; hidden, it does neither. The timer belongs to the
//! [`OverlayScrollbar`] and is dropped with it, and also when a frame is drawn without
//! the element (the element's state in the window is dropped then).
//!
//! The drag is followed by window-wide listeners registered in every paint, as the
//! gallery's bar does and for the same reason.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use gpui::{
    point, px, quad, size, App, BorderStyle, Bounds, DispatchPhase, Element, ElementId, EntityId,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, ListState,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Position,
    ScrollHandle, Style, Task, Window,
};
use media_tagger_client::controls::{
    overlay_bar_layout, overlay_scrollbar_visuals,
    scrollbar::{ScrollbarDrag, OVERLAY_BORDER, OVERLAY_THUMB_RADIUS, OVERLAY_TRACK_RADIUS},
    BarRect, OverlayBarLayout, OverlayScrollbar as BarModel, OverlayWake,
};

use super::theme::{self, color};

/// The scroll state a bar reads and moves: a `ScrollHandle` of a `div` or the
/// `ListState` of a `list`. Offsets are pixels from the top of the content, 0 at rest.
pub trait ScrollSource: Clone + 'static {
    /// Where the scroller was laid out in the frame being drawn.
    fn viewport(&self) -> Bounds<Pixels>;
    /// How far the content can be scrolled; 0 when it fits.
    fn max_offset(&self) -> f32;
    fn offset(&self) -> f32;
    fn scroll_to(&self, offset: f32);
    /// The thumb was grabbed.
    fn drag_started(&self) {}
    fn drag_ended(&self) {}
}

impl ScrollSource for ScrollHandle {
    fn viewport(&self) -> Bounds<Pixels> {
        self.bounds()
    }

    fn max_offset(&self) -> f32 {
        f32::from(ScrollHandle::max_offset(self).y)
    }

    fn offset(&self) -> f32 {
        -f32::from(ScrollHandle::offset(self).y)
    }

    fn scroll_to(&self, offset: f32) {
        let x = ScrollHandle::offset(self).x;
        self.set_offset(point(x, px(-offset)));
    }
}

/// A `list` knows the height of the rows it has measured and estimates the others, so
/// the thumb of a long list is as exact as that estimate.
impl ScrollSource for ListState {
    fn viewport(&self) -> Bounds<Pixels> {
        self.viewport_bounds()
    }

    fn max_offset(&self) -> f32 {
        f32::from(self.max_offset_for_scrollbar().y)
    }

    fn offset(&self) -> f32 {
        -f32::from(self.scroll_px_offset_for_scrollbar().y)
    }

    fn scroll_to(&self, offset: f32) {
        // The end of an estimated height is not the end of the list once the last
        // rows are measured; the end is asked for by name.
        if offset > 0.0 && offset >= ScrollSource::max_offset(self) - 0.5 {
            self.scroll_to_end();
        } else {
            self.set_offset_from_scrollbar(point(px(0.), px(-offset)));
        }
    }

    // The list keeps the height it reports while the thumb is held, so the thumb
    // does not slip away from the pointer as rows are measured.
    fn drag_started(&self) {
        self.scrollbar_drag_started();
    }

    fn drag_ended(&self) {
        self.scrollbar_drag_ended();
    }
}

/// What the last drawn frame showed of a bar, in window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarFrame {
    /// The scroller.
    pub viewport: Bounds<Pixels>,
    /// The strip that belongs to the bar.
    pub zone: Bounds<Pixels>,
    /// The track; its outline is drawn only while the bar is `wide`.
    pub track: Bounds<Pixels>,
    /// The thumb with its border.
    pub thumb: Bounds<Pixels>,
    /// 0 while nothing is drawn.
    pub opacity: f32,
    /// The pointer is in the strip, or the thumb is held.
    pub wide: bool,
}

#[derive(Default)]
struct State {
    bar: BarModel,
    /// The start of the clock the model is asked with.
    origin: Option<Instant>,
    /// The offset the last frame was drawn at; `None` before the first.
    seen_offset: Option<f32>,
    drag: Option<ScrollbarDrag>,
    in_zone: bool,
    on_thumb: bool,
    /// Waits for the end of the bar's rest.
    timer: Option<Task<()>>,
    timer_live: bool,
    /// Counts the times the element came into a window, see [`Presence`].
    generation: u64,
    /// Puts the scroller back to its top once it is not drawn any more
    /// ([`ScrollbarElement::forget_position`]).
    forget: Option<Rc<dyn Fn()>>,
    frame: Option<BarFrame>,
}

impl State {
    fn now(&self, at: Instant) -> Duration {
        self.origin
            .map(|origin| at.saturating_duration_since(origin))
            .unwrap_or_default()
    }

    /// The scroller is not drawn any more.
    fn gone(&mut self) {
        self.bar.reset();
        self.seen_offset = None;
        self.drag = None;
        self.in_zone = false;
        self.on_thumb = false;
        self.timer = None;
        self.timer_live = false;
        self.frame = None;
        if let Some(forget) = &self.forget {
            forget();
        }
    }
}

/// The overlay scrollbar of one scroller: kept by the view that owns the scroller, next
/// to its scroll state.
#[derive(Clone, Default)]
pub struct OverlayScrollbar(Rc<RefCell<State>>);

impl OverlayScrollbar {
    pub fn new() -> Self {
        Self::default()
    }

    /// The element that draws the bar of the scroller behind `source`. It goes into the
    /// scroller as its last child, or after a `list` into the list's parent.
    pub fn element<S: ScrollSource>(&self, source: &S) -> ScrollbarElement<S> {
        ScrollbarElement {
            state: self.clone(),
            source: source.clone(),
            forget_position: false,
        }
    }

    /// Takes the bar back to rest: nothing is shown, and where the next frame finds the
    /// scroller is where it starts, not a scroll. For a scroll that is part of a start
    /// state (a comparison scenario's navigation click), which a capture must not show
    /// a bar for.
    pub fn rest(&self) {
        let mut state = self.0.borrow_mut();
        state.bar.reset();
        state.seen_offset = None;
        state.timer = None;
        state.timer_live = false;
    }

    /// What the last drawn frame showed; `None` when the content fits or the scroller
    /// was not drawn.
    pub fn frame(&self) -> Option<BarFrame> {
        self.0.borrow().frame
    }

    /// Whether anything of the bar was drawn in the last frame.
    pub fn is_visible(&self) -> bool {
        self.frame().is_some_and(|frame| frame.opacity > 0.0)
    }

    /// Whether the thumb is held.
    pub fn is_dragging(&self) -> bool {
        self.0.borrow().drag.is_some()
    }

    /// Whether a timer waits for the end of the bar's rest.
    pub fn has_timer(&self) -> bool {
        self.0.borrow().timer_live
    }

    fn id(&self) -> ElementId {
        ElementId::NamedInteger("overlay-scrollbar".into(), self.key() as u64)
    }

    fn key(&self) -> usize {
        Rc::as_ptr(&self.0) as usize
    }
}

/// Lives in the window as the element's state, so it is dropped by the first frame
/// drawn without the element: the bar's timer goes with the scroller, and a scroller
/// that comes back starts hidden.
struct Presence {
    state: Weak<RefCell<State>>,
    generation: u64,
}

impl Drop for Presence {
    fn drop(&mut self) {
        let Some(state) = self.state.upgrade() else {
            return;
        };
        let Ok(mut state) = state.try_borrow_mut() else {
            return;
        };
        // Drawn again under another parent in the same frame: that element owns it now.
        if state.generation == self.generation {
            state.gone();
        }
    }
}

thread_local! {
    /// The scroller a pointer move belongs to: of those under the pointer the smallest,
    /// which is the innermost. Every bar proposes itself while the move is captured and
    /// reads the result while it bubbles.
    static POINTER_OWNER: Cell<Option<PointerOwner>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct PointerOwner {
    position: Point<Pixels>,
    area: f32,
    key: usize,
}

fn propose_owner(position: Point<Pixels>, area: f32, key: usize) {
    POINTER_OWNER.with(|owner| {
        let better = owner
            .get()
            .is_none_or(|current| current.position != position || area < current.area);
        if better {
            owner.set(Some(PointerOwner {
                position,
                area,
                key,
            }));
        }
    });
}

/// Whether the move at `position` belongs to the bar `key`; the claim is used up.
fn take_ownership(position: Point<Pixels>, key: usize) -> bool {
    POINTER_OWNER.with(|owner| {
        let owns = owner
            .get()
            .is_some_and(|current| current.position == position && current.key == key);
        if owns {
            owner.set(None);
        }
        owns
    })
}

fn bounds_of(rect: BarRect, origin: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        point(origin.x + px(rect.x), origin.y + px(rect.y)),
        size(px(rect.width), px(rect.height)),
    )
}

/// A scroller's scroll state with its bar, for a scroller that is not always drawn (an
/// open list, a dialog's panel, an unfolded text): it starts at its top whenever it
/// comes back, as an element of the Solid interface that was removed and added again,
/// and as a GPUI `div` that keeps its scroll position itself.
#[derive(Clone, Default)]
pub struct ScrollArea {
    /// For the scroller's `track_scroll`.
    pub handle: ScrollHandle,
    pub bar: OverlayScrollbar,
}

impl ScrollArea {
    pub fn new() -> Self {
        Self::default()
    }

    /// The bar, to be the scroller's last child.
    pub fn bar_element(&self) -> ScrollbarElement<ScrollHandle> {
        self.bar.element(&self.handle).forget_position()
    }
}

/// See [`OverlayScrollbar::element`].
pub struct ScrollbarElement<S> {
    state: OverlayScrollbar,
    source: S,
    forget_position: bool,
}

impl<S: ScrollSource> ScrollbarElement<S> {
    /// The scroller goes back to its top when a frame is drawn without it.
    pub fn forget_position(mut self) -> Self {
        self.forget_position = true;
        self
    }
}

/// What prepaint found for the frame.
pub struct BarPrepaint {
    layout: OverlayBarLayout,
    viewport: Bounds<Pixels>,
    /// The whole scroller, for pointer moves.
    area: Hitbox,
    /// The bar's strip.
    zone: Hitbox,
    now: Duration,
    thumb: Hsla,
    thumb_active: Hsla,
    border: Hsla,
}

impl<S: ScrollSource> Element for ScrollbarElement<S> {
    type RequestLayoutState = ();
    type PrepaintState = Option<BarPrepaint>;

    fn id(&self) -> Option<ElementId> {
        Some(self.state.id())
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
        // Out of the flow and without a size: nothing in the scroller moves for it. It
        // has no inset either, so it lies where the content starts: GPUI measures a
        // scroller's content from its children's boxes, and a box at the scroller's
        // own corner would add the padding to what can be scrolled.
        let style = Style {
            position: Position::Absolute,
            size: size(px(0.).into(), px(0.).into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if let Some(id) = id {
            let state = &self.state.0;
            window.with_element_state::<Presence, _>(id, |presence, _| {
                let presence = presence.unwrap_or_else(|| {
                    let mut state_mut = state.borrow_mut();
                    state_mut.generation += 1;
                    Presence {
                        state: Rc::downgrade(state),
                        generation: state_mut.generation,
                    }
                });
                ((), presence)
            });
        }

        let viewport = self.source.viewport();
        let offset = self.source.offset();
        let max_offset = self.source.max_offset();
        let at = cx.background_executor().now();
        let mut state = self.state.0.borrow_mut();
        if self.forget_position && state.forget.is_none() {
            let source = self.source.clone();
            state.forget = Some(Rc::new(move || source.scroll_to(0.0)));
        }
        state.origin.get_or_insert(at);
        let now = state.now(at);
        let wide = state.in_zone || state.drag.is_some();
        let layout = overlay_bar_layout(
            f32::from(viewport.size.width),
            f32::from(viewport.size.height),
            offset,
            max_offset,
            wide,
        );
        state.bar.set_scrollable(layout.is_some());
        let scrolled = state
            .seen_offset
            .is_some_and(|seen| (seen - offset).abs() > 0.01);
        state.seen_offset = Some(offset);
        let Some(layout) = layout else {
            if state.drag.take().is_some() {
                self.source.drag_ended();
            }
            state.in_zone = false;
            state.on_thumb = false;
            state.frame = None;
            return None;
        };
        if scrolled {
            state.bar.activity(now);
        }
        drop(state);

        let visuals = overlay_scrollbar_visuals(theme::active(cx));
        let area = window.insert_hitbox(viewport, HitboxBehavior::Normal);
        let zone = window.insert_hitbox(
            bounds_of(layout.zone, viewport.origin),
            HitboxBehavior::BlockMouseExceptScroll,
        );
        Some(BarPrepaint {
            layout,
            viewport,
            area,
            zone,
            now,
            thumb: color(visuals.thumb),
            thumb_active: color(visuals.thumb_active),
            border: color(visuals.border),
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(frame) = prepaint.take() else {
            return;
        };
        let view = window.current_view();
        let origin = frame.viewport.origin;
        let track = bounds_of(frame.layout.track, origin);
        let thumb = bounds_of(frame.layout.thumb, origin);

        let reduced = super::motion::effective_reduce_motion(cx);
        let (opacity, wide, active, wake) = {
            let mut state = self.state.0.borrow_mut();
            state.bar.set_reduced_motion(reduced);
            let opacity = state.bar.opacity(frame.now);
            let wide = state.in_zone || state.drag.is_some();
            state.frame = Some(BarFrame {
                viewport: frame.viewport,
                zone: frame.zone.bounds,
                track,
                thumb,
                opacity,
                wide,
            });
            let active = state.on_thumb || state.drag.is_some();
            (opacity, wide, active, state.bar.deadline(frame.now))
        };

        if opacity > 0.0 {
            let fill = if active {
                frame.thumb_active
            } else {
                frame.thumb
            };
            if OVERLAY_BORDER > 0.0 {
                let border = frame.border.opacity(opacity);
                if wide {
                    window.paint_quad(quad(
                        track,
                        px(OVERLAY_TRACK_RADIUS),
                        gpui::transparent_black(),
                        px(OVERLAY_BORDER),
                        border,
                        BorderStyle::Solid,
                    ));
                }
                window.paint_quad(quad(
                    thumb,
                    px(OVERLAY_THUMB_RADIUS),
                    fill.opacity(opacity),
                    px(OVERLAY_BORDER),
                    border,
                    BorderStyle::Solid,
                ));
            } else {
                window.paint_quad(quad(
                    thumb,
                    px(OVERLAY_THUMB_RADIUS),
                    fill.opacity(opacity),
                    px(0.),
                    gpui::transparent_black(),
                    BorderStyle::Solid,
                ));
            }
        }

        match wake {
            Some(OverlayWake::NextFrame) => window.request_animation_frame(),
            Some(OverlayWake::At(_)) => self.ensure_timer(view, window, cx),
            None => {}
        }
        self.listen(&frame, view, window);
    }
}

impl<S: ScrollSource> ScrollbarElement<S> {
    /// One task waits for the end of the rest, however often the rest is postponed:
    /// it asks the model again when it wakes.
    fn ensure_timer(&self, view: EntityId, window: &mut Window, cx: &mut App) {
        let mut state = self.state.0.borrow_mut();
        if state.timer_live {
            return;
        }
        let weak = Rc::downgrade(&self.state.0);
        state.timer_live = true;
        state.timer = Some(window.spawn(cx, async move |cx| {
            loop {
                let wait = {
                    let Some(state) = weak.upgrade() else {
                        return;
                    };
                    let state = state.borrow();
                    let now = state.now(cx.background_executor().now());
                    match state.bar.deadline(now) {
                        Some(OverlayWake::At(at)) if at > now => Some(at - now),
                        _ => None,
                    }
                };
                let Some(wait) = wait else {
                    break;
                };
                cx.background_executor().timer(wait).await;
            }
            if let Some(state) = weak.upgrade() {
                state.borrow_mut().timer_live = false;
            }
            cx.update(|_, cx| cx.notify(view)).ok();
        }));
    }

    fn listen(&self, frame: &BarPrepaint, view: EntityId, window: &mut Window) {
        let key = self.state.key();
        let metrics = frame.layout.metrics;
        let track_top = frame.viewport.origin.y + px(frame.layout.track_top());
        let thumb = bounds_of(frame.layout.thumb, frame.viewport.origin);
        let area_size =
            f32::from(frame.viewport.size.width) * f32::from(frame.viewport.size.height);

        let area = frame.area.clone();
        let zone = frame.zone.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
            if phase == DispatchPhase::Capture
                && (area.is_hovered(window) || zone.is_hovered(window))
            {
                propose_owner(event.position, area_size, key);
            }
        });

        let state = self.state.0.clone();
        let source = self.source.clone();
        let zone = frame.zone.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let mut state = state.borrow_mut();
            let now = state.now(cx.background_executor().now());
            if let Some(drag) = state.drag {
                if event.dragging() {
                    let y = f64::from(f32::from(event.position.y));
                    source.scroll_to(drag.offset_at(&metrics, y) as f32);
                    state.bar.activity(now);
                } else {
                    // The release went to nobody (outside the window).
                    state.drag = None;
                    state.bar.drag_ended(now);
                    source.drag_ended();
                }
                cx.notify(view);
                return;
            }
            let in_zone = zone.is_hovered(window);
            let on_thumb = in_zone && thumb.contains(&event.position);
            let mut redraw = in_zone != state.in_zone || on_thumb != state.on_thumb;
            state.in_zone = in_zone;
            state.on_thumb = on_thumb;
            if take_ownership(event.position, key) {
                redraw |= state.bar.activity(now);
            }
            if redraw {
                cx.notify(view);
            }
        });

        let state = self.state.0.clone();
        let source = self.source.clone();
        let zone = frame.zone.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !zone.is_hovered(window) {
                return;
            }
            // The strip is the bar's: nothing under it is pressed and the focus stays
            // where it is, as with a native scrollbar, and so does its ring.
            window.prevent_default();
            cx.stop_propagation();
            super::focus_visible::press_kept_focus(window, cx);
            if event.button != MouseButton::Left {
                return;
            }
            let mut state = state.borrow_mut();
            let now = state.now(cx.background_executor().now());
            let y = f64::from(f32::from(event.position.y));
            let (target, start_fraction) = metrics.press(y - f64::from(f32::from(track_top)));
            state.drag = Some(ScrollbarDrag {
                start_y: y,
                start_fraction,
            });
            state.in_zone = true;
            state.bar.drag_started(now);
            source.drag_started();
            if let Some(offset) = target {
                source.scroll_to(offset as f32);
            }
            cx.notify(view);
        });

        let state = self.state.0.clone();
        let source = self.source.clone();
        let zone = frame.zone.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            let mut state = state.borrow_mut();
            if state.drag.take().is_none() {
                return;
            }
            let now = state.now(cx.background_executor().now());
            state.bar.drag_ended(now);
            source.drag_ended();
            state.in_zone = zone.is_hovered(window);
            state.on_thumb = state.in_zone && thumb.contains(&event.position);
            cx.notify(view);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Every scroller of the views has its bar: a view that gains a scroller fails
    /// here until it attaches one, or until it is listed as a scroller the Solid
    /// interface shows without a scrollbar.
    #[test]
    fn every_scroller_of_the_views_has_an_overlay_scrollbar() {
        fn walk(dir: &Path, found: &mut Vec<(String, usize, usize)>) {
            for entry in std::fs::read_dir(dir).expect("a source directory") {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    walk(&path, found);
                    continue;
                }
                let source = std::fs::read_to_string(&path).expect("a source");
                let count = |needle: &str| source.matches(needle).count();
                let scrollers = count(".overflow_y_scroll()")
                    + count(".overflow_x_scroll()")
                    + count(".overflow_scroll()")
                    + count("ListState::new(");
                let bars = count("scroll_bar.element(")
                    + count("list_bar.element(")
                    + count(".bar_element()");
                if scrollers + bars > 0 {
                    let name = path.file_name().expect("a file name");
                    found.push((name.to_string_lossy().into_owned(), scrollers, bars));
                }
            }
        }
        let views = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/views");
        let mut found = Vec::new();
        walk(&views, &mut found);
        found.sort();
        let expected: Vec<(String, usize, usize)> = [
            // The order board (`GroupOrderBoard.tsx`).
            ("board.rs", 1, 1),
            // The expanded dock (`.bulk-dock--expanded`) and the category list of its tag
            // field (tags v2, more than four categories).
            ("bulk_dock.rs", 2, 2),
            // The resolver's list (`DuplicateResolverDialog.tsx`).
            ("duplicates.rs", 1, 1),
            // The visual control catalogue (`--scenario kit`).
            ("kit.rs", 1, 1),
            // A suggestion list (`SearchSuggestionsList.tsx`).
            ("search.rs", 1, 1),
            // The Split-Pane navigation rail, the canvas body, and unfolded legal texts (`About`).
            ("settings.rs", 3, 3),
            // The panel's scrollable workspace (`sidebar.rs`; delete confirmation moved
            // to the anchored popover in `stage.rs`, ADR 0086).
            ("sidebar.rs", 1, 1),
            // The frame of tags (`TagEditor.tsx`), or the chips' own row of the
            // lightbox's editor, whose field stands under it.
            ("tag_editor.rs", 2, 2),
            // The list of tags (`TagListModal.tsx`).
            ("tag_list.rs", 1, 1),
            // The tags page (tags v2, ADR 0080): the list of every tag, the body of the
            // edit modal, and the tag editor category strip when >8 categories exist.
            ("tags.rs", 3, 3),
        ]
        .into_iter()
        .map(|(name, scrollers, bars)| (name.to_owned(), scrollers, bars))
        .collect();
        assert_eq!(found, expected);
    }
}
