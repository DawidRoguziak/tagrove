//! The canvas of an animation on a tile, composed exactly but held compactly
//! (ADR 0066).
//!
//! `image`'s animation decoders compose every frame on the file's whole canvas and
//! hand it out whole: two pictures of the canvas, eight bytes a pixel, about 16.6 MB
//! for a GIF of 1920 x 1080. A [`CompactCanvas`] composes the same frames on the same
//! canvas, pixel for pixel, but holds one picture of it and no more than it needs:
//!
//! - a GIF whose frames all take the global palette: the index of every pixel and
//!   one bit of whether anything was drawn there, 1.125 bytes a pixel (2.3 MB for
//!   1920 x 1080);
//! - any other GIF, and an APNG: red, green, blue and alpha, four bytes a pixel.
//!
//! The frame a tile shows is reduced from it with [`crate::lightbox::AreaReducer`], as
//! `image`'s are. A canvas composed at the reduced size instead, mixing every frame
//! into blocks of pixels, was tried and rejected: where a frame covers part of a block
//! the rest of the block can only be taken as its mean, and a GIF that an optimiser
//! wrote (only the pixels that changed, the others transparent) leaves a visible trail
//! of what moved over it (ADR 0066, "Rejected").
//!
//! Disposal is the caller's: [`CompactCanvas::clear`] for "to background",
//! [`CompactCanvas::save`] before a frame and [`CompactCanvas::restore`] after it for
//! "to previous".

use crate::lightbox::{AreaReducer, RowOrder, Samples};

/// The rectangle of a frame on the canvas, in its pixels. It may reach past the
/// canvas: what lies outside is cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRect {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// How a frame's pixels meet what lies under them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    /// Over what is there, by the pixel's alpha (a GIF; an APNG's `APNG_BLEND_OP_OVER`).
    Over,
    /// In place of what is there (an APNG's `APNG_BLEND_OP_SOURCE`).
    Source,
}

/// How a [`CompactCanvas`] holds its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasKind {
    /// Indexes into one palette, and a bit of whether a pixel was drawn.
    Indexed,
    /// Red, green, blue, alpha.
    Rgba,
}

impl CanvasKind {
    /// The bytes a canvas of this kind and `size` holds.
    pub fn bytes(self, size: (u32, u32)) -> usize {
        let pixels = (size.0 as usize).saturating_mul(size.1 as usize);
        match self {
            Self::Indexed => pixels.saturating_add(pixels.div_ceil(8)),
            Self::Rgba => pixels.saturating_mul(4),
        }
    }
}

enum Pixels {
    Indexed {
        indexes: Vec<u8>,
        /// One bit a pixel: drawn (opaque) or transparent.
        drawn: Vec<u8>,
        /// Red, green, blue of every index.
        palette: Vec<[u8; 3]>,
    },
    Rgba(Vec<u8>),
}

/// The canvas of one animation at its file's size.
pub struct CompactCanvas {
    size: (u32, u32),
    pixels: Pixels,
}

/// The pixels of a rectangle as they were before a frame ([`CompactCanvas::save`]).
pub struct SavedPixels {
    clip: Clip,
    indexes: Vec<u8>,
    drawn: Vec<bool>,
    rgba: Vec<u8>,
}

/// A rectangle cut to the canvas: `x0..x1`, `y0..y1`.
#[derive(Debug, Clone, Copy)]
struct Clip {
    x0: u32,
    x1: u32,
    y0: u32,
    y1: u32,
}

fn zeroed(bytes: usize) -> Option<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(bytes).ok()?;
    buffer.resize(bytes, 0);
    Some(buffer)
}

/// One pixel over another, both red, green, blue and alpha, not premultiplied.
fn over(source: [u8; 4], below: [u8; 4]) -> [u8; 4] {
    match (source[3], below[3]) {
        (255, _) | (_, 0) => source,
        (0, _) => below,
        (alpha, below_alpha) => {
            let (alpha, below_alpha) = (f32::from(alpha) / 255.0, f32::from(below_alpha) / 255.0);
            let kept = below_alpha * (1.0 - alpha);
            let out = alpha + kept;
            let mix = |front: u8, back: u8| {
                ((f32::from(front) * alpha + f32::from(back) * kept) / out).round() as u8
            };
            [
                mix(source[0], below[0]),
                mix(source[1], below[1]),
                mix(source[2], below[2]),
                (out * 255.0).round() as u8,
            ]
        }
    }
}

