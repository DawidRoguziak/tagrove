//! The decoder of an animated picture (GIF, animated WebP, APNG; epic E20, ADR 0058):
//! its frames one at a time, each composed on the whole canvas by `image`'s
//! animation decoders (disposal, transparency, interlacing, a frame partly off the
//! canvas), reduced at once to the size it is drawn at and given a border of its own
//! edge pixels.
//!
//! - GIF: `image::codecs::gif::GifDecoder`;
//! - WebP: `image::codecs::webp::WebPDecoder` of a file with an `ANIM` chunk;
//! - APNG: `image::codecs::png::PngDecoder::apng` of a PNG with an `acTL` chunk.
//!
//! The decoders are lazy: [`FrameSource::decode_next`] decodes one frame and nothing more,
//! so a frame is one short task on the background executor and the source travels
//! to that task and back (`crate::animations`); no thread is held between frames. The
//! file is read as the decoder goes, through a buffered reader, never whole. The
//! canvas of a decoder is held at its full size (the frames are deltas of it), so a
//! canvas over the lightbox's budget for one picture (`DecodeBudget::LIGHTBOX`) is
//! not animated: the stage keeps the first frame its originals show.
//!
//! The rules (the size a frame is reduced to, the delays and the loop count) are the
//! client's (`media_tagger_client::animation`, `media_tagger_client::lightbox::reduce`).

use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use image::{
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    AnimationDecoder, Frames, ImageDecoder,
};
use media_tagger_client::{
    animation::{
        apng_plays, composes_compact, decoder_bytes, frame_delay_ms, gif_plays, is_animated,
        webp_plays, Blend, CanvasKind, CompactCanvas, FrameRect, Plays,
    },
    lightbox::{
        edge_border, sniff_format, with_edge_border, AreaReducer, DecodeBudget, PictureFormat,
        RowOrder, Samples, HEAD_BYTES,
    },
};

use super::reduce::Bitmap;

/// The lazy frames of one decoder.
///
/// `image` hands an animation decoder's frames out as `Frames`, a boxed iterator
/// that is not declared `Send` because it erases the decoder's type. The decoders
/// boxed here are all `Send` with the readers given to them (asserted below), and
/// the iterator owns its decoder and nothing else: the source may move to the thread
/// that decodes its next frame. It is never used from two threads at once: a source
/// is owned by one task at a time.
struct SendFrames(Frames<'static>);

// SAFETY: see `SendFrames`: every iterator boxed in it is made by `into_frames` of a
// `Send` decoder over a `Send` reader (`assert_send` below), owns only that decoder
// and plain buffers, and is used by one thread at a time.
unsafe impl Send for SendFrames {}

/// The decoders behind [`SendFrames`] are `Send` with the readers this module gives
/// them; a change of `image` that breaks it stops the build here.
#[allow(dead_code)]
fn assert_send() {
    fn send<T: Send>() {}
    send::<GifDecoder<BufReader<File>>>();
    send::<WebPDecoder<BufReader<File>>>();
    send::<image::codecs::png::ApngDecoder<BufReader<File>>>();
    send::<GifDecoder<std::io::Cursor<Vec<u8>>>>();
    send::<WebPDecoder<std::io::Cursor<Vec<u8>>>>();
    send::<image::codecs::png::ApngDecoder<std::io::Cursor<Vec<u8>>>>();
}

/// What a file says about its animation before a frame is decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    pub format: PictureFormat,
    /// The canvas every frame is composed on.
    pub canvas: (u32, u32),
    pub plays: Plays,
}

/// One frame, as the window draws it.
pub struct AnimationFrame {
    /// The reduced frame with its border: blue, green, red, alpha.
    pub bitmap: Bitmap,
    /// The pixels of the frame itself, without the border.
    pub pixels: (u32, u32),
    /// How many pixels of repeated edge lie around it.
    pub border: u32,
    /// How long it stays, by the file (already through `frame_delay`).
    pub delay: Duration,
}

impl AnimationFrame {
    /// The bytes the frame holds, in memory and as a texture alike.
    pub fn bytes(&self) -> usize {
        self.bitmap.bgra.len()
    }
}

/// What a decode step gave.
pub enum Step {
    Frame(AnimationFrame),
    /// The play is over: the frames delivered are all of it.
    End,
    /// The file could not be decoded any further.
    Failed,
}

/// How the frames of an animation cover the area they are drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The whole canvas within the area (the lightbox's stage).
    Contain,
    /// The area filled, the canvas cut (a tile).
    Cover,
}

/// The size the frames of a `canvas` are reduced to so that they are drawn into
/// `area` device pixels as `fit` says without being enlarged by more than a pixel's
/// rounding: never larger than the canvas itself.
pub fn frame_size(canvas: (u32, u32), area: (u32, u32), fit: Fit) -> Option<(u32, u32)> {
    if canvas.0 == 0 || canvas.1 == 0 || area.0 == 0 || area.1 == 0 {
        return None;
    }
    let (width, height) = (f64::from(canvas.0), f64::from(canvas.1));
    let scales = (f64::from(area.0) / width, f64::from(area.1) / height);
    let scale = match fit {
        Fit::Contain => scales.0.min(scales.1),
        Fit::Cover => scales.0.max(scales.1),
    }
    .min(1.0);
    let side = |length: u32| ((f64::from(length) * scale).ceil() as u32).clamp(1, length);
    Some((side(canvas.0), side(canvas.1)))
}

/// Reads [`Info`] from the first bytes of a file: `None` for a file that is no
/// animation the decoders here play. A GIF counts as one whatever its frames (its
/// decoder finds out); a WebP or a PNG only with its animation chunk.
pub fn info_of_head(head: &[u8]) -> Option<(PictureFormat, Plays)> {
    let format = sniff_format(head)?;
    match format {
        PictureFormat::Gif => Some((format, gif_plays(head))),
        PictureFormat::Webp if is_animated(head) => Some((format, webp_plays(head))),
        PictureFormat::Png if is_animated(head) => Some((format, apng_plays(head))),
        _ => None,
    }
}

/// What [`FrameSource::open_within`] found.
pub enum Opened {
    Source(FrameSource),
    /// The decoder of the animation would hold more than the room it was given:
    /// `needed` bytes, as far as they are known before its frames are read.
    NoRoom {
        needed: usize,
    },
    /// No regular file, no animation, or a canvas or frame over the budget.
    Refused,
}

/// The length and the time of the last change of an open file: a file that shows the
/// same is taken to be the one read before.
type Stamp = (u64, SystemTime);

