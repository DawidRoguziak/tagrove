//! The picture of the asset the lightbox shows: read from its file and decoded on
//! GPUI's background executor, never on the UI thread, and held once.
//!
//! The Solid stage gives the source to the webview through the asset protocol, whose
//! scope is every path; here the adapter reads the file the backend's details named
//! (`SelectedAsset::path`). What may be decoded is decided by
//! `media_tagger_client::lightbox::media` and `reduce`: the format comes from the
//! content, an animation (a GIF, an animated WebP or APNG) is decoded as its first
//! frame, which the stage then plays from the file (`crate::animations`, epic E20),
//! and a picture
//! over the budget is reduced while it is decoded, by the decoders of [`reduce`],
//! which never hold it at its full size (ADR 0050). Such a picture is decoded as its
//! file is read, so the file is never in memory; a file that is read whole has at
//! most `MAX_SOURCE_BYTES`. What has no bounded decode is refused before a pixel is
//! decoded. A refusal and a failed decode look the same to the view: the picture
//! could not be displayed.
//!
//! A picture small enough to share one of GPUI's texture pages gets a border of its
//! own edge pixels before it becomes a texture ([`Decoded::border`]): GPUI samples a
//! page with linear filtering and leaves no gap between the textures on it, so
//! without the border the edge of an enlarged picture is mixed with whatever lies
//! beside it on the page.
//!
//! [`Originals`] holds the picture of one source. Another source drops it, and the
//! answer to a load that was started for a source that is no longer shown is dropped
//! by its generation. A dropped picture's texture is taken out of the window's atlas
//! with the next frame ([`Originals::release_textures`]); GPUI itself never frees an
//! image texture.
//!
//! One load runs at a time. A decode of GPUI's that a background thread has begun
//! cannot be stopped, so a source that is shown while one runs waits for it to end;
//! the running load gives up before its next step (reading the file, decoding it)
//! once its source is no longer shown, and the sources passed in between are never
//! read. A reduced decode, which may take many seconds, gives up at its next read or
//! row and frees what it held. Holding an arrow key over large pictures therefore
//! holds the bytes and the pixels of one picture, not of one per background thread.
//!
//! A read cannot be stopped either, and unlike a decode it may never end: a file on a
//! mount that stopped answering blocks its thread for as long as the mount is silent.
//! Such a read must not keep every later picture waiting. The read of a source that is
//! no longer shown is therefore given up once it has run for [`READ_DEADLINE`]: it is
//! left to return on its thread, where its bytes are dropped, and the shown source is
//! loaded. The read of the shown source itself is waited for as long as it is shown,
//! as a webview waits for its image; the stage shows a spinner meanwhile. Reads that
//! were given up still hold a background thread and their bytes each (or, for a
//! picture that is decoded as it is read, the reduced pixels it has so far), so their
//! number is bounded ([`reads_allowed`]): beyond it the shown source waits until one
//! of them has returned.
//!
//! A decoder runs on a file of any content. A panic inside a read or a decode is
//! caught where the load hands it to the background executor ([`Guarded`],
//! [`guarded`]) and counts as a failed decode: GPUI's worker threads do not catch
//! one, the task of a panicked thread is dropped, and awaiting a dropped task
//! panics on the UI thread.

use std::{
    fs::File,
    future::Future,
    io::{Cursor, Read, Seek, SeekFrom},
    panic::{catch_unwind, AssertUnwindSafe},
    path::Path,
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    task::Poll,
    time::Duration,
};

use gpui::{
    App, AppContext as _, Context, FutureExt as _, Image, ImageFormat, RenderImage, SvgRenderer,
    Task, Window,
};
use media_tagger_client::{
    animation::{is_animated, Plays},
    lightbox::{
        decode_plan, edge_border, file_plan, gif_plan, sniff_format, webp_frame_count,
        with_edge_border, DecodeBudget, DecodePlan, FileLimits, FilePlan, LoadState, MediaSource,
        PictureFormat, HEAD_BYTES,
    },
};

