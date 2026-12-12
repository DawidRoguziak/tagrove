//! The text field in GPUI's test platform (no display, no GPU): focus, typing, the
//! clipboard, Enter and Escape reaching the owner, application shortcuts staying
//! silent while the field handles the key, the pointer, scrolling and the input
//! handler an input method talks to; the caret that blinks in the active window only
//! (on the executor's clock), the primary selection with its middle-click paste, a
//! drag held past the field's edge, and what assistive technology is told.

use crate::support::{screenshot_target, FIELD_WIDTH};
use std::{ops::Range, sync::Arc, time::Duration};

use gpui::{
    accesskit, actions, div, point, prelude::*, px, rgba, size, ClipboardItem, Context, Entity,
    EntityInputHandler, FocusHandle, Focusable, HeadlessAppContext, KeyBinding, Modifiers,
    MouseButton, MouseDownEvent, Pixels, Point, Role, Subscription, TestAppContext,
    VisualTestContext, Window,
};
use media_tagger_client::{
    text::{a11y::RunPosition, Selection, CARET_BLINK_PHASE, DRAG_AUTOSCROLL_INTERVAL, KEYMAP},
    theme::{Rgba, ThemeName, DARK},
};
use media_tagger_gpui::ui::{
    self,
    text_input::{
        self, actions as field, outside_text_input, text_run_nodes, TextInput, TextInputEvent,
    },
};

actions!(
    test_shell,
    [
        FocusSearch,
        SelectAllTiles,
        ToggleFavorite,
        PreviousImage,
        CloseDialog,
        OpenTile
    ]
);

/// The key context of the stand-in application around the field.
const SHELL: &str = "Shell";
/// A stand-in for a screen that owns a field: it handles Enter and Escape, can take
/// the arrow keys for a list, and has application shortcuts bound around it.
struct Owner {
    input: Entity<TextInput>,
    elsewhere: FocusHandle,
    /// Texts the field reported with `Changed`.
    changes: Vec<String>,
    /// Carets the field reported with `SelectionChanged`.
    selections: Vec<usize>,
    confirmed: usize,
    cancelled: usize,
    /// Escape closes something of the owner's; otherwise the owner passes it on.
    closes_on_cancel: bool,
    /// The owner walks a list with the arrow keys.
    takes_arrows: bool,
    arrows: Vec<&'static str>,
    /// Application shortcuts that fired.
    shortcuts: Vec<&'static str>,
    /// How often the window was drawn: the owner is its root view.
    frames: usize,
    /// The owner stops drawing the field (a view that goes away).
    field_hidden: bool,
    _subscription: Subscription,
}

impl Owner {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new(ThemeName::Dark, window, cx));
        let subscription = cx.subscribe(&input, |owner: &mut Self, input, event, cx| {
            let input = input.read(cx);
            match event {
                TextInputEvent::Changed => owner.changes.push(input.text().to_owned()),
                TextInputEvent::SelectionChanged => owner.selections.push(input.cursor()),
            }
        });
        Self {
            input,
            elsewhere: cx.focus_handle(),
            changes: Vec::new(),
            selections: Vec::new(),
            confirmed: 0,
            cancelled: 0,
            closes_on_cancel: true,
            takes_arrows: false,
            arrows: Vec::new(),
            shortcuts: Vec::new(),
            frames: 0,
            field_hidden: false,
            _subscription: subscription,
        }
    }

    fn shortcut(&mut self, name: &'static str, cx: &mut Context<Self>) {
        self.shortcuts.push(name);
        cx.notify();
    }
}

impl Render for Owner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        div()
            .key_context(SHELL)
            .size_full()
            .on_action(
                cx.listener(|owner, _: &FocusSearch, _, cx| owner.shortcut("focus-search", cx)),
            )
            .on_action(
                cx.listener(|owner, _: &SelectAllTiles, _, cx| owner.shortcut("select-all", cx)),
            )
            .on_action(
                cx.listener(|owner, _: &ToggleFavorite, _, cx| owner.shortcut("favorite", cx)),
            )
            .on_action(
                cx.listener(|owner, _: &PreviousImage, _, cx| owner.shortcut("previous", cx)),
            )
            .on_action(cx.listener(|owner, _: &CloseDialog, _, cx| owner.shortcut("close", cx)))
            .on_action(cx.listener(|owner, _: &OpenTile, _, cx| owner.shortcut("open", cx)))
            .child(
                div()
                    .track_focus(&self.elsewhere)
                    .h(px(40.))
                    .child("elsewhere"),
            )
            .child(
                div()
                    .w(px(FIELD_WIDTH))
                    .on_action(cx.listener(|owner, _: &field::Confirm, _, _| owner.confirmed += 1))
                    .on_action(cx.listener(|owner, _: &field::Cancel, _, cx| {
                        if owner.closes_on_cancel {
                            owner.cancelled += 1;
                        } else {
                            cx.propagate();
                        }
                    }))
                    .capture_action(cx.listener(|owner, _: &field::Up, _, cx| {
                        if owner.takes_arrows {
                            owner.arrows.push("up");
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|owner, _: &field::Down, _, cx| {
                        if owner.takes_arrows {
                            owner.arrows.push("down");
                            cx.stop_propagation();
                        }
                    }))
                    .when(!self.field_hidden, |slot| slot.child(self.input.clone())),
            )
    }
}

/// The application shortcuts of the stand-in, bound as the module documentation of
/// `text_input` asks: always in a context, and with `outside_text_input` when the key
/// types a character.
fn shell_bindings() -> Vec<KeyBinding> {
    let typing_safe = outside_text_input(SHELL);
    vec![
        KeyBinding::new("ctrl-k", FocusSearch, Some(SHELL)),
        KeyBinding::new("ctrl-a", SelectAllTiles, Some(SHELL)),
        KeyBinding::new("left", PreviousImage, Some(SHELL)),
        KeyBinding::new("escape", CloseDialog, Some(SHELL)),
        KeyBinding::new("enter", OpenTile, Some(SHELL)),
        KeyBinding::new("f", ToggleFavorite, Some(&typing_safe)),
        KeyBinding::new("shift-f", ToggleFavorite, Some(&typing_safe)),
        KeyBinding::new("space", ToggleFavorite, Some(&typing_safe)),
    ]
}

struct Fixture<'a> {
    owner: Entity<Owner>,
    input: Entity<TextInput>,
    cx: &'a mut VisualTestContext,
}

/// A window with the owner and its field, application shortcuts registered after the
/// field's own (the order in which a later binding would win a tie). The window is
/// the active one, as a window in use is: GPUI reports focus changes, and the field
/// draws its caret, in an active window only. A test window starts inactive.
fn open(cx: &mut TestAppContext) -> Fixture<'_> {
    cx.update(|cx| {
        ui::init(cx);
        cx.bind_keys(shell_bindings());
    });
    let (owner, cx) = cx.add_window_view(Owner::new);
    let input = owner.read_with(cx, |owner, _| owner.input.clone());
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    Fixture { owner, input, cx }
}

impl Fixture<'_> {
    fn focus_field(&mut self) {
        self.input.update_in(self.cx, |input, window, cx| {
            input.focus_handle(cx).focus(window, cx)
        });
        self.cx.run_until_parked();
    }

    fn focus_elsewhere(&mut self) {
        self.owner.update_in(self.cx, |owner, window, cx| {
            owner.elsewhere.focus(window, cx)
        });
        self.cx.run_until_parked();
    }

    fn field_is_focused(&mut self) -> bool {
        self.input.update_in(self.cx, |input, window, cx| {
            input.focus_handle(cx).is_focused(window)
        })
    }

    fn text(&self) -> String {
        self.input
            .read_with(self.cx, |input, _| input.text().to_owned())
    }

    fn selection(&self) -> Selection {
        self.input.read_with(self.cx, |input, _| input.selection())
    }

    fn selected(&self) -> Range<usize> {
        self.selection().range()
    }

    fn set_text(&mut self, text: &str) {
        self.input
            .update(self.cx, |input, cx| input.set_text(text, cx));
        self.cx.run_until_parked();
    }

    fn shortcuts(&self) -> Vec<&'static str> {
        self.owner
            .read_with(self.cx, |owner, _| owner.shortcuts.clone())
    }

    fn clipboard(&self) -> Option<String> {
        self.cx.read_from_clipboard().and_then(|item| item.text())
    }

    fn last_change(&self) -> Option<String> {
        self.owner
            .read_with(self.cx, |owner, _| owner.changes.last().cloned())
    }

    /// Runs what was scheduled for the next frame and returns how many callbacks that
    /// were. Nothing but the field schedules one in this window: it does so to have
    /// GPUI hand the caret's bounds to the platform.
    fn caret_reports(&mut self) -> usize {
        self.cx.update(|window, cx| window.simulate_next_frame(cx))
    }

    /// Where the caret would be drawn at `offset`, in the middle of the line's height.
    fn point_at(&mut self, offset: usize) -> Point<Pixels> {
        let before = self.selection();
        self.input
            .update(self.cx, |input, cx| input.set_selection(offset..offset, cx));
        self.cx.run_until_parked();
        let position = self.input.read_with(self.cx, |input, _| {
            let bounds = input.text_bounds().expect("the field was drawn");
            point(
                input.caret_x().expect("the field was drawn"),
                bounds.center().y,
            )
        });
        self.input.update(self.cx, |input, cx| {
            input.set_selection(
                before.anchor.min(before.head)..before.anchor.max(before.head),
                cx,
            )
        });
        self.cx.run_until_parked();
        position
    }

    fn mouse_down(&mut self, position: Point<Pixels>, click_count: usize, modifiers: Modifiers) {
        self.cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        });
    }

    fn mouse_up(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
    }

    fn drag_to(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
    }

    /// Lets `duration` pass on the executor's clock and runs what came due.
    fn advance(&mut self, duration: Duration) {
        self.cx.executor().advance_clock(duration);
        self.cx.run_until_parked();
    }

    /// The last frame drew the caret.
    fn caret_painted(&self) -> bool {
        self.input
            .read_with(self.cx, |input, _| input.caret_painted())
    }

    /// The field waits for a timer of its own (blink or autoscroll).
    fn has_timer(&self) -> bool {
        self.input
            .read_with(self.cx, |input, _| input.has_pending_timer())
    }

    /// How often the window was drawn so far.
    fn frames(&self) -> usize {
        self.owner.read_with(self.cx, |owner, _| owner.frames)
    }

    fn activate_window(&mut self) {
        self.cx.update(|window, _| window.activate_window());
        self.cx.run_until_parked();
    }

    fn deactivate_window(&mut self) {
        self.cx.deactivate_window();
        self.cx.run_until_parked();
    }

    fn primary(&mut self) -> Option<String> {
        self.cx
            .update(|_, cx| cx.read_from_primary().and_then(|item| item.text()))
    }

    fn set_primary(&mut self, text: &str) {
        self.cx
            .update(|_, cx| cx.write_to_primary(ClipboardItem::new_string(text.to_owned())));
    }

    fn middle_down(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_down(position, MouseButton::Middle, Modifiers::none());
    }

    fn middle_up(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_up(position, MouseButton::Middle, Modifiers::none());
    }

    fn middle_click(&mut self, position: Point<Pixels>) {
        self.middle_down(position);
        self.middle_up(position);
    }

    fn text_area(&self) -> gpui::Bounds<Pixels> {
        self.input
            .read_with(self.cx, |input, _| input.text_bounds())
            .expect("the field was drawn")
    }

    fn scroll(&self) -> f32 {
        f32::from(
            self.input
                .read_with(self.cx, |input, _| input.scroll_offset()),
        )
    }
}

