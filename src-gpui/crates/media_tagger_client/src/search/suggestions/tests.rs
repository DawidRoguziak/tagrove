//! `SuggestionClient.test.ts`, with the worker replaced by the effects of the model.

use std::sync::Arc;

use super::{
    EditorId, SuggestionClient, SuggestionContext, SuggestionEffect, SuggestionEvent,
    SuggestionFailure, SuggestionIndexCache, SuggestionInput, SuggestionRequest, SuggestionScope,
};
use crate::{
    model::Model,
    search::{active_token::read_active_token, matcher::TagSuggestion},
};

fn request(text: &str, retry: u64) -> SuggestionRequest {
    SuggestionRequest {
        context: SuggestionContext {
            token: read_active_token(text, text.len()),
            ..SuggestionContext::default()
        },
        retry,
    }
}

fn vocabulary(tags: &[&str]) -> Arc<Vec<String>> {
    Arc::new(tags.iter().map(|tag| (*tag).to_owned()).collect())
}

fn search(
    client: &mut SuggestionClient,
    editor: EditorId,
    tags: &Arc<Vec<String>>,
    text: &str,
) -> Vec<SuggestionEffect> {
    client.handle(SuggestionInput::Search {
        editor,
        vocabulary: Arc::clone(tags),
        request: request(text, 0),
    })
}

fn job(effects: &[SuggestionEffect]) -> u64 {
    match effects {
        [SuggestionEffect::Search { job, .. }] => *job,
        other => panic!("expected one search, got {other:?}"),
    }
}

fn answer(client: &mut SuggestionClient, job: u64, value: &str) -> Vec<SuggestionEffect> {
    client.handle(SuggestionInput::Answered {
        job,
        result: Ok(Ok(vec![TagSuggestion {
            value: value.into(),
            ranges: Vec::new(),
        }])),
    })
}

fn settled(
    client: &mut SuggestionClient,
) -> Vec<(EditorId, Result<Vec<String>, SuggestionFailure>)> {
    client
        .take_events()
        .into_iter()
        .map(|SuggestionEvent::Settled { editor, result, .. }| {
            (
                editor,
                result.map(|items| items.iter().map(|item| item.value.clone()).collect()),
            )
        })
        .collect()
}

#[test]
fn one_search_runs_and_queued_requests_coalesce_per_editor() {
    let mut client = SuggestionClient::new();
    let (one, two) = (EditorId::next(), EditorId::next());
    let tags = vocabulary(&["cat", "car"]);
    let first = job(&search(&mut client, one, &tags, "ca"));
    assert!(search(&mut client, two, &tags, "c").is_empty());
    assert!(search(&mut client, two, &tags, "car").is_empty());
    assert_eq!(
        client.queued(),
        1,
        "the newer request of two replaced its older one"
    );

    let next = job(&answer(&mut client, first, "cat"));
    assert_eq!(settled(&mut client), [(one, Ok(vec!["cat".to_owned()]))]);
    assert!(answer(&mut client, next, "car").is_empty());
    assert_eq!(settled(&mut client), [(two, Ok(vec!["car".to_owned()]))]);
    assert_eq!(client.indexed_versions(), 1, "one vocabulary, one index");
}

#[test]
fn a_newer_request_stops_the_running_one_and_drops_its_answer() {
    let mut client = SuggestionClient::new();
    let editor = EditorId::next();
    let tags = vocabulary(&["cat"]);
    let effects = search(&mut client, editor, &tags, "c");
    let SuggestionEffect::Search {
        job: first, cancel, ..
    } = &effects[0];
    assert!(search(&mut client, editor, &tags, "ca").is_empty());
    assert!(cancel.is_cancelled());
    let second = job(&answer(&mut client, *first, "obsolete"));
    assert!(settled(&mut client).is_empty());
    answer(&mut client, second, "cat");
    assert_eq!(settled(&mut client), [(editor, Ok(vec!["cat".to_owned()]))]);
}

