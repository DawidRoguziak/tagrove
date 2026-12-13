//! The shared controls on GPUI's test platform (epic E05), ported from
//! `src/ui/controls/__tests__/controls.test.tsx`: the slider and the segmented control
//! answer the keys of native range and radio inputs, ask their owner, and keep showing
//! the owner's value.

use gpui::{
    div, prelude::*, Context, Entity, Focusable, SharedString, Subscription, TestAppContext,
    VisualTestContext, Window,
};
use media_tagger_client::controls::SliderRange;
use media_tagger_gpui::ui::{
    self, layers,
    segmented::{SegmentedControl, SegmentedEvent, SegmentedOption},
    slider::{Slider, SliderEvent},
};

const OPTIONS: [(&str, &str); 3] = [("all", "All"), ("image", "Images"), ("video", "Video")];

fn options() -> Vec<SegmentedOption> {
    OPTIONS
        .iter()
        .map(|(value, label)| SegmentedOption::new(*value, *label))
        .collect()
}

/// An owner of a slider and two segmented groups. It accepts what they ask for unless
/// told to reject it.
struct Owner {
    slider: Entity<Slider>,
    groups: [Entity<SegmentedControl>; 2],
    inputs: Vec<f64>,
    changes: Vec<(usize, SharedString)>,
    accept: bool,
    _subscriptions: Vec<Subscription>,
}

impl Owner {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let slider = cx.new(|cx| Slider::new(SliderRange::new(0.0, 100.0), 20.0, "Zoom", cx));
        let groups = ["First", "Second"].map(|label| {
            cx.new(|cx| SegmentedControl::new(label, options(), Some("all".into()), cx))
        });
        let mut subscriptions =
            vec![
                cx.subscribe(&slider, |owner: &mut Self, slider, event, cx| {
                    let SliderEvent::Input(value) = *event;
                    owner.inputs.push(value);
                    if owner.accept {
                        slider.update(cx, |slider, cx| slider.set_value(value, cx));
                    }
                }),
            ];
        for (index, group) in groups.iter().enumerate() {
            subscriptions.push(
                cx.subscribe(group, move |owner: &mut Self, group, event, cx| {
                    let SegmentedEvent::Change(value) = event.clone();
                    owner.changes.push((index, value.clone()));
                    if owner.accept {
                        group.update(cx, |group, cx| group.set_value(Some(value), cx));
                    }
                }),
            );
        }
        Self {
            slider,
            groups,
            inputs: Vec::new(),
            changes: Vec::new(),
            accept: true,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for Owner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        layers::root(cx)
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.groups[0].clone())
            .child(self.groups[1].clone())
            .child(div().w_64().child(self.slider.clone()))
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Owner>, VisualTestContext) {
    cx.update(ui::init);
    let window = cx.add_window(Owner::new);
    let owner = window.root(cx).expect("the owner");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    // As a window does when it opens.
    cx.update(layers::focus_root);
    cx.run_until_parked();
    (owner, cx)
}