/// A line much wider than the field.
const LONG: &str = "a text that is much wider than the field it is typed into";

#[gpui::test]
fn every_key_of_the_model_becomes_a_binding_in_the_field_context(cx: &mut TestAppContext) {
    let bindings = text_input::key_bindings();

    assert_eq!(bindings.len(), KEYMAP.len());
    cx.update(|cx| {
        ui::init(cx);
        // ui::init also binds the layer stack and the controls of epic E05.
        let others = ui::layers::key_bindings().len()
            + ui::slider::key_bindings().len()
            + ui::segmented::key_bindings().len()
            + ui::color_picker::key_bindings().len();
        assert_eq!(
            cx.key_bindings().borrow().bindings().count(),
            KEYMAP.len() + others
        );
    });
    assert_eq!(text_input::KEY_CONTEXT, "TextInput");
    assert_eq!(outside_text_input("Lightbox"), "(Lightbox) && !TextInput");
}

#[gpui::test]
fn a_click_focuses_the_field_and_typing_goes_into_it(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    assert!(!fixture.field_is_focused());

    // Without the focus, typed text goes nowhere.
    fixture.cx.simulate_input("x");
    assert_eq!(fixture.text(), "");

    let inside = fixture
        .input
        .read_with(fixture.cx, |input, _| input.text_bounds())
        .expect("the field was drawn")
        .center();
    fixture.cx.simulate_click(inside, Modifiers::none());
    assert!(fixture.field_is_focused());

    fixture.cx.simulate_input("tag one");
    assert_eq!(fixture.text(), "tag one");
    assert_eq!(fixture.selection(), Selection::caret(7));
    // The owner heard every change with the text after it.
    fixture.owner.read_with(fixture.cx, |owner, _| {
        assert_eq!(owner.changes.len(), 7);
        assert_eq!(owner.changes.first().map(String::as_str), Some("t"));
        assert_eq!(owner.changes.last().map(String::as_str), Some("tag one"));
    });

    fixture.focus_elsewhere();
    assert!(!fixture.field_is_focused());
    fixture.cx.simulate_input("z");
    assert_eq!(fixture.text(), "tag one");
}

#[gpui::test]
fn movement_selection_and_deletion_keys_edit_the_text(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("alpha beta");

    fixture.cx.simulate_keystrokes("home right right");
    assert_eq!(fixture.selection(), Selection::caret(2));
    fixture.cx.simulate_keystrokes("shift-right shift-right");
    assert_eq!(fixture.selected(), 2..4);
    fixture.cx.simulate_keystrokes("backspace");
    assert_eq!(fixture.text(), "ala beta");
    fixture.cx.simulate_keystrokes("end ctrl-shift-left");
    assert_eq!(fixture.selected(), 4..8);
    fixture.cx.simulate_keystrokes("delete");
    assert_eq!(fixture.text(), "ala ");
    fixture.cx.simulate_keystrokes("ctrl-left ctrl-right");
    assert_eq!(fixture.selection(), Selection::caret(3));
    fixture.cx.simulate_keystrokes("shift-home");
    assert_eq!(fixture.selection(), Selection { anchor: 3, head: 0 });
    fixture.cx.simulate_keystrokes("ctrl-backspace");
    assert_eq!(fixture.text(), " ");

    // Caret movement alone is reported as a selection change, not as a text change.
    fixture.owner.update(fixture.cx, |owner, _| {
        owner.changes.clear();
        owner.selections.clear();
    });
    fixture.cx.simulate_keystrokes("right left");
    fixture.owner.read_with(fixture.cx, |owner, _| {
        assert_eq!(owner.changes, Vec::<String>::new());
        assert_eq!(owner.selections, vec![1, 0]);
    });
}

#[gpui::test]
fn undo_and_redo_keys_walk_the_history(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("one two");

    fixture.cx.simulate_keystrokes("ctrl-z");
    assert_eq!(fixture.text(), "one ");
    fixture.cx.simulate_keystrokes("ctrl-z");
    assert_eq!(fixture.text(), "");
    fixture.cx.simulate_keystrokes("ctrl-shift-z");
    assert_eq!(fixture.text(), "one ");
    fixture.cx.simulate_keystrokes("ctrl-y");
    assert_eq!(fixture.text(), "one two");
}

#[gpui::test]
fn copy_cut_and_paste_use_the_clipboard(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("red green");

    // Nothing selected: the clipboard is left alone.
    fixture
        .cx
        .write_to_clipboard(ClipboardItem::new_string("before".to_owned()));
    fixture.cx.simulate_keystrokes("ctrl-c ctrl-x");
    assert_eq!(fixture.clipboard().as_deref(), Some("before"));
    assert_eq!(fixture.text(), "red green");

    fixture.cx.simulate_keystrokes("ctrl-shift-left ctrl-c");
    assert_eq!(fixture.clipboard().as_deref(), Some("green"));
    assert_eq!(fixture.text(), "red green");

    fixture
        .cx
        .simulate_keystrokes("home ctrl-shift-right ctrl-x");
    assert_eq!(fixture.clipboard().as_deref(), Some("red"));
    assert_eq!(fixture.text(), " green");

    fixture.cx.simulate_keystrokes("end ctrl-v ctrl-v");
    assert_eq!(fixture.text(), " greenredred");

    // Paste replaces the selection, and is one undo step.
    fixture.cx.simulate_keystrokes("ctrl-a ctrl-v");
    assert_eq!(fixture.text(), "red");
    fixture.cx.simulate_keystrokes("ctrl-z");
    assert_eq!(fixture.text(), " greenredred");
}

#[gpui::test]
fn pasted_line_breaks_become_spaces(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture
        .cx
        .write_to_clipboard(ClipboardItem::new_string("one\r\ntwo\nthree\n".to_owned()));

    fixture.cx.simulate_keystrokes("ctrl-v");

    assert_eq!(fixture.text(), "one two three");
    // The platform's own paste request goes the same way.
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.paste(ClipboardItem::new_string("\nfour\n".to_owned()), window, cx)
    });
    assert_eq!(fixture.text(), "one two three four");
}

#[gpui::test]
fn enter_and_escape_reach_the_owner_and_not_the_application(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("tag");

    fixture.cx.simulate_keystrokes("enter");
    fixture.cx.simulate_keystrokes("escape");

    fixture.owner.read_with(fixture.cx, |owner, _| {
        assert_eq!((owner.confirmed, owner.cancelled), (1, 1));
        assert_eq!(owner.shortcuts, Vec::<&str>::new());
    });
    // Neither key changed the text.
    assert_eq!(fixture.text(), "tag");
    assert!(fixture.field_is_focused());
}

#[gpui::test]
fn an_escape_the_owner_passes_on_falls_through_to_the_application(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture
        .owner
        .update(fixture.cx, |owner, _| owner.closes_on_cancel = false);

    fixture.cx.simulate_keystrokes("escape");

    fixture.owner.read_with(fixture.cx, |owner, _| {
        assert_eq!(owner.cancelled, 0);
        assert_eq!(owner.shortcuts, vec!["close"]);
    });
}

#[gpui::test]
fn application_shortcuts_stay_silent_while_the_field_handles_the_key(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();

    // Keys that type a character: the text gets them, the shortcut does not fire.
    fixture.cx.simulate_input("f F");
    fixture.cx.simulate_keystrokes("space");
    assert_eq!(fixture.text(), "f F ");
    // Keys the field binds itself.
    fixture.cx.simulate_keystrokes("ctrl-a");
    assert_eq!(fixture.selected(), 0..4);
    fixture.cx.simulate_keystrokes("left");
    assert_eq!(fixture.selection(), Selection::caret(0));
    assert_eq!(fixture.shortcuts(), Vec::<&str>::new());

    // A key the field does not use still reaches the application.
    fixture.cx.simulate_keystrokes("ctrl-k");
    assert_eq!(fixture.shortcuts(), vec!["focus-search"]);
    assert_eq!(fixture.text(), "f F ");

    // With the focus elsewhere every shortcut fires and the text stays.
    fixture.focus_elsewhere();
    fixture
        .cx
        .simulate_keystrokes("f shift-f space ctrl-a left escape enter");
    assert_eq!(
        fixture.shortcuts(),
        vec![
            "focus-search",
            "favorite",
            "favorite",
            "favorite",
            "select-all",
            "previous",
            "close",
            "open"
        ]
    );
    assert_eq!(fixture.text(), "f F ");
}

#[gpui::test]
fn arrow_up_and_down_move_the_caret_unless_the_owner_takes_them(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("abc");

    fixture.cx.simulate_keystrokes("up");
    assert_eq!(fixture.selection(), Selection::caret(0));
    fixture.cx.simulate_keystrokes("down");
    assert_eq!(fixture.selection(), Selection::caret(3));
    fixture.cx.simulate_keystrokes("shift-up");
    assert_eq!(fixture.selection(), Selection { anchor: 3, head: 0 });

    fixture.cx.simulate_keystrokes("end");
    fixture
        .owner
        .update(fixture.cx, |owner, _| owner.takes_arrows = true);
    fixture.cx.simulate_keystrokes("up down up");
    assert_eq!(fixture.selection(), Selection::caret(3));
    fixture.owner.read_with(fixture.cx, |owner, _| {
        assert_eq!(owner.arrows, vec!["up", "down", "up"]);
    });
}