pub mod animation;
pub mod reduce;

use reduce::{Bitmap, Reduced};

/// A decoded picture.
pub type Picture = Arc<RenderImage>;

/// The picture of a source as the stage shows it.
pub struct Decoded {
    /// The texture: the decoded pixels, with `border` more pixels around them.
    pub picture: Picture,
    /// The size of the picture in its file, as it is oriented. A picture over the
    /// budget is decoded smaller than this; the viewer lays it out at this size all
    /// the same, so the fit, the zoom and the pan are those of the real picture.
    pub natural: (u32, u32),
    /// How many pixels of repeated edge lie around the picture in the texture
    /// (`media_tagger_client::lightbox::edge_border`): the stage lays the texture
    /// out so that they fall outside the picture's rectangle.
    pub border: u32,
    /// The file is an animation (a GIF, an animated WebP or APNG): the picture is
    /// its first frame, and the stage plays the rest (`crate::animations`).
    pub animated: bool,
}

impl Decoded {
    /// The pixels of the picture itself, without the border.
    pub fn pixel_size(&self) -> Option<(u32, u32)> {
        let (width, height) = pixel_size(&self.picture)?;
        Some((
            width.checked_sub(2 * self.border)?,
            height.checked_sub(2 * self.border)?,
        ))
    }
}

/// What a read hands over.
pub enum Loaded {
    /// The bytes of the file, to be decoded.
    Bytes(Vec<u8>),
    /// A picture that was decoded as its file was read.
    Reduced(Reduced),
}

impl From<Vec<u8>> for Loaded {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}

/// How long the read of a source that is no longer shown may keep the next source
/// waiting. A read that has run this long is checked again after every such span.
pub const READ_DEADLINE: Duration = Duration::from_secs(10);

/// The most reads that run at once: the one of the load that runs and those that were
/// given up and have not returned. Each holds a background thread and at most the
/// bytes of its file (`MAX_SOURCE_BYTES`).
pub const MAX_READS: usize = 3;

/// How many reads may run at once on a background executor of `threads` threads: one
/// thread stays free for everything else the executor does (thumbnails, timers), and
/// never more than [`MAX_READS`]. With two threads no read is given up.
pub fn reads_allowed(threads: usize) -> usize {
    threads.saturating_sub(1).clamp(1, MAX_READS)
}

/// Asked by a read before each of its steps: whether its bytes are still waited for.
pub type Wanted = Box<dyn Fn() -> bool + Send>;
/// The file of a source on its way, on the background executor. `None`: there is
/// nothing to decode.
pub type Reading = Pin<Box<dyn Future<Output = Option<Loaded>> + Send>>;
/// What reads the file of a source.
pub type Reader = Box<dyn Fn(MediaSource, Wanted) -> Reading>;

/// A read that ends with nothing when it panics: a picture that is decoded as it
/// is read is decoded inside the read. What the read held is dropped with it.
struct Guarded(Reading);

impl Future for Guarded {
    type Output = Option<Loaded>;

    fn poll(mut self: Pin<&mut Self>, context: &mut std::task::Context<'_>) -> Poll<Self::Output> {
        catch_unwind(AssertUnwindSafe(|| self.0.as_mut().poll(context)))
            .unwrap_or(Poll::Ready(None))
    }
}

/// Runs a decode; one that panics gives nothing, as one that fails. Nothing of a
/// decode outlives it but what it returns. The thumbnails' decode runs through it
/// as well (`crate::thumbs`).
pub(crate) fn guarded<T>(decode: impl FnOnce() -> Option<T>) -> Option<T> {
    catch_unwind(AssertUnwindSafe(decode)).ok().flatten()
}

