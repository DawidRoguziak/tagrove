//! A picture over the lightbox's decode budget is shown reduced (ADR 0050): the
//! decoders of `media::reduce` on synthetic pictures made here, the route a file
//! takes through `media::load_file` and `media::decode`, and `Originals` with a
//! picture over the real budget.
//!
//! Most cases use a budget of a few thousand pixels, so that a picture "over the
//! budget" is small and the decode fast; the cases with the lightbox's own budget
//! use a picture that is over its longest side, which is thin. The peak memory of a
//! reduced decode is measured in `tests/large_picture_memory.rs`.

use std::{
    borrow::Cow,
    io::{Cursor, Read, Seek, SeekFrom},
    sync::atomic::{AtomicU64, Ordering},
};

use gpui::{AppContext as _, TestAppContext};
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, ImageEncoder as _};
use media_tagger_client::lightbox::{
    probe_dimensions, DecodeBudget, FileLimits, LoadState, MediaSource, PictureFormat, StageKind,
    MAX_SIDE,
};
use media_tagger_gpui::media::{
    self,
    reduce::{self, Bitmap, Reduced},
    Loaded, Originals,
};

const WANTED: &dyn Fn() -> bool = &|| true;

/// Holds every picture of these tests: nothing is reduced.
const ROOMY: DecodeBudget = DecodeBudget {
    max_side: 4096,
    max_pixels: 1 << 24,
};

/// Holds 32 x 24 pixels of a 64 x 48 picture.
const TIGHT: DecodeBudget = DecodeBudget {
    max_side: 1000,
    max_pixels: 768,
};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;

/// Red, green, blue and alpha of the test picture at a pixel: four quadrants of
/// different colours (so a flip, a turn or swapped channels show), a gradient
/// inside each (so an average differs from a sample) and, with `alpha`, a
/// transparent band.
fn pixel(x: u32, y: u32, alpha: bool) -> [u8; 4] {
    let shade = ((x * 3 + y * 5) % 64) as u8;
    let [red, green, blue] = match (x < WIDTH / 2, y < HEIGHT / 2) {
        (true, true) => [200 + shade / 2, shade, shade],
        (false, true) => [shade, 190 + shade, shade / 2],
        (true, false) => [shade / 2, shade, 180 + shade],
        (false, false) => [220, 220 - shade, 30 + shade],
    };
    let alpha = if alpha && (20..28).contains(&y) {
        (x * 4) as u8
    } else {
        255
    };
    [red, green, blue, alpha]
}

fn rgba_pixels() -> Vec<u8> {
    (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).flat_map(move |x| pixel(x, y, true)))
        .collect()
}

fn rgb_pixels() -> Vec<u8> {
    (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).flat_map(move |x| pixel(x, y, false).into_iter().take(3)))
        .collect()
}

fn gray_pixels() -> Vec<u8> {
    (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| pixel(x, y, false)[1]))
        .collect()
}

/// A PNG of `data`; `configure` sets what the plain encoder does not.
fn png_of(
    width: u32,
    height: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    data: &[u8],
    configure: impl FnOnce(&mut png::Info<'static>),
) -> Vec<u8> {
    let mut info = png::Info::with_size(width, height);
    info.color_type = color;
    info.bit_depth = depth;
    configure(&mut info);
    let mut bytes = Vec::new();
    let mut writer = png::Encoder::with_info(&mut bytes, info)
        .expect("a PNG encoder")
        .write_header()
        .expect("a PNG header");
    writer.write_image_data(data).expect("PNG pixels");
    writer.finish().expect("a PNG");
    bytes
}

fn png_rgb() -> Vec<u8> {
    png_of(
        WIDTH,
        HEIGHT,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &rgb_pixels(),
        |_| {},
    )
}

fn png_rgba() -> Vec<u8> {
    png_of(
        WIDTH,
        HEIGHT,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &rgba_pixels(),
        |_| {},
    )
}

/// Every kind of PNG the decoder turns into eight-bit samples.
fn pngs() -> Vec<(&'static str, Vec<u8>)> {
    let gray_alpha: Vec<u8> = (0..HEIGHT)
        .flat_map(|y| {
            (0..WIDTH).flat_map(move |x| {
                let [_, green, _, alpha] = pixel(x, y, true);
                [green, alpha]
            })
        })
        .collect();
    let rgba_16: Vec<u8> = rgba_pixels()
        .into_iter()
        .flat_map(|sample| [sample, sample])
        .collect();
    // A palette of four colours, the third transparent, two bits a pixel.
    let indexed: Vec<u8> = (0..HEIGHT)
        .flat_map(|y| {
            (0..WIDTH / 4).map(move |quad| {
                (0..4).fold(0u8, |byte, at| {
                    let x = quad * 4 + at;
                    let index = u8::from(x >= WIDTH / 2) + 2 * u8::from(y >= HEIGHT / 2);
                    byte << 2 | index
                })
            })
        })
        .collect();
    vec![
        ("rgb", png_rgb()),
        ("rgba", png_rgba()),
        (
            "gray",
            png_of(
                WIDTH,
                HEIGHT,
                png::ColorType::Grayscale,
                png::BitDepth::Eight,
                &gray_pixels(),
                |_| {},
            ),
        ),
        (
            "gray with alpha",
            png_of(
                WIDTH,
                HEIGHT,
                png::ColorType::GrayscaleAlpha,
                png::BitDepth::Eight,
                &gray_alpha,
                |_| {},
            ),
        ),
        (
            "16 bits",
            png_of(
                WIDTH,
                HEIGHT,
                png::ColorType::Rgba,
                png::BitDepth::Sixteen,
                &rgba_16,
                |_| {},
            ),
        ),
        (
            "palette",
            png_of(
                WIDTH,
                HEIGHT,
                png::ColorType::Indexed,
                png::BitDepth::Two,
                &indexed,
                |info| {
                    info.palette = Some(Cow::Borrowed(&[
                        250, 10, 20, 30, 240, 50, 60, 70, 230, 255, 255, 255,
                    ]));
                    info.trns = Some(Cow::Borrowed(&[255, 255, 0, 128]));
                },
            ),
        ),
    ]
}

fn jpeg_of(width: u32, height: u32, data: &[u8], color: ExtendedColorType) -> Vec<u8> {
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, 95)
        .write_image(data, width, height, color)
        .expect("a JPEG");
    bytes
}

fn jpeg_rgb() -> Vec<u8> {
    jpeg_of(WIDTH, HEIGHT, &rgb_pixels(), ExtendedColorType::Rgb8)
}

/// `jpeg` with `segment` (a marker, its length and its data) after the start
/// marker.
fn jpeg_with_segment(jpeg: &[u8], marker: u8, data: &[u8]) -> Vec<u8> {
    let mut bytes = jpeg[..2].to_vec();
    bytes.extend_from_slice(&[0xff, marker]);
    bytes.extend_from_slice(&(data.len() as u16 + 2).to_be_bytes());
    bytes.extend_from_slice(data);
    bytes.extend_from_slice(&jpeg[2..]);
    bytes
}

/// An EXIF block that says nothing but the orientation.
fn exif(orientation: u16) -> Vec<u8> {
    let mut tiff = b"II*\0".to_vec();
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x0112u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&[orientation as u8, 0, 0, 0]);
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff
}

/// An uncompressed BMP: `height` rows of `width` pixels of `bits` bits, the last
/// row first unless `top_down`.
fn bmp_of(bits: u16, top_down: bool) -> Vec<u8> {
    let bytes_per_pixel = usize::from(bits / 8);
    let row_bytes = (WIDTH as usize * bytes_per_pixel).div_ceil(4) * 4;
    let mut bytes = b"BM".to_vec();
    bytes.extend_from_slice(&(54 + row_bytes as u32 * HEIGHT).to_le_bytes());
    bytes.extend_from_slice(&[0; 4]);
    bytes.extend_from_slice(&54u32.to_le_bytes());
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&(WIDTH as i32).to_le_bytes());
    let height = if top_down {
        -(HEIGHT as i32)
    } else {
        HEIGHT as i32
    };
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(&[0; 24]);
    let rows: Vec<u32> = if top_down {
        (0..HEIGHT).collect()
    } else {
        (0..HEIGHT).rev().collect()
    };
    for y in rows {
        let mut row = Vec::with_capacity(row_bytes);
        for x in 0..WIDTH {
            let [red, green, blue, _] = pixel(x, y, false);
            row.extend_from_slice(&[blue, green, red]);
            if bytes_per_pixel == 4 {
                // No alpha: a decoder that took it for one would show nothing.
                row.push(0);
            }
        }
        row.resize(row_bytes, 0);
        bytes.extend_from_slice(&row);
    }
    bytes
}

