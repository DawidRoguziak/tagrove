//! A picture that is over what the adapter may hold is shown reduced instead of not
//! at all (ADR 0050): the rules of that reduction, without a GUI and without a
//! decoder.
//!
//! - [`DecodeBudget`] is what the adapter may hold for one picture, and the size a
//!   larger one is reduced to ([`DecodeBudget::reduced_size`],
//!   [`DecodeBudget::jpeg_denominator`]).
//! - [`decode_plan`] and [`file_plan`] say what happens to a file: decoded whole,
//!   its first frame only, reduced while it is decoded, or refused; and whether its
//!   file is read into memory or decoded as it is read.
//! - [`AreaReducer`] is the reduction itself: an area (box) filter over rows that
//!   arrive one at a time, so that neither the adapter nor this module ever holds
//!   the picture at its full size.
//!
//! The adapter does the I/O and drives the decoders
//! (`media_tagger_gpui::media::reduce`).

use super::media::{
    probe_dimensions, sniff_format, DecodeRefusal, PictureFormat, MAX_DECODED_PIXELS, MAX_SIDE,
    MAX_SOURCE_BYTES,
};

/// The longest side of a picture that is decoded at all, reduced or not: what a
/// JPEG or a GIF can declare. It bounds the one row of samples a streaming decoder
/// and the reducer hold (a row of 65,535 pixels with 16-bit RGBA samples is half a
/// mebibyte).
pub const MAX_STREAMED_SIDE: u32 = 65_535;

/// The largest file that is decoded as it is read. The file is never in memory, so
/// this bounds the time a decode takes, not what it holds.
pub const MAX_STREAMED_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// How many bytes of a file the adapter reads before it decides how to load it:
/// enough for the header of every format, and for the frame header of a JPEG
/// behind an EXIF block and a colour profile of ordinary size. A JPEG whose frame
/// header lies further in is read whole and decided on then.
pub const HEAD_BYTES: usize = 64 * 1024;

/// What the adapter may hold for one picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeBudget {
    /// The longest side: the largest texture a common GPU accepts.
    pub max_side: u32,
    /// The most pixels, over all the frames the decoder keeps: four bytes each in
    /// memory and four more in the window's texture.
    pub max_pixels: u64,
}

impl DecodeBudget {
    /// The budget of the lightbox ([`MAX_SIDE`], [`MAX_DECODED_PIXELS`]).
    pub const LIGHTBOX: Self = Self {
        max_side: MAX_SIDE,
        max_pixels: MAX_DECODED_PIXELS,
    };

    /// Whether `frames` frames of this size are within the budget.
    pub fn holds(&self, width: u32, height: u32, frames: u64) -> bool {
        let pixels = (u64::from(width) * u64::from(height)).saturating_mul(frames.max(1));
        width <= self.max_side && height <= self.max_side && pixels <= self.max_pixels
    }

    /// The size a picture is reduced to: the largest one of its proportions that
    /// the budget holds, and its own size when that already is. A side never
    /// becomes zero, so a very long and thin picture loses its proportions; it is
    /// drawn into the rectangle of its real size all the same. `None` for a picture
    /// without pixels or a budget that holds none.
    pub fn reduced_size(&self, width: u32, height: u32) -> Option<(u32, u32)> {
        if width == 0 || height == 0 || self.max_side == 0 || self.max_pixels == 0 {
            return None;
        }
        if self.holds(width, height, 1) {
            return Some((width, height));
        }
        let (source_width, source_height) = (f64::from(width), f64::from(height));
        let side = f64::from(self.max_side);
        let scale = (side / source_width)
            .min(side / source_height)
            .min((self.max_pixels as f64 / (source_width * source_height)).sqrt())
            .min(1.0);
        let fit = |length: u32| ((f64::from(length) * scale).floor() as u32).clamp(1, length);
        let (mut reduced_width, mut reduced_height) = (fit(width), fit(height));
        // A side that was held at one pixel, or the rounding of the square root,
        // may leave the product a little over: take it off the longer side.
        while !self.holds(reduced_width, reduced_height, 1) {
            if reduced_width >= reduced_height && reduced_width > 1 {
                reduced_width = (self.max_pixels / u64::from(reduced_height))
                    .min(u64::from(reduced_width - 1))
                    .min(u64::from(self.max_side)) as u32;
            } else if reduced_height > 1 {
                reduced_height = (self.max_pixels / u64::from(reduced_width))
                    .min(u64::from(reduced_height - 1))
                    .min(u64::from(self.max_side)) as u32;
            } else {
                return None;
            }
            if reduced_width == 0 || reduced_height == 0 {
                return None;
            }
        }
        Some((reduced_width, reduced_height))
    }

    /// The denominator of the scale a JPEG is decoded at: the smallest of 1, 2, 4
    /// and 8 at which the budget holds it. A JPEG decoder reduces by these while it
    /// transforms a block, which costs nothing and filters properly; it has no
    /// other scale. `None` when an eighth is still too large.
    pub fn jpeg_denominator(&self, width: u32, height: u32) -> Option<u32> {
        [1, 2, 4, 8].into_iter().find(|denominator| {
            width > 0
                && height > 0
                && self.holds(
                    width.div_ceil(*denominator),
                    height.div_ceil(*denominator),
                    1,
                )
        })
    }
}

/// How a picture over the budget is reduced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reduction {
    /// Its rows come out of the decoder one at a time and go through an
    /// [`AreaReducer`] to [`DecodeBudget::reduced_size`] (PNG, BMP, the first
    /// frame of a GIF).
    Rows,
    /// The decoder itself decodes it at [`DecodeBudget::jpeg_denominator`] (JPEG).
    Scaled,
}

impl PictureFormat {
    /// How a picture of this format is decoded without holding it at its full
    /// size. A WebP has no such decoder: its frame is decoded as one buffer.
    pub const fn reduction(self) -> Option<Reduction> {
        match self {
            Self::Png | Self::Bmp | Self::Gif => Some(Reduction::Rows),
            Self::Jpeg => Some(Reduction::Scaled),
            Self::Webp => None,
        }
    }
}

/// What the adapter does with the bytes of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodePlan {
    /// Within the budget: decoded as it is.
    Whole,
    /// An animation whose frames together are over the budget and whose canvas is
    /// within it: its first frame is decoded alone, which is what the stage draws
    /// of an animation anyway.
    FirstFrame,
    /// Over the budget: reduced while it is decoded.
    Reduce(Reduction),
    Refused(DecodeRefusal),
}

/// What happens to a picture of `format` with `frames` frames (an animated WebP
/// has several; the first frame of a GIF is one, and [`gif_plan`] also counts the
/// size that frame declares for itself). `dimensions` are those the picture
/// declares. For bytes that are about to be decoded they are the ones the decoder
/// itself read from them, so that the plan and the decode cannot read two different
/// headers out of one file. Only [`file_plan`], which sees no more than the start
/// of a file, takes them from [`probe_dimensions`] and may have none: such a file
/// is read whole and planned again with all its bytes.
pub fn decode_plan(
    format: PictureFormat,
    dimensions: Option<(u32, u32)>,
    frames: u64,
    budget: &DecodeBudget,
) -> DecodePlan {
    let Some((width, height)) = dimensions else {
        return DecodePlan::Whole;
    };
    if width == 0 || height == 0 {
        return DecodePlan::Refused(DecodeRefusal::Empty);
    }
    if budget.holds(width, height, frames) {
        return DecodePlan::Whole;
    }
    if frames > 1 && budget.holds(width, height, 1) {
        return DecodePlan::FirstFrame;
    }
    if width > MAX_STREAMED_SIDE || height > MAX_STREAMED_SIDE {
        return DecodePlan::Refused(DecodeRefusal::PictureTooLarge);
    }
    match format.reduction() {
        Some(Reduction::Scaled) if budget.jpeg_denominator(width, height).is_none() => {
            DecodePlan::Refused(DecodeRefusal::PictureTooLarge)
        }
        Some(reduction) => DecodePlan::Reduce(reduction),
        None => DecodePlan::Refused(DecodeRefusal::NoBoundedDecode),
    }
}