impl CompactCanvas {
    /// A transparent canvas of `size` whose pixels are indexes into `palette` (red,
    /// green, blue a colour). `None` for a side of zero or memory not to be had.
    pub fn indexed(size: (u32, u32), palette: &[u8]) -> Option<Self> {
        let pixels = (size.0 as usize).checked_mul(size.1 as usize)?;
        if pixels == 0 {
            return None;
        }
        Some(Self {
            size,
            pixels: Pixels::Indexed {
                indexes: zeroed(pixels)?,
                drawn: zeroed(pixels.div_ceil(8))?,
                palette: palette.as_chunks::<3>().0.to_vec(),
            },
        })
    }

    /// A transparent canvas of `size` of red, green, blue and alpha.
    pub fn rgba(size: (u32, u32)) -> Option<Self> {
        let pixels = (size.0 as usize).checked_mul(size.1 as usize)?;
        if pixels == 0 {
            return None;
        }
        Some(Self {
            size,
            pixels: Pixels::Rgba(zeroed(pixels.checked_mul(4)?)?),
        })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn kind(&self) -> CanvasKind {
        match self.pixels {
            Pixels::Indexed { .. } => CanvasKind::Indexed,
            Pixels::Rgba(_) => CanvasKind::Rgba,
        }
    }

    /// The bytes it holds.
    pub fn bytes(&self) -> usize {
        self.kind().bytes(self.size)
    }

    fn clip(&self, rect: FrameRect) -> Option<Clip> {
        let x1 = u64::from(rect.left) + u64::from(rect.width);
        let y1 = u64::from(rect.top) + u64::from(rect.height);
        let clip = Clip {
            x0: rect.left,
            x1: x1.min(u64::from(self.size.0)) as u32,
            y0: rect.top,
            y1: y1.min(u64::from(self.size.1)) as u32,
        };
        (clip.x0 < clip.x1 && clip.y0 < clip.y1).then_some(clip)
    }

    /// The canvas pixels row `row` of `rect` lands on, as a range of pixel numbers,
    /// and how many pixels of the row lie within the canvas.
    fn landing(&self, rect: FrameRect, row: u32) -> Option<(usize, usize)> {
        let clip = self.clip(rect)?;
        let y = u64::from(rect.top) + u64::from(row);
        if y >= u64::from(clip.y1) || row >= rect.height {
            return None;
        }
        let start = y as usize * self.size.0 as usize + clip.x0 as usize;
        Some((start, (clip.x1 - clip.x0) as usize))
    }

    /// Draws row `row` of a GIF frame of `rect`: `indexes` into `palette` (the
    /// frame's own, or `None` for the global one), `transparent` showing what lies
    /// below. `false` when the row has another length, or the frame has a palette of
    /// its own and the canvas holds indexes into the global one.
    pub fn draw_indexed_row(
        &mut self,
        rect: FrameRect,
        row: u32,
        indexes: &[u8],
        palette: Option<&[u8]>,
        transparent: Option<u8>,
    ) -> bool {
        if indexes.len() != rect.width as usize {
            return false;
        }
        let Some((start, count)) = self.landing(rect, row) else {
            return true;
        };
        match &mut self.pixels {
            Pixels::Indexed {
                indexes: canvas,
                drawn,
                ..
            } => {
                if palette.is_some() {
                    return false;
                }
                for (offset, index) in indexes[..count].iter().enumerate() {
                    if transparent == Some(*index) {
                        continue;
                    }
                    let at = start + offset;
                    canvas[at] = *index;
                    drawn[at / 8] |= 1 << (at % 8);
                }
                true
            }
            Pixels::Rgba(canvas) => {
                let Some(palette) = palette else {
                    return false;
                };
                for (offset, index) in indexes[..count].iter().enumerate() {
                    if transparent == Some(*index) {
                        continue;
                    }
                    let at = (start + offset) * 4;
                    let color = usize::from(*index) * 3;
                    canvas[at..at + 4].copy_from_slice(&match palette.get(color..color + 3) {
                        Some(color) => [color[0], color[1], color[2], 255],
                        None => [0, 0, 0, 0],
                    });
                }
                true
            }
        }
    }

    /// Draws row `row` of a frame of `rect` given as red, green, blue and alpha.
    /// `false` when the row has another length or the canvas holds indexes.
    pub fn draw_rgba_row(&mut self, rect: FrameRect, row: u32, rgba: &[u8], blend: Blend) -> bool {
        if rgba.len() != rect.width as usize * 4 {
            return false;
        }
        let landing = self.landing(rect, row);
        let Pixels::Rgba(canvas) = &mut self.pixels else {
            return false;
        };
        let Some((start, count)) = landing else {
            return true;
        };
        let target = &mut canvas[start * 4..(start + count) * 4];
        for (pixel, source) in target
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0)
        {
            *pixel = match blend {
                Blend::Source => *source,
                Blend::Over => over(*source, *pixel),
            };
        }
        true
    }

