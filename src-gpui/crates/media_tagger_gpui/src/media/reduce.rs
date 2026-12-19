//! Decodes of a picture that never hold it at its full size (ADR 0050): what the
//! lightbox shows of a picture over its decode budget, and of one whose file is too
//! large to read into memory.
//!
//! The rules are the client's (`media_tagger_client::lightbox::reduce`): the size
//! a picture is reduced to, which coding has such a decode, and the area filter the
//! rows go through. This module drives the decoders:
//!
//! - PNG: `png` gives a row at a time, each goes through the area filter;
//! - BMP (24 and 32 bits, uncompressed): its rows are read from the file;
//! - GIF: `gif` fills a row of the first frame at a time; nothing after that frame
//!   is read;
//! - JPEG: `jpeg-decoder` decodes at a half, a quarter or an eighth while it
//!   transforms each block (the decoder GPUI uses, `zune-jpeg`, has no scale and no
//!   rows);
//! - WebP: no decoder gives rows or a scale. The first frame of an animation
//!   whose frames together are over the budget is decoded alone
//!   ([`webp_first_frame`]).
//!
//! Every decode reads through [`Watched`], which fails the read once the picture is
//! no longer waited for: the decoder returns its error, and what it held is freed.

use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom};

use image::{metadata::Orientation, DynamicImage, ImageDecoder as _, ImageReader};
use media_tagger_client::lightbox::{
    reduction_refusal, AreaReducer, Coding, DecodeBudget, PictureFormat, RowOrder, Samples,
    MAX_STREAMED_SIDE,
};

/// Decoded pixels as the window's texture takes them: blue, green, red and alpha,
/// not premultiplied, top row first.
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// A picture decoded by this module.
pub struct Reduced {
    pub bitmap: Bitmap,
    /// The size of the picture in its file, as it is oriented: what the viewer
    /// lays out and what the Information panel names, whatever the size of
    /// `bitmap`.
    pub natural: (u32, u32),
}

/// What a decoder reads from the headers of a picture before it allocates a pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Declared {
    /// The size of the picture: the logical screen of a GIF, the canvas of a WebP.
    pub size: (u32, u32),
    /// The size the first frame of a GIF declares for itself in its image
    /// descriptor, which nothing holds to the screen.
    pub first_frame: Option<(u32, u32)>,
}

/// What the decoder GPUI runs on `bytes` declares: made the way GPUI makes it
/// (`decode_static_image`, `decode_gif_image` and `decode_webp_image` in
/// `crates/gpui/src/platform.rs` of the pinned commit) and asked before anything is
/// decoded. The plan of a picture is made of this, not of a second reading of the
/// file: a header reader of our own and the decoder can find two different sizes in
/// one file (a JPEG decoder skips bytes between segments and gives a restart marker
/// a length), and the decoder allocates by its own. `None`: the decoder does not
/// take the bytes, so there is nothing to decode.
pub fn declared(format: PictureFormat, bytes: &[u8]) -> Option<Declared> {
    let still = |format| {
        let decoder = ImageReader::with_format(Cursor::new(bytes), format)
            .into_decoder()
            .ok()?;
        Some(Declared {
            size: decoder.dimensions(),
            first_frame: None,
        })
    };
    match format {
        PictureFormat::Png => still(image::ImageFormat::Png),
        PictureFormat::Jpeg => {
            // Ask zune-jpeg directly so we never copy the whole JPEG buffer just to
            // inspect its SOF header. Raise zune-jpeg's default 16,384 px dimension
            // ceiling so sequential JPEGs up to `MAX_STREAMED_SIDE` whose SOF lies past
            // `HEAD_BYTES` still reach `decode_plan` and `DecodePlan::Reduce`.
            let options = zune_core::options::DecoderOptions::default()
                .set_strict_mode(false)
                .set_max_width(usize::MAX)
                .set_max_height(usize::MAX);
            let mut decoder = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(bytes), options);
            decoder.decode_headers().ok()?;
            let (width, height) = decoder.dimensions()?;
            Some(Declared {
                size: (u32::try_from(width).ok()?, u32::try_from(height).ok()?),
                first_frame: None,
            })
        }
        PictureFormat::Bmp => still(image::ImageFormat::Bmp),
        PictureFormat::Webp => {
            let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
            Some(Declared {
                size: decoder.dimensions(),
                first_frame: None,
            })
        }
        PictureFormat::Gif => {
            // `image`'s GIF decoder is this reader with these options.
            let mut options = gif::DecodeOptions::new();
            options.set_color_output(gif::ColorOutput::RGBA);
            let mut decoder = options.read_info(Cursor::new(bytes)).ok()?;
            let size = (u32::from(decoder.width()), u32::from(decoder.height()));
            let frame = decoder.next_frame_info().ok()??;
            Some(Declared {
                size,
                first_frame: Some((u32::from(frame.width), u32::from(frame.height))),
            })
        }
    }
}