#[gpui::test]
fn a_long_text_scrolls_and_the_caret_stays_inside_the_field(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();

    let caret_is_visible = |fixture: &Fixture| {
        fixture.input.read_with(fixture.cx, |input, _| {
            let bounds = input.text_bounds().expect("the field was drawn");
            let caret = input.caret_x().expect("the field was drawn");
            assert!(
                caret >= bounds.left() && caret + px(1.) <= bounds.right(),
                "caret at {caret:?} outside {bounds:?} (scroll {:?})",
                input.scroll_offset()
            );
        });
    };
    let scroll = |fixture: &Fixture| {
        f32::from(
            fixture
                .input
                .read_with(fixture.cx, |input, _| input.scroll_offset()),
        )
    };

    fixture.cx.simulate_input("short");
    assert_eq!(scroll(&fixture), 0.0);
    caret_is_visible(&fixture);

    fixture
        .cx
        .simulate_input("a text that is much wider than the field it is typed into");
    let at_end = scroll(&fixture);
    assert!(at_end > 0.0, "the line scrolled");
    caret_is_visible(&fixture);

    // Walking left moves the view only when the caret reaches its left edge.
    fixture.cx.simulate_keystrokes("left left");
    assert_eq!(scroll(&fixture), at_end);
    caret_is_visible(&fixture);
    for _ in 0..40 {
        fixture.cx.simulate_keystrokes("left");
        caret_is_visible(&fixture);
    }
    assert!(scroll(&fixture) < at_end);

    fixture.cx.simulate_keystrokes("home");
    assert_eq!(scroll(&fixture), 0.0);
    caret_is_visible(&fixture);
    fixture.cx.simulate_keystrokes("end");
    assert_eq!(scroll(&fixture), at_end);
    caret_is_visible(&fixture);

    // A shorter text does not leave the view scrolled past its end.
    fixture.cx.simulate_keystrokes("ctrl-a backspace");
    assert_eq!(scroll(&fixture), 0.0);
    caret_is_visible(&fixture);
}

#[gpui::test]
fn the_pointer_places_the_caret_and_drags_a_selection(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.set_text("alpha beta gamma");
    let at = |fixture: &mut Fixture, offset| fixture.point_at(offset);
    let (two, seven, twelve) = (
        at(&mut fixture, 2),
        at(&mut fixture, 7),
        at(&mut fixture, 12),
    );

    fixture.cx.simulate_click(two, Modifiers::none());
    assert!(fixture.field_is_focused());
    assert_eq!(fixture.selection(), Selection::caret(2));

    // Shift and a click extend the selection from the caret.
    fixture.mouse_down(seven, 1, Modifiers::shift());
    fixture.mouse_up(seven);
    assert_eq!(fixture.selection(), Selection { anchor: 2, head: 7 });

    // A drag selects, also backwards, and goes on outside the field.
    fixture.mouse_down(seven, 1, Modifiers::none());
    fixture.drag_to(twelve);
    assert_eq!(
        fixture.selection(),
        Selection {
            anchor: 7,
            head: 12
        }
    );
    fixture.drag_to(two);
    assert_eq!(fixture.selection(), Selection { anchor: 7, head: 2 });
    fixture.drag_to(point(px(-50.), px(300.)));
    assert_eq!(fixture.selection(), Selection { anchor: 7, head: 0 });
    fixture.mouse_up(two);

    // After the button is released the pointer no longer selects.
    fixture
        .cx
        .simulate_mouse_move(twelve, None, Modifiers::none());
    assert_eq!(fixture.selection(), Selection { anchor: 7, head: 0 });
}

#[gpui::test]
fn a_double_click_selects_a_word_and_a_triple_click_everything(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.set_text("alpha beta gamma");
    // Inside the glyphs, not on a boundary between two of them.
    let nudge = point(px(2.), px(0.));
    let in_beta = fixture.point_at(7) + nudge;
    let in_gamma = fixture.point_at(13) + nudge;
    let in_alpha = fixture.point_at(1) + nudge;

    fixture.mouse_down(in_beta, 2, Modifiers::none());
    assert_eq!(
        fixture.selection(),
        Selection {
            anchor: 6,
            head: 10
        }
    );

    // Dragging after the double click extends word by word, in both directions.
    fixture.drag_to(in_gamma);
    assert_eq!(
        fixture.selection(),
        Selection {
            anchor: 6,
            head: 16
        }
    );
    fixture.drag_to(in_alpha);
    assert_eq!(
        fixture.selection(),
        Selection {
            anchor: 10,
            head: 0
        }
    );
    fixture.mouse_up(in_alpha);

    fixture.mouse_down(in_beta, 3, Modifiers::none());
    fixture.mouse_up(in_beta);
    assert_eq!(
        fixture.selection(),
        Selection {
            anchor: 0,
            head: 16
        }
    );
}

#[gpui::test]
fn an_input_method_composes_through_the_input_handler(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("a🙂");

    fixture.input.update_in(fixture.cx, |input, window, cx| {
        // The platform addresses the text in UTF-16: "a" is 1 unit, the emoji 2.
        assert_eq!(input.text_length_utf16(window, cx), Some(3));
        let selection = input.selected_text_range(false, window, cx).unwrap();
        assert_eq!((selection.range, selection.reversed), (3..3, false));
        let mut adjusted = None;
        assert_eq!(
            input
                .text_for_range(0..2, &mut adjusted, window, cx)
                .as_deref(),
            Some("a🙂")
        );
        assert_eq!(adjusted, Some(0..3));

        input.replace_and_mark_text_in_range(None, "に", None, window, cx);
        input.replace_and_mark_text_in_range(None, "にほ", Some(1..2), window, cx);
        assert_eq!(input.text(), "a🙂にほ");
        assert!(input.is_composing());
        assert_eq!(input.marked_text_range(window, cx), Some(3..5));
        assert_eq!(
            input.selected_text_range(false, window, cx).unwrap().range,
            4..5
        );
    });
    fixture.cx.run_until_parked();

    // Enter and Escape during a composition do not reach the owner.
    fixture.cx.simulate_keystrokes("enter");
    fixture.owner.read_with(fixture.cx, |owner, _| {
        assert_eq!((owner.confirmed, owner.cancelled), (0, 0));
        assert_eq!(owner.shortcuts, Vec::<&str>::new());
    });
    assert_eq!(fixture.text(), "a🙂にほ");
    assert!(!fixture
        .input
        .read_with(fixture.cx, |input, _| input.is_composing()));

    fixture.cx.simulate_keystrokes("end");
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "ん", None, window, cx);
        input.replace_text_in_range(None, "本", window, cx);
        assert_eq!(input.text(), "a🙂にほ本");
        assert_eq!(input.marked_text_range(window, cx), None);
        // Offsets past the end or inside the emoji's surrogate pair are harmless.
        input.set_selected_text_range(2..99, window, cx);
        assert_eq!(input.selection().range(), 5..14);
        input.replace_text_in_range(Some(2..40), "!", window, cx);
        assert_eq!(input.text(), "a🙂!");
    });
    fixture.cx.run_until_parked();

    // The composition was one undo step.
    fixture.cx.simulate_keystrokes("ctrl-z ctrl-z");
    assert_eq!(fixture.text(), "a🙂にほ");
    fixture.cx.simulate_keystrokes("enter");
    fixture
        .owner
        .read_with(fixture.cx, |owner, _| assert_eq!(owner.confirmed, 1));
}

#[gpui::test]
fn the_platform_gets_bounds_for_the_candidate_window(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();

    fixture.input.update_in(fixture.cx, |input, window, cx| {
        let bounds = input.text_bounds().expect("the field was drawn");
        // An empty field answers with its left edge.
        let caret = input.bounds_for_range(0..0, bounds, window, cx).unwrap();
        assert_eq!((caret.left(), caret.size.width), (bounds.left(), px(0.)));
    });
    fixture.cx.simulate_input("e🙂漢");
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        let bounds = input.text_bounds().expect("the field was drawn");
        let emoji = input.bounds_for_range(1..3, bounds, window, cx).unwrap();
        assert!(emoji.left() > bounds.left() && emoji.size.width > px(0.));
        assert_eq!(
            (emoji.top(), emoji.bottom()),
            (bounds.top(), bounds.bottom())
        );
        let rectangles = input.selection_bounds_for_range(0..99, bounds, window, cx);
        assert_eq!(rectangles.len(), 1);
        // A point inside the emoji maps to a UTF-16 offset at one of its edges.
        let index = input
            .character_index_for_point(emoji.center(), window, cx)
            .unwrap();
        assert!(index == 1 || index == 3, "{index}");
        assert_eq!(
            input.character_index_for_point(point(px(-5.), px(-5.)), window, cx),
            None
        );
    });

    // The Linux backends ask right after a composition changed the text, before the
    // frame with that text is drawn: X11 for the selection, Wayland for the start of
    // the marked text. Both get the place where the composition starts, taken from
    // the line that is on the screen.
    fixture.cx.simulate_keystrokes("left");
    let start = fixture.input.update_in(fixture.cx, |input, window, cx| {
        let bounds = input.text_bounds().expect("the field was drawn");
        let start = input.bounds_for_range(3..3, bounds, window, cx).unwrap();
        assert!(start.left() > bounds.left());

        input.replace_and_mark_text_in_range(None, "にほ", None, window, cx);

        assert_eq!(input.text(), "e🙂にほ漢");
        assert_eq!(input.marked_text_range(window, cx), Some(3..5));
        let selection = input.selected_text_range(true, window, cx).unwrap();
        assert_eq!(selection.range, 5..5);
        assert_eq!(
            input.bounds_for_range(selection.range, bounds, window, cx),
            Some(start)
        );
        assert_eq!(
            input.bounds_for_range(3..3, bounds, window, cx),
            Some(start)
        );
        // Text in front of the composition is where it was.
        let emoji = input.bounds_for_range(1..3, bounds, window, cx).unwrap();
        assert!(emoji.left() > bounds.left() && emoji.right() == start.left());
        start
    });
    // The frame with the composed text agrees, and has the composed text behind it.
    fixture.cx.run_until_parked();
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        let bounds = input.text_bounds().expect("the field was drawn");
        assert_eq!(
            input.bounds_for_range(3..3, bounds, window, cx),
            Some(start)
        );
        let composed = input.bounds_for_range(3..5, bounds, window, cx).unwrap();
        assert_eq!(composed.left(), start.left());
        assert!(composed.size.width > px(0.));
    });
}

