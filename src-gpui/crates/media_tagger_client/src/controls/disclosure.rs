//! `Disclosure`: progressive collapsible section (`docs/design/components.md` §4 &
//! `docs/design/motion.md`):
//!
//! - Trigger: `34px`, `RADII.sm` (6 px) on `bg_sidebar` + `1px border_subtle` (or flush
//!   transparent hairline variant for Lightbox Information), `14px` `ChevronRight` rotating
//!   `0° → 90°` in `110ms ease-out`, `label_sm` (`12/16 600`) title, optional right `summary`
//!   (`mono_sm` `11/15 500`, `accent_text` or `text_muted`).
//! - Panel: `opacity 0 → 1` + `translateY(-4px → 0)` in `150ms ease-out` on expand and
//!   `110ms ease-in` on collapse (`0ms` under reduced motion).

use std::time::Duration;

use super::FocusRing;
use crate::{
    overlay::Phase,
    theme::{CubicBezier, Rgba, ThemeTokens, MOTION, RADII, TYPOGRAPHY},
};

/// Visual surface of a disclosure trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DisclosureStyle {
    /// Standard trigger card (`bg_sidebar`, `1px border_subtle`, `RADII.sm` 6 px, `px=10`).
    #[default]
    Surface,
    /// Transparent hairline trigger for Lightbox Information (`transparent`, `RADII.xs` 4 px, `px=6`).
    Flush,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisclosureVisuals {
    pub trigger_height: f32,
    pub trigger_padding_x: f32,
    pub trigger_radius: f32,
    pub trigger_gap: f32,
    pub left_gap: f32,
    pub background: Rgba,
    pub hover_background: Rgba,
    pub border: Rgba,
    pub hover_border: Rgba,
    pub title: Rgba,
    pub title_size: f32,
    pub title_line_height: f32,
    pub title_weight: f32,
    pub chevron_size: f32,
    pub chevron: Rgba,
    pub chevron_open: Rgba,
    pub summary: Rgba,
    pub summary_active: Rgba,
    pub summary_size: f32,
    pub summary_line_height: f32,
    pub summary_weight: f32,
    pub focus_ring: FocusRing,
}

pub fn disclosure_visuals(tokens: &ThemeTokens, style: DisclosureStyle) -> DisclosureVisuals {
    let roles = &tokens.roles;
    let (background, border, hover_border, trigger_padding_x, trigger_radius) = match style {
        DisclosureStyle::Surface => (
            roles.bg_sidebar,
            roles.border_subtle,
            roles.border_default,
            10.0,
            RADII.sm,
        ),
        DisclosureStyle::Flush => (
            Rgba::TRANSPARENT,
            Rgba::TRANSPARENT,
            Rgba::TRANSPARENT,
            6.0,
            RADII.xs,
        ),
    };
    DisclosureVisuals {
        trigger_height: 34.0,
        trigger_padding_x,
        trigger_radius,
        trigger_gap: 8.0,
        left_gap: 6.0,
        background,
        hover_background: roles.bg_hover,
        border,
        hover_border,
        title: roles.text_primary,
        title_size: TYPOGRAPHY.label_sm.size,
        title_line_height: TYPOGRAPHY.label_sm.line_height_px(),
        title_weight: TYPOGRAPHY.weight_semibold,
        chevron_size: 14.0,
        chevron: roles.text_muted,
        chevron_open: roles.text_primary,
        summary: roles.text_muted,
        summary_active: roles.accent_text,
        summary_size: TYPOGRAPHY.mono_sm.size,
        summary_line_height: TYPOGRAPHY.mono_sm.line_height_px(),
        summary_weight: TYPOGRAPHY.weight_medium,
        focus_ring: FocusRing {
            color: roles.accent,
            width: 2.0,
            offset: 2.0,
        },
    }
}

/// Timings, curves and vertical settle distance of a disclosure (`MOTION`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisclosureMotion {
    /// Panel expand duration (`150ms`).
    pub enter: Duration,
    /// Panel collapse duration (`110ms`).
    pub exit: Duration,
    /// Chevron `0° → 90°` rotation duration (`110ms`).
    pub chevron: Duration,
    pub enter_ease: CubicBezier,
    pub exit_ease: CubicBezier,
    /// Panel vertical offset while opening/closing (`4px`: `-4px → 0`).
    pub slide_y: f32,
}

