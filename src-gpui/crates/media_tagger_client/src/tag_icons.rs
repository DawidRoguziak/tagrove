//! The icons of tags (plan "tags v2"): which ones the interface wants, the fetching in
//! batches and a byte-bounded cache of their PNG bytes.
//!
//! [`TagIcons`] is a model in the convention of [`crate::model`], owned by the
//! application runtime for its whole lifetime. It has no pictures: the adapter decodes
//! the PNG bytes this model holds into textures of its own and releases them when
//! [`TagIcons::take_released`] says the icon is no longer wanted. That is a different
//! thing from the bytes leaving the cache: an icon whose bytes were evicted stays wanted,
//! and the adapter's picture of it stays too.
//!
//! # Wanted icons
//!
//! The runtime hands the model the vocabulary ([`TagIconsInput::Sync`]) whenever it
//! changed. A tag with an `icon_version` wants the icon of exactly that version; the
//! key of an icon is always `(tag_id, version)`. A tag that lost its icon, left the
//! vocabulary or got another version loses the bytes it had at once. The icons that no
//! request was made for yet are fetched, in batches of at most
//! [`MAX_TAG_ICON_BATCH`] tags (`get_tag_icons` on the executor), at most
//! [`MAX_IN_FLIGHT`] batches at a time; the later ones follow as the earlier ones
//! answer.
//!
//! # Replies
//!
//! A reply carries the token of its batch. A reply of a batch the model forgot (a
//! reset) changes nothing. An icon of a reply is kept only when its version is the
//! one wanted now: a version that changed while the batch was on its way is dropped
//! (the [`Sync`](TagIconsInput::Sync) that brought the new version already queued a
//! request for it, and a batch is keyed by `(tag, version)`, so the old batch does not
//! stand in for it). A failed batch is forgotten and its icons are asked for again at
//! the next change of the vocabulary or [`Demand`](TagIconsInput::Demand); the keys of
//! the failed batch are listed by [`TagIcons::take_failed`], so the adapter can demand
//! them again after a delay.
//!
//! # The cache
//!
//! The bytes are kept up to [`CACHE_BYTES`], least recently used out first. An icon
//! that was evicted is not fetched again by itself, or a vocabulary with more icons
//! than the bound would fetch forever: a view that draws a tag asks with
//! [`Demand`](TagIconsInput::Demand), which marks the icon used and fetches it when it
//! is missing. [`TagIcons::bytes`] only looks. An eviction is not reported as a release: the
//! adapter keeps the picture it decoded (and drops it by its own byte bound), and asks
//! for the bytes again only when it has dropped the picture and a view draws the tag.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use media_tagger_core::models::{TagIcon, TagInfo};

use crate::{
    backend::{Backend, BackendResult, MAX_TAG_ICON_BATCH},
    model::{Dispatch, Model, RequestToken, Tokens},
};

/// The bytes of icons the cache keeps.
pub const CACHE_BYTES: usize = 4 * 1024 * 1024;

/// Batches on their way at once.
pub const MAX_IN_FLIGHT: usize = 2;

