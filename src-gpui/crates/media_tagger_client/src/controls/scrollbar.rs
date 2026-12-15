//! Scrollbars: the geometry every bar shares, and the overlay bar of the scrollers
//! besides the gallery.
//!
//! [`ScrollbarMetrics`] and [`ScrollbarDrag`] map a scroll range onto a track: the length
//! and place of the thumb, where a press on the track scrolls to and where a drag
//! does. The gallery's position bar (`crate::gallery::scrollbar`, ADR 0042) and the
//! overlay bar use the same mapping with their own track and minimum thumb.
//!
//! [`OverlayScrollbar`] is the bar WebKitGTK draws over a scroller of the Tauri
//! interface (`overflow: auto`): it takes no layout space, shows when the content was
//! scrolled or the pointer moved over the scroller, and fades out after a rest. GPUI
//! ships no scrollbar, so the GPUI interface draws this one
//! (`media_tagger_gpui::ui::scrollbar`, ADR 0049).
//!
//! The times, the measures and the colours were measured on the Tauri E2E build with
//! WebKitGTK 2.54 (2026-11-27, both themes), on the settings page and on the licence
//! text inside it; each value below says what was seen.

use std::time::Duration;

use crate::theme::{Rgba, Theme, ThemeName, RADII};

/// The track and the thumb for one scroll position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarMetrics {
    /// The track's height.
    pub track: f64,
    /// The thumb's height.
    pub thumb: f64,
    /// How far the thumb's top can move; at least 1.
    pub travel: f64,
    /// Where the position is in the scroll range, 0..=1.
    pub fraction: f64,
    min_offset: f64,
    span: f64,
}

