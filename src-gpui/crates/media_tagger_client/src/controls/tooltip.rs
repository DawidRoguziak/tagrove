//! Universal tooltip architecture (Design System v3.1, `docs/design/tooltips.md`):
//!
//! - [`TooltipContent`]: structured 3-tier content (Tier 1 label + optional keycap,
//!   Tier 2 label + 1-line behavior hint + optional keycap, Tier 3 mono path/filename
//!   overflow or live dynamic readout). Zero GUI dependencies (`String`).
//! - [`TooltipPlacement`] and [`place_tooltip`]: pure element-anchored geometry with
//!   auto-flip to the opposite side and viewport safety clamping (`gap = 6px`, `margin = 8px`).
//! - [`TooltipWarmup`]: pure deterministic state machine (`Idle`, `WaitingCold(450ms)`,
//!   `Open`, `Cooldown(600ms)`, `WaitingWarm(100ms)`, `WaitingFocus(200ms)`).
//! - [`TooltipVisuals`]: Precision Studio opaque tooltip surface (`tooltip_bg`,
//!   `tooltip_border`, `tooltip_text`, 76% hint ink, keycap colours, `RADII.sm`,
//!   `shadows.md`, `max_width = 260px` / `320px` mono).
//! - [`TooltipPresses`]: pointer press & held-button suppression guard.
//! - [`TOOLTIP_SITES`]: explicit inventory of views that attach tooltips, verified by
//!   the GPUI adapter's inventory guard test.

use std::time::Duration;

use crate::theme::{Rgba, Shadow, ThemeTokens, MOTION, RADII, TYPOGRAPHY};

/// Initial cold pointer rest delay before the first tooltip opens (`450ms`).
pub const TOOLTIP_COLD_DELAY: Duration = MOTION.delays.tooltip_cold;

/// Backward-compatible alias for the cold tooltip delay (`450ms`).
pub const TOOLTIP_SHOW_DELAY: Duration = TOOLTIP_COLD_DELAY;

/// Rapid warm handoff delay when moving across tooltipped controls (`100ms`).
pub const TOOLTIP_WARM_DELAY: Duration = MOTION.delays.tooltip_warm;

/// Grace period after leaving the last open tooltip before cooling back to cold (`600ms`).
pub const TOOLTIP_COOLDOWN: Duration = MOTION.delays.tooltip_cooldown;

/// Keyboard `:focus-visible` reveal delay (`200ms`).
pub const TOOLTIP_FOCUS_DELAY: Duration = MOTION.delays.tooltip_focus;

/// Cold reveal animation duration (`90ms ease-out`).
pub const TOOLTIP_ENTER_DURATION: Duration = MOTION.durations.tooltip_enter;

/// Warm swap fade and normal pointer-leave exit duration (`70ms`).
pub const TOOLTIP_EXIT_DURATION: Duration = MOTION.durations.tooltip_exit;

/// Directional reveal slide distance along the placement axis (`3px`).
pub const TOOLTIP_SLIDE_DISTANCE: f32 = MOTION.distances.tooltip_slide_y;

/// Default gap between the trigger element's edge and the tooltip edge (`6px`).
pub const TOOLTIP_ANCHOR_GAP: f32 = 6.0;

/// Minimum distance kept between the tooltip and all four viewport edges (`8px`).
pub const TOOLTIP_VIEWPORT_MARGIN: f32 = 8.0;

/// Maximum width for Tier 1 and Tier 2 tooltips (`260px`).
pub const TOOLTIP_MAX_WIDTH: f32 = 260.0;

/// Maximum width for Tier 3 mono path/filename overflow tooltips (`320px`).
pub const TOOLTIP_MONO_MAX_WIDTH: f32 = 320.0;

/// Structured content of a tooltip across all three Precision Studio tiers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TooltipContent {
    /// Primary action label (Tier 1/2, `<= 28` chars) or overflow/live readout (Tier 3).
    pub label: String,
    /// Optional 1-line behavior hint (Tier 2, `<= 76` chars).
    pub hint: Option<String>,
    /// Optional shortcut keycap text (`"F"`, `"Esc"`, `"Ctrl K"`, etc.).
    pub shortcut: Option<String>,
    /// Renders `label` in JetBrains Mono up to `320px` wide (Tier 3 truncated paths/names).
    pub mono_overflow: bool,
}

impl TooltipContent {
    /// Tier 1: concise label only.
    pub fn tier1(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            hint: None,
            shortcut: None,
            mono_overflow: false,
        }
    }

    /// Tier 1: concise label paired with a shortcut keycap.
    pub fn with_shortcut(label: impl Into<String>, shortcut: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            hint: None,
            shortcut: Some(shortcut.into()),
            mono_overflow: false,
        }
    }

    /// Tier 2: concise label with a 1-line behavior hint.
    pub fn tier2(label: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            hint: Some(hint.into()),
            shortcut: None,
            mono_overflow: false,
        }
    }

    /// Tier 2: concise label, 1-line behavior hint, and a shortcut keycap.
    pub fn tier2_with_shortcut(
        label: impl Into<String>,
        hint: impl Into<String>,
        shortcut: impl Into<String>,
    ) -> Self {
        Self {
            label: label.into(),
            hint: Some(hint.into()),
            shortcut: Some(shortcut.into()),
            mono_overflow: false,
        }
    }

    /// Tier 3: monospace overflow readout for truncated paths or file names (`max_width = 320px`).
    pub fn mono(value: impl Into<String>) -> Self {
        Self {
            label: value.into(),
            hint: None,
            shortcut: None,
            mono_overflow: true,
        }
    }

    /// Tier 3: live dynamic state or slider drag readout with an optional hint.
    pub fn live(label: impl Into<String>, hint: Option<String>) -> Self {
        Self {
            label: label.into(),
            hint,
            shortcut: None,
            mono_overflow: false,
        }
    }

    /// Attaches a Tier 2 behavior hint.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Attaches a shortcut keycap badge.
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// Marks this tooltip as Tier 3 mono path/filename overflow (`320px` max width).
    pub fn mono_overflow(mut self, mono_overflow: bool) -> Self {
        self.mono_overflow = mono_overflow;
        self
    }

    /// Whether the tooltip has no visible label and should be suppressed.
    pub fn is_empty(&self) -> bool {
        tooltip_text(&self.label).is_none()
    }

    /// Non-empty behavior hint, if any.
    pub fn visible_hint(&self) -> Option<&str> {
        self.hint.as_deref().and_then(tooltip_text)
    }

    /// Non-empty shortcut keycap text, if any.
    pub fn visible_shortcut(&self) -> Option<&str> {
        self.shortcut.as_deref().and_then(tooltip_text)
    }

    /// Whether this tooltip uses the two-row Tier 2 layout.
    pub fn has_hint(&self) -> bool {
        self.visible_hint().is_some()
    }
}

impl From<String> for TooltipContent {
    fn from(label: String) -> Self {
        Self::tier1(label)
    }
}

impl From<&str> for TooltipContent {
    fn from(label: &str) -> Self {
        Self::tier1(label)
    }
}

/// Preferred side of the trigger element where a tooltip anchors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TooltipPlacement {
    Top,
    #[default]
    Bottom,
    Left,
    Right,
}

impl TooltipPlacement {
    /// Opposite side along the same axis, used when the preferred side overflows the viewport.
    pub const fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// Initial `(dx, dy)` offset for the cold reveal slide away from the trigger (`3px -> 0px`).
    pub const fn slide_offset(self, distance: f32) -> (f32, f32) {
        match self {
            Self::Bottom => (0.0, -distance),
            Self::Top => (0.0, distance),
            Self::Right => (-distance, 0.0),
            Self::Left => (distance, 0.0),
        }
    }
}

/// Pure rectangle in logical CSS pixels used for tooltip placement math.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TooltipRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl TooltipRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> f32 {
        self.x + self.width
    }

    pub const fn bottom(self) -> f32 {
        self.y + self.height
    }
}

/// Pure width/height in logical CSS pixels of a measured tooltip panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TooltipSize {
    pub width: f32,
    pub height: f32,
}

