//! The icon model against the scripted backend and the deterministic executor.

use std::sync::{Arc, Mutex};

use media_tagger_core::models::{TagIcon, TagInfo};

use super::{
    run_tag_icons_effect, TagIcons, TagIconsEffect, TagIconsInput, CACHE_BYTES, MAX_IN_FLIGHT,
};
use crate::{
    backend::{fake::Call, BackendError, FakeBackend, MAX_TAG_ICON_BATCH},
    exec::{Executor, ManualExecutor},
    model::{Dispatch, Driver, Runner},
};

struct IconRunner {
    backend: Arc<dyn crate::backend::Backend>,
}

impl Runner<TagIcons> for IconRunner {
    fn run(&mut self, effect: TagIconsEffect, dispatch: &Dispatch<TagIconsInput>) {
        run_tag_icons_effect(&self.backend, effect, dispatch, std::convert::identity);
    }
}

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    driver: Driver<TagIcons, IconRunner>,
}

fn tag(id: i64, version: Option<i64>) -> TagInfo {
    TagInfo {
        icon_version: version,
        ..TagInfo::plain(id, format!("tag-{id}"))
    }
}

fn vocabulary(tags: Vec<TagInfo>) -> TagIconsInput {
    TagIconsInput::Sync(Arc::new(tags))
}

fn icon(tag_id: i64, version: i64, size: usize) -> TagIcon {
    TagIcon {
        tag_id,
        version,
        png: vec![tag_id as u8; size],
    }
}

impl Fixture {
    fn new() -> Self {
        let backend = Arc::new(FakeBackend::strict());
        let executor = Arc::new(ManualExecutor::new());
        let driver = Driver::new(
            TagIcons::new(),
            IconRunner {
                backend: backend.clone(),
            },
            executor.clone() as Arc<dyn Executor>,
        );
        Self {
            backend,
            executor,
            driver,
        }
    }

    /// Answers every fetch with the icon of each asked tag at the version the fake
    /// `versions` says, of `size` bytes.
    fn serve(&self, versions: Arc<Mutex<Vec<(i64, i64)>>>, size: usize) {
        self.backend.on_get_tag_icons(move |ids| {
            let versions = versions.lock().unwrap();
            Ok(ids
                .into_iter()
                .filter_map(|id| {
                    versions
                        .iter()
                        .find(|(tag, _)| *tag == id)
                        .map(|&(tag, version)| icon(tag, version, size))
                })
                .collect())
        });
    }

    fn send(&mut self, input: TagIconsInput) {
        self.driver.handle(input);
    }

    fn settle(&mut self) {
        while self.executor.run_all() > 0 || self.driver.pump() > 0 {}
    }

    fn model(&self) -> &TagIcons {
        self.driver.model()
    }

    fn fetches(&self) -> Vec<Vec<i64>> {
        self.backend
            .calls()
            .into_iter()
            .map(|call| match call {
                Call::GetTagIcons { tag_ids } => tag_ids,
                other => panic!("unexpected call {other:?}"),
            })
            .collect()
    }
}

fn table(entries: &[(i64, i64)]) -> Arc<Mutex<Vec<(i64, i64)>>> {
    Arc::new(Mutex::new(entries.to_vec()))
}

#[test]
fn the_icons_of_the_vocabulary_are_fetched_and_served_by_tag_and_version() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 5), (3, 2)]), 10);

    fx.send(vocabulary(vec![
        tag(1, Some(5)),
        tag(2, None),
        tag(3, Some(2)),
    ]));
    assert!(fx.model().is_fetching());
    fx.settle();

    assert_eq!(fx.fetches(), [vec![1, 3]]);
    assert_eq!(fx.model().bytes(1, 5).map(|png| png.len()), Some(10));
    assert!(
        fx.model().bytes(1, 4).is_none(),
        "another version is another icon"
    );
    assert!(fx.model().bytes(2, 1).is_none());
    assert_eq!(fx.model().cached_len(), 2);
    assert_eq!(fx.model().cached_bytes(), 20);
    assert!(!fx.model().is_fetching());
}

