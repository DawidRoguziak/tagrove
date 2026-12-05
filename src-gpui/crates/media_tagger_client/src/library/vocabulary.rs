//! The known tags of the library (`createKnownTags` of the Solid frontend).
//!
//! [`KnownTags`] is the shared in-memory vocabulary for search suggestions, the tag
//! editors, the tag chips and the tag list's fallback. It is a model in the convention
//! of [`crate::model`]: a refresh reads `list_tags` in pages of
//! [`VOCABULARY_PAGE_SIZE`] until the reported total is loaded, then
//! `list_tag_categories`, and only a complete read is published, so a failed later
//! page keeps the previous vocabulary.
//!
//! # What it holds
//!
//! - [`KnownTags::tags`]: the [`TagInfo`] of every tag in the backend's order, with a
//!   name to index map ([`KnownTags::info_by_name`], ASCII case-insensitive as the
//!   `tags.name` collation is).
//! - [`KnownTags::known_tags`]: the names, derived from those, for the consumers that
//!   only need names (`TagIndex`, `Combobox`, the tag list). Its `Arc` changes only
//!   when the names do, so a colour change does not rebuild a suggestion index.
//! - [`KnownTags::categories`]: the categories in `position` order, and
//!   [`KnownTags::style_of`], the colours a tag resolves to (its own, else its
//!   category's).
//!
//! # Passes and generations
//!
//! At most one pass runs. A refresh that arrives while one runs joins it and asks
//! for one more read with the state of then: the running read stops between two
//! pages and starts over, and what it had read is thrown away. A failed page of a
//! read that was already superseded does not fail the pass; the newer read still
//! runs.
//!
//! # After a write
//!
//! [`VocabularyInput::RefreshAfterMutation`] carries `vocabulary_changed` of the
//! backend's answer. A write that changed the vocabulary refreshes it. One that did
//! not joins a running pass without asking for another read, reads nothing when the
//! snapshot is current, and refreshes when the last refresh failed (the snapshot is
//! *dirty* until a pass completed).
//!
//! A write of a tag definition (`create_tag`, style, category, icon, meta-tags and the
//! category writes) bumps no library revision and may change no name (ADR 0077), so
//! the vocabulary cannot tell from the answer that it is outdated. Its caller sends
//! [`VocabularyInput::RefreshAfterDefinitionWrite`], which always reads again.
//!
//! # Readers
//!
//! A refresh may carry a [`Ticket`]; it is answered exactly once with a
//! [`VocabularyEvent`] when its pass ends: the published vocabulary, the error of
//! the page that failed, or an empty list when a reset or the disposal overtook it
//! (answered at that moment). The published list is replaced only when its length
//! or one of its values in order differs, so a reader can compare the `Arc`. A ticket
//! is answered with the names; the infos and categories are read from the model.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use media_tagger_core::models::{TagCategory, TagInfo, TagListPage};

use super::{query::Ticket, tag_style::TagStyle};
use crate::{
    backend::{Backend, BackendError, BackendResult},
    model::{Dispatch, Model, RequestToken, Runner, Tokens},
};

/// Tags per `list_tags` call: the most the backend serves in one page.
pub const VOCABULARY_PAGE_SIZE: i64 = 200;

/// How a ticketed refresh ended: the published vocabulary, or the error of the page
/// that failed.
pub type VocabularyResult = Result<Arc<Vec<String>>, BackendError>;

/// Commands and backend replies.
#[derive(Debug)]
pub enum VocabularyInput {
    /// `refreshKnownTags`: read the vocabulary again, with the state of now.
    Refresh { ticket: Option<Ticket> },
    /// `refreshKnownTagsAfterMutation`: what an accepted write asks for.
    RefreshAfterMutation {
        vocabulary_changed: bool,
        ticket: Option<Ticket>,
    },
    /// A tag definition was written (create, style, category, icon, meta-tags,
    /// categories): read the vocabulary again whatever the snapshot says, because
    /// those writes bump no revision and may change no name (ADR 0077).
    RefreshAfterDefinitionWrite { ticket: Option<Ticket> },
    /// The library was cleared: no tags, and a pass on its way publishes nothing.
    Reset,
    /// The owner is going away: [`Reset`](Self::Reset), and nothing is read again.
    Dispose,
    PageLoaded {
        token: RequestToken,
        result: BackendResult<TagListPage>,
    },
    CategoriesLoaded {
        token: RequestToken,
        result: BackendResult<Vec<TagCategory>>,
    },
}

