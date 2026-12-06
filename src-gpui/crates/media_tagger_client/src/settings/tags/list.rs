//! The tags card's list: every tag of the library, filtered and paged.
//!
//! The library may hold tens of thousands of tags, so the list is virtual: the view
//! draws rows of [`TAG_ROW_HEIGHT`] and reports the rows in view
//! ([`rows_in_view`]), and [`TagRows`] asks `list_tag_definitions` for the pages of
//! [`TAG_PAGE_SIZE`] rows that cover them, with [`OVERSCAN_ROWS`] on each side.
//!
//! # The cache
//!
//! A page is cached under the filter it was read for and its offset (`(ListKey,
//! page)`), so going back to an earlier filter shows its rows at once. At most
//! [`MAX_CACHED_PAGES`] pages are kept: pages of other filters go first (least
//! recently used), then the pages of the current filter farthest from the rows in
//! view. Each page has at most one request at a time, and a reply is taken only with
//! the token of that request; a page evicted, a filter left or an invalidation drops
//! the reply of the request it had.
//!
//! # After a write
//!
//! [`TagRows::invalidate`] marks every cached page stale: the rows stay shown, the
//! pages in view are read again, and a request already on its way is forgotten (it
//! may have been read before the write). [`TagRows::patch`] puts the canonical
//! [`TagInfo`] of a write into every cached row of that tag at once.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    ops::Range,
};

use media_tagger_core::models::{TagCategoryFilter, TagDefinitionPage, TagDefinitionRow, TagInfo};

use crate::{
    backend::{BackendError, BackendResult},
    model::RequestToken,
};

/// The height of a row, in pixels, with the 1 px line under it that tells it from the next
/// (the 26 px chip of a row has 10 px above and below).
pub const TAG_ROW_HEIGHT: f32 = 46.0;
/// Rows per `list_tag_definitions` call (the backend serves at most 200).
pub const TAG_PAGE_SIZE: usize = 100;
/// The most pages kept, over every filter.
pub const MAX_CACHED_PAGES: usize = 24;
/// Rows above and below the ones in view whose pages are read as well.
pub const OVERSCAN_ROWS: usize = 20;

/// The rows a list scrolled to `scroll_top` shows in `viewport_height` pixels: the
/// first row and how many (a row cut at either edge counts).
pub fn rows_in_view(scroll_top: f32, viewport_height: f32) -> (usize, usize) {
    let top = if scroll_top.is_finite() {
        scroll_top.max(0.0)
    } else {
        0.0
    };
    let height = if viewport_height.is_finite() {
        viewport_height.max(0.0)
    } else {
        0.0
    };
    let first = (top / TAG_ROW_HEIGHT).floor() as usize;
    let last = ((top + height) / TAG_ROW_HEIGHT).ceil() as usize;
    (first, last.saturating_sub(first).max(1))
}

/// What the list is filtered by: the trimmed name filter and the category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListKey {
    pub query: String,
    pub category: TagCategoryFilter,
}

impl Default for ListKey {
    fn default() -> Self {
        Self {
            query: String::new(),
            category: TagCategoryFilter::All,
        }
    }
}

impl ListKey {
    /// Whether a filter narrows the list (the empty list then says "no match").
    pub fn is_filtered(&self) -> bool {
        !self.query.is_empty() || self.category != TagCategoryFilter::All
    }
}

impl Hash for ListKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.query.hash(state);
        match self.category {
            TagCategoryFilter::All => 0_u8.hash(state),
            TagCategoryFilter::Uncategorized => 1_u8.hash(state),
            TagCategoryFilter::Category(id) => {
                2_u8.hash(state);
                id.hash(state);
            }
        }
    }
}

/// One row of the list as the view draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState<'a> {
    Ready(&'a TagDefinitionRow),
    /// Its page is on its way (or not asked for yet).
    Loading,
    /// Its page failed; Retry asks again.
    Failed,
}

