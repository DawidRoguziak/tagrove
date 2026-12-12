//! The single-line text field. GPUI ships none, and the port takes no component
//! library from a third party (ADR 0036), so this is the field every screen
//! uses: the search box, the tag editor, the group key, the confirmation word.
//!
//! # Origin and licence
//!
//! Parts of this file are derived from `crates/gpui/examples/input.rs` of the Zed
//! repository (<https://github.com/zed-industries/zed>, commit
//! `d01b134cddf5e4f71964deb2d6f81cdb38fcf1e7`, the pinned GPUI revision):
//!
//! Copyright 2022 - 2025 Zed Industries, Inc.
//!
//! That code is licensed under the Apache License, Version 2.0. The full text of the
//! licence, as the Zed repository carries it with this copyright notice, is
//! `LICENSES/Apache-2.0.txt` at the root of this repository (also
//! <https://www.apache.org/licenses/LICENSE-2.0>). The Zed repository has no `NOTICE`
//! file.
//!
//! This file has been changed for Tagrove; the changes are under Tagrove's licence
//! (`LICENSE` at the root). The element that shapes and paints the line, the
//! input-handler glue and the mouse handling started as that example. Changed here:
//! the buffer, its history and every offset conversion moved into
//! `media_tagger_client::text` (whose files carry the same notice where they keep
//! code of the example); added are horizontal scrolling, word and line selection with
//! the mouse, undo and redo, the disabled state, the theme tokens, keys bound in the
//! field's own key context, the blinking caret, the primary selection with its
//! middle-click paste, scrolling while a selection is dragged past the field's edge,
//! the selection of the text when Tab brings the focus, the read-only field, and what
//! the field tells assistive technology.
//!
//! # Keys and the owner of a field
//!
//! [`init`] binds the keys of `media_tagger_client::text::KEYMAP` in the key context
//! [`KEY_CONTEXT`]. GPUI resolves a keystroke to the binding with the deepest matching
//! context, so with the focus in a field these bindings win over a shortcut bound
//! further out, and the shortcut does not fire. Two rules keep that true for every
//! shortcut of the application:
//!
//! - **A shortcut is never bound without a context.** A binding without one counts as
//!   deep as the focused element and, registered later, would take Enter or Ctrl+A
//!   away from the field.
//! - **A shortcut on a key that types a character** (a letter, a digit, Space, with or
//!   without Shift) **uses [`outside_text_input`]** for its context. Key bindings run
//!   before text input, so the field cannot claim such a key itself.
//!
//! A shortcut on a key the field does not use (Ctrl+K, F-keys) fires with the focus in
//! a field, as it does in the Tauri interface.
//!
//! Enter and Escape are dispatched as [`actions::Confirm`] and [`actions::Cancel`]. The
//! field does not handle them, so they bubble to its owner: an element around the
//! field handles them with `on_action`, and calls `cx.propagate()` to pass one on (an
//! Escape that closes nothing). Unhandled, the keystroke falls through to the next
//! binding further out, such as the Escape of a dialog. Arrow up and down are
//! [`actions::Up`] and [`actions::Down`]: an owner that walks a list with them takes them
//! in the capture phase (`capture_action`) and stops propagation; otherwise the caret
//! goes to the start or the end of the line.
//!
//! The owner reads the text with [`TextInput::text`] when the field emits
//! [`TextInputEvent::Changed`]; the field is the only holder of the text being edited.
//!
//! A field that is disabled while it has the focus gives the focus up, which leaves
//! the window without a focused element and so without a key context in the dispatch
//! path. The application shell takes the focus back in `on_focus_lost`.
//!
//! # Caret
//!
//! The caret is drawn only while the field has the focus in the active window, as
//! WebKit draws none in a window without input focus, and there it blinks: shown for
//! `CARET_BLINK_PHASE`, hidden for as long. Every change of the text or the selection
//! and every gain of the focus starts the cycle again with the caret shown, and a
//! held pointer button keeps it shown. The cycle is
//! `media_tagger_client::text::CaretBlink`; the field schedules one redraw for the
//! next change of the caret, and that timer is dropped with the focus, with the
//! window's activity and with the field.
//!
//! # Focus by Tab
//!
//! When Tab or Shift+Tab brings the focus (`ui::layers::TabArrival`), the whole text
//! is selected. A press puts the caret itself, and a focus from code leaves the
//! selection the field had.
//!
//! # Primary selection
//!
//! A selection the user makes is written to the primary selection of X11 and Wayland:
//! at once when it is made with keys, a triple click or Tab, and when the button is
//! released after a drag or a double click. A caret writes nothing, so the last
//! selection stays there. A middle press puts the caret under the pointer and the
//! release pastes the primary selection there, through the same single-line rule and
//! filter as any paste. GPUI reads and writes the primary selection synchronously
//! (`App::read_from_primary`), as it does the clipboard.
//!
//! # A drag past the edge
//!
//! While a selection is dragged with the pointer beyond the left or right edge of the
//! field, the step of the drag is repeated every `DRAG_AUTOSCROLL_INTERVAL`
//! (`media_tagger_client::text::DragAutoscroll`): the line scrolls and the selection
//! grows until the pointer comes back, the button is released or the line ends.
//!
//! # Assistive technology
//!
//! Besides the role `TextInput` and the name given with [`TextInput::set_label`], the
//! field exposes its value, its placeholder, its disabled state, and its text as
//! AccessKit text runs with the caret and the selection as positions in them
//! ([`TextInput::accessibility`], `media_tagger_client::text::a11y`). It takes the
//! actions `SetValue`, `ReplaceSelectedText` and `SetTextSelection`, which go
//! through the editing model like typed input. All of it is built only while
//! assistive technology is connected (`Window::is_a11y_active`).

