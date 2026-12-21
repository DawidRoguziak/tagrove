//! Precision Studio universal tooltip overlay (`TooltipHost`, Design v3.1, D6).
//!
//! One zero-hitbox [`TooltipHost`] is mounted at the top of [`super::layers::root`] on
//! [`super::layers::priority::TOOLTIP`]. It never captures focus or pointer events and
//! anchors each tooltip to its trigger's live `Bounds<Pixels>` via
//! [`media_tagger_client::controls::place_tooltip`] (`gap = 6px`, viewport safety
//! `margin = 8px`, auto-flip to opposite side).
//!
//! Four safety guards are preserved:
//! - **`TitleKeeper`:** keeps each trigger's live [`TooltipContent`], placement, focus
//!   handle, and measured `Bounds<Pixels>` in element state so dynamic text (slider drag
//!   readouts, async toggle replies, language changes) updates in place on the very same
//!   frame.
//! - **`TooltipPresses`:** any mouse press cancels waiting and open tooltips (`0ms`) and
//!   suppresses tooltips while a button is held, except explicit Tier 3 `live_drag`
//!   opt-in controls (such as active sliders).
//! - **`cx.intercept_keystrokes`:** any keystroke (including a lone modifier release)
//!   dismisses active/waiting tooltips immediately (`0ms`).
//! - **`owns_pointer(true)` & innermost-first claim:** nested controls with tooltips
//!   (such as Clear inside Search) show their own tooltip cleanly without parent bleed.
//!
//! Timing is driven by the pure [`TooltipWarmup`] state machine (`450ms` cold -> `100ms`
//! warm handoff -> `600ms` cooldown, `200ms` keyboard `:focus-visible`). Enter/exit fades
//! (`90ms` ease-out + `3px` directional slide, `0px`/`70ms` on warm swap, `70ms` ease-in
//! normal leave) scale the panel's outer drop shadows with its opacity
//! ([`theme::fading_shadows`]), collapse to `0ms` under [`motion::effective_reduce_motion`], and
//! never call `hooks::busy_for` (using ADR 0053 hooks exclusively).

use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    deferred, div, point, prelude::*, px, size, AnyElement, App, AvailableSpace, Bounds,
    DispatchPhase, Edges, Element, ElementId, EntityId, FocusHandle, Global, GlobalElementId,
    InspectorElementId, LayoutId, Length, MouseDownEvent, MouseExitEvent, MouseMoveEvent, Pixels,
    Position, ScrollEvent, SharedString, StatefulInteractiveElement, Style, Styled, Task,
    TextStyle, Window, WindowId,
};
use media_tagger_client::{
    controls::{
        place_tooltip, tooltip_visuals, PlacedTooltip, TooltipContent, TooltipMark,
        TooltipPlacement, TooltipPresses, TooltipRect, TooltipSize, TooltipWarmup,
        TooltipWarmupState, TOOLTIP_COLD_DELAY, TOOLTIP_ENTER_DURATION, TOOLTIP_EXIT_DURATION,
        TOOLTIP_SLIDE_DISTANCE,
    },
    theme::{Theme, MOTION},
};

use super::{
    focus_visible, fonts, layers, motion,
    theme::{self, color, fading_shadows, weight},
    window_frame,
};
use crate::control::hooks;

/// Debug selector of an active tooltip overlay container.
pub const TOOLTIP_SELECTOR: &str = "tooltip";

/// Debug selector of a Tier 2 behavior hint row inside a tooltip.
pub const TOOLTIP_HINT_SELECTOR: &str = "tooltip-hint";

/// Debug selector of a shortcut keycap badge inside a tooltip.
pub const TOOLTIP_SHORTCUT_SELECTOR: &str = "tooltip-shortcut";

/// Debug selector of a tooltip fading out during normal pointer leave (`70ms`).
pub const TOOLTIP_CLOSING_SELECTOR: &str = "tooltip-closing";

/// Debug selector of the panel of a shown tooltip with this primary label.
pub fn tooltip_selector(text: &str) -> String {
    format!("tooltip:{text}")
}

/// Configuration options for attaching a tooltip to a control.
#[derive(Debug, Clone, Default)]
pub struct TooltipOptions {
    /// Preferred side of the trigger element (`Bottom` by default).
    pub placement: TooltipPlacement,
    /// Optional focus handle for keyboard `:focus-visible` (`200ms`) reveal.
    pub focus_handle: Option<FocusHandle>,
    /// Explicit Tier 3 opt-in (e.g. active slider drag): shows immediately (`0ms`) and
    /// bypasses `TooltipPresses` suppression while `true`.
    pub live_drag: bool,
}

impl TooltipOptions {
    pub fn new(placement: TooltipPlacement) -> Self {
        Self {
            placement,
            focus_handle: None,
            live_drag: false,
        }
    }

    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.focus_handle = Some(handle);
        self
    }

    pub fn live_drag(mut self, live: bool) -> Self {
        self.live_drag = live;
        self
    }
}

/// Border widths captured from the trigger element so the absolute `TitleKeeper` child's
/// padding-box bounds expand back to the trigger's exact border box.
#[derive(Debug, Clone, Copy, Default)]
struct BorderOutset {
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
}

impl BorderOutset {
    fn from_style(style: &gpui::StyleRefinement, rem_size: Pixels) -> Self {
        let resolve = |value: Option<gpui::AbsoluteLength>| -> f32 {
            value
                .map(|length| f32::from(length.to_pixels(rem_size)))
                .unwrap_or(0.0)
        };
        Self {
            top: resolve(style.border_widths.top),
            right: resolve(style.border_widths.right),
            bottom: resolve(style.border_widths.bottom),
            left: resolve(style.border_widths.left),
        }
    }

    fn expand(self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::new(
            point(
                bounds.origin.x - px(self.left),
                bounds.origin.y - px(self.top),
            ),
            size(
                bounds.size.width + px(self.left + self.right),
                bounds.size.height + px(self.top + self.bottom),
            ),
        )
    }
}

/// Live per-element tooltip cell stored in GPUI's element state under the element's full
/// path of IDs. Drops automatically on the first frame the element is not drawn.
#[derive(Clone, Default)]
struct KeptTooltip(Rc<RefCell<TooltipContent>>);

/// Handle shared between a frame's trigger listeners and its `TitleKeeper` child.
/// Only `kept` (`Rc<OnceCell<KeptTooltip>>`) is cloned into the mouse-move listener so
/// `TooltipContent` strings are moved into element state without deep cloning.
#[cfg_attr(test, derive(Clone))]
struct TooltipCellHandle {
    drawn: Option<TooltipContent>,
    kept: Rc<OnceCell<KeptTooltip>>,
}

fn target_id_of(kept: &OnceCell<KeptTooltip>) -> Option<u64> {
    kept.get().map(|kept| Rc::as_ptr(&kept.0).addr() as u64)
}

