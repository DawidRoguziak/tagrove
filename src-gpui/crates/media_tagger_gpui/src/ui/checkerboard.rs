//! The checkerboard a translucent colour is drawn over, so the transparency shows (the
//! colour picker's preview and its alpha track). The two greys and the size of a square
//! (stretched to fit whole squares) are [`media_tagger_client::controls::color_picker`]'s `CHECKER_*`.

use gpui::{canvas, fill, point, prelude::*, px, size, Bounds, Corners, Pixels, Window};
use media_tagger_client::controls::color_picker::{CHECKER_CELL, CHECKER_DARK, CHECKER_LIGHT};

use super::theme::color;

/// A checkerboard over the whole of the (absolutely placed) parent, rounded by `radius`
/// pixels. The corners are drawn by the squares in them, so a radius up to half the
/// shorter side, within one square, stays exact.
pub fn checkerboard(radius: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| paint(bounds, radius, window),
    )
    .absolute()
    .inset_0()
}

fn paint(bounds: Bounds<Pixels>, radius: f32, window: &mut Window) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    // Whole squares only: the size is stretched a little so the last square is a full one
    // and the corners keep their round shape.
    let columns = ((width / CHECKER_CELL).round() as usize).max(1);
    let rows = ((height / CHECKER_CELL).round() as usize).max(1);
    let (w, h) = (width / columns as f32, height / rows as f32);
    for row in 0..rows {
        for column in 0..columns {
            let (x, y) = (column as f32 * w, row as f32 * h);
            let radius = radius.min(w).min(h);
            let corner = |on_edge: bool| px(if on_edge { radius } else { 0.0 });
            let (top, bottom) = (row == 0, row == rows - 1);
            let (left, right) = (column == 0, column == columns - 1);
            let mut quad = fill(
                Bounds::new(bounds.origin + point(px(x), px(y)), size(px(w), px(h))),
                color(if (row + column) % 2 == 0 {
                    CHECKER_LIGHT
                } else {
                    CHECKER_DARK
                }),
            );
            quad.corner_radii = Corners {
                top_left: corner(top && left),
                top_right: corner(top && right),
                bottom_right: corner(bottom && right),
                bottom_left: corner(bottom && left),
            };
            window.paint_quad(quad);
        }
    }
}