/// What happens to the first frame of a GIF, which is all the stage shows of one.
/// `screen` is its logical screen and `frame` the size its first image descriptor
/// declares, both as the decoder that would decode it whole reads them.
///
/// That decoder allocates the frame at the size its descriptor declares before it
/// reads a pixel of it, whatever the screen, and a descriptor declares up to 65,535
/// a side: four bytes a pixel for the frame and one more for its colour indices,
/// beside two pictures of the screen. So a frame the budget does not hold is not
/// given to it. Such a frame is decoded row by row, where it is cut to the screen as
/// the whole decode would cut it and nothing of its declared size is held but one
/// row; a file that does not hold the rows it declares ends as a failed decode. A
/// frame without pixels allocates nothing and is left to the decoder, as before.
pub fn gif_plan(screen: (u32, u32), frame: (u32, u32), budget: &DecodeBudget) -> DecodePlan {
    let allocated = u64::from(frame.0) * u64::from(frame.1) > 0;
    match decode_plan(PictureFormat::Gif, Some(screen), 1, budget) {
        DecodePlan::Whole if allocated && !budget.holds(frame.0, frame.1, 1) => {
            DecodePlan::Reduce(Reduction::Rows)
        }
        plan => plan,
    }
}

/// The two limits on the size of a file. One that is read into memory holds at
/// most `read` bytes, as before; one that is decoded as it is read may have
/// `stream`, because nothing of it is held but the decoder's window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileLimits {
    pub read: u64,
    pub stream: u64,
}

impl FileLimits {
    /// Those of the lightbox: 512 MiB ([`MAX_SOURCE_BYTES`]) and 4 GiB
    /// ([`MAX_STREAMED_BYTES`]).
    pub const LIGHTBOX: Self = Self {
        read: MAX_SOURCE_BYTES,
        stream: MAX_STREAMED_BYTES,
    };
}

/// How the adapter loads a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePlan {
    /// Read into memory, at most [`FileLimits::read`], and decided on again with
    /// all its bytes ([`decode_plan`]).
    Read,
    /// Decoded as it is read, never in memory: a picture that is reduced, and one
    /// whose file is too large to read but whose format can be decoded in rows.
    Stream(Reduction),
    Refused(DecodeRefusal),
}

/// How a file of `file_bytes` bytes that starts with `head` (its first
/// [`HEAD_BYTES`], or all of it) is loaded.
pub fn file_plan(
    head: &[u8],
    file_bytes: u64,
    budget: &DecodeBudget,
    limits: &FileLimits,
) -> FilePlan {
    let Some(format) = sniff_format(head) else {
        return FilePlan::Refused(DecodeRefusal::UnknownFormat);
    };
    let dimensions = probe_dimensions(head);
    let stream = |reduction| {
        if file_bytes > limits.stream {
            FilePlan::Refused(DecodeRefusal::SourceTooLarge)
        } else {
            FilePlan::Stream(reduction)
        }
    };
    // The frames of an animated WebP are counted once all of it is read.
    match decode_plan(format, dimensions, 1, budget) {
        DecodePlan::Refused(refusal) => FilePlan::Refused(refusal),
        DecodePlan::Reduce(reduction) => stream(reduction),
        DecodePlan::Whole | DecodePlan::FirstFrame if file_bytes <= limits.read => FilePlan::Read,
        DecodePlan::Whole | DecodePlan::FirstFrame => match (dimensions, format.reduction()) {
            (Some(_), Some(reduction)) => stream(reduction),
            _ => FilePlan::Refused(DecodeRefusal::SourceTooLarge),
        },
    }
}

/// How a file stores its picture, which its decoder knows once it has read the
/// headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coding {
    /// Row after row, each once: a PNG or a GIF frame that is not interlaced, a
    /// sequential JPEG, an uncompressed BMP.
    Sequential,
    /// In passes over the whole picture (an Adam7 PNG, an interlaced GIF frame, a
    /// progressive or lossless JPEG): its decoder holds all of it until the last
    /// pass.
    Passes,
    /// Samples the reduced decode does not convert: a CMYK or 16-bit JPEG, a BMP
    /// that is compressed, palettised or has bit fields.
    OtherSamples,
}

/// Whether a picture of this coding is not decoded on the reduced path: only one
/// whose rows come once and in order has a decode that holds a bounded part of it.
pub fn reduction_refusal(coding: Coding) -> Option<DecodeRefusal> {
    match coding {
        Coding::Sequential => None,
        Coding::Passes | Coding::OtherSamples => Some(DecodeRefusal::NoBoundedDecode),
    }
}

/// The samples of one pixel in a row given to an [`AreaReducer`], in the order a
/// decoder writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Samples {
    Gray,
    GrayAlpha,
    Rgb,
    Rgba,
    /// A 24-bit BMP.
    Bgr,
    /// A 32-bit BMP without an alpha mask: the fourth byte means nothing.
    Bgrx,
}

impl Samples {
    /// Bytes per pixel.
    pub const fn bytes(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::GrayAlpha => 2,
            Self::Rgb | Self::Bgr => 3,
            Self::Rgba | Self::Bgrx => 4,
        }
    }
}

/// The order in which the rows of the source arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowOrder {
    TopDown,
    /// A BMP stores its last row first.
    BottomUp,
}

/// Exact unsigned division `n / d` for `d in [2, 2^55)` and `0 <= n < 256 * d`
/// using one 64x64->128-bit high multiply and one shift (no `DIV` instruction).
/// Falls back to hardware division outside that range.
#[derive(Clone, Copy)]
struct FastDiv {
    divisor: u64,
    mul: u64,
    shift: u32,
}

impl FastDiv {
    fn new(divisor: u64) -> Self {
        if (2..(1u64 << 55)).contains(&divisor) {
            if divisor.is_power_of_two() {
                Self {
                    divisor,
                    mul: 1u64 << 63,
                    shift: divisor.trailing_zeros() - 1,
                }
            } else {
                let k = divisor.ilog2();
                let mul = (1u128 << (64 + k)).div_ceil(u128::from(divisor)) as u64;
                Self {
                    divisor,
                    mul,
                    shift: k,
                }
            }
        } else {
            Self {
                divisor,
                mul: 0,
                shift: 0,
            }
        }
    }

    #[inline(always)]
    fn div(self, n: u64) -> u64 {
        if self.mul != 0 {
            (((u128::from(n) * u128::from(self.mul)) >> 64) as u64) >> self.shift
        } else {
            n / self.divisor
        }
    }
}