/// On Linux the candidate window of an input method goes where the platform was last
/// handed the caret's bounds, and the backends take them only between compositions.
/// The field has GPUI hand them over after every frame in which the caret can have
/// moved: it took the focus, or the text or the selection changed.
#[gpui::test]
fn the_platform_is_handed_the_caret_whenever_it_can_have_moved(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    assert_eq!(fixture.caret_reports(), 0, "a field without the focus");

    // The focus alone: a second field takes over from the first without an edit.
    fixture.focus_field();
    assert!(fixture.caret_reports() > 0, "the field took the focus");

    fixture.cx.simulate_input("tag");
    assert!(fixture.caret_reports() > 0, "typing");
    fixture.cx.simulate_keystrokes("left");
    assert!(fixture.caret_reports() > 0, "moving the caret");
    fixture.set_text("another");
    assert!(fixture.caret_reports() > 0, "the owner set the text");

    // A frame in which the field is drawn as it was reports nothing.
    fixture.owner.update(fixture.cx, |_, cx| cx.notify());
    fixture.cx.run_until_parked();
    assert_eq!(fixture.caret_reports(), 0, "nothing changed");
    fixture.cx.simulate_keystrokes("home home");
    assert!(fixture.caret_reports() > 0, "Home moved the caret");
    assert_eq!(fixture.caret_reports(), 0, "the second Home moved nothing");

    fixture.focus_elsewhere();
    assert_eq!(fixture.caret_reports(), 0, "the focus left");
    fixture.set_text("unfocused");
    assert_eq!(fixture.caret_reports(), 0, "a field without the focus");
}

#[gpui::test]
fn a_disabled_field_takes_no_focus_and_no_input(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("kept");

    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.set_disabled(true, window, cx)
    });
    fixture.cx.run_until_parked();

    // Disabling gave up the focus, and neither keys nor the pointer reach the field.
    assert!(!fixture.field_is_focused());
    fixture.cx.simulate_input("x");
    fixture.cx.simulate_keystrokes("backspace");
    fixture.focus_elsewhere();
    fixture.cx.simulate_keystrokes("ctrl-a");
    let inside = fixture
        .input
        .read_with(fixture.cx, |input, _| input.text_bounds())
        .expect("the field was drawn")
        .center();
    fixture.cx.simulate_click(inside, Modifiers::none());
    assert!(!fixture.field_is_focused());
    assert_eq!(fixture.text(), "kept");
    assert!(fixture
        .input
        .read_with(fixture.cx, |input, _| input.is_disabled()));
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        assert!(!input.accepts_text_input(window, cx));
        input.replace_text_in_range(None, "y", window, cx);
        assert_eq!(input.text(), "kept");
    });
    // With the focus outside the field, the application has its shortcut back.
    assert_eq!(fixture.shortcuts(), vec!["select-all"]);

    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.set_disabled(false, window, cx)
    });
    fixture.cx.run_until_parked();
    fixture.cx.simulate_click(inside, Modifiers::none());
    assert!(fixture.field_is_focused());
    fixture.cx.simulate_keystrokes("end");
    fixture.cx.simulate_input("!");
    assert_eq!(fixture.text(), "kept!");
}

/// `readonly` of a DOM `input` (the address of a link the About section could not
/// open): the field takes the focus, a selection and a copy, and no change of its
/// text from keys, the clipboard, the primary selection, an input method or assistive
/// technology. It draws no caret.
#[gpui::test]
fn a_read_only_field_is_selected_and_copied_but_never_changed(cx: &mut TestAppContext) {
    const ADDRESS: &str = "https://example.invalid/issues";
    let mut fixture = open(cx);
    fixture.input.update(fixture.cx, |input, cx| {
        input.set_read_only(true, cx);
        input.set_text(ADDRESS, cx);
    });
    fixture.cx.run_until_parked();
    assert!(fixture
        .input
        .read_with(fixture.cx, |input, _| input.is_read_only()));
    let changes_before = fixture.last_change();

    // A press focuses it and puts the selection's start; no caret is drawn, in the
    // phase of the blink in which an editable field shows one.
    let inside = fixture.text_area().center();
    fixture.cx.simulate_click(inside, Modifiers::none());
    assert!(fixture.field_is_focused());
    assert!(
        fixture.selection().is_empty(),
        "a press puts a caret position"
    );
    assert!(!fixture.caret_painted());
    assert!(!fixture.has_timer(), "nothing blinks");

    // Keys, the clipboard and the primary selection change nothing.
    fixture.cx.simulate_input("x");
    fixture
        .cx
        .simulate_keystrokes("backspace delete ctrl-backspace ctrl-delete ctrl-z");
    fixture
        .cx
        .write_to_clipboard(ClipboardItem::new_string("pasted".into()));
    fixture.cx.simulate_keystrokes("ctrl-v");
    fixture.set_primary("primary");
    fixture.middle_click(inside);
    assert_eq!(fixture.text(), ADDRESS);

    // An input method is told the field takes no text, and gets none in.
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        assert!(!input.accepts_text_input(window, cx));
        input.replace_text_in_range(None, "y", window, cx);
        input.replace_and_mark_text_in_range(None, "ni", None, window, cx);
        assert!(!input.is_composing());
        assert_eq!(input.text(), ADDRESS);
    });

    // Assistive technology reads it as read-only and cannot set it.
    fixture.input.update(fixture.cx, |input, cx| {
        assert!(input.accessibility().read_only);
        input.a11y_set_value("other", cx);
        input.a11y_replace_selected_text("other", cx);
        assert_eq!(input.text(), ADDRESS);
    });

    // The whole address is selected and copied; a cut copies nothing and removes
    // nothing.
    fixture.cx.simulate_keystrokes("ctrl-a");
    assert_eq!(fixture.selected(), 0..ADDRESS.len());
    fixture.cx.simulate_keystrokes("ctrl-x");
    assert_eq!(fixture.clipboard().as_deref(), Some("pasted"));
    assert_eq!(fixture.text(), ADDRESS);
    fixture.cx.simulate_keystrokes("ctrl-c");
    assert_eq!(fixture.clipboard().as_deref(), Some(ADDRESS));
    assert_eq!(fixture.primary().as_deref(), Some(ADDRESS));
    assert_eq!(
        fixture.last_change(),
        changes_before,
        "the owner heard of no change of the text"
    );

    // Editable again, it is a field like any other.
    fixture.input.update(fixture.cx, |input, cx| {
        input.set_read_only(false, cx);
        assert!(!input.accessibility().read_only);
    });
    fixture.cx.simulate_keystrokes("end");
    fixture.cx.simulate_input("!");
    assert_eq!(fixture.text(), format!("{ADDRESS}!"));
    assert!(fixture.caret_painted());
}

#[gpui::test]
fn the_owner_sets_the_text_and_completes_a_token(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("dog ca");

    // `applySuggestionToValue`: the token "ca" at 4..6 becomes "cat ".
    fixture.input.update(fixture.cx, |input, cx| {
        input.replace_range(4..6, "cat ", cx)
    });
    fixture.cx.run_until_parked();
    assert_eq!(fixture.text(), "dog cat ");
    assert_eq!(fixture.selection(), Selection::caret(8));
    fixture.cx.simulate_input("x");
    assert_eq!(fixture.text(), "dog cat x");

    // Echoing the same text back changes nothing; a new text resets caret and history.
    let changes = fixture
        .owner
        .read_with(fixture.cx, |owner, _| owner.changes.len());
    fixture.cx.simulate_keystrokes("home");
    fixture.set_text("dog cat x");
    assert_eq!(fixture.selection(), Selection::caret(0));
    fixture.set_text("");
    assert_eq!(fixture.text(), "");
    fixture.cx.simulate_keystrokes("ctrl-z");
    assert_eq!(fixture.text(), "");
    fixture.owner.read_with(fixture.cx, |owner, _| {
        assert_eq!(owner.changes.len(), changes + 1);
        assert_eq!(owner.changes.last().map(String::as_str), Some(""));
    });
}

#[gpui::test]
fn a_filter_keeps_what_is_not_accepted_out_of_the_field(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.input.update(fixture.cx, |input, _| {
        input.set_accept(Some(|text| text.chars().all(|c| c.is_ascii_digit())))
    });
    fixture
        .cx
        .write_to_clipboard(ClipboardItem::new_string("4x".to_owned()));

    fixture.cx.simulate_input("1a2");
    fixture.cx.simulate_keystrokes("ctrl-v");
    fixture.cx.simulate_input("3");

    assert_eq!(fixture.text(), "123");
}

/// Ctrl+X without a selection cuts nothing, but it ends a composition. When the filter
/// refuses what was composed, the field goes back to the text before it, and the owner
/// hears of that text as it heard of the composed one.
#[gpui::test]
fn a_cut_that_ends_a_refused_composition_tells_the_owner(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.input.update(fixture.cx, |input, _| {
        input.set_accept(Some(|text| text.chars().all(|c| c.is_ascii_digit())))
    });
    fixture.cx.simulate_input("12");
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.replace_and_mark_text_in_range(None, "３", None, window, cx);
    });
    fixture.cx.run_until_parked();
    assert_eq!(fixture.last_change().as_deref(), Some("12３"));

    fixture.cx.simulate_keystrokes("ctrl-x");

    assert_eq!(fixture.text(), "12");
    assert_eq!(fixture.last_change().as_deref(), Some("12"));
    assert_eq!(fixture.clipboard(), None);
    assert!(!fixture
        .input
        .read_with(fixture.cx, |input, _| input.is_composing()));
}

// The caret