fn focus_slider(owner: &Entity<Owner>, cx: &mut VisualTestContext) -> Entity<Slider> {
    let slider = owner.read_with(cx, |owner, _| owner.slider.clone());
    let handle = slider.read_with(cx, |slider, cx| slider.focus_handle(cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.run_until_parked();
    slider
}

fn slider_value(slider: &Entity<Slider>, cx: &mut VisualTestContext) -> f64 {
    slider.read_with(cx, |slider, _| slider.value())
}

#[gpui::test]
fn the_slider_answers_the_keys_of_a_range_input(cx: &mut TestAppContext) {
    let (owner, mut cx) = open(cx);
    let slider = focus_slider(&owner, &mut cx);

    for (keys, value) in [
        ("right", 21.0),
        ("up", 22.0),
        ("left", 21.0),
        ("down", 20.0),
        ("pageup", 30.0),
        ("pagedown", 20.0),
        ("end", 100.0),
        ("home", 0.0),
    ] {
        cx.simulate_keystrokes(keys);
        assert_eq!(slider_value(&slider, &mut cx), value, "{keys}");
    }
    cx.simulate_keystrokes("left");
    assert_eq!(
        owner.read_with(&cx, |owner, _| owner.inputs.len()),
        8,
        "no input at the start"
    );
}

#[gpui::test]
fn the_slider_keeps_the_committed_value_when_the_owner_rejects_an_input(cx: &mut TestAppContext) {
    let (owner, mut cx) = open(cx);
    owner.update(&mut cx, |owner, _| owner.accept = false);
    let slider = focus_slider(&owner, &mut cx);

    cx.simulate_keystrokes("end");
    assert_eq!(
        owner.read_with(&cx, |owner, _| owner.inputs.clone()),
        [100.0]
    );
    assert_eq!(slider_value(&slider, &mut cx), 20.0);

    slider.update(&mut cx, |slider, cx| slider.set_value(80.0, cx));
    assert_eq!(
        slider_value(&slider, &mut cx),
        80.0,
        "an outside change shows"
    );
}

fn group_value(
    owner: &Entity<Owner>,
    index: usize,
    cx: &mut VisualTestContext,
) -> Option<SharedString> {
    let group = owner.read_with(cx, |owner, _| owner.groups[index].clone());
    group.read_with(cx, |group, _| group.value().cloned())
}

fn segment_focused(
    owner: &Entity<Owner>,
    group: usize,
    segment: usize,
    cx: &mut VisualTestContext,
) -> bool {
    let group = owner.read_with(cx, |owner, _| owner.groups[group].clone());
    let handle = group.read_with(cx, |group, _| {
        group.focus_handle(segment).cloned().expect("segment")
    });
    cx.update(|window, _| handle.is_focused(window))
}

#[gpui::test]
fn segmented_groups_are_one_tab_stop_each_and_arrows_select(cx: &mut TestAppContext) {
    let (owner, mut cx) = open(cx);

    cx.simulate_keystrokes("tab");
    assert!(
        segment_focused(&owner, 0, 0, &mut cx),
        "the selected segment of the first group"
    );
    cx.simulate_keystrokes("right");
    assert_eq!(group_value(&owner, 0, &mut cx).as_deref(), Some("image"));
    assert!(segment_focused(&owner, 0, 1, &mut cx));
    assert_eq!(
        group_value(&owner, 1, &mut cx).as_deref(),
        Some("all"),
        "groups are independent"
    );

    cx.simulate_keystrokes("tab");
    assert!(
        segment_focused(&owner, 1, 0, &mut cx),
        "Tab leaves the group for the next one"
    );

    cx.simulate_keystrokes("left");
    assert_eq!(
        group_value(&owner, 1, &mut cx).as_deref(),
        Some("video"),
        "arrows wrap"
    );
    cx.simulate_keystrokes("down");
    assert_eq!(group_value(&owner, 1, &mut cx).as_deref(), Some("all"));
    assert_eq!(owner.read_with(&cx, |owner, _| owner.changes.len()), 3);
}

#[gpui::test]
fn a_segmented_group_waits_for_its_owner(cx: &mut TestAppContext) {
    let (owner, mut cx) = open(cx);
    owner.update(&mut cx, |owner, _| owner.accept = false);

    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes("right");
    assert_eq!(
        owner.read_with(&cx, |owner, _| owner.changes.clone()),
        [(0, SharedString::from("image"))]
    );
    assert_eq!(
        group_value(&owner, 0, &mut cx).as_deref(),
        Some("all"),
        "still the owner's value"
    );
    assert!(segment_focused(&owner, 0, 1, &mut cx), "the focus moved");

    // From the focused segment, not the selected one.
    cx.simulate_keystrokes("right");
    assert_eq!(
        owner.read_with(&cx, |owner, _| owner.changes.last().cloned()),
        Some((0, SharedString::from("video")))
    );
    // Back onto the selected segment: no change, as a checked radio fires none.
    cx.simulate_keystrokes("right");
    assert_eq!(owner.read_with(&cx, |owner, _| owner.changes.len()), 2);
}

/// Ported from the same file: a button clicks once and a disabled one does not, the
/// switch asks its owner, a click on a segment asks once and waits for the owner, and
/// a press or drag on the slider's track asks for the value under the pointer. Also the
/// active theme as a global that themed text fields follow.
mod pointer_and_activation {
    use gpui::{
        div, point, prelude::*, px, Bounds, Context, Entity, FocusHandle, KeyUpEvent, Keystroke,
        Modifiers, MouseButton, MouseMoveEvent, Pixels, SharedString, Subscription, TestAppContext,
        VisualTestContext, Window,
    };
    use media_tagger_client::{controls::SliderRange, theme::ThemeName};
    use media_tagger_gpui::ui::{
        self,
        button::Button,
        layers,
        segmented::{SegmentedControl, SegmentedEvent},
        slider::{Slider, SliderEvent},
        switch::Switch,
        text_input::TextInput,
        theme,
    };

    use super::options;

    struct Board {
        action: FocusHandle,
        action_disabled: bool,
        clicks: usize,
        checked: bool,
        switch_disabled: bool,
        switch_requests: Vec<bool>,
        slider: Entity<Slider>,
        inputs: Vec<f64>,
        group: Entity<SegmentedControl>,
        changes: Vec<SharedString>,
        accept: bool,
        _subscriptions: Vec<Subscription>,
    }

    impl Board {
        fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
            let slider = cx.new(|cx| Slider::new(SliderRange::new(0.0, 100.0), 20.0, "Zoom", cx));
            let group =
                cx.new(|cx| SegmentedControl::new("Media type", options(), Some("all".into()), cx));
            let subscriptions = vec![
                cx.subscribe(&slider, |board: &mut Self, slider, event, cx| {
                    let SliderEvent::Input(value) = *event;
                    board.inputs.push(value);
                    if board.accept {
                        slider.update(cx, |slider, cx| slider.set_value(value, cx));
                    }
                }),
                cx.subscribe(&group, |board: &mut Self, group, event, cx| {
                    let SegmentedEvent::Change(value) = event.clone();
                    board.changes.push(value.clone());
                    if board.accept {
                        group.update(cx, |group, cx| group.set_value(Some(value), cx));
                    }
                }),
            ];
            Self {
                action: cx.focus_handle().tab_stop(true),
                action_disabled: false,
                clicks: 0,
                checked: false,
                switch_disabled: false,
                switch_requests: Vec::new(),
                slider,
                inputs: Vec::new(),
                group,
                changes: Vec::new(),
                accept: true,
                _subscriptions: subscriptions,
            }
        }
    }

    impl Render for Board {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let clicked = cx.entity().downgrade();
            let switched = clicked.clone();
            layers::root(cx)
                .size_full()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div().flex().child(
                        div().debug_selector(|| "action".into()).child(
                            Button::new("action", "Action")
                                .track_focus(&self.action)
                                .disabled(self.action_disabled)
                                .on_click(move |_, _, cx| {
                                    clicked
                                        .update(cx, |board, cx| {
                                            board.clicks += 1;
                                            cx.notify();
                                        })
                                        .ok();
                                }),
                        ),
                    ),
                )
                .child(
                    div().flex().child(
                        div().debug_selector(|| "switch".into()).child(
                            Switch::new("switch", self.checked, "Switch")
                                .text("Text")
                                .disabled(self.switch_disabled)
                                .on_change(move |checked, _, cx| {
                                    switched
                                        .update(cx, |board, cx| {
                                            board.switch_requests.push(checked);
                                            if board.accept {
                                                board.checked = checked;
                                            }
                                            cx.notify();
                                        })
                                        .ok();
                                }),
                        ),
                    ),
                )
                .child(
                    div().flex().child(
                        div()
                            .debug_selector(|| "group".into())
                            .child(self.group.clone()),
                    ),
                )
                .child(
                    div()
                        .w_64()
                        .debug_selector(|| "slider".into())
                        .child(self.slider.clone()),
                )
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Board>, VisualTestContext) {
        cx.update(ui::init);
        let window = cx.add_window(Board::new);
        let board = window.root(cx).expect("the board");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(layers::focus_root);
        cx.run_until_parked();
        (board, cx)
    }

    fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("no bounds for {selector}"))
    }

    /// A full key press: GPUI turns Enter or Space into a click on the key's release.
    fn press(key: &'static str, cx: &mut VisualTestContext) {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).expect("a key"),
        });
        cx.run_until_parked();
    }

    fn focused(handle: &FocusHandle, cx: &mut VisualTestContext) -> bool {
        cx.update(|window, _| handle.is_focused(window))
    }

    #[gpui::test]
    fn a_button_clicks_once_per_press_and_a_disabled_one_neither_clicks_nor_takes_the_focus(
        cx: &mut TestAppContext,
    ) {
        let (board, mut cx) = open(cx);
        let action = board.read_with(&cx, |board, _| board.action.clone());

        let button = bounds("action", &mut cx);
        cx.simulate_click(button.center(), Modifiers::none());
        assert_eq!(board.read_with(&cx, |board, _| board.clicks), 1, "a click");

        cx.update(|window, cx| window.focus(&action, cx));
        cx.run_until_parked();
        press("enter", &mut cx);
        assert_eq!(board.read_with(&cx, |board, _| board.clicks), 2, "Enter");
        press("space", &mut cx);
        assert_eq!(board.read_with(&cx, |board, _| board.clicks), 3, "Space");

        board.update(&mut cx, |board, cx| {
            board.action_disabled = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_click(button.center(), Modifiers::none());
        press("enter", &mut cx);
        assert_eq!(
            board.read_with(&cx, |board, _| board.clicks),
            3,
            "a disabled button does not click"
        );

        cx.update(layers::focus_root);
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        assert!(
            !focused(&action, &mut cx),
            "a disabled button is no tab stop"
        );
    }

    #[gpui::test]
    fn the_switch_asks_its_owner_on_a_click_or_space_and_not_while_disabled(
        cx: &mut TestAppContext,
    ) {
        let (board, mut cx) = open(cx);
        board.update(&mut cx, |board, _| board.accept = false);

        let switch = bounds("switch", &mut cx);
        cx.simulate_click(switch.center(), Modifiers::none());
        assert_eq!(
            board.read_with(&cx, |board, _| board.switch_requests.clone()),
            [true]
        );
        assert!(
            !board.read_with(&cx, |board, _| board.checked),
            "the owner decides"
        );

        // The button is the first tab stop, the switch the second.
        cx.update(layers::focus_root);
        cx.run_until_parked();
        cx.simulate_keystrokes("tab tab");
        press("space", &mut cx);
        assert_eq!(
            board.read_with(&cx, |board, _| board.switch_requests.clone()),
            [true, true]
        );

        board.update(&mut cx, |board, cx| {
            board.accept = true;
            cx.notify();
        });
        cx.simulate_click(switch.center(), Modifiers::none());
        assert!(board.read_with(&cx, |board, _| board.checked));
        cx.simulate_click(switch.center(), Modifiers::none());
        assert_eq!(
            board.read_with(&cx, |board, _| board.switch_requests.clone()),
            [true, true, true, false],
            "a checked switch asks to uncheck"
        );

        board.update(&mut cx, |board, cx| {
            board.switch_disabled = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_click(switch.center(), Modifiers::none());
        assert_eq!(
            board.read_with(&cx, |board, _| board.switch_requests.len()),
            4,
            "a disabled switch asks nothing"
        );
    }

    /// Port of "names radio groups and waits for controlled selection".
    #[gpui::test]
    fn a_click_on_a_segment_asks_once_and_the_group_shows_the_owner_value(cx: &mut TestAppContext) {
        let (board, mut cx) = open(cx);
        board.update(&mut cx, |board, _| board.accept = false);
        let group = board.read_with(&cx, |board, _| board.group.clone());
        let value =
            |cx: &mut VisualTestContext| group.read_with(cx, |group, _| group.value().cloned());

        let bounds = bounds("group", &mut cx);
        let y = bounds.center().y;
        let last = point(bounds.right() - px(8.), y);
        let first = point(bounds.left() + px(8.), y);

        cx.simulate_click(last, Modifiers::none());
        assert_eq!(
            board.read_with(&cx, |board, _| board.changes.clone()),
            [SharedString::from("video")]
        );
        assert_eq!(
            value(&mut cx).as_deref(),
            Some("all"),
            "still the owner's value"
        );

        cx.simulate_click(first, Modifiers::none());
        assert_eq!(
            board.read_with(&cx, |board, _| board.changes.len()),
            1,
            "the checked segment asks nothing"
        );

        group.update(&mut cx, |group, cx| {
            group.set_value(Some("video".into()), cx)
        });
        assert_eq!(value(&mut cx).as_deref(), Some("video"));
        group.update(&mut cx, |group, cx| {
            group.set_value(Some("image".into()), cx)
        });
        assert_eq!(value(&mut cx).as_deref(), Some("image"));
        assert_eq!(
            board.read_with(&cx, |board, _| board.changes.len()),
            1,
            "an outside change asks nothing"
        );
        assert_eq!(group.read_with(&cx, |group, _| group.selected()), Some(1));
    }

    #[gpui::test]
    fn space_on_a_focused_segment_asks_for_it(cx: &mut TestAppContext) {
        let (board, mut cx) = open(cx);
        board.update(&mut cx, |board, _| board.accept = false);
        let group = board.read_with(&cx, |board, _| board.group.clone());
        let second = group.read_with(&cx, |group, _| {
            group.focus_handle(1).cloned().expect("segment")
        });

        cx.update(|window, cx| window.focus(&second, cx));
        cx.run_until_parked();
        press("space", &mut cx);
        assert_eq!(
            board.read_with(&cx, |board, _| board.changes.clone()),
            [SharedString::from("image")]
        );
    }

    #[gpui::test]
    fn a_press_and_a_drag_on_the_track_ask_for_the_value_under_the_pointer(
        cx: &mut TestAppContext,
    ) {
        let (board, mut cx) = open(cx);
        let slider = board.read_with(&cx, |board, _| board.slider.clone());
        let track = bounds("slider", &mut cx);
        let y = track.center().y;

        cx.simulate_mouse_down(track.center(), MouseButton::Left, Modifiers::none());
        assert_eq!(
            board.read_with(&cx, |board, _| board.inputs.clone()),
            [50.0]
        );
        assert_eq!(slider.read_with(&cx, |slider, _| slider.value()), 50.0);

        // The drag goes on outside the slider and is clamped to the range.
        cx.simulate_event(MouseMoveEvent {
            position: point(track.right() + px(40.), y + px(30.)),
            modifiers: Modifiers::none(),
            pressed_button: Some(MouseButton::Left),
        });
        assert_eq!(
            board.read_with(&cx, |board, _| board.inputs.clone()),
            [50.0, 100.0]
        );
        cx.simulate_mouse_up(
            point(track.right() + px(40.), y),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_event(MouseMoveEvent {
            position: point(track.left(), y),
            modifiers: Modifiers::none(),
            pressed_button: Some(MouseButton::Left),
        });
        assert_eq!(
            board.read_with(&cx, |board, _| board.inputs.len()),
            2,
            "the drag ended with the release"
        );

        cx.simulate_mouse_down(point(track.left(), y), MouseButton::Left, Modifiers::none());
        assert_eq!(slider.read_with(&cx, |slider, _| slider.value()), 0.0);
    }

    /// A CSS outline is measured from the border box. An absolutely placed child is
    /// laid out from the padding box, so the ring of a control with a border is moved
    /// out by that border: without it the ring of the button lies 1 px closer than its
    /// outline in the webview (3 px instead of 4 px to the outer edge here). A
    /// bordered control (a button: `border`, outline 2 px at 2 px) and a borderless one
    /// (the slider's track: the base outline, 2 px at 3 px).
    #[gpui::test]
    fn the_focus_ring_lies_at_the_outline_s_distance_from_the_border_box(cx: &mut TestAppContext) {
        use media_tagger_client::controls::{
            button_visuals, slider_visuals, ButtonState, ButtonVariant,
        };

        fn grown(bounds: Bounds<Pixels>, by: f32) -> [Pixels; 4] {
            [
                bounds.left() - px(by),
                bounds.top() - px(by),
                bounds.right() + px(by),
                bounds.bottom() + px(by),
            ]
        }
        fn edges(bounds: Bounds<Pixels>) -> [Pixels; 4] {
            [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
        }

        let (board, mut cx) = open(cx);
        let tokens = media_tagger_client::theme::Theme::from(ThemeName::Dark).tokens();
        assert!(
            cx.debug_bounds(theme::FOCUS_RING_SELECTOR).is_none(),
            "no ring before a key moved the focus"
        );

        // Tab from the root: the button, with the focus shown.
        let action = board.read_with(&cx, |board, _| board.action.clone());
        cx.simulate_keystrokes("tab");
        assert!(focused(&action, &mut cx));
        let visuals = button_visuals(tokens, ButtonVariant::Secondary, ButtonState::default());
        assert_eq!(visuals.border_width, 1.0, "a bordered control");
        assert_eq!(
            (visuals.focus_ring.width, visuals.focus_ring.offset),
            (2.0, 2.0)
        );
        let button = bounds("action", &mut cx);
        let ring = bounds(theme::FOCUS_RING_SELECTOR, &mut cx);
        assert_eq!(edges(ring), grown(button, 4.0), "the button's ring");

        // The slider's track has no border.
        let slider = board.read_with(&cx, |board, _| board.slider.clone());
        let handle = slider.read_with(&cx, gpui::Focusable::focus_handle);
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("right");
        let visuals = slider_visuals(tokens);
        assert_eq!(
            (visuals.focus_ring.width, visuals.focus_ring.offset),
            (2.0, 3.0)
        );
        let track = bounds("slider", &mut cx);
        assert_eq!(track.size.height, px(visuals.track_height));
        let ring = bounds(theme::FOCUS_RING_SELECTOR, &mut cx);
        assert_eq!(edges(ring), grown(track, 5.0), "the slider's ring");
    }

    /// `:focus-visible` as WebKit keeps it (`ui::focus_visible`, ADR 0056): a key shows
    /// the ring of the focused control, a pointer move leaves it where it is, although
    /// GPUI's own keyboard mode ends with the move, and a press takes it away, also one
    /// that leaves the focus where it was. A focus that code moves after a press shows no
    /// ring, one it moves after a key does; a shortcut with Control is no keyboard
    /// interaction.
    #[gpui::test]
    fn the_focus_ring_stays_through_a_pointer_move_and_goes_with_a_press(cx: &mut TestAppContext) {
        fn ring(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
            cx.debug_bounds(theme::FOCUS_RING_SELECTOR)
        }

        let (board, mut cx) = open(cx);
        let action = board.read_with(&cx, |board, _| board.action.clone());
        let slider = board.read_with(&cx, |board, _| board.slider.clone());
        let slider_focus = slider.read_with(&cx, gpui::Focusable::focus_handle);
        let button = bounds("action", &mut cx);
        // Right of the button, on the window's root.
        let blank = point(button.right() + px(200.), button.center().y);
        assert_eq!(ring(&mut cx), None, "no ring before a key");

        // Tab to each control in turn; the pointer moves onto it and off it.
        for selector in ["action", "switch", "group", "slider"] {
            cx.simulate_keystrokes("tab");
            let control = bounds(selector, &mut cx);
            let shown = ring(&mut cx).unwrap_or_else(|| panic!("{selector}: a ring after Tab"));
            assert!(
                shown.intersects(&control),
                "{selector}: the ring is the control's"
            );
            cx.simulate_mouse_move(control.center(), None, Modifiers::none());
            cx.simulate_mouse_move(blank, None, Modifiers::none());
            cx.run_until_parked();
            assert!(
                !cx.update(|window, _| window.last_input_was_keyboard()),
                "{selector}: GPUI's keyboard mode ended with the move"
            );
            assert_eq!(ring(&mut cx), Some(shown), "{selector}: the ring stays");
        }
        assert!(focused(&slider_focus, &mut cx));

        // A press on the blank root: the ring goes with the focus.
        cx.simulate_mouse_down(blank, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(blank, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(ring(&mut cx), None, "a press takes the ring away");

        // A focus moved by code after the press shows none, nor does a shortcut.
        cx.update(|window, cx| window.focus(&action, cx));
        cx.run_until_parked();
        assert!(focused(&action, &mut cx));
        assert_eq!(ring(&mut cx), None, "a focus from code after a press");
        cx.simulate_keystrokes("ctrl-x");
        assert_eq!(ring(&mut cx), None, "Ctrl+X is no keyboard interaction");
        // Any key without a modifier shows the ring of the focused element.
        cx.simulate_keystrokes("escape");
        let shown = ring(&mut cx).expect("a ring after Escape");
        assert!(shown.intersects(&button));

        // A focus moved by code after a key keeps showing it.
        cx.update(|window, cx| window.focus(&slider_focus, cx));
        cx.run_until_parked();
        let shown = ring(&mut cx).expect("a ring after a focus from code");
        assert!(shown.intersects(&bounds("slider", &mut cx)));

        // A press on the focused control itself keeps the focus and takes the ring.
        let track = bounds("slider", &mut cx);
        cx.simulate_mouse_down(track.center(), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(track.center(), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(focused(&slider_focus, &mut cx));
        assert_eq!(ring(&mut cx), None, "a press on the focused control");
        // Another button of the pointer counts too.
        cx.simulate_keystrokes("tab");
        assert!(ring(&mut cx).is_some());
        cx.simulate_mouse_down(blank, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(blank, MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(ring(&mut cx), None, "a press with the right button");
    }

    #[gpui::test]
    fn a_disabled_slider_takes_no_input(cx: &mut TestAppContext) {
        let (board, mut cx) = open(cx);
        let slider = board.read_with(&cx, |board, _| board.slider.clone());
        slider.update(&mut cx, |slider, cx| slider.set_disabled(true, cx));
        cx.run_until_parked();
        let track = bounds("slider", &mut cx);

        cx.simulate_mouse_down(track.center(), MouseButton::Left, Modifiers::none());
        let handle = slider.read_with(&cx, gpui::Focusable::focus_handle);
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("end");
        assert!(board.read_with(&cx, |board, _| board.inputs.is_empty()));
        assert_eq!(slider.read_with(&cx, |slider, _| slider.value()), 20.0);
    }

    #[gpui::test]
    fn the_active_theme_is_a_global_that_themed_fields_follow(cx: &mut TestAppContext) {
        let (_, mut cx) = open(cx);
        use media_tagger_client::theme::{Palette, Theme};

        assert_eq!(
            cx.update(|_, cx| theme::active(cx)),
            Theme::new(Palette::Indigo, ThemeName::Dark),
            "the default palette, dark, by default"
        );
        let (themed, fixed) = cx.update(|window, cx| {
            (
                cx.new(|cx| TextInput::themed(window, cx)),
                cx.new(|cx| TextInput::new(ThemeName::Dark, window, cx)),
            )
        });
        assert_eq!(
            themed.read_with(&cx, |input, _| input.theme()),
            ThemeName::Dark.into()
        );

        cx.update(|_, cx| theme::set_active(ThemeName::Light, cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| theme::active(cx).mode), ThemeName::Light);
        assert_eq!(
            themed.read_with(&cx, |input, _| input.theme()),
            ThemeName::Light.into()
        );
        let primer = Theme::new(Palette::Primer, ThemeName::Light);
        cx.update(|_, cx| theme::set_active(primer, cx));
        cx.run_until_parked();
        assert_eq!(
            themed.read_with(&cx, |input, _| input.theme()),
            primer,
            "a themed field follows the palette too"
        );
        assert_eq!(
            fixed.read_with(&cx, |input, _| input.theme()),
            ThemeName::Dark.into(),
            "a field given a theme keeps it"
        );

        cx.update(|_, cx| ui::init(cx));
        assert_eq!(
            cx.update(|_, cx| theme::active(cx)),
            primer,
            "init keeps a theme that is set"
        );
    }
}

/// The highlight is measured while a frame is prepainted, where a notify does not redraw
/// the window: it must still be drawn without waiting for an unrelated event, when the
/// group first shows and after a key selects another segment.
mod segmented_highlight {
    use std::time::Duration;

    use gpui::{
        prelude::*, Bounds, Context, Entity, Pixels, Subscription, TestAppContext,
        VisualTestContext, Window,
    };
    use media_tagger_gpui::ui::{
        self, layers,
        segmented::{SegmentedControl, SegmentedEvent},
    };

    use super::options;

    struct Group {
        group: Entity<SegmentedControl>,
        _subscription: Subscription,
    }

    impl Group {
        /// Focuses the window's root while it is built, as a window does before its
        /// first frame, so no later focus change redraws it.
        fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
            let group =
                cx.new(|cx| SegmentedControl::new("Media type", options(), Some("all".into()), cx));
            let subscription = cx.subscribe(&group, |_, group, event, cx| {
                let SegmentedEvent::Change(value) = event.clone();
                group.update(cx, |group, cx| group.set_value(Some(value), cx));
            });
            layers::focus_root(window, cx);
            Self {
                group,
                _subscription: subscription,
            }
        }
    }

    impl Render for Group {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            layers::root(cx).size_full().child(self.group.clone())
        }
    }

    /// Delivers the next frame, as the platform does after drawing.
    fn next_frame(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    }

    fn highlight(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds("segmented-highlight")
    }

    #[gpui::test]
    fn the_highlight_is_drawn_on_the_next_frame_and_follows_a_key(cx: &mut TestAppContext) {
        cx.update(ui::init);
        let window = cx.add_window(Group::new);
        let view = window.root(cx).expect("the view");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        next_frame(&mut cx);
        let first = highlight(&mut cx).expect("the highlight is drawn");
        assert!(f32::from(first.size.width) > 0.0);

        let group = view.read_with(&cx, |view, _| view.group.clone());
        let handle = group.read_with(&cx, |group, _| {
            group.focus_handle(0).expect("a segment").clone()
        });
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("right");
        assert_eq!(
            group.read_with(&cx, |group, _| group.selected()),
            Some(1),
            "the owner took the segment"
        );
        next_frame(&mut cx);
        cx.executor().advance_clock(Duration::from_millis(200));
        next_frame(&mut cx);
        let second = highlight(&mut cx).expect("the highlight is drawn");
        assert!(
            second.left() > first.right() - gpui::px(1.),
            "the highlight moved to the second segment: {first:?} -> {second:?}"
        );
    }
}

/// The header of a wide dialog: icon, title, divider and badge, then the close button at
/// the right edge, which closes through its own handler.
mod modal_header {
    use std::{cell::Cell, rc::Rc};

    use gpui::{
        div, prelude::*, px, Context, Modifiers, TestAppContext, VisualTestContext, Window,
    };
    use media_tagger_client::{
        icons::IconName,
        theme::{Theme, ThemeName},
    };
    use media_tagger_gpui::ui::{self, badge::Badge, layers, modal, theme::app_root};

    struct Header {
        closed: Rc<Cell<usize>>,
    }

    impl Render for Header {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let theme = Theme::from(ThemeName::Dark);
            let closed = self.closed.clone();
            app_root(layers::root(cx), theme).size_full().child(
                div().w(px(480.)).p_2().child(modal::header(
                    theme,
                    Some(IconName::Pencil),
                    "Edit tag",
                    Some(
                        Badge::new("Media with this tag: 1")
                            .icon(IconName::Image)
                            .theme(theme)
                            .debug_selector("header-badge")
                            .into_any_element(),
                    ),
                    Some(
                        modal::close_button("header-close", theme, "Close")
                            .on_click(move |_, _, _| closed.set(closed.get() + 1)),
                    ),
                )),
            )
        }
    }

    #[gpui::test]
    fn the_header_has_its_badge_after_the_title_and_a_close_button_at_the_right(
        cx: &mut TestAppContext,
    ) {
        cx.update(ui::init);
        let closed = Rc::new(Cell::new(0));
        let window = cx.add_window({
            let closed = closed.clone();
            move |window, cx| {
                layers::focus_root(window, cx);
                Header { closed }
            }
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let badge = cx.debug_bounds("header-badge").expect("the badge");
        let close = cx
            .debug_bounds(modal::HEADER_CLOSE_SELECTOR)
            .expect("the close button");
        assert!(badge.size.width > px(100.), "the badge holds its label");
        assert!(
            close.left() > badge.right(),
            "the close button is after the badge: {badge:?} {close:?}"
        );
        assert!(
            f32::from(close.right()) > 480.0 - 16.0,
            "and at the right edge of the header: {close:?}"
        );
        assert_eq!(f32::from(close.size.width), modal::HEADER_CLOSE_SIZE);

        cx.simulate_click(close.center(), Modifiers::none());
        assert_eq!(closed.get(), 1, "the button asks its owner to close");
    }
}

/// A segment can lead with a dot: filled with a colour, an empty ring, or none.
mod segmented_dots {
    use gpui::{prelude::*, Context, TestAppContext, VisualTestContext, Window};
    use media_tagger_client::theme::Rgba;
    use media_tagger_gpui::ui::{
        self, layers,
        segmented::{SegmentedControl, SegmentedOption},
    };

    struct Dots;

    impl Render for Dots {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let group = cx.new(|cx| {
                SegmentedControl::new(
                    "Colour",
                    vec![
                        SegmentedOption::new("text", "Text colour").dot(Some(Rgba {
                            r: 0x33,
                            g: 0x66,
                            b: 0xcc,
                            a: 0xff,
                        })),
                        SegmentedOption::new("background", "Background").dot(None),
                        SegmentedOption::new("plain", "Plain"),
                    ],
                    Some("text".into()),
                    cx,
                )
            });
            layers::root(cx).size_full().child(group)
        }
    }

    #[gpui::test]
    fn a_dot_leads_its_segment_and_a_plain_segment_has_none(cx: &mut TestAppContext) {
        cx.update(ui::init);
        let window = cx.add_window(|window, cx| {
            layers::focus_root(window, cx);
            Dots
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let filled = cx.debug_bounds("segment-dot-0").expect("the filled dot");
        let empty = cx.debug_bounds("segment-dot-1").expect("the empty dot");
        assert!(
            cx.debug_bounds("segment-dot-2").is_none(),
            "no dot, no ring"
        );
        for dot in [filled, empty] {
            assert_eq!(f32::from(dot.size.width), 8.0);
            assert_eq!(f32::from(dot.size.height), 8.0);
        }
        assert!(
            empty.left() > filled.right(),
            "the segments follow one another: {filled:?} {empty:?}"
        );
    }
}

/// `UiAlert` lays its message out as a block that fills the alert, so a long message
/// wraps inside it. The alert's body is a column that keeps its children at their own
/// width (a Retry button under the message); the message must still wrap at the alert's
/// inner width in every place an alert is used: as the child of a plain box (the search
/// header's validation message), in a column with a gap (the kit, the dock and the
/// larger order view), and with a title and a button (the dock's failed tag read).
mod alert_layout {
    use gpui::{
        div, prelude::*, px, Bounds, Context, Pixels, TestAppContext, VisualTestContext, Window,
    };
    use media_tagger_client::{
        controls::{alert_visuals, AlertTone},
        theme::ThemeName,
    };
    use media_tagger_gpui::ui::{self, alert::Alert, button::Button, layers, theme::app_root};

    const WIDTH: f32 = 220.0;
    const MESSAGE: &str = "The selection expired before it could be used, so nothing was \
                           written; select the items again and repeat the last step.";

    struct Alerts;

    impl Render for Alerts {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let theme = ThemeName::Dark;
            let visuals = alert_visuals(
                media_tagger_client::theme::Theme::from(theme).tokens(),
                AlertTone::Error,
            );
            app_root(layers::root(cx), theme)
                .flex()
                .flex_col()
                .items_start()
                .gap_4()
                .child(
                    div().w(px(WIDTH)).child(
                        Alert::new("in-a-box", MESSAGE)
                            .tone(AlertTone::Error)
                            .theme(theme)
                            .debug_selector("in-a-box"),
                    ),
                )
                .child(
                    div()
                        .w(px(WIDTH))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            Alert::new("in-a-column", MESSAGE)
                                .tone(AlertTone::Error)
                                .theme(theme)
                                .debug_selector("in-a-column"),
                        )
                        .child(
                            Alert::new("with-a-button", MESSAGE)
                                .tone(AlertTone::Error)
                                .title("Title")
                                .theme(theme)
                                .debug_selector("with-a-button")
                                .child(Button::new("retry", "Retry").debug_selector("retry")),
                        ),
                )
                // The message alone, in a box as wide as the alert's content.
                .child(
                    div()
                        .debug_selector(|| "reference".into())
                        .w(px(WIDTH - 2. * visuals.padding_x - 2.))
                        .text_size(px(visuals.font_size))
                        .line_height(px(visuals.line_height))
                        .child(MESSAGE),
                )
        }
    }

    fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("no bounds for {selector}"))
    }

    #[gpui::test]
    fn a_long_message_wraps_at_the_inner_width_of_a_narrow_alert(cx: &mut TestAppContext) {
        cx.update(ui::init);
        let window = cx.add_window(|_, _| Alerts);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        let visuals = alert_visuals(
            media_tagger_client::theme::Theme::from(ThemeName::Dark).tokens(),
            AlertTone::Error,
        );
        let frame = 2. * visuals.padding_y + 2.;
        let message = f32::from(bounds("reference", &mut cx).size.height);
        assert!(
            message >= 3. * visuals.line_height,
            "the message needs several lines at this width: {message}"
        );

        for selector in ["in-a-box", "in-a-column"] {
            let alert = bounds(selector, &mut cx);
            assert_eq!(f32::from(alert.size.width), WIDTH, "{selector}");
            assert_eq!(f32::from(alert.size.height), message + frame, "{selector}");
        }

        let alert = bounds("with-a-button", &mut cx);
        let retry = bounds("retry", &mut cx);
        assert_eq!(f32::from(alert.size.width), WIDTH);
        // The title's line, the gap under it, the message, the gap, the button.
        assert_eq!(
            f32::from(alert.size.height),
            visuals.line_height
                + visuals.title_gap
                + message
                + 8.
                + f32::from(retry.size.height)
                + frame
        );
        // The button keeps its own width at the start of the body, inside the alert.
        assert_eq!(
            f32::from(retry.left() - alert.left()),
            visuals.padding_x + 1.
        );
        assert!(retry.size.width < px(WIDTH / 2.), "{retry:?}");
        assert!(retry.bottom() <= alert.bottom() - px(visuals.padding_y));
    }
}

/// The three ways a button's box is set: `size` alone (a square icon button: the tag
/// editor's remove control, the search header's heart and clear button, the tag list
/// launcher), `height` alone (a text button: the search header's submit) and both (the
/// dock's heart, `h-[50px]! w-10!`: `size` wide and `height` tall).
mod button_sizes {
    use gpui::{div, prelude::*, Context, Pixels, Size, TestAppContext, VisualTestContext, Window};
    use media_tagger_client::{controls::ICON_BUTTON_SIZE, icons::IconName, theme::ThemeName};
    use media_tagger_gpui::ui::{self, button::Button, layers, theme::app_root};

    struct Buttons;

    impl Render for Buttons {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            app_root(layers::root(cx), ThemeName::Dark).child(
                div()
                    .flex()
                    .items_start()
                    .gap_4()
                    .child(Button::icon("plain", IconName::Reset, "Plain").debug_selector("plain"))
                    .child(
                        Button::icon("square", IconName::Close, "Square")
                            .size(20.)
                            .debug_selector("square"),
                    )
                    .child(
                        Button::icon("both", IconName::Heart, "Both")
                            .size(40.)
                            .height(50.)
                            .debug_selector("both"),
                    )
                    .child(
                        Button::new("text", "Text")
                            .height(28.)
                            .debug_selector("text"),
                    ),
            )
        }
    }

    #[gpui::test]
    fn size_is_the_width_and_the_height_unless_a_height_is_given(cx: &mut TestAppContext) {
        cx.update(ui::init);
        let window = cx.add_window(|_, _| Buttons);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let mut size = |selector: &'static str| -> Size<Pixels> {
            cx.debug_bounds(selector)
                .unwrap_or_else(|| panic!("no bounds for {selector}"))
                .size
        };
        let of = |size: Size<Pixels>| (f32::from(size.width), f32::from(size.height));
        assert_eq!(of(size("plain")), (ICON_BUTTON_SIZE, ICON_BUTTON_SIZE));
        assert_eq!(of(size("square")), (20., 20.));
        assert_eq!(of(size("both")), (40., 50.));
        assert_eq!(f32::from(size("text").height), 28.);
    }
}

/// Precision Studio v3.1 primitives: typed `ButtonSize` & new variants (`DangerSubtle`,
/// `DangerSolid`, `GhostActive`, `GhostFavorite`), `Badge` with semantic dot, `EmptyState`,
/// `Switch` geometry & reduced-motion snap, `ProgressBar` tones & reduced-motion pause,
/// and `TextInput` heights & invalid state.
mod v3_primitives {
    use gpui::{
        div, prelude::*, px, Context, Entity, Modifiers, TestAppContext, VisualTestContext, Window,
    };
    use media_tagger_client::{
        controls::{BadgeTone, ButtonSize, ButtonVariant, ProgressTone, ProgressValue},
        icons::IconName,
        prefs::MotionPreference,
        text::FieldSize,
        theme::ThemeName,
    };
    use media_tagger_gpui::ui::{
        self,
        badge::Badge,
        button::Button,
        empty_state::{self, EmptyState},
        layers, motion,
        progress::ProgressBar,
        switch::Switch,
        text_input::TextInput,
        theme::app_root,
    };

    struct Showcase {
        checked: bool,
        sm_input: Entity<TextInput>,
        md_input: Entity<TextInput>,
    }

    impl Showcase {
        fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
            let sm_input = cx.new(|cx| {
                let mut input = TextInput::themed(window, cx);
                input.set_size(FieldSize::Sm, cx);
                input.set_invalid(true, cx);
                input
            });
            let md_input = cx.new(|cx| {
                let mut input = TextInput::themed(window, cx);
                input.set_size(FieldSize::Md, cx);
                input
            });
            Self {
                checked: false,
                sm_input,
                md_input,
            }
        }
    }

    impl Render for Showcase {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let entity = cx.entity().downgrade();
            app_root(layers::root(cx), ThemeName::Dark)
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .p_4()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("btn-xs", "Xs")
                                .button_size(ButtonSize::Xs)
                                .variant(ButtonVariant::DangerSubtle)
                                .debug_selector("btn-xs"),
                        )
                        .child(
                            Button::new("btn-sm", "Sm")
                                .button_size(ButtonSize::Sm)
                                .variant(ButtonVariant::GhostActive)
                                .debug_selector("btn-sm"),
                        )
                        .child(
                            Button::new("btn-md", "Md")
                                .button_size(ButtonSize::Md)
                                .variant(ButtonVariant::DangerSolid)
                                .debug_selector("btn-md"),
                        )
                        .child(
                            Button::new("btn-lg", "Lg")
                                .button_size(ButtonSize::Lg)
                                .variant(ButtonVariant::GhostFavorite)
                                .debug_selector("btn-lg"),
                        )
                        .child(
                            Button::icon("icon-sm", IconName::Settings, "Sm icon")
                                .button_size(ButtonSize::Sm)
                                .debug_selector("icon-sm"),
                        )
                        .child(
                            Button::icon("icon-md", IconName::Settings, "Md icon")
                                .button_size(ButtonSize::Md)
                                .debug_selector("icon-md"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Badge::new("ffmpeg")
                                .dot(BadgeTone::Success)
                                .debug_selector("badge-dot"),
                        )
                        .child(
                            Badge::new("12 total")
                                .icon(IconName::Tag)
                                .debug_selector("badge-icon"),
                        )
                        .child(
                            Switch::new("v3-switch", self.checked, "Toggle")
                                .debug_selector("v3-switch")
                                .on_change(move |next, _, cx| {
                                    entity
                                        .update(cx, |this, cx| {
                                            this.checked = next;
                                            cx.notify();
                                        })
                                        .ok();
                                }),
                        ),
                )
                .child(
                    div()
                        .w(px(240.))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            ProgressBar::new(
                                "prog-ok",
                                ProgressValue::Determinate {
                                    value: 50.0,
                                    max: 100.0,
                                },
                            )
                            .tone(ProgressTone::Success),
                        )
                        .child(
                            ProgressBar::new("prog-ind", ProgressValue::Indeterminate)
                                .tone(ProgressTone::Danger),
                        )
                        .child(
                            div()
                                .debug_selector(|| "input-sm".into())
                                .child(self.sm_input.clone()),
                        )
                        .child(
                            div()
                                .debug_selector(|| "input-md".into())
                                .child(self.md_input.clone()),
                        ),
                )
                .child(
                    EmptyState::new(
                        IconName::Folder,
                        "No folders attached",
                        "Add a folder in Settings to index your media.",
                    )
                    .action(
                        Button::new("empty-cta", "Add folder")
                            .variant(ButtonVariant::Primary)
                            .debug_selector("empty-cta"),
                    )
                    .debug_selector("empty-state"),
                )
        }
    }

    #[gpui::test]
    fn button_sizes_badge_switch_inputs_and_empty_state_render_at_v3_metrics(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            ui::init(cx);
            motion::set_active(MotionPreference::Reduce, cx);
        });
        let window = cx.add_window(Showcase::new);
        let root = window.root(cx).expect("showcase");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        let h = |selector: &'static str, cx: &mut VisualTestContext| {
            f32::from(
                cx.debug_bounds(selector)
                    .unwrap_or_else(|| panic!("missing {selector}"))
                    .size
                    .height,
            )
        };
        assert_eq!(h("btn-xs", &mut cx), 24.0);
        assert_eq!(h("btn-sm", &mut cx), 28.0);
        assert_eq!(h("btn-md", &mut cx), 32.0);
        assert_eq!(h("btn-lg", &mut cx), 36.0);

        let icon_sm = cx.debug_bounds("icon-sm").expect("icon-sm").size;
        assert_eq!(
            (f32::from(icon_sm.width), f32::from(icon_sm.height)),
            (28.0, 28.0)
        );
        let icon_md = cx.debug_bounds("icon-md").expect("icon-md").size;
        assert_eq!(
            (f32::from(icon_md.width), f32::from(icon_md.height)),
            (32.0, 32.0)
        );

        assert_eq!(h("badge-dot", &mut cx), 22.0);
        assert_eq!(h("badge-icon", &mut cx), 22.0);

        let sw = cx.debug_bounds("v3-switch").expect("switch");
        assert_eq!(
            (f32::from(sw.size.width), f32::from(sw.size.height)),
            (34.0, 18.0)
        );
        cx.simulate_click(sw.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(root.read_with(&cx, |s, _| s.checked));

        assert_eq!(h("input-sm", &mut cx), 30.0);
        assert_eq!(h("input-md", &mut cx), 32.0);
        assert!(root.read_with(&cx, |s, cx| s.sm_input.read(cx).is_invalid()));
        assert!(!root.read_with(&cx, |s, cx| s.md_input.read(cx).is_invalid()));

        let empty = cx.debug_bounds("empty-state").expect("empty state");
        assert!(f32::from(empty.size.width) <= empty_state::MAX_WIDTH + 0.01);
        assert!(cx.debug_bounds("empty-cta").is_some());
    }
}