    /// Clears `rect` to transparent (a frame disposed "to background").
    pub fn clear(&mut self, rect: FrameRect) {
        let Some(clip) = self.clip(rect) else {
            return;
        };
        let width = self.size.0 as usize;
        for y in clip.y0..clip.y1 {
            let row = y as usize * width;
            let (from, to) = (row + clip.x0 as usize, row + clip.x1 as usize);
            match &mut self.pixels {
                Pixels::Indexed { drawn, .. } => {
                    for at in from..to {
                        drawn[at / 8] &= !(1 << (at % 8));
                    }
                }
                Pixels::Rgba(canvas) => canvas[from * 4..to * 4].fill(0),
            }
        }
    }

    /// The pixels of `rect` as they are now, for [`Self::restore`].
    pub fn save(&self, rect: FrameRect) -> Option<SavedPixels> {
        let clip = self.clip(rect)?;
        let width = self.size.0 as usize;
        let mut saved = SavedPixels {
            clip,
            indexes: Vec::new(),
            drawn: Vec::new(),
            rgba: Vec::new(),
        };
        for y in clip.y0..clip.y1 {
            let row = y as usize * width;
            let (from, to) = (row + clip.x0 as usize, row + clip.x1 as usize);
            match &self.pixels {
                Pixels::Indexed { indexes, drawn, .. } => {
                    saved.indexes.extend_from_slice(&indexes[from..to]);
                    saved
                        .drawn
                        .extend((from..to).map(|at| drawn[at / 8] & (1 << (at % 8)) != 0));
                }
                Pixels::Rgba(canvas) => saved.rgba.extend_from_slice(&canvas[from * 4..to * 4]),
            }
        }
        Some(saved)
    }

    /// Puts back what [`Self::save`] kept (a frame disposed "to previous").
    pub fn restore(&mut self, saved: SavedPixels) {
        let clip = saved.clip;
        let width = self.size.0 as usize;
        let span = (clip.x1 - clip.x0) as usize;
        for (line, y) in (clip.y0..clip.y1).enumerate() {
            let from = y as usize * width + clip.x0 as usize;
            match &mut self.pixels {
                Pixels::Indexed { indexes, drawn, .. } => {
                    indexes[from..from + span]
                        .copy_from_slice(&saved.indexes[line * span..(line + 1) * span]);
                    for offset in 0..span {
                        let at = from + offset;
                        if saved.drawn[line * span + offset] {
                            drawn[at / 8] |= 1 << (at % 8);
                        } else {
                            drawn[at / 8] &= !(1 << (at % 8));
                        }
                    }
                }
                Pixels::Rgba(canvas) => canvas[from * 4..(from + span) * 4]
                    .copy_from_slice(&saved.rgba[line * span * 4..(line + 1) * span * 4]),
            }
        }
    }

