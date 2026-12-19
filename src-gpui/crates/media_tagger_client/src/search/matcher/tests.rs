// Expected highlights are lists of byte ranges, one range being a common answer.
#![allow(clippy::single_range_in_vec_init)]

use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
    time::Instant,
};

use super::{
    build_tag_suggestions, build_tag_suggestions_with, is_meta_filter_query, Cancel, Cancelled,
    TagIndex,
};
use crate::search::active_token::{read_active_token, ActiveToken};

fn index(tags: &[&str]) -> TagIndex {
    TagIndex::new(Arc::new(tags.iter().map(|tag| (*tag).to_owned()).collect()))
}

fn token(query: &str) -> ActiveToken {
    ActiveToken {
        start: 0,
        end: query.len(),
        query: query.into(),
        negative: false,
        literal: false,
    }
}

fn values(tags: &[&str], token: Option<&ActiveToken>, used: &[&str], limit: usize) -> Vec<String> {
    let used: BTreeSet<String> = used.iter().map(|tag| (*tag).to_owned()).collect();
    build_tag_suggestions_with(
        token,
        &used,
        &HashSet::new(),
        &index(tags),
        20,
        limit,
        &Cancel::new(),
    )
    .expect("not cancelled")
    .into_iter()
    .map(|suggestion| suggestion.value)
    .collect()
}

#[test]
fn no_token_no_suggestions() {
    assert!(values(&["cat", "car"], None, &[], 8).is_empty());
}

#[test]
fn duplicates_and_used_tags_are_left_out() {
    let found = values(
        &["Cat", "cat", "car", "camera"],
        Some(&token("ca")),
        &["car"],
        10,
    );
    let lower: Vec<String> = found.iter().map(|value| value.to_lowercase()).collect();
    assert!(lower.contains(&"cat".to_owned()));
    assert!(!lower.contains(&"car".to_owned()));
    let unique: HashSet<_> = lower.iter().collect();
    assert_eq!(unique.len(), lower.len());
}

#[test]
fn the_exact_query_stays_even_when_used() {
    assert_eq!(values(&["cat"], Some(&token("cat")), &["cat"], 8), ["cat"]);
}

#[test]
fn the_suggestion_limit_holds() {
    assert_eq!(
        values(
            &["cat", "car", "camera", "cabin"],
            Some(&token("ca")),
            &[],
            2
        )
        .len(),
        2
    );
}

#[test]
fn operator_queries_get_no_suggestions() {
    assert!(values(&["tags", "tagstone", "cat"], Some(&token("tags")), &[], 8).is_empty());
    assert!(values(
        &["gn:trip", "trip-2026", "cat"],
        Some(&token("gN:trip-2026")),
        &[],
        8
    )
    .is_empty());
    for query in ["gn", "GN:x", "tags:", "Tags:3"] {
        assert!(is_meta_filter_query(query), "{query}");
    }
    for query in ["gnu", "tagsx", "-tags"] {
        assert!(!is_meta_filter_query(query), "{query}");
    }
}

#[test]
fn quoted_operators_get_suggestions_in_vocabulary_order() {
    let token = read_active_token("-\"tags\"", 5).expect("a token");
    assert!(token.literal && token.negative);
    assert_eq!(
        values(&["tags", "tags:3"], Some(&token), &[], 8),
        ["tags", "tags:3"]
    );
}

#[test]
fn prefixes_rank_before_later_substrings_and_fuzzy_matches() {
    let found = values(
        &["scatter", "tomcat", "cat", "cart", "category", "dog"],
        Some(&token("cat")),
        &[],
        8,
    );
    // Exact and prefix matches score 0 (vocabulary order between them), a match one
    // character late 0.01, a fuzzy one a third, a later substring by its distance.
    assert_eq!(found, ["cat", "category", "scatter", "tomcat", "cart"]);
}

#[test]
fn a_two_letter_query_needs_an_exact_substring() {
    assert_eq!(
        values(&["cat", "car", "dog", "cb"], Some(&token("ca")), &[], 8),
        ["cat", "car"]
    );
    assert_eq!(
        values(&["trip-2026", "cat"], Some(&token("2026")), &[], 8),
        ["trip-2026"]
    );
}

