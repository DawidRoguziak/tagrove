//! The known tags against the scripted backend and the deterministic executor (the
//! cases of `createKnownTags.test.ts`).

use std::sync::Arc;

use media_tagger_core::models::{TagCategory, TagInfo, TagListPage};

use super::{KnownTags, VocabularyEvent, VocabularyInput, VocabularyRunner, VOCABULARY_PAGE_SIZE};
use crate::{
    backend::{fake::sequence, fake::Call, BackendError, BackendResult, FakeBackend},
    exec::{Executor, ManualExecutor},
    library::Ticket,
    model::Driver,
};

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    driver: Driver<KnownTags, VocabularyRunner>,
}

fn page(items: &[&str], total: i64) -> BackendResult<TagListPage> {
    Ok(TagListPage::of_names(items.iter().copied(), total))
}

fn numbered(range: std::ops::Range<usize>, total: i64) -> BackendResult<TagListPage> {
    Ok(TagListPage::of_names(
        range.map(|index| format!("tag-{index}")),
        total,
    ))
}

impl Fixture {
    fn new() -> Self {
        let backend = Arc::new(FakeBackend::new());
        let executor = Arc::new(ManualExecutor::new());
        let driver = Driver::new(
            KnownTags::new(),
            VocabularyRunner::new(backend.clone()),
            executor.clone() as Arc<dyn Executor>,
        );
        Self {
            backend,
            executor,
            driver,
        }
    }

    /// Answers the calls of the test in order.
    fn script(&self, answers: Vec<BackendResult<TagListPage>>) {
        let mut answers = sequence(answers);
        self.backend.on_list_tags(move |_, _, _| answers());
    }

    fn send(&mut self, input: VocabularyInput) {
        self.driver.handle(input);
    }

    fn refresh(&mut self, ticket: u64) {
        self.send(VocabularyInput::Refresh {
            ticket: Some(Ticket(ticket)),
        });
    }

    fn after_mutation(&mut self, vocabulary_changed: bool, ticket: u64) {
        self.send(VocabularyInput::RefreshAfterMutation {
            vocabulary_changed,
            ticket: Some(Ticket(ticket)),
        });
    }

    fn settle(&mut self) {
        while self.executor.run_all() > 0 || self.driver.pump() > 0 {}
    }

    fn events(&mut self) -> Vec<VocabularyEvent> {
        self.driver.model_mut().take_events()
    }

    fn known(&self) -> Vec<String> {
        self.driver.model().known_tags().to_vec()
    }

    /// The pages asked for, as `(offset, limit)`.
    fn calls(&self) -> Vec<(i64, i64)> {
        self.backend
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::ListTags {
                    query,
                    offset,
                    limit,
                } => {
                    assert_eq!(query, "");
                    Some((offset, limit))
                }
                Call::ListTagCategories {} => None,
                other => panic!("unexpected call {other:?}"),
            })
            .collect()
    }

    /// The calls of the pass, by method name.
    fn methods(&self) -> Vec<&'static str> {
        self.backend.calls().iter().map(Call::method).collect()
    }

    fn category_calls(&self) -> usize {
        self.methods()
            .iter()
            .filter(|method| **method == "list_tag_categories")
            .count()
    }
}

fn settled(ticket: u64, tags: &[&str]) -> VocabularyEvent {
    VocabularyEvent::Settled {
        ticket: Ticket(ticket),
        result: Ok(Arc::new(tags.iter().map(|tag| (*tag).to_owned()).collect())),
    }
}

#[test]
fn all_pages_are_loaded_in_backend_sized_chunks() {
    let mut fx = Fixture::new();
    fx.script(vec![numbered(0..200, 201), numbered(200..201, 201)]);

    fx.refresh(1);
    assert!(fx.driver.model().refreshing());
    fx.settle();

    assert_eq!(fx.calls(), [(0, VOCABULARY_PAGE_SIZE), (200, 200)]);
    assert_eq!(fx.known().len(), 201);
    assert!(!fx.driver.model().refreshing() && !fx.driver.model().is_dirty());
    assert_eq!(fx.events().len(), 1);
}