fn stamp_of(file: &File) -> Option<Stamp> {
    let metadata = file.metadata().ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

/// The frames of one animation, decoded one at a time.
pub struct FrameSource {
    frames: FrameKind,
    info: Info,
    /// The size every frame is reduced to.
    target: (u32, u32),
    /// The area and fit the source was opened for, for a stream's next play.
    area: (u32, u32),
    fit: Fit,
    /// The file, read again for every play of a stream.
    path: Option<PathBuf>,
    /// The file as it was when its GIF frame descriptors were read: a stream that
    /// reads it again for its next play does not read them again while it shows the
    /// same.
    scanned: Option<Stamp>,
    /// Whether a frame of the GIF has a palette of its own, as its descriptors said.
    local_palettes: bool,
}

/// Where the frames of a source come from.
enum FrameKind {
    /// `image`'s decoders, which compose every frame on the whole canvas.
    Image(SendFrames),
    /// A GIF composed on a compact canvas (ADR 0066).
    Gif(Box<GifComposer>),
    /// An APNG composed on a compact canvas.
    Apng(Box<ApngComposer>),
}

/// A reader the composers own: the file, or the bytes of a test.
trait ReadSeek: BufRead + Seek + Send {}
impl<T: BufRead + Seek + Send> ReadSeek for T {}
type Reader = Box<dyn ReadSeek>;

/// The decoders of the composers are `Send` with the reader given to them; a change
/// of `gif` or `png` that breaks it stops the build here.
#[allow(dead_code)]
fn assert_composers_send() {
    fn send<T: Send>() {}
    send::<GifComposer>();
    send::<ApngComposer>();
}

impl FrameSource {
    /// The animation of the file at `path`, its frames reduced to fill `area` as
    /// `fit` says. `None`: the path names no regular file (a pipe is refused before
    /// it is opened, as the originals refuse it), the file is no animation, or its
    /// canvas is over the budget.
    pub fn open(path: &Path, area: (u32, u32), fit: Fit) -> Option<Self> {
        match Self::open_within(path, area, fit, usize::MAX) {
            Opened::Source(source) => Some(source),
            Opened::NoRoom { .. } | Opened::Refused => None,
        }
    }

    /// As [`Self::open`], for a decoder that may hold at most `room` bytes
    /// ([`FrameSource::decoder_bytes`]). The canvas a GIF declares in its first
    /// bytes is weighed before its frame descriptors are read (which reads the whole
    /// file), and every canvas before a frame is decoded, so that a decoder without
    /// room costs neither.
    pub fn open_within(path: &Path, area: (u32, u32), fit: Fit, room: usize) -> Opened {
        Self::opened(path, area, fit, room).unwrap_or(Opened::Refused)
    }

    fn opened(path: &Path, area: (u32, u32), fit: Fit, room: usize) -> Option<Opened> {
        let (mut file, _) = super::open_regular(path, &|| true)?;
        let stamp = stamp_of(&file);
        let mut head = Vec::new();
        (&mut file)
            .take(HEAD_BYTES as u64)
            .read_to_end(&mut head)
            .ok()?;
        file.seek(SeekFrom::Start(0)).ok()?;
        let (format, plays) = info_of_head(&head)?;
        if let Some(screen) = gif_screen(&head) {
            if !canvas_within(screen) {
                return None;
            }
            let needed = least_decoder_bytes(format, screen, fit);
            if needed > room {
                return Some(Opened::NoRoom { needed });
            }
        }
        let (frames, canvas, target, local_palettes) =
            frames_of(BufReader::new(file), format, None, area, fit)?;
        let mut source = Self::with_frames(frames, canvas, target, format, plays, area, fit);
        source.local_palettes = local_palettes;
        let needed = source.decoder_bytes();
        if needed > room {
            return Some(Opened::NoRoom { needed });
        }
        source.path = Some(path.to_owned());
        source.scanned = stamp.filter(|_| format == PictureFormat::Gif);
        Some(Opened::Source(source))
    }

    /// The animation `reader` holds, of `format`, played `plays` times.
    pub fn from_reader<R: BufRead + Seek + Send + 'static>(
        reader: R,
        format: PictureFormat,
        plays: Plays,
        area: (u32, u32),
        fit: Fit,
    ) -> Option<Self> {
        let (frames, canvas, target, _) = frames_of(reader, format, None, area, fit)?;
        Some(Self::with_frames(
            frames, canvas, target, format, plays, area, fit,
        ))
    }

    fn with_frames(
        frames: FrameKind,
        canvas: (u32, u32),
        target: (u32, u32),
        format: PictureFormat,
        plays: Plays,
        area: (u32, u32),
        fit: Fit,
    ) -> Self {
        Self {
            frames,
            info: Info {
                format,
                canvas,
                plays,
            },
            target,
            area,
            fit,
            path: None,
            scanned: None,
            local_palettes: false,
        }
    }

    pub fn info(&self) -> Info {
        self.info
    }

    /// The size of every frame, without its border.
    pub fn target(&self) -> (u32, u32) {
        self.target
    }

    /// Whether its frames are composed on a [`CompactCanvas`] (ADR 0066) rather than
    /// by `image`.
    pub fn composes_compact(&self) -> bool {
        !matches!(self.frames, FrameKind::Image(_))
    }

    /// The bytes its decoder holds between frames: two pictures of the canvas for
    /// `image`'s decoders ([`decoder_bytes`]), the compact canvas of a composer.
    pub fn decoder_bytes(&self) -> usize {
        match &self.frames {
            FrameKind::Image(_) => decoder_bytes(self.info.canvas),
            FrameKind::Gif(composer) => composer.canvas.bytes(),
            FrameKind::Apng(composer) => composer.canvas.bytes(),
        }
    }

    /// The bytes one frame takes with its border.
    pub fn frame_bytes(&self) -> usize {
        let border = edge_border(self.target.0, self.target.1);
        (self.target.0 + 2 * border) as usize * (self.target.1 + 2 * border) as usize * 4
    }

    /// The same animation from its first frame, read from its file again. `None`
    /// for a source that was not opened from a file, or a file that changed its
    /// canvas or holds a frame over the budget now. The frame descriptors of a GIF
    /// are read again only when the file does not show the length and time of change
    /// it had when they were read.
    pub fn rewind(&self) -> Option<Self> {
        let path = self.path.as_ref()?;
        let (file, _) = super::open_regular(path, &|| true)?;
        let stamp = stamp_of(&file);
        let scanned = (stamp.is_some() && stamp == self.scanned).then_some(self.local_palettes);
        let (frames, canvas, target, local_palettes) = frames_of(
            BufReader::new(file),
            self.info.format,
            scanned,
            self.area,
            self.fit,
        )?;
        (canvas == self.info.canvas && target == self.target).then(|| Self {
            frames,
            info: self.info,
            target: self.target,
            area: self.area,
            fit: self.fit,
            path: self.path.clone(),
            scanned: stamp.filter(|_| self.info.format == PictureFormat::Gif),
            local_palettes,
        })
    }

    /// Decodes the next frame.
    pub fn decode_next(&mut self) -> Step {
        match &mut self.frames {
            FrameKind::Gif(composer) => composer.step(),
            FrameKind::Apng(composer) => composer.step(),
            FrameKind::Image(frames) => match frames.0.next() {
                None => Step::End,
                Some(Err(_)) => Step::Failed,
                Some(Ok(frame)) => {
                    let (numerator, denominator) = frame.delay().numer_denom_ms();
                    let delay = frame_delay_ms(numerator, denominator);
                    let buffer = frame.into_buffer();
                    match reduced(buffer.as_raw(), self.info.canvas, self.target) {
                        Some((bitmap, border)) => Step::Frame(AnimationFrame {
                            bitmap,
                            pixels: self.target,
                            border,
                            delay,
                        }),
                        None => Step::Failed,
                    }
                }
            },
        }
    }
}

/// Whether a canvas is within the lightbox's budget for one picture.
fn canvas_within((width, height): (u32, u32)) -> bool {
    width > 0 && height > 0 && DecodeBudget::LIGHTBOX.holds(width, height, 1)
}

/// The logical screen a GIF declares in its first bytes (its canvas): `None` for
/// another format or a head too short.
fn gif_screen(head: &[u8]) -> Option<(u32, u32)> {
    if !head.starts_with(b"GIF8") || head.len() < 10 {
        return None;
    }
    let side = |at: usize| u32::from(u16::from_le_bytes([head[at], head[at + 1]]));
    Some((side(6), side(8)))
}

/// The canvas a PNG declares in its `IHDR` chunk, which comes first.
fn png_canvas(head: &[u8]) -> Option<(u32, u32)> {
    if head.len() < 24 || &head[12..16] != b"IHDR" {
        return None;
    }
    let side = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    Some((side(16), side(20)))
}

/// Whether the frames of a `format` on `canvas`, drawn as `fit` says, are composed on a
/// [`CompactCanvas`] (ADR 0066): only on a tile (the lightbox's one decoder keeps
/// `image`'s), only a GIF or an APNG (`image-webp` hands out no raw frames), and only
/// a canvas large enough for it to matter ([`composes_compact`]).
fn compacts(format: PictureFormat, canvas: (u32, u32), fit: Fit) -> bool {
    fit == Fit::Cover
        && matches!(format, PictureFormat::Gif | PictureFormat::Png)
        && composes_compact(canvas)
}

/// The least the decoder of an animation of `format` on `canvas` drawn as `fit` says
/// may hold between frames, known before its frames are read: a GIF composed
/// compactly may turn out to need colours rather than indexes.
fn least_decoder_bytes(format: PictureFormat, canvas: (u32, u32), fit: Fit) -> usize {
    match format {
        PictureFormat::Gif if compacts(format, canvas, fit) => CanvasKind::Indexed.bytes(canvas),
        PictureFormat::Png if compacts(format, canvas, fit) => CanvasKind::Rgba.bytes(canvas),
        _ => decoder_bytes(canvas),
    }
}