pub struct Originals {
    source: Option<MediaSource>,
    state: LoadState,
    picture: Option<Picture>,
    /// The real size of the shown picture ([`Decoded::natural`]).
    natural: Option<(u32, u32)>,
    /// The border around the shown picture in its texture ([`Decoded::border`]).
    border: u32,
    /// The shown picture is the first frame of an animation ([`Decoded::animated`]).
    animated: bool,
    /// Counts the sources: a decode answers only the one it was started for.
    generation: u64,
    /// The generation again, for the load on the background thread to read: it gives
    /// up once this is no longer its own.
    shown: Arc<AtomicU64>,
    /// Dropped pictures whose textures are still in the atlas.
    retired: Vec<Picture>,
    /// The load that runs, of the shown source or of one that was shown before.
    load: Option<Task<()>>,
    loads_started: u64,
    reader: Reader,
    /// The reads that were given up and have not returned.
    abandoned: usize,
}

impl Default for Originals {
    fn default() -> Self {
        Self::new()
    }
}

impl Originals {
    pub fn new() -> Self {
        Self {
            source: None,
            state: LoadState::Loading,
            picture: None,
            natural: None,
            border: 0,
            animated: false,
            generation: 0,
            shown: Arc::new(AtomicU64::new(0)),
            retired: Vec::new(),
            load: None,
            loads_started: 0,
            reader: Box::new(read_file),
            abandoned: 0,
        }
    }

    /// Replaces what reads the files: a test's reader may never answer, as a file on
    /// a mount that stopped answering does.
    pub fn set_reader(&mut self, reader: Reader) {
        self.reader = reader;
    }

    /// The source shown now.
    pub fn source(&self) -> Option<&MediaSource> {
        self.source.as_ref()
    }

    /// How far the picture of the shown source is. A video has none and stays
    /// loading.
    pub fn state(&self) -> LoadState {
        self.state
    }

    /// Whether a load runs: of the shown source, or of one shown before whose read
    /// the shown one waits for. A video starts none.
    pub fn is_loading(&self) -> bool {
        self.load.is_some()
    }

    /// The decoded picture of the shown source.
    pub fn picture(&self) -> Option<&Picture> {
        self.picture.as_ref()
    }

    /// The real size of the shown picture, which the viewer lays out: the size in
    /// its file, as it is oriented. A reduced picture has fewer pixels
    /// ([`Self::pixel_size`]).
    pub fn size(&self) -> Option<(u32, u32)> {
        self.picture.as_ref().and(self.natural)
    }

    /// The pixel size of the decoded picture: smaller than [`Self::size`] for a
    /// picture over the decode budget. The border of its texture is not counted.
    pub fn pixel_size(&self) -> Option<(u32, u32)> {
        let (width, height) = pixel_size(self.picture.as_ref()?)?;
        Some((
            width.checked_sub(2 * self.border)?,
            height.checked_sub(2 * self.border)?,
        ))
    }

    /// How many pixels of repeated edge lie around the shown picture in its
    /// texture ([`Decoded::border`]).
    pub fn border(&self) -> u32 {
        self.border
    }

    /// Whether the shown picture is the first frame of an animation, which the stage
    /// plays from the source's file.
    pub fn is_animated(&self) -> bool {
        self.state == LoadState::Ready && self.animated
    }

    /// Dropped pictures whose textures wait for [`Self::release_textures`].
    pub fn retired_pictures(&self) -> usize {
        self.retired.len()
    }

    /// How many loads were handed to the background executor so far. A source that
    /// was replaced while another load ran is not among them.
    pub fn loads_started(&self) -> u64 {
        self.loads_started
    }

    /// How many reads were given up and have not returned yet.
    pub fn abandoned_reads(&self) -> usize {
        self.abandoned
    }

