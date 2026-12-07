//! The cases of `SearchTagator.test.tsx` and `createSuggestions.test.ts` that are
//! about the state machine, with the real client and matcher run in place of the
//! worker.

use std::{collections::HashSet, sync::Arc};

use media_tagger_core::models::{TagCategoryFilter, TagInfo};

use super::{Combobox, ComboboxConfig, ComboboxEffect, ComboboxKey};
use crate::{
    model::Model,
    search::{
        matcher::{build_tag_suggestions, TagIndex, TagSuggestion},
        suggestions::{
            EditorId, SuggestionClient, SuggestionEffect, SuggestionEvent, SuggestionFailure,
            SuggestionInput, SuggestionRequest, SuggestionScope,
        },
    },
};

struct Harness {
    combobox: Combobox,
    client: SuggestionClient,
    queued: Vec<SuggestionEffect>,
    searches: usize,
    /// The vocabulary and request of the last search the combobox sent.
    last_search: Option<(Arc<Vec<String>>, SuggestionRequest)>,
    fail_next: bool,
    picks: Vec<String>,
    submits: usize,
    focus_requests: usize,
}

fn vocabulary(tags: &[&str]) -> Arc<Vec<String>> {
    Arc::new(tags.iter().map(|tag| (*tag).to_owned()).collect())
}

impl Harness {
    fn new(tags: &[&str], config: ComboboxConfig) -> Self {
        Self {
            combobox: Combobox::new(EditorId::next(), config, vocabulary(tags)),
            client: SuggestionClient::new(),
            queued: Vec::new(),
            searches: 0,
            last_search: None,
            fail_next: false,
            picks: Vec::new(),
            submits: 0,
            focus_requests: 0,
        }
    }

    fn apply(&mut self, effects: Vec<ComboboxEffect>) {
        for effect in effects {
            match effect {
                ComboboxEffect::Suggest(input) => {
                    if let SuggestionInput::Search {
                        vocabulary,
                        request,
                        ..
                    } = &input
                    {
                        self.searches += 1;
                        self.last_search = Some((Arc::clone(vocabulary), request.clone()));
                    }
                    let effects = self.client.handle(input);
                    self.queued.extend(effects);
                }
                ComboboxEffect::ReplaceToken { .. } => {}
                ComboboxEffect::Pick(tag) => self.picks.push(tag),
                ComboboxEffect::Submit => self.submits += 1,
                ComboboxEffect::FocusInput => self.focus_requests += 1,
            }
        }
    }

    /// Runs every search the client started, as the executor would, and hands the
    /// answers back.
    fn settle(&mut self) {
        loop {
            for event in self.client.take_events() {
                let effects = self.combobox.receive(event);
                self.apply(effects);
            }
            let Some(SuggestionEffect::Search {
                job,
                vocabulary,
                context,
                cancel,
            }) = self.queued.pop()
            else {
                break;
            };
            let result = if std::mem::take(&mut self.fail_next) {
                Err(SuggestionFailure)
            } else {
                let excluded: HashSet<String> = context.excluded.iter().cloned().collect();
                Ok(build_tag_suggestions(
                    context.token.as_ref(),
                    &context.used,
                    &excluded,
                    &TagIndex::new(vocabulary),
                    &cancel,
                ))
            };
            let effects = self
                .client
                .handle(SuggestionInput::Answered { job, result });
            self.queued.extend(effects);
        }
    }

    fn type_text(&mut self, value: &str) {
        let effects = self.combobox.input(value, value.len());
        self.apply(effects);
    }

    fn focus(&mut self) {
        let caret = self.combobox.value().len();
        let effects = self.combobox.focus_in(caret);
        self.apply(effects);
    }

    fn key(&mut self, key: ComboboxKey) -> bool {
        let (handled, effects) = self.combobox.key(key);
        self.apply(effects);
        handled
    }