#[test]
fn a_failed_later_page_publishes_nothing_and_keeps_the_previous_vocabulary() {
    let mut fx = Fixture::new();
    fx.script(vec![
        page(&["confirmed"], 1),
        numbered(0..200, 201),
        Err(BackendError::rejected("page failed")),
    ]);
    fx.send(VocabularyInput::Refresh { ticket: None });
    fx.settle();

    fx.refresh(2);
    fx.settle();

    assert_eq!(fx.known(), ["confirmed"]);
    assert_eq!(
        fx.events(),
        [VocabularyEvent::Settled {
            ticket: Ticket(2),
            result: Err(BackendError::rejected("page failed")),
        }]
    );
    assert!(fx.driver.model().is_dirty());
}

#[test]
fn a_refresh_during_a_pass_joins_it_and_the_superseded_read_is_thrown_away() {
    for fail in [false, true] {
        let mut fx = Fixture::new();
        fx.script(vec![
            if fail {
                Err(BackendError::rejected("superseded"))
            } else {
                page(&["old"], 1)
            },
            page(&["new"], 1),
        ]);

        fx.after_mutation(true, 1);
        fx.after_mutation(true, 2);
        fx.after_mutation(false, 3);
        assert_eq!(fx.executor.pending(), 1, "one pass, one request at a time");
        fx.settle();

        assert_eq!(fx.known(), ["new"], "failure={fail}");
        assert_eq!(fx.calls(), [(0, 200), (0, 200)]);
        assert_eq!(
            fx.events(),
            [
                settled(1, &["new"]),
                settled(2, &["new"]),
                settled(3, &["new"])
            ]
        );
    }
}

#[test]
fn a_reset_during_a_read_publishes_nothing_and_answers_the_reader_at_once() {
    let mut fx = Fixture::new();
    fx.script(vec![page(&["old"], 1)]);

    fx.refresh(1);
    fx.send(VocabularyInput::Reset);
    assert_eq!(fx.events(), [settled(1, &[])]);
    fx.settle();

    assert!(fx.known().is_empty());
    assert_eq!(
        fx.calls().len(),
        1,
        "the interrupted pass starts no category read or retry"
    );
    assert_eq!(fx.category_calls(), 0);
    assert!(fx.driver.model().is_dirty());
}

#[test]
fn saves_that_change_nothing_read_nothing_once_the_vocabulary_is_current() {
    let mut fx = Fixture::new();
    fx.backend.on_list_tags(|_, _, _| page(&["cat", "dog"], 2));
    fx.send(VocabularyInput::Refresh { ticket: None });
    fx.settle();
    let original = fx.driver.model().known_tags().clone();
    let version = fx.driver.model().version();

    for ticket in 0..20 {
        fx.after_mutation(false, ticket);
        assert_eq!(fx.executor.pending(), 0);
    }
    assert_eq!(fx.events().len(), 20);
    assert_eq!(fx.calls().len(), 1);

    // A changed vocabulary is read again; equal content keeps the published list.
    fx.after_mutation(true, 30);
    fx.settle();
    assert_eq!(fx.calls().len(), 2);
    assert!(Arc::ptr_eq(fx.driver.model().known_tags(), &original));
    assert_eq!(fx.driver.model().version(), version);

    fx.backend.on_list_tags(|_, _, _| page(&["cat", "new"], 2));
    fx.after_mutation(true, 31);
    fx.settle();
    assert_eq!(fx.known(), ["cat", "new"]);
    assert!(!Arc::ptr_eq(fx.driver.model().known_tags(), &original));
    assert_eq!(fx.driver.model().version(), version + 1);
}

#[test]
fn the_published_list_is_compared_by_ordered_values_and_length() {
    let mut fx = Fixture::new();
    fx.script(vec![
        page(&["a", "b"], 2),
        page(&["b", "a"], 2),
        page(&["b"], 1),
    ]);
    fx.send(VocabularyInput::Refresh { ticket: None });
    fx.settle();
    let first = fx.driver.model().known_tags().clone();

    fx.after_mutation(true, 1);
    fx.settle();
    let second = fx.driver.model().known_tags().clone();
    assert!(!Arc::ptr_eq(&first, &second));

    fx.after_mutation(true, 2);
    fx.settle();
    assert!(!Arc::ptr_eq(fx.driver.model().known_tags(), &second));
    assert_eq!(fx.known(), ["b"]);
}

