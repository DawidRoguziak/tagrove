//! The pictures of tag icons: the PNG bytes the client's
//! [`TagIcons`](media_tagger_client::tag_icons::TagIcons) model holds, decoded off the UI
//! thread and kept as textures for the chips that draw them.
//!
//! [`TagIcons`] is an entity the [`Runtime`](crate::runtime::Runtime) owns, so the pictures
//! survive a visit to the settings page. A view that draws tag chips tells it which
//! icons it is about to draw ([`show`]) and then reads a picture per chip
//! ([`TagIcons::image`]):
//!
//! - an icon whose bytes the client has is decoded on GPUI's background executor
//!   through [`guarded`] (a decoder that panics counts as a failed decode, and the
//!   chip keeps its placeholder);
//! - an icon whose bytes the client has not is demanded of it **once**: the demand is
//!   remembered until the picture is dropped (or the icon is no longer wanted), so a
//!   view that draws every frame never asks every frame (a client model scans its
//!   queue for each demand, and asks the backend again for a tag whose fetch failed or
//!   was omitted). A failed fetch ([`TagIcons::fetch_failed`]) clears the mark after a
//!   delay ([`RETRY_DELAY`], doubled for each failure up to [`MAX_RETRY_DELAY`]), and
//!   the timer redraws the views that observe this entity, which demand once more (bytes
//!   that the client delivered meanwhile, by another fetch, are decoded at once and end
//!   the delay);
//! - only the first [`MAX_VISIBLE_ICONS`] icons of one call are looked at: a screen of
//!   chips that all carry icons must fit the client's byte-bounded cache of PNG bytes
//!   (4 MiB, so at least a few hundred icons of the 32 px the core stores), or every
//!   frame would evict what the previous one fetched. The chips beyond it keep their
//!   placeholder.
//!
//! A decoded picture is held as its pixels and, once drawn, as a texture in the sprite
//! atlas. The cache is bounded in bytes ([`DECODED_BUDGET`]), the least recently drawn
//! picture out first (drawing touches it, so a picture on screen is the last to go),
//! and a picture also goes when the client says its icon is no longer wanted
//! ([`TagIcons::release`], fed by the runtime from `take_released_tag_icons`: another
//! version, no icon, a reset; the retry marks of the icon go with it, and the client
//! releases an icon whose fetch failed when it stops being wanted). The client evicting the icon's *bytes* from its own
//! cache does not drop the picture: the two caches are bounded separately (an icon
//! that has no picture yet is demanded again, see [`TagIcons::bytes_evicted`]). When the
//! adapter evicts a picture itself, the icon is no longer demanded, so a later draw
//! demands the bytes again if the client has lost them. Every picture that goes is
//! taken out of the atlas with the next [`show`] ([`TagIcons::release_textures`]); GPUI
//! itself never frees an image texture. An icon bigger than the budget is refused (the
//! chip keeps its disc), as is one whose PNG declares more than
//! [`TAG_ICON_SIZE`] pixels a side ([`crate::thumbs::decode_png_picture`]; a 64 px icon
//! that an earlier build left in a profile is such a picture). A refused or undecodable
//! icon is remembered as failed until it is released, so no frame decodes it again.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use gpui::{App, AppContext as _, Context, Entity, Window};
use media_tagger_client::{runtime::RuntimeInput, tag_icons::TagIconsInput};

use crate::{
    media::guarded,
    runtime::Runtime,
    thumbs::{decode_png_picture, Decoder, Picture},
};

/// An icon: the tag's ID and the version of its icon.
pub type IconKey = (i64, i64);

/// The bytes of decoded icon pictures the cache keeps. The texture of a 32 px icon is
/// 34 px a side with its border of edge pixels (ADR 0050), 4,624 bytes, so this holds
/// about nine hundred: several times the [`MAX_VISIBLE_ICONS`] of a view and more than
/// the views that draw chips show at once, so a picture that is shown is never the
/// oldest and the cache does not decode what it evicted on every frame. (It was
/// 16 MiB for icons of 64 px, 16 KiB each.)
pub const DECODED_BUDGET: usize = 4 * 1024 * 1024;

/// The icons of one [`show`] that are looked at; see the module's text.
pub const MAX_VISIBLE_ICONS: usize = 192;

/// How long an icon whose fetch failed is left alone before a view demands it again.
pub const RETRY_DELAY: Duration = Duration::from_secs(2);

/// The longest of the retry delays, which double with each failure of the same icon.
pub const MAX_RETRY_DELAY: Duration = Duration::from_secs(32);

struct Entry {
    picture: Picture,
    bytes: usize,
    /// The tick of the last use; the key in `TagIcons::order`.
    used: u64,
}

