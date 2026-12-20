use std::{
    cell::RefCell,
    fs,
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use fast_image_resize::{
    images::{Image, ImageRef},
    FilterType as ResizeFilter, PixelType, ResizeAlg, ResizeOptions, Resizer,
};
use image::metadata::Orientation;
use sha2::{Digest, Sha256};

const IMAGE_THUMB_SIZE: u32 = 390;
const TALL_IMAGE_RATIO_THRESHOLD: f32 = 1.6;
const TALL_IMAGE_TOP_OFFSET_PX: u32 = 96;
const VIDEO_SEEK_DURATION_EPSILON: f64 = 0.001;
const VIDEO_THUMB_TIMEOUT: Duration = Duration::from_secs(45);
const VIDEO_PROBE_TIMEOUT: Duration = Duration::from_secs(12);
const VIDEO_TOOL_POLL_MIN: Duration = Duration::from_micros(500);
const VIDEO_TOOL_POLL_MAX: Duration = Duration::from_millis(10);

/// Bump when thumbnail identity inputs or rendering rules change. Version 2
/// hashes path, size bytes, and nanosecond mtime instead of seconds-resolution
/// `modified_at`. Version 3 applies the EXIF orientation of images (ADR 0020);
/// a thumbnail recorded under an older version is reused only when the render
/// worker finds the current rules draw the same picture.
pub const THUMB_CACHE_VERSION: u32 = 3;

/// Upper bound on source pixels accepted before a full decode. The decoded
/// RGB8 buffer alone would be three times this many bytes; Lanczos resizing
/// needs additional intermediates, so exceeding images are rejected outright.
pub const MAX_DECODE_PIXELS: u64 = 50_000_000;

/// Identity of the exact source file version a thumbnail belongs to.
///
/// Every stage of the pipeline (scheduler task, result, SQL compare-and-set)
/// carries this value so a render finished for an older file version can never
/// be published onto a record that was re-indexed in the meantime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceVersion {
    pub path: String,
    pub size_bytes: i64,
    pub mtime_ns: i64,
}

impl SourceVersion {
    pub fn new(path: impl Into<String>, size_bytes: i64, mtime_ns: i64) -> Self {
        Self {
            path: path.into(),
            size_bytes,
            mtime_ns,
        }
    }
}

/// Hex characters of the cache key exposed to the frontend as `thumb_version`.
pub const THUMB_VERSION_LEN: usize = 16;

/// Full hex cache key of a source version; also the thumbnail file stem.
pub fn thumb_cache_key(path: &str, size_bytes: i64, mtime_ns: i64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(THUMB_CACHE_VERSION.to_le_bytes());
    hasher.update([0u8]);
    hasher.update(path.as_bytes());
    hasher.update([0u8]);
    hasher.update(size_bytes.to_le_bytes());
    hasher.update(mtime_ns.to_le_bytes());
    format!("{:x}", hasher.finalize())
}

/// Short public token of a source version, used as the `v` query parameter of
/// `thumb://` URLs. It is a prefix of the file stem, so a URL changes exactly
/// when the thumbnail file would change.
pub fn thumb_version_token(path: &str, size_bytes: i64, mtime_ns: i64) -> String {
    let mut key = thumb_cache_key(path, size_bytes, mtime_ns);
    key.truncate(THUMB_VERSION_LEN);
    key
}

pub fn thumb_target(thumbs_dir: &Path, version: &SourceVersion) -> PathBuf {
    let key = thumb_cache_key(&version.path, version.size_bytes, version.mtime_ns);
    thumbs_dir.join(format!("{}.jpg", key))
}

/// Pure budget rule: whether a source image must be rejected before decode.
pub fn exceeds_decode_budget(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) > MAX_DECODE_PIXELS
}

fn budget_error(width: u32, height: u32) -> anyhow::Error {
    anyhow::anyhow!("image {width}x{height} exceeds decode budget of {MAX_DECODE_PIXELS} pixels")
}

/// Smallest decoded size that still covers the thumbnail without upscaling:
/// the crop width for tall images, the longer side otherwise.
fn scaled_decode_request(width: u32, height: u32) -> (u16, u16) {
    let size = IMAGE_THUMB_SIZE;
    if top_biased_square_crop_rect(width, height).is_some() {
        // Both axes requested, so the decoded width (the crop) is at least `size`.
        let tall = (u64::from(size) * u64::from(height)).div_ceil(u64::from(width.max(1)));
        (size as u16, tall.min(u64::from(u16::MAX)) as u16)
    } else {
        (size as u16, size as u16)
    }
}

/// Whether applying `orientation` exchanges width and height.
fn swaps_axes(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// `scaled_decode_request` for a stored `width` x `height` that is displayed
/// after `orientation`: decided on the displayed size, returned in stored axes.
fn oriented_decode_request(width: u32, height: u32, orientation: Orientation) -> (u16, u16) {
    if swaps_axes(orientation) {
        let (request_height, request_width) = scaled_decode_request(height, width);
        (request_width, request_height)
    } else {
        scaled_decode_request(width, height)
    }
}

/// EXIF orientation of a JPEG after `read_info`, from the APP1 segment before
/// the frame header, where the Exif standard places it.
fn jpeg_orientation<R: Read>(decoder: &jpeg_decoder::Decoder<R>) -> Orientation {
    decoder
        .exif_data()
        .and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms)
}

/// Orientation that rendering applies to an image source, read from its
/// header without decoding pixels. The render worker uses it to decide whether
/// a thumbnail of an earlier cache version still shows the right picture.
pub fn image_orientation(source_path: &Path) -> anyhow::Result<Orientation> {
    if is_jpeg(source_path)? {
        let mut decoder = jpeg_decoder::Decoder::new(BufReader::new(fs::File::open(source_path)?));
        if decoder.read_info().is_ok() {
            return Ok(jpeg_orientation(&decoder));
        }
    }
    let mut decoder = image::ImageReader::new(BufReader::new(fs::File::open(source_path)?))
        .with_guessed_format()?
        .into_decoder()?;
    Ok(image::ImageDecoder::orientation(&mut decoder)?)
}

/// Buffer size for sequential header/stream reads on image files (reduces read
/// syscalls compared to the default 8 KiB `BufReader` on multi-megabyte JPEGs).
const IMAGE_READ_BUFFER_BYTES: usize = 64 * 1024;

/// Decodes a baseline or progressive JPEG directly at the smallest IDCT scale
/// (1/8, 1/4, 1/2 or 1) that still covers the thumbnail, then applies its EXIF
/// orientation. `None` means the caller must use the general decoder (CMYK,
/// 16-bit, or a decoder error).
fn decode_scaled_jpeg(source_path: &Path) -> anyhow::Result<Option<image::DynamicImage>> {
    let mut decoder = jpeg_decoder::Decoder::new(BufReader::with_capacity(
        IMAGE_READ_BUFFER_BYTES,
        fs::File::open(source_path)?,
    ));
    if decoder.read_info().is_err() {
        return Ok(None);
    }
    let Some(info) = decoder.info() else {
        return Ok(None);
    };
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    if exceeds_decode_budget(width, height) {
        return Err(budget_error(width, height));
    }
    let orientation = jpeg_orientation(&decoder);
    let (request_width, request_height) = oriented_decode_request(width, height, orientation);
    if decoder.scale(request_width, request_height).is_err() {
        return Ok(None);
    }
    let Ok(pixels) = decoder.decode() else {
        return Ok(None);
    };
    let Some(info) = decoder.info() else {
        return Ok(None);
    };
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    let image = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            image::RgbImage::from_raw(width, height, pixels).map(image::DynamicImage::ImageRgb8)
        }
        jpeg_decoder::PixelFormat::L8 => {
            image::GrayImage::from_raw(width, height, pixels).map(image::DynamicImage::ImageLuma8)
        }
        jpeg_decoder::PixelFormat::L16 | jpeg_decoder::PixelFormat::CMYK32 => None,
    };
    // The scaled buffer is near thumbnail size, so rotating it is cheap.
    Ok(image.map(|mut image| {
        image.apply_orientation(orientation);
        image
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageSignature {
    Jpeg,
    Gif,
    Other,
}

fn sniff_image_signature(source_path: &Path) -> std::io::Result<ImageSignature> {
    let mut file = fs::File::open(source_path)?;
    let mut magic = [0u8; 4];
    let mut read = 0usize;
    while read < magic.len() {
        match file.read(&mut magic[read..])? {
            0 => break,
            n => read += n,
        }
    }
    if read >= 3 && magic[..3] == [0xFF, 0xD8, 0xFF] {
        Ok(ImageSignature::Jpeg)
    } else if read == 4 && &magic == b"GIF8" {
        Ok(ImageSignature::Gif)
    } else {
        Ok(ImageSignature::Other)
    }
}

fn is_jpeg(source_path: &Path) -> std::io::Result<bool> {
    Ok(sniff_image_signature(source_path)? == ImageSignature::Jpeg)
}

/// Full decode through `image`, checking the budget from the header of the
/// same open file instead of probing it separately, then applying the EXIF
/// orientation the decoder reports.
fn decode_full(source_path: &Path) -> anyhow::Result<image::DynamicImage> {
    let mut decoder = image::ImageReader::new(BufReader::new(fs::File::open(source_path)?))
        .with_guessed_format()?
        .into_decoder()?;
    let (width, height) = image::ImageDecoder::dimensions(&decoder);
    if exceeds_decode_budget(width, height) {
        return Err(budget_error(width, height));
    }
    // Unreadable orientation metadata leaves the stored orientation.
    let orientation =
        image::ImageDecoder::orientation(&mut decoder).unwrap_or(Orientation::NoTransforms);
    let mut image = image::DynamicImage::from_decoder(decoder)?;
    if orientation != Orientation::NoTransforms {
        // A rotation copies the buffer, so shrink to the decode request first.
        let (request_width, request_height) = oriented_decode_request(width, height, orientation);
        let (request_width, request_height) = (u32::from(request_width), u32::from(request_height));
        if image.width() > request_width || image.height() > request_height {
            image = resize_dynamic_fit(&image, request_width, request_height);
        }
        image.apply_orientation(orientation);
    }
    Ok(image)
}

/// A picture is flat when at least this share of its pixels falls inside one
/// luma window of [`FLAT_LUMA_WINDOW`] levels: a black frame, a white flash or a
/// single colour (ADR 0089).
pub const FLAT_FRAME_SHARE: f64 = 0.80;
/// Width of the luma window of [`is_flat_frame`], in levels of 0 to 255.
pub const FLAT_LUMA_WINDOW: usize = 25;
/// Frames of a GIF looked at (the first one included) for one that is not flat.
pub const GIF_FLAT_SEARCH_FRAMES: usize = 300;
/// Canvas pixels decoded by one GIF search (the first frame included). A large
/// GIF that is flat on every frame ends the search long before 300 frames.
pub const GIF_FLAT_SEARCH_PIXELS: u64 = 200_000_000;
/// Time one GIF search may take, measured from its start.
pub const GIF_FLAT_SEARCH_TIME: Duration = Duration::from_secs(3);
/// Pixels read from a full-size GIF frame to decide it is flat.
const FLAT_SAMPLE_PIXELS: u64 = 65_536;

/// The three bounds of a GIF frame search; the search stops at the first one
/// reached and the caller keeps frame 1.
#[derive(Debug, Clone, Copy)]
struct GifSearchBudget {
    frames: usize,
    pixels: u64,
    time: Duration,
}

impl GifSearchBudget {
    const DEFAULT: Self = Self {
        frames: GIF_FLAT_SEARCH_FRAMES,
        pixels: GIF_FLAT_SEARCH_PIXELS,
        time: GIF_FLAT_SEARCH_TIME,
    };
}

/// Which frame a thumbnail was drawn from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameChoice {
    /// The first frame, the only candidate or one that is not flat.
    First,
    /// A later frame, because the first one was flat.
    Later,
    /// Every frame tried was flat (or the search ended early): the first frame.
    FlatFallback,
}

/// True when the picture is flat: at least [`FLAT_FRAME_SHARE`] of its pixels
/// have a Rec.601 luma within one window of [`FLAT_LUMA_WINDOW`] levels. An
/// empty picture is not flat. The comparison is on integers, so a share of
/// exactly 80 % counts as flat.
pub fn is_flat_frame(image: &image::RgbImage) -> bool {
    let total = u64::from(image.width()) * u64::from(image.height());
    let mut histogram = [0u64; 256];
    for pixel in image.pixels() {
        let [red, green, blue] = pixel.0;
        histogram[luma_bin(red, green, blue)] += 1;
    }
    histogram_is_flat(&histogram, total)
}

/// Rec.601 luma of a pixel, rounded, as a histogram bin (0 to 255).
fn luma_bin(red: u8, green: u8, blue: u8) -> usize {
    ((299 * u32::from(red) + 587 * u32::from(green) + 114 * u32::from(blue) + 500) / 1000) as usize
}

/// The flat rule on a luma histogram of `total` pixels.
fn histogram_is_flat(histogram: &[u64; 256], total: u64) -> bool {
    if total == 0 {
        return false;
    }
    let mut window: u64 = histogram[..FLAT_LUMA_WINDOW].iter().sum();
    let mut best = window;
    for start in 1..=(256 - FLAT_LUMA_WINDOW) {
        window = window - histogram[start - 1] + histogram[start + FLAT_LUMA_WINDOW - 1];
        best = best.max(window);
    }
    let permille = (FLAT_FRAME_SHARE * 1000.0).round() as u64;
    best * 1000 >= total * permille
}

/// The flat rule on a strided sample of the part of a full-size frame the
/// thumbnail shows (the top-biased square of a tall frame, else the whole
/// frame; see [`thumbnail_of`]), so a frame that is flat is rejected without
/// building its thumbnail. The sample is a grid with
/// the same step on both axes (a linear stride could line up with the width and
/// read one column). The step is the smallest that keeps the sample within
/// [`FLAT_SAMPLE_PIXELS`] pixels, so a region up to that size is read whole.
/// Alpha is ignored, as in the thumbnail. A sample is a prefilter: a frame it
/// finds flat is skipped, one it finds varied is confirmed on its thumbnail.
fn sample_is_flat(frame: &image::RgbaImage) -> bool {
    let (frame_width, frame_height) = frame.dimensions();
    // The region `thumbnail_of` draws from.
    let (left, top, width, height) = match top_biased_square_crop_rect(frame_width, frame_height) {
        Some((x, y, size)) => (x, y, size, size),
        None => (0, 0, frame_width, frame_height),
    };
    let pixels = u64::from(width) * u64::from(height);
    let mut step = 1usize;
    while pixels.div_ceil((step * step) as u64) > FLAT_SAMPLE_PIXELS {
        step += 1;
    }
    // An odd step does not line up with the stripes of period 2, and each
    // sampled row starts one column further on, so a periodic pattern is not
    // read at one phase.
    step |= 1;
    let mut histogram = [0u64; 256];
    let mut total = 0u64;
    for (row, y) in (0..height).step_by(step).enumerate() {
        for x in (row % step..width as usize).step_by(step) {
            let [red, green, blue, _] = frame.get_pixel(left + x as u32, top + y).0;
            histogram[luma_bin(red, green, blue)] += 1;
            total += 1;
        }
    }
    histogram_is_flat(&histogram, total)
}

pub fn create_image_thumb(source_path: &Path, target_path: &Path) -> anyhow::Result<()> {
    render_image_thumb(source_path, target_path).map(|_| ())
}

/// How a finished render reaches its target path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Publication {
    /// An existing target wins: the new file is dropped. Every ordinary render.
    KeepExisting,
    /// The new file is renamed over an existing target, which is atomic on one
    /// file system (the temporary file sits beside the target), so a reader sees
    /// the old picture or the new one, never a missing or partial file. A forced
    /// render ("render video and GIF thumbnails again").
    Replace,
}

/// Renders the thumbnail of a picture and reports the frame it was drawn from.
///
/// A GIF is recognized by its signature, not by the extension or the media
/// kind: this function is the one entry point for every picture, and a
/// mislabelled file must be handled by what it contains. Any other picture is
/// drawn exactly as before and reports [`FrameChoice::First`].
pub fn render_image_thumb(source_path: &Path, target_path: &Path) -> anyhow::Result<FrameChoice> {
    render_image_thumb_as(source_path, target_path, Publication::KeepExisting)
}

/// [`render_image_thumb`] with a chosen [`Publication`].
pub fn render_image_thumb_as(
    source_path: &Path,
    target_path: &Path,
    publication: Publication,
) -> anyhow::Result<FrameChoice> {
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let signature = sniff_image_signature(source_path)?;
    let decoded = if signature == ImageSignature::Jpeg {
        decode_scaled_jpeg(source_path)?
    } else {
        None
    };
    // Both decoders return the image in its displayed orientation, so the
    // tall-image crop below is decided on the displayed size. The full-size
    // picture is dropped here: a GIF search must not hold it.
    let mut thumb = {
        let image = match decoded {
            Some(image) => image,
            None => decode_full(source_path)?,
        };
        thumbnail_of(&image)
    };
    let mut choice = FrameChoice::First;
    if signature == ImageSignature::Gif && is_flat_frame(&thumb) {
        // Frame 1 stays the fallback; a later frame replaces it only when it is
        // not flat itself.
        choice = FrameChoice::FlatFallback;
        if let Some(later) = first_non_flat_gif_frame(source_path) {
            thumb = later;
            choice = FrameChoice::Later;
        }
    }
    let temporary = temporary_thumb_path(target_path);
    let _ = fs::remove_file(&temporary);
    let _cleanup = RemoveOnDrop(vec![temporary.clone()]);
    write_jpeg_thumb(&temporary, &thumb)?;
    publish_thumbnail(&temporary, target_path, publication)?;
    Ok(choice)
}

fn write_jpeg_thumb_to<W: Write>(writer: W, thumb: &image::RgbImage) -> anyhow::Result<()> {
    let mut writer = BufWriter::with_capacity(32 * 1024, writer);
    let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut writer);
    encoder.encode_image(thumb)?;
    writer.flush()?;
    Ok(())
}

