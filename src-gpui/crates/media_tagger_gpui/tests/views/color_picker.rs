//! The colour picker in a window (plan "tags v2", stage 6): the parts and their tab
//! order, the keys of the field and the sliders, a press and a drag on the field, the
//! hex field (Enter applies, Escape puts back), a swatch, the default choice, the
//! accessible names, and how the parts are drawn through the headless renderer.

use std::sync::Arc;

use crate::support::{renderer_available, screenshot_target};
use gpui::{
    div, point, prelude::*, px, size, Context, Entity, Focusable, HeadlessAppContext, KeyUpEvent,
    Keystroke, Modifiers, MouseButton, MouseMoveEvent, TestAppContext, VisualTestContext, Window,
};
use media_tagger_client::{
    controls::color_picker::{pack, unpack, ColorPickerTexts, PRESETS},
    i18n::{I18n, Language},
    theme::ThemeName,
};
use media_tagger_gpui::{
    ui::{
        self,
        assets::Assets,
        color_picker::{ColorPicker, ColorPickerCommit, ColorPickerEvent},
        layers,
        text_input::actions as field_actions,
        theme::app_root,
    },
    window::init_application,
};

fn texts() -> ColorPickerTexts {
    ColorPickerTexts::new(&I18n::new(Language::En))
}

/// A picker with an owner that records what the picker tells it.
struct Owner {
    picker: Entity<ColorPicker>,
    events: Vec<ColorPickerEvent>,
    /// How many Escape keys the picker passed on.
    escapes: usize,
    /// How many times the picker said the owner may write the colour.
    commits: usize,
    _subscription: gpui::Subscription,
    _commit_subscription: gpui::Subscription,
}

impl Owner {
    fn new(value: Option<u32>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| ColorPicker::new(texts(), value, window, cx));
        let subscription = cx.subscribe(&picker, |owner: &mut Self, _, event, _| {
            owner.events.push(*event);
        });
        let commit_subscription =
            cx.subscribe(&picker, |owner: &mut Self, _, _: &ColorPickerCommit, _| {
                owner.commits += 1;
            });
        Self {
            picker,
            events: Vec::new(),
            escapes: 0,
            commits: 0,
            _subscription: subscription,
            _commit_subscription: commit_subscription,
        }
    }
}

impl Render for Owner {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        layers::root(cx)
            .size_full()
            .p_4()
            .on_action(cx.listener(|owner, _: &field_actions::Cancel, _, _| owner.escapes += 1))
            .child(div().w(px(300.)).child(self.picker.clone()))
    }
}

struct Fixture {
    owner: Entity<Owner>,
    picker: Entity<ColorPicker>,
    cx: VisualTestContext,
}

impl Fixture {
    fn open(value: Option<u32>, cx: &mut TestAppContext) -> Self {
        cx.update(ui::init);
        let window = cx.add_window(|window, cx| Owner::new(value, window, cx));
        let owner = window.root(cx).expect("the owner");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        // As a window does when it opens.
        cx.update(layers::focus_root);
        cx.run_until_parked();
        let picker = owner.read_with(&cx, |owner, _| owner.picker.clone());
        Self { owner, picker, cx }
    }

    fn value(&self) -> Option<u32> {
        self.picker.read_with(&self.cx, |picker, _| picker.value())
    }

    fn events(&self) -> Vec<ColorPickerEvent> {
        self.owner
            .read_with(&self.cx, |owner, _| owner.events.clone())
    }

    fn commits(&self) -> usize {
        self.owner.read_with(&self.cx, |owner, _| owner.commits)
    }

    fn state<T>(
        &self,
        read: impl FnOnce(&media_tagger_client::controls::color_picker::ColorPicker) -> T,
    ) -> T {
        self.picker
            .read_with(&self.cx, |picker, _| read(picker.state()))
    }

    fn focus(&mut self, handle: &gpui::FocusHandle) {
        self.cx.update(|window, cx| window.focus(handle, cx));
        self.cx.run_until_parked();
    }

    fn focused(&mut self, handle: &gpui::FocusHandle) -> bool {
        self.cx.update(|window, _| handle.is_focused(window))
    }

    fn bounds(&mut self, selector: &'static str) -> gpui::Bounds<gpui::Pixels> {
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    /// A full key press: GPUI turns Enter or Space on a clickable element into a click
    /// on the key's release.
    fn press(&mut self, key: &'static str) {
        self.cx.simulate_keystrokes(key);
        self.cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).expect("a key"),
        });
        self.cx.run_until_parked();
    }

    fn click(&mut self, selector: &'static str) {
        let at = self.bounds(selector).center();
        self.cx.simulate_click(at, Modifiers::none());
    }

    fn field_handle(&self) -> gpui::FocusHandle {
        self.picker
            .read_with(&self.cx, |picker, cx| picker.focus_handle(cx))
    }

    fn hex_handle(&self) -> gpui::FocusHandle {
        self.picker.read_with(&self.cx, |picker, cx| {
            picker.hex_input().read(cx).focus_handle(cx)
        })
    }

    fn hex_text(&self) -> String {
        self.picker.read_with(&self.cx, |picker, cx| {
            picker.hex_input().read(cx).text().to_owned()
        })
    }

    fn set_hex_text(&mut self, text: &str) {
        let input = self
            .picker
            .read_with(&self.cx, |picker, _| picker.hex_input().clone());
        input.update(&mut self.cx, |input, cx| input.set_text(text, cx));
        self.cx.run_until_parked();
    }
}