#[test]
fn hard_exclusions_do_not_count_against_the_search_limit() {
    let tags: Vec<String> = (0..25).map(|i| format!("cat{i:02}")).collect();
    let tags: Vec<&str> = tags.iter().map(String::as_str).collect();
    let excluded: HashSet<String> = tags[..5].iter().map(|tag| (*tag).to_owned()).collect();
    let found = build_tag_suggestions_with(
        Some(&token("cat")),
        &BTreeSet::new(),
        &excluded,
        &index(&tags),
        20,
        30,
        &Cancel::new(),
    )
    .expect("not cancelled");
    assert_eq!(found.len(), 20);
    assert_eq!(found[0].value, "cat05");
}

#[test]
fn highlights_are_the_matched_characters_as_byte_ranges() {
    let index = index(&["scatter", "żółw-cat", "cart"]);
    assert_eq!(index.highlight(0, "cat"), [1..4]);
    assert_eq!(index.highlight(1, "cat"), [8..11]);
    // c-a-r-t against "cat": c and a match, t after a skipped r.
    assert_eq!(index.highlight(2, "cat"), [0..2, 3..4]);
    let found = build_tag_suggestions(
        Some(&token("żół")),
        &BTreeSet::new(),
        &HashSet::new(),
        &index,
        &Cancel::new(),
    )
    .expect("not cancelled");
    assert_eq!(found[0].value, "żółw-cat");
    assert_eq!(found[0].ranges, [0..6]);
}

#[test]
fn a_cancelled_search_stops() {
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(index(&["cat"]).search("cat", 8, &cancel), Err(Cancelled));
}

/// Acceptance criterion of E12: typing does not block the interface with 100,000 tags.
/// The search runs on the executor; this measures one search and the index build.
#[test]
fn a_hundred_thousand_tags_are_searched_in_the_background_budget() {
    let tags: Vec<String> = (0..100_000)
        .map(|i| format!("tag-{:05}-{}", i, ["cat", "dog", "landscape", "x"][i % 4]))
        .collect();
    let built = Instant::now();
    let index = TagIndex::new(Arc::new(tags));
    let build = built.elapsed();
    let searched = Instant::now();
    let found = build_tag_suggestions(
        Some(&token("lands")),
        &BTreeSet::new(),
        &HashSet::new(),
        &index,
        &Cancel::new(),
    )
    .expect("not cancelled");
    let search = searched.elapsed();
    eprintln!("100k tags: index {build:?}, search {search:?}");
    assert_eq!(found.len(), 8);
    assert!(search.as_secs_f64() < 5.0, "{search:?}");
}

#[test]
fn a_cancel_flag_equals_its_clones_and_no_other() {
    let flag = Cancel::new();
    assert_eq!(flag, flag.clone());
    assert_ne!(flag, Cancel::new());
}

#[test]
fn an_index_counts_its_tags() {
    let three = index(&["cat", "car", "dog"]);
    assert_eq!(three.len(), 3);
    assert!(!three.is_empty());
    let none = index(&[]);
    assert_eq!(none.len(), 0);
    assert!(none.is_empty());
}

#[test]
fn a_limit_of_zero_or_an_empty_query_finds_nothing() {
    let index = index(&["cat", "car"]);
    assert_eq!(index.search("ca", 0, &Cancel::new()), Ok(Vec::new()));
    assert_eq!(index.search("", 5, &Cancel::new()), Ok(Vec::new()));
}

#[test]
fn a_search_returns_the_best_limit_matches_in_score_order() {
    let found = |tags: &[&str], limit: usize| -> Vec<usize> {
        index(tags)
            .search("cat", limit, &Cancel::new())
            .expect("not cancelled")
            .into_iter()
            .map(|found| found.index)
            .collect()
    };
    // One match more than the limit: the last of equal scores goes.
    assert_eq!(found(&["cat", "cat2", "cat3"], 2), [0, 1]);
    // Scores 0.02, 0, 0.01, 0, 0.01: the best two, then the best three.
    let tags = ["xxcat", "cat", "scat", "cats", "xcat"];
    assert_eq!(found(&tags, 2), [1, 3]);
    assert_eq!(found(&tags, 3), [1, 3, 2]);
    assert_eq!(found(&tags, 5), [1, 3, 2, 4, 0]);
    assert_eq!(found(&tags, 9), [1, 3, 2, 4, 0]);
}