use std::{
    cell::RefCell,
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    accesskit, div, fill, point, prelude::*, px, relative, rgba, size, AccessibleAction, App,
    Bounds, BoxShadow, ClipboardItem, ContentMask, Context, CursorStyle, DispatchPhase, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, Hsla, InspectorElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, Role, ShapedLine, SharedString,
    Stateful, Style, Subscription, Task, TextAlign, TextRun, UTF16Selection, UnderlineStyle,
    Window,
};
use media_tagger_client::{
    icons::IconName,
    text::{
        a11y::{FieldAccessibility, RunPosition},
        boundary::common_prefix_len,
        field_visuals, outside_horizontally, scroll_to_reveal, style_runs, CaretBlink, Change,
        Command, DragAutoscroll, Edit, FieldChrome, FieldSize, FieldState, FieldVisuals,
        FocusCause, LineEditor, Selection, CARET_WIDTH, KEYMAP,
    },
    theme::{Rgba, Shadow, Theme},
};

use crate::ui::{icon::Icon, layers::TabArrival, theme::shadows_beneath};

/// The key context of a focused text field.
pub const KEY_CONTEXT: &str = "TextInput";

/// The side of a leading icon and the space between it and the text, in pixels.
const LEADING_ICON_SIZE: f32 = 16.0;
const LEADING_ICON_GAP: f32 = 8.0;

/// The actions the keys of a field dispatch.
pub mod actions {
    use gpui::{actions, Action};
    use media_tagger_client::text::Edit;

    actions!(
        text_input,
        [
            /// Copies the selection to the clipboard.
            Copy,
            /// Moves the selection to the clipboard.
            Cut,
            /// Inserts the clipboard's text.
            Paste,
            /// Arrow up: for the owner's list, otherwise the caret goes to the start.
            Up,
            /// Arrow down: for the owner's list, otherwise the caret goes to the end.
            Down,
            /// Enter: for the owner of the field.
            Confirm,
            /// Escape: for the owner of the field.
            Cancel,
        ]
    );

    /// A command that changes the buffer only.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Action)]
    #[action(namespace = text_input, no_json)]
    pub struct EditText(pub Edit);
}

/// The key bindings of a text field: every entry of `KEYMAP`, in [`KEY_CONTEXT`].
pub fn key_bindings() -> Vec<KeyBinding> {
    let context = Some(KEY_CONTEXT);
    KEYMAP
        .iter()
        .map(|&(keystroke, command)| match command {
            Command::Edit(edit) => KeyBinding::new(keystroke, actions::EditText(edit), context),
            Command::Copy => KeyBinding::new(keystroke, actions::Copy, context),
            Command::Cut => KeyBinding::new(keystroke, actions::Cut, context),
            Command::Paste => KeyBinding::new(keystroke, actions::Paste, context),
            Command::Up => KeyBinding::new(keystroke, actions::Up, context),
            Command::Down => KeyBinding::new(keystroke, actions::Down, context),
            Command::Confirm => KeyBinding::new(keystroke, actions::Confirm, context),
            Command::Cancel => KeyBinding::new(keystroke, actions::Cancel, context),
        })
        .collect()
}

/// Registers the key bindings of text fields. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

/// The key context of a shortcut that is bound in `context` and must not fire while a
/// text field has the focus: every shortcut on a key that types a character. See the
/// module documentation.
pub fn outside_text_input(context: &str) -> String {
    format!("({context}) && !{KEY_CONTEXT}")
}

/// What a field tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputEvent {
    /// The text changed, and with it possibly the caret. Text being composed by an
    /// input method counts, as it does for the `input` event of a browser.
    Changed,
    /// The caret or the selection moved and the text is the same.
    SelectionChanged,
}

/// What the platform's text services have not been told yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum PlatformNotice {
    Selection,
    Content,
}

/// A selection the pointer is dragging.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Drag {
    Characters,
    /// Started with a double click on the word at this range.
    Words(Range<usize>),
}

/// The line as the last frame drew it: what pointer positions and the platform's
/// questions about bounds are answered from.
struct PaintedLine {
    line: ShapedLine,
    bounds: Bounds<Pixels>,
    scroll: Pixels,
    /// The line shows the placeholder, not the text.
    placeholder: bool,
    /// The field had the focus.
    focused: bool,
    /// The caret was drawn.
    caret: bool,
    /// The line height the glyphs were placed in.
    line_height: Pixels,
}

pub struct TextInput {
    editor: LineEditor,
    focus_handle: FocusHandle,
    placeholder: SharedString,
    label: Option<SharedString>,
    disabled: bool,
    invalid: bool,
    theme: Theme,
    chrome: FieldChrome,
    height: Option<f32>,
    /// An icon inside the frame, before the text.
    leading_icon: Option<IconName>,
    /// How far the line is shifted to the left, in pixels.
    scroll: f32,
    painted: Option<PaintedLine>,
    drag: Option<Drag>,
    /// Where the pointer of a running drag was last seen: what a drag held outside
    /// the field repeats its step with.
    drag_position: Option<Point<Pixels>>,
    autoscroll: DragAutoscroll,
    /// Waits for the next step of [`Self::autoscroll`]; dropped with the drag.
    autoscroll_timer: Option<Task<()>>,
    /// The offset a middle press put the caret at, until the button is released.
    middle_press: Option<usize>,
    blink: CaretBlink,
    /// Waits for the caret's next change; dropped when the field stops blinking.
    blink_timer: Option<Task<()>>,
    /// The start of the clock the blink and the autoscroll are asked with.
    clock_origin: Instant,
    /// The accessibility nodes of the text runs the last frame exposed, in order.
    a11y_runs: Rc<RefCell<Vec<accesskit::NodeId>>>,
    platform_notice: Option<PlatformNotice>,
    _focus_subscriptions: [Subscription; 3],
    /// Set for a field that follows the active theme ([`TextInput::themed`]).
    _theme_subscription: Option<Subscription>,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    /// An empty field drawn with the tokens of `theme` (a bare mode takes the default
    /// palette).
    pub fn new(theme: impl Into<Theme>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = theme.into();
        let focus_handle = cx.focus_handle().tab_stop(true);
        let focus_subscriptions = [
            cx.on_focus(&focus_handle, window, |_, _, cx| cx.notify()),
            cx.on_blur(&focus_handle, window, |input, _, cx| input.blurred(cx)),
            cx.observe_global_in::<TabArrival>(window, |input, window, cx| {
                input.tab_arrived(window, cx)
            }),
        ];
        Self {
            editor: LineEditor::new(),
            focus_handle,
            placeholder: SharedString::default(),
            label: None,
            disabled: false,
            invalid: false,
            theme,
            chrome: FieldChrome::default(),
            height: None,
            leading_icon: None,
            scroll: 0.0,
            painted: None,
            drag: None,
            drag_position: None,
            autoscroll: DragAutoscroll::new(),
            autoscroll_timer: None,
            middle_press: None,
            blink: CaretBlink::new(),
            blink_timer: None,
            clock_origin: cx.background_executor().now(),
            a11y_runs: Rc::default(),
            platform_notice: None,
            _focus_subscriptions: focus_subscriptions,
            _theme_subscription: None,
        }
    }