impl TooltipCellHandle {
    fn new(drawn: TooltipContent) -> Self {
        Self {
            drawn: Some(drawn),
            kept: Rc::default(),
        }
    }

    #[cfg(test)]
    fn current(&self) -> TooltipContent {
        match self.kept.get() {
            Some(kept) => kept.0.borrow().clone(),
            None => self.drawn.clone().unwrap_or_default(),
        }
    }

    #[cfg(test)]
    fn target_id(&self) -> Option<u64> {
        target_id_of(&self.kept)
    }
}

/// One tooltipped trigger element drawn in the current frame.
struct DrawnTarget {
    cell: KeptTooltip,
    bounds: Bounds<Pixels>,
    placement: TooltipPlacement,
    live_drag: bool,
    focus_handle: Option<FocusHandle>,
    cached_scope: Option<u64>,
    drawn_frame: u64,
}

impl DrawnTarget {
    fn has_content(&self) -> bool {
        !self.cell.0.borrow().is_empty()
    }

    fn content(&self) -> TooltipContent {
        self.cell.0.borrow().clone()
    }
}

/// Snapshot kept while a tooltip fades out cleanly over `70ms` on normal pointer leave.
struct ClosingTooltip {
    content: TooltipContent,
    bounds: Bounds<Pixels>,
    placement: TooltipPlacement,
    started_at: Duration,
}

/// Per-window tooltip state driven by [`TooltipWarmup`].
/// Claim recorded during the bubble phase of a `MouseMoveEvent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MoveClaim {
    /// A tooltipped element claimed the pointer move.
    Target(u64),
    /// An element explicitly suppressed tooltips from underlying/ancestor elements.
    Suppressed,
}

struct WindowTooltips {
    frame_id: u64,
    warmup: TooltipWarmup,
    targets: HashMap<u64, DrawnTarget>,
    /// Target whose tooltip was armed/opened by the active pointer hover.
    hovered_target: Option<u64>,
    /// Mark taken from `TooltipPresses` when the current hover wait/open began.
    hover_mark: TooltipMark,
    /// Innermost element claim during the current `MouseMoveEvent` bubble.
    move_claim: Option<MoveClaim>,
    /// Whether any pointer button was held during the current `MouseMoveEvent`.
    move_held: bool,
    /// When a pointer button was held over a target, tracks `(target, since)` so a drag
    /// released before `450ms` finishes the remaining wait while one held past `450ms`
    /// latches suppressed until leave.
    held_since: Option<(u64, Duration)>,
    /// Target suppressed until the pointer leaves it (press while waiting, keystroke,
    /// wheel turn, or held past delay).
    latched_until_leave: Option<u64>,
    /// Last element that held keyboard `:focus-visible`.
    last_focus_target: Option<u64>,
    /// Whether the currently open tooltip was opened via keyboard `:focus-visible`.
    focus_owned: bool,
    /// Currently active Tier 3 `live_drag` target, if any.
    live_target: Option<u64>,
    /// First Tier 3 `live_drag` target with non-empty content observed in this frame's prepaint.
    frame_live_target: Option<u64>,
    /// First keyboard-focused target with non-empty content observed in this frame's prepaint.
    frame_focused_target: Option<u64>,
    /// Normal leave `70ms` exit fade snapshot.
    closing: Option<ClosingTooltip>,
    /// Generation counter for active async delay/fade timers.
    timer_generation: u64,
    delay_timer: Option<Task<()>>,
    enter_timer: Option<Task<()>>,
    exit_timer: Option<Task<()>>,
    /// Cached last rendered opacity for tests/inspection.
    last_opacity: f32,
    /// Active `.cached()` view scope while its children prepaint.
    active_cached_scope: Option<u64>,
    /// Root view hosting `TooltipFrameStart` / `TooltipHostElement` for this window.
    root_view: Option<EntityId>,
}

impl Default for WindowTooltips {
    fn default() -> Self {
        Self {
            frame_id: 0,
            warmup: TooltipWarmup::new(),
            targets: HashMap::new(),
            hovered_target: None,
            hover_mark: TooltipPresses::default().mark(),
            move_claim: None,
            move_held: false,
            held_since: None,
            latched_until_leave: None,
            last_focus_target: None,
            focus_owned: false,
            live_target: None,
            frame_live_target: None,
            frame_focused_target: None,
            closing: None,
            timer_generation: 0,
            delay_timer: None,
            enter_timer: None,
            exit_timer: None,
            last_opacity: 0.0,
            active_cached_scope: None,
            root_view: None,
        }
    }
}

/// Application-wide tooltip registry (global in GPUI `App`).
struct TooltipRegistry {
    origin: Instant,
    presses: TooltipPresses,
    windows: HashMap<WindowId, WindowTooltips>,
}

impl Global for TooltipRegistry {}

impl TooltipRegistry {
    fn new(now: Instant) -> Self {
        Self {
            origin: now,
            presses: TooltipPresses::default(),
            windows: HashMap::new(),
        }
    }

    fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.origin)
    }

    fn window_mut(&mut self, window: &Window) -> &mut WindowTooltips {
        self.windows
            .entry(window.window_handle().window_id())
            .or_default()
    }
}

fn ensure_registry(cx: &mut App) {
    if !cx.has_global::<TooltipRegistry>() {
        let now = cx.background_executor().now();
        cx.set_global(TooltipRegistry::new(now));
    }
}

/// Notifies the window's root view (which hosts `TooltipHostElement`) without setting
/// `window.refreshing = true`, preserving `.cached()` child views (such as the gallery
/// tile grid) across tooltip transitions and `live_drag` interactions.
fn notify_host(window: &mut Window, cx: &mut App) {
    let root_view = cx
        .try_global::<TooltipRegistry>()
        .and_then(|reg| reg.windows.get(&window.window_handle().window_id()))
        .and_then(|state| state.root_view);
    match root_view {
        Some(root_view) => cx.notify(root_view),
        None => window.refresh(),
    }
}

/// Initializes the global tooltip registry and keystroke dismissal interceptor.
/// Part of `ui::init`.
pub fn init(cx: &mut App) {
    if cx.has_global::<TooltipRegistry>() {
        return;
    }
    ensure_registry(cx);
    // Intercept every keystroke (including lone modifier releases) before handlers run.
    cx.intercept_keystrokes(|_, window, cx| {
        handle_keystroke(window, cx);
    })
    .detach();
}

/// Returns the last rendered tooltip opacity for `window` (for deterministic animation tests).
#[cfg(any(test, debug_assertions))]
pub fn debug_last_opacity(window: &Window, cx: &App) -> f32 {
    cx.try_global::<TooltipRegistry>()
        .and_then(|reg| reg.windows.get(&window.window_handle().window_id()))
        .map_or(0.0, |state| state.last_opacity)
}

