//! The headless-renderer helpers of the window tests, shared by the test binaries
//! `gallery`, `lightbox` and `views` through `#[path]` in their `support.rs`.

use std::path::PathBuf;

/// Whether the headless renderer is available. Without one the test is skipped, unless
/// `MEDIATAGGER_GPUI_REQUIRE_RENDERER` is set, which turns the skip into a failure.
pub fn renderer_available() -> bool {
    match gpui_platform::current_headless_renderer() {
        Ok(_) => true,
        Err(error) => {
            if std::env::var_os("MEDIATAGGER_GPUI_REQUIRE_RENDERER").is_some() {
                panic!("no headless renderer: {error:#}");
            }
            eprintln!("skipped: no GPU adapter for the headless renderer ({error:#})");
            false
        }
    }
}

/// Where a test leaves the PNG of a state for review: `MEDIATAGGER_GPUI_SCREENSHOT_DIR`
/// joined with `name`, or nothing when the variable is not set.
pub fn screenshot_target(name: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("MEDIATAGGER_GPUI_SCREENSHOT_DIR")?);
    Some(dir.join(name))
}