impl ScrollbarMetrics {
    /// The bar with a track `track` long for a viewport `viewport` high at `offset` in
    /// `min_offset..=max_offset`. The thumb is as long as the viewport's share of the
    /// content, never shorter than `min_thumb` and never longer than the track.
    pub fn with_track(
        track: f64,
        min_thumb: f64,
        viewport: f64,
        offset: f64,
        min_offset: f64,
        max_offset: f64,
    ) -> Self {
        let track = if track.is_nan() { 0.0 } else { track.max(0.0) };
        let span = (max_offset - min_offset).max(0.0);
        let thumb = (track * viewport / (span + viewport))
            .max(min_thumb)
            .min(track);
        let thumb = if thumb.is_nan() { track } else { thumb };
        let travel = (track - thumb).max(1.0);
        let fraction = if span > 0.0 {
            ((offset - min_offset) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fraction = if fraction.is_nan() { 0.0 } else { fraction };
        Self {
            track,
            thumb,
            travel,
            fraction,
            min_offset,
            span,
        }
    }

    /// The thumb's top, below the track's top.
    pub fn thumb_top(&self) -> f64 {
        self.fraction * self.travel
    }

    /// The offset at `fraction` of the range (`scrollToFraction`).
    pub fn offset_at(&self, fraction: f64) -> f64 {
        let fraction = if fraction.is_nan() {
            0.0
        } else {
            fraction.clamp(0.0, 1.0)
        };
        self.min_offset + fraction * self.span
    }

    /// Whether `y` below the track's top is on the thumb.
    pub fn on_thumb(&self, y: f64) -> bool {
        let top = self.thumb_top();
        y >= top && y <= top + self.thumb
    }

    /// A primary press at `y` below the track's top. A press beside the thumb moves
    /// the thumb's centre to the pointer (the returned offset); the drag that follows
    /// starts from the fraction returned either way.
    pub fn press(&self, y: f64) -> (Option<f64>, f64) {
        if self.on_thumb(y) {
            (None, self.fraction)
        } else {
            let fraction = ((y - self.thumb / 2.0) / self.travel).clamp(0.0, 1.0);
            (Some(self.offset_at(fraction)), fraction)
        }
    }
}

/// A drag of the thumb: it moves with the pointer from where it was grabbed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarDrag {
    /// The pointer's position when the drag began, on any vertical axis the moves
    /// use too.
    pub start_y: f64,
    /// The fraction the drag began at.
    pub start_fraction: f64,
}

impl ScrollbarDrag {
    /// The offset for the pointer at `y` (same axis as `start_y`).
    pub fn offset_at(&self, metrics: &ScrollbarMetrics, y: f64) -> f64 {
        metrics.offset_at(self.start_fraction + (y - self.start_y) / metrics.travel)
    }
}

/// The strip at the scroller's right edge that belongs to the bar (`8px` hit lane):
/// a press there goes to the bar and to nothing under it, and the thumb widens from
/// `4px` to `6px` while the pointer is there (`components.md` §12).
pub const OVERLAY_ZONE: f32 = 8.0;
/// The track ends this far from the top and the bottom of the scroller.
pub const OVERLAY_TRACK_INSET: f32 = 6.0;
/// The shortest thumb, in CSS pixels.
pub const OVERLAY_MIN_THUMB: f32 = 28.0;
/// The thumb's width while the pointer is elsewhere (`4px`).
pub const OVERLAY_THUMB_WIDTH: f32 = 4.0;
/// The thumb's width while the pointer is in the hit lane or dragging (`6px`).
pub const OVERLAY_THUMB_WIDTH_WIDE: f32 = 6.0;
/// From the scroller's right edge to the narrow thumb's right edge (centered in `8px`).
pub const OVERLAY_RIGHT: f32 = 2.0;
/// From the scroller's right edge to the wide thumb's right edge (centered in `8px`).
pub const OVERLAY_RIGHT_WIDE: f32 = 1.0;
/// Precision Studio overlay scrollbars have no outer border around the thumb.
pub const OVERLAY_BORDER: f32 = 0.0;
/// The corner radius of the thumb and track (`RADII.xs` = 4 px).
pub const OVERLAY_TRACK_RADIUS: f32 = RADII.xs;
/// The corner radius of the thumb (`RADII.xs` = 4 px).
pub const OVERLAY_THUMB_RADIUS: f32 = RADII.xs;

/// How long the bar takes to appear.
pub const OVERLAY_APPEAR: Duration = Duration::from_secs(1);
/// How long the bar stays after the last scroll or pointer move before it fades. Seen:
/// full for 2.3 s after a wheel turn, the scroll animation included.
pub const OVERLAY_HOLD: Duration = Duration::from_secs(2);
/// How long the fade takes. Its curve falls fast (see [`OverlayScrollbar::opacity`]):
/// seen 54% after 0.56 s, 18% after 1.3 s, 3% after 2.1 s, nothing after 2.5 s.
pub const OVERLAY_FADE: Duration = Duration::from_secs(3);
/// Below this the bar is not drawn.
const INVISIBLE: f32 = 0.004;

/// When an [`OverlayScrollbar`] changes next without any input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayWake {
    /// It is appearing or fading: its opacity differs in the next frame.
    NextFrame,
    /// It is shown and at rest until this time, when the fade begins.
    At(Duration),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Showing {
    /// When the bar began to appear, and the opacity it began from.
    since: Duration,
    from: f32,
    /// The last scroll, pointer move or drag.
    active: Duration,
}

/// When the overlay bar of one scroller is visible, as a state machine over a clock the
/// caller supplies (`now`, any monotonic time).
///
/// The bar shows only while the content can scroll. A scroll of the content, a pointer
/// move over the scroller and a drag of the thumb are [`activity`](Self::activity): the
/// bar appears and stays for [`OVERLAY_HOLD`] after the last one, then fades over
/// [`OVERLAY_FADE`]. It stays while its thumb is dragged. Only the opacity changes; no
/// length is animated.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverlayScrollbar {
    scrollable: bool,
    dragging: bool,
    reduced_motion: bool,
    showing: Option<Showing>,
}

fn ease_out_cubic(progress: f32) -> f32 {
    let rest = 1.0 - progress.clamp(0.0, 1.0);
    1.0 - rest * rest * rest
}

fn ratio(elapsed: Duration, whole: Duration) -> f32 {
    (elapsed.as_secs_f32() / whole.as_secs_f32()).clamp(0.0, 1.0)
}

