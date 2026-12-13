//! `UiSegmentedControl`: a radio group drawn as segments, with a highlight that slides
//! to the selected segment (`.ui-segmented-*` in `src/styles.css`).
//!
//! It is controlled like the Solid control: a click or an arrow key asks the owner for a
//! value, and the group keeps showing the owner's value until the owner changes it. One
//! segment is a tab stop (the selected one, as for native radios); the arrow keys move the
//! focus and ask for the segment they land on.

use super::FocusRing;
use crate::theme::{Rgba, Shadow, ThemeTokens, RADII, TYPOGRAPHY};

/// The keys of a radio group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SegmentedKey {
    /// Arrow right and arrow down: the next segment, wrapping to the first.
    Next,
    /// Arrow left and arrow up: the previous segment, wrapping to the last.
    Previous,
}

impl SegmentedKey {
    /// The segment a key moves to from `from` in a group of `count`; `None` for an
    /// empty group.
    pub fn target(self, from: usize, count: usize) -> Option<usize> {
        if count == 0 {
            return None;
        }
        let from = from.min(count - 1);
        Some(match self {
            Self::Next => (from + 1) % count,
            Self::Previous => (from + count - 1) % count,
        })
    }
}

/// A rectangle relative to the group, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// The rectangle `progress` (0..=1) of the way from `self` to `to`.
    pub fn lerp(self, to: Rect, progress: f32) -> Rect {
        let at = |a: f32, b: f32| a + (b - a) * progress;
        Rect {
            x: at(self.x, to.x),
            y: at(self.y, to.y),
            width: at(self.width, to.width),
            height: at(self.height, to.height),
        }
    }
}

/// What a measurement asks the highlight to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measure {
    /// Nothing is selected: no highlight.
    Hidden,
    /// The same layout and target as before: leave it, including a slide in flight.
    Unchanged,
    /// Jump to the rectangle without a transition.
    Snap(Rect),
    /// Slide from the rectangle the highlight was at.
    Slide { from: Rect, to: Rect },
}

/// Where the highlight is: a port of `measureSegmentedHighlight`. A new selection slides
/// when the layout of the segments (their rectangles and labels) is the same as at the
/// last measurement; any change of layout (a resize, a translation) snaps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HighlightTrack {
    previous: Option<Measured>,
}

#[derive(Debug, Clone, PartialEq)]
struct Measured {
    bounds: Vec<Rect>,
    labels: Vec<String>,
    target: Rect,
}