#[derive(Debug)]
pub enum TagIconsInput {
    /// The vocabulary changed: the icons it wants.
    Sync(Arc<Vec<TagInfo>>),
    /// A view draws these tags: mark their icons used and fetch the missing ones.
    Demand(Vec<i64>),
    /// The icons of a batch.
    Loaded {
        token: RequestToken,
        result: BackendResult<Vec<TagIcon>>,
    },
    /// Nothing is wanted any more: every icon and every request is forgotten, and every
    /// cached `(tag_id, version)` is reported by [`TagIcons::take_released`]. For a
    /// library that was restored or cleared: ids and versions count from 1 per library.
    Reset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagIconsEffect {
    /// `get_tag_icons`, answered with [`TagIconsInput::Loaded`].
    Fetch {
        token: RequestToken,
        tag_ids: Vec<i64>,
    },
}

#[derive(Debug)]
struct Entry {
    version: i64,
    png: Arc<[u8]>,
    /// The tick of the last use; the key in `TagIcons::order`.
    used: u64,
}

#[derive(Debug, Default)]
pub struct TagIcons {
    /// The icon version each tag wants.
    wanted: HashMap<i64, i64>,
    cache: HashMap<i64, Entry>,
    /// Use tick to tag ID, oldest first.
    order: BTreeMap<u64, i64>,
    bytes: usize,
    tick: u64,
    /// Tags to fetch, in the vocabulary's order, not in a batch yet.
    queue: Vec<i64>,
    /// The version of each tag's icon that was asked for last, whether it is cached or
    /// was evicted since; what keeps an evicted icon from being fetched again by
    /// itself.
    requested: HashMap<i64, i64>,
    /// The `(tag, version)` of each batch on its way.
    in_flight: HashMap<RequestToken, Vec<(i64, i64)>>,
    tokens: Tokens,
    /// Counts the changes of what [`TagIcons::bytes`] answers.
    revision: u64,
    /// The version of each tag's icon whose bytes were handed out and that was not
    /// reported released since, whether the bytes are still cached or were evicted:
    /// what the adapter may hold a picture of.
    delivered: HashMap<i64, i64>,
    released: Vec<(i64, i64)>,
    /// The icons whose failure was reported and that arrived since by no batch: the
    /// adapter holds a retry mark for each, so each is reported released when it stops
    /// being wanted.
    failing: HashSet<(i64, i64)>,
    failed: Vec<(i64, i64)>,
    evicted: Vec<(i64, i64)>,
}

impl TagIcons {
    pub fn new() -> Self {
        Self::default()
    }

    /// The PNG bytes of the icon of `tag_id` at `version`, when they are cached. Does
    /// not count as a use.
    pub fn bytes(&self, tag_id: i64, version: i64) -> Option<&Arc<[u8]>> {
        self.cache
            .get(&tag_id)
            .filter(|entry| entry.version == version)
            .map(|entry| &entry.png)
    }

    /// Counts the changes of the cached bytes (an icon arrived or went).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The bytes held now.
    pub fn cached_bytes(&self) -> usize {
        self.bytes
    }

    pub fn cached_len(&self) -> usize {
        self.cache.len()
    }

    /// Whether a batch is on its way or waits for its turn.
    pub fn is_fetching(&self) -> bool {
        !self.in_flight.is_empty() || !self.queue.is_empty()
    }

    /// The `(tag_id, version)` of the icons that are no longer wanted since the last
    /// call: another version, no icon, a tag that left the vocabulary, or a reset. The
    /// adapter drops the pictures, textures and retry marks it made for them. A byte
    /// eviction of the cache is not among them, nor is the arrival of an evicted icon
    /// again at the same version. An icon whose failure was reported is released too
    /// when it stops being wanted without ever having arrived.
    pub fn take_released(&mut self) -> Vec<(i64, i64)> {
        std::mem::take(&mut self.released)
    }

    /// The `(tag_id, version)` of the icons whose bytes the cache evicted since the last
    /// call. Not a release: a picture decoded from them stays. The adapter uses it to
    /// ask again for an icon it demanded and never got to see, because the bytes left
    /// before a draw looked at them.
    pub fn take_evicted(&mut self) -> Vec<(i64, i64)> {
        std::mem::take(&mut self.evicted)
    }

    /// The `(tag_id, version)` of the icons whose fetch failed since the last call and
    /// that are still wanted. They are asked for again by the next [`Demand`]
    /// (`TagIconsInput::Demand`) or change of the vocabulary.
    pub fn take_failed(&mut self) -> Vec<(i64, i64)> {
        std::mem::take(&mut self.failed)
    }

    fn touch(&mut self, tag_id: i64) {
        self.tick += 1;
        if let Some(entry) = self.cache.get_mut(&tag_id) {
            self.order.remove(&entry.used);
            entry.used = self.tick;
            self.order.insert(self.tick, tag_id);
        }
    }

    /// Removes the bytes of `tag_id` from the cache; whether the icon is still wanted is
    /// `forget_unwanted`'s business.
    fn drop_entry(&mut self, tag_id: i64) {
        if let Some(entry) = self.cache.remove(&tag_id) {
            self.order.remove(&entry.used);
            self.bytes -= entry.png.len();
            self.revision += 1;
        }
    }