fn write_jpeg_thumb(path: &Path, thumb: &image::RgbImage) -> anyhow::Result<()> {
    write_jpeg_thumb_to(fs::File::create(path)?, thumb)
}

const MAX_RETAINED_RESIZER_BYTES: usize = 2 * 1024 * 1024;

thread_local! {
    static THUMB_RESIZER: RefCell<Resizer> = RefCell::new(Resizer::new());
}

/// Exact aspect-preserving fit dimensions matching `image::DynamicImage::thumbnail`.
fn thumbnail_dimensions(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let wratio = f64::from(max_w) / f64::from(width);
    let hratio = f64::from(max_h) / f64::from(height);
    let ratio = wratio.min(hratio);
    let nw = ((f64::from(width) * ratio).round() as u64).max(1);
    let nh = ((f64::from(height) * ratio).round() as u64).max(1);
    if nw > u64::from(u32::MAX) {
        let ratio = f64::from(u32::MAX) / f64::from(width);
        (
            u32::MAX,
            ((f64::from(height) * ratio).round() as u32).max(1),
        )
    } else if nh > u64::from(u32::MAX) {
        let ratio = f64::from(u32::MAX) / f64::from(height);
        (((f64::from(width) * ratio).round() as u32).max(1), u32::MAX)
    } else {
        (nw as u32, nh as u32)
    }
}

fn simd_resize_bytes(
    src_bytes: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    pixel_type: PixelType,
    crop: Option<(u32, u32, u32, u32)>,
) -> Option<Vec<u8>> {
    let src = ImageRef::new(src_w, src_h, src_bytes, pixel_type).ok()?;
    let mut dst = Image::new(dst_w, dst_h, pixel_type);
    let (eff_w, eff_h) = crop.map_or((src_w, src_h), |(_, _, cw, ch)| (cw, ch));
    // Box convolution matches area averaging for >= 2x downscales at roughly half
    // the kernel width of Bilinear; Bilinear handles light downscales and upscales.
    let filter = if eff_w >= dst_w.saturating_mul(2) && eff_h >= dst_h.saturating_mul(2) {
        ResizeFilter::Box
    } else {
        ResizeFilter::Bilinear
    };
    let mut options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(filter))
        .use_alpha(false);
    if let Some((x, y, w, h)) = crop {
        options = options.crop(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
    }
    THUMB_RESIZER.with(|cell| {
        let mut resizer = cell.borrow_mut();
        let res = resizer.resize(&src, &mut dst, Some(&options));
        // Avoid retaining multi-megabyte scratch buffers on persistent worker threads
        // (for u8 formats fast_image_resize runs vertical convolution first, so wide
        // originals with src_h <= 4096 can also allocate multi-MiB internal buffers).
        if resizer.size_of_internal_buffers() > MAX_RETAINED_RESIZER_BYTES {
            resizer.reset_internal_buffers();
        }
        res.ok()
    })?;
    Some(dst.into_vec())
}

fn resize_to_rgb8(
    image: &image::DynamicImage,
    crop: Option<(u32, u32, u32, u32)>,
    dst_w: u32,
    dst_h: u32,
) -> image::RgbImage {
    let (w, h) = (image.width(), image.height());
    if w == 0 || h == 0 || dst_w == 0 || dst_h == 0 {
        return image::RgbImage::new(0, 0);
    }
    if crop.is_none() && w == dst_w && h == dst_h {
        return image.to_rgb8();
    }
    match image {
        image::DynamicImage::ImageRgb8(rgb) => {
            if let Some(buf) =
                simd_resize_bytes(rgb.as_raw(), w, h, dst_w, dst_h, PixelType::U8x3, crop)
            {
                if let Some(out) = image::RgbImage::from_raw(dst_w, dst_h, buf) {
                    return out;
                }
            }
        }
        image::DynamicImage::ImageRgba8(rgba) => {
            if let Some(buf) =
                simd_resize_bytes(rgba.as_raw(), w, h, dst_w, dst_h, PixelType::U8x4, crop)
            {
                let mut rgb = Vec::with_capacity(dst_w as usize * dst_h as usize * 3);
                for &[r, g, b, _] in buf.as_chunks::<4>().0 {
                    rgb.extend_from_slice(&[r, g, b]);
                }
                if let Some(out) = image::RgbImage::from_raw(dst_w, dst_h, rgb) {
                    return out;
                }
            }
        }
        image::DynamicImage::ImageLuma8(gray) => {
            if let Some(buf) =
                simd_resize_bytes(gray.as_raw(), w, h, dst_w, dst_h, PixelType::U8, crop)
            {
                let mut rgb = Vec::with_capacity(dst_w as usize * dst_h as usize * 3);
                for &v in &buf {
                    rgb.extend_from_slice(&[v, v, v]);
                }
                if let Some(out) = image::RgbImage::from_raw(dst_w, dst_h, rgb) {
                    return out;
                }
            }
        }
        _ => {
            let rgb = image.to_rgb8();
            if let Some(buf) =
                simd_resize_bytes(rgb.as_raw(), w, h, dst_w, dst_h, PixelType::U8x3, crop)
            {
                if let Some(out) = image::RgbImage::from_raw(dst_w, dst_h, buf) {
                    return out;
                }
            }
        }
    }
    // Fallback if fast_image_resize ever declines unusual parameters.
    if let Some((x, y, cw, ch)) = crop {
        image
            .crop_imm(x, y, cw, ch)
            .resize_exact(dst_w, dst_h, image::imageops::FilterType::Triangle)
            .to_rgb8()
    } else {
        image.thumbnail(dst_w, dst_h).to_rgb8()
    }
}

fn resize_dynamic_fit(image: &image::DynamicImage, max_w: u32, max_h: u32) -> image::DynamicImage {
    let (w, h) = (image.width(), image.height());
    if w == 0 || h == 0 {
        return image.clone();
    }
    let (dst_w, dst_h) = thumbnail_dimensions(w, h, max_w, max_h);
    image::DynamicImage::ImageRgb8(resize_to_rgb8(image, None, dst_w, dst_h))
}

/// The thumbnail rule of every picture: a square crop of the top of a tall
/// image, otherwise the whole picture scaled into the thumbnail box.
fn thumbnail_of(image: &image::DynamicImage) -> image::RgbImage {
    let (w, h) = (image.width(), image.height());
    if w == 0 || h == 0 {
        return image::RgbImage::new(0, 0);
    }
    if let Some((x, y, size)) = top_biased_square_crop_rect(w, h) {
        resize_to_rgb8(
            image,
            Some((x, y, size, size)),
            IMAGE_THUMB_SIZE,
            IMAGE_THUMB_SIZE,
        )
    } else {
        let (dst_w, dst_h) = thumbnail_dimensions(w, h, IMAGE_THUMB_SIZE, IMAGE_THUMB_SIZE);
        resize_to_rgb8(image, None, dst_w, dst_h)
    }
}

#[cfg(test)]
fn is_gif(source_path: &Path) -> std::io::Result<bool> {
    Ok(sniff_image_signature(source_path)? == ImageSignature::Gif)
}

/// The thumbnail of the first frame after the first that is not flat, within
/// the default [`GifSearchBudget`]. `None` keeps frame 1.
fn first_non_flat_gif_frame(source_path: &Path) -> Option<image::RgbImage> {
    first_non_flat_gif_frame_within(source_path, GifSearchBudget::DEFAULT)
}

/// The search over the composited animation. It stops, and returns `None`,
/// when every frame is flat, a bound of `budget` is reached before the next
/// frame is decoded (frames, canvas pixels with frame 1 counted, elapsed time),
/// the picture is over the decode budget or the stream fails.
///
/// A frame is first tested on a strided sample of the full canvas; the
/// thumbnail is built only for a frame that passes, and the final decision is
/// `is_flat_frame` on that thumbnail, so the result matches the detector on
/// the picture that is shown.
fn first_non_flat_gif_frame_within(
    source_path: &Path,
    budget: GifSearchBudget,
) -> Option<image::RgbImage> {
    use image::AnimationDecoder;

    let started = Instant::now();
    let file = fs::File::open(source_path).ok()?;
    let decoder = image::codecs::gif::GifDecoder::new(BufReader::new(file)).ok()?;
    let (width, height) = image::ImageDecoder::dimensions(&decoder);
    if exceeds_decode_budget(width, height) {
        return None;
    }
    let canvas = u64::from(width) * u64::from(height);
    let mut decoded_pixels = 0u64;
    let mut frames = decoder.into_frames().take(budget.frames).enumerate();
    loop {
        if started.elapsed() >= budget.time || decoded_pixels + canvas > budget.pixels {
            return None;
        }
        let (index, frame) = frames.next()?;
        let frame = frame.ok()?;
        decoded_pixels += canvas;
        if index == 0 {
            continue;
        }
        let frame = frame.into_buffer();
        if sample_is_flat(&frame) {
            continue;
        }
        let thumb = thumbnail_of(&image::DynamicImage::ImageRgba8(frame));
        if !is_flat_frame(&thumb) {
            return Some(thumb);
        }
    }
}

fn top_biased_square_crop_rect(width: u32, height: u32) -> Option<(u32, u32, u32)> {
    if width == 0 || height == 0 || height <= width {
        return None;
    }

    let ratio = height as f32 / width as f32;
    if ratio < TALL_IMAGE_RATIO_THRESHOLD {
        return None;
    }

    let square_size = width;
    let max_top_offset = height.saturating_sub(square_size);
    let top_offset = TALL_IMAGE_TOP_OFFSET_PX.min(max_top_offset);
    Some((0, top_offset, square_size))
}

/// Input options for every ffmpeg and ffprobe run on a library video (ADR 0028).
///
/// The media kind comes from the file extension, so the content can be a
/// manifest or a script. `-format_whitelist` allows only demuxers that read
/// the one file they are given: without it a DASH manifest or a `concat`
/// script named `*.mp4` makes the tool read the files it names, and the
/// thumbnail and duration then come from those files. `-protocol_whitelist`
/// keeps the input on the `file` protocol.
const LOCAL_VIDEO_INPUT_ARGS: [&str; 4] = [
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    "mov,matroska,avi,mpegts,mpeg,flv,asf,ogg",
];

/// How ffmpeg picks the thumbnail frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoFrameSeek {
    /// Decode keyframes only and take the keyframe the input seek lands on.
    /// About 4x faster, but some files yield no frame; callers then retry
    /// with `Exact`.
    Keyframe,
    /// Decode up to the exact seek time.
    Exact,
}

pub fn create_video_thumb(
    ffmpeg_path: &Path,
    source_path: &Path,
    target_path: &Path,
    seek_seconds: f64,
    frame_seek: VideoFrameSeek,
) -> anyhow::Result<()> {
    if !is_launchable_tool_path(ffmpeg_path) {
        return Ok(());
    }

    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let temporary = temporary_thumb_path(target_path);
    run_video_frame(
        ffmpeg_path,
        source_path,
        &temporary,
        seek_seconds,
        frame_seek,
        VIDEO_THUMB_TIMEOUT,
    )?;
    publish_thumbnail(&temporary, target_path, Publication::KeepExisting)
}

/// One ffmpeg run that writes the frame at `seek_seconds` to `output` (any
/// earlier file there is removed first). An error means the run failed or timed
/// out; success does not promise a file, since a seek past the end of a clip can
/// exit cleanly without a frame. A run that ends with a non-zero status fails
/// with [`NonZeroExit`]; a run that cannot be launched or outlives `timeout`
/// fails with another error.
fn run_video_frame(
    ffmpeg_path: &Path,
    source_path: &Path,
    output: &Path,
    seek_seconds: f64,
    frame_seek: VideoFrameSeek,
    timeout: Duration,
) -> anyhow::Result<()> {
    let _ = fs::remove_file(output);
    let mut command = ffmpeg_command(ffmpeg_path);
    command
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-nostats")
        .arg("-nostdin")
        .arg("-y")
        .arg("-threads")
        .arg("1");
    if frame_seek == VideoFrameSeek::Keyframe {
        command.args(["-skip_frame", "nokey", "-noaccurate_seek"]);
    }
    command
        .arg("-ss")
        .arg(format!("{seek_seconds:.3}"))
        .args(LOCAL_VIDEO_INPUT_ARGS)
        .arg("-i")
        .arg(source_path)
        .arg("-an")
        .arg("-sn")
        .arg("-dn")
        .arg("-frames:v")
        .arg("1")
        .arg("-update")
        .arg("1")
        .arg("-vf")
        .arg(format!("scale={}:-1", IMAGE_THUMB_SIZE))
        .arg("-q:v")
        .arg("7")
        .arg("-f")
        .arg("image2")
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let status = run_command_status_with_timeout(&mut command, timeout)?;

    if !status.success() {
        let _ = fs::remove_file(output);
        return Err(NonZeroExit.into());
    }

    Ok(())
}

/// ffmpeg ran to its end and reported failure (as opposed to not starting or
/// being stopped at its timeout).
#[derive(Debug)]
struct NonZeroExit;

impl std::fmt::Display for NonZeroExit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ffmpeg returned non-zero status")
    }
}

impl std::error::Error for NonZeroExit {}