#[test]
fn a_sync_that_changes_nothing_fetches_nothing() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 5)]), 10);
    let tags = vec![tag(1, Some(5))];
    fx.send(vocabulary(tags.clone()));
    fx.settle();
    fx.send(vocabulary(tags));
    fx.settle();
    assert_eq!(fx.fetches().len(), 1);
}

#[test]
fn the_fetch_is_cut_into_batches_with_a_bounded_number_in_flight() {
    let mut fx = Fixture::new();
    let total = MAX_TAG_ICON_BATCH * 2 + 1;
    let table: Vec<(i64, i64)> = (1..=total as i64).map(|id| (id, 1)).collect();
    fx.serve(Arc::new(Mutex::new(table)), 1);

    fx.send(vocabulary(
        (1..=total as i64).map(|id| tag(id, Some(1))).collect(),
    ));
    // Two batches go out now, the third waits for an answer.
    assert_eq!(MAX_IN_FLIGHT, 2);
    assert_eq!(fx.executor.run_all(), 2);
    fx.settle();

    let fetches = fx.fetches();
    assert_eq!(
        fetches.iter().map(Vec::len).collect::<Vec<_>>(),
        [MAX_TAG_ICON_BATCH, MAX_TAG_ICON_BATCH, 1]
    );
    assert_eq!(fx.model().cached_len(), total);
}

#[test]
fn a_new_version_replaces_the_bytes_and_releases_the_old_ones() {
    let mut fx = Fixture::new();
    let versions = table(&[(1, 1)]);
    fx.serve(versions.clone(), 10);
    fx.send(vocabulary(vec![tag(1, Some(1))]));
    fx.settle();
    let before = fx.model().revision();

    *versions.lock().unwrap() = vec![(1, 2)];
    fx.send(vocabulary(vec![tag(1, Some(2))]));
    assert!(
        fx.model().bytes(1, 1).is_none(),
        "the old version goes at once"
    );
    assert_eq!(fx.driver.model_mut().take_released(), [(1, 1)]);
    fx.settle();

    assert!(fx.model().bytes(1, 2).is_some());
    assert!(fx.model().revision() > before);
    assert_eq!(fx.fetches().len(), 2);
}

#[test]
fn a_reply_for_a_version_that_changed_in_flight_is_dropped_and_the_new_one_fetched() {
    let mut fx = Fixture::new();
    let versions = table(&[(1, 1)]);
    fx.serve(versions.clone(), 10);

    fx.send(vocabulary(vec![tag(1, Some(1))]));
    // The icon changes while the first batch is on its way: it is still asked for.
    fx.send(vocabulary(vec![tag(1, Some(2))]));
    assert!(fx.model().is_fetching());
    // Both batches answer with what the backend has now, version 1 for the first.
    fx.settle();
    assert!(fx.model().bytes(1, 1).is_none());
    assert_eq!(fx.model().cached_len(), 0);

    *versions.lock().unwrap() = vec![(1, 2)];
    fx.send(TagIconsInput::Demand(vec![1]));
    fx.settle();
    assert!(fx.model().bytes(1, 2).is_some());
}

#[test]
fn a_stale_batch_cannot_overwrite_a_newer_icon() {
    let mut fx = Fixture::new();
    let versions = table(&[(1, 1)]);
    fx.serve(versions.clone(), 10);

    fx.send(vocabulary(vec![tag(1, Some(1))]));
    // Held: the first batch has not run. The icon changes and the second batch is
    // answered first with version 2.
    *versions.lock().unwrap() = vec![(1, 2)];
    fx.send(vocabulary(vec![tag(1, Some(2))]));
    fx.executor.run_nth(1);
    fx.driver.pump();
    assert!(fx.model().bytes(1, 2).is_some());
    // The first batch then answers with an icon that is not wanted any more.
    *versions.lock().unwrap() = vec![(1, 1)];
    fx.settle();
    assert!(fx.model().bytes(1, 2).is_some());
    assert!(fx.model().bytes(1, 1).is_none());
}