/// Reduces a picture whose rows arrive one at a time, with an area filter: every
/// pixel of the result is the mean of the source pixels it covers, each weighted
/// by the part of it that lies inside (a box filter with exact, fractional edges;
/// no source pixel is skipped, as nearest-neighbour sampling would). Colours are
/// averaged weighted by their alpha, so a transparent pixel does not bleed its
/// colour into its neighbours, and in their encoded (sRGB) values, as a browser and
/// the GPU average them. A transparent pixel keeps a weight of one against the
/// 65,281 of an opaque one ([`color_weight`]): where nothing but transparent pixels
/// is covered, the result has their mean colour instead of black, which the GPU
/// would blend into the edge of what is opaque beside it; and a picture that is
/// not reduced at all comes out as it went in.
///
/// It holds the result (four bytes a pixel: blue, green, red, alpha, not
/// premultiplied, which is what the adapter's texture takes) and at most two rows
/// of sums, whatever the height of the source (and zero sum buffers when
/// `source == target`).
pub struct AreaReducer {
    source: (u32, u32),
    target: (u32, u32),
    order: RowOrder,
    /// True while every pushed row has been opaque (`Gray`, `Rgb`, `Bgr`, `Bgrx`),
    /// allowing 3-lane sums without per-pixel alpha weighting. Flips lazily to
    /// 5-lane alpha mode if an alpha row arrives.
    opaque: bool,
    /// Precomputed fixed-point reciprocal for `source.0 * source.1`.
    weight_div: FastDiv,
    /// Precomputed fixed-point reciprocal for `OPAQUE_COLOR_WEIGHT * source.0 * source.1`.
    opaque_div: FastDiv,
    /// The sums of the source row being pushed: 3 lanes `[B, G, R]` in opaque mode
    /// or 5 lanes `[B*w, G*w, R*w, w, A]` in alpha mode. Empty when `source == target`.
    line: Vec<u64>,
    /// The same, summed over the source rows of the result row being filled and
    /// weighted by the covered height. Empty when `source == target`.
    sums: Vec<u64>,
    /// What is left to fill of the result row, in units of which a source row has
    /// `target.1` and a result row `source.1`.
    room: u64,
    pushed: u32,
    filled: u32,
    pixels: Vec<u8>,
}

impl AreaReducer {
    /// A reducer from `source` to `target` pixels. `None` when a side is zero, the
    /// target is larger than the source in a direction, or the memory of the
    /// result is not to be had.
    pub fn new(source: (u32, u32), target: (u32, u32), order: RowOrder) -> Option<Self> {
        let within = |target: u32, source: u32| target > 0 && target <= source;
        if !within(target.0, source.0) || !within(target.1, source.1) {
            return None;
        }
        let width = usize::try_from(target.0).ok()?;
        let bytes = width
            .checked_mul(4)?
            .checked_mul(usize::try_from(target.1).ok()?)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(bytes).ok()?;
        pixels.resize(bytes, 0);

        let identity = source == target;
        let (line, sums) = if identity {
            (Vec::new(), Vec::new())
        } else {
            let row = width.checked_mul(OPAQUE_SUMS)?;
            (vec![0; row], vec![0; row])
        };
        let weight = u64::from(source.0) * u64::from(source.1);
        let opaque_weight = weight.saturating_mul(OPAQUE_COLOR_WEIGHT);

        Some(Self {
            source,
            target,
            order,
            opaque: true,
            weight_div: FastDiv::new(weight),
            opaque_div: FastDiv::new(opaque_weight),
            line,
            sums,
            room: u64::from(source.1),
            pushed: 0,
            filled: 0,
            pixels,
        })
    }

    /// The size of the result.
    pub fn target(&self) -> (u32, u32) {
        self.target
    }

    /// How many rows of the source are still to be pushed.
    pub fn rows_left(&self) -> u32 {
        self.source.1 - self.pushed
    }

    /// Promotes 3-lane opaque scratch buffers to 5-lane alpha-weighted buffers if an
    /// alpha row arrives.
    fn switch_to_alpha_mode(&mut self) {
        let width = self.target.0 as usize;
        let mut new_sums = vec![0u64; width * SUMS];
        if self.pushed > 0 {
            let filled_height = u64::from(self.source.1) - self.room;
            let row_area = u64::from(self.source.0) * filled_height;
            let color_w = row_area * OPAQUE_COLOR_WEIGHT;
            let alpha_sum = row_area * 255;
            for (dst, src) in new_sums
                .as_chunks_mut::<SUMS>()
                .0
                .iter_mut()
                .zip(self.sums.as_chunks::<OPAQUE_SUMS>().0)
            {
                dst[0] = src[0] * OPAQUE_COLOR_WEIGHT;
                dst[1] = src[1] * OPAQUE_COLOR_WEIGHT;
                dst[2] = src[2] * OPAQUE_COLOR_WEIGHT;
                dst[3] = color_w;
                dst[4] = alpha_sum;
            }
        }
        self.line.resize(width * SUMS, 0);
        self.sums = new_sums;
        self.opaque = false;
    }

