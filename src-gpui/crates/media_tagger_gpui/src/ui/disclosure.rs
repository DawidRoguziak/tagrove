//! `Disclosure`: shared progressive collapsible section (`docs/design/components.md` §4 &
//! `docs/design/motion.md`):
//!
//! - Trigger: `34px`, `RADII.sm` (6 px) on `bg_sidebar` + `1px border_subtle` (or transparent
//!   [`DisclosureStyle::Flush`] for Lightbox Information), `14px` [`IconName::ChevronRight`]
//!   rotated `0° → 90°` (`110ms ease-out`), `label_sm` title, optional right `summary`
//!   (`mono_sm` in `accent_text` or `text_muted`).
//! - Content: conditionally mounted while present, animated `opacity 0 → 1` +
//!   `translateY(-4px → 0)` in `150ms ease-out` / `110ms ease-in` (`0ms` with zero frames
//!   under [`super::motion::effective_reduce_motion`]), registering
//!   `hooks::busy_for(Busy::UiTransition, duration)` on toggle (never `Busy::Animation`).

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    canvas, div, prelude::*, px, AnyElement, App, Context, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, Role, SharedString, Task, Toggled, Window,
};
use media_tagger_client::{
    controls::{
        disclosure_visuals, DisclosurePresence, DisclosureStyle, TooltipContent, TooltipPlacement,
    },
    icons::IconName,
    overlay::Phase,
    probe::Busy,
    theme::{Rgba, Theme},
};

use super::{
    focus_visible, fonts,
    icon::Icon,
    layers, motion,
    theme::{self, color, focus_ring, weight, RingBorder},
    tooltip::{TooltipExt, TooltipOptions},
};
use crate::control::hooks::{self, Target};

/// Emitted by [`DisclosureState`] when toggled through [`DisclosureState::toggle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisclosureEvent {
    Toggle(bool),
}

/// View-local entity owning a disclosure's expand/collapse transition and focus handle.
pub struct DisclosureState {
    presence: DisclosurePresence,
    focus_handle: FocusHandle,
    panel_focus: FocusHandle,
    origin: std::time::Instant,
    timer: Option<Task<()>>,
    /// Natural laid-out height of the expanded panel, used to smoothly animate height
    /// `0 <-> measured` during expand/collapse transitions.
    measured_height: Rc<Cell<Option<f32>>>,
}

impl EventEmitter<DisclosureEvent> for DisclosureState {}

impl Focusable for DisclosureState {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl DisclosureState {
    /// Creates a disclosure settled in `open` (`Open` if true, `Hidden` if false).
    pub fn new(open: bool, cx: &mut Context<Self>) -> Self {
        let origin = cx.background_executor().now();
        Self {
            presence: DisclosurePresence::new(
                open,
                motion::effective_reduce_motion(cx),
                Duration::ZERO,
            ),
            focus_handle: cx.focus_handle().tab_stop(true),
            panel_focus: cx.focus_handle(),
            origin,
            timer: None,
            measured_height: Rc::default(),
        }
    }

    fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.origin)
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_open()
    }

    pub fn phase(&self) -> Phase {
        self.presence.phase()
    }

    /// Expanded, or still fading out.
    pub fn is_present(&self) -> bool {
        self.presence.is_present()
    }

    pub fn is_animating(&self, cx: &App) -> bool {
        !self.presence.is_settled(self.now(cx))
    }

    pub fn opacity(&self, cx: &App) -> f32 {
        self.presence.opacity(self.now(cx))
    }

    pub fn offset_y(&self, cx: &App) -> f32 {
        self.presence.offset_y(self.now(cx))
    }

    pub fn chevron_turn(&self, cx: &App) -> f32 {
        self.presence.chevron_turn(self.now(cx))
    }

    /// Expands or collapses the disclosure. Registers `hooks::busy_for(Busy::UiTransition, ..)`
    /// when animated; snaps immediately with zero timers under `effective_reduce_motion(cx)`.
    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_open() == open {
            return;
        }
        self.presence
            .set_reduced_motion(motion::effective_reduce_motion(cx));
        let now = self.now(cx);
        let timer = self.presence.set_open(open, now);
        if !open {
            if self.panel_focus.contains_focused(window, cx) {
                window.focus(&self.focus_handle, cx);
            }
            layers::set_inert(&self.panel_focus, self.presence.is_present(), cx);
        } else {
            layers::set_inert(&self.panel_focus, false, cx);
        }
        self.timer = timer.map(|(generation, duration)| {
            hooks::busy_for(Busy::UiTransition, duration);
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update_in(cx, |state, window, cx| {
                    if state.presence.finish(generation) {
                        if !state.presence.is_present() {
                            layers::set_inert(&state.panel_focus, false, cx);
                        }
                        cx.notify();
                        window.refresh();
                    }
                })
                .ok();
            })
        });
        cx.notify();
        window.refresh();
    }

    /// Shared measurement cell for custom collapsible containers driven by a
    /// [`DisclosureState`] (such as `Scan settings`'s `Show more` root list).
    pub fn measured_height(&self) -> Rc<Cell<Option<f32>>> {
        self.measured_height.clone()
    }

    /// Focus handle for the collapsible panel subtree. Custom collapsible containers driven
    /// by a [`DisclosureState`] must attach `.track_focus(state.panel_focus())` to their
    /// collapsing panel so [`Self::set_open`] can evacuate focus and mark the subtree inert
    /// during the `110ms` exit transition.
    pub fn panel_focus(&self) -> &FocusHandle {
        &self.panel_focus
    }

    /// Immediately settles the disclosure in `open` without animating or signaling
    /// `Busy::UiTransition` (used on `0ms` asset switches in the Lightbox).
    pub fn reset(&mut self, open: bool, cx: &mut Context<Self>) {
        self.timer = None;
        if !open {
            self.measured_height.set(None);
        }
        layers::set_inert(&self.panel_focus, false, cx);
        self.presence =
            DisclosurePresence::new(open, motion::effective_reduce_motion(cx), self.now(cx));
        cx.notify();
    }

    /// Flips open state and emits [`DisclosureEvent::Toggle`].
    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = !self.is_open();
        self.set_open(next, window, cx);
        cx.emit(DisclosureEvent::Toggle(next));
    }
}

type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(Clone)]
enum TriggerTarget {
    Control(SharedString),
    Button(SharedString),
}

#[derive(IntoElement)]
pub struct Disclosure {
    id: ElementId,
    state: Entity<DisclosureState>,
    title: SharedString,
    summary: Option<(SharedString, bool)>,
    style: DisclosureStyle,
    theme: Option<Theme>,
    fade_surface: Option<Rgba>,
    trigger_selector: Option<SharedString>,
    summary_selector: Option<SharedString>,
    trigger_target: Option<TriggerTarget>,
    tooltip: Option<TooltipContent>,
    tooltip_placement: TooltipPlacement,
    panel_selector: Option<SharedString>,
    on_toggle: Option<ToggleHandler>,
    children: Vec<AnyElement>,
}