const COLOR: u32 = 0x3366_cc80;

#[gpui::test]
fn tab_walks_the_parts_in_order(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    let field = f.field_handle();
    let (hue, alpha) = f.picker.read_with(&f.cx, |picker, cx| {
        (
            picker.hue_slider().read(cx).focus_handle(cx),
            picker.alpha_slider().read(cx).focus_handle(cx),
        )
    });
    let hex = f.hex_handle();
    let first_swatch = f
        .picker
        .read_with(&f.cx, |picker, _| picker.swatch_focus_handle(0).cloned())
        .expect("a swatch");

    for (stop, handle) in [
        ("the field", &field),
        ("the hue slider", &hue),
        ("the opacity slider", &alpha),
        ("the hex field", &hex),
        ("the swatches", &first_swatch),
    ] {
        f.cx.simulate_keystrokes("tab");
        assert!(f.focused(handle), "{stop}");
    }

    // Reverse order too.
    f.cx.simulate_keystrokes("shift-tab");
    assert!(f.focused(&hex), "back to the hex field");
    f.cx.simulate_keystrokes("tab tab");
    // The default button: Enter chooses it.
    assert_eq!(f.value(), Some(COLOR));
    f.press("enter");
    assert_eq!(f.value(), None, "the sixth stop is the default button");
    assert_eq!(f.events(), [ColorPickerEvent::Change(None)]);
}

#[gpui::test]
fn the_swatches_are_one_tab_stop_and_the_arrows_walk_them(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(0x3b82_f6ff), cx);
    // A chosen swatch is the stop.
    f.cx.simulate_keystrokes("tab tab tab tab tab");
    let handles: Vec<_> = (0..PRESETS.len())
        .map(|index| {
            f.picker.read_with(&f.cx, |picker, _| {
                picker
                    .swatch_focus_handle(index)
                    .cloned()
                    .expect("a swatch")
            })
        })
        .collect();
    assert!(f.focused(&handles[7]), "the chosen swatch is the stop");

    f.cx.simulate_keystrokes("right");
    assert!(f.focused(&handles[8]));
    f.cx.simulate_keystrokes("down");
    assert!(f.focused(&handles[9]));
    f.cx.simulate_keystrokes("left up");
    assert!(f.focused(&handles[7]));
    assert_eq!(f.value(), Some(0x3b82_f6ff), "arrows only move the focus");
    assert!(f.events().is_empty());

    f.press("enter");
    assert_eq!(
        f.value(),
        Some(0x3b82_f6ff),
        "the chosen one again changes nothing"
    );
    f.cx.simulate_keystrokes("right");
    f.press("enter");
    assert_eq!(f.value(), Some(0x6366_f1ff));
    f.cx.simulate_keystrokes("left");
    f.press("space");
    f.cx.simulate_keystrokes("right");
    f.press("space");
    assert_eq!(
        f.events(),
        [
            ColorPickerEvent::Change(Some(0x6366_f1ff)),
            ColorPickerEvent::Change(Some(0x3b82_f6ff)),
            ColorPickerEvent::Change(Some(0x6366_f1ff)),
        ]
    );

    // The arrows wrap.
    f.focus(&handles[15]);
    f.cx.simulate_keystrokes("right");
    assert!(f.focused(&handles[0]));
    f.cx.simulate_keystrokes("left");
    assert!(f.focused(&handles[15]));

    // Tab leaves the group in one step.
    f.cx.simulate_keystrokes("tab");
    assert!(!handles.iter().any(|handle| f.focused(handle)));
}

#[gpui::test]
fn the_field_answers_the_arrows_and_the_page_keys(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(0x00ff_00ff), cx);
    f.cx.simulate_keystrokes("tab");
    f.picker.update(&mut f.cx, |picker, cx| {
        picker.set_value(Some(0x00ff_00ff), cx)
    });
    // Saturation 100 %, brightness 100 %: the first keys that move are the way back.
    f.cx.simulate_keystrokes("left");
    assert_eq!(f.state(|state| state.saturation()), 0.99);
    f.cx.simulate_keystrokes("down");
    assert_eq!(f.state(|state| state.brightness()), 0.99);
    f.cx.simulate_keystrokes("pagedown");
    assert_eq!(f.state(|state| state.brightness()), 0.89);
    f.cx.simulate_keystrokes("pageup right up");
    assert_eq!(
        f.state(|state| (state.saturation(), state.brightness())),
        (1.0, 1.0)
    );
    f.cx.simulate_keystrokes("home");
    assert_eq!(f.state(|state| state.saturation()), 0.0);
    f.cx.simulate_keystrokes("end");
    assert_eq!(f.state(|state| state.saturation()), 1.0);
    assert_eq!(f.value(), Some(0x00ff_00ff));
    assert_eq!(
        f.events().len(),
        8,
        "every key that changed the colour told the owner"
    );

    // At the corner nothing changes and nothing is said.
    let said = f.events().len();
    f.cx.simulate_keystrokes("right up pageup end");
    assert_eq!(f.events().len(), said);
}