    /// Shows `source`: the picture of another source is dropped and, unless the new
    /// one is a video or nothing, its picture is read and decoded in the background,
    /// after the load that runs now, if one does ([`READ_DEADLINE`] bounds how long
    /// the read of that one is waited for). The same source again changes nothing,
    /// also after it failed.
    pub fn show(&mut self, source: Option<MediaSource>, cx: &mut Context<Self>) {
        if self.source == source {
            return;
        }
        self.generation += 1;
        self.shown.store(self.generation, Ordering::Relaxed);
        self.retired.extend(self.picture.take());
        self.natural = None;
        self.border = 0;
        self.animated = false;
        self.state = LoadState::Loading;
        self.source = source;
        cx.notify();
        self.start(cx);
    }

    /// Starts the load of the shown source if it still waits for one, unless a load
    /// runs or the reads that were given up leave no room for another: the running
    /// load starts it when it has ended ([`Self::loaded`]) or its read was given up
    /// ([`Self::give_up`]), a given-up read when it has returned.
    fn start(&mut self, cx: &mut Context<Self>) {
        if self.load.is_some() || self.state != LoadState::Loading {
            return;
        }
        let Some(source) = self.source.clone() else {
            return;
        };
        if source.kind.is_video() {
            return;
        }
        if self.abandoned >= reads_allowed(cx.background_executor().num_cpus()) {
            return;
        }
        let generation = self.generation;
        let renderer = cx.svg_renderer();
        let wanted = {
            let shown = self.shown.clone();
            move || shown.load(Ordering::Relaxed) == generation
        };
        let mut read =
            cx.background_spawn(Guarded((self.reader)(source, Box::new(wanted.clone()))));
        self.loads_started += 1;
        self.load = Some(cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let bytes = loop {
                let outcome = (&mut read).with_timeout(READ_DEADLINE, &executor).await;
                match outcome {
                    Ok(bytes) => break bytes,
                    // The picture is still waited for, and nothing else for its turn.
                    Err(_) if wanted() => {}
                    Err(_) => {
                        this.update(cx, |originals, cx| originals.give_up(read, cx))
                            .ok();
                        return;
                    }
                }
            };
            let picture = match bytes {
                Some(loaded) if wanted() => {
                    let wanted = wanted.clone();
                    executor
                        .spawn(async move {
                            guarded(|| decode(loaded, &DecodeBudget::LIGHTBOX, &wanted, renderer))
                        })
                        .await
                }
                _ => None,
            };
            this.update(cx, |originals, cx| {
                originals.loaded(generation, picture, cx)
            })
            .ok();
        }));
    }

    /// The read of a source that is no longer shown has run for [`READ_DEADLINE`]
    /// and has not returned: the shown source no longer waits for it. The read
    /// cannot be stopped; it is counted until it returns, and its bytes are dropped
    /// then.
    fn give_up(&mut self, read: Task<Option<Loaded>>, cx: &mut Context<Self>) {
        self.load = None;
        self.abandoned += 1;
        cx.spawn(async move |this, cx| {
            drop(read.await);
            this.update(cx, |originals, cx| {
                originals.abandoned -= 1;
                // A source that found no room for its read has waited for this one.
                originals.start(cx);
            })
            .ok();
        })
        .detach();
        self.start(cx);
    }

    fn loaded(&mut self, generation: u64, decoded: Option<Decoded>, cx: &mut Context<Self>) {
        self.load = None;
        if generation != self.generation {
            // The answer of a source that is no longer shown; its picture was never
            // drawn, so it has no texture. The shown source has waited for it.
            self.start(cx);
            return;
        }
        self.state = if decoded.is_some() {
            LoadState::Ready
        } else {
            LoadState::Failed
        };
        self.natural = decoded.as_ref().map(|decoded| decoded.natural);
        self.border = decoded.as_ref().map_or(0, |decoded| decoded.border);
        self.animated = decoded.as_ref().is_some_and(|decoded| decoded.animated);
        self.picture = decoded.map(|decoded| decoded.picture);
        cx.notify();
    }

    /// The window could not draw the picture (its GPU takes no texture of that
    /// size): it counts as failed.
    pub fn draw_failed(&mut self, cx: &mut Context<Self>) {
        if self.state == LoadState::Ready {
            self.retired.extend(self.picture.take());
            self.natural = None;
            self.border = 0;
            self.animated = false;
            self.state = LoadState::Failed;
            cx.notify();
        }
    }

    /// Takes the textures of dropped pictures out of the sprite atlas. Call it with
    /// the window being drawn, before the stage is built.
    pub fn release_textures(&mut self, window: &mut Window, cx: &mut App) {
        for picture in self.retired.drain(..) {
            cx.drop_image(picture, Some(window));
        }
    }
}