/// Work for the runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VocabularyEffect {
    /// `list_tags` with an empty query; answered with
    /// [`VocabularyInput::PageLoaded`].
    LoadPage {
        token: RequestToken,
        offset: i64,
        limit: i64,
    },
    /// `list_tag_categories`, after the last page; answered with
    /// [`VocabularyInput::CategoriesLoaded`].
    LoadCategories { token: RequestToken },
}

/// The answer to a refresh that carried a [`Ticket`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VocabularyEvent {
    Settled {
        ticket: Ticket,
        result: VocabularyResult,
    },
}

/// The read that is on its way.
#[derive(Debug)]
struct Pass {
    /// The generation this read serves; a newer one makes it start over.
    requested: u64,
    items: Vec<TagInfo>,
    request: RequestToken,
    waiters: Vec<Ticket>,
}

#[derive(Debug)]
pub struct KnownTags {
    tags: Arc<Vec<TagInfo>>,
    /// The names of `tags`; replaced only when the names differ.
    names: Arc<Vec<String>>,
    /// ASCII-lowercased name to the tag's index in `tags`.
    by_name: HashMap<String, usize>,
    categories: Arc<Vec<TagCategory>>,
    version: u64,
    /// No pass completed since the last refresh request, failure or reset.
    dirty: bool,
    generation: u64,
    mounted: bool,
    tokens: Tokens,
    pass: Option<Pass>,
    events: VecDeque<VocabularyEvent>,
}

impl Default for KnownTags {
    fn default() -> Self {
        Self::new()
    }
}

impl KnownTags {
    /// An empty vocabulary that has not been read yet.
    pub fn new() -> Self {
        Self {
            tags: Arc::new(Vec::new()),
            names: Arc::new(Vec::new()),
            by_name: HashMap::new(),
            categories: Arc::new(Vec::new()),
            version: 0,
            dirty: true,
            generation: 0,
            mounted: true,
            tokens: Tokens::default(),
            pass: None,
            events: VecDeque::new(),
        }
    }

    /// The names of the vocabulary as the backend last listed it completely, in the
    /// backend's order. The same `Arc` as before when a refresh found the names
    /// unchanged, also when a colour or a category of a tag changed.
    pub fn known_tags(&self) -> &Arc<Vec<String>> {
        &self.names
    }

    /// The tags with their definitions, in the backend's order. The same `Arc` as
    /// before when a refresh found them unchanged.
    pub fn tags(&self) -> &Arc<Vec<TagInfo>> {
        &self.tags
    }

    /// The categories in `position` order. The same `Arc` as before when a refresh
    /// found them unchanged.
    pub fn categories(&self) -> &Arc<Vec<TagCategory>> {
        &self.categories
    }