#[test]
fn old_vocabulary_requests_are_dropped_and_a_failure_lasts_until_retry() {
    let mut client = SuggestionClient::new();
    let editor = EditorId::next();
    let other = EditorId::next();
    let old = vocabulary(&["old"]);
    let new = vocabulary(&["cat"]);
    let first = job(&search(&mut client, editor, &old, "o"));
    assert!(search(&mut client, other, &new, "c").is_empty());
    assert_eq!(client.version(), 2);
    let second = job(&answer(&mut client, first, "old"));
    assert!(
        settled(&mut client).is_empty(),
        "an answer for an old vocabulary is dropped"
    );

    assert!(client
        .handle(SuggestionInput::Answered {
            job: second,
            result: Err(SuggestionFailure),
        })
        .is_empty());
    assert_eq!(settled(&mut client), [(other, Err(SuggestionFailure))]);
    assert!(search(&mut client, other, &new, "ca").is_empty());
    assert_eq!(settled(&mut client), [(other, Err(SuggestionFailure))]);

    client.handle(SuggestionInput::Retry);
    let retried = job(&search(&mut client, other, &new, "ca"));
    answer(&mut client, retried, "cat");
    assert_eq!(settled(&mut client), [(other, Ok(vec!["cat".to_owned()]))]);
}

#[test]
fn disposal_settles_nothing_and_takes_no_new_request() {
    let mut client = SuggestionClient::new();
    let (one, two) = (EditorId::next(), EditorId::next());
    let tags = vocabulary(&["cat"]);
    let first = job(&search(&mut client, one, &tags, "c"));
    search(&mut client, two, &tags, "c");
    client.handle(SuggestionInput::Dispose);
    assert!(answer(&mut client, first, "late").is_empty());
    assert!(search(&mut client, one, &tags, "ca").is_empty());
    assert!(settled(&mut client).is_empty());
    assert!(!client.is_searching());
}

#[test]
fn the_same_vocabulary_is_not_indexed_again() {
    let mut client = SuggestionClient::new();
    let editor = EditorId::next();
    let tags = vocabulary(&["cat", "dog"]);
    for _ in 0..20 {
        let id = job(&search(&mut client, editor, &tags, "ca"));
        answer(&mut client, id, "cat");
    }
    assert_eq!(client.indexed_versions(), 1);
    let id = job(&search(
        &mut client,
        editor,
        &vocabulary(&["cat", "new"]),
        "ca",
    ));
    answer(&mut client, id, "cat");
    assert_eq!(client.indexed_versions(), 2);
}

#[test]
fn events_are_taken_per_editor() {
    let mut client = SuggestionClient::new();
    let (one, two) = (EditorId::next(), EditorId::next());
    let tags = vocabulary(&["cat"]);
    let first = job(&search(&mut client, one, &tags, "c"));
    search(&mut client, two, &tags, "c");
    let second = job(&answer(&mut client, first, "cat"));
    answer(&mut client, second, "cat");
    assert_eq!(client.take_events_for(two).len(), 1);
    assert_eq!(client.take_events_for(two).len(), 0);
    assert_eq!(client.take_events().len(), 1);
}

/// Plan "tags v2", decision 2: a scoped request searches only its category's tags (or
/// the uncategorized ones), with the index built on the executor and kept for the
/// same tag list.
#[test]
fn a_scoped_request_suggests_only_its_category() {
    use media_tagger_core::models::{TagCategoryFilter, TagInfo};

    use super::{SuggestionRunner, SuggestionScope};
    use crate::{
        exec::{Executor, ManualExecutor},
        model::Driver,
    };

    let tag = |id: i64, name: &str, category_id: Option<i64>| TagInfo {
        category_id,
        ..TagInfo::plain(id, name)
    };
    let definitions = Arc::new(vec![
        tag(1, "dart", None),
        tag(2, "dana", Some(7)),
        tag(3, "dave", Some(7)),
        tag(4, "dawn", Some(9)),
    ]);
    let names = vocabulary(&["dart", "dana", "dave", "dawn"]);
    let executor = Arc::new(ManualExecutor::new());
    let mut driver = Driver::new(
        SuggestionClient::new(),
        SuggestionRunner::new(),
        executor.clone() as Arc<dyn Executor>,
    );
    let editor = EditorId::next();
    let mut ask = |filter: Option<TagCategoryFilter>| {
        let mut request = request("da", 0);
        request.context.scope = filter.map(|filter| SuggestionScope {
            filter,
            tags: Arc::clone(&definitions),
        });
        driver.handle(SuggestionInput::Search {
            editor,
            vocabulary: Arc::clone(&names),
            request,
        });
        while executor.run_all() > 0 || driver.pump() > 0 {}
        settled(driver.model_mut())
    };
    let values = |found: Vec<(EditorId, Result<Vec<String>, SuggestionFailure>)>| {
        let [(_, Ok(mut values))] = <[_; 1]>::try_from(found).expect("one answer") else {
            panic!("the search failed");
        };
        values.sort();
        values
    };
    assert_eq!(
        values(ask(Some(TagCategoryFilter::Category(7)))),
        ["dana", "dave"]
    );
    assert_eq!(
        values(ask(Some(TagCategoryFilter::Uncategorized))),
        ["dart"]
    );
    assert_eq!(values(ask(None)), ["dana", "dart", "dave", "dawn"]);
}