impl OverlayScrollbar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the content is longer than its viewport. Content that fits has no bar:
    /// the bar is gone at once and a drag ends.
    pub fn set_scrollable(&mut self, scrollable: bool) {
        self.scrollable = scrollable;
        if !scrollable {
            self.dragging = false;
            self.showing = None;
        }
    }

    pub fn scrollable(&self) -> bool {
        self.scrollable
    }

    pub fn dragging(&self) -> bool {
        self.dragging
    }

    /// Under reduced motion, appear and fade transitions collapse to `0ms` while keeping
    /// the [`OVERLAY_HOLD`] visibility window after activity.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    /// The content was scrolled, or the pointer moved over the scroller. Returns
    /// whether the bar's look changes with it, so that a frame is due; a move while
    /// the bar is shown at rest only postpones the fade.
    pub fn activity(&mut self, now: Duration) -> bool {
        if !self.scrollable {
            return false;
        }
        match self.showing.as_mut() {
            Some(showing)
                if self.dragging || now.saturating_sub(showing.active) <= OVERLAY_HOLD =>
            {
                showing.active = showing.active.max(now);
                false
            }
            _ => {
                self.showing = Some(Showing {
                    since: now,
                    from: self.opacity(now),
                    active: now,
                });
                true
            }
        }
    }

    /// The thumb was grabbed, or the track pressed: the bar stays until the release.
    pub fn drag_started(&mut self, now: Duration) {
        if self.scrollable {
            self.activity(now);
            self.dragging = true;
        }
    }

    /// The button was released: the rest before the fade starts now.
    pub fn drag_ended(&mut self, now: Duration) {
        if self.dragging {
            self.dragging = false;
            if let Some(showing) = self.showing.as_mut() {
                showing.active = showing.active.max(now);
            }
        }
    }

    /// The scroller is no longer drawn: nothing is shown when it comes back.
    pub fn reset(&mut self) {
        self.dragging = false;
        self.showing = None;
    }

    /// How opaque the bar is, 0..=1. It appears and fades along an ease-out cubic, as
    /// WebKitGTK's does: most of the change comes first.
    pub fn opacity(&self, now: Duration) -> f32 {
        let Some(showing) = self.showing.filter(|_| self.scrollable) else {
            return 0.0;
        };
        let rest = now.saturating_sub(showing.active);
        if self.reduced_motion {
            return if self.dragging || rest < OVERLAY_HOLD {
                1.0
            } else {
                0.0
            };
        }
        let progress = ease_out_cubic(ratio(now.saturating_sub(showing.since), OVERLAY_APPEAR));
        let appeared = if progress >= 1.0 {
            1.0
        } else {
            showing.from + (1.0 - showing.from) * progress
        };
        let opacity = if self.dragging || rest <= OVERLAY_HOLD {
            appeared
        } else {
            appeared * (1.0 - ease_out_cubic(ratio(rest - OVERLAY_HOLD, OVERLAY_FADE)))
        };
        if opacity < INVISIBLE {
            0.0
        } else {
            opacity.min(1.0)
        }
    }

    /// Whether anything of the bar is drawn.
    pub fn visible(&self, now: Duration) -> bool {
        self.opacity(now) > 0.0
    }

    /// When the bar changes next by itself; `None` while it is hidden or its thumb is
    /// held, when only an input changes it. A caller draws a frame for
    /// [`OverlayWake::NextFrame`] and sets one timer for [`OverlayWake::At`]: a hidden
    /// bar costs neither.
    pub fn deadline(&self, now: Duration) -> Option<OverlayWake> {
        let showing = self.showing.filter(|_| self.scrollable)?;
        let rest = now.saturating_sub(showing.active);
        if self.reduced_motion {
            return if self.dragging || rest >= OVERLAY_HOLD {
                None
            } else {
                Some(OverlayWake::At(showing.active + OVERLAY_HOLD))
            };
        }
        let appearing = showing.from < 1.0 && now.saturating_sub(showing.since) < OVERLAY_APPEAR;
        if self.dragging || rest < OVERLAY_HOLD {
            return if appearing {
                Some(OverlayWake::NextFrame)
            } else if self.dragging {
                None
            } else {
                Some(OverlayWake::At(showing.active + OVERLAY_HOLD))
            };
        }
        self.visible(now).then_some(OverlayWake::NextFrame)
    }
}

