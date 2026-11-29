//! The overlay scrollbar primitive on GPUI's test platform, on the virtual clock: it
//! shows after a scroll and a pointer move, rests, fades and then costs nothing; its
//! thumb is dragged and a press beside it jumps; it takes no layout space, no focus and
//! no press meant for what lies beside its strip; content that fits has none. The same
//! bar on a `list`, in a nested scroller and on a scroller that comes and goes.

use std::time::Duration;

use gpui::{
    div, list, point, prelude::*, px, Bounds, Context, Entity, FocusHandle, ListAlignment,
    ListState, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, ScrollHandle,
    TestAppContext, VisualTestContext, Window,
};
use media_tagger_client::controls::{
    scrollbar::{
        OVERLAY_APPEAR, OVERLAY_FADE, OVERLAY_HOLD, OVERLAY_MIN_THUMB, OVERLAY_TRACK_INSET,
        OVERLAY_ZONE,
    },
    TOOLTIP_SHOW_DELAY,
};
use media_tagger_gpui::ui::{
    self, layers,
    scrollbar::{BarFrame, OverlayScrollbar, ScrollArea},
    tooltip::{TooltipExt, TOOLTIP_SELECTOR},
};

const PAGE_HEIGHT: f32 = 300.0;
const PAGE_CONTENT: f32 = 1500.0;
const ROW: f32 = 30.0;
const ROWS: usize = 100;

/// A window with the scrollers the cases use.
struct Board {
    page: ScrollHandle,
    page_bar: OverlayScrollbar,
    page_focus: FocusHandle,
    inner: ScrollHandle,
    inner_bar: OverlayScrollbar,
    fits: ScrollHandle,
    fits_bar: OverlayScrollbar,
    rows: ListState,
    rows_bar: OverlayScrollbar,
    popup: ScrollArea,
    show_popup: bool,
    field: FocusHandle,
    presses: Vec<&'static str>,
    renders: usize,
}

impl Board {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            page: ScrollHandle::new(),
            page_bar: OverlayScrollbar::new(),
            page_focus: cx.focus_handle(),
            inner: ScrollHandle::new(),
            inner_bar: OverlayScrollbar::new(),
            fits: ScrollHandle::new(),
            fits_bar: OverlayScrollbar::new(),
            rows: ListState::new(ROWS, ListAlignment::Top, px(100.0)).measure_all(),
            rows_bar: OverlayScrollbar::new(),
            popup: ScrollArea::new(),
            show_popup: false,
            field: cx.focus_handle().tab_stop(true),
            presses: Vec::new(),
            renders: 0,
        }
    }

    fn pressed(&self, id: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .flex_none()
            .w_full()
            .h(px(40.0))
            .on_click(cx.listener(move |board, _, _, _| board.presses.push(id)))
    }
}

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let inner = div()
            .id("inner")
            .debug_selector(|| "inner".to_owned())
            .flex_none()
            .w(px(200.0))
            .h(px(100.0))
            .track_scroll(&self.inner)
            .overflow_y_scroll()
            .child(div().h(px(600.0)))
            .child(self.inner_bar.element(&self.inner));
        let page = div()
            .id("page")
            .debug_selector(|| "page".to_owned())
            .track_focus(&self.page_focus)
            .absolute()
            .left(px(20.0))
            .top(px(20.0))
            .w(px(400.0))
            .h(px(PAGE_HEIGHT))
            .flex()
            .flex_col()
            .track_scroll(&self.page)
            .overflow_y_scroll()
            .child(self.pressed("wide", cx))
            .child(inner)
            .child(
                div()
                    .id("titled")
                    .debug_selector(|| "titled".to_owned())
                    .flex_none()
                    .w(px(100.0))
                    .h(px(40.0))
                    .text_tooltip("A title", cx),
            )
            .child(div().flex_none().h(px(PAGE_CONTENT - 180.0)))
            .child(self.page_bar.element(&self.page));
        let fits = div()
            .id("fits")
            .debug_selector(|| "fits".to_owned())
            .absolute()
            .left(px(500.0))
            .top(px(100.0))
            .w(px(200.0))
            .h(px(100.0))
            .track_scroll(&self.fits)
            .overflow_y_scroll()
            .child(self.pressed("fitting", cx))
            .child(self.fits_bar.element(&self.fits));
        let rows = div()
            .debug_selector(|| "rows".to_owned())
            .absolute()
            .left(px(500.0))
            .top(px(250.0))
            .w(px(300.0))
            .h(px(200.0))
            .child(
                list(self.rows.clone(), |index, _, _| {
                    div()
                        .h(px(ROW))
                        .child(format!("row {index}"))
                        .into_any_element()
                })
                .size_full(),
            )
            .child(self.rows_bar.element(&self.rows));
        layers::root(cx)
            .size_full()
            .relative()
            .child(page)
            .child(
                div()
                    .id("field")
                    .debug_selector(|| "field".to_owned())
                    .track_focus(&self.field)
                    .absolute()
                    .left(px(500.0))
                    .top(px(20.0))
                    .w(px(100.0))
                    .h(px(30.0)),
            )
            .child(fits)
            .child(rows)
            .when(self.show_popup, |root| {
                root.child(
                    div()
                        .id("popup")
                        .debug_selector(|| "popup".to_owned())
                        .absolute()
                        .left(px(20.0))
                        .top(px(400.0))
                        .w(px(200.0))
                        .h(px(100.0))
                        .track_scroll(&self.popup.handle)
                        .overflow_y_scroll()
                        .child(div().h(px(400.0)))
                        .child(self.popup.bar_element()),
                )
            })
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

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"))
}