/// The caret is shown for a phase and hidden for the next, on the executor's clock.
#[gpui::test]
fn the_caret_of_a_focused_field_blinks_in_the_active_window(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    assert!(!fixture.caret_painted(), "a field without the focus");
    assert!(!fixture.has_timer());

    fixture.focus_field();
    assert!(
        fixture.caret_painted(),
        "the focus starts with the caret shown"
    );
    assert!(fixture.has_timer());

    fixture.advance(CARET_BLINK_PHASE - Duration::from_millis(1));
    assert!(fixture.caret_painted());
    fixture.advance(Duration::from_millis(1));
    assert!(!fixture.caret_painted(), "hidden after one phase");
    fixture.advance(CARET_BLINK_PHASE);
    assert!(fixture.caret_painted(), "shown again after two");
    fixture.advance(CARET_BLINK_PHASE);
    assert!(!fixture.caret_painted());
    assert!(fixture.has_timer());
}

#[gpui::test]
fn an_edit_or_a_caret_move_shows_the_caret_for_a_whole_phase(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.advance(CARET_BLINK_PHASE);
    assert!(!fixture.caret_painted());

    // Typing while the caret is hidden shows it at once, and for a whole phase.
    fixture.cx.simulate_input("ab");
    assert!(fixture.caret_painted());
    fixture.advance(CARET_BLINK_PHASE - Duration::from_millis(1));
    assert!(fixture.caret_painted());
    fixture.advance(Duration::from_millis(1));
    assert!(!fixture.caret_painted());

    fixture.cx.simulate_keystrokes("left");
    assert!(fixture.caret_painted(), "a caret move");
    fixture.advance(CARET_BLINK_PHASE);
    assert!(!fixture.caret_painted());

    // The owner writing into the field counts as well.
    fixture.set_text("other");
    assert!(fixture.caret_painted(), "a text set by the owner");

    // Typing faster than the phase never lets the caret go.
    for _ in 0..12 {
        fixture.advance(CARET_BLINK_PHASE / 2);
        assert!(fixture.caret_painted());
        fixture.cx.simulate_input("x");
        assert!(fixture.caret_painted());
    }

    // A key that changes nothing does not start the cycle again.
    fixture.cx.simulate_keystrokes("end");
    fixture.advance(CARET_BLINK_PHASE);
    assert!(!fixture.caret_painted());
    fixture.cx.simulate_keystrokes("end");
    assert!(!fixture.caret_painted(), "End at the end moved nothing");
}

#[gpui::test]
fn the_caret_and_its_timer_go_with_the_focus(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("tag");
    assert!(fixture.caret_painted() && fixture.has_timer());

    fixture.focus_elsewhere();
    assert!(!fixture.caret_painted());
    assert!(!fixture.has_timer(), "no timer outlives the focus");
    let frames = fixture.frames();
    fixture.advance(CARET_BLINK_PHASE * 10);
    assert_eq!(
        fixture.frames(),
        frames,
        "a field without the focus draws nothing"
    );

    // Back in the field the cycle starts anew, with the caret shown.
    fixture.advance(Duration::from_millis(250));
    fixture.focus_field();
    assert!(fixture.caret_painted());
    fixture.advance(CARET_BLINK_PHASE - Duration::from_millis(1));
    assert!(fixture.caret_painted());
    fixture.advance(Duration::from_millis(1));
    assert!(!fixture.caret_painted());
}

/// WebKit draws no caret in a window without input focus; a window on a display
/// without a window manager, as the comparison harness has it, is never active.
#[gpui::test]
fn a_window_that_is_not_active_draws_no_caret_and_keeps_no_timer(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("tag");
    assert!(fixture.caret_painted());

    fixture.deactivate_window();
    assert!(fixture.field_is_focused(), "the field keeps the focus");
    assert!(!fixture.caret_painted());
    assert!(
        !fixture.has_timer(),
        "no timer outlives the window's activity"
    );
    let frames = fixture.frames();
    fixture.advance(CARET_BLINK_PHASE * 10);
    assert_eq!(fixture.frames(), frames);
    assert!(!fixture.caret_painted());

    // A focus set by code in the inactive window (a scripted Ctrl+K) shows none either.
    fixture.focus_elsewhere();
    fixture.focus_field();
    fixture.set_text("scripted");
    assert!(fixture.field_is_focused());
    assert!(!fixture.caret_painted());
    assert!(!fixture.has_timer());

    fixture.activate_window();
    assert!(fixture.caret_painted(), "the window is active again");
    assert!(fixture.has_timer());
    fixture.advance(CARET_BLINK_PHASE);
    assert!(!fixture.caret_painted());
}

#[gpui::test]
fn an_idle_focused_field_asks_for_less_than_two_frames_a_second(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("idle");
    let frames = fixture.frames();

    // Ten seconds, looked at every 50 ms.
    for _ in 0..200 {
        fixture.advance(Duration::from_millis(50));
    }

    let drawn = fixture.frames() - frames;
    assert_eq!(drawn, 16, "one frame for each change of the caret");
    assert!(drawn <= 20);
}

#[gpui::test]
fn a_selection_has_no_caret_and_does_not_blink(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("alpha");

    fixture.cx.simulate_keystrokes("shift-left");
    assert!(!fixture.caret_painted());
    assert!(!fixture.has_timer());
    let frames = fixture.frames();
    fixture.advance(CARET_BLINK_PHASE * 4);
    assert_eq!(fixture.frames(), frames);

    fixture.cx.simulate_keystrokes("right");
    assert!(
        fixture.caret_painted(),
        "the selection collapsed to a caret"
    );
    assert!(fixture.has_timer());
}

#[gpui::test]
fn a_held_pointer_keeps_the_caret_shown(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("alpha beta");
    let at = fixture.point_at(3);
    fixture.advance(CARET_BLINK_PHASE);
    assert!(!fixture.caret_painted());

    fixture.mouse_down(at, 1, Modifiers::none());
    assert!(fixture.caret_painted(), "the press shows the caret");
    assert!(
        !fixture.has_timer(),
        "and it stays while the button is held"
    );
    fixture.advance(CARET_BLINK_PHASE * 3);
    assert!(fixture.caret_painted());

    fixture.mouse_up(at);
    assert!(fixture.caret_painted());
    assert!(fixture.has_timer());
    fixture.advance(CARET_BLINK_PHASE);
    assert!(
        !fixture.caret_painted(),
        "the release started the cycle again"
    );
}

/// A middle press while the left button is held ends the drag without a release of
/// its own, so it has to let the caret go as the release would.
#[gpui::test]
fn a_middle_press_during_a_drag_lets_the_caret_blink_again(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("alpha beta");
    let pressed = fixture.point_at(3);
    let elsewhere = fixture.point_at(7);

    // The middle press moves the caret, and then one that leaves it where it is.
    for (middle, caret) in [(elsewhere, 7), (pressed, 3)] {
        fixture.mouse_down(pressed, 1, Modifiers::none());
        assert!(fixture.caret_painted());
        assert!(!fixture.has_timer(), "held by the left button");

        fixture.middle_down(middle);
        assert_eq!(fixture.selected(), caret..caret);
        assert!(fixture.caret_painted());
        assert!(fixture.has_timer(), "the cancelled drag let the caret go");
        fixture.advance(CARET_BLINK_PHASE);
        assert!(
            !fixture.caret_painted(),
            "it blinks while both buttons are still down"
        );

        // Neither release finds a drag to end: the cycle goes on undisturbed.
        fixture.middle_up(middle);
        fixture.mouse_up(pressed);
        assert_eq!(fixture.text(), "alpha beta", "nothing to paste");
        assert!(!fixture.caret_painted());
        assert!(fixture.has_timer());
        fixture.advance(CARET_BLINK_PHASE);
        assert!(fixture.caret_painted());
        fixture.advance(CARET_BLINK_PHASE);
        assert!(!fixture.caret_painted());
    }
}

/// The owner disables the field while the left button is held in it and enables it
/// again: the drag is gone, and the caret is not held for it any more.
#[gpui::test]
fn a_field_disabled_and_enabled_during_a_drag_blinks_again(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("alpha beta");
    let at = fixture.point_at(3);

    // Both in one update, with no frame in between, and then a frame apart.
    for frame_between in [false, true] {
        fixture.mouse_down(at, 1, Modifiers::none());
        assert!(fixture.caret_painted());
        assert!(!fixture.has_timer(), "held by the left button");

        fixture.input.update_in(fixture.cx, |input, window, cx| {
            input.set_disabled(true, window, cx)
        });
        if frame_between {
            fixture.cx.run_until_parked();
            assert!(!fixture.caret_painted());
            assert!(!fixture.has_timer());
        }
        fixture.input.update_in(fixture.cx, |input, window, cx| {
            input.set_disabled(false, window, cx)
        });
        fixture.focus_field();
        assert!(fixture.caret_painted());
        assert!(fixture.has_timer(), "no hold is left of the drag");
        fixture.advance(CARET_BLINK_PHASE);
        assert!(!fixture.caret_painted());

        // The release of the button comes late and finds no drag.
        fixture.mouse_up(at);
        assert!(!fixture.caret_painted());
        assert!(fixture.has_timer());
        fixture.advance(CARET_BLINK_PHASE);
        assert!(fixture.caret_painted());
    }
}

#[gpui::test]
fn a_field_that_is_disabled_or_no_longer_drawn_keeps_no_timer(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    assert!(fixture.has_timer());

    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.set_disabled(true, window, cx)
    });
    fixture.cx.run_until_parked();
    assert!(!fixture.caret_painted());
    assert!(!fixture.has_timer());

    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.set_disabled(false, window, cx)
    });
    fixture.focus_field();
    assert!(fixture.caret_painted() && fixture.has_timer());

    // The owner stops drawing the field while it has the focus.
    fixture.owner.update(fixture.cx, |owner, cx| {
        owner.field_hidden = true;
        cx.notify();
    });
    fixture.cx.run_until_parked();
    assert!(
        !fixture.has_timer(),
        "no timer outlives the field on the screen"
    );
    let frames = fixture.frames();
    fixture.advance(CARET_BLINK_PHASE * 5);
    assert_eq!(fixture.frames(), frames);
}

// The primary selection

