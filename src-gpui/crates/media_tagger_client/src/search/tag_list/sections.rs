//! The tags of the list grouped by category (tags v2, stage 10): "Uncategorized" first,
//! then the categories in `position` order, each with its tags in the order the list
//! holds them (by name). A section without tags is not drawn.
//!
//! The list's pages come from the backend in name order and are not cut by category, so
//! a section holds the tags loaded so far; it grows as the next pages load. Which
//! category a tag belongs to is the vocabulary's knowledge (`KnownTags`), not the
//! page's: a tag the vocabulary does not know yet, or whose category is gone, is
//! uncategorized.

use std::collections::HashMap;

use media_tagger_core::models::TagCategory;

/// One section: a category (`None`: uncategorized) and the indices of its tags in the
/// list they were taken from, ascending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagSection {
    pub category: Option<i64>,
    pub tags: Vec<usize>,
}

/// Groups `tags` into sections. `categories` is in position order; `category_of` says
/// which category a tag name belongs to.
pub fn group_by_category<S: AsRef<str>>(
    tags: &[S],
    category_of: impl Fn(&str) -> Option<i64>,
    categories: &[TagCategory],
) -> Vec<TagSection> {
    // Slot 0 is "uncategorized"; the others follow `categories`.
    let slots: HashMap<i64, usize> = categories
        .iter()
        .enumerate()
        .map(|(at, category)| (category.id, at + 1))
        .collect();
    let mut grouped: Vec<Vec<usize>> = vec![Vec::new(); categories.len() + 1];
    for (index, tag) in tags.iter().enumerate() {
        let slot = category_of(tag.as_ref())
            .and_then(|id| slots.get(&id).copied())
            .unwrap_or(0);
        grouped[slot].push(index);
    }
    grouped
        .into_iter()
        .enumerate()
        .filter(|(_, tags)| !tags.is_empty())
        .map(|(slot, tags)| TagSection {
            category: slot.checked_sub(1).map(|at| categories[at].id),
            tags,
        })
        .collect()
}

/// Whether the sections get headers: not when the only section is "uncategorized", so
/// that a library without categories looks as the list always did.
pub fn headers_shown(sections: &[TagSection]) -> bool {
    !matches!(sections, [] | [TagSection { category: None, .. }])
}

/// The indices of the tags in reading order: section by section.
pub fn reading_order(sections: &[TagSection]) -> impl Iterator<Item = usize> + '_ {
    sections
        .iter()
        .flat_map(|section| section.tags.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn category(id: i64, position: i64, name: &str) -> TagCategory {
        TagCategory {
            id,
            name: name.to_owned(),
            position,
            text_color: None,
            bg_color: None,
        }
    }

    fn lookup<'a>(pairs: &'a [(&'a str, i64)]) -> impl Fn(&str) -> Option<i64> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(tag, _)| *tag == name)
                .map(|(_, id)| *id)
        }
    }

    #[test]
    fn uncategorized_comes_first_then_the_categories_in_position_order() {
        let categories = [category(7, 0, "people"), category(3, 1, "places")];
        let tags = ["cat", "dana", "dune", "erin", "fog"];
        let of = lookup(&[("dana", 7), ("erin", 7), ("dune", 3)]);
        let sections = group_by_category(&tags, of, &categories);
        assert_eq!(
            sections,
            [
                TagSection {
                    category: None,
                    tags: vec![0, 4]
                },
                TagSection {
                    category: Some(7),
                    tags: vec![1, 3]
                },
                TagSection {
                    category: Some(3),
                    tags: vec![2]
                },
            ]
        );
        assert!(headers_shown(&sections));
        assert_eq!(
            reading_order(&sections).collect::<Vec<_>>(),
            [0, 4, 1, 3, 2]
        );
    }

    #[test]
    fn empty_sections_are_left_out_and_unknown_categories_count_as_none() {
        let categories = [category(1, 0, "people"), category(2, 1, "places")];
        let tags = ["dana", "ghost"];
        // `ghost` names a category that no longer exists.
        let of = lookup(&[("dana", 2), ("ghost", 99)]);
        let sections = group_by_category(&tags, of, &categories);
        assert_eq!(
            sections.iter().map(|s| s.category).collect::<Vec<_>>(),
            [None, Some(2)]
        );
        assert!(group_by_category(&[] as &[&str], |_| None, &categories).is_empty());
    }

    #[test]
    fn a_library_without_categories_has_one_section_and_no_headers() {
        let tags = ["cat", "dog"];
        let sections = group_by_category(&tags, |_| None, &[]);
        assert_eq!(sections.len(), 1);
        assert!(!headers_shown(&sections));
        assert!(!headers_shown(&[]));
        // Tags that are all categorized keep their header.
        let categories = [category(1, 0, "people")];
        let all = group_by_category(&tags, |_| Some(1), &categories);
        assert!(headers_shown(&all));
    }

    #[test]
    fn a_filtered_list_keeps_its_sections_and_drops_the_empty_ones() {
        use crate::search::tag_list::create_fallback_page;

        let categories = [category(7, 0, "people"), category(3, 1, "places")];
        let known: Vec<String> = ["cat", "dana", "dune", "erin", "fog"]
            .map(String::from)
            .to_vec();
        let of = lookup(&[("dana", 7), ("erin", 7), ("dune", 3)]);
        let all = create_fallback_page(&known, "", 0, 100);
        assert_eq!(group_by_category(&all.items, &of, &categories).len(), 3);
        // "d" matches `dana` and `dune`: no uncategorized tag is left.
        let page = create_fallback_page(&known, "d", 0, 100);
        let sections = group_by_category(&page.items, &of, &categories);
        assert_eq!(
            sections.iter().map(|s| s.category).collect::<Vec<_>>(),
            [Some(7), Some(3)]
        );
        assert!(headers_shown(&sections));
    }

    #[test]
    fn tags_keep_the_order_of_the_list_inside_a_section() {
        let categories = [category(1, 0, "people")];
        let tags = ["b", "a", "c"];
        let sections = group_by_category(&tags, |_| Some(1), &categories);
        assert_eq!(sections[0].tags, [0, 1, 2]);
    }
}