/// What [`frames_of`] opens: the frames, the canvas, the size the frames are reduced
/// to, and whether a frame of a GIF has a palette of its own.
type FramesOf = (FrameKind, (u32, u32), (u32, u32), bool);

/// The frames of the animation `reader` holds, its canvas, if that is within the
/// lightbox's budget for one picture, the size its frames are reduced to fill `area`
/// as `fit` says, and whether a frame of a GIF has a palette of its own. `scanned`:
/// the frame descriptors of a GIF are read first ([`gif_frames_within`]) unless they
/// were read before, of a file that did not change since, and said this of its
/// palettes.
fn frames_of<R: BufRead + Seek + Send + 'static>(
    reader: R,
    format: PictureFormat,
    scanned: Option<bool>,
    area: (u32, u32),
    fit: Fit,
) -> Option<FramesOf> {
    let within = canvas_within;
    let mut reader = reader;
    let declared = match format {
        PictureFormat::Gif => gif_screen(reader.fill_buf().ok()?),
        PictureFormat::Png => png_canvas(reader.fill_buf().ok()?),
        _ => None,
    };
    let compact = declared.and_then(|canvas| {
        let target = frame_size(canvas, area, fit)?;
        (within(canvas) && compacts(format, canvas, fit)).then_some((canvas, target))
    });
    let mut local_palettes = false;
    let frames = match format {
        PictureFormat::Gif => {
            local_palettes = match scanned {
                Some(local_palettes) => local_palettes,
                None => gif_frames_within(&mut reader)?,
            };
            if let Some((canvas, target)) = compact {
                let composer = GifComposer::new(Box::new(reader), canvas, target, local_palettes)?;
                return Some((
                    FrameKind::Gif(Box::new(composer)),
                    canvas,
                    target,
                    local_palettes,
                ));
            }
            let decoder = GifDecoder::new(reader).ok()?;
            let canvas = decoder.dimensions();
            within(canvas).then(|| (SendFrames(decoder.into_frames()), canvas))
        }
        PictureFormat::Webp => {
            let mut decoder = WebPDecoder::new(reader).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            // As GPUI's decoder sets it for an animation: what no frame covers is
            // transparent.
            decoder.set_background_color(image::Rgba([0, 0, 0, 0])).ok();
            let canvas = decoder.dimensions();
            within(canvas).then(|| (SendFrames(decoder.into_frames()), canvas))
        }
        PictureFormat::Png => {
            if let Some((canvas, target)) = compact {
                let composer = ApngComposer::new(Box::new(reader), canvas, target)?;
                return Some((FrameKind::Apng(Box::new(composer)), canvas, target, false));
            }
            let decoder = PngDecoder::new(reader).ok()?;
            if !decoder.is_apng().ok()? {
                return None;
            }
            let canvas = decoder.dimensions();
            if !within(canvas) {
                return None;
            }
            Some((SendFrames(decoder.apng().ok()?.into_frames()), canvas))
        }
        PictureFormat::Jpeg | PictureFormat::Bmp => None,
    };
    let (frames, canvas) = frames?;
    let target = frame_size(canvas, area, fit)?;
    Some((FrameKind::Image(frames), canvas, target, local_palettes))
}

/// Whether every frame of the GIF `reader` holds declares a size within the
/// lightbox's budget for one picture. `image`'s decoder allocates a frame at the
/// size its descriptor declares, up to 65,535 a side, before it reads a pixel of it,
/// whatever the canvas (ADR 0051), so the descriptors are read first, without
/// decoding a frame. A file that breaks off is played as far as it goes. The reader
/// is back at its start afterwards. `Some`: every frame is within the budget, and
/// whether one has a palette of its own.
fn gif_frames_within<R: BufRead + Seek>(reader: &mut R) -> Option<bool> {
    let start = reader.stream_position().ok()?;
    let mut local_palettes = false;
    let within = {
        let mut options = gif::DecodeOptions::new();
        options.skip_frame_decoding(true);
        match options.read_info(&mut *reader) {
            Err(_) => false,
            Ok(mut decoder) => loop {
                match decoder.read_next_frame() {
                    Ok(Some(frame)) => {
                        let (width, height) = (u32::from(frame.width), u32::from(frame.height));
                        if !DecodeBudget::LIGHTBOX.holds(width, height, 1) {
                            break false;
                        }
                        local_palettes |= frame.palette.is_some();
                    }
                    Ok(None) | Err(_) => break true,
                }
            },
        }
    };
    (within && reader.seek(SeekFrom::Start(start)).is_ok()).then_some(local_palettes)
}

/// The frame a composer's canvas shows now, reduced to `target`, with its border.
fn snapshot(canvas: &CompactCanvas, target: (u32, u32), delay: Duration) -> Step {
    match canvas
        .reduced(target)
        .and_then(|bgra| bordered(bgra, target))
    {
        Some((bitmap, border)) => Step::Frame(AnimationFrame {
            bitmap,
            pixels: target,
            border,
            delay,
        }),
        None => Step::Failed,
    }
}

/// A GIF composed on a [`CompactCanvas`]: its frames come from `gif` as indexes into
/// their palette, at the size of their own rectangle. Indexes into the global palette
/// when no frame has a palette of its own, colours otherwise.
struct GifComposer {
    decoder: gif::Decoder<Reader>,
    canvas: CompactCanvas,
    target: (u32, u32),
}

impl GifComposer {
    fn new(
        reader: Reader,
        canvas: (u32, u32),
        target: (u32, u32),
        local_palettes: bool,
    ) -> Option<Self> {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::Indexed);
        let decoder = options.read_info(reader).ok()?;
        let screen = (u32::from(decoder.width()), u32::from(decoder.height()));
        if screen != canvas {
            return None;
        }
        let canvas = match decoder.global_palette() {
            Some(palette) if !local_palettes => CompactCanvas::indexed(canvas, palette)?,
            _ => CompactCanvas::rgba(canvas)?,
        };
        Some(Self {
            decoder,
            canvas,
            target,
        })
    }

    fn step(&mut self) -> Step {
        let global = match self.canvas.kind() {
            // The canvas holds indexes into the global palette: none to give.
            CanvasKind::Indexed => None,
            CanvasKind::Rgba => self.decoder.global_palette().map(<[u8]>::to_vec),
        };
        let frame = match self.decoder.read_next_frame() {
            Ok(Some(frame)) => frame,
            Ok(None) => return Step::End,
            Err(_) => return Step::Failed,
        };
        let palette = match self.canvas.kind() {
            CanvasKind::Indexed => None,
            CanvasKind::Rgba => match frame.palette.as_deref().or(global.as_deref()) {
                Some(palette) => Some(palette),
                None => return Step::Failed,
            },
        };
        let rect = FrameRect {
            left: u32::from(frame.left),
            top: u32::from(frame.top),
            width: u32::from(frame.width),
            height: u32::from(frame.height),
        };
        let width = usize::from(frame.width);
        if width == 0 || frame.buffer.len() < width * usize::from(frame.height) {
            return Step::Failed;
        }
        let saved = (frame.dispose == gif::DisposalMethod::Previous)
            .then(|| self.canvas.save(rect))
            .flatten();
        for (row, indexes) in frame.buffer.chunks_exact(width).enumerate() {
            if !self
                .canvas
                .draw_indexed_row(rect, row as u32, indexes, palette, frame.transparent)
            {
                return Step::Failed;
            }
        }
        let delay = frame_delay_ms(u32::from(frame.delay) * 10, 1);
        let dispose = frame.dispose;
        let step = snapshot(&self.canvas, self.target, delay);
        match dispose {
            gif::DisposalMethod::Background => self.canvas.clear(rect),
            gif::DisposalMethod::Previous => {
                if let Some(saved) = saved {
                    self.canvas.restore(saved);
                }
            }
            gif::DisposalMethod::Any | gif::DisposalMethod::Keep => {}
        }
        step
    }
}

