//! The selection spec (port of `e2e/gpui/specs/selection.js`): GAL-6, the selection rectangle,
//! Ctrl-click, Ctrl-drag and Escape in the middle of a drag, with the real pointer. The counts
//! of the smaller gestures (quick clicks, long press, edge scrolling) are the window and
//! client tests' business.
//!
//! The seven tiles of the control seed lie in one row of the 1440x900 window; a rectangle
//! starts in the gap above the first tile (a press on a tile is a click until it has moved and
//! been held, and `drag` releases too soon for that), and the tiles are located by name, not by
//! pixel.

use serde_json::{json, Value};

use super::{
    super::{
        context::Cx,
        select::{Check, Spec, Step, Tier},
        snap::{check, check_eq, Snap},
    },
    common::{js_round, locate, num, px, sleep_ms},
};

pub static SELECTION: Spec = Spec {
    name: "selection",
    tier: Tier::Core,
    scenario: "gallery-default",
    steps: &[
        Step {
            name: "selection mode starts empty",
            run: selection_mode_starts_empty,
        },
        Step {
            name: "clicks add and remove tiles, Ctrl-click adds one more",
            run: clicks_add_and_remove_tiles,
        },
        Step {
            name: "a rectangle selects the tiles it touches and the next one replaces it",
            run: a_rectangle_selects_the_tiles_it_touches,
        },
        Step {
            name: "Ctrl-drag keeps what was selected",
            run: ctrl_drag_keeps_what_was_selected,
        },
        Step {
            name: "Escape in the middle of a drag cancels the rectangle and the selection",
            run: escape_in_the_middle_of_a_drag,
        },
        Step {
            name: "the first click after leaving selection mode opens a tile",
            run: the_first_click_after_leaving_selection_mode_opens_a_tile,
        },
    ],
};

/// A point in the padding above and left of the first tile: inside the gallery and on no tile.
fn gap_start(cx: &mut Cx<'_>) -> Check<[String; 2]> {
    let first = locate(cx, "tile:0")?;
    Ok([px(first.x - 8.0), px(first.y - 8.0)])
}

/// A rectangle from the gap to the middle of `tile`, with the modifiers (a `+` list) held.
fn rectangle_to(cx: &mut Cx<'_>, tile: usize, modifiers: Option<&str>) -> Check<Snap> {
    let [x, y] = gap_start(cx)?;
    let end = locate(cx, &format!("tile:{tile}"))?;
    let to = [px(end.x + end.width / 2.0), px(end.y + end.height / 2.0)];
    let mut args: Vec<&str> = vec![&x, &y, &to[0], &to[1]];
    if let Some(modifiers) = modifiers {
        args.extend(["left", "200", modifiers]);
    }
    cx.input("drag", &args)
}

fn selection_of(snapshot: &Snap) -> Value {
    json!({
        "mode": snapshot.at("selection.mode"),
        "count": snapshot.at("selection.count"),
    })
}

fn selection_mode_starts_empty(cx: &mut Cx<'_>) -> Check {
    let reply = cx.input("click", &["@bulk-toggle"])?;
    check_eq!(selection_of(&reply), {"mode": true, "count": 0});
    check_eq!(reply.at("selection.rectangle"), null);
    Ok(())
}

fn clicks_add_and_remove_tiles(cx: &mut Cx<'_>) -> Check {
    check_eq!(cx.input("click", &["@tile:1"])?.at("selection.count"), 1);
    check_eq!(cx.input("click", &["@tile:0"])?.at("selection.count"), 2);
    check_eq!(cx.input("click", &["@tile:0"])?.at("selection.count"), 1);
    let ctrl = cx.input("click", &["@tile:3", "left", "1", "Control"])?;
    check_eq!(ctrl.at("selection.count"), 2);
    let cleared = cx.input("keys", &["Escape"])?;
    check_eq!(selection_of(&cleared), {"mode": true, "count": 0});
    Ok(())
}