impl TooltipSize {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Final anchored origin and resolved side returned by [`place_tooltip`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedTooltip {
    pub x: f32,
    pub y: f32,
    pub side: TooltipPlacement,
}

/// Anchors a tooltip of `tooltip_size` beside `trigger_rect` inside `viewport`.
///
/// Places the panel `gap` pixels clear of the trigger on `preferred`. If the primary axis
/// violates the `margin` inset on `viewport`, flips to `preferred.opposite()` when the
/// opposite side fits better, then clamps both axes within `[viewport + margin, viewport - margin]`.
pub fn place_tooltip(
    trigger_rect: TooltipRect,
    tooltip_size: TooltipSize,
    viewport: TooltipRect,
    preferred: TooltipPlacement,
    gap: f32,
    margin: f32,
) -> PlacedTooltip {
    let min_x = viewport.x + margin;
    let max_x = (viewport.right() - margin - tooltip_size.width).max(min_x);
    let min_y = viewport.y + margin;
    let max_y = (viewport.bottom() - margin - tooltip_size.height).max(min_y);

    let fits = |side: TooltipPlacement| -> bool {
        match side {
            TooltipPlacement::Top => trigger_rect.y - gap - tooltip_size.height >= min_y,
            TooltipPlacement::Bottom => {
                trigger_rect.bottom() + gap + tooltip_size.height <= viewport.bottom() - margin
            }
            TooltipPlacement::Left => trigger_rect.x - gap - tooltip_size.width >= min_x,
            TooltipPlacement::Right => {
                trigger_rect.right() + gap + tooltip_size.width <= viewport.right() - margin
            }
        }
    };

    let available_space = |side: TooltipPlacement| -> f32 {
        match side {
            TooltipPlacement::Top => trigger_rect.y - gap - min_y,
            TooltipPlacement::Bottom => {
                (viewport.bottom() - margin) - (trigger_rect.bottom() + gap)
            }
            TooltipPlacement::Left => trigger_rect.x - gap - min_x,
            TooltipPlacement::Right => (viewport.right() - margin) - (trigger_rect.right() + gap),
        }
    };

    let side = if fits(preferred) {
        preferred
    } else {
        let opposite = preferred.opposite();
        if fits(opposite) || available_space(opposite) > available_space(preferred) {
            opposite
        } else {
            preferred
        }
    };

    let (raw_x, raw_y) = match side {
        TooltipPlacement::Top => (
            trigger_rect.x + (trigger_rect.width - tooltip_size.width) * 0.5,
            trigger_rect.y - gap - tooltip_size.height,
        ),
        TooltipPlacement::Bottom => (
            trigger_rect.x + (trigger_rect.width - tooltip_size.width) * 0.5,
            trigger_rect.bottom() + gap,
        ),
        TooltipPlacement::Left => (
            trigger_rect.x - gap - tooltip_size.width,
            trigger_rect.y + (trigger_rect.height - tooltip_size.height) * 0.5,
        ),
        TooltipPlacement::Right => (
            trigger_rect.right() + gap,
            trigger_rect.y + (trigger_rect.height - tooltip_size.height) * 0.5,
        ),
    };

    PlacedTooltip {
        x: raw_x.clamp(min_x, max_x),
        y: raw_y.clamp(min_y, max_y),
        side,
    }
}

/// Phase of the pure [`TooltipWarmup`] state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TooltipWarmupState {
    /// No tooltip active or warm; next hover waits `450ms`.
    #[default]
    Idle,
    /// Pointer resting on `target` from a cold state (`450ms`).
    WaitingCold { target: u64, since: Duration },
    /// Tooltip for `target` is currently open.
    Open {
        target: u64,
        warm_swap: bool,
        opened_at: Duration,
    },
    /// Pointer left an open tooltip; another hover within `600ms` enters `WaitingWarm(100ms)`.
    Cooldown { since: Duration },
    /// Rapid handoff to `target` while warm (`100ms`). `previous` is kept when moving directly
    /// from an open tooltip onto another control so the swap happens cleanly without flicker.
    WaitingWarm {
        target: u64,
        since: Duration,
        previous: Option<u64>,
    },
    /// Keyboard `:focus-visible` arrival on `target` (`200ms`).
    WaitingFocus { target: u64, since: Duration },
}

/// Pure deterministic tooltip timing and warmup state machine.
///
/// Takes synthetic `Duration` timestamps (`now`) so every transition (`450ms` cold,
/// `100ms` warm, `600ms` cooldown, `200ms` keyboard focus, `0ms` instant dismiss) is
/// unit-tested without wall-clock sleeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooltipWarmup {
    state: TooltipWarmupState,
    cold_delay: Duration,
    warm_delay: Duration,
    cooldown_delay: Duration,
    focus_delay: Duration,
}

impl Default for TooltipWarmup {
    fn default() -> Self {
        Self::new()
    }
}

impl TooltipWarmup {
    pub const fn new() -> Self {
        Self {
            state: TooltipWarmupState::Idle,
            cold_delay: TOOLTIP_COLD_DELAY,
            warm_delay: TOOLTIP_WARM_DELAY,
            cooldown_delay: TOOLTIP_COOLDOWN,
            focus_delay: TOOLTIP_FOCUS_DELAY,
        }
    }

    pub const fn state(&self) -> TooltipWarmupState {
        self.state
    }

    /// The target whose tooltip is currently visible (either open or held during a direct
    /// warm handoff onto another element).
    pub const fn visible_target(&self) -> Option<u64> {
        match self.state {
            TooltipWarmupState::Open { target, .. } => Some(target),
            TooltipWarmupState::WaitingWarm { previous, .. } => previous,
            _ => None,
        }
    }

    /// The target currently waiting for a delay timer to expire.
    pub const fn waiting_target(&self) -> Option<u64> {
        match self.state {
            TooltipWarmupState::WaitingCold { target, .. }
            | TooltipWarmupState::WaitingWarm { target, .. }
            | TooltipWarmupState::WaitingFocus { target, .. } => Some(target),
            _ => None,
        }
    }

    /// Whether the currently open tooltip arrived via a warm handoff (`0px` slide, `70ms` fade).
    pub const fn is_warm_swap(&self) -> bool {
        matches!(
            self.state,
            TooltipWarmupState::Open {
                warm_swap: true,
                ..
            }
        )
    }

    /// Advances expired `Cooldown` back to `Idle` at `now`.
    fn expire_cooldown(&mut self, now: Duration) {
        if let TooltipWarmupState::Cooldown { since } = self.state {
            if now.saturating_sub(since) >= self.cooldown_delay {
                self.state = TooltipWarmupState::Idle;
            }
        }
    }

    /// Pointer entered (or moved freely onto) `target` at `now`.
    ///
    /// Returns `Some(delay)` when a new wait timer should be armed, or `None` if `target`
    /// is already open or already waiting.
    pub fn pointer_enter(&mut self, target: u64, now: Duration) -> Option<Duration> {
        self.expire_cooldown(now);
        match self.state {
            TooltipWarmupState::Open {
                target: current, ..
            } if current == target => None,
            TooltipWarmupState::WaitingCold {
                target: current, ..
            }
            | TooltipWarmupState::WaitingWarm {
                target: current, ..
            } if current == target => None,
            TooltipWarmupState::Open {
                target: previous, ..
            } => {
                self.state = TooltipWarmupState::WaitingWarm {
                    target,
                    since: now,
                    previous: Some(previous),
                };
                Some(self.warm_delay)
            }
            TooltipWarmupState::Cooldown { .. } => {
                self.state = TooltipWarmupState::WaitingWarm {
                    target,
                    since: now,
                    previous: None,
                };
                Some(self.warm_delay)
            }
            TooltipWarmupState::WaitingWarm { previous, .. } => {
                self.state = TooltipWarmupState::WaitingWarm {
                    target,
                    since: now,
                    previous,
                };
                Some(self.warm_delay)
            }
            TooltipWarmupState::Idle
            | TooltipWarmupState::WaitingCold { .. }
            | TooltipWarmupState::WaitingFocus { .. } => {
                self.state = TooltipWarmupState::WaitingCold { target, since: now };
                Some(self.cold_delay)
            }
        }
    }

    /// Pointer entered `target` with a custom remaining cold delay (used when a drag started
    /// elsewhere and released before the cold delay expired).
    pub fn pointer_enter_with_delay(
        &mut self,
        target: u64,
        now: Duration,
        remaining: Duration,
    ) -> Option<Duration> {
        self.expire_cooldown(now);
        match self.state {
            TooltipWarmupState::Open {
                target: current, ..
            } if current == target => None,
            TooltipWarmupState::WaitingCold {
                target: current, ..
            }
            | TooltipWarmupState::WaitingWarm {
                target: current, ..
            } if current == target => None,
            _ => {
                let elapsed = self.cold_delay.saturating_sub(remaining);
                self.state = TooltipWarmupState::WaitingCold {
                    target,
                    since: now.saturating_sub(elapsed),
                };
                Some(remaining)
            }
        }
    }

    /// Keyboard `:focus-visible` landed on `target` at `now` (`200ms` delay).
    ///
    /// Returns `Some(200ms)` when a focus wait begins, or `None` if already open/waiting on `target`.
    pub fn focus_enter(&mut self, target: u64, now: Duration) -> Option<Duration> {
        match self.state {
            TooltipWarmupState::Open {
                target: current, ..
            }
            | TooltipWarmupState::WaitingFocus {
                target: current, ..
            } if current == target => None,
            _ => {
                self.state = TooltipWarmupState::WaitingFocus { target, since: now };
                Some(self.focus_delay)
            }
        }
    }

    /// Opens `target` immediately (Tier 3 live slider drag readout).
    pub fn open_live(&mut self, target: u64, now: Duration) {
        let already_open = matches!(
            self.state,
            TooltipWarmupState::Open { target: current, .. } if current == target
        );
        if !already_open {
            self.state = TooltipWarmupState::Open {
                target,
                warm_swap: true,
                opened_at: now,
            };
        }
    }

    /// Pointer left the hovered control cleanly at `now`.
    ///
    /// Returns `true` if a visible tooltip just closed (entering `Cooldown(600ms)` and
    /// starting the normal `70ms` exit fade).
    pub fn pointer_leave(&mut self, now: Duration) -> bool {
        match self.state {
            TooltipWarmupState::Open { .. }
            | TooltipWarmupState::WaitingWarm {
                previous: Some(_), ..
            } => {
                self.state = TooltipWarmupState::Cooldown { since: now };
                true
            }
            TooltipWarmupState::WaitingWarm { previous: None, .. } => {
                self.state = TooltipWarmupState::Cooldown { since: now };
                false
            }
            TooltipWarmupState::WaitingCold { .. } => {
                self.state = TooltipWarmupState::Idle;
                false
            }
            TooltipWarmupState::Idle
            | TooltipWarmupState::Cooldown { .. }
            | TooltipWarmupState::WaitingFocus { .. } => {
                self.expire_cooldown(now);
                false
            }
        }
    }

    /// Instant `0ms` dismiss on `pointerdown`, `wheel`, `keydown`, `blur`, unmount, or `inert`.
    ///
    /// Always transitions directly to `Idle` (cools warmup so the next hover waits `450ms`).
    pub fn dismiss_instant(&mut self) -> bool {
        let was_visible = self.visible_target().is_some();
        self.state = TooltipWarmupState::Idle;
        was_visible
    }