#[gpui::test]
fn a_key_on_the_field_leaves_the_default(cx: &mut TestAppContext) {
    let mut f = Fixture::open(None, cx);
    assert_eq!(f.hex_text(), "");
    f.cx.simulate_keystrokes("tab left");
    assert!(f.value().is_some());
    assert_eq!(f.events().len(), 1);
    assert_eq!(f.hex_text(), f.state(|state| state.hex_text()));
}

#[gpui::test]
fn a_press_and_a_drag_on_the_field_set_saturation_and_brightness(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(0x00ff_00ff), cx);
    let field = f.bounds("color-field");
    let at = |x: f32, y: f32| {
        point(
            field.left() + field.size.width * x,
            field.top() + field.size.height * y,
        )
    };
    let near = |value: f64, want: f64| (value - want).abs() < 0.02;

    f.cx.simulate_mouse_down(at(0.25, 0.75), MouseButton::Left, Modifiers::none());
    assert!(near(f.state(|state| state.saturation()), 0.25));
    assert!(near(f.state(|state| state.brightness()), 0.25));
    let handle = f.field_handle();
    assert!(f.focused(&handle), "a press focuses the field");

    // The drag goes on outside the field and is clamped.
    f.cx.simulate_event(MouseMoveEvent {
        position: point(field.right() + px(60.), field.top() - px(30.)),
        modifiers: Modifiers::none(),
        pressed_button: Some(MouseButton::Left),
    });
    assert_eq!(
        f.state(|state| (state.saturation(), state.brightness())),
        (1.0, 1.0)
    );
    f.cx.simulate_mouse_up(at(0.5, 0.5), MouseButton::Left, Modifiers::none());
    f.cx.simulate_event(MouseMoveEvent {
        position: at(0.1, 0.1),
        modifiers: Modifiers::none(),
        pressed_button: Some(MouseButton::Left),
    });
    assert_eq!(
        f.state(|state| (state.saturation(), state.brightness())),
        (1.0, 1.0),
        "the drag ended with the release"
    );
    assert_eq!(f.hex_text(), "#00ff00ff");
}

#[gpui::test]
fn the_sliders_set_hue_and_opacity(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(0xff00_00ff), cx);
    f.cx.simulate_keystrokes("tab tab");
    f.cx.simulate_keystrokes("pagedown");
    assert_eq!(f.state(|state| state.hue()), 0.0, "red is at the start");
    f.cx.simulate_keystrokes("pageup");
    assert_eq!(f.state(|state| state.hue()), 36.0);
    f.cx.simulate_keystrokes("end");
    assert_eq!(f.state(|state| state.hue()), 360.0);
    assert_eq!(f.value(), Some(0xff00_00ff), "360 degrees is red again");

    f.cx.simulate_keystrokes("tab");
    f.cx.simulate_keystrokes("pagedown");
    assert_eq!(
        f.state(|state| state.alpha()),
        230,
        "a tenth of 255, half up"
    );
    f.cx.simulate_keystrokes("home");
    assert_eq!(f.state(|state| state.alpha()), 0);
    assert_eq!(f.value(), Some(0xff00_0000));
    assert_eq!(f.hex_text(), "#ff000000");

    // A press on the hue track.
    let track = f.bounds("color-hue");
    f.cx.simulate_mouse_down(
        point(track.left() + track.size.width * 0.5, track.center().y),
        MouseButton::Left,
        Modifiers::none(),
    );
    let hue = f.state(|state| state.hue());
    assert!((hue - 180.0).abs() <= 8.0, "{hue}");
}

#[gpui::test]
fn the_sliders_follow_the_state(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(0x3366_cc80), cx);
    f.cx.simulate_keystrokes("tab");
    f.cx.simulate_keystrokes("pageup");
    let (hue, alpha, state_hue) = f.picker.read_with(&f.cx, |picker, cx| {
        (
            picker.hue_slider().read(cx).value(),
            picker.alpha_slider().read(cx).value(),
            picker.state().hue(),
        )
    });
    assert_eq!(hue, state_hue.round());
    assert_eq!(alpha, 128.0);
}