    /// The canvas reduced to `target` (blue, green, red, alpha, as
    /// [`AreaReducer::finish`] gives it). `None` for a target larger than the canvas
    /// or memory not to be had.
    pub fn reduced(&self, target: (u32, u32)) -> Option<Vec<u8>> {
        if target == self.size {
            let total = usize::try_from(self.size.0)
                .ok()?
                .checked_mul(usize::try_from(self.size.1).ok()?)?;
            let bytes = total.checked_mul(4)?;
            let mut out = zeroed(bytes)?;
            let dst = out.as_chunks_mut::<4>().0;
            match &self.pixels {
                Pixels::Rgba(canvas) => {
                    for (d, &[r, g, b, a]) in dst.iter_mut().zip(canvas.as_chunks::<4>().0) {
                        *d = [b, g, r, a];
                    }
                }
                Pixels::Indexed {
                    indexes,
                    drawn,
                    palette,
                } => {
                    let mut lut = [[0u8; 4]; 256];
                    for (entry, &[r, g, b]) in lut.iter_mut().zip(palette.iter()) {
                        *entry = [b, g, r, 255];
                    }
                    let (dst_chunks, tail_dst) = dst.as_chunks_mut::<8>();
                    let (idx_chunks, tail_idx) = indexes.as_chunks::<8>();
                    for ((d8, i8), &mask) in dst_chunks.iter_mut().zip(idx_chunks).zip(drawn.iter())
                    {
                        if mask == 0 {
                            continue;
                        }
                        if mask == 0xFF {
                            for (d, &idx) in d8.iter_mut().zip(i8) {
                                *d = lut[usize::from(idx)];
                            }
                        } else {
                            for (bit, (d, &idx)) in d8.iter_mut().zip(i8).enumerate() {
                                if mask & (1 << bit) != 0 {
                                    *d = lut[usize::from(idx)];
                                }
                            }
                        }
                    }
                    if !tail_dst.is_empty() {
                        let mask = drawn[indexes.len() / 8];
                        for (bit, (d, &idx)) in tail_dst.iter_mut().zip(tail_idx).enumerate() {
                            if mask & (1 << bit) != 0 {
                                *d = lut[usize::from(idx)];
                            }
                        }
                    }
                }
            }
            return Some(out);
        }

        let mut reducer = AreaReducer::new(self.size, target, RowOrder::TopDown)?;
        let width = self.size.0 as usize;
        match &self.pixels {
            Pixels::Rgba(canvas) => {
                for line in canvas.chunks_exact(width * 4) {
                    reducer.push_row(line, Samples::Rgba);
                }
            }
            Pixels::Indexed {
                indexes,
                drawn,
                palette,
            } => {
                let mut lut = [[0u8; 4]; 256];
                for (entry, &[r, g, b]) in lut.iter_mut().zip(palette.iter()) {
                    *entry = [r, g, b, 255];
                }
                let mut row = zeroed(width * 4)?;
                for (y, line) in indexes.chunks_exact(width).enumerate() {
                    let row_start = y * width;
                    for (x, (pixel, &index)) in
                        row.as_chunks_mut::<4>().0.iter_mut().zip(line).enumerate()
                    {
                        let at = row_start + x;
                        *pixel = if drawn[at / 8] & (1 << (at % 8)) != 0 {
                            lut[usize::from(index)]
                        } else {
                            [0, 0, 0, 0]
                        };
                    }
                    reducer.push_row(&row, Samples::Rgba);
                }
            }
        }
        reducer.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    /// Red, green, blue.
    const PALETTE: [u8; 9] = [255, 0, 0, 0, 255, 0, 0, 0, 255];

    fn rect(left: u32, top: u32, width: u32, height: u32) -> FrameRect {
        FrameRect {
            left,
            top,
            width,
            height,
        }
    }

    /// The canvas, not reduced, as red, green, blue, alpha.
    fn pixels(canvas: &CompactCanvas) -> Vec<[u8; 4]> {
        canvas
            .reduced(canvas.size())
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[blue, green, red, alpha]| [*red, *green, *blue, *alpha])
            .collect()
    }

    fn fill_indexed(canvas: &mut CompactCanvas, at: FrameRect, index: u8, transparent: Option<u8>) {
        for row in 0..at.height {
            assert!(canvas.draw_indexed_row(
                at,
                row,
                &vec![index; at.width as usize],
                None,
                transparent
            ));
        }
    }

    #[test]
    fn an_indexed_canvas_holds_a_byte_and_a_bit_a_pixel() {
        assert_eq!(CanvasKind::Indexed.bytes((1920, 1080)), 1920 * 1080 * 9 / 8);
        assert_eq!(CanvasKind::Rgba.bytes((1920, 1080)), 1920 * 1080 * 4);
        let canvas = CompactCanvas::indexed((3, 3), &PALETTE).unwrap();
        assert_eq!(canvas.bytes(), 9 + 2);
        assert!(CompactCanvas::indexed((0, 3), &PALETTE).is_none());
        assert!(CompactCanvas::rgba((3, 0)).is_none());
    }