    /// Advances timers at `now`.
    ///
    /// Returns `Some(target)` if a waiting tooltip transitioned to `Open` on this tick.
    pub fn tick(&mut self, now: Duration) -> Option<u64> {
        match self.state {
            TooltipWarmupState::WaitingCold { target, since } => {
                if now.saturating_sub(since) >= self.cold_delay {
                    self.state = TooltipWarmupState::Open {
                        target,
                        warm_swap: false,
                        opened_at: now,
                    };
                    Some(target)
                } else {
                    None
                }
            }
            TooltipWarmupState::WaitingWarm { target, since, .. } => {
                if now.saturating_sub(since) >= self.warm_delay {
                    self.state = TooltipWarmupState::Open {
                        target,
                        warm_swap: true,
                        opened_at: now,
                    };
                    Some(target)
                } else {
                    None
                }
            }
            TooltipWarmupState::WaitingFocus { target, since } => {
                if now.saturating_sub(since) >= self.focus_delay {
                    self.state = TooltipWarmupState::Open {
                        target,
                        warm_swap: false,
                        opened_at: now,
                    };
                    Some(target)
                } else {
                    None
                }
            }
            TooltipWarmupState::Cooldown { since } => {
                if now.saturating_sub(since) >= self.cooldown_delay {
                    self.state = TooltipWarmupState::Idle;
                }
                None
            }
            TooltipWarmupState::Idle | TooltipWarmupState::Open { .. } => None,
        }
    }
}

/// Colours and measures of a Precision Studio tooltip. Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TooltipVisuals {
    /// `tooltip_bg`: opaque dark high-contrast surface.
    pub background: Rgba,
    /// `tooltip_border`: crisp 1px rim.
    pub border: Rgba,
    pub border_width: f32,
    /// `tooltip_text`: primary label ink.
    pub text: Rgba,
    /// `tooltip_text` at 76% alpha for Tier 2 behavior hints.
    pub hint_text: Rgba,
    /// Shortcut keycap background (`rgba(255, 255, 255, 0.10)`).
    pub kbd_bg: Rgba,
    /// Shortcut keycap border (`rgba(255, 255, 255, 0.16)`).
    pub kbd_border: Rgba,
    /// Shortcut keycap text (`tooltip_text` at 90% alpha).
    pub kbd_text: Rgba,
    /// `shadows.md` of the active theme (stripped when `opacity < 1.0`).
    pub shadows: &'static [Shadow],
    /// `RADII.sm` (6).
    pub radius: f32,
    /// Tier 1 horizontal and vertical padding (`8px`, `5px`).
    pub padding_x: f32,
    pub padding_y: f32,
    /// Tier 2 horizontal and vertical padding (`9px`, `6px`).
    pub tier2_padding_x: f32,
    pub tier2_padding_y: f32,
    /// Gap between label and keycap (`8px`).
    pub kbd_gap: f32,
    /// Gap between Tier 2 title row and behavior hint row (`2px`).
    pub row_gap: f32,
    /// Tier 1 label: Inter `12 / 16` at weight `500`.
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: f32,
    /// Tier 2 label weight (`600`).
    pub tier2_font_weight: f32,
    /// Tier 2 behavior hint: Inter `11.5 / 16` at weight `400`.
    pub hint_font_size: f32,
    pub hint_line_height: f32,
    pub hint_font_weight: f32,
    /// Tier 3 mono overflow: JetBrains Mono `11.5 / 16` at weight `400`.
    pub mono_font_size: f32,
    pub mono_line_height: f32,
    pub mono_font_weight: f32,
    /// Shortcut keycap: JetBrains Mono `11 / 14` weight `500`, height `18`, px `5`, radius `4`.
    pub kbd_font_size: f32,
    pub kbd_line_height: f32,
    pub kbd_font_weight: f32,
    pub kbd_height: f32,
    pub kbd_padding_x: f32,
    pub kbd_radius: f32,
    /// Maximum width for Tiers 1 & 2 (`260px`).
    pub max_width: f32,
    /// Maximum width for Tier 3 mono overflow (`320px`).
    pub mono_max_width: f32,
    /// Gap between trigger edge and tooltip edge (`6px`).
    pub anchor_gap: f32,
    /// Viewport safety clamping margin (`8px`).
    pub viewport_margin: f32,
}

impl TooltipVisuals {
    /// Maximum width for a tooltip with or without `mono_overflow`.
    pub const fn max_width_for(&self, mono_overflow: bool) -> f32 {
        if mono_overflow {
            self.mono_max_width
        } else {
            self.max_width
        }
    }

    /// Horizontal and vertical padding for Tier 1 (`has_hint = false`) or Tier 2 (`has_hint = true`).
    pub const fn padding_for(&self, has_hint: bool) -> (f32, f32) {
        if has_hint {
            (self.tier2_padding_x, self.tier2_padding_y)
        } else {
            (self.padding_x, self.padding_y)
        }
    }

    /// The widest line of text that fits a Tier 1 tooltip.
    pub fn max_text_width(&self) -> f32 {
        self.max_width - 2.0 * (self.padding_x + self.border_width)
    }

    /// The width of a Tier 1 tooltip whose text is `text_width` wide on one line: as wide
    /// as its text until [`Self::max_width`].
    pub fn width_for(&self, text_width: f32) -> f32 {
        self.width_for_content(text_width, false, false)
    }

    /// The width of any tooltip tier given its single-line `content_width`.
    pub fn width_for_content(
        &self,
        content_width: f32,
        has_hint: bool,
        mono_overflow: bool,
    ) -> f32 {
        let (pad_x, _) = self.padding_for(has_hint);
        let chrome = 2.0 * (pad_x + self.border_width);
        let max_w = self.max_width_for(mono_overflow);
        (content_width.max(0.0).ceil() + chrome).min(max_w)
    }
}

pub fn tooltip_visuals(tokens: &ThemeTokens) -> TooltipVisuals {
    let roles = &tokens.roles;
    TooltipVisuals {
        background: roles.tooltip_bg,
        border: roles.tooltip_border,
        border_width: 1.0,
        text: roles.tooltip_text,
        hint_text: roles.tooltip_text.with_alpha_percent(76),
        kbd_bg: Rgba::hex(0xffffff).with_alpha_percent(10),
        kbd_border: Rgba::hex(0xffffff).with_alpha_percent(16),
        kbd_text: roles.tooltip_text.with_alpha_percent(90),
        shadows: tokens.shadows.md,
        radius: RADII.sm,
        padding_x: 8.0,
        padding_y: 5.0,
        tier2_padding_x: 9.0,
        tier2_padding_y: 6.0,
        kbd_gap: 8.0,
        row_gap: 2.0,
        font_size: TYPOGRAPHY.label_sm.size,
        line_height: TYPOGRAPHY.label_sm.line_height_px(),
        font_weight: TYPOGRAPHY.weight_medium,
        tier2_font_weight: TYPOGRAPHY.weight_semibold,
        hint_font_size: 11.5,
        hint_line_height: 16.0,
        hint_font_weight: 400.0,
        mono_font_size: 11.5,
        mono_line_height: 16.0,
        mono_font_weight: 400.0,
        kbd_font_size: TYPOGRAPHY.label_xs.size,
        kbd_line_height: TYPOGRAPHY.label_xs.line_height_px(),
        kbd_font_weight: TYPOGRAPHY.weight_medium,
        kbd_height: 18.0,
        kbd_padding_x: 5.0,
        kbd_radius: RADII.xs,
        max_width: TOOLTIP_MAX_WIDTH,
        mono_max_width: TOOLTIP_MONO_MAX_WIDTH,
        anchor_gap: TOOLTIP_ANCHOR_GAP,
        viewport_margin: TOOLTIP_VIEWPORT_MARGIN,
    }
}

/// The text of a tooltip as an element shows it: none for an empty/whitespace-only string.
pub fn tooltip_text(text: &str) -> Option<&str> {
    (!text.trim().is_empty()).then_some(text)
}

/// The presses of the pointer on elements with a tooltip, for one pointer.
///
/// A press takes a tooltip away — both an open one and one waiting for its delay — and
/// none shows while a button is held (except explicit Tier 3 live drag readouts).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TooltipPresses {
    count: u64,
    held: bool,
}

/// What an element with a tooltip remembers of [`TooltipPresses`] when it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooltipMark(u64);

impl TooltipPresses {
    /// A button of the pointer, any of them, went down.
    pub fn press(&mut self) {
        self.count = self.count.wrapping_add(1);
        self.held = true;
    }

    /// The pointer moved, with a button held or with none. A release alone changes nothing:
    /// tooltips stay away until the pointer has moved freely again.
    pub fn pointer_moved(&mut self, button_held: bool) {
        self.held = button_held;
    }

    /// Whether any pointer button is currently considered held.
    pub fn is_held(&self) -> bool {
        self.held
    }

    /// The mark of an element that is drawn now.
    pub fn mark(&self) -> TooltipMark {
        TooltipMark(self.count)
    }

    /// Whether the tooltip of an element drawn at `mark` may show: no button is held
    /// and no press has happened since the element was drawn.
    pub fn allows(&self, mark: TooltipMark) -> bool {
        !self.held && mark.0 == self.count
    }
}

/// What a registered tooltip site displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooltipText {
    /// One or more locale keys (multiple when the label follows dynamic toggle state).
    Keys(&'static [&'static str]),
    /// Dynamic library data (file name, scan root path, media group key, live readout).
    Data(&'static str),
}

/// One tooltip site in the GPUI interface (`docs/design/tooltips.md` §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooltipSite {
    /// Source file below `media_tagger_gpui/src`.
    pub gpui: &'static str,
    /// Human-readable control identifier unique within `gpui`.
    pub control: &'static str,
    /// Label keys or library data description.
    pub text: TooltipText,
    /// Optional Tier 2 behavior hint locale key.
    pub hint: Option<&'static str>,
    /// Preferred placement side.
    pub placement: TooltipPlacement,
    /// Tooltip tier (`1`, `2`, or `3`).
    pub tier: u8,
}

const fn site(
    gpui: &'static str,
    control: &'static str,
    text: TooltipText,
    hint: Option<&'static str>,
    placement: TooltipPlacement,
    tier: u8,
) -> TooltipSite {
    TooltipSite {
        gpui,
        control,
        text,
        hint,
        placement,
        tier,
    }
}