#[gpui::test]
fn enter_applies_the_hex_text_and_normalises_it(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    let hex = f.hex_handle();
    f.focus(&hex);
    assert_eq!(f.hex_text(), "#3366cc80");

    f.set_hex_text("#FF8000");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.value(), Some(0xff80_00ff));
    assert_eq!(f.hex_text(), "#ff8000ff", "written the way the colour is");
    assert_eq!(f.events(), [ColorPickerEvent::Change(Some(0xff80_00ff))]);
    assert!(!f.picker.read_with(&f.cx, |picker, _| picker.hex_invalid()));

    // Applying the same colour tells nobody.
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.events().len(), 1);

    // Eight digits keep their alpha; the sliders follow.
    f.set_hex_text("00ff0040");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.value(), Some(0x00ff_0040));
    assert_eq!(f.state(|state| (state.hue(), state.alpha())), (120.0, 0x40));
}

#[gpui::test]
fn a_hex_text_that_is_no_colour_is_marked_and_changes_nothing(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    let hex = f.hex_handle();
    f.focus(&hex);
    f.set_hex_text("#12");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.value(), Some(COLOR));
    assert!(f.picker.read_with(&f.cx, |picker, _| picker.hex_invalid()));
    assert_eq!(f.hex_text(), "#12", "the text stays for the user to fix");
    assert!(f.events().is_empty());

    // Typing is a new attempt.
    f.cx.simulate_input("3");
    assert!(!f.picker.read_with(&f.cx, |picker, _| picker.hex_invalid()));

    // Escape puts back the colour's own text.
    f.set_hex_text("zzzzzz");
    f.cx.simulate_keystrokes("enter");
    assert!(f.picker.read_with(&f.cx, |picker, _| picker.hex_invalid()));
    f.cx.simulate_keystrokes("escape");
    assert_eq!(f.hex_text(), "#3366cc80");
    assert!(!f.picker.read_with(&f.cx, |picker, _| picker.hex_invalid()));
    assert_eq!(f.value(), Some(COLOR));
}

#[gpui::test]
fn escape_reverts_an_edit_of_the_hex_text(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    let hex = f.hex_handle();
    f.focus(&hex);
    f.set_hex_text("#abcdef");
    f.cx.simulate_keystrokes("escape");
    assert_eq!(f.hex_text(), "#3366cc80");
    assert!(f.focused(&hex), "Escape keeps the focus");
    assert!(f.events().is_empty());
}

#[gpui::test]
fn escape_with_nothing_to_revert_goes_on_to_the_layer_around(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    let hex = f.hex_handle();
    f.focus(&hex);
    f.cx.simulate_keystrokes("escape");
    assert_eq!(
        f.owner.read_with(&f.cx, |owner, _| owner.escapes),
        1,
        "the owner around the picker got the key"
    );

    // With an edit to put back the picker keeps the key.
    f.set_hex_text("#abcdef");
    f.cx.simulate_keystrokes("escape");
    assert_eq!(f.owner.read_with(&f.cx, |owner, _| owner.escapes), 1);
    assert_eq!(f.hex_text(), "#3366cc80");
    // Enter does not reach the owner either: it was the field's.
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.owner.read_with(&f.cx, |owner, _| owner.escapes), 1);
}

#[gpui::test]
fn an_empty_hex_text_is_the_default(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    let hex = f.hex_handle();
    f.focus(&hex);
    f.set_hex_text("");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.value(), None);
    assert_eq!(f.events(), [ColorPickerEvent::Change(None)]);
    assert_eq!(f.hex_text(), "");
}
#[gpui::test]
fn a_swatch_click_chooses_its_colour_and_keeps_the_opacity(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    f.click("color-swatch-3");
    let (rgb, _) = unpack(PRESETS[3]);
    assert_eq!(f.value(), Some(pack(rgb, 0x80)));
    assert_eq!(
        f.events(),
        [ColorPickerEvent::Change(Some(pack(rgb, 0x80)))]
    );
    assert_eq!(f.hex_text(), format!("#{:08x}", pack(rgb, 0x80)));
    assert_eq!(
        f.state(|state| state.preset()),
        None,
        "translucent is not the swatch"
    );

    // An opaque picker lands on the swatch itself.
    f.picker.update(&mut f.cx, |picker, cx| {
        picker.set_value(Some(0x0102_03ff), cx)
    });
    f.click("color-swatch-0");
    assert_eq!(f.value(), Some(PRESETS[0]));
    assert_eq!(f.state(|state| state.preset()), Some(0));
    // The click on a swatch focuses it.
    let first = f
        .picker
        .read_with(&f.cx, |picker, _| picker.swatch_focus_handle(0).cloned())
        .expect("a swatch");
    assert!(f.focused(&first));
}