/// What the list shows as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListState<'a> {
    /// The first answer for the filter has not come.
    Loading,
    /// The first page failed: the message and Retry.
    Failed(&'a BackendError),
    /// No tag; `filtered`: because of the filters (`settings.tags.list.noMatches`),
    /// else the library has none (`settings.tags.list.empty`).
    Empty { filtered: bool },
    /// This many rows.
    Rows(usize),
}

#[derive(Debug, Clone, Default)]
struct Slot {
    rows: Option<Vec<TagDefinitionRow>>,
    request: Option<RequestToken>,
    stale: bool,
    failed: Option<BackendError>,
    used: u64,
}

/// The pages of the list.
#[derive(Debug, Clone, Default)]
pub struct TagRows {
    key: ListKey,
    slots: HashMap<(ListKey, usize), Slot>,
    totals: HashMap<ListKey, usize>,
    first: usize,
    count: usize,
    clock: u64,
    scroll_resets: u64,
}

impl TagRows {
    pub fn new() -> Self {
        Self::default()
    }

    /// The filter the list shows.
    pub fn key(&self) -> &ListKey {
        &self.key
    }

    /// Counts the filter changes that scroll the list back to its top.
    pub fn scroll_resets(&self) -> u64 {
        self.scroll_resets
    }

    /// How many tags match the filter; `None` before the first answer for it.
    pub fn total(&self) -> Option<usize> {
        self.totals.get(&self.key).copied()
    }

    /// How many pages are cached, over every filter.
    pub fn cached_pages(&self) -> usize {
        self.slots.len()
    }

