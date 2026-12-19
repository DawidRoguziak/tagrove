//! Thumbnails for the gallery's tiles: the client's thumbnail pipeline and tile demand
//! on the UI thread, decoding on GPUI's background executor, and the bounded cache of
//! decoded pictures with their textures.
//!
//! [`Thumbnails`] is an entity the [`Runtime`](crate::runtime::Runtime) owns, so the
//! pictures survive a visit to the settings page. The grid tells it the tiles it
//! renders ([`Thumbnails::sync`]) and reads a picture or a loading state per tile; the
//! order board of the bulk dock, the video placeholder of the lightbox and the
//! duplicate resolver of the settings page add theirs ([`Thumbnails::sync_board`],
//! [`Thumbnails::sync_poster`], [`Thumbnails::sync_resolver`]).
//! What happens in between never runs on the UI thread:
//!
//! - requests go to the backend through the pipeline's
//!   [`ThumbnailFetcher`] on the application's executor;
//! - the JPEG bytes of an answer are decoded on GPUI's background executor;
//! - only the bookkeeping (demand, cache, events) runs here, woken like the runtime.
//!
//! A decode that panics on the bytes it was given is caught where it is handed to the
//! background executor ([`guarded`], the guard of the lightbox's originals) and counts
//! as a failed decode, so the tile shows what it shows for bytes that are no picture.
//! GPUI's worker threads do not catch a panic: the task of a panicked thread is
//! dropped, and awaiting a dropped task panics on the UI thread.
//!
//! A decoded picture is held twice: its pixels in the [`PictureCache`] and, once
//! drawn, a texture in the window's sprite atlas. The cache is bounded in bytes, and
//! every picture it drops is taken out of the atlas as well
//! ([`Thumbnails::release_textures`]); GPUI itself never frees an image texture.

use std::sync::{Arc, Mutex};

use gpui::{App, AppContext as _, Context, Image, ImageFormat, RenderImage, SvgRenderer, Task};
use media_tagger_client::{
    backend::{Backend, ThumbnailImage},
    exec::Executor,
    gallery::{PictureCache, ThumbnailDemand, TileRequest, TileThumbnail, PICTURE_CACHE_BUDGET},
    lightbox::with_edge_border,
    model::Driver,
    thumbs::{ThumbnailEvent, ThumbnailFetcher, ThumbnailInput, ThumbnailKey, ThumbnailPipeline},
};
use media_tagger_core::models::TAG_ICON_SIZE;

use crate::{media::guarded, runtime::WakeSignal};

/// A decoded thumbnail.
pub type Picture = Arc<RenderImage>;

/// What decodes the bytes of a thumbnail into a picture and its size in bytes, on a
/// background thread. `None`: the bytes are no picture.
pub type Decoder = Arc<dyn Fn(Vec<u8>, SvgRenderer) -> Option<(Picture, usize)> + Send + Sync>;

/// What a tile draws for its thumbnail.
#[derive(Clone)]
pub enum TilePicture {
    Ready(Picture),
    /// A request or a decode is on its way: the delayed spinner.
    Loading,
    /// Nothing to show: the load failed, a cached-only request missed, or the tile is
    /// not in range.
    Empty,
}

/// One thumbnail whose background decode finished, queued for the next [`Thumbnails::pump`].
struct DecodedThumb {
    key: ThumbnailKey,
    picture: Option<(Picture, usize)>,
    current: bool,
    generation: u64,
}

pub struct Thumbnails {
    driver: Driver<ThumbnailPipeline, ThumbnailFetcher>,
    demand: ThumbnailDemand,
    pictures: PictureCache<Picture>,
    /// The tiles of the last sync and its pause flag; an event that changes what a
    /// tile asks for syncs them again.
    tiles: Vec<TileRequest>,
    paused: bool,
    /// The tiles of the order board of the bulk dock, which shows selected assets
    /// wherever the grid is scrolled.
    board: Vec<TileRequest>,
    /// The poster of the lightbox's video placeholder, which shows the selected asset
    /// wherever the grid is scrolled.
    poster: Vec<TileRequest>,
    /// The previews of the duplicate resolver, which shows files wherever the grid is
    /// scrolled, and while the gallery is not shown at all.
    resolver: Vec<TileRequest>,
    /// Pictures the cache dropped whose textures are still in the atlas.
    retired: Vec<Picture>,
    decoding: usize,
    /// Finished decodes waiting to be applied in one coalesced [`Self::pump`] batch.
    completed_decodes: Arc<Mutex<Vec<DecodedThumb>>>,
    /// Wakes the foreground pump task for both pipeline replies and finished decodes.
    wake: WakeSignal,
    /// Bumped by [`Thumbnails::flush`]: a decode that started before it is stale.
    generation: u64,
    decoder: Decoder,
    _pump: Task<()>,
}