    /// An empty field drawn with the active theme (`ui::theme`), which it follows when
    /// the theme changes. [`Self::new`] keeps the theme it is given.
    pub fn themed(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = Self::new(crate::ui::theme::active(cx), window, cx);
        input._theme_subscription = Some(cx.observe_global_in::<crate::ui::theme::ActiveTheme>(
            window,
            |input, _, cx| {
                let theme = crate::ui::theme::active(cx);
                input.set_theme(theme, cx);
            },
        ));
        input
    }

    pub fn text(&self) -> &str {
        self.editor.text()
    }

    /// The caret as a UTF-8 byte offset into [`Self::text`].
    pub fn cursor(&self) -> usize {
        self.editor.cursor()
    }

    pub fn selection(&self) -> Selection {
        self.editor.selection()
    }

    /// An input method is composing text in the field.
    pub fn is_composing(&self) -> bool {
        self.editor.is_composing()
    }

    /// The theme the field draws with.
    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    pub fn is_invalid(&self) -> bool {
        self.invalid
    }

    pub fn is_read_only(&self) -> bool {
        self.editor.is_read_only()
    }

    /// The name assistive technology announces for the field, if it was given one.
    pub fn label(&self) -> Option<&SharedString> {
        self.label.as_ref()
    }

    /// How far the line is shifted to the left to keep the caret visible.
    pub fn scroll_offset(&self) -> Pixels {
        px(self.scroll)
    }

    /// The caret's horizontal position in the window as the last frame drew it;
    /// `None` before the first frame.
    pub fn caret_x(&self) -> Option<Pixels> {
        let painted = self.painted.as_ref()?;
        let in_line = if painted.placeholder {
            px(0.)
        } else {
            painted.line.x_for_index(self.editor.cursor())
        };
        Some(painted.bounds.left() - painted.scroll + in_line)
    }

    /// The area of the text inside the field as the last frame drew it.
    pub fn text_bounds(&self) -> Option<Bounds<Pixels>> {
        self.painted.as_ref().map(|painted| painted.bounds)
    }

    /// Whether the last frame drew the caret: the field had the focus in the active
    /// window, nothing was selected, and the blink was in its shown phase.
    pub fn caret_painted(&self) -> bool {
        self.painted.as_ref().is_some_and(|painted| painted.caret)
    }

    /// The field waits for a timer: the caret's next change, or the next step of a
    /// drag held outside the field. Without the focus, and in a window that is not
    /// the active one, it waits for none.
    pub fn has_pending_timer(&self) -> bool {
        self.blink_timer.is_some() || self.autoscroll_timer.is_some()
    }

    /// The start of the selection as a UTF-8 byte offset into [`Self::text`]
    /// (`selectionStart` of a DOM `input`): the caret while nothing is selected. An
    /// owner reads the token being edited from here, as the Tauri interface does.
    pub fn selection_start(&self) -> usize {
        self.editor.selected_range().start
    }

    /// What the field tells assistive technology besides its role and its name.
    pub fn accessibility(&self) -> FieldAccessibility {
        let selection = self.editor.selection();
        FieldAccessibility::new(
            self.editor.text(),
            selection.anchor,
            selection.head,
            &self.placeholder,
            self.disabled,
        )
        .read_only(self.editor.is_read_only())
    }

    /// The line height the last frame placed the glyphs in. The line is as high as
    /// [`Self::text_bounds`]; a different value would draw the text off its middle.
    pub fn painted_line_height(&self) -> Option<Pixels> {
        self.painted.as_ref().map(|painted| painted.line_height)
    }