    /// The row at `index` of the filtered list.
    pub fn row(&self, index: usize) -> RowState<'_> {
        let Some(slot) = self.slots.get(&(self.key.clone(), index / TAG_PAGE_SIZE)) else {
            return RowState::Loading;
        };
        match slot
            .rows
            .as_ref()
            .and_then(|rows| rows.get(index % TAG_PAGE_SIZE))
        {
            Some(row) => RowState::Ready(row),
            None if slot.failed.is_some() => RowState::Failed,
            None => RowState::Loading,
        }
    }

    /// The first error of a page of the current filter.
    pub fn error(&self) -> Option<&BackendError> {
        self.slots
            .iter()
            .filter(|((key, _), _)| *key == self.key)
            .find_map(|(_, slot)| slot.failed.as_ref())
    }

    /// What the list shows as a whole.
    pub fn state(&self) -> ListState<'_> {
        match self.total() {
            Some(0) => ListState::Empty {
                filtered: self.key.is_filtered(),
            },
            Some(total) => ListState::Rows(total),
            None => match self
                .slots
                .get(&(self.key.clone(), 0))
                .and_then(|slot| slot.failed.as_ref())
            {
                Some(error) => ListState::Failed(error),
                None => ListState::Loading,
            },
        }
    }

    /// Shows another filter. Whether it changed; a change scrolls to the top.
    pub fn set_key(&mut self, key: ListKey) -> bool {
        if key == self.key {
            return false;
        }
        self.key = key;
        self.first = 0;
        self.scroll_resets += 1;
        true
    }

    /// The rows in view, as [`rows_in_view`] gives them.
    pub fn set_viewport(&mut self, first: usize, count: usize) {
        self.first = first;
        self.count = count;
    }

    /// The pages that cover the rows in view and the overscan.
    fn wanted(&self) -> Range<usize> {
        let Some(total) = self.total() else {
            return 0..1;
        };
        if total == 0 {
            return 0..0;
        }
        let first = self.first.min(total - 1);
        let low = first.saturating_sub(OVERSCAN_ROWS);
        let high = first
            .saturating_add(self.count.max(1))
            .saturating_add(OVERSCAN_ROWS)
            .min(total);
        low / TAG_PAGE_SIZE..(high - 1) / TAG_PAGE_SIZE + 1
    }

    /// The pages to read now, each with `issue()`'s token: wanted pages that have no
    /// rows, or stale ones, without a request on its way. A failed page waits for
    /// [`retry`](Self::retry).
    pub fn demand(
        &mut self,
        mut issue: impl FnMut() -> RequestToken,
    ) -> Vec<(RequestToken, usize)> {
        self.clock += 1;
        let clock = self.clock;
        let mut asked = Vec::new();
        for page in self.wanted() {
            let slot = self.slots.entry((self.key.clone(), page)).or_default();
            slot.used = clock;
            let wanted = (slot.rows.is_none() || slot.stale)
                && slot.failed.is_none()
                && slot.request.is_none();
            if wanted {
                let token = issue();
                slot.request = Some(token);
                asked.push((token, page));
            }
        }
        self.evict();
        asked
    }

    /// The page offset a request reads.
    pub fn offset(page: usize) -> usize {
        page * TAG_PAGE_SIZE
    }

    /// The answer to the request `token` for `page` of `key`; dropped unless it is
    /// that page's request. Whether it was taken.
    pub fn answer(
        &mut self,
        key: &ListKey,
        page: usize,
        token: RequestToken,
        result: BackendResult<TagDefinitionPage>,
    ) -> bool {
        let Some(slot) = self.slots.get_mut(&(key.clone(), page)) else {
            return false;
        };
        if slot.request != Some(token) {
            return false;
        }
        slot.request = None;
        match result {
            Ok(answer) => {
                slot.rows = Some(answer.items);
                slot.stale = false;
                slot.failed = None;
                self.totals
                    .insert(key.clone(), usize::try_from(answer.total).unwrap_or(0));
            }
            Err(error) => slot.failed = Some(error),
        }
        true
    }

    /// Forgets the failures of the current filter, so its pages are asked again.
    pub fn retry(&mut self) {
        for ((key, _), slot) in &mut self.slots {
            if *key == self.key {
                slot.failed = None;
            }
        }
    }

    /// After a write: every page is stale and its request forgotten; the rows stay.
    pub fn invalidate(&mut self) {
        for slot in self.slots.values_mut() {
            slot.stale = true;
            slot.request = None;
            slot.failed = None;
        }
    }

    /// Forgets every page and total (a library reset).
    pub fn clear(&mut self) {
        self.slots.clear();
        self.totals.clear();
    }

    /// Puts `tag` into every cached row of its ID.
    pub fn patch(&mut self, tag: &TagInfo) {
        self.each_row(tag.id, |row| row.tag = tag.clone());
    }

    /// Sets the meta-tag count of every cached row of `tag_id`.
    pub fn patch_meta_tag_count(&mut self, tag_id: i64, count: usize) {
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        self.each_row(tag_id, |row| row.meta_tag_count = count);
    }

    fn each_row(&mut self, tag_id: i64, mut change: impl FnMut(&mut TagDefinitionRow)) {
        for slot in self.slots.values_mut() {
            for row in slot.rows.iter_mut().flatten() {
                if row.tag.id == tag_id {
                    change(row);
                }
            }
        }
    }

    /// Keeps at most [`MAX_CACHED_PAGES`]: other filters' pages first, least recently
    /// used; then the current filter's pages farthest from the wanted ones.
    fn evict(&mut self) {
        let wanted = self.wanted();
        while self.slots.len() > MAX_CACHED_PAGES {
            let victim = self
                .slots
                .iter()
                .filter(|((key, page), _)| *key != self.key || !wanted.contains(page))
                .max_by_key(|((key, page), slot)| {
                    let other = *key != self.key;
                    let distance = if *page < wanted.start {
                        wanted.start - page
                    } else {
                        page.saturating_sub(wanted.end)
                    };
                    (other, u64::MAX - slot.used, distance)
                })
                .map(|(key, _)| key.clone());
            match victim {
                Some(victim) => {
                    self.slots.remove(&victim);
                }
                None => break,
            }
        }
        let keys: Vec<ListKey> = self.totals.keys().cloned().collect();
        for key in keys {
            if key != self.key && !self.slots.keys().any(|(cached, _)| *cached == key) {
                self.totals.remove(&key);
            }
        }
    }
}