#[gpui::test]
fn a_selection_made_with_the_keys_goes_to_the_primary_selection(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("red green");
    assert_eq!(fixture.primary(), None, "typing selects nothing");

    fixture.cx.simulate_keystrokes("shift-left shift-left");
    assert_eq!(fixture.primary().as_deref(), Some("en"));
    fixture.cx.simulate_keystrokes("ctrl-shift-left");
    assert_eq!(fixture.primary().as_deref(), Some("green"));

    // A caret writes nothing: what was selected last stays.
    fixture.cx.simulate_keystrokes("left");
    assert_eq!(fixture.selection(), Selection::caret(4));
    assert_eq!(fixture.primary().as_deref(), Some("green"));

    fixture.cx.simulate_keystrokes("ctrl-a");
    assert_eq!(fixture.primary().as_deref(), Some("red green"));
    // The clipboard is another thing.
    assert_eq!(fixture.clipboard(), None);

    // A selection the owner sets is not the user's.
    fixture.set_primary("elsewhere");
    fixture
        .input
        .update(fixture.cx, |input, cx| input.set_selection(0..3, cx));
    fixture.cx.run_until_parked();
    fixture
        .input
        .update(fixture.cx, |input, cx| input.select_all(cx));
    fixture.cx.run_until_parked();
    assert_eq!(fixture.primary().as_deref(), Some("elsewhere"));
}

#[gpui::test]
fn a_selection_made_with_the_pointer_goes_to_the_primary_selection_on_release(
    cx: &mut TestAppContext,
) {
    let mut fixture = open(cx);
    fixture.set_text("alpha beta gamma");
    let (two, seven) = (fixture.point_at(2), fixture.point_at(7));
    let nudge = point(px(2.), px(0.));
    let in_beta = seven + nudge;
    fixture.set_primary("before");

    // A plain click puts a caret and leaves the primary selection alone.
    fixture.cx.simulate_click(two, Modifiers::none());
    assert_eq!(fixture.primary().as_deref(), Some("before"));

    // A drag: nothing while the button is held, the selection on release.
    fixture.mouse_down(two, 1, Modifiers::none());
    fixture.drag_to(seven);
    assert_eq!(fixture.selected(), 2..7);
    assert_eq!(fixture.primary().as_deref(), Some("before"));
    fixture.mouse_up(seven);
    assert_eq!(fixture.primary().as_deref(), Some("pha b"));

    // Shift and a click extend, and the release writes.
    fixture.cx.simulate_click(two, Modifiers::none());
    fixture.mouse_down(seven, 1, Modifiers::shift());
    fixture.mouse_up(seven);
    assert_eq!(fixture.primary().as_deref(), Some("pha b"));
    fixture.set_primary("before");
    fixture.mouse_down(two, 1, Modifiers::none());
    fixture.mouse_up(two);
    fixture.mouse_down(seven, 1, Modifiers::shift());
    assert_eq!(fixture.primary().as_deref(), Some("before"));
    fixture.mouse_up(seven);
    assert_eq!(fixture.primary().as_deref(), Some("pha b"));

    // A double click selects a word; its release writes it.
    fixture.mouse_down(in_beta, 2, Modifiers::none());
    assert_eq!(fixture.primary().as_deref(), Some("pha b"));
    fixture.mouse_up(in_beta);
    assert_eq!(fixture.primary().as_deref(), Some("beta"));

    // A triple click selects everything at once.
    fixture.mouse_down(in_beta, 3, Modifiers::none());
    assert_eq!(fixture.primary().as_deref(), Some("alpha beta gamma"));
    fixture.mouse_up(in_beta);
}

#[gpui::test]
fn a_middle_click_pastes_the_primary_selection_at_the_pressed_position(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.set_text("0123456789");
    let five = fixture.point_at(5);
    fixture.set_primary("MID");
    fixture
        .cx
        .write_to_clipboard(ClipboardItem::new_string("clipboard".to_owned()));
    assert!(!fixture.field_is_focused());

    // The press puts the caret and takes the focus; the release pastes.
    fixture.middle_down(five);
    assert!(fixture.field_is_focused());
    assert_eq!(fixture.selection(), Selection::caret(5));
    assert_eq!(fixture.text(), "0123456789");
    fixture.middle_up(five);

    assert_eq!(fixture.text(), "01234MID56789");
    assert_eq!(fixture.selection(), Selection::caret(8));
    assert_eq!(fixture.last_change().as_deref(), Some("01234MID56789"));
    // Typing goes on behind the pasted text, and the paste is one undo step.
    fixture.cx.simulate_input("x");
    assert_eq!(fixture.text(), "01234MIDx56789");
    fixture.cx.simulate_keystrokes("ctrl-z ctrl-z");
    assert_eq!(fixture.text(), "0123456789");
    // The clipboard had no part in it, and the primary selection is still there.
    assert_eq!(fixture.clipboard().as_deref(), Some("clipboard"));
    assert_eq!(fixture.primary().as_deref(), Some("MID"));
}

#[gpui::test]
fn a_middle_click_replaces_nothing_and_follows_the_single_line_rule(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input("alpha beta");
    let (two, seven) = (fixture.point_at(2), fixture.point_at(7));
    // "beta" is selected and so is the primary selection.
    fixture.cx.simulate_keystrokes("ctrl-shift-left");
    assert_eq!(fixture.primary().as_deref(), Some("beta"));

    // The press collapses the selection to a caret under the pointer; the selected
    // text is pasted there and stays where it was.
    fixture.middle_click(two);
    assert_eq!(fixture.text(), "albetapha beta");
    assert_eq!(fixture.selection(), Selection::caret(6));

    // Line breaks inside become spaces, the one at the end is dropped.
    fixture.set_text("alpha beta");
    fixture.set_primary("P\nQ\tR\r\n");
    fixture.middle_click(seven);
    assert_eq!(fixture.text(), "alpha bP Q Reta");

    // An empty primary selection only moves the caret.
    fixture.set_primary("");
    fixture.middle_click(two);
    assert_eq!(fixture.text(), "alpha bP Q Reta");
    assert_eq!(fixture.selection(), Selection::caret(2));
}

#[gpui::test]
fn a_middle_click_obeys_the_filter_and_a_disabled_field_ignores_it(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.set_text("1234");
    let two = fixture.point_at(2);
    fixture.input.update(fixture.cx, |input, _| {
        input.set_accept(Some(|text| text.chars().all(|c| c.is_ascii_digit())))
    });

    fixture.set_primary("x9");
    fixture.middle_click(two);
    assert_eq!(fixture.text(), "1234", "a refused paste does not happen");
    assert_eq!(fixture.selection(), Selection::caret(2));
    fixture.set_primary("99\n");
    fixture.middle_click(two);
    assert_eq!(fixture.text(), "129934");

    fixture.focus_elsewhere();
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.set_disabled(true, window, cx)
    });
    fixture.cx.run_until_parked();
    fixture.middle_click(two);
    assert_eq!(fixture.text(), "129934");
    assert!(!fixture.field_is_focused());
}

#[gpui::test]
fn a_middle_release_pastes_only_while_the_field_still_has_the_focus(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.set_text("abcdef");
    let three = fixture.point_at(3);
    fixture.set_primary("X");

    // Released outside the field, the paste still goes to the pressed position.
    fixture.middle_down(three);
    fixture.middle_up(point(px(400.), px(300.)));
    assert_eq!(fixture.text(), "abcXdef");

    // The focus went elsewhere between press and release: nothing is pasted.
    fixture.middle_down(three);
    fixture.focus_elsewhere();
    fixture.middle_up(three);
    assert_eq!(fixture.text(), "abcXdef");
    // And a release without a press in the field pastes nothing.
    fixture.focus_field();
    fixture.middle_up(three);
    assert_eq!(fixture.text(), "abcXdef");
}

// A drag past the edge of the field

#[gpui::test]
fn a_drag_held_beyond_the_right_edge_keeps_scrolling_and_selecting(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input(LONG);
    fixture.cx.simulate_keystrokes("home");
    assert_eq!(fixture.scroll(), 0.0);
    let start = fixture.point_at(2);
    let area = fixture.text_area();
    let outside = point(area.right() + px(24.), start.y);

    fixture.mouse_down(start, 1, Modifiers::none());
    fixture.drag_to(outside);
    let first = fixture.selection();
    assert_eq!(first.anchor, 2);
    assert!(first.head > 2 && first.head < LONG.len(), "{first:?}");
    assert!(fixture.has_timer(), "the pointer is held outside the field");

    // The pointer does not move; time passes.
    let mut heads = vec![first.head];
    let mut scrolls = vec![fixture.scroll()];
    for _ in 0..200 {
        if *heads.last().unwrap() == LONG.len() {
            break;
        }
        fixture.advance(DRAG_AUTOSCROLL_INTERVAL);
        heads.push(fixture.selection().head);
        scrolls.push(fixture.scroll());
    }
    assert_eq!(
        heads.last(),
        Some(&LONG.len()),
        "the selection reached the end"
    );
    assert!(heads.len() > 3, "in several steps: {heads:?}");
    assert!(heads.windows(2).all(|pair| pair[0] < pair[1]), "{heads:?}");
    assert!(
        scrolls.windows(2).all(|pair| pair[0] <= pair[1]),
        "{scrolls:?}"
    );
    assert!(scrolls.last() > scrolls.first());
    assert_eq!(fixture.selection().anchor, 2);

    // The line has ended: one more step changes nothing and the timer is gone.
    fixture.advance(DRAG_AUTOSCROLL_INTERVAL);
    assert!(!fixture.has_timer());
    let frames = fixture.frames();
    fixture.advance(DRAG_AUTOSCROLL_INTERVAL * 20);
    assert_eq!(fixture.frames(), frames);

    fixture.mouse_up(outside);
    assert_eq!(fixture.primary().as_deref(), Some(&LONG[2..]));
}

#[gpui::test]
fn a_drag_held_beyond_the_left_edge_scrolls_back_to_the_start(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input(LONG);
    assert!(fixture.scroll() > 0.0);
    let start = fixture.point_at(LONG.len() - 2);
    let area = fixture.text_area();
    let outside = point(area.left() - px(24.), start.y);

    fixture.mouse_down(start, 1, Modifiers::none());
    fixture.drag_to(outside);
    for _ in 0..200 {
        if fixture.selection().head == 0 {
            break;
        }
        fixture.advance(DRAG_AUTOSCROLL_INTERVAL);
    }

    assert_eq!(
        fixture.selection(),
        Selection {
            anchor: LONG.len() - 2,
            head: 0
        }
    );
    assert_eq!(fixture.scroll(), 0.0);
    fixture.mouse_up(outside);
}

