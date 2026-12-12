//! The tooltip primitive on GPUI's test platform: it shows after the delay on the
//! virtual clock, beside the pointer and inside the window, and goes when the pointer
//! leaves, on a press (also the one that has not shown yet), on a key and with its
//! element; it shows the title its element has when it is drawn, whatever the title
//! was when the pointer came to rest; it takes neither the focus nor a press, and
//! changes no layout.

use crate::support::{bounds, hover};
use std::time::Duration;

use gpui::{
    div, point, prelude::*, px, Bounds, Context, Entity, FocusHandle, Modifiers, MouseButton,
    MouseExitEvent, Pixels, Point, TestAppContext, VisualTestContext, Window,
};
use media_tagger_client::{
    controls::{
        tooltip_visuals, TooltipContent, TooltipPlacement, TOOLTIP_COOLDOWN,
        TOOLTIP_ENTER_DURATION, TOOLTIP_EXIT_DURATION, TOOLTIP_FOCUS_DELAY, TOOLTIP_SHOW_DELAY,
        TOOLTIP_WARM_DELAY,
    },
    icons::IconName,
    prefs::MotionPreference,
    theme::ThemeName,
};
use media_tagger_gpui::ui::{
    self,
    button::Button,
    layers, motion, theme,
    tooltip::{
        debug_last_opacity, tooltip_selector, TooltipExt, TooltipOptions, TOOLTIP_CLOSING_SELECTOR,
        TOOLTIP_HINT_SELECTOR, TOOLTIP_SELECTOR, TOOLTIP_SHORTCUT_SELECTOR,
    },
};

const SETTINGS: &str = "Open settings";
const FIELD: &str = "Tags are separated by spaces; -tag excludes one";
const CLEAR: &str = "Clear";
const CORNER: &str = "In the corner";
const DISABLED: &str = "Cannot be pressed";
const FAVORITES_OFF: &str = "Favorites only";
const FAVORITES_ON: &str = "Favorites only: on";
const LIKE_OFF: &str = "Add to favorites";
const LIKE_ON: &str = "Remove from favorites";
const SETTINGS_RENAMED: &str = "Einstellungen öffnen";
const STATUS: &str = "Copy";
const STATUS_CHANGED: &str = "Copied to the clipboard";
const ROWS: [&str; 2] = ["first.png", "second.png"];
const LONG: &str = "/media/synthetic/holiday pictures/2019/a folder with a rather long name/and another one below it/IMG_20190704_184512_edited_final.jpeg";
const NEIGHBOR: &str = "Open tag list";
const TIER1_KBD_LABEL: &str = "Fullscreen";
const TIER1_KBD: &str = "F";
const TIER2_LABEL: &str = "Search by tags";
const TIER2_HINT: &str = "Prefix - to exclude; use tags:0 for untagged";
const TIER2_KBD: &str = "Ctrl K";
const TOP_EDGE: &str = "Top edge";
const LEFT_EDGE: &str = "Left edge";
const RIGHT_EDGE: &str = "Right edge";

/// A window with the elements the cases hover.
struct Board {
    focused: FocusHandle,
    presses: Vec<&'static str>,
    show_settings: bool,
    /// The title of the settings button: another one after a change of the language.
    settings_title: &'static str,
    favorites: bool,
    /// A toggle that asks first, as the lightbox's heart: `liked` follows the reply.
    liked: bool,
    like_pending: bool,
    /// The title of an element that is no button.
    status: &'static str,
    /// Simulated Tier 3 live slider drag state.
    slider_dragging: bool,
    tile_size: u32,
}