    /// Replaces the text from outside; the caret goes to its end and the undo history
    /// is dropped. Setting the text the field already has changes nothing.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let change = self.editor.set_text(text);
        self.publish(change, cx);
    }

    /// Selects the bytes `range` of the text, the caret at its end.
    pub fn set_selection(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let change = self.editor.set_selection(range);
        self.publish(change, cx);
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let change = self.editor.select_all();
        self.publish(change, cx);
    }

    /// Replaces the bytes `range` with `text` as one undo step and puts the caret
    /// behind it: how an owner completes a token from a suggestion.
    pub fn replace_range(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let change = self.editor.replace_range(range, text);
        self.publish(change, cx);
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// The name assistive technology announces for the field (`aria-label`).
    /// Setting the name the field already has changes nothing, so an owner may set
    /// it whenever its language could have changed.
    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let label = Some(label.into());
        if self.label != label {
            self.label = label;
            cx.notify();
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn set_chrome(&mut self, chrome: FieldChrome, cx: &mut Context<Self>) {
        self.chrome = chrome;
        cx.notify();
    }

    /// The frame the field draws, or leaves to its container.
    pub fn chrome(&self) -> FieldChrome {
        self.chrome
    }

    /// A fixed height in pixels (`h-8`, `h-10` of the Tauri interface), the line
    /// centred in it. Without one the field is as high as its line and padding.
    pub fn set_height(&mut self, height: Option<f32>, cx: &mut Context<Self>) {
        self.height = height;
        cx.notify();
    }

    /// Sets a canonical Precision Studio height (`32px` Md / `30px` Sm).
    pub fn set_size(&mut self, size: FieldSize, cx: &mut Context<Self>) {
        self.set_height(Some(size.height()), cx);
    }

    /// Marks the field invalid (`danger` border + `danger_subtle` ring).
    pub fn set_invalid(&mut self, invalid: bool, cx: &mut Context<Self>) {
        if self.invalid != invalid {
            self.invalid = invalid;
            cx.notify();
        }
    }

    /// An icon drawn inside the frame before the text (the chain in the meta-tag field of
    /// the tag dialog), in the colour of the placeholder.
    pub fn set_leading_icon(&mut self, icon: Option<IconName>, cx: &mut Context<Self>) {
        if self.leading_icon != icon {
            self.leading_icon = icon;
            cx.notify();
        }
    }

    /// Restricts what can be entered; see `LineEditor::set_accept`.
    pub fn set_accept(&mut self, accept: Option<fn(&str) -> bool>) {
        self.editor.set_accept(accept);
    }

    /// A read-only field (`readonly` of a DOM `input`) keeps the look, the focus, the
    /// selection and the copy of a field, and takes no change from keys, the
    /// clipboard, the primary selection, an input method or assistive technology. It
    /// draws no caret: WebKit paints one only where the selection can be edited. The
    /// owner sets the text with [`Self::set_text`].
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if self.editor.is_read_only() == read_only {
            return;
        }
        self.editor.set_read_only(read_only);
        cx.notify();
    }

    /// A disabled field shows its text dimmed, takes no input and cannot be focused;
    /// one that has the focus gives it up.
    pub fn set_disabled(&mut self, disabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled == disabled {
            return;
        }
        self.disabled = disabled;
        self.cancel_drag(cx);
        if disabled {
            self.stop_blink();
        }
        if disabled && self.focus_handle.is_focused(window) {
            window.blur(cx);
        }
        cx.notify();
    }

    fn visuals(&self, focused: bool) -> FieldVisuals {
        self.visuals_for(focused, false)
    }

    fn visuals_for(&self, focused: bool, hovered: bool) -> FieldVisuals {
        field_visuals(
            self.theme.tokens(),
            self.chrome,
            FieldState {
                focused,
                hovered,
                invalid: self.invalid,
                disabled: self.disabled,
            },
        )
    }

    /// Tells the owner, the platform and the renderer what an operation changed.
    fn publish(&mut self, change: Change, cx: &mut Context<Self>) {
        let (event, notice) = match change {
            Change::None => return,
            Change::Selection => (TextInputEvent::SelectionChanged, PlatformNotice::Selection),
            Change::Text => (TextInputEvent::Changed, PlatformNotice::Content),
        };
        // The platform is told during the next paint, where the window is at hand.
        self.platform_notice = self.platform_notice.max(Some(notice));
        // The caret is shown where it went, for a whole phase.
        if self.blink.is_active() {
            self.blink.restart(self.now(cx));
            self.arm_blink(cx);
        }
        cx.emit(event);
        cx.notify();
    }

    /// The focus left the field, or its window stopped being the active one: GPUI
    /// reports both as a blur.
    fn blurred(&mut self, cx: &mut Context<Self>) {
        self.cancel_drag(cx);
        self.stop_blink();
        // A composition does not outlive the focus: what was composed stays.
        let change = self.editor.ime_unmark();
        self.publish(change, cx);
        cx.notify();
    }

    /// Tab or Shift+Tab moved the focus somewhere: into this field, the whole text
    /// is selected.
    fn tab_arrived(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let arrived_here = cx
            .try_global::<TabArrival>()
            .is_some_and(|arrival| arrival.is(&self.focus_handle));
        if self.disabled || !arrived_here || !self.focus_handle.is_focused(window) {
            return;
        }
        let change = self.editor.focus_gained(FocusCause::Keyboard);
        self.publish(change, cx);
        if change != Change::None {
            self.offer_primary(cx);
        }
    }

    // Caret blink

    /// The time on the clock the blink and the autoscroll are asked with: the
    /// executor's, which a test advances by hand.
    fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.clock_origin)
    }

    /// Whether a field that has the focus in the active window draws its caret in the
    /// frame being built. A field that got the focus with this very frame has no
    /// cycle yet; it starts with the caret shown.
    fn caret_shown(&self, cx: &App) -> bool {
        !self.blink.is_active() || self.blink.visible(self.now(cx))
    }

    /// Called with every frame: whether the field blinks follows from what was drawn,
    /// a caret in a focused field of the active window. The timer is set only when
    /// that changed.
    fn sync_blink(&mut self, active: bool, cx: &mut Context<Self>) {
        let now = self.now(cx);
        if self.blink.set_active(active, now) {
            if active && self.drag.is_some() {
                self.blink.set_held(true, now);
            }
            self.arm_blink(cx);
        }
    }

    /// Sets the one timer for the caret's next change, or none when it will not
    /// change by itself. A timer that fires asks for one frame and sets the next.
    fn arm_blink(&mut self, cx: &mut Context<Self>) {
        let now = self.now(cx);
        self.blink_timer = self.blink.deadline(now).map(|deadline| {
            let wait = deadline.saturating_sub(now);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |input, cx| {
                    cx.notify();
                    input.arm_blink(cx);
                })
                .ok();
            })
        });
    }

    fn stop_blink(&mut self) {
        self.blink = CaretBlink::new();
        self.blink_timer = None;
    }

    // Primary selection

    /// Gives the selected text to the primary selection. A caret gives nothing, so
    /// what was selected last stays there, as in WebKitGTK.
    fn offer_primary(&self, cx: &App) {
        let selected = self.editor.selected_text();
        if !selected.is_empty() {
            write_primary(selected, cx);
        }
    }

    // Keys

    fn on_edit(&mut self, action: &actions::EditText, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(action.0, cx);
    }

    fn on_up(&mut self, _: &actions::Up, _: &mut Window, cx: &mut Context<Self>) {
        self.fallback(Command::Up, cx);
    }

    fn on_down(&mut self, _: &actions::Down, _: &mut Window, cx: &mut Context<Self>) {
        self.fallback(Command::Down, cx);
    }

    fn fallback(&mut self, command: Command, cx: &mut Context<Self>) {
        if let Some(edit) = command.fallback_edit() {
            self.edit(edit, cx);
        }
    }

    fn edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let change = self.editor.apply(edit);
        self.publish(change, cx);
        if change != Change::None {
            // A selection made with the keys, or brought back by undo.
            self.offer_primary(cx);
        }
    }

    fn on_copy(&mut self, _: &actions::Copy, _: &mut Window, cx: &mut Context<Self>) {
        let selected = self.editor.selected_text();
        if !selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
        }
    }

    fn on_cut(&mut self, _: &actions::Cut, _: &mut Window, cx: &mut Context<Self>) {
        // Without a selection nothing is cut, but ending a composition the filter
        // refuses still changed the text.
        let (cut, change) = self.editor.cut();
        if let Some(cut) = cut {
            cx.write_to_clipboard(ClipboardItem::new_string(cut));
        }
        self.publish(change, cx);
    }

    fn on_paste(&mut self, _: &actions::Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let change = self.editor.paste(&text);
            self.publish(change, cx);
        }
    }

    /// Enter and Escape during a composition end it and go no further, as a browser
    /// keeps them from the page (`isComposing`). Otherwise they are the owner's.
    fn on_confirm(&mut self, _: &actions::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        self.end_composition_or_propagate(cx);
    }

    fn on_cancel(&mut self, _: &actions::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        self.end_composition_or_propagate(cx);
    }

    fn end_composition_or_propagate(&mut self, cx: &mut Context<Self>) {
        if self.editor.is_composing() {
            let change = self.editor.ime_unmark();
            self.publish(change, cx);
        } else {
            cx.propagate();
        }
    }

    // Pointer

    /// The line's own x coordinate of a window position.
    fn x_in_line(painted: &PaintedLine, position: Point<Pixels>) -> Pixels {
        position.x - painted.bounds.left() + painted.scroll
    }

    /// The caret position nearest to a window position.
    fn offset_at(&self, position: Point<Pixels>) -> usize {
        match &self.painted {
            Some(painted) if !painted.placeholder => self.editor.nearest_boundary(
                painted
                    .line
                    .closest_index_for_x(Self::x_in_line(painted, position)),
            ),
            _ => 0,
        }
    }

    /// The offset of the character under a window position, for selecting its word.
    fn character_at(&self, position: Point<Pixels>) -> usize {
        match &self.painted {
            Some(painted) if !painted.placeholder => {
                let x = Self::x_in_line(painted, position);
                painted.line.index_for_x(x).unwrap_or(if x < px(0.) {
                    0
                } else {
                    self.editor.text().len()
                })
            }
            _ => 0,
        }
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.cancel_drag(cx);
        let change = match event.click_count {
            0 | 1 => {
                self.drag = Some(Drag::Characters);
                let offset = self.offset_at(event.position);
                if event.modifiers.shift {
                    self.editor.select_to(offset)
                } else {
                    self.editor.move_to(offset)
                }
            }
            2 => {
                let before = self.editor.selection();
                let word = self
                    .editor
                    .select_word_at(self.character_at(event.position));
                self.drag = Some(Drag::Words(word));
                if self.editor.selection() == before {
                    Change::None
                } else {
                    Change::Selection
                }
            }
            _ => {
                self.drag = None;
                self.editor.select_all()
            }
        };
        self.publish(change, cx);
        if self.drag.is_some() {
            self.drag_position = Some(event.position);
            // The caret stays shown while the button is held.
            self.blink.set_held(true, self.now(cx));
            self.arm_blink(cx);
        } else {
            // A triple click selects without a drag to wait for.
            self.offer_primary(cx);
        }
    }

    /// A middle press puts the caret under the pointer, as a left press does; the
    /// release pastes the primary selection there ([`Self::middle_released`]).
    fn on_middle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_drag(cx);
        let offset = self.offset_at(event.position);
        self.middle_press = Some(offset);
        let change = self.editor.move_to(offset);
        self.publish(change, cx);
    }

    /// The middle button was released after a press in the field: the primary
    /// selection is pasted at the pressed position, unless the focus went elsewhere
    /// in between. WebKitGTK pastes on the release as well.
    fn middle_released(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(offset) = self.middle_press.take() else {
            return;
        };
        if self.disabled || !self.focus_handle.is_focused(window) {
            return;
        }
        if let Some(text) = read_primary(cx) {
            let change = self.editor.paste_at(offset, &text);
            self.publish(change, cx);
        }
    }

    /// Moves the end of the dragged selection to the character under `position`.
    fn extend_drag(&mut self, position: Point<Pixels>) -> Change {
        match self.drag.clone() {
            Some(Drag::Characters) => self.editor.select_to(self.offset_at(position)),
            Some(Drag::Words(origin)) => self
                .editor
                .extend_word_selection(origin, self.character_at(position)),
            None => Change::None,
        }
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // The button was released where the window did not see it.
            self.end_drag(cx);
            return;
        }
        if self.drag.is_none() {
            return;
        }
        self.drag_position = Some(event.position);
        let change = self.extend_drag(event.position);
        self.publish(change, cx);
        // Beyond the left or right edge the step repeats by itself.
        let outside = self.painted.as_ref().is_some_and(|painted| {
            outside_horizontally(
                event.position.x.into(),
                painted.bounds.left().into(),
                painted.bounds.right().into(),
            )
        });
        self.autoscroll.pointer_moved(outside, self.now(cx));
        self.arm_autoscroll(cx);
    }

    /// Sets the timer for the next step of a drag held outside the field, unless one
    /// is waiting, and drops it when no step is due any more.
    fn arm_autoscroll(&mut self, cx: &mut Context<Self>) {
        let Some(deadline) = self.autoscroll.deadline() else {
            self.autoscroll_timer = None;
            return;
        };
        if self.autoscroll_timer.is_some() {
            return;
        }
        let wait = deadline.saturating_sub(self.now(cx));
        self.autoscroll_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |input, cx| input.autoscroll_step(cx)).ok();
        }));
    }

    /// The timer of a drag held outside the field fired: the selection is extended to
    /// the pointer again, which lies over a character further on since the line
    /// scrolled. A step that changes nothing ends the repetition: the line has ended.
    fn autoscroll_step(&mut self, cx: &mut Context<Self>) {
        self.autoscroll_timer = None;
        if self.autoscroll.step_due(self.now(cx)) {
            let change = match self.drag_position {
                Some(position) => self.extend_drag(position),
                None => Change::None,
            };
            if change == Change::None {
                self.autoscroll.stop();
            }
            self.publish(change, cx);
        }
        self.arm_autoscroll(cx);
    }

    /// The button of a drag was released: the selection it made goes to the primary
    /// selection and the caret blinks again.
    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.is_none() {
            return;
        }
        self.cancel_drag(cx);
        self.offer_primary(cx);
        cx.notify();
    }

    /// Forgets a running drag with its timer, and a middle press that waits for its
    /// release, without publishing anything: the focus went away, the field was
    /// disabled, or another press began. The caret was held for the drag, and no
    /// release will come for a drag that is forgotten here, so it is let go here.
    fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        let dragging = self.drag.take().is_some();
        self.drag_position = None;
        self.middle_press = None;
        self.autoscroll.stop();
        self.autoscroll_timer = None;
        if dragging {
            self.blink.set_held(false, self.now(cx));
            self.arm_blink(cx);
        }
    }

    // Assistive technology

    /// `SetValue`: the whole text is replaced, as one undo step and through the
    /// single-line rule and the filter, and the owner hears of it like of typing.
    pub fn a11y_set_value(&mut self, value: &str, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let all = 0..self.editor.text().len();
        let change = self.editor.replace_range(all, value);
        self.publish(change, cx);
    }

    /// `ReplaceSelectedText`: a paste of `text` over the selection.
    pub fn a11y_replace_selected_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let change = self.editor.paste(text);
        self.publish(change, cx);
    }

    /// `SetTextSelection`: a selection from `anchor` to `focus`, both positions in
    /// the text runs of [`Self::accessibility`].
    pub fn a11y_set_selection(
        &mut self,
        anchor: RunPosition,
        focus: RunPosition,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let (anchor, head) = self.accessibility().selection_offsets(anchor, focus);
        let change = self.editor.move_to(anchor).max(self.editor.select_to(head));
        self.publish(change, cx);
    }

    /// The position assistive technology names with the node of a text run.
    fn a11y_position(&self, position: &accesskit::TextPosition) -> Option<RunPosition> {
        let run = self
            .a11y_runs
            .borrow()
            .iter()
            .position(|node| *node == position.node)?;
        Some(RunPosition {
            run,
            character: position.character_index,
        })
    }

    /// Adds to the field's element what only assistive technology reads: the value,
    /// the placeholder, the text runs with the selection, and the actions.
    fn expose(&self, field: Stateful<gpui::Div>, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let exposed = self.accessibility();
        let run_nodes = self.a11y_runs.clone();
        let field = field
            .aria_value(SharedString::from(exposed.value.clone()))
            .when_some(exposed.placeholder.clone(), |field, placeholder| {
                field.aria_placeholder(placeholder)
            })
            .a11y_synthetic_children(move |builder| {
                let ids: Vec<accesskit::NodeId> = (0..exposed.runs.len())
                    .map(|run| builder.synthetic_node_id(("text-run", run)))
                    .collect();
                let (runs, selection) = text_run_nodes(&exposed, &ids);
                for (id, run) in ids.iter().zip(runs) {
                    builder.push_child(*id, run);
                }
                let node = builder.parent_node();
                node.set_text_selection(selection);
                if exposed.disabled {
                    node.set_disabled();
                }
                if exposed.read_only {
                    node.set_read_only();
                }
                *run_nodes.borrow_mut() = ids;
            });
        if self.disabled {
            return field;
        }
        let input = cx.weak_entity();
        let select = input.clone();
        let field = field.on_a11y_action(AccessibleAction::SetTextSelection, move |data, _, cx| {
            if let Some(accesskit::ActionData::SetTextSelection(selection)) = data {
                select
                    .update(cx, |input, cx| {
                        let anchor = input.a11y_position(&selection.anchor);
                        let focus = input.a11y_position(&selection.focus);
                        if let (Some(anchor), Some(focus)) = (anchor, focus) {
                            input.a11y_set_selection(anchor, focus, cx);
                        }
                    })
                    .ok();
            }
        });
        if self.editor.is_read_only() {
            // Nothing to set or replace: the field offers the selection only.
            return field;
        }
        let set_value = input.clone();
        let replace = input;
        field
            .on_a11y_action(AccessibleAction::SetValue, move |data, _, cx| {
                if let Some(accesskit::ActionData::Value(value)) = data {
                    set_value
                        .update(cx, |input, cx| input.a11y_set_value(value, cx))
                        .ok();
                }
            })
            .on_a11y_action(AccessibleAction::ReplaceSelectedText, move |data, _, cx| {
                if let Some(accesskit::ActionData::Value(text)) = data {
                    replace
                        .update(cx, |input, cx| input.a11y_replace_selected_text(text, cx))
                        .ok();
                }
            })
    }
}