#[gpui::test]
fn the_pointer_coming_back_or_the_release_ends_the_scrolling(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input(LONG);
    fixture.cx.simulate_keystrokes("home");
    let start = fixture.point_at(2);
    let area = fixture.text_area();
    let outside = point(area.right() + px(24.), start.y);
    let inside = point(area.center().x, start.y);

    // Back inside: the selection follows the pointer and then stays.
    fixture.mouse_down(start, 1, Modifiers::none());
    fixture.drag_to(outside);
    fixture.advance(DRAG_AUTOSCROLL_INTERVAL);
    fixture.advance(DRAG_AUTOSCROLL_INTERVAL);
    assert!(fixture.has_timer());
    fixture.drag_to(inside);
    assert!(!fixture.has_timer());
    let held = fixture.selection();
    assert!(held.head < LONG.len());
    fixture.advance(DRAG_AUTOSCROLL_INTERVAL * 10);
    assert_eq!(fixture.selection(), held);

    // Outside again, then released there.
    fixture.drag_to(outside);
    assert!(fixture.has_timer());
    fixture.advance(DRAG_AUTOSCROLL_INTERVAL);
    let before_release = fixture.selection();
    assert!(before_release.head > held.head);
    fixture.mouse_up(outside);
    // The caret is not drawn (there is a selection), so no timer is left at all.
    assert!(!fixture.has_timer());
    fixture.advance(DRAG_AUTOSCROLL_INTERVAL * 10);
    assert_eq!(fixture.selection(), before_release);
    assert!(
        before_release.head < LONG.len(),
        "it had not reached the end"
    );

    // Losing the focus in the middle of a drag ends it as well.
    fixture.mouse_down(start, 1, Modifiers::none());
    fixture.drag_to(outside);
    assert!(fixture.has_timer());
    fixture.focus_elsewhere();
    assert!(!fixture.has_timer());
}

#[gpui::test]
fn a_word_drag_held_beyond_the_edge_extends_by_words(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.focus_field();
    fixture.cx.simulate_input(LONG);
    fixture.cx.simulate_keystrokes("home");
    // Inside "text" (2..6).
    let in_text = fixture.point_at(3) + point(px(2.), px(0.));
    let area = fixture.text_area();
    let outside = point(area.right() + px(24.), in_text.y);

    fixture.mouse_down(in_text, 2, Modifiers::none());
    assert_eq!(fixture.selected(), 2..6);
    fixture.drag_to(outside);
    for _ in 0..200 {
        if fixture.selection().head == LONG.len() {
            break;
        }
        fixture.advance(DRAG_AUTOSCROLL_INTERVAL);
        // Every stop is the end of a word or of the spaces behind one.
        let head = fixture.selection().head;
        assert!(
            head == LONG.len()
                || LONG.as_bytes()[head] == b' '
                || LONG.as_bytes()[head - 1] == b' ',
            "{head}"
        );
    }

    assert_eq!(
        fixture.selection(),
        Selection {
            anchor: 2,
            head: LONG.len()
        }
    );
    fixture.mouse_up(outside);
}

// Assistive technology

/// GPUI's test platform builds no accessibility tree, so this reads what the field
/// would put into it: its description, and the nodes made of it.
#[gpui::test]
fn the_field_exposes_its_value_placeholder_and_selection(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.input.update(fixture.cx, |input, cx| {
        input.set_placeholder("Tags: cat -dog", cx);
        input.set_label("Search", cx);
    });

    let empty = fixture
        .input
        .read_with(fixture.cx, |input, _| input.accessibility());
    assert_eq!(empty.value, "");
    assert_eq!(empty.placeholder.as_deref(), Some("Tags: cat -dog"));
    assert!(!empty.disabled);
    assert_eq!(
        empty.runs.len(),
        1,
        "an empty field has a run for its caret"
    );

    fixture.focus_field();
    fixture.cx.simulate_input("cat 👍🏽 dog");
    fixture
        .cx
        .simulate_keystrokes("shift-left shift-left shift-left");
    let exposed = fixture
        .input
        .read_with(fixture.cx, |input, _| input.accessibility());
    assert_eq!(exposed.value, "cat 👍🏽 dog");
    // Characters are clusters: c, a, t, space, the emoji, space, d, o, g.
    assert_eq!(
        exposed.runs[0].character_lengths,
        vec![1, 1, 1, 1, 8, 1, 1, 1, 1]
    );
    assert_eq!(exposed.runs[0].word_starts, vec![0, 4, 6]);
    assert_eq!(
        exposed.anchor,
        RunPosition {
            run: 0,
            character: 9
        }
    );
    assert_eq!(
        exposed.focus,
        RunPosition {
            run: 0,
            character: 6
        }
    );

    let ids = [accesskit::NodeId(7)];
    let (runs, selection) = text_run_nodes(&exposed, &ids);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].role(), Role::TextRun);
    assert_eq!(runs[0].value(), Some("cat 👍🏽 dog"));
    assert_eq!(runs[0].character_lengths(), &[1, 1, 1, 1, 8, 1, 1, 1, 1]);
    assert_eq!(runs[0].word_starts(), &[0, 4, 6]);
    assert_eq!(
        selection,
        accesskit::TextSelection {
            anchor: accesskit::TextPosition {
                node: accesskit::NodeId(7),
                character_index: 9,
            },
            focus: accesskit::TextPosition {
                node: accesskit::NodeId(7),
                character_index: 6,
            },
        }
    );

    fixture.focus_elsewhere();
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.set_disabled(true, window, cx)
    });
    assert!(
        fixture
            .input
            .read_with(fixture.cx, |input, _| input.accessibility())
            .disabled
    );
}

#[gpui::test]
fn a_long_value_is_exposed_as_several_runs_that_cover_it(cx: &mut TestAppContext) {
    let fixture = open(cx);
    let text = "tag ".repeat(100);
    fixture
        .input
        .update(fixture.cx, |input, cx| input.set_text(&text, cx));

    let exposed = fixture
        .input
        .read_with(fixture.cx, |input, _| input.accessibility());
    // "tag " a hundred times loses nothing: the field keeps a space at the end.
    assert_eq!(exposed.value.len(), 400);
    let ids = [accesskit::NodeId(1), accesskit::NodeId(2)];
    let (runs, selection) = text_run_nodes(&exposed, &ids);

    assert_eq!(runs.len(), 2);
    let joined: String = runs.iter().filter_map(|run| run.value()).collect();
    assert_eq!(joined, exposed.value);
    assert_eq!(runs[0].character_lengths().len(), 255);
    assert_eq!(runs[1].character_lengths().len(), 145);
    // The caret is at the end of the text: behind the last character of the last run.
    assert_eq!(
        selection.focus,
        accesskit::TextPosition {
            node: accesskit::NodeId(2),
            character_index: 145,
        }
    );
    assert_eq!(selection.anchor, selection.focus);
}

#[gpui::test]
fn assistive_technology_edits_through_the_model_like_the_user(cx: &mut TestAppContext) {
    let mut fixture = open(cx);
    fixture.set_text("cat dog");
    let changes = fixture
        .owner
        .read_with(fixture.cx, |owner, _| owner.changes.len());

    // SetTextSelection: "dog", made backwards.
    fixture.input.update(fixture.cx, |input, cx| {
        input.a11y_set_selection(
            RunPosition {
                run: 0,
                character: 7,
            },
            RunPosition {
                run: 0,
                character: 4,
            },
            cx,
        )
    });
    fixture.cx.run_until_parked();
    assert_eq!(fixture.selection(), Selection { anchor: 7, head: 4 });

    // ReplaceSelectedText: a paste over the selection, one line.
    fixture.input.update(fixture.cx, |input, cx| {
        input.a11y_replace_selected_text("bird\nsong", cx)
    });
    fixture.cx.run_until_parked();
    assert_eq!(fixture.text(), "cat bird song");
    assert_eq!(fixture.selection(), Selection::caret(13));

    // SetValue: the whole text, and the owner hears of both changes.
    fixture
        .input
        .update(fixture.cx, |input, cx| input.a11y_set_value("fox\n", cx));
    fixture.cx.run_until_parked();
    assert_eq!(fixture.text(), "fox");
    fixture.owner.read_with(fixture.cx, |owner, _| {
        assert_eq!(
            owner.changes[changes..],
            ["cat bird song".to_owned(), "fox".to_owned()]
        );
    });
    // Each was one undo step.
    fixture.focus_field();
    fixture.cx.simulate_keystrokes("ctrl-z");
    assert_eq!(fixture.text(), "cat bird song");
    fixture.cx.simulate_keystrokes("ctrl-z");
    assert_eq!(fixture.text(), "cat dog");

    // Undo brought back the selection the replacement was made over.
    assert_eq!(fixture.selection(), Selection { anchor: 7, head: 4 });

    // The filter applies, and a disabled field takes nothing.
    fixture.input.update(fixture.cx, |input, cx| {
        input.set_accept(Some(|text| !text.contains('x')));
        input.a11y_set_value("box", cx);
    });
    assert_eq!(fixture.text(), "cat dog");
    fixture.input.update_in(fixture.cx, |input, window, cx| {
        input.set_accept(None);
        input.set_disabled(true, window, cx);
        input.a11y_set_value("no", cx);
        input.a11y_replace_selected_text("no", cx);
        input.a11y_set_selection(
            RunPosition {
                run: 0,
                character: 0,
            },
            RunPosition {
                run: 0,
                character: 3,
            },
            cx,
        );
    });
    assert_eq!(fixture.text(), "cat dog");
    assert_eq!(fixture.selection(), Selection { anchor: 7, head: 4 });
}

/// Three fields on the application background, for the renderer test: an empty one
/// with its placeholder, one with text, and a disabled one.
struct Fields {
    empty: Entity<TextInput>,
    edited: Entity<TextInput>,
    disabled: Entity<TextInput>,
}

impl Fields {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |text: &str, placeholder: &'static str| {
            cx.new(|cx| {
                let mut input = TextInput::new(ThemeName::Dark, window, cx);
                input.set_placeholder(placeholder, cx);
                input.set_text(text, cx);
                input
            })
        };
        let empty = field("", "placeholder");
        let edited = field("alpha beta gamma", "");
        let disabled = field("disabled", "");
        disabled.update(cx, |input, cx| input.set_disabled(true, window, cx));
        Self {
            empty,
            edited,
            disabled,
        }
    }
}