/// Extra ffmpeg runs one video search may make after the first attempts.
pub const VIDEO_FLAT_SEARCH_RUNS: usize = 7;
/// Time one video search may take. It is checked before each extra run, and a
/// run that starts gets at most what is left of it, so the search ends within
/// this time (and always within [`VIDEO_JOB_DEADLINE`]).
pub const VIDEO_FLAT_SEARCH_BUDGET: Duration = Duration::from_secs(60);
/// Time one whole video job may take in [`render_video_thumb`], from its start
/// to its last ffmpeg run: the three first attempts (each within
/// [`VIDEO_THUMB_TIMEOUT`], 135 s together) and the search. Twice this time has
/// to stay well under the result stall timeout of the bulk coordinator
/// (`RESULT_STALL_TIMEOUT` in `services/thumb_service.rs`, 330 s), which fails a
/// bulk render when no result completes within it: a forced waiter may wait for a
/// running ordinary job and then its own forced rerun. A test there holds the
/// relation.
pub(crate) const VIDEO_JOB_DEADLINE: Duration = Duration::from_secs(150);
/// A search run is not started with less than this left of the search budget or
/// the job deadline: ffmpeg would be stopped before it opens the file.
const VIDEO_SEARCH_MIN_RUN: Duration = Duration::from_secs(1);
/// Seeks of the search when the duration is unknown, in seconds.
const VIDEO_UNKNOWN_DURATION_SEEKS: [f64; 6] = [2.0, 5.0, 15.0, 30.0, 60.0, 120.0];

/// The bounds of a video frame search; it stops at the first one reached and
/// the caller keeps the frame it has.
#[derive(Debug, Clone, Copy)]
struct VideoSearchBudget {
    runs: usize,
    /// Time of the search itself, from its first candidate.
    time: Duration,
    /// Time of the whole job, from the start of the render.
    deadline: Duration,
    /// The least time left (of `time` and `deadline`) that a run may start with.
    min_run: Duration,
}

impl VideoSearchBudget {
    const DEFAULT: Self = Self {
        runs: VIDEO_FLAT_SEARCH_RUNS,
        time: VIDEO_FLAT_SEARCH_BUDGET,
        deadline: VIDEO_JOB_DEADLINE,
        min_run: VIDEO_SEARCH_MIN_RUN,
    };
}

/// The seeks of a video search, in order, and what a miss means.
#[derive(Debug, Clone, PartialEq)]
struct VideoSearchPlan {
    seeks: Vec<f64>,
    /// With an unknown duration a seek that yields no frame is past the end, so
    /// the search stops there; with a known one the candidate is only skipped.
    ends_at_first_miss: bool,
}

/// Candidate seeks after the first seek `first_seek`. A known duration `D`
/// gives `first_seek + (D - first_seek) * k / 8` for k = 1 to 7; an unknown one
/// (none, or not positive) the fixed list of [`VIDEO_UNKNOWN_DURATION_SEEKS`]
/// that lie after `first_seek`. Seeks are written with millisecond precision, so
/// one that does not move past the previous is dropped.
fn video_search_plan(first_seek: f64, duration_ms: Option<i64>) -> VideoSearchPlan {
    let known = duration_ms
        .filter(|ms| *ms > 0)
        .map(|ms| ms as f64 / 1000.0);
    let raw: Vec<f64> = match known {
        Some(duration) => {
            let span = (duration - first_seek).max(0.0);
            (1..=VIDEO_FLAT_SEARCH_RUNS)
                .map(|k| first_seek + span * k as f64 / 8.0)
                .collect()
        }
        None => VIDEO_UNKNOWN_DURATION_SEEKS.to_vec(),
    };
    let mut previous = (first_seek * 1000.0).round();
    let mut seeks = Vec::with_capacity(raw.len());
    for seek in raw {
        let millis = (seek * 1000.0).round();
        if millis > previous {
            previous = millis;
            seeks.push(seek);
        }
    }
    VideoSearchPlan {
        seeks,
        ends_at_first_miss: known.is_none(),
    }
}

fn probe_thumb_path(target_path: &Path) -> PathBuf {
    let file_name = target_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("thumbnail");
    target_path.with_file_name(format!("{file_name}.probe.tmp.jpg"))
}

/// Removes its files when dropped, so every way out of a render leaves none.
struct RemoveOnDrop(Vec<PathBuf>);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

fn decode_frame_file(path: &Path) -> Option<image::RgbImage> {
    image::open(path).ok().map(|frame| frame.to_rgb8())
}

/// Renders the thumbnail of a video and reports the frame it was drawn from.
///
/// The first step is the usual three attempts (keyframe at the first seek, exact
/// at the same seek, exact at 0 s), rendered into a temporary file. A frame that
/// is not flat is published as it is ([`FrameChoice::First`]). A flat one stays
/// the fallback while later frames are tried (see [`video_search_plan`]), one
/// keyframe run each into a separate temporary file, within
/// [`VIDEO_FLAT_SEARCH_RUNS`] runs and [`VIDEO_FLAT_SEARCH_BUDGET`], and the whole
/// job within [`VIDEO_JOB_DEADLINE`] (a candidate run gets at most the time left,
/// and a run that times out or cannot be launched ends the search); the first
/// that is not flat is published ([`FrameChoice::Later`]), else the fallback
/// ([`FrameChoice::FlatFallback`]). Every run keeps [`LOCAL_VIDEO_INPUT_ARGS`].
/// An existing target is kept ([`Publication::KeepExisting`]; see
/// [`render_video_thumb_as`] for replacing it). An error means no frame
/// could be rendered, or ffmpeg is not launchable; nothing is left behind.
pub fn render_video_thumb(
    ffmpeg_path: &Path,
    source_path: &Path,
    target_path: &Path,
    duration_ms: Option<i64>,
) -> anyhow::Result<FrameChoice> {
    render_video_thumb_as(
        ffmpeg_path,
        source_path,
        target_path,
        duration_ms,
        Publication::KeepExisting,
    )
}

/// [`render_video_thumb`] with a chosen [`Publication`]. With
/// [`Publication::Replace`] a failed render leaves an existing target as it is.
pub fn render_video_thumb_as(
    ffmpeg_path: &Path,
    source_path: &Path,
    target_path: &Path,
    duration_ms: Option<i64>,
    publication: Publication,
) -> anyhow::Result<FrameChoice> {
    render_video_thumb_within(
        ffmpeg_path,
        source_path,
        target_path,
        duration_ms,
        VideoSearchBudget::DEFAULT,
        publication,
    )
}

fn render_video_thumb_within(
    ffmpeg_path: &Path,
    source_path: &Path,
    target_path: &Path,
    duration_ms: Option<i64>,
    budget: VideoSearchBudget,
    publication: Publication,
) -> anyhow::Result<FrameChoice> {
    let job_started = Instant::now();
    if !is_launchable_tool_path(ffmpeg_path) {
        return Err(anyhow::anyhow!("ffmpeg is not launchable"));
    }
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let first_path = temporary_thumb_path(target_path);
    let probe_path = probe_thumb_path(target_path);
    let _cleanup = RemoveOnDrop(vec![first_path.clone(), probe_path.clone()]);

    let first_seek = resolve_video_seek_seconds(duration_ms);
    // Fast keyframe pass first, then the exact frame, then the first frame.
    let attempts = [
        (first_seek, VideoFrameSeek::Keyframe),
        (first_seek, VideoFrameSeek::Exact),
        (0.0, VideoFrameSeek::Exact),
    ];
    let mut rendered = false;
    for (index, (seek, frame_seek)) in attempts.into_iter().enumerate() {
        if index == 2 && first_seek <= 0.0 {
            break;
        }
        let result = run_video_frame(
            ffmpeg_path,
            source_path,
            &first_path,
            seek,
            frame_seek,
            VIDEO_THUMB_TIMEOUT,
        );
        if result.is_ok() && first_path.is_file() {
            rendered = true;
            break;
        }
    }
    if !rendered {
        return Err(anyhow::anyhow!("ffmpeg rendered no frame"));
    }
    // A frame that cannot be decoded here is published as it is: the search only
    // ever replaces a frame it has seen to be flat.
    if !decode_frame_file(&first_path).is_some_and(|frame| is_flat_frame(&frame)) {
        publish_thumbnail(&first_path, target_path, publication)?;
        return Ok(FrameChoice::First);
    }

    let plan = video_search_plan(first_seek, duration_ms);
    let started = Instant::now();
    for (run, seek) in plan.seeks.into_iter().enumerate() {
        let remaining = budget
            .time
            .saturating_sub(started.elapsed())
            .min(budget.deadline.saturating_sub(job_started.elapsed()));
        if run >= budget.runs || remaining.is_zero() || remaining < budget.min_run {
            break;
        }
        let outcome = run_video_frame(
            ffmpeg_path,
            source_path,
            &probe_path,
            seek,
            VideoFrameSeek::Keyframe,
            remaining.min(VIDEO_THUMB_TIMEOUT),
        );
        match outcome {
            Ok(()) if probe_path.is_file() => {}
            // The run ended without a frame: a seek past the end, which also
            // ends the search when the duration is unknown.
            Ok(()) => {
                if plan.ends_at_first_miss {
                    break;
                }
                continue;
            }
            Err(error) if error.is::<NonZeroExit>() => {
                if plan.ends_at_first_miss {
                    break;
                }
                continue;
            }
            // A run that timed out or could not start: the next seek in the same
            // file would most likely take as long.
            Err(_) => break,
        }
        if decode_frame_file(&probe_path).is_some_and(|frame| !is_flat_frame(&frame)) {
            publish_thumbnail(&probe_path, target_path, publication)?;
            return Ok(FrameChoice::Later);
        }
    }
    publish_thumbnail(&first_path, target_path, publication)?;
    Ok(FrameChoice::FlatFallback)
}

fn temporary_thumb_path(target_path: &Path) -> PathBuf {
    let file_name = target_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("thumbnail");
    target_path.with_file_name(format!("{file_name}.tmp.jpg"))
}

/// Moves a finished temporary file to its target. [`Publication::Replace`]
/// renames it over an existing target (never delete-then-write, so the target
/// is never missing); [`Publication::KeepExisting`] drops it when the target
/// exists.
fn publish_thumbnail(
    temporary: &Path,
    target: &Path,
    publication: Publication,
) -> anyhow::Result<()> {
    if publication == Publication::KeepExisting && target.exists() {
        let _ = fs::remove_file(temporary);
        return Ok(());
    }
    fs::rename(temporary, target)?;
    Ok(())
}

pub fn resolve_video_seek_seconds(duration_ms: Option<i64>) -> f64 {
    match duration_ms {
        Some(ms) => {
            let duration_s = (ms as f64 / 1000.0).max(0.0);
            if duration_s <= 0.0 {
                return 0.0;
            }

            let desired_seek = if duration_s < 1.0 {
                duration_s * 0.8
            } else if duration_s < 5.0 {
                1.0
            } else if duration_s >= 10.0 {
                10.0
            } else {
                duration_s - 1.0
            };

            let max_seek = (duration_s - VIDEO_SEEK_DURATION_EPSILON).max(0.0);
            desired_seek.clamp(0.0, max_seek)
        }
        None => 1.0,
    }
}

pub fn probe_video_duration_ms(ffmpeg_path: &Path, source_path: &Path) -> Option<i64> {
    if !source_path.exists() {
        return None;
    }

    if let Some(duration_ms) = crate::video_duration::probe_container_duration_ms(source_path) {
        return Some(duration_ms);
    }

    probe_video_duration_ms_via_tools(ffmpeg_path, source_path)
}

pub(crate) fn probe_video_duration_ms_via_tools(
    ffmpeg_path: &Path,
    source_path: &Path,
) -> Option<i64> {
    for ffprobe_path in ffprobe_candidates(ffmpeg_path) {
        if !is_launchable_tool_path(&ffprobe_path) {
            continue;
        }

        let mut command = video_tool_command(&ffprobe_path);
        command
            .arg("-v")
            .arg("error")
            .arg("-show_entries")
            .arg("format=duration")
            .arg("-of")
            .arg("default=noprint_wrappers=1:nokey=1")
            .args(LOCAL_VIDEO_INPUT_ARGS)
            .arg(source_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let output = run_command_output_with_timeout(&mut command, VIDEO_PROBE_TIMEOUT);

        let output = match output {
            Ok(output) => output,
            Err(_) => continue,
        };

        if !output.status.success() {
            continue;
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(duration_ms) = parse_duration_ms_from_ffprobe_stdout(&stdout) {
            return Some(duration_ms);
        }
    }

    if !is_launchable_tool_path(ffmpeg_path) {
        return None;
    }

    let mut command = ffmpeg_command(ffmpeg_path);
    command
        .arg("-hide_banner")
        .arg("-nostdin")
        .args(LOCAL_VIDEO_INPUT_ARGS)
        .arg("-i")
        .arg(source_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let output = run_command_output_with_timeout(&mut command, VIDEO_PROBE_TIMEOUT).ok()?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    parse_duration_ms_from_ffmpeg_stderr(&stderr)
}

fn parse_duration_ms_from_ffprobe_stdout(text: &str) -> Option<i64> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .and_then(|line| line.parse::<f64>().ok())
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(|seconds| (seconds * 1000.0).round() as i64)
}

fn parse_duration_ms_from_ffmpeg_stderr(text: &str) -> Option<i64> {
    let marker = "Duration: ";
    let start = text.find(marker)? + marker.len();
    let rest = &text[start..];
    let end = rest.find(',')?;
    let value = rest[..end].trim();

    let mut parts = value.split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }

    let total_seconds = hours * 3600.0 + minutes * 60.0 + seconds;
    Some((total_seconds * 1000.0).round() as i64)
}

fn ffprobe_candidates(ffmpeg_path: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    if let Some(file_name) = ffmpeg_path.file_name().and_then(|name| name.to_str()) {
        if let Some(suffix) = file_name.strip_prefix("ffmpeg") {
            candidates.push(ffmpeg_path.with_file_name(format!("ffprobe{suffix}")));
        }
    }

    if let Some(parent) = ffmpeg_path.parent() {
        candidates.push(parent.join("ffprobe"));
    }

    candidates.push(PathBuf::from("ffprobe"));
    candidates.push(PathBuf::from("/usr/bin/ffprobe"));

    let mut deduped = Vec::new();
    for candidate in candidates {
        if !deduped.contains(&candidate) {
            deduped.push(candidate);
        }
    }
    deduped
}

fn is_launchable_tool_path(path: &Path) -> bool {
    if path.components().count() == 1 {
        return true;
    }

    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }

    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

pub fn video_tool_status(ffmpeg_path: &Path) -> (bool, bool) {
    let available = |path: &Path| {
        let mut command = video_tool_command(path);
        command
            .arg("-version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        run_command_status_with_timeout(&mut command, Duration::from_secs(3))
            .map(|status| status.success())
            .unwrap_or(false)
    };
    let ffmpeg_available = available(ffmpeg_path);
    let ffprobe_available = ffprobe_candidates(ffmpeg_path)
        .iter()
        .any(|candidate| available(candidate));
    (ffmpeg_available, ffprobe_available)
}

fn ffmpeg_command(ffmpeg_path: &Path) -> Command {
    video_tool_command(ffmpeg_path)
}

fn video_tool_command(tool_path: &Path) -> Command {
    Command::new(tool_path)
}

fn run_command_status_with_timeout(
    command: &mut Command,
    timeout: Duration,
) -> anyhow::Result<ExitStatus> {
    let mut child = command.spawn()?;
    match wait_for_exit_with_timeout(&mut child, timeout)
        .inspect_err(|_| terminate_child(&mut child))?
    {
        Some(status) => Ok(status),
        None => {
            terminate_child(&mut child);
            Err(anyhow::anyhow!(
                "video tool execution timed out after {}ms",
                timeout.as_millis()
            ))
        }
    }
}

fn run_command_output_with_timeout(
    command: &mut Command,
    timeout: Duration,
) -> anyhow::Result<Output> {
    let mut child = command.spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    thread::scope(|scope| {
        let stdout_reader = stdout.map(|pipe| scope.spawn(move || drain_diagnostics(pipe)));
        let stderr_reader = stderr.map(|pipe| scope.spawn(move || drain_diagnostics(pipe)));
        let status = wait_for_exit_with_timeout(&mut child, timeout);
        if !matches!(status, Ok(Some(_))) {
            terminate_child(&mut child);
        }
        let stdout = match stdout_reader {
            Some(reader) => reader
                .join()
                .map_err(|_| anyhow::anyhow!("stdout reader panicked"))??,
            None => Vec::new(),
        };
        let stderr = match stderr_reader {
            Some(reader) => reader
                .join()
                .map_err(|_| anyhow::anyhow!("stderr reader panicked"))??,
            None => Vec::new(),
        };
        let status = status?.ok_or_else(|| {
            anyhow::anyhow!(
                "video tool execution timed out after {}ms",
                timeout.as_millis()
            )
        })?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    })
}

fn drain_diagnostics(mut reader: impl std::io::Read) -> std::io::Result<Vec<u8>> {
    const MAX_DIAGNOSTICS: usize = 64 * 1024;
    let mut retained = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let keep = count.min(MAX_DIAGNOSTICS - retained.len());
        retained.extend_from_slice(&buffer[..keep]);
    }
    Ok(retained)
}

fn wait_for_exit_with_timeout(
    child: &mut Child,
    timeout: Duration,
) -> std::io::Result<Option<ExitStatus>> {
    if let Some(status) = child.try_wait()? {
        return Ok(Some(status));
    }
    let deadline = Instant::now() + timeout;

    #[cfg(target_os = "linux")]
    if let Some(outcome) = wait_for_exit_pidfd(child, deadline)? {
        return Ok(outcome);
    }

    wait_for_exit_backoff(child, deadline)
}

#[cfg(target_os = "linux")]
fn wait_for_exit_pidfd(
    child: &mut Child,
    deadline: Instant,
) -> std::io::Result<Option<Option<ExitStatus>>> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    let pid = child.id() as libc::pid_t;
    // SAFETY: `child` has not been reaped yet so its PID belongs to this child
    // (even as a zombie). `SYS_pidfd_open` opens a CLOEXEC descriptor for `pid`.
    let raw_fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0 as libc::c_uint) };
    if raw_fd < 0 {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(Some(status)));
        }
        return Ok(None);
    }
    // SAFETY: `raw_fd` is a newly created valid file descriptor owned by this scope.
    let pidfd = unsafe { OwnedFd::from_raw_fd(raw_fd as libc::c_int) };

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(Some(child.try_wait()?));
        }
        let timeout_ms = remaining.as_millis().min(i32::MAX as u128).max(1) as libc::c_int;
        let mut pfd = libc::pollfd {
            fd: pidfd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `pfd` points to a valid single `pollfd` struct with an open `pidfd`.
        let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        if rc > 0 {
            if let Some(status) = child.try_wait()? {
                return Ok(Some(Some(status)));
            }
        } else if rc == 0 {
            if Instant::now() >= deadline {
                return Ok(Some(child.try_wait()?));
            }
        } else {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Ok(None);
        }
    }
}