/// A reader that fails once its bytes are no longer waited for. A decoder cannot be
/// stopped from outside, but it stops at a read that fails.
struct Watched<'a, R> {
    inner: R,
    wanted: &'a dyn Fn() -> bool,
}

impl<'a, R> Watched<'a, R> {
    fn new(inner: R, wanted: &'a dyn Fn() -> bool) -> Self {
        Self { inner, wanted }
    }
}

impl<R: Read> Read for Watched<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if !(self.wanted)() {
            return Err(io::Error::other("the picture is no longer shown"));
        }
        self.inner.read(buffer)
    }
}

impl<R: Seek> Seek for Watched<'_, R> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.inner.seek(position)
    }
}

/// The bytes a decoder asks its file for at a time.
const BUFFER_BYTES: usize = 64 * 1024;

/// Decodes the picture `reader` holds, of `format`, to at most what `budget` holds.
/// `None`: the format or the coding of the file has no decode that holds a bounded
/// part of it, the file is broken or ends early, or it is no longer `wanted`, which
/// is asked at every read and every row.
pub fn reduce<R: Read + Seek>(
    format: PictureFormat,
    reader: R,
    budget: &DecodeBudget,
    wanted: &dyn Fn() -> bool,
) -> Option<Reduced> {
    let reader = BufReader::with_capacity(BUFFER_BYTES, Watched::new(reader, wanted));
    match format {
        PictureFormat::Png => png_rows(reader, budget, wanted),
        PictureFormat::Jpeg => jpeg_scaled(reader, budget, wanted),
        PictureFormat::Gif => gif_rows(reader, budget, wanted),
        PictureFormat::Bmp => bmp_rows(reader, budget, wanted),
        PictureFormat::Webp => None,
    }
}

/// The reducer of a picture of `source` pixels whose rows arrive in `order`.
fn reducer(source: (u32, u32), budget: &DecodeBudget, order: RowOrder) -> Option<AreaReducer> {
    if source.0 > MAX_STREAMED_SIDE || source.1 > MAX_STREAMED_SIDE {
        return None;
    }
    AreaReducer::new(source, budget.reduced_size(source.0, source.1)?, order)
}

fn orientation_of(exif: Option<&[u8]>) -> Orientation {
    exif.and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms)
}