impl Render for Fields {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(24.))
            .bg(rgba(DARK.roles.bg_canvas.to_rgba_u32()))
            .text_size(px(13.))
            .children(
                [&self.empty, &self.edited, &self.disabled]
                    .map(|input| div().w(px(FIELD_WIDTH)).child(input.clone())),
            )
    }
}

/// The real field through GPUI's renderer: frame, focus ring, selection, caret,
/// placeholder, the dimmed disabled state and a scrolled line, read back as pixels.
#[test]
fn the_field_draws_its_states_with_the_theme_tokens() {
    if let Err(error) = gpui_platform::current_headless_renderer() {
        if std::env::var_os("MEDIATAGGER_GPUI_REQUIRE_RENDERER").is_some() {
            panic!("no headless renderer: {error:#}");
        }
        eprintln!("skipped: no GPU adapter for the headless renderer ({error:#})");
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    let roles = DARK.roles;
    // A dark field's fill (`text::field_visuals`).
    let fill = roles.bg_input;
    let rgb = |color: Rgba| [color.r, color.g, color.b, 0xff];

    let window = cx
        .open_window(size(px(320.), px(220.)), |window, cx| {
            cx.new(|cx| Fields::new(window, cx))
        })
        .expect("open the window");
    let (empty, edited, disabled) = cx
        .update_window(window.into(), |_, window, cx| {
            let fields = window.root::<Fields>().flatten().expect("the root view");
            let fields = fields.read(cx);
            (
                fields.empty.clone(),
                fields.edited.clone(),
                fields.disabled.clone(),
            )
        })
        .expect("the window is open");
    cx.update_window(window.into(), |_, window, cx| {
        edited.update(cx, |input, cx| {
            input.focus_handle(cx).focus(window, cx);
            // "beta"
            input.set_selection(6..10, cx);
        });
    })
    .expect("the window is open");
    cx.run_until_parked();

    let scale = cx
        .update_window(window.into(), |_, window, _| window.scale_factor())
        .expect("the window is open");
    let capture = cx
        .capture_screenshot(window.into())
        .expect("capture the window");
    if let Some(target) = screenshot_target("text-input-states.png") {
        capture.save(&target).expect("write the screenshot");
        eprintln!("screenshot: {}", target.display());
    }
    let text_area = |cx: &mut HeadlessAppContext, input: &Entity<TextInput>| {
        cx.update(|cx| input.read(cx).text_bounds())
            .expect("the field was drawn")
    };
    let device = |value: Pixels| (f32::from(value) * scale).round() as u32;
    let count = |area: gpui::Bounds<Pixels>, color: [u8; 4]| {
        let mut pixels = 0;
        for y in device(area.top())..device(area.bottom()) {
            for x in device(area.left())..device(area.right()) {
                if capture.get_pixel(x, y).0 == color {
                    pixels += 1;
                }
            }
        }
        pixels
    };
    // The frame around a text area: the padding of a field (8px 12px) on each side.
    let frame = |area: gpui::Bounds<Pixels>| {
        gpui::Bounds::from_corners(
            point(area.left() - px(12.), area.top() - px(8.)),
            point(area.right() + px(12.), area.bottom() + px(8.)),
        )
    };
    let pixel = |x: Pixels, y: Pixels| capture.get_pixel(device(x), device(y)).0;

    // The empty field: field background, a one-pixel border, the placeholder drawn,
    // no caret and no selection.
    let empty_area = text_area(&mut cx, &empty);
    let empty_frame = frame(empty_area);
    assert_eq!(
        pixel(empty_frame.left() + px(4.), empty_frame.center().y),
        rgb(fill)
    );
    let border_alpha = f32::from(roles.border_default.a) / 255.0;
    let blend = |top: u8, under: u8| {
        (f32::from(top) * border_alpha + f32::from(under) * (1.0 - border_alpha)).round() as u8
    };
    let expected_border = [
        blend(roles.border_default.r, fill.r),
        blend(roles.border_default.g, fill.g),
        blend(roles.border_default.b, fill.b),
        0xff,
    ];
    let border_pixel = pixel(empty_frame.center().x, empty_frame.top());
    assert!(
        border_pixel
            .iter()
            .zip(expected_border)
            .all(|(a, b)| (i32::from(*a) - i32::from(b)).abs() <= 2),
        "the border of an unfocused field: {border_pixel:?}, expected {expected_border:?}"
    );
    assert!(
        count(empty_area, rgb(fill)) < count(empty_frame, rgb(fill)),
        "the placeholder is drawn"
    );
    assert_eq!(count(empty_frame, rgb(roles.accent)), 0);

    // The focused field: accent border, the selection in accent with text on it.
    let edited_area = text_area(&mut cx, &edited);
    let edited_frame = frame(edited_area);
    assert_eq!(
        pixel(edited_frame.center().x, edited_frame.top()),
        rgb(roles.accent),
        "the border of the focused field"
    );
    let selected = count(edited_area, rgb(roles.accent));
    assert!(
        selected > 100,
        "the selection is filled ({selected} pixels)"
    );
    assert_eq!(
        pixel(edited_area.left() + px(1.), edited_area.top()),
        rgb(fill),
        "nothing is selected at the start of the line"
    );

    // The disabled field is dimmed: its background is between the page and the field.
    let disabled_frame = frame(text_area(&mut cx, &disabled));
    let dimmed = pixel(disabled_frame.left() + px(4.), disabled_frame.center().y);
    assert_ne!(dimmed, rgb(fill));
    assert_ne!(dimmed, rgb(roles.bg_canvas));

    // A long line with the caret at its end: the caret is drawn at the right edge of
    // the text area and nothing is drawn outside the frame.
    cx.update_window(window.into(), |_, _, cx| {
        edited.update(cx, |input, cx| {
            input.set_text("a line that is much wider than the field it is in", cx)
        });
    })
    .expect("the window is open");
    cx.run_until_parked();
    let capture = cx
        .capture_screenshot(window.into())
        .expect("capture the window");
    if let Some(target) = screenshot_target("text-input-scrolled.png") {
        capture.save(&target).expect("write the screenshot");
        eprintln!("screenshot: {}", target.display());
    }
    let (caret_x, scroll) = cx.update(|cx| {
        let input = edited.read(cx);
        (
            input.caret_x().expect("the field was drawn"),
            input.scroll_offset(),
        )
    });
    assert!(scroll > px(0.), "the line scrolled");
    assert!(caret_x >= edited_area.left() && caret_x + px(1.) <= edited_area.right());
    // The window of this test was never activated, and a window that is not the
    // active one draws no caret: behind the last character is the field's background.
    assert_eq!(
        capture
            .get_pixel(device(caret_x), device(edited_area.center().y))
            .0,
        rgb(fill),
        "no caret in a window that is not active"
    );
    cx.update_window(window.into(), |_, window, _| window.activate_window())
        .expect("the window is open");
    cx.run_until_parked();
    let capture = cx
        .capture_screenshot(window.into())
        .expect("capture the window");
    if let Some(target) = screenshot_target("text-input-caret.png") {
        capture.save(&target).expect("write the screenshot");
        eprintln!("screenshot: {}", target.display());
    }
    let pixel = |x: Pixels, y: Pixels| capture.get_pixel(device(x), device(y)).0;
    assert_eq!(
        pixel(caret_x, edited_area.center().y),
        rgb(roles.text_primary),
        "the caret"
    );
    for x in [edited_frame.left() - px(3.), edited_frame.right() + px(3.)] {
        for y in device(edited_frame.top())..device(edited_frame.bottom()) {
            assert_eq!(
                capture.get_pixel(device(x), y).0,
                rgb(roles.bg_canvas),
                "the text is clipped to the field"
            );
        }
    }
}

/// The field started as Zed's example `crates/gpui/examples/input.rs`, which is under the
/// Apache License 2.0 (section 4): the repository carries the licence text as Zed does,
/// with its copyright notice, and every file that keeps code of the example names the
/// example and its copyright holder, says that it was changed and names that text.
#[test]
fn the_files_derived_from_zeds_example_carry_its_notice_and_the_licence_text() {
    let licence = include_str!("../../../../../LICENSES/Apache-2.0.txt");
    assert!(licence.starts_with("Copyright 2022 - 2025 Zed Industries, Inc.\n"));
    assert!(
        licence.contains("Apache License\n                           Version 2.0, January 2004\n")
    );
    assert!(licence.contains("TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION"));
    assert!(licence.trim_end().ends_with("END OF TERMS AND CONDITIONS"));

    for (file, source) in [
        (
            "media_tagger_gpui/src/ui/text_input.rs",
            include_str!("../../src/ui/text_input.rs"),
        ),
        (
            "media_tagger_client/src/text.rs",
            include_str!("../../../media_tagger_client/src/text.rs"),
        ),
        (
            "media_tagger_client/src/text/editor.rs",
            include_str!("../../../media_tagger_client/src/text/editor.rs"),
        ),
        (
            "media_tagger_client/src/text/utf16.rs",
            include_str!("../../../media_tagger_client/src/text/utf16.rs"),
        ),
        (
            "media_tagger_client/src/text/boundary.rs",
            include_str!("../../../media_tagger_client/src/text/boundary.rs"),
        ),
        (
            "media_tagger_client/src/text/tests.rs",
            include_str!("../../../media_tagger_client/src/text/tests.rs"),
        ),
    ] {
        // The notice is in the module documentation at the top of the file.
        let header: String = source
            .lines()
            .take_while(|line| line.starts_with("//!"))
            .map(|line| line.trim_start_matches("//!").trim())
            .collect::<Vec<_>>()
            .join(" ");
        for part in [
            "crates/gpui/examples/input.rs",
            "https://github.com/zed-industries/zed",
            "Copyright 2022 - 2025 Zed Industries, Inc.",
            "Apache License, Version 2.0",
            "LICENSES/Apache-2.0.txt",
        ] {
            assert!(header.contains(part), "{file} does not say {part:?}");
        }
        if file.ends_with("text.rs") {
            // The module root names the files that carry the changed code.
            assert!(header.contains("each with its own notice"), "{file}");
        } else {
            assert!(
                header.contains("has been changed for Tagrove")
                    || header.contains("Changed for Tagrove"),
                "{file} does not say that it was changed"
            );
        }
    }
}
