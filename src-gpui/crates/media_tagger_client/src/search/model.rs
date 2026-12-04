//! The search model (`createSearch`): the draft the header edits and the filters that
//! were applied.
//!
//! Typing changes only the draft and clears the validation message. Search, Enter, the
//! tag list's Apply, the media kind, favourites and Clear all go through one submit:
//! it parses the draft, and invalid input keeps the applied filters and shows the
//! message; valid input becomes the applied descriptor and starts the query once,
//! also when the descriptor is unchanged (a resubmit refreshes). The model answers a
//! valid submit with the [`LibraryFilters`] to apply; the runtime hands them to the
//! query.
//!
//! The field draws the completed tokens of the draft as chips ([`super::chips`], ADR
//! 0072). Removing a chip edits the draft and submits through the same path; pulling
//! the last chip back into the input edits the draft only.

use super::{
    chips::{remove_chip, unchip_last},
    filters::{build_filter_descriptor, FilterDescriptor, SearchFilters},
    grammar::{parse_search_filter, SearchFilterValidationError},
};
use crate::{backend::MediaKind, library::LibraryFilters};

/// The commands of the search header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchCommand {
    /// The field's text changed (`change`).
    Change(String),
    /// Search or Enter (`submit`).
    Submit,
    /// Replaces the draft and submits (`applyInput`, the tag list's Apply).
    ApplyInput(String),
    /// A media kind; `None` is "all" (`applyKind`).
    ApplyKind(Option<MediaKind>),
    ApplyFavorites(bool),
    /// Back to the defaults, submitted (`clear`).
    Clear,
    /// The × of the chip at this index: the token and the whitespace after it leave
    /// the draft, which is submitted. An index without a chip does nothing.
    RemoveChip(usize),
    /// Backspace in the empty input: the last chip becomes the input's text again,
    /// without a submit. Does nothing while the input has text or there is no chip.
    UnchipLast,
}

#[derive(Debug, Clone, Default)]
pub struct Search {
    draft: SearchFilters,
    applied: FilterDescriptor,
    /// Counts the changes of [`Self::applied`].
    applied_version: u64,
    validation_error: Option<SearchFilterValidationError>,
}

impl Search {
    pub fn new() -> Self {
        Self::default()
    }

    /// The draft: the field's text, the media kind and favourites as shown.
    pub fn draft(&self) -> &SearchFilters {
        &self.draft
    }

    pub fn filter_input(&self) -> &str {
        &self.draft.filter_input
    }

    pub fn media_kind(&self) -> Option<MediaKind> {
        self.draft.media_kind
    }

    pub fn favorites_only(&self) -> bool {
        self.draft.favorites_only
    }

    /// The applied filters, normalized.
    pub fn applied(&self) -> &FilterDescriptor {
        &self.applied
    }

    /// Changes only when a submit applied a different descriptor (Solid publishes the
    /// applied signal only then).
    pub fn applied_version(&self) -> u64 {
        self.applied_version
    }

    /// Why the last submit was refused; cleared by every change of the draft.
    pub fn validation_error(&self) -> Option<SearchFilterValidationError> {
        self.validation_error
    }

    /// Applies `command`; a valid submit answers with the filters to apply.
    pub fn handle(&mut self, command: SearchCommand) -> Option<LibraryFilters> {
        match command {
            SearchCommand::Change(filter_input) => {
                self.update(|draft| draft.filter_input = filter_input);
                None
            }
            SearchCommand::Submit => self.submit(),
            SearchCommand::ApplyInput(filter_input) => {
                self.update(|draft| draft.filter_input = filter_input);
                self.submit()
            }
            SearchCommand::ApplyKind(media_kind) => {
                self.update(|draft| draft.media_kind = media_kind);
                self.submit()
            }
            SearchCommand::ApplyFavorites(favorites_only) => {
                self.update(|draft| draft.favorites_only = favorites_only);
                self.submit()
            }
            SearchCommand::Clear => {
                self.update(|draft| *draft = SearchFilters::default());
                self.submit()
            }
            SearchCommand::RemoveChip(index) => {
                let filter_input = remove_chip(&self.draft.filter_input, index)?;
                self.update(|draft| draft.filter_input = filter_input);
                self.submit()
            }
            SearchCommand::UnchipLast => {
                if let Some(filter_input) = unchip_last(&self.draft.filter_input) {
                    self.update(|draft| draft.filter_input = filter_input);
                }
                None
            }
        }
    }

    fn update(&mut self, change: impl FnOnce(&mut SearchFilters)) {
        change(&mut self.draft);
        self.validation_error = None;
    }