    /// The tag named `name`, without regard to ASCII case as the `tags.name`
    /// collation.
    pub fn info_by_name(&self, name: &str) -> Option<&TagInfo> {
        let at = if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            self.by_name.get(&name.to_ascii_lowercase())
        } else {
            self.by_name.get(name)
        };
        at.and_then(|&at| self.tags.get(at))
    }

    /// The category with this ID.
    pub fn category(&self, id: i64) -> Option<&TagCategory> {
        self.categories.iter().find(|category| category.id == id)
    }

    /// The colours `tag` resolves to: its own, else its category's; a tag with its own
    /// background does not take the category's text colour (see [`TagStyle::resolve`]).
    /// `None` is the theme's look.
    pub fn style_of(&self, tag: &TagInfo) -> TagStyle {
        TagStyle::resolve(tag, tag.category_id.and_then(|id| self.category(id)))
    }

    /// [`style_of`](Self::style_of) the tag named `name`; the theme's look for a name
    /// that is not (yet) a known tag.
    pub fn style_by_name(&self, name: &str) -> TagStyle {
        self.info_by_name(name)
            .map_or_else(TagStyle::default, |tag| self.style_of(tag))
    }

    /// Counts the replacements of [`tags`](Self::tags) or
    /// [`categories`](Self::categories); the names change only with the tags.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Whether a pass is on its way.
    pub fn refreshing(&self) -> bool {
        self.pass.is_some()
    }

    /// Whether the snapshot may be outdated: never read, a refresh on its way, or
    /// the last one failed.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// The answers to ticketed refreshes since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<VocabularyEvent> {
        self.events.drain(..).collect()
    }

    fn answer(&mut self, waiters: impl IntoIterator<Item = Ticket>, result: &VocabularyResult) {
        for ticket in waiters {
            self.events.push_back(VocabularyEvent::Settled {
                ticket,
                result: result.clone(),
            });
        }
    }

    fn load_page(&mut self, offset: usize) -> (RequestToken, VocabularyEffect) {
        let token = self.tokens.issue();
        (
            token,
            VocabularyEffect::LoadPage {
                token,
                offset: i64::try_from(offset).unwrap_or(i64::MAX),
                limit: VOCABULARY_PAGE_SIZE,
            },
        )
    }

    fn refresh(&mut self, ticket: Option<Ticket>, effects: &mut Vec<VocabularyEffect>) {
        self.dirty = true;
        self.generation += 1;
        if let Some(pass) = &mut self.pass {
            pass.waiters.extend(ticket);
            return;
        }
        if !self.mounted {
            self.answer(ticket, &Ok(Arc::new(Vec::new())));
            return;
        }
        let (request, effect) = self.load_page(0);
        self.pass = Some(Pass {
            requested: self.generation,
            items: Vec::new(),
            request,
            waiters: ticket.into_iter().collect(),
        });
        effects.push(effect);
    }

    fn refresh_after_mutation(
        &mut self,
        vocabulary_changed: bool,
        ticket: Option<Ticket>,
        effects: &mut Vec<VocabularyEffect>,
    ) {
        if vocabulary_changed {
            self.refresh(ticket, effects);
        } else if let Some(pass) = &mut self.pass {
            pass.waiters.extend(ticket);
        } else if self.dirty {
            self.refresh(ticket, effects);
        } else {
            let names = Ok(Arc::clone(&self.names));
            self.answer(ticket, &names);
        }
    }

    fn reset(&mut self) {
        self.generation += 1;
        // The pass is forgotten with its token; its reply changes nothing.
        if let Some(pass) = self.pass.take() {
            self.answer(pass.waiters, &Ok(Arc::new(Vec::new())));
        }
        self.dirty = true;
        self.tags = Arc::new(Vec::new());
        self.names = Arc::new(Vec::new());
        self.by_name.clear();
        self.categories = Arc::new(Vec::new());
        self.version += 1;
    }

    /// Starts the running pass over for the current generation.
    fn restart(&mut self, mut pass: Pass, effects: &mut Vec<VocabularyEffect>) {
        let (request, effect) = self.load_page(0);
        pass.requested = self.generation;
        pass.items.clear();
        pass.request = request;
        self.pass = Some(pass);
        effects.push(effect);
    }

    /// The running pass if `token` is its current request. A pass that a newer
    /// refresh superseded starts over instead (also when its reply failed) and
    /// yields nothing.
    fn take_current(
        &mut self,
        token: RequestToken,
        effects: &mut Vec<VocabularyEffect>,
    ) -> Option<Pass> {
        let pass = self.pass.take_if(|pass| pass.request == token)?;
        if pass.requested != self.generation {
            self.restart(pass, effects);
            return None;
        }
        Some(pass)
    }

    fn on_page_loaded(
        &mut self,
        token: RequestToken,
        result: BackendResult<TagListPage>,
        effects: &mut Vec<VocabularyEffect>,
    ) {
        let Some(mut pass) = self.take_current(token, effects) else {
            return;
        };
        let page = match result {
            Ok(page) => page,
            Err(error) => {
                self.answer(pass.waiters, &Err(error));
                return;
            }
        };
        let empty = page.items.is_empty();
        pass.items.extend(page.items);
        let total = usize::try_from(page.total).unwrap_or(0);
        if !empty && pass.items.len() < total {
            let (request, effect) = self.load_page(pass.items.len());
            pass.request = request;
            self.pass = Some(pass);
            effects.push(effect);
            return;
        }
        let token = self.tokens.issue();
        pass.request = token;
        self.pass = Some(pass);
        effects.push(VocabularyEffect::LoadCategories { token });
    }

    fn on_categories_loaded(
        &mut self,
        token: RequestToken,
        result: BackendResult<Vec<TagCategory>>,
        effects: &mut Vec<VocabularyEffect>,
    ) {
        let Some(pass) = self.take_current(token, effects) else {
            return;
        };
        match result {
            Ok(categories) => self.publish(pass, categories),
            Err(error) => self.answer(pass.waiters, &Err(error)),
        }
    }

    /// Replaces what differs from the complete read and answers its readers.
    fn publish(&mut self, pass: Pass, categories: Vec<TagCategory>) {
        let mut changed = false;
        if *self.tags != pass.items {
            let names: Vec<String> = pass.items.iter().map(|tag| tag.name.clone()).collect();
            if *self.names != names {
                self.names = Arc::new(names);
            }
            self.by_name = pass
                .items
                .iter()
                .enumerate()
                .map(|(at, tag)| (tag.name.to_ascii_lowercase(), at))
                .collect();
            self.tags = Arc::new(pass.items);
            changed = true;
        }
        if *self.categories != categories {
            self.categories = Arc::new(categories);
            changed = true;
        }
        if changed {
            self.version += 1;
        }
        self.dirty = false;
        let names = Ok(Arc::clone(&self.names));
        self.answer(pass.waiters, &names);
    }
}

