use std::sync::Arc;

use media_tagger_core::models::{TagCategoryFilter, TagInfo};

use super::{category_filter_matches, CategoryIndexCache};
use crate::search::Cancel;

fn tag(id: i64, name: &str, category: Option<i64>) -> TagInfo {
    TagInfo {
        category_id: category,
        ..TagInfo::plain(id, name)
    }
}

fn vocabulary() -> Arc<Vec<TagInfo>> {
    Arc::new(vec![
        tag(1, "alpha", None),
        tag(2, "dana", Some(10)),
        tag(3, "cat", Some(20)),
        tag(4, "blond", None),
        tag(5, "dina", Some(10)),
    ])
}

fn names(
    cache: &CategoryIndexCache,
    tags: &Arc<Vec<TagInfo>>,
    filter: TagCategoryFilter,
) -> Vec<String> {
    cache.index(tags, filter).tags().to_vec()
}

#[test]
fn an_index_holds_the_subset_in_vocabulary_order() {
    let cache = CategoryIndexCache::new();
    let tags = vocabulary();

    assert_eq!(
        names(&cache, &tags, TagCategoryFilter::All),
        ["alpha", "dana", "cat", "blond", "dina"]
    );
    assert_eq!(
        names(&cache, &tags, TagCategoryFilter::Uncategorized),
        ["alpha", "blond"]
    );
    assert_eq!(
        names(&cache, &tags, TagCategoryFilter::Category(10)),
        ["dana", "dina"]
    );
    assert!(names(&cache, &tags, TagCategoryFilter::Category(99)).is_empty());
}

#[test]
fn an_index_is_reused_while_the_vocabulary_arc_is_the_same() {
    let cache = CategoryIndexCache::new();
    let tags = vocabulary();

    let first = cache.index(&tags, TagCategoryFilter::Category(10));
    let again = cache.index(&tags, TagCategoryFilter::Category(10));
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(cache.builds(), 1);

    // Another filter is built on its own, lazily, and then kept too.
    let other = cache.index(&tags, TagCategoryFilter::Uncategorized);
    assert!(!Arc::ptr_eq(&first, &other));
    assert_eq!(cache.builds(), 2);
    assert!(Arc::ptr_eq(
        &first,
        &cache.index(&tags, TagCategoryFilter::Category(10))
    ));
    assert_eq!(cache.builds(), 2);
}

#[test]
fn a_new_vocabulary_arc_rebuilds_the_indexes_even_with_equal_values() {
    let cache = CategoryIndexCache::new();
    let tags = vocabulary();
    let first = cache.index(&tags, TagCategoryFilter::Uncategorized);

    let same_values = Arc::new((*tags).clone());
    let rebuilt = cache.index(&same_values, TagCategoryFilter::Uncategorized);
    assert!(!Arc::ptr_eq(&first, &rebuilt));
    assert_eq!(cache.builds(), 2);
    assert_eq!(rebuilt.tags(), first.tags());
}

#[test]
fn the_index_searches_only_its_subset() {
    let cache = CategoryIndexCache::new();
    let tags = vocabulary();
    let index = cache.index(&tags, TagCategoryFilter::Category(10));
    let found: Vec<&str> = index
        .search("d", 10, &Cancel::new())
        .unwrap()
        .iter()
        .map(|found| index.tags()[found.index].as_str())
        .collect();
    assert_eq!(found, ["dana", "dina"]);
    let outside = cache.index(&tags, TagCategoryFilter::Uncategorized);
    let found = outside.search("dana", 10, &Cancel::new()).unwrap();
    assert!(found
        .iter()
        .all(|found| outside.tags()[found.index] != "dana"));
}

#[test]
fn the_filter_predicate_matches_the_three_kinds() {
    let plain = tag(1, "a", None);
    let filed = tag(2, "b", Some(3));
    assert!(category_filter_matches(TagCategoryFilter::All, &plain));
    assert!(category_filter_matches(
        TagCategoryFilter::Uncategorized,
        &plain
    ));
    assert!(!category_filter_matches(
        TagCategoryFilter::Uncategorized,
        &filed
    ));
    assert!(category_filter_matches(
        TagCategoryFilter::Category(3),
        &filed
    ));
    assert!(!category_filter_matches(
        TagCategoryFilter::Category(3),
        &plain
    ));
}
