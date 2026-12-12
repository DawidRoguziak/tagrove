//! `UiProgressBar` in Design System v3.1 — Precision Studio (`docs/design-v3/components.md` §9):
//! `4px` `RADII.full` track on `bg_active`, fill in `accent` / `success` / `danger_solid`,
//! indeterminate sweep paused under reduced motion.

use crate::theme::{Rgba, ThemeTokens, RADII, TYPOGRAPHY};

/// Semantic fill colour of a progress bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ProgressTone {
    #[default]
    Accent,
    Success,
    Danger,
}

/// What the bar shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProgressValue {
    /// `value` of `max`; drawn as a fraction clamped to 0..=1.
    Determinate { value: f64, max: f64 },
    /// No value (`<progress>` without one): a moving stripe.
    Indeterminate,
}

impl ProgressValue {
    /// `value` / `max` clamped to 0..=1 as a `<progress>` element draws it; `None`
    /// for an indeterminate bar. A `max` that is not positive counts as 1, as in HTML.
    pub fn fraction(self) -> Option<f64> {
        match self {
            Self::Indeterminate => None,
            Self::Determinate { value, max } => {
                let max = if max.is_finite() && max > 0.0 {
                    max
                } else {
                    1.0
                };
                let value = if value.is_finite() { value } else { 0.0 };
                Some((value / max).clamp(0.0, 1.0))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressVisuals {
    /// The track: `bg_active`.
    pub track: Rgba,
    /// The filled part: `accent`, `success`, or `danger_solid`.
    pub fill: Rgba,
    pub label: Rgba,
    /// `4px` height.
    pub height: f32,
    /// `RADII.full` pill.
    pub radius: f32,
    /// `max-w-[420px]` of the row.
    pub max_width: f32,
    /// `gap-3` between bar and label.
    pub gap: f32,
    /// `label-sm` (`12/16`).
    pub label_size: f32,
    pub label_line_height: f32,
    /// The indeterminate stripe covers this share of the track (`36%`).
    pub stripe_width: f32,
    /// One sweep of the indeterminate stripe (`1100ms` linear infinite).
    pub stripe_period_ms: u64,
}

pub fn progress_visuals(tokens: &ThemeTokens) -> ProgressVisuals {
    progress_visuals_for(tokens, ProgressTone::Accent)
}

pub fn progress_visuals_for(tokens: &ThemeTokens, tone: ProgressTone) -> ProgressVisuals {
    let roles = &tokens.roles;
    let fill = match tone {
        ProgressTone::Accent => roles.accent,
        ProgressTone::Success => roles.success,
        ProgressTone::Danger => roles.danger_solid,
    };
    ProgressVisuals {
        track: roles.bg_active,
        fill,
        label: roles.text_primary,
        height: 4.0,
        radius: RADII.full,
        max_width: 420.0,
        gap: 12.0,
        label_size: TYPOGRAPHY.label_sm.size,
        label_line_height: TYPOGRAPHY.label_sm.line_height_px(),
        stripe_width: 0.36,
        stripe_period_ms: 1100,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Theme, DARK};

    #[test]
    fn the_fraction_is_clamped_like_a_progress_element() {
        let at = |value, max| ProgressValue::Determinate { value, max }.fraction();
        assert_eq!(at(25.0, 100.0), Some(0.25));
        assert_eq!(at(150.0, 100.0), Some(1.0));
        assert_eq!(at(-5.0, 100.0), Some(0.0));
        assert_eq!(at(0.5, 0.0), Some(0.5), "max 0 counts as 1");
        assert_eq!(at(f64::NAN, 10.0), Some(0.0));
        assert_eq!(ProgressValue::Indeterminate.fraction(), None);
    }

    #[test]
    fn the_bar_uses_precision_studio_tones_and_4px_track() {
        let visuals = progress_visuals(&DARK);
        assert_eq!(visuals.fill, DARK.roles.accent);
        assert_eq!(visuals.track, DARK.roles.bg_active);
        assert_eq!(visuals.label, DARK.roles.text_primary);
        assert_eq!(
            (visuals.height, visuals.radius, visuals.max_width),
            (4.0, RADII.full, 420.0)
        );
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            assert_eq!(
                progress_visuals_for(tokens, ProgressTone::Accent).fill,
                tokens.roles.accent
            );
            assert_eq!(
                progress_visuals_for(tokens, ProgressTone::Success).fill,
                tokens.roles.success
            );
            assert_eq!(
                progress_visuals_for(tokens, ProgressTone::Danger).fill,
                tokens.roles.danger_solid
            );
        }
    }
}