    /// Answers the last request the combobox sent with `items`, as the client would.
    fn answer_last_search(&mut self, items: &[&str]) {
        let (vocabulary, request) = self.last_search.clone().expect("a search was sent");
        let items: Vec<TagSuggestion> = items
            .iter()
            .map(|value| TagSuggestion {
                value: (*value).to_owned(),
                ranges: Vec::new(),
            })
            .collect();
        let effects = self.combobox.receive(SuggestionEvent::Settled {
            editor: self.combobox.editor(),
            request,
            vocabulary,
            result: Ok(Arc::from(items)),
        });
        self.apply(effects);
    }

    fn values(&self) -> Vec<String> {
        self.combobox
            .items()
            .iter()
            .map(|item| item.value.clone())
            .collect()
    }
}

#[test]
fn the_list_opens_with_results_and_closes_on_escape_blur_and_an_empty_value() {
    let mut h = Harness::new(&["cat", "car"], ComboboxConfig::SEARCH);
    h.focus();
    assert!(!h.combobox.session_open(), "an empty field opens nothing");
    h.type_text("ca");
    assert!(h.combobox.session_open());
    assert!(!h.combobox.popup(), "pending results are not shown");
    h.settle();
    assert_eq!(h.values(), ["cat", "car"]);
    assert!(h.combobox.popup());
    assert_eq!(h.combobox.active(), Some(0));

    h.type_text("cazzzz");
    h.settle();
    assert!(!h.combobox.popup());
    h.type_text("ca");
    h.settle();
    assert!(h.combobox.popup());
    assert!(h.key(ComboboxKey::Escape));
    assert!(!h.combobox.session_open());
    assert!(!h.key(ComboboxKey::Escape), "a second Escape goes on");

    h.type_text("ca");
    h.settle();
    let effects = h.combobox.focus_out();
    h.apply(effects);
    assert!(h.combobox.items().is_empty());
    h.focus();
    h.type_text("");
    assert!(!h.combobox.session_open());
}

