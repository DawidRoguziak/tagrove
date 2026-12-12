//! The active motion preference as a GPUI global (`ActiveMotion`), combining the user's
//! [`MotionPreference`] with GPUI's OS-level `cx.reduce_motion()` (ADR 0085).

use gpui::{App, Global};
use media_tagger_client::prefs::MotionPreference;

/// The user's motion preference (`System | Reduce | Full`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActiveMotion(pub MotionPreference);

impl Global for ActiveMotion {}

/// Sets the default motion preference unless one is set. Part of `ui::init`.
pub fn init(cx: &mut App) {
    if !cx.has_global::<ActiveMotion>() {
        cx.set_global(ActiveMotion::default());
    }
}

/// The active motion preference; [`MotionPreference::System`] before [`init`].
pub fn active(cx: &App) -> MotionPreference {
    cx.try_global::<ActiveMotion>()
        .map(|motion| motion.0)
        .unwrap_or_default()
}

/// Updates the active motion preference and redraws every window if it changed.
pub fn set_active(motion: MotionPreference, cx: &mut App) {
    if cx.try_global::<ActiveMotion>().map(|active| active.0) == Some(motion) {
        return;
    }
    cx.set_global(ActiveMotion(motion));
    cx.refresh_windows();
}

/// Whether UI transitions should collapse to zero duration (`0ms`).
///
/// Combines [`ActiveMotion`] with GPUI's OS-level `cx.reduce_motion()`:
/// - `System` -> `cx.reduce_motion()`
/// - `Reduce` -> `true`
/// - `Full` -> `false`
pub fn effective_reduce_motion(cx: &App) -> bool {
    active(cx).effective_reduce_motion(cx.reduce_motion())
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use media_tagger_client::prefs::MotionPreference;

    use super::{active, effective_reduce_motion, init, set_active};

    #[gpui::test]
    fn active_motion_overrides_os_reduce_motion(cx: &mut TestAppContext) {
        cx.update(|cx| {
            init(cx);
            assert_eq!(active(cx), MotionPreference::System);
            assert_eq!(effective_reduce_motion(cx), cx.reduce_motion());

            set_active(MotionPreference::Reduce, cx);
            assert_eq!(active(cx), MotionPreference::Reduce);
            assert!(effective_reduce_motion(cx));

            set_active(MotionPreference::Full, cx);
            assert_eq!(active(cx), MotionPreference::Full);
            assert!(!effective_reduce_motion(cx));

            set_active(MotionPreference::System, cx);
            assert_eq!(effective_reduce_motion(cx), cx.reduce_motion());
        });
    }
}