use TooltipPlacement::{Bottom, Left, Right, Top};
use TooltipText::{Data, Keys};

/// Explicit inventory of GPUI views that attach tooltips, ordered by `gpui` path.
///
/// The adapter's guard test (`ui::tooltip::tests::the_views_with_tooltips_are_the_ones_the_inventory_names`)
/// verifies that every listed view attaches a tooltip and that no unlisted view under
/// `src/views/` attaches one without being registered here.
pub const TOOLTIP_SITES: &[TooltipSite] = &[
    // Bulk dock & order board
    site(
        "views/bulk_dock.rs",
        "collapsed-chip",
        Keys(&["tooltips.bulkModeActive"]),
        Some("tooltips.bulkModeActiveHint"),
        Top,
        2,
    ),
    site(
        "views/bulk_dock.rs",
        "collapsed-chip-close",
        Keys(&["bulk.dock.closeMode"]),
        None,
        Top,
        1,
    ),
    site(
        "views/bulk_dock.rs",
        "favorite-toggle",
        Keys(&["tooltips.favoriteSelected", "tooltips.unfavoriteSelected"]),
        Some("tooltips.favoriteSelectedHint"),
        Top,
        2,
    ),
    site(
        "views/bulk_dock.rs",
        "clear-selection",
        Keys(&["bulk.dock.clearSelectionAria"]),
        None,
        Top,
        1,
    ),
    site(
        "views/bulk_dock.rs",
        "select-all",
        Keys(&["bulk.dock.selectAll"]),
        None,
        Top,
        1,
    ),
    site(
        "views/bulk_dock.rs",
        "category-button",
        Keys(&["tooltips.tagCategory"]),
        Some("tooltips.tagCategoryHint"),
        Top,
        2,
    ),
    site(
        "views/bulk_dock.rs",
        "category-option",
        Data("the full label of a category dropdown option"),
        None,
        Right,
        1,
    ),
    site(
        "views/bulk_dock.rs",
        "generate-uuid",
        Keys(&["tooltips.generateGroupKey"]),
        Some("tooltips.generateGroupKeyHint"),
        Top,
        2,
    ),
    site(
        "views/bulk_dock.rs",
        "open-order-board",
        Keys(&["tooltips.openOrderBoard"]),
        Some("tooltips.openOrderBoardHint"),
        Top,
        2,
    ),
    site(
        "views/bulk_dock.rs",
        "order-modal-group-key",
        Data("the key of the media group being ordered"),
        None,
        Top,
        3,
    ),
    site(
        "views/bulk_dock/board.rs",
        "order-tile-name",
        Data("the file name of an order tile"),
        Some("tooltips.orderTileHint"),
        Top,
        3,
    ),
    // Window chrome
    site(
        "views/chrome.rs",
        "window-minimize",
        Keys(&["window.minimize"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/chrome.rs",
        "window-maximize-restore",
        Keys(&["window.restore", "window.maximize"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/chrome.rs",
        "window-close",
        Keys(&["window.close"]),
        None,
        Bottom,
        1,
    ),
    // Gallery header, grid, position & selection
    site(
        "views/gallery.rs",
        "brand-library",
        Keys(&["tooltips.brandLibrary"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/gallery.rs",
        "open-settings",
        Keys(&["tooltips.settings"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/gallery.rs",
        "tile-size-icon",
        Keys(&["controls.tileSize"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/gallery.rs",
        "tile-size-slider",
        Keys(&["tooltips.tileSizeValue"]),
        Some("tooltips.tileSizeHint"),
        Bottom,
        3,
    ),
    site(
        "views/gallery/grid.rs",
        "tile-checkbox",
        Keys(&["tooltips.selectItem", "tooltips.deselectItem"]),
        Some("tooltips.selectItemHint"),
        Top,
        2,
    ),
    site(
        "views/gallery/grid.rs",
        "tile-favorite",
        Keys(&["lightbox.favorite.add", "lightbox.favorite.remove"]),
        None,
        Top,
        1,
    ),
    site(
        "views/gallery/grid.rs",
        "group-plate",
        Keys(&[
            "tooltips.mediaGroupCount",
            "tooltips.mediaGroupCountAtLeast",
        ]),
        Some("tooltips.mediaGroupHint"),
        Top,
        2,
    ),
    site(
        "views/gallery/position.rs",
        "timeline-rail",
        Keys(&["tooltips.jumpToMonth"]),
        Some("tooltips.jumpToMonthHint"),
        Left,
        2,
    ),
    site(
        "views/gallery/selection.rs",
        "bulk-actions-toggle",
        Keys(&["tooltips.bulkSelectionMode"]),
        Some("tooltips.bulkSelectionModeHint"),
        Bottom,
        2,
    ),
    // Lightbox inspector sidebar, stage action rail, and video bar (tooltips.md §6.4)
    site(
        "views/lightbox/sidebar.rs",
        "file-name",
        Data("the file name of the open medium"),
        None,
        Bottom,
        3,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "close-panel",
        Keys(&["tooltips.hideInspector"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "close-lightbox",
        Keys(&["tooltips.closePreview"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "media-group-summary",
        Data("the media group key summary on the collapsed disclosure"),
        None,
        Left,
        3,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "copy-media-group",
        Keys(&[
            "tooltips.copyGroupKey",
            "tooltips.copied",
            "lightbox.copyMediaGroup.unavailable",
        ]),
        Some("tooltips.copyGroupKeyHint"),
        Top,
        2,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "generate-uuid",
        Keys(&["tooltips.generateGroupKey"]),
        Some("tooltips.generateGroupKeyHint"),
        Top,
        2,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "group-order",
        Keys(&["tooltips.groupPosition"]),
        Some("tooltips.groupPositionHint"),
        Top,
        2,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "toggle-all-categories",
        Keys(&[
            "tooltips.collapseAllCategories",
            "tooltips.expandAllCategories",
        ]),
        None,
        Left,
        1,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "info-path",
        Data("the full file path of the open medium"),
        None,
        Left,
        3,
    ),
    site(
        "views/lightbox/sidebar.rs",
        "copy-full-path",
        Keys(&["tooltips.copyFilePath", "tooltips.copied"]),
        Some("tooltips.copyFilePathHint"),
        Left,
        2,
    ),
    site(
        "views/lightbox/stage.rs",
        "favorite-toggle",
        Keys(&["lightbox.favorite.add", "lightbox.favorite.remove"]),
        None,
        Top,
        1,
    ),
    site(
        "views/lightbox/stage.rs",
        "reset-zoom",
        Keys(&["lightbox.resetZoom"]),
        Some("tooltips.resetZoomHint"),
        Top,
        2,
    ),
    site(
        "views/lightbox/stage.rs",
        "prev-item",
        Keys(&["tooltips.previousItem"]),
        None,
        Top,
        1,
    ),
    site(
        "views/lightbox/stage.rs",
        "position-counter",
        Data("dimensions, file size and media kind of the open item"),
        Some("tooltips.positionHint"),
        Top,
        3,
    ),
    site(
        "views/lightbox/stage.rs",
        "next-item",
        Keys(&["tooltips.nextItem"]),
        None,
        Top,
        1,
    ),
    site(
        "views/lightbox/stage.rs",
        "fullscreen-toggle",
        Keys(&["tooltips.fullscreen", "tooltips.exitFullscreen"]),
        None,
        Top,
        1,
    ),
    site(
        "views/lightbox/stage.rs",
        "delete-media",
        Keys(&["tooltips.deleteFromDisk"]),
        Some("tooltips.deleteFromDiskHint"),
        Top,
        2,
    ),
    site(
        "views/lightbox/stage.rs",
        "reopen-panel",
        Keys(&["tooltips.showInspector"]),
        None,
        Left,
        1,
    ),
    site(
        "views/lightbox/stage.rs",
        "floating-close",
        Keys(&["tooltips.closePreview"]),
        None,
        Left,
        1,
    ),
    site(
        "views/lightbox/video.rs",
        "video-play-pause",
        Keys(&[
            "lightbox.videoControls.play",
            "lightbox.videoControls.pause",
        ]),
        None,
        Top,
        1,
    ),
    site(
        "views/lightbox/video.rs",
        "video-mute",
        Keys(&[
            "lightbox.videoControls.mute",
            "lightbox.videoControls.unmute",
        ]),
        None,
        Top,
        1,
    ),
    site(
        "views/lightbox/video.rs",
        "video-volume",
        Keys(&["tooltips.volumeValue"]),
        None,
        Top,
        3,
    ),
    site(
        "views/lightbox/video.rs",
        "video-seek",
        Keys(&["tooltips.seekValue"]),
        Some("tooltips.seekHint"),
        Top,
        3,
    ),
    site(
        "views/lightbox/video.rs",
        "video-speed",
        Keys(&["tooltips.playbackSpeed"]),
        Some("tooltips.playbackSpeedHint"),
        Top,
        2,
    ),
    site(
        "views/lightbox/video.rs",
        "video-fullscreen",
        Keys(&["tooltips.videoFullscreen", "tooltips.exitFullscreen"]),
        None,
        Top,
        1,
    ),
    // Search bar
    site(
        "views/search.rs",
        "syntax-hint",
        Keys(&["tooltips.searchByTags"]),
        Some("tooltips.searchByTagsHint"),
        Bottom,
        2,
    ),
    site(
        "views/search.rs",
        "clear-search",
        Keys(&["tooltips.clearSearch"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/search.rs",
        "run-search",
        Keys(&["tooltips.runSearch"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/search.rs",
        "favorites-only",
        Keys(&[
            "tooltips.showingFavoritesOnly",
            "search.favoritesOnly.label",
        ]),
        Some("tooltips.favoritesOnlyHint"),
        Bottom,
        2,
    ),
    // Settings & Tags (tooltips.md §6.1, §6.5)
    site(
        "views/settings.rs",
        "back-to-library",
        Keys(&["tooltips.backToLibrary"]),
        None,
        Right,
        1,
    ),
    site(
        "views/settings.rs",
        "nav-busy-spinner",
        Keys(&["tooltips.operationRunning"]),
        Some("tooltips.operationRunningHint"),
        Right,
        2,
    ),
    site(
        "views/settings.rs",
        "scan-root-path",
        Data("the path of a scan root"),
        None,
        Top,
        3,
    ),
    site(
        "views/settings.rs",
        "scan-auto-scan",
        Keys(&["tooltips.scanOnStartup"]),
        Some("tooltips.scanOnStartupHint"),
        Top,
        2,
    ),
    site(
        "views/settings.rs",
        "scan-rescan",
        Keys(&["tooltips.rescanFolder"]),
        Some("tooltips.rescanFolderHint"),
        Top,
        2,
    ),
    site(
        "views/settings.rs",
        "scan-remove",
        Keys(&["tooltips.removeFolder"]),
        Some("tooltips.removeFolderHint"),
        Top,
        2,
    ),
    site(
        "views/settings.rs",
        "scan-video-tools",
        Keys(&["tooltips.videoSupport"]),
        Some("tooltips.videoSupportHint"),
        Top,
        2,
    ),
    site(
        "views/settings/duplicates.rs",
        "duplicate-asset-path",
        Data("the full file path of a duplicate asset"),
        None,
        Top,
        3,
    ),
    site(
        "views/settings/duplicates.rs",
        "duplicate-generate-uuid",
        Keys(&["tooltips.generateUuidName"]),
        Some("tooltips.generateUuidNameHint"),
        Top,
        2,
    ),
    site(
        "views/settings/import_export.rs",
        "transfer-export-zip",
        Keys(&["tooltips.exportZip"]),
        Some("tooltips.exportZipHint"),
        Top,
        2,
    ),
    site(
        "views/settings/import_export.rs",
        "transfer-import-file",
        Keys(&["tooltips.importFile"]),
        Some("tooltips.importFileHint"),
        Top,
        2,
    ),
    site(
        "views/settings/import_export.rs",
        "transfer-export-backup",
        Keys(&["tooltips.exportBackup"]),
        Some("tooltips.exportBackupHint"),
        Top,
        2,
    ),
    site(
        "views/settings/import_export.rs",
        "transfer-restore-backup",
        Keys(&["tooltips.restoreBackup"]),
        Some("tooltips.restoreBackupHint"),
        Top,
        2,
    ),
    // Settings → Tags & Categories + Tag Editor (`docs/design/tooltips.md` §6.5)
    site(
        "views/settings/tags.rs",
        "category-rename",
        Keys(&["tooltips.renameCategory"]),
        None,
        Top,
        1,
    ),
    site(
        "views/settings/tags.rs",
        "category-colors",
        Keys(&["tooltips.categoryColors"]),
        Some("tooltips.categoryColorsHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "category-move-up",
        Keys(&["tooltips.moveCategoryUp"]),
        Some("tooltips.moveCategoryHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "category-move-down",
        Keys(&["tooltips.moveCategoryDown"]),
        Some("tooltips.moveCategoryHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "category-delete",
        Keys(&["settings.tags.categories.delete"]),
        Some("tooltips.deleteCategoryHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "filter-clear",
        Keys(&["settings.tags.list.clearFilter"]),
        None,
        Top,
        1,
    ),
    site(
        "views/settings/tags.rs",
        "tag-row-edit",
        Keys(&["settings.tags.list.edit"]),
        None,
        Top,
        1,
    ),
    site(
        "views/settings/tags.rs",
        "tag-row-gallery",
        Keys(&["settings.tags.list.showInGallery"]),
        Some("tooltips.showInGalleryHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-usage-badge",
        Keys(&["tooltips.tagUsageCount"]),
        Some("tooltips.tagUsageHint"),
        Bottom,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-close",
        Keys(&["common.close"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/settings/tags.rs",
        "editor-rename",
        Keys(&["tooltips.renameTag"]),
        Some("tooltips.renameTagHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-color-reset",
        Keys(&["tooltips.defaultThemeColor"]),
        Some("tooltips.defaultThemeColorHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-icon-paste",
        Keys(&["tooltips.pasteIcon"]),
        Some("tooltips.pasteIconHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-icon-choose",
        Keys(&["tooltips.pickIconImage"]),
        Some("tooltips.pickIconImageHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-icon-remove",
        Keys(&["tooltips.removeIcon", "tooltips.noCustomIcon"]),
        None,
        Top,
        1,
    ),
    site(
        "views/settings/tags.rs",
        "editor-advanced",
        Keys(&["tooltips.advancedOptions"]),
        Some("tooltips.advancedOptionsHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-meta-tags",
        Keys(&["settings.tags.editor.metaTags"]),
        Some("tooltips.metaTagsHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-belongs-here",
        Keys(&["settings.tags.editor.members"]),
        Some("tooltips.belongsHereHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-delete",
        Keys(&["settings.tags.editor.deleteTag"]),
        Some("tooltips.deleteTagHint"),
        Top,
        2,
    ),
    site(
        "views/settings/tags.rs",
        "editor-show-in-gallery",
        Keys(&["settings.tags.editor.showInGallery"]),
        Some("tooltips.showInGalleryHint"),
        Top,
        2,
    ),
    // Tag editor chips
    site(
        "views/tag_editor.rs",
        "remove-tag",
        Keys(&["tooltips.removeTag"]),
        None,
        Top,
        1,
    ),
    // Tag list launcher & modal
    site(
        "views/tag_list.rs",
        "open-tag-list",
        Keys(&["tooltips.browseAllTags"]),
        Some("tooltips.browseAllTagsHint"),
        Bottom,
        2,
    ),
    site(
        "views/tag_list.rs",
        "close-tag-list",
        Keys(&["tagList.closeModal"]),
        None,
        Bottom,
        1,
    ),
    site(
        "views/tag_list.rs",
        "tag-chip",
        Keys(&[
            "tagList.tagButtonTitle",
            "tagList.states.included",
            "tagList.states.excluded",
            "tagList.states.inactive",
        ]),
        Some("tooltips.tagListChipHint"),
        Top,
        2,
    ),
    // Onboarding tutorial modal
    site(
        "views/tutorial.rs",
        "play-pause",
        Keys(&["tutorial.play", "tutorial.pause"]),
        None,
        Top,
        1,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        i18n::{I18n, Language, Params},
        theme::{Theme, DARK, LIGHT},
    };

    #[test]
    fn a_tooltip_is_drawn_from_the_tokens_of_its_theme() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let visuals = tooltip_visuals(tokens);
            assert_eq!(visuals.background, tokens.roles.tooltip_bg);
            assert!(visuals.background.is_opaque(), "content shows through");
            assert_eq!(visuals.border, tokens.roles.tooltip_border);
            assert_eq!(visuals.text, tokens.roles.tooltip_text);
            assert_eq!(
                visuals.hint_text,
                tokens.roles.tooltip_text.with_alpha_percent(76)
            );
            assert_eq!(visuals.kbd_bg, Rgba::hex(0xffffff).with_alpha_percent(10));
            assert_eq!(
                visuals.kbd_border,
                Rgba::hex(0xffffff).with_alpha_percent(16)
            );
            assert_eq!(visuals.shadows, tokens.shadows.md);
            assert_eq!(visuals.radius, RADII.sm);
            assert_eq!(visuals.max_width, 260.0);
            assert_eq!(visuals.mono_max_width, 320.0);
            assert_eq!(
                (visuals.font_size, visuals.line_height, visuals.font_weight),
                (12.0, 16.0, TYPOGRAPHY.weight_medium)
            );
            assert_eq!(visuals.tier2_font_weight, TYPOGRAPHY.weight_semibold);
        }
        assert_ne!(
            tooltip_visuals(&LIGHT).background,
            tooltip_visuals(&DARK).background
        );
    }

    #[test]
    fn a_tooltip_is_as_wide_as_its_text_up_to_the_widest() {
        let visuals = tooltip_visuals(&DARK);
        assert_eq!(visuals.width_for(40.2), 41.0 + 18.0);
        assert_eq!(visuals.width_for(0.0), 18.0);
        assert_eq!(visuals.width_for(10_000.0), visuals.max_width);
        assert_eq!(visuals.max_text_width(), visuals.max_width - 18.0);
        assert_eq!(
            visuals.width_for(visuals.max_text_width()),
            visuals.max_width
        );
        assert_eq!(
            visuals.width_for_content(10_000.0, false, true),
            visuals.mono_max_width
        );
        assert_eq!(
            visuals.width_for_content(40.0, true, false),
            40.0 + 2.0 * (visuals.tier2_padding_x + visuals.border_width)
        );
    }

    #[test]
    fn tooltip_content_constructors_and_conversions_work_for_all_three_tiers() {
        let t1 = TooltipContent::from("Fullscreen");
        assert_eq!(t1.label, "Fullscreen");
        assert!(!t1.has_hint());
        assert_eq!(t1.visible_shortcut(), None);
        assert!(!t1.mono_overflow);

        let t1_kbd = TooltipContent::with_shortcut("Fullscreen", "F");
        assert_eq!(t1_kbd.visible_shortcut(), Some("F"));
        assert!(!t1_kbd.has_hint());

        let t2 =
            TooltipContent::tier2_with_shortcut("Search by tags", "Prefix - to exclude", "Ctrl K");
        assert!(t2.has_hint());
        assert_eq!(t2.visible_hint(), Some("Prefix - to exclude"));
        assert_eq!(t2.visible_shortcut(), Some("Ctrl K"));

        let t3_mono = TooltipContent::mono("/media/photos/sample.png");
        assert!(t3_mono.mono_overflow);
        assert!(!t3_mono.is_empty());

        let t3_live = TooltipContent::live("Tile size · 180 px", Some("Ctrl+Wheel".to_owned()));
        assert!(t3_live.has_hint());
        assert!(!t3_live.mono_overflow);

        assert!(TooltipContent::tier1("   ").is_empty());
        assert_eq!(
            TooltipContent::tier1("Label").hint("   ").visible_hint(),
            None
        );
    }

    #[test]
    fn tier2_and_the_builders_keep_label_hint_shortcut_and_mono() {
        let t2 = TooltipContent::tier2("Seek", "Hold to repeat");
        assert_eq!(t2.label, "Seek");
        assert_eq!(t2.visible_hint(), Some("Hold to repeat"));
        assert_eq!(t2.visible_shortcut(), None);
        assert!(t2.has_hint());
        assert!(!t2.is_empty());
        assert!(!t2.mono_overflow);

        let hinted = TooltipContent::tier1("Order").hint("Drag to reorder");
        assert_eq!(hinted.label, "Order");
        assert_eq!(hinted.visible_hint(), Some("Drag to reorder"));
        assert!(!hinted.is_empty());

        let keyed = TooltipContent::tier1("Play").shortcut("Space");
        assert_eq!(keyed.label, "Play");
        assert_eq!(keyed.visible_shortcut(), Some("Space"));
        assert!(!keyed.is_empty());

        let mono = TooltipContent::tier1("name.png").mono_overflow(true);
        assert_eq!(mono.label, "name.png");
        assert!(mono.mono_overflow);
        assert!(!mono.mono_overflow(false).mono_overflow);

        let owned = TooltipContent::from(String::from("Owned label"));
        assert_eq!(owned, TooltipContent::tier1("Owned label"));
        assert_eq!(owned.label, "Owned label");
        assert!(!owned.is_empty());
    }

    #[test]
    fn the_cold_reveal_slides_away_from_the_trigger_along_the_placement_axis() {
        assert_eq!(Bottom.slide_offset(3.0), (0.0, -3.0));
        assert_eq!(Top.slide_offset(3.0), (0.0, 3.0));
        assert_eq!(Right.slide_offset(3.0), (-3.0, 0.0));
        assert_eq!(Left.slide_offset(3.0), (3.0, 0.0));
        // The offset follows the distance, so a settled tooltip (0px) does not move.
        for side in [Top, Bottom, Left, Right] {
            assert_eq!(side.slide_offset(0.0), (0.0, 0.0), "{side:?}");
        }
        assert_eq!(Bottom.slide_offset(1.5), (0.0, -1.5));
        assert_eq!(Left.slide_offset(1.5), (1.5, 0.0));
    }

    #[test]
    fn place_tooltip_keeps_the_preferred_side_until_it_really_overflows() {
        let viewport = TooltipRect::new(0.0, 0.0, 800.0, 600.0);
        let tip = TooltipSize::new(120.0, 30.0);
        let (gap, margin) = (6.0, 8.0);
        let place = |trigger, side| place_tooltip(trigger, tip, viewport, side, gap, margin);

        // Top overflows by a little: 34 - 6 - 30 = -2 < 8, so it flips below the trigger.
        let p = place(TooltipRect::new(380.0, 34.0, 40.0, 28.0), Top);
        assert_eq!((p.side, p.y), (Bottom, 68.0));
        // Top fits with room: 100 - 6 - 30 = 64.
        let p = place(TooltipRect::new(380.0, 100.0, 40.0, 28.0), Top);
        assert_eq!((p.side, p.y), (Top, 64.0));
        // Top fits exactly at the margin: 44 - 6 - 30 = 8.
        let p = place(TooltipRect::new(380.0, 44.0, 40.0, 28.0), Top);
        assert_eq!((p.side, p.y), (Top, 8.0));
        // Top one pixel short of the margin flips.
        let p = place(TooltipRect::new(380.0, 43.0, 40.0, 28.0), Top);
        assert_eq!(p.side, Bottom);

        // Bottom overflows by a little: 566 + 6 + 30 = 602 > 592, so it flips above.
        let p = place(TooltipRect::new(380.0, 538.0, 40.0, 28.0), Bottom);
        assert_eq!((p.side, p.y), (Top, 502.0));
        // Bottom fits with room: 420 + 6 + 30 = 456 <= 592.
        let p = place(TooltipRect::new(380.0, 392.0, 40.0, 28.0), Bottom);
        assert_eq!((p.side, p.y), (Bottom, 426.0));
        // Bottom fits exactly at the margin: 556 + 6 + 30 = 592.
        let p = place(TooltipRect::new(380.0, 528.0, 40.0, 28.0), Bottom);
        assert_eq!((p.side, p.y), (Bottom, 562.0));
        // Bottom one pixel over the margin flips.
        let p = place(TooltipRect::new(380.0, 529.0, 40.0, 28.0), Bottom);
        assert_eq!(p.side, Top);
    }

    #[test]
    fn place_tooltip_left_and_right_flip_at_the_margin() {
        let viewport = TooltipRect::new(0.0, 0.0, 800.0, 600.0);
        let tip = TooltipSize::new(120.0, 30.0);
        let (gap, margin) = (6.0, 8.0);
        let place = |trigger, side| place_tooltip(trigger, tip, viewport, side, gap, margin);

        // Left overflows by a little: 130 - 6 - 120 = 4 < 8, so it flips to the right.
        let p = place(TooltipRect::new(130.0, 280.0, 40.0, 28.0), Left);
        assert_eq!((p.side, p.x), (Right, 176.0));
        // Left fits exactly at the margin: 134 - 6 - 120 = 8.
        let p = place(TooltipRect::new(134.0, 280.0, 40.0, 28.0), Left);
        assert_eq!((p.side, p.x), (Left, 8.0));
        // Left fits with room: 300 - 6 - 120 = 174.
        let p = place(TooltipRect::new(300.0, 280.0, 40.0, 28.0), Left);
        assert_eq!((p.side, p.x), (Left, 174.0));
        // Left one pixel short of the margin flips.
        let p = place(TooltipRect::new(133.0, 280.0, 40.0, 28.0), Left);
        assert_eq!(p.side, Right);

        // Right overflows by a little: 670 + 6 + 120 = 796 > 792, so it flips to the left.
        let p = place(TooltipRect::new(630.0, 280.0, 40.0, 28.0), Right);
        assert_eq!((p.side, p.x), (Left, 504.0));
        // Right fits exactly at the margin: 666 + 6 + 120 = 792.
        let p = place(TooltipRect::new(626.0, 280.0, 40.0, 28.0), Right);
        assert_eq!((p.side, p.x), (Right, 672.0));
        // Right fits with room: 340 + 6 = 346.
        let p = place(TooltipRect::new(300.0, 280.0, 40.0, 28.0), Right);
        assert_eq!((p.side, p.x), (Right, 346.0));
        // Right one pixel over the margin flips.
        let p = place(TooltipRect::new(627.0, 280.0, 40.0, 28.0), Right);
        assert_eq!(p.side, Left);
    }

    #[test]
    fn place_tooltip_takes_the_side_with_more_room_when_neither_fits() {
        // Horizontal: a 180 px panel in a 200 px viewport fits on neither side.
        let wide = TooltipSize::new(180.0, 30.0);
        let narrow_view = TooltipRect::new(0.0, 0.0, 200.0, 600.0);
        let place_x = |x, side| {
            place_tooltip(
                TooltipRect::new(x, 280.0, 40.0, 28.0),
                wide,
                narrow_view,
                side,
                6.0,
                8.0,
            )
            .side
        };
        // Room on the left is 60 - 6 - 8 = 46, on the right 192 - 106 = 86.
        assert_eq!(place_x(60.0, Left), Right);
        assert_eq!(place_x(60.0, Right), Right);
        // Room on the left is 100 - 6 - 8 = 86, on the right 192 - 146 = 46.
        assert_eq!(place_x(100.0, Right), Left);
        assert_eq!(place_x(100.0, Left), Left);
        // Equal room keeps the preferred side: 66 on both.
        assert_eq!(place_x(80.0, Left), Left);
        assert_eq!(place_x(80.0, Right), Right);

        // Vertical: an 80 px panel in a 100 px viewport fits on neither side.
        let tall = TooltipSize::new(120.0, 80.0);
        let short_view = TooltipRect::new(0.0, 0.0, 800.0, 100.0);
        let place_y = |y, side| {
            place_tooltip(
                TooltipRect::new(380.0, y, 40.0, 20.0),
                tall,
                short_view,
                side,
                6.0,
                8.0,
            )
            .side
        };
        // Room above is 30 - 6 - 8 = 16, below 92 - 56 = 36.
        assert_eq!(place_y(30.0, Top), Bottom);
        assert_eq!(place_y(30.0, Bottom), Bottom);
        // Room above is 50 - 6 - 8 = 36, below 92 - 76 = 16.
        assert_eq!(place_y(50.0, Bottom), Top);
        assert_eq!(place_y(50.0, Top), Top);
        // Equal room keeps the preferred side: 26 on both.
        assert_eq!(place_y(40.0, Top), Top);
        assert_eq!(place_y(40.0, Bottom), Bottom);
    }

    #[test]
    fn moving_onto_another_element_restarts_a_cold_wait_and_an_open_target_stays_open() {
        let mut sm = TooltipWarmup::new();
        let ms = Duration::from_millis;

        // A cold wait on 1 is replaced by a fresh cold wait on 2.
        assert_eq!(sm.pointer_enter(1, ms(0)), Some(ms(450)));
        assert_eq!(sm.pointer_enter(2, ms(200)), Some(ms(450)));
        assert_eq!(
            sm.state(),
            TooltipWarmupState::WaitingCold {
                target: 2,
                since: ms(200)
            }
        );
        assert_eq!(sm.tick(ms(649)), None);
        assert_eq!(sm.tick(ms(650)), Some(2));

        // Moving again over the open target arms nothing and keeps it as it opened.
        let open = TooltipWarmupState::Open {
            target: 2,
            warm_swap: false,
            opened_at: ms(650),
        };
        assert_eq!(sm.state(), open);
        assert_eq!(sm.pointer_enter(2, ms(700)), None);
        assert_eq!(sm.state(), open);
    }

    #[test]
    fn the_same_target_never_restarts_a_wait_through_the_delayed_and_focus_entries() {
        let ms = Duration::from_millis;
        let open = |sm: &mut TooltipWarmup| {
            *sm = TooltipWarmup::new();
            sm.pointer_enter(1, ms(0));
            assert_eq!(sm.tick(ms(450)), Some(1));
        };
        let mut sm = TooltipWarmup::new();

        // Open on 1: the same target changes nothing, another one waits.
        open(&mut sm);
        let before = sm.state();
        assert_eq!(sm.pointer_enter_with_delay(1, ms(500), ms(100)), None);
        assert_eq!(sm.focus_enter(1, ms(500)), None);
        assert_eq!(sm.state(), before);
        assert_eq!(sm.focus_enter(2, ms(500)), Some(ms(200)));
        assert_eq!(
            sm.state(),
            TooltipWarmupState::WaitingFocus {
                target: 2,
                since: ms(500)
            }
        );
        open(&mut sm);
        assert_eq!(
            sm.pointer_enter_with_delay(2, ms(500), ms(100)),
            Some(ms(100))
        );
        assert_eq!(
            sm.state(),
            TooltipWarmupState::WaitingCold {
                target: 2,
                since: ms(150)
            }
        );

        // A cold wait on 1: the same target keeps its start, another one gets the delay.
        let mut sm = TooltipWarmup::new();
        sm.pointer_enter(1, ms(0));
        let before = sm.state();
        assert_eq!(sm.pointer_enter_with_delay(1, ms(200), ms(250)), None);
        assert_eq!(sm.state(), before);
        assert_eq!(
            sm.pointer_enter_with_delay(2, ms(200), ms(250)),
            Some(ms(250))
        );
        assert_eq!(
            sm.state(),
            TooltipWarmupState::WaitingCold {
                target: 2,
                since: ms(0)
            }
        );

        // A warm wait on 2 (handed off from 1): the same target keeps it.
        open(&mut sm);
        assert_eq!(sm.pointer_enter(2, ms(500)), Some(ms(100)));
        let before = sm.state();
        assert_eq!(sm.pointer_enter_with_delay(2, ms(520), ms(300)), None);
        assert_eq!(sm.state(), before);

        // A focus wait on 3: the same target keeps it, another one restarts it.
        let mut sm = TooltipWarmup::new();
        assert_eq!(sm.focus_enter(3, ms(0)), Some(ms(200)));
        assert_eq!(sm.focus_enter(3, ms(100)), None);
        assert_eq!(
            sm.state(),
            TooltipWarmupState::WaitingFocus {
                target: 3,
                since: ms(0)
            }
        );
        assert_eq!(sm.focus_enter(4, ms(100)), Some(ms(200)));
    }

    #[test]
    fn the_delays_match_precision_studio_motion_tokens() {
        assert_eq!(TOOLTIP_COLD_DELAY, Duration::from_millis(450));
        assert_eq!(TOOLTIP_SHOW_DELAY, Duration::from_millis(450));
        assert_eq!(TOOLTIP_WARM_DELAY, Duration::from_millis(100));
        assert_eq!(TOOLTIP_COOLDOWN, Duration::from_millis(600));
        assert_eq!(TOOLTIP_FOCUS_DELAY, Duration::from_millis(200));
        assert_eq!(TOOLTIP_ENTER_DURATION, Duration::from_millis(90));
        assert_eq!(TOOLTIP_EXIT_DURATION, Duration::from_millis(70));
    }

    #[test]
    fn place_tooltip_anchors_on_all_four_sides_when_room_is_plentiful() {
        let viewport = TooltipRect::new(0.0, 0.0, 1000.0, 800.0);
        let trigger = TooltipRect::new(400.0, 300.0, 40.0, 32.0);
        let tip = TooltipSize::new(100.0, 28.0);

        let bottom = place_tooltip(trigger, tip, viewport, Bottom, 6.0, 8.0);
        assert_eq!(
            bottom,
            PlacedTooltip {
                x: 370.0,
                y: 338.0,
                side: Bottom
            }
        );

        let top = place_tooltip(trigger, tip, viewport, Top, 6.0, 8.0);
        assert_eq!(
            top,
            PlacedTooltip {
                x: 370.0,
                y: 266.0,
                side: Top
            }
        );

        let left = place_tooltip(trigger, tip, viewport, Left, 6.0, 8.0);
        assert_eq!(
            left,
            PlacedTooltip {
                x: 294.0,
                y: 302.0,
                side: Left
            }
        );

        let right = place_tooltip(trigger, tip, viewport, Right, 6.0, 8.0);
        assert_eq!(
            right,
            PlacedTooltip {
                x: 446.0,
                y: 302.0,
                side: Right
            }
        );
    }

    #[test]
    fn place_tooltip_flips_on_all_four_edges_and_clamps_in_all_four_corners() {
        let viewport = TooltipRect::new(0.0, 0.0, 800.0, 600.0);
        let tip = TooltipSize::new(120.0, 30.0);
        let gap = 6.0;
        let margin = 8.0;

        // Top edge: Top flips to Bottom.
        let near_top = TooltipRect::new(380.0, 10.0, 40.0, 28.0);
        let p = place_tooltip(near_top, tip, viewport, Top, gap, margin);
        assert_eq!(p.side, Bottom);
        assert_eq!(p.y, near_top.bottom() + gap);

        // Bottom edge: Bottom flips to Top.
        let near_bottom = TooltipRect::new(380.0, 565.0, 40.0, 28.0);
        let p = place_tooltip(near_bottom, tip, viewport, Bottom, gap, margin);
        assert_eq!(p.side, Top);
        assert_eq!(p.y, near_bottom.y - gap - tip.height);

        // Left edge: Left flips to Right.
        let near_left = TooltipRect::new(10.0, 280.0, 40.0, 28.0);
        let p = place_tooltip(near_left, tip, viewport, Left, gap, margin);
        assert_eq!(p.side, Right);
        assert_eq!(p.x, near_left.right() + gap);

        // Right edge: Right flips to Left.
        let near_right = TooltipRect::new(750.0, 280.0, 40.0, 28.0);
        let p = place_tooltip(near_right, tip, viewport, Right, gap, margin);
        assert_eq!(p.side, Left);
        assert_eq!(p.x, near_right.x - gap - tip.width);

        // All four corners stay strictly inside `[margin, viewport - margin]`.
        let corners = [
            (TooltipRect::new(4.0, 4.0, 28.0, 28.0), Top),
            (TooltipRect::new(768.0, 4.0, 28.0, 28.0), Top),
            (TooltipRect::new(4.0, 568.0, 28.0, 28.0), Bottom),
            (TooltipRect::new(768.0, 568.0, 28.0, 28.0), Bottom),
            (TooltipRect::new(4.0, 4.0, 28.0, 28.0), Left),
            (TooltipRect::new(768.0, 568.0, 28.0, 28.0), Right),
        ];
        for (corner, preferred) in corners {
            let placed = place_tooltip(corner, tip, viewport, preferred, gap, margin);
            assert!(
                placed.x >= viewport.x + margin
                    && placed.y >= viewport.y + margin
                    && placed.x + tip.width <= viewport.right() - margin
                    && placed.y + tip.height <= viewport.bottom() - margin,
                "corner {corner:?} preferred {preferred:?} -> {placed:?}"
            );
            assert_eq!(placed.side, preferred.opposite());
        }

        // Offset viewport (rounded window client_inset): clamping honors viewport.x / viewport.y.
        let inset_viewport = TooltipRect::new(10.0, 10.0, 780.0, 580.0);
        let top_left = TooltipRect::new(12.0, 12.0, 28.0, 28.0);
        let placed = place_tooltip(top_left, tip, inset_viewport, Bottom, gap, margin);
        assert_eq!(placed.x, 18.0);
        assert_eq!(placed.y, 46.0);
    }

    #[test]
    fn warmup_state_machine_handles_cold_warm_cooldown_focus_and_instant_dismiss() {
        let mut sm = TooltipWarmup::new();
        let ms = Duration::from_millis;

        assert_eq!(sm.state(), TooltipWarmupState::Idle);
        assert_eq!(sm.visible_target(), None);

        // Cold enter -> 450ms wait.
        assert_eq!(sm.pointer_enter(1, ms(0)), Some(ms(450)));
        assert_eq!(
            sm.state(),
            TooltipWarmupState::WaitingCold {
                target: 1,
                since: ms(0)
            }
        );
        // Re-entering same target does not restart the wait.
        assert_eq!(sm.pointer_enter(1, ms(200)), None);
        assert_eq!(sm.tick(ms(449)), None);
        assert_eq!(sm.visible_target(), None);

        // At 450ms -> Open (cold, warm_swap = false).
        assert_eq!(sm.tick(ms(450)), Some(1));
        assert_eq!(sm.visible_target(), Some(1));
        assert!(!sm.is_warm_swap());

        // Direct handoff to target 2 -> WaitingWarm (100ms), keeping target 1 visible until swap.
        assert_eq!(sm.pointer_enter(2, ms(500)), Some(ms(100)));
        assert_eq!(sm.visible_target(), Some(1));
        assert_eq!(sm.waiting_target(), Some(2));
        assert_eq!(sm.tick(ms(599)), None);
        assert_eq!(sm.tick(ms(600)), Some(2));
        assert_eq!(sm.visible_target(), Some(2));
        assert!(sm.is_warm_swap());

        // Leave -> Cooldown (600ms).
        assert!(sm.pointer_leave(ms(700)));
        assert_eq!(sm.state(), TooltipWarmupState::Cooldown { since: ms(700) });
        assert_eq!(sm.visible_target(), None);

        // Enter target 3 within 600ms cooldown -> WaitingWarm (100ms).
        assert_eq!(sm.pointer_enter(3, ms(1299)), Some(ms(100)));
        assert_eq!(sm.tick(ms(1399)), Some(3));
        assert!(sm.is_warm_swap());

        // Leave and let 600ms cooldown expire -> back to Idle -> next hover is cold (450ms).
        assert!(sm.pointer_leave(ms(1500)));
        assert_eq!(sm.tick(ms(2099)), None);
        assert_eq!(sm.state(), TooltipWarmupState::Cooldown { since: ms(1500) });
        assert_eq!(sm.tick(ms(2100)), None);
        assert_eq!(sm.state(), TooltipWarmupState::Idle);
        assert_eq!(sm.pointer_enter(4, ms(2100)), Some(ms(450)));

        // Instant dismiss cools immediately back to Idle.
        assert_eq!(sm.tick(ms(2550)), Some(4));
        assert!(sm.dismiss_instant());
        assert_eq!(sm.state(), TooltipWarmupState::Idle);
        assert_eq!(sm.pointer_enter(5, ms(2560)), Some(ms(450)));

        // Keyboard focus-visible -> WaitingFocus (200ms).
        assert_eq!(sm.focus_enter(6, ms(3000)), Some(ms(200)));
        assert_eq!(sm.tick(ms(3199)), None);
        assert_eq!(sm.tick(ms(3200)), Some(6));
        assert_eq!(sm.visible_target(), Some(6));
        assert!(sm.dismiss_instant());
        assert_eq!(sm.state(), TooltipWarmupState::Idle);
    }

    #[test]
    fn a_press_makes_the_marks_before_it_stale_for_good() {
        let mut presses = TooltipPresses::default();
        let before = presses.mark();
        assert!(presses.allows(before), "nothing was pressed");

        presses.press();
        assert!(!presses.allows(before));
        presses.pointer_moved(false);
        assert!(!presses.allows(before));
        presses.pointer_moved(false);
        assert!(!presses.allows(before));
    }

    #[test]
    fn an_element_drawn_after_a_press_waits_for_the_pointer_to_move_freely() {
        let mut presses = TooltipPresses::default();
        presses.press();
        let after = presses.mark();
        assert!(!presses.allows(after), "the button is held");
        presses.pointer_moved(true);
        assert!(!presses.allows(after));
        presses.pointer_moved(false);
        assert!(presses.allows(after));

        presses.press();
        assert!(!presses.allows(after));
        let last = presses.mark();
        assert_ne!(last, after);
        presses.pointer_moved(false);
        assert!(presses.allows(last) && !presses.allows(after));
    }

    #[test]
    fn a_drag_that_began_elsewhere_holds_tooltips_back_as_well() {
        let mut presses = TooltipPresses::default();
        let mark = presses.mark();
        presses.pointer_moved(true);
        assert!(!presses.allows(mark));
        assert_eq!(presses.mark(), mark, "a move is no press");
        presses.pointer_moved(false);
        assert!(presses.allows(mark));
    }

    #[test]
    fn an_empty_title_shows_no_tooltip() {
        assert_eq!(tooltip_text(""), None);
        assert_eq!(tooltip_text("  "), None);
        assert_eq!(tooltip_text("a.png"), Some("a.png"));
    }

    #[test]
    fn the_inventory_lists_unique_sorted_gpui_sites() {
        assert!(!TOOLTIP_SITES.is_empty());
        let mut pairs: Vec<(&str, &str)> = TOOLTIP_SITES
            .iter()
            .map(|site| (site.gpui, site.control))
            .collect();
        pairs.sort();
        pairs.dedup();
        assert_eq!(
            pairs.len(),
            TOOLTIP_SITES.len(),
            "a tooltip site (gpui, control) is listed twice"
        );
        let files: Vec<&str> = TOOLTIP_SITES.iter().map(|site| site.gpui).collect();
        let mut sorted = files.clone();
        sorted.sort();
        assert_eq!(files, sorted, "TOOLTIP_SITES must stay sorted by gpui path");
        for site in TOOLTIP_SITES {
            assert!(
                (1..=3).contains(&site.tier),
                "{}/{}: invalid tier {}",
                site.gpui,
                site.control,
                site.tier
            );
        }
    }

    #[test]
    fn every_listed_text_is_a_key_of_the_locale_files() {
        let i18n = I18n::new(Language::default());
        let params = Params::new().with_count(2).with("formattedCount", "2");
        for site in TOOLTIP_SITES {
            if let TooltipText::Keys(keys) = site.text {
                assert!(!keys.is_empty(), "{}/{}: no key", site.gpui, site.control);
                for key in keys {
                    assert!(
                        i18n.resolve(key, &params).is_some(),
                        "{}/{}: {key} is not a text of the locale files",
                        site.gpui,
                        site.control
                    );
                }
            }
            if let Some(hint_key) = site.hint {
                assert!(
                    i18n.resolve(hint_key, &params).is_some(),
                    "{}/{}: hint {hint_key} is not a text of the locale files",
                    site.gpui,
                    site.control
                );
            }
        }
    }

    #[test]
    fn v3_tooltip_locale_keys_respect_character_budgets_in_english() {
        let en = I18n::new(Language::En);
        let params = Params::new()
            .with_count(12)
            .with("formattedCount", "12")
            .with("size", "180")
            .with("percent", "75")
            .with("time", "01:23")
            .with("tag", "cat");

        let labels = [
            "tooltips.brandLibrary",
            "tooltips.settings",
            "tooltips.backToLibrary",
            "tooltips.operationRunning",
            "tooltips.searchByTags",
            "tooltips.clearSearch",
            "tooltips.runSearch",
            "tooltips.browseAllTags",
            "tooltips.showingFavoritesOnly",
            "tooltips.bulkSelectionMode",
            "tooltips.tileSizeValue",
            "tooltips.selectItem",
            "tooltips.deselectItem",
            "tooltips.mediaGroupCount",
            "tooltips.mediaGroupCountAtLeast",
            "tooltips.jumpToMonth",
            "tooltips.bulkModeActive",
            "tooltips.favoriteSelected",
            "tooltips.unfavoriteSelected",
            "tooltips.tagCategory",
            "tooltips.generateGroupKey",
            "tooltips.openOrderBoard",
            "tooltips.showInspector",
            "tooltips.hideInspector",
            "tooltips.closePreview",
            "tooltips.previousItem",
            "tooltips.nextItem",
            "tooltips.deleteFromDisk",
            "tooltips.volumeValue",
            "tooltips.seekValue",
            "tooltips.playbackSpeed",
            "tooltips.videoFullscreen",
            "tooltips.fullscreen",
            "tooltips.exitFullscreen",
            "tooltips.copyGroupKey",
            "tooltips.copied",
            "tooltips.groupPosition",
            "tooltips.collapseAllCategories",
            "tooltips.expandAllCategories",
            "tooltips.removeTag",
            "tooltips.copyFilePath",
            "tooltips.scanOnStartup",
            "tooltips.rescanFolder",
            "tooltips.removeFolder",
            "tooltips.videoSupport",
            "tooltips.renameCategory",
            "tooltips.categoryColors",
            "tooltips.moveCategoryUp",
            "tooltips.moveCategoryDown",
            "tooltips.tagUsageCount",
            "tooltips.renameTag",
            "tooltips.defaultThemeColor",
            "tooltips.pasteIcon",
            "tooltips.pickIconImage",
            "tooltips.removeIcon",
            "tooltips.noCustomIcon",
            "tooltips.advancedOptions",
            "tooltips.generateUuidName",
            "tooltips.exportZip",
            "tooltips.importFile",
            "tooltips.exportBackup",
            "tooltips.restoreBackup",
        ];
        for key in labels {
            let text = en
                .resolve(key, &params)
                .unwrap_or_else(|| panic!("missing locale key {key}"));
            assert!(
                text.chars().count() <= 28,
                "label {key} exceeds 28 chars: {text:?} ({})",
                text.chars().count()
            );
        }

        let hints = [
            "tooltips.operationRunningHint",
            "tooltips.searchByTagsHint",
            "tooltips.browseAllTagsHint",
            "tooltips.favoritesOnlyHint",
            "tooltips.bulkSelectionModeHint",
            "tooltips.tileSizeHint",
            "tooltips.selectItemHint",
            "tooltips.mediaGroupHint",
            "tooltips.jumpToMonthHint",
            "tooltips.tagListChipHint",
            "tooltips.bulkModeActiveHint",
            "tooltips.favoriteSelectedHint",
            "tooltips.tagCategoryHint",
            "tooltips.generateGroupKeyHint",
            "tooltips.openOrderBoardHint",
            "tooltips.orderTileHint",
            "tooltips.resetZoomHint",
            "tooltips.positionHint",
            "tooltips.deleteFromDiskHint",
            "tooltips.seekHint",
            "tooltips.playbackSpeedHint",
            "tooltips.copyGroupKeyHint",
            "tooltips.groupPositionHint",
            "tooltips.copyFilePathHint",
            "tooltips.scanOnStartupHint",
            "tooltips.rescanFolderHint",
            "tooltips.removeFolderHint",
            "tooltips.videoSupportHint",
            "tooltips.categoryColorsHint",
            "tooltips.moveCategoryHint",
            "tooltips.deleteCategoryHint",
            "tooltips.showInGalleryHint",
            "tooltips.tagUsageHint",
            "tooltips.renameTagHint",
            "tooltips.defaultThemeColorHint",
            "tooltips.pasteIconHint",
            "tooltips.pickIconImageHint",
            "tooltips.advancedOptionsHint",
            "tooltips.metaTagsHint",
            "tooltips.belongsHereHint",
            "tooltips.deleteTagHint",
            "tooltips.generateUuidNameHint",
            "tooltips.exportZipHint",
            "tooltips.importFileHint",
            "tooltips.exportBackupHint",
            "tooltips.restoreBackupHint",
        ];
        for key in hints {
            let text = en
                .resolve(key, &params)
                .unwrap_or_else(|| panic!("missing locale key {key}"));
            assert!(
                text.chars().count() <= 76,
                "hint {key} exceeds 76 chars: {text:?} ({})",
                text.chars().count()
            );
        }
    }
}