    /// Reports released every delivered icon, and every icon whose failure was
    /// reported, that `keep` does not want (once each).
    fn forget_unwanted(&mut self, keep: impl Fn(i64, i64) -> bool) {
        let gone: Vec<(i64, i64)> = self
            .delivered
            .iter()
            .filter(|&(&id, &version)| !keep(id, version))
            .map(|(&id, &version)| (id, version))
            .collect();
        for (id, version) in gone {
            self.delivered.remove(&id);
            self.released.push((id, version));
        }
        let gone: Vec<(i64, i64)> = self
            .failing
            .iter()
            .filter(|&&(id, version)| !keep(id, version))
            .copied()
            .collect();
        for key in gone {
            self.failing.remove(&key);
            if !self.released.contains(&key) {
                self.released.push(key);
            }
        }
    }

    fn insert(&mut self, icon: TagIcon) {
        // The same `(tag, version)` again (two batches answered it) replaces the bytes
        // without reporting them released: they are still cached.
        if self
            .cache
            .get(&icon.tag_id)
            .is_some_and(|entry| entry.version == icon.version)
        {
            if let Some(entry) = self.cache.remove(&icon.tag_id) {
                self.order.remove(&entry.used);
                self.bytes -= entry.png.len();
            }
        } else {
            self.drop_entry(icon.tag_id);
            // Another version of the tag's icon: the picture of the old one is not wanted.
            // (An evicted icon that arrives again at the same version is still
            // wanted: not a release.)
            if let Some(old) = self.delivered.remove(&icon.tag_id) {
                if old != icon.version {
                    self.released.push((icon.tag_id, old));
                }
            }
        }
        self.failing.remove(&(icon.tag_id, icon.version));
        self.delivered.insert(icon.tag_id, icon.version);
        self.tick += 1;
        self.bytes += icon.png.len();
        self.order.insert(self.tick, icon.tag_id);
        self.cache.insert(
            icon.tag_id,
            Entry {
                version: icon.version,
                png: icon.png.into(),
                used: self.tick,
            },
        );
        self.revision += 1;
        // The icon just stored is the newest; the oldest ones make room.
        while self.bytes > CACHE_BYTES && self.cache.len() > 1 {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            // An eviction frees bytes only; the icon stays wanted and delivered.
            if let Some(entry) = self.cache.remove(&oldest) {
                self.bytes -= entry.png.len();
                self.revision += 1;
                self.evicted.push((oldest, entry.version));
            }
        }
    }

    /// Whether the icon of `tag_id` is cached, queued or on its way at its wanted
    /// version.
    fn has_or_awaits(&self, tag_id: i64) -> bool {
        let Some(&version) = self.wanted.get(&tag_id) else {
            return true;
        };
        self.cache
            .get(&tag_id)
            .is_some_and(|entry| entry.version == version)
            || self.queue.contains(&tag_id)
            || self
                .in_flight
                .values()
                .any(|batch| batch.contains(&(tag_id, version)))
    }

    fn sync(&mut self, tags: &[TagInfo], effects: &mut Vec<TagIconsEffect>) {
        self.wanted = tags
            .iter()
            .filter_map(|tag| tag.icon_version.map(|version| (tag.id, version)))
            .collect();
        let stale: Vec<i64> = self
            .cache
            .iter()
            .filter(|(id, entry)| self.wanted.get(id) != Some(&entry.version))
            .map(|(id, _)| *id)
            .collect();
        for id in stale {
            self.drop_entry(id);
        }
        self.evicted
            .retain(|(id, version)| self.wanted.get(id) == Some(version));
        // A failure of an icon that is no longer wanted is not the adapter's to retry.
        self.failed
            .retain(|(id, version)| self.wanted.get(id) == Some(version));
        let wanted = std::mem::take(&mut self.wanted);
        self.forget_unwanted(|id, version| wanted.get(&id) == Some(&version));
        self.wanted = wanted;
        let wanted = &self.wanted;
        self.queue.retain(|id| wanted.contains_key(id));
        self.requested.retain(|id, _| wanted.contains_key(id));
        let mut queued: HashSet<i64> = self.queue.iter().copied().collect();
        for tag in tags {
            let Some(version) = tag.icon_version else {
                continue;
            };
            if self.requested.get(&tag.id) != Some(&version) && queued.insert(tag.id) {
                self.queue.push(tag.id);
            }
        }
        self.send_batches(effects);
    }

