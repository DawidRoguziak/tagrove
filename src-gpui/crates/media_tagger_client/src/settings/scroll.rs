//! The scrolls of the settings page that code makes, and which of them is animated.
//!
//! The Tauri page scrolls by code in two places:
//!
//! - A click on a navigation link: `scrollIntoView({ block: "start", behavior:
//!   "instant" })` in `SettingsNavigation.tsx`. It jumps, whatever the motion
//!   preference is ([`super::navigation::scroll_target`]).
//! - The scan section of a page opened by "Add first folder": `scrollIntoView({
//!   behavior: reduceMotion ? "auto" : "smooth", block: "center" })` in
//!   `ScanSettingsSection.tsx`, once, when the page is made. It brings the middle of
//!   the section to the middle of the page ([`center_scroll_target`]) and is the one
//!   scroll WebKit animates; with `prefers-reduced-motion` it jumps.
//!
//! No stylesheet rule makes any other scroll smooth: `src/styles.css` names
//! `scroll-behavior` only to switch it off under `prefers-reduced-motion`.
//!
//! The animation is WebKit's for a scroll made by code (`ScrollAnimationSmooth` in
//! `Source/WebCore/platform/ScrollAnimationSmooth.cpp`, read on WebKit's main branch
//! on 2026-11-28; not measured in the running application): it lasts the distance at
//! 1,000 px a second, 200 ms at most, and its progress follows the CSS `ease` curve.
//! A scroll of less than a frame's time is therefore a jump in effect.
//!
//! [`ScrollAnimator`] is the state of the page's animated scroll as a function of
//! the time it is told. It asks for a frame only while it runs, and it ends when
//! anything else moved the page: a wheel turn, a drag of the scrollbar, a key, a
//! click on the navigation, a layout that cut the scroll range.

use std::time::Duration;

use super::navigation::ScrollMetrics;
use crate::theme::CubicBezier;

/// `animationSpeed` of WebKit's `ScrollAnimationSmooth`: pixels a second.
pub const SMOOTH_SCROLL_SPEED: f32 = 1000.0;
/// `maxAnimationDuration` of WebKit's `ScrollAnimationSmooth`.
pub const SMOOTH_SCROLL_MAX_DURATION: Duration = Duration::from_millis(200);
/// The timing function of WebKit's `ScrollAnimationSmooth`
/// (`CubicBezierTimingFunction::create()`, the CSS `ease` curve).
pub const SMOOTH_SCROLL_EASE: CubicBezier = CubicBezier {
    x1: 0.25,
    y1: 0.1,
    x2: 0.25,
    y2: 1.0,
};

/// How far the page may be from where the animation left it and still count as not
/// moved by anything else: less than any scroll a user can make.
const UNMOVED: f32 = 0.01;

/// `scrollIntoView({ block: "center" })`: the scroll offset that brings the middle of
/// an element to the middle of the page, within the page's range. `top` is the
/// element's top from the top of the page as it is drawn at `metrics.offset`,
/// `height` its height, and `viewport_height` the height of the page (the window,
/// where the Tauri page's scroll port spans it).
pub fn center_scroll_target(
    top: f32,
    height: f32,
    viewport_height: f32,
    metrics: ScrollMetrics,
) -> f32 {
    (metrics.offset + top + height / 2.0 - viewport_height / 2.0)
        .clamp(0.0, metrics.max_offset.max(0.0))
}

/// How long WebKit animates a scroll over `distance` pixels (`durationFromDistance`).
pub fn smooth_scroll_duration(distance: f32) -> Duration {
    let distance = distance.abs();
    if !distance.is_finite() {
        return SMOOTH_SCROLL_MAX_DURATION;
    }
    // In whole microseconds, so that a whole number of pixels is a whole number of
    // milliseconds.
    let micros = (f64::from(distance) * 1_000_000.0 / f64::from(SMOOTH_SCROLL_SPEED)).round();
    Duration::from_micros(micros as u64).min(SMOOTH_SCROLL_MAX_DURATION)
}

/// One animated scroll from an offset to another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmoothScroll {
    from: f32,
    to: f32,
    started: Duration,
    duration: Duration,
}