#[test]
fn a_tag_that_lost_its_icon_or_left_the_vocabulary_loses_its_bytes() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1), (2, 1)]), 10);
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(1))]));
    fx.settle();

    fx.send(vocabulary(vec![tag(1, None)]));
    assert_eq!(fx.model().cached_len(), 0);
    assert_eq!(fx.model().cached_bytes(), 0);
    let mut released = fx.driver.model_mut().take_released();
    released.sort_unstable();
    assert_eq!(released, [(1, 1), (2, 1)]);
    assert!(fx.driver.model_mut().take_released().is_empty());
}

#[test]
fn the_same_version_arriving_twice_is_not_reported_released() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1)]), 10);
    fx.send(vocabulary(vec![tag(1, Some(1))]));
    fx.settle();
    // A second batch answers the same `(tag, version)`.
    let token = fx.driver.model_mut().tokens.issue();
    fx.driver.model_mut().in_flight.insert(token, vec![(1, 1)]);
    fx.send(TagIconsInput::Loaded {
        token,
        result: Ok(vec![icon(1, 1, 12)]),
    });
    assert!(fx.driver.model_mut().take_released().is_empty());
    assert_eq!(fx.model().bytes(1, 1).map(|png| png.len()), Some(12));
    assert_eq!(fx.model().cached_bytes(), 12);
    assert_eq!(fx.model().cached_len(), 1);
}

#[test]
fn a_reset_reports_every_cached_icon_as_released() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1), (2, 3)]), 10);
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(3))]));
    fx.settle();
    assert!(fx.driver.model_mut().take_released().is_empty());
    fx.send(TagIconsInput::Reset);
    let mut released = fx.driver.model_mut().take_released();
    released.sort_unstable();
    assert_eq!(released, [(1, 1), (2, 3)]);
    assert_eq!(fx.model().cached_bytes(), 0);
}

#[test]
fn a_reset_forgets_the_bytes_and_the_batches_on_their_way() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1)]), 10);
    fx.send(vocabulary(vec![tag(1, Some(1))]));
    fx.send(TagIconsInput::Reset);
    assert!(!fx.model().is_fetching());
    fx.settle();
    assert_eq!(fx.model().cached_len(), 0, "the late reply changes nothing");
}

#[test]
fn a_failed_batch_is_asked_for_again_at_the_next_change_or_demand() {
    let mut fx = Fixture::new();
    fx.backend
        .on_get_tag_icons(|_| Err::<Vec<TagIcon>, _>(BackendError::rejected("down")));
    let tags = vec![tag(1, Some(1))];
    fx.send(vocabulary(tags.clone()));
    fx.settle();
    assert_eq!(fx.model().cached_len(), 0);
    assert!(!fx.model().is_fetching());

    fx.serve(table(&[(1, 1)]), 10);
    fx.send(vocabulary(tags));
    fx.settle();
    assert!(fx.model().bytes(1, 1).is_some());
    assert_eq!(fx.fetches().len(), 2);
}

#[test]
fn the_cache_is_bounded_by_bytes_and_evicts_the_least_recently_used() {
    let mut fx = Fixture::new();
    let size = CACHE_BYTES / 4;
    fx.serve(table(&[(1, 1), (2, 1), (3, 1), (4, 1)]), size);
    fx.send(vocabulary((1..=4).map(|id| tag(id, Some(1))).collect()));
    fx.settle();
    assert_eq!(fx.model().cached_bytes(), CACHE_BYTES);
    assert_eq!(fx.model().cached_len(), 4);
    assert!(
        fx.driver.model_mut().take_evicted().is_empty(),
        "icons that add up to the bound exactly are all kept"
    );

    // Using 1 makes 2 the oldest.
    fx.send(TagIconsInput::Demand(vec![1]));
    fx.serve(table(&[(5, 1)]), size);
    let mut tags: Vec<TagInfo> = (1..=4).map(|id| tag(id, Some(1))).collect();
    tags.push(tag(5, Some(1)));
    fx.send(vocabulary(tags));
    fx.settle();

    assert!(fx.model().cached_bytes() <= CACHE_BYTES);
    assert_eq!(fx.model().cached_len(), 4);
    assert!(fx.model().bytes(2, 1).is_none());
    assert!(fx.model().bytes(1, 1).is_some());
    assert!(fx.model().bytes(5, 1).is_some());
    // Eviction frees bytes; the icon is still wanted, so nothing is released, but it is
    // reported evicted for the adapter's bookkeeping.
    assert!(fx.driver.model_mut().take_released().is_empty());
    assert_eq!(fx.driver.model_mut().take_evicted(), [(2, 1)]);
}