    #[test]
    fn an_indexed_canvas_starts_transparent_and_keeps_what_transparent_pixels_show() {
        let mut canvas = CompactCanvas::indexed((2, 2), &PALETTE).unwrap();
        assert_eq!(pixels(&canvas), [CLEAR; 4]);
        fill_indexed(&mut canvas, rect(0, 0, 2, 2), 0, None);
        fill_indexed(&mut canvas, rect(1, 0, 1, 2), 2, Some(2));
        assert_eq!(
            pixels(&canvas),
            [RED; 4],
            "the transparent index draws nothing"
        );
        fill_indexed(&mut canvas, rect(1, 1, 5, 5), 1, None);
        assert_eq!(pixels(&canvas)[3], [0, 255, 0, 255], "cut at the canvas");
    }

    #[test]
    fn a_local_palette_is_refused_by_an_indexed_canvas_and_drawn_by_an_rgba_one() {
        let mut indexed = CompactCanvas::indexed((1, 1), &PALETTE).unwrap();
        assert!(!indexed.draw_indexed_row(rect(0, 0, 1, 1), 0, &[0], Some(&PALETTE), None));
        let mut rgba = CompactCanvas::rgba((1, 1)).unwrap();
        assert!(rgba.draw_indexed_row(rect(0, 0, 1, 1), 0, &[2], Some(&PALETTE), None));
        assert_eq!(pixels(&rgba), [[0, 0, 255, 255]]);
        assert!(!rgba.draw_indexed_row(rect(0, 0, 1, 1), 0, &[2], None, None));
        assert!(!indexed.draw_rgba_row(rect(0, 0, 1, 1), 0, &RED, Blend::Over));
    }

    #[test]
    fn over_and_source_blend_as_apng_says() {
        let mut canvas = CompactCanvas::rgba((2, 1)).unwrap();
        assert!(canvas.draw_rgba_row(rect(0, 0, 2, 1), 0, &RED.repeat(2), Blend::Source));
        let half_blue = [0, 0, 255, 128];
        assert!(canvas.draw_rgba_row(rect(0, 0, 1, 1), 0, &half_blue, Blend::Over));
        assert!(canvas.draw_rgba_row(rect(1, 0, 1, 1), 0, &half_blue, Blend::Source));
        assert_eq!(pixels(&canvas), [[127, 0, 128, 255], half_blue]);
        assert!(canvas.draw_rgba_row(rect(0, 0, 1, 1), 0, &CLEAR, Blend::Over));
        assert_eq!(pixels(&canvas)[0], [127, 0, 128, 255], "nothing over it");
    }

    #[test]
    fn clear_and_restore_bring_back_transparency_and_what_was_saved() {
        for mut canvas in [
            CompactCanvas::indexed((3, 3), &PALETTE).unwrap(),
            CompactCanvas::rgba((3, 3)).unwrap(),
        ] {
            let palette = (canvas.kind() == CanvasKind::Rgba).then_some(&PALETTE[..]);
            for row in 0..3 {
                canvas.draw_indexed_row(rect(0, 0, 3, 3), row, &[0, 0, 0], palette, None);
            }
            let frame = rect(1, 1, 4, 4);
            let saved = canvas.save(frame).unwrap();
            for row in 0..4 {
                canvas.draw_indexed_row(frame, row, &[2; 4], palette, None);
            }
            canvas.clear(rect(0, 0, 1, 1));
            assert_eq!(pixels(&canvas)[0], CLEAR);
            assert_eq!(pixels(&canvas)[4], [0, 0, 255, 255]);
            canvas.restore(saved);
            assert_eq!(pixels(&canvas)[4], RED);
            assert_eq!(pixels(&canvas)[8], RED);
            assert!(
                canvas.save(rect(3, 0, 1, 1)).is_none(),
                "outside the canvas"
            );
        }
    }

    #[test]
    fn a_row_of_another_length_is_refused_and_rows_past_the_canvas_are_cut() {
        let mut canvas = CompactCanvas::rgba((2, 2)).unwrap();
        assert!(!canvas.draw_rgba_row(rect(0, 0, 2, 1), 0, &RED, Blend::Over));
        assert!(canvas.draw_rgba_row(rect(0, 1, 2, 3), 2, &RED.repeat(2), Blend::Over));
        assert_eq!(pixels(&canvas), [CLEAR; 4]);
    }