impl SmoothScroll {
    /// A scroll from `from` to `to` that starts at `now`.
    pub fn new(from: f32, to: f32, now: Duration) -> Self {
        Self {
            from,
            to,
            started: now,
            duration: smooth_scroll_duration(to - from),
        }
    }

    pub fn destination(&self) -> f32 {
        self.to
    }

    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// The moment the scroll is at its destination.
    pub fn ends_at(&self) -> Duration {
        self.started + self.duration
    }

    pub fn is_finished(&self, now: Duration) -> bool {
        now >= self.ends_at()
    }

    /// Where the page is at `now` (`animateScroll`): the eased share of the way, the
    /// start before the scroll began and the destination from its end on.
    pub fn offset_at(&self, now: Duration) -> f32 {
        if self.is_finished(now) {
            return self.to;
        }
        let elapsed = now.saturating_sub(self.started);
        let fraction = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        let progress = SMOOTH_SCROLL_EASE.sample(fraction);
        self.from + (self.to - self.from) * progress
    }
}

/// What a frame of the page does about its animated scroll.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollFrame {
    /// No scroll runs: nothing to set and no frame to ask for.
    Idle,
    /// The page goes to this offset and the scroll runs on: ask for the next frame.
    Running(f32),
    /// The page goes to this offset, its destination; the scroll has ended.
    Finished(f32),
}

impl ScrollFrame {
    /// The offset to give the page in this frame, if any.
    pub fn offset(self) -> Option<f32> {
        match self {
            Self::Idle => None,
            Self::Running(offset) | Self::Finished(offset) => Some(offset),
        }
    }
}

/// The animated scroll of a page.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScrollAnimator {
    /// The running scroll and the offset it gave the page last.
    running: Option<(SmoothScroll, f32)>,
}