#[test]
fn editor_ids_are_distinct_and_rise() {
    let (first, second) = (EditorId::next(), EditorId::next());
    assert_ne!(first.value(), second.value());
    assert!(second.value() > first.value());
}

#[test]
fn a_scope_is_equal_to_one_of_the_same_filter_over_the_same_list() {
    use media_tagger_core::models::{TagCategoryFilter, TagInfo};

    let list = Arc::new(vec![TagInfo::plain(1, "dart")]);
    let copy = Arc::new(vec![TagInfo::plain(1, "dart")]);
    let scope = |filter, tags: &Arc<Vec<TagInfo>>| SuggestionScope {
        filter,
        tags: Arc::clone(tags),
    };
    assert_eq!(
        scope(TagCategoryFilter::Category(7), &list),
        scope(TagCategoryFilter::Category(7), &list)
    );
    assert_ne!(
        scope(TagCategoryFilter::Category(7), &list),
        scope(TagCategoryFilter::Uncategorized, &list)
    );
    assert_ne!(
        scope(TagCategoryFilter::Category(7), &list),
        scope(TagCategoryFilter::Category(8), &list)
    );
    assert_ne!(
        scope(TagCategoryFilter::Category(7), &list),
        scope(TagCategoryFilter::Category(7), &copy),
        "the list is identified by its Arc, not its content"
    );
}

#[test]
fn the_client_reports_what_it_runs_what_waits_and_whether_it_failed() {
    let mut client = SuggestionClient::new();
    let (one, two, three) = (EditorId::next(), EditorId::next(), EditorId::next());
    let tags = vocabulary(&["cat"]);
    assert!(!client.is_searching());
    assert_eq!(client.queued(), 0);
    assert!(!client.is_failed());

    let first = job(&search(&mut client, one, &tags, "c"));
    assert!(client.is_searching());
    assert_eq!(client.queued(), 0);
    search(&mut client, two, &tags, "c");
    search(&mut client, three, &tags, "c");
    assert_eq!(client.queued(), 2);

    let second = job(&answer(&mut client, first, "cat"));
    assert_eq!(client.queued(), 1);
    client.handle(SuggestionInput::Answered {
        job: second,
        result: Err(SuggestionFailure),
    });
    assert!(client.is_failed());
    assert!(!client.is_searching());
    client.handle(SuggestionInput::Retry);
    assert!(!client.is_failed());
}

#[test]
fn an_answer_of_an_earlier_job_does_not_settle_the_running_one() {
    let mut client = SuggestionClient::new();
    let editor = EditorId::next();
    let tags = vocabulary(&["cat"]);
    let first = job(&search(&mut client, editor, &tags, "c"));
    assert!(answer(&mut client, first, "cat").is_empty());
    assert_eq!(settled(&mut client).len(), 1);

    let second = job(&search(&mut client, editor, &tags, "ca"));
    assert_ne!(first, second, "every search has its own job");
    assert!(answer(&mut client, first, "stale").is_empty());
    assert!(settled(&mut client).is_empty());
    assert!(client.is_searching(), "the running search stays");
    answer(&mut client, second, "cat");
    assert_eq!(settled(&mut client), [(editor, Ok(vec!["cat".to_owned()]))]);
    assert!(!client.is_searching());
}

#[test]
fn a_scoped_index_is_built_once_for_the_same_scope_and_list() {
    use media_tagger_core::models::{TagCategoryFilter, TagInfo};

    let cache = SuggestionIndexCache::new();
    assert_eq!(cache.scoped_builds(), 0);
    let list = Arc::new(vec![TagInfo::plain(1, "dart"), TagInfo::plain(2, "dawn")]);
    let scope = SuggestionScope {
        filter: TagCategoryFilter::Uncategorized,
        tags: Arc::clone(&list),
    };
    let first = cache.scoped_index(&scope);
    let again = cache.scoped_index(&scope);
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(cache.scoped_builds(), 1);
    assert_eq!(first.len(), 2);

    let renewed = SuggestionScope {
        filter: TagCategoryFilter::Uncategorized,
        tags: Arc::new(vec![TagInfo::plain(1, "dart")]),
    };
    assert_eq!(cache.scoped_index(&renewed).len(), 1);
    assert_eq!(cache.scoped_builds(), 2);
}