/// Delivers the frame the window asked for and returns how many callbacks waited for
/// it: 0 when nothing animates.
fn next_frame(cx: &mut VisualTestContext) -> usize {
    let asked = cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    asked
}

/// Lets `duration` pass and draws what is due then.
fn wait(duration: Duration, cx: &mut VisualTestContext) -> usize {
    cx.executor().advance_clock(duration);
    cx.run_until_parked();
    next_frame(cx)
}

fn wheel(at: Point<Pixels>, delta: f32, cx: &mut VisualTestContext) {
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.0), px(delta))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    cx.run_until_parked();
}

fn hover(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.run_until_parked();
}

fn frame_of(
    board: &Entity<Board>,
    bar: fn(&Board) -> &OverlayScrollbar,
    cx: &mut VisualTestContext,
) -> Option<BarFrame> {
    board.read_with(cx, |board, _| bar(board).frame())
}

fn page_bar(board: &Board) -> &OverlayScrollbar {
    &board.page_bar
}

fn inner_bar(board: &Board) -> &OverlayScrollbar {
    &board.inner_bar
}

fn rows_bar(board: &Board) -> &OverlayScrollbar {
    &board.rows_bar
}

fn page(board: &Entity<Board>, cx: &mut VisualTestContext) -> BarFrame {
    frame_of(board, page_bar, cx).expect("the page scrolls")
}

fn page_offset(board: &Entity<Board>, cx: &mut VisualTestContext) -> f32 {
    board.read_with(cx, |board, _| -f32::from(board.page.offset().y))
}

fn page_max(board: &Entity<Board>, cx: &mut VisualTestContext) -> f32 {
    board.read_with(cx, |board, _| f32::from(board.page.max_offset().y))
}

/// A point of the page that is in no nested scroller and not in the bar's strip.
fn page_blank(cx: &mut VisualTestContext) -> Point<Pixels> {
    let page = bounds("page", cx);
    point(page.left() + px(300.0), page.top() + px(200.0))
}