/// The AccessKit nodes of a field's text runs and its selection as positions in them.
/// `ids` names the node of each run of `exposed`, in order.
pub fn text_run_nodes(
    exposed: &FieldAccessibility,
    ids: &[accesskit::NodeId],
) -> (Vec<accesskit::Node>, accesskit::TextSelection) {
    let runs = exposed
        .runs
        .iter()
        .map(|run| {
            let mut node = accesskit::Node::new(Role::TextRun);
            node.set_value(&exposed.value[run.range.clone()]);
            node.set_character_lengths(run.character_lengths.clone());
            node.set_word_starts(run.word_starts.clone());
            node
        })
        .collect();
    let position = |position: RunPosition| accesskit::TextPosition {
        node: ids
            .get(position.run)
            .or(ids.last())
            .copied()
            .unwrap_or(accesskit::NodeId(0)),
        character_index: position.character,
    };
    let selection = accesskit::TextSelection {
        anchor: position(exposed.anchor),
        focus: position(exposed.focus),
    };
    (runs, selection)
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn write_primary(text: &str, cx: &App) {
    cx.write_to_primary(ClipboardItem::new_string(text.to_owned()));
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn write_primary(_: &str, _: &App) {}

/// The text of the primary selection; a platform without one has none.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn read_primary(cx: &App) -> Option<String> {
    cx.read_from_primary().and_then(|item| item.text())
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn read_primary(_: &App) -> Option<String> {
    None
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (text, actual) = self.editor.ime_text_for_range(range_utf16);
        adjusted_range.replace(actual);
        Some(text.to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (range, reversed) = self.editor.ime_selection();
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.editor.ime_marked_range()
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let change = self.editor.ime_unmark();
        self.publish(change, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let change = self.editor.ime_commit(range_utf16, text);
        self.publish(change, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let change = self
            .editor
            .ime_compose(range_utf16, new_text, new_selected_range_utf16);
        self.publish(change, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let painted = self.painted.as_ref()?;
        let (start, end) = if painted.placeholder {
            // An empty field: the caret is at its left edge.
            (px(0.), px(0.))
        } else {
            // The Linux backends ask right after an input method changed the text,
            // before the frame with that text is drawn. The line of the last frame still
            // places what the two texts start with; an offset behind that is answered
            // with its end, which during a composition is where the composed text
            // starts.
            let drawn = common_prefix_len(painted.line.text.as_ref(), self.editor.text());
            let range = self.editor.ime_byte_range(&range_utf16);
            (
                painted.line.x_for_index(range.start.min(drawn)),
                painted.line.x_for_index(range.end.min(drawn)),
            )
        };
        let left = element_bounds.left() - painted.scroll;
        Some(Bounds::from_corners(
            point(left + start, element_bounds.top()),
            point(left + end, element_bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let painted = self.painted.as_ref()?;
        if !painted.bounds.contains(&point) {
            return None;
        }
        Some(self.editor.ime_offset(self.offset_at(point)))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let change = self.editor.ime_set_selection(range_utf16);
        self.publish(change, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.editor.ime_len())
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.disabled && !self.editor.is_read_only()
    }
}

fn color(color: Rgba) -> Hsla {
    rgba(color.to_rgba_u32()).into()
}

fn box_shadow(shadow: &Shadow) -> BoxShadow {
    BoxShadow {
        color: color(shadow.color),
        offset: point(px(shadow.offset_x), px(shadow.offset_y)),
        blur_radius: px(shadow.blur),
        spread_radius: px(shadow.spread),
        inset: shadow.inset,
    }
}

/// The shadows of `shadows` that are inset, or those that are not.
fn shadows(shadows: &[Shadow], inset: bool) -> Vec<BoxShadow> {
    shadows
        .iter()
        .filter(|shadow| shadow.inset == inset)
        .map(box_shadow)
        .collect()
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let visuals = self.visuals_for(focused, false);
        let hover_visuals = self.visuals_for(focused, true);
        let line = TextLine { input: cx.entity() };
        // With an icon the line shares the frame with it and takes what is left.
        let line = match self.leading_icon {
            Some(icon) => div()
                .flex()
                .items_center()
                .gap(px(LEADING_ICON_GAP))
                .size_full()
                .min_w_0()
                .child(
                    div().flex_none().child(
                        Icon::new(icon)
                            .size(LEADING_ICON_SIZE)
                            .color(color(visuals.placeholder)),
                    ),
                )
                .child(div().flex_1().min_w_0().child(line))
                .into_any_element(),
            None => line.into_any_element(),
        };
        let field = div()
            .id("text-input")
            .role(Role::TextInput)
            .key_context(KEY_CONTEXT)
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(visuals.radius))
            .bg(color(visuals.background))
            .text_color(color(visuals.text))
            .opacity(visuals.opacity)
            .map(|field| match self.height {
                Some(height) => field.h(px(height)),
                None => field,
            })
            .when_some(self.label.clone(), |field, label| field.aria_label(label));
        let outer_ring = visuals.ring.map_or_else(Vec::new, |ring| {
            shadows_beneath(&[ring], visuals.background, visuals.opacity)
        });
        let field_shadows = visuals.shadow.as_slice();
        let can_hover_edge = !self.disabled && !focused && !self.invalid;
        let field = match visuals.border {
            // GPUI draws inset shadows from the element's bounds and its border over
            // them; CSS draws them inside the border. The padding box is therefore an
            // element of its own that carries the inset shadows.
            Some(border) => {
                let mut outer = shadows(field_shadows, false);
                outer.extend(outer_ring);
                field
                    .border_1()
                    .border_color(color(border))
                    .shadow(outer)
                    .when(can_hover_edge, |field| {
                        let hover_border = hover_visuals.border.unwrap_or(border);
                        field.hover(move |style| style.border_color(color(hover_border)))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .size_full()
                            .min_w_0()
                            .px(px(visuals.padding_x))
                            .when(self.height.is_none(), |inner| {
                                inner.py(px(visuals.padding_y))
                            })
                            .rounded(px((visuals.radius - 1.0).max(0.0)))
                            .shadow(shadows(field_shadows, true))
                            .child(line),
                    )
            }
            None => {
                let mut combined: Vec<BoxShadow> = field_shadows.iter().map(box_shadow).collect();
                combined.extend(outer_ring);
                let hover_shadows: Vec<BoxShadow> = hover_visuals
                    .shadow
                    .as_slice()
                    .iter()
                    .map(box_shadow)
                    .collect();
                field
                    .px(px(visuals.padding_x))
                    .when(self.height.is_none(), |field| {
                        field.py(px(visuals.padding_y))
                    })
                    .shadow(combined)
                    .when(can_hover_edge && !hover_shadows.is_empty(), |field| {
                        field.hover(move |style| style.shadow(hover_shadows.clone()))
                    })
                    .child(line)
            }
        };
        // Built only while assistive technology is connected; GPUI draws a frame
        // when that changes.
        let field = if window.is_a11y_active() {
            self.expose(field, cx)
        } else {
            field
        };
        if self.disabled {
            return field.cursor(CursorStyle::OperationNotAllowed);
        }
        field
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::on_edit))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_confirm))
            .on_action(cx.listener(Self::on_cancel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_middle_mouse_down))
    }
}

/// The element that shapes and paints the line of a [`TextInput`] and connects it to
/// the platform's text input.
struct TextLine {
    input: Entity<TextInput>,
}

struct PrepaintState {
    line: ShapedLine,
    /// The line height of the text style around the field. Read while the element is
    /// prepainted: GPUI paints a deferred element (every dialog) without the text
    /// styles of its ancestors outside it, so at paint time the window's default
    /// line height would be read instead and the text would sit below the middle.
    line_height: Pixels,
    /// Where the line starts: left of the element when it is scrolled.
    origin: Point<Pixels>,
    scroll: Pixels,
    placeholder: bool,
    selection: Option<PaintQuad>,
    caret: Option<PaintQuad>,
    /// The field has the focus in the active window and nothing is selected: the
    /// caret blinks.
    blinking: bool,
    /// The frame draws the caret; `caret` itself is taken when it is painted.
    caret_drawn: bool,
}

impl Element for TextLine {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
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
        let input = self.input.read(cx);
        let focused = !input.disabled && input.focus_handle.is_focused(window);
        let visuals = input.visuals(focused);
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());

        let text = input.editor.text();
        let placeholder = text.is_empty();
        let selected = input.editor.selected_range();
        let shown_selection = (focused && !placeholder && !selected.is_empty()).then_some(selected);
        let (display, specs) = if placeholder {
            (
                input.placeholder.clone(),
                style_runs(input.placeholder.len(), None, None),
            )
        } else {
            (
                SharedString::from(text.to_owned()),
                style_runs(
                    text.len(),
                    shown_selection.as_ref(),
                    input.editor.marked_range().as_ref(),
                ),
            )
        };
        let runs: Vec<TextRun> = specs
            .iter()
            .map(|spec| {
                let run_color = color(if placeholder {
                    visuals.placeholder
                } else if spec.selected {
                    visuals.selection_text
                } else {
                    visuals.text
                });
                TextRun {
                    len: spec.len,
                    font: text_style.font(),
                    color: run_color,
                    background_color: None,
                    underline: spec.marked.then_some(UnderlineStyle {
                        color: Some(run_color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    strikethrough: None,
                }
            })
            .collect();
        let line = window
            .text_system()
            .shape_line(display, font_size, &runs, None);

        let (caret_x, line_width) = if placeholder {
            (px(0.), px(0.))
        } else {
            (line.x_for_index(input.editor.cursor()), line.width())
        };
        let scroll = px(scroll_to_reveal(
            input.scroll,
            caret_x.into(),
            line_width.into(),
            bounds.size.width.into(),
            CARET_WIDTH,
        ));
        let origin = point(bounds.left() - scroll, bounds.top());
        let selection = shown_selection.map(|selected| {
            fill(
                Bounds::from_corners(
                    point(origin.x + line.x_for_index(selected.start), bounds.top()),
                    point(origin.x + line.x_for_index(selected.end), bounds.bottom()),
                ),
                color(visuals.selection_background),
            )
        });
        // No caret in a window that is not the active one, as WebKit draws none in a
        // window without input focus; in the active one it blinks.
        // A selection has no caret either, so nothing blinks while one is shown, and
        // a read-only field has none at all.
        let blinking = focused
            && window.is_window_active()
            && selection.is_none()
            && !input.editor.is_read_only();
        let caret = (blinking && input.caret_shown(cx)).then(|| {
            fill(
                Bounds::new(
                    point(origin.x + caret_x, bounds.top()),
                    size(px(CARET_WIDTH), bounds.size.height),
                ),
                color(visuals.caret),
            )
        });
        PrepaintState {
            line,
            line_height: window.line_height(),
            origin,
            scroll,
            placeholder,
            selection,
            blinking,
            caret_drawn: caret.is_some(),
            caret,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, disabled) = {
            let input = self.input.read(cx);
            (input.focus_handle.clone(), input.disabled)
        };
        let focused = !disabled && focus_handle.is_focused(window);
        if !disabled {
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.input.clone()),
                cx,
            );
        }

        let line_height = prepaint.line_height;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection);
            }
            // A glyph that cannot be rasterised leaves a gap; the frame goes on.
            prepaint
                .line
                .paint(
                    prepaint.origin,
                    line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
            if let Some(caret) = prepaint.caret.take() {
                window.paint_quad(caret);
            }
        });

        let painted = PaintedLine {
            line: prepaint.line.clone(),
            bounds,
            scroll: prepaint.scroll,
            placeholder: prepaint.placeholder,
            focused,
            caret: prepaint.caret_drawn,
            line_height,
        };
        let blinking = prepaint.blinking;
        self.input.update(cx, |input, cx| {
            input.sync_blink(blinking, cx);
            if !focused {
                // A drag does not outlive the focus. GPUI reports a blur in an active
                // window only, so the frame that draws the field without it ends
                // the drag as well.
                input.cancel_drag(cx);
            }
            // The field took the focus, or the line is drawn somewhere else.
            let moved = input.painted.as_ref().is_none_or(|previous| {
                !previous.focused
                    || previous.bounds != painted.bounds
                    || previous.scroll != painted.scroll
            });
            input.scroll = painted.scroll.into();
            input.painted = Some(painted);
            let notice = input.platform_notice.take();
            match notice {
                Some(PlatformNotice::Content) => window.notify_text_input_changed(&focus_handle),
                Some(PlatformNotice::Selection) => {
                    window.notify_text_selection_changed(&focus_handle)
                }
                None => {}
            }
            if focused && (moved || notice.is_some()) {
                // The notices above do nothing on Linux, where the candidate window
                // of an input method is placed only when the platform is handed the
                // caret's bounds: GPUI reads them once this frame is drawn. The
                // backends drop them during a composition, so the caret is reported
                // whenever it can have moved, before one starts.
                window.invalidate_character_coordinates();
            }
        });

        // A drag goes on outside the field, so these listen on the window.
        let input = self.input.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && input.read(cx).drag.is_some() {
                input.update(cx, |input, cx| input.drag_to(event, cx));
            }
        });
        let input = self.input.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            match event.button {
                MouseButton::Left if input.read(cx).drag.is_some() => {
                    input.update(cx, |input, cx| input.end_drag(cx));
                }
                MouseButton::Middle if input.read(cx).middle_press.is_some() => {
                    input.update(cx, |input, cx| input.middle_released(window, cx));
                }
                _ => {}
            }
        });
    }
}