mod qa_audit_regressions {
    use std::time::Duration;

    use gpui::{
        div, prelude::*, px, Context, Entity, Modifiers, MouseButton, TestAppContext,
        VisualTestContext, Window,
    };
    use media_tagger_client::{
        controls::{AlertTone, SliderRange},
        prefs::MotionPreference,
        theme::ThemeName,
    };
    use media_tagger_gpui::ui::{
        self,
        alert::Alert,
        button::Button,
        layers,
        modal::{Modal, ModalState},
        motion,
        segmented::{SegmentedControl, SegmentedOption},
        slider::{Slider, SliderEvent},
        theme::app_root,
    };

    struct FastClickSliderHost {
        slider: Entity<Slider>,
        values: Vec<f64>,
    }

    impl FastClickSliderHost {
        fn new(cx: &mut Context<Self>) -> Self {
            let slider = cx.new(|cx| Slider::new(SliderRange::new(0.0, 100.0), 20.0, "v", cx));
            cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
                let SliderEvent::Input(v) = *event;
                this.values.push(v);
                this.slider.update(cx, |s, cx| s.set_value(v, cx));
            })
            .detach();
            Self {
                slider,
                values: Vec::new(),
            }
        }
    }

    impl Render for FastClickSliderHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            app_root(layers::root(cx), ThemeName::Dark).child(
                div()
                    .debug_selector(|| "fast-slider-wrap".into())
                    .w(px(200.0))
                    .p(px(20.0))
                    .child(self.slider.clone()),
            )
        }
    }

    #[gpui::test]
    fn fast_click_on_slider_ends_drag_immediately_without_mouse_move(cx: &mut TestAppContext) {
        cx.update(ui::init);
        let window = cx.add_window(|_, cx| FastClickSliderHost::new(cx));
        let host = window.root(cx).expect("host");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        let wrap = cx.debug_bounds("fast-slider-wrap").expect("wrap");
        let at = gpui::point(wrap.origin.x + px(120.0), wrap.center().y);
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();

        assert!(
            !host.read_with(&cx, |h, cx| h.slider.read(cx).is_dragging()),
            "Slider::is_dragging() must clear immediately on fast-click MouseUp"
        );
        assert!(
            !host.read_with(&cx, |h, _| h.values.is_empty()),
            "fast click still commits the clicked slider value"
        );
    }

    /// An owner that does NOT `cx.observe(&modal)` must still have its closing modal
    /// unmount cleanly after the 110ms fade timer fires, without leaving a dead `.occlude()`.
    struct UnobservedModalHost {
        modal: Entity<ModalState>,
        under_clicks: usize,
    }

    impl UnobservedModalHost {
        fn new(cx: &mut Context<Self>) -> Self {
            Self {
                modal: cx.new(ModalState::new),
                under_clicks: 0,
            }
        }
    }

    impl Render for UnobservedModalHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            app_root(layers::root(cx), ThemeName::Dark)
                .child(
                    Button::new("under-btn", "Under")
                        .debug_selector("under-btn")
                        .on_click(cx.listener(|this, _, _, _| this.under_clicks += 1)),
                )
                .child(
                    Modal::new("unobserved-modal", &self.modal)
                        .label("Test")
                        .child(
                            div()
                                .debug_selector(|| "unobserved-modal-body".into())
                                .child("body"),
                        ),
                )
        }
    }

    #[gpui::test]
    fn unobserved_modal_unmounts_after_close_timer_and_never_leaves_dead_occlude(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            ui::init(cx);
            motion::set_active(MotionPreference::Full, cx);
        });
        let window = cx.add_window(|_, cx| UnobservedModalHost::new(cx));
        let host = window.root(cx).expect("host");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        cx.update(|window, cx| {
            host.update(cx, |h, cx| {
                h.modal.update(cx, |m, cx| m.set_open(true, window, cx));
            });
        });
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert!(cx.debug_bounds("unobserved-modal-body").is_some());

        // Close the modal and advance past the 110ms exit timer without calling cx.notify() on host.
        cx.update(|window, cx| {
            host.update(cx, |h, cx| {
                h.modal.update(cx, |m, cx| m.set_open(false, window, cx));
            });
        });
        cx.executor().advance_clock(Duration::from_millis(160));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();

        assert!(
            cx.debug_bounds("unobserved-modal-body").is_none(),
            "closing modal must unmount cleanly even when owner does not observe ModalState"
        );
        let under = cx.debug_bounds("under-btn").expect("under-btn");
        cx.simulate_click(under.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            host.read_with(&cx, |h, _| h.under_clicks),
            1,
            "clicks under the closed modal must not be swallowed by a stale .occlude()"
        );
    }

    struct SegmentedInterruptHost {
        control: Entity<SegmentedControl>,
    }

    impl SegmentedInterruptHost {
        fn new(cx: &mut Context<Self>) -> Self {
            let options = vec![
                SegmentedOption::new("a", "Alpha"),
                SegmentedOption::new("b", "Beta"),
                SegmentedOption::new("c", "Gamma"),
            ];
            let control =
                cx.new(|cx| SegmentedControl::new("group", options, Some("a".into()), cx));
            Self { control }
        }
    }

    impl Render for SegmentedInterruptHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            app_root(layers::root(cx), ThemeName::Dark)
                .child(div().p(px(16.0)).child(self.control.clone()))
        }
    }

    #[gpui::test]
    fn segmented_control_reverses_from_in_flight_position_when_interrupted(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            ui::init(cx);
            motion::set_active(MotionPreference::Full, cx);
        });
        let window = cx.add_window(|_, cx| SegmentedInterruptHost::new(cx));
        let host = window.root(cx).expect("host");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();

        let at_a = f32::from(
            cx.debug_bounds("segmented-highlight")
                .expect("highlight at A")
                .origin
                .x,
        );

        // Start sliding A -> C.
        host.update(&mut cx, |h, cx| {
            h.control
                .update(cx, |c, cx| c.set_value(Some("c".into()), cx));
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();

        // Advance 25ms (<110ms): highlight is partway between A and C.
        cx.executor().advance_clock(Duration::from_millis(25));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let mid_x = f32::from(
            cx.debug_bounds("segmented-highlight")
                .expect("highlight mid-flight")
                .origin
                .x,
        );
        assert!(
            mid_x > at_a,
            "highlight moved right from A: at_a={at_a}, mid_x={mid_x}"
        );

        // Interrupt back to A before reaching C.
        host.update(&mut cx, |h, cx| {
            h.control
                .update(cx, |c, cx| c.set_value(Some("a".into()), cx));
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let after_interrupt_x = f32::from(
            cx.debug_bounds("segmented-highlight")
                .expect("highlight after interrupt")
                .origin
                .x,
        );
        assert!(
            after_interrupt_x <= mid_x + 1.0,
            "interrupted A->C->A must reverse from mid-flight ({mid_x}), not jump forward to C ({after_interrupt_x})"
        );
    }

    struct AlertSlotHost {
        shown: bool,
    }

    impl Render for AlertSlotHost {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let slot = Alert::animated_slot(
                "slot-test",
                self.shown.then(|| {
                    Alert::new("slot-alert", "Something went wrong")
                        .tone(AlertTone::Error)
                        .debug_selector("slot-alert")
                }),
                window,
                cx,
            );
            app_root(layers::root(cx), ThemeName::Dark).child(
                div()
                    .debug_selector(|| "slot-wrapper".into())
                    .children(slot),
            )
        }
    }

    #[gpui::test]
    fn inline_alert_slot_fades_out_over_100ms_and_snaps_on_reduce_motion(cx: &mut TestAppContext) {
        cx.update(|cx| {
            ui::init(cx);
            motion::set_active(MotionPreference::Full, cx);
        });
        let window = cx.add_window(|_, _| AlertSlotHost { shown: true });
        let host = window.root(cx).expect("host");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        assert!(cx.debug_bounds("slot-alert").is_some());
        let open_h = f32::from(cx.debug_bounds("slot-wrapper").expect("wrap").size.height);
        assert!(open_h > 20.0);

        // Dismiss: selector drops immediately, fading copy stays present during 100ms exit.
        host.update(&mut cx, |h, cx| {
            h.shown = false;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("slot-alert").is_none());
        let mid_h = f32::from(cx.debug_bounds("slot-wrapper").expect("wrap").size.height);
        assert!(mid_h > 20.0, "fading alert stays mounted during 100ms exit");

        // After 100ms exit finishes, slot collapses cleanly to 0px.
        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let closed_h = f32::from(cx.debug_bounds("slot-wrapper").expect("wrap").size.height);
        assert_eq!(
            closed_h, 0.0,
            "slot must collapse to 0px once exit fade completes"
        );

        // Under Reduce motion, dismissal collapses in 0ms immediately.
        cx.update(|_, cx| motion::set_active(MotionPreference::Reduce, cx));
        host.update(&mut cx, |h, cx| {
            h.shown = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("slot-alert").is_some());
        host.update(&mut cx, |h, cx| {
            h.shown = false;
            cx.notify();
        });
        cx.run_until_parked();
        let instant_h = f32::from(cx.debug_bounds("slot-wrapper").expect("wrap").size.height);
        assert_eq!(instant_h, 0.0, "reduce motion must collapse alert in 0ms");
    }
}