impl ScrollAnimator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Code scrolls the page from `from` to `to` at `now`. With reduced motion, and
    /// when the scroll would take no time, the answer is the offset to jump to;
    /// otherwise the scroll starts and [`Self::frame`] moves the page. A scroll that
    /// was running is replaced either way.
    pub fn scroll_to(
        &mut self,
        from: f32,
        to: f32,
        now: Duration,
        reduced_motion: bool,
    ) -> Option<f32> {
        self.running = None;
        let scroll = SmoothScroll::new(from, to, now);
        if reduced_motion || scroll.duration().is_zero() {
            return Some(to);
        }
        self.running = Some((scroll, from));
        None
    }

    /// A frame at `now` of a page that is at `current`. A page that is not where the
    /// scroll left it was moved by something else, which ends the scroll where the
    /// page is.
    pub fn frame(&mut self, current: f32, now: Duration) -> ScrollFrame {
        let Some((scroll, left_at)) = self.running else {
            return ScrollFrame::Idle;
        };
        if (current - left_at).abs() > UNMOVED {
            self.running = None;
            return ScrollFrame::Idle;
        }
        if scroll.is_finished(now) {
            self.running = None;
            return ScrollFrame::Finished(scroll.destination());
        }
        let offset = scroll.offset_at(now);
        self.running = Some((scroll, offset));
        ScrollFrame::Running(offset)
    }

    /// Something else scrolls the page now (a click on the navigation): the animated
    /// scroll ends where it is.
    pub fn cancel(&mut self) {
        self.running = None;
    }

    /// A scroll runs: the page needs a frame.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAVIGATION: &str =
        include_str!("../../../../../src/features/settings/SettingsNavigation.tsx");
    const SCAN_SECTION: &str =
        include_str!("../../../../../src/features/settings/sections/ScanSettingsSection.tsx");
    const STYLESHEET: &str = include_str!("../../../../../src/styles.css");

    const fn metrics(offset: f32, max_offset: f32) -> ScrollMetrics {
        ScrollMetrics { offset, max_offset }
    }

    fn ms(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    /// Which scroll of the Tauri page is animated is read from its sources: a change
    /// there fails here, and the rule of this module is looked at again.
    #[test]
    fn the_tauri_page_animates_the_first_folder_scroll_and_no_other() {
        // The navigation jumps.
        assert!(
            NAVIGATION.contains(r#"scrollIntoView({ block: "start", behavior: "instant" })"#),
            "SettingsNavigation.tsx no longer scrolls instantly"
        );
        assert!(!NAVIGATION.contains("smooth"));
        // The highlighted scan section scrolls to the middle, smoothly unless motion
        // is reduced.
        let compact: String = SCAN_SECTION.split_whitespace().collect();
        assert!(
            compact.contains(
                r#"sectionElement.scrollIntoView({behavior:reduceMotion?"auto":"smooth",block:"center"});"#
            ),
            "ScanSettingsSection.tsx no longer scrolls its highlighted section to the middle"
        );
        assert!(SCAN_SECTION.contains(r#"window.matchMedia?.("(prefers-reduced-motion: reduce)")"#));
        // No rule of the stylesheet makes a scroll smooth: the property is named once,
        // to switch it off.
        assert_eq!(STYLESHEET.matches("scroll-behavior").count(), 1);
        assert!(STYLESHEET.contains("scroll-behavior: auto !important;"));
    }

    #[test]
    fn the_middle_of_the_section_goes_to_the_middle_of_the_page() {
        // A section 600 px high whose top is 93 px down a page 720 px high: its middle
        // is at 393, the page's at 360.
        assert_eq!(
            center_scroll_target(93.0, 600.0, 720.0, metrics(0.0, 1500.0)),
            33.0
        );
        // Drawn at another offset, the target is the same place of the content.
        assert_eq!(
            center_scroll_target(73.0, 600.0, 720.0, metrics(20.0, 1500.0)),
            33.0
        );
        // A section whose middle is above the page's cannot be brought down: the page
        // stays at its start.
        assert_eq!(
            center_scroll_target(93.0, 400.0, 720.0, metrics(0.0, 1500.0)),
            0.0
        );
        // The page ends first.
        assert_eq!(
            center_scroll_target(93.0, 2000.0, 720.0, metrics(0.0, 500.0)),
            500.0
        );
        // A page that does not scroll.
        assert_eq!(
            center_scroll_target(93.0, 600.0, 720.0, metrics(0.0, 0.0)),
            0.0
        );
    }

    #[test]
    fn a_scroll_lasts_its_distance_at_a_thousand_pixels_a_second_up_to_200_ms() {
        assert_eq!(smooth_scroll_duration(0.0), Duration::ZERO);
        assert_eq!(smooth_scroll_duration(33.0), ms(33));
        assert_eq!(smooth_scroll_duration(-33.0), ms(33));
        assert_eq!(smooth_scroll_duration(200.0), ms(200));
        assert_eq!(smooth_scroll_duration(4000.0), ms(200));
        assert_eq!(smooth_scroll_duration(f32::INFINITY), ms(200));
        assert_eq!(smooth_scroll_duration(f32::NAN), ms(200));
    }

    #[test]
    fn the_offset_follows_the_ease_curve_from_start_to_destination() {
        let scroll = SmoothScroll::new(100.0, 500.0, ms(1_000));
        assert_eq!(scroll.duration(), ms(200));
        assert_eq!(scroll.ends_at(), ms(1_200));
        assert_eq!(scroll.offset_at(ms(900)), 100.0, "before its start");
        assert_eq!(scroll.offset_at(ms(1_000)), 100.0);
        assert_eq!(scroll.offset_at(ms(1_200)), 500.0);
        assert_eq!(scroll.offset_at(ms(5_000)), 500.0);
        assert!(!scroll.is_finished(ms(1_199)));
        assert!(scroll.is_finished(ms(1_200)));

        // `ease` is ahead of linear from early on: about 80% of the way at half time.
        let half = scroll.offset_at(ms(1_100));
        assert!((half - (100.0 + 400.0 * 0.8024)).abs() < 1.0, "{half}");
        // And it never goes back or past the destination.
        let mut last = 100.0;
        for step in 0..=200 {
            let at = scroll.offset_at(ms(1_000 + step));
            assert!(at >= last && at <= 500.0, "{step} ms: {at} after {last}");
            last = at;
        }

        // Upwards as well.
        let up = SmoothScroll::new(300.0, 250.0, ms(0));
        assert_eq!(up.duration(), ms(50));
        assert!(up.offset_at(ms(25)) < 300.0 && up.offset_at(ms(25)) > 250.0);
        assert_eq!(up.offset_at(ms(50)), 250.0);
    }

    #[test]
    fn the_animator_moves_the_page_frame_by_frame_and_then_is_idle() {
        let mut animator = ScrollAnimator::new();
        assert_eq!(animator.frame(0.0, ms(0)), ScrollFrame::Idle);
        assert!(!animator.is_running());

        assert_eq!(animator.scroll_to(0.0, 100.0, ms(0), false), None);
        assert!(animator.is_running());
        // The frame of the start leaves the page where it is.
        assert_eq!(animator.frame(0.0, ms(0)), ScrollFrame::Running(0.0));
        let mut at = 0.0;
        for time in [16, 33, 50, 66, 83] {
            let ScrollFrame::Running(offset) = animator.frame(at, ms(time)) else {
                panic!("the scroll runs at {time} ms");
            };
            assert!(offset > at && offset < 100.0, "{time} ms: {offset}");
            at = offset;
        }
        assert_eq!(animator.frame(at, ms(100)), ScrollFrame::Finished(100.0));
        assert!(
            !animator.is_running(),
            "no frame is asked for after the end"
        );
        assert_eq!(animator.frame(100.0, ms(116)), ScrollFrame::Idle);
    }

    #[test]
    fn reduced_motion_and_a_scroll_of_no_length_jump() {
        let mut animator = ScrollAnimator::new();
        assert_eq!(animator.scroll_to(0.0, 100.0, ms(0), true), Some(100.0));
        assert!(!animator.is_running());
        assert_eq!(animator.scroll_to(40.0, 40.0, ms(0), false), Some(40.0));
        assert!(!animator.is_running());
        // A jump ends a scroll that ran.
        assert_eq!(animator.scroll_to(0.0, 100.0, ms(0), false), None);
        assert_eq!(animator.scroll_to(0.0, 100.0, ms(10), true), Some(100.0));
        assert!(!animator.is_running());
    }

    #[test]
    fn a_page_moved_by_anything_else_ends_the_scroll_where_it_is() {
        let mut animator = ScrollAnimator::new();
        animator.scroll_to(0.0, 100.0, ms(0), false);
        let ScrollFrame::Running(offset) = animator.frame(0.0, ms(30)) else {
            panic!("the scroll runs");
        };
        // A wheel turn moved the page before the next frame.
        assert_eq!(animator.frame(offset + 40.0, ms(46)), ScrollFrame::Idle);
        assert!(!animator.is_running());
        assert_eq!(animator.frame(offset + 40.0, ms(200)), ScrollFrame::Idle);

        // Back to where the scroll started, too: the scrollbar was dragged up.
        animator.scroll_to(0.0, 100.0, ms(0), false);
        let ScrollFrame::Running(offset) = animator.frame(0.0, ms(30)) else {
            panic!("the scroll runs");
        };
        assert!(offset > 1.0);
        assert_eq!(animator.frame(0.0, ms(46)), ScrollFrame::Idle);

        // A click on the navigation says so itself.
        animator.scroll_to(0.0, 100.0, ms(0), false);
        animator.cancel();
        assert_eq!(animator.frame(0.0, ms(16)), ScrollFrame::Idle);

        // A page left exactly where the scroll put it goes on.
        animator.scroll_to(0.0, 100.0, ms(0), false);
        let ScrollFrame::Running(offset) = animator.frame(0.0, ms(30)) else {
            panic!("the scroll runs");
        };
        assert!(matches!(
            animator.frame(offset, ms(46)),
            ScrollFrame::Running(_)
        ));
    }

    #[test]
    fn a_new_scroll_replaces_the_one_that_runs() {
        let mut animator = ScrollAnimator::new();
        animator.scroll_to(0.0, 400.0, ms(0), false);
        let ScrollFrame::Running(offset) = animator.frame(0.0, ms(50)) else {
            panic!("the scroll runs");
        };
        assert_eq!(animator.scroll_to(offset, 0.0, ms(50), false), None);
        let ScrollFrame::Running(back) = animator.frame(offset, ms(100)) else {
            panic!("the second scroll runs");
        };
        assert!(back < offset);
    }
}