/// A GIF whose screen is the test size and whose first frame covers a part of it,
/// with a transparent colour, followed by a second frame of another colour.
fn gif_of(interlaced: bool) -> Vec<u8> {
    let palette = [250, 10, 20, 30, 240, 50, 60, 70, 230, 255, 255, 255];
    let mut bytes = Vec::new();
    {
        let mut encoder =
            gif::Encoder::new(&mut bytes, WIDTH as u16, HEIGHT as u16, &palette).expect("a GIF");
        let (left, top, width, height) = (8u16, 4u16, 48u16, 40u16);
        let first: Vec<u8> = (0..height)
            .flat_map(|y| (0..width).map(move |x| ((x / 12 + y / 10) % 4) as u8))
            .collect();
        encoder
            .write_frame(&gif::Frame {
                left,
                top,
                width,
                height,
                transparent: Some(3),
                interlaced,
                buffer: Cow::Owned(first),
                ..gif::Frame::default()
            })
            .expect("the first frame");
        encoder
            .write_frame(&gif::Frame {
                width: WIDTH as u16,
                height: HEIGHT as u16,
                buffer: Cow::Owned(vec![1; (WIDTH * HEIGHT) as usize]),
                ..gif::Frame::default()
            })
            .expect("the second frame");
    }
    bytes
}

/// The colours of the frame of [`gif_with_frame`], by index.
const FRAME_PALETTE: [u8; 12] = [250, 10, 20, 30, 240, 50, 60, 70, 230, 255, 255, 255];

/// The screen of the test size.
const SCREEN: (u16, u16) = (WIDTH as u16, HEIGHT as u16);

/// The colour index of a pixel of that frame's data.
fn frame_index(x: usize, y: usize) -> u8 {
    ((x / 3 + y / 2) % 3) as u8
}

/// A GIF of one frame whose descriptor is held to nothing: its screen is
/// Encodes the base GIF for `screen` and `data` once and returns `(bytes, descriptor_offset)`
/// so callers varying only the 8-byte image descriptor can patch it in place without repeating
/// LZW encoding.
fn gif_template(screen: (u16, u16), data: (u16, u16)) -> (Vec<u8>, usize) {
    let mut bytes = Vec::new();
    {
        let mut encoder =
            gif::Encoder::new(&mut bytes, data.0, data.1, &FRAME_PALETTE).expect("a GIF");
        let pixels: Vec<u8> = (0..usize::from(data.1))
            .flat_map(|y| (0..usize::from(data.0)).map(move |x| frame_index(x, y)))
            .collect();
        encoder
            .write_frame(&gif::Frame {
                width: data.0,
                height: data.1,
                buffer: Cow::Owned(pixels),
                ..gif::Frame::default()
            })
            .expect("the frame");
    }
    bytes[6..8].copy_from_slice(&screen.0.to_le_bytes());
    bytes[8..10].copy_from_slice(&screen.1.to_le_bytes());
    // After the header, the screen and the table of four colours: extensions, if
    // the encoder wrote any, and the frame.
    let mut at = 13 + FRAME_PALETTE.len();
    while bytes[at] == 0x21 {
        at += 2;
        while bytes[at] != 0 {
            at += 1 + usize::from(bytes[at]);
        }
        at += 1;
    }
    assert_eq!(bytes[at], 0x2c, "the frame's descriptor");
    (bytes, at)
}

fn patch_gif_descriptor(bytes: &mut [u8], at: usize, descriptor: [u16; 4]) {
    for (field, value) in descriptor.iter().enumerate() {
        bytes[at + 1 + 2 * field..][..2].copy_from_slice(&value.to_le_bytes());
    }
}

/// `screen`, the frame's data are `data.1` rows of `data.0` pixels, and its descriptor
/// says left, top, width and height as given. The encoder writes a frame that fits
/// its screen; the screen and the descriptor are then written over.
fn gif_with_frame(screen: (u16, u16), data: (u16, u16), descriptor: [u16; 4]) -> Vec<u8> {
    let (mut bytes, at) = gif_template(screen, data);
    patch_gif_descriptor(&mut bytes, at, descriptor);
    bytes
}

/// What is shown of that GIF: the part of the frame that lies on the screen and
/// nothing, transparent, around it. Blue, green, red, alpha. The data are one
/// run of pixels, which the descriptor's width cuts into rows.
fn screen_of(screen: (u16, u16), data: (u16, u16), descriptor: [u16; 4]) -> Vec<u8> {
    let [left, top, width, height] = descriptor.map(usize::from);
    let data_width = usize::from(data.0);
    let mut pixels = Vec::with_capacity(usize::from(screen.0) * usize::from(screen.1) * 4);
    for y in 0..usize::from(screen.1) {
        for x in 0..usize::from(screen.0) {
            if x >= left && x - left < width && y >= top && y - top < height {
                let at = (y - top) * width + (x - left);
                let index = usize::from(frame_index(at % data_width, at / data_width));
                let color = &FRAME_PALETTE[index * 3..][..3];
                pixels.extend_from_slice(&[color[2], color[1], color[0], 255]);
            } else {
                pixels.extend_from_slice(&[0; 4]);
            }
        }
    }
    pixels
}

/// First frames that do not lie within their screen and whose data are whole: a
/// name, the size of the data and the descriptor.
fn frames_off_the_screen() -> Vec<(&'static str, (u16, u16), [u16; 4])> {
    vec![
        ("right of the screen", (16, 12), [100, 4, 16, 12]),
        ("at the right edge", (16, 12), [64, 4, 16, 12]),
        ("below the screen", (16, 12), [8, 100, 16, 12]),
        ("at the bottom edge", (16, 12), [8, 48, 16, 12]),
        (
            "right of and below the screen",
            (16, 12),
            [100, 100, 16, 12],
        ),
        ("across the right edge", (16, 12), [56, 4, 16, 12]),
        ("across the bottom edge", (16, 12), [8, 40, 16, 12]),
        ("across the corner", (16, 12), [56, 40, 16, 12]),
        ("larger than the screen", (100, 60), [0, 0, 100, 60]),
        (
            "larger than the screen and moved",
            (100, 60),
            [10, 6, 100, 60],
        ),
        ("the widest row there is", (65535, 1), [0, 10, 65535, 1]),
        (
            "the widest row, as far right as a field says",
            (65535, 1),
            [65535, 0, 65535, 1],
        ),
        (
            "the tallest column, as far down as a field says",
            (1, 65535),
            [0, 65535, 1, 65535],
        ),
        ("a pixel at the far corner", (1, 1), [65535, 65535, 1, 1]),
    ]
}

/// First frames that give no picture: without pixels, or with fewer rows of data
/// than the descriptor says.
fn frames_without_a_picture() -> Vec<(&'static str, (u16, u16), [u16; 4])> {
    vec![
        ("a frame without columns", (16, 12), [8, 4, 0, 12]),
        ("a frame without rows", (16, 12), [8, 4, 16, 0]),
        (
            "a frame that ends early on the screen",
            (16, 12),
            [8, 4, 16, 24],
        ),
        (
            "a frame that ends early below the screen",
            (16, 12),
            [8, 40, 16, 24],
        ),
        (
            "a frame that ends early beside the screen",
            (16, 12),
            [100, 4, 16, 24],
        ),
    ]
}

/// A lossless WebP of one colour.
fn webp_of(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
        .write_image(
            &color.repeat((width * height) as usize),
            width,
            height,
            ExtendedColorType::Rgba8,
        )
        .expect("a WebP");
    bytes
}

fn le24(value: u32) -> [u8; 3] {
    let bytes = value.to_le_bytes();
    [bytes[0], bytes[1], bytes[2]]
}