#[test]
fn an_evicted_icon_is_not_released_but_a_new_version_or_a_reset_is() {
    let mut fx = Fixture::new();
    let size = CACHE_BYTES / 2 + 1;
    let versions = table(&[(1, 1), (2, 1)]);
    fx.serve(versions.clone(), size);
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(1))]));
    fx.settle();
    // Only one fits: the other was evicted, and no release is reported for it.
    assert_eq!(fx.model().cached_len(), 1);
    assert!(fx.driver.model_mut().take_released().is_empty());

    // Another version of the evicted tag's icon: the old version is no longer wanted
    // although its bytes were gone, because the adapter may still hold its picture.
    *versions.lock().unwrap() = vec![(1, 2), (2, 1)];
    fx.send(vocabulary(vec![tag(1, Some(2)), tag(2, Some(1))]));
    fx.settle();
    assert_eq!(fx.driver.model_mut().take_released(), [(1, 1)]);

    // A reset reports every delivered icon, the evicted ones too.
    fx.send(TagIconsInput::Reset);
    let mut released = fx.driver.model_mut().take_released();
    released.sort_unstable();
    assert_eq!(released, [(1, 2), (2, 1)]);
}

#[test]
fn a_failed_batch_reports_its_wanted_keys() {
    let mut fx = Fixture::new();
    fx.backend
        .on_get_tag_icons(|_| Err::<Vec<TagIcon>, _>(BackendError::rejected("down")));
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(3))]));
    fx.settle();
    let mut failed = fx.driver.model_mut().take_failed();
    failed.sort_unstable();
    assert_eq!(failed, [(1, 1), (2, 3)]);
    assert!(fx.driver.model_mut().take_failed().is_empty());

    // The next vocabulary asks again, and the failure is reported again.
    fx.send(vocabulary(vec![tag(1, Some(2))]));
    fx.settle();
    assert_eq!(fx.driver.model_mut().take_failed(), [(1, 2)]);
}

#[test]
fn an_evicted_icon_that_arrives_again_is_not_reported_released() {
    let mut fx = Fixture::new();
    let size = CACHE_BYTES / 2 + 1;
    fx.serve(table(&[(1, 1), (2, 1)]), size);
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(1))]));
    fx.settle();
    // Only the newer one fits: (1, 1) was evicted and is still wanted.
    assert!(fx.model().bytes(1, 1).is_none());
    assert!(fx.driver.model_mut().take_released().is_empty());

    fx.send(TagIconsInput::Demand(vec![1]));
    fx.settle();
    assert!(fx.model().bytes(1, 1).is_some());
    assert!(
        fx.driver.model_mut().take_released().is_empty(),
        "the same version again is still wanted"
    );
}

#[test]
fn a_failure_of_an_icon_that_stops_being_wanted_is_dropped_and_released() {
    let mut fx = Fixture::new();
    fx.backend
        .on_get_tag_icons(|_| Err::<Vec<TagIcon>, _>(BackendError::rejected("down")));
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(1))]));
    fx.settle();
    let mut failed = fx.driver.model_mut().take_failed();
    failed.sort_unstable();
    assert_eq!(failed, [(1, 1), (2, 1)]);
    assert!(fx.driver.model_mut().take_released().is_empty());

    // Tag 1 gets another version: the adapter's mark of (1, 1) is released, and the
    // failure of (1, 1) is not reported again.
    fx.send(vocabulary(vec![tag(1, Some(2)), tag(2, Some(1))]));
    fx.settle();
    assert_eq!(fx.driver.model_mut().take_released(), [(1, 1)]);
    let mut failed = fx.driver.model_mut().take_failed();
    failed.sort_unstable();
    assert_eq!(failed, [(1, 2), (2, 1)]);

    // A failure the adapter has not taken yet is not reported once unwanted.
    fx.send(vocabulary(vec![
        tag(1, Some(2)),
        tag(2, Some(1)),
        tag(3, Some(1)),
    ]));
    fx.settle();
    fx.send(vocabulary(vec![tag(1, Some(2)), tag(2, Some(1))]));
    fx.settle();
    let mut failed = fx.driver.model_mut().take_failed();
    failed.sort_unstable();
    assert_eq!(failed, [(1, 2), (2, 1)]);
    assert_eq!(fx.driver.model_mut().take_released(), [(3, 1)]);

    // The adapter holds a retry mark for each; tag 2 leaves the vocabulary and the
    // mark of its failure must go.
    fx.send(vocabulary(vec![tag(1, Some(2))]));
    fx.settle();
    assert_eq!(fx.driver.model_mut().take_released(), [(2, 1)]);

    // A reset releases the failure that is left.
    fx.send(TagIconsInput::Reset);
    assert_eq!(fx.driver.model_mut().take_released(), [(1, 2)]);
}