/// Cache-blocked 32×32 pixel orientation transform over tightly packed 4-byte
/// BGRA pixels (`[u8; 4]`), avoiding `image`'s unblocked per-pixel scatter on
/// quarter-turn EXIF rotations.
fn apply_orientation_bgra(
    mut bgra: Vec<u8>,
    width: u32,
    height: u32,
    orientation: Orientation,
) -> Option<Bitmap> {
    let w = width as usize;
    let h = height as usize;
    if bgra.len() != w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    match orientation {
        Orientation::NoTransforms => Some(Bitmap {
            width,
            height,
            bgra,
        }),
        Orientation::FlipHorizontal => {
            let pixels = bgra.as_chunks_mut::<4>().0;
            for row in pixels.chunks_exact_mut(w) {
                row.reverse();
            }
            Some(Bitmap {
                width,
                height,
                bgra,
            })
        }
        Orientation::Rotate180 => {
            bgra.as_chunks_mut::<4>().0.reverse();
            Some(Bitmap {
                width,
                height,
                bgra,
            })
        }
        Orientation::FlipVertical => {
            let row_bytes = w * 4;
            for y in 0..(h / 2) {
                let (top, bottom) = bgra.split_at_mut((h - 1 - y) * row_bytes);
                top[y * row_bytes..(y + 1) * row_bytes].swap_with_slice(&mut bottom[..row_bytes]);
            }
            Some(Bitmap {
                width,
                height,
                bgra,
            })
        }
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => {
            const TILE: usize = 32;
            let dst_w = h;
            let dst_h = w;
            let mut out = Vec::new();
            out.try_reserve_exact(bgra.len()).ok()?;
            out.resize(bgra.len(), 0);
            let src_px = bgra.as_chunks::<4>().0;
            let dst_px = out.as_chunks_mut::<4>().0;
            match orientation {
                Orientation::Rotate90 => {
                    for ty in (0..h).step_by(TILE) {
                        let y_end = (ty + TILE).min(h);
                        for tx in (0..w).step_by(TILE) {
                            let x_end = (tx + TILE).min(w);
                            for y in ty..y_end {
                                let dst_x = h - 1 - y;
                                let src_row = &src_px[y * w..y * w + w];
                                for x in tx..x_end {
                                    dst_px[x * dst_w + dst_x] = src_row[x];
                                }
                            }
                        }
                    }
                }
                Orientation::Rotate270 => {
                    for ty in (0..h).step_by(TILE) {
                        let y_end = (ty + TILE).min(h);
                        for tx in (0..w).step_by(TILE) {
                            let x_end = (tx + TILE).min(w);
                            for y in ty..y_end {
                                let dst_x = y;
                                let src_row = &src_px[y * w..y * w + w];
                                for (x, &px) in (tx..x_end).zip(&src_row[tx..x_end]) {
                                    let dst_y = w - 1 - x;
                                    dst_px[dst_y * dst_w + dst_x] = px;
                                }
                            }
                        }
                    }
                }
                Orientation::Rotate90FlipH => {
                    for ty in (0..h).step_by(TILE) {
                        let y_end = (ty + TILE).min(h);
                        for tx in (0..w).step_by(TILE) {
                            let x_end = (tx + TILE).min(w);
                            for y in ty..y_end {
                                let src_row = &src_px[y * w..y * w + w];
                                for x in tx..x_end {
                                    dst_px[x * dst_w + y] = src_row[x];
                                }
                            }
                        }
                    }
                }
                Orientation::Rotate270FlipH => {
                    for ty in (0..h).step_by(TILE) {
                        let y_end = (ty + TILE).min(h);
                        for tx in (0..w).step_by(TILE) {
                            let x_end = (tx + TILE).min(w);
                            for y in ty..y_end {
                                let dst_x = h - 1 - y;
                                let src_row = &src_px[y * w..y * w + w];
                                for (x, &px) in (tx..x_end).zip(&src_row[tx..x_end]) {
                                    let dst_y = w - 1 - x;
                                    dst_px[dst_y * dst_w + dst_x] = px;
                                }
                            }
                        }
                    }
                }
                _ => unreachable!(),
            }
            Some(Bitmap {
                width: dst_w as u32,
                height: dst_h as u32,
                bgra: out,
            })
        }
    }
}

