# 0048: The GPUI text field blinks its caret in the active window only, uses the primary selection, selects on Tab, and keeps Backspace by grapheme cluster

- Status: Accepted
- Date: 2026-11-25
- Areas: GPUI port, frontend conventions, keyboard, accessibility
- Related: [frontend conventions](../frontend/architecture-and-ui-conventions.md#gpui-port-the-text-field), [GPUI interface](../frontend/gpui-architecture.md#keyboard-and-focus), [testing](../development/testing.md#gpui-workspace), [ADR 0038](0038-gpui-text-field-own-element-and-key-context.md) (its list of known differences from a WebKit field and its minimal accessibility are superseded here), [ADR 0039](0039-gpui-overlay-layers-and-controls.md), [GPUI port plan](../plans/gpui-port/README.md) (epic E04, notes of E22)

## Context

[ADR 0038](0038-gpui-text-field-own-element-and-key-context.md) gave the port its own text field and listed what it left different from an `<input type="text">` of WebKitGTK: the caret does not blink, Backspace removes a whole grapheme cluster where "WebKit sometimes removes only the last combining character", there is no middle-click paste of the primary selection, no scrolling while a drag is held outside the field, no select-all when Tab brings the focus, and assistive technology gets a role and a name only. Epic E12 added one more: the field drew its caret in a window that is not active, which WebKit does not, and which showed in the comparison capture `search-suggestions`. The caret had been left steady on purpose, to keep those captures stable.

The reference was looked at before anything was built, in the E2E build of the Tauri interface (WebKitGTK 2.54.2 with ICU 78, `bun run app:control`, the search field, 2026-11-25):

| Asked of the Tauri field | Observed |
| --- | --- |
| Backspace behind `e` + U+0301, `e` + two marks, a Hangul syllable (precomposed and as three jamo), a keycap, a heart with U+FE0F, Devanagari `ka` + vowel sign and `ka` + virama + `ssa`, Thai consonant + tone mark, Arabic and Hebrew letter + mark | The whole extended grapheme cluster goes each time, never one code point |
| Backspace behind a flag, a ZWJ family, a skin tone, the tag sequence of the flag of England, a ZWJ flag after U+FE0F; two flags; a flag and a lone regional indicator; two emoji | One cluster a press |
| Delete in front of `e` + U+0301 and of `ka` + vowel sign | The whole cluster |
| Tab and Shift+Tab into the field, then a typed character | The text was selected: the character replaced it. The primary selection held the text |
| Ctrl+K (a focus from code) after leaving the field with the caret inside the text | The caret was where it had been left; nothing selected |
| Shift+arrows, Ctrl+A, a double click, a drag; then a plain caret move or click | Each selection was written to the primary selection; a caret left it alone |
| A middle click into the text with `P\nQ\tR\n` as the primary selection, with and without the focus in the field | Pasted at the pressed position as `P Q<tab>R`, the caret behind it, the field focused |

The Backspace result agrees with WebKit's source: on ports without CoreFoundation the iterator for backward deletion is ICU's character iterator, the same as for caret movement (`mapModeToBackingIterator` in `Source/WTF/wtf/text/TextBreakIterator.cpp`). The sentence in ADR 0038 was an assumption. `unicode-segmentation` gives the same clusters for every case in the table.

Constraints of the pinned GPUI that shaped the rest:

- A focus listener hears of a focus change only in an active window, after the frame that drew it (`crates/gpui/src/window.rs` of the pinned commit, lines 3748 to 3782: an inactive window's focus path counts as empty). Nothing tells a listener why the focus moved.
- A redraw is a frame of the whole window; there is no repaint of one element.
- GPUI reads and writes the primary selection synchronously (`App::read_from_primary`, `write_to_primary`, `crates/gpui/src/app.rs` lines 1872 to 1884), as it does the clipboard.
- GPUI re-exports AccessKit whole (`pub extern crate accesskit`, `crates/gpui/src/gpui.rs` line 5) and lets an element add nodes of its own and take actions (`a11y_synthetic_children`, `on_a11y_action`, `aria_value`, `aria_placeholder` in `crates/gpui/src/elements/div.rs`). The tree is built only while assistive technology is connected, and never on the test platform.

## Options considered

1. **Caret: keep it steady.** Stable captures, but unlike every field of the reference, and the capture difference stays.
2. **Caret: blink with a timer owned by the view.** Works, but the phase logic would be testable only through a window.
3. **Caret: a state machine in the client crate, one timer in the element, no caret in an inactive window.** The cycle is tested without a window; the element only schedules the next redraw. The comparison display has no window manager, so its windows are never active and no capture shows a caret.
4. **Blink phase: 500 ms, or WebKitGTK's.** `RenderThemeAdwaita::caretBlinkInterval()` (`Source/WebCore/rendering/adwaita/RenderThemeAdwaita.cpp`) returns half of `gtk-cursor-blink-time`, 600 ms at GTK's default of 1200 ms. Reading the user's GTK setting would need a settings client the port does not have.
5. **Backspace: one code point, except emoji sequences.** What ADR 0038 assumed of WebKit. The observation above contradicts it; it would make the field differ from the reference for every combining sequence.
6. **Tab focus: decide in the field's focus listener from `Window::last_input_was_keyboard`.** Ctrl+K and the Enter that opens a dialog are keyboard input too, and the listener does not run in an inactive window.
7. **Tab focus: the layer stack, which is the only place that handles Tab, says where the focus arrived.** A field needs no guess: a press and a focus from code never pass through that place.
8. **Primary selection: write on every selection change.** Simple, but a drag would claim the selection for every pointer move.
9. **Middle click: paste on the press.** GTK widgets do. WebKitGTK puts the caret on the press and pastes on the release (`EventHandler::handleMouseReleaseEvent` in `Source/WebCore/page/EventHandler.cpp`).
10. **Accessibility: value and placeholder only.** Enough to read a field, but AccessKit exposes the text interface (caret, selection, reading by character and word) only for a text input that has text runs.

## Decision

Options 3, 4 (WebKitGTK's default phase), 7, and the reference's behaviour for the rest. Backspace stays as it was.

- **Caret.** `media_tagger_client::text::CaretBlink` is the cycle: shown for `CARET_BLINK_PHASE` (600 ms), hidden for as long; `restart` on every change of text or selection; shown while a pointer button is held (`setCaretBlinkingSuspended` in WebKit); `visible(now)` and `deadline(now)`. `TextInput` draws the caret only while the field has the focus, the window is active and nothing is selected. Each frame tells the machine whether that holds (`sync_blink` in `paint`), a blur ends it, and one task waits for the next deadline and asks for one frame. The task belongs to the field entity and is dropped when the field stops blinking, so no timer outlives the focus, the window's activity or the field.
- **Backspace** removes one extended grapheme cluster, as Delete does. `tests/text_editor.rs` of the client crate holds the observed cases.
- **Focus by Tab.** `ui::layers::move_focus` publishes the element Tab or Shift+Tab moved the focus to as the global `TabArrival`; a field that observes its own arrival selects its whole text (`LineEditor::focus_gained(FocusCause::Keyboard)`). The first focus of a dialog, a restored focus and Ctrl+K set the focus directly and select nothing; a press puts the caret.
- **Owners read `selectionStart`.** With a selection in the field the search field and the tag editors take the token from `TextInput::selection_start()`, as `SearchTagator` reads `selectionStart`, not from the caret.
- **Primary selection.** A selection the user makes is written to it: at once for keys, a triple click and Tab focus, on the release for a drag or a double click. A caret, and a selection an owner sets, write nothing. A middle press puts the caret and takes the focus; the release pastes the primary selection at the pressed position (`LineEditor::paste_at`) if the field still has the focus. The paste is a paste: one line, one undo step, refused by the filter of `set_accept`, ignored by a disabled field.
- **Drag past the edge.** With the pointer of a drag beyond the left or right edge, the step of the drag is repeated every 50 ms (`DragAutoscroll`; WebKit's `autoscrollInterval` in `Source/WebCore/page/AutoscrollController.h`). The step that changes nothing, the pointer coming back, the release, a blur and a frame that draws the field without the focus end it.
- **Accessibility.** While assistive technology is connected the field exposes its value, its placeholder, its disabled state and its text as AccessKit text runs (one character for each grapheme cluster, words starting where Ctrl+Left stops, at most 255 characters a run) with the selection as positions in them, and takes `SetValue`, `ReplaceSelectedText` and `SetTextSelection` through the editing model. The description is `media_tagger_client::text::a11y::FieldAccessibility`.

## Consequences

- A focused field with a caret costs one frame of the window every 600 ms while nothing happens (a test counts 16 frames in ten seconds); a field with a selection, without the focus or in an inactive window costs none.
- The comparison captures show no caret, as the Tauri captures do; the difference recorded for `search-suggestions` is gone.
- A window test that needs the caret, a blur or a focus event activates its window first (`window.activate_window()`): a test window starts inactive.
- Tab into a field now replaces its text with the next typed character, and the field emits one more `TextInputEvent::SelectionChanged` for the selection Tab makes. The search field and the tag editors take it as a caret move to the start of the selection (`caret_moved(selection_start())`, which sets the caret of their suggestion list and syncs the suggestions), as `select` does in the Tauri field (`SearchTagator` reads `selectionStart`); the owners of every other field (in the bulk dock, the lightbox, the tag list and the duplicate resolver) react to `Changed` only.
- Still different from a WebKit field: a pasted tab becomes a space ([ADR 0038](0038-gpui-text-field-own-element-and-key-context.md)); the blink phase is GTK's default and the user's `gtk-cursor-blink` and `gtk-cursor-blink-time` are not read, so a caret blinks for a user who turned blinking off; a focus from code keeps the field's own last selection, which is what the Tauri field showed for a field that had the focus before (one that never had it was not observed).
- The primary selection is read on the UI thread when the middle button is released, because GPUI offers no other way; the clipboard paste of ADR 0038 already does the same.
- The accessibility tree of the field is built by code no test runs, since GPUI's test platform connects no assistive technology: tests cover the description, the nodes made of it (`text_input::text_run_nodes`) and the three actions as methods. It was not checked with a screen reader; the bounds of single characters are not exposed.
- No new dependency and no change to either `Cargo.lock`; `accesskit` is reached through GPUI's re-export. No effect on the Tauri application, its wire contract or the core.