#[test]
fn a_failed_refresh_is_retried_by_the_next_save_even_an_unchanged_one() {
    let mut fx = Fixture::new();
    fx.script(vec![
        page(&["old"], 1),
        Err(BackendError::rejected("offline")),
        page(&["new"], 1),
    ]);
    fx.send(VocabularyInput::Refresh { ticket: None });
    fx.settle();

    fx.after_mutation(true, 1);
    fx.settle();
    assert_eq!(fx.known(), ["old"]);
    assert!(matches!(
        fx.events()[..],
        [VocabularyEvent::Settled { result: Err(_), .. }]
    ));

    fx.after_mutation(false, 2);
    fx.settle();
    assert_eq!(fx.known(), ["new"]);
    assert_eq!(fx.calls().len(), 3);
}

#[test]
fn a_vocabulary_that_never_loaded_is_read_by_an_unchanged_save() {
    let mut fx = Fixture::new();
    fx.script(vec![
        Err(BackendError::rejected("offline")),
        page(&["new"], 1),
    ]);
    fx.send(VocabularyInput::Refresh { ticket: None });
    fx.settle();
    assert!(fx.known().is_empty());

    fx.after_mutation(false, 1);
    fx.settle();
    assert_eq!(fx.known(), ["new"]);
}

#[test]
fn a_reset_allows_a_fresh_pass_and_an_obsolete_reply_cannot_end_the_dirty_state() {
    let mut fx = Fixture::new();
    // In the order the backend is called: the fresh pass, the obsolete read, the retry.
    fx.script(vec![
        Err(BackendError::rejected("offline")),
        page(&["stale"], 1),
        page(&["current"], 1),
    ]);

    fx.after_mutation(true, 1);
    fx.send(VocabularyInput::Reset);
    fx.after_mutation(false, 2);
    assert_eq!(fx.executor.pending(), 2, "the old read and the fresh pass");
    // The fresh pass fails first, then the obsolete read answers.
    assert!(fx.executor.run_nth(1));
    assert!(fx.executor.run_next());
    fx.driver.pump();
    assert!(fx.known().is_empty());
    assert!(fx.driver.model().is_dirty());
    assert_eq!(
        fx.events(),
        [
            settled(1, &[]),
            VocabularyEvent::Settled {
                ticket: Ticket(2),
                result: Err(BackendError::rejected("offline")),
            }
        ]
    );

    fx.after_mutation(false, 3);
    fx.settle();
    assert_eq!(fx.known(), ["current"]);
}

#[test]
fn disposal_stops_publication_and_future_reads() {
    let mut fx = Fixture::new();
    fx.script(vec![page(&["stale"], 1)]);

    fx.after_mutation(true, 1);
    fx.send(VocabularyInput::Dispose);
    assert_eq!(fx.events(), [settled(1, &[])]);
    fx.settle();
    assert!(fx.known().is_empty());
    assert_eq!(fx.calls().len(), 1);
    assert_eq!(fx.category_calls(), 0);

    // Nothing is read after the disposal.
    fx.refresh(2);
    assert_eq!(fx.executor.pending(), 0);
    assert_eq!(fx.events(), [settled(2, &[])]);
}

#[test]
fn an_empty_page_ends_a_pass_whose_total_is_never_reached() {
    let mut fx = Fixture::new();
    fx.script(vec![page(&["only"], 5), page(&[], 5)]);
    fx.refresh(1);
    fx.settle();
    assert_eq!(fx.known(), ["only"]);
    assert_eq!(fx.calls(), [(0, 200), (1, 200)]);
}

// ---- Ported behaviour cases (E08 test step) ----

/// createKnownTags.test.ts "joins an active refresh for unchanged saves without
/// requesting another pass".
#[test]
fn an_unchanged_save_joins_the_running_pass_without_another_read() {
    let mut fx = Fixture::new();
    fx.script(vec![page(&["cat"], 1)]);

    fx.after_mutation(true, 1);
    fx.after_mutation(false, 2);
    assert_eq!(fx.executor.pending(), 1);
    fx.settle();

    assert_eq!(fx.calls().len(), 1);
    assert_eq!(fx.known(), ["cat"]);
    assert_eq!(fx.events(), [settled(1, &["cat"]), settled(2, &["cat"])]);
}