impl DisclosureMotion {
    pub const DEFAULT: Self = Self {
        enter: MOTION.durations.disclosure_enter,
        exit: MOTION.durations.disclosure_exit,
        chevron: MOTION.durations.snappy,
        enter_ease: MOTION.easings.out,
        exit_ease: MOTION.easings.ease_in,
        slide_y: MOTION.distances.popover_slide_y,
    };
}

impl Default for DisclosureMotion {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Transition {
    open: bool,
    generation: u64,
    was_toggled: bool,
    started: Duration,
    from_opacity: f32,
    from_turn: f32,
}

/// Pure clock-driven presence & chevron state machine for a [`Disclosure`].
///
/// Mirrors [`crate::overlay::ModalPresence`]:
/// - starts settled at `open` (`Open` or `Hidden`) with no initial animation;
/// - [`Self::set_open`] starts an enter (`150ms`) or exit (`110ms`) transition and returns
///   `(generation, duration)` for the timer and `hooks::busy_for(Busy::UiTransition, duration)`;
/// - under `reduced_motion`, transitions snap immediately and return `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct DisclosurePresence {
    transition: Transition,
    finished: Option<u64>,
    reduced_motion: bool,
    motion: DisclosureMotion,
}

/// Quarter turn (`90°` clockwise) for `IconName::ChevronRight` when expanded.
pub const CHEVRON_OPEN_TURN: f32 = 0.25;

impl DisclosurePresence {
    /// Creates a disclosure already settled in `open` (`Open` if true, `Hidden` if false).
    pub fn new(open: bool, reduced_motion: bool, now: Duration) -> Self {
        Self {
            transition: Transition {
                open,
                generation: 1,
                was_toggled: false,
                started: now,
                from_opacity: if open { 1.0 } else { 0.0 },
                from_turn: if open { CHEVRON_OPEN_TURN } else { 0.0 },
            },
            finished: Some(1),
            reduced_motion,
            motion: DisclosureMotion::DEFAULT,
        }
    }

    pub fn is_open(&self) -> bool {
        self.transition.open
    }

    pub fn generation(&self) -> u64 {
        self.transition.generation
    }

    pub fn motion(&self) -> DisclosureMotion {
        self.motion
    }

    pub fn phase(&self) -> Phase {
        let current = &self.transition;
        if self.reduced_motion || !current.was_toggled || self.finished == Some(current.generation)
        {
            return if current.open {
                Phase::Open
            } else {
                Phase::Hidden
            };
        }
        if current.open {
            Phase::Opening
        } else {
            Phase::Closing
        }
    }

    /// Whether the panel content should be mounted (`Open`, `Opening`, or `Closing`).
    pub fn is_present(&self) -> bool {
        self.phase() != Phase::Hidden
    }

    /// Duration of the active panel transition, if any.
    pub fn duration(&self) -> Option<Duration> {
        match self.phase() {
            Phase::Opening => Some(self.motion.enter),
            Phase::Closing => Some(self.motion.exit),
            Phase::Open | Phase::Hidden => None,
        }
    }

    /// Expands or collapses the disclosure. Returns `(generation, duration)` when an
    /// animated transition starts, or `None` when unchanged or under reduced motion.
    pub fn set_open(&mut self, open: bool, now: Duration) -> Option<(u64, Duration)> {
        if self.transition.open == open {
            return None;
        }
        let from_opacity = self.opacity(now);
        let from_turn = self.chevron_turn(now);
        self.transition = Transition {
            open,
            generation: self.transition.generation + 1,
            was_toggled: true,
            started: now,
            from_opacity,
            from_turn,
        };
        self.finished = None;
        self.duration()
            .map(|duration| (self.transition.generation, duration))
    }

    /// Ends the transition of `generation`. Returns whether it was the active generation.
    pub fn finish(&mut self, generation: u64) -> bool {
        if generation != self.transition.generation {
            return false;
        }
        self.finished = Some(generation);
        true
    }

    /// Updates reduced motion; any transition in flight snaps immediately.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    /// Panel opacity (`0.0..=1.0`) at `now`.
    pub fn opacity(&self, now: Duration) -> f32 {
        let Some(duration) = self.duration() else {
            return if self.phase() == Phase::Open {
                1.0
            } else {
                0.0
            };
        };
        let current = &self.transition;
        let target = if current.open { 1.0 } else { 0.0 };
        let progress = if duration.is_zero() {
            1.0
        } else {
            now.saturating_sub(current.started).as_secs_f32() / duration.as_secs_f32()
        };
        let curve = if current.open {
            self.motion.enter_ease
        } else {
            self.motion.exit_ease
        };
        let eased = curve.sample(progress);
        (current.from_opacity + (target - current.from_opacity) * eased).clamp(0.0, 1.0)
    }