/// Converts tightly packed 3-byte RGB into 4-byte BGRA while applying a quarter-turn
/// EXIF `orientation` in a single cache-blocked 32×32 pass, avoiding `image`'s
/// unblocked rotation, RGB→RGBA copy, and scalar R/B swap.
fn rgb_quarter_turn_to_bgra(
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: Orientation,
) -> Option<Bitmap> {
    let w = width as usize;
    let h = height as usize;
    let pixels = w.checked_mul(h)?;
    if rgb.len() != pixels.checked_mul(3)? {
        return None;
    }
    let out_bytes = pixels.checked_mul(4)?;
    let src = rgb.as_chunks::<3>().0;
    const TILE: usize = 32;
    let dst_w = h;
    let dst_h = w;
    // `vec![0u8; out_bytes]` uses calloc/zero-pages on Linux instead of an eager memset.
    let mut out = vec![0u8; out_bytes];
    let dst_px = out.as_chunks_mut::<4>().0;
    match orientation {
        Orientation::Rotate90 => {
            for ty in (0..h).step_by(TILE) {
                let y_end = (ty + TILE).min(h);
                for tx in (0..w).step_by(TILE) {
                    let x_end = (tx + TILE).min(w);
                    for y in ty..y_end {
                        let dst_x = h - 1 - y;
                        let src_row = &src[y * w..y * w + w];
                        for x in tx..x_end {
                            let p = src_row[x];
                            dst_px[x * dst_w + dst_x] = [p[2], p[1], p[0], 255];
                        }
                    }
                }
            }
        }
        Orientation::Rotate270 => {
            for ty in (0..h).step_by(TILE) {
                let y_end = (ty + TILE).min(h);
                for tx in (0..w).step_by(TILE) {
                    let x_end = (tx + TILE).min(w);
                    for y in ty..y_end {
                        let dst_x = y;
                        let src_row = &src[y * w..y * w + w];
                        for x in tx..x_end {
                            let p = src_row[x];
                            dst_px[(w - 1 - x) * dst_w + dst_x] = [p[2], p[1], p[0], 255];
                        }
                    }
                }
            }
        }
        Orientation::Rotate90FlipH => {
            for ty in (0..h).step_by(TILE) {
                let y_end = (ty + TILE).min(h);
                for tx in (0..w).step_by(TILE) {
                    let x_end = (tx + TILE).min(w);
                    for y in ty..y_end {
                        let src_row = &src[y * w..y * w + w];
                        for x in tx..x_end {
                            let p = src_row[x];
                            dst_px[x * dst_w + y] = [p[2], p[1], p[0], 255];
                        }
                    }
                }
            }
        }
        Orientation::Rotate270FlipH => {
            for ty in (0..h).step_by(TILE) {
                let y_end = (ty + TILE).min(h);
                for tx in (0..w).step_by(TILE) {
                    let x_end = (tx + TILE).min(w);
                    for y in ty..y_end {
                        let dst_x = h - 1 - y;
                        let src_row = &src[y * w..y * w + w];
                        for x in tx..x_end {
                            let p = src_row[x];
                            dst_px[(w - 1 - x) * dst_w + dst_x] = [p[2], p[1], p[0], 255];
                        }
                    }
                }
            }
        }
        _ => return None,
    }
    Some(Bitmap {
        width: dst_w as u32,
        height: dst_h as u32,
        bgra: out,
    })
}