#[gpui::test]
fn the_default_button_chooses_the_theme_and_the_next_edit_starts_from_the_colour(
    cx: &mut TestAppContext,
) {
    let mut f = Fixture::open(Some(COLOR), cx);
    f.click("color-default");
    assert_eq!(f.value(), None);
    assert_eq!(f.events(), [ColorPickerEvent::Change(None)]);
    assert_eq!(f.hex_text(), "");
    // The controls kept the colour they showed.
    assert_eq!(f.state(|state| state.color()), COLOR);

    // Choosing it again changes nothing.
    f.click("color-default");
    assert_eq!(f.events().len(), 1);

    f.cx.simulate_keystrokes("tab tab tab");
    f.cx.simulate_keystrokes("home");
    assert_eq!(f.value(), Some(pack(unpack(COLOR).0, 0)));
    assert_eq!(f.events().len(), 2);
}

/// The owner of a hidden "Default (theme)" button draws its own and calls
/// `choose_default`, which does what the built-in button does: `Change(None)` and a
/// commit, and nothing the second time.
#[gpui::test]
fn a_picker_without_its_default_button_chooses_the_default_for_its_owner(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    f.picker
        .update(&mut f.cx, |picker, cx| picker.set_show_default(false, cx));
    f.cx.run_until_parked();
    assert!(f.cx.debug_bounds("color-default").is_none());
    for selector in [
        "color-field",
        "color-hue",
        "color-alpha",
        "color-hex",
        "color-swatch-15",
    ] {
        f.bounds(selector);
    }

    let choose = |f: &mut Fixture| {
        let picker = f.picker.clone();
        f.cx.update(|window, cx| picker.update(cx, |picker, cx| picker.choose_default(window, cx)));
        f.cx.run_until_parked();
    };
    choose(&mut f);
    assert_eq!(f.value(), None);
    assert_eq!(f.events(), [ColorPickerEvent::Change(None)]);
    assert_eq!(f.commits(), 1);
    assert_eq!(f.hex_text(), "");
    assert!(f.picker.read_with(&f.cx, |picker, _| picker.is_default()));
    assert_eq!(f.state(|state| state.color()), COLOR);

    // Again: no change, but the owner may write.
    choose(&mut f);
    assert_eq!(f.events().len(), 1);
    assert_eq!(f.commits(), 2);

    // Showing the button again brings back its stop and its selector.
    f.picker
        .update(&mut f.cx, |picker, cx| picker.set_show_default(true, cx));
    f.cx.run_until_parked();
    f.bounds("color-default");
}

#[gpui::test]
fn tab_without_the_default_button_ends_on_the_swatches_and_wraps_to_the_field(
    cx: &mut TestAppContext,
) {
    let mut f = Fixture::open(Some(COLOR), cx);
    f.picker
        .update(&mut f.cx, |picker, cx| picker.set_show_default(false, cx));
    f.cx.run_until_parked();
    let field = f.field_handle();
    let first_swatch = f
        .picker
        .read_with(&f.cx, |picker, _| picker.swatch_focus_handle(0).cloned())
        .expect("a swatch");
    f.cx.simulate_keystrokes("tab tab tab tab tab");
    assert!(f.focused(&first_swatch), "the swatches are the last stop");
    f.cx.simulate_keystrokes("tab");
    assert!(f.focused(&field), "the next stop is the field again");
    f.cx.simulate_keystrokes("shift-tab");
    assert!(f.focused(&first_swatch), "and back to the swatches");
}

#[gpui::test]
fn a_value_of_the_owner_shows_and_says_nothing(cx: &mut TestAppContext) {
    let mut f = Fixture::open(None, cx);
    f.picker.update(&mut f.cx, |picker, cx| {
        picker.set_value(Some(0x1122_3344), cx)
    });
    f.cx.run_until_parked();
    assert_eq!(f.value(), Some(0x1122_3344));
    assert_eq!(f.hex_text(), "#11223344");
    let alpha = f
        .picker
        .read_with(&f.cx, |picker, cx| picker.alpha_slider().read(cx).value());
    assert_eq!(alpha, f64::from(0x44u8));
    assert!(f.events().is_empty());

    f.picker
        .update(&mut f.cx, |picker, cx| picker.set_value(None, cx));
    assert_eq!(f.value(), None);
    assert_eq!(f.hex_text(), "");
    assert!(f.events().is_empty());
}

#[gpui::test]
fn every_part_has_an_accessible_name(cx: &mut TestAppContext) {
    let f = Fixture::open(Some(COLOR), cx);
    let texts = texts();
    let (hue, alpha, hex) = f.picker.read_with(&f.cx, |picker, cx| {
        (
            picker.hue_slider().read(cx).label().to_string(),
            picker.alpha_slider().read(cx).label().to_string(),
            picker.hex_input().read(cx).label().map(ToString::to_string),
        )
    });
    assert_eq!(hue, "Hue");
    assert_eq!(alpha, "Opacity");
    assert_eq!(hex.as_deref(), Some("Hex color"));
    assert_eq!(texts.label, "Color picker");
    assert_eq!(texts.field, "Saturation and brightness");
    assert_eq!(texts.swatches, "Preset colors");
    assert_eq!(texts.default_choice, "Default (theme)");
    assert_eq!(texts.preview, "Preview");
    assert_eq!(texts.swatch.len(), PRESETS.len());
}