    #[test]
    fn half_transparent_pixels_blend_over_half_transparent_ones_by_their_alphas() {
        let mut canvas = CompactCanvas::rgba((2, 1)).unwrap();
        let below = [0, 120, 180, 128];
        assert!(canvas.draw_rgba_row(rect(0, 0, 2, 1), 0, &below.repeat(2), Blend::Source));
        let front = [240, 0, 60, 128];
        assert!(canvas.draw_rgba_row(rect(0, 0, 1, 1), 0, &front, Blend::Over));
        // Alpha 128/255 over 128/255 keeps 0.2500 of what is below: the pixel is
        // 0.7520 opaque (192 of 255), and its colour is the front's and the back's
        // weighted by 0.5020 and 0.2500, divided by that.
        assert_eq!(
            pixels(&canvas),
            [[160, 40, 100, 192], below],
            "the pixel beside it is untouched"
        );
    }

    #[test]
    fn a_rectangle_without_width_or_height_saves_nothing() {
        for mut canvas in [
            CompactCanvas::indexed((4, 4), &PALETTE).unwrap(),
            CompactCanvas::rgba((4, 4)).unwrap(),
        ] {
            assert!(canvas.save(rect(1, 1, 2, 2)).is_some());
            assert!(canvas.save(rect(1, 1, 0, 2)).is_none(), "no width");
            assert!(canvas.save(rect(1, 1, 2, 0)).is_none(), "no height");
            assert!(canvas.save(rect(0, 0, 4, 0)).is_none());
            assert!(
                canvas.save(rect(4, 1, 2, 2)).is_none(),
                "right of the canvas"
            );
            assert!(canvas.save(rect(1, 4, 2, 2)).is_none(), "below the canvas");
            // Nothing is changed by what is not saved.
            canvas.restore(canvas.save(rect(0, 0, 4, 4)).unwrap());
            assert_eq!(pixels(&canvas), [CLEAR; 16]);
        }
    }

    /// Eight colours, none alike.
    const SPECTRUM: [u8; 24] = [
        255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0, 0, 255, 255, 255, 0, 255, 255, 255, 255, 128,
        128, 128,
    ];
    /// The index no pixel of the pattern has: drawn, it shows nothing.
    const NOTHING: u8 = 200;

    /// The pattern of a 5 x 4 canvas: a colour for most pixels, and none for those
    /// with `(x + 2 y) % 4 == 1`, which stay undrawn.
    fn pattern_index(x: u32, y: u32) -> Option<u8> {
        ((x + 2 * y) % 4 != 1).then_some(((x * 3 + y * 5) % 8) as u8)
    }

    fn pattern_pixel(x: u32, y: u32) -> [u8; 4] {
        pattern_index(x, y).map_or(CLEAR, |index| {
            let colour = &SPECTRUM[index as usize * 3..index as usize * 3 + 3];
            [colour[0], colour[1], colour[2], 255]
        })
    }

    /// What the pattern shows, row by row.
    fn pattern() -> Vec<[u8; 4]> {
        (0..4)
            .flat_map(|y| (0..5).map(move |x| pattern_pixel(x, y)))
            .collect()
    }

    /// A 5 x 4 canvas of `kind` drawn with the pattern, and the palette to draw over it
    /// with (a canvas of indexes takes none).
    fn patterned(kind: CanvasKind) -> (CompactCanvas, Option<&'static [u8]>) {
        let (mut canvas, palette) = match kind {
            CanvasKind::Indexed => (CompactCanvas::indexed((5, 4), &SPECTRUM).unwrap(), None),
            CanvasKind::Rgba => (CompactCanvas::rgba((5, 4)).unwrap(), Some(&SPECTRUM[..])),
        };
        for y in 0..4 {
            let row: Vec<u8> = (0..5)
                .map(|x| pattern_index(x, y).unwrap_or(NOTHING))
                .collect();
            assert!(canvas.draw_indexed_row(rect(0, 0, 5, 4), y, &row, palette, Some(NOTHING)));
        }
        (canvas, palette)
    }

    /// `pixels` with those of `cols` and `rows` made transparent.
    fn blanked(
        mut pixels: Vec<[u8; 4]>,
        cols: std::ops::Range<usize>,
        rows: std::ops::Range<usize>,
    ) -> Vec<[u8; 4]> {
        for y in rows {
            for x in cols.clone() {
                pixels[y * 5 + x] = CLEAR;
            }
        }
        pixels
    }