/// Shows the page's bar in full: a pointer move, then the time it takes to appear.
fn show_page_bar(board: &Entity<Board>, cx: &mut VisualTestContext) -> BarFrame {
    let at = page_blank(cx);
    hover(at, cx);
    wait(OVERLAY_APPEAR, cx);
    let frame = page(board, cx);
    assert_eq!(frame.opacity, 1.0);
    frame
}

#[gpui::test]
fn nothing_is_drawn_at_rest_and_the_bar_takes_no_space(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let frame = page(&board, &mut cx);
    assert_eq!(frame.opacity, 0.0, "no bar before anything happened");
    assert!(!frame.wide);
    assert_eq!(frame.viewport, bounds("page", &mut cx));
    // The content is as wide as the scroller: no gutter is kept for the bar.
    assert_eq!(
        bounds("wide", &mut cx).size.width,
        frame.viewport.size.width
    );
    assert_eq!(page_max(&board, &mut cx), PAGE_CONTENT - PAGE_HEIGHT);
    // Nothing waits and no frame is asked for, however long the window rests.
    let renders = board.read_with(&cx, |board, _| board.renders);
    assert_eq!(wait(Duration::from_secs(60), &mut cx), 0);
    board.read_with(&cx, |board, _| {
        assert_eq!(board.renders, renders, "an idle scroller draws nothing");
        for bar in [
            &board.page_bar,
            &board.inner_bar,
            &board.rows_bar,
            &board.fits_bar,
        ] {
            assert!(!bar.has_timer());
            assert!(!bar.is_visible());
        }
    });
}

#[gpui::test]
fn a_wheel_turn_shows_the_bar_which_rests_and_then_fades(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let at = page_blank(&mut cx);
    wheel(at, -120.0, &mut cx);
    assert_eq!(page_offset(&board, &mut cx), 120.0);
    // It appears over the next frames, most of it at once.
    assert!(
        next_frame(&mut cx) > 0,
        "the bar asks for frames while it appears"
    );
    wait(Duration::from_millis(200), &mut cx);
    let appearing = page(&board, &mut cx);
    assert!(
        appearing.opacity > 0.4 && appearing.opacity < 0.6,
        "{appearing:?}"
    );
    wait(OVERLAY_APPEAR, &mut cx);
    let shown = page(&board, &mut cx);
    assert_eq!(shown.opacity, 1.0);
    assert!(!shown.wide, "the pointer is not in the strip");
    // The thumb: the viewport's share of the track, at the offset's place.
    let track = PAGE_HEIGHT - 2.0 * OVERLAY_TRACK_INSET;
    let thumb = track * PAGE_HEIGHT / PAGE_CONTENT;
    assert!((f32::from(shown.thumb.size.height) - thumb).abs() < 0.01);
    let travel = track - thumb;
    let top = OVERLAY_TRACK_INSET + travel * 120.0 / (PAGE_CONTENT - PAGE_HEIGHT);
    assert!((f32::from(shown.thumb.top() - shown.viewport.top()) - top).abs() < 0.01);
    assert!(shown.thumb.right() < shown.viewport.right());
    assert!(shown.thumb.left() > shown.viewport.right() - px(OVERLAY_ZONE));

    // At rest: one timer and no frames.
    let renders = board.read_with(&cx, |board, _| board.renders);
    assert!(board.read_with(&cx, |board, _| board.page_bar.has_timer()));
    assert_eq!(next_frame(&mut cx), 0);
    assert_eq!(wait(Duration::from_millis(500), &mut cx), 0);
    assert_eq!(board.read_with(&cx, |board, _| board.renders), renders);
    assert_eq!(page(&board, &mut cx).opacity, 1.0);

    // The rest ends two seconds after the scroll; then it fades, frame by frame.
    cx.executor()
        .advance_clock(OVERLAY_HOLD - OVERLAY_APPEAR - Duration::from_millis(700));
    cx.run_until_parked();
    assert!(!board.read_with(&cx, |board, _| board.page_bar.has_timer()));
    assert!(wait(Duration::from_millis(560), &mut cx) > 0);
    let fading = page(&board, &mut cx);
    assert!(fading.opacity > 0.5 && fading.opacity < 0.6, "{fading:?}");
    assert_eq!(fading.thumb, shown.thumb, "only the opacity changes");
    wait(OVERLAY_FADE, &mut cx);
    assert_eq!(page(&board, &mut cx).opacity, 0.0);

    // Hidden again: nothing waits, nothing is drawn.
    let renders = board.read_with(&cx, |board, _| board.renders);
    assert_eq!(wait(Duration::from_secs(60), &mut cx), 0);
    assert_eq!(board.read_with(&cx, |board, _| board.renders), renders);
    assert!(!board.read_with(&cx, |board, _| board.page_bar.has_timer()));
}