/// Returns the two root elements mounted once by [`super::layers::root`]:
/// 1. [`TooltipFrameStart`]: bumps the frame counter and registers window-level capture/bubble
///    pointer & wheel listeners.
/// 2. `deferred(TooltipHostElement).with_priority(layers::priority::TOOLTIP)`: renders the
///    zero-hitbox anchored tooltip above every other layer.
pub(crate) fn host_elements() -> (impl IntoElement, impl IntoElement) {
    (
        TooltipFrameStart,
        deferred(TooltipHostElement).with_priority(layers::priority::TOOLTIP),
    )
}

fn handle_keystroke(window: &mut Window, cx: &mut App) {
    if !cx.has_global::<TooltipRegistry>() {
        return;
    }
    let changed = {
        let reg = cx.global_mut::<TooltipRegistry>();
        let state = reg.window_mut(window);
        let had_anything = state.warmup.state() != TooltipWarmupState::Idle
            || state.closing.is_some()
            || state.delay_timer.is_some();
        if state.hovered_target.is_some() {
            state.latched_until_leave = state.hovered_target;
        }
        state.warmup.dismiss_instant();
        state.focus_owned = false;
        state.closing = None;
        state.delay_timer = None;
        state.enter_timer = None;
        state.exit_timer = None;
        state.timer_generation = state.timer_generation.wrapping_add(1);
        had_anything
    };
    hooks::tooltip_cancelled();
    if changed {
        notify_host(window, cx);
    }
}

/// Marks a `.cached()` subtree's tooltip targets as still alive for the current frame
/// when the subtree's prepaint is skipped from cache.
pub fn retain_cached_scope(scope: u64, window: &mut Window, cx: &mut App) {
    ensure_registry(cx);
    let reg = cx.global_mut::<TooltipRegistry>();
    let state = reg.window_mut(window);
    let current_frame = state.frame_id;
    let mut focused = state.frame_focused_target;
    let mut live = state.frame_live_target;
    for (&target_id, target) in &mut state.targets {
        if target.cached_scope == Some(scope) {
            target.drawn_frame = current_frame;
            if target.has_content() {
                if target.live_drag && live.is_none() {
                    live = Some(target_id);
                }
                if focused.is_none()
                    && target
                        .focus_handle
                        .as_ref()
                        .is_some_and(|handle| handle.is_focused(window))
                {
                    focused = Some(target_id);
                }
            }
        }
    }
    state.frame_focused_target = focused;
    state.frame_live_target = live;
}

/// Begins prepainting a `.cached()` subtree: clears any previously retained tooltip
/// targets of `scope` so fresh `TitleKeeper` prepaints replace them cleanly.
pub fn enter_cached_scope(scope: u64, window: &mut Window, cx: &mut App) {
    ensure_registry(cx);
    let reg = cx.global_mut::<TooltipRegistry>();
    let state = reg.window_mut(window);
    state
        .targets
        .retain(|_, target| target.cached_scope != Some(scope));
    state.active_cached_scope = Some(scope);
}

/// Ends prepainting a `.cached()` subtree.
pub fn exit_cached_scope(window: &mut Window, cx: &mut App) {
    ensure_registry(cx);
    let reg = cx.global_mut::<TooltipRegistry>();
    let state = reg.window_mut(window);
    state.active_cached_scope = None;
}

fn handle_mouse_down(window: &mut Window, cx: &mut App) {
    ensure_registry(cx);
    let live_active = {
        let reg = cx.global_mut::<TooltipRegistry>();
        let state = reg.window_mut(window);
        state
            .live_target
            .and_then(|id| state.targets.get(&id))
            .is_some_and(|t| t.live_drag)
    };
    if live_active {
        return;
    }
    hooks::tooltip_cancelled();
    let changed = {
        let reg = cx.global_mut::<TooltipRegistry>();
        reg.presses.press();
        let state = reg.window_mut(window);
        let had_anything = state.warmup.state() != TooltipWarmupState::Idle
            || state.closing.is_some()
            || state.delay_timer.is_some()
            || state.enter_timer.is_some()
            || state.exit_timer.is_some();
        if let Some(waiting) = state.warmup.waiting_target() {
            state.latched_until_leave = Some(waiting);
        } else if state.warmup.visible_target().is_some() {
            // Click while an open tooltip was showing: dismiss immediately, and allow a fresh
            // cold wait once the pointer moves freely again.
            state.latched_until_leave = None;
        }
        state.warmup.dismiss_instant();
        state.focus_owned = false;
        state.closing = None;
        state.delay_timer = None;
        state.enter_timer = None;
        state.exit_timer = None;
        state.held_since = None;
        state.timer_generation = state.timer_generation.wrapping_add(1);
        had_anything
    };
    if changed {
        notify_host(window, cx);
    }
}

fn handle_wheel(window: &mut Window, cx: &mut App) {
    ensure_registry(cx);
    hooks::tooltip_cancelled();
    let changed = {
        let reg = cx.global_mut::<TooltipRegistry>();
        let state = reg.window_mut(window);
        let had_anything = state.warmup.state() != TooltipWarmupState::Idle
            || state.closing.is_some()
            || state.delay_timer.is_some();
        state.latched_until_leave = state.hovered_target;
        state.warmup.dismiss_instant();
        state.focus_owned = false;
        state.closing = None;
        state.delay_timer = None;
        state.enter_timer = None;
        state.exit_timer = None;
        state.timer_generation = state.timer_generation.wrapping_add(1);
        had_anything
    };
    if changed {
        notify_host(window, cx);
    }
}

fn arm_enter_timer(duration: Duration, window: &mut Window, cx: &mut App) {
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(duration).await;
        cx.update(|window, cx| {
            if let Some(reg) = cx.try_global::<TooltipRegistry>() {
                let active = reg
                    .windows
                    .get(&window.window_handle().window_id())
                    .is_some_and(|state| state.warmup.visible_target().is_some());
                if active {
                    cx.global_mut::<TooltipRegistry>()
                        .window_mut(window)
                        .enter_timer = None;
                    notify_host(window, cx);
                }
            }
        })
        .ok();
    });
    cx.global_mut::<TooltipRegistry>()
        .window_mut(window)
        .enter_timer = Some(task);
}