impl Model for KnownTags {
    type Input = VocabularyInput;
    type Effect = VocabularyEffect;

    fn handle(&mut self, input: VocabularyInput) -> Vec<VocabularyEffect> {
        let mut effects = Vec::new();
        match input {
            VocabularyInput::Refresh { ticket } => self.refresh(ticket, &mut effects),
            VocabularyInput::RefreshAfterMutation {
                vocabulary_changed,
                ticket,
            } => self.refresh_after_mutation(vocabulary_changed, ticket, &mut effects),
            VocabularyInput::RefreshAfterDefinitionWrite { ticket } => {
                self.refresh(ticket, &mut effects);
            }
            VocabularyInput::Reset => self.reset(),
            VocabularyInput::Dispose => {
                self.mounted = false;
                self.reset();
            }
            VocabularyInput::PageLoaded { token, result } => {
                self.on_page_loaded(token, result, &mut effects);
            }
            VocabularyInput::CategoriesLoaded { token, result } => {
                self.on_categories_loaded(token, result, &mut effects);
            }
        }
        effects
    }
}

/// Runs one effect of a [`KnownTags`] through the backend port. `wrap` turns its
/// inputs into the inputs of the model that owns the inbox.
pub fn run_vocabulary_effect<I, W>(
    backend: &Arc<dyn Backend>,
    effect: VocabularyEffect,
    dispatch: &Dispatch<I>,
    wrap: W,
) where
    I: Send + 'static,
    W: Fn(VocabularyInput) -> I + Send + 'static,
{
    let backend = Arc::clone(backend);
    match effect {
        VocabularyEffect::LoadPage {
            token,
            offset,
            limit,
        } => dispatch.call(
            "list_tags",
            move || backend.list_tags(String::new(), offset, limit),
            move |result| wrap(VocabularyInput::PageLoaded { token, result }),
        ),
        VocabularyEffect::LoadCategories { token } => dispatch.call(
            "list_tag_categories",
            move || backend.list_tag_categories(),
            move |result| wrap(VocabularyInput::CategoriesLoaded { token, result }),
        ),
    }
}

/// Runs the effects of a vocabulary that is driven on its own.
pub struct VocabularyRunner {
    backend: Arc<dyn Backend>,
}

impl VocabularyRunner {
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self { backend }
    }
}

impl Runner<KnownTags> for VocabularyRunner {
    fn run(&mut self, effect: VocabularyEffect, dispatch: &Dispatch<VocabularyInput>) {
        run_vocabulary_effect(&self.backend, effect, dispatch, std::convert::identity);
    }
}

#[cfg(test)]
mod tests;