#[gpui::test]
fn a_pointer_move_shows_the_bar_of_the_innermost_scroller(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    // Over the page, beside the nested scroller.
    let at = page_blank(&mut cx);
    hover(at, &mut cx);
    wait(OVERLAY_APPEAR, &mut cx);
    assert_eq!(page(&board, &mut cx).opacity, 1.0);
    assert_eq!(
        frame_of(&board, inner_bar, &mut cx)
            .expect("it scrolls")
            .opacity,
        0.0
    );
    // More moves during the rest only postpone the fade: no frame is drawn for them.
    let renders = board.read_with(&cx, |board, _| board.renders);
    for step in 1..=5 {
        cx.executor().advance_clock(Duration::from_millis(900));
        hover(at + point(px(step as f32), px(0.0)), &mut cx);
    }
    assert_eq!(board.read_with(&cx, |board, _| board.renders), renders);
    assert_eq!(page(&board, &mut cx).opacity, 1.0);
    wait(OVERLAY_HOLD + OVERLAY_FADE, &mut cx);
    wait(Duration::from_millis(1), &mut cx);
    assert_eq!(page(&board, &mut cx).opacity, 0.0);

    // Over the nested scroller: its bar, not the page's.
    let inner = bounds("inner", &mut cx).center();
    hover(inner, &mut cx);
    wait(OVERLAY_APPEAR, &mut cx);
    assert_eq!(
        frame_of(&board, inner_bar, &mut cx)
            .expect("it scrolls")
            .opacity,
        1.0
    );
    assert_eq!(page(&board, &mut cx).opacity, 0.0);

    // A move outside every scroller shows nothing.
    wait(OVERLAY_HOLD + OVERLAY_FADE, &mut cx);
    wait(Duration::from_millis(1), &mut cx);
    hover(point(px(900.0), px(600.0)), &mut cx);
    wait(OVERLAY_APPEAR, &mut cx);
    board.read_with(&cx, |board, _| {
        assert!(!board.page_bar.is_visible());
        assert!(!board.inner_bar.is_visible());
        assert!(!board.rows_bar.is_visible());
    });
}

#[gpui::test]
fn the_bar_is_wide_while_the_pointer_is_in_its_strip(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let narrow = show_page_bar(&board, &mut cx);
    assert!(!narrow.wide);
    assert_eq!(narrow.zone.size.width, px(OVERLAY_ZONE));
    assert_eq!(narrow.zone.right(), narrow.viewport.right());

    hover(narrow.zone.center(), &mut cx);
    let wide = page(&board, &mut cx);
    assert!(wide.wide);
    assert!(wide.thumb.size.width > narrow.thumb.size.width);
    assert_eq!(wide.thumb.size.height, narrow.thumb.size.height);
    assert_eq!(wide.thumb.top(), narrow.thumb.top());
    assert_eq!(wide.thumb.left(), wide.track.left());
    assert_eq!(bounds("wide", &mut cx).size.width, wide.viewport.size.width);

    let at = page_blank(&mut cx);
    hover(at, &mut cx);
    assert!(!page(&board, &mut cx).wide);
}