/// `errors / query length + start / 100`, 0 for an exact prefix.
#[test]
fn a_match_scores_its_errors_over_the_query_length_plus_its_start_over_100() {
    let scores = |tags: &[&str], query: &str| -> Vec<(usize, f64)> {
        index(tags)
            .search(query, 20, &Cancel::new())
            .expect("not cancelled")
            .into_iter()
            .map(|found| (found.index, found.score))
            .collect()
    };
    let close = |found: f64, expected: f64| (found - expected).abs() < 1e-9;
    // A prefix, two characters in, a substitution, a skipped text character; "dog" and
    // "cxx" are past the threshold.
    let found = scores(&["cat", "xxcat", "cbt", "coat", "dog", "cxx"], "cat");
    let indexes: Vec<usize> = found.iter().map(|(index, _)| *index).collect();
    assert_eq!(indexes, [0, 1, 2, 3]);
    assert!(close(found[0].1, 0.0), "{found:?}");
    assert!(close(found[1].1, 0.02), "{found:?}");
    assert!(close(found[2].1, 1.0 / 3.0), "{found:?}");
    assert!(close(found[3].1, 1.0 / 3.0), "{found:?}");
    // One character too many in the query: one error over four.
    let found = scores(&["cat"], "caxt");
    assert!(close(found[0].1, 0.25), "{found:?}");
    // A match that drops the query's last character starts where its first matched
    // character is: "cat" at 2, not the c at 0.
    let found = scores(&["cxcat"], "cats");
    assert!(close(found[0].1, 0.25 + 0.02), "{found:?}");
}

#[test]
fn highlights_follow_the_best_alignment_through_every_kind_of_error() {
    let index = index(&["cat", "coat", "xxcatyy", "ŻÓŁW"]);
    // The query has a character the tag lacks: c, a and t match.
    let extra = TagIndex::new(Arc::new(vec!["cat".to_owned()]));
    assert_eq!(extra.highlight(0, "caxt"), [0..3]);
    // The tag has a character the query lacks.
    assert_eq!(index.highlight(1, "cat"), [0..1, 2..4]);
    // A substitution is not highlighted.
    let substituted = TagIndex::new(Arc::new(vec!["cat".to_owned()]));
    assert_eq!(substituted.highlight(0, "cbt"), [0..1, 2..3]);
    // An exact substring in the middle of a longer tag.
    assert_eq!(index.highlight(2, "cat"), [2..5]);
    // Another case, and characters of two bytes: Ó and Ł touch W, so one range.
    assert_eq!(index.highlight(3, "ółw"), [2..7]);
    assert_eq!(index.highlight(3, "ÓŁ"), [2..6]);
}

#[test]
fn used_tags_count_against_the_search_limit() {
    let tags = ["cat1", "cat2", "cat3"];
    let used: BTreeSet<String> = ["cat1".to_owned()].into();
    // An exclusion that matches nothing: the search asks for one match more.
    let excluded: HashSet<String> = ["zzz".to_owned()].into();
    let found = build_tag_suggestions_with(
        Some(&token("cat")),
        &used,
        &excluded,
        &index(&tags),
        2,
        10,
        &Cancel::new(),
    )
    .expect("not cancelled");
    let found: Vec<&str> = found.iter().map(|found| found.value.as_str()).collect();
    assert_eq!(found, ["cat2"], "the third match is past the search limit");
}

/// A match needs errors up to 0.35 of the query's length: a tag with only the first
/// letter of a longer query is no match.
#[test]
fn a_tag_with_only_the_first_letter_of_a_longer_query_is_no_match() {
    assert_eq!(
        index(&["c"]).search("cats", 8, &Cancel::new()),
        Ok(Vec::new())
    );
}

#[test]
fn a_missing_last_query_character_is_a_skipped_one_in_a_short_tag() {
    let index = index(&["xca"]);
    // c and a match, t is skipped: 1/3 plus a start one character in is within 0.35.
    let found = index
        .search("cat", 8, &Cancel::new())
        .expect("not cancelled");
    assert_eq!(
        found.iter().map(|found| found.index).collect::<Vec<_>>(),
        [0]
    );
    assert_eq!(index.highlight(0, "cat"), [1..3]);
}

#[test]
fn highlights_hold_with_two_errors_in_a_longer_query() {
    // "lanscapes" against "landscape": d is a skipped text character, the last s a
    // skipped query character; 2/9 errors from the start.
    let index = index(&["landscape"]);
    let found = index
        .search("lanscapes", 8, &Cancel::new())
        .expect("not cancelled");
    assert_eq!(
        found.iter().map(|found| found.index).collect::<Vec<_>>(),
        [0]
    );
    assert_eq!(index.highlight(0, "lanscapes"), [0..3, 4..9]);
}