#[gpui::test]
fn every_swatch_and_the_other_parts_are_drawn(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    for selector in [
        "color-field",
        "color-field-point",
        "color-preview",
        "color-hue",
        "color-alpha",
        "color-hex",
        "color-default",
    ] {
        f.bounds(selector);
    }
    let first = f.bounds("color-swatch-0");
    let eighth = f.bounds("color-swatch-8");
    let last = f.bounds("color-swatch-15");
    // Two rows of eight in the column's width: the ninth swatch starts the second row.
    assert!(eighth.top() > first.top());
    assert!(last.top() > first.top());
    assert_eq!(first.left(), eighth.left());
    // The point of the field sits where the colour is.
    let field = f.bounds("color-field");
    let point_bounds = f.bounds("color-field-point");
    let (saturation, brightness) = f.state(|state| (state.saturation(), state.brightness()));
    let centre = point_bounds.center();
    let expected_x = field.left() + field.size.width * saturation as f32;
    let expected_y = field.top() + field.size.height * (1.0 - brightness as f32);
    assert!((f32::from(centre.x - expected_x)).abs() < 1.5);
    assert!((f32::from(centre.y - expected_y)).abs() < 1.5);
}

/// Holds a picker for the headless renderer.
struct Holder {
    picker: Entity<ColorPicker>,
}

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        app_root(div(), ThemeName::Dark)
            .size_full()
            .p(px(20.))
            .child(div().w(px(300.)).child(self.picker.clone()))
    }
}