/// createKnownTags.test.ts "ignores an older refresh that resolves after a newer
/// one": a second refresh joins the running pass, the older read is thrown away
/// and both callers get the newer list.
#[test]
fn a_second_refresh_joins_the_pass_and_publishes_the_newer_read() {
    let mut fx = Fixture::new();
    fx.script(vec![page(&["old"], 1), page(&["new"], 1)]);

    fx.refresh(1);
    fx.refresh(2);
    assert_eq!(fx.executor.pending(), 1, "one request at a time");
    fx.settle();

    assert_eq!(fx.known(), ["new"]);
    assert_eq!(fx.calls(), [(0, 200), (0, 200)]);
    assert_eq!(fx.events(), [settled(1, &["new"]), settled(2, &["new"])]);
    assert!(!fx.driver.model().is_dirty());
}

// ---- Definitions, categories and styles ----

fn defined(
    id: i64,
    name: &str,
    category: Option<i64>,
    text: Option<u32>,
    bg: Option<u32>,
) -> TagInfo {
    TagInfo {
        category_id: category,
        text_color: text,
        bg_color: bg,
        ..TagInfo::plain(id, name)
    }
}

fn category(id: i64, name: &str, text: Option<u32>, bg: Option<u32>) -> TagCategory {
    TagCategory {
        id,
        name: name.to_owned(),
        position: id,
        text_color: text,
        bg_color: bg,
    }
}

fn infos(items: Vec<TagInfo>) -> BackendResult<TagListPage> {
    let total = items.len() as i64;
    Ok(TagListPage { items, total })
}

#[test]
fn the_pass_reads_the_tags_snapshot_and_then_the_categories_and_publishes_both_at_once() {
    let mut fx = Fixture::new();
    let tags: Vec<TagInfo> = (0..201)
        .map(|index| TagInfo::plain(index as i64 + 1, format!("tag-{index}")))
        .collect();
    fx.backend.on_list_all_tags(move || Ok(tags.clone()));
    fx.backend
        .on_list_tag_categories(|| Ok(vec![category(1, "Pets", None, None)]));

    fx.refresh(1);
    fx.executor.run_next();
    fx.driver.pump();
    assert!(
        fx.driver.model().refreshing(),
        "the categories are still out"
    );
    assert!(fx.known().is_empty(), "nothing is published before the end");
    assert!(fx.driver.model().categories().is_empty());

    fx.settle();
    assert_eq!(fx.methods(), ["list_all_tags", "list_tag_categories"]);
    assert_eq!(fx.known().len(), 201);
    assert_eq!(fx.driver.model().tags().len(), 201);
    assert_eq!(fx.driver.model().categories().len(), 1);
    assert_eq!(
        fx.driver.model().category(1).map(|c| c.name.as_str()),
        Some("Pets")
    );
    assert!(fx.driver.model().category(2).is_none());
}

#[test]
fn a_failed_category_read_publishes_nothing_and_fails_the_reader() {
    let mut fx = Fixture::new();
    fx.script(vec![page(&["old"], 1), page(&["new"], 1)]);
    fx.backend
        .on_list_tag_categories(|| Ok(vec![category(1, "Pets", None, None)]));
    fx.send(VocabularyInput::Refresh { ticket: None });
    fx.settle();

    fx.backend
        .on_list_tag_categories(|| Err(BackendError::rejected("categories failed")));
    fx.refresh(2);
    fx.settle();

    assert_eq!(fx.known(), ["old"]);
    assert_eq!(fx.driver.model().categories().len(), 1);
    assert_eq!(
        fx.events(),
        [VocabularyEvent::Settled {
            ticket: Ticket(2),
            result: Err(BackendError::rejected("categories failed")),
        }]
    );
    assert!(fx.driver.model().is_dirty());
}

#[test]
fn a_refresh_during_the_category_read_starts_the_pass_over() {
    let mut fx = Fixture::new();
    fx.script(vec![page(&["old"], 1), page(&["new"], 1)]);
    fx.refresh(1);
    // The page answers; the categories are on their way.
    assert!(fx.executor.run_next());
    fx.driver.pump();
    assert_eq!(fx.executor.pending(), 1);

    fx.refresh(2);
    assert_eq!(fx.executor.pending(), 1, "one request at a time");
    fx.settle();

    assert_eq!(fx.known(), ["new"]);
    assert_eq!(fx.calls(), [(0, 200), (0, 200)]);
    assert_eq!(fx.category_calls(), 2);
    assert_eq!(fx.events(), [settled(1, &["new"]), settled(2, &["new"])]);
}

