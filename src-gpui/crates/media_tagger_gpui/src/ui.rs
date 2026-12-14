//! Building blocks of the views: what GPUI does not ship and every screen needs.
//!
//! - [`theme`], [`fonts`], [`assets`]: the active theme as a global, the bundled fonts
//!   and the icon files.
//! - Controls of `src/ui/controls`: [`button`] (with icon buttons), [`chip`],
//!   [`alert`], [`progress`], [`slider`], [`color_picker`] (with its [`checkerboard`]), [`segmented`], [`switch`], [`spinner`],
//!   [`icon`], [`tooltip`], and the text field of epic E04, [`text_input`]; the
//!   Tagrove [`logo`]; the overlay [`scrollbar`] of the scrollers besides the gallery.
//! - The overlay layer of `src/ui/overlays`: [`layers`] (Escape, Tab, focus restore)
//!   and [`modal`]; when a focus ring shows, [`focus_visible`].

pub mod alert;
pub mod assets;
pub mod badge;
pub mod button;
pub mod checkerboard;
pub mod chip;
pub mod color_picker;
pub mod disclosure;
pub mod empty_state;
pub mod focus_visible;
pub mod fonts;
pub mod icon;
pub mod layers;
pub mod logo;
pub mod modal;
pub mod motion;
pub mod progress;
pub mod scrollbar;
pub mod segmented;
pub mod slider;
pub mod spinner;
pub mod switch;
pub mod tag_chip;
pub mod text_input;
pub mod theme;
pub mod tooltip;
pub mod tutorial_assets;
pub mod window_frame;

use gpui::App;

/// Sets up the building blocks: the theme global, the layer stack and the key bindings
/// of every control. Call once at startup, before a window opens. Every binding has a
/// key context (ADR 0038); the layer stack's bindings sit at the root of the window,
/// every control's deeper.
pub fn init(cx: &mut App) {
    theme::init(cx);
    motion::init(cx);
    layers::init(cx);
    focus_visible::init(cx);
    tooltip::init(cx);
    text_input::init(cx);
    slider::init(cx);
    color_picker::init(cx);
    segmented::init(cx);
}