fn a_rectangle_selects_the_tiles_it_touches(cx: &mut Cx<'_>) -> Check {
    // Tiles 0 and 1.
    check_eq!(rectangle_to(cx, 1, None)?.at("selection.count"), 2);
    // Tiles 0 to 3: the second rectangle replaces the first, so the count is 4, not 6.
    let wider = rectangle_to(cx, 3, None)?;
    check_eq!(
        wider.at("selection.count"),
        4,
        "the second rectangle replaced the first"
    );
    check_eq!(
        wider.at("selection.rectangle"),
        null,
        "no rectangle is left after the release"
    );
    let narrower = rectangle_to(cx, 0, None)?;
    check_eq!(
        narrower.at("selection.count"),
        1,
        "a smaller rectangle replaces a bigger selection"
    );
    Ok(())
}

fn ctrl_drag_keeps_what_was_selected(cx: &mut Cx<'_>) -> Check {
    cx.input("keys", &["Escape"])?;
    check_eq!(cx.input("click", &["@tile:5"])?.at("selection.count"), 1);
    let kept = rectangle_to(cx, 1, Some("Control"))?;
    check_eq!(kept.at("selection.count"), 3, "tiles 0 and 1 joined tile 5");
    cx.input("keys", &["Escape"])?;
    Ok(())
}

fn escape_in_the_middle_of_a_drag(cx: &mut Cx<'_>) -> Check {
    check_eq!(cx.input("click", &["@tile:5"])?.at("selection.count"), 1);
    let [x, y] = gap_start(cx)?;
    let end = locate(cx, "tile:1")?;
    cx.input("move", &[&x, &y])?;
    // The button is released whatever happens from the press on, so a failure here leaves no
    // button held on the shared display for the specs after this one.
    let mut released: Option<Snap> = None;
    let outcome = drag_and_escape(cx, &x, &y, &end, &mut released);
    if released.is_none() {
        let _ = cx.cmd("release", &[]);
    }
    outcome?;
    let released = released.ok_or("the button was not released")?;
    check_eq!(selection_of(&released), {"mode": true, "count": 0});
    Ok(())
}

fn drag_and_escape(
    cx: &mut Cx<'_>,
    x: &str,
    y: &str,
    end: &super::common::Rect,
    released: &mut Option<Snap>,
) -> Check {
    cx.input("press", &[x, y])?;
    // Straight to the middle of tile 1, out of the 48-pixel edge zone at the gallery's top: a
    // rectangle dragged there would scroll on animation frames and the window would never
    // rest. A move starts the rectangle only once the press was held for 150 ms
    // (DRAG_HOLD_DELAY), so small moves around that point repeat until it shows, whatever the
    // round trips take. Away from the edges a held rectangle asks for no frames, so each move
    // answers once idle.
    let mid_x = js_round(end.x + end.width / 2.0);
    let mid_y = js_round(end.y + end.height / 2.0);
    let mut drawn = cx.input("move", &[&num(mid_x), &num(mid_y)])?;
    let mut attempt = 1;
    while drawn.is_null("selection.rectangle") && attempt <= 10 {
        sleep_ms(50);
        drawn = cx.input("move", &[&num(mid_x + f64::from(attempt % 2)), &num(mid_y)])?;
        attempt += 1;
    }
    check!(
        !drawn.is_null("selection.rectangle"),
        "a rectangle is drawn while the button is held"
    );
    let escaped = cx.input("keys", &["Escape"])?;
    check_eq!(
        escaped.at("selection.rectangle"),
        null,
        "Escape ends the rectangle"
    );
    check_eq!(escaped.at("selection.count"), 0, "and clears the selection");
    *released = Some(cx.input("release", &[])?);
    Ok(())
}

fn the_first_click_after_leaving_selection_mode_opens_a_tile(cx: &mut Cx<'_>) -> Check {
    check_eq!(rectangle_to(cx, 1, None)?.at("selection.count"), 2);
    let off = cx.input("click", &["@bulk-toggle"])?;
    check_eq!(selection_of(&off), {"mode": false, "count": 0});
    let opened = cx.input("click", &["@tile:2"])?;
    check_eq!(opened.at("dialogs"), ["lightbox"]);
    check_eq!(opened.at("lightbox.fileName"), "control-2.png");
    let closed = cx.input("keys", &["Escape"])?;
    check_eq!(closed.at("dialogs"), []);
    Ok(())
}