/// Decodes an in-budget JPEG via `zune-jpeg`'s SIMD RGB/Luma path and fuses
/// RGB→BGRA conversion with cache-blocked EXIF orientation in one pass, avoiding
/// `image`'s extra file copy, RGB→RGBA expansion, unblocked rotation, scalar R/B
/// swap, and GPUI's `SmallVec` clone. Returns `None` for uncommon color spaces
/// (e.g. CMYK/YCCK) so the caller falls back to GPUI's decoder.
pub(super) fn decode_whole_jpeg(bytes: &[u8]) -> Option<Reduced> {
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;

    let mut probe = zune_jpeg::JpegDecoder::new(Cursor::new(bytes));
    probe.decode_headers().ok()?;
    let input_cs = probe.input_colorspace()?;
    let (width, height) = probe.dimensions()?;
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    if width == 0 || height == 0 {
        return None;
    }
    let orientation = orientation_of(probe.exif().map(Vec::as_slice));
    let turned = matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let natural = if turned {
        (height, width)
    } else {
        (width, height)
    };

    match input_cs {
        ColorSpace::YCbCr | ColorSpace::RGB => {
            if !turned {
                // Create decoder with RGBA output configured *before* decode_headers
                // (zune-jpeg picks its SIMD converter during header parsing), then swap
                // R↔B + flip/180 in-place with zero second pixel allocation.
                let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
                    Cursor::new(bytes),
                    DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA),
                );
                let mut bgra = decoder.decode().ok()?;
                for px in bgra.as_chunks_mut::<4>().0.iter_mut() {
                    px.swap(0, 2);
                }
                let bitmap = apply_orientation_bgra(bgra, width, height, orientation)?;
                Some(Reduced { bitmap, natural })
            } else {
                // Quarter-turn EXIF rotation needs a destination buffer anyway: decode
                // compact 3-byte RGB and fuse RGB→BGRA into the 32×32 blocked transpose.
                let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
                    Cursor::new(bytes),
                    DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB),
                );
                let rgb = decoder.decode().ok()?;
                let bitmap = rgb_quarter_turn_to_bgra(&rgb, width, height, orientation)?;
                Some(Reduced { bitmap, natural })
            }
        }
        ColorSpace::Luma => {
            let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
                Cursor::new(bytes),
                DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma),
            );
            let luma = decoder.decode().ok()?;
            let pixels = (width as usize).checked_mul(height as usize)?;
            if luma.len() != pixels {
                return None;
            }
            let mut bgra = Vec::new();
            bgra.try_reserve_exact(pixels.checked_mul(4)?).ok()?;
            for &g in &luma {
                bgra.extend_from_slice(&[g, g, g, 255]);
            }
            let bitmap = apply_orientation_bgra(bgra, width, height, orientation)?;
            Some(Reduced { bitmap, natural })
        }
        _ => None,
    }
}

/// The reduced picture as its file orients it (EXIF), which is how GPUI's decoder
/// and the webview show a picture. A quarter turn copies the reduced picture once.
fn oriented(bitmap: Bitmap, source: (u32, u32), orientation: Orientation) -> Option<Reduced> {
    let turned = matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let natural = if turned { (source.1, source.0) } else { source };
    let bitmap = apply_orientation_bgra(bitmap.bgra, bitmap.width, bitmap.height, orientation)?;
    Some(Reduced { bitmap, natural })
}

fn finished(reducer: AreaReducer, source: (u32, u32), orientation: Orientation) -> Option<Reduced> {
    let (width, height) = reducer.target();
    let bgra = reducer.finish()?;
    oriented(
        Bitmap {
            width,
            height,
            bgra,
        },
        source,
        orientation,
    )
}

/// A PNG, row by row. The decoder holds two rows and its inflate window. The rows
/// of an Adam7 PNG come in seven passes over the picture, so it is not decoded
/// here.
fn png_rows<R: BufRead + Seek>(
    reader: R,
    budget: &DecodeBudget,
    wanted: &dyn Fn() -> bool,
) -> Option<Reduced> {
    let mut decoder = png::Decoder::new(reader);
    // Eight bits a sample, a palette and a transparent colour written out: what
    // GPUI's decoder turns every PNG into as well.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let source = (info.width, info.height);
    let coding = if info.interlaced {
        Coding::Passes
    } else {
        Coding::Sequential
    };
    if reduction_refusal(coding).is_some() {
        return None;
    }
    let orientation = orientation_of(info.exif_metadata.as_deref());
    let samples = match reader.output_color_type() {
        (png::ColorType::Grayscale, png::BitDepth::Eight) => Samples::Gray,
        (png::ColorType::GrayscaleAlpha, png::BitDepth::Eight) => Samples::GrayAlpha,
        (png::ColorType::Rgb, png::BitDepth::Eight) => Samples::Rgb,
        (png::ColorType::Rgba, png::BitDepth::Eight) => Samples::Rgba,
        _ => return None,
    };
    let mut reducer = reducer(source, budget, RowOrder::TopDown)?;
    while reducer.rows_left() > 0 {
        if !wanted() {
            return None;
        }
        let row = reader.next_row().ok()??;
        if !reducer.push_row(row.data(), samples) {
            return None;
        }
    }
    finished(reducer, source, orientation)
}