/// Loads the file of `source` with `std::fs`, on the thread that polls the future.
/// `None`: there is no regular file to read, it is over what may be read or
/// decoded, or the source is no longer `wanted`.
fn read_file(source: MediaSource, wanted: Wanted) -> Reading {
    Box::pin(async move {
        load_file(
            Path::new(&source.path),
            &DecodeBudget::LIGHTBOX,
            &FileLimits::LIGHTBOX,
            &wanted,
        )
    })
}

/// Opens the regular file at `path` and tells its length. `wanted` is asked before
/// each call that may block.
///
/// The indexer lists regular files only, but the path may name something else by the
/// time it is shown. A link is followed, as the webview's asset protocol follows it,
/// and what it leads to has to be a regular file: a device or a pipe has no length to
/// refuse and no end to read up to. The path is asked first, because opening a pipe
/// waits for its writer, and what was opened is asked again.
fn open_regular(path: &Path, wanted: &dyn Fn() -> bool) -> Option<(File, u64)> {
    if !wanted() || !std::fs::metadata(path).ok()?.is_file() || !wanted() {
        return None;
    }
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    metadata.is_file().then_some((file, metadata.len()))
}

/// Loads the regular file at `path` as its first bytes say
/// (`media_tagger_client::lightbox::file_plan`): read into memory if it has at most
/// `limits.read` bytes, or decoded as it is read, reduced to `budget`, when the
/// picture is over the budget or the file too large to read and its format can be
/// decoded in rows.
pub fn load_file(
    path: &Path,
    budget: &DecodeBudget,
    limits: &FileLimits,
    wanted: &dyn Fn() -> bool,
) -> Option<Loaded> {
    let (mut file, length) = open_regular(path, wanted)?;
    let mut head = Vec::new();
    (&mut file)
        .take(HEAD_BYTES as u64)
        .read_to_end(&mut head)
        .ok()?;
    if !wanted() {
        return None;
    }
    match file_plan(&head, length, budget, limits) {
        FilePlan::Refused(_) => None,
        FilePlan::Read => {
            read_bounded_after_head(head, file, length, limits.read).map(Loaded::Bytes)
        }
        FilePlan::Stream(_) => {
            file.seek(SeekFrom::Start(0)).ok()?;
            reduce::reduce(sniff_format(&head)?, file, budget, wanted).map(Loaded::Reduced)
        }
    }
}

/// Finishes reading `reader` into the already-read `head` buffer without seeking back
/// to byte 0, enforcing `limit` against actual bytes read (guarding growing or `/proc`
/// files).
fn read_bounded_after_head(
    mut head: Vec<u8>,
    reader: impl Read,
    length: u64,
    limit: u64,
) -> Option<Vec<u8>> {
    if length > limit || head.len() as u64 > limit {
        return None;
    }
    let remaining_hint = usize::try_from(length).ok()?.saturating_sub(head.len());
    head.try_reserve_exact(remaining_hint).ok()?;
    let max_more = limit.saturating_sub(head.len() as u64).saturating_add(1);
    reader.take(max_more).read_to_end(&mut head).ok()?;
    (head.len() as u64 <= limit).then_some(head)
}