impl Board {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focused: cx.focus_handle().tab_stop(true),
            presses: Vec::new(),
            show_settings: true,
            settings_title: SETTINGS,
            favorites: false,
            liked: false,
            like_pending: false,
            status: STATUS,
            slider_dragging: false,
            tile_size: 180,
        }
    }

    /// The reply to the write a click on the asking toggle started.
    fn like_answered(&mut self, cx: &mut Context<Self>) {
        assert!(self.like_pending, "no write is under way");
        self.liked = !self.liked;
        self.like_pending = false;
        cx.notify();
    }

    fn button(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
        let this = cx.weak_entity();
        move |_, _, cx| {
            if let Some(this) = this.upgrade() {
                this.update(cx, |board, _| board.presses.push(id));
            }
        }
    }
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        layers::root(cx)
            .size_full()
            .relative()
            .when(self.show_settings, |root| {
                root.child(
                    div().absolute().left(px(40.0)).top(px(40.0)).child(
                        Button::icon("settings", IconName::Settings, "Settings")
                            .tooltip(self.settings_title)
                            .debug_selector("settings")
                            .on_click(self.button("settings", cx)),
                    ),
                )
            })
            // Where the tooltip of the button above is drawn.
            .child(
                div().absolute().left(px(60.0)).top(px(84.0)).child(
                    Button::new("under", "Under the tooltip")
                        .debug_selector("under")
                        .on_click(self.button("under", cx)),
                ),
            )
            .child(
                div()
                    .id("field")
                    .debug_selector(|| "field".to_owned())
                    .absolute()
                    .left(px(40.0))
                    .top(px(200.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .text_tooltip(FIELD, cx)
                    .child(
                        Button::icon("clear", IconName::Reset, "Clear filters")
                            .tooltip(CLEAR)
                            .owns_pointer(true)
                            .debug_selector("clear"),
                    )
                    .child(Button::new("submit", "Search").debug_selector("submit")),
            )
            .child(
                div().absolute().left(px(40.0)).top(px(300.0)).child(
                    Button::icon("disabled", IconName::Trash, "Delete")
                        .tooltip(DISABLED)
                        .disabled(true)
                        .debug_selector("disabled"),
                ),
            )
            .child(
                div().absolute().left(px(100.0)).top(px(300.0)).child(
                    Button::icon("inert", IconName::Trash, "Delete")
                        .tooltip("Never shown")
                        .inert(true)
                        .debug_selector("inert"),
                ),
            )
            // A toggle whose title follows its state, as the favourites heart.
            .child(
                div().absolute().left(px(300.0)).top(px(300.0)).child(
                    Button::icon("favorites", IconName::Heart, "Favorites only")
                        .tooltip(if self.favorites {
                            FAVORITES_ON
                        } else {
                            FAVORITES_OFF
                        })
                        .active(self.favorites)
                        .debug_selector("favorites")
                        .on_click(cx.listener(|board, _, _, cx| {
                            board.favorites = !board.favorites;
                            cx.notify();
                        })),
                ),
            )
            // A toggle whose title follows the reply to its write, and which takes no
            // press while the write is under way.
            .child(
                div().absolute().left(px(400.0)).top(px(300.0)).child(
                    Button::icon("like", IconName::Heart, "Favorite")
                        .tooltip(if self.liked { LIKE_ON } else { LIKE_OFF })
                        .active(self.liked)
                        .disabled(self.like_pending)
                        .debug_selector("like")
                        .on_click(cx.listener(|board, _, _, cx| {
                            board.like_pending = true;
                            cx.notify();
                        })),
                ),
            )
            .child(
                div()
                    .id("status")
                    .debug_selector(|| "status".to_owned())
                    .absolute()
                    .left(px(300.0))
                    .top(px(400.0))
                    .w(px(80.0))
                    .h(px(20.0))
                    .text_tooltip(self.status, cx),
            )
            // Rows of a list: the titled element has the same id in each.
            .children(ROWS.iter().enumerate().map(|(index, name)| {
                div()
                    .id(("row", index))
                    .absolute()
                    .left(px(300.0))
                    .top(px(440.0 + 30.0 * index as f32))
                    .child(
                        div()
                            .id("row-name")
                            .debug_selector(move || format!("row-name-{index}"))
                            .w(px(80.0))
                            .h(px(20.0))
                            .text_tooltip(*name, cx),
                    )
            }))
            .child(
                div()
                    .id("untitled")
                    .debug_selector(|| "untitled".to_owned())
                    .absolute()
                    .left(px(160.0))
                    .top(px(300.0))
                    .size(px(36.0))
                    .text_tooltip("", cx),
            )
            .child(
                div()
                    .id("path")
                    .debug_selector(|| "path".to_owned())
                    .absolute()
                    .left(px(40.0))
                    .top(px(400.0))
                    .w(px(120.0))
                    .truncate()
                    .text_tooltip(LONG, cx)
                    .child(LONG),
            )
            .child(
                div().absolute().right(px(4.0)).bottom(px(4.0)).child(
                    Button::icon("corner", IconName::Close, "Close")
                        .tooltip(CORNER)
                        .debug_selector("corner"),
                ),
            )
            .child(
                div()
                    .id("focused")
                    .track_focus(&self.focused)
                    .absolute()
                    .left(px(300.0))
                    .top(px(40.0))
                    .size(px(20.0)),
            )
            // Adjacent button for testing cold -> warm -> cooldown handoff.
            .child(
                div().absolute().left(px(100.0)).top(px(40.0)).child(
                    Button::icon("neighbor", IconName::Tag, "Tag list")
                        .tooltip(NEIGHBOR)
                        .debug_selector("neighbor"),
                ),
            )
            // Tier 1 + shortcut, Tier 2 + hint + shortcut, Tier 3 mono overflow & live drag.
            .child(
                div().absolute().left(px(500.0)).top(px(140.0)).child(
                    Button::icon("tier1-kbd", IconName::Fullscreen, TIER1_KBD_LABEL)
                        .tooltip_content(TooltipContent::with_shortcut(TIER1_KBD_LABEL, TIER1_KBD))
                        .debug_selector("tier1-kbd"),
                ),
            )
            .child(
                div().absolute().left(px(560.0)).top(px(140.0)).child(
                    Button::icon("tier2", IconName::Search, TIER2_LABEL)
                        .tooltip_content(TooltipContent::tier2_with_shortcut(
                            TIER2_LABEL,
                            TIER2_HINT,
                            TIER2_KBD,
                        ))
                        .debug_selector("tier2"),
                ),
            )
            .child(
                div()
                    .id("tier3-mono")
                    .debug_selector(|| "tier3-mono".to_owned())
                    .absolute()
                    .left(px(500.0))
                    .top(px(200.0))
                    .w(px(120.0))
                    .h(px(20.0))
                    .tooltip_content(TooltipContent::mono(LONG), TooltipPlacement::Bottom, cx),
            )
            .child(
                div()
                    .id("live-slider")
                    .debug_selector(|| "live-slider".to_owned())
                    .absolute()
                    .left(px(500.0))
                    .top(px(260.0))
                    .w(px(120.0))
                    .h(px(24.0))
                    .tooltip_with_options(
                        TooltipContent::live(format!("Tile size · {} px", self.tile_size), None),
                        TooltipOptions::new(TooltipPlacement::Bottom)
                            .live_drag(self.slider_dragging),
                        cx,
                    ),
            )
            // Edge buttons for auto-flip & viewport safety clamping tests.
            .child(
                div().absolute().left(px(360.0)).top(px(4.0)).child(
                    Button::icon("top-edge", IconName::Settings, TOP_EDGE)
                        .tooltip(TOP_EDGE)
                        .tooltip_placement(TooltipPlacement::Top)
                        .debug_selector("top-edge"),
                ),
            )
            .child(
                div().absolute().left(px(4.0)).top(px(240.0)).child(
                    Button::icon("left-edge", IconName::Settings, LEFT_EDGE)
                        .tooltip(LEFT_EDGE)
                        .tooltip_placement(TooltipPlacement::Left)
                        .debug_selector("left-edge"),
                ),
            )
            .child(
                div().absolute().right(px(4.0)).top(px(240.0)).child(
                    Button::icon("right-edge", IconName::Settings, RIGHT_EDGE)
                        .tooltip(RIGHT_EDGE)
                        .tooltip_placement(TooltipPlacement::Right)
                        .debug_selector("right-edge"),
                ),
            )
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Board>, VisualTestContext) {
    cx.update(ui::init);
    let window = cx.add_window(Board::new);
    let board = window.root(cx).expect("the board");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, cx| {
        window.activate_window();
        layers::focus_root(window, cx);
    });
    cx.run_until_parked();
    (board, cx)
}

fn wait(duration: Duration, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(duration);
    cx.run_until_parked();
}

/// Rests the pointer on `selector` for the delay of a tooltip.
fn rest_on(selector: &'static str, cx: &mut VisualTestContext) {
    let at = bounds(selector, cx).center();
    hover(at, cx);
    wait(TOOLTIP_SHOW_DELAY, cx);
}

/// The panel of the tooltip that shows `text`.
fn tooltip(text: &str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    let selector: &'static str = Box::leak(tooltip_selector(text).into_boxed_str());
    cx.debug_bounds(selector)
}

fn any_tooltip(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(TOOLTIP_SELECTOR).is_some()
}

fn presses(board: &Entity<Board>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    board.read_with(cx, |board, _| board.presses.clone())
}