    /// Takes the next row of the source: `source.0` pixels of `samples`. `false`,
    /// and nothing is taken, when the row has another length or every row was
    /// pushed already.
    pub fn push_row(&mut self, row: &[u8], samples: Samples) -> bool {
        let width = self.source.0 as usize;
        if self.pushed >= self.source.1 || row.len() != width * samples.bytes() {
            return false;
        }

        // 1:1 identity fast path: direct BGRA swizzle with zero reducer math.
        if self.source == self.target {
            let out_row = match self.order {
                RowOrder::TopDown => self.pushed,
                RowOrder::BottomUp => self.target.1 - 1 - self.pushed,
            } as usize;
            let stride = width * 4;
            let out = &mut self.pixels[out_row * stride..(out_row + 1) * stride];
            swizzle_row_to_bgra(row, samples, out);
            self.pushed += 1;
            self.filled += 1;
            return true;
        }

        let row_is_opaque = matches!(
            samples,
            Samples::Gray | Samples::Rgb | Samples::Bgr | Samples::Bgrx
        );
        if self.opaque && !row_is_opaque {
            self.switch_to_alpha_mode();
        }

        let (source_width, target_width) = (u64::from(self.source.0), u64::from(self.target.0));
        if self.opaque {
            let line = &mut self.line;
            match samples {
                Samples::Gray => spread_opaque(
                    line,
                    source_width,
                    target_width,
                    row.iter().map(|&gray| [gray, gray, gray]),
                ),
                Samples::Rgb => spread_opaque(
                    line,
                    source_width,
                    target_width,
                    row.as_chunks::<3>()
                        .0
                        .iter()
                        .map(|&[red, green, blue]| [blue, green, red]),
                ),
                Samples::Bgr => spread_opaque(
                    line,
                    source_width,
                    target_width,
                    row.as_chunks::<3>()
                        .0
                        .iter()
                        .map(|&[blue, green, red]| [blue, green, red]),
                ),
                Samples::Bgrx => spread_opaque(
                    line,
                    source_width,
                    target_width,
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&[blue, green, red, _]| [blue, green, red]),
                ),
                Samples::GrayAlpha | Samples::Rgba => unreachable!(),
            }
        } else {
            let line = &mut self.line;
            match samples {
                Samples::Gray => spread_alpha(
                    line,
                    source_width,
                    target_width,
                    row.iter().map(|&gray| [gray, gray, gray, 255]),
                ),
                Samples::GrayAlpha => spread_alpha(
                    line,
                    source_width,
                    target_width,
                    row.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&[gray, alpha]| [gray, gray, gray, alpha]),
                ),
                Samples::Rgb => spread_alpha(
                    line,
                    source_width,
                    target_width,
                    row.as_chunks::<3>()
                        .0
                        .iter()
                        .map(|&[red, green, blue]| [blue, green, red, 255]),
                ),
                Samples::Rgba => spread_alpha(
                    line,
                    source_width,
                    target_width,
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&[red, green, blue, alpha]| [blue, green, red, alpha]),
                ),
                Samples::Bgr => spread_alpha(
                    line,
                    source_width,
                    target_width,
                    row.as_chunks::<3>()
                        .0
                        .iter()
                        .map(|&[blue, green, red]| [blue, green, red, 255]),
                ),
                Samples::Bgrx => spread_alpha(
                    line,
                    source_width,
                    target_width,
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&[blue, green, red, _]| [blue, green, red, 255]),
                ),
            }
        }

        // A source row is as tall as `target.1` units and a result row as
        // `source.1`: the row fills what is left of the result row and the rest of
        // it, if any, starts the next one.
        let height = u64::from(self.target.1);
        let first = self.room.min(height);
        for (sum, &value) in self.sums.iter_mut().zip(&self.line) {
            *sum += value * first;
        }
        self.room -= first;
        if self.room == 0 {
            if self.opaque {
                self.fill_row_opaque();
            } else {
                self.fill_row_alpha();
            }
            self.room = u64::from(self.source.1);
            let rest = height - first;
            if rest > 0 {
                for (sum, &value) in self.sums.iter_mut().zip(&self.line) {
                    *sum = value * rest;
                }
                self.room -= rest;
            }
        }
        self.pushed += 1;
        true
    }

    /// Writes the result row for an opaque image using division-free fixed-point scaling.
    fn fill_row_opaque(&mut self) {
        let row = match self.order {
            RowOrder::TopDown => self.filled,
            RowOrder::BottomUp => self.target.1 - 1 - self.filled,
        } as usize;
        let width = self.target.0 as usize * 4;
        let half_weight = (u64::from(self.source.0) * u64::from(self.source.1)) / 2;
        let weight_div = self.weight_div;
        let out = &mut self.pixels[row * width..(row + 1) * width];
        let pixels = out.as_chunks_mut::<4>().0.iter_mut();
        for (pixel, sums) in pixels.zip(self.sums.as_chunks_mut::<OPAQUE_SUMS>().0) {
            pixel[0] = weight_div.div(sums[0] + half_weight) as u8;
            pixel[1] = weight_div.div(sums[1] + half_weight) as u8;
            pixel[2] = weight_div.div(sums[2] + half_weight) as u8;
            pixel[3] = 255;
            *sums = [0; OPAQUE_SUMS];
        }
        self.filled += 1;
    }

    /// Writes the result row whose alpha-weighted sums are complete and clears them.
    fn fill_row_alpha(&mut self) {
        let row = match self.order {
            RowOrder::TopDown => self.filled,
            RowOrder::BottomUp => self.target.1 - 1 - self.filled,
        } as usize;
        let width = self.target.0 as usize * 4;
        let weight = u64::from(self.source.0) * u64::from(self.source.1);
        let half_weight = weight / 2;
        let weight_div = self.weight_div;
        let opaque_weight = weight.checked_mul(OPAQUE_COLOR_WEIGHT);
        let half_opaque_weight = opaque_weight.map_or(0, |w| w / 2);
        let opaque_div = self.opaque_div;
        let out = &mut self.pixels[row * width..(row + 1) * width];
        let pixels = out.as_chunks_mut::<4>().0.iter_mut();
        for (pixel, sums) in pixels.zip(self.sums.as_chunks_mut::<SUMS>().0) {
            // Never zero: every source pixel weighs at least one.
            let colors = sums[3];
            if opaque_weight == Some(colors) {
                pixel[0] = opaque_div.div(sums[0] + half_opaque_weight) as u8;
                pixel[1] = opaque_div.div(sums[1] + half_opaque_weight) as u8;
                pixel[2] = opaque_div.div(sums[2] + half_opaque_weight) as u8;
                pixel[3] = 255;
            } else {
                let half_colors = colors / 2;
                pixel[0] = ((sums[0] + half_colors) / colors) as u8;
                pixel[1] = ((sums[1] + half_colors) / colors) as u8;
                pixel[2] = ((sums[2] + half_colors) / colors) as u8;
                pixel[3] = weight_div.div(sums[4] + half_weight) as u8;
            }
            *sums = [0; SUMS];
        }
        self.filled += 1;
    }

    /// The reduced picture: `target.0 * target.1` pixels of blue, green, red and
    /// alpha, top row first. `None` unless every row of the source was pushed.
    pub fn finish(self) -> Option<Vec<u8>> {
        (self.pushed == self.source.1 && self.filled == self.target.1).then_some(self.pixels)
    }
}

/// The sums kept per result pixel in opaque mode: blue, green, red.
const OPAQUE_SUMS: usize = 3;

/// The sums kept per result pixel in alpha mode: three colours, their weight, alpha.
const SUMS: usize = 5;

/// Colour weight of an opaque (`alpha == 255`) pixel: `255 * 256 + 1 = 65_281`.
const OPAQUE_COLOR_WEIGHT: u64 = 255 * 256 + 1;

/// The weight of a pixel's colour in a mean: its alpha, and one more so that a
/// transparent pixel still has a colour where nothing else has one.
#[inline(always)]
fn color_weight(alpha: u8) -> u64 {
    u64::from(alpha) * 256 + 1
}

/// Converts one source row of `samples` directly into BGRA without scaling.
fn swizzle_row_to_bgra(row: &[u8], samples: Samples, out: &mut [u8]) {
    let dst = out.as_chunks_mut::<4>().0;
    match samples {
        Samples::Gray => {
            for (d, &g) in dst.iter_mut().zip(row) {
                *d = [g, g, g, 255];
            }
        }
        Samples::GrayAlpha => {
            for (d, &[g, a]) in dst.iter_mut().zip(row.as_chunks::<2>().0) {
                *d = [g, g, g, a];
            }
        }
        Samples::Rgb => {
            for (d, &[r, g, b]) in dst.iter_mut().zip(row.as_chunks::<3>().0) {
                *d = [b, g, r, 255];
            }
        }
        Samples::Rgba => {
            for (d, &[r, g, b, a]) in dst.iter_mut().zip(row.as_chunks::<4>().0) {
                *d = [b, g, r, a];
            }
        }
        Samples::Bgr => {
            for (d, &[b, g, r]) in dst.iter_mut().zip(row.as_chunks::<3>().0) {
                *d = [b, g, r, 255];
            }
        }
        Samples::Bgrx => {
            for (d, &[b, g, r, _]) in dst.iter_mut().zip(row.as_chunks::<4>().0) {
                *d = [b, g, r, 255];
            }
        }
    }
}

/// Adds the opaque pixels of a source row (`[blue, green, red]`) into `line` (3 lanes
/// per output pixel), overwriting every entry sequentially without needing a zero fill.
fn spread_opaque(
    line: &mut [u64],
    source_width: u64,
    target_width: u64,
    pixels: impl Iterator<Item = [u8; 3]>,
) {
    let out = line.as_chunks_mut::<OPAQUE_SUMS>().0;
    let mut at = 0usize;
    let mut room = source_width;
    let (mut acc0, mut acc1, mut acc2) = (0u64, 0u64, 0u64);
    for [blue, green, red] in pixels {
        let (b, g, r) = (u64::from(blue), u64::from(green), u64::from(red));
        if room > target_width {
            acc0 += b * target_width;
            acc1 += g * target_width;
            acc2 += r * target_width;
            room -= target_width;
        } else {
            let first = room;
            out[at] = [acc0 + b * first, acc1 + g * first, acc2 + r * first];
            at += 1;
            let rest = target_width - first;
            acc0 = b * rest;
            acc1 = g * rest;
            acc2 = r * rest;
            room = source_width - rest;
        }
    }
}