pub struct TagIcons {
    images: HashMap<IconKey, Entry>,
    /// Use tick to key, oldest first.
    order: BTreeMap<u64, IconKey>,
    bytes: usize,
    tick: u64,
    budget: usize,
    /// Icons being decoded.
    decoding: HashSet<IconKey>,
    /// Icons whose bytes are no picture.
    failed: HashSet<IconKey>,
    /// Icons the client was asked for since their picture was last dropped.
    demanded: HashSet<IconKey>,
    /// Icons whose fetch failed, by how many times in a row.
    failures: HashMap<IconKey, u32>,
    /// Icons whose fetch failed and that wait for their retry delay.
    backoff: HashSet<IconKey>,
    /// Pictures that left the cache whose textures are still in the atlas.
    retired: Vec<Picture>,
    released_textures: usize,
    decoder: Decoder,
}

impl Default for TagIcons {
    fn default() -> Self {
        Self::new()
    }
}

impl TagIcons {
    pub fn new() -> Self {
        Self::with_budget(DECODED_BUDGET)
    }

    /// Icons whose cache keeps at most `budget` bytes of decoded pictures.
    pub fn with_budget(budget: usize) -> Self {
        Self {
            images: HashMap::new(),
            order: BTreeMap::new(),
            bytes: 0,
            tick: 0,
            budget,
            decoding: HashSet::new(),
            failed: HashSet::new(),
            demanded: HashSet::new(),
            failures: HashMap::new(),
            backoff: HashSet::new(),
            retired: Vec::new(),
            released_textures: 0,
            decoder: Arc::new(decode_png_picture),
        }
    }