/// An APNG composed on a [`CompactCanvas`] of colours: its frames come from `png`
/// at the size of their own rectangle (`fcTL`), with how they blend and are disposed.
struct ApngComposer {
    reader: png::Reader<Reader>,
    canvas: CompactCanvas,
    target: (u32, u32),
    /// The frames of the animation (`acTL`) and how many were composed.
    frames: u32,
    composed: u32,
    /// The default image (`IDAT`) is no frame of the animation and is skipped.
    skip_default: bool,
    /// Reused RGBA conversion scratch row for non-RGBA APNG frames.
    row_buffer: Vec<u8>,
}

impl ApngComposer {
    fn new(reader: Reader, canvas: (u32, u32), target: (u32, u32)) -> Option<Self> {
        let mut decoder = png::Decoder::new(reader);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let reader = decoder.read_info().ok()?;
        let info = reader.info();
        if (info.width, info.height) != canvas {
            return None;
        }
        let frames = info
            .animation_control
            .filter(|control| control.num_frames > 1)?
            .num_frames;
        let skip_default = info.frame_control.is_none();
        Some(Self {
            canvas: CompactCanvas::rgba(canvas)?,
            target,
            reader,
            frames,
            composed: 0,
            skip_default,
            row_buffer: Vec::new(),
        })
    }

    fn step(&mut self) -> Step {
        if self.composed >= self.frames {
            return Step::End;
        }
        let Some(size) = self.reader.output_buffer_size() else {
            return Step::Failed;
        };
        let mut buffer = Vec::new();
        if buffer.try_reserve_exact(size).is_err() {
            return Step::Failed;
        }
        buffer.resize(size, 0);
        if std::mem::take(&mut self.skip_default) && self.reader.next_frame(&mut buffer).is_err() {
            return Step::Failed;
        }
        let Ok(output) = self.reader.next_frame(&mut buffer) else {
            return Step::Failed;
        };
        let Some(control) = self.reader.info().frame_control else {
            return Step::Failed;
        };
        let first = self.composed == 0;
        self.composed += 1;
        let rect = FrameRect {
            left: control.x_offset,
            top: control.y_offset,
            width: output.width,
            height: output.height,
        };
        let dispose = match control.dispose_op {
            // The first frame has nothing to go back to: it is cleared.
            png::DisposeOp::Previous if first => png::DisposeOp::Background,
            dispose => dispose,
        };
        let saved = (dispose == png::DisposeOp::Previous)
            .then(|| self.canvas.save(rect))
            .flatten();
        let blend = match control.blend_op {
            png::BlendOp::Over => Blend::Over,
            png::BlendOp::Source => Blend::Source,
        };
        let samples = match output.color_type {
            png::ColorType::Grayscale => 1,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            png::ColorType::Indexed => return Step::Failed,
        };
        let width = output.width as usize;
        let Some(lines) = buffer.get(..output.line_size * output.height as usize) else {
            return Step::Failed;
        };
        if output.color_type == png::ColorType::Rgba {
            for (index, line) in lines.chunks_exact(output.line_size.max(1)).enumerate() {
                let Some(line) = line.get(..width * 4) else {
                    return Step::Failed;
                };
                if !self.canvas.draw_rgba_row(rect, index as u32, line, blend) {
                    return Step::Failed;
                }
            }
        } else {
            self.row_buffer.resize(width * 4, 0);
            for (index, line) in lines.chunks_exact(output.line_size.max(1)).enumerate() {
                let Some(line) = line.get(..width * samples) else {
                    return Step::Failed;
                };
                for (pixel, sample) in self
                    .row_buffer
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(line.chunks_exact(samples))
                {
                    *pixel = match *sample {
                        [gray] => [gray, gray, gray, 255],
                        [gray, alpha] => [gray, gray, gray, alpha],
                        [red, green, blue] => [red, green, blue, 255],
                        _ => [0, 0, 0, 0],
                    };
                }
                if !self
                    .canvas
                    .draw_rgba_row(rect, index as u32, &self.row_buffer, blend)
                {
                    return Step::Failed;
                }
            }
        }
        let denominator = if control.delay_den == 0 {
            100
        } else {
            u32::from(control.delay_den)
        };
        let delay = frame_delay_ms(u32::from(control.delay_num) * 1000, denominator);
        let step = snapshot(&self.canvas, self.target, delay);
        match dispose {
            png::DisposeOp::Background => self.canvas.clear(rect),
            png::DisposeOp::Previous => {
                if let Some(saved) = saved {
                    self.canvas.restore(saved);
                }
            }
            png::DisposeOp::None => {}
        }
        step
    }
}

/// A frame of `canvas` pixels (red, green, blue, alpha) reduced to `target`, with
/// the border a picture of that size gets.
fn reduced(rgba: &[u8], canvas: (u32, u32), target: (u32, u32)) -> Option<(Bitmap, u32)> {
    let row = canvas.0 as usize * 4;
    if row == 0 || rgba.len() != row * canvas.1 as usize {
        return None;
    }
    let mut reducer = AreaReducer::new(canvas, target, RowOrder::TopDown)?;
    for line in rgba.chunks_exact(row) {
        if !reducer.push_row(line, Samples::Rgba) {
            return None;
        }
    }
    bordered(reducer.finish()?, target)
}

/// A reduced frame (blue, green, red, alpha) of `target` pixels with the border a
/// picture of that size gets.
fn bordered(bgra: Vec<u8>, target: (u32, u32)) -> Option<(Bitmap, u32)> {
    let border = edge_border(target.0, target.1);
    let bitmap = if border == 0 {
        Bitmap {
            width: target.0,
            height: target.1,
            bgra,
        }
    } else {
        Bitmap {
            bgra: with_edge_border(&bgra, target.0, target.1)?,
            width: target.0 + 2 * border,
            height: target.1 + 2 * border,
        }
    };
    Some((bitmap, border))
}

#[cfg(test)]
mod tests {
    use std::{borrow::Cow, io::Cursor, time::Duration};

    use media_tagger_client::{animation::Plays, lightbox::PictureFormat};

    use media_tagger_client::animation::CanvasKind;

    use super::{frame_size, info_of_head, Fit, FrameKind, FrameSource, Opened, Step};

    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    /// The palette of the test GIFs: red, green, blue and a transparent fourth.
    fn palette() -> Vec<u8> {
        [RED, GREEN, BLUE, [0, 0, 0]].concat()
    }

    struct GifFrame {
        left: u16,
        top: u16,
        width: u16,
        height: u16,
        color: u8,
        dispose: gif::DisposalMethod,
        transparent: Option<u8>,
        delay: u16,
    }

    fn full(color: u8) -> GifFrame {
        GifFrame {
            left: 0,
            top: 0,
            width: 4,
            height: 4,
            color,
            dispose: gif::DisposalMethod::Keep,
            transparent: None,
            delay: 10,
        }
    }

    fn corner(left: u16, top: u16, color: u8, dispose: gif::DisposalMethod) -> GifFrame {
        GifFrame {
            left,
            top,
            width: 2,
            height: 2,
            color,
            dispose,
            transparent: None,
            delay: 10,
        }
    }