fn arm_delay_timer(delay: Duration, window: &mut Window, cx: &mut App) {
    let generation = {
        let reg = cx.global_mut::<TooltipRegistry>();
        let state = reg.window_mut(window);
        state.timer_generation = state.timer_generation.wrapping_add(1);
        state.timer_generation
    };
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(|window, cx| {
            let mut enter_duration: Option<Duration> = None;
            let should_refresh = {
                if !cx.has_global::<TooltipRegistry>() {
                    return;
                }
                let now = cx.global::<TooltipRegistry>().now(cx);
                let reduce_motion = motion::effective_reduce_motion(cx);
                let reg = cx.global_mut::<TooltipRegistry>();
                let presses = reg.presses;
                let state = reg.window_mut(window);
                if state.timer_generation != generation {
                    return;
                }
                state.delay_timer = None;
                let was_focus = matches!(
                    state.warmup.state(),
                    TooltipWarmupState::WaitingFocus { .. }
                );
                if !was_focus && !presses.allows(state.hover_mark) {
                    state.warmup.dismiss_instant();
                    return;
                }
                if let Some(opened) = state.warmup.tick(now) {
                    state.focus_owned = was_focus;
                    state.closing = None;
                    let still_valid = state
                        .targets
                        .get(&opened)
                        .is_some_and(DrawnTarget::has_content);
                    if !still_valid {
                        state.warmup.dismiss_instant();
                        state.focus_owned = false;
                    } else if !reduce_motion {
                        enter_duration = Some(if state.warmup.is_warm_swap() {
                            TOOLTIP_EXIT_DURATION
                        } else {
                            TOOLTIP_ENTER_DURATION
                        });
                    }
                    true
                } else {
                    false
                }
            };
            if let Some(duration) = enter_duration {
                arm_enter_timer(duration, window, cx);
            }
            if should_refresh {
                notify_host(window, cx);
            }
        })
        .ok();
    });
    cx.global_mut::<TooltipRegistry>()
        .window_mut(window)
        .delay_timer = Some(task);
}

fn arm_exit_timer(window: &mut Window, cx: &mut App) {
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(TOOLTIP_EXIT_DURATION).await;
        cx.update(|window, cx| {
            if !cx.has_global::<TooltipRegistry>() {
                return;
            }
            let now = cx.global::<TooltipRegistry>().now(cx);
            let clear = {
                let reg = cx.global_mut::<TooltipRegistry>();
                let state = reg.window_mut(window);
                if let Some(closing) = &state.closing {
                    if now.saturating_sub(closing.started_at) >= TOOLTIP_EXIT_DURATION {
                        state.closing = None;
                        state.exit_timer = None;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if clear {
                notify_host(window, cx);
            }
        })
        .ok();
    });
    cx.global_mut::<TooltipRegistry>()
        .window_mut(window)
        .exit_timer = Some(task);
}

fn out_of_flow_zero_style() -> Style {
    let zero: Length = px(0.0).into();
    Style {
        position: Position::Absolute,
        size: gpui::Size::new(zero, zero),
        ..Style::default()
    }
}

/// Handles the pointer leaving all tooltipped elements (moving over empty space or exiting
/// the window via `MouseExitEvent`). Preserves active keyboard `:focus-visible` waits/opens
/// and active Tier 3 `live_drag` sessions.
fn handle_pointer_leave_all(window: &mut Window, cx: &mut App) {
    ensure_registry(cx);
    let now = cx.global::<TooltipRegistry>().now(cx);
    let reduce_motion = motion::effective_reduce_motion(cx);
    let mut need_refresh = false;
    let mut start_exit_timer = false;
    {
        let reg = cx.global_mut::<TooltipRegistry>();
        let state = reg.window_mut(window);
        let prev_visible = state.warmup.visible_target();
        let had_wait = state.warmup.waiting_target().is_some();
        let focus_active = state.focus_owned
            || matches!(
                state.warmup.state(),
                TooltipWarmupState::WaitingFocus { .. }
            );
        let live_active = state
            .live_target
            .and_then(|id| state.targets.get(&id))
            .is_some_and(|t| t.live_drag);
        state.hovered_target = None;
        state.latched_until_leave = None;
        state.held_since = None;
        if !focus_active && !live_active {
            state.delay_timer = None;
            state.timer_generation = state.timer_generation.wrapping_add(1);
            let was_open = state.warmup.pointer_leave(now);
            if had_wait {
                hooks::tooltip_cancelled();
            }
            if was_open {
                need_refresh = true;
                if !reduce_motion {
                    if let Some(target) = prev_visible.and_then(|id| state.targets.get(&id)) {
                        let content = target.content();
                        if !content.is_empty() {
                            state.closing = Some(ClosingTooltip {
                                content,
                                bounds: target.bounds,
                                placement: target.placement,
                                started_at: now,
                            });
                            start_exit_timer = true;
                        }
                    }
                } else {
                    state.closing = None;
                }
            }
        }
    }
    if start_exit_timer {
        arm_exit_timer(window, cx);
    }
    if need_refresh {
        notify_host(window, cx);
    }
}

fn handle_pointer_move_resolved(window: &mut Window, cx: &mut App) {
    ensure_registry(cx);
    let now = cx.global::<TooltipRegistry>().now(cx);

    let (claim, held) = {
        let reg = cx.global_mut::<TooltipRegistry>();
        let state = reg.window_mut(window);
        (state.move_claim.take(), state.move_held)
    };

    match claim {
        None | Some(MoveClaim::Suppressed) => handle_pointer_leave_all(window, cx),
        Some(MoveClaim::Target(target_id)) => {
            let mut armed_delay: Option<Duration> = None;
            let mut need_refresh = false;
            {
                let reg = cx.global_mut::<TooltipRegistry>();
                let mark = reg.presses.mark();
                let state = reg.window_mut(window);
                let prev_hovered = state.hovered_target;
                state.hovered_target = Some(target_id);

                // Moving onto a different target clears any latch from a previous target.
                if state.latched_until_leave.is_some()
                    && state.latched_until_leave != Some(target_id)
                {
                    state.latched_until_leave = None;
                }
                if prev_hovered != Some(target_id) {
                    state.held_since = None;
                }

                let is_live = state.targets.get(&target_id).is_some_and(|t| t.live_drag);

                if is_live {
                    if state.warmup.visible_target() != Some(target_id) || state.closing.is_some() {
                        need_refresh = true;
                    }
                    state.warmup.open_live(target_id, now);
                    state.closing = None;
                } else if held {
                    // Pointer button is held: never show a normal hover tooltip. Track when
                    // the held hover on this target began to distinguish brief drags ending
                    // before the delay from drags held past the delay.
                    if state.held_since.is_none() {
                        state.held_since = Some((target_id, now));
                    }
                    #[cfg(any(e2e_profile, test))]
                    hooks::tooltip_may_show(true, TOOLTIP_COLD_DELAY, Some(target_id as usize));
                } else {
                    // Pointer moved freely (no button held).
                    if state.latched_until_leave == Some(target_id) {
                        return;
                    }

                    // Check whether the pointer was previously held on this target.
                    let remaining_from_drag = match state.held_since.take() {
                        Some((held_id, since)) if held_id == target_id => {
                            let elapsed = now.saturating_sub(since);
                            if elapsed >= TOOLTIP_COLD_DELAY {
                                // Held past the full delay -> latch suppressed until leave.
                                state.latched_until_leave = Some(target_id);
                                return;
                            }
                            Some(TOOLTIP_COLD_DELAY.saturating_sub(elapsed))
                        }
                        _ => None,
                    };

                    // Pointer hovering cancels any leftover exit fade or focus-owned state.
                    if state.closing.is_some() {
                        state.closing = None;
                        need_refresh = true;
                    }
                    if state.focus_owned && state.warmup.visible_target() != Some(target_id) {
                        state.focus_owned = false;
                    }

                    let delay = match remaining_from_drag {
                        Some(remaining) => state
                            .warmup
                            .pointer_enter_with_delay(target_id, now, remaining),
                        None => state.warmup.pointer_enter(target_id, now),
                    };

                    if let Some(delay) = delay {
                        state.hover_mark = mark;
                        #[cfg(any(e2e_profile, test))]
                        hooks::tooltip_may_show(false, delay, Some(target_id as usize));
                        armed_delay = Some(delay);
                    } else {
                        // Already open or waiting on this target. Notify E2E hook (no-op if
                        // already drawn for this exact element).
                        #[cfg(any(e2e_profile, test))]
                        if state.warmup.visible_target() == Some(target_id) {
                            hooks::tooltip_may_show(
                                false,
                                TOOLTIP_COLD_DELAY,
                                Some(target_id as usize),
                            );
                        }
                    }
                }
            }
            if let Some(delay) = armed_delay {
                arm_delay_timer(delay, window, cx);
            }
            if need_refresh {
                notify_host(window, cx);
            }
        }
    }
}

/// First child of `layers::root`: marks the start of each frame and registers window-level
/// capture/bubble pointer and scroll-wheel listeners.
struct TooltipFrameStart;

impl Element for TooltipFrameStart {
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
        ensure_registry(cx);
        let root_view = window.current_view();
        let state = cx.global_mut::<TooltipRegistry>().window_mut(window);
        state.root_view = Some(root_view);
        state.frame_id = state.frame_id.wrapping_add(1);
        state.frame_live_target = None;
        state.frame_focused_target = None;
        (window.request_layout(out_of_flow_zero_style(), [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        window.on_mouse_event(|_: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                handle_mouse_down(window, cx);
            }
        });
        window.on_mouse_event(|_: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                handle_wheel(window, cx);
            }
        });
        window.on_mouse_event(|_: &MouseExitEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                handle_pointer_leave_all(window, cx);
            }
        });
        window.on_mouse_event(|event: &MouseMoveEvent, phase, window, cx| {
            ensure_registry(cx);
            match phase {
                DispatchPhase::Capture => {
                    let held = event.pressed_button.is_some();
                    let reg = cx.global_mut::<TooltipRegistry>();
                    reg.presses.pointer_moved(held);
                    let state = reg.window_mut(window);
                    state.move_claim = None;
                    state.move_held = held;
                }
                DispatchPhase::Bubble => {
                    handle_pointer_move_resolved(window, cx);
                }
            }
        });
    }
}