#[gpui::test]
fn a_tooltip_shows_once_the_pointer_has_rested_for_the_delay(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    assert!(!any_tooltip(&mut cx), "nothing shows without a pointer");

    let button = bounds("settings", &mut cx);
    hover(button.center(), &mut cx);
    assert!(!any_tooltip(&mut cx));
    wait(TOOLTIP_SHOW_DELAY - Duration::from_millis(1), &mut cx);
    assert!(!any_tooltip(&mut cx), "one millisecond early");
    wait(Duration::from_millis(1), &mut cx);

    let panel = tooltip(SETTINGS, &mut cx).expect("the tooltip of the button");
    let visuals = tooltip_visuals(media_tagger_client::theme::Theme::default().tokens());
    // Settle the 90ms enter animation and check element-anchored placement below `button`.
    wait(TOOLTIP_ENTER_DURATION, &mut cx);
    let settled = tooltip(SETTINGS, &mut cx).expect("settled tooltip");
    assert_eq!(settled.origin.y, button.bottom() + px(visuals.anchor_gap));
    assert!(
        settled.origin.x >= px(visuals.viewport_margin),
        "clamped inside left viewport margin: {settled:?}"
    );
    // One line of small text inside the padding and the border.
    assert_eq!(
        panel.size.height,
        px(visuals.line_height + 2.0 * (visuals.padding_y + visuals.border_width))
    );
    assert!(panel.size.width < px(visuals.max_width));
    assert_eq!(
        bounds("settings", &mut cx),
        button,
        "a tooltip moves nothing"
    );
}

#[gpui::test]
fn a_pointer_that_moves_on_before_the_delay_sees_no_tooltip(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let at = bounds("settings", &mut cx).center();
    hover(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    hover(point(px(500.0), px(500.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY, &mut cx);
    assert!(!any_tooltip(&mut cx));
}

#[gpui::test]
fn a_tooltip_goes_when_the_pointer_leaves(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    rest_on("settings", &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());

    hover(point(px(500.0), px(500.0)), &mut cx);
    assert!(!any_tooltip(&mut cx));
    // And it does not come back by itself.
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx));
}

#[gpui::test]
fn a_press_takes_the_tooltip_away_and_still_presses(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    rest_on("settings", &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());

    let at = bounds("settings", &mut cx).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(!any_tooltip(&mut cx));
    assert_eq!(presses(&board, &mut cx), ["settings"]);
    // The pointer has not moved: the tooltip stays away.
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx));
}

/// GPUI keeps a tooltip that waits through a press and shows it afterwards.
#[gpui::test]
fn a_press_cancels_a_tooltip_that_is_waiting_to_show(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let at = bounds("settings", &mut cx).center();
    hover(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(presses(&board, &mut cx), ["settings"]);

    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx), "the press cancelled it");

    // The pointer leaves and comes back: the element shows its tooltip again.
    hover(point(px(500.0), px(500.0)), &mut cx);
    rest_on("settings", &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());
}

/// Nothing but the tooltip itself answers a press on an element without a click
/// handler: a truncated name, the search field.
#[gpui::test]
fn a_press_cancels_the_waiting_tooltip_of_an_element_that_takes_no_click(cx: &mut TestAppContext) {
    for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
        let (_board, mut cx) = open(cx);
        let at = bounds("path", &mut cx).center();
        hover(at, &mut cx);
        wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
        cx.simulate_mouse_down(at, button, Modifiers::none());
        cx.simulate_mouse_up(at, button, Modifiers::none());
        cx.run_until_parked();

        wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
        assert!(!any_tooltip(&mut cx), "{button:?} cancelled it");

        hover(point(px(500.0), px(500.0)), &mut cx);
        rest_on("path", &mut cx);
        assert!(tooltip(LONG, &mut cx).is_some(), "back after {button:?}");
    }
}

/// GPUI leaves a tooltip alone when the press lands inside the tooltip's own area,
/// which starts a pixel from where the pointer rested.
#[gpui::test]
fn a_press_with_the_pointer_over_the_tooltip_takes_it_away(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    // The field's padding: inside the field and on none of its buttons.
    let field = bounds("field", &mut cx);
    let rested = field.origin + point(px(2.0), px(2.0));
    hover(rested, &mut cx);
    wait(TOOLTIP_SHOW_DELAY, &mut cx);
    assert!(tooltip(FIELD, &mut cx).is_some());

    let at = rested + point(px(3.0), px(3.0));
    hover(at, &mut cx);
    assert!(tooltip(FIELD, &mut cx).is_some(), "a move keeps it");

    // Clicking either inside the trigger or directly over the tooltip panel takes it away.
    let area = bounds(TOOLTIP_SELECTOR, &mut cx);
    cx.simulate_mouse_down(area.center(), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(!any_tooltip(&mut cx));
    cx.simulate_mouse_up(area.center(), MouseButton::Left, Modifiers::none());
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx));

    hover(point(px(500.0), px(500.0)), &mut cx);
    hover(rested, &mut cx);
    wait(TOOLTIP_SHOW_DELAY, &mut cx);
    assert!(tooltip(FIELD, &mut cx).is_some());
}

/// A drag selection or a dragged tile that starts on an element with a tooltip.
#[gpui::test]
fn no_tooltip_shows_while_a_button_is_held(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let path = bounds("path", &mut cx);
    let at = path.center();
    let held = |at: Point<Pixels>, cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    };
    hover(at, &mut cx);
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();

    // Dragged along the element, and resting on it.
    held(at + point(px(6.0), px(0.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx), "resting with the button held");

    // Out of the element and back, still held: GPUI starts a new wait.
    held(point(px(500.0), px(500.0)), &mut cx);
    held(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(
        !any_tooltip(&mut cx),
        "back on the element with the button held"
    );

    // Released: nothing shows until the pointer has moved.
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx), "released without a move");

    // The delay ran out while the button was held, so GPUI holds a tooltip that draws
    // nothing and starts no other while the pointer stays on the element: moving and
    // resting inside it brings none.
    hover(at + point(px(3.0), px(0.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx), "moved inside the element");
    hover(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx), "moved inside the element again");

    // The pointer leaves and comes back: the tooltip shows.
    hover(point(px(500.0), px(500.0)), &mut cx);
    assert!(!any_tooltip(&mut cx));
    rest_on("path", &mut cx);
    assert!(tooltip(LONG, &mut cx).is_some());
}