    #[test]
    fn a_patterned_canvas_shows_every_pixel_it_was_drawn_with_or_none() {
        for kind in [CanvasKind::Indexed, CanvasKind::Rgba] {
            let (canvas, _) = patterned(kind);
            assert_eq!(pixels(&canvas), pattern(), "{kind:?}");
            assert!(
                pattern().contains(&CLEAR),
                "the pattern leaves pixels undrawn"
            );
        }
    }

    #[test]
    fn clearing_a_rectangle_makes_those_pixels_transparent_and_no_others() {
        for kind in [CanvasKind::Indexed, CanvasKind::Rgba] {
            let (mut canvas, _) = patterned(kind);
            canvas.clear(rect(2, 1, 2, 2));
            assert_eq!(
                pixels(&canvas),
                blanked(pattern(), 2..4, 1..3),
                "{kind:?}: inside the canvas"
            );
            // A rectangle that reaches past the right and bottom edges is cut.
            canvas.clear(rect(3, 2, 9, 9));
            assert_eq!(
                pixels(&canvas),
                blanked(blanked(pattern(), 2..4, 1..3), 3..5, 2..4),
                "{kind:?}: cut at the canvas"
            );
        }
    }

    /// What lies under a frame comes back as it was: colours where it was drawn,
    /// transparency where it was not, row by row.
    #[test]
    fn restoring_what_was_saved_puts_every_pixel_back_as_it_was() {
        for kind in [CanvasKind::Indexed, CanvasKind::Rgba] {
            let (mut canvas, palette) = patterned(kind);
            // Cut by the right and the bottom edge: 3 columns and 3 rows of it are
            // on the canvas, pixels 7 to 9, 12 to 14 and 17 to 19.
            let frame = rect(2, 1, 6, 6);
            let saved = canvas.save(frame).unwrap();
            for row in 0..6 {
                assert!(canvas.draw_indexed_row(frame, row, &[7; 6], palette, None));
            }
            let covered = pixels(&canvas);
            let grey = [128, 128, 128, 255];
            for (at, pixel) in covered.iter().enumerate() {
                let (x, y) = (at % 5, at / 5);
                let under = (2..5).contains(&x) && (1..4).contains(&y);
                assert_eq!(
                    *pixel,
                    if under { grey } else { pattern()[at] },
                    "{kind:?} {at}"
                );
            }
            canvas.restore(saved);
            assert_eq!(pixels(&canvas), pattern(), "{kind:?}");
        }
    }

    /// A rectangle cleared since it was saved comes back drawn where it was drawn.
    #[test]
    fn restoring_over_a_cleared_rectangle_brings_the_drawn_pixels_back() {
        for kind in [CanvasKind::Indexed, CanvasKind::Rgba] {
            let (mut canvas, _) = patterned(kind);
            let frame = rect(1, 1, 3, 3);
            let saved = canvas.save(frame).unwrap();
            canvas.clear(frame);
            assert_eq!(pixels(&canvas), blanked(pattern(), 1..4, 1..4), "{kind:?}");
            canvas.restore(saved);
            assert_eq!(pixels(&canvas), pattern(), "{kind:?}");
        }
    }

    #[test]
    fn indexed_identity_fast_path_handles_partial_masks_all_drawn_and_tail_pixels() {
        // 13x5 = 65 pixels (8 full 8-pixel chunks + 1 tail pixel) with all-clear,
        // all-drawn (0xFF), partial bitmasks, and an out-of-palette index (9).
        let mut indexed = CompactCanvas::indexed((13, 5), &PALETTE).unwrap();
        let mut rgba = CompactCanvas::rgba((13, 5)).unwrap();
        let full = rect(0, 0, 13, 5);
        for y in 0..5u32 {
            let row: Vec<u8> = match y {
                0 => vec![0; 13],                                 // transparent (0) -> all clear
                1 => vec![1; 13],                                 // all drawn (0xFF chunks)
                2 => (0..13).map(|x| (x % 3) as u8).collect(),    // partial mask (0 skipped)
                3 => vec![2, 2, 9, 1, 0, 2, 1, 2, 1, 2, 9, 1, 2], // includes out-of-palette 9
                _ => vec![1; 13],                                 // hits tail pixel #64
            };
            assert!(indexed.draw_indexed_row(full, y, &row, None, Some(0)));
            assert!(rgba.draw_indexed_row(full, y, &row, Some(&PALETTE), Some(0)));
        }
        assert_eq!(
            indexed.reduced((13, 5)).unwrap(),
            rgba.reduced((13, 5)).unwrap()
        );
    }
}