    /// A GIF of 4 x 4 pixels with `frames`, looping forever.
    fn gif(frames: &[GifFrame]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = gif::Encoder::new(&mut bytes, 4, 4, &palette()).unwrap();
            encoder.set_repeat(gif::Repeat::Infinite).unwrap();
            for frame in frames {
                let pixels = usize::from(frame.width) * usize::from(frame.height);
                let encoded = gif::Frame {
                    left: frame.left,
                    top: frame.top,
                    width: frame.width,
                    height: frame.height,
                    dispose: frame.dispose,
                    transparent: frame.transparent,
                    delay: frame.delay,
                    buffer: Cow::Owned(vec![frame.color; pixels]),
                    ..gif::Frame::default()
                };
                encoder.write_frame(&encoded).unwrap();
            }
        }
        bytes
    }

    fn source(bytes: Vec<u8>, area: (u32, u32)) -> FrameSource {
        let (format, plays) = info_of_head(&bytes).expect("an animation");
        FrameSource::from_reader(Cursor::new(bytes), format, plays, area, Fit::Contain)
            .expect("the decoder takes it")
    }

    /// The frames of `source` as pixels without their border (blue, green, red, alpha).
    fn frames(mut source: FrameSource) -> (Vec<Vec<[u8; 4]>>, Vec<Duration>, bool) {
        let mut all = Vec::new();
        let mut delays = Vec::new();
        loop {
            match source.decode_next() {
                Step::Frame(frame) => {
                    let (width, height) = frame.pixels;
                    let stride = width + 2 * frame.border;
                    let mut pixels = Vec::new();
                    for y in 0..height {
                        for x in 0..width {
                            let at =
                                (((y + frame.border) * stride + x + frame.border) * 4) as usize;
                            let bgra = &frame.bitmap.bgra[at..at + 4];
                            pixels.push([bgra[0], bgra[1], bgra[2], bgra[3]]);
                        }
                    }
                    all.push(pixels);
                    delays.push(frame.delay);
                }
                Step::End => return (all, delays, true),
                Step::Failed => return (all, delays, false),
            }
        }
    }

    const OPAQUE_RED: [u8; 4] = [0, 0, 255, 255];
    const OPAQUE_GREEN: [u8; 4] = [0, 255, 0, 255];
    const OPAQUE_BLUE: [u8; 4] = [255, 0, 0, 255];

    fn at(pixels: &[[u8; 4]], x: usize, y: usize) -> [u8; 4] {
        pixels[y * 4 + x]
    }

    #[test]
    fn gif_frames_are_composed_on_the_canvas_by_their_disposal() {
        // Keep: the green corner stays under the blue one.
        let (kept, delays, ended) = frames(source(
            gif(&[
                full(0),
                corner(0, 0, 1, gif::DisposalMethod::Keep),
                corner(2, 2, 2, gif::DisposalMethod::Keep),
            ]),
            (4, 4),
        ));
        assert!(ended);
        assert_eq!(kept.len(), 3);
        assert_eq!(delays, [Duration::from_millis(100); 3]);
        assert_eq!(at(&kept[0], 0, 0), OPAQUE_RED);
        assert_eq!(at(&kept[1], 0, 0), OPAQUE_GREEN);
        assert_eq!(at(&kept[2], 0, 0), OPAQUE_GREEN);
        assert_eq!(at(&kept[2], 3, 3), OPAQUE_BLUE);
        assert_eq!(at(&kept[2], 3, 0), OPAQUE_RED);

        // Background: the green corner is cleared before the next frame.
        let (cleared, _, _) = frames(source(
            gif(&[
                full(0),
                corner(0, 0, 1, gif::DisposalMethod::Background),
                corner(2, 2, 2, gif::DisposalMethod::Keep),
            ]),
            (4, 4),
        ));
        assert_eq!(
            at(&cleared[2], 0, 0)[3],
            0,
            "transparent where it was cleared"
        );
        assert_eq!(at(&cleared[2], 3, 0), OPAQUE_RED);

        // Previous: the canvas before the green corner comes back.
        let (restored, _, _) = frames(source(
            gif(&[
                full(0),
                corner(0, 0, 1, gif::DisposalMethod::Previous),
                corner(2, 2, 2, gif::DisposalMethod::Keep),
            ]),
            (4, 4),
        ));
        assert_eq!(at(&restored[1], 0, 0), OPAQUE_GREEN);
        assert_eq!(at(&restored[2], 0, 0), OPAQUE_RED);
    }

    /// Disposal "none" (`DisposalMethod::Any`, no disposal specified) leaves the frame
    /// on the canvas, as "keep" does.
    #[test]
    fn a_gif_frame_without_a_disposal_stays_under_the_next() {
        let (composed, _, ended) = frames(source(
            gif(&[
                full(0),
                corner(0, 0, 1, gif::DisposalMethod::Any),
                corner(2, 2, 2, gif::DisposalMethod::Any),
            ]),
            (4, 4),
        ));
        assert!(ended);
        assert_eq!(at(&composed[2], 0, 0), OPAQUE_GREEN);
        assert_eq!(at(&composed[2], 3, 3), OPAQUE_BLUE);
        assert_eq!(at(&composed[2], 3, 0), OPAQUE_RED);
    }

    /// An interlaced frame is stored in the passes of the format (rows 0, 2, 1 and 3
    /// of four) and composed in the order of its rows.
    #[test]
    fn an_interlaced_gif_frame_is_composed_in_row_order() {
        let rows = [0u8, 1, 2, 1];
        let stored: Vec<u8> = [0usize, 2, 1, 3]
            .iter()
            .flat_map(|row| [rows[*row]; 4])
            .collect();
        let mut bytes = Vec::new();
        {
            let mut encoder = gif::Encoder::new(&mut bytes, 4, 4, &palette()).unwrap();
            encoder.set_repeat(gif::Repeat::Infinite).unwrap();
            for interlaced in [false, true] {
                let buffer = if interlaced {
                    stored.clone()
                } else {
                    vec![3; 16]
                };
                encoder
                    .write_frame(&gif::Frame {
                        width: 4,
                        height: 4,
                        interlaced,
                        delay: 10,
                        buffer: Cow::Owned(buffer),
                        ..gif::Frame::default()
                    })
                    .unwrap();
            }
        }
        let (composed, _, ended) = frames(source(bytes, (4, 4)));
        assert!(ended);
        assert_eq!(composed.len(), 2);
        let expected = [OPAQUE_RED, OPAQUE_GREEN, OPAQUE_BLUE, OPAQUE_GREEN];
        for (y, want) in expected.iter().enumerate() {
            for x in 0..4 {
                assert_eq!(at(&composed[1], x, y), *want, "row {y}, column {x}");
            }
        }
    }

    #[test]
    fn a_transparent_gif_pixel_shows_the_frame_below() {
        let mut see_through = corner(0, 0, 3, gif::DisposalMethod::Keep);
        see_through.transparent = Some(3);
        let (composed, _, _) = frames(source(gif(&[full(1), see_through]), (4, 4)));
        assert_eq!(at(&composed[1], 0, 0), OPAQUE_GREEN);
    }

    #[test]
    fn a_frame_that_reaches_past_the_canvas_is_cut() {
        let (composed, _, ended) = frames(source(
            gif(&[full(0), corner(3, 3, 2, gif::DisposalMethod::Keep)]),
            (4, 4),
        ));
        assert!(ended);
        assert_eq!(at(&composed[1], 3, 3), OPAQUE_BLUE);
        assert_eq!(at(&composed[1], 2, 2), OPAQUE_RED);
    }

    #[test]
    fn a_gif_that_breaks_off_gives_the_frames_before_the_break() {
        let mut bytes = gif(&[full(0), full(1), full(2)]);
        // Into the data of the last frame.
        bytes.truncate(bytes.len() - 6);
        let (decoded, _, ended) = frames(source(bytes, (4, 4)));
        assert!(!decoded.is_empty() && decoded.len() < 3);
        assert!(!ended, "the break is a failure, after the frames before it");
    }

    #[test]
    fn frames_are_reduced_while_they_are_decoded() {
        let mut source = source(gif(&[full(0), full(1)]), (2, 2));
        assert_eq!(source.target(), (2, 2));
        assert_eq!(source.info().canvas, (4, 4));
        assert_eq!(source.info().plays, Plays::Forever);
        let Step::Frame(frame) = source.decode_next() else {
            panic!("a frame");
        };
        assert_eq!(frame.pixels, (2, 2));
        assert_eq!(frame.border, 1, "a small frame gets its border");
        assert_eq!(frame.bitmap.width, 4);
        assert_eq!(frame.bytes(), 4 * 4 * 4);
        assert_eq!(source.frame_bytes(), frame.bytes());
    }

    #[test]
    fn a_gif_frame_declared_over_the_budget_is_not_decoded() {
        // A 4 x 4 screen whose only frame declares 60,000 x 60,000 pixels.
        let mut bytes = b"GIF89a\x04\x00\x04\x00\x80\x00\x00".to_vec();
        bytes.extend_from_slice(&[255, 0, 0, 0, 0, 0]);
        bytes.extend_from_slice(&[0x2c, 0, 0, 0, 0, 0x60, 0xea, 0x60, 0xea, 0]);
        bytes.extend_from_slice(&[2, 2, 0x44, 0x01, 0, 0x3b]);
        assert!(FrameSource::from_reader(
            Cursor::new(bytes),
            PictureFormat::Gif,
            Plays::Times(1),
            (4, 4),
            Fit::Contain
        )
        .is_none());
    }

    /// An APNG of 2 x 2 pixels: a red frame and a blue one.
    fn apng() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_animated(2, 0).unwrap();
            encoder.set_frame_delay(1, 50).unwrap();
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[255, 0, 0, 255].repeat(4))
                .unwrap();
            writer
                .write_image_data(&[0, 0, 255, 255].repeat(4))
                .unwrap();
            writer.finish().unwrap();
        }
        bytes
    }

    #[test]
    fn an_apng_plays_its_frames() {
        let bytes = apng();
        assert_eq!(
            info_of_head(&bytes),
            Some((PictureFormat::Png, Plays::Forever))
        );
        let (decoded, delays, ended) = frames(source(bytes, (2, 2)));
        assert!(ended);
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0][0], OPAQUE_RED);
        assert_eq!(decoded[1][0], OPAQUE_BLUE);
        assert_eq!(delays, [Duration::from_millis(20); 2], "1/50 s each");
    }

    /// An animated WebP of 2 x 2 pixels: `colors` as lossless frames.
    fn webp(colors: &[[u8; 4]]) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        let mut vp8x = vec![0x02 | 0x10, 0, 0, 0];
        vp8x.extend_from_slice(&[1, 0, 0, 1, 0, 0]);
        body.extend_from_slice(b"VP8X");
        body.extend_from_slice(&(vp8x.len() as u32).to_le_bytes());
        body.extend(vp8x);
        body.extend_from_slice(b"ANIM");
        body.extend_from_slice(&6u32.to_le_bytes());
        body.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        for color in colors {
            let mut still = Vec::new();
            image::codecs::webp::WebPEncoder::new_lossless(&mut still)
                .encode(&color.repeat(4), 2, 2, image::ExtendedColorType::Rgba8)
                .unwrap();
            // The VP8L chunk of the still file.
            let chunk = &still[12..];
            let mut frame = vec![0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 50, 0, 0, 0];
            frame.extend_from_slice(chunk);
            if frame.len() % 2 == 1 {
                frame.push(0);
            }
            body.extend_from_slice(b"ANMF");
            body.extend_from_slice(&(frame.len() as u32).to_le_bytes());
            body.extend(frame);
        }
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }

    #[test]
    fn an_animated_webp_plays_its_frames() {
        let bytes = webp(&[[255, 0, 0, 255], [0, 255, 0, 255]]);
        assert_eq!(
            info_of_head(&bytes),
            Some((PictureFormat::Webp, Plays::Forever))
        );
        let (decoded, delays, ended) = frames(source(bytes, (2, 2)));
        assert!(ended);
        assert_eq!(decoded.len(), 2);
        // The frames are blended onto the canvas, which may round a channel by one.
        let near = |pixel: [u8; 4], expected: [u8; 4]| {
            pixel
                .iter()
                .zip(expected)
                .all(|(got, want)| got.abs_diff(want) <= 1)
        };
        assert!(near(decoded[0][0], OPAQUE_RED), "{:?}", decoded[0][0]);
        assert!(near(decoded[1][0], OPAQUE_GREEN), "{:?}", decoded[1][0]);
        assert_eq!(delays, [Duration::from_millis(50); 2]);
    }

    #[test]
    fn a_still_picture_is_no_animation() {
        assert_eq!(info_of_head(b"\xff\xd8\xff"), None);
        let mut still = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut still)
            .encode(&[0u8; 16], 2, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        assert_eq!(info_of_head(&still), None);
    }

    /// The path of an indexed GIF names a pipe by now: it is refused before it is
    /// opened, as the originals refuse it, both when the animation starts and when a
    /// stream reads its file again for the next play. An open of the pipe would wait
    /// for a writer for good, holding a decode slot.
    #[test]
    fn a_pipe_is_refused_without_being_opened() {
        use std::{process::Command, sync::mpsc};

        let media = tempfile::tempdir().unwrap();
        let path = media.path().join("animation.gif");
        std::fs::write(&path, gif(&[full(0), full(1)])).unwrap();
        let source = FrameSource::open(&path, (4, 4), Fit::Contain).expect("a regular file");

        std::fs::remove_file(&path).unwrap();
        let made = Command::new("mkfifo").arg(&path).status().unwrap();
        assert!(made.success(), "mkfifo made the pipe");
        let (answer, answered) = mpsc::channel();
        let pipe = path.clone();
        std::thread::spawn(move || {
            let opened = FrameSource::open(&pipe, (4, 4), Fit::Contain).is_some();
            let rewound = source.rewind().is_some();
            answer.send((opened, rewound))
        });
        assert_eq!(
            answered
                .recv_timeout(Duration::from_secs(10))
                .expect("the pipe is refused without being opened"),
            (false, false)
        );
    }

    /// A decoder without room is refused by the canvas the GIF declares in its first
    /// bytes, before its frame descriptors are read (here they could not be: the file
    /// ends after its screen) and before a frame is decoded.
    #[test]
    fn a_gif_whose_decoder_has_no_room_is_refused_before_it_is_read() {
        let media = tempfile::tempdir().unwrap();
        let path = media.path().join("animation.gif");
        std::fs::write(&path, b"GIF89a\x04\x00\x04\x00\x00\x00\x00").unwrap();
        assert!(matches!(
            FrameSource::open_within(&path, (4, 4), Fit::Cover, 127),
            Opened::NoRoom { needed: 128 }
        ));
        assert!(matches!(
            FrameSource::open_within(&path, (4, 4), Fit::Cover, 128),
            Opened::Refused
        ));
        std::fs::write(&path, gif(&[full(0), full(1)])).unwrap();
        assert!(matches!(
            FrameSource::open_within(&path, (4, 4), Fit::Cover, 128),
            Opened::Source(_)
        ));
    }

    /// A stream that reads its file again for its next play skips the frame
    /// descriptors only while the file is the one it read: a file changed since is
    /// read through them again, and one with a frame over the budget plays no more.
    #[test]
    fn a_rewound_gif_that_changed_is_read_through_its_descriptors_again() {
        let media = tempfile::tempdir().unwrap();
        let path = media.path().join("animation.gif");
        std::fs::write(&path, gif(&[full(0), full(1)])).unwrap();
        let source = FrameSource::open(&path, (4, 4), Fit::Contain).expect("an animation");
        let mut again = source.rewind().expect("the same file plays again");
        assert!(matches!(again.decode_next(), Step::Frame(_)));

        // The same 4 x 4 screen, whose only frame now declares 60,000 x 60,000 pixels.
        let mut bytes = b"GIF89a\x04\x00\x04\x00\x80\x00\x00".to_vec();
        bytes.extend_from_slice(&[255, 0, 0, 0, 0, 0]);
        bytes.extend_from_slice(&[0x2c, 0, 0, 0, 0, 0x60, 0xea, 0x60, 0xea, 0]);
        bytes.extend_from_slice(&[2, 2, 0x44, 0x01, 0, 0x3b]);
        std::fs::write(&path, bytes).unwrap();
        assert!(
            source.rewind().is_none(),
            "the changed file is scanned again"
        );
    }

    #[test]
    fn frames_are_reduced_to_the_area_and_never_enlarged() {
        assert_eq!(
            frame_size((400, 200), (100, 100), Fit::Contain),
            Some((100, 50))
        );
        assert_eq!(
            frame_size((400, 200), (100, 100), Fit::Cover),
            Some((200, 100))
        );
        assert_eq!(frame_size((40, 20), (100, 100), Fit::Cover), Some((40, 20)));
        assert_eq!(frame_size((0, 20), (100, 100), Fit::Cover), None);
    }

    // The composition on a compact canvas (ADR 0066) against `image`'s: the same
    // frames, delays and end, and the same pixels up to rounding.

    /// The side of the comparison canvases: large enough to be composed compactly.
    const SIDE: u16 = 400;

    /// A frame of the comparison GIFs: its rectangle, how it is disposed, whether index
    /// 0 is transparent, whether it is interlaced, whether it has a palette of its own.
    struct Patch {
        rect: (u16, u16, u16, u16),
        dispose: gif::DisposalMethod,
        transparent: bool,
        interlaced: bool,
        local: bool,
    }

    fn patch(rect: (u16, u16, u16, u16), dispose: gif::DisposalMethod) -> Patch {
        Patch {
            rect,
            dispose,
            transparent: false,
            interlaced: false,
            local: false,
        }
    }

    fn whole() -> (u16, u16, u16, u16) {
        (0, 0, SIDE, SIDE)
    }

    /// A GIF of [`SIDE`] x [`SIDE`] pixels with a palette of 256 colours whose frames
    /// show a pattern that changes with every frame.
    fn patterned_gif(patches: &[Patch]) -> Vec<u8> {
        let palette: Vec<u8> = (0..=255u8)
            .flat_map(|value| [value, value.wrapping_mul(7), 255 - value])
            .collect();
        let local: Vec<u8> = (0..=255u8)
            .flat_map(|value| [255 - value, value, value.wrapping_mul(3)])
            .collect();
        let mut bytes = Vec::new();
        {
            let mut encoder = gif::Encoder::new(&mut bytes, SIDE, SIDE, &palette).unwrap();
            encoder.set_repeat(gif::Repeat::Infinite).unwrap();
            for (index, patch) in patches.iter().enumerate() {
                let (left, top, width, height) = patch.rect;
                let w = usize::from(width);
                let h = usize::from(height);
                let mut buffer = Vec::with_capacity(w * h);
                for y in 0..h {
                    let y_part = y * 3 + index * 41;
                    let y_check = y / 2;
                    for x in 0..w {
                        if (x / 3 + y_check) % 4 == 0 {
                            buffer.push(0);
                        } else {
                            let value = (x * 5 + y_part) % 256;
                            buffer.push(value.max(1) as u8);
                        }
                    }
                }
                encoder
                    .write_frame(&gif::Frame {
                        left,
                        top,
                        width,
                        height,
                        delay: 4 + index as u16,
                        dispose: patch.dispose,
                        transparent: patch.transparent.then_some(0),
                        interlaced: patch.interlaced,
                        palette: patch.local.then(|| local.clone()),
                        buffer: Cow::Owned(buffer),
                        ..gif::Frame::default()
                    })
                    .unwrap();
            }
        }
        bytes
    }

    type Decoded = Vec<(Vec<u8>, Duration)>;

    /// Every frame of `bytes` decoded both ways for an area of `area` pixels: by
    /// `image` and composed compactly; and the kind of the compact canvas.
    fn both_ways(bytes: &[u8], area: (u32, u32)) -> (Decoded, Decoded, CanvasKind) {
        let (format, plays) = info_of_head(bytes).expect("an animation");
        let all = |mut source: FrameSource| {
            let mut frames = Vec::new();
            loop {
                match source.decode_next() {
                    Step::Frame(frame) => frames.push((frame.bitmap.bgra, frame.delay)),
                    Step::End => break,
                    Step::Failed => panic!("a frame failed"),
                }
            }
            frames
        };
        let open = |fit| {
            FrameSource::from_reader(Cursor::new(bytes.to_vec()), format, plays, area, fit)
                .expect("a decoder")
        };
        let whole = open(Fit::Contain);
        assert!(!whole.composes_compact());
        let compact = open(Fit::Cover);
        assert!(
            compact.composes_compact(),
            "a canvas this large is composed compactly"
        );
        assert_eq!(whole.target(), compact.target());
        let kind = match &compact.frames {
            FrameKind::Gif(composer) => composer.canvas.kind(),
            FrameKind::Apng(composer) => composer.canvas.kind(),
            FrameKind::Image(_) => unreachable!(),
        };
        (all(whole), all(compact), kind)
    }

    /// The largest difference of any channel of two frames.
    fn difference(expected: &[u8], got: &[u8]) -> u8 {
        assert_eq!(expected.len(), got.len());
        expected
            .iter()
            .zip(got)
            .map(|(want, have)| want.abs_diff(*have))
            .max()
            .unwrap_or(0)
    }

    /// Compares every frame: the largest difference.
    fn compare(bytes: &[u8], area: (u32, u32)) -> (u8, CanvasKind) {
        let (whole, compact, kind) = both_ways(bytes, area);
        assert_eq!(whole.len(), compact.len(), "the same frames");
        let mut most = 0;
        for ((expected, delay), (got, compact_delay)) in whole.iter().zip(&compact) {
            assert_eq!(delay, compact_delay);
            most = most.max(difference(expected, got));
        }
        (most, kind)
    }

    #[test]
    fn gif_frames_composed_compactly_match_image() {
        use gif::DisposalMethod::{Background, Keep, Previous};
        let mut transparent = patch((30, 54, 240, 180), Keep);
        transparent.transparent = true;
        let mut interlaced = patch(whole(), Keep);
        interlaced.interlaced = true;
        let cases: Vec<(&str, Vec<Patch>)> = vec![
            (
                "whole frames",
                vec![patch(whole(), Keep), patch(whole(), Keep)],
            ),
            (
                "small deltas",
                vec![
                    patch(whole(), Keep),
                    patch((18, 42, 78, 66), Keep),
                    patch((180, 186, 126, 102), Keep),
                ],
            ),
            ("transparency", vec![patch(whole(), Keep), transparent]),
            (
                "to previous",
                vec![
                    patch(whole(), Keep),
                    patch((54, 54, 138, 114), Previous),
                    patch((240, 12, 60, 300), Keep),
                ],
            ),
            (
                "to background",
                vec![
                    patch(whole(), Keep),
                    patch((54, 54, 138, 114), Background),
                    patch((240, 12, 60, 300), Keep),
                ],
            ),
            ("interlaced", vec![interlaced, patch((6, 6, 30, 30), Keep)]),
            (
                "past the canvas",
                vec![patch(whole(), Keep), patch((300, 300, 180, 180), Keep)],
            ),
        ];
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| loop {
                    let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((name, patches)) = cases.get(idx) else {
                        break;
                    };
                    let bytes = patterned_gif(patches);
                    for area in [(50, 50), (47, 47)] {
                        let (most, kind) = compare(&bytes, area);
                        assert_eq!(kind, CanvasKind::Indexed, "{name}");
                        assert!(most <= 1, "{name} at {area:?}: {most}");
                    }
                });
            }
        });
    }

    #[test]
    fn a_gif_with_a_palette_of_its_own_is_composed_in_colours() {
        use gif::DisposalMethod::Keep;
        let mut local = patch((30, 30, 200, 100), Keep);
        local.local = true;
        let bytes = patterned_gif(&[patch(whole(), Keep), local]);
        let (most, kind) = compare(&bytes, (50, 50));
        assert_eq!(kind, CanvasKind::Rgba);
        assert!(most <= 1, "{most}");
    }

    /// An APNG of [`SIDE`] x [`SIDE`] pixels whose frames are blended and disposed as
    /// `ops` says.
    /// How a frame of [`patterned_apng`] blends, is disposed, and its rectangle.
    type ApngOp = (png::BlendOp, png::DisposeOp, (u32, u32, u32, u32));

    fn patterned_apng(ops: &[ApngOp]) -> Vec<u8> {
        let side = u32::from(SIDE);
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, side, side);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            encoder.set_filter(png::Filter::NoFilter);
            encoder.set_animated(ops.len() as u32, 0).unwrap();
            let mut writer = encoder.write_header().unwrap();
            for (index, (blend, dispose, (left, top, width, height))) in ops.iter().enumerate() {
                writer.set_frame_dimension(*width, *height).unwrap();
                writer.set_frame_position(*left, *top).unwrap();
                writer.set_blend_op(*blend).unwrap();
                writer.set_dispose_op(*dispose).unwrap();
                writer.set_frame_delay(1, 25).unwrap();
                let w = *width as usize;
                let h = *height as usize;
                let mut data = Vec::with_capacity(w * h * 4);
                for y in 0..h {
                    let y_part = y * 3 + index * 41;
                    let y_check = y / 2;
                    for x in 0..w {
                        let value = ((x * 5 + y_part) % 256) as u8;
                        let alpha = [255, 128, 0, 255][(x / 3 + y_check) % 4];
                        data.extend_from_slice(&[value, value.wrapping_mul(7), 255 - value, alpha]);
                    }
                }
                writer.write_image_data(&data).unwrap();
            }
            writer.finish().unwrap();
        }
        bytes
    }

    #[test]
    fn apng_frames_composed_compactly_match_image() {
        use png::{BlendOp::*, DisposeOp::*};
        let all = (0, 0, u32::from(SIDE), u32::from(SIDE));
        let cases = [
            (
                "over",
                vec![(Source, None, all), (Over, None, (30, 54, 240, 180))],
            ),
            (
                "source",
                vec![(Source, None, all), (Source, None, (30, 54, 240, 180))],
            ),
            (
                "to previous",
                vec![
                    (Source, None, all),
                    (Over, Previous, (54, 54, 138, 114)),
                    (Over, None, (240, 12, 60, 300)),
                ],
            ),
            (
                "to background",
                vec![
                    (Source, Background, all),
                    (Over, Background, (54, 54, 138, 114)),
                    (Over, None, (240, 12, 60, 300)),
                ],
            ),
        ];
        std::thread::scope(|scope| {
            for (name, ops) in &cases {
                scope.spawn(move || {
                    let bytes = patterned_apng(ops);
                    for area in [(50, 50), (47, 47)] {
                        let (most, kind) = compare(&bytes, area);
                        assert_eq!(kind, CanvasKind::Rgba);
                        assert!(most <= 1, "{name} at {area:?}: {most}");
                    }
                });
            }
        });
    }

    /// A stream's next play reads the file again composed the same way, and a file
    /// that breaks off plays up to the break, as it does through `image`.
    #[test]
    fn a_compact_gif_rewinds_and_breaks_off_as_image_does() {
        use gif::DisposalMethod::Keep;
        let bytes = patterned_gif(&[
            patch(whole(), Keep),
            patch((3, 3, 9, 9), Keep),
            patch(whole(), Keep),
        ]);
        let media = tempfile::tempdir().unwrap();
        let path = media.path().join("animation.gif");
        std::fs::write(&path, &bytes).unwrap();
        let source = FrameSource::open(&path, (50, 50), Fit::Cover).expect("an animation");
        assert!(source.composes_compact());
        assert_eq!(
            source.decoder_bytes(),
            CanvasKind::Indexed.bytes((400, 400))
        );
        let mut again = source.rewind().expect("the same file plays again");
        assert!(again.composes_compact());
        let mut count = 0;
        while let Step::Frame(_) = again.decode_next() {
            count += 1;
        }
        assert_eq!(count, 3);

        let mut broken = bytes.clone();
        broken.truncate(bytes.len() - 40);
        let (format, plays) = info_of_head(&broken).unwrap();
        let mut source =
            FrameSource::from_reader(Cursor::new(broken), format, plays, (50, 50), Fit::Cover)
                .unwrap();
        let mut frames = 0;
        let last = loop {
            match source.decode_next() {
                Step::Frame(_) => frames += 1,
                other => break other,
            }
        };
        assert!((1..3).contains(&frames), "{frames}");
        assert!(matches!(last, Step::Failed));
    }

    /// The room a tile's decoder needs is that of its compact canvas: a GIF whose
    /// decoder through `image` would not fit plays.
    #[test]
    fn a_large_gif_finds_room_composed_compactly() {
        use gif::DisposalMethod::Keep;
        let media = tempfile::tempdir().unwrap();
        let path = media.path().join("animation.gif");
        std::fs::write(
            &path,
            patterned_gif(&[patch(whole(), Keep), patch(whole(), Keep)]),
        )
        .unwrap();
        let room = CanvasKind::Indexed.bytes((400, 400));
        assert!(room * 7 < media_tagger_client::animation::decoder_bytes((400, 400)));
        assert!(matches!(
            FrameSource::open_within(&path, (50, 50), Fit::Cover, room),
            Opened::Source(_)
        ));
        assert!(matches!(
            FrameSource::open_within(&path, (50, 50), Fit::Cover, room - 1),
            Opened::NoRoom { .. }
        ));
        assert!(
            matches!(
                FrameSource::open_within(&path, (50, 50), Fit::Contain, room),
                Opened::NoRoom { .. }
            ),
            "the lightbox keeps image's decoder"
        );
    }

    /// A GIF as optimisers write it (a smooth background, a ball that moves, every
    /// frame after the first only the pixels that changed and the rest transparent) is
    /// composed exactly: a composition on a reduced canvas left a trail of the ball
    /// here (ADR 0066, "Rejected").
    #[test]
    fn an_optimised_gif_composed_compactly_leaves_no_trail() {
        let side = usize::from(SIDE);
        let palette: Vec<u8> = (0..=255u8)
            .flat_map(|value| [value, (value / 2).wrapping_add(60), 255 - value / 3])
            .collect();
        let mut background = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                background.push(((x + y) * 200 / (2 * side)) as u8 + 20);
            }
        }
        let picture = |frame: usize| -> Vec<u8> {
            let (cx, cy) = (60 + frame * 34, 100 + (frame * 27) % 200);
            let mut pixels = background.clone();
            let y0 = cy.saturating_sub(40);
            let y1 = (cy + 40).min(side);
            let x0 = cx.saturating_sub(40);
            let x1 = (cx + 40).min(side);
            for y in y0..y1 {
                let dy = y as i64 - cy as i64;
                let dy2 = dy * dy;
                let row = y * side;
                for x in x0..x1 {
                    let dx = x as i64 - cx as i64;
                    if dx * dx + dy2 < 40 * 40 {
                        pixels[row + x] = 250;
                    }
                }
            }
            pixels
        };
        let mut bytes = Vec::new();
        {
            let mut encoder = gif::Encoder::new(&mut bytes, SIDE, SIDE, &palette).unwrap();
            encoder.set_repeat(gif::Repeat::Infinite).unwrap();
            let mut before: Option<Vec<u8>> = None;
            for frame in 0..8 {
                let now = picture(frame);
                let buffer = match &before {
                    None => now.clone(),
                    Some(before) => now
                        .iter()
                        .zip(before)
                        .map(|(now, before)| if now == before { 0 } else { *now })
                        .collect(),
                };
                encoder
                    .write_frame(&gif::Frame {
                        width: SIDE,
                        height: SIDE,
                        delay: 5,
                        transparent: before.is_some().then_some(0),
                        buffer: Cow::Owned(buffer),
                        ..gif::Frame::default()
                    })
                    .unwrap();
                before = Some(now);
            }
        }
        std::thread::scope(|scope| {
            for area in [(56, 56), (128, 128)] {
                let bytes = &bytes;
                scope.spawn(move || {
                    let (most, kind) = compare(bytes, area);
                    assert_eq!(kind, CanvasKind::Indexed);
                    assert!(most <= 1, "{area:?}: {most}");
                });
            }
        });
    }

    /// An APNG whose default image is no frame of the animation: the frames are
    /// those after it, as through `image`.
    #[test]
    fn an_apng_default_image_outside_the_animation_is_skipped() {
        let side = u32::from(SIDE);
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, side, side);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_animated(2, 0).unwrap();
            encoder.set_sep_def_img(true).unwrap();
            let mut writer = encoder.write_header().unwrap();
            for color in [[9u8, 9, 9], [255, 0, 0], [0, 0, 255]] {
                writer
                    .write_image_data(&color.repeat((side * side) as usize))
                    .unwrap();
            }
            writer.finish().unwrap();
        }
        let (most, _) = compare(&bytes, (50, 50));
        assert!(most <= 1, "{most}");
        let (_, compact, _) = both_ways(&bytes, (50, 50));
        assert_eq!(compact.len(), 2);
        assert_eq!(&compact[0].0[..4], &[0, 0, 255, 255], "red first");
    }
}
