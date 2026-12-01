//! The outline of the main window (ADR 0070): rounded with a shadow margin while the
//! window floats freely and draws its own frame, a plain rectangle otherwise. The
//! rule is `media_tagger_client::window_chrome::WindowShape::of`; this module reads
//! what it needs from the window, and gives the layers drawn over the whole window
//! (the lightbox, modal dialogs) the box they cover.

use gpui::{point, px, size, App, Bounds, Decorations, Global, Pixels, Window};
use media_tagger_client::window_chrome::WindowShape;

use crate::views::chrome::window_state;

/// A shape every window takes regardless of the platform: window tests draw the
/// rounded outline with it, which the headless platform would never grant.
#[derive(Default)]
struct ForcedShape(Option<WindowShape>);

impl Global for ForcedShape {}

/// Makes every window take `shape`, or go back to the platform's rule.
pub fn force_shape(shape: Option<WindowShape>, cx: &mut App) {
    cx.set_global(ForcedShape(shape));
}

/// The shape of `window` now.
pub fn shape(window: &Window, cx: &App) -> WindowShape {
    if let Some(shape) = cx.try_global::<ForcedShape>().and_then(|forced| forced.0) {
        return shape;
    }
    let (client, tiled) = match window.window_decorations() {
        Decorations::Client { tiling } => (
            true,
            tiling.top || tiling.left || tiling.right || tiling.bottom,
        ),
        Decorations::Server => (false, false),
    };
    WindowShape::of(window_state(window), client, tiled)
}

/// The window's own box, inside the shadow margin, in window coordinates.
pub fn content_bounds(window: &Window, cx: &App) -> Bounds<Pixels> {
    let inset = shape(window, cx).inset;
    let viewport = window.viewport_size();
    Bounds::new(
        point(px(inset), px(inset)),
        size(
            (viewport.width - px(2.0 * inset)).max(px(0.0)),
            (viewport.height - px(2.0 * inset)).max(px(0.0)),
        ),
    )
}
