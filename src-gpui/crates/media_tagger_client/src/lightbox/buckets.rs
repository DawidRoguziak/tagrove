//! The lightbox's tag fields by category (plan "tags v2", "Kategorie", decisions 1–3).
//!
//! The side panel shows the general "Tags" field first, then one field per category in
//! `position` order. A tag's chip goes in the field of its category (the vocabulary's
//! `TagInfo::category_id`); a tag without one, and a tag the vocabulary does not know
//! (yet), goes in the general field. Meta-tags are never shown (decision 3).
//!
//! What a field accepts:
//! - the general field takes every valid name, and suggests the tags without a
//!   category only (decision 2); the exact name of a categorized tag still assigns it,
//!   and its chip shows in that category's field;
//! - a category's field takes a tag of that category, or a new name, which the save
//!   creates in that category (`set_asset_tags` with `new_tags_category`); the name of a
//!   tag of another category, or of a tag without one, is refused with a notice.
//!
//! The save still sends the complete tag list of the medium: the fields are views of
//! one list, so the lightbox's write queue and its "publish the canonical result" rule
//! stay as they are.

use media_tagger_core::models::{TagCategory, TagCategoryFilter};

use crate::library::KnownTags;

/// One tag field of the side panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum TagField {
    /// The general "Tags" field.
    #[default]
    General,
    /// The field of the category with this ID.
    Category(i64),
}

impl TagField {
    /// The category whose field this is.
    pub const fn category(self) -> Option<i64> {
        match self {
            Self::General => None,
            Self::Category(id) => Some(id),
        }
    }

    /// The tags the field suggests.
    pub const fn filter(self) -> TagCategoryFilter {
        match self {
            Self::General => TagCategoryFilter::Uncategorized,
            Self::Category(id) => TagCategoryFilter::Category(id),
        }
    }
}

/// The chips of one field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagBucket {
    pub field: TagField,
    /// The category's name; `None` for the general field.
    pub name: Option<String>,
    /// The medium's tags of this field, in the medium's order.
    pub tags: Vec<String>,
}

/// The medium's `tags` by field: the general field first, then one per category of
/// `categories` (in `position` order), each also when it has no tag.
/// `category_of(tag)` is the category of a known tag.
pub fn tag_buckets(
    tags: &[String],
    categories: &[TagCategory],
    category_of: impl Fn(&str) -> Option<i64>,
) -> Vec<TagBucket> {
    let mut buckets = Vec::with_capacity(categories.len() + 1);
    buckets.push(TagBucket {
        field: TagField::General,
        name: None,
        tags: Vec::new(),
    });
    buckets.extend(categories.iter().map(|category| TagBucket {
        field: TagField::Category(category.id),
        name: Some(category.name.clone()),
        tags: Vec::new(),
    }));
    for tag in tags {
        let at = category_of(tag)
            .and_then(|id| categories.iter().position(|category| category.id == id))
            .map_or(0, |position| position + 1);
        buckets[at].tags.push(tag.clone());
    }
    buckets
}

/// The side panel's quick category filter shows from this many fields on (the general
/// field and two categories).
pub const CATEGORY_FILTER_MIN_BUCKETS: usize = 3;

/// The quick category filter's query as it is matched: the field's text trimmed and
/// lowercased, or empty (match everything) when `buckets` fields are too few to show the
/// filter.
pub fn category_filter_query(buckets: usize, text: &str) -> String {
    if buckets >= CATEGORY_FILTER_MIN_BUCKETS {
        text.trim().to_lowercase()
    } else {
        String::new()
    }
}

impl TagBucket {
    /// Whether the quick category filter keeps this field: an empty `query` keeps every
    /// field, else the field's shown `title` or one of its tags contains `query`
    /// (from [`category_filter_query`]) without regard to case.
    pub fn matches_filter(&self, title: &str, query: &str) -> bool {
        query.is_empty()
            || title.to_lowercase().contains(query)
            || self
                .tags
                .iter()
                .any(|tag| tag.to_lowercase().contains(query))
    }
}

/// [`tag_buckets`] over the vocabulary.
pub fn tag_buckets_of(tags: &[String], known: &KnownTags) -> Vec<TagBucket> {
    tag_buckets(tags, known.categories(), |tag| {
        known.info_by_name(tag).and_then(|info| info.category_id)
    })
}

/// Whether a tag typed into a field may be assigned there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Assign it; a new name is created in the field's category.
    Allowed,
    /// It is a tag of another category (`Some`) or of none (`None`): refused.
    Elsewhere(Option<i64>),
}