/// The parts as pixels: the field is the pure hue with white at the left and black at
/// the bottom, the hue track runs through the pure hues, the opacity track ends in the
/// colour over a checkerboard at its start, and the preview is the colour over the
/// checkerboard. The window is 340 wide with 20 px around a 300 px column; the field is
/// 112 high, the tracks 10, and a gap of 12 lies between the parts.
#[test]
fn the_parts_are_drawn_with_their_gradients_and_the_checkerboard() {
    if !renderer_available() {
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(|cx| init_application(ThemeName::Dark, cx))
        .expect("initialise");
    // Red at half opacity.
    let window = cx
        .open_window(size(px(340.), px(460.)), |window, cx| {
            let picker = cx.new(|cx| ColorPicker::new(texts(), Some(0xff00_0080), window, cx));
            cx.new(|_| Holder { picker })
        })
        .expect("open the window");
    cx.run_until_parked();
    let scale = cx
        .update_window(window.into(), |_, window, _| window.scale_factor())
        .expect("the window is open");
    let image = cx
        .capture_screenshot(window.into())
        .expect("capture the window");
    if let Some(target) = screenshot_target("color-picker-headless.png") {
        image.save(&target).expect("write the screenshot");
        eprintln!("screenshot: {}", target.display());
    }
    let at = |x: f32, y: f32| {
        let pixel = image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
        [
            i32::from(pixel[0]),
            i32::from(pixel[1]),
            i32::from(pixel[2]),
        ]
    };
    let near = |pixel: [i32; 3], want: [i32; 3], what: &str| {
        for (got, want) in pixel.iter().zip(want) {
            assert!(
                (got - want).abs() <= 14,
                "{what}: {pixel:?}, expected {want:?}"
            );
        }
    };

    // The field: 20..320 across, 20..132 down.
    let top_right = at(308., 30.);
    assert!(
        top_right[0] > 215 && top_right[1] < 45 && top_right[2] < 45,
        "the field's pure hue at the top right: {top_right:?}"
    );
    let top_left = at(30., 30.);
    assert!(
        top_left.iter().all(|channel| *channel > 215),
        "white at the top left: {top_left:?}"
    );
    for (what, pixel) in [("left", at(30., 122.)), ("right", at(308., 122.))] {
        assert!(
            pixel.iter().all(|channel| *channel < 45),
            "black at the bottom {what}: {pixel:?}"
        );
    }
    let middle = at(20. + 150., 20. + 56.);
    assert!(
        middle[0] > middle[1] && middle[0] > middle[2],
        "red leans: {middle:?}"
    );

    // The hue track: 144..154; a third in is green, two thirds blue.
    near(
        at(20. + 100., 149.),
        [0, 255, 0],
        "the hue track at 120 degrees",
    );
    near(
        at(20. + 200., 149.),
        [0, 0, 255],
        "the hue track at 240 degrees",
    );
    near(
        at(20. + 50., 149.),
        [255, 255, 0],
        "the hue track at 60 degrees",
    );

    // The opacity track: 166..176. The thumb sits half way; look at the ends.
    let start = at(20. + 9., 171.);
    assert!(
        start.iter().all(|channel| (190..=255).contains(channel))
            && (start[1] - start[2]).abs() <= 6,
        "the checkerboard shows at the start: {start:?}"
    );
    let end = at(20. + 296., 171.);
    assert!(
        end[0] > 235 && end[1] < 40 && end[2] < 40,
        "opaque at the end: {end:?}"
    );

    // The preview: 20..48 across from y 188..218; red at half over the grey squares.
    let preview = at(20. + 14., 188. + 15.);
    assert!(preview[0] >= 225, "{preview:?}");
    assert!((85..=135).contains(&preview[1]), "{preview:?}");
    assert!((preview[1] - preview[2]).abs() <= 3, "{preview:?}");

    // The field's hollow point: with the colour half way across and half way up, the point
    // sits inside the field and its centre shows the field's own colour, not one darkened
    // by a shadow beneath the point (the field's pixel just outside the point is the same).
    let inner = cx
        .open_window(size(px(340.), px(460.)), |window, cx| {
            let picker = cx.new(|cx| ColorPicker::new(texts(), Some(0x8040_40ff), window, cx));
            cx.new(|_| Holder { picker })
        })
        .expect("open the second window");
    cx.run_until_parked();
    let image = cx
        .capture_screenshot(inner.into())
        .expect("capture the second window");
    let pixel_at = |x: f32, y: f32| {
        let pixel = image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
        [
            i32::from(pixel[0]),
            i32::from(pixel[1]),
            i32::from(pixel[2]),
        ]
    };
    // Saturation one half, brightness one half: 20 + 150 across, 20 + 56 down.
    let centre = pixel_at(20. + 150., 20. + 56.);
    near(centre, [128, 64, 64], "the centre of the field's point");
}

/// `ColorPickerCommit` says the owner may write: the end of a drag of the field, Enter in
/// the hex field, a swatch and the default button. A key on the field and a slider's input
/// are edits only, which the owner writes after its own delay.
#[gpui::test]
fn a_commit_follows_the_end_of_a_drag_enter_in_the_hex_field_a_swatch_and_the_default(
    cx: &mut TestAppContext,
) {
    let mut f = Fixture::open(Some(0x00ff_00ff), cx);
    let field = f.bounds("color-field");
    let at = |x: f32, y: f32| {
        point(
            field.left() + field.size.width * x,
            field.top() + field.size.height * y,
        )
    };

    // A drag is edits until the button is released.
    f.cx.simulate_mouse_down(at(0.25, 0.75), MouseButton::Left, Modifiers::none());
    f.cx.simulate_event(MouseMoveEvent {
        position: at(0.5, 0.5),
        modifiers: Modifiers::none(),
        pressed_button: Some(MouseButton::Left),
    });
    assert!(!f.events().is_empty());
    assert_eq!(f.commits(), 0, "not while the pointer is down");
    f.cx.simulate_mouse_up(at(0.5, 0.5), MouseButton::Left, Modifiers::none());
    assert_eq!(f.commits(), 1);

    // A key on the field is an edit only.
    let handle = f.field_handle();
    f.focus(&handle);
    f.cx.simulate_keystrokes("left");
    assert_eq!(f.commits(), 1);

    // Enter in the hex field commits, also when the colour did not change.
    let hex = f.hex_handle();
    f.focus(&hex);
    f.set_hex_text("#ff8000");
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.commits(), 2);
    f.cx.simulate_keystrokes("enter");
    assert_eq!(f.commits(), 3);

    // A swatch and the default button.
    f.click("color-swatch-0");
    assert_eq!(f.commits(), 4);
    f.click("color-default");
    assert_eq!(f.commits(), 5);
    assert_eq!(f.value(), None);
}

#[gpui::test]
fn invalid_hex_sets_and_clears_text_input_invalid_state(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(0x3366_ccff), cx);
    let hex_input = f.picker.read_with(&f.cx, |p, _| p.hex_input().clone());
    assert!(!hex_input.read_with(&f.cx, |input, _| input.is_invalid()));

    let handle = f.hex_handle();
    f.focus(&handle);
    f.set_hex_text("not-a-color");
    f.cx.simulate_keystrokes("enter");
    assert!(f.picker.read_with(&f.cx, |p, _| p.hex_invalid()));
    assert!(hex_input.read_with(&f.cx, |input, _| input.is_invalid()));

    f.cx.simulate_input("a");
    assert!(!f.picker.read_with(&f.cx, |p, _| p.hex_invalid()));
    assert!(!hex_input.read_with(&f.cx, |input, _| input.is_invalid()));
}