/// Zero-layout child attached to every tooltipped element. Keeps the element's live
/// [`TooltipContent`] cell in GPUI element state and records its live border-box
/// `Bounds<Pixels>` during `prepaint`.
struct TitleKeeper {
    handle: TooltipCellHandle,
    placement: TooltipPlacement,
    focus_handle: Option<FocusHandle>,
    live_drag: bool,
    border_outset: BorderOutset,
}

impl Element for TitleKeeper {
    type RequestLayoutState = Option<KeptTooltip>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name("tooltip-title".into()))
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let kept = id.map(|id| {
            let kept = window.with_element_state(id, |kept: Option<KeptTooltip>, _| {
                let kept = kept.unwrap_or_default();
                (kept.clone(), kept)
            });
            if let Some(drawn) = self.handle.drawn.take() {
                kept.0.replace(drawn);
            }
            self.handle.kept.get_or_init(|| kept.clone());
            kept
        });
        let zero: Length = px(0.0).into();
        let style = Style {
            position: Position::Absolute,
            inset: Edges::all(zero),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), kept)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        kept: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let Some(kept) = kept.clone() else {
            return;
        };
        ensure_registry(cx);
        let expanded = self.border_outset.expand(bounds);
        let visible = expanded.intersect(&window.content_mask().bounds);
        let anchor_bounds =
            if visible.size.width > Pixels::ZERO && visible.size.height > Pixels::ZERO {
                visible
            } else {
                expanded
            };
        let target_id = Rc::as_ptr(&kept.0).addr() as u64;
        let has_content = !kept.0.borrow().is_empty();
        let is_live_drag = self.live_drag && has_content;
        let is_focused = has_content
            && self
                .focus_handle
                .as_ref()
                .is_some_and(|handle| handle.is_focused(window));
        let reg = cx.global_mut::<TooltipRegistry>();
        let state = reg.window_mut(window);
        let drawn_frame = state.frame_id;
        if is_live_drag && state.frame_live_target.is_none() {
            state.frame_live_target = Some(target_id);
        }
        if is_focused && state.frame_focused_target.is_none() {
            state.frame_focused_target = Some(target_id);
        }
        let cached_scope = state.active_cached_scope;
        state.targets.insert(
            target_id,
            DrawnTarget {
                cell: kept,
                bounds: anchor_bounds,
                placement: self.placement,
                live_drag: self.live_drag,
                focus_handle: self.focus_handle.clone(),
                cached_scope,
                drawn_frame,
            },
        );
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

/// Static Precision Studio tooltip preview card (used on the `kit` board to display all
/// three tiers side-by-side in any theme without registering overlay debug selectors).
pub fn preview_panel(content: &TooltipContent, theme: Theme, window: &mut Window) -> AnyElement {
    build_tooltip_box(content, theme, 1.0, false, false, window)
}

/// Renders one Precision Studio tooltip panel (Tier 1, Tier 2, or Tier 3) with exact
/// measured width, opaque `tooltip_bg`, `1px tooltip_border`, `RADII.sm`, and
/// `fading_shadows` (outer shadows scaled by the opacity while it fades).
fn build_tooltip_panel(
    content: &TooltipContent,
    opacity: f32,
    is_closing: bool,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    build_tooltip_box(
        content,
        theme::active(cx),
        opacity,
        is_closing,
        true,
        window,
    )
}