/// An animated WebP: one frame of each colour on a canvas of the frames' size.
fn animated_webp(width: u32, height: u32, colors: &[[u8; 4]]) -> Vec<u8> {
    let mut body = b"WEBPVP8X".to_vec();
    body.extend_from_slice(&10u32.to_le_bytes());
    // Animation and alpha.
    body.extend_from_slice(&[0x12, 0, 0, 0]);
    body.extend_from_slice(&le24(width - 1));
    body.extend_from_slice(&le24(height - 1));
    body.extend_from_slice(b"ANIM");
    body.extend_from_slice(&6u32.to_le_bytes());
    body.extend_from_slice(&[0; 6]);
    for color in colors {
        // The frame's picture: the chunk a still file of it holds after its header.
        let still = webp_of(width, height, *color);
        let picture = &still[12..];
        body.extend_from_slice(b"ANMF");
        body.extend_from_slice(&(16 + picture.len() as u32).to_le_bytes());
        body.extend_from_slice(&[0; 6]);
        body.extend_from_slice(&le24(width - 1));
        body.extend_from_slice(&le24(height - 1));
        body.extend_from_slice(&le24(100));
        body.push(0);
        body.extend_from_slice(picture);
        if picture.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&body);
    bytes
}

/// The pixels GPUI's decoder gives for `bytes` (it decodes with `image` and swaps
/// red and blue), as blue, green, red, alpha.
fn whole(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let image = image::load_from_memory(bytes)
        .expect("the reference decode")
        .into_rgba8();
    let (width, height) = image.dimensions();
    let mut pixels = image.into_raw();
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel.swap(0, 2);
    }
    (width, height, pixels)
}

fn reduced(format: PictureFormat, bytes: &[u8], budget: &DecodeBudget) -> Option<Reduced> {
    reduce::reduce(format, Cursor::new(bytes), budget, WANTED)
}

/// The mean of `pixels` (`width` pixels a row) over each cell of a grid of `target`
/// cells, colours weighted by alpha: what an area filter gives when the cells hold
/// whole pixels.
fn mean_cells(width: u32, height: u32, pixels: &[u8], target: (u32, u32)) -> Vec<u8> {
    let (cell_width, cell_height) = (width / target.0, height / target.1);
    assert_eq!(
        (cell_width * target.0, cell_height * target.1),
        (width, height)
    );
    let mut means = Vec::new();
    for cell_y in 0..target.1 {
        for cell_x in 0..target.0 {
            let mut sums = [0f64; 4];
            let mut alphas = 0f64;
            for y in cell_y * cell_height..(cell_y + 1) * cell_height {
                for x in cell_x * cell_width..(cell_x + 1) * cell_width {
                    let at = ((y * width + x) * 4) as usize;
                    let alpha = f64::from(pixels[at + 3]);
                    // A transparent pixel keeps a little weight, so that a cell
                    // of nothing else has their colour.
                    let weight = alpha * 256.0 + 1.0;
                    for channel in 0..3 {
                        sums[channel] += f64::from(pixels[at + channel]) * weight;
                    }
                    sums[3] += weight;
                    alphas += alpha;
                }
            }
            let count = f64::from(cell_width * cell_height);
            for sum in &sums[..3] {
                means.push((sum / sums[3]).round() as u8);
            }
            means.push((alphas / count).round() as u8);
        }
    }
    means
}

fn assert_close(actual: &[u8], expected: &[u8], tolerance: u8, what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: the number of bytes");
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert!(
            actual.abs_diff(*expected) <= tolerance,
            "{what}: byte {index} of pixel {} is {actual}, expected {expected}",
            index / 4
        );
    }
}

/// Every picture that has a decode in rows or at a scale, with how far its pixels
/// may be from those of GPUI's decoder: none, one step for 16-bit samples (cut
/// here, rounded there), and a few for a JPEG, which another decoder decodes.
fn decodable() -> Vec<(String, PictureFormat, Vec<u8>, u8)> {
    let mut pictures: Vec<(String, PictureFormat, Vec<u8>, u8)> = pngs()
        .into_iter()
        .map(|(name, bytes)| {
            let tolerance = u8::from(name == "16 bits");
            (format!("PNG, {name}"), PictureFormat::Png, bytes, tolerance)
        })
        .collect();
    for (bits, top_down) in [(24, false), (24, true), (32, false), (32, true)] {
        pictures.push((
            format!("BMP, {bits} bits, top down {top_down}"),
            PictureFormat::Bmp,
            bmp_of(bits, top_down),
            0,
        ));
    }
    pictures.push(("GIF".into(), PictureFormat::Gif, gif_of(false), 0));
    pictures.push(("JPEG".into(), PictureFormat::Jpeg, jpeg_rgb(), 6));
    pictures.push((
        "JPEG, gray".into(),
        PictureFormat::Jpeg,
        jpeg_of(WIDTH, HEIGHT, &gray_pixels(), ExtendedColorType::L8),
        6,
    ));
    pictures
}

/// With room for all of it, a picture comes out of the decoders of this path as it
/// comes out of GPUI's: the same channels, rows, palette and transparency.
#[test]
fn a_picture_within_the_budget_is_decoded_as_gpui_decodes_it() {
    for (name, format, bytes, tolerance) in decodable() {
        let (width, height, expected) = whole(&bytes);
        assert_eq!((width, height), (WIDTH, HEIGHT), "{name}");
        let picture = reduced(format, &bytes, &ROOMY).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(picture.natural, (WIDTH, HEIGHT), "{name}");
        assert_eq!(
            (picture.bitmap.width, picture.bitmap.height),
            (WIDTH, HEIGHT),
            "{name}"
        );
        assert_close(&picture.bitmap.bgra, &expected, tolerance, &name);
    }
}

/// Over the pixel budget, the rows of a picture are reduced by area to the size
/// the budget holds, and the real size is kept beside the pixels. A JPEG is decoded
/// at a half instead, which is the mean of each 2 x 2 block up to what the decoder
/// rounds.
#[test]
fn a_picture_over_the_pixel_budget_is_reduced_by_area() {
    assert_eq!(TIGHT.reduced_size(WIDTH, HEIGHT), Some((32, 24)));
    assert_eq!(TIGHT.jpeg_denominator(WIDTH, HEIGHT), Some(2));
    for (name, format, bytes, tolerance) in decodable() {
        let (width, height, pixels) = whole(&bytes);
        let expected = mean_cells(width, height, &pixels, (32, 24));
        let picture = reduced(format, &bytes, &TIGHT).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(picture.natural, (WIDTH, HEIGHT), "{name}: the real size");
        assert_eq!(
            (picture.bitmap.width, picture.bitmap.height),
            (32, 24),
            "{name}"
        );
        assert!(TIGHT.holds(picture.bitmap.width, picture.bitmap.height, 1));
        // The mean of means that were rounded, or that another decoder made.
        let tolerance = if format == PictureFormat::Jpeg {
            12
        } else {
            tolerance + 1
        };
        assert_close(&picture.bitmap.bgra, &expected, tolerance, &name);
    }
}

/// A size the budget does not divide: the result is the size the client's rule
/// gives, and a plain picture keeps its colour to the last pixel of the last row.
#[test]
fn a_reduction_by_a_fraction_fills_every_pixel() {
    let budget = DecodeBudget {
        max_side: 50,
        max_pixels: 2000,
    };
    let (width, height) = (61, 47);
    let png = png_of(
        width,
        height,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &[40u8, 90, 200].repeat((width * height) as usize),
        |_| {},
    );
    let picture = reduced(PictureFormat::Png, &png, &budget).expect("a reduced picture");
    let target = budget.reduced_size(width, height).unwrap();
    assert_eq!((picture.bitmap.width, picture.bitmap.height), target);
    assert_eq!(
        picture.bitmap.bgra.len(),
        (target.0 * target.1 * 4) as usize
    );
    for pixel in picture.bitmap.bgra.as_chunks::<4>().0.iter() {
        assert_eq!(*pixel, [200, 90, 40, 255]);
    }
}

fn written(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
    let media = tempfile::tempdir().expect("a temporary media directory");
    let path = media.path().join(name);
    std::fs::write(&path, bytes).expect("write a synthetic picture");
    (media, path)
}

/// A PNG one pixel over the longest side the lightbox holds.
fn wide_png() -> Vec<u8> {
    let (width, height) = (MAX_SIDE + 1, 3);
    let data: Vec<u8> = (0..height)
        .flat_map(|_| (0..width).map(|x| if x < width / 2 { 40 } else { 220 }))
        .collect();
    png_of(
        width,
        height,
        png::ColorType::Grayscale,
        png::BitDepth::Eight,
        &data,
        |_| {},
    )
}

