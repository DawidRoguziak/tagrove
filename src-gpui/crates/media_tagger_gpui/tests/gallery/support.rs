//! Helpers shared by the test modules of this binary.

#[path = "../common/render.rs"]
mod render;

pub use render::{renderer_available, screenshot_target};

use gpui::{Bounds, Entity, Modifiers, Pixels, VisualTestContext, WindowHandle};
use media_tagger_core::models::AssetSummary;
use media_tagger_gpui::{runtime::Runtime, views::gallery::GalleryView, views::shell::ShellView};

pub fn runtime(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Entity<Runtime> {
    window
        .read_with(cx, |shell, _| shell.runtime().clone())
        .expect("the window is open")
}

pub fn gallery_view(
    window: &WindowHandle<ShellView>,
    cx: &VisualTestContext,
) -> Entity<GalleryView> {
    window
        .read_with(cx, |shell, _| shell.gallery().cloned())
        .expect("the window is open")
        .expect("the gallery is shown")
}

pub fn ctrl() -> Modifiers {
    Modifiers {
        control: true,
        ..Modifiers::none()
    }
}

pub fn asset(index: usize) -> AssetSummary {
    let id = index as i64 + 1;
    AssetSummary {
        id,
        file_name: format!("asset-{id}.png"),
        preview_path: None,
        kind: "image".to_owned(),
        modified_at: 0,
        width: None,
        height: None,
        duration_ms: None,
        thumb_version: format!("{id:016x}"),
        is_favorite: false,
        media_group_key: None,
        media_group_order: None,
    }
}

pub const PAGE: usize = 128;

pub fn bounds(selector: String, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    // `debug_bounds` keys by `&'static str`; a test leaks the few names it asks for.
    cx.debug_bounds(Box::leak(selector.into_boxed_str()))
}

/// Shared by `bulk_dock_window` and `bulk_dock_ported`.
pub mod bulk_dock_helpers {
    #[allow(unused_imports)]
    use super::*;

    use gpui::{Bounds, Entity, Pixels, VisualTestContext, WindowHandle};

    use media_tagger_gpui::{views::bulk_dock::BulkDock, views::shell::ShellView};

    pub fn dock(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Entity<BulkDock> {
        gallery_view(window, cx)
            .read_with(cx, |gallery, _| gallery.dock().cloned())
            .expect("the dock is shown in selection mode")
    }

    pub fn shown(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
    }
}