#[test]
fn the_name_map_finds_a_tag_without_regard_to_ascii_case() {
    let mut fx = Fixture::new();
    fx.script(vec![infos(vec![
        defined(1, "cat", None, None, None),
        defined(2, "dana", Some(7), Some(0x1122_33ff), None),
        defined(3, "\u{e9}cole", None, None, None),
    ])]);
    fx.refresh(1);
    fx.settle();

    let model = fx.driver.model();
    assert_eq!(model.info_by_name("cat").map(|tag| tag.id), Some(1));
    assert_eq!(model.info_by_name("CAT").map(|tag| tag.id), Some(1));
    assert_eq!(
        model.info_by_name("Dana").map(|tag| tag.category_id),
        Some(Some(7))
    );
    assert!(model.info_by_name("bird").is_none());
    // The collation folds ASCII only.
    assert_eq!(model.info_by_name("\u{e9}cole").map(|tag| tag.id), Some(3));
    assert!(model.info_by_name("\u{c9}cole").is_none());
    assert_eq!(model.known_tags().as_slice(), ["cat", "dana", "\u{e9}cole"]);
    assert_eq!(model.tags()[1].bg_color, None);
    assert_eq!(model.tags()[1].text_color, Some(0x1122_33ff));
}

#[test]
fn a_changed_definition_replaces_the_infos_but_keeps_the_names_arc() {
    let mut fx = Fixture::new();
    fx.script(vec![
        infos(vec![
            defined(1, "cat", None, None, None),
            defined(2, "dog", None, None, None),
        ]),
        infos(vec![
            defined(1, "cat", None, Some(0xff00_00ff), None),
            defined(2, "dog", None, None, None),
        ]),
        infos(vec![
            defined(1, "cat", None, Some(0xff00_00ff), None),
            defined(2, "dog", None, None, None),
        ]),
    ]);
    fx.refresh(1);
    fx.settle();
    let names = fx.driver.model().known_tags().clone();
    let tags = fx.driver.model().tags().clone();
    let version = fx.driver.model().version();

    fx.send(VocabularyInput::RefreshAfterDefinitionWrite {
        ticket: Some(Ticket(2)),
    });
    fx.settle();
    assert!(
        Arc::ptr_eq(fx.driver.model().known_tags(), &names),
        "a colour is no name"
    );
    assert!(!Arc::ptr_eq(fx.driver.model().tags(), &tags));
    assert_eq!(fx.driver.model().version(), version + 1);
    assert_eq!(fx.driver.model().tags()[0].text_color, Some(0xff00_00ff));

    // The same definitions again replace nothing.
    let tags = fx.driver.model().tags().clone();
    fx.send(VocabularyInput::RefreshAfterDefinitionWrite {
        ticket: Some(Ticket(3)),
    });
    fx.settle();
    assert!(Arc::ptr_eq(fx.driver.model().tags(), &tags));
    assert_eq!(fx.driver.model().version(), version + 1);
}

#[test]
fn a_definition_write_reads_again_even_when_the_vocabulary_is_current() {
    let mut fx = Fixture::new();
    fx.backend.on_list_tags(|_, _, _| page(&["cat"], 1));
    fx.send(VocabularyInput::Refresh { ticket: None });
    fx.settle();
    assert!(!fx.driver.model().is_dirty());
    assert_eq!(fx.calls().len(), 1);

    // A write that changed no name answers nothing new by RefreshAfterMutation.
    fx.after_mutation(false, 1);
    assert_eq!(fx.executor.pending(), 0);
    fx.events();

    fx.send(VocabularyInput::RefreshAfterDefinitionWrite {
        ticket: Some(Ticket(2)),
    });
    assert_eq!(fx.executor.pending(), 1);
    fx.settle();
    assert_eq!(fx.calls().len(), 2);
    assert_eq!(fx.category_calls(), 2);
    assert_eq!(fx.events(), [settled(2, &["cat"])]);
}

#[test]
fn a_definition_write_joins_a_running_pass_and_asks_for_one_more_read() {
    let mut fx = Fixture::new();
    fx.script(vec![page(&["before"], 1), page(&["after"], 1)]);
    fx.refresh(1);
    fx.send(VocabularyInput::RefreshAfterDefinitionWrite {
        ticket: Some(Ticket(2)),
    });
    assert_eq!(fx.executor.pending(), 1);
    fx.settle();
    assert_eq!(fx.known(), ["after"]);
    assert_eq!(fx.calls().len(), 2);
}