/// With the lightbox's own budget: a picture over the longest side is decoded as
/// its file is read, to the longest side.
#[test]
fn a_png_over_the_longest_side_of_the_lightbox_is_reduced_as_its_file_is_read() {
    let (_media, path) = written("wide.png", &wide_png());
    let loaded = media::load_file(
        &path,
        &DecodeBudget::LIGHTBOX,
        &FileLimits::LIGHTBOX,
        WANTED,
    );
    let Some(Loaded::Reduced(picture)) = loaded else {
        panic!("the picture was not decoded from its file");
    };
    assert_eq!(picture.natural, (MAX_SIDE + 1, 3));
    assert_eq!((picture.bitmap.width, picture.bitmap.height), (MAX_SIDE, 2));
    let row = &picture.bitmap.bgra[..MAX_SIDE as usize * 4];
    assert_eq!(&row[..4], [40, 40, 40, 255]);
    assert_eq!(&row[row.len() - 4..], [220, 220, 220, 255]);
}

#[test]
fn a_jpeg_over_the_longest_side_of_the_lightbox_is_decoded_at_a_half() {
    let (width, height) = (MAX_SIDE + 1, 8);
    let jpeg = jpeg_of(
        width,
        height,
        &vec![128u8; (width * height) as usize],
        ExtendedColorType::L8,
    );
    let (_media, path) = written("wide.jpg", &jpeg);
    let loaded = media::load_file(
        &path,
        &DecodeBudget::LIGHTBOX,
        &FileLimits::LIGHTBOX,
        WANTED,
    );
    let Some(Loaded::Reduced(picture)) = loaded else {
        panic!("the picture was not decoded from its file");
    };
    assert_eq!(picture.natural, (width, height));
    assert_eq!(
        (picture.bitmap.width, picture.bitmap.height),
        (width.div_ceil(2), 4)
    );
    assert_close(
        &picture.bitmap.bgra[..4],
        &[128, 128, 128, 255],
        2,
        "the first pixel",
    );
}

/// A file within the budget is read whole, as before; one too large to read is
/// decoded from the file if its format has rows, and refused if not.
#[test]
fn a_file_is_read_whole_or_decoded_as_it_is_read() {
    let png = png_rgb();
    let (_media, path) = written("picture.png", &png);
    let roomy = FileLimits::LIGHTBOX;
    let loaded = media::load_file(&path, &ROOMY, &roomy, WANTED);
    assert!(matches!(loaded, Some(Loaded::Bytes(bytes)) if bytes == png));
    assert!(matches!(
        media::load_file(&path, &TIGHT, &roomy, WANTED),
        Some(Loaded::Reduced(_))
    ));
    assert!(media::load_file(&path, &TIGHT, &roomy, &|| false).is_none());

    // The file is over what is read into memory: decoded from the file, at its
    // own size.
    let small = FileLimits {
        read: png.len() as u64 - 1,
        stream: png.len() as u64,
    };
    let Some(Loaded::Reduced(picture)) = media::load_file(&path, &ROOMY, &small, WANTED) else {
        panic!("the picture was not decoded from its file");
    };
    assert_eq!(
        (picture.bitmap.width, picture.bitmap.height),
        (WIDTH, HEIGHT)
    );
    assert_close(&picture.bitmap.bgra, &whole(&png).2, 0, "the PNG");
    // And over what is decoded from a file at all.
    let smaller = FileLimits {
        read: 16,
        stream: png.len() as u64 - 1,
    };
    assert!(media::load_file(&path, &ROOMY, &smaller, WANTED).is_none());

    // A WebP has no rows: over the read limit it is refused.
    let webp = webp_of(WIDTH, HEIGHT, [10, 20, 30, 255]);
    let (_media, path) = written("picture.webp", &webp);
    assert!(matches!(
        media::load_file(&path, &ROOMY, &roomy, WANTED),
        Some(Loaded::Bytes(_))
    ));
    let small = FileLimits {
        read: webp.len() as u64 - 1,
        stream: u64::MAX,
    };
    assert!(media::load_file(&path, &ROOMY, &small, WANTED).is_none());

    // Not a picture: refused by its first bytes.
    let (_media, path) = written("picture.jpg", b"not a picture");
    assert!(media::load_file(&path, &ROOMY, &roomy, WANTED).is_none());
}

/// A baseline JPEG whose frame header says it is progressive: the decoder would
/// hold every coefficient of it.
fn progressive_jpeg() -> Vec<u8> {
    let mut jpeg = jpeg_rgb();
    let frame = jpeg
        .windows(2)
        .position(|pair| pair == [0xff, 0xc0])
        .expect("a frame header");
    jpeg[frame + 1] = 0xc2;
    jpeg
}

/// Over the budget, a picture whose coding gives no rows in order keeps the media
/// error: the decoder would hold all of it.
#[test]
fn a_picture_without_a_bounded_decode_is_refused() {
    let interlaced_png = png_of(
        WIDTH,
        HEIGHT,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &rgb_pixels(),
        |info| info.interlaced = true,
    );
    let mut palette_bmp = Vec::new();
    image::codecs::bmp::BmpEncoder::new(&mut palette_bmp)
        .encode(&gray_pixels(), WIDTH, HEIGHT, ExtendedColorType::L8)
        .expect("a BMP with a palette");
    let mut bit_field_bmp = Vec::new();
    image::codecs::bmp::BmpEncoder::new(&mut bit_field_bmp)
        .encode(&rgba_pixels(), WIDTH, HEIGHT, ExtendedColorType::Rgba8)
        .expect("a BMP with bit fields");
    for (name, format, bytes) in [
        ("an Adam7 PNG", PictureFormat::Png, interlaced_png),
        (
            "a progressive JPEG",
            PictureFormat::Jpeg,
            progressive_jpeg(),
        ),
        ("an interlaced GIF", PictureFormat::Gif, gif_of(true)),
        ("a BMP with a palette", PictureFormat::Bmp, palette_bmp),
        ("a BMP with bit fields", PictureFormat::Bmp, bit_field_bmp),
        (
            "a WebP",
            PictureFormat::Webp,
            webp_of(WIDTH, HEIGHT, [10, 20, 30, 255]),
        ),
    ] {
        assert!(reduced(format, &bytes, &TIGHT).is_none(), "{name}");
        let (_media, path) = written("picture", &bytes);
        assert!(
            media::load_file(&path, &TIGHT, &FileLimits::LIGHTBOX, WANTED).is_none(),
            "{name} from its file"
        );
    }
}

/// A file that ends early or holds other bytes than its header promises gives no
/// picture, whatever was decoded up to there.
#[test]
fn a_truncated_or_corrupt_file_gives_no_picture() {
    for (name, format, bytes, _) in decodable() {
        // Half of the file, and little more than a header.
        for kept in [bytes.len() / 2, 60, 12] {
            let cut = reduced(format, &bytes[..kept.min(bytes.len() - 1)], &TIGHT);
            assert!(
                cut.is_none(),
                "{name} cut to {kept} of {} bytes",
                bytes.len()
            );
        }
        assert!(reduced(format, &[], &TIGHT).is_none(), "{name}: no bytes");
    }

    // The pixel data of a PNG no longer inflates.
    let mut png = png_rgb();
    let data = png
        .windows(4)
        .position(|name| name == b"IDAT")
        .expect("pixel data");
    for byte in &mut png[data + 8..data + 40] {
        *byte ^= 0x5a;
    }
    assert!(reduced(PictureFormat::Png, &png, &TIGHT).is_none());

    // Another format than the one asked for.
    assert!(reduced(PictureFormat::Png, &jpeg_rgb(), &TIGHT).is_none());
    assert!(reduced(PictureFormat::Jpeg, &png_rgb(), &TIGHT).is_none());
    assert!(reduced(PictureFormat::Gif, &png_rgb(), &TIGHT).is_none());
    assert!(reduced(PictureFormat::Bmp, &png_rgb(), &TIGHT).is_none());
}