impl Thumbnails {
    pub fn new(
        backend: Arc<dyn Backend>,
        executor: Arc<dyn Executor>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_budget(backend, executor, PICTURE_CACHE_BUDGET, cx)
    }

    /// Thumbnails whose cache keeps at most `budget` bytes of pictures outside the
    /// rendered range.
    pub fn with_budget(
        backend: Arc<dyn Backend>,
        executor: Arc<dyn Executor>,
        budget: usize,
        cx: &mut Context<Self>,
    ) -> Self {
        let signal = WakeSignal::new();
        let wake = signal.clone();
        let driver_wake = signal.clone();
        let driver = Driver::with_wake(
            ThumbnailPipeline::new(),
            ThumbnailFetcher::new(backend),
            executor,
            move || driver_wake.raise(),
        );
        let pump = cx.spawn(async move |this, cx| loop {
            signal.wait().await;
            if this
                .update(cx, |thumbnails, cx| thumbnails.pump(cx))
                .is_err()
            {
                break;
            }
        });
        Self {
            driver,
            demand: ThumbnailDemand::new(),
            pictures: PictureCache::new(budget),
            tiles: Vec::new(),
            paused: false,
            board: Vec::new(),
            poster: Vec::new(),
            resolver: Vec::new(),
            retired: Vec::new(),
            decoding: 0,
            completed_decodes: Arc::new(Mutex::new(Vec::new())),
            wake,
            generation: 0,
            decoder: Arc::new(decode_picture),
            _pump: pump,
        }
    }

    /// Replaces what decodes the thumbnails: a test's decoder may panic, as a decoder
    /// does on bytes it was not written for.
    pub fn set_decoder(&mut self, decoder: Decoder) {
        self.decoder = decoder;
    }

    /// The tiles the grid renders now and whether fast scrolling paused demand. Tiles
    /// that left the range give up their requests; their pictures stay cached within
    /// the budget.
    pub fn sync(&mut self, tiles: Vec<TileRequest>, paused: bool) {
        self.tiles = tiles;
        self.paused = paused;
        self.apply();
    }

    /// The tiles the order board of the bulk dock renders now; none when no board is
    /// shown. They are asked for next to the grid's tiles and keep their pictures
    /// while the board shows them.
    pub fn sync_board(&mut self, tiles: Vec<TileRequest>) {
        if self.board == tiles {
            return;
        }
        self.board = tiles;
        self.apply();
    }

    /// The thumbnail the lightbox shows as the poster of a video; none when it shows
    /// no placeholder. It is asked for next to the grid's tiles and kept while it is
    /// shown.
    pub fn sync_poster(&mut self, tile: Option<TileRequest>) {
        let tiles: Vec<TileRequest> = tile.into_iter().collect();
        if self.poster == tiles {
            return;
        }
        self.poster = tiles;
        self.apply();
    }

    /// The previews the duplicate resolver renders now; none when it is closed. They
    /// are asked for next to the grid's tiles and keep their pictures while the
    /// resolver shows them.
    pub fn sync_resolver(&mut self, tiles: Vec<TileRequest>) {
        if self.resolver == tiles {
            return;
        }
        self.resolver = tiles;
        self.apply();
    }