#[gpui::test]
fn a_press_beside_the_thumb_jumps_there_and_the_drag_goes_on(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let frame = show_page_bar(&board, &mut cx);
    let x = frame.zone.center().x;
    let pressed = point(x, frame.viewport.top() + px(200.0));
    hover(pressed, &mut cx);
    cx.simulate_mouse_down(pressed, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    // The thumb's middle is under the pointer.
    let jumped = page(&board, &mut cx);
    assert!(
        (jumped.thumb.center().y - pressed.y).abs() < px(0.01),
        "{jumped:?}"
    );
    let offset = page_offset(&board, &mut cx);
    assert!(offset > 0.0);
    assert!(board.read_with(&cx, |board, _| board.page_bar.is_dragging()));

    // The held thumb follows the pointer, also outside the strip.
    let dragged = point(x - px(150.0), pressed.y - px(50.0));
    cx.simulate_mouse_move(dragged, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let moved = page(&board, &mut cx);
    assert!((jumped.thumb.top() - moved.thumb.top() - px(50.0)).abs() < px(0.01));
    assert!(moved.wide, "wide while the thumb is held");
    let travel = PAGE_HEIGHT - 2.0 * OVERLAY_TRACK_INSET - f32::from(moved.thumb.size.height);
    let expected = offset - 50.0 * (PAGE_CONTENT - PAGE_HEIGHT) / travel;
    assert!((page_offset(&board, &mut cx) - expected).abs() < 0.01);

    // Held without a move for a long time: the bar stays, and nothing is drawn.
    wait(OVERLAY_APPEAR, &mut cx);
    let renders = board.read_with(&cx, |board, _| board.renders);
    assert_eq!(wait(Duration::from_secs(30), &mut cx), 0);
    assert_eq!(board.read_with(&cx, |board, _| board.renders), renders);
    assert_eq!(page(&board, &mut cx).opacity, 1.0);

    // Past the ends the content stops at them.
    cx.simulate_mouse_move(point(x, px(-5_000.0)), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(page_offset(&board, &mut cx), 0.0);
    cx.simulate_mouse_move(point(x, px(5_000.0)), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(page_offset(&board, &mut cx), page_max(&board, &mut cx));

    // The release ends the drag; a move without the button scrolls nothing.
    cx.simulate_mouse_up(point(x, px(5_000.0)), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(!board.read_with(&cx, |board, _| board.page_bar.is_dragging()));
    let end = page_offset(&board, &mut cx);
    hover(page_blank(&mut cx), &mut cx);
    assert_eq!(page_offset(&board, &mut cx), end);
    // And the rest starts with the release.
    wait(OVERLAY_HOLD + OVERLAY_FADE, &mut cx);
    wait(Duration::from_millis(1), &mut cx);
    assert_eq!(page(&board, &mut cx).opacity, 0.0);
}

#[gpui::test]
fn a_press_on_the_thumb_scrolls_nothing_until_it_is_dragged(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let at = page_blank(&mut cx);
    wheel(at, -300.0, &mut cx);
    let frame = show_page_bar(&board, &mut cx);
    let grab = point(frame.zone.center().x, frame.thumb.top() + px(5.0));
    hover(grab, &mut cx);
    cx.simulate_mouse_down(grab, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(page_offset(&board, &mut cx), 300.0);
    cx.simulate_mouse_move(
        grab + point(px(0.0), px(20.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    let moved = page(&board, &mut cx);
    assert!((moved.thumb.top() - frame.thumb.top() - px(20.0)).abs() < px(0.01));
    cx.simulate_mouse_up(grab, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_press_in_the_strip_keeps_the_focus_and_presses_nothing_under_it(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let field = board.read_with(&cx, |board, _| board.field.clone());
    let page_focus = board.read_with(&cx, |board, _| board.page_focus.clone());
    cx.update(|window, cx| window.focus(&field, cx));
    cx.run_until_parked();
    let wide = bounds("wide", &mut cx);

    // In the strip, over the wide row: the bar takes the press, also while it is hidden.
    let in_strip = point(wide.right() - px(10.0), wide.center().y);
    cx.simulate_click(in_strip, Modifiers::none());
    cx.run_until_parked();
    assert!(board.read_with(&cx, |board, _| board.presses.is_empty()));
    cx.update(|window, _| assert!(field.is_focused(window), "the focus stays in the field"));
    // The other buttons do nothing there and take no focus either.
    for button in [MouseButton::Right, MouseButton::Middle] {
        cx.simulate_mouse_down(in_strip, button, Modifiers::none());
        cx.simulate_mouse_up(in_strip, button, Modifiers::none());
        cx.run_until_parked();
    }
    assert!(board.read_with(&cx, |board, _| !board.page_bar.is_dragging()));
    cx.update(|window, _| assert!(field.is_focused(window)));

    // Beside the strip the row is pressed and the page takes the focus, as before.
    let beside = point(wide.right() - px(OVERLAY_ZONE + 4.0), wide.center().y);
    cx.simulate_click(beside, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        board.read_with(&cx, |board, _| board.presses.clone()),
        ["wide"]
    );
    cx.update(|window, _| assert!(page_focus.is_focused(window)));
}

/// A press in the strip leaves the focus where it is, and its focus ring with it
/// (`ui::focus_visible`): WebKit keeps `:focus-visible` through a press on a
/// scrollbar. A press beside the strip takes the ring away.
#[gpui::test]
fn a_press_in_the_strip_keeps_the_focus_ring_and_one_beside_it_takes_it_away(
    cx: &mut TestAppContext,
) {
    fn visible(cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| ui::focus_visible::is_visible(window, cx))
    }

    let (board, mut cx) = open(cx);
    let field = board.read_with(&cx, |board, _| board.field.clone());
    cx.simulate_keystrokes("tab");
    cx.update(|window, _| assert!(field.is_focused(window), "Tab reaches the field"));
    assert!(visible(&mut cx));

    let wide = bounds("wide", &mut cx);
    let in_strip = point(wide.right() - px(10.0), wide.center().y);
    cx.simulate_click(in_strip, Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, _| assert!(field.is_focused(window)));
    assert!(visible(&mut cx), "the ring stays with the focus");
    cx.simulate_mouse_down(in_strip, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(in_strip, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert!(visible(&mut cx), "with any button");

    let beside = point(wide.right() - px(OVERLAY_ZONE + 4.0), wide.center().y);
    cx.simulate_click(beside, Modifiers::none());
    cx.run_until_parked();
    assert!(!visible(&mut cx), "a press beside the strip takes it away");
}

#[gpui::test]
fn the_wheel_scrolls_the_content_under_the_strip(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let frame = page(&board, &mut cx);
    wheel(frame.zone.center(), -80.0, &mut cx);
    assert_eq!(page_offset(&board, &mut cx), 80.0);
}

#[gpui::test]
fn content_that_fits_has_no_bar_and_keeps_its_edge(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let fits = bounds("fits", &mut cx);
    hover(fits.center(), &mut cx);
    wheel(fits.center(), -50.0, &mut cx);
    wait(OVERLAY_APPEAR, &mut cx);
    board.read_with(&cx, |board, _| {
        assert_eq!(board.fits_bar.frame(), None);
        assert!(!board.fits_bar.has_timer());
    });
    // No strip: a press at the right edge reaches the row.
    let row = bounds("fitting", &mut cx);
    cx.simulate_click(
        point(row.right() - px(5.0), row.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(
        board.read_with(&cx, |board, _| board.presses.clone()),
        ["fitting"]
    );
}

#[gpui::test]
fn a_list_has_the_same_bar(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let rows = bounds("rows", &mut cx);
    wheel(rows.center(), -90.0, &mut cx);
    wait(OVERLAY_APPEAR, &mut cx);
    let frame = frame_of(&board, rows_bar, &mut cx).expect("the list scrolls");
    assert_eq!(frame.opacity, 1.0);
    assert_eq!(frame.viewport, rows);
    let content = ROW * ROWS as f32;
    let track = 200.0 - 2.0 * OVERLAY_TRACK_INSET;
    let thumb = (track * 200.0 / content).max(OVERLAY_MIN_THUMB);
    assert!((f32::from(frame.thumb.size.height) - thumb).abs() < 0.01);
    let top = OVERLAY_TRACK_INSET + (track - thumb) * 90.0 / (content - 200.0);
    assert!((f32::from(frame.thumb.top() - rows.top()) - top).abs() < 0.01);

    // A press at the track's end goes to the list's end.
    let end = point(frame.zone.center().x, rows.bottom() - px(1.0));
    hover(end, &mut cx);
    cx.simulate_click(end, Modifiers::none());
    cx.run_until_parked();
    let offset = board.read_with(&cx, |board, _| {
        -f32::from(board.rows.scroll_px_offset_for_scrollbar().y)
    });
    assert_eq!(offset, content - 200.0);
}

#[gpui::test]
fn a_scroller_that_goes_away_takes_its_timer_and_its_position_along(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    board.update(&mut cx, |board, cx| {
        board.show_popup = true;
        cx.notify();
    });
    cx.run_until_parked();
    let popup = bounds("popup", &mut cx);
    wheel(popup.center(), -60.0, &mut cx);
    wait(OVERLAY_APPEAR, &mut cx);
    board.read_with(&cx, |board, _| {
        assert_eq!(board.popup.handle.offset().y, px(-60.0));
        assert!(board.popup.bar.is_visible());
        assert!(board.popup.bar.has_timer());
    });

    board.update(&mut cx, |board, cx| {
        board.show_popup = false;
        cx.notify();
    });
    cx.run_until_parked();
    board.read_with(&cx, |board, _| {
        assert!(
            !board.popup.bar.has_timer(),
            "the timer went with the scroller"
        );
        assert_eq!(board.popup.bar.frame(), None);
    });
    let renders = board.read_with(&cx, |board, _| board.renders);
    assert_eq!(wait(OVERLAY_HOLD + OVERLAY_FADE, &mut cx), 0);
    assert_eq!(board.read_with(&cx, |board, _| board.renders), renders);

    // Back again: at its top, without a bar.
    board.update(&mut cx, |board, cx| {
        board.show_popup = true;
        cx.notify();
    });
    cx.run_until_parked();
    board.read_with(&cx, |board, _| {
        assert_eq!(board.popup.handle.offset().y, px(0.0));
        assert_eq!(board.popup.bar.frame().expect("it scrolls").opacity, 0.0);
        assert!(!board.popup.bar.has_timer());
    });
}

#[gpui::test]
fn a_tooltip_in_a_scroller_still_goes_on_a_wheel_turn(cx: &mut TestAppContext) {
    let (board, mut cx) = open(cx);
    let titled = bounds("titled", &mut cx).center();
    hover(titled, &mut cx);
    cx.executor().advance_clock(TOOLTIP_SHOW_DELAY);
    cx.run_until_parked();
    assert!(cx.debug_bounds(TOOLTIP_SELECTOR).is_some());

    wheel(titled, -40.0, &mut cx);
    assert!(cx.debug_bounds(TOOLTIP_SELECTOR).is_none());
    assert_eq!(page_offset(&board, &mut cx), 40.0);
    // The bar that the scroll shows does not bring the tooltip back.
    wait(OVERLAY_APPEAR, &mut cx);
    assert_eq!(page(&board, &mut cx).opacity, 1.0);
    assert!(cx.debug_bounds(TOOLTIP_SELECTOR).is_none());
}