/// The first frame of a GIF is held to its screen by nothing in the file. One that
/// starts beyond the right or the bottom edge, reaches across either or is larger
/// than the screen is cut to the screen, at full size and reduced, from memory and
/// as its file is read; `image`'s decoder shows the same.
#[test]
fn a_gif_frame_that_leaves_its_screen_is_cut_to_the_screen() {
    for (name, data, descriptor) in frames_off_the_screen() {
        let bytes = gif_with_frame(SCREEN, data, descriptor);
        let expected = screen_of(SCREEN, data, descriptor);
        let (width, height, reference) = whole(&bytes);
        assert_eq!((width, height), (WIDTH, HEIGHT), "{name}");
        assert!(reference == expected, "{name}: the reference decode");

        let picture = reduced(PictureFormat::Gif, &bytes, &ROOMY)
            .unwrap_or_else(|| panic!("{name}: with room"));
        assert_eq!(picture.natural, (WIDTH, HEIGHT), "{name}");
        assert_eq!(
            (picture.bitmap.width, picture.bitmap.height),
            (WIDTH, HEIGHT),
            "{name}"
        );
        assert!(picture.bitmap.bgra == expected, "{name}: at full size");

        let means = mean_cells(WIDTH, HEIGHT, &expected, (32, 24));
        let picture = reduced(PictureFormat::Gif, &bytes, &TIGHT)
            .unwrap_or_else(|| panic!("{name}: over the budget"));
        assert_eq!(picture.natural, (WIDTH, HEIGHT), "{name}");
        assert_eq!(
            (picture.bitmap.width, picture.bitmap.height),
            (32, 24),
            "{name}"
        );
        assert_close(&picture.bitmap.bgra, &means, 1, name);

        let (_media, path) = written("picture.gif", &bytes);
        let Some(Loaded::Reduced(streamed)) =
            media::load_file(&path, &TIGHT, &FileLimits::LIGHTBOX, WANTED)
        else {
            panic!("{name}: not decoded from its file");
        };
        assert_eq!(streamed.natural, (WIDTH, HEIGHT), "{name}");
        assert!(
            streamed.bitmap.bgra == picture.bitmap.bgra,
            "{name}: from its file as from memory"
        );
    }
}

/// A frame without pixels, and one whose data end before its last row, give no
/// picture, wherever the missing rows lie: on the screen, below it or beside it.
#[test]
fn a_gif_frame_without_pixels_or_without_its_last_rows_gives_no_picture() {
    for (name, data, descriptor) in frames_without_a_picture() {
        let bytes = gif_with_frame(SCREEN, data, descriptor);
        for budget in [&ROOMY, &TIGHT] {
            assert!(
                reduced(PictureFormat::Gif, &bytes, budget).is_none(),
                "{name}"
            );
        }
        let (_media, path) = written("picture.gif", &bytes);
        assert!(
            media::load_file(&path, &TIGHT, &FileLimits::LIGHTBOX, WANTED).is_none(),
            "{name}: from its file"
        );
    }
}

/// Every combination of small values, values at the edges of the screen and the
/// largest value in the four fields of a frame's descriptor, over data of 16 x 12
/// pixels: none panics, and a picture comes out exactly when the frame has pixels
/// and the data hold them all, cut to the screen.
#[test]
fn no_descriptor_of_a_gif_frame_panics_the_decode() {
    let data = (16u16, 12u16);
    let held = u32::from(data.0) * u32::from(data.1);
    let sides = [0u16, 1, 12, 16, 48, 64, 192, 193, 65535];
    let (mut bytes, at) = gif_template(SCREEN, data);
    for left in [0u16, 1, 63, 64, 65, 65535] {
        for top in [0u16, 1, 47, 48, 49, 65535] {
            for width in sides {
                for height in sides {
                    let descriptor = [left, top, width, height];
                    patch_gif_descriptor(&mut bytes, at, descriptor);
                    let pixels = u32::from(width) * u32::from(height);
                    let shown = pixels > 0 && pixels <= held;

                    let picture = reduced(PictureFormat::Gif, &bytes, &ROOMY);
                    assert_eq!(picture.is_some(), shown, "{descriptor:?}");
                    if let Some(picture) = picture {
                        assert!(
                            picture.bitmap.bgra == screen_of(SCREEN, data, descriptor),
                            "{descriptor:?}: the pixels"
                        );
                    }
                    let picture = reduced(PictureFormat::Gif, &bytes, &TIGHT);
                    assert_eq!(picture.is_some(), shown, "{descriptor:?}, reduced");
                }
            }
        }
    }
}

/// The reader of BMP rows takes every size and offset from the header: a field at
/// its limits, or one the file does not hold, gives no picture.
#[test]
fn a_bmp_header_at_its_limits_gives_no_picture() {
    let bmp = bmp_of(24, false);
    let with = |at: usize, value: [u8; 4]| {
        let mut bytes = bmp.clone();
        bytes[at..at + 4].copy_from_slice(&value);
        bytes
    };
    const DATA: usize = 10;
    const HEADER: usize = 14;
    const COLUMNS: usize = 18;
    const ROWS: usize = 22;
    for (name, bytes) in [
        ("no width", with(COLUMNS, 0i32.to_le_bytes())),
        ("a negative width", with(COLUMNS, (-64i32).to_le_bytes())),
        ("the smallest width", with(COLUMNS, i32::MIN.to_le_bytes())),
        ("the largest width", with(COLUMNS, i32::MAX.to_le_bytes())),
        (
            "a width over the longest side",
            with(COLUMNS, 65_536i32.to_le_bytes()),
        ),
        (
            "a width the file does not hold",
            with(COLUMNS, 65_535i32.to_le_bytes()),
        ),
        ("no height", with(ROWS, 0i32.to_le_bytes())),
        ("the smallest height", with(ROWS, i32::MIN.to_le_bytes())),
        ("the largest height", with(ROWS, i32::MAX.to_le_bytes())),
        (
            "a row more than the file holds",
            with(ROWS, (HEIGHT as i32 + 1).to_le_bytes()),
        ),
        (
            "a row more than the file holds, top down",
            with(ROWS, (-(HEIGHT as i32) - 1).to_le_bytes()),
        ),
        ("pixels beyond the file", with(DATA, u32::MAX.to_le_bytes())),
        (
            "pixels at the end of the file",
            with(DATA, (bmp.len() as u32).to_le_bytes()),
        ),
        (
            "a header shorter than its fields",
            with(HEADER, 12u32.to_le_bytes()),
        ),
    ] {
        for budget in [&ROOMY, &TIGHT] {
            assert!(
                reduced(PictureFormat::Bmp, &bytes, budget).is_none(),
                "{name}"
            );
        }
    }
}

/// A reader that counts what is read from it.
struct Counted<'a> {
    bytes: Cursor<&'a [u8]>,
    read: &'a AtomicU64,
}

impl Read for Counted<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.bytes.read(buffer)?;
        self.read.fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

impl Seek for Counted<'_> {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.bytes.seek(position)
    }
}

/// A picture of `side` pixels a side that does not compress: its file is far
/// longer than what a decoder reads at a time.
fn noise(side: u32) -> Vec<u8> {
    let mut state = 0x2545_f491u32;
    (0..side * side * 3)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 8) as u8
        })
        .collect()
}

/// Another asset is selected while a large picture is decoded: the decode stops at
/// its next read or row, long before the end of the file, and gives nothing.
#[test]
fn a_decode_that_is_no_longer_wanted_stops_early() {
    let side = 512;
    let pixels = noise(side);
    let budget = DecodeBudget {
        max_side: 4096,
        max_pixels: 4096,
    };
    let bmp = {
        let mut bytes = Vec::new();
        image::codecs::bmp::BmpEncoder::new(&mut bytes)
            .encode(&pixels, side, side, ExtendedColorType::Rgb8)
            .expect("a BMP");
        bytes
    };
    for (name, format, bytes) in [
        (
            "PNG",
            PictureFormat::Png,
            png_of(
                side,
                side,
                png::ColorType::Rgb,
                png::BitDepth::Eight,
                &pixels,
                |_| {},
            ),
        ),
        (
            "JPEG",
            PictureFormat::Jpeg,
            jpeg_of(side, side, &pixels, ExtendedColorType::Rgb8),
        ),
        ("BMP", PictureFormat::Bmp, bmp),
    ] {
        let read = AtomicU64::new(0);
        let counted = || Counted {
            bytes: Cursor::new(&bytes[..]),
            read: &read,
        };
        // Wanted to the end: all of it is read and decoded.
        assert!(
            reduce::reduce(format, counted(), &budget, WANTED).is_some(),
            "{name}"
        );
        let all = read.swap(0, Ordering::Relaxed);
        assert!(all as usize >= bytes.len() / 2, "{name}: {all} bytes read");

        // No longer wanted after a few questions.
        let asked = AtomicU64::new(0);
        let wanted = || asked.fetch_add(1, Ordering::Relaxed) < 3;
        assert!(
            reduce::reduce(format, counted(), &budget, &wanted).is_none(),
            "{name}: a stale decode gives nothing"
        );
        let some = read.load(Ordering::Relaxed);
        assert!(
            some < all / 2,
            "{name}: {some} of {all} bytes were read after the picture was no longer wanted"
        );
    }
}