#[cfg(test)]
fn read_bounded(reader: impl Read, length: u64, limit: u64) -> Option<Vec<u8>> {
    read_bounded_after_head(Vec::new(), reader, length, limit)
}

fn pixel_size(picture: &Picture) -> Option<(u32, u32)> {
    let size = picture.size(0);
    let width = u32::try_from(size.width.0)
        .ok()
        .filter(|width| *width > 0)?;
    let height = u32::try_from(size.height.0)
        .ok()
        .filter(|height| *height > 0)?;
    Some((width, height))
}

/// The texture of decoded pixels.
fn picture_of(bitmap: Bitmap) -> Option<Picture> {
    let buffer = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Makes the picture the stage shows of what a read handed over, within `budget`:
/// an animation (a GIF, an animated WebP or APNG) as its first frame, which the stage
/// then plays (`crate::animations`, epic E20), and a picture over the budget
/// reduced, if its format and coding have a decode that does not hold all of it
/// (`media_tagger_client::lightbox::decode_plan`, `gif_plan`). `wanted` stops a
/// reduced decode early.
///
/// The sizes the plan is made of are those the decoder that would decode the bytes
/// whole reads from them ([`reduce::declared`]), the first frame of a GIF included:
/// the decoders allocate by their own reading of a file, before they have read a
/// pixel of it.
pub fn decode(
    loaded: Loaded,
    budget: &DecodeBudget,
    wanted: &dyn Fn() -> bool,
    renderer: SvgRenderer,
) -> Option<Decoded> {
    let bytes = match loaded {
        Loaded::Bytes(bytes) => bytes,
        Loaded::Reduced(reduced) => return decoded_reduced(reduced),
    };
    let format = sniff_format(&bytes)?;
    let declared = reduce::declared(format, &bytes)?;
    let plan = match declared.first_frame {
        Some(frame) => gif_plan(declared.size, frame, budget),
        None => {
            let frames = match format {
                PictureFormat::Webp => webp_frame_count(&bytes),
                _ => 1,
            };
            decode_plan(format, Some(declared.size), frames, budget)
        }
    };
    let animated = match format {
        PictureFormat::Gif => true,
        PictureFormat::Webp | PictureFormat::Png => is_animated(&bytes),
        PictureFormat::Jpeg | PictureFormat::Bmp => false,
    };
    let format = match plan {
        DecodePlan::Refused(_) => return None,
        DecodePlan::Reduce(_) => {
            return decoded_reduced(reduce::reduce(format, Cursor::new(bytes), budget, wanted)?);
        }
        // The first frame of an animation is all the originals hold of it: the
        // stage plays the rest from the file a frame at a time.
        DecodePlan::Whole | DecodePlan::FirstFrame if format == PictureFormat::Gif => {
            // The file is shared with the decoders, never copied: it may be as large
            // as what is read whole.
            let bytes = Shared(Arc::new(bytes));
            return match first_frame(&bytes, format, declared.size) {
                Some(decoded) => Some(decoded),
                // A canvas the animation decoder does not take is shown as the
                // first frame of the reduced decode.
                None => {
                    decoded_reduced(reduce::reduce(format, Cursor::new(bytes), budget, wanted)?)
                }
            };
        }
        DecodePlan::FirstFrame => {
            let bitmap = reduce::webp_first_frame(&bytes, budget)?;
            let natural = (bitmap.width, bitmap.height);
            let mut decoded = decoded_bitmap(bitmap, natural)?;
            decoded.animated = animated;
            return Some(decoded);
        }
        DecodePlan::Whole if animated && format == PictureFormat::Webp => {
            let bitmap = reduce::webp_first_frame(&bytes, budget)?;
            let natural = (bitmap.width, bitmap.height);
            let mut decoded = decoded_bitmap(bitmap, natural)?;
            decoded.animated = true;
            return Some(decoded);
        }
        DecodePlan::Whole if format == PictureFormat::Jpeg => {
            if let Some(reduced) = reduce::decode_whole_jpeg(&bytes) {
                return decoded_reduced(reduced);
            }
            ImageFormat::Jpeg
        }
        DecodePlan::Whole => match format {
            PictureFormat::Gif => ImageFormat::Gif,
            PictureFormat::Png => ImageFormat::Png,
            PictureFormat::Jpeg => ImageFormat::Jpeg,
            PictureFormat::Webp => ImageFormat::Webp,
            PictureFormat::Bmp => ImageFormat::Bmp,
        },
    };
    let picture = Image::from_bytes(format, bytes)
        .to_image_data(renderer)
        .ok()?;
    let natural = pixel_size(&picture)?;
    // A picture of one frame that may share a texture page gets its border directly
    // from the decoded frame bytes without an extra `.to_vec()` copy.
    if picture.frame_count() == 1 {
        let border = edge_border(natural.0, natural.1);
        if border > 0 {
            let bordered = Bitmap {
                bgra: with_edge_border(picture.as_bytes(0)?, natural.0, natural.1)?,
                width: natural.0 + 2 * border,
                height: natural.1 + 2 * border,
            };
            return Some(Decoded {
                picture: picture_of(bordered)?,
                natural,
                border,
                animated,
            });
        }
    }
    Some(Decoded {
        picture,
        natural,
        border: 0,
        animated,
    })
}

/// The first frame of the animation `bytes` hold, at the size of its canvas, as the
/// animation decoder composes it (`animation::FrameSource`). `None` when that
/// decoder does not take the file.
fn first_frame(bytes: &Shared, format: PictureFormat, canvas: (u32, u32)) -> Option<Decoded> {
    let mut source = animation::FrameSource::from_reader(
        Cursor::new(bytes.clone()),
        format,
        Plays::Times(1),
        canvas,
        animation::Fit::Contain,
    )?;
    let natural = source.info().canvas;
    match source.decode_next() {
        animation::Step::Frame(frame) => Some(Decoded {
            picture: picture_of(frame.bitmap)?,
            natural,
            border: frame.border,
            animated: true,
        }),
        _ => None,
    }
}

/// The bytes of a file read whole, read by more than one decoder without a copy.
#[derive(Clone)]
struct Shared(Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

fn decoded_reduced(reduced: Reduced) -> Option<Decoded> {
    decoded_bitmap(reduced.bitmap, reduced.natural)
}

/// The texture of `bitmap`, with the border a picture of its size gets.
fn decoded_bitmap(bitmap: Bitmap, natural: (u32, u32)) -> Option<Decoded> {
    if bitmap.width == 0 || bitmap.height == 0 {
        return None;
    }
    let border = edge_border(bitmap.width, bitmap.height);
    let bitmap = if border == 0 {
        bitmap
    } else {
        Bitmap {
            bgra: with_edge_border(&bitmap.bgra, bitmap.width, bitmap.height)?,
            width: bitmap.width + 2 * border,
            height: bitmap.height + 2 * border,
        }
    };
    Some(Decoded {
        picture: picture_of(bitmap)?,
        natural,
        border,
        animated: false,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        io::Read,
        process::Command,
        sync::{
            atomic::{AtomicU64, Ordering},
            mpsc, Arc,
        },
        time::Duration,
    };

    use super::{guarded, open_regular, read_bounded};

    /// The file at `path` if it is a regular one of at most `limit` bytes.
    fn read_within(
        path: &std::path::Path,
        limit: u64,
        wanted: &dyn Fn() -> bool,
    ) -> Option<Vec<u8>> {
        let (file, length) = open_regular(path, wanted)?;
        read_bounded(file, length, limit)
    }

    const WANTED: &dyn Fn() -> bool = &|| true;

    #[test]
    fn a_file_within_the_budget_is_read_and_a_larger_one_is_not() {
        let media = tempfile::tempdir().unwrap();
        let path = media.path().join("picture.jpg");
        std::fs::write(&path, [7u8; 16]).unwrap();

        assert_eq!(read_within(&path, 16, WANTED), Some(vec![7u8; 16]));
        assert_eq!(read_within(&path, 15, WANTED), None);
        assert_eq!(read_within(&path, 16, &|| false), None, "no longer wanted");
        assert_eq!(
            read_within(&media.path().join("gone.jpg"), 16, WANTED),
            None
        );
    }

    /// The path of an indexed picture names something else by now. A device has no
    /// length to refuse (`/dev/null` stands for `/dev/zero`, which has no end
    /// either) and a pipe without a writer is never opened.
    #[test]
    fn only_a_regular_file_is_read() {
        let media = tempfile::tempdir().unwrap();
        let picture = media.path().join("picture.jpg");
        std::fs::write(&picture, [7u8; 16]).unwrap();

        let linked = media.path().join("linked.jpg");
        std::os::unix::fs::symlink(&picture, &linked).unwrap();
        assert_eq!(
            read_within(&linked, 16, WANTED),
            Some(vec![7u8; 16]),
            "a link to a regular file is followed"
        );

        let device = media.path().join("device.jpg");
        std::os::unix::fs::symlink("/dev/null", &device).unwrap();
        assert_eq!(read_within(&device, 16, WANTED), None);

        let directory = media.path().join("directory.jpg");
        std::fs::create_dir(&directory).unwrap();
        assert_eq!(read_within(&directory, 16, WANTED), None);

        let pipe = media.path().join("pipe.jpg");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success(), "mkfifo made the pipe");
        // On its own thread: an open of the pipe would wait for a writer for good.
        let (answer, answered) = mpsc::channel();
        std::thread::spawn(move || answer.send(read_within(&pipe, 16, &|| true)));
        assert_eq!(
            answered
                .recv_timeout(Duration::from_secs(10))
                .expect("the pipe is refused without being opened"),
            None
        );
    }

    /// A decoder that panics on what a file holds gives no picture, as one that
    /// returns its error. (The panic's message is printed by the test harness.)
    #[test]
    fn a_decode_that_panics_gives_nothing() {
        assert_eq!(guarded(|| Some(7)), Some(7));
        assert_eq!(guarded(|| None::<u8>), None);
        let pixels = [0u8; 4];
        let beyond = std::hint::black_box(8);
        assert_eq!(guarded(|| Some(pixels[beyond..].len())), None);
    }

    /// Hands out `left` bytes and counts those that were taken.
    struct Source {
        left: u64,
        taken: Arc<AtomicU64>,
    }

    impl Read for Source {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let count = (buffer.len() as u64).min(self.left);
            buffer[..count as usize].fill(7);
            self.left -= count;
            self.taken.fetch_add(count, Ordering::Relaxed);
            Ok(count as usize)
        }
    }

    #[test]
    fn no_more_than_the_budget_is_read_whatever_length_the_file_reports() {
        let source = |left| {
            let taken = Arc::new(AtomicU64::new(0));
            (
                Source {
                    left,
                    taken: taken.clone(),
                },
                taken,
            )
        };

        // It says it is empty and holds a mebibyte.
        let (reader, taken) = source(1024 * 1024);
        assert_eq!(read_bounded(reader, 0, 16), None);
        assert_eq!(
            taken.load(Ordering::Relaxed),
            17,
            "one byte past the budget"
        );

        // It holds exactly the budget, whatever it said.
        let (reader, _) = source(16);
        assert_eq!(read_bounded(reader, 0, 16), Some(vec![7u8; 16]));

        // It says it is over the budget: nothing is read.
        let (reader, taken) = source(1024);
        assert_eq!(read_bounded(reader, 17, 16), None);
        assert_eq!(taken.load(Ordering::Relaxed), 0);
    }
}