/// Adds the pixels of a source row (`[blue, green, red, alpha]`) into `line` (5 lanes
/// per output pixel), overwriting every entry sequentially without needing a zero fill.
fn spread_alpha(
    line: &mut [u64],
    source_width: u64,
    target_width: u64,
    pixels: impl Iterator<Item = [u8; 4]>,
) {
    let out = line.as_chunks_mut::<SUMS>().0;
    let mut at = 0usize;
    let mut room = source_width;
    let (mut acc0, mut acc1, mut acc2, mut acc3, mut acc4) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for [blue, green, red, alpha] in pixels {
        let weight = color_weight(alpha);
        let w0 = u64::from(blue) * weight;
        let w1 = u64::from(green) * weight;
        let w2 = u64::from(red) * weight;
        let w4 = u64::from(alpha);
        if room > target_width {
            acc0 += w0 * target_width;
            acc1 += w1 * target_width;
            acc2 += w2 * target_width;
            acc3 += weight * target_width;
            acc4 += w4 * target_width;
            room -= target_width;
        } else {
            let first = room;
            out[at] = [
                acc0 + w0 * first,
                acc1 + w1 * first,
                acc2 + w2 * first,
                acc3 + weight * first,
                acc4 + w4 * first,
            ];
            at += 1;
            let rest = target_width - first;
            acc0 = w0 * rest;
            acc1 = w1 * rest;
            acc2 = w2 * rest;
            acc3 = weight * rest;
            acc4 = w4 * rest;
            room = source_width - rest;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: DecodeBudget = DecodeBudget {
        max_side: 64,
        max_pixels: 1024,
    };

    fn reduce(
        source: (u32, u32),
        target: (u32, u32),
        samples: Samples,
        order: RowOrder,
        pixels: &[u8],
    ) -> Vec<u8> {
        let mut reducer = AreaReducer::new(source, target, order).expect("a reducer");
        assert_eq!(reducer.target(), target);
        for row in pixels.chunks_exact(source.0 as usize * samples.bytes()) {
            assert!(reducer.push_row(row, samples));
        }
        assert_eq!(reducer.rows_left(), 0);
        reducer.finish().expect("every row was pushed")
    }

    #[test]
    fn fast_div_matches_exact_integer_division_across_edge_divisors() {
        let divisors = [
            1u64,
            2,
            3,
            4,
            5,
            7,
            8,
            15,
            16,
            17,
            255,
            256,
            257,
            1_000,
            65_281,
            4096 * 4096,
            20_000 * 20_000,
            20_000 * 20_000 * OPAQUE_COLOR_WEIGHT,
            65_535 * 65_535,
            65_535 * 65_535 * OPAQUE_COLOR_WEIGHT,
        ];
        for d in divisors {
            let fd = FastDiv::new(d);
            let half = d / 2;
            for q in [0u64, 1, 2, 127, 128, 254, 255] {
                for r in [
                    0,
                    1,
                    half.saturating_sub(1),
                    half,
                    (half + 1).min(d - 1),
                    d - 1,
                ] {
                    if r >= d {
                        continue;
                    }
                    let n = q * d + r;
                    assert_eq!(fd.div(n), n / d, "d={d} q={q} r={r} n={n}");
                }
            }
        }
    }

    fn reference_reduce(
        source: (u32, u32),
        target: (u32, u32),
        order: RowOrder,
        rows: &[(&[u8], Samples)],
    ) -> Vec<u8> {
        let (sw, sh) = (u64::from(source.0), u64::from(source.1));
        let (tw, th) = (u64::from(target.0), u64::from(target.1));
        let mut sums = vec![[0u64; 5]; target.0 as usize];
        let mut pixels = vec![0u8; target.0 as usize * target.1 as usize * 4];
        let mut room_y = sh;
        let mut filled = 0u32;
        let weight = sw * sh;
        for &(row, samples) in rows {
            let mut line = vec![[0u64; 5]; target.0 as usize];
            let mut at = 0usize;
            let mut room_x = sw;
            for x in 0..source.0 as usize {
                let [b, g, r, a] = match samples {
                    Samples::Gray => {
                        let v = row[x];
                        [v, v, v, 255]
                    }
                    Samples::GrayAlpha => {
                        let v = row[x * 2];
                        [v, v, v, row[x * 2 + 1]]
                    }
                    Samples::Rgb => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255],
                    Samples::Rgba => [row[x * 4 + 2], row[x * 4 + 1], row[x * 4], row[x * 4 + 3]],
                    Samples::Bgr => [row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255],
                    Samples::Bgrx => [row[x * 4], row[x * 4 + 1], row[x * 4 + 2], 255],
                };
                let w = color_weight(a);
                let vals = [
                    u64::from(b) * w,
                    u64::from(g) * w,
                    u64::from(r) * w,
                    w,
                    u64::from(a),
                ];
                let first = room_x.min(tw);
                for k in 0..5 {
                    line[at][k] += vals[k] * first;
                }
                room_x -= first;
                if room_x == 0 {
                    at += 1;
                    room_x = sw;
                    let rest = tw - first;
                    if rest > 0 {
                        for k in 0..5 {
                            line[at][k] += vals[k] * rest;
                        }
                        room_x -= rest;
                    }
                }
            }
            let first_y = room_y.min(th);
            for (s, l) in sums.iter_mut().zip(&line) {
                for k in 0..5 {
                    s[k] += l[k] * first_y;
                }
            }
            room_y -= first_y;
            if room_y == 0 {
                let out_y = match order {
                    RowOrder::TopDown => filled,
                    RowOrder::BottomUp => target.1 - 1 - filled,
                } as usize;
                let dst =
                    &mut pixels[out_y * target.0 as usize * 4..(out_y + 1) * target.0 as usize * 4];
                for (px, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(sums.iter_mut()) {
                    let c = s[3];
                    px[0] = ((s[0] + c / 2) / c) as u8;
                    px[1] = ((s[1] + c / 2) / c) as u8;
                    px[2] = ((s[2] + c / 2) / c) as u8;
                    px[3] = ((s[4] + weight / 2) / weight) as u8;
                    *s = [0; 5];
                }
                filled += 1;
                room_y = sh;
                let rest_y = th - first_y;
                if rest_y > 0 {
                    for (s, l) in sums.iter_mut().zip(&line) {
                        for k in 0..5 {
                            s[k] = l[k] * rest_y;
                        }
                    }
                    room_y -= rest_y;
                }
            }
        }
        pixels
    }

    #[test]
    fn area_reducer_fast_paths_match_reference_bit_for_bit() {
        let cases = [
            ((7, 5), (7, 5)),
            ((17, 13), (5, 7)),
            ((16, 16), (4, 4)),
            ((13, 9), (13, 4)),
            ((13, 9), (4, 9)),
            ((25, 19), (8, 6)),
        ];
        let formats = [
            Samples::Gray,
            Samples::GrayAlpha,
            Samples::Rgb,
            Samples::Rgba,
            Samples::Bgr,
            Samples::Bgrx,
        ];
        for (source, target) in cases {
            for order in [RowOrder::TopDown, RowOrder::BottomUp] {
                for samples in formats {
                    let row_len = source.0 as usize * samples.bytes();
                    let raw: Vec<u8> = (0..source.1 as usize * row_len)
                        .map(|i| {
                            // Include 0 (transparent), 128 (semi), 255 (opaque) alpha values.
                            if samples == Samples::Rgba && i % 4 == 3 {
                                match (i / 4) % 5 {
                                    0 => 0,
                                    1 => 128,
                                    _ => 255,
                                }
                            } else if samples == Samples::GrayAlpha && i % 2 == 1 {
                                match (i / 2) % 3 {
                                    0 => 0,
                                    1 => 64,
                                    _ => 255,
                                }
                            } else {
                                (i.wrapping_mul(53).wrapping_add(17)) as u8
                            }
                        })
                        .collect();
                    let row_slices: Vec<(&[u8], Samples)> =
                        raw.chunks_exact(row_len).map(|r| (r, samples)).collect();
                    let expected = reference_reduce(source, target, order, &row_slices);
                    let actual = reduce(source, target, samples, order, &raw);
                    assert_eq!(
                        actual, expected,
                        "mismatch for source={source:?} target={target:?} order={order:?} samples={samples:?}"
                    );
                }
            }
        }

        // Mixed opaque-then-alpha rows (exercises switch_to_alpha_mode mid-image).
        let (source, target) = ((9u32, 7u32), (4u32, 3u32));
        let rgb_row: Vec<u8> = (0..9 * 3).map(|i| (i * 11) as u8).collect();
        let rgba_row: Vec<u8> = (0..9 * 4)
            .map(|i| {
                if i % 4 == 3 {
                    if i % 8 == 3 {
                        0
                    } else {
                        200
                    }
                } else {
                    (i * 7) as u8
                }
            })
            .collect();
        let mixed: Vec<(&[u8], Samples)> = (0..7)
            .map(|y| {
                if y < 3 {
                    (&rgb_row[..], Samples::Rgb)
                } else {
                    (&rgba_row[..], Samples::Rgba)
                }
            })
            .collect();
        let expected = reference_reduce(source, target, RowOrder::TopDown, &mixed);
        let mut reducer = AreaReducer::new(source, target, RowOrder::TopDown).unwrap();
        for &(r, s) in &mixed {
            assert!(reducer.push_row(r, s));
        }
        assert_eq!(reducer.finish().unwrap(), expected);
    }

    #[test]
    fn the_budget_holds_what_its_side_and_its_pixels_allow() {
        let budget = DecodeBudget::LIGHTBOX;
        assert!(budget.holds(6000, 4000, 1));
        assert!(budget.holds(MAX_SIDE, 8192, 1));
        assert!(!budget.holds(MAX_SIDE + 1, 10, 1));
        assert!(!budget.holds(MAX_SIDE, MAX_SIDE, 1));
        assert!(budget.holds(1920, 1080, 90));
        assert!(!budget.holds(1920, 1080, 120));
        // No frame count is one frame.
        assert!(budget.holds(1920, 1080, 0));
    }

    #[test]
    fn a_picture_is_reduced_to_the_largest_size_the_budget_holds() {
        let budget = DecodeBudget::LIGHTBOX;
        // Within the budget: its own size.
        assert_eq!(budget.reduced_size(6000, 4000), Some((6000, 4000)));
        // Over the side only.
        assert_eq!(budget.reduced_size(32_768, 1000), Some((16_384, 500)));
        assert_eq!(budget.reduced_size(1000, 20_000), Some((819, 16_384)));
        // Over the pixels only: the square root of the ratio on both sides.
        let (width, height) = budget.reduced_size(16_000, 16_000).unwrap();
        assert_eq!((width, height), (14_188, 14_188));
        assert!(budget.holds(width, height, 1));
        assert!(!budget.holds(width + 1, height + 1, 1));
        // Over both.
        let (width, height) = budget.reduced_size(65_535, 65_535).unwrap();
        assert_eq!((width, height), (14_188, 14_188));
        // A thin one keeps a pixel of its short side.
        assert_eq!(budget.reduced_size(65_535, 2), Some((16_384, 1)));
        assert_eq!(budget.reduced_size(1, 40_000), Some((1, 16_384)));
        assert_eq!(budget.reduced_size(0, 10), None);

        // Whatever the size, the result is within the budget and no larger than
        // the source.
        for (width, height) in [(65, 1), (1, 2000), (33, 32), (1025, 1), (4000, 3), (64, 17)] {
            let (reduced_width, reduced_height) =
                SMALL.reduced_size(width, height).expect("a size");
            assert!(
                SMALL.holds(reduced_width, reduced_height, 1),
                "{width}x{height} became {reduced_width}x{reduced_height}"
            );
            assert!(reduced_width <= width && reduced_height <= height);
            assert!(reduced_width >= 1 && reduced_height >= 1);
        }
        assert_eq!(SMALL.reduced_size(64, 17), Some((62, 16)));
    }

    #[test]
    fn a_jpeg_is_decoded_at_the_smallest_power_of_two_that_fits() {
        let budget = DecodeBudget::LIGHTBOX;
        assert_eq!(budget.jpeg_denominator(6000, 4000), Some(1));
        assert_eq!(budget.jpeg_denominator(20_000, 20_000), Some(2));
        assert_eq!(budget.jpeg_denominator(16_385, 100), Some(2));
        assert_eq!(budget.jpeg_denominator(40_000, 30_000), Some(4));
        assert_eq!(budget.jpeg_denominator(65_535, 65_535), Some(8));
        assert_eq!(budget.jpeg_denominator(0, 10), None);
        assert_eq!(SMALL.jpeg_denominator(600, 8), None);
        assert_eq!(SMALL.jpeg_denominator(512, 8), Some(8));
    }

    #[test]
    fn the_plan_of_a_picture_follows_its_format_and_its_size() {
        use PictureFormat::*;
        let budget = DecodeBudget::LIGHTBOX;
        let plan = |format, dimensions, frames| decode_plan(format, dimensions, frames, &budget);
        // The start of a file told no size: it is read whole and planned again.
        assert_eq!(plan(Png, None, 1), DecodePlan::Whole);
        assert_eq!(plan(Png, Some((6000, 4000)), 1), DecodePlan::Whole);
        assert_eq!(
            plan(Png, Some((0, 4000)), 1),
            DecodePlan::Refused(DecodeRefusal::Empty)
        );
        for format in [Png, Bmp, Gif] {
            assert_eq!(
                plan(format, Some((20_000, 20_000)), 1),
                DecodePlan::Reduce(Reduction::Rows),
                "{format:?}"
            );
            assert_eq!(
                plan(format, Some((MAX_SIDE + 1, 8)), 1),
                DecodePlan::Reduce(Reduction::Rows),
                "{format:?}"
            );
        }
        assert_eq!(
            plan(Jpeg, Some((20_000, 20_000)), 1),
            DecodePlan::Reduce(Reduction::Scaled)
        );
        // No decoder gives a WebP in rows.
        assert_eq!(
            plan(Webp, Some((16_000, 16_000)), 1),
            DecodePlan::Refused(DecodeRefusal::NoBoundedDecode)
        );
        // An animation that is over the budget only for its frames.
        assert_eq!(plan(Webp, Some((1920, 1080)), 90), DecodePlan::Whole);
        assert_eq!(plan(Webp, Some((1920, 1080)), 120), DecodePlan::FirstFrame);
        assert_eq!(
            plan(Webp, Some((16_000, 16_000)), 3),
            DecodePlan::Refused(DecodeRefusal::NoBoundedDecode)
        );
        // The ceiling of what is streamed.
        assert_eq!(
            plan(Png, Some((MAX_STREAMED_SIDE, MAX_STREAMED_SIDE)), 1),
            DecodePlan::Reduce(Reduction::Rows)
        );
        assert_eq!(
            plan(Png, Some((MAX_STREAMED_SIDE + 1, 8)), 1),
            DecodePlan::Refused(DecodeRefusal::PictureTooLarge)
        );
        // A JPEG that an eighth does not bring within the budget.
        assert_eq!(
            decode_plan(Jpeg, Some((600, 8)), 1, &SMALL),
            DecodePlan::Refused(DecodeRefusal::PictureTooLarge)
        );
    }

    /// The decoder of a GIF allocates its first frame at the size the frame's own
    /// descriptor declares, whatever the screen: a frame over the budget goes the
    /// bounded way, row by row.
    #[test]
    fn a_gif_is_planned_by_its_first_frame_as_well_as_its_screen() {
        let budget = DecodeBudget::LIGHTBOX;
        let plan = |screen, frame| gif_plan(screen, frame, &budget);
        let rows = DecodePlan::Reduce(Reduction::Rows);
        // The frame is the screen, lies inside it, or reaches a little past it.
        assert_eq!(plan((640, 480), (640, 480)), DecodePlan::Whole);
        assert_eq!(plan((640, 480), (10, 10)), DecodePlan::Whole);
        assert_eq!(plan((640, 480), (700, 500)), DecodePlan::Whole);
        // A frame of 16 GiB on a screen of one pixel.
        assert_eq!(plan((1, 1), (65_535, 65_535)), rows);
        // Over the side only, and over the pixels only.
        assert_eq!(plan((640, 480), (MAX_SIDE + 1, 1)), rows);
        assert_eq!(plan((640, 480), (1, MAX_SIDE + 1)), rows);
        assert_eq!(plan((640, 480), (MAX_SIDE, MAX_SIDE)), rows);
        assert_eq!(plan((640, 480), (MAX_SIDE, 11_718)), DecodePlan::Whole);
        // A frame without pixels allocates nothing, whatever its other side.
        assert_eq!(plan((640, 480), (0, 65_535)), DecodePlan::Whole);
        assert_eq!(plan((640, 480), (65_535, 0)), DecodePlan::Whole);
        // The screen decides as before.
        assert_eq!(plan((20_000, 20_000), (1, 1)), rows);
        assert_eq!(plan((20_000, 20_000), (65_535, 65_535)), rows);
        assert_eq!(
            plan((0, 480), (65_535, 65_535)),
            DecodePlan::Refused(DecodeRefusal::Empty)
        );
        // A small budget: the frame is held against it like the screen.
        assert_eq!(gif_plan((32, 32), (32, 32), &SMALL), DecodePlan::Whole);
        assert_eq!(gif_plan((32, 32), (65, 1), &SMALL), rows);
        assert_eq!(gif_plan((32, 32), (33, 32), &SMALL), rows);
    }

    fn png_head(width: u32, height: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&width.to_be_bytes());
        png.extend_from_slice(&height.to_be_bytes());
        png
    }

    #[test]
    fn a_file_is_read_whole_or_decoded_as_it_is_read() {
        let budget = DecodeBudget::LIGHTBOX;
        let small = png_head(640, 480);
        let large = png_head(20_000, 20_000);
        assert_eq!(
            file_plan(&small, 1024, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Read
        );
        assert_eq!(
            file_plan(&large, 1024, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Stream(Reduction::Rows)
        );
        // A picture within the budget in a file too large to read: its rows are
        // decoded from the file.
        assert_eq!(
            file_plan(&small, MAX_SOURCE_BYTES, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Read
        );
        assert_eq!(
            file_plan(&small, MAX_SOURCE_BYTES + 1, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Stream(Reduction::Rows)
        );
        assert_eq!(
            file_plan(&large, MAX_STREAMED_BYTES, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Stream(Reduction::Rows)
        );
        for head in [&small, &large] {
            assert_eq!(
                file_plan(head, MAX_STREAMED_BYTES + 1, &budget, &FileLimits::LIGHTBOX),
                FilePlan::Refused(DecodeRefusal::SourceTooLarge)
            );
        }
        // A WebP is decoded from memory only.
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
        webp.extend_from_slice(&[10, 0, 0, 0, 0, 0, 0, 0]);
        webp.extend_from_slice(&[0xff, 0x03, 0, 0x2f, 0x01, 0]);
        assert_eq!(
            file_plan(&webp, 1024, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Read
        );
        assert_eq!(
            file_plan(&webp, MAX_SOURCE_BYTES + 1, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Refused(DecodeRefusal::SourceTooLarge)
        );
        // A header that tells no size (a JPEG whose frame header is not in the
        // head): read whole if it may be, and decided on then.
        let jpeg = [0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff];
        assert_eq!(
            file_plan(&jpeg, 1024, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Read
        );
        assert_eq!(
            file_plan(&jpeg, MAX_SOURCE_BYTES + 1, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Refused(DecodeRefusal::SourceTooLarge)
        );
        assert_eq!(
            file_plan(b"<svg/>", 6, &budget, &FileLimits::LIGHTBOX),
            FilePlan::Refused(DecodeRefusal::UnknownFormat)
        );
        assert_eq!(
            file_plan(
                &png_head(MAX_STREAMED_SIDE + 1, 8),
                1024,
                &budget,
                &FileLimits::LIGHTBOX
            ),
            FilePlan::Refused(DecodeRefusal::PictureTooLarge)
        );
    }

    #[test]
    fn only_rows_that_come_once_and_in_order_are_reduced() {
        assert_eq!(reduction_refusal(Coding::Sequential), None);
        assert_eq!(
            reduction_refusal(Coding::Passes),
            Some(DecodeRefusal::NoBoundedDecode)
        );
        assert_eq!(
            reduction_refusal(Coding::OtherSamples),
            Some(DecodeRefusal::NoBoundedDecode)
        );
        assert_eq!(PictureFormat::Webp.reduction(), None);
    }

    #[test]
    fn the_limits_on_a_file_are_those_it_is_given() {
        let budget = DecodeBudget::LIGHTBOX;
        let limits = FileLimits {
            read: 16,
            stream: 64,
        };
        let small = png_head(640, 480);
        assert_eq!(file_plan(&small, 16, &budget, &limits), FilePlan::Read);
        assert_eq!(
            file_plan(&small, 17, &budget, &limits),
            FilePlan::Stream(Reduction::Rows)
        );
        assert_eq!(
            file_plan(&small, 65, &budget, &limits),
            FilePlan::Refused(DecodeRefusal::SourceTooLarge)
        );
    }

    #[test]
    fn a_whole_number_of_pixels_is_averaged_into_each() {
        // 4 x 2 grey pixels to 2 x 1: the mean of each 2 x 2 block.
        let reduced = reduce(
            (4, 2),
            (2, 1),
            Samples::Gray,
            RowOrder::TopDown,
            &[0, 100, 10, 20, 100, 200, 30, 40],
        );
        assert_eq!(reduced, [100, 100, 100, 255, 25, 25, 25, 255]);
    }

    #[test]
    fn a_pixel_across_an_edge_counts_by_the_part_inside() {
        // Three pixels to two: each result pixel is one source pixel and half of
        // the middle one.
        let reduced = reduce(
            (3, 1),
            (2, 1),
            Samples::Gray,
            RowOrder::TopDown,
            &[30, 90, 240],
        );
        assert_eq!(reduced, [50, 50, 50, 255, 190, 190, 190, 255]);
        // The same down a column.
        let reduced = reduce(
            (1, 3),
            (1, 2),
            Samples::Gray,
            RowOrder::TopDown,
            &[30, 90, 240],
        );
        assert_eq!(reduced, [50, 50, 50, 255, 190, 190, 190, 255]);
    }

    /// Nearest-neighbour sampling would show one of the two colours; the area
    /// filter shows their mean, wherever the lines fall.
    #[test]
    fn every_source_pixel_counts() {
        // 64 columns, black and white in turn, to 5.
        let row: Vec<u8> = (0..64).map(|x| if x % 2 == 0 { 0 } else { 255 }).collect();
        let reduced = reduce((64, 1), (5, 1), Samples::Gray, RowOrder::TopDown, &row);
        for pixel in reduced.as_chunks::<4>().0.iter() {
            assert!(
                (118..=137).contains(&pixel[0]),
                "a mean of black and white, not {}",
                pixel[0]
            );
            assert_eq!(pixel[3], 255);
        }
    }

    #[test]
    fn samples_are_written_as_blue_green_red_alpha() {
        let one = |samples, pixel: &[u8]| reduce((1, 1), (1, 1), samples, RowOrder::TopDown, pixel);
        assert_eq!(one(Samples::Rgb, &[10, 20, 30]), [30, 20, 10, 255]);
        assert_eq!(one(Samples::Rgba, &[10, 20, 30, 40]), [30, 20, 10, 40]);
        assert_eq!(one(Samples::Bgr, &[10, 20, 30]), [10, 20, 30, 255]);
        assert_eq!(one(Samples::Bgrx, &[10, 20, 30, 0]), [10, 20, 30, 255]);
        assert_eq!(one(Samples::Gray, &[70]), [70, 70, 70, 255]);
        assert_eq!(one(Samples::GrayAlpha, &[70, 128]), [70, 70, 70, 128]);
    }

    #[test]
    fn a_transparent_pixel_does_not_bleed_its_colour() {
        // An opaque red pixel beside a transparent green one: half-transparent red.
        let reduced = reduce(
            (2, 1),
            (1, 1),
            Samples::Rgba,
            RowOrder::TopDown,
            &[255, 0, 0, 255, 0, 255, 0, 0],
        );
        assert_eq!(reduced, [0, 0, 255, 128]);
        // Nothing but transparent pixels: their mean colour, not black, which
        // would darken the edge of an opaque pixel drawn beside it.
        let reduced = reduce(
            (2, 1),
            (1, 1),
            Samples::Rgba,
            RowOrder::TopDown,
            &[255, 0, 0, 0, 0, 255, 0, 0],
        );
        assert_eq!(reduced, [0, 128, 128, 0]);
        // A little alpha outweighs none.
        let reduced = reduce(
            (2, 1),
            (1, 1),
            Samples::Rgba,
            RowOrder::TopDown,
            &[255, 0, 0, 2, 0, 255, 0, 0],
        );
        assert_eq!(reduced, [0, 0, 255, 1]);
    }

    #[test]
    fn rows_that_arrive_bottom_up_are_written_top_down() {
        let rows = [10, 20, 30, 40];
        let top_down = reduce((1, 4), (1, 2), Samples::Gray, RowOrder::TopDown, &rows);
        assert_eq!(top_down, [15, 15, 15, 255, 35, 35, 35, 255]);
        let bottom_up = reduce((1, 4), (1, 2), Samples::Gray, RowOrder::BottomUp, &rows);
        assert_eq!(bottom_up, [35, 35, 35, 255, 15, 15, 15, 255]);
    }

    #[test]
    fn the_same_size_copies_the_picture() {
        // The second pixel is transparent and keeps its colour.
        let mut pixels: Vec<u8> = (0..3 * 5 * 4).map(|value| (value * 4) as u8 | 1).collect();
        pixels[7] = 0;
        let copied = reduce((3, 5), (3, 5), Samples::Rgba, RowOrder::TopDown, &pixels);
        for (copy, pixel) in copied
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pixels.as_chunks::<4>().0.iter())
        {
            assert_eq!(*copy, [pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }

    /// A plain colour stays that colour at every size, the largest included: the
    /// sums do not overflow and the weights of a pixel add up.
    #[test]
    fn a_plain_colour_stays_itself_whatever_the_sizes() {
        for (source, target) in [((7, 5), (3, 2)), ((1000, 3), (7, 3)), ((97, 89), (13, 11))] {
            let pixels = [201u8, 17, 99, 255].repeat(source.0 as usize * source.1 as usize);
            let reduced = reduce(source, target, Samples::Rgba, RowOrder::TopDown, &pixels);
            assert_eq!(reduced.len(), target.0 as usize * target.1 as usize * 4);
            for pixel in reduced.as_chunks::<4>().0.iter() {
                assert_eq!(*pixel, [99, 17, 201, 255], "{source:?} to {target:?}");
            }
        }
        // The widest row there is, white, down to the widest result.
        let row = vec![255u8; MAX_STREAMED_SIDE as usize];
        let mut reducer =
            AreaReducer::new((MAX_STREAMED_SIDE, 3), (MAX_SIDE, 1), RowOrder::TopDown).unwrap();
        for _ in 0..3 {
            assert!(reducer.push_row(&row, Samples::Gray));
        }
        let reduced = reducer.finish().unwrap();
        assert!(reduced.iter().all(|byte| *byte == 255));
    }

    #[test]
    fn a_reducer_takes_the_rows_of_its_source_and_no_others() {
        assert!(AreaReducer::new((0, 4), (0, 2), RowOrder::TopDown).is_none());
        assert!(AreaReducer::new((4, 4), (5, 2), RowOrder::TopDown).is_none());
        assert!(AreaReducer::new((4, 4), (2, 0), RowOrder::TopDown).is_none());

        let mut reducer = AreaReducer::new((2, 2), (1, 1), RowOrder::TopDown).unwrap();
        assert!(!reducer.push_row(&[1, 2, 3], Samples::Gray), "three pixels");
        assert!(!reducer.push_row(&[1, 2], Samples::Rgb), "not whole pixels");
        assert!(reducer.push_row(&[1, 2], Samples::Gray));
        assert_eq!(reducer.rows_left(), 1);
        assert!(reducer.push_row(&[3, 4], Samples::Gray));
        assert!(!reducer.push_row(&[5, 6], Samples::Gray), "a third row");
        assert_eq!(reducer.finish(), Some(vec![3, 3, 3, 255]));

        // A source that ends early gives no picture.
        let mut reducer = AreaReducer::new((2, 2), (1, 1), RowOrder::TopDown).unwrap();
        assert!(reducer.push_row(&[1, 2], Samples::Gray));
        assert_eq!(reducer.finish(), None);
    }

    #[test]
    fn a_picture_without_pixels_is_reduced_to_nothing() {
        let budget = DecodeBudget::LIGHTBOX;
        assert_eq!(budget.reduced_size(10, 0), None);
        assert_eq!(budget.reduced_size(0, 10), None);
        assert_eq!(budget.reduced_size(0, 0), None);
        let no_side = DecodeBudget {
            max_side: 0,
            max_pixels: 100,
        };
        assert_eq!(no_side.reduced_size(10, 10), None);
        let no_pixels = DecodeBudget {
            max_side: 100,
            max_pixels: 0,
        };
        assert_eq!(no_pixels.reduced_size(10, 10), None);
    }

    /// A short side held at one pixel leaves the product over the budget, and the
    /// excess comes off the long side alone.
    #[test]
    fn a_long_thin_picture_gives_up_length_to_stay_within_the_pixels() {
        let budget = DecodeBudget {
            max_side: 100,
            max_pixels: 10,
        };
        // The scale is 0.0707: 70 x 1, which is 70 pixels; 10 x 1 holds.
        assert_eq!(budget.reduced_size(1000, 2), Some((10, 1)));
        assert_eq!(budget.reduced_size(2, 1000), Some((1, 10)));
    }

    #[test]
    fn a_jpeg_without_pixels_is_decoded_at_no_scale() {
        let budget = DecodeBudget::LIGHTBOX;
        assert_eq!(budget.jpeg_denominator(10, 0), None);
        assert_eq!(budget.jpeg_denominator(0, 10), None);
        assert_eq!(budget.jpeg_denominator(0, 0), None);
    }
}