/// The colours of the four corners of a reduced test picture.
fn corners(bitmap: &Bitmap) -> [[u8; 3]; 4] {
    let at = |x: u32, y: u32| {
        let index = ((y * bitmap.width + x) * 4) as usize;
        // Blue, green, red to red, green, blue.
        [
            bitmap.bgra[index + 2],
            bitmap.bgra[index + 1],
            bitmap.bgra[index],
        ]
    };
    let (right, bottom) = (bitmap.width - 1, bitmap.height - 1);
    [at(0, 0), at(right, 0), at(0, bottom), at(right, bottom)]
}

fn dominant(color: [u8; 3]) -> &'static str {
    match color {
        [red, green, blue] if red > 150 && green > 150 && blue < 150 => "yellow",
        [red, green, blue] if red > green && red > blue => "red",
        [red, green, blue] if green > red && green > blue => "green",
        _ => "blue",
    }
}

/// The orientation a file's EXIF block names is applied to the reduced picture, as
/// GPUI's decoder and the webview apply it to a picture within the budget, and the
/// real size is the oriented one.
#[test]
fn a_reduced_picture_is_oriented_as_its_file_says() {
    let upright = reduced(PictureFormat::Jpeg, &jpeg_rgb(), &TIGHT).unwrap();
    assert_eq!(
        corners(&upright.bitmap).map(dominant),
        ["red", "green", "blue", "yellow"]
    );

    // Orientation 6: the picture is turned a quarter clockwise to be upright.
    let mut data = b"Exif\0\0".to_vec();
    data.extend_from_slice(&exif(6));
    let turned = jpeg_with_segment(&jpeg_rgb(), 0xe1, &data);
    let picture = reduced(PictureFormat::Jpeg, &turned, &TIGHT).unwrap();
    assert_eq!(picture.natural, (HEIGHT, WIDTH));
    assert_eq!((picture.bitmap.width, picture.bitmap.height), (24, 32));
    assert_eq!(
        corners(&picture.bitmap).map(dominant),
        ["blue", "red", "yellow", "green"]
    );

    // Orientation 3 in a PNG: upside down.
    let png = png_of(
        WIDTH,
        HEIGHT,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &rgb_pixels(),
        |info| info.exif_metadata = Some(Cow::Owned(exif(3))),
    );
    let picture = reduced(PictureFormat::Png, &png, &TIGHT).unwrap();
    assert_eq!(picture.natural, (WIDTH, HEIGHT));
    assert_eq!(
        corners(&picture.bitmap).map(dominant),
        ["yellow", "blue", "green", "red"]
    );
}

fn decode(
    loaded: Loaded,
    budget: &DecodeBudget,
    cx: &mut TestAppContext,
) -> Option<media::Decoded> {
    let renderer = cx.update(|cx| cx.svg_renderer());
    media::decode(loaded, budget, WANTED, renderer)
}

/// The pixels of a decoded picture without the border of its texture, after
/// checking that the border repeats the picture's edge.
fn frame(decoded: &media::Decoded) -> (u32, u32, Vec<u8>) {
    let size = decoded.picture.size(0);
    let (texture_width, texture_height) = (size.width.0 as usize, size.height.0 as usize);
    let texture = decoded.picture.as_bytes(0).expect("a frame");
    let border = decoded.border as usize;
    let (width, height) = (texture_width - 2 * border, texture_height - 2 * border);
    assert_eq!(
        decoded.pixel_size(),
        Some((width as u32, height as u32)),
        "the picture's own pixels"
    );
    let at = |x: usize, y: usize| &texture[(y * texture_width + x) * 4..][..4];
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..texture_height {
        for x in 0..texture_width {
            // The pixel of the picture this pixel of the texture shows.
            let inner_x = x.clamp(border, border + width - 1);
            let inner_y = y.clamp(border, border + height - 1);
            if (x, y) == (inner_x, inner_y) {
                pixels.extend_from_slice(at(x, y));
            } else {
                assert_eq!(at(x, y), at(inner_x, inner_y), "the border at {x}, {y}");
            }
        }
    }
    (width as u32, height as u32, pixels)
}

/// The bytes of a file that was read whole: within the budget they are decoded by
/// GPUI as before, over it they are reduced from memory.
#[gpui::test]
fn bytes_are_decoded_whole_within_the_budget_and_reduced_over_it(cx: &mut TestAppContext) {
    let png = png_rgba();
    let decoded = decode(Loaded::Bytes(png.clone()), &ROOMY, cx).expect("a picture");
    assert_eq!(decoded.natural, (WIDTH, HEIGHT));
    // Small enough to share a texture page: its texture has a border of its edge.
    assert_eq!(decoded.border, 1);
    assert_eq!(decoded.picture.size(0).width.0 as u32, WIDTH + 2);
    let (width, height, pixels) = frame(&decoded);
    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(pixels, whole(&png).2);

    let decoded = decode(Loaded::Bytes(png.clone()), &TIGHT, cx).expect("a picture");
    assert_eq!(decoded.natural, (WIDTH, HEIGHT), "the real size");
    let (width, height, pixels) = frame(&decoded);
    assert_eq!((width, height), (32, 24));
    assert_close(
        &pixels,
        &mean_cells(WIDTH, HEIGHT, &whole(&png).2, (32, 24)),
        1,
        "the reduced PNG",
    );

    // A JPEG whose frame header lies behind more metadata than the first bytes of
    // the file hold: it is read whole, and reduced once its size is known.
    let mut jpeg = jpeg_rgb();
    for _ in 0..2 {
        jpeg = jpeg_with_segment(&jpeg, 0xe5, &vec![0u8; 40_000]);
    }
    let (_media, path) = written("picture.jpg", &jpeg);
    let loaded = media::load_file(&path, &TIGHT, &FileLimits::LIGHTBOX, WANTED);
    assert!(matches!(loaded, Some(Loaded::Bytes(_))));
    let decoded = decode(loaded.unwrap(), &TIGHT, cx).expect("a picture");
    assert_eq!(decoded.natural, (WIDTH, HEIGHT));
    assert_eq!(frame(&decoded).0, 32);

    // A WebP over the budget has no reduced decode.
    let webp = webp_of(WIDTH, HEIGHT, [10, 20, 30, 255]);
    assert!(decode(Loaded::Bytes(webp.clone()), &TIGHT, cx).is_none());
    assert!(decode(Loaded::Bytes(webp), &ROOMY, cx).is_some());
}

/// An animated WebP whose frames together are over the budget is shown as its
/// first frame, decoded alone, where it was the media error before. Since epic E20
/// one within the budget is its first frame as well: the stage plays the rest from
/// the file (`crate::animations`).
#[gpui::test]
fn an_animation_over_the_budget_for_its_frames_is_decoded_as_its_first_frame(
    cx: &mut TestAppContext,
) {
    let colors = [[200, 30, 40, 255], [10, 220, 30, 255], [20, 40, 210, 255]];
    let webp = animated_webp(32, 24, &colors);
    // The three frames fit: the first is decoded, and the picture is an animation.
    let roomy = DecodeBudget {
        max_side: 64,
        max_pixels: 32 * 24 * 3,
    };
    let decoded = decode(Loaded::Bytes(webp.clone()), &roomy, cx).expect("the animation");
    assert_eq!(decoded.picture.frame_count(), 1);
    assert!(decoded.animated);

    // Two frames fit, three do not.
    let tight = DecodeBudget {
        max_side: 64,
        max_pixels: 32 * 24 * 2,
    };
    let decoded = decode(Loaded::Bytes(webp.clone()), &tight, cx).expect("the first frame");
    assert_eq!(decoded.picture.frame_count(), 1);
    assert_eq!(decoded.natural, (32, 24));
    let (width, height, pixels) = frame(&decoded);
    assert_eq!((width, height), (32, 24));
    // The decoder blends a frame onto its canvas, which rounds.
    assert_close(
        &pixels,
        &[40, 30, 200, 255].repeat(32 * 24),
        1,
        "the first frame's colour",
    );

    // The canvas itself is over the budget: nothing decodes a WebP in rows.
    let tighter = DecodeBudget {
        max_side: 64,
        max_pixels: 32 * 24 - 1,
    };
    assert!(decode(Loaded::Bytes(webp), &tighter, cx).is_none());
}