#[test]
fn an_evicted_icon_is_fetched_again_only_when_a_view_demands_it() {
    let mut fx = Fixture::new();
    let size = CACHE_BYTES / 2 + 1;
    fx.serve(table(&[(1, 1), (2, 1)]), size);
    let tags = vec![tag(1, Some(1)), tag(2, Some(1))];
    fx.send(vocabulary(tags.clone()));
    fx.settle();
    // Only the newer one fits.
    assert_eq!(fx.model().cached_len(), 1);
    assert!(fx.model().bytes(1, 1).is_none());

    // A sync of the same vocabulary does not start a fetch loop.
    fx.send(vocabulary(tags));
    fx.settle();
    assert_eq!(fx.fetches().len(), 1);

    fx.send(TagIconsInput::Demand(vec![1]));
    fx.settle();
    assert_eq!(fx.fetches(), [vec![1, 2], vec![1]]);
    assert!(fx.model().bytes(1, 1).is_some());
    assert!(fx.model().bytes(2, 1).is_none());

    // Demand for a tag without an icon, or one that is cached, fetches nothing.
    fx.send(TagIconsInput::Demand(vec![99, 1]));
    fx.settle();
    assert_eq!(fx.fetches().len(), 2);
}

/// A cache of two icons, each just over half the bound, in which (1, 1) was evicted and
/// not reported yet.
fn fixture_with_an_unreported_eviction() -> Fixture {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1), (2, 1)]), CACHE_BYTES / 2 + 1);
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(1))]));
    fx.settle();
    assert!(fx.model().bytes(1, 1).is_none());
    fx
}

#[test]
fn evictions_follow_the_order_of_use_across_several_arrivals() {
    let mut fx = Fixture::new();
    let size = CACHE_BYTES / 4;
    fx.serve(
        table(&[(1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (6, 1), (7, 1)]),
        size,
    );
    let first = |count: i64| -> Vec<TagInfo> { (1..=count).map(|id| tag(id, Some(1))).collect() };
    fx.send(vocabulary(first(4)));
    fx.settle();
    // The icons were used in the order 3, 4, 1, 2, the oldest first.
    fx.send(TagIconsInput::Demand(vec![1]));
    fx.send(TagIconsInput::Demand(vec![2]));

    let mut evictions = Vec::new();
    for count in 5..=7 {
        fx.send(vocabulary(first(count)));
        fx.settle();
        evictions.push(fx.driver.model_mut().take_evicted());
    }

    assert_eq!(evictions, [vec![(3, 1)], vec![(4, 1)], vec![(1, 1)]]);
    assert!(fx.model().bytes(2, 1).is_some());
    assert_eq!(fx.model().cached_len(), 4);
}

#[test]
fn an_icon_that_alone_exceeds_the_bound_is_kept() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1)]), CACHE_BYTES + 1);
    fx.send(vocabulary(vec![tag(1, Some(1))]));
    fx.settle();
    assert!(fx.model().bytes(1, 1).is_some());
    assert_eq!(fx.model().cached_len(), 1);
    assert_eq!(fx.model().cached_bytes(), CACHE_BYTES + 1);
    assert!(fx.driver.model_mut().take_evicted().is_empty());
}