/// Where `tag` may go when typed into `field`. `known(tag)`: `None` for a name no tag
/// has, else the category of the tag (`Some(None)`: none).
pub fn placement(field: TagField, known: Option<Option<i64>>) -> Placement {
    match (field, known) {
        (TagField::General, _) | (TagField::Category(_), None) => Placement::Allowed,
        (TagField::Category(id), Some(category)) if category == Some(id) => Placement::Allowed,
        (TagField::Category(_), Some(category)) => Placement::Elsewhere(category),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn category(id: i64, name: &str, position: i64) -> TagCategory {
        TagCategory {
            id,
            name: name.to_owned(),
            position,
            text_color: None,
            bg_color: None,
        }
    }

    fn list(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|tag| (*tag).to_owned()).collect()
    }

    #[test]
    fn the_category_filter_query_is_trimmed_lowercased_and_shown_from_three_fields() {
        assert_eq!(category_filter_query(3, "  PeO "), "peo");
        assert_eq!(category_filter_query(4, "Hair"), "hair");
        assert_eq!(
            category_filter_query(2, "Hair"),
            "",
            "two fields show no filter"
        );
        assert_eq!(category_filter_query(3, "   "), "");
    }

    #[test]
    fn the_category_filter_keeps_a_field_by_its_title_or_any_of_its_tags() {
        let bucket = TagBucket {
            field: TagField::Category(7),
            name: Some("People".to_owned()),
            tags: list(&["Dana", "eve"]),
        };
        assert!(
            bucket.matches_filter("People", ""),
            "an empty query keeps every field"
        );
        assert!(bucket.matches_filter("People", "peo"), "title, any case");
        assert!(bucket.matches_filter("People", "dan"), "tag, any case");
        assert!(bucket.matches_filter("People", "eve"));
        assert!(!bucket.matches_filter("People", "blond"));
        let empty = TagBucket {
            tags: Vec::new(),
            ..bucket
        };
        assert!(
            empty.matches_filter("People", "ople"),
            "a field without tags by its title"
        );
        assert!(!empty.matches_filter("People", "dana"));
    }

    #[test]
    fn tags_go_in_the_field_of_their_category_in_position_order() {
        let categories = [category(7, "People", 0), category(3, "Hair", 1)];
        let category_of = |tag: &str| match tag {
            "dana" | "eve" => Some(7),
            "blond" => Some(3),
            // A category the vocabulary no longer lists.
            "odd" => Some(99),
            _ => None,
        };
        let buckets = tag_buckets(
            &list(&["cat", "dana", "blond", "new", "eve", "odd"]),
            &categories,
            category_of,
        );
        assert_eq!(
            buckets,
            [
                TagBucket {
                    field: TagField::General,
                    name: None,
                    tags: list(&["cat", "new", "odd"]),
                },
                TagBucket {
                    field: TagField::Category(7),
                    name: Some("People".into()),
                    tags: list(&["dana", "eve"]),
                },
                TagBucket {
                    field: TagField::Category(3),
                    name: Some("Hair".into()),
                    tags: list(&["blond"]),
                },
            ]
        );
        // Every category has its field, also without tags.
        let empty = tag_buckets(&[], &categories, category_of);
        assert_eq!(empty.len(), 3);
        assert!(empty.iter().all(|bucket| bucket.tags.is_empty()));
    }

    #[test]
    fn a_field_suggests_its_own_subset() {
        assert_eq!(TagField::General.filter(), TagCategoryFilter::Uncategorized);
        assert_eq!(
            TagField::Category(7).filter(),
            TagCategoryFilter::Category(7)
        );
        assert_eq!(TagField::Category(7).category(), Some(7));
        assert_eq!(TagField::General.category(), None);
    }

    #[test]
    fn a_category_field_refuses_the_tags_of_another_one() {
        let people = TagField::Category(7);
        assert_eq!(placement(people, None), Placement::Allowed, "a new name");
        assert_eq!(placement(people, Some(Some(7))), Placement::Allowed);
        assert_eq!(
            placement(people, Some(Some(3))),
            Placement::Elsewhere(Some(3))
        );
        assert_eq!(
            placement(people, Some(None)),
            Placement::Elsewhere(None),
            "a tag without a category belongs to the general field"
        );
        for known in [None, Some(None), Some(Some(3))] {
            assert_eq!(placement(TagField::General, known), Placement::Allowed);
        }
    }

    /// The fields of a medium over the vocabulary the library read: the category of a
    /// known tag decides its field.
    #[test]
    fn the_vocabulary_puts_a_known_tag_in_the_field_of_its_category() {
        use std::sync::Arc;

        use media_tagger_core::models::{TagInfo, TagListPage};

        use crate::{
            backend::FakeBackend,
            exec::{Executor, ManualExecutor},
            library::{VocabularyInput, VocabularyRunner},
            model::Driver,
        };

        let backend = Arc::new(FakeBackend::new());
        backend
            .on_list_tags(|_, _, _| {
                Ok(TagListPage {
                    items: vec![
                        TagInfo::plain(1, "cat"),
                        TagInfo {
                            category_id: Some(7),
                            ..TagInfo::plain(2, "dana")
                        },
                    ],
                    total: 2,
                })
            })
            .on_list_tag_categories(|| Ok(vec![category(7, "People", 0)]));
        let executor = Arc::new(ManualExecutor::new());
        let mut driver = Driver::new(
            KnownTags::new(),
            VocabularyRunner::new(backend),
            executor.clone() as Arc<dyn Executor>,
        );
        driver.handle(VocabularyInput::Refresh { ticket: None });
        while executor.run_all() > 0 || driver.pump() > 0 {}

        assert_eq!(
            tag_buckets_of(&list(&["cat", "dana", "new"]), driver.model()),
            [
                TagBucket {
                    field: TagField::General,
                    name: None,
                    tags: list(&["cat", "new"]),
                },
                TagBucket {
                    field: TagField::Category(7),
                    name: Some("People".into()),
                    tags: list(&["dana"]),
                },
            ]
        );
    }
}