/// A GIF whose first frame leaves its screen is shown over the budget as GPUI's
/// decoder shows one within it: the part on the screen. And where GPUI's decoder
/// gives no picture (a frame without pixels, data that end early), the reduced
/// decode gives none either, from memory and from the file.
#[gpui::test]
fn a_gif_frame_off_its_screen_is_shown_over_the_budget_as_within_it(cx: &mut TestAppContext) {
    for (name, data, descriptor) in frames_off_the_screen() {
        let bytes = gif_with_frame(SCREEN, data, descriptor);
        let expected = screen_of(SCREEN, data, descriptor);

        let decoded = decode(Loaded::Bytes(bytes.clone()), &ROOMY, cx)
            .unwrap_or_else(|| panic!("{name}: within the budget"));
        let (width, height, pixels) = frame(&decoded);
        assert_eq!((width, height), (WIDTH, HEIGHT), "{name}");
        assert!(pixels == expected, "{name}: GPUI's decoder");

        let decoded = decode(Loaded::Bytes(bytes), &TIGHT, cx)
            .unwrap_or_else(|| panic!("{name}: over the budget"));
        assert_eq!(decoded.natural, (WIDTH, HEIGHT), "{name}");
        let (width, height, pixels) = frame(&decoded);
        assert_eq!((width, height), (32, 24), "{name}");
        assert_close(
            &pixels,
            &mean_cells(WIDTH, HEIGHT, &expected, (32, 24)),
            1,
            name,
        );
    }

    for (name, data, descriptor) in frames_without_a_picture() {
        let bytes = gif_with_frame(SCREEN, data, descriptor);
        assert!(
            decode(Loaded::Bytes(bytes.clone()), &ROOMY, cx).is_none(),
            "{name}: within the budget"
        );
        assert!(
            decode(Loaded::Bytes(bytes.clone()), &TIGHT, cx).is_none(),
            "{name}: reduced from memory"
        );
        let (_media, path) = written("picture.gif", &bytes);
        assert!(
            media::load_file(&path, &TIGHT, &FileLimits::LIGHTBOX, WANTED).is_none(),
            "{name}: reduced from its file"
        );
    }
}

/// The decoder that would decode a picture whole says what it will allocate, and
/// for an honest file that is what the header reader of the client reads as well.
/// The first frame of a GIF declares a size of its own.
#[test]
fn the_decoder_declares_the_size_the_header_reader_reads() {
    for (name, format, bytes, _) in decodable() {
        let declared = reduce::declared(format, &bytes).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(Some(declared.size), probe_dimensions(&bytes), "{name}");
        assert_eq!(declared.size, (WIDTH, HEIGHT), "{name}");
        assert_eq!(
            declared.first_frame,
            (format == PictureFormat::Gif).then_some((48, 40)),
            "{name}"
        );
    }
    let webp = webp_of(WIDTH, HEIGHT, [10, 20, 30, 255]);
    let declared = reduce::declared(PictureFormat::Webp, &webp).expect("a WebP");
    assert_eq!(declared.size, (WIDTH, HEIGHT));
    let animated = animated_webp(32, 24, &[[200, 30, 40, 255], [10, 220, 30, 255]]);
    let declared = reduce::declared(PictureFormat::Webp, &animated).expect("an animation");
    assert_eq!((declared.size, declared.first_frame), ((32, 24), None));

    // What the decoder does not take declares nothing: there is nothing to decode.
    for format in [
        PictureFormat::Png,
        PictureFormat::Jpeg,
        PictureFormat::Bmp,
        PictureFormat::Webp,
        PictureFormat::Gif,
    ] {
        assert_eq!(reduce::declared(format, b"neither"), None, "{format:?}");
    }
    // A GIF without a frame.
    let screen_only = &gif_of(false)[..13 + 12];
    assert_eq!(reduce::declared(PictureFormat::Gif, screen_only), None);
}

/// The first frame of a GIF declares its own size, up to 65,535 a side, and GPUI's
/// decoder allocates the frame at that size before it reads a pixel, whatever the
/// screen. A frame the budget does not hold is decoded row by row instead: it is
/// shown as GPUI's decoder shows it, cut to the screen, and a file that does not
/// hold the rows it declares is the media error.
#[gpui::test]
fn a_gif_frame_that_declares_more_than_the_budget_is_never_decoded_whole(cx: &mut TestAppContext) {
    // Holds the screen and nothing larger.
    let screen_only = DecodeBudget {
        max_side: WIDTH,
        max_pixels: u64::from(WIDTH * HEIGHT),
    };
    for (name, data, descriptor) in [
        ("larger than the screen", (100, 60), [0, 0, 100, 60]),
        (
            "larger than the screen and moved",
            (100, 60),
            [10, 6, 100, 60],
        ),
        ("the widest row there is", (65535, 1), [0, 10, 65535, 1]),
    ] {
        let bytes = gif_with_frame(SCREEN, data, descriptor);
        let declared = reduce::declared(PictureFormat::Gif, &bytes).expect(name);
        assert_eq!(declared.size, (WIDTH, HEIGHT), "{name}");
        assert_eq!(
            declared.first_frame,
            Some((u32::from(descriptor[2]), u32::from(descriptor[3]))),
            "{name}"
        );
        assert!(
            !screen_only.holds(u32::from(descriptor[2]), u32::from(descriptor[3]), 1),
            "{name}: the frame is over the budget"
        );
        let decoded = decode(Loaded::Bytes(bytes), &screen_only, cx)
            .unwrap_or_else(|| panic!("{name}: row by row"));
        assert_eq!(decoded.natural, (WIDTH, HEIGHT), "{name}");
        let (width, height, pixels) = frame(&decoded);
        assert_eq!((width, height), (WIDTH, HEIGHT), "{name}");
        assert!(
            pixels == screen_of(SCREEN, data, descriptor),
            "{name}: the part on the screen"
        );
    }

    // The frame declares 400 megapixels and holds 192 pixels, under the lightbox's
    // own budget: the media error, at once. (The largest frame a descriptor
    // declares, and what its decode holds, are in `tests/large_picture_memory.rs`,
    // whose allocator refuses what a whole decode would ask for.)
    for screen in [SCREEN, (1, 1)] {
        let bytes = gif_with_frame(screen, (16, 12), [0, 0, 20_000, 20_000]);
        assert!(
            decode(Loaded::Bytes(bytes.clone()), &DecodeBudget::LIGHTBOX, cx).is_none(),
            "{screen:?}"
        );
        let (_media, path) = written("picture.gif", &bytes);
        let loaded = media::load_file(
            &path,
            &DecodeBudget::LIGHTBOX,
            &FileLimits::LIGHTBOX,
            WANTED,
        );
        assert!(
            matches!(loaded, Some(Loaded::Bytes(_))),
            "{screen:?}: a small file is read whole"
        );
        assert!(
            decode(loaded.unwrap(), &DecodeBudget::LIGHTBOX, cx).is_none(),
            "{screen:?}: from its file"
        );
    }
}

/// One file can hold two sizes: a JPEG decoder gives a restart marker a length and
/// skips that many bytes, where a reader that follows the standard goes on behind
/// the marker. The frame header such a reader finds there is not the one the
/// decoder decodes by. The plan is made of what the decoder declares, so a picture
/// over the budget is not decoded whole under a smaller size.
#[gpui::test]
fn a_jpeg_is_planned_by_the_size_its_decoder_reads(cx: &mut TestAppContext) {
    let jpeg = jpeg_rgb();
    // A frame header of 8 x 8 pixels behind a restart marker; to GPUI's decoder
    // its first two bytes are the length of the marker's segment.
    let mut hidden = vec![0xff, 0xc0, 0x00, 0x0b, 8, 0, 8, 0, 8, 1, 1, 0x11, 0];
    hidden.resize(0xffc0, 0);
    let mut bytes = jpeg[..2].to_vec();
    bytes.extend_from_slice(&[0xff, 0xd0]);
    bytes.extend_from_slice(&hidden);
    bytes.extend_from_slice(&jpeg[2..]);

    assert_eq!(
        probe_dimensions(&bytes),
        Some((8, 8)),
        "a reader of our own"
    );
    let declared = reduce::declared(PictureFormat::Jpeg, &bytes).expect("the decoder's size");
    assert_eq!(declared.size, (WIDTH, HEIGHT));
    // GPUI's decoder decodes it at its real size where the budget holds that.
    let decoded = decode(Loaded::Bytes(bytes.clone()), &ROOMY, cx).expect("within the budget");
    assert_eq!(decoded.natural, (WIDTH, HEIGHT));

    // Over the budget it is not decoded whole. (The decoder of the reduced path
    // reads the file its own way; it may refuse it.)
    assert!(TIGHT.holds(8, 8, 1) && !TIGHT.holds(WIDTH, HEIGHT, 1));
    if let Some(decoded) = decode(Loaded::Bytes(bytes), &TIGHT, cx) {
        let (width, height, _) = frame(&decoded);
        assert!(
            TIGHT.holds(width, height, 1),
            "{width} x {height} is over the budget"
        );
        assert_eq!(decoded.natural, (WIDTH, HEIGHT));
    }
}