/// A rectangle of the bar, from the scroller's top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl BarRect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// Where the overlay bar of one scroller lies for one scroll position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayBarLayout {
    /// The strip that belongs to the bar ([`OVERLAY_ZONE`]), the scroller's whole height.
    pub zone: BarRect,
    /// The track's outline, drawn only while the bar is wide.
    pub track: BarRect,
    /// The thumb with its border.
    pub thumb: BarRect,
    /// The mapping between the thumb and the scroll position; its `y` is measured from
    /// [`Self::track_top`].
    pub metrics: ScrollbarMetrics,
}

impl OverlayBarLayout {
    /// The top of the track below the scroller's top.
    pub fn track_top(&self) -> f32 {
        self.track.y
    }
}

/// The bar of a scroller `width` by `height` whose content is scrolled by `offset` of
/// `max_offset`; `wide` while the pointer is in the strip or the thumb is held. `None`
/// when the content fits or the scroller has no size: there is no bar then.
pub fn overlay_bar_layout(
    width: f32,
    height: f32,
    offset: f32,
    max_offset: f32,
    wide: bool,
) -> Option<OverlayBarLayout> {
    // A fraction of a pixel is a rounding difference of the layout, not content to scroll.
    if !(max_offset >= 0.5 && width > 0.0 && height > 0.0) {
        return None;
    }
    let track_height = (height - 2.0 * OVERLAY_TRACK_INSET).max(0.0);
    let metrics = ScrollbarMetrics::with_track(
        f64::from(track_height),
        f64::from(OVERLAY_MIN_THUMB),
        f64::from(height),
        f64::from(offset),
        0.0,
        f64::from(max_offset),
    );
    let wide_width = OVERLAY_THUMB_WIDTH_WIDE + 2.0 * OVERLAY_BORDER;
    let track = BarRect {
        x: width - OVERLAY_RIGHT_WIDE - wide_width,
        y: OVERLAY_TRACK_INSET,
        width: wide_width,
        height: track_height,
    };
    let (thumb_width, right) = if wide {
        (wide_width, OVERLAY_RIGHT_WIDE)
    } else {
        (OVERLAY_THUMB_WIDTH + 2.0 * OVERLAY_BORDER, OVERLAY_RIGHT)
    };
    Some(OverlayBarLayout {
        zone: BarRect {
            x: (width - OVERLAY_ZONE).max(0.0),
            y: 0.0,
            width: OVERLAY_ZONE.min(width),
            height,
        },
        track,
        thumb: BarRect {
            x: width - right - thumb_width,
            y: OVERLAY_TRACK_INSET + metrics.thumb_top() as f32,
            width: thumb_width,
            height: metrics.thumb as f32,
        },
        metrics,
    })
}

/// Colours of the overlay bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayScrollbarVisuals {
    /// The thumb: `text_secondary` at 40 %. The gallery's position bar has the same
    /// thumb.
    pub thumb: Rgba,
    /// The thumb under the pointer and while it is dragged: `text_secondary` at 64 %.
    pub thumb_active: Rgba,
    /// The line around the thumb and the track's outline: a shade darker than what is
    /// under it in the dark mode, lighter in the light mode: `bg_canvas` at 20 % (dark) or
    /// `bg_elevated` at 40 % (light) laid over what is under it (WebKit drew black at 20 %
    /// and white at 40 %).
    pub border: Rgba,
}