#[gpui::test]
fn quick_swatches_renders_two_rows_of_eight_and_emits_change_and_commit(cx: &mut TestAppContext) {
    use media_tagger_client::controls::color_picker::{SWATCH_GAP, SWATCH_SIZE};
    use media_tagger_gpui::ui::color_picker::QuickSwatches;

    struct SwatchHost {
        swatches: Entity<QuickSwatches>,
        changes: Vec<Option<u32>>,
        commits: usize,
        _subscriptions: Vec<gpui::Subscription>,
    }

    impl Render for SwatchHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            layers::root(cx)
                .size_full()
                .p(px(16.))
                .child(self.swatches.clone())
        }
    }

    cx.update(ui::init);
    let window = cx.add_window(|_, cx| {
        let swatches = cx.new(|cx| QuickSwatches::new(texts(), None, cx));
        let subscriptions = vec![
            cx.subscribe(
                &swatches,
                |host: &mut SwatchHost, _, event: &ColorPickerEvent, _| {
                    let ColorPickerEvent::Change(value) = *event;
                    host.changes.push(value);
                },
            ),
            cx.subscribe(
                &swatches,
                |host: &mut SwatchHost, _, _: &ColorPickerCommit, _| {
                    host.commits += 1;
                },
            ),
        ];
        SwatchHost {
            swatches,
            changes: Vec::new(),
            commits: 0,
            _subscriptions: subscriptions,
        }
    });
    let host = window.root(cx).expect("host");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, cx| {
        window.activate_window();
        layers::focus_root(window, cx);
    });
    cx.run_until_parked();

    // All 16 presets in 2 rows of 8 at SWATCH_SIZE (22px) with SWATCH_GAP (5px).
    let first = cx.debug_bounds("color-swatch-0").expect("swatch 0");
    let second = cx.debug_bounds("color-swatch-1").expect("swatch 1");
    let ninth = cx.debug_bounds("color-swatch-8").expect("swatch 8");
    assert_eq!(f32::from(first.size.width), SWATCH_SIZE);
    assert_eq!(f32::from(first.size.height), SWATCH_SIZE);
    assert_eq!(f32::from(second.left() - first.right()), SWATCH_GAP);
    assert_eq!(first.top(), second.top());
    assert_eq!(ninth.left(), first.left());
    assert_eq!(f32::from(ninth.top() - first.bottom()), SWATCH_GAP);

    // Click preset 3: emits Change + Commit and updates value.
    let target = cx.debug_bounds("color-swatch-3").expect("swatch 3");
    cx.simulate_click(target.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        host.read_with(&cx, |h, cx| h.swatches.read(cx).value()),
        Some(PRESETS[3])
    );
    assert_eq!(
        host.read_with(&cx, |h, _| h.changes.clone()),
        vec![Some(PRESETS[3])]
    );
    assert_eq!(host.read_with(&cx, |h, _| h.commits), 1);

    // Arrow right moves focus to preset 4, Space selects it (GPUI fires keyboard click on KeyUp).
    cx.simulate_keystrokes("right");
    cx.simulate_keystrokes("space");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("space").expect("space"),
    });
    cx.run_until_parked();
    assert_eq!(
        host.read_with(&cx, |h, cx| h.swatches.read(cx).value()),
        Some(PRESETS[4])
    );
    assert_eq!(host.read_with(&cx, |h, _| h.commits), 2);

    // choose_default resets to None.
    host.update(&mut cx, |h, cx| {
        h.swatches.update(cx, |s, cx| s.choose_default(cx));
    });
    assert_eq!(
        host.read_with(&cx, |h, cx| h.swatches.read(cx).value()),
        None
    );
    assert_eq!(host.read_with(&cx, |h, _| h.commits), 3);

    // Setting a translucent colour and then resetting to None must not leak the stale
    // alpha into a subsequent Basic swatch click.
    host.update(&mut cx, |h, cx| {
        h.swatches.update(cx, |s, cx| {
            s.set_value(Some(0x1122_33cc), cx);
            s.set_value(None, cx);
        });
    });
    cx.run_until_parked();
    let first = cx.debug_bounds("color-swatch-0").expect("swatch 0");
    cx.simulate_click(first.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        host.read_with(&cx, |h, cx| h.swatches.read(cx).value()),
        Some(PRESETS[0]),
        "Basic swatch after reset to None must use full opacity PRESETS[0]"
    );
}

#[gpui::test]
fn fast_click_on_color_field_commits_immediately_without_mouse_move(cx: &mut TestAppContext) {
    let mut f = Fixture::open(Some(COLOR), cx);
    let field = f.bounds("color-field");
    let at = point(
        field.origin.x + field.size.width * 0.25,
        field.origin.y + field.size.height * 0.25,
    );
    // Simulate a fast single click where MouseDown and MouseUp arrive back-to-back
    // with no intermediate render frame and no subsequent MouseMove.
    f.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    f.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    f.cx.run_until_parked();
    assert!(
        !f.picker
            .read_with(&f.cx, |picker, cx| picker.is_dragging(cx)),
        "fast click must end drag immediately on MouseUp"
    );
    assert_eq!(
        f.owner.read_with(&f.cx, |owner, _| owner.commits),
        1,
        "fast click must emit ColorPickerCommit immediately without waiting for MouseMove"
    );
}