    /// Changes the byte bound of the decoded pictures (for a test with a few small
    /// ones); the cache is cut to it at the next picture.
    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
    }

    /// How many textures were taken out of the sprite atlas so far.
    pub fn released_textures(&self) -> usize {
        self.released_textures
    }

    /// Replaces what decodes the PNG bytes: a test's decoder may panic, as a decoder
    /// does on bytes it was not written for.
    pub fn set_decoder(&mut self, decoder: Decoder) {
        self.decoder = decoder;
    }

    /// The picture of an icon, when it is decoded. Does not count as a use.
    pub fn image(&self, key: IconKey) -> Option<&Picture> {
        self.images.get(&key).map(|entry| &entry.picture)
    }

    /// The client says these icons are no longer wanted (another version, no icon, a
    /// reset): the pictures go, and a chip that draws the key again demands it afresh.
    pub fn release(&mut self, released: &[IconKey]) {
        for key in released {
            self.drop_entry(*key);
            self.decoding.remove(key);
            self.failed.remove(key);
            self.demanded.remove(key);
            self.failures.remove(key);
            self.backoff.remove(key);
        }
    }

    /// The client's cache evicted the bytes of these icons. A picture that is here or
    /// being decoded stays as it is. Without one the icon's demand was spent on bytes
    /// nobody looked at, so it is forgotten and the next draw asks again.
    pub fn bytes_evicted(&mut self, evicted: &[IconKey]) {
        for key in evicted {
            if !self.images.contains_key(key) && !self.decoding.contains(key) {
                self.demanded.remove(key);
            }
        }
    }

    /// The fetch of these icons failed in the client: each is demanded again by the
    /// first draw after its retry delay, and not before, however often a view draws.
    pub fn fetch_failed(&mut self, failed: &[IconKey], cx: &mut Context<Self>) {
        let mut wait = Duration::ZERO;
        let mut due = Vec::new();
        for &key in failed {
            // A picture that is here (the batch asked again for an icon whose picture
            // stayed) needs nothing.
            if self.images.contains_key(&key) {
                continue;
            }
            self.demanded.remove(&key);
            let count = self.failures.entry(key).or_insert(0);
            *count += 1;
            let delay = RETRY_DELAY
                .saturating_mul(1 << (*count - 1).min(8))
                .min(MAX_RETRY_DELAY);
            wait = wait.max(delay);
            self.backoff.insert(key);
            due.push((key, *count));
        }
        if due.is_empty() {
            return;
        }
        // One timer for the batch, as long as its longest delay.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |icons, cx| icons.retry_due(&due, cx)).ok();
        })
        .detach();
    }

    /// The retry delay ended: the next draw demands these icons again.
    fn retry_due(&mut self, due: &[(IconKey, u32)], cx: &mut Context<Self>) {
        let mut ready = false;
        for (key, failure) in due {
            // Another failure since (a longer delay is running) or a release: not this
            // timer's.
            if self.failures.get(key) == Some(failure) && self.backoff.remove(key) {
                ready = true;
            }
        }
        if ready {
            cx.notify();
        }
    }

    /// Icons being decoded: pending work of the E2E control surface (`tag-icons`, with
    /// the client's fetches). The retry delay of a failed fetch is rest, as a model's
    /// timer more than a second away is.
    pub fn pending(&self) -> usize {
        self.decoding.len()
    }

    /// Takes the textures of dropped pictures out of the sprite atlas of the window
    /// being drawn. [`show`] calls it before the chips are built.
    pub fn release_textures(&mut self, window: &mut Window, cx: &mut App) {
        for picture in self.retired.drain(..) {
            cx.drop_image(picture, Some(window));
            self.released_textures += 1;
        }
    }

    /// Bytes of decoded pictures held.
    pub fn cached_bytes(&self) -> usize {
        self.bytes
    }

    pub fn cached_images(&self) -> usize {
        self.images.len()
    }

    /// Pictures being decoded.
    pub fn decoding(&self) -> usize {
        self.decoding.len()
    }

    /// Dropped pictures whose textures wait for [`Self::release_textures`].
    pub fn retired_pictures(&self) -> usize {
        self.retired.len()
    }

    /// Icons the client was asked for and has not dropped since.
    pub fn demanded(&self) -> usize {
        self.demanded.len()
    }

    /// The icons the view is about to draw: marks the decoded ones used, starts the
    /// decode of those whose bytes the client has, and returns the tags whose bytes it
    /// has not and nobody asked for yet (for [`show`] to demand).
    fn want(
        &mut self,
        wants: &[IconKey],
        runtime: &Entity<Runtime>,
        cx: &mut Context<Self>,
    ) -> Vec<i64> {
        let mut ask = Vec::new();
        for &key in wants.iter().take(MAX_VISIBLE_ICONS) {
            if self.images.contains_key(&key) {
                self.touch(key);
            } else if self.decoding.contains(&key) || self.failed.contains(&key) {
                continue;
            } else if let Some(png) = runtime
                .read(cx)
                .model()
                .tag_icons()
                .bytes(key.0, key.1)
                .cloned()
            {
                // The bytes are here, whatever the retry delay says (another fetch
                // delivered them): what was asked for has arrived. The timer of the
                // failure finds no failure of its own and does nothing.
                self.demanded.remove(&key);
                self.failures.remove(&key);
                self.backoff.remove(&key);
                self.decode(key, png, cx);
            } else if self.backoff.contains(&key) {
                continue;
            } else if self.demanded.insert(key) {
                ask.push(key.0);
            }
        }
        ask
    }

    fn touch(&mut self, key: IconKey) {
        self.tick += 1;
        if let Some(entry) = self.images.get_mut(&key) {
            self.order.remove(&entry.used);
            entry.used = self.tick;
            self.order.insert(self.tick, key);
        }
    }

    fn drop_entry(&mut self, key: IconKey) {
        if let Some(entry) = self.images.remove(&key) {
            self.order.remove(&entry.used);
            self.bytes -= entry.bytes;
            self.retired.push(entry.picture);
        }
    }

    fn decode(&mut self, key: IconKey, png: Arc<[u8]>, cx: &mut Context<Self>) {
        self.decoding.insert(key);
        let renderer = cx.svg_renderer();
        let decoder = self.decoder.clone();
        // A panic of the decoder ends here as a failed decode, not in the task below.
        let decoded =
            cx.background_spawn(async move { guarded(|| decoder(png.to_vec(), renderer)) });
        cx.spawn(async move |this, cx| {
            let picture = decoded.await;
            this.update(cx, |icons, cx| icons.decoded(key, picture, cx))
                .ok();
        })
        .detach();
    }

    fn decoded(&mut self, key: IconKey, picture: Option<(Picture, usize)>, cx: &mut Context<Self>) {
        // The client dropped the bytes while they were decoded: nobody wants it.
        if !self.decoding.remove(&key) {
            self.retired.extend(picture.map(|(picture, _)| picture));
            return;
        }
        match picture {
            // A picture over the whole budget would stay as the one that is never
            // evicted: refused like an undecodable one.
            Some((picture, bytes)) if bytes > self.budget => {
                self.retired.push(picture);
                self.failed.insert(key);
            }
            Some((picture, bytes)) => {
                self.drop_entry(key);
                self.tick += 1;
                self.bytes += bytes;
                self.order.insert(self.tick, key);
                self.images.insert(
                    key,
                    Entry {
                        picture,
                        bytes,
                        used: self.tick,
                    },
                );
                // The picture just stored is the newest; the oldest ones make room.
                while self.bytes > self.budget {
                    let Some((_, oldest)) = self.order.pop_first() else {
                        break;
                    };
                    if let Some(entry) = self.images.remove(&oldest) {
                        self.bytes -= entry.bytes;
                        self.retired.push(entry.picture);
                        // The client may have lost the bytes meanwhile: a later draw of
                        // this icon demands them again.
                        self.demanded.remove(&oldest);
                    }
                }
            }
            None => {
                self.failed.insert(key);
            }
        }
        cx.notify();
    }
}

/// Tells the icons which pictures the view is about to draw. Call it from `render`
/// with the window being drawn, before the chips are built: it takes the textures of
/// dropped pictures out of the atlas, starts decodes and demands the missing bytes of
/// the client once (see the module's text), and it never blocks.
pub fn show(runtime: &Entity<Runtime>, wants: &[IconKey], window: &mut Window, cx: &mut App) {
    let icons = runtime.read(cx).tag_icon_images().clone();
    let ask = icons.update(cx, |icons, cx| {
        icons.release_textures(window, cx);
        icons.want(wants, runtime, cx)
    });
    if !ask.is_empty() {
        runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::TagIcons(TagIconsInput::Demand(ask)), cx)
        });
    }
}