impl HighlightTrack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Measures the segments. `animate` is true when the selection or the options
    /// changed since the last measurement, false when only the layout may have (the
    /// Solid control's `ResizeObserver`).
    pub fn measure(
        &mut self,
        bounds: &[Rect],
        labels: &[&str],
        selected: Option<usize>,
        animate: bool,
    ) -> Measure {
        self.measure_from(bounds, labels, selected, animate, None)
    }

    /// Like [`Self::measure`], starting an interrupted slide from `current` (the live
    /// interpolated rectangle of an in-flight slide) instead of jumping to the previous
    /// discrete target.
    pub fn measure_from(
        &mut self,
        bounds: &[Rect],
        labels: &[&str],
        selected: Option<usize>,
        animate: bool,
        current: Option<Rect>,
    ) -> Measure {
        let Some(target) = selected.and_then(|index| bounds.get(index)).copied() else {
            self.previous = None;
            return Measure::Hidden;
        };
        let same_layout = self.previous.as_ref().is_some_and(|previous| {
            previous.bounds == bounds
                && previous.labels.len() == labels.len()
                && previous.labels.iter().zip(labels).all(|(a, b)| a == b)
        });
        let previous_target = self.previous.as_ref().map(|previous| previous.target);
        if same_layout && previous_target == Some(target) {
            return Measure::Unchanged;
        }
        let from = current.or(previous_target);
        let outcome = match from {
            Some(from) if animate && same_layout => Measure::Slide { from, to: target },
            _ => Measure::Snap(target),
        };
        self.previous = Some(Measured {
            bounds: bounds.to_vec(),
            labels: labels.iter().map(|label| (*label).to_owned()).collect(),
            target,
        });
        outcome
    }

    /// The rectangle the highlight ends at, once measured.
    pub fn target(&self) -> Option<Rect> {
        self.previous.as_ref().map(|previous| previous.target)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentedVisuals {
    /// The shell height (`28px`).
    pub height: f32,
    /// Each segment's height (`22px`).
    pub segment_height: f32,
    /// The container: `bg_input`.
    pub background: Rgba,
    /// Its 1px edge: `border_subtle`.
    pub ring: Rgba,
    /// `RADII.md` (8) of the container.
    pub radius: f32,
    /// `padding: 2px` inside the 1px border (`28 - 2*1 - 2*2 = 22`).
    pub padding: f32,
    /// `gap-0.5`
    pub gap: f32,
    /// A segment: `padding: 0 10px`.
    pub label_padding_x: f32,
    pub label_padding_y: f32,
    /// `RADII.sm` (6) of a segment and of the highlight.
    pub label_radius: f32,
    /// `label-sm`: 12/16 (`500` rest, `600` active).
    pub font_size: f32,
    pub line_height: f32,
    /// An unselected segment: `text_secondary`.
    pub text: Rgba,
    /// An unselected segment under the pointer: `text_primary`.
    pub hover_text: Rgba,
    /// The selected segment: `text_primary`.
    pub selected_text: Rgba,
    /// Rest label weight (`500`).
    pub label_weight: f32,
    /// Active label weight (`600`, also used by the hidden reserve copy so width never shifts).
    pub selected_weight: f32,
    /// An unselected segment under the pointer: `bg_hover`.
    pub hover_background: Rgba,
    /// The highlight behind the selected segment: `bg_elevated` with `1px border_default`
    /// and `shadows.sm`.
    pub highlight: Rgba,
    pub highlight_border: Rgba,
    pub highlight_shadows: &'static [Shadow],
    /// A 2px `accent` outline at 2px.
    pub focus_ring: FocusRing,
}

pub fn segmented_visuals(tokens: &ThemeTokens) -> SegmentedVisuals {
    let roles = &tokens.roles;
    SegmentedVisuals {
        height: 28.0,
        segment_height: 22.0,
        background: roles.bg_input,
        ring: roles.border_subtle,
        radius: RADII.md,
        padding: 2.0,
        gap: 2.0,
        label_padding_x: 10.0,
        label_padding_y: 0.0,
        label_radius: RADII.sm,
        font_size: TYPOGRAPHY.label_sm.size,
        line_height: TYPOGRAPHY.label_sm.line_height_px(),
        text: roles.text_secondary,
        hover_text: roles.text_primary,
        selected_text: roles.text_primary,
        label_weight: TYPOGRAPHY.weight_medium,
        selected_weight: TYPOGRAPHY.weight_semibold,
        hover_background: roles.bg_hover,
        highlight: roles.bg_elevated,
        highlight_border: roles.border_default,
        highlight_shadows: tokens.shadows.sm,
        focus_ring: FocusRing {
            color: roles.accent,
            width: 2.0,
            offset: 2.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects(width: f32) -> Vec<Rect> {
        (0..3)
            .map(|index| Rect {
                x: index as f32 * width + 3.0,
                y: 3.0,
                width,
                height: 26.0,
            })
            .collect()
    }

    const LABELS: [&str; 3] = ["All", "Images", "Video"];

    /// The segmented toolbar of the gallery mockups: the container `p-0.5 rounded-md
    /// border` on `surface-container-low` (light) or `surface-container-lowest` (dark),
    /// the active tab `rounded-sm bg-primary text-on-primary shadow-sm`, the others
    /// `text-on-surface hover:bg-surface-container-high`, all in `label-md`.
    #[test]
    fn the_segments_follow_the_design() {
        for theme in crate::theme::Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let visuals = segmented_visuals(tokens);
            assert_eq!(visuals.highlight, roles.bg_elevated);
            assert_eq!(visuals.highlight_border, roles.border_default);
            assert_eq!(visuals.selected_text, roles.text_primary);
            assert_eq!(visuals.text, roles.text_secondary);
            assert_eq!(visuals.hover_text, roles.text_primary);
            assert_eq!(visuals.hover_background, roles.bg_hover);
            assert_eq!(visuals.highlight_shadows, tokens.shadows.sm);
            assert_eq!(visuals.focus_ring.color, roles.accent);
            assert_eq!(visuals.background, roles.bg_input);
            assert_eq!(visuals.ring, roles.border_subtle);
            assert_eq!((visuals.height, visuals.segment_height), (28.0, 22.0));
            assert_eq!(
                (
                    visuals.radius,
                    visuals.label_radius,
                    visuals.padding,
                    visuals.gap
                ),
                (RADII.md, RADII.sm, 2.0, 2.0)
            );
            assert_eq!(
                (
                    visuals.font_size,
                    visuals.line_height,
                    visuals.label_padding_x,
                    visuals.label_padding_y,
                    visuals.label_weight,
                    visuals.selected_weight,
                ),
                (12.0, 16.0, 10.0, 0.0, 500.0, 600.0)
            );
        }
    }

    #[test]
    fn arrow_keys_wrap_around_the_group() {
        assert_eq!(SegmentedKey::Next.target(0, 3), Some(1));
        assert_eq!(SegmentedKey::Next.target(2, 3), Some(0));
        assert_eq!(SegmentedKey::Previous.target(0, 3), Some(2));
        assert_eq!(SegmentedKey::Previous.target(1, 3), Some(0));
        assert_eq!(SegmentedKey::Next.target(0, 0), None);
        assert_eq!(
            SegmentedKey::Next.target(9, 3),
            Some(0),
            "out of range counts as last"
        );
    }

    /// Port of "slides selection but snaps changed layout and translation".
    #[test]
    fn slides_a_new_selection_and_snaps_a_changed_layout() {
        let mut track = HighlightTrack::new();
        let narrow = rects(70.0);

        let first = track.measure(&narrow, &LABELS, Some(0), true);
        assert_eq!(first, Measure::Snap(narrow[0]), "the first placement snaps");
        assert_eq!(
            (narrow[0].x, narrow[0].y, narrow[0].width),
            (3.0, 3.0, 70.0)
        );

        let video = track.measure(&narrow, &LABELS, Some(2), true);
        assert_eq!(
            video,
            Measure::Slide {
                from: narrow[0],
                to: narrow[2]
            }
        );
        assert_eq!(narrow[2].x, 143.0);

        // An observer notification with the same layout keeps the slide going.
        assert_eq!(
            track.measure(&narrow, &LABELS, Some(2), false),
            Measure::Unchanged
        );

        let wide = rects(80.0);
        assert_eq!(
            track.measure(&wide, &LABELS, Some(2), false),
            Measure::Snap(wide[2])
        );
        assert_eq!((wide[2].x, wide[2].width), (163.0, 80.0));

        assert!(matches!(
            track.measure(&wide, &LABELS, Some(1), true),
            Measure::Slide { .. }
        ));

        let translated = ["Translated All", "Translated Images", "Translated Video"];
        assert_eq!(
            track.measure(&wide, &translated, Some(1), true),
            Measure::Snap(wide[1]),
            "new labels snap even when the rectangles stay"
        );
    }

    #[test]
    fn no_selection_hides_the_highlight_and_the_next_one_snaps() {
        let mut track = HighlightTrack::new();
        let bounds = rects(70.0);
        track.measure(&bounds, &LABELS, Some(1), true);

        assert_eq!(track.measure(&bounds, &LABELS, None, true), Measure::Hidden);
        assert_eq!(track.target(), None);
        assert_eq!(
            track.measure(&bounds, &LABELS, Some(9), true),
            Measure::Hidden
        );
        assert_eq!(
            track.measure(&bounds, &LABELS, Some(0), true),
            Measure::Snap(bounds[0])
        );
    }

    #[test]
    fn the_track_reports_the_rectangle_the_highlight_ends_at() {
        let mut track = HighlightTrack::new();
        assert_eq!(track.target(), None);
        let bounds = rects(70.0);
        track.measure(&bounds, &LABELS, Some(0), true);
        assert_eq!(track.target(), Some(bounds[0]));
        track.measure(&bounds, &LABELS, Some(2), true);
        assert_eq!(track.target(), Some(bounds[2]));
    }

    #[test]
    fn rectangles_interpolate_linearly() {
        let from = Rect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 20.0,
        };
        let to = Rect {
            x: 100.0,
            y: 10.0,
            width: 30.0,
            height: 20.0,
        };
        assert_eq!(from.lerp(to, 0.0), from);
        assert_eq!(from.lerp(to, 1.0), to);
        assert_eq!(
            from.lerp(to, 0.5),
            Rect {
                x: 50.0,
                y: 5.0,
                width: 20.0,
                height: 20.0
            }
        );
    }

    #[test]
    fn interrupted_slide_starts_from_in_flight_rect_instead_of_discrete_target() {
        let mut track = HighlightTrack::new();
        let bounds = rects(70.0);
        assert_eq!(
            track.measure_from(&bounds, &LABELS, Some(0), true, None),
            Measure::Snap(bounds[0])
        );
        assert_eq!(
            track.measure_from(&bounds, &LABELS, Some(2), true, Some(bounds[0])),
            Measure::Slide {
                from: bounds[0],
                to: bounds[2]
            }
        );
        // Interrupted mid-flight (<110ms) back to segment 0: starts from interpolated `mid`.
        let mid = bounds[0].lerp(bounds[2], 0.4);
        assert_eq!(
            track.measure_from(&bounds, &LABELS, Some(0), true, Some(mid)),
            Measure::Slide {
                from: mid,
                to: bounds[0]
            }
        );
        // Layout resize still snaps cleanly.
        let wide = rects(80.0);
        assert_eq!(
            track.measure_from(&wide, &LABELS, Some(0), true, Some(mid)),
            Measure::Snap(wide[0])
        );
    }
}