pub fn overlay_scrollbar_visuals(theme: Theme) -> OverlayScrollbarVisuals {
    let tokens = theme.tokens();
    let edge = match theme.mode {
        ThemeName::Dark => tokens.roles.bg_canvas.with_alpha_percent(20),
        ThemeName::Light => tokens.roles.bg_elevated.with_alpha_percent(40),
    };
    OverlayScrollbarVisuals {
        thumb: tokens.roles.text_secondary.with_alpha_percent(40),
        thumb_active: tokens.roles.text_secondary.with_alpha_percent(64),
        border: edge,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn scrollable() -> OverlayScrollbar {
        let mut bar = OverlayScrollbar::new();
        bar.set_scrollable(true);
        bar
    }

    #[test]
    fn a_range_without_span_has_its_thumb_at_the_top_wherever_the_offset_is() {
        // Nothing to scroll: a stray offset beyond the end does not move the thumb.
        let flat = ScrollbarMetrics::with_track(100.0, 10.0, 50.0, 5.0, 0.0, 0.0);
        assert_eq!(flat.fraction, 0.0);
        assert_eq!(flat.thumb_top(), 0.0);
        let shifted = ScrollbarMetrics::with_track(100.0, 10.0, 50.0, 90.0, 40.0, 40.0);
        assert_eq!(shifted.fraction, 0.0);
        // With a span the same offset is a position in it.
        let ranged = ScrollbarMetrics::with_track(100.0, 10.0, 50.0, 25.0, 0.0, 100.0);
        assert_eq!(ranged.fraction, 0.25);
    }

    #[test]
    fn a_bar_follows_whether_its_content_scrolls() {
        let mut bar = OverlayScrollbar::new();
        assert!(!bar.scrollable());
        bar.set_scrollable(true);
        assert!(bar.scrollable());
        bar.set_scrollable(false);
        assert!(!bar.scrollable());
    }

    #[test]
    fn a_bar_is_hidden_until_something_happens_and_costs_nothing_meanwhile() {
        let bar = scrollable();
        assert_eq!(bar.opacity(MS(0)), 0.0);
        assert_eq!(bar.opacity(MS(60_000)), 0.0);
        assert_eq!(bar.deadline(MS(60_000)), None);
        assert!(!bar.visible(MS(0)));
    }

    #[test]
    fn content_that_fits_never_shows_a_bar() {
        let mut bar = OverlayScrollbar::new();
        assert!(!bar.activity(MS(10)));
        bar.drag_started(MS(10));
        assert!(!bar.dragging());
        assert_eq!(bar.opacity(MS(500)), 0.0);
        assert_eq!(bar.deadline(MS(500)), None);
    }

    #[test]
    fn activity_shows_the_bar_which_rests_and_then_fades() {
        let mut bar = scrollable();
        assert!(bar.activity(MS(1_000)));
        // Appearing: most of it at once.
        assert_eq!(bar.deadline(MS(1_000)), Some(OverlayWake::NextFrame));
        let early = bar.opacity(MS(1_200));
        assert!((early - 0.488).abs() < 0.001, "{early}");
        assert_eq!(bar.opacity(MS(2_000)), 1.0);
        // Shown and at rest: one timer, no frames.
        assert_eq!(bar.deadline(MS(2_000)), Some(OverlayWake::At(MS(3_000))));
        assert_eq!(bar.opacity(MS(3_000)), 1.0);
        // The rest ends at 3 s: the fade starts there, so a frame is due.
        assert_eq!(bar.deadline(MS(3_000)), Some(OverlayWake::NextFrame));
        // Fading, as measured: 54% after 0.56 s, 18% after 1.3 s.
        assert_eq!(bar.deadline(MS(3_001)), Some(OverlayWake::NextFrame));
        let fading = bar.opacity(MS(3_560));
        assert!((fading - 0.54).abs() < 0.01, "{fading}");
        let late = bar.opacity(MS(4_300));
        assert!((late - 0.18).abs() < 0.01, "{late}");
        // Gone before the curve's end, and then nothing is due.
        assert_eq!(bar.opacity(MS(5_600)), 0.0);
        assert_eq!(bar.deadline(MS(5_600)), None);
        assert_eq!(bar.opacity(MS(6_000)), 0.0);
        assert_eq!(bar.deadline(MS(6_000)), None);
    }

    #[test]
    fn activity_at_rest_only_postpones_the_fade() {
        let mut bar = scrollable();
        bar.activity(MS(0));
        assert!(!bar.activity(MS(1_500)));
        assert_eq!(bar.opacity(MS(1_500)), 1.0);
        assert_eq!(bar.deadline(MS(1_500)), Some(OverlayWake::At(MS(3_500))));
        assert_eq!(bar.opacity(MS(3_400)), 1.0);
        // While it still appears a move changes nothing either.
        let mut bar = scrollable();
        bar.activity(MS(0));
        assert!(!bar.activity(MS(300)));
        assert_eq!(bar.deadline(MS(300)), Some(OverlayWake::NextFrame));
    }

    #[test]
    fn activity_during_the_fade_brings_the_bar_back_from_where_it_is() {
        let mut bar = scrollable();
        bar.activity(MS(0));
        let faded = bar.opacity(MS(2_560));
        assert!(faded > 0.5 && faded < 0.6);
        assert!(bar.activity(MS(2_560)));
        // No jump: it goes on from the opacity it had.
        assert_eq!(bar.opacity(MS(2_560)), faded);
        assert!(bar.opacity(MS(2_700)) > faded);
        assert_eq!(bar.opacity(MS(3_560)), 1.0);
        assert_eq!(bar.deadline(MS(3_560)), Some(OverlayWake::At(MS(4_560))));
    }

    #[test]
    fn the_bar_comes_back_along_the_appearing_curve_from_the_opacity_it_had() {
        let mut bar = scrollable();
        bar.activity(MS(0));
        let faded = bar.opacity(MS(2_560));
        assert!(bar.activity(MS(2_560)));
        // 200 ms into the 1 s appearance: 48.8% of the way from `faded` to 1.
        let part = bar.opacity(MS(2_760));
        let expected = faded + (1.0 - faded) * 0.488;
        assert!((part - expected).abs() < 0.001, "{part} vs {expected}");
        assert!(part > faded && part < 1.0, "{part}");
    }

    #[test]
    fn a_bar_that_is_fully_shown_again_needs_a_timer_and_no_frames() {
        let mut bar = scrollable();
        bar.activity(MS(0));
        // A nanosecond into the fade the bar is still at full opacity.
        let again = OVERLAY_HOLD + Duration::from_nanos(1);
        assert!(bar.activity(again));
        assert_eq!(bar.opacity(again), 1.0);
        let later = again + MS(100);
        assert_eq!(
            bar.deadline(later),
            Some(OverlayWake::At(again + OVERLAY_HOLD))
        );
    }

    #[test]
    fn a_held_thumb_keeps_the_bar_and_the_release_starts_the_rest() {
        let mut bar = scrollable();
        bar.drag_started(MS(0));
        assert!(bar.dragging());
        assert_eq!(bar.deadline(MS(500)), Some(OverlayWake::NextFrame));
        // Held for a minute without a move: still shown, nothing due.
        assert_eq!(bar.opacity(MS(60_000)), 1.0);
        assert_eq!(bar.deadline(MS(60_000)), None);
        bar.drag_ended(MS(60_000));
        assert!(!bar.dragging());
        assert_eq!(bar.deadline(MS(60_000)), Some(OverlayWake::At(MS(62_000))));
        assert_eq!(bar.opacity(MS(62_000)), 1.0);
        assert!(bar.opacity(MS(63_000)) < 0.5);
    }

    #[test]
    fn content_that_stops_scrolling_takes_the_bar_away_at_once() {
        let mut bar = scrollable();
        bar.drag_started(MS(0));
        bar.set_scrollable(false);
        assert!(!bar.dragging());
        assert_eq!(bar.opacity(MS(100)), 0.0);
        assert_eq!(bar.deadline(MS(100)), None);
        // Scrollable again: hidden until the next activity.
        bar.set_scrollable(true);
        assert_eq!(bar.opacity(MS(200)), 0.0);
        let mut bar = scrollable();
        bar.activity(MS(0));
        bar.reset();
        assert_eq!(bar.opacity(MS(500)), 0.0);
    }

    #[test]
    fn the_thumb_is_the_viewport_s_share_of_the_track_with_a_minimum() {
        // The settings page as measured: a 900 px scroller, the thumb 368 px of an
        // 888 px track, its top 118 px below the track's after three wheel turns.
        let bar = overlay_bar_layout(1440.0, 900.0, 289.0, 1272.0, false).expect("a bar");
        assert_eq!(bar.track.height, 888.0);
        assert!((bar.thumb.height - 368.0).abs() < 1.0, "{:?}", bar.thumb);
        assert!((bar.thumb.y - 124.0).abs() < 1.0, "{:?}", bar.thumb);
        // Narrow: 4 px wide, 2 px from the edge. Wide: 6 px wide, 1 px from the edge.
        assert_eq!((bar.thumb.x, bar.thumb.width), (1434.0, 4.0));
        let wide = overlay_bar_layout(1440.0, 900.0, 289.0, 1272.0, true).expect("a bar");
        assert_eq!((wide.thumb.x, wide.thumb.width), (1433.0, 6.0));
        assert_eq!(
            wide.track,
            BarRect {
                x: 1433.0,
                y: 6.0,
                width: 6.0,
                height: 888.0
            }
        );
        assert_eq!(wide.thumb.y, bar.thumb.y);
        assert_eq!(
            bar.zone,
            BarRect {
                x: 1432.0,
                y: 0.0,
                width: 8.0,
                height: 900.0
            }
        );
        // The licence text: 320 px over far more content.
        let long = overlay_bar_layout(1068.0, 320.0, 0.0, 14_000.0, false).expect("a bar");
        assert_eq!((long.thumb.y, long.thumb.height), (6.0, 28.0));
        let end = overlay_bar_layout(1068.0, 320.0, 14_000.0, 14_000.0, false).expect("a bar");
        assert_eq!(end.thumb.y + end.thumb.height, 314.0);
    }

    #[test]
    fn content_that_fits_has_no_bar() {
        assert_eq!(overlay_bar_layout(400.0, 300.0, 0.0, 0.0, false), None);
        assert_eq!(overlay_bar_layout(400.0, 300.0, 0.0, 0.2, false), None);
        assert_eq!(overlay_bar_layout(0.0, 0.0, 0.0, 50.0, false), None);
        assert_eq!(overlay_bar_layout(400.0, 300.0, 0.0, f32::NAN, false), None);
        // A scroller lower than the two insets still gets a layout that draws nothing odd.
        let tiny = overlay_bar_layout(400.0, 10.0, 0.0, 50.0, false).expect("a bar");
        assert_eq!((tiny.track.height, tiny.thumb.height), (0.0, 0.0));
    }

    #[test]
    fn a_scroller_without_width_or_height_has_no_bar() {
        assert_eq!(overlay_bar_layout(0.0, 300.0, 0.0, 50.0, false), None);
        assert_eq!(overlay_bar_layout(400.0, 0.0, 0.0, 50.0, false), None);
        assert!(overlay_bar_layout(400.0, 300.0, 0.0, 50.0, false).is_some());
    }

    #[test]
    fn a_rectangle_holds_its_left_and_top_edges_and_not_the_right_and_bottom_ones() {
        let rect = BarRect {
            x: 10.0,
            y: 20.0,
            width: 5.0,
            height: 8.0,
        };
        assert!(rect.contains(12.0, 24.0));
        assert!(rect.contains(10.0, 20.0), "the top left corner");
        assert!(rect.contains(14.5, 27.5), "just inside the far corner");
        assert!(rect.contains(14.5, 24.0));
        assert!(rect.contains(12.0, 27.5));
        assert!(!rect.contains(15.0, 24.0), "the right edge");
        assert!(!rect.contains(12.0, 28.0), "the bottom edge");
        assert!(!rect.contains(15.0, 28.0));
        // Outside on one axis only.
        assert!(!rect.contains(9.5, 24.0), "left of it");
        assert!(!rect.contains(16.0, 24.0), "right of it");
        assert!(!rect.contains(12.0, 19.5), "above it");
        assert!(!rect.contains(12.0, 29.0), "below it");
        // Far outside on both.
        assert!(!rect.contains(0.0, 0.0));
        assert!(!rect.contains(100.0, 100.0));
    }

    #[test]
    fn a_press_beside_the_thumb_jumps_and_a_drag_moves_the_thumb_with_the_pointer() {
        // Measured on the settings page: a press at 560 px put the thumb's middle
        // there, and a drag of 100 px moved the thumb 100 px.
        let bar = overlay_bar_layout(1440.0, 900.0, 289.0, 1272.0, true).expect("a bar");
        let y = f64::from(560.0 - bar.track_top());
        let (target, fraction) = bar.metrics.press(y);
        let target = target.expect("a press beside the thumb scrolls");
        let after = overlay_bar_layout(1440.0, 900.0, target as f32, 1272.0, true).expect("a bar");
        let middle = after.thumb.y + after.thumb.height / 2.0;
        assert!((middle - 560.0).abs() < 0.01, "{middle}");
        let drag = ScrollbarDrag {
            start_y: 560.0,
            start_fraction: fraction,
        };
        let dragged = drag.offset_at(&after.metrics, 460.0);
        let moved = overlay_bar_layout(1440.0, 900.0, dragged as f32, 1272.0, true).expect("a bar");
        assert!((after.thumb.y - moved.thumb.y - 100.0).abs() < 0.01);
        // A press on the thumb scrolls nothing.
        assert_eq!(
            after.metrics.press(f64::from(middle - after.track_top())).0,
            None
        );
        // A drag past the ends stops at them.
        assert_eq!(drag.offset_at(&after.metrics, -5_000.0), 0.0);
        assert_eq!(drag.offset_at(&after.metrics, 5_000.0), 1272.0);
    }

    #[test]
    fn the_thumb_is_the_variant_text_at_a_low_alpha_and_stronger_under_the_pointer() {
        let dark = overlay_scrollbar_visuals(ThemeName::Dark.into());
        assert_eq!(
            dark.thumb,
            Rgba::hex(0xa5abba).with_alpha_percent(40),
            "Indigo's dark text-secondary"
        );
        assert_eq!(
            dark.thumb_active,
            Rgba::hex(0xa5abba).with_alpha_percent(64)
        );
        assert_eq!(dark.border, Rgba::hex(0x0e0f13).with_alpha_percent(20));
        let light = overlay_scrollbar_visuals(ThemeName::Light.into());
        assert_eq!(
            light.thumb,
            Rgba::hex(0x4b5160).with_alpha_percent(40),
            "Indigo's light text-secondary"
        );
        assert_eq!(light.border, Rgba::hex(0xffffff).with_alpha_percent(40));
        for theme in Theme::ALL {
            let visuals = overlay_scrollbar_visuals(theme);
            let ink = theme.tokens().roles.text_secondary;
            assert_eq!(visuals.thumb, ink.with_alpha_percent(40));
            assert_eq!(visuals.thumb_active, ink.with_alpha_percent(64));
            // The gallery's position bar shares the thumb's colour.
            assert_eq!(
                visuals.thumb,
                crate::gallery::scrollbar::visuals::scrollbar_visuals(theme.tokens()).thumb
            );
        }
    }

    #[test]
    fn reduced_motion_snaps_overlay_scrollbar_without_animation_frames() {
        let mut bar = OverlayScrollbar::new();
        bar.set_scrollable(true);
        bar.set_reduced_motion(true);
        let t0 = Duration::from_millis(100);
        assert!(bar.activity(t0));
        assert_eq!(bar.opacity(t0), 1.0);
        assert_eq!(bar.deadline(t0), Some(OverlayWake::At(t0 + OVERLAY_HOLD)));
        assert_eq!(bar.opacity(t0 + OVERLAY_HOLD), 0.0);
        assert_eq!(bar.deadline(t0 + OVERLAY_HOLD), None);
    }
}