fn wait_for_exit_backoff(
    child: &mut Child,
    deadline: Instant,
) -> std::io::Result<Option<ExitStatus>> {
    let mut interval = VIDEO_TOOL_POLL_MIN;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(None);
        }
        thread::sleep(interval.min(remaining));
        interval = (interval * 2).min(VIDEO_TOOL_POLL_MAX);
    }
}

fn terminate_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
pub(crate) mod test_support {
    /// A minimal big-endian Exif (TIFF) chunk with one Orientation entry.
    pub fn exif_orientation_chunk(orientation: u16) -> Vec<u8> {
        let mut tiff = b"MM\0\x2a".to_vec();
        tiff.extend_from_slice(&8u32.to_be_bytes());
        tiff.extend_from_slice(&1u16.to_be_bytes());
        tiff.extend_from_slice(&0x0112u16.to_be_bytes());
        tiff.extend_from_slice(&3u16.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&orientation.to_be_bytes());
        tiff.extend_from_slice(&[0, 0]);
        tiff.extend_from_slice(&0u32.to_be_bytes());
        tiff
    }

    /// Writes `image` as a JPEG or PNG with an optional Exif Orientation.
    pub fn write_oriented(
        path: &std::path::Path,
        image: &image::DynamicImage,
        format: image::ImageFormat,
        orientation: Option<u16>,
    ) {
        use image::ImageEncoder;
        let mut bytes = Vec::new();
        let rgb = image.to_rgb8();
        let exif = orientation.map(exif_orientation_chunk).unwrap_or_default();
        match format {
            image::ImageFormat::Jpeg => {
                let mut encoder =
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95);
                encoder.set_exif_metadata(exif).unwrap();
                encoder
                    .write_image(
                        rgb.as_raw(),
                        rgb.width(),
                        rgb.height(),
                        image::ExtendedColorType::Rgb8,
                    )
                    .unwrap();
            }
            image::ImageFormat::Png => {
                let mut encoder = image::codecs::png::PngEncoder::new_with_quality(
                    &mut bytes,
                    image::codecs::png::CompressionType::Fast,
                    image::codecs::png::FilterType::NoFilter,
                );
                encoder.set_exif_metadata(exif).unwrap();
                encoder
                    .write_image(
                        rgb.as_raw(),
                        rgb.width(),
                        rgb.height(),
                        image::ExtendedColorType::Rgb8,
                    )
                    .unwrap();
            }
            other => panic!("unsupported fixture format {other:?}"),
        }
        std::fs::write(path, bytes).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::write_oriented;
    use super::{
        create_video_thumb, exceeds_decode_budget, first_non_flat_gif_frame_within, is_flat_frame,
        is_gif, parse_duration_ms_from_ffmpeg_stderr, parse_duration_ms_from_ffprobe_stdout,
        probe_video_duration_ms, render_image_thumb, resolve_video_seek_seconds, sample_is_flat,
        temporary_thumb_path, thumb_target, thumbnail_of, top_biased_square_crop_rect, FrameChoice,
        GifSearchBudget, Orientation, SourceVersion, FLAT_LUMA_WINDOW, GIF_FLAT_SEARCH_FRAMES,
        GIF_FLAT_SEARCH_PIXELS, GIF_FLAT_SEARCH_TIME, MAX_DECODE_PIXELS,
    };

    #[test]
    fn thumb_target_is_stable_for_identical_source_versions() {
        let dir = std::path::Path::new("/tmp");
        let version = SourceVersion::new("/media/a.png", 123, 456);
        assert_eq!(thumb_target(dir, &version), thumb_target(dir, &version));
    }

    #[test]
    fn thumb_target_changes_when_any_version_component_changes() {
        let dir = std::path::Path::new("/tmp");
        let base = SourceVersion::new("/media/a.png", 123, 456);
        let by_size = SourceVersion::new("/media/a.png", 124, 456);
        let by_mtime = SourceVersion::new("/media/a.png", 123, 457);
        let by_path = SourceVersion::new("/media/b.png", 123, 456);

        for changed in [by_size, by_mtime, by_path] {
            assert_ne!(
                thumb_target(dir, &base),
                thumb_target(dir, &changed),
                "target must differ after source change"
            );
        }
    }

    #[test]
    fn decode_budget_rejects_extreme_dimensions_only() {
        assert!(!exceeds_decode_budget(0, 0));
        assert!(!exceeds_decode_budget(390, 390));
        assert!(!exceeds_decode_budget(10_000, 5_000));
        // Exactly at the budget is still allowed.
        let side = (MAX_DECODE_PIXELS as f64).sqrt() as u32;
        assert!(!exceeds_decode_budget(side, side));
        assert!(exceeds_decode_budget(side, side + 1));
        assert!(exceeds_decode_budget(u32::MAX, u32::MAX));
    }

    #[test]
    fn top_biased_crop_rect_is_used_for_tall_images() {
        let crop = top_biased_square_crop_rect(1080, 1920);
        assert_eq!(crop, Some((0, 96, 1080)));
    }

    #[test]
    fn top_biased_crop_rect_clamps_offset_to_available_range() {
        let crop_default_offset = top_biased_square_crop_rect(500, 830);
        assert_eq!(crop_default_offset, Some((0, 96, 500)));

        let crop_small_range = top_biased_square_crop_rect(100, 160);
        assert_eq!(crop_small_range, Some((0, 60, 100)));
    }

    #[test]
    fn top_biased_crop_rect_skips_non_tall_images() {
        assert_eq!(top_biased_square_crop_rect(1200, 1200), None);
        assert_eq!(top_biased_square_crop_rect(1600, 900), None);
        assert_eq!(top_biased_square_crop_rect(1000, 1400), None);
    }

    #[test]
    fn parse_duration_ms_from_ffmpeg_output() {
        let stderr = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'clip.mp4':\n  Duration: 00:01:02.50, start: 0.000000, bitrate: 512 kb/s";
        let duration = parse_duration_ms_from_ffmpeg_stderr(stderr);
        assert_eq!(duration, Some(62_500));
    }

    #[test]
    fn parse_duration_returns_none_when_marker_is_missing() {
        let stderr = "ffmpeg version ...\nNo duration available";
        assert_eq!(parse_duration_ms_from_ffmpeg_stderr(stderr), None);
    }

    #[test]
    fn parse_duration_ms_from_ffprobe_output() {
        assert_eq!(
            parse_duration_ms_from_ffprobe_stdout("62.500000\n"),
            Some(62_500)
        );
        assert_eq!(parse_duration_ms_from_ffprobe_stdout("\n"), None);
    }

    #[test]
    fn resolve_video_seek_seconds_uses_expected_boundaries() {
        assert_eq!(resolve_video_seek_seconds(Some(4_000)), 1.0);
        assert_eq!(resolve_video_seek_seconds(Some(8_000)), 7.0);
        assert!((resolve_video_seek_seconds(Some(10_000)) - 9.999).abs() < 1e-9);
        assert_eq!(resolve_video_seek_seconds(Some(15_000)), 10.0);
    }

    #[test]
    fn resolve_video_seek_seconds_handles_subsecond_videos() {
        assert!((resolve_video_seek_seconds(Some(120)) - 0.096).abs() < 1e-9);
        assert!((resolve_video_seek_seconds(Some(400)) - 0.320).abs() < 1e-9);
        assert!((resolve_video_seek_seconds(Some(900)) - 0.720).abs() < 1e-9);
        assert!((resolve_video_seek_seconds(Some(1_000)) - 0.999).abs() < 1e-9);
    }

    #[test]
    fn resolve_video_seek_seconds_clamps_non_positive_values() {
        assert_eq!(resolve_video_seek_seconds(Some(0)), 0.0);
        assert_eq!(resolve_video_seek_seconds(Some(-500)), 0.0);
    }

    #[test]
    fn resolve_video_seek_seconds_defaults_without_duration() {
        assert_eq!(resolve_video_seek_seconds(None), 1.0);
    }