    fn submit(&mut self) -> Option<LibraryFilters> {
        let parsed = parse_search_filter(&self.draft.filter_input);
        self.validation_error = parsed.validation_error;
        if self.validation_error.is_some() {
            return None;
        }
        let descriptor = build_filter_descriptor(&self.draft);
        if descriptor != self.applied {
            self.applied = descriptor;
            self.applied_version += 1;
        }
        Some(self.applied.library_filters())
    }
}

#[cfg(test)]
mod tests {
    use super::{Search, SearchCommand};
    use crate::{
        backend::MetaFilter,
        search::{split_draft, ChipKind, SearchFilterValidationError},
    };

    fn typed(text: &str) -> Search {
        let mut search = Search::new();
        assert!(search
            .handle(SearchCommand::Change(text.to_owned()))
            .is_none());
        search
    }

    #[test]
    fn removing_a_chip_edits_the_draft_and_submits_once() {
        let mut search = typed("cat -dog do");
        let filters = search
            .handle(SearchCommand::RemoveChip(0))
            .expect("a valid submit");
        // The remainder is part of the draft that is submitted.
        assert_eq!(search.filter_input(), "-dog do");
        assert_eq!(search.applied().include, ["do"]);
        assert_eq!(search.applied().exclude, ["dog"]);
        assert_eq!(filters, search.applied().library_filters());
        assert_eq!(search.applied_version(), 1);
        // The same descriptor again still answers with filters: a resubmit refreshes.
        let mut again = typed("cat do");
        assert!(again.handle(SearchCommand::Submit).is_some());
        assert!(again.handle(SearchCommand::RemoveChip(0)).is_some());
        assert_eq!(again.filter_input(), "do");
    }

    #[test]
    fn an_index_without_a_chip_changes_nothing() {
        let mut search = typed("cat do");
        assert!(search.handle(SearchCommand::RemoveChip(1)).is_none());
        assert_eq!(search.filter_input(), "cat do");
        assert_eq!(search.applied_version(), 0);
    }

    #[test]
    fn a_removal_is_validated_like_any_submit() {
        // An operator must stand alone: the refused submit keeps the applied filters.
        let mut search = typed("tags cat ");
        assert_eq!(
            split_draft(search.filter_input())
                .chips
                .iter()
                .map(|chip| chip.kind)
                .collect::<Vec<_>>(),
            [ChipKind::Operator, ChipKind::Tag]
        );
        assert!(search.handle(SearchCommand::Submit).is_none());
        assert_eq!(
            search.validation_error(),
            Some(SearchFilterValidationError::MetaTagRequiresSolo)
        );
        // Removing the tag leaves the operator alone, which applies.
        search
            .handle(SearchCommand::RemoveChip(1))
            .expect("a valid submit");
        assert_eq!(search.validation_error(), None);
        assert_eq!(search.filter_input(), "tags ");
        assert_eq!(
            search.applied().meta_filter,
            Some(MetaFilter::HasNoTags { tag_count: 0 })
        );
        // A removal that leaves an invalid draft is refused and shows why.
        let mut search = typed("cat tags tags:2 ");
        assert!(search.handle(SearchCommand::RemoveChip(0)).is_none());
        assert_eq!(search.filter_input(), "tags tags:2 ");
        assert_eq!(
            search.validation_error(),
            Some(SearchFilterValidationError::MetaTagRequiresSolo)
        );
    }

    #[test]
    fn pulling_the_last_chip_back_edits_the_draft_only() {
        let mut search = typed("cat -dog ");
        assert!(search.handle(SearchCommand::Submit).is_some());
        let applied = search.applied().clone();
        assert!(search.handle(SearchCommand::UnchipLast).is_none());
        assert_eq!(search.filter_input(), "cat -dog");
        assert_eq!(search.applied(), &applied);
        assert_eq!(search.applied_version(), 1);
        // The input has text now: nothing more comes back.
        assert!(search.handle(SearchCommand::UnchipLast).is_none());
        assert_eq!(search.filter_input(), "cat -dog");
    }

    #[test]
    fn pulling_a_chip_back_clears_the_message_like_any_change() {
        let mut search = typed("gN: ");
        assert!(search.handle(SearchCommand::Submit).is_none());
        assert_eq!(
            search.validation_error(),
            Some(SearchFilterValidationError::GroupNameMissingValue)
        );
        search.handle(SearchCommand::UnchipLast);
        assert_eq!(search.filter_input(), "gN:");
        assert_eq!(search.validation_error(), None);
    }
}