#[test]
fn a_wrong_or_extra_first_query_character_is_not_highlighted() {
    let index = index(&["cat"]);
    for query in ["kat", "xcat"] {
        let found = index
            .search(query, 8, &Cancel::new())
            .expect("not cancelled");
        assert_eq!(found.len(), 1, "{query}");
    }
    assert_eq!(index.highlight(0, "kat"), [1..3]);
    assert_eq!(index.highlight(0, "xcat"), [0..3]);
}

/// Verifies the banded/prefiltered `TagIndex::search` produces the exact same
/// ordered `(index, score)` results as an unoptimized reference Sellers DP across
/// short, fuzzy, repeated-character, long-offset, and Unicode vocabularies.
#[test]
fn optimized_search_matches_reference_dp_exactly() {
    use super::{score, Cell, FuzzyMatch, THRESHOLD};

    fn ref_best_score(pattern: &[char], text: &[char]) -> Option<f64> {
        let m = pattern.len();
        let mut prev: Vec<Cell> = (0..=m)
            .map(|row| Cell {
                errors: row as u32,
                start: 0,
            })
            .collect();
        let mut curr = vec![
            Cell {
                errors: 0,
                start: 0
            };
            m + 1
        ];
        let mut best: Option<f64> = None;
        for (column, &c) in text.iter().enumerate() {
            curr[0] = Cell {
                errors: 0,
                start: column as u32 + 1,
            };
            for row in 1..=m {
                let diag = prev[row - 1];
                let sub = Cell {
                    errors: diag.errors + u32::from(pattern[row - 1] != c),
                    start: if row == 1 { column as u32 } else { diag.start },
                };
                let skip_t = Cell {
                    errors: prev[row].errors + 1,
                    start: prev[row].start,
                };
                let skip_p = Cell {
                    errors: curr[row - 1].errors + 1,
                    start: curr[row - 1].start,
                };
                curr[row] = sub.better(skip_t).better(skip_p);
            }
            let end = curr[m];
            let cand = score(end.errors, end.start, m);
            if cand <= THRESHOLD && best.is_none_or(|b| cand < b) {
                best = Some(cand);
            }
            std::mem::swap(&mut prev, &mut curr);
        }
        best
    }

    let mut vocab: Vec<String> = vec![
        "a".into(),
        "ab".into(),
        "cat".into(),
        "coat".into(),
        "cbt".into(),
        "cats".into(),
        "xxcat".into(),
        "żółw".into(),
        "ŻÓŁW_długi_tag".into(),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa_cat".into(),
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb_cat".into(),
        "land_scape_photo_2026".into(),
        "zzzzzz".into(),
        "zz_aa_zz".into(),
        "東京_photo".into(),
    ];
    let parts = [
        "cat", "dog", "land", "scape", "port", "rait", "sun", "set", "night", "macro", "żół",
        "123", "xyz", "aaa", "bbb", "foo", "bar", "qux",
    ];
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..800 {
        let count = 1 + (next() as usize % 5);
        let mut tag = String::new();
        for p in 0..count {
            if p > 0 {
                tag.push(if next() % 2 == 0 { '_' } else { '-' });
            }
            tag.push_str(parts[next() as usize % parts.len()]);
        }
        vocab.push(tag);
    }

    let index = TagIndex::new(Arc::new(vocab.clone()));
    let queries = [
        "a",
        "c",
        "ca",
        "at",
        "cat",
        "cbt",
        "caxt",
        "cats",
        "land",
        "lanscap",
        "portrait",
        "zzzzzz",
        "aaaaaa",
        "żółw",
        "ółw",
        "東京",
        "xyz_123",
        "nonexistent_tag_xyz",
        "foo-bar-qux",
    ];
    for query in queries {
        let pattern: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
        let mut expected: Vec<FuzzyMatch> = vocab
            .iter()
            .enumerate()
            .filter_map(|(i, tag)| {
                let text: Vec<char> = tag.chars().flat_map(char::to_lowercase).collect();
                ref_best_score(&pattern, &text).map(|s| FuzzyMatch { index: i, score: s })
            })
            .collect();
        expected.sort_by(|a, b| a.score.total_cmp(&b.score).then(a.index.cmp(&b.index)));

        for limit in [1, 5, 20, 100] {
            let mut exp = expected.clone();
            exp.truncate(limit);
            let actual = index.search(query, limit, &Cancel::new()).unwrap();
            assert_eq!(actual, exp, "mismatch for query={query:?} limit={limit}");
        }
    }
}