fn build_tooltip_box(
    content: &TooltipContent,
    theme: Theme,
    opacity: f32,
    is_closing: bool,
    with_selectors: bool,
    window: &mut Window,
) -> AnyElement {
    let visuals = tooltip_visuals(theme.tokens());
    let has_hint = content.has_hint();
    let shortcut = content.visible_shortcut();
    let (pad_x, pad_y) = visuals.padding_for(has_hint);

    let (label_family, label_size, label_line_height, label_weight) = if content.mono_overflow {
        (
            fonts::MONO,
            visuals.mono_font_size,
            visuals.mono_line_height,
            visuals.mono_font_weight,
        )
    } else if has_hint {
        (
            fonts::SANS,
            visuals.font_size,
            visuals.line_height,
            visuals.tier2_font_weight,
        )
    } else {
        (
            fonts::SANS,
            visuals.font_size,
            visuals.line_height,
            visuals.font_weight,
        )
    };

    let measure_lines = |text: &str, family: &'static str, size_px: f32, font_weight: f32| -> f32 {
        text.lines()
            .map(|line| {
                let run = TextStyle {
                    font_family: family.into(),
                    font_weight: weight(font_weight),
                    ..TextStyle::default()
                }
                .to_run(line.len());
                let shaped = window.text_system().shape_line(
                    SharedString::from(line.to_owned()),
                    px(size_px),
                    &[run],
                    None,
                );
                f32::from(shaped.width())
            })
            .fold(0.0, f32::max)
    };

    let mut row1_width = measure_lines(&content.label, label_family, label_size, label_weight);
    if let Some(kbd) = shortcut {
        let kbd_text_w = measure_lines(
            kbd,
            fonts::MONO,
            visuals.kbd_font_size,
            visuals.kbd_font_weight,
        );
        let kbd_box_w = kbd_text_w.ceil() + 2.0 * (visuals.kbd_padding_x + 1.0);
        row1_width += visuals.kbd_gap + kbd_box_w;
    }

    let hint_width = content.visible_hint().map_or(0.0, |hint| {
        measure_lines(
            hint,
            fonts::SANS,
            visuals.hint_font_size,
            visuals.hint_font_weight,
        )
    });

    let panel_width =
        visuals.width_for_content(row1_width.max(hint_width), has_hint, content.mono_overflow);

    // Ramp outer drop shadows smoothly with opacity during enter/exit fade via
    // `fading_shadows` so tooltip edges never snap at `t == 1.0`.
    let shadows = fading_shadows(visuals.shadows, visuals.background, opacity);
    let _ = is_closing;

    let label_text: SharedString = content.label.clone().into();
    let row1 = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(visuals.kbd_gap))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(content.mono_overflow, |el| el.overflow_hidden())
                .font_family(label_family)
                .font_weight(weight(label_weight))
                .text_size(px(label_size))
                .line_height(px(label_line_height))
                .text_color(color(visuals.text))
                .child(label_text),
        )
        .when_some(shortcut, |row, kbd| {
            let kbd_text: SharedString = kbd.to_owned().into();
            row.child(
                div()
                    .when(with_selectors, |el| {
                        el.debug_selector(|| TOOLTIP_SHORTCUT_SELECTOR.to_owned())
                    })
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(visuals.kbd_height))
                    .px(px(visuals.kbd_padding_x))
                    .rounded(px(visuals.kbd_radius))
                    .bg(color(visuals.kbd_bg))
                    .border_1()
                    .border_color(color(visuals.kbd_border))
                    .font_family(fonts::MONO)
                    .font_weight(weight(visuals.kbd_font_weight))
                    .text_size(px(visuals.kbd_font_size))
                    .line_height(px(visuals.kbd_line_height))
                    .text_color(color(visuals.kbd_text))
                    .whitespace_nowrap()
                    .child(kbd_text),
            )
        });

    let panel_selector = tooltip_selector(&content.label);
    let panel = div()
        .when(with_selectors && !is_closing, |panel| {
            panel.debug_selector(move || panel_selector)
        })
        .w(px(panel_width))
        .px(px(pad_x))
        .py(px(pad_y))
        .border_1()
        .border_color(color(visuals.border))
        .rounded(px(visuals.radius))
        .bg(color(visuals.background))
        .shadow(shadows)
        .opacity(opacity)
        .flex()
        .flex_col()
        .when(has_hint, |panel| panel.gap(px(visuals.row_gap)))
        .child(row1)
        .when_some(content.visible_hint(), |panel, hint| {
            let hint_text: SharedString = hint.to_owned().into();
            panel.child(
                div()
                    .when(with_selectors, |el| {
                        el.debug_selector(|| TOOLTIP_HINT_SELECTOR.to_owned())
                    })
                    .font_family(fonts::SANS)
                    .font_weight(weight(visuals.hint_font_weight))
                    .text_size(px(visuals.hint_font_size))
                    .line_height(px(visuals.hint_line_height))
                    .text_color(color(visuals.hint_text))
                    .child(hint_text),
            )
        });

    let outer = div()
        .when(with_selectors && !is_closing, |frame| {
            frame.debug_selector(|| TOOLTIP_SELECTOR.to_owned())
        })
        .when(with_selectors && is_closing, |frame| {
            frame.debug_selector(|| TOOLTIP_CLOSING_SELECTOR.to_owned())
        })
        .child(panel);

    outer.into_any_element()
}

struct PreparedTooltip {
    element: AnyElement,
}

/// Deferred overlay element mounted once on [`layers::priority::TOOLTIP`].
///
/// Runs `request_layout` and `prepaint` AFTER every normal element and deferred layer
/// `0..=7`, so every `TitleKeeper` in the window has already stamped its live content,
/// bounds, and focus handle for this frame.
struct TooltipHostElement;