#[test]
fn the_revision_changes_when_an_icon_arrives_and_when_one_is_evicted() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1), (2, 1)]), CACHE_BYTES / 2 + 1);
    let empty = fx.model().revision();
    fx.send(vocabulary(vec![tag(1, Some(1))]));
    fx.settle();
    let first = fx.model().revision();
    assert_ne!(first, empty, "the first icon arrived");

    // The arrival of the second evicts the first.
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(1))]));
    fx.settle();
    assert!(fx.model().bytes(1, 1).is_none());
    assert!(fx.model().revision() > first);
}

#[test]
fn an_icon_that_goes_frees_exactly_its_bytes_and_changes_the_revision() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1)]), 10);
    fx.send(vocabulary(vec![tag(1, Some(1))]));
    fx.settle();
    fx.serve(table(&[(2, 1)]), 30);
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(1))]));
    fx.settle();
    fx.serve(table(&[(3, 1)]), 5);
    fx.send(vocabulary(vec![
        tag(1, Some(1)),
        tag(2, Some(1)),
        tag(3, Some(1)),
    ]));
    fx.settle();
    assert_eq!(fx.model().cached_bytes(), 45);

    // Tag 1 lost its icon.
    let before = fx.model().revision();
    fx.send(vocabulary(vec![
        tag(1, None),
        tag(2, Some(1)),
        tag(3, Some(1)),
    ]));
    assert!(fx.model().bytes(1, 1).is_none());
    assert_eq!(fx.model().cached_bytes(), 35);
    assert_ne!(fx.model().revision(), before);

    // Tag 3 left the vocabulary.
    let before = fx.model().revision();
    fx.send(vocabulary(vec![tag(2, Some(1))]));
    assert!(fx.model().bytes(3, 1).is_none());
    assert_eq!(fx.model().cached_bytes(), 30);
    assert_ne!(fx.model().revision(), before);

    // Tag 2 got another version, whose bytes are not here yet.
    let before = fx.model().revision();
    fx.send(vocabulary(vec![tag(2, Some(2))]));
    assert!(fx.model().bytes(2, 1).is_none());
    assert_eq!(fx.model().cached_bytes(), 0);
    assert_eq!(fx.model().cached_len(), 0);
    assert_ne!(fx.model().revision(), before);
}

#[test]
fn a_demand_for_an_icon_that_is_cached_or_on_its_way_asks_for_nothing() {
    let mut fx = Fixture::new();
    fx.serve(table(&[(1, 1), (2, 1)]), 10);
    fx.send(vocabulary(vec![tag(1, Some(1))]));
    // Tag 1 is on its way: a view that draws it asks for nothing more.
    fx.send(TagIconsInput::Demand(vec![1]));
    assert_eq!(fx.executor.run_all(), 1);
    fx.settle();
    assert_eq!(fx.fetches(), [vec![1]]);

    // Cached now: the same.
    fx.send(TagIconsInput::Demand(vec![1]));
    assert!(!fx.model().is_fetching());
    assert_eq!(fx.executor.run_all(), 0);
    fx.settle();
    assert_eq!(fx.fetches(), [vec![1]]);
}

#[test]
fn an_eviction_stays_listed_only_while_its_icon_is_still_wanted() {
    // Still wanted at the same version: listed, whatever else the vocabulary changed.
    let mut fx = fixture_with_an_unreported_eviction();
    fx.send(vocabulary(vec![tag(1, Some(1)), tag(2, Some(1))]));
    assert_eq!(fx.driver.model_mut().take_evicted(), [(1, 1)]);

    // The tag lost its icon.
    let mut fx = fixture_with_an_unreported_eviction();
    fx.send(vocabulary(vec![tag(1, None), tag(2, Some(1))]));
    assert!(fx.driver.model_mut().take_evicted().is_empty());

    // The tag left the vocabulary.
    let mut fx = fixture_with_an_unreported_eviction();
    fx.send(vocabulary(vec![tag(2, Some(1))]));
    assert!(fx.driver.model_mut().take_evicted().is_empty());

    // The tag got another version: the old one is not the adapter's to ask for again.
    let mut fx = fixture_with_an_unreported_eviction();
    fx.send(vocabulary(vec![tag(1, Some(2)), tag(2, Some(1))]));
    assert!(fx.driver.model_mut().take_evicted().is_empty());
}