    fn demand(&mut self, tag_ids: Vec<i64>, effects: &mut Vec<TagIconsEffect>) {
        for id in tag_ids {
            if !self.wanted.contains_key(&id) {
                continue;
            }
            if self.cache.contains_key(&id) {
                self.touch(id);
            }
            if !self.has_or_awaits(id) {
                self.queue.push(id);
            }
        }
        self.send_batches(effects);
    }

    fn send_batches(&mut self, effects: &mut Vec<TagIconsEffect>) {
        while self.in_flight.len() < MAX_IN_FLIGHT && !self.queue.is_empty() {
            let take = self.queue.len().min(MAX_TAG_ICON_BATCH);
            let asked: Vec<(i64, i64)> = self
                .queue
                .drain(..take)
                .filter_map(|id| self.wanted.get(&id).map(|&version| (id, version)))
                .collect();
            if asked.is_empty() {
                continue;
            }
            for &(id, version) in &asked {
                self.requested.insert(id, version);
            }
            let token = self.tokens.issue();
            let tag_ids = asked.iter().map(|&(id, _)| id).collect();
            self.in_flight.insert(token, asked);
            effects.push(TagIconsEffect::Fetch { token, tag_ids });
        }
    }

    fn loaded(
        &mut self,
        token: RequestToken,
        result: BackendResult<Vec<TagIcon>>,
        effects: &mut Vec<TagIconsEffect>,
    ) {
        let Some(batch) = self.in_flight.remove(&token) else {
            return;
        };
        match result {
            Ok(icons) => {
                for icon in icons {
                    if self.wanted.get(&icon.tag_id) == Some(&icon.version) {
                        self.insert(icon);
                    }
                }
            }
            // A failed batch is forgotten: the next change or demand asks again.
            Err(_) => {
                for (id, version) in batch {
                    if self.requested.get(&id) == Some(&version) {
                        self.requested.remove(&id);
                        if self.wanted.get(&id) == Some(&version) {
                            if !self.failed.contains(&(id, version)) {
                                self.failed.push((id, version));
                            }
                            self.failing.insert((id, version));
                        }
                    }
                }
            }
        }
        self.send_batches(effects);
    }

    fn reset(&mut self) {
        let ids: Vec<i64> = self.cache.keys().copied().collect();
        for id in ids {
            self.drop_entry(id);
        }
        self.forget_unwanted(|_, _| false);
        self.failed.clear();
        self.evicted.clear();
        self.wanted.clear();
        self.queue.clear();
        self.requested.clear();
        self.in_flight.clear();
    }
}

impl Model for TagIcons {
    type Input = TagIconsInput;
    type Effect = TagIconsEffect;

    fn handle(&mut self, input: TagIconsInput) -> Vec<TagIconsEffect> {
        let mut effects = Vec::new();
        match input {
            TagIconsInput::Sync(tags) => self.sync(&tags, &mut effects),
            TagIconsInput::Demand(ids) => self.demand(ids, &mut effects),
            TagIconsInput::Loaded { token, result } => self.loaded(token, result, &mut effects),
            TagIconsInput::Reset => self.reset(),
        }
        effects
    }
}

/// Runs one effect of a [`TagIcons`] on the executor. `wrap` turns its inputs into the
/// inputs of the model that owns the inbox.
pub fn run_tag_icons_effect<I, W>(
    backend: &Arc<dyn Backend>,
    effect: TagIconsEffect,
    dispatch: &Dispatch<I>,
    wrap: W,
) where
    I: Send + 'static,
    W: Fn(TagIconsInput) -> I + Send + 'static,
{
    let backend = Arc::clone(backend);
    match effect {
        TagIconsEffect::Fetch { token, tag_ids } => dispatch.call(
            "get_tag_icons",
            move || backend.get_tag_icons(tag_ids),
            move |result| wrap(TagIconsInput::Loaded { token, result }),
        ),
    }
}

#[cfg(test)]
mod tests;
