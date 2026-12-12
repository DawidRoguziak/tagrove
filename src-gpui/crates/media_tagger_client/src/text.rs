//! The editing model of the single-line text field (epic E04). GPUI ships no text
//! field, so the port has its own: this module is everything about it that needs no
//! GUI, and `media_tagger_gpui::ui::text_input` draws it and feeds it input.
//!
//! - [`LineEditor`]: the buffer with its selection, the composition of an input
//!   method, the undo history and an optional filter for what may be entered.
//! - [`boundary`]: where the caret may stand (extended grapheme clusters) and where
//!   words start and end.
//! - [`utf16`]: UTF-8 byte offsets of the buffer ↔ UTF-16 offsets of the platform's
//!   input protocol. Every conversion ends on a character boundary.
//! - [`single_line`]: what the field keeps of inserted text (no line breaks).
//! - [`KEYMAP`], [`Command`]: which key does what.
//! - [`scroll_to_reveal`]: the horizontal shift that keeps the caret visible.
//! - [`CaretBlink`]: when the caret is shown, as a state machine without a timer.
//! - [`DragAutoscroll`]: the beat of a selection dragged past the field's edge.
//! - [`a11y`]: the text runs and positions assistive technology reads.
//! - [`style_runs`], [`field_visuals`]: how the line and its frame are drawn.
//!
//! # Origin and licence
//!
//! The field started as `crates/gpui/examples/input.rs` of the Zed repository
//! (<https://github.com/zed-industries/zed>, commit
//! `d01b134cddf5e4f71964deb2d6f81cdb38fcf1e7`; Copyright 2022 - 2025 Zed Industries,
//! Inc.; Apache License, Version 2.0, whose full text is `LICENSES/Apache-2.0.txt` at
//! the root of this repository). What that example kept in its view and this module
//! took over, changed, is in four files, each with its own notice: the offset
//! conversions in `text/utf16.rs`, the steps by grapheme cluster in `text/boundary.rs`,
//! the answers to the platform's input protocol in `text/editor.rs` and two cases of
//! `text/tests.rs`. The other files of the module are Tagrove's own.

pub mod a11y;
pub mod boundary;
pub mod utf16;

mod autoscroll;
mod blink;
mod editor;
mod history;
mod keymap;
mod runs;
mod sanitize;
mod scroll;
mod visuals;

#[cfg(test)]
mod tests;

pub use autoscroll::{outside_horizontally, DragAutoscroll, DRAG_AUTOSCROLL_INTERVAL};
pub use blink::{CaretBlink, CARET_BLINK_PHASE};
pub use editor::{Change, Edit, FocusCause, LineEditor, Selection};
pub use history::MAX_UNDO_STEPS;
pub use keymap::{command_for, Command, KEYMAP};
pub use runs::{style_runs, RunSpec};
pub use sanitize::single_line;
pub use scroll::scroll_to_reveal;
pub use visuals::{
    field_visuals, FieldChrome, FieldSize, FieldState, FieldVisuals, CARET_WIDTH,
    FRAMED_DISABLED_PLACEHOLDER_PERCENT, FRAMED_DISABLED_TEXT_PERCENT,
};
