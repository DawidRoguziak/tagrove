//! Suggestion indexes per category (plan "tags v2", decision 2).
//!
//! A field that suggests the tags of one category (the general "Tags" field of the
//! lightbox: the uncategorized ones; a category's own field: that category's) searches
//! a [`TagIndex`] over that subset of the vocabulary. [`CategoryIndexCache`] builds
//! those indexes lazily from the vocabulary's [`TagInfo`] list and keeps them while the
//! list is the same `Arc`: a refresh that found the vocabulary unchanged keeps the
//! `Arc` (see `KnownTags::tags`), so nothing is rebuilt; a new `Arc` drops every index
//! at the next call. The subset keeps the vocabulary's order, which is the tie-break
//! of the matcher.
//!
//! The cache is shared between threads (the runner builds an index on the executor),
//! like [`SuggestionIndexCache`](super::suggestions::SuggestionIndexCache), which
//! stays the index of the whole vocabulary for the callers that have not moved yet.

use std::sync::{Arc, Mutex};

use media_tagger_core::models::{TagCategoryFilter, TagInfo};

use super::matcher::TagIndex;

/// Whether `tag` belongs to the subset `filter` names.
pub fn category_filter_matches(filter: TagCategoryFilter, tag: &TagInfo) -> bool {
    match filter {
        TagCategoryFilter::All => true,
        TagCategoryFilter::Uncategorized => tag.category_id.is_none(),
        TagCategoryFilter::Category(id) => tag.category_id == Some(id),
    }
}

#[derive(Debug, Default)]
struct State {
    /// The vocabulary the indexes below were built from.
    tags: Option<Arc<Vec<TagInfo>>>,
    /// At most one index per category and the two general filters.
    indexes: Vec<(TagCategoryFilter, Arc<TagIndex>)>,
    builds: u64,
}

#[derive(Debug, Default)]
pub struct CategoryIndexCache {
    state: Mutex<State>,
}

impl CategoryIndexCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// The index over the tags of `tags` that `filter` names, built now unless it is
    /// the cached one of the same vocabulary `Arc`.
    pub fn index(&self, tags: &Arc<Vec<TagInfo>>, filter: TagCategoryFilter) -> Arc<TagIndex> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !state
            .tags
            .as_ref()
            .is_some_and(|cached| Arc::ptr_eq(cached, tags))
        {
            state.tags = Some(Arc::clone(tags));
            state.indexes.clear();
        }
        if let Some((_, index)) = state.indexes.iter().find(|(known, _)| *known == filter) {
            return Arc::clone(index);
        }
        let names: Vec<String> = tags
            .iter()
            .filter(|tag| category_filter_matches(filter, tag))
            .map(|tag| tag.name.clone())
            .collect();
        let index = Arc::new(TagIndex::new(Arc::new(names)));
        state.indexes.push((filter, Arc::clone(&index)));
        state.builds += 1;
        index
    }

    /// How many indexes were built so far; for tests of the cache's reuse.
    pub fn builds(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .builds
    }
}

#[cfg(test)]
mod tests;
