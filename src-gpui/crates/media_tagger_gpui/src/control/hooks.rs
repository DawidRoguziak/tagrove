//! What the views tell the E2E control surface (ADR 0053). Each function is a call a
//! view makes where something happens that no model knows: a frame is drawn, a
//! tooltip shows, a timer of the view starts.
//!
//! In a build without the surface (every build but the E2E profile's, and the
//! integration tests) the bodies are empty and the calls compile to nothing. With it
//! they write into the UI thread's own notes (`control::state`), which the surface
//! reads. A hook never changes what the application does.

use std::time::Duration;

use gpui::App;
use media_tagger_client::probe::Busy;

/// The window's root view is being rendered: a frame is drawn. What the frame
/// before it noted about itself (the tooltip) is forgotten. With the frame log on
/// (`control::frames`), the frame's line is written once the window has drawn it:
/// GPUI runs what is deferred here after the draw and the hand-over to the renderer.
#[inline]
pub fn frame_drawn(cx: &mut App) {
    #[cfg(any(e2e_profile, test))]
    {
        super::state::frame_drawn();
        if super::frames::frame_started(super::state::draws()) {
            cx.defer(|_| super::frames::frame_ended());
        }
    }
    #[cfg(not(any(e2e_profile, test)))]
    let _ = cx;
}

/// The tooltip of `element` is drawn in this frame, with `text`.
///
/// `element` tells the element from every other one that is drawn, whatever their
/// texts; `None` is an element that cannot be told yet.
#[inline]
pub fn tooltip_drawn(text: &str, element: Option<usize>) {
    #[cfg(any(e2e_profile, test))]
    super::state::tooltip_drawn(text, element);
    #[cfg(not(any(e2e_profile, test)))]
    let _ = (text, element);
}

/// The pointer moved over `element`, which has a tooltip, with a button `held` or
/// not: unless the tooltip of this element shows already, GPUI shows it once `delay`
/// has passed. The tooltip of another element that still shows changes nothing.
#[inline]
pub fn tooltip_may_show(held: bool, delay: Duration, element: Option<usize>) {
    #[cfg(any(e2e_profile, test))]
    super::state::tooltip_may_show(held, delay, element);
    #[cfg(not(any(e2e_profile, test)))]
    let _ = (held, delay, element);
}

/// The frame being drawn shows a new frame of the lightbox's video or of an
/// animation (epic E20): the E2E surface does not count it as drawing when that is
/// all it shows (`IdleWatch`). Several calls in one frame count once.
#[inline]
pub fn media_frame_drawn() {
    #[cfg(any(e2e_profile, test))]
    super::state::media_frame_drawn();
}

/// A press took away the tooltip that waited for its delay.
#[inline]
pub fn tooltip_cancelled() {
    #[cfg(any(e2e_profile, test))]
    super::state::clear(Busy::TooltipDelay);
}

/// A timer of a view will change what the window shows in `duration`: the
/// application is busy with `reason` until then.
#[inline]
pub fn busy_for(reason: Busy, duration: Duration) {
    #[cfg(any(e2e_profile, test))]
    super::state::busy_for(reason, duration);
    #[cfg(not(any(e2e_profile, test)))]
    let _ = (reason, duration);
}