/// The other side of the case above: the latch is the delay running out with a
/// button held, not the drag. A drag that came from elsewhere and ended in time leaves
/// the wait alone, and the tooltip shows once the pointer has moved freely.
#[gpui::test]
fn a_drag_that_ends_before_the_delay_leaves_the_tooltip_to_show(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let at = bounds("path", &mut cx).center();
    let outside = point(px(500.0), px(500.0));
    hover(outside, &mut cx);
    cx.simulate_mouse_down(outside, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    hover(at + point(px(1.0), px(0.0)), &mut cx);
    assert!(!any_tooltip(&mut cx));

    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    assert!(tooltip(LONG, &mut cx).is_some());
}

/// The favourites heart: its title says what the next click does.
#[gpui::test]
fn a_toggle_never_shows_the_text_from_before_its_click(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let at = bounds("favorites", &mut cx).center();
    hover(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 4, &mut cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(board.read_with(&cx, |board, _| board.favorites));
    // The hand moves a little after the click, before the old wait is over.
    wait(TOOLTIP_SHOW_DELAY / 4, &mut cx);
    hover(at + point(px(1.0), px(1.0)), &mut cx);
    for _ in 0..4 {
        wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
        assert!(
            tooltip(FAVORITES_OFF, &mut cx).is_none(),
            "the title from before the click"
        );
    }

    // The next hover shows the new one.
    hover(point(px(500.0), px(500.0)), &mut cx);
    rest_on("favorites", &mut cx);
    assert!(tooltip(FAVORITES_ON, &mut cx).is_some());
    assert!(tooltip(FAVORITES_OFF, &mut cx).is_none());

    // A click while the tooltip shows takes it away, and when the pointer has moved
    // and rested again the element shows the title it has now.
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(!board.read_with(&cx, |board, _| board.favorites));
    assert!(!any_tooltip(&mut cx));
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx), "the pointer has not moved");
    hover(at + point(px(1.0), px(1.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY, &mut cx);
    assert!(tooltip(FAVORITES_OFF, &mut cx).is_some());
    assert!(tooltip(FAVORITES_ON, &mut cx).is_none());
}

fn like_answered(board: &Entity<Board>, cx: &mut VisualTestContext) {
    board.update(cx, Board::like_answered);
    cx.run_until_parked();
}

/// The lightbox's heart: a click only starts the write, the button takes no press
/// while it is under way, and the title changes with the reply, some frames later.
#[gpui::test]
fn a_toggle_whose_title_follows_a_reply_never_shows_the_text_from_before(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let at = bounds("like", &mut cx).center();
    rest_on("like", &mut cx);
    assert!(tooltip(LIKE_OFF, &mut cx).is_some());

    // The click takes the tooltip away and starts the write.
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert!(board.read_with(&cx, |board, _| board.like_pending && !board.liked));
    assert!(!any_tooltip(&mut cx));
    // The hand moves while the write is under way: GPUI starts a wait in a frame in
    // which the heart still has its old title.
    wait(TOOLTIP_SHOW_DELAY / 4, &mut cx);
    hover(at + point(px(1.0), px(1.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 4, &mut cx);
    assert!(!any_tooltip(&mut cx));

    like_answered(&board, &mut cx);
    assert!(board.read_with(&cx, |board, _| board.liked));
    assert!(!any_tooltip(&mut cx), "the wait is not over");
    // The wait began with the move, a quarter of the delay before the reply.
    wait(
        TOOLTIP_SHOW_DELAY * 3 / 4 - Duration::from_millis(1),
        &mut cx,
    );
    assert!(!any_tooltip(&mut cx), "one millisecond early");
    wait(Duration::from_millis(1), &mut cx);
    for _ in 0..4 {
        assert!(
            tooltip(LIKE_OFF, &mut cx).is_none(),
            "the title from before the reply"
        );
        assert!(
            tooltip(LIKE_ON, &mut cx).is_some(),
            "the title of the heart"
        );
        wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    }
}

/// The reply is slower than the delay: the tooltip shows the title the heart still
/// has, and takes the new one with the reply.
#[gpui::test]
fn the_tooltip_of_a_toggle_takes_the_new_title_when_the_reply_comes_late(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let at = bounds("like", &mut cx).center();
    rest_on("like", &mut cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    hover(at + point(px(1.0), px(1.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY, &mut cx);
    assert!(board.read_with(&cx, |board, _| board.like_pending));
    let before = tooltip(LIKE_OFF, &mut cx).expect("the write is under way");

    like_answered(&board, &mut cx);
    assert!(tooltip(LIKE_OFF, &mut cx).is_none());
    let after = tooltip(LIKE_ON, &mut cx).expect("the title after the reply");
    assert_eq!(
        after.origin.y, before.origin.y,
        "stays anchored on the same side"
    );
    assert_ne!(after.size.width, before.size.width, "as wide as its text");
}

/// A click while a tooltip still waits, on a toggle that asks first: nothing shows,
/// whatever the title is when the old wait runs out, until the pointer has left and
/// come back.
#[gpui::test]
fn a_click_on_an_asking_toggle_cancels_its_waiting_tooltip(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let at = bounds("like", &mut cx).center();
    hover(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 4, &mut cx);
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    wait(TOOLTIP_SHOW_DELAY / 4, &mut cx);
    hover(at + point(px(1.0), px(1.0)), &mut cx);
    like_answered(&board, &mut cx);
    for _ in 0..4 {
        wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
        assert!(!any_tooltip(&mut cx));
    }

    hover(point(px(500.0), px(500.0)), &mut cx);
    rest_on("like", &mut cx);
    assert!(tooltip(LIKE_ON, &mut cx).is_some());
    assert!(tooltip(LIKE_OFF, &mut cx).is_none());
}

/// A title that changes with no press at all, as with the language or a value of the
/// library, while the pointer rests and the delay is not over.
#[gpui::test]
fn a_tooltip_that_waits_shows_the_title_its_element_has_when_it_appears(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    // A button.
    let at = bounds("settings", &mut cx).center();
    hover(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    board.update(&mut cx, |board, cx| {
        board.settings_title = SETTINGS_RENAMED;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!any_tooltip(&mut cx), "a new title starts no tooltip");
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_none(), "the old title");
    assert!(tooltip(SETTINGS_RENAMED, &mut cx).is_some());

    // Another element.
    hover(point(px(500.0), px(500.0)), &mut cx);
    let at = bounds("status", &mut cx).center();
    hover(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    // Several frames with other titles in between.
    for status in [STATUS_CHANGED, STATUS, STATUS_CHANGED] {
        board.update(&mut cx, |board, cx| {
            board.status = status;
            cx.notify();
        });
        cx.run_until_parked();
    }
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    assert!(tooltip(STATUS, &mut cx).is_none(), "the old title");
    assert!(tooltip(STATUS_CHANGED, &mut cx).is_some());
}

#[gpui::test]
fn a_tooltip_that_shows_follows_the_title_of_its_element(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let set = |status: &'static str, cx: &mut VisualTestContext| {
        board.update(cx, |board, cx| {
            board.status = status;
            cx.notify();
        });
        cx.run_until_parked();
    };
    rest_on("status", &mut cx);
    wait(TOOLTIP_ENTER_DURATION, &mut cx);
    let before = tooltip(STATUS, &mut cx).expect("the title");

    set(STATUS_CHANGED, &mut cx);
    assert!(tooltip(STATUS, &mut cx).is_none(), "the old title");
    let after = tooltip(STATUS_CHANGED, &mut cx).expect("the new title");
    assert_eq!(
        after.origin.y, before.origin.y,
        "stays anchored on the same side"
    );
    assert!(after.size.width > before.size.width, "as wide as its text");
    set(STATUS, &mut cx);
    assert_eq!(tooltip(STATUS, &mut cx), Some(before));
    assert!(tooltip(STATUS_CHANGED, &mut cx).is_none());

    // And a button's.
    hover(point(px(500.0), px(500.0)), &mut cx);
    rest_on("settings", &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());
    board.update(&mut cx, |board, cx| {
        board.settings_title = SETTINGS_RENAMED;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(tooltip(SETTINGS, &mut cx).is_none(), "the old title");
    assert!(tooltip(SETTINGS_RENAMED, &mut cx).is_some());
}

/// An element that loses its title has no tooltip: neither the one that shows nor
/// the one that waits, and none with the old text when the title is back.
#[gpui::test]
fn a_tooltip_goes_when_its_element_loses_the_title(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let set = |status: &'static str, cx: &mut VisualTestContext| {
        board.update(cx, |board, cx| {
            board.status = status;
            cx.notify();
        });
        cx.run_until_parked();
    };
    let at = bounds("status", &mut cx).center();
    rest_on("status", &mut cx);
    assert!(tooltip(STATUS, &mut cx).is_some());
    set("", &mut cx);
    assert!(!any_tooltip(&mut cx));
    set(STATUS_CHANGED, &mut cx);
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx), "the pointer has not moved");
    hover(at + point(px(1.0), px(0.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY, &mut cx);
    assert!(tooltip(STATUS_CHANGED, &mut cx).is_some());

    // While it waits.
    hover(point(px(500.0), px(500.0)), &mut cx);
    hover(at, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    set("", &mut cx);
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx));
    set(STATUS, &mut cx);
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx), "the pointer has not moved");
    hover(at + point(px(1.0), px(0.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY, &mut cx);
    assert!(tooltip(STATUS, &mut cx).is_some());
    assert!(tooltip(STATUS_CHANGED, &mut cx).is_none());
}

/// The title is kept for the element, not for its id: the rows of a list give the
/// titled element the same id, below the id of the row.
#[gpui::test]
fn elements_with_the_same_id_in_different_rows_show_their_own_titles(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    for (selector, own, other) in [
        ("row-name-0", ROWS[0], ROWS[1]),
        ("row-name-1", ROWS[1], ROWS[0]),
        ("row-name-0", ROWS[0], ROWS[1]),
    ] {
        hover(point(px(500.0), px(500.0)), &mut cx);
        rest_on(selector, &mut cx);
        assert!(tooltip(own, &mut cx).is_some(), "{selector}");
        assert!(tooltip(other, &mut cx).is_none(), "{selector}");
    }
}

/// A titled element changes no layout: the kept title takes no room among the
/// element's children.
#[gpui::test]
fn a_title_takes_no_room_in_its_element(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let field = bounds("field", &mut cx);
    let clear = bounds("clear", &mut cx);
    let submit = bounds("submit", &mut cx);
    // The field's 8px padding and no gap before its first child (`clear` is 28px tall,
    // vertically centred beside the 32px `submit` button).
    assert_eq!(clear.origin.x, field.origin.x + px(8.0));
    assert_eq!(submit.origin.y, field.origin.y + px(8.0));
    assert_eq!(clear.center().y, submit.center().y);
}

#[gpui::test]
fn a_press_on_the_tooltip_goes_to_what_lies_under_it(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    rest_on("settings", &mut cx);
    let panel = tooltip(SETTINGS, &mut cx).expect("the tooltip");
    let under = bounds("under", &mut cx);
    let at = under.intersect(&panel).center();
    assert!(
        panel.contains(&at) && under.contains(&at),
        "the tooltip covers a part of the button: {panel:?} {under:?}"
    );

    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(presses(&board, &mut cx), ["under"]);
    assert!(tooltip(SETTINGS, &mut cx).is_none());
}

#[gpui::test]
fn a_key_takes_the_tooltip_away(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    rest_on("settings", &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());

    cx.simulate_keystrokes("a");
    assert!(!any_tooltip(&mut cx));
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(
        !any_tooltip(&mut cx),
        "it stays away until the pointer moves"
    );

    // The pointer moves off and back: the element shows its tooltip again.
    hover(point(px(500.0), px(500.0)), &mut cx);
    rest_on("settings", &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());
}

/// A modifier pressed and released alone is no key press to GPUI on X11 or Wayland,
/// only a change of the modifiers: no frame is drawn for it and the tooltip's own
/// keystroke listener is all that hides the tooltip.
#[gpui::test]
fn a_modifier_tapped_alone_takes_the_tooltip_away(cx: &mut TestAppContext) {
    for modifier in [
        Modifiers::shift(),
        Modifiers::control(),
        Modifiers::alt(),
        Modifiers::command(),
    ] {
        let (_board, mut cx) = open(cx);
        rest_on("settings", &mut cx);
        assert!(tooltip(SETTINGS, &mut cx).is_some());

        cx.simulate_modifiers_change(modifier);
        cx.simulate_modifiers_change(Modifiers::none());
        cx.run_until_parked();
        assert!(!any_tooltip(&mut cx), "{modifier:?}");
        wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
        assert!(!any_tooltip(&mut cx), "{modifier:?} and no pointer move");

        // Unlike after a letter, a move and a rest inside the element do not bring it
        // back: GPUI still holds the tooltip that draws nothing.
        let inside = bounds("settings", &mut cx).center() + point(px(2.0), px(1.0));
        hover(inside, &mut cx);
        wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
        assert!(
            !any_tooltip(&mut cx),
            "{modifier:?}: it stays away until the pointer leaves the element"
        );

        hover(point(px(500.0), px(500.0)), &mut cx);
        rest_on("settings", &mut cx);
        assert!(tooltip(SETTINGS, &mut cx).is_some());
    }
}

#[gpui::test]
fn a_tooltip_goes_with_its_element(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    rest_on("settings", &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());

    board.update(&mut cx, |board, cx| {
        board.show_settings = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings").is_none());
    assert!(!any_tooltip(&mut cx));
}

#[gpui::test]
fn a_tooltip_never_takes_the_focus(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let focused = board.read_with(&cx, |board, _| board.focused.clone());
    cx.update(|window, cx| window.focus(&focused, cx));
    cx.run_until_parked();

    rest_on("settings", &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());
    assert!(cx.update(|window, _| focused.is_focused(window)));
}

#[gpui::test]
fn a_tooltip_stays_inside_the_window(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let viewport = Bounds::new(
        Point::default(),
        cx.update(|window, _| window.viewport_size()),
    );
    let button = bounds("corner", &mut cx);
    rest_on("corner", &mut cx);
    wait(TOOLTIP_ENTER_DURATION, &mut cx);

    let visuals = tooltip_visuals(media_tagger_client::theme::Theme::default().tokens());
    let panel = tooltip(CORNER, &mut cx).expect("the tooltip in the corner");
    assert!(
        panel.left() >= viewport.left() + px(visuals.viewport_margin)
            && panel.top() >= viewport.top() + px(visuals.viewport_margin)
            && panel.right() <= viewport.right() - px(visuals.viewport_margin)
            && panel.bottom() <= viewport.bottom() - px(visuals.viewport_margin),
        "{panel:?} violates 8px safety margin of {viewport:?}"
    );
    // Flipped above the bottom-corner trigger instead of overflowing below it.
    assert!(panel.bottom() <= button.top() - px(visuals.anchor_gap));
}

#[gpui::test]
fn long_text_wraps_at_the_widest_a_tooltip_gets(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    rest_on("path", &mut cx);

    let visuals = tooltip_visuals(media_tagger_client::theme::Theme::default().tokens());
    let panel = tooltip(LONG, &mut cx).expect("the whole path");
    assert_eq!(panel.size.width, px(visuals.max_width));
    let lines = (f32::from(panel.size.height) - 2.0 * (visuals.padding_y + visuals.border_width))
        / visuals.line_height;
    assert!(lines >= 2.0 && lines.fract() == 0.0, "{lines} lines");
}

#[gpui::test]
fn an_element_inside_another_shows_its_own_tooltip(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    // A child without a tooltip shows its parent's, as a title is inherited.
    rest_on("submit", &mut cx);
    assert!(tooltip(FIELD, &mut cx).is_some());

    // A child with one shows its own, also when the pointer came across the parent.
    hover(point(px(500.0), px(500.0)), &mut cx);
    let field = bounds("field", &mut cx);
    hover(field.origin + point(px(2.0), px(2.0)), &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    let clear = bounds("clear", &mut cx).center();
    hover(clear, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    assert!(
        tooltip(FIELD, &mut cx).is_none(),
        "the parent's tooltip does not show over the child"
    );
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    assert!(tooltip(CLEAR, &mut cx).is_some());
    assert!(tooltip(FIELD, &mut cx).is_none());

    // From the parent's shown tooltip to the child: the child's replaces it after the
    // warm handoff delay, and returning to the parent warms back to the parent's tooltip.
    hover(point(px(500.0), px(500.0)), &mut cx);
    wait(TOOLTIP_COOLDOWN, &mut cx);
    rest_on("submit", &mut cx);
    assert!(tooltip(FIELD, &mut cx).is_some());
    hover(clear, &mut cx);
    wait(TOOLTIP_WARM_DELAY, &mut cx);
    assert!(tooltip(CLEAR, &mut cx).is_some());
    assert!(tooltip(FIELD, &mut cx).is_none());
    let submit = bounds("submit", &mut cx).center();
    hover(submit, &mut cx);
    wait(TOOLTIP_WARM_DELAY, &mut cx);
    assert!(tooltip(CLEAR, &mut cx).is_none());
    assert!(tooltip(FIELD, &mut cx).is_some());
}

#[gpui::test]
fn a_disabled_button_shows_its_tooltip_and_an_inert_one_none(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    rest_on("disabled", &mut cx);
    assert!(tooltip(DISABLED, &mut cx).is_some());

    hover(point(px(500.0), px(500.0)), &mut cx);
    rest_on("inert", &mut cx);
    assert!(!any_tooltip(&mut cx));

    // An empty title is no tooltip.
    hover(point(px(500.0), px(500.0)), &mut cx);
    rest_on("untitled", &mut cx);
    assert!(!any_tooltip(&mut cx));
}

#[gpui::test]
fn a_tooltip_shows_in_both_themes(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let mut sizes = Vec::new();
    for name in ThemeName::ALL {
        cx.update(|_, cx| theme::set_active(name, cx));
        cx.run_until_parked();
        hover(point(px(500.0), px(500.0)), &mut cx);
        rest_on("settings", &mut cx);
        sizes.push(tooltip(SETTINGS, &mut cx).expect("the tooltip").size);
    }
    // The measures are the same; the colours are the theme's (client crate).
    assert_eq!(sizes[0], sizes[1]);
}

#[gpui::test]
fn warmup_cold_450ms_then_warm_100ms_then_cooldown_600ms_resets_to_cold(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);

    // 1. Cold hover on settings: 450ms.
    hover(bounds("settings", &mut cx).center(), &mut cx);
    wait(TOOLTIP_SHOW_DELAY - Duration::from_millis(1), &mut cx);
    assert!(!any_tooltip(&mut cx), "cold hover 1ms early");
    wait(Duration::from_millis(1), &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());

    // 2. Direct move onto neighbor: warm 100ms handoff.
    hover(bounds("neighbor", &mut cx).center(), &mut cx);
    wait(TOOLTIP_WARM_DELAY - Duration::from_millis(1), &mut cx);
    assert!(
        tooltip(NEIGHBOR, &mut cx).is_none(),
        "warm handoff 1ms early"
    );
    wait(Duration::from_millis(1), &mut cx);
    assert!(tooltip(NEIGHBOR, &mut cx).is_some());

    // 3. Leave and return within 600ms cooldown: still warm (100ms).
    hover(point(px(500.0), px(500.0)), &mut cx);
    wait(TOOLTIP_COOLDOWN - Duration::from_millis(50), &mut cx);
    hover(bounds("settings", &mut cx).center(), &mut cx);
    wait(TOOLTIP_WARM_DELAY, &mut cx);
    assert!(
        tooltip(SETTINGS, &mut cx).is_some(),
        "inside cooldown stays warm"
    );

    // 4. Leave and let full 600ms cooldown expire: next hover is cold (450ms).
    hover(point(px(500.0), px(500.0)), &mut cx);
    wait(TOOLTIP_COOLDOWN, &mut cx);
    hover(bounds("neighbor", &mut cx).center(), &mut cx);
    wait(TOOLTIP_WARM_DELAY, &mut cx);
    assert!(
        tooltip(NEIGHBOR, &mut cx).is_none(),
        "after cooldown 100ms is too early"
    );
    wait(TOOLTIP_SHOW_DELAY - TOOLTIP_WARM_DELAY, &mut cx);
    assert!(tooltip(NEIGHBOR, &mut cx).is_some());
}

#[gpui::test]
fn three_tier_tooltips_render_shortcut_hint_and_mono_overflow_widths(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let visuals = tooltip_visuals(media_tagger_client::theme::Theme::default().tokens());

    // Tier 1 + shortcut keycap.
    rest_on("tier1-kbd", &mut cx);
    wait(TOOLTIP_ENTER_DURATION, &mut cx);
    let t1 = tooltip(TIER1_KBD_LABEL, &mut cx).expect("tier 1 + shortcut");
    assert!(cx.debug_bounds(TOOLTIP_SHORTCUT_SELECTOR).is_some());
    assert!(cx.debug_bounds(TOOLTIP_HINT_SELECTOR).is_none());
    assert!(t1.size.width <= px(visuals.max_width));

    // Tier 2 + behavior hint + shortcut keycap.
    hover(bounds("tier2", &mut cx).center(), &mut cx);
    wait(TOOLTIP_WARM_DELAY, &mut cx);
    let t2 = tooltip(TIER2_LABEL, &mut cx).expect("tier 2 tooltip");
    assert!(cx.debug_bounds(TOOLTIP_SHORTCUT_SELECTOR).is_some());
    assert!(cx.debug_bounds(TOOLTIP_HINT_SELECTOR).is_some());
    assert!(t2.size.width <= px(visuals.max_width));
    assert!(
        t2.size.height > t1.size.height,
        "tier 2 with hint is taller than tier 1: {t2:?} vs {t1:?}"
    );

    // Tier 3 mono overflow expands up to 320px (`mono_max_width`).
    hover(bounds("tier3-mono", &mut cx).center(), &mut cx);
    wait(TOOLTIP_WARM_DELAY, &mut cx);
    let t3 = tooltip(LONG, &mut cx).expect("tier 3 mono tooltip");
    assert_eq!(t3.size.width, px(visuals.mono_max_width));
    assert!(cx.debug_bounds(TOOLTIP_HINT_SELECTOR).is_none());
}

#[gpui::test]
fn keyboard_focus_visible_shows_tooltip_after_200ms_and_dismisses_on_key_or_blur(
    cx: &mut TestAppContext,
) {
    let (_board, mut cx) = open(cx);
    assert!(!any_tooltip(&mut cx));

    // Tab moves keyboard focus onto the first tab stop ("settings" button).
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(!any_tooltip(&mut cx), "focus tooltip waits 200ms");

    wait(TOOLTIP_FOCUS_DELAY - Duration::from_millis(1), &mut cx);
    assert!(!any_tooltip(&mut cx), "1ms early");
    wait(Duration::from_millis(1), &mut cx);
    assert!(
        tooltip(SETTINGS, &mut cx).is_some(),
        "keyboard focus-visible reveals tooltip after 200ms"
    );

    // Pressing any key dismisses the focus tooltip immediately (0ms).
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!any_tooltip(&mut cx));

    // Tabbing again moves focus to another control and reveals its tooltip after 200ms
    // (or cycles through buttons); clicking clears focus-visible so mouse click never opens one.
    let settings_center = bounds("settings", &mut cx).center();
    cx.simulate_click(settings_center, Modifiers::none());
    cx.run_until_parked();
    wait(TOOLTIP_FOCUS_DELAY * 2, &mut cx);
    assert!(
        !any_tooltip(&mut cx),
        "mouse click focus must never trigger focus-visible tooltip"
    );
}

#[gpui::test]
fn auto_flip_and_viewport_clamping_work_on_all_four_edges(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let visuals = tooltip_visuals(media_tagger_client::theme::Theme::default().tokens());
    let viewport = Bounds::new(
        Point::default(),
        cx.update(|window, _| window.viewport_size()),
    );

    // Top edge prefers Top -> flips to Bottom.
    let top_btn = bounds("top-edge", &mut cx);
    rest_on("top-edge", &mut cx);
    wait(TOOLTIP_ENTER_DURATION, &mut cx);
    let p = tooltip(TOP_EDGE, &mut cx).expect("top-edge tooltip");
    assert!(p.top() >= top_btn.bottom() + px(visuals.anchor_gap));

    // Left edge prefers Left -> flips to Right.
    let left_btn = bounds("left-edge", &mut cx);
    hover(left_btn.center(), &mut cx);
    wait(TOOLTIP_WARM_DELAY + TOOLTIP_ENTER_DURATION, &mut cx);
    let p = tooltip(LEFT_EDGE, &mut cx).expect("left-edge tooltip");
    assert!(p.left() >= left_btn.right() + px(visuals.anchor_gap));

    // Right edge prefers Right -> flips to Left.
    let right_btn = bounds("right-edge", &mut cx);
    hover(right_btn.center(), &mut cx);
    wait(TOOLTIP_WARM_DELAY + TOOLTIP_ENTER_DURATION, &mut cx);
    let p = tooltip(RIGHT_EDGE, &mut cx).expect("right-edge tooltip");
    assert!(p.right() <= right_btn.left() - px(visuals.anchor_gap));
    assert!(p.right() <= viewport.right() - px(visuals.viewport_margin));
}

#[gpui::test]
fn reduced_motion_collapses_enter_and_exit_animations_to_0ms_while_preserving_warmup(
    cx: &mut TestAppContext,
) {
    let (_board, mut cx) = open(cx);

    // Full motion: normal leave enters 70ms closing fade (`TOOLTIP_CLOSING_SELECTOR`).
    cx.update(|_, cx| motion::set_active(MotionPreference::Full, cx));
    cx.run_until_parked();
    rest_on("settings", &mut cx);
    wait(TOOLTIP_ENTER_DURATION, &mut cx);
    let settled_opacity = cx.update(|window, cx| debug_last_opacity(window, cx));
    assert_eq!(settled_opacity, 1.0);

    hover(point(px(500.0), px(500.0)), &mut cx);
    assert!(!any_tooltip(&mut cx));
    assert!(
        cx.debug_bounds(TOOLTIP_CLOSING_SELECTOR).is_some(),
        "normal leave fades out over 70ms under full motion"
    );
    wait(TOOLTIP_EXIT_DURATION, &mut cx);
    assert!(cx.debug_bounds(TOOLTIP_CLOSING_SELECTOR).is_none());

    // Reduced motion: warmup delay stays 450ms, enter & exit collapse to 0ms.
    wait(TOOLTIP_COOLDOWN, &mut cx);
    cx.update(|_, cx| motion::set_active(MotionPreference::Reduce, cx));
    cx.run_until_parked();

    hover(bounds("settings", &mut cx).center(), &mut cx);
    wait(TOOLTIP_SHOW_DELAY - Duration::from_millis(1), &mut cx);
    assert!(!any_tooltip(&mut cx), "warmup delay still 450ms");
    wait(Duration::from_millis(1), &mut cx);
    assert!(tooltip(SETTINGS, &mut cx).is_some());
    let instant_opacity = cx.update(|window, cx| debug_last_opacity(window, cx));
    assert_eq!(instant_opacity, 1.0, "enter snaps immediately to opacity 1");

    hover(point(px(500.0), px(500.0)), &mut cx);
    assert!(!any_tooltip(&mut cx));
    assert!(
        cx.debug_bounds(TOOLTIP_CLOSING_SELECTOR).is_none(),
        "exit snaps immediately without 70ms closing layer"
    );
}

#[gpui::test]
fn live_drag_tier3_updates_in_place_while_pointer_button_is_held(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let slider = bounds("live-slider", &mut cx).center();

    // Start active drag with pointer button held: explicit live_drag opt-in shows immediately
    // and updates in place without being suppressed by TooltipPresses.
    hover(slider, &mut cx);
    cx.simulate_mouse_down(slider, MouseButton::Left, Modifiers::none());
    board.update(&mut cx, |board, cx| {
        board.slider_dragging = true;
        board.tile_size = 180;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(tooltip("Tile size · 180 px", &mut cx).is_some());

    // Drag to a new value while button remains held: TitleKeeper updates in place.
    cx.simulate_mouse_move(
        slider + point(px(12.0), px(0.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    board.update(&mut cx, |board, cx| {
        board.tile_size = 240;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(tooltip("Tile size · 180 px", &mut cx).is_none());
    assert!(tooltip("Tile size · 240 px", &mut cx).is_some());

    // Drag outside the slider bounds while button remains held: live_drag stays open
    // without triggering pointer_leave or a closing fade.
    cx.simulate_mouse_move(
        point(px(500.0), px(500.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(tooltip("Tile size · 240 px", &mut cx).is_some());
    assert!(cx.debug_bounds(TOOLTIP_CLOSING_SELECTOR).is_none());

    // Release drag: live_drag turns off and tooltip dismisses cleanly.
    cx.simulate_mouse_up(
        slider + point(px(12.0), px(0.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    board.update(&mut cx, |board, cx| {
        board.slider_dragging = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!any_tooltip(&mut cx));
}

#[gpui::test]
fn mouse_exit_cancels_pending_hover_and_closes_open_tooltip(cx: &mut TestAppContext) {
    let (_board, mut cx) = open(cx);
    let edge = bounds("top-edge", &mut cx).center();

    // Pointer leaves the window directly off an edge control while cold delay is pending.
    hover(edge, &mut cx);
    wait(TOOLTIP_SHOW_DELAY / 2, &mut cx);
    cx.simulate_event(MouseExitEvent {
        position: point(px(-1.0), px(-1.0)),
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(
        !any_tooltip(&mut cx),
        "MouseExitEvent must cancel a pending hover tooltip"
    );

    // Pointer leaves the window directly while a tooltip is open.
    rest_on("top-edge", &mut cx);
    assert!(tooltip(TOP_EDGE, &mut cx).is_some());
    cx.simulate_event(MouseExitEvent {
        position: point(px(-1.0), px(-1.0)),
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
    assert!(
        !any_tooltip(&mut cx),
        "MouseExitEvent must close an open tooltip"
    );
    wait(TOOLTIP_SHOW_DELAY * 2, &mut cx);
    assert!(!any_tooltip(&mut cx));
}

#[gpui::test]
fn pointer_move_over_empty_space_during_waiting_focus_keeps_focus_tooltip_alive(
    cx: &mut TestAppContext,
) {
    let (_board, mut cx) = open(cx);
    assert!(!any_tooltip(&mut cx));

    // Tab focuses "settings" and starts the 200ms WaitingFocus timer.
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    wait(TOOLTIP_FOCUS_DELAY / 2, &mut cx);
    assert!(!any_tooltip(&mut cx));

    // Moving the pointer over empty space (or exiting the window) must NOT cancel the
    // pending keyboard :focus-visible tooltip timer.
    hover(point(px(500.0), px(500.0)), &mut cx);
    wait(TOOLTIP_FOCUS_DELAY / 2, &mut cx);
    assert!(
        tooltip(SETTINGS, &mut cx).is_some(),
        "WaitingFocus must still open after 200ms despite empty-space pointer moves"
    );
}

#[gpui::test]
fn tooltip_host_takes_no_flex_gap_inside_a_flex_root(cx: &mut TestAppContext) {
    struct FlexRootBoard;
    impl Render for FlexRootBoard {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            layers::root(cx)
                .size_full()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .debug_selector(|| "flex-first".to_owned())
                        .h(px(24.0))
                        .w(px(80.0)),
                )
                .child(
                    div()
                        .debug_selector(|| "flex-second".to_owned())
                        .h(px(24.0))
                        .w(px(80.0)),
                )
        }
    }

    cx.update(ui::init);
    let window = cx.add_window(|_, _| FlexRootBoard);
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();

    let first = bounds("flex-first", &mut cx);
    let second = bounds("flex-second", &mut cx);
    assert_eq!(
        first.origin.y,
        px(0.0),
        "TooltipHost and TooltipFrameStart must not inject a phantom flex gap before the first child"
    );
    assert_eq!(second.origin.y, px(24.0 + 16.0));
}
