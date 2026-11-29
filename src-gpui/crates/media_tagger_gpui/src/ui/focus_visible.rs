//! When the focused element of a window draws its focus ring (`:focus-visible`).
//!
//! The rule is `media_tagger_client::controls::FocusVisible`; this module keeps one per
//! window in a GPUI global and feeds it: every key press through a keystroke
//! interceptor (before any handler, so a key some control consumes counts too), every
//! press of a pointer button through a window listener in the capture phase that
//! [`layers::root`](super::layers::root) draws ([`press_listener`]), and a press on an
//! overlay scrollbar, which leaves the focus where it is, through [`press_kept_focus`].
//! A pointer move changes nothing, where the pinned GPUI's
//! `Window::last_input_was_keyboard` ends with every move (ADR 0056). A window's entry
//! is one flag and is kept until the application ends.
//!
//! An element that draws a ring asks [`ring_shows`]; one that draws something else
//! for a keyboard focus asks [`is_visible`]. Text fields do not ask: WebKit draws their
//! ring whenever they have the focus.

use std::collections::HashMap;

use gpui::{
    canvas, prelude::*, App, DispatchPhase, FocusHandle, Global, KeystrokeEvent, MouseDownEvent,
    Window, WindowId,
};
use media_tagger_client::controls::{FocusKey, FocusVisible};

#[derive(Default)]
struct FocusVisibility {
    windows: HashMap<WindowId, FocusVisible>,
}

impl Global for FocusVisibility {}

/// Starts following the keyboard. Part of `ui::init`; the presses come through
/// [`press_listener`], which [`layers::root`](super::layers::root) draws in every window.
pub fn init(cx: &mut App) {
    if cx.has_global::<FocusVisibility>() {
        return;
    }
    cx.set_global(FocusVisibility::default());
    cx.intercept_keystrokes(|event: &KeystrokeEvent, window, cx| {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let key = FocusKey {
            key: &keystroke.key,
            types_text: keystroke
                .key_char
                .as_deref()
                .is_some_and(|text| !text.is_empty()),
            shift: modifiers.shift,
            other_modifier: modifiers.control
                || modifiers.alt
                || modifiers.platform
                || modifiers.function,
        };
        update(window, cx, |focus| focus.key(key));
    })
    .detach();
}

fn update(window: &mut Window, cx: &mut App, change: impl FnOnce(&mut FocusVisible) -> bool) {
    let id = window.window_handle().window_id();
    let changed = change(
        cx.default_global::<FocusVisibility>()
            .windows
            .entry(id)
            .or_default(),
    );
    if changed {
        window.refresh();
    }
}

/// A button of the pointer went down in `window`.
fn press(window: &mut Window, cx: &mut App) {
    update(window, cx, FocusVisible::press);
}

/// An element without size that hears every press of a pointer button in its window, in
/// the capture phase, before any element under the pointer handles it. A window
/// listener rather than an element's: an element hears a press only where its hitbox
/// is hovered, and an overlay scrollbar's strip occludes the root's.
pub fn press_listener() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    press(window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// The press that went down last landed on something that keeps the focus where it is
/// (an overlay scrollbar): the ring is as before the press.
pub fn press_kept_focus(window: &mut Window, cx: &mut App) {
    update(window, cx, FocusVisible::press_kept_focus);
}

/// Whether the focused element of `window` shows its ring.
pub fn is_visible(window: &Window, cx: &App) -> bool {
    cx.try_global::<FocusVisibility>()
        .and_then(|state| state.windows.get(&window.window_handle().window_id()))
        .is_some_and(FocusVisible::is_visible)
}

/// Whether the element of `handle` draws its focus ring: it has the focus, and the
/// window shows a ring.
pub fn ring_shows(handle: &FocusHandle, window: &Window, cx: &App) -> bool {
    handle.is_focused(window) && is_visible(window, cx)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Every focus ring follows this module: a view that reads GPUI's own keyboard mode
    /// (`Window::last_input_was_keyboard`, or the `focus_visible` style of an element)
    /// loses its ring on a pointer move.
    #[test]
    fn no_source_reads_gpui_s_keyboard_mode_for_a_ring() {
        fn walk(dir: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).expect("a source directory") {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    walk(&path, found);
                    continue;
                }
                let source = std::fs::read_to_string(&path).expect("a source");
                // Split, so this test does not find itself.
                let needles = [
                    concat!(".last_input_was", "_keyboard("),
                    concat!(".focus", "_visible("),
                ];
                if needles.iter().any(|needle| source.contains(needle)) {
                    found.push(path.display().to_string());
                }
            }
        }
        let mut found = Vec::new();
        walk(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        assert_eq!(found, Vec::<String>::new());
    }
}