impl Element for TooltipHostElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<PreparedTooltip>;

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
        // `Deferred::request_layout` runs during the normal layout pass before any
        // `TitleKeeper::prepaint` has executed, so all tooltip resolution and panel
        // layout happens in `prepaint` (during `Window::prepaint_deferred_draws` at
        // `priority::TOOLTIP`, after every normal element and layer `0..=7`).
        (window.request_layout(out_of_flow_zero_style(), [], cx), ())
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
        ensure_registry(cx);

        let now = cx.global::<TooltipRegistry>().now(cx);
        let reduce_motion = motion::effective_reduce_motion(cx);
        let focus_is_visible = focus_visible::is_visible(window, cx);

        // Step 1: Prune targets not drawn in this frame, reconcile keyboard focus-visible,
        // Tier 3 live-drag, and validate active/waiting targets.
        let mut arm_focus_delay: Option<Duration> = None;
        let render_spec = {
            let reg = cx.global_mut::<TooltipRegistry>();
            let presses = reg.presses;
            let state = reg.window_mut(window);
            let current_frame = state.frame_id;
            state
                .targets
                .retain(|_, target| target.drawn_frame == current_frame);

            // Reconcile Tier 3 live_drag targets (recorded in O(1) during `TitleKeeper::prepaint`).
            let active_live = state.frame_live_target;
            if let Some(live_id) = active_live {
                state.live_target = Some(live_id);
                state.warmup.open_live(live_id, now);
                state.closing = None;
                state.focus_owned = false;
            } else if let Some(prev_live) = state.live_target.take() {
                if state.warmup.visible_target() == Some(prev_live) {
                    state.warmup.dismiss_instant();
                }
            }

            // Reconcile keyboard `:focus-visible` (`200ms`), recorded in O(1) during
            // `TitleKeeper::prepaint`.
            let focused_target = if focus_is_visible {
                state.frame_focused_target
            } else {
                None
            };

            if focus_is_visible {
                if focused_target != state.last_focus_target {
                    state.last_focus_target = focused_target;
                    match focused_target {
                        Some(focus_id) => {
                            if let Some(delay) = state.warmup.focus_enter(focus_id, now) {
                                state.closing = None;
                                // The E2E surface waits for this delay as it does for a
                                // hover's, so `keys Tab` answers once the tooltip shows.
                                #[cfg(any(e2e_profile, test))]
                                hooks::tooltip_may_show(false, delay, Some(focus_id as usize));
                                arm_focus_delay = Some(delay);
                            }
                        }
                        None => {
                            if state.focus_owned
                                || matches!(
                                    state.warmup.state(),
                                    TooltipWarmupState::WaitingFocus { .. }
                                )
                            {
                                state.warmup.dismiss_instant();
                                state.focus_owned = false;
                                state.delay_timer = None;
                            }
                        }
                    }
                }
            } else {
                if state.focus_owned
                    || matches!(
                        state.warmup.state(),
                        TooltipWarmupState::WaitingFocus { .. }
                    )
                {
                    state.warmup.dismiss_instant();
                    state.focus_owned = false;
                    state.delay_timer = None;
                }
                state.last_focus_target = None;
            }

            // Validate active/waiting targets against live drawn targets and presses.
            if let Some(waiting_id) = state.warmup.waiting_target() {
                let valid = state
                    .targets
                    .get(&waiting_id)
                    .is_some_and(DrawnTarget::has_content);
                if !valid {
                    state.warmup.dismiss_instant();
                    state.delay_timer = None;
                    state.timer_generation = state.timer_generation.wrapping_add(1);
                    hooks::tooltip_cancelled();
                }
            }

            if let Some(visible_id) = state.warmup.visible_target() {
                let target = state.targets.get(&visible_id);
                let live_drag = target.is_some_and(|t| t.live_drag);
                let press_ok = live_drag || state.focus_owned || presses.allows(state.hover_mark);
                let valid = target.is_some_and(DrawnTarget::has_content) && press_ok;
                if !valid {
                    state.warmup.dismiss_instant();
                    state.focus_owned = false;
                    state.closing = None;
                    state.delay_timer = None;
                    state.timer_generation = state.timer_generation.wrapping_add(1);
                    hooks::tooltip_cancelled();
                }
            }

            // Pick what to draw: active tooltip takes precedence over exit fade.
            if let Some(visible_id) = state.warmup.visible_target() {
                let target = &state.targets[&visible_id];
                let content = target.content();
                let (warm_swap, opened_at) = match state.warmup.state() {
                    TooltipWarmupState::Open {
                        warm_swap,
                        opened_at,
                        ..
                    } => (warm_swap, opened_at),
                    _ => (true, now.saturating_sub(TOOLTIP_ENTER_DURATION)),
                };
                let (opacity, slide_px, animating) = if reduce_motion || target.live_drag {
                    (1.0, 0.0, false)
                } else {
                    let duration = if warm_swap {
                        TOOLTIP_EXIT_DURATION
                    } else {
                        TOOLTIP_ENTER_DURATION
                    };
                    let elapsed = now.saturating_sub(opened_at);
                    if elapsed >= duration {
                        (1.0, 0.0, false)
                    } else {
                        let t = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
                        let eased = MOTION.easings.out.sample(t);
                        let slide = if warm_swap {
                            0.0
                        } else {
                            TOOLTIP_SLIDE_DISTANCE * (1.0 - eased)
                        };
                        (eased, slide, true)
                    }
                };
                state.last_opacity = opacity;
                Some((
                    content,
                    target.bounds,
                    target.placement,
                    opacity,
                    slide_px,
                    animating,
                    false,
                    Some(visible_id as usize),
                ))
            } else if let Some(closing) = &state.closing {
                let elapsed = now.saturating_sub(closing.started_at);
                if reduce_motion || elapsed >= TOOLTIP_EXIT_DURATION {
                    state.closing = None;
                    state.last_opacity = 0.0;
                    None
                } else {
                    let t = (elapsed.as_secs_f32() / TOOLTIP_EXIT_DURATION.as_secs_f32())
                        .clamp(0.0, 1.0);
                    let opacity = (1.0 - MOTION.easings.ease_in.sample(t)).clamp(0.0, 1.0);
                    state.last_opacity = opacity;
                    Some((
                        closing.content.clone(),
                        closing.bounds,
                        closing.placement,
                        opacity,
                        0.0,
                        true,
                        true,
                        None,
                    ))
                }
            } else {
                state.last_opacity = 0.0;
                None
            }
        };

        if let Some(delay) = arm_focus_delay {
            arm_delay_timer(delay, window, cx);
        }

        let (
            content,
            trigger_bounds,
            placement,
            opacity,
            slide_px,
            animating,
            is_closing,
            element_id,
        ) = render_spec?;

        if animating {
            window.request_animation_frame();
        }

        let mut element = build_tooltip_panel(&content, opacity, is_closing, window, cx);
        let measured = element.layout_as_root(AvailableSpace::min_size(), window, cx);

        let visuals = tooltip_visuals(theme::active(cx).tokens());
        let content_box = window_frame::content_bounds(window, cx);
        let viewport = TooltipRect::new(
            f32::from(content_box.origin.x),
            f32::from(content_box.origin.y),
            f32::from(content_box.size.width),
            f32::from(content_box.size.height),
        );
        let trigger = TooltipRect::new(
            f32::from(trigger_bounds.origin.x),
            f32::from(trigger_bounds.origin.y),
            f32::from(trigger_bounds.size.width),
            f32::from(trigger_bounds.size.height),
        );
        let tip_size = TooltipSize::new(f32::from(measured.width), f32::from(measured.height));
        let PlacedTooltip { x, y, side } = place_tooltip(
            trigger,
            tip_size,
            viewport,
            placement,
            visuals.anchor_gap,
            visuals.viewport_margin,
        );
        let (dx, dy) = side.slide_offset(slide_px);
        let origin = point(px((x + dx).round()), px((y + dy).round()));

        element.prepaint_at(origin, window, cx);
        if !is_closing {
            hooks::tooltip_drawn(&content.label, element_id);
        }
        Some(PreparedTooltip { element })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepared: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(prepared) = prepared.as_mut() {
            prepared.element.paint(window, cx);
        }
    }
}

/// Gives any stateful element a Precision Studio tooltip anchored to its bounds.
pub trait TooltipExt: StatefulInteractiveElement + ParentElement + Styled + Sized {
    /// Tier 1 backward-compatible helper: shows `text` below the element after the
    /// warmup delay (`450ms` cold / `100ms` warm). An empty text shows nothing.
    fn text_tooltip(self, text: impl Into<SharedString>, cx: &App) -> Self {
        let text = text.into();
        self.tooltip_content(
            TooltipContent::tier1(text.to_string()),
            TooltipPlacement::Bottom,
            cx,
        )
    }