/// The frames of an animated WebP are held to their canvas by `image`'s decoder:
/// frames that reach past it give no picture, as all the frames and as the first
/// alone.
#[gpui::test]
fn an_animated_webp_whose_frames_leave_the_canvas_gives_no_picture(cx: &mut TestAppContext) {
    let colors = [[200, 30, 40, 255], [10, 220, 30, 255], [20, 40, 210, 255]];
    let mut webp = animated_webp(32, 24, &colors);
    let frames: Vec<usize> = webp
        .windows(4)
        .enumerate()
        .filter_map(|(at, name)| (name == b"ANMF").then_some(at))
        .collect();
    assert_eq!(frames.len(), 3);
    for at in frames {
        // The horizontal offset, stored halved: two pixels to the right.
        webp[at + 8] = 1;
    }
    let all_frames = DecodeBudget {
        max_side: 64,
        max_pixels: 32 * 24 * 3,
    };
    assert!(decode(Loaded::Bytes(webp.clone()), &all_frames, cx).is_none());
    let first_frame = DecodeBudget {
        max_side: 64,
        max_pixels: 32 * 24 * 2,
    };
    assert!(decode(Loaded::Bytes(webp), &first_frame, cx).is_none());
}

fn source(path: &std::path::Path) -> MediaSource {
    MediaSource {
        asset_id: 1,
        kind: StageKind::Image,
        path: path.to_string_lossy().into_owned(),
    }
}

/// The lightbox's loader with a picture over its real budget: it is ready, the
/// size the viewer lays out is the real one, and the pixels held are fewer.
#[gpui::test]
fn the_loader_shows_a_picture_over_the_budget_reduced_at_its_real_size(cx: &mut TestAppContext) {
    let (_media, path) = written("wide.png", &wide_png());
    let originals = cx.new(|_| Originals::new());
    originals.update(cx, |originals, cx| {
        originals.show(Some(source(&path)), cx);
    });
    cx.run_until_parked();
    originals.read_with(cx, |originals, _| {
        assert_eq!(originals.state(), LoadState::Ready);
        assert_eq!(originals.size(), Some((MAX_SIDE + 1, 3)));
        assert_eq!(originals.pixel_size(), Some((MAX_SIDE, 2)));
    });

    // Another source drops it, and its real size with it.
    originals.update(cx, |originals, cx| originals.show(None, cx));
    originals.read_with(cx, |originals, _| {
        assert_eq!(originals.size(), None);
        assert_eq!(originals.pixel_size(), None);
    });
}

/// A picture that has no bounded decode still fails as before.
#[gpui::test]
fn the_loader_fails_a_picture_over_the_budget_that_has_no_bounded_decode(cx: &mut TestAppContext) {
    let (width, height) = (MAX_SIDE + 1, 3);
    let interlaced = png_of(
        width,
        height,
        png::ColorType::Grayscale,
        png::BitDepth::Eight,
        &vec![0u8; (width * height) as usize],
        |info| info.interlaced = true,
    );
    let (_media, path) = written("interlaced.png", &interlaced);
    let originals = cx.new(|_| Originals::new());
    originals.update(cx, |originals, cx| {
        originals.show(Some(source(&path)), cx);
    });
    cx.run_until_parked();
    originals.read_with(cx, |originals, _| {
        assert_eq!(originals.state(), LoadState::Failed);
        assert_eq!(originals.size(), None);
    });
}

/// The lightbox's loader with a GIF over its real budget whose first frame starts
/// far right of the screen: the picture is ready, and empty.
#[gpui::test]
fn the_loader_shows_a_gif_whose_frame_lies_off_its_screen(cx: &mut TestAppContext) {
    let screen = (MAX_SIDE as u16 + 1, 1);
    let gif = gif_with_frame(screen, (1, 1), [30_000, 0, 1, 1]);
    let (_media, path) = written("wide.gif", &gif);
    let originals = cx.new(|_| Originals::new());
    originals.update(cx, |originals, cx| {
        originals.show(Some(source(&path)), cx);
    });
    cx.run_until_parked();
    originals.read_with(cx, |originals, _| {
        assert_eq!(originals.state(), LoadState::Ready);
        assert_eq!(originals.size(), Some((MAX_SIDE + 1, 1)));
        assert_eq!(originals.pixel_size(), Some((MAX_SIDE, 1)));
    });
}

/// A decoder that panics on what a file holds takes nothing down with it: the
/// picture counts as failed, and the next one is loaded. (The panic's message is
/// printed by the test harness.)
#[gpui::test]
fn a_read_that_panics_is_the_media_error_and_the_next_picture_loads(cx: &mut TestAppContext) {
    let (_media, path) = written("picture.png", &png_rgb());
    let originals = cx.new(|_| Originals::new());
    originals.update(cx, |originals, _| {
        originals.set_reader(Box::new(|source, wanted| {
            Box::pin(async move {
                if source.asset_id == 1 {
                    // As a decoder that reads past what it holds.
                    let held: Vec<u8> = Vec::new();
                    return Some(Loaded::Bytes(vec![held[source.path.len()]]));
                }
                media::load_file(
                    std::path::Path::new(&source.path),
                    &DecodeBudget::LIGHTBOX,
                    &FileLimits::LIGHTBOX,
                    &wanted,
                )
            })
        }));
    });

    originals.update(cx, |originals, cx| {
        originals.show(Some(source(&path)), cx);
    });
    cx.run_until_parked();
    originals.read_with(cx, |originals, _| {
        assert_eq!(originals.state(), LoadState::Failed);
        assert_eq!(originals.size(), None);
    });

    let next = MediaSource {
        asset_id: 2,
        ..source(&path)
    };
    originals.update(cx, |originals, cx| originals.show(Some(next), cx));
    cx.run_until_parked();
    originals.read_with(cx, |originals, _| {
        assert_eq!(originals.state(), LoadState::Ready);
        assert_eq!(originals.size(), Some((WIDTH, HEIGHT)));
    });
}

#[gpui::test]
fn direct_jpeg_decode_matches_gpui_across_all_eight_exif_orientations(cx: &mut TestAppContext) {
    // Non-square dimensions exceeding one 32x32 transpose tile so partial edge
    // blocks are exercised alongside full tiles.
    let (w, h) = (73u32, 41u32);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            rgb.push(((x * 3) & 255) as u8);
            rgb.push(((y * 6) & 255) as u8);
            rgb.push((((x + y) * 2) & 255) as u8);
        }
    }
    let base_jpeg = jpeg_of(w, h, &rgb, ExtendedColorType::Rgb8);
    let renderer = cx.update(|cx| cx.svg_renderer());

    for orientation in 1u16..=8 {
        let mut payload = b"Exif\0\0".to_vec();
        payload.extend_from_slice(&exif(orientation));
        let bytes = jpeg_with_segment(&base_jpeg, 0xe1, &payload);

        let actual = decode(Loaded::Bytes(bytes.clone()), &DecodeBudget::LIGHTBOX, cx)
            .expect("direct jpeg decode");
        let (aw, ah, actual_pixels) = frame(&actual);

        let expected_pic = gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes)
            .to_image_data(renderer.clone())
            .expect("gpui reference decode");
        let expected_size = expected_pic.size(0);
        assert_eq!(
            (aw, ah),
            (expected_size.width.0 as u32, expected_size.height.0 as u32),
            "dimensions mismatch for EXIF orientation {orientation}"
        );
        assert_eq!(
            actual_pixels.as_slice(),
            expected_pic.as_bytes(0).unwrap(),
            "pixel mismatch for EXIF orientation {orientation}"
        );
    }
}