    /// The thumbnail files behind the keys were replaced under the same version token
    /// (the re-render of video and GIF thumbnails): forgets every decoded picture, every
    /// pipeline entry and every demand, then asks again for the tiles in range. The
    /// pictures' textures leave the atlas at the next [`Self::release_textures`]. A decode
    /// that is still running ends in a dropped picture, and an answer of the old
    /// requests is ignored by its token. Lightbox originals are not thumbnails and stay.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.driver.handle(ThumbnailInput::Reset);
        self.driver.model_mut().take_events();
        self.demand = ThumbnailDemand::new();
        let dropped = self.pictures.clear();
        self.retired.extend(dropped);
        self.apply();
        cx.notify();
    }

    fn apply(&mut self) {
        let pictures = &self.pictures;
        let merged;
        let tiles = if self.board.is_empty() && self.poster.is_empty() && self.resolver.is_empty() {
            &self.tiles
        } else {
            // A tile several show is asked for once, as the grid asks for it.
            let mut all = self.tiles.clone();
            for tile in self.board.iter().chain(&self.poster).chain(&self.resolver) {
                if !all.iter().any(|other| other.key == tile.key) {
                    all.push(tile.clone());
                }
            }
            merged = all;
            &merged
        };
        let inputs = self
            .demand
            .sync(tiles, self.paused, |key| pictures.contains(key));
        for input in inputs {
            self.driver.handle(input);
        }
        let dropped = self.pictures.pin(self.demand.keys().cloned());
        self.retired.extend(dropped);
    }

    /// What the tile of `key` draws.
    pub fn picture(&self, key: &ThumbnailKey) -> TilePicture {
        if let Some(picture) = self.pictures.peek(key) {
            return TilePicture::Ready(picture.clone());
        }
        match self.demand.status(key) {
            TileThumbnail::Loading => TilePicture::Loading,
            TileThumbnail::Idle | TileThumbnail::Missing => TilePicture::Empty,
        }
    }

    /// Whether the bulk dock's order board currently asks for any thumbnail.
    pub fn has_board_demand(&self) -> bool {
        !self.board.is_empty()
    }

    /// Whether the lightbox currently asks for a video poster thumbnail.
    pub fn has_poster_demand(&self) -> bool {
        !self.poster.is_empty()
    }

    /// Applies every answer and every finished decode that is waiting, starting the
    /// decode of each newly arrived picture and coalescing notifications into at most
    /// one `cx.notify()` per batch. Returns how many pipeline answers were applied.
    pub fn pump(&mut self, cx: &mut Context<Self>) -> usize {
        let applied = self.driver.pump();
        let mut demand_changed = false;
        for event in self.driver.model_mut().take_events() {
            demand_changed |= self.demand.on_event(&event);
            if let ThumbnailEvent::Ready {
                key,
                image,
                current,
            } = event
            {
                // A tile that left the range in the meantime has no use for it.
                if self.demand.wants(&key) {
                    self.decode(key, image, current, cx);
                }
            }
        }
        if demand_changed {
            // A cached-only miss may now ask for a render.
            self.apply();
        }
        let finished = {
            let mut queue = self
                .completed_decodes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            std::mem::take(&mut *queue)
        };
        let decodes_applied = !finished.is_empty();
        for item in finished {
            self.apply_decoded(item);
        }
        if demand_changed || decodes_applied {
            cx.notify();
        }
        applied
    }

    fn decode(
        &mut self,
        key: ThumbnailKey,
        image: ThumbnailImage,
        current: bool,
        cx: &mut Context<Self>,
    ) {
        let renderer = cx.svg_renderer();
        let decoder = self.decoder.clone();
        let generation = self.generation;
        let completed = Arc::clone(&self.completed_decodes);
        let wake = self.wake.clone();
        self.decoding += 1;
        // A panic of the decoder ends here as a failed decode; the result is queued
        // and drained in one coalesced foreground `pump` instead of notifying per tile.
        cx.background_spawn(async move {
            let picture = guarded(|| decoder(image.bytes, renderer));
            completed
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(DecodedThumb {
                    key,
                    picture,
                    current,
                    generation,
                });
            wake.raise();
        })
        .detach();
    }

    fn apply_decoded(&mut self, item: DecodedThumb) {
        self.decoding = self.decoding.saturating_sub(1);
        if item.generation != self.generation {
            // Decoded from a file that was replaced since: its tile asked again.
            return;
        }
        self.demand.decoded(&item.key, item.picture.is_some());
        if let Some((picture, bytes)) = item.picture {
            // Bytes of another source version than the one asked for are shown while
            // the tile is in range and never kept for a later showing.
            let dropped = self.pictures.insert(item.key, picture, bytes, item.current);
            self.retired.extend(dropped);
        }
    }

    /// Takes the textures of dropped pictures out of the sprite atlas of every
    /// window. Call it with the window being drawn, before its tiles are built.
    pub fn release_textures(&mut self, window: &mut gpui::Window, cx: &mut App) {
        for picture in self.retired.drain(..) {
            cx.drop_image(picture, Some(window));
        }
    }

    /// Bytes of decoded pictures held.
    pub fn cached_bytes(&self) -> usize {
        self.pictures.bytes()
    }

    pub fn cached_pictures(&self) -> usize {
        self.pictures.len()
    }

    /// The byte budget of pictures outside the rendered range.
    pub fn budget(&self) -> usize {
        self.pictures.budget()
    }

    /// Dropped pictures whose textures wait for [`Self::release_textures`].
    pub fn retired_pictures(&self) -> usize {
        self.retired.len()
    }

    /// Requests without an answer and pictures being decoded.
    pub fn pending(&self) -> usize {
        self.driver.model().in_flight() + self.decoding
    }

    /// Whether an answer or finished decode waits for the next [`Self::pump`].
    /// Reads only; the E2E control surface asks it (ADR 0053).
    pub fn has_waiting(&self) -> bool {
        self.driver.has_waiting()
            || !self
                .completed_decodes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .is_empty()
    }

    /// Tiles in range.
    pub fn tiles_in_range(&self) -> usize {
        self.demand.len()
    }
}

