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
    grammar::{parse_filter_tags, parse_search_filter, SearchFilterValidationError},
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

/// A line under the search field that is not a validation error. Cleared by every
/// change of the draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchNotice {
    /// The search named a tag that was renamed, merged into another or deleted, so no
    /// tag has the name any more: its text was cleared.
    TagRemoved { name: String },
}

#[derive(Debug, Clone, Default)]
pub struct Search {
    draft: SearchFilters,
    applied: FilterDescriptor,
    /// Counts the changes of [`Self::applied`].
    applied_version: u64,
    validation_error: Option<SearchFilterValidationError>,
    notice: Option<SearchNotice>,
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

    /// Whether the search bar has any text, active filter toggle, applied filter, or
    /// validation error that the inline `×` Clear button can reset
    /// (`docs/design/layouts.md`).
    pub fn has_clearable_filters(&self) -> bool {
        !self.draft.filter_input.is_empty()
            || self.draft.media_kind.is_some()
            || self.draft.favorites_only
            || self.validation_error.is_some()
            || self.applied != FilterDescriptor::default()
    }

    /// What the search was told that is not an error; cleared by every change of the
    /// draft.
    pub fn notice(&self) -> Option<&SearchNotice> {
        self.notice.as_ref()
    }

    /// No tag is named `name` any more (a rename, a merge, a delete). An applied search
    /// that includes or excludes it would find nothing for a name that is gone: its text
    /// is cleared and submitted, which answers with the filters to apply (the media kind
    /// and favourites stay). A draft that names it but was not applied loses its text
    /// without a submit. Either way the notice says why; otherwise nothing changes.
    pub fn clear_removed_tag(&mut self, name: &str) -> Option<LibraryFilters> {
        let target = name.to_lowercase();
        let names = |tags: &[String]| tags.iter().any(|tag| tag.to_lowercase() == target);
        let notice = SearchNotice::TagRemoved {
            name: name.to_owned(),
        };
        if names(&self.applied.include) || names(&self.applied.exclude) {
            self.update(|draft| draft.filter_input.clear());
            let filters = self.submit();
            self.notice = Some(notice);
            return filters;
        }
        let (include, exclude) = parse_filter_tags(&self.draft.filter_input);
        if names(&include) || names(&exclude) {
            self.update(|draft| draft.filter_input.clear());
            self.notice = Some(notice);
        }
        None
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
        self.notice = None;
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
    fn the_clear_button_shows_for_every_part_of_a_search_it_can_reset() {
        use crate::backend::MediaKind;

        assert!(!Search::new().has_clearable_filters());

        // Text in the draft.
        assert!(typed("cat").has_clearable_filters());

        // An applied search stays clearable once its text is erased without a submit.
        let mut applied = typed("cat");
        applied
            .handle(SearchCommand::Submit)
            .expect("a valid submit");
        assert!(applied.has_clearable_filters());
        applied.handle(SearchCommand::Change(String::new()));
        assert!(applied.filter_input().is_empty());
        assert!(applied.has_clearable_filters());
        applied.handle(SearchCommand::Clear);
        assert!(!applied.has_clearable_filters());

        // A draft kind, favorites toggle and validation error, each on its own.
        let mut kind = Search::new();
        kind.draft.media_kind = Some(MediaKind::Video);
        assert!(kind.has_clearable_filters());
        let mut favorites = Search::new();
        favorites.draft.favorites_only = true;
        assert!(favorites.has_clearable_filters());
        let mut invalid = Search::new();
        invalid.validation_error = Some(SearchFilterValidationError::MetaTagRequiresSolo);
        assert!(invalid.has_clearable_filters());

        // An applied toggle.
        let mut toggled = Search::new();
        toggled.handle(SearchCommand::ApplyFavorites(true));
        assert!(toggled.has_clearable_filters());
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
    fn a_removed_tag_clears_an_applied_search_that_names_it_and_keeps_the_kind() {
        use super::SearchNotice;
        use crate::backend::MediaKind;

        let mut search = typed("cat -DANA");
        search.handle(SearchCommand::ApplyKind(Some(MediaKind::Video)));
        let notice = Some(SearchNotice::TagRemoved {
            name: "dana".into(),
        });

        // A tag the search does not name changes nothing.
        assert!(search.clear_removed_tag("blond").is_none());
        assert_eq!(search.filter_input(), "cat -DANA");
        assert!(search.notice().is_none());

        // An excluded tag counts as named, whatever its case.
        let filters = search.clear_removed_tag("dana").expect("a submit");
        assert_eq!(search.filter_input(), "");
        assert!(search.applied().include.is_empty() && search.applied().exclude.is_empty());
        assert_eq!(search.media_kind(), Some(MediaKind::Video));
        assert_eq!(filters, search.applied().library_filters());
        assert_eq!(search.notice(), notice.as_ref());
        // The next change of the draft lets go of the notice.
        search.handle(SearchCommand::Change("c".into()));
        assert!(search.notice().is_none());
    }

    #[test]
    fn a_removed_tag_in_a_draft_that_was_not_applied_empties_the_draft_only() {
        let mut search = typed("cat");
        search.handle(SearchCommand::Submit).expect("applied");
        search.handle(SearchCommand::Change("cat dana".into()));
        assert!(search.clear_removed_tag("dana").is_none());
        assert_eq!(search.filter_input(), "");
        assert_eq!(search.applied().include, ["cat"]);
        assert_eq!(search.applied_version(), 1);
        assert!(search.notice().is_some());
    }

    #[test]
    fn a_removed_unicode_tag_clears_applied_and_draft_searches_case_insensitively() {
        use super::SearchNotice;
        use crate::backend::MediaKind;

        let mut search = typed("cat -Żółw");
        search.handle(SearchCommand::ApplyKind(Some(MediaKind::Video)));
        let filters = search
            .clear_removed_tag("żółw")
            .expect("Unicode case folding matches applied tag");
        assert_eq!(search.filter_input(), "");
        assert!(search.applied().include.is_empty() && search.applied().exclude.is_empty());
        assert_eq!(search.media_kind(), Some(MediaKind::Video));
        assert_eq!(filters, search.applied().library_filters());
        assert_eq!(
            search.notice(),
            Some(&SearchNotice::TagRemoved {
                name: "żółw".into(),
            })
        );

        let mut applied_lower = typed("żółw");
        applied_lower
            .handle(SearchCommand::Submit)
            .expect("applied");
        assert!(applied_lower.clear_removed_tag("ŻÓŁW").is_some());
        assert_eq!(applied_lower.filter_input(), "");
        assert!(applied_lower.applied().include.is_empty());

        let mut draft_only = typed("cat");
        draft_only.handle(SearchCommand::Submit).expect("applied");
        draft_only.handle(SearchCommand::Change("cat Żółw".into()));
        assert!(draft_only.clear_removed_tag("żółw").is_none());
        assert_eq!(draft_only.filter_input(), "");
        assert_eq!(draft_only.applied().include, ["cat"]);
        assert_eq!(draft_only.applied_version(), 1);
        assert_eq!(
            draft_only.notice(),
            Some(&SearchNotice::TagRemoved {
                name: "żółw".into(),
            })
        );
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