impl Disclosure {
    pub fn new(
        id: impl Into<ElementId>,
        state: &Entity<DisclosureState>,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            title: title.into(),
            summary: None,
            style: DisclosureStyle::default(),
            theme: None,
            fade_surface: None,
            trigger_selector: None,
            summary_selector: None,
            trigger_target: None,
            tooltip: None,
            tooltip_placement: TooltipPlacement::Top,
            panel_selector: None,
            on_toggle: None,
            children: Vec::new(),
        }
    }

    /// Visual surface of the trigger (`Surface` default, `Flush` for transparent Lightbox Info).
    pub fn style(mut self, style: DisclosureStyle) -> Self {
        self.style = style;
        self
    }

    /// Optional right-aligned `mono_sm` summary badge (`active`: `accent_text`, else `text_muted`).
    pub fn summary(mut self, text: impl Into<SharedString>, active: bool) -> Self {
        self.summary = Some((text.into(), active));
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }

    /// Surface colour painted on the non-interactive fade veil during the `150ms`/`110ms`
    /// expand/collapse transition so descendants with outer shadows never bleed through
    /// `fs_shadow`. Defaults to `theme.tokens().roles.bg_surface`.
    pub fn fade_surface(mut self, surface: Rgba) -> Self {
        self.fade_surface = Some(surface);
        self
    }

    pub fn trigger_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.trigger_selector = Some(selector.into());
        self
    }

    pub fn summary_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.summary_selector = Some(selector.into());
        self
    }

    /// Names the trigger button as an E2E `Target::Control(...)` for `locate`/`click`.
    pub fn trigger_target(mut self, target: impl Into<SharedString>) -> Self {
        self.trigger_target = Some(TriggerTarget::Control(target.into()));
        self
    }

    /// Names the trigger button as an E2E `Target::Button(...)` for `locate`/`click`.
    pub fn trigger_button_target(mut self, key: impl Into<SharedString>) -> Self {
        self.trigger_target = Some(TriggerTarget::Button(key.into()));
        self
    }

    /// Structured Precision Studio tooltip attached to the trigger button.
    pub fn tooltip_content(mut self, content: impl Into<TooltipContent>) -> Self {
        self.tooltip = Some(content.into());
        self
    }

    /// Preferred side for the trigger tooltip (`Top` by default).
    pub fn tooltip_placement(mut self, placement: TooltipPlacement) -> Self {
        self.tooltip_placement = placement;
        self
    }

    pub fn panel_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.panel_selector = Some(selector.into());
        self
    }

    /// Custom toggle handler (receives the requested `next_open` state). When omitted,
    /// clicking the trigger calls [`DisclosureState::toggle`] directly.
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Disclosure {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Disclosure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = disclosure_visuals(theme.tokens(), self.style);
        let state = self.state.read(cx);
        let open = state.is_open();
        let present = state.is_present();
        let animating = state.is_animating(cx);
        let opacity = state.opacity(cx);
        let offset_y = state.offset_y(cx);
        let chevron_turn = state.chevron_turn(cx);
        let focus_handle = state.focus_handle.clone();
        let panel_focus = state.panel_focus.clone();
        let measured_height = state.measured_height.clone();
        let fade_surface = self.fade_surface.unwrap_or(theme.tokens().roles.bg_surface);
        if animating {
            window.request_animation_frame();
        }
        let focus_visible = focus_visible::ring_shows(&focus_handle, window, cx);
        let chevron_color = if open {
            visuals.chevron_open
        } else {
            visuals.chevron
        };
        let state_entity = self.state.clone();
        let on_toggle = self.on_toggle;

        let trigger = div()
            .id((self.id.clone(), "trigger"))
            .role(Role::Button)
            .aria_label(self.title.clone())
            .aria_toggled(if open { Toggled::True } else { Toggled::False })
            .track_focus(&focus_handle)
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(visuals.trigger_gap))
            .w_full()
            .h(px(visuals.trigger_height))
            .px(px(visuals.trigger_padding_x))
            .rounded(px(visuals.trigger_radius))
            .border_1()
            .border_color(color(visuals.border))
            .bg(color(visuals.background))
            .cursor_pointer()
            .hover(move |style| {
                style
                    .bg(color(visuals.hover_background))
                    .border_color(color(visuals.hover_border))
            })
            .when_some(self.trigger_selector, |trigger, selector| {
                trigger.debug_selector(move || selector.to_string())
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(visuals.left_gap))
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(visuals.chevron_size)
                            .rotate_turns(chevron_turn)
                            .color(color(chevron_color)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(fonts::SANS)
                            .text_size(px(visuals.title_size))
                            .line_height(px(visuals.title_line_height))
                            .font_weight(weight(visuals.title_weight))
                            .text_color(color(visuals.title))
                            .whitespace_nowrap()
                            .child(self.title),
                    ),
            )
            .when_some(self.summary, |trigger, (summary, active)| {
                trigger.child(
                    div()
                        .min_w_0()
                        .flex_shrink(1.0)
                        .truncate()
                        .when_some(self.summary_selector, |el, selector| {
                            el.debug_selector(move || selector.to_string())
                        })
                        .font_family(fonts::MONO)
                        .text_size(px(visuals.summary_size))
                        .line_height(px(visuals.summary_line_height))
                        .font_weight(weight(visuals.summary_weight))
                        .text_color(color(if active {
                            visuals.summary_active
                        } else {
                            visuals.summary
                        }))
                        .child(summary),
                )
            })
            .when(focus_visible, |trigger| {
                trigger.child(focus_ring(
                    visuals.focus_ring,
                    visuals.trigger_radius,
                    RingBorder::all(1.0),
                ))
            })
            .on_click(move |_, window, cx| match &on_toggle {
                Some(handler) => handler(!open, window, cx),
                None => state_entity.update(cx, |state, cx| state.toggle(window, cx)),
            });

        let trigger = match self.tooltip {
            Some(content) => trigger.tooltip_with_options(
                content,
                TooltipOptions::new(self.tooltip_placement).focus_handle(focus_handle),
                cx,
            ),
            None => trigger,
        };

        let trigger: AnyElement = match self.trigger_target {
            Some(TriggerTarget::Control(target)) => {
                hooks::target(Target::Control(&target), trigger).into_any_element()
            }
            Some(TriggerTarget::Button(key)) => {
                hooks::target(Target::Button(&key), trigger).into_any_element()
            }
            None => trigger.into_any_element(),
        };

        div()
            .id(self.id)
            .flex()
            .flex_col()
            .w_full()
            .child(trigger)
            .when(present, |container| {
                // Keep `self.children` at full opacity so outer shadows on descendants
                // (`SegmentedControl`, `Button::Secondary`, `ColorPicker`) never bleed
                // through `fs_shadow`; fade a veil matching the underlying surface while
                // smoothly clipping height `0 <-> measured` during transitions.
                let measure_cell = measured_height.clone();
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
                let panel = div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .track_focus(&panel_focus)
                    .when(offset_y != 0.0, |panel| panel.top(px(offset_y)))
                    .children(self.children)
                    .when(opacity < 1.0 || !open, |panel| {
                        let veil = div().absolute().inset_0().when(opacity < 1.0, |el| {
                            el.bg(color(fade_surface)).opacity(1.0 - opacity)
                        });
                        if !open {
                            panel.child(veil.id("disclosure-inert").occlude())
                        } else {
                            panel.child(veil)
                        }
                    })
                    .child(measure);
                let wrapper = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .when_some(self.panel_selector, |el, selector| {
                        el.debug_selector(move || selector.to_string())
                    })
                    .when((animating || !open) && opacity < 1.0, |el| {
                        let target = measured_height.get().unwrap_or(0.0);
                        el.h(px((target * opacity).round())).overflow_hidden()
                    })
                    .child(panel);
                container.child(wrapper)
            })
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui::{
        div, prelude::*, px, Context, Entity, Modifiers, TestAppContext, VisualTestContext, Window,
    };
    use media_tagger_client::{
        controls::{DisclosureStyle, CHEVRON_OPEN_TURN},
        overlay::Phase,
        prefs::MotionPreference,
        probe::Busy,
        theme::ThemeName,
    };

    use super::{Disclosure, DisclosureState};
    use crate::{
        control::hooks,
        ui::{self, layers, motion, theme::app_root},
    };

    struct Board {
        surface: Entity<DisclosureState>,
        flush: Entity<DisclosureState>,
        inner_focus: gpui::FocusHandle,
    }

    impl Board {
        fn new(cx: &mut Context<Self>) -> Self {
            Self {
                surface: cx.new(|cx| DisclosureState::new(false, cx)),
                flush: cx.new(|cx| DisclosureState::new(true, cx)),
                inner_focus: cx.focus_handle().tab_stop(true),
            }
        }
    }

    impl Render for Board {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            app_root(layers::root(cx), ThemeName::Dark)
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .child(
                    Disclosure::new("advanced", &self.surface, "Advanced")
                        .summary("2 meta-tags", true)
                        .trigger_selector("adv-trigger")
                        .panel_selector("adv-panel")
                        .child(
                            div()
                                .id("adv-inner-control")
                                .track_focus(&self.inner_focus)
                                .h(px(40.))
                                .child("Advanced body"),
                        ),
                )
                .child(
                    Disclosure::new("info", &self.flush, "Information")
                        .style(DisclosureStyle::Flush)
                        .trigger_selector("info-trigger")
                        .panel_selector("info-panel")
                        .child(div().h(px(24.)).child("File info")),
                )
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Board>, VisualTestContext) {
        cx.update(|cx| {
            ui::init(cx);
            motion::set_active(MotionPreference::Full, cx);
        });
        let window = cx.add_window(|_, cx| Board::new(cx));
        let board = window.root(cx).expect("board");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            window.activate_window();
            layers::focus_root(window, cx);
        });
        cx.run_until_parked();
        (board, cx)
    }

    #[gpui::test]
    fn disclosure_animates_open_and_close_and_signals_ui_transition(cx: &mut TestAppContext) {
        hooks::clear_busy(Busy::UiTransition);
        hooks::clear_busy(Busy::Animation);
        let (board, mut cx) = open(cx);
        let state = board.read_with(&cx, |b, _| b.surface.clone());

        let trigger = cx.debug_bounds("adv-trigger").expect("trigger drawn");
        assert_eq!(f32::from(trigger.size.height), 34.0);
        assert!(cx.debug_bounds("adv-panel").is_none(), "starts collapsed");
        assert!(cx.debug_bounds("info-panel").is_some(), "flush starts open");

        // Click trigger to expand.
        cx.simulate_click(trigger.center(), Modifiers::none());
        cx.run_until_parked();

        let pending = hooks::pending_busy(Instant::now());
        assert!(
            pending.contains(&Busy::UiTransition),
            "must register Busy::UiTransition: {pending:?}"
        );
        assert!(
            !pending.contains(&Busy::Animation),
            "must never register Busy::Animation"
        );
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Opening);
        assert!(cx.debug_bounds("adv-panel").is_some());

        // Mid-transition: opacity rising, offset approaching 0, chevron rotating.
        cx.executor().advance_clock(Duration::from_millis(75));
        cx.run_until_parked();
        let (opacity, offset, turn) = state.read_with(&cx, |s, cx| {
            (s.opacity(cx), s.offset_y(cx), s.chevron_turn(cx))
        });
        assert!(opacity > 0.7 && opacity < 1.0, "opacity={opacity}");
        assert!(offset < 0.0 && offset > -4.0, "offset={offset}");
        assert!(turn > 0.0 && turn <= CHEVRON_OPEN_TURN, "turn={turn}");

        // Settle after 150ms.
        cx.executor().advance_clock(Duration::from_millis(80));
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Open);
        assert_eq!(state.read_with(&cx, |s, cx| s.opacity(cx)), 1.0);
        assert_eq!(state.read_with(&cx, |s, cx| s.offset_y(cx)), 0.0);
        assert_eq!(
            state.read_with(&cx, |s, cx| s.chevron_turn(cx)),
            CHEVRON_OPEN_TURN
        );

        // Collapse over 110ms.
        hooks::clear_busy(Busy::UiTransition);
        cx.simulate_click(trigger.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(hooks::pending_busy(Instant::now()).contains(&Busy::UiTransition));
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Closing);
        assert!(
            cx.debug_bounds("adv-panel").is_some(),
            "panel stays mounted while fading out"
        );

        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Hidden);
        assert!(cx.debug_bounds("adv-panel").is_none());
    }

    #[gpui::test]
    fn disclosure_snaps_instantly_under_reduced_motion(cx: &mut TestAppContext) {
        hooks::clear_busy(Busy::UiTransition);
        let (board, mut cx) = open(cx);
        cx.update(|_, cx| motion::set_active(MotionPreference::Reduce, cx));
        cx.run_until_parked();

        let state = board.read_with(&cx, |b, _| b.surface.clone());
        let trigger = cx.debug_bounds("adv-trigger").expect("trigger");

        cx.simulate_click(trigger.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Open);
        assert!(!state.read_with(&cx, |s, cx| s.is_animating(cx)));
        assert_eq!(
            state.read_with(&cx, |s, cx| s.chevron_turn(cx)),
            CHEVRON_OPEN_TURN
        );
        assert!(
            !hooks::pending_busy(Instant::now()).contains(&Busy::UiTransition),
            "reduced motion schedules no busy timer"
        );

        cx.simulate_click(trigger.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Hidden);
        assert!(cx.debug_bounds("adv-panel").is_none());
    }

    #[gpui::test]
    fn programmatic_set_open_and_timer_settled_collapse_refresh_window_without_observe(
        cx: &mut TestAppContext,
    ) {
        let (board, mut cx) = open(cx);
        let state = board.read_with(&cx, |b, _| b.surface.clone());
        assert!(cx.debug_bounds("adv-panel").is_none(), "starts collapsed");

        // Programmatic open without any view observing `DisclosureState`:
        // `window.refresh()` must mount the panel on the next draw.
        cx.update(|window, cx| {
            state.update(cx, |s, cx| s.set_open(true, window, cx));
        });
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Opening);
        assert!(
            cx.debug_bounds("adv-panel").is_some(),
            "programmatic set_open(true) must refresh the window and mount the panel"
        );

        // Settle the open transition (150ms).
        cx.executor().advance_clock(Duration::from_millis(160));
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Open);

        // Programmatic collapse: panel stays mounted while closing, then unmounts once
        // the 110ms timer settles and calls `window.refresh()` — even if a frame lands
        // right at the end of the fade before the timer fires.
        cx.update(|window, cx| {
            state.update(cx, |s, cx| s.set_open(false, window, cx));
        });
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Closing);
        assert!(cx.debug_bounds("adv-panel").is_some());

        cx.executor().advance_clock(Duration::from_millis(110));
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Hidden);
        assert!(
            cx.debug_bounds("adv-panel").is_none(),
            "timer-settled collapse must refresh the window and unmount the panel"
        );
    }

    #[gpui::test]
    fn closing_disclosure_returns_focus_to_trigger_and_skips_panel_on_tab(cx: &mut TestAppContext) {
        let (board, mut cx) = open(cx);
        let (state, inner_focus, trigger_focus, flush_focus) = board.read_with(&cx, |b, cx| {
            (
                b.surface.clone(),
                b.inner_focus.clone(),
                b.surface.read(cx).focus_handle.clone(),
                b.flush.read(cx).focus_handle.clone(),
            )
        });

        // Open and focus the control inside the panel.
        cx.update(|window, cx| {
            state.update(cx, |s, cx| s.set_open(true, window, cx));
        });
        cx.executor().advance_clock(Duration::from_millis(160));
        cx.run_until_parked();
        cx.update(|window, cx| window.focus(&inner_focus, cx));
        cx.run_until_parked();
        assert_eq!(
            cx.update(|window, cx| window.focused(cx)),
            Some(inner_focus.clone())
        );

        // Start collapsing (110ms): focus must immediately return to the trigger, and Tab
        // while still Closing must skip `inner_focus` and move straight to `flush_focus`.
        cx.update(|window, cx| {
            state.update(cx, |s, cx| s.set_open(false, window, cx));
        });
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Closing);
        assert_eq!(
            cx.update(|window, cx| window.focused(cx)),
            Some(trigger_focus.clone()),
            "focus moves from collapsing panel back to trigger"
        );

        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        assert_ne!(
            cx.update(|window, cx| window.focused(cx)),
            Some(inner_focus),
            "Tab must never enter a Closing disclosure panel"
        );
        assert_eq!(
            cx.update(|window, cx| window.focused(cx)),
            Some(flush_focus),
            "Tab advances past the Closing panel to the next control"
        );
    }

    #[gpui::test]
    fn closing_disclosure_keeps_zero_height_after_exit_duration_before_finish_runs(
        cx: &mut TestAppContext,
    ) {
        let (board, mut cx) = open(cx);
        let state = board.read_with(&cx, |b, _| b.surface.clone());

        // Expand and settle so `measured_height` captures the 40 px natural height.
        cx.update(|window, cx| {
            state.update(cx, |s, cx| s.set_open(true, window, cx));
        });
        cx.executor().advance_clock(Duration::from_millis(160));
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Open);
        let open_panel = cx.debug_bounds("adv-panel").expect("open panel drawn");
        assert_eq!(f32::from(open_panel.size.height), 40.0);

        // Start collapsing, then drop the scheduled finish timer to simulate a frame
        // rendering at >= 110 ms before `state.presence.finish(generation)` executes on
        // the UI thread.
        cx.update(|window, cx| {
            state.update(cx, |s, cx| s.set_open(false, window, cx));
        });
        cx.run_until_parked();
        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Closing);
        cx.update(|_, cx| {
            state.update(cx, |s, _| {
                s.timer = None;
            });
        });

        cx.executor().advance_clock(Duration::from_millis(120));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();

        assert_eq!(state.read_with(&cx, |s, _| s.phase()), Phase::Closing);
        assert!(state.read_with(&cx, |s, _| s.is_present()));
        assert!(!state.read_with(&cx, |s, _| s.is_open()));
        assert_eq!(state.read_with(&cx, |s, cx| s.opacity(cx)), 0.0);
        assert!(!state.read_with(&cx, |s, cx| s.is_animating(cx)));

        let closing_panel = cx
            .debug_bounds("adv-panel")
            .expect("panel stays mounted until finish runs");
        assert_eq!(
            f32::from(closing_panel.size.height),
            0.0,
            "closing disclosure must stay clipped to 0 px instead of snapping to natural height"
        );
    }
}