    /// Panel vertical offset in CSS pixels (`-4px → 0` on enter, `0 → -4px` on exit,
    /// `0` when settled or under reduced motion).
    pub fn offset_y(&self, now: Duration) -> f32 {
        if self.duration().is_none() {
            return 0.0;
        }
        -self.motion.slide_y * (1.0 - self.opacity(now))
    }

    /// Chevron rotation in turns (`0.0` closed → `0.25` [90°] open) over `110ms ease-out`.
    pub fn chevron_turn(&self, now: Duration) -> f32 {
        let target = if self.transition.open {
            CHEVRON_OPEN_TURN
        } else {
            0.0
        };
        if self.duration().is_none() || self.motion.chevron.is_zero() {
            return target;
        }
        let elapsed = now.saturating_sub(self.transition.started);
        if elapsed >= self.motion.chevron {
            return target;
        }
        let progress = elapsed.as_secs_f32() / self.motion.chevron.as_secs_f32();
        let eased = self.motion.enter_ease.sample(progress);
        self.transition.from_turn + (target - self.transition.from_turn) * eased
    }

    /// Whether the active transition (both panel and chevron) has completed at `now`.
    pub fn is_settled(&self, now: Duration) -> bool {
        self.duration().is_none_or(|duration| {
            let total = duration.max(self.motion.chevron);
            now.saturating_sub(self.transition.started) >= total
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn disclosure_visuals_cover_surface_and_flush_variants() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;

            let surface = disclosure_visuals(tokens, DisclosureStyle::Surface);
            assert_eq!(
                (
                    surface.trigger_height,
                    surface.trigger_padding_x,
                    surface.trigger_radius,
                    surface.chevron_size,
                ),
                (34.0, 10.0, RADII.sm, 14.0)
            );
            assert_eq!(
                (
                    surface.background,
                    surface.hover_background,
                    surface.border,
                    surface.hover_border,
                ),
                (
                    roles.bg_sidebar,
                    roles.bg_hover,
                    roles.border_subtle,
                    roles.border_default,
                )
            );
            assert_eq!(
                (surface.summary, surface.summary_active),
                (roles.text_muted, roles.accent_text)
            );
            assert_eq!(
                (surface.summary_size, surface.summary_line_height),
                (11.0, 15.0)
            );

            let flush = disclosure_visuals(tokens, DisclosureStyle::Flush);
            assert_eq!(
                (flush.background, flush.border, flush.hover_border),
                (Rgba::TRANSPARENT, Rgba::TRANSPARENT, Rgba::TRANSPARENT)
            );
            assert_eq!(
                (flush.trigger_padding_x, flush.trigger_radius),
                (6.0, RADII.xs)
            );
        }
    }

    #[test]
    fn disclosure_starts_settled_and_animates_enter_and_exit() {
        let mut d = DisclosurePresence::new(false, false, MS(0));
        assert_eq!(d.phase(), Phase::Hidden);
        assert!(!d.is_present());
        assert_eq!(d.opacity(MS(0)), 0.0);
        assert_eq!(d.offset_y(MS(0)), 0.0);
        assert_eq!(d.chevron_turn(MS(0)), 0.0);
        assert!(d.is_settled(MS(0)));

        // Expand: 150ms ease-out, opacity 0 -> 1, offset_y -4 -> 0, chevron 0 -> 0.25 in 110ms.
        let (gen, dur) = d.set_open(true, MS(10)).expect("animated enter");
        assert_eq!(dur, MS(150));
        assert_eq!(d.phase(), Phase::Opening);
        assert!(d.is_present());
        assert_eq!(d.opacity(MS(10)), 0.0);
        assert_eq!(d.offset_y(MS(10)), -4.0);
        assert_eq!(d.chevron_turn(MS(10)), 0.0);

        let mid_opacity = d.opacity(MS(85));
        assert!(mid_opacity > 0.8, "ease-out decelerates: {mid_opacity}");
        assert!(d.offset_y(MS(85)) > -1.0 && d.offset_y(MS(85)) < 0.0);
        assert_eq!(d.chevron_turn(MS(120)), CHEVRON_OPEN_TURN);
        assert!(!d.is_settled(MS(159)));
        assert!(d.is_settled(MS(160)));

        assert!(d.finish(gen));
        assert_eq!(d.phase(), Phase::Open);
        assert_eq!(d.opacity(MS(200)), 1.0);
        assert_eq!(d.offset_y(MS(200)), 0.0);
        assert_eq!(d.chevron_turn(MS(200)), CHEVRON_OPEN_TURN);

        // Collapse: 110ms ease-in, opacity 1 -> 0, offset_y 0 -> -4, chevron 0.25 -> 0.
        let (gen2, dur2) = d.set_open(false, MS(300)).expect("animated exit");
        assert_eq!(dur2, MS(110));
        assert_eq!(d.phase(), Phase::Closing);
        assert!(d.is_present());
        assert_eq!(d.opacity(MS(300)), 1.0);
        assert!(d.opacity(MS(355)) > 0.5 && d.opacity(MS(355)) < 1.0);
        assert!(d.offset_y(MS(355)) < 0.0 && d.offset_y(MS(355)) > -4.0);
        assert!(d.chevron_turn(MS(355)) > 0.0 && d.chevron_turn(MS(355)) < CHEVRON_OPEN_TURN);

        // Stale finish ignored.
        assert!(!d.finish(gen));
        assert_eq!(d.phase(), Phase::Closing);

        assert!(d.finish(gen2));
        assert_eq!(d.phase(), Phase::Hidden);
        assert!(!d.is_present());
        assert_eq!(d.chevron_turn(MS(500)), 0.0);
    }

    #[test]
    fn is_open_follows_the_target_state() {
        let mut d = DisclosurePresence::new(false, false, MS(0));
        assert!(!d.is_open());
        d.set_open(true, MS(10));
        assert!(d.is_open());
        d.set_open(false, MS(300));
        assert!(!d.is_open());

        let open = DisclosurePresence::new(true, false, MS(0));
        assert!(open.is_open());
    }

    #[test]
    fn set_reduced_motion_applies_to_the_next_transition() {
        let mut d = DisclosurePresence::new(false, false, MS(0));
        d.set_reduced_motion(true);
        assert_eq!(d.set_open(true, MS(10)), None, "snaps with no timer");
        assert_eq!(d.phase(), Phase::Open);
        assert_eq!(d.duration(), None);

        d.set_reduced_motion(false);
        let (_, duration) = d.set_open(false, MS(100)).expect("animated exit again");
        assert_eq!(duration, MS(110));
        assert_eq!(d.phase(), Phase::Closing);
    }

    #[test]
    fn the_chevron_turns_in_proportion_to_the_elapsed_share_of_its_duration() {
        let mut d = DisclosurePresence::new(false, false, MS(0));
        d.set_open(true, MS(0));
        // Halfway through the 110ms turn, ease-out is already past half of the quarter turn.
        let mid = d.chevron_turn(MS(55));
        assert!(
            mid > CHEVRON_OPEN_TURN * 0.5 && mid < CHEVRON_OPEN_TURN,
            "{mid}"
        );
        let early = d.chevron_turn(MS(11));
        assert!(early > 0.0 && early < mid, "{early} vs {mid}");
        let late = d.chevron_turn(MS(99));
        assert!(late > mid && late < CHEVRON_OPEN_TURN, "{late} vs {mid}");
        assert_eq!(d.chevron_turn(MS(110)), CHEVRON_OPEN_TURN);
    }

    #[test]
    fn reduced_motion_snaps_disclosure_with_no_timer() {
        let mut d = DisclosurePresence::new(false, true, MS(0));
        assert_eq!(d.set_open(true, MS(10)), None);
        assert_eq!(d.phase(), Phase::Open);
        assert_eq!(d.opacity(MS(10)), 1.0);
        assert_eq!(d.offset_y(MS(10)), 0.0);
        assert_eq!(d.chevron_turn(MS(10)), CHEVRON_OPEN_TURN);
        assert!(d.is_settled(MS(10)));

        assert_eq!(d.set_open(false, MS(20)), None);
        assert_eq!(d.phase(), Phase::Hidden);
        assert!(!d.is_present());
        assert_eq!(d.chevron_turn(MS(20)), 0.0);
    }
}