/// The first frame of a GIF on its logical screen, row by row; what lies outside
/// the frame is transparent, as GPUI's decoder leaves it. Nothing after the first
/// frame is read, so the length of the animation does not matter. The rows of an
/// interlaced frame come in four passes, so it is not decoded here.
///
/// Nothing holds a frame to its screen: `gif` leaves that check to its caller
/// (`DecodeOptions::check_frame_consistency` is off, as in GPUI's decoder), so
/// the frame may start beyond the right or the bottom edge and reach past either,
/// with every field up to 65,535. The part of it that lies on the screen is
/// shown and the rest is cut off, which is what GPUI's decoder does with a GIF
/// within the budget, and the webview with a frame no larger than the screen
/// (ADR 0050). As in GPUI's decoder, every row of the frame has to decode, also
/// those below the screen, and a frame without pixels gives no picture.
fn gif_rows<R: Read>(
    reader: R,
    budget: &DecodeBudget,
    wanted: &dyn Fn() -> bool,
) -> Option<Reduced> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(reader).ok()?;
    let source = (u32::from(decoder.width()), u32::from(decoder.height()));
    let frame = decoder.next_frame_info().ok()??;
    let coding = if frame.interlaced {
        Coding::Passes
    } else {
        Coding::Sequential
    };
    if reduction_refusal(coding).is_some() {
        return None;
    }
    let (left, top) = (usize::from(frame.left), u32::from(frame.top));
    let (frame_width, frame_height) = (usize::from(frame.width), u32::from(frame.height));
    if frame_width == 0 || frame_height == 0 {
        return None;
    }
    let width = source.0 as usize;
    // The part of a frame row that lies on the screen: none of a frame that
    // starts at the right edge or beyond it.
    let left = left.min(width);
    let visible = frame_width.min(width - left);

    let mut reducer = reducer(source, budget, RowOrder::TopDown)?;
    let blank = vec![0u8; width * 4];
    let mut row = blank.clone();
    let mut frame_row = vec![0u8; frame_width * 4];
    // The rows of the frame decoded so far.
    let mut decoded = 0;
    for y in 0..source.1 {
        if !wanted() {
            return None;
        }
        let inside = y >= top && y - top < frame_height;
        let pushed = if inside {
            if !decoder.fill_buffer(&mut frame_row).ok()? {
                return None;
            }
            decoded += 1;
            row[left * 4..(left + visible) * 4].copy_from_slice(&frame_row[..visible * 4]);
            reducer.push_row(&row, Samples::Rgba)
        } else {
            reducer.push_row(&blank, Samples::Rgba)
        };
        if !pushed {
            return None;
        }
    }
    // The rows of the frame below the screen are not shown, and decoded all the
    // same: a frame that ends early gives no picture wherever it ends.
    for _ in decoded..frame_height {
        if !wanted() || !decoder.fill_buffer(&mut frame_row).ok()? {
            return None;
        }
    }
    finished(reducer, source, Orientation::NoTransforms)
}

/// The two headers of a BMP this module reads: the file header and the first 40
/// bytes of the bitmap header, which every header since `BITMAPINFOHEADER` starts
/// with.
const BMP_HEADERS: usize = 54;
const BMP_UNCOMPRESSED: u32 = 0;