/// Decodes the JPEG bytes of a thumbnail into a picture and its size in bytes.
/// `None`: the bytes are no picture. Runs on a background thread.
pub fn decode_picture(bytes: Vec<u8>, renderer: SvgRenderer) -> Option<(Picture, usize)> {
    decode_picture_as(ImageFormat::Jpeg, bytes, renderer)
}

/// The pixels of repeated edge that the texture of a tag icon carries on every side
/// ([`decode_png_picture`]); a chip paints the picture inside them
/// ([`crate::ui::tag_chip::icon_element`]).
pub const TAG_ICON_BORDER: u32 = 1;

/// Decodes the PNG bytes of a tag's icon (the core stores a 32 px RGBA PNG) into a
/// picture and its size in bytes. `None`: the bytes are no picture, or their header
/// declares more than [`TAG_ICON_SIZE`] pixels a side (a restored backup is validated
/// for that, but the decoder does not trust the bytes to be what the core wrote: the
/// header is read before anything is decoded, so a 64 px icon of an earlier build is
/// refused too). Runs on a background thread.
///
/// The texture is the icon with [`TAG_ICON_BORDER`] pixel of its own edge pixels on
/// every side (ADR 0050): a chip draws an icon of at most 32 px at 14 to 24 px, which a
/// display at twice the scale or more shows enlarged, and an enlarged texture is mixed
/// with its neighbour on the shared atlas page. The size returned is that of the
/// texture.
pub fn decode_png_picture(bytes: Vec<u8>, renderer: SvgRenderer) -> Option<(Picture, usize)> {
    let (width, height) = png_dimensions(&bytes)?;
    if width == 0 || height == 0 || width > TAG_ICON_SIZE || height > TAG_ICON_SIZE {
        return None;
    }
    let (picture, _) = decode_picture_as(ImageFormat::Png, bytes, renderer)?;
    let size = picture.size(0);
    let (width, height) = (
        u32::try_from(size.width.0).ok()?,
        u32::try_from(size.height.0).ok()?,
    );
    let bordered = with_edge_border(picture.as_bytes(0)?, width, height)?;
    let bytes = bordered.len();
    let buffer = image::RgbaImage::from_raw(
        width + 2 * TAG_ICON_BORDER,
        height + 2 * TAG_ICON_BORDER,
        bordered,
    )?;
    Some((
        Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])),
        bytes,
    ))
}

/// The width and height the IHDR chunk of a PNG declares: the 8-byte signature, then
/// the chunk's length (4), its name (4), the width (4) and the height (4), big-endian.
fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let header = bytes.get(..24)?;
    if header[..8] != SIGNATURE || &header[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(header[20..24].try_into().ok()?);
    Some((width, height))
}

/// Decodes `bytes` of `format` into a picture and its size in bytes.
pub fn decode_picture_as(
    format: ImageFormat,
    bytes: Vec<u8>,
    renderer: SvgRenderer,
) -> Option<(Picture, usize)> {
    let picture = Image::from_bytes(format, bytes)
        .to_image_data(renderer)
        .ok()?;
    let size = picture.size(0);
    let bytes = usize::try_from(size.width.0).ok()? * usize::try_from(size.height.0).ok()? * 4;
    (bytes > 0).then_some((picture, bytes))
}