#[test]
fn categories_are_replaced_only_when_they_differ() {
    let mut fx = Fixture::new();
    fx.backend.on_list_tags(|_, _, _| page(&["cat"], 1));
    fx.backend
        .on_list_tag_categories(|| Ok(vec![category(1, "Pets", None, None)]));
    fx.refresh(1);
    fx.settle();
    let tags = fx.driver.model().tags().clone();
    let categories = fx.driver.model().categories().clone();
    let version = fx.driver.model().version();

    fx.refresh(2);
    fx.settle();
    assert!(Arc::ptr_eq(fx.driver.model().categories(), &categories));
    assert_eq!(fx.driver.model().version(), version);

    fx.backend
        .on_list_tag_categories(|| Ok(vec![category(1, "Pets", Some(0xff), None)]));
    fx.refresh(3);
    fx.settle();
    assert!(!Arc::ptr_eq(fx.driver.model().categories(), &categories));
    assert!(Arc::ptr_eq(fx.driver.model().tags(), &tags));
    assert_eq!(fx.driver.model().version(), version + 1);
}

#[test]
fn a_tag_resolves_its_style_from_itself_then_its_category_then_the_theme() {
    let mut fx = Fixture::new();
    fx.script(vec![infos(vec![
        defined(1, "own", Some(1), Some(0x0101_01ff), Some(0x0202_02ff)),
        defined(2, "inherits", Some(1), None, None),
        defined(3, "half", Some(1), None, Some(0x0303_03ff)),
        defined(4, "plain", None, None, None),
        defined(5, "elsewhere", Some(2), None, None),
    ])]);
    fx.backend.on_list_tag_categories(|| {
        Ok(vec![
            category(1, "Pets", Some(0x0a0a_0aff), Some(0x0b0b_0bff)),
            category(2, "Places", None, None),
        ])
    });
    fx.refresh(1);
    fx.settle();
    let model = fx.driver.model();

    let style = |name: &str| model.style_by_name(name);
    assert_eq!(style("own").text_color, Some(0x0101_01ff));
    assert_eq!(style("own").bg_color, Some(0x0202_02ff));
    assert_eq!(style("inherits").text_color, Some(0x0a0a_0aff));
    assert_eq!(style("inherits").bg_color, Some(0x0b0b_0bff));
    // Its own background and no text colour: the text is computed, not the category's.
    assert_eq!(style("half").text_color, None);
    assert_eq!(style("half").bg_color, Some(0x0303_03ff));
    assert!(style("half").text_is_computed());
    assert!(style("plain").is_themed());
    assert!(style("elsewhere").is_themed(), "a category without colours");
    assert!(style("unknown").is_themed());
    assert_eq!(style("INHERITS"), style("inherits"));
}

#[test]
fn a_reset_empties_the_infos_the_map_and_the_categories() {
    let mut fx = Fixture::new();
    fx.script(vec![infos(vec![defined(1, "cat", Some(1), None, None)])]);
    fx.backend
        .on_list_tag_categories(|| Ok(vec![category(1, "Pets", None, None)]));
    fx.refresh(1);
    fx.settle();
    let version = fx.driver.model().version();

    fx.send(VocabularyInput::Reset);
    let model = fx.driver.model();
    assert!(model.tags().is_empty());
    assert!(model.known_tags().is_empty());
    assert!(model.categories().is_empty());
    assert!(model.info_by_name("cat").is_none());
    assert_eq!(model.version(), version + 1);
}

#[test]
fn a_reset_or_disposal_before_any_refresh_leaves_an_empty_vocabulary() {
    let mut fx = Fixture::new();
    fx.send(VocabularyInput::Reset);
    assert!(fx.known().is_empty());
    assert!(fx.driver.model().is_dirty());
    assert_eq!(fx.executor.pending(), 0);

    // A refresh after it reads the backend as usual.
    fx.script(vec![page(&["cat"], 1)]);
    fx.refresh(1);
    fx.settle();
    assert_eq!(fx.known(), ["cat"]);
    assert_eq!(fx.events(), [settled(1, &["cat"])]);

    let mut fx = Fixture::new();
    fx.send(VocabularyInput::Dispose);
    assert!(fx.known().is_empty());
    assert_eq!(fx.executor.pending(), 0);
}