/// An uncompressed BMP of 24 or 32 bits a pixel, row by row from the file; this
/// module's own reader, because `image`'s decodes a BMP as one buffer. The fourth
/// byte of a 32-bit pixel is no alpha, as in `image`'s decoder. Every other BMP
/// (a palette, bit fields, run-length coding, the old OS/2 header) is not decoded
/// here.
fn bmp_rows<R: Read + Seek>(
    mut reader: R,
    budget: &DecodeBudget,
    wanted: &dyn Fn() -> bool,
) -> Option<Reduced> {
    let mut header = [0u8; BMP_HEADERS];
    reader.read_exact(&mut header).ok()?;
    let le32 = |at: usize| {
        u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    if &header[..2] != b"BM" {
        return None;
    }
    let (data, header_bytes) = (le32(10), le32(14));
    let (width, height) = (le32(18) as i32, le32(22) as i32);
    let bits = u16::from_le_bytes([header[28], header[29]]);
    let samples = match (header_bytes >= 40, bits, le32(30)) {
        (true, 24, BMP_UNCOMPRESSED) => Some(Samples::Bgr),
        (true, 32, BMP_UNCOMPRESSED) => Some(Samples::Bgrx),
        _ => None,
    };
    let coding = if samples.is_some() {
        Coding::Sequential
    } else {
        Coding::OtherSamples
    };
    if reduction_refusal(coding).is_some() || width <= 0 || height == 0 {
        return None;
    }
    let samples = samples?;
    // A positive height: the last row comes first.
    let order = if height > 0 {
        RowOrder::BottomUp
    } else {
        RowOrder::TopDown
    };
    let source = (width.unsigned_abs(), height.unsigned_abs());
    let mut reducer = reducer(source, budget, order)?;
    let row_bytes = source.0 as usize * samples.bytes();
    // A row is padded to four bytes.
    let mut row = vec![0u8; row_bytes.div_ceil(4) * 4];
    reader.seek(SeekFrom::Start(u64::from(data))).ok()?;
    for _ in 0..source.1 {
        if !wanted() {
            return None;
        }
        reader.read_exact(&mut row).ok()?;
        if !reducer.push_row(&row[..row_bytes], samples) {
            return None;
        }
    }
    finished(reducer, source, Orientation::NoTransforms)
}

/// A sequential JPEG, decoded at the scale the budget allows. The decoder holds
/// the planes and the pixels of the scaled picture, never those of the full one.
/// It keeps every coefficient of a progressive JPEG until the last scan and
/// decodes a lossless one at its full size, so neither is decoded here; nor is a
/// CMYK or 16-bit one, whose samples this module does not convert.
fn jpeg_scaled<R: Read>(
    reader: R,
    budget: &DecodeBudget,
    wanted: &dyn Fn() -> bool,
) -> Option<Reduced> {
    use jpeg_decoder::{CodingProcess, PixelFormat};

    let mut decoder = jpeg_decoder::Decoder::new(reader);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let source = (u32::from(info.width), u32::from(info.height));
    let coding = match (info.coding_process, info.pixel_format) {
        (CodingProcess::DctSequential, PixelFormat::L8 | PixelFormat::RGB24) => Coding::Sequential,
        (CodingProcess::DctSequential, _) => Coding::OtherSamples,
        _ => Coding::Passes,
    };
    if reduction_refusal(coding).is_some() {
        return None;
    }
    let orientation = orientation_of(decoder.exif_data());
    let denominator = budget.jpeg_denominator(source.0, source.1)?;
    let request = |length: u32| u16::try_from(length.div_ceil(denominator)).ok();
    let (width, height) = decoder.scale(request(source.0)?, request(source.1)?).ok()?;
    let (width, height) = (u32::from(width), u32::from(height));
    if !budget.holds(width, height, 1) {
        return None;
    }
    let count = width as usize * height as usize;
    decoder.set_max_decoding_buffer_size(count.checked_mul(4)?);
    let pixels = decoder.decode().ok()?;
    if !wanted() {
        return None;
    }
    let mut bgra = Vec::new();
    bgra.try_reserve_exact(count.checked_mul(4)?).ok()?;
    match decoder.info()?.pixel_format {
        PixelFormat::RGB24 if pixels.len() == count * 3 => {
            for pixel in pixels.as_chunks::<3>().0.iter() {
                bgra.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
            }
        }
        PixelFormat::L8 if pixels.len() == count => {
            for gray in &pixels {
                bgra.extend_from_slice(&[*gray, *gray, *gray, 255]);
            }
        }
        _ => return None,
    }
    drop(pixels);
    oriented(
        Bitmap {
            width,
            height,
            bgra,
        },
        source,
        orientation,
    )
}

/// The first frame of an animated WebP on its canvas, decoded alone: one frame is
/// held instead of all of them. `None` when the canvas itself is over the budget.
pub fn webp_first_frame(bytes: &[u8], budget: &DecodeBudget) -> Option<Bitmap> {
    let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
    // As GPUI's decoder sets it for an animation.
    decoder.set_background_color(image::Rgba([0, 0, 0, 0])).ok();
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || !budget.holds(width, height, 1) {
        return None;
    }
    let mut image = DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    for pixel in image.as_chunks_mut::<4>().0.iter_mut() {
        pixel.swap(0, 2);
    }
    Some(Bitmap {
        width,
        height,
        bgra: image.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use media_tagger_client::lightbox::{
        decode_plan, DecodeBudget, DecodePlan, PictureFormat, Reduction,
    };

    use super::{declared, reduce, Declared};

    fn jpeg_with_app1_prefix(width: u32, height: u32, app1_segments: usize) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([40, 120, 200]));
        let mut raw = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut raw, 50)
            .encode_image(&image)
            .expect("encode jpeg");
        assert_eq!(&raw[..2], &[0xff, 0xd8]);

        // Inject large APP1 metadata segments right after SOI so SOF lies past HEAD_BYTES (64 KiB).
        let mut out = Vec::with_capacity(raw.len() + app1_segments * 40_004);
        out.extend_from_slice(&raw[..2]);
        for _ in 0..app1_segments {
            let payload_len: u16 = 40_000;
            out.extend_from_slice(&[0xff, 0xe1]);
            out.extend_from_slice(&(payload_len + 2).to_be_bytes());
            out.resize(out.len() + usize::from(payload_len), 0);
        }
        out.extend_from_slice(&raw[2..]);
        out
    }

    #[test]
    fn declared_accepts_jpegs_over_16384_px_so_decode_plan_reduces_them() {
        // 20,000 x 16 and 16 x 20,000 both exceed zune-jpeg's default 16,384 px limit
        // while staying within MAX_STREAMED_SIDE (65,535). Two 40 KiB APP1 segments push
        // SOF beyond HEAD_BYTES (64 KiB) so FilePlan::Read routes through `declared`.
        for (width, height) in [(20_000, 16), (16, 20_000)] {
            let bytes = jpeg_with_app1_prefix(width, height, 2);
            let info = declared(PictureFormat::Jpeg, &bytes)
                .expect("sequential JPEG > 16,384 px must declare its size");
            assert_eq!(
                info,
                Declared {
                    size: (width, height),
                    first_frame: None,
                }
            );
            assert_eq!(
                decode_plan(
                    PictureFormat::Jpeg,
                    Some(info.size),
                    1,
                    &DecodeBudget::LIGHTBOX
                ),
                DecodePlan::Reduce(Reduction::Scaled)
            );
            let reduced = reduce(
                PictureFormat::Jpeg,
                Cursor::new(&bytes),
                &DecodeBudget::LIGHTBOX,
                &|| true,
            )
            .expect("scaled JPEG decode should succeed");
            assert_eq!(reduced.natural, (width, height));
            assert!(DecodeBudget::LIGHTBOX.holds(reduced.bitmap.width, reduced.bitmap.height, 1));
        }
    }
}