#[test]
fn arrows_wrap_and_enter_replaces_the_token_keeping_its_sign() {
    let mut h = Harness::new(&["cat"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("dog -ca");
    h.settle();
    assert!(h.key(ComboboxKey::Down));
    assert_eq!(
        h.combobox.active(),
        Some(0),
        "one item: down wraps to itself"
    );
    let (handled, effects) = h.combobox.key(ComboboxKey::Enter);
    assert!(handled);
    match &effects[..] {
        // The closed session also cancels its request.
        [ComboboxEffect::ReplaceToken {
            range,
            text,
            value,
            caret,
        }, ComboboxEffect::Suggest(SuggestionInput::Cancel { .. })] => {
            // The last token: a space follows, so the field shows it as a chip.
            assert_eq!((range.clone(), text.as_str()), (4..7, "-cat "));
            assert_eq!((value.as_str(), *caret), ("dog -cat ", 9));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(h.combobox.value(), "dog -cat ");
    assert!(!h.combobox.session_open());
    assert_eq!(h.submits, 0);
}

/// D15: a pick replaces a token before others without adding whitespace, and a
/// combobox without `chip_on_pick` never adds any.
#[test]
fn only_a_pick_for_the_last_token_adds_a_space() {
    let mut h = Harness::new(&["cat"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca dog");
    let effects = h.combobox.caret_moved(1);
    h.apply(effects);
    h.settle();
    assert_eq!(h.values(), ["cat"]);
    let (_, effects) = h.combobox.key(ComboboxKey::Enter);
    assert!(
        matches!(
            &effects[..],
            [ComboboxEffect::ReplaceToken { text, value, caret, .. }, ..]
                if text == "cat" && value == "cat dog" && *caret == 3
        ),
        "{effects:?}"
    );

    let config = ComboboxConfig {
        chip_on_pick: false,
        ..ComboboxConfig::SEARCH
    };
    let mut h = Harness::new(&["cat"], config);
    h.focus();
    h.type_text("ca");
    h.settle();
    let (_, effects) = h.combobox.key(ComboboxKey::Enter);
    assert!(
        matches!(
            &effects[..],
            [ComboboxEffect::ReplaceToken { value, .. }, ..] if value == "cat"
        ),
        "{effects:?}"
    );
}

#[test]
fn enter_without_items_submits() {
    let mut h = Harness::new(&[], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("bird");
    h.settle();
    assert!(h.key(ComboboxKey::Enter));
    assert_eq!(h.submits, 1);
}

#[test]
fn a_pick_for_the_owner_can_keep_the_list_open_on_the_same_item() {
    let config = ComboboxConfig {
        auto_select_first: true,
        pick_to_owner: true,
        keep_open_on_pick: true,
        chip_on_pick: false,
    };
    let mut h = Harness::new(&["cat", "car", "castle"], config);
    h.focus();
    h.type_text("ca");
    h.settle();
    assert!(h.key(ComboboxKey::Down));
    assert_eq!(h.combobox.active(), Some(1));
    assert!(h.key(ComboboxKey::Enter));
    assert_eq!(h.picks, ["car"]);
    assert_eq!(h.focus_requests, 1);
    assert!(h.combobox.popup());
    assert_eq!(h.combobox.active(), Some(1));
}

#[test]
fn without_auto_selection_enter_submits_until_an_arrow_key() {
    let config = ComboboxConfig {
        auto_select_first: false,
        pick_to_owner: true,
        keep_open_on_pick: false,
        chip_on_pick: false,
    };
    let mut h = Harness::new(&["cat", "car"], config);
    h.focus();
    h.type_text("ca");
    h.settle();
    assert_eq!(h.combobox.active(), None);
    assert!(h.key(ComboboxKey::Enter));
    assert_eq!((h.submits, h.picks.len()), (1, 0));
    assert!(h.key(ComboboxKey::Down));
    assert!(h.key(ComboboxKey::Enter));
    assert_eq!(h.picks, ["cat"]);
}

#[test]
fn operators_and_group_names_ask_for_nothing() {
    let mut h = Harness::new(
        &["tags", "tagstone", "trip-2026", "cat"],
        ComboboxConfig::SEARCH,
    );
    h.focus();
    for value in ["tags", "gN:trip-2026", "gN:Trip 2026", "gN:\"Trip 2026\""] {
        h.type_text(value);
        h.settle();
        assert!(h.combobox.items().is_empty(), "{value}");
    }
    assert_eq!(h.searches, 0);
    h.type_text("cat 2026");
    h.settle();
    assert_eq!(h.values(), ["trip-2026"]);
}

#[test]
fn obsolete_answers_are_dropped_and_blur_stops_reading() {
    let mut h = Harness::new(&["cat", "dog"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca");
    assert_eq!(h.searches, 1);
    let effects = h.combobox.caret_moved(2);
    h.apply(effects);
    assert_eq!(h.searches, 1, "the same request is not sent twice");
    h.type_text("do");
    h.settle();
    assert_eq!(h.values(), ["dog"]);
    let effects = h.combobox.focus_out();
    h.apply(effects);
    assert!(h.combobox.items().is_empty());
    assert_eq!(h.searches, 2);
}

#[test]
fn a_failure_lasts_across_blur_until_the_context_or_vocabulary_changes() {
    let mut h = Harness::new(&["cat"], ComboboxConfig::SEARCH);
    h.focus();
    h.fail_next = true;
    h.type_text("ca");
    h.settle();
    assert!(h.combobox.failed());
    let effects = h.combobox.focus_out();
    h.apply(effects);
    assert!(h.combobox.failed(), "blur keeps the Retry");
    let effects = h.combobox.set_value("", 0);
    h.apply(effects);
    assert!(!h.combobox.failed());

    h.focus();
    h.type_text("ca");
    h.settle();
    assert!(h.combobox.failed(), "the client stays failed until Retry");
    let effects = h.combobox.retry();
    assert!(matches!(effects[0], ComboboxEffect::FocusInput));
    h.apply(effects);
    h.settle();
    assert!(!h.combobox.failed());
    assert_eq!(h.values(), ["cat"]);

    h.fail_next = true;
    h.type_text("c");
    h.settle();
    assert!(h.combobox.failed());
    let effects = h.combobox.set_vocabulary(&vocabulary(&["car"]));
    h.apply(effects);
    assert!(!h.combobox.failed());
}

#[test]
fn a_disabled_field_closes_and_takes_no_key() {
    let mut h = Harness::new(&["cat"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca");
    h.settle();
    let effects = h.combobox.set_disabled(true);
    h.apply(effects);
    assert!(!h.combobox.session_open());
    assert!(!h.key(ComboboxKey::Enter));
    assert_eq!(h.submits, 0);
}

#[test]
fn a_new_vocabulary_hides_the_old_results_and_resets_the_active_item() {
    let mut h = Harness::new(&["cat", "car", "camera"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca");
    h.settle();
    assert!(h.key(ComboboxKey::Down));
    assert!(h.key(ComboboxKey::Down));
    assert_eq!(h.values()[2], "camera");
    let effects = h.combobox.set_vocabulary(&vocabulary(&["camera", "cat"]));
    h.apply(effects);
    assert!(
        h.combobox.items().is_empty(),
        "results of the old vocabulary are hidden"
    );
    h.settle();
    assert_eq!(h.values(), ["camera", "cat"]);
    assert_eq!(h.combobox.active(), Some(0));
}

/// The tag editors (lightbox side panel, bulk dock) offer the same Retry as the search
/// field (`SearchTagator` was shared): a failed search shows it across a blur, it is
/// hidden while editing is disabled, and Retry focuses the field and shows the answer
/// without making an item active or picking one.
#[test]
fn a_tag_editor_recovers_from_a_failed_search_through_retry() {
    let mut h = Harness::new(&["cat", "dog"], crate::tagging::TAG_EDITOR_COMBOBOX);
    let effects = h.combobox.set_excluded(vec!["dog".to_owned()]);
    h.apply(effects);
    h.focus();
    h.fail_next = true;
    h.type_text("ca");
    h.settle();
    assert!(h.combobox.failed());
    assert!(h.combobox.items().is_empty());
    let effects = h.combobox.focus_out();
    h.apply(effects);
    assert!(h.combobox.failed(), "Tab to the Retry keeps it");

    let effects = h.combobox.set_disabled(true);
    h.apply(effects);
    assert!(!h.combobox.failed(), "a disabled editor shows no Retry");
    let effects = h.combobox.set_disabled(false);
    h.apply(effects);
    assert!(h.combobox.failed());

    let effects = h.combobox.retry();
    h.apply(effects);
    assert_eq!(h.focus_requests, 1, "Retry gives the field the focus");
    h.focus();
    h.settle();
    assert!(!h.combobox.failed());
    assert_eq!(h.values(), ["cat"]);
    assert!(h.combobox.popup());
    assert_eq!(h.combobox.active(), None);
    assert!(h.picks.is_empty());
    assert_eq!(h.combobox.value(), "ca");
}

/// The searches among the effects, with their requests.
fn searches_of(effects: &[ComboboxEffect]) -> Vec<&SuggestionRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            ComboboxEffect::Suggest(SuggestionInput::Search { request, .. }) => Some(request),
            _ => None,
        })
        .collect()
}

fn cancels(effects: &[ComboboxEffect]) -> usize {
    effects
        .iter()
        .filter(|effect| {
            matches!(
                effect,
                ComboboxEffect::Suggest(SuggestionInput::Cancel { .. })
            )
        })
        .count()
}

/// A focused search field with "ca" typed and its three answers shown.
fn shown_search() -> Harness {
    let mut h = Harness::new(&["cat", "car", "cap"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca");
    h.settle();
    assert_eq!(h.values(), ["cat", "car", "cap"]);
    h
}

#[test]
fn the_owner_sets_the_value_with_the_caret_clamped_and_reads_focus_and_disabling() {
    let mut h = Harness::new(&["cat"], ComboboxConfig::SEARCH);
    h.combobox.set_value("abc", 10);
    assert_eq!(h.combobox.caret(), 3, "the caret stays inside the value");
    h.combobox.set_value("abc", 2);
    assert_eq!(h.combobox.caret(), 2);
    assert_eq!(h.combobox.value(), "abc");

    assert!(!h.combobox.is_focused());
    h.focus();
    assert!(h.combobox.is_focused());
    let effects = h.combobox.focus_out();
    h.apply(effects);
    assert!(!h.combobox.is_focused());

    assert!(!h.combobox.is_disabled());
    h.combobox.set_disabled(true);
    assert!(h.combobox.is_disabled());
    h.combobox.set_disabled(false);
    assert!(!h.combobox.is_disabled());
}

#[test]
fn no_item_is_active_while_the_answer_is_pending() {
    let mut h = Harness::new(&["cat", "car"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca");
    assert!(h.combobox.session_open());
    assert!(h.combobox.items().is_empty());
    assert_eq!(h.combobox.active(), None);
    h.settle();
    assert_eq!(h.combobox.active(), Some(0));
}

#[test]
fn escape_closes_the_list_cancels_its_request_and_the_caret_asks_for_nothing() {
    let mut h = shown_search();
    let (handled, effects) = h.combobox.key(ComboboxKey::Escape);
    assert!(handled);
    assert_eq!(cancels(&effects), 1, "{effects:?}");
    h.apply(effects);
    assert!(h.combobox.items().is_empty());
    assert!(!h.combobox.popup());
    let before = h.searches;
    let effects = h.combobox.caret_moved(1);
    assert!(searches_of(&effects).is_empty(), "{effects:?}");
    h.apply(effects);
    assert_eq!(h.searches, before);
    assert!(h.combobox.items().is_empty());
}

#[test]
fn the_owner_changing_the_value_or_enabling_the_field_does_not_open_the_session() {
    // A cleared value closes the session; a value set after it does not open it.
    let mut h = shown_search();
    let effects = h.combobox.set_value("", 0);
    h.apply(effects);
    assert!(!h.combobox.session_open());
    let before = h.searches;
    let effects = h.combobox.set_value("ca", 2);
    assert!(searches_of(&effects).is_empty(), "{effects:?}");
    h.apply(effects);
    assert!(!h.combobox.session_open());
    assert_eq!(h.searches, before);

    // Disabling closes it, and enabling again does not reopen it.
    let mut h = shown_search();
    let effects = h.combobox.set_disabled(true);
    h.apply(effects);
    assert!(!h.combobox.session_open());
    let before = h.searches;
    let effects = h.combobox.set_disabled(false);
    assert!(searches_of(&effects).is_empty(), "{effects:?}");
    h.apply(effects);
    assert!(!h.combobox.session_open());
    assert_eq!(h.searches, before);
}

/// Going back to an earlier request shows its answer at once, while the request is
/// sent again; the fresh answer then replaces the items and the active item follows
/// the tag it was on.
fn shown_again_with_the_third_item_active() -> Harness {
    let mut h = shown_search();
    h.type_text("c");
    assert!(
        h.combobox.items().is_empty(),
        "another request, nothing shown"
    );
    let before = h.searches;
    h.type_text("ca");
    assert_eq!(h.searches, before + 1, "the request is sent again");
    assert_eq!(
        h.values(),
        ["cat", "car", "cap"],
        "its earlier answer shows"
    );
    assert!(h.key(ComboboxKey::Down));
    assert!(h.key(ComboboxKey::Down));
    assert_eq!(h.combobox.active(), Some(2));
    h
}

#[test]
fn a_fresh_answer_keeps_the_active_tag_where_it_moved_to() {
    let mut h = shown_again_with_the_third_item_active();
    h.answer_last_search(&["cap", "cat"]);
    assert_eq!(h.values(), ["cap", "cat"]);
    assert_eq!(h.combobox.active(), Some(0), "\"cap\" is first now");

    let mut h = shown_again_with_the_third_item_active();
    h.answer_last_search(&["car", "cat", "cap"]);
    assert_eq!(h.combobox.active(), Some(2), "the tag, not the position");
}

#[test]
fn a_fresh_answer_without_the_active_tag_clamps_the_active_item_to_its_last() {
    let mut h = shown_again_with_the_third_item_active();
    h.answer_last_search(&["x", "y"]);
    assert_eq!(h.values(), ["x", "y"]);
    assert_eq!(h.combobox.active(), Some(1));
}

#[test]
fn a_click_reopens_a_closed_session_unless_the_field_is_disabled() {
    let mut h = shown_search();
    assert!(h.key(ComboboxKey::Escape));
    assert!(!h.combobox.session_open());
    let before = h.searches;
    let effects = h.combobox.click(2);
    h.apply(effects);
    assert!(h.combobox.session_open());
    assert_eq!(h.searches, before + 1);
    h.settle();
    assert!(h.combobox.popup());
    assert_eq!(h.values(), ["cat", "car", "cap"]);

    let mut h = shown_search();
    let effects = h.combobox.set_disabled(true);
    h.apply(effects);
    let effects = h.combobox.click(1);
    h.apply(effects);
    assert!(!h.combobox.session_open());
    let effects = h.combobox.set_disabled(false);
    h.apply(effects);
    assert!(!h.combobox.session_open(), "the click did not open it");
}

#[test]
fn a_scope_restricts_the_request_and_only_a_changed_scope_asks_again() {
    let tags = |names: &[&str]| -> Arc<Vec<TagInfo>> {
        Arc::new(
            names
                .iter()
                .zip(1..)
                .map(|(name, id)| TagInfo::plain(id, *name))
                .collect(),
        )
    };
    let (list, same_content) = (tags(&["cat", "car"]), tags(&["cat", "car"]));
    let category = TagCategoryFilter::Category(7);
    let mut h = Harness::new(&["cat", "car"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca");
    assert_eq!(h.combobox.scope(), None);

    let effects = h.combobox.set_scope(Some(category), &list);
    match searches_of(&effects)[..] {
        [request] => assert_eq!(
            request.context.scope,
            Some(SuggestionScope {
                filter: category,
                tags: Arc::clone(&list),
            })
        ),
        ref other => panic!("{other:?}"),
    }
    h.apply(effects);
    assert_eq!(h.combobox.scope(), Some(category));

    let effects = h.combobox.set_scope(Some(category), &list);
    assert!(effects.is_empty(), "the same scope changes nothing");
    let effects = h.combobox.set_scope(Some(category), &same_content);
    assert_eq!(searches_of(&effects).len(), 1, "a new list is a new scope");
    h.apply(effects);
    let effects = h
        .combobox
        .set_scope(Some(TagCategoryFilter::Uncategorized), &same_content);
    assert_eq!(
        searches_of(&effects).len(),
        1,
        "another filter is a new scope"
    );
    h.apply(effects);
    assert_eq!(h.combobox.scope(), Some(TagCategoryFilter::Uncategorized));

    let effects = h.combobox.set_scope(None, &list);
    assert!(searches_of(&effects)[0].context.scope.is_none());
    assert_eq!(h.combobox.scope(), None);
}

#[test]
fn excluded_tags_reach_the_request_and_the_same_list_changes_nothing() {
    let mut h = Harness::new(&["cat", "car"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca");
    let excluded = vec!["car".to_owned()];
    let effects = h.combobox.set_excluded(excluded.clone());
    match searches_of(&effects)[..] {
        [request] => {
            assert_eq!(request.context.excluded, excluded);
            assert!(request.context.used.contains("car"));
        }
        ref other => panic!("{other:?}"),
    }
    h.apply(effects);
    assert!(h.combobox.set_excluded(excluded).is_empty());
    h.settle();
    assert_eq!(h.values(), ["cat"]);
}

#[test]
fn with_the_answer_pending_no_key_but_enter_is_taken() {
    let mut h = Harness::new(&["cat", "car"], ComboboxConfig::SEARCH);
    h.focus();
    h.type_text("ca");
    assert!(h.combobox.session_open());
    assert!(h.combobox.items().is_empty());
    assert!(!h.key(ComboboxKey::Escape), "Escape reaches the next layer");
    assert!(!h.key(ComboboxKey::Up));
    assert!(!h.key(ComboboxKey::Down));
    assert!(h.combobox.session_open(), "Escape did not close it");
    assert!(h.key(ComboboxKey::Enter));
    assert_eq!(h.submits, 1);
}

#[test]
fn up_without_an_active_item_takes_the_last_one() {
    let config = ComboboxConfig {
        auto_select_first: false,
        pick_to_owner: true,
        keep_open_on_pick: false,
        chip_on_pick: false,
    };
    let mut h = Harness::new(&["cat", "car", "cap"], config);
    h.focus();
    h.type_text("ca");
    h.settle();
    assert_eq!(h.combobox.active(), None);
    assert!(h.key(ComboboxKey::Up));
    assert_eq!(h.combobox.active(), Some(2));
}

#[test]
fn up_wraps_from_the_first_item_to_the_last() {
    let mut h = shown_search();
    assert_eq!(h.combobox.active(), Some(0));
    assert!(h.key(ComboboxKey::Up));
    assert_eq!(h.combobox.active(), Some(2));
    assert!(h.key(ComboboxKey::Up));
    assert_eq!(h.combobox.active(), Some(1));
    assert!(h.key(ComboboxKey::Up));
    assert_eq!(h.combobox.active(), Some(0));
    assert!(h.key(ComboboxKey::Down));
    assert_eq!(h.combobox.active(), Some(1));
}

#[test]
fn a_press_on_an_item_picks_it_and_one_past_the_end_does_nothing() {
    let mut h = shown_search();
    assert!(h.combobox.pick_at(3).is_empty());
    assert_eq!(h.combobox.value(), "ca");
    assert!(h.combobox.session_open());

    let effects = h.combobox.pick_at(1);
    match &effects[..] {
        [ComboboxEffect::ReplaceToken {
            range, text, value, ..
        }, ..] => {
            assert_eq!((range.clone(), text.as_str()), (0..2, "car "));
            assert_eq!(value, "car ");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(h.combobox.value(), "car ");
    assert!(!h.combobox.session_open());
}

#[test]
fn a_pick_for_the_owner_closes_the_list_unless_it_is_kept_open() {
    let config = ComboboxConfig {
        auto_select_first: true,
        pick_to_owner: true,
        keep_open_on_pick: false,
        chip_on_pick: false,
    };
    let mut h = Harness::new(&["cat", "car", "cap"], config);
    h.focus();
    h.type_text("ca");
    h.settle();
    assert!(h.key(ComboboxKey::Down));
    assert!(h.key(ComboboxKey::Enter));
    assert_eq!(h.picks, ["car"]);
    assert_eq!(h.focus_requests, 0);
    assert!(h.combobox.is_focused());
    assert_eq!(
        h.combobox.value(),
        "ca",
        "the owner decides what the field shows"
    );
    assert!(!h.combobox.session_open());
    assert!(!h.combobox.popup());
    assert!(h.combobox.items().is_empty());
}