    #[test]
    #[cfg(unix)]
    fn probes_and_renders_thumbnail_with_system_video_tools() {
        let ffmpeg = std::path::Path::new("/usr/bin/ffmpeg");
        if !ffmpeg.is_file() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let video = tmp.path().join("sample.mp4");
        let thumb = tmp.path().join("sample.jpg");
        let status = std::process::Command::new(ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=64x64:d=0.5",
                "-c:v",
                "mpeg4",
                "-pix_fmt",
                "yuv420p",
                "-y",
            ])
            .arg(&video)
            .status()
            .expect("generate video fixture");
        assert!(status.success());
        assert!(probe_video_duration_ms(ffmpeg, &video).is_some());
        create_video_thumb(ffmpeg, &video, &thumb, 0.1, super::VideoFrameSeek::Exact)
            .expect("render video thumbnail");
        assert!(thumb.is_file());
    }
    #[cfg(unix)]
    #[test]
    fn drains_both_pipes_beyond_capacity_and_caps_retained_output() {
        let mut command = std::process::Command::new("sh");
        command
            .args([
                "-c",
                "head -c 262144 /dev/zero; head -c 262144 /dev/zero >&2",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let output =
            super::run_command_output_with_timeout(&mut command, std::time::Duration::from_secs(3))
                .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), 65536);
        assert_eq!(output.stderr.len(), 65536);
        let mut command = std::process::Command::new("sh");
        command
            // Never ends on its own and burns no CPU; the timeout and kill path is the same.
            .args(["-c", "exec sleep 30"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let started = std::time::Instant::now();
        assert!(super::run_command_output_with_timeout(
            &mut command,
            std::time::Duration::from_millis(30)
        )
        .is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn version_token_is_a_prefix_of_the_thumbnail_file_stem() {
        let version = super::SourceVersion::new("/library/a.jpg", 1234, 5_000_000_001);
        let target = super::thumb_target(std::path::Path::new("/thumbs"), &version);
        let stem = target.file_stem().unwrap().to_string_lossy().to_string();
        let token = super::thumb_version_token("/library/a.jpg", 1234, 5_000_000_001);
        assert_eq!(token.len(), super::THUMB_VERSION_LEN);
        assert!(stem.starts_with(&token));
        assert_ne!(
            token,
            super::thumb_version_token("/library/a.jpg", 1234, 5_000_000_002),
            "a new mtime changes the URL"
        );
    }
    fn thumb_dimensions(source: image::DynamicImage, format: image::ImageFormat) -> (u32, u32) {
        let dir = tempfile::tempdir().unwrap();
        let source_path = dir.path().join("source.img");
        source.save_with_format(&source_path, format).unwrap();
        let target = dir.path().join("thumbs/out.jpg");
        super::create_image_thumb(&source_path, &target).unwrap();
        image::image_dimensions(&target).unwrap()
    }

    #[test]
    fn scaled_jpeg_decode_keeps_thumbnail_geometry() {
        let mut wide_raw = Vec::with_capacity(2_000 * 1_000 * 3);
        for y in 0..1_000_usize {
            let gy = (y % 256) as u8;
            for x in 0..2_000_usize {
                wide_raw.extend_from_slice(&[(x % 256) as u8, gy, 90]);
            }
        }
        let wide = image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(2_000, 1_000, wide_raw).unwrap(),
        );
        assert_eq!(thumb_dimensions(wide, image::ImageFormat::Jpeg), (390, 195));
        // Tall images keep the top-biased square crop at full thumbnail size.
        let tall = image::DynamicImage::ImageRgb8(image::RgbImage::new(800, 2_000));
        assert_eq!(thumb_dimensions(tall, image::ImageFormat::Jpeg), (390, 390));
        let gray = image::DynamicImage::ImageLuma8(image::GrayImage::new(1_600, 1_200));
        assert_eq!(thumb_dimensions(gray, image::ImageFormat::Jpeg), (390, 293));
        // Non-JPEG sources take the general decoder.
        let png = image::DynamicImage::ImageRgb8(image::RgbImage::new(1_200, 600));
        assert_eq!(thumb_dimensions(png, image::ImageFormat::Png), (390, 195));
    }

    #[test]
    fn scaled_decode_request_covers_the_crop_width_of_tall_images() {
        assert_eq!(super::scaled_decode_request(6_000, 4_000), (390, 390));
        assert_eq!(super::scaled_decode_request(1_000, 3_000), (390, 1_170));
        assert_eq!(super::scaled_decode_request(1, 65_535), (390, u16::MAX));
    }

    #[test]
    fn broken_jpeg_reports_an_error_instead_of_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("broken.jpg");
        std::fs::write(&source, [0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J']).unwrap();
        assert!(super::create_image_thumb(&source, &dir.path().join("out.jpg")).is_err());
    }
    const RED: [u8; 3] = [230, 20, 20];
    const GREEN: [u8; 3] = [20, 230, 20];
    const BLUE: [u8; 3] = [20, 20, 230];
    const WHITE: [u8; 3] = [240, 240, 240];

    /// Stored pixels: red top-left, green top-right, blue bottom-left, white
    /// bottom-right, so every orientation gives a distinct corner order.
    fn quadrants(width: u32, height: u32) -> image::DynamicImage {
        let w = width as usize;
        let h = height as usize;
        let half_w = w / 2;
        let half_h = h / 2;
        let mut top_row = Vec::with_capacity(w * 3);
        for _ in 0..half_w {
            top_row.extend_from_slice(&RED);
        }
        for _ in half_w..w {
            top_row.extend_from_slice(&GREEN);
        }
        let mut bottom_row = Vec::with_capacity(w * 3);
        for _ in 0..half_w {
            bottom_row.extend_from_slice(&BLUE);
        }
        for _ in half_w..w {
            bottom_row.extend_from_slice(&WHITE);
        }
        let mut raw = Vec::with_capacity(w * h * 3);
        for _ in 0..half_h {
            raw.extend_from_slice(&top_row);
        }
        for _ in half_h..h {
            raw.extend_from_slice(&bottom_row);
        }
        image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(width, height, raw).unwrap())
    }

    /// Colors at the centers of the four quadrants: TL, TR, BL, BR.
    fn corner_colors(image: &image::DynamicImage) -> [[u8; 3]; 4] {
        let rgb = image.to_rgb8();
        let (width, height) = rgb.dimensions();
        [(1, 1), (3, 1), (1, 3), (3, 3)]
            .map(|(x, y)| rgb.get_pixel(width * x / 4, height * y / 4).0)
    }

    fn assert_corners(actual: [[u8; 3]; 4], expected: [[u8; 3]; 4], context: &str) {
        for (actual, expected) in actual.iter().zip(expected) {
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, e)| a.abs_diff(e) <= 48),
                "{context}: corners {actual:?} do not match {expected:?}"
            );
        }
    }

    /// Exif orientation, displayed (landscape?) and expected corner colors.
    const ORIENTATION_CASES: [(Option<u16>, bool, [[u8; 3]; 4]); 7] = [
        (None, true, [RED, GREEN, BLUE, WHITE]),
        (Some(1), true, [RED, GREEN, BLUE, WHITE]),
        // Mirrored horizontally.
        (Some(2), true, [GREEN, RED, WHITE, BLUE]),
        (Some(3), true, [WHITE, BLUE, GREEN, RED]),
        // Transposed (rotated 90 degrees clockwise and mirrored).
        (Some(5), false, [RED, BLUE, GREEN, WHITE]),
        // Rotated 90 degrees clockwise, the usual phone portrait.
        (Some(6), false, [BLUE, RED, WHITE, GREEN]),
        // Rotated 90 degrees counter-clockwise.
        (Some(8), false, [GREEN, WHITE, RED, BLUE]),
    ];

    #[test]
    fn exif_orientation_is_applied_on_the_scaled_jpeg_path() {
        let dir = tempfile::tempdir().unwrap();
        let picture = quadrants(1_040, 780);
        for (orientation, landscape, corners) in ORIENTATION_CASES {
            let source = dir.path().join("source.jpg");
            write_oriented(&source, &picture, image::ImageFormat::Jpeg, orientation);
            let context = format!("jpeg orientation {orientation:?}");
            let expected = orientation
                .and_then(|value| Orientation::from_exif(value as u8))
                .unwrap_or(Orientation::NoTransforms);
            assert_eq!(
                super::image_orientation(&source).unwrap(),
                expected,
                "{context}"
            );

            let decoded = super::decode_scaled_jpeg(&source)
                .unwrap()
                .expect("an RGB JPEG takes the scaled path");
            assert_eq!(decoded.width() > decoded.height(), landscape, "{context}");
            assert_corners(corner_colors(&decoded), corners, &context);

            let target = dir.path().join(format!("thumbs/jpeg-{orientation:?}.jpg"));
            super::create_image_thumb(&source, &target).unwrap();
            let thumb = image::open(&target).unwrap();
            let size = if landscape { (390, 293) } else { (293, 390) };
            assert_eq!((thumb.width(), thumb.height()), size, "{context}");
            assert_corners(corner_colors(&thumb), corners, &context);
        }
    }

    #[test]
    fn exif_orientation_is_applied_on_the_general_decoder_path() {
        let dir = tempfile::tempdir().unwrap();
        let picture = quadrants(800, 600);
        for (orientation, landscape, corners) in ORIENTATION_CASES {
            let context = format!("orientation {orientation:?}");
            // A JPEG through `image` itself, as CMYK and 16-bit JPEGs go.
            let jpeg = dir.path().join("source.jpg");
            write_oriented(&jpeg, &picture, image::ImageFormat::Jpeg, orientation);
            let decoded = super::decode_full(&jpeg).unwrap();
            assert_eq!(decoded.width() > decoded.height(), landscape, "{context}");
            assert_corners(corner_colors(&decoded), corners, &context);

            let png = dir.path().join("source.png");
            write_oriented(&png, &picture, image::ImageFormat::Png, orientation);
            let target = dir.path().join(format!("thumbs/png-{orientation:?}.jpg"));
            super::create_image_thumb(&png, &target).unwrap();
            let thumb = image::open(&target).unwrap();
            let size = if landscape { (390, 293) } else { (293, 390) };
            assert_eq!((thumb.width(), thumb.height()), size, "png {context}");
            assert_corners(corner_colors(&thumb), corners, &format!("png {context}"));
        }
    }

    #[test]
    fn tall_image_crop_is_decided_on_the_displayed_size() {
        let dir = tempfile::tempdir().unwrap();
        let picture = quadrants(1_560, 780);
        // Stored landscape 2:1. Rotated by 90 degrees it is a 1:2 portrait,
        // which gets the top-biased square crop.
        for (format, name) in [
            (image::ImageFormat::Jpeg, "wide.jpg"),
            (image::ImageFormat::Png, "wide.png"),
        ] {
            let source = dir.path().join(name);
            for (orientation, size) in [
                (Some(1), (390, 195)),
                (Some(3), (390, 195)),
                (Some(6), (390, 390)),
                (Some(8), (390, 390)),
            ] {
                write_oriented(&source, &picture, format, orientation);
                let target = dir
                    .path()
                    .join(format!("thumbs/{name}-{orientation:?}.jpg"));
                super::create_image_thumb(&source, &target).unwrap();
                assert_eq!(
                    image::image_dimensions(&target).unwrap(),
                    size,
                    "{name} orientation {orientation:?}"
                );
            }
        }
        // The crop keeps the displayed top: for orientation 6 that is the
        // stored left edge (red over blue becomes blue left of red).
        let source = dir.path().join("portrait.jpg");
        write_oriented(&source, &picture, image::ImageFormat::Jpeg, Some(6));
        let target = dir.path().join("thumbs/portrait.jpg");
        super::create_image_thumb(&source, &target).unwrap();
        let thumb = image::open(&target).unwrap();
        let [top_left, top_right, ..] = corner_colors(&thumb);
        assert_corners(
            [top_left, top_right, BLUE, RED],
            [BLUE, RED, BLUE, RED],
            "cropped portrait",
        );
    }

    #[test]
    fn oriented_decode_request_swaps_axes_for_quarter_turns() {
        // Stored 3000x1000 displayed as a 1000x3000 portrait: the crop width
        // is the stored height.
        assert_eq!(
            super::oriented_decode_request(3_000, 1_000, Orientation::Rotate90),
            (1_170, 390)
        );
        assert_eq!(
            super::oriented_decode_request(3_000, 1_000, Orientation::Rotate270FlipH),
            (1_170, 390)
        );
        assert_eq!(
            super::oriented_decode_request(3_000, 1_000, Orientation::Rotate180),
            (390, 390)
        );
        assert_eq!(
            super::oriented_decode_request(1_000, 3_000, Orientation::NoTransforms),
            (390, 1_170)
        );
    }

    #[test]
    fn unreadable_exif_orientation_leaves_the_stored_orientation() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.jpg");
        // Orientation value 9 is outside the Exif range.
        write_oriented(
            &source,
            &quadrants(1_200, 900),
            image::ImageFormat::Jpeg,
            Some(9),
        );
        assert_eq!(
            super::image_orientation(&source).unwrap(),
            Orientation::NoTransforms
        );
        let target = dir.path().join("thumbs/out.jpg");
        super::create_image_thumb(&source, &target).unwrap();
        assert_eq!(image::image_dimensions(&target).unwrap(), (390, 293));
    }

    #[test]
    fn keyframe_mode_renders_a_long_gop_video_with_system_tools() {
        let ffmpeg = std::path::Path::new("/usr/bin/ffmpeg");
        if !ffmpeg.is_file() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let video = tmp.path().join("gop.mp4");
        let status = std::process::Command::new(ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x120:rate=10",
                "-t",
                "5",
                "-g",
                "20",
                "-c:v",
                "mpeg4",
                "-pix_fmt",
                "yuv420p",
                "-y",
            ])
            .arg(&video)
            .status()
            .expect("generate video fixture");
        assert!(status.success());
        let thumb = tmp.path().join("gop.jpg");
        super::create_video_thumb(ffmpeg, &video, &thumb, 3.0, super::VideoFrameSeek::Keyframe)
            .expect("render keyframe thumbnail");
        assert_eq!(image::image_dimensions(&thumb).unwrap().0, 390);
    }

    #[test]
    fn video_tools_refuse_reference_content_and_still_read_real_containers() {
        use crate::test_support::{
            connection_arrived, loopback_listener, reference_fixtures, OpenWatch,
        };
        let ffmpeg = std::path::Path::new("/usr/bin/ffmpeg");
        if !ffmpeg.is_file() {
            return;
        }
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("root");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let secret = outside.join("secret.mp4");
        let sibling = root.join("sibling.mp4");
        let status = std::process::Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=64x36:rate=5", "-t", "2", "-c:v", "mpeg4"])
            .arg(&secret)
            .status()
            .expect("generate video fixture");
        assert!(status.success());
        std::fs::copy(&secret, &sibling).unwrap();
        let (listener, url) = loopback_listener();
        let fixtures = reference_fixtures(&url, secret.to_str().unwrap(), "sibling.mp4");
        for (name, content) in &fixtures {
            std::fs::write(root.join(name), content).unwrap();
        }
        let watch = OpenWatch::new(&[&secret, &sibling]);

        // Run the independent reference fixture checks across a small bounded worker pool.
        let next_fixture = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| loop {
                    let index = next_fixture.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((name, _)) = fixtures.get(index) else {
                        break;
                    };
                    let source = root.join(name);
                    assert_eq!(probe_video_duration_ms(ffmpeg, &source), None, "{name}");
                    let thumb = tmp.path().join(format!("{name}.jpg"));
                    for seek in [
                        super::VideoFrameSeek::Keyframe,
                        super::VideoFrameSeek::Exact,
                    ] {
                        assert!(
                            create_video_thumb(ffmpeg, &source, &thumb, 0.0, seek).is_err(),
                            "{name}"
                        );
                    }
                    assert!(!thumb.exists(), "{name} produced a thumbnail");
                });
            }
        });
        assert!(
            !connection_arrived(&listener),
            "a fixture reached the network"
        );
        assert!(!watch.opened(), "a fixture opened a file it names");

        // WebM uses the Matroska demuxer; it is not generated here because it
        // needs an encoder that not every ffmpeg build has.
        let real_mp4 = root.join("real.mp4");
        std::fs::copy(&secret, &real_mp4).unwrap();
        let root_ref = root.as_path();
        let real_mp4_ref = real_mp4.as_path();
        let tmp_ref = tmp.path();
        std::thread::scope(|scope| {
            for extension in ["mp4", "mkv", "mov", "avi"] {
                scope.spawn(move || {
                    let source = root_ref.join(format!("real.{extension}"));
                    if extension != "mp4" {
                        let status = std::process::Command::new(ffmpeg)
                            .args(["-hide_banner", "-loglevel", "error", "-i"])
                            .arg(real_mp4_ref)
                            .args(["-c", "copy", "-y"])
                            .arg(&source)
                            .status()
                            .expect("remux video fixture");
                        assert!(status.success(), "remux {extension}");
                    }
                    let duration = probe_video_duration_ms(ffmpeg, &source);
                    assert!(
                        duration.is_some_and(|ms| ms > 1_500),
                        "{extension}: {duration:?}"
                    );
                    let thumb = tmp_ref.join(format!("real-{extension}.jpg"));
                    create_video_thumb(ffmpeg, &source, &thumb, 1.0, super::VideoFrameSeek::Exact)
                        .expect("render video thumbnail");
                    assert_eq!(
                        image::image_dimensions(&thumb).unwrap().0,
                        390,
                        "{extension}"
                    );
                });
            }
        });
    }

    /// An executable shell script standing in for ffmpeg or ffprobe.
    #[cfg(unix)]
    fn fake_tool(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn jpeg_sources_are_recognized_by_their_magic_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let jpeg = dir.path().join("photo.png");
        quadrants(64, 48)
            .save_with_format(&jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let png = dir.path().join("photo.jpg");
        quadrants(64, 48)
            .save_with_format(&png, image::ImageFormat::Png)
            .unwrap();
        let short = dir.path().join("short.jpg");
        std::fs::write(&short, [0xFF, 0xD8]).unwrap();

        // The content decides, not the extension.
        assert!(super::is_jpeg(&jpeg).unwrap());
        assert!(!super::is_jpeg(&png).unwrap());
        assert!(!super::is_jpeg(&short).unwrap());
    }

    #[test]
    fn an_oriented_image_is_shrunk_to_the_decode_request_before_it_is_rotated() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.png");
        // Rotate180 keeps the axes. Neither image gets the tall crop, so the
        // request is the 390x390 thumbnail box; each exceeds it on one axis.
        for (width, height) in [(1_600, 200), (300, 450)] {
            write_oriented(
                &source,
                &quadrants(width, height),
                image::ImageFormat::Png,
                Some(3),
            );
            let decoded = super::decode_full(&source).unwrap();
            assert!(
                decoded.width() <= 390 && decoded.height() <= 390,
                "{width}x{height} decoded at {}x{}",
                decoded.width(),
                decoded.height()
            );
        }
    }

    #[test]
    fn top_biased_crop_rect_rejects_a_zero_axis() {
        assert_eq!(top_biased_square_crop_rect(0, 10), None);
        assert_eq!(top_biased_square_crop_rect(10, 0), None);
    }

    #[test]
    fn a_five_second_video_seeks_one_second_before_its_end() {
        assert_eq!(resolve_video_seek_seconds(Some(5_000)), 4.0);
    }

    #[test]
    fn ffprobe_durations_must_be_finite_and_not_negative() {
        assert_eq!(parse_duration_ms_from_ffprobe_stdout("-1.5\n"), None);
        assert_eq!(parse_duration_ms_from_ffprobe_stdout("inf\n"), None);
        assert_eq!(parse_duration_ms_from_ffprobe_stdout("NaN\n"), None);
    }

    #[test]
    fn ffmpeg_durations_count_hours_and_minutes() {
        let stderr = "  Duration: 01:02:03.25, start: 0.000000, bitrate: 512 kb/s";
        assert_eq!(
            parse_duration_ms_from_ffmpeg_stderr(stderr),
            Some(3_723_250)
        );
    }

    #[test]
    fn ffprobe_is_looked_up_beside_ffmpeg_first_without_duplicates() {
        use std::path::PathBuf;
        assert_eq!(
            super::ffprobe_candidates(std::path::Path::new("/opt/tools/ffmpeg-7")),
            [
                PathBuf::from("/opt/tools/ffprobe-7"),
                PathBuf::from("/opt/tools/ffprobe"),
                PathBuf::from("ffprobe"),
                PathBuf::from("/usr/bin/ffprobe"),
            ]
        );
        assert_eq!(
            super::ffprobe_candidates(std::path::Path::new("/usr/bin/ffmpeg")),
            [PathBuf::from("/usr/bin/ffprobe"), PathBuf::from("ffprobe")]
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_bare_names_and_executable_files_are_launchable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let executable = fake_tool(dir.path(), "ffmpeg", "exit 0");
        let plain = dir.path().join("plain");
        std::fs::write(&plain, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).unwrap();

        assert!(super::is_launchable_tool_path(std::path::Path::new(
            "ffmpeg"
        )));
        assert!(super::is_launchable_tool_path(&executable));
        assert!(!super::is_launchable_tool_path(&plain));
        assert!(!super::is_launchable_tool_path(dir.path()));
        assert!(!super::is_launchable_tool_path(&dir.path().join("missing")));
    }

    #[cfg(unix)]
    #[test]
    fn video_tool_status_reports_each_tool_by_its_version_run() {
        let dir = tempfile::tempdir().unwrap();
        let working = dir.path().join("working");
        let ffmpeg = fake_tool(&working, "ffmpeg", "exit 0");
        fake_tool(&working, "ffprobe", "exit 0");
        let broken = dir.path().join("broken");
        let broken_ffmpeg = fake_tool(&broken, "ffmpeg", "exit 1");
        fake_tool(&broken, "ffprobe", "exit 0");

        assert_eq!(super::video_tool_status(&ffmpeg), (true, true));
        assert_eq!(super::video_tool_status(&broken_ffmpeg), (false, true));
    }

    #[cfg(unix)]
    #[test]
    fn duration_probe_prefers_ffprobe_and_falls_back_to_ffmpeg_output() {
        let dir = tempfile::tempdir().unwrap();
        // Not a container any real ffprobe on the machine could read.
        let source = dir.path().join("clip.mp4");
        std::fs::write(&source, b"not a video").unwrap();
        let ffmpeg_output = "echo '  Duration: 00:00:03.00, start: 0.000000' >&2; exit 1";

        let answering = dir.path().join("answering");
        let ffmpeg = fake_tool(&answering, "ffmpeg", ffmpeg_output);
        fake_tool(&answering, "ffprobe", "echo 12.5");
        assert_eq!(probe_video_duration_ms(&ffmpeg, &source), Some(12_500));

        // A failing ffprobe is not read, even when it prints a number.
        let failing = dir.path().join("failing");
        let ffmpeg = fake_tool(&failing, "ffmpeg", ffmpeg_output);
        fake_tool(&failing, "ffprobe", "echo 12.5; exit 1");
        assert_eq!(probe_video_duration_ms(&ffmpeg, &source), Some(3_000));

        assert_eq!(
            probe_video_duration_ms(&ffmpeg, &dir.path().join("missing.mp4")),
            None
        );
    }

    fn rgb_filled(width: u32, height: u32, color: [u8; 3]) -> image::RgbImage {
        image::RgbImage::from_pixel(width, height, image::Rgb(color))
    }

    /// 10 x 10 picture: `share` pixels grey 100, the rest grey 200 (two
    /// windows 100 levels apart).
    fn two_grey_levels(share: usize) -> image::RgbImage {
        let mut image = rgb_filled(10, 10, [200, 200, 200]);
        for (index, pixel) in image.pixels_mut().enumerate() {
            if index < share {
                *pixel = image::Rgb([100, 100, 100]);
            }
        }
        image
    }

    fn horizontal_gradient(width: u32, height: u32) -> image::RgbImage {
        image::RgbImage::from_fn(width, height, |x, _| {
            let level = (x * 255 / (width - 1)) as u8;
            image::Rgb([level, level, level])
        })
    }

    #[test]
    fn black_white_and_single_colour_pictures_are_flat() {
        assert!(is_flat_frame(&rgb_filled(40, 30, [0, 0, 0])));
        assert!(is_flat_frame(&rgb_filled(40, 30, [255, 255, 255])));
        assert!(is_flat_frame(&rgb_filled(40, 30, [20, 140, 200])));
    }

    #[test]
    fn an_empty_picture_is_not_flat() {
        assert!(!is_flat_frame(&image::RgbImage::new(0, 0)));
        assert!(!is_flat_frame(&image::RgbImage::new(0, 10)));
    }

    #[test]
    fn eighty_percent_in_one_luma_window_is_the_flat_boundary() {
        assert!(!is_flat_frame(&two_grey_levels(79)), "79 %");
        assert!(is_flat_frame(&two_grey_levels(80)), "80 %");
        assert!(is_flat_frame(&two_grey_levels(81)), "81 %");
        assert!(
            is_flat_frame(&two_grey_levels(20)),
            "the 80 % may be the bright level"
        );
        assert!(!is_flat_frame(&two_grey_levels(21)), "79 % bright");
    }

    #[test]
    fn the_luma_window_is_25_levels_wide() {
        let mut spread = rgb_filled(10, 10, [0, 0, 0]);
        for (index, pixel) in spread.pixels_mut().enumerate() {
            let level = if index < 50 {
                100
            } else {
                100 + (FLAT_LUMA_WINDOW as u8 - 1)
            };
            *pixel = image::Rgb([level, level, level]);
        }
        assert!(
            is_flat_frame(&spread),
            "levels 100 and 124 share one window"
        );
        for pixel in spread.pixels_mut().skip(50) {
            *pixel = image::Rgb([125, 125, 125]);
        }
        assert!(!is_flat_frame(&spread), "levels 100 and 125 do not");
    }

    #[test]
    fn a_letterboxed_picture_is_not_flat() {
        // Black bars cover 35 % of the rows around a full-range picture.
        let content = horizontal_gradient(100, 100);
        let mut framed = rgb_filled(100, 100, [0, 0, 0]);
        for y in 18..83 {
            for x in 0..100 {
                framed.put_pixel(x, y, *content.get_pixel(x, y));
            }
        }
        assert!(!is_flat_frame(&framed));
    }

    #[test]
    fn a_dark_scene_with_a_bright_object_is_not_flat() {
        let mut scene = rgb_filled(100, 100, [3, 3, 3]);
        for y in 20..80 {
            for x in 20..70 {
                scene.put_pixel(x, y, image::Rgb([250, 240, 230]));
            }
        }
        // 30 % of the pixels are bright, 70 % dark.
        assert!(!is_flat_frame(&scene));
    }

    #[test]
    fn an_ordinary_picture_is_not_flat() {
        assert!(!is_flat_frame(&horizontal_gradient(256, 64)));
    }

    fn write_gif(path: &std::path::Path, frames: &[image::RgbImage]) {
        let file = std::fs::File::create(path).unwrap();
        let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(file, 30);
        encoder
            .set_repeat(image::codecs::gif::Repeat::Infinite)
            .unwrap();
        for frame in frames {
            let rgba = image::DynamicImage::ImageRgb8(frame.clone()).to_rgba8();
            encoder.encode_frame(image::Frame::new(rgba)).unwrap();
        }
    }

    fn rendered(frames: &[image::RgbImage]) -> (FrameChoice, image::RgbImage, Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("clip.gif");
        write_gif(&source, frames);
        let target = dir.path().join("thumbs/clip.jpg");
        let choice = render_image_thumb(&source, &target).unwrap();
        assert!(
            !temporary_thumb_path(&target).exists(),
            "temporary file left behind"
        );
        let bytes = std::fs::read(&target).unwrap();
        let thumb = image::open(&target).unwrap().to_rgb8();
        (choice, thumb, bytes)
    }

    /// Left half red, right half white: a frame that is not flat.
    fn red_and_white(size: u32) -> image::RgbImage {
        image::RgbImage::from_fn(size, size, |x, _| {
            if x < size / 2 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([255, 255, 255])
            }
        })
    }

    /// The pixel in the middle of the left half.
    fn centre(image: &image::RgbImage) -> [u8; 3] {
        image.get_pixel(image.width() / 4, image.height() / 2).0
    }

    fn is_reddish(pixel: [u8; 3]) -> bool {
        pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60
    }

    #[test]
    fn a_gif_that_starts_black_takes_its_first_red_frame() {
        let black = rgb_filled(64, 64, [0, 0, 0]);
        let red = red_and_white(64);
        let (choice, thumb, _) = rendered(&[black.clone(), black, red]);
        assert_eq!(choice, FrameChoice::Later);
        assert!(is_reddish(centre(&thumb)), "{:?}", centre(&thumb));
    }

    #[test]
    fn a_replacing_picture_render_renames_over_an_existing_target() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("clip.gif");
        let black = rgb_filled(64, 64, [0, 0, 0]);
        write_gif(&source, &[black.clone(), black, red_and_white(64)]);
        let target = dir.path().join("thumbs/clip.jpg");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"existing").unwrap();

        // An ordinary render keeps the existing target and leaves nothing else.
        assert_eq!(
            render_image_thumb(&source, &target).unwrap(),
            FrameChoice::Later
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        assert!(!temporary_thumb_path(&target).exists());

        // A replacing one puts the new picture in its place.
        assert_eq!(
            super::render_image_thumb_as(&source, &target, super::Publication::Replace).unwrap(),
            FrameChoice::Later
        );
        assert!(is_reddish(centre(&image::open(&target).unwrap().to_rgb8())));
        let names: Vec<_> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("clip.jpg")]);
    }

    #[test]
    fn an_all_black_gif_falls_back_to_the_first_frame() {
        let black = rgb_filled(64, 64, [0, 0, 0]);
        let (choice, thumb, bytes) = rendered(&[black.clone(), black.clone(), black.clone()]);
        assert_eq!(choice, FrameChoice::FlatFallback);
        assert!(centre(&thumb).iter().all(|channel| *channel < 20));
        // The fallback is the picture a one-frame GIF gives.
        let (_, _, single) = rendered(&[black]);
        assert_eq!(bytes, single);
    }

    #[test]
    fn the_gif_search_stops_after_its_frame_budget() {
        let black = rgb_filled(16, 16, [0, 0, 0]);
        let red = red_and_white(16);
        // The last frame inside the budget is frame 300 (index 299).
        let mut inside = vec![black.clone(); GIF_FLAT_SEARCH_FRAMES - 1];
        inside.push(red.clone());
        let (choice, thumb, _) = rendered(&inside);
        assert_eq!(choice, FrameChoice::Later);
        assert!(is_reddish(centre(&thumb)));

        let mut beyond = vec![black; GIF_FLAT_SEARCH_FRAMES];
        beyond.push(red);
        let (choice, thumb, _) = rendered(&beyond);
        assert_eq!(choice, FrameChoice::FlatFallback);
        assert!(centre(&thumb).iter().all(|channel| *channel < 20));
    }

    #[test]
    fn a_gif_with_a_picture_on_its_first_frame_is_drawn_from_it() {
        let picture = horizontal_gradient(64, 64);
        let red = red_and_white(64);
        let (choice, thumb, bytes) = rendered(&[picture.clone(), red]);
        assert_eq!(choice, FrameChoice::First);
        assert!(!is_reddish(centre(&thumb)));
        let (_, _, single) = rendered(&[picture]);
        assert_eq!(
            bytes, single,
            "later frames do not change the first-frame thumbnail"
        );
    }

    #[test]
    fn a_flat_picture_that_is_not_a_gif_is_drawn_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("black.png");
        rgb_filled(64, 64, [0, 0, 0]).save(&source).unwrap();
        let target = dir.path().join("thumbs/black.jpg");
        assert_eq!(
            render_image_thumb(&source, &target).unwrap(),
            FrameChoice::First
        );
        assert!(target.exists());
    }

    #[test]
    fn a_gif_signature_is_recognized_by_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let gif = dir.path().join("renamed.png");
        write_gif(&gif, &[rgb_filled(8, 8, [1, 2, 3])]);
        assert!(is_gif(&gif).unwrap());
        let other = dir.path().join("other.gif");
        rgb_filled(8, 8, [1, 2, 3])
            .save_with_format(&other, image::ImageFormat::Png)
            .unwrap();
        assert!(!is_gif(&other).unwrap());
    }

    #[test]
    fn mislabelled_gif_searches_later_frames_using_magic_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let mislabelled = dir.path().join("actually_a_gif.jpg");
        write_gif(
            &mislabelled,
            &[rgb_filled(64, 64, [0, 0, 0]), red_and_white(64)],
        );
        let target = dir.path().join("thumbs/out.jpg");
        assert_eq!(
            render_image_thumb(&mislabelled, &target).unwrap(),
            FrameChoice::Later
        );
        let thumb = image::open(&target).unwrap().to_rgb8();
        assert!(is_reddish(centre(&thumb)));
    }

    #[test]
    fn simd_thumbnail_of_preserves_dimensions_tall_crop_and_stored_rgba_rgb() {
        // Exact target size skips resampling and preserves pixels.
        let exact = image::DynamicImage::ImageRgb8(rgb_filled(390, 200, [12, 34, 56]));
        let exact_thumb = thumbnail_of(&exact);
        assert_eq!(exact_thumb.dimensions(), (390, 200));
        assert_eq!(exact_thumb.get_pixel(10, 10).0, [12, 34, 56]);

        // Small image scales to fit 390 box (matching image::DynamicImage::thumbnail).
        let small = image::DynamicImage::ImageRgb8(rgb_filled(200, 100, [80, 90, 100]));
        assert_eq!(thumbnail_of(&small).dimensions(), (390, 195));

        // RGBA8 ignores alpha so stored RGB stays intact (required by GIF/transparent rules).
        let rgba = image::RgbaImage::from_pixel(800, 400, image::Rgba([200, 40, 20, 0]));
        let rgba_thumb = thumbnail_of(&image::DynamicImage::ImageRgba8(rgba));
        assert_eq!(rgba_thumb.dimensions(), (390, 195));
        assert_eq!(rgba_thumb.get_pixel(195, 97).0, [200, 40, 20]);

        // Grayscale (Luma8) resizes and expands cleanly to RGB8.
        let gray = image::GrayImage::from_pixel(1000, 500, image::Luma([140]));
        let gray_thumb = thumbnail_of(&image::DynamicImage::ImageLuma8(gray));
        assert_eq!(gray_thumb.dimensions(), (390, 195));
        assert_eq!(gray_thumb.get_pixel(195, 97).0, [140, 140, 140]);

        // Tall portrait uses top-biased square crop (offset 96 px from top, size = width).
        let mut tall = image::RgbImage::from_pixel(500, 1200, image::Rgb([10, 10, 10]));
        for y in 96..596 {
            for x in 0..500 {
                tall.put_pixel(x, y, image::Rgb([220, 30, 30]));
            }
        }
        let tall_thumb = thumbnail_of(&image::DynamicImage::ImageRgb8(tall));
        assert_eq!(tall_thumb.dimensions(), (390, 390));
        assert!(tall_thumb.get_pixel(195, 195).0[0] > 200);
    }

    fn gif_with_frames(frames: &[image::RgbImage]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("clip.gif");
        write_gif(&source, frames);
        (dir, source)
    }

    fn budget(frames: usize, pixels: u64, time: std::time::Duration) -> GifSearchBudget {
        GifSearchBudget {
            frames,
            pixels,
            time,
        }
    }

    #[test]
    fn the_default_gif_search_budget_is_the_documented_one() {
        let default = GifSearchBudget::DEFAULT;
        assert_eq!(default.frames, GIF_FLAT_SEARCH_FRAMES);
        assert_eq!(default.pixels, GIF_FLAT_SEARCH_PIXELS);
        assert_eq!(default.time, GIF_FLAT_SEARCH_TIME);
    }

    #[test]
    fn the_gif_search_stops_after_its_pixel_budget() {
        // Four black frames, then a frame that is not flat (index 4).
        let black = rgb_filled(64, 64, [0, 0, 0]);
        let frames = [
            black.clone(),
            black.clone(),
            black.clone(),
            black,
            red_and_white(64),
        ];
        let (_dir, source) = gif_with_frames(&frames);
        let frame_pixels = 64 * 64;
        let long = std::time::Duration::from_secs(60);
        // Room for five frames reaches the last one.
        let found = first_non_flat_gif_frame_within(&source, budget(300, 5 * frame_pixels, long));
        assert!(found.is_some_and(|thumb| is_reddish(centre(&thumb))));
        // Room for four does not: the search ends before it decodes frame 5.
        assert!(
            first_non_flat_gif_frame_within(&source, budget(300, 5 * frame_pixels - 1, long))
                .is_none()
        );
        assert!(
            first_non_flat_gif_frame_within(&source, budget(300, 0, long)).is_none(),
            "frame 1 counts against the pixel budget"
        );
    }

    #[test]
    fn the_gif_search_stops_when_its_time_is_up() {
        let (_dir, source) = gif_with_frames(&[rgb_filled(32, 32, [0, 0, 0]), red_and_white(32)]);
        let found = first_non_flat_gif_frame_within(
            &source,
            budget(300, u64::MAX, std::time::Duration::ZERO),
        );
        assert!(found.is_none());
        let found = first_non_flat_gif_frame_within(&source, GifSearchBudget::DEFAULT);
        assert!(found.is_some());
    }

    #[test]
    fn the_gif_search_stops_after_its_frame_count() {
        let (_dir, source) = gif_with_frames(&[
            rgb_filled(32, 32, [0, 0, 0]),
            rgb_filled(32, 32, [0, 0, 0]),
            red_and_white(32),
        ]);
        let long = std::time::Duration::from_secs(60);
        assert!(first_non_flat_gif_frame_within(&source, budget(2, u64::MAX, long)).is_none());
        assert!(first_non_flat_gif_frame_within(&source, budget(3, u64::MAX, long)).is_some());
    }

    fn rgba_of(image: &image::RgbImage) -> image::RgbaImage {
        image::DynamicImage::ImageRgb8(image.clone()).to_rgba8()
    }

    #[test]
    fn the_sample_check_agrees_with_the_detector_on_representative_frames() {
        let mut dark_scene = rgb_filled(1000, 1000, [3, 3, 3]);
        for y in 200..800 {
            for x in 200..700 {
                dark_scene.put_pixel(x, y, image::Rgb([250, 240, 230]));
            }
        }
        let content = horizontal_gradient(1000, 1000);
        let mut letterbox = rgb_filled(1000, 1000, [0, 0, 0]);
        for y in 180..830 {
            for x in 0..1000 {
                letterbox.put_pixel(x, y, *content.get_pixel(x, y));
            }
        }
        // Larger than the sample, so the step is above 1; and an odd size.
        let frames = [
            ("black", rgb_filled(1000, 1000, [0, 0, 0])),
            ("white", rgb_filled(1000, 1000, [255, 255, 255])),
            ("one colour", rgb_filled(999, 777, [20, 140, 200])),
            ("gradient", content),
            ("letterbox", letterbox),
            ("dark scene", dark_scene),
            ("small black", rgb_filled(40, 30, [0, 0, 0])),
            ("79 %", two_grey_levels(79)),
            ("80 %", two_grey_levels(80)),
            ("81 %", two_grey_levels(81)),
        ];
        for (name, frame) in &frames {
            assert_eq!(
                sample_is_flat(&rgba_of(frame)),
                is_flat_frame(frame),
                "{name}"
            );
        }
    }

    /// A tall frame (ratio 2): the shown crop is the top square from row 96.
    fn tall_frame(
        width: u32,
        crop_color: impl Fn(u32, u32) -> [u8; 3],
        outside: [u8; 3],
    ) -> image::RgbaImage {
        let height = width * 2;
        let (_, top, size) = top_biased_square_crop_rect(width, height).unwrap();
        image::RgbaImage::from_fn(width, height, |x, y| {
            let [r, g, b] = if (top..top + size).contains(&y) {
                crop_color(x, y - top)
            } else {
                outside
            };
            image::Rgba([r, g, b, 255])
        })
    }

    #[test]
    fn the_sample_covers_the_crop_a_tall_frame_shows() {
        let width = 300;
        // The crop is a gradient, the rest of the canvas black (60 % of it):
        // the canvas is flat, the thumbnail is not, so the frame is kept.
        let varied = tall_frame(
            width,
            |x, _| {
                let level = (x * 255 / (width - 1)) as u8;
                [level, level, level]
            },
            [0, 0, 0],
        );
        assert!(!sample_is_flat(&varied));
        let thumb = thumbnail_of(&image::DynamicImage::ImageRgba8(varied));
        assert!(!is_flat_frame(&thumb));
        // The crop is one colour, the rest of the canvas a gradient: the
        // thumbnail is flat, and the sample agrees.
        let outside_noise = tall_frame(width, |_, _| [9, 9, 9], [200, 10, 10]);
        let flat = tall_frame(width, |_, _| [9, 9, 9], [0, 0, 0]);
        for frame in [flat, outside_noise] {
            let thumb = thumbnail_of(&image::DynamicImage::ImageRgba8(frame.clone()));
            assert!(is_flat_frame(&thumb));
            assert!(sample_is_flat(&frame));
        }
        // Large enough to stride (step above 1) on the crop.
        let big = tall_frame(
            1200,
            |x, _| if x < 600 { [0, 0, 0] } else { [255, 255, 255] },
            [0, 0, 0],
        );
        assert!(!sample_is_flat(&big));
        let big_flat = tall_frame(1200, |_, _| [250, 250, 250], [0, 0, 0]);
        assert!(sample_is_flat(&big_flat));
    }

    #[test]
    fn the_sample_does_not_line_up_with_stripes() {
        // Columns (then rows) alternate black and white: a sample at a fixed
        // even step would read one colour and call this flat.
        let stripes = image::RgbImage::from_fn(1024, 1024, |x, _| {
            if x % 2 == 0 {
                image::Rgb([0, 0, 0])
            } else {
                image::Rgb([255, 255, 255])
            }
        });
        assert!(!is_flat_frame(&stripes));
        assert!(!sample_is_flat(&rgba_of(&stripes)));
        let rows = image::RgbImage::from_fn(1024, 1024, |_, y| {
            if y % 2 == 0 {
                image::Rgb([0, 0, 0])
            } else {
                image::Rgb([255, 255, 255])
            }
        });
        assert!(!sample_is_flat(&rgba_of(&rows)));
    }

    /// The search for a frame that is not flat in a video (ADR 0089).
    mod video_search {
        use super::{fake_tool, horizontal_gradient, rgb_filled};
        use crate::thumbs::{
            is_flat_frame, probe_thumb_path, render_video_thumb, render_video_thumb_within,
            temporary_thumb_path, video_search_plan, FrameChoice, Publication, VideoSearchBudget,
            LOCAL_VIDEO_INPUT_ARGS, VIDEO_FLAT_SEARCH_BUDGET, VIDEO_FLAT_SEARCH_RUNS,
            VIDEO_JOB_DEADLINE, VIDEO_SEARCH_MIN_RUN, VIDEO_THUMB_TIMEOUT,
        };
        use std::path::{Path, PathBuf};
        use std::time::Duration;

        fn close(actual: &[f64], expected: &[f64]) {
            assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
            for (a, e) in actual.iter().zip(expected) {
                assert!((a - e).abs() < 1e-9, "{actual:?} vs {expected:?}");
            }
        }

        #[test]
        fn a_known_duration_gives_seven_seeks_between_the_first_seek_and_the_end() {
            // First seek 10 s of an 18 s clip: eight steps of one second.
            let plan = video_search_plan(10.0, Some(18_000));
            close(&plan.seeks, &[11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0]);
            assert!(!plan.ends_at_first_miss);
            // From 0 s of an 80 s clip: the last seek is at 7/8 of it.
            let plan = video_search_plan(0.0, Some(80_000));
            close(&plan.seeks, &[10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0]);
        }

        #[test]
        fn an_unknown_duration_uses_the_fixed_list_after_the_first_seek() {
            for unknown in [None, Some(0), Some(-5)] {
                let plan = video_search_plan(1.0, unknown);
                close(&plan.seeks, &[2.0, 5.0, 15.0, 30.0, 60.0, 120.0]);
                assert!(plan.ends_at_first_miss);
            }
            close(
                &video_search_plan(10.0, None).seeks,
                &[15.0, 30.0, 60.0, 120.0],
            );
            // A seek equal to the first one is skipped as well.
            close(
                &video_search_plan(5.0, None).seeks,
                &[15.0, 30.0, 60.0, 120.0],
            );
            assert!(video_search_plan(120.0, None).seeks.is_empty());
        }

        #[test]
        fn seeks_of_a_very_short_clip_are_increasing_and_inside_it() {
            let plan = video_search_plan(0.096, Some(120));
            assert!(plan.seeks.len() <= VIDEO_FLAT_SEARCH_RUNS);
            let mut previous = 0.096;
            for seek in plan.seeks {
                assert!(seek > previous && seek <= 0.120 + 1e-9, "{seek}");
                previous = seek;
            }
        }

        struct Fake {
            _dir: tempfile::TempDir,
            ffmpeg: PathBuf,
            log: PathBuf,
            source: PathBuf,
            target: PathBuf,
            flat: Vec<u8>,
            busy: Vec<u8>,
        }

        impl Fake {
            /// An ffmpeg that logs "seek arguments" per run and then runs
            /// `behaviour`, a shell fragment that sees $out (the last
            /// argument), $seek, $FLAT and $BUSY (JPEG files).
            fn new(behaviour: &str) -> Self {
                let dir = tempfile::tempdir().unwrap();
                let flat = dir.path().join("flat.jpg");
                let busy = dir.path().join("busy.jpg");
                rgb_filled(390, 219, [0, 0, 0])
                    .save_with_format(&flat, image::ImageFormat::Jpeg)
                    .unwrap();
                horizontal_gradient(390, 219)
                    .save_with_format(&busy, image::ImageFormat::Jpeg)
                    .unwrap();
                let log = dir.path().join("runs.log");
                let body = format!(
                    "FLAT='{}'\nBUSY='{}'\nfor a; do out=\"$a\"; done\nprev=''; seek=''\nfor a; do [ \"$prev\" = \"-ss\" ] && seek=\"$a\"; prev=\"$a\"; done\necho \"$seek $*\" >> '{}'\n{behaviour}",
                    flat.display(),
                    busy.display(),
                    log.display()
                );
                let ffmpeg = fake_tool(&dir.path().join("bin"), "ffmpeg", &body);
                let source = dir.path().join("clip.mp4");
                std::fs::write(&source, b"fake").unwrap();
                let target = dir.path().join("thumbs/clip.jpg");
                Self {
                    flat: std::fs::read(&flat).unwrap(),
                    busy: std::fs::read(&busy).unwrap(),
                    _dir: dir,
                    ffmpeg,
                    log,
                    source,
                    target,
                }
            }

            fn render(&self, duration_ms: Option<i64>) -> anyhow::Result<FrameChoice> {
                render_video_thumb(&self.ffmpeg, &self.source, &self.target, duration_ms)
            }

            fn runs(&self) -> Vec<String> {
                std::fs::read_to_string(&self.log)
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_owned)
                    .collect()
            }

            fn assert_only_the_target_is_left(&self) {
                let names: Vec<_> = std::fs::read_dir(self.target.parent().unwrap())
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect();
                assert!(
                    names.len() <= 1 && names.iter().all(|name| name == "clip.jpg"),
                    "{names:?}"
                );
                assert!(!temporary_thumb_path(&self.target).exists());
                assert!(!probe_thumb_path(&self.target).exists());
            }
        }

        #[test]
        fn a_frame_that_is_not_flat_is_published_after_one_run_unchanged() {
            let fake = Fake::new("cp \"$BUSY\" \"$out\"");
            assert_eq!(fake.render(Some(18_000)).unwrap(), FrameChoice::First);
            assert_eq!(fake.runs().len(), 1);
            assert_eq!(std::fs::read(&fake.target).unwrap(), fake.busy);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn a_flat_clip_is_searched_with_seven_extra_runs_and_keeps_its_first_frame() {
            let fake = Fake::new("cp \"$FLAT\" \"$out\"");
            assert_eq!(
                fake.render(Some(18_000)).unwrap(),
                FrameChoice::FlatFallback
            );
            let runs = fake.runs();
            assert_eq!(runs.len(), 1 + VIDEO_FLAT_SEARCH_RUNS, "{runs:?}");
            let seeks: Vec<_> = runs
                .iter()
                .map(|run| run.split(' ').next().unwrap())
                .collect();
            assert_eq!(
                seeks,
                ["10.000", "11.000", "12.000", "13.000", "14.000", "15.000", "16.000", "17.000"]
            );
            assert_eq!(std::fs::read(&fake.target).unwrap(), fake.flat);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn every_run_keeps_the_local_input_arguments() {
            let fake = Fake::new("cp \"$FLAT\" \"$out\"");
            fake.render(Some(18_000)).unwrap();
            let expected = LOCAL_VIDEO_INPUT_ARGS.join(" ");
            let runs = fake.runs();
            assert_eq!(runs.len(), 8);
            for run in runs {
                assert!(run.contains(&expected), "{run}");
            }
        }

        #[test]
        fn the_first_candidate_that_is_not_flat_is_published() {
            let fake = Fake::new(
                "case \"$seek\" in 12.000) cp \"$BUSY\" \"$out\";; *) cp \"$FLAT\" \"$out\";; esac",
            );
            assert_eq!(fake.render(Some(18_000)).unwrap(), FrameChoice::Later);
            // The first attempt and the candidates at 11 s and 12 s.
            assert_eq!(fake.runs().len(), 3);
            assert_eq!(std::fs::read(&fake.target).unwrap(), fake.busy);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn the_search_stops_after_its_run_budget() {
            let fake = Fake::new("cp \"$FLAT\" \"$out\"");
            let budget = VideoSearchBudget {
                runs: 3,
                ..VideoSearchBudget::DEFAULT
            };
            let choice = render_video_thumb_within(
                &fake.ffmpeg,
                &fake.source,
                &fake.target,
                Some(18_000),
                budget,
                Publication::KeepExisting,
            )
            .unwrap();
            assert_eq!(choice, FrameChoice::FlatFallback);
            assert_eq!(fake.runs().len(), 4);
            fake.assert_only_the_target_is_left();
        }

        /// Small bounds for a test that waits for them; a run may start with
        /// any time left.
        fn short(time: Duration, deadline: Duration) -> VideoSearchBudget {
            VideoSearchBudget {
                runs: VIDEO_FLAT_SEARCH_RUNS,
                time,
                deadline,
                min_run: Duration::ZERO,
            }
        }

        fn render_within(fake: &Fake, budget: VideoSearchBudget) -> FrameChoice {
            render_video_thumb_within(
                &fake.ffmpeg,
                &fake.source,
                &fake.target,
                Some(18_000),
                budget,
                Publication::KeepExisting,
            )
            .unwrap()
        }

        #[test]
        fn a_spent_search_budget_allows_no_candidate() {
            let fake = Fake::new("cp \"$FLAT\" \"$out\"");
            let budget = short(Duration::ZERO, VIDEO_JOB_DEADLINE);
            assert_eq!(render_within(&fake, budget), FrameChoice::FlatFallback);
            assert_eq!(fake.runs().len(), 1);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn a_search_run_gets_at_most_the_time_left_of_the_search() {
            // Every run takes 0.3 s. The search has 0.5 s: the first candidate
            // finishes, the second is stopped after the 0.2 s that are left and
            // that ends the search (7 runs of 0.3 s would be 2.4 s).
            let fake = Fake::new("sleep 0.3\ncp \"$FLAT\" \"$out\"");
            let budget = short(Duration::from_millis(500), VIDEO_JOB_DEADLINE);
            let started = std::time::Instant::now();
            assert_eq!(render_within(&fake, budget), FrameChoice::FlatFallback);
            assert!(started.elapsed() < Duration::from_millis(1_800));
            assert_eq!(fake.runs().len(), 3);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn a_search_run_gets_at_most_the_time_left_of_the_job() {
            // The job has 0.5 s and the first attempt takes 0.3 s of it: the
            // search has the 0.2 s that are left, for one run at most, and the
            // run is stopped (the search budget alone would allow 60 s).
            let fake = Fake::new("sleep 0.3\ncp \"$FLAT\" \"$out\"");
            let budget = short(VIDEO_FLAT_SEARCH_BUDGET, Duration::from_millis(500));
            let started = std::time::Instant::now();
            assert_eq!(render_within(&fake, budget), FrameChoice::FlatFallback);
            assert!(started.elapsed() < Duration::from_millis(1_800));
            assert!(fake.runs().len() <= 2, "{:?}", fake.runs());
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn no_search_run_starts_with_less_than_the_minimum_left() {
            let fake = Fake::new("sleep 0.3\ncp \"$FLAT\" \"$out\"");
            // After the first attempt (0.3 s) at most 0.1 s of the job is left.
            let budget = VideoSearchBudget {
                min_run: Duration::from_millis(200),
                ..short(VIDEO_FLAT_SEARCH_BUDGET, Duration::from_millis(400))
            };
            assert_eq!(render_within(&fake, budget), FrameChoice::FlatFallback);
            assert_eq!(fake.runs().len(), 1);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn a_search_run_that_times_out_ends_the_search_and_the_fallback_is_published() {
            // The candidate at 11 s hangs. It is stopped at the search budget, and
            // the candidates after it are not tried although the clip's duration
            // is known.
            let fake =
                Fake::new("case \"$seek\" in 11.000) sleep 5;; *) cp \"$FLAT\" \"$out\";; esac");
            let budget = short(Duration::from_millis(300), VIDEO_JOB_DEADLINE);
            let started = std::time::Instant::now();
            assert_eq!(render_within(&fake, budget), FrameChoice::FlatFallback);
            assert!(started.elapsed() < Duration::from_secs(3));
            let runs = fake.runs();
            assert_eq!(runs.len(), 2, "{runs:?}");
            assert!(runs[1].starts_with("11.000 "));
            assert_eq!(std::fs::read(&fake.target).unwrap(), fake.flat);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn a_search_run_that_cannot_be_launched_ends_the_search() {
            // The first run works; the tool is then replaced by a file that is
            // not executable, so every candidate fails to start.
            let fake = Fake::new("cp \"$FLAT\" \"$out\"\nchmod -x \"$0\"");
            // `chmod -x` makes the next spawn fail with a permission error, which
            // is not a non-zero exit and ends the search.
            assert_eq!(
                fake.render(Some(18_000)).unwrap(),
                FrameChoice::FlatFallback
            );
            assert_eq!(fake.runs().len(), 1);
            assert_eq!(std::fs::read(&fake.target).unwrap(), fake.flat);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn the_job_deadline_leaves_room_for_the_first_step_and_the_stall_timeout() {
            // Three attempts of the first step at their own timeout, and a search
            // run is not started with less than the minimum left.
            assert!(3 * VIDEO_THUMB_TIMEOUT + VIDEO_SEARCH_MIN_RUN < VIDEO_JOB_DEADLINE);
            assert!(VIDEO_FLAT_SEARCH_BUDGET < VIDEO_JOB_DEADLINE);
        }

        #[test]
        fn an_unknown_duration_stops_at_the_first_seek_without_a_frame() {
            // Frames exist up to 5 s; 15 s is past the end and yields nothing.
            let fake = Fake::new(
                "case \"$seek\" in 1.000|2.000|5.000) cp \"$FLAT\" \"$out\";; *) exit 0;; esac",
            );
            assert_eq!(fake.render(None).unwrap(), FrameChoice::FlatFallback);
            let seeks: Vec<_> = fake
                .runs()
                .iter()
                .map(|run| run.split(' ').next().unwrap().to_owned())
                .collect();
            assert_eq!(seeks, ["1.000", "2.000", "5.000", "15.000"]);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn a_known_duration_skips_a_candidate_without_a_frame_and_goes_on() {
            let fake = Fake::new("case \"$seek\" in 11.000) exit 1;; 12.000) exit 0;; 13.000) cp \"$BUSY\" \"$out\";; *) cp \"$FLAT\" \"$out\";; esac");
            assert_eq!(fake.render(Some(18_000)).unwrap(), FrameChoice::Later);
            assert_eq!(fake.runs().len(), 4);
            assert_eq!(std::fs::read(&fake.target).unwrap(), fake.busy);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn the_first_step_still_tries_the_exact_frame_and_then_the_start() {
            let fake = Fake::new("exit 1");
            assert!(fake.render(Some(18_000)).is_err());
            let modes: Vec<_> = fake.runs();
            assert_eq!(modes.len(), 3);
            assert!(modes[0].contains("-skip_frame nokey"));
            assert!(!modes[1].contains("-skip_frame"));
            assert!(modes[2].starts_with("0.000 "));
            assert!(!fake.target.exists());
            fake.assert_only_the_target_is_left();
            // A clip with no usable first seek has no third attempt.
            std::fs::remove_file(&fake.log).unwrap();
            assert!(fake.render(Some(0)).is_err());
            assert_eq!(fake.runs().len(), 2);
        }

        #[test]
        fn a_replacing_render_renames_over_an_existing_target() {
            let fake = Fake::new("cp \"$BUSY\" \"$out\"");
            std::fs::create_dir_all(fake.target.parent().unwrap()).unwrap();
            std::fs::write(&fake.target, b"existing").unwrap();
            let choice = super::super::render_video_thumb_as(
                &fake.ffmpeg,
                &fake.source,
                &fake.target,
                Some(18_000),
                Publication::Replace,
            )
            .unwrap();
            assert_eq!(choice, FrameChoice::First);
            assert_eq!(std::fs::read(&fake.target).unwrap(), fake.busy);
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn a_failed_replacing_render_keeps_the_existing_target() {
            let fake = Fake::new("exit 1");
            std::fs::create_dir_all(fake.target.parent().unwrap()).unwrap();
            std::fs::write(&fake.target, b"existing").unwrap();
            let result = super::super::render_video_thumb_as(
                &fake.ffmpeg,
                &fake.source,
                &fake.target,
                Some(18_000),
                Publication::Replace,
            );
            assert!(result.is_err());
            assert_eq!(std::fs::read(&fake.target).unwrap(), b"existing");
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn an_existing_target_is_kept() {
            let fake = Fake::new("cp \"$FLAT\" \"$out\"");
            std::fs::create_dir_all(fake.target.parent().unwrap()).unwrap();
            std::fs::write(&fake.target, b"existing").unwrap();
            fake.render(Some(18_000)).unwrap();
            assert_eq!(std::fs::read(&fake.target).unwrap(), b"existing");
            fake.assert_only_the_target_is_left();
        }

        #[test]
        fn an_ffmpeg_that_cannot_be_launched_renders_nothing() {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join("thumbs/clip.jpg");
            let result = render_video_thumb(
                Path::new("/nonexistent/ffmpeg"),
                &dir.path().join("clip.mp4"),
                &target,
                Some(18_000),
            );
            assert!(result.is_err());
            assert!(!target.exists());
        }

        fn system_ffmpeg() -> Option<&'static Path> {
            let ffmpeg = Path::new("/usr/bin/ffmpeg");
            ffmpeg.is_file().then_some(ffmpeg)
        }

        /// A short-GOP mpeg4 clip of the lavfi sources joined one after the other.
        fn make_clip(ffmpeg: &Path, path: &Path, sources: &[&str]) {
            let mut command = std::process::Command::new(ffmpeg);
            command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
            for source in sources {
                command.args(["-f", "lavfi", "-i", source]);
            }
            if sources.len() > 1 {
                command.args([
                    "-filter_complex",
                    &format!("concat=n={}:v=1:a=0", sources.len()),
                ]);
            }
            let status = command
                .args(["-g", "10", "-c:v", "mpeg4", "-pix_fmt", "yuv420p", "-y"])
                .arg(path)
                .status()
                .expect("generate video fixture");
            assert!(status.success());
        }

        const BLACK_12S: &str = "color=c=black:s=160x120:r=10:d=12";
        const WHITE_12S: &str = "color=c=white:s=160x120:r=10:d=12";
        const PICTURE_6S: &str = "testsrc2=s=160x120:r=10:d=6";

        fn rendered_thumb(
            sources: &[&str],
            duration_ms: Option<i64>,
        ) -> Option<(FrameChoice, image::RgbImage)> {
            let ffmpeg = system_ffmpeg()?;
            let dir = tempfile::tempdir().unwrap();
            let video = dir.path().join("clip.mp4");
            make_clip(ffmpeg, &video, sources);
            let target = dir.path().join("thumbs/clip.jpg");
            let choice = render_video_thumb(ffmpeg, &video, &target, duration_ms).unwrap();
            assert_eq!(image::image_dimensions(&target).unwrap().0, 390);
            let thumb = image::open(&target).unwrap().to_rgb8();
            let left: Vec<_> = std::fs::read_dir(target.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            assert_eq!(left.len(), 1, "{left:?}");
            Some((choice, thumb))
        }

        fn brightest(image: &image::RgbImage) -> u8 {
            image.pixels().map(|pixel| pixel.0[1]).max().unwrap_or(0)
        }

        #[test]
        fn a_black_intro_is_skipped_for_the_first_picture() {
            let Some((choice, thumb)) = rendered_thumb(&[BLACK_12S, PICTURE_6S], Some(18_000))
            else {
                return;
            };
            assert_eq!(choice, FrameChoice::Later);
            assert!(!is_flat_frame(&thumb));
            assert!(brightest(&thumb) > 100);
        }

        #[test]
        fn a_white_intro_is_skipped_for_the_first_picture() {
            let Some((choice, thumb)) = rendered_thumb(&[WHITE_12S, PICTURE_6S], Some(18_000))
            else {
                return;
            };
            assert_eq!(choice, FrameChoice::Later);
            assert!(!is_flat_frame(&thumb));
        }

        #[test]
        fn a_black_intro_is_skipped_when_the_duration_is_unknown() {
            // The first seek is 1 s; the picture starts at 12 s, so the search
            // walks 2, 5 and 15 s.
            let Some((choice, thumb)) = rendered_thumb(&[BLACK_12S, PICTURE_6S], None) else {
                return;
            };
            assert_eq!(choice, FrameChoice::Later);
            assert!(!is_flat_frame(&thumb));
        }

        #[test]
        fn an_all_black_clip_keeps_its_first_frame() {
            let Some((choice, thumb)) =
                rendered_thumb(&["color=c=black:s=160x120:r=10:d=18"], Some(18_000))
            else {
                return;
            };
            assert_eq!(choice, FrameChoice::FlatFallback);
            assert!(is_flat_frame(&thumb));
        }

        #[test]
        fn a_clip_that_starts_with_a_picture_is_drawn_from_it() {
            let Some((choice, thumb)) =
                rendered_thumb(&["testsrc2=s=160x120:r=10:d=18"], Some(18_000))
            else {
                return;
            };
            assert_eq!(choice, FrameChoice::First);
            assert!(!is_flat_frame(&thumb));
        }
    }

    #[test]
    fn write_jpeg_thumb_propagates_bufwriter_flush_errors() {
        struct FailingWriter;
        impl std::io::Write for FailingWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::new(
                    std::io::ErrorKind::StorageFull,
                    "simulated ENOSPC on flush",
                ))
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        // A small RGB image encodes well under the 32 KiB BufWriter capacity, so
        // JpegEncoder::encode_image only fills the buffer and never reaches the
        // inner writer unless write_jpeg_thumb_to explicitly flushes it.
        let thumb = image::RgbImage::from_pixel(4, 4, image::Rgb([120, 80, 40]));
        let err = super::write_jpeg_thumb_to(FailingWriter, &thumb)
            .expect_err("flush error must be surfaced instead of dropped");
        assert!(
            err.to_string().contains("simulated ENOSPC"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn simd_resize_resets_large_internal_buffers_for_wide_images_and_retains_small_ones() {
        use fast_image_resize::{
            images::{Image, ImageRef},
            FilterType as ResizeFilter, PixelType, ResizeAlg, ResizeOptions, Resizer,
        };

        super::THUMB_RESIZER.with(|cell| cell.borrow_mut().reset_internal_buffers());

        // Small image: scratch buffers stay below MAX_RETAINED_RESIZER_BYTES and are retained.
        let small = vec![128u8; 800 * 600 * 3];
        let resized = super::simd_resize_bytes(&small, 800, 600, 390, 293, PixelType::U8x3, None);
        assert!(resized.is_some());
        let retained_small =
            super::THUMB_RESIZER.with(|cell| cell.borrow().size_of_internal_buffers());
        assert!(
            retained_small > 0 && retained_small <= super::MAX_RETAINED_RESIZER_BYTES,
            "small image buffers should be retained, got {retained_small} bytes"
        );

        // Wide image with src_h <= 4096: vertical-first convolution buffer grows with
        // src_w * dst_h * bpp, exceeding MAX_RETAINED_RESIZER_BYTES despite src_h <= 4096.
        let wide_w = 3000u32;
        let wide_h = 800u32;
        let wide = vec![64u8; wide_w as usize * wide_h as usize * 3];

        // Prove the unguarded resizer really exceeds MAX_RETAINED_RESIZER_BYTES on this input.
        let mut probe = Resizer::new();
        let probe_src = ImageRef::new(wide_w, wide_h, &wide, PixelType::U8x3).unwrap();
        let mut probe_dst = Image::new(390, 390, PixelType::U8x3);
        let probe_opts = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(ResizeFilter::Box))
            .use_alpha(false);
        probe
            .resize(&probe_src, &mut probe_dst, Some(&probe_opts))
            .unwrap();
        assert!(
            probe.size_of_internal_buffers() > super::MAX_RETAINED_RESIZER_BYTES,
            "test input must allocate > {} bytes of internal buffers (got {})",
            super::MAX_RETAINED_RESIZER_BYTES,
            probe.size_of_internal_buffers()
        );

        let resized_wide =
            super::simd_resize_bytes(&wide, wide_w, wide_h, 390, 390, PixelType::U8x3, None);
        assert!(resized_wide.is_some());
        let retained_after_wide =
            super::THUMB_RESIZER.with(|cell| cell.borrow().size_of_internal_buffers());
        assert_eq!(
            retained_after_wide, 0,
            "wide image with src_h <= 4096 must reset oversized THUMB_RESIZER buffers"
        );
    }
}
