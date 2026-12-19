//! What the views tell the E2E control surface (ADR 0053). Each function is a call a
//! view makes where something happens that no model knows: a frame is drawn, a
//! tooltip shows, a timer of the view starts.
//!
//! In a build without the surface (every build but the E2E profile's, and the
//! integration tests) the bodies are empty and the calls compile to nothing. With it
//! they write into the UI thread's own notes (`control::state`), which the surface
//! reads. A hook never changes what the application does, except [`dialog_answer`]
//! (ADR 0063).

use std::time::Duration;

use gpui::{App, IntoElement};
/// The names [`target`] takes (the allowlist of ADR 0063).
pub use media_tagger_client::probe::Target;
use media_tagger_client::probe::{Busy, DialogAnswer};

/// Names `element` as `target` for the E2E control surface's `locate` request (ADR
/// 0063): where the element is drawn, cut to what its scrollers and clips let show,
/// is noted in its prepaint. One call around the element a view names, last in the
/// element's builder chain.
///
/// In a build without the surface it hands `element` back as it is: the target
/// costs nothing, and the element tree is the one without the call. With it, the
/// element is wrapped in one that takes its child's layout node and only notes the
/// child's bounds, so the layout is the same.
#[cfg(any(e2e_profile, test))]
#[inline]
pub fn target<E: IntoElement>(target: Target<'_>, element: E) -> impl IntoElement {
    targeted::Targeted {
        name: target.name(),
        child: element.into_any_element(),
    }
}

/// See the other definition: without the surface, the element itself.
#[cfg(not(any(e2e_profile, test)))]
#[inline(always)]
pub fn target<E: IntoElement>(target: Target<'_>, element: E) -> impl IntoElement {
    let _ = target;
    element
}

#[cfg(any(e2e_profile, test))]
mod targeted {
    use gpui::{
        AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
        Pixels, Window,
    };
    use media_tagger_client::probe::Located;

    /// The element of [`super::target`].
    pub struct Targeted {
        pub name: String,
        pub child: AnyElement,
    }

    impl Element for Targeted {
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
            // The child's own node: the wrapper adds none, so nothing moves.
            (self.child.request_layout(window, cx), ())
        }

        fn prepaint(
            &mut self,
            _id: Option<&GlobalElementId>,
            _inspector_id: Option<&InspectorElementId>,
            bounds: Bounds<Pixels>,
            _request_layout: &mut Self::RequestLayoutState,
            window: &mut Window,
            cx: &mut App,
        ) -> Self::PrepaintState {
            let shown = bounds.intersect(&window.content_mask().bounds);
            if shown.size.width > Pixels::ZERO && shown.size.height > Pixels::ZERO {
                let scale = f64::from(window.scale_factor());
                let device = |value: Pixels| f64::from(f32::from(value)) * scale;
                super::super::state::target_drawn(
                    std::mem::take(&mut self.name),
                    Located {
                        x: device(shown.origin.x),
                        y: device(shown.origin.y),
                        width: device(shown.size.width),
                        height: device(shown.size.height),
                    },
                );
            }
            self.child.prepaint(window, cx);
        }

        fn paint(
            &mut self,
            _id: Option<&GlobalElementId>,
            _inspector_id: Option<&InspectorElementId>,
            _bounds: Bounds<Pixels>,
            _request_layout: &mut Self::RequestLayoutState,
            _prepaint: &mut Self::PrepaintState,
            window: &mut Window,
            cx: &mut App,
        ) {
            self.child.paint(window, cx);
        }
    }
}

/// Replays retained E2E targets of a mounted `.cached()` view scope when its prepaint
/// is skipped from cache. No-op outside E2E/test builds.
#[inline]
pub fn retain_cached_targets(scope: u64) {
    #[cfg(any(e2e_profile, test))]
    super::state::retain_cached_targets(scope);
    #[cfg(not(any(e2e_profile, test)))]
    let _ = scope;
}

/// Begins prepainting a `.cached()` view scope for E2E targets.
#[inline]
pub fn enter_cached_targets(scope: u64) {
    #[cfg(any(e2e_profile, test))]
    super::state::enter_cached_targets(scope);
    #[cfg(not(any(e2e_profile, test)))]
    let _ = scope;
}

/// Ends prepainting a `.cached()` view scope for E2E targets.
#[inline]
pub fn exit_cached_targets() {
    #[cfg(any(e2e_profile, test))]
    super::state::exit_cached_targets();
}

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

/// A file or folder dialog is about to open: the answer a `dialog` request queued for
/// it, which it takes instead of opening (ADR 0063). Always `None` in a build without
/// the surface. The one hook that changes what the application does, and only in the
/// E2E build, where the desktop portal's dialog cannot be answered.
#[inline]
pub fn dialog_answer() -> Option<DialogAnswer> {
    #[cfg(any(e2e_profile, test))]
    return super::state::take_dialog_answer();
    #[cfg(not(any(e2e_profile, test)))]
    None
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

#[cfg(test)]
pub(crate) fn pending_busy(now: std::time::Instant) -> Vec<Busy> {
    super::state::pending(now)
}

#[cfg(test)]
pub(crate) fn clear_busy(reason: Busy) {
    super::state::clear(reason);
}

#[cfg(test)]
pub(crate) fn located(name: &str) -> Result<media_tagger_client::probe::Located, &'static str> {
    super::state::located(name)
}