    /// Structured Precision Studio tooltip (Tier 1, 2, or 3) anchored at `placement`.
    fn tooltip_content(
        self,
        content: impl Into<TooltipContent>,
        placement: TooltipPlacement,
        cx: &App,
    ) -> Self {
        self.tooltip_with_options(content, TooltipOptions::new(placement), cx)
    }

    /// Full tooltip attachment with placement, optional keyboard `:focus-visible` handle,
    /// and explicit Tier 3 `live_drag` opt-in.
    fn tooltip_with_options(
        mut self,
        content: impl Into<TooltipContent>,
        options: TooltipOptions,
        cx: &App,
    ) -> Self {
        let _ = cx;
        let content = content.into();
        if content.is_empty() {
            return self;
        }
        let border_outset = BorderOutset::from_style(self.style(), px(16.0));
        let focus_handle = options.focus_handle;
        let handle = TooltipCellHandle::new(content);
        let claim_kept = handle.kept.clone();
        self.on_mouse_move(move |_, window, cx| {
            ensure_registry(cx);
            let Some(target_id) = target_id_of(&claim_kept) else {
                return;
            };
            let state = cx.global_mut::<TooltipRegistry>().window_mut(window);
            // Innermost tooltipped element claims the pointer move first (Bubble phase).
            if state.move_claim.is_none() {
                state.move_claim = Some(MoveClaim::Target(target_id));
            }
        })
        .child(TitleKeeper {
            handle,
            placement: options.placement,
            focus_handle,
            live_drag: options.live_drag,
            border_outset,
        })
    }

    /// Marks pointer moves over this element as claimed-with-no-tooltip so tooltips
    /// attached to ancestor or underlying sibling elements (such as a media-group plate
    /// painted behind a gallery tile) do not bleed through, without calling
    /// `cx.stop_propagation()` (so `TooltipFrameStart` and gesture listeners still run).
    ///
    /// Tooltipped descendants run earlier in GPUI's bubble phase and claim their own
    /// target first, so child tooltips keep working normally.
    fn suppress_ancestor_tooltip(self, cx: &App) -> Self {
        let _ = cx;
        self.on_mouse_move(|_, window, cx| {
            ensure_registry(cx);
            let state = cx.global_mut::<TooltipRegistry>().window_mut(window);
            if state.move_claim.is_none() {
                state.move_claim = Some(MoveClaim::Suppressed);
            }
        })
    }
}

impl<E: StatefulInteractiveElement + ParentElement + Styled + Sized> TooltipExt for E {}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeSet,
        path::{Path, PathBuf},
    };

    use media_tagger_client::controls::{TooltipContent, TOOLTIP_SITES};

    use super::{KeptTooltip, TooltipCellHandle};

    #[test]
    fn a_tooltip_reads_the_title_its_element_keeps() {
        let handle = TooltipCellHandle::new(TooltipContent::tier1("Favorite"));
        assert_eq!(
            handle.current().label,
            "Favorite",
            "before the element is laid out"
        );

        let kept = KeptTooltip::default();
        kept.0.replace(TooltipContent::tier1("Favorite"));
        handle.kept.get_or_init(|| kept.clone());
        let waiting = handle.clone();
        assert_eq!(waiting.current().label, "Favorite");

        // A later frame of the element writes its content into the same cell.
        kept.0.replace(TooltipContent::tier2(
            "Unfavorite",
            "Remove from starred media",
        ));
        assert_eq!(waiting.current().label, "Unfavorite");
        assert_eq!(
            waiting.current().visible_hint(),
            Some("Remove from starred media")
        );
        assert_eq!(handle.current().label, "Unfavorite");
    }

    /// What the E2E control surface tells elements by: the cell, not the text.
    #[test]
    fn a_title_names_its_element_by_the_cell_and_not_by_the_text() {
        let first = TooltipCellHandle::new(TooltipContent::tier1("holiday"));
        assert_eq!(first.target_id(), None, "before the element is laid out");

        let cell = KeptTooltip::default();
        first.kept.get_or_init(|| cell.clone());
        let waiting = first.clone();
        let later = TooltipCellHandle::new(TooltipContent::tier1("holidays"));
        later.kept.get_or_init(|| cell.clone());
        assert!(first.target_id().is_some());
        assert_eq!(waiting.target_id(), first.target_id());
        assert_eq!(later.target_id(), first.target_id());

        // Another element with the same text.
        let second = TooltipCellHandle::new(TooltipContent::tier1("holiday"));
        second.kept.get_or_init(KeptTooltip::default);
        assert!(second.target_id().is_some());
        assert_ne!(second.target_id(), first.target_id());
    }

    fn sources() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    fn sets_a_tooltip(source: &str) -> bool {
        source.contains(".tooltip(")
            || source.contains(".tooltip_content(")
            || source.contains(".tooltip_with_options(")
            || source.contains(".text_tooltip(")
    }

    /// The views that set a tooltip, by their path below `src`.
    fn views_with_tooltips() -> BTreeSet<String> {
        fn walk(dir: &Path, root: &Path, found: &mut BTreeSet<String>) {
            for entry in std::fs::read_dir(dir).expect("a source directory") {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    walk(&path, root, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    let source = std::fs::read_to_string(&path).expect("a source");
                    if super::tests::sets_a_tooltip(&source) {
                        let relative = path.strip_prefix(root).expect("below src");
                        found.insert(relative.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
        let root = sources();
        let mut found = BTreeSet::new();
        walk(&root.join("views"), &root, &mut found);
        found
    }

    /// Views temporarily holding tooltips not yet migrated into `TOOLTIP_SITES` (empty now
    /// that all tooltipped views are explicitly registered in `TOOLTIP_SITES`).
    const ADDED_TOOLTIP_VIEWS: &[&str] = &[];

    /// Inventory guard: every view listed in `TOOLTIP_SITES` (or `ADDED_TOOLTIP_VIEWS`)
    /// attaches a tooltip, and no unlisted view under `src/views/` attaches one without
    /// registering in the inventory.
    #[test]
    fn the_views_with_tooltips_are_the_ones_the_inventory_names() {
        let listed: BTreeSet<String> = TOOLTIP_SITES
            .iter()
            .map(|site| site.gpui.to_owned())
            .collect();
        for file in &listed {
            let path = sources().join(file);
            let source =
                std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
            assert!(sets_a_tooltip(&source), "{file} sets no tooltip");
        }
        let mut expected = listed;
        for view in ADDED_TOOLTIP_VIEWS {
            let source = std::fs::read_to_string(sources().join(view)).expect("a source");
            assert!(sets_a_tooltip(&source), "{view} sets no tooltip");
            expected.insert((*view).to_owned());
        }
        assert_eq!(views_with_tooltips(), expected);
    }
}
