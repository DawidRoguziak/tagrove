//! The tags page against the scripted backend and the deterministic executor.

use std::{
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use media_tagger_core::models::{
    tag_errors, DeleteTagSummary, RenameTagSummary, SetTagMetaTagsSummary, TagCategory,
    TagCategoryFilter, TagCategoryMove, TagDefinitionPage, TagDefinitionRow, TagInfo, TagLinks,
};

use super::{
    rows_in_view, run_tags_call, ColorSlot, ListState, MergeConfirm, RowState, TagDeleteConfirm,
    TagOperationOutcome, TagsCommand, TagsEffect, TagsInput, TagsPage, COLOR_WRITE_DELAY,
    CREATE_TAG_ERROR, DELETE_TAG_ERROR, EDITOR_LOAD_ERROR, EDITOR_SAVE_ERROR, EMPTY_NAME,
    FILTER_DEBOUNCE, INVALID_NAME, MAX_CACHED_PAGES, OPERATION_BUSY, RENAME_TAG_ERROR,
    TAG_PAGE_SIZE, TAG_ROW_HEIGHT,
};
use crate::{
    backend::{fake::Call, Backend, BackendError, FakeBackend},
    exec::{Executor, ManualExecutor},
    model::{Dispatch, Driver, Runner},
    settings::{status::StatusMessage, PathDialogKind},
};

/// Runs the page's calls and timers; records what it asks of the runtime.
struct PageRunner {
    backend: Arc<dyn Backend>,
    asked: Arc<Mutex<Vec<TagsEffect>>>,
}

impl Runner<TagsPage> for PageRunner {
    fn run(&mut self, effect: TagsEffect, dispatch: &Dispatch<TagsInput>) {
        match effect {
            TagsEffect::Call(call) => {
                run_tags_call(&self.backend, call, dispatch, std::convert::identity);
            }
            TagsEffect::Timer { token, delay } => {
                dispatch.after(delay, TagsInput::TimerFired(token));
            }
            other => self.asked.lock().unwrap().push(other),
        }
    }
}

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    asked: Arc<Mutex<Vec<TagsEffect>>>,
    driver: Driver<TagsPage, PageRunner>,
}

fn tag(id: i64, name: &str) -> TagInfo {
    TagInfo::plain(id, name)
}

fn row(id: i64, name: &str) -> TagDefinitionRow {
    TagDefinitionRow {
        tag: tag(id, name),
        media_count: id * 2,
        meta_tag_count: 0,
    }
}

fn category(id: i64, name: &str, position: i64) -> TagCategory {
    TagCategory {
        id,
        name: name.to_owned(),
        position,
        text_color: None,
        bg_color: None,
    }
}

/// A library of `total` tags named `tag-<index>`, IDs from 1.
fn page_of(total: usize, offset: i64, limit: i64) -> TagDefinitionPage {
    let start = usize::try_from(offset).unwrap();
    let end = (start + usize::try_from(limit).unwrap()).min(total);
    TagDefinitionPage {
        items: (start..end)
            .map(|index| row(index as i64 + 1, &format!("tag-{index}")))
            .collect(),
        total: total as i64,
    }
}

impl Fixture {
    fn new() -> Self {
        let backend = Arc::new(FakeBackend::strict());
        let executor = Arc::new(ManualExecutor::new());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let driver = Driver::new(
            TagsPage::new(),
            PageRunner {
                backend: backend.clone(),
                asked: asked.clone(),
            },
            executor.clone() as Arc<dyn Executor>,
        );
        Self {
            backend,
            executor,
            asked,
            driver,
        }
    }

    /// A library of `total` tags and two categories.
    fn library(total: usize) -> Self {
        let fx = Self::new();
        fx.backend
            .on_list_tag_definitions(move |_, _, offset, limit| Ok(page_of(total, offset, limit)))
            .on_list_tag_categories(|| {
                Ok(vec![category(1, "people", 0), category(2, "places", 1)])
            });
        fx
    }

    fn send(&mut self, command: TagsCommand) {
        self.driver.handle(TagsInput::Command(command));
    }

    fn settle(&mut self) {
        while self.executor.run_all() > 0 || self.driver.pump() > 0 {}
    }

    fn page(&self) -> &TagsPage {
        self.driver.model()
    }

    fn take_calls(&self) -> Vec<Call> {
        self.backend.take_calls()
    }

    fn asked(&self) -> Vec<TagsEffect> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    /// Opens the modal of tag 7 ("dana") with no meta-tags and one member.
    fn open_dana(&mut self) {
        self.backend
            .on_get_tag_definition(|id| Ok(Some(row(id, "dana"))))
            .on_get_tag_links(|_| {
                Ok(TagLinks {
                    meta_tags: Vec::new(),
                    members: vec![tag(9, "kit")],
                })
            });
        self.send(TagsCommand::OpenEditor(7));
        self.settle();
        assert!(!self.page().editor().unwrap().is_loading());
        self.take_calls();
        self.asked();
    }

    fn advance(&mut self, by: Duration) {
        self.executor.advance(by);
        self.settle();
    }
}

fn list_calls(calls: &[Call]) -> Vec<(String, TagCategoryFilter, i64)> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::ListTagDefinitions {
                query,
                category,
                offset,
                limit,
            } => {
                assert_eq!(*limit, TAG_PAGE_SIZE as i64);
                Some((query.clone(), *category, *offset))
            }
            _ => None,
        })
        .collect()
}

fn ready_name(page: &TagsPage, index: usize) -> Option<String> {
    match page.rows().row(index) {
        RowState::Ready(row) => Some(row.tag.name.clone()),
        _ => None,
    }
}

#[test]
fn a_hidden_page_reads_nothing_and_showing_it_reads_the_categories_and_the_first_page() {
    let mut fx = Fixture::library(250);
    fx.send(TagsCommand::SetViewport {
        first: 0,
        count: 20,
    });
    fx.settle();
    assert!(fx.take_calls().is_empty());

    fx.send(TagsCommand::Show);
    assert_eq!(fx.page().rows().state(), ListState::Loading);
    fx.settle();

    let calls = fx.take_calls();
    assert!(calls.contains(&Call::ListTagCategories {}));
    assert_eq!(
        list_calls(&calls),
        [(String::new(), TagCategoryFilter::All, 0)]
    );
    assert_eq!(fx.page().rows().state(), ListState::Rows(250));
    assert_eq!(ready_name(fx.page(), 0).as_deref(), Some("tag-0"));
    assert_eq!(fx.page().categories().len(), 2);
    assert!(fx.page().categories_loaded());
}

#[test]
fn the_rows_in_view_ask_for_their_pages_once_and_a_filter_keeps_its_own_cache() {
    let mut fx = Fixture::library(1_000);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();

    // Rows 450..470 and the overscan lie in page 4.
    fx.send(TagsCommand::SetViewport {
        first: 450,
        count: 20,
    });
    fx.settle();
    assert_eq!(
        list_calls(&fx.take_calls()),
        [(String::new(), TagCategoryFilter::All, 400)]
    );
    assert_eq!(ready_name(fx.page(), 455).as_deref(), Some("tag-455"));
    // Near a page's edge the overscan reaches the next one.
    fx.send(TagsCommand::SetViewport {
        first: 590,
        count: 20,
    });
    fx.settle();
    assert_eq!(
        list_calls(&fx.take_calls()),
        [
            (String::new(), TagCategoryFilter::All, 500),
            (String::new(), TagCategoryFilter::All, 600)
        ]
    );

    fx.send(TagsCommand::SetCategoryFilter(TagCategoryFilter::Category(
        1,
    )));
    assert_eq!(fx.page().rows().state(), ListState::Loading);
    assert_eq!(fx.page().rows().scroll_resets(), 1);
    fx.settle();
    assert_eq!(
        list_calls(&fx.take_calls()),
        [(String::new(), TagCategoryFilter::Category(1), 0)]
    );

    // Back to every tag: its pages are still cached.
    fx.send(TagsCommand::SetCategoryFilter(TagCategoryFilter::All));
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert_eq!(fx.page().rows().state(), ListState::Rows(1_000));
}

#[test]
fn the_cache_keeps_at_most_its_page_budget() {
    let mut fx = Fixture::library(100_000);
    fx.send(TagsCommand::Show);
    fx.settle();
    for page in (0..100).step_by(3) {
        fx.send(TagsCommand::SetViewport {
            first: page * TAG_PAGE_SIZE + 40,
            count: 20,
        });
        fx.settle();
    }
    assert!(fx.page().rows().cached_pages() <= MAX_CACHED_PAGES);
    // The rows in view stay.
    assert!(ready_name(fx.page(), 99 * TAG_PAGE_SIZE + 45).is_some());
}

#[test]
fn the_name_filter_is_debounced_and_trimmed() {
    let mut fx = Fixture::library(10);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();

    fx.send(TagsCommand::SetFilterText("ca".into()));
    fx.send(TagsCommand::SetFilterText(" cat ".into()));
    fx.settle();
    assert!(fx.take_calls().is_empty(), "nothing before the delay");
    assert_eq!(fx.page().filter_text(), " cat ");

    fx.advance(FILTER_DEBOUNCE);
    assert_eq!(
        list_calls(&fx.take_calls()),
        [("cat".to_owned(), TagCategoryFilter::All, 0)]
    );
    assert_eq!(fx.page().rows().key().query, "cat");
}

#[test]
fn an_empty_list_says_whether_the_filters_or_the_library_are_empty() {
    let mut fx = Fixture::library(0);
    fx.send(TagsCommand::Show);
    fx.settle();
    assert_eq!(
        fx.page().rows().state(),
        ListState::Empty { filtered: false }
    );
    fx.send(TagsCommand::SetCategoryFilter(
        TagCategoryFilter::Uncategorized,
    ));
    fx.settle();
    assert_eq!(
        fx.page().rows().state(),
        ListState::Empty { filtered: true }
    );
}

#[test]
fn a_failed_first_page_is_shown_and_retried_on_request_only() {
    let mut fx = Fixture::new();
    let failing = Arc::new(Mutex::new(true));
    let fail = failing.clone();
    fx.backend
        .on_list_tag_definitions(move |_, _, offset, limit| {
            if *fail.lock().unwrap() {
                Err(BackendError::rejected("synthetic read failure"))
            } else {
                Ok(page_of(3, offset, limit))
            }
        });
    fx.send(TagsCommand::Show);
    fx.settle();
    match fx.page().rows().state() {
        ListState::Failed(error) => assert_eq!(error.text(), "synthetic read failure"),
        other => panic!("unexpected state {other:?}"),
    }
    fx.take_calls();
    fx.send(TagsCommand::SetViewport { first: 0, count: 5 });
    fx.settle();
    assert!(fx.take_calls().is_empty(), "a failure waits for Retry");

    *failing.lock().unwrap() = false;
    fx.send(TagsCommand::RetryList);
    fx.settle();
    assert_eq!(fx.page().rows().state(), ListState::Rows(3));
}

#[test]
fn a_page_read_before_a_write_is_dropped_and_read_again() {
    let mut fx = Fixture::new();
    let names = Arc::new(Mutex::new(vec!["cat"]));
    let served = names.clone();
    fx.backend
        .on_list_tag_definitions(move |_, _, _, _| {
            let names = served.lock().unwrap().clone();
            Ok(TagDefinitionPage {
                total: names.len() as i64,
                items: names
                    .iter()
                    .enumerate()
                    .map(|(index, name)| row(index as i64 + 1, name))
                    .collect(),
            })
        })
        .on_create_tag(|name, _| Ok(tag(5, &name)))
        .on_get_tag_definition(|id| Ok(Some(row(id, "blond"))))
        .on_get_tag_links(|_| {
            Ok(TagLinks {
                meta_tags: Vec::new(),
                members: Vec::new(),
            })
        });
    fx.send(TagsCommand::Show);
    // The categories and the first page wait; the create goes out after them.
    fx.send(TagsCommand::CreateTag {
        name: "blond".into(),
        category_id: None,
    });
    assert_eq!(fx.executor.pending(), 3);
    // The create answers first; the page read before it is stale.
    *names.lock().unwrap() = vec!["blond", "cat"];
    assert!(fx.executor.run_nth(2));
    fx.driver.pump();
    *names.lock().unwrap() = vec!["cat"];
    // The categories and the page read before the create are the first two tasks.
    assert!(fx.executor.run_nth(1));
    fx.driver.pump();
    assert_eq!(
        fx.page().rows().state(),
        ListState::Loading,
        "the old page is dropped"
    );
    *names.lock().unwrap() = vec!["blond", "cat"];
    fx.settle();
    assert_eq!(fx.page().rows().state(), ListState::Rows(2));
    assert_eq!(ready_name(fx.page(), 0).as_deref(), Some("blond"));
}

#[test]
fn a_new_tag_is_checked_created_and_opened() {
    let mut fx = Fixture::library(1);
    fx.backend
        .on_create_tag(|name, category_id| {
            assert_eq!(category_id, Some(2));
            Ok(TagInfo {
                category_id,
                ..tag(42, &name)
            })
        })
        .on_get_tag_definition(|id| Ok(Some(row(id, "cat"))))
        .on_get_tag_links(|_| {
            Ok(TagLinks {
                meta_tags: Vec::new(),
                members: Vec::new(),
            })
        });
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();

    let refusal = |key| StatusMessage::FailedKey {
        prefix: CREATE_TAG_ERROR,
        key,
        params: crate::i18n::Params::new(),
    };
    fx.send(TagsCommand::CreateTag {
        name: "   ".into(),
        category_id: Some(2),
    });
    assert_eq!(fx.page().list_notice(), Some(&refusal(EMPTY_NAME)));
    fx.send(TagsCommand::CreateTag {
        name: "new york".into(),
        category_id: Some(2),
    });
    assert_eq!(fx.page().list_notice(), Some(&refusal(INVALID_NAME)));
    fx.settle();
    assert!(fx.take_calls().is_empty());

    fx.send(TagsCommand::CreateTag {
        name: " Cat ".into(),
        category_id: Some(2),
    });
    assert_eq!(fx.page().list_notice(), None);
    assert_eq!(fx.page().tag_creations(), 0, "not before the answer");
    fx.settle();
    let calls = fx.take_calls();
    assert!(calls.contains(&Call::CreateTag {
        name: "cat".into(),
        category_id: Some(2)
    }));
    assert_eq!(fx.page().tag_creations(), 1);
    assert_eq!(fx.page().editor().map(|editor| editor.tag_id()), Some(42));
    assert!(fx.asked().contains(&TagsEffect::DefinitionsChanged));
    // The list is read again to show the new row.
    assert!(!list_calls(&calls).is_empty());

    fx.backend
        .on_create_tag(|_, _| Err(BackendError::rejected(tag_errors::TAG_EXISTS)));
    fx.send(TagsCommand::CreateTag {
        name: "cat".into(),
        category_id: None,
    });
    fx.settle();
    let notice = fx.page().list_notice().unwrap();
    assert_eq!(notice.error_key(), Some(CREATE_TAG_ERROR));
    assert_eq!(
        notice.resolve(&crate::i18n::I18n::new(crate::i18n::Language::En)),
        "The tag could not be created: A tag with this name already exists."
    );
}

#[test]
fn the_modal_loads_the_definition_and_the_links_and_a_gone_tag_is_an_error() {
    let mut fx = Fixture::new();
    fx.open_dana();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.name(), Some("dana"));
    assert_eq!(editor.media_count(), Some(14));
    assert_eq!(editor.members(), [tag(9, "kit")]);
    assert!(editor.can_rename() && editor.can_delete());

    fx.backend.on_get_tag_definition(|_| Ok(None));
    fx.send(TagsCommand::OpenEditor(3));
    fx.settle();
    let editor = fx.page().editor().unwrap();
    assert!(!editor.can_rename() && !editor.can_delete());
    let error = editor.load_error().unwrap();
    assert_eq!(error.error_key(), Some(EDITOR_LOAD_ERROR));
    assert!(
        matches!(error, StatusMessage::Failed { detail, .. } if detail == tag_errors::TAG_NOT_FOUND)
    );
}

#[test]
fn a_reply_for_a_modal_that_was_replaced_is_dropped() {
    let mut fx = Fixture::new();
    fx.backend
        .on_get_tag_definition(|id| Ok(Some(row(id, &format!("tag-{id}")))))
        .on_get_tag_links(|_| {
            Ok(TagLinks {
                meta_tags: Vec::new(),
                members: Vec::new(),
            })
        });
    fx.send(TagsCommand::OpenEditor(1));
    fx.send(TagsCommand::OpenEditor(2));
    fx.settle();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.tag_id(), 2);
    assert_eq!(editor.name(), Some("tag-2"));
}

#[test]
fn a_colour_drag_is_a_draft_and_is_written_once_after_the_delay() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend.on_update_tag_style(|id, text, bg| {
        Ok(TagInfo {
            text_color: text,
            bg_color: bg,
            ..tag(id, "dana")
        })
    });

    for alpha in 0..10_u32 {
        fx.send(TagsCommand::SetTagColor {
            slot: ColorSlot::Background,
            value: Some(0x3b82_f600 | alpha),
        });
    }
    fx.settle();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.colors(), (None, Some(0x3b82_f609)));
    assert_eq!(editor.stored_colors(), (None, None), "nothing written yet");
    assert_eq!(editor.preview_tag().unwrap().bg_color, Some(0x3b82_f609));
    assert!(fx.take_calls().is_empty());

    fx.advance(COLOR_WRITE_DELAY);
    assert_eq!(
        fx.take_calls(),
        [Call::UpdateTagStyle {
            tag_id: 7,
            text_color: None,
            bg_color: Some(0x3b82_f609)
        }]
    );
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.stored_colors(), (None, Some(0x3b82_f609)));
    assert!(!editor.colors_pending());
    assert_eq!(fx.asked(), [TagsEffect::DefinitionsChanged]);

    // Commit writes at once (the end of a drag, Enter, a swatch).
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Text,
        value: Some(0xffff_ffff),
    });
    fx.send(TagsCommand::CommitTagColors);
    fx.settle();
    assert_eq!(fx.take_calls().len(), 1);
    assert_eq!(
        fx.page().editor().unwrap().stored_colors(),
        (Some(0xffff_ffff), Some(0x3b82_f609))
    );
    // The timer of the committed change writes nothing more.
    fx.advance(COLOR_WRITE_DELAY);
    assert!(fx.take_calls().is_empty());
}

#[test]
fn a_refused_colour_write_drops_the_draft_and_shows_the_error() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend
        .on_update_tag_style(|_, _, _| Err(BackendError::rejected(tag_errors::TAG_NOT_FOUND)));
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Text,
        value: Some(0x1122_33ff),
    });
    fx.send(TagsCommand::CloseEditor);
    // Closing commits the waiting colour; the answer finds no modal.
    fx.settle();
    assert_eq!(fx.take_calls().len(), 1);
    assert!(fx.asked().is_empty(), "a refusal publishes nothing");

    fx.open_dana();
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Text,
        value: Some(0x1122_33ff),
    });
    fx.send(TagsCommand::CommitTagColors);
    fx.settle();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.colors(), (None, None));
    assert_eq!(
        editor.notice().unwrap().error_key(),
        Some(EDITOR_SAVE_ERROR)
    );
}

#[test]
fn writes_run_one_at_a_time_in_the_order_asked() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend
        .on_set_tag_category(|id, category_id| {
            Ok(TagInfo {
                category_id,
                ..tag(id, "dana")
            })
        })
        .on_update_tag_style(|id, text, bg| {
            Ok(TagInfo {
                text_color: text,
                bg_color: bg,
                // The style write reads the category the first write stored.
                category_id: Some(1),
                ..tag(id, "dana")
            })
        });
    fx.send(TagsCommand::SetTagCategory(Some(1)));
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Text,
        value: Some(0x0000_00ff),
    });
    fx.send(TagsCommand::CommitTagColors);
    assert_eq!(fx.executor.pending(), 1, "the second write waits");
    assert!(fx.page().writing());
    assert_eq!(fx.page().editor().unwrap().tag().unwrap().category_id, None);
    fx.settle();
    let methods = fx.backend.called_methods();
    assert_eq!(methods, ["set_tag_category", "update_tag_style"]);
    let tag = fx.page().editor().unwrap().tag().unwrap().clone();
    assert_eq!(
        (tag.category_id, tag.text_color),
        (Some(1), Some(0x0000_00ff))
    );
    assert!(!fx.page().writing());
}

#[test]
fn meta_tags_publish_the_canonical_list_and_ask_for_the_gallery_refresh() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend.on_set_tag_meta_tags(|id, names| {
        Ok(SetTagMetaTagsSummary {
            tag: TagInfo {
                has_links: true,
                ..tag(id, "dana")
            },
            meta_tags: names
                .iter()
                .enumerate()
                .map(|(index, name)| tag(100 + index as i64, name))
                .collect(),
            vocabulary_changed: true,
            revision: 3,
        })
    });
    fx.send(TagsCommand::AddMetaTag(" Blond ".into()));
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.meta_tags(), ["blond"]);
    assert!(editor.meta_tags_pending());
    assert!(editor.stored_meta_tags().is_empty());
    fx.settle();
    assert!(fx.take_calls().contains(&Call::SetTagMetaTags {
        tag_id: 7,
        meta_tags: vec!["blond".into()]
    }));
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.stored_meta_tags(), ["blond"]);
    assert!(!editor.meta_tags_pending());
    assert_eq!(editor.row().unwrap().meta_tag_count, 1);
    let asked = fx.asked();
    assert!(asked.contains(&TagsEffect::DefinitionsChanged));
    assert!(asked.contains(&TagsEffect::RefreshTagQuery));

    fx.send(TagsCommand::RemoveMetaTag("BLOND".into()));
    fx.settle();
    assert!(fx.page().editor().unwrap().meta_tags().is_empty());
}

#[test]
fn a_meta_tag_draft_is_settled_by_an_answer_in_name_order() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend.on_set_tag_meta_tags(|id, names| {
        // The core answers sorted by name, whatever order the chips were typed in.
        let mut sorted = names.to_vec();
        sorted.sort();
        Ok(SetTagMetaTagsSummary {
            tag: TagInfo {
                has_links: true,
                ..tag(id, "dana")
            },
            meta_tags: sorted
                .iter()
                .enumerate()
                .map(|(index, name)| tag(100 + index as i64, name))
                .collect(),
            vocabulary_changed: false,
            revision: 3,
        })
    });
    fx.send(TagsCommand::AddMetaTag("zeta".into()));
    fx.settle();
    fx.send(TagsCommand::AddMetaTag("Alpha".into()));
    fx.settle();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.stored_meta_tags(), ["alpha", "zeta"]);
    assert!(!editor.meta_tags_pending(), "the draft is the stored set");
    assert_eq!(editor.meta_tags(), ["alpha", "zeta"]);
}

#[test]
fn a_meta_tag_refusal_is_shown_translated_and_the_chips_go_back() {
    let mut fx = Fixture::new();
    fx.open_dana();
    let en = crate::i18n::I18n::new(crate::i18n::Language::En);

    // Its own name is refused without a call.
    fx.send(TagsCommand::AddMetaTag("Dana".into()));
    fx.settle();
    assert!(fx.take_calls().is_empty());
    let notice = fx.page().editor().unwrap().notice().unwrap().clone();
    assert_eq!(
        notice.resolve(&en),
        "The change could not be saved: A tag cannot be its own meta-tag."
    );
    fx.send(TagsCommand::AddMetaTag("a,b".into()));
    assert_eq!(
        fx.page().editor().unwrap().notice().unwrap().resolve(&en),
        "The change could not be saved: A tag cannot contain spaces, commas, semicolons or control characters."
    );

    fx.backend
        .on_set_tag_meta_tags(|_, _| Err(BackendError::rejected(tag_errors::LINK_CYCLE)));
    fx.send(TagsCommand::AddMetaTag("kit".into()));
    assert_eq!(fx.page().editor().unwrap().meta_tags(), ["kit"]);
    fx.settle();
    let editor = fx.page().editor().unwrap();
    assert!(editor.meta_tags().is_empty());
    assert_eq!(
        editor.notice().unwrap().resolve(&en),
        "The change could not be saved: This meta-tag would make a cycle of meta-tags."
    );
    assert!(fx.asked().is_empty());
}

#[test]
fn the_icon_dialog_cancelled_writes_nothing_and_answered_sets_the_icon() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend.on_set_tag_icon(|id, _| {
        Ok(TagInfo {
            icon_version: Some(1),
            ..tag(id, "dana")
        })
    });
    fx.backend.on_clear_tag_icon(|id| Ok(tag(id, "dana")));

    fx.send(TagsCommand::ChooseIcon);
    assert!(fx.page().dialog_pending());
    let request = fx.driver.model_mut().take_dialog_request().unwrap();
    assert!(TagsPage::owns_dialog(request.op));
    assert!(matches!(request.kind, PathDialogKind::OpenFile { .. }));
    assert!(
        fx.driver.model_mut().take_dialog_request().is_none(),
        "once"
    );
    // A second press while the dialog is open asks for nothing.
    fx.send(TagsCommand::ChooseIcon);
    assert!(fx.page().dialog_request().is_none());

    fx.driver.handle(TagsInput::IconPicked {
        op: request.op,
        result: Ok(None),
    });
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert!(!fx.page().dialog_pending());

    fx.send(TagsCommand::ChooseIcon);
    let request = fx.driver.model_mut().take_dialog_request().unwrap();
    fx.driver.handle(TagsInput::IconPicked {
        op: request.op,
        result: Ok(Some("/tmp/synthetic/cat.png".into())),
    });
    fx.settle();
    assert_eq!(
        fx.take_calls(),
        [Call::SetTagIcon {
            tag_id: 7,
            path: "/tmp/synthetic/cat.png".into()
        }]
    );
    assert_eq!(
        fx.page().editor().unwrap().tag().unwrap().icon_version,
        Some(1)
    );

    fx.send(TagsCommand::ClearIcon);
    fx.settle();
    assert_eq!(
        fx.page().editor().unwrap().tag().unwrap().icon_version,
        None
    );

    // A dialog that could not open is the modal's error.
    fx.send(TagsCommand::ChooseIcon);
    let request = fx.driver.model_mut().take_dialog_request().unwrap();
    fx.driver.handle(TagsInput::IconPicked {
        op: request.op,
        result: Err("no portal".into()),
    });
    assert_eq!(
        fx.page().editor().unwrap().notice().unwrap().error_key(),
        Some(EDITOR_SAVE_ERROR)
    );
}

#[test]
fn show_in_gallery_closes_the_modal_and_names_the_tag() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.send(TagsCommand::ShowInGallery);
    assert!(fx.page().editor().is_none());
    assert_eq!(fx.asked(), [TagsEffect::ShowInGallery("dana".into())]);
}

#[test]
fn show_tag_in_gallery_of_a_row_names_the_tag_without_an_open_editor() {
    let mut fx = Fixture::new();
    assert!(fx.page().editor().is_none());
    fx.send(TagsCommand::ShowTagInGallery("  dana ".into()));
    assert_eq!(fx.asked(), [TagsEffect::ShowInGallery("dana".into())]);
    assert!(fx.page().editor().is_none());

    // A blank name asks for nothing; an open editor closes with the page.
    fx.send(TagsCommand::ShowTagInGallery("   ".into()));
    assert_eq!(fx.asked(), []);
    fx.open_dana();
    fx.send(TagsCommand::ShowTagInGallery("dana".into()));
    assert!(fx.page().editor().is_none());
    assert_eq!(fx.asked(), [TagsEffect::ShowInGallery("dana".into())]);
}

#[test]
fn categories_are_created_renamed_moved_and_deleted_after_a_confirmation() {
    let mut fx = Fixture::library(5);
    fx.backend
        .on_create_tag_category(|name, _, _| {
            Ok(TagCategory {
                id: 3,
                ..category(3, &name, 2)
            })
        })
        .on_update_tag_category(|id, name, text, bg| {
            Ok(TagCategory {
                text_color: text,
                bg_color: bg,
                ..category(id, &name, 0)
            })
        })
        .on_move_tag_category(|id, direction| {
            assert_eq!((id, direction), (2, TagCategoryMove::Up));
            Ok(vec![category(2, "places", 0), category(1, "people", 1)])
        })
        .on_delete_tag_category(|_| Ok(4));
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();

    fx.send(TagsCommand::CreateCategory { name: "  ".into() });
    assert_eq!(
        fx.page().categories_notice().unwrap().error_key(),
        Some("tags.errors.categoryName")
    );
    fx.send(TagsCommand::CreateCategory {
        name: " Pets ".into(),
    });
    fx.settle();
    assert_eq!(fx.page().category_creations(), 1);
    assert_eq!(fx.page().category(3).unwrap().name, "Pets");

    fx.send(TagsCommand::RenameCategory {
        id: 1,
        name: "folks".into(),
    });
    fx.settle();
    assert_eq!(fx.page().category(1).unwrap().name, "folks");

    fx.send(TagsCommand::MoveCategory {
        id: 2,
        direction: TagCategoryMove::Up,
    });
    fx.settle();
    let order: Vec<i64> = fx.page().categories().iter().map(|c| c.id).collect();
    assert_eq!(order, [2, 1]);
    assert!(fx
        .asked()
        .iter()
        .all(|effect| *effect == TagsEffect::DefinitionsChanged));

    fx.send(TagsCommand::SetCategoryFilter(TagCategoryFilter::Category(
        2,
    )));
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::RequestDeleteCategory(2));
    assert_eq!(fx.page().delete_confirm().map(|c| c.id), Some(2));
    fx.send(TagsCommand::CancelDeleteCategory);
    assert!(fx.page().delete_confirm().is_none());
    fx.settle();
    assert!(fx.take_calls().is_empty(), "cancel deletes nothing");

    fx.backend
        .on_list_tag_categories(|| Ok(vec![category(1, "folks", 0)]));
    fx.send(TagsCommand::RequestDeleteCategory(2));
    fx.send(TagsCommand::ConfirmDeleteCategory);
    fx.settle();
    let calls = fx.take_calls();
    assert!(calls.contains(&Call::DeleteTagCategory { category_id: 2 }));
    assert!(calls.contains(&Call::ListTagCategories {}));
    assert_eq!(fx.page().categories().len(), 1);
    assert_eq!(fx.page().category_filter(), TagCategoryFilter::All);
    assert_eq!(
        fx.page().categories_notice().unwrap().summary_key(),
        Some("settings.tags.categories.deleted")
    );
}

#[test]
fn a_category_colour_is_written_after_the_delay_with_its_stored_name() {
    let mut fx = Fixture::library(1);
    fx.backend.on_update_tag_category(|id, name, text, bg| {
        Ok(TagCategory {
            text_color: text,
            bg_color: bg,
            ..category(id, &name, 0)
        })
    });
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: Some(0xef44_44ff),
    });
    assert_eq!(fx.page().category_colors(1), (None, Some(0xef44_44ff)));
    assert_eq!(fx.page().category(1).unwrap().bg_color, None);
    fx.advance(COLOR_WRITE_DELAY);
    assert_eq!(
        fx.take_calls(),
        [Call::UpdateTagCategory {
            category_id: 1,
            name: "people".into(),
            text_color: None,
            bg_color: Some(0xef44_44ff)
        }]
    );
    assert_eq!(fx.page().category(1).unwrap().bg_color, Some(0xef44_44ff));
}

#[test]
fn a_commit_names_its_category_and_leaves_another_draft_to_its_timer() {
    let mut fx = Fixture::library(1);
    fx.backend.on_update_tag_category(|id, name, text, bg| {
        Ok(TagCategory {
            text_color: text,
            bg_color: bg,
            ..category(id, &name, 0)
        })
    });
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Text,
        value: Some(0x1122_33ff),
    });
    // The picker of category 2 commits: the draft of category 1 is not written.
    fx.send(TagsCommand::CommitCategoryColors { id: 2 });
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert_eq!(fx.page().category_colors(1), (Some(0x1122_33ff), None));
    fx.send(TagsCommand::CommitCategoryColors { id: 1 });
    fx.settle();
    assert_eq!(
        fx.take_calls(),
        [Call::UpdateTagCategory {
            category_id: 1,
            name: "people".into(),
            text_color: Some(0x1122_33ff),
            bg_color: None
        }]
    );
    assert_eq!(fx.page().category(2).unwrap().text_color, None);
}

#[test]
fn a_library_reset_forgets_everything_and_a_shown_page_reads_again() {
    let mut fx = Fixture::library(3);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.open_dana();
    fx.driver.handle(TagsInput::LibraryReset);
    assert!(fx.page().editor().is_none());
    assert_eq!(fx.page().rows().state(), ListState::Loading);
    fx.settle();
    let calls = fx.take_calls();
    assert!(calls.contains(&Call::ListTagCategories {}));
    assert_eq!(list_calls(&calls).len(), 1);
    assert_eq!(fx.page().rows().state(), ListState::Rows(3));
}

#[test]
fn hiding_the_page_closes_the_modal_and_commits_a_waiting_colour() {
    let mut fx = Fixture::library(1);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.open_dana();
    fx.backend.on_update_tag_style(|id, text, bg| {
        Ok(TagInfo {
            text_color: text,
            bg_color: bg,
            ..tag(id, "dana")
        })
    });
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Text,
        value: Some(0xffff_ffff),
    });
    fx.send(TagsCommand::Hide);
    assert!(fx.page().editor().is_none());
    fx.settle();
    assert_eq!(fx.backend.called_methods(), ["update_tag_style"]);
}

#[test]
fn a_new_tag_that_answers_after_the_page_was_left_opens_no_modal() {
    let mut fx = Fixture::library(1);
    fx.backend
        .on_create_tag(|name, _| Ok(tag(42, &name)))
        .on_get_tag_definition(|id| Ok(Some(row(id, "cat"))))
        .on_get_tag_links(|_| {
            Ok(TagLinks {
                meta_tags: Vec::new(),
                members: Vec::new(),
            })
        });
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();

    fx.send(TagsCommand::CreateTag {
        name: "cat".into(),
        category_id: None,
    });
    fx.send(TagsCommand::Hide);
    fx.settle();
    assert_eq!(fx.page().tag_creations(), 1, "the tag was created");
    assert!(fx.page().editor().is_none());
    assert!(!fx.backend.called_methods().contains(&"get_tag_definition"));
}

#[test]
fn a_tag_with_many_members_shows_the_first_of_them_and_counts_the_rest() {
    use crate::settings::tags::MEMBERS_SHOWN;
    let mut fx = Fixture::library(1);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.backend
        .on_get_tag_definition(|id| Ok(Some(row(id, "dana"))))
        .on_get_tag_links(|_| {
            Ok(TagLinks {
                meta_tags: Vec::new(),
                members: (0..MEMBERS_SHOWN as i64 + 7)
                    .map(|index| tag(100 + index, &format!("member-{index:03}")))
                    .collect(),
            })
        });
    fx.send(TagsCommand::OpenEditor(7));
    fx.settle();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.members_shown().len(), MEMBERS_SHOWN);
    assert_eq!(editor.members_hidden(), 7);
    assert_eq!(editor.members_shown()[0].name, "member-000");
}

#[test]
fn the_rows_in_view_count_a_row_cut_at_either_edge() {
    let row = TAG_ROW_HEIGHT;
    assert_eq!(rows_in_view(0.0, 10.0 * row), (0, 10));
    assert_eq!(rows_in_view(row / 2.0, 10.0 * row), (0, 11));
    assert_eq!(rows_in_view(row * 1_000.0, 2.0 * row), (1_000, 2));
    assert_eq!(rows_in_view(-5.0, 0.0), (0, 1));
    assert_eq!(rows_in_view(f32::NAN, f32::INFINITY), (0, 1));
}

fn set_category_backend(fx: &Fixture) {
    fx.backend.on_set_tag_category(|id, category_id| {
        Ok(TagInfo {
            category_id,
            ..tag(id, "dana")
        })
    });
}

#[test]
fn a_write_asked_under_maintenance_waits_and_goes_out_when_it_ends() {
    let mut fx = Fixture::new();
    fx.open_dana();
    set_category_backend(&fx);
    fx.driver.handle(TagsInput::Maintenance(true));
    assert!(fx.page().maintenance());
    fx.send(TagsCommand::SetTagCategory(Some(1)));
    fx.settle();
    assert!(
        fx.take_calls().is_empty(),
        "nothing is sent behind the barrier"
    );
    assert!(fx.page().writing());

    fx.driver.handle(TagsInput::Maintenance(false));
    fx.settle();
    assert_eq!(fx.backend.called_methods(), ["set_tag_category"]);
    assert!(!fx.page().writing());
}

#[test]
fn a_write_queued_under_maintenance_is_dropped_by_the_reset_that_ends_it() {
    let mut fx = Fixture::new();
    fx.open_dana();
    set_category_backend(&fx);
    fx.driver.handle(TagsInput::Maintenance(true));
    fx.send(TagsCommand::SetTagCategory(Some(1)));
    // The restore ends: the reset comes first, then the barrier comes down.
    fx.driver.handle(TagsInput::LibraryReset);
    fx.driver.handle(TagsInput::Maintenance(false));
    fx.settle();
    assert!(
        fx.take_calls().is_empty(),
        "nothing reaches the restored library"
    );
    assert!(!fx.page().writing());
}

#[test]
fn a_category_changed_back_while_the_first_write_runs_is_written_too() {
    let mut fx = Fixture::new();
    fx.open_dana();
    set_category_backend(&fx);
    fx.send(TagsCommand::SetTagCategory(Some(1)));
    // The first write runs; the tag still has no category.
    fx.send(TagsCommand::SetTagCategory(None));
    fx.send(TagsCommand::SetTagCategory(None));
    fx.settle();
    assert_eq!(
        fx.backend.called_methods(),
        ["set_tag_category", "set_tag_category"]
    );
    assert_eq!(fx.page().editor().unwrap().tag().unwrap().category_id, None);
}

#[test]
fn category_writes_of_one_tag_coalesce_while_one_waits() {
    let mut fx = Fixture::new();
    fx.open_dana();
    set_category_backend(&fx);
    fx.send(TagsCommand::SetTagCategory(Some(1)));
    fx.send(TagsCommand::SetTagCategory(Some(2)));
    fx.send(TagsCommand::SetTagCategory(None));
    fx.settle();
    // One in flight, and the later two merged into the newest.
    assert_eq!(
        fx.backend.called_methods(),
        ["set_tag_category", "set_tag_category"]
    );
    assert_eq!(fx.page().editor().unwrap().tag().unwrap().category_id, None);
}

#[test]
fn a_category_renamed_back_while_the_first_write_runs_is_written_too() {
    let mut fx = Fixture::library(1);
    fx.backend.on_update_tag_category(|id, name, text, bg| {
        Ok(TagCategory {
            text_color: text,
            bg_color: bg,
            ..category(id, &name, 0)
        })
    });
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::RenameCategory {
        id: 1,
        name: "folks".into(),
    });
    fx.send(TagsCommand::RenameCategory {
        id: 1,
        name: "people".into(),
    });
    // The newest name is the one asked for last: asking for it again writes nothing.
    fx.send(TagsCommand::RenameCategory {
        id: 1,
        name: "people".into(),
    });
    fx.settle();
    let names: Vec<String> = fx
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::UpdateTagCategory { name, .. } => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["folks", "people"]);
    assert_eq!(fx.page().category(1).unwrap().name, "people");
}

// Rename, merge and delete (stage 8).

impl Fixture {
    /// The modal of "dana" (7, 14 media) on a shown page; `target` is the tag that has
    /// the name a rename asks about.
    fn renaming(target: Option<TagDefinitionRow>) -> Self {
        let mut fx = Self::library(3);
        fx.send(TagsCommand::Show);
        fx.settle();
        fx.open_dana();
        fx.backend
            .on_find_tag_definition(move |_| Ok(target.clone()));
        fx
    }

    fn input(&mut self, input: TagsInput) {
        self.driver.handle(input);
        self.settle();
    }

    /// Runs everything but the oldest waiting task, so its reply is held back.
    fn settle_but_the_oldest(&mut self) {
        loop {
            let mut moved = false;
            while self.executor.pending() > 1 {
                self.executor.run_nth(1);
                moved = true;
            }
            if self.driver.pump() > 0 {
                moved = true;
            }
            if !moved {
                break;
            }
        }
    }

    /// Asks for a rename to "x", closes the modal and opens it again with the first
    /// answer still on its way; the second operation renames to "y". The tag "x"
    /// exists (a merge), "y" does not.
    fn rename_twice() -> Self {
        let mut fx = Self::renaming(None);
        fx.backend
            .on_find_tag_definition(|name| Ok((name == "x").then(|| row(9, "x"))));
        fx.send(TagsCommand::RenameTag("x".into()));
        fx.send(TagsCommand::CloseEditor);
        fx.send(TagsCommand::OpenEditor(7));
        fx.settle_but_the_oldest();
        assert!(!fx.page().editor().unwrap().is_loading());
        fx.send(TagsCommand::RenameTag("y".into()));
        fx
    }
}

fn renamed(merged: bool, tag: TagInfo) -> TagOperationOutcome {
    TagOperationOutcome::Renamed {
        tag_id: 7,
        from: "dana".into(),
        summary: RenameTagSummary {
            tag,
            merged,
            assets_updated: 14,
            revision: 2,
        },
    }
}

#[test]
fn a_rename_to_a_free_name_is_asked_of_the_runner_and_the_modal_opens_again_after_the_reset() {
    let mut fx = Fixture::renaming(None);
    fx.send(TagsCommand::RenameTag(" Blond ".into()));
    fx.settle();
    let calls = fx.take_calls();
    assert!(calls.contains(&Call::FindTagDefinition {
        name: "blond".into()
    }));
    assert!(
        calls.contains(&Call::GetTagDefinition { tag_id: 7 }),
        "the count is read again"
    );
    assert!(calls
        .iter()
        .all(|call| !matches!(call.method(), "rename_tag" | "delete_tag")));
    assert_eq!(
        fx.asked(),
        [TagsEffect::RenameTag {
            tag_id: 7,
            from: "dana".into(),
            to: "blond".into()
        }]
    );
    assert!(fx.page().tag_operation_running() && fx.page().tag_operation_busy());
    // A second rename is not offered meanwhile.
    fx.send(TagsCommand::RenameTag("other".into()));
    fx.settle();
    assert!(fx.take_calls().is_empty());

    // The operation's identity reset, then its end.
    fx.input(TagsInput::LibraryReset);
    assert!(fx.page().editor().is_none());
    fx.backend
        .on_get_tag_definition(|id| Ok(Some(row(id, "blond"))));
    fx.input(TagsInput::TagOperationEnded(renamed(
        false,
        tag(7, "blond"),
    )));
    let editor = fx.page().editor().expect("the modal is open again");
    assert_eq!(editor.tag_id(), 7);
    assert_eq!(editor.name(), Some("blond"));
    assert_eq!(
        editor.notice().and_then(StatusMessage::summary_key),
        Some("settings.tags.operations.renamedShort")
    );
    assert!(!fx.page().tag_operation_busy());
}

#[test]
fn a_rename_to_another_tags_name_waits_for_the_merge_confirmation_and_shows_the_target() {
    let mut fx = Fixture::renaming(Some(row(9, "cat")));
    fx.send(TagsCommand::RenameTag("CAT".into()));
    fx.settle();
    assert_eq!(
        fx.page().merge_confirm(),
        Some(MergeConfirm {
            from: "dana".into(),
            from_count: 14,
            to: "cat".into(),
            to_count: 18,
        })
    );
    assert!(fx.asked().is_empty(), "nothing before the confirmation");
    assert!(!fx.page().tag_operation_running());

    // Cancel gives it up; asking again shows the confirmation again.
    fx.send(TagsCommand::CancelTagMerge);
    assert!(fx.page().merge_confirm().is_none() && !fx.page().tag_operation_busy());
    fx.send(TagsCommand::RenameTag("cat".into()));
    fx.settle();
    fx.send(TagsCommand::ConfirmTagMerge);
    fx.settle();
    assert!(fx.page().merge_confirm().is_none());
    assert_eq!(
        fx.asked(),
        [TagsEffect::RenameTag {
            tag_id: 7,
            from: "dana".into(),
            to: "cat".into()
        }]
    );

    fx.input(TagsInput::LibraryReset);
    fx.backend
        .on_get_tag_definition(|id| Ok(Some(row(id, "cat"))));
    fx.input(TagsInput::TagOperationEnded(renamed(true, tag(9, "cat"))));
    let editor = fx.page().editor().expect("the modal shows the target");
    assert_eq!((editor.tag_id(), editor.name()), (9, Some("cat")));
    assert_eq!(
        editor.notice().and_then(StatusMessage::summary_key),
        Some("settings.tags.operations.mergedShort")
    );
}

#[test]
fn a_blank_or_forbidden_name_is_refused_without_a_call_and_the_same_name_does_nothing() {
    let mut fx = Fixture::renaming(None);
    for (raw, key) in [("  ", EMPTY_NAME), ("two words", INVALID_NAME)] {
        fx.send(TagsCommand::RenameTag(raw.into()));
        fx.settle();
        assert_eq!(
            fx.page().editor().unwrap().notice(),
            Some(&StatusMessage::FailedKey {
                prefix: RENAME_TAG_ERROR,
                key,
                params: crate::i18n::Params::new(),
            })
        );
    }
    fx.send(TagsCommand::RenameTag(" DANA ".into()));
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert!(fx.asked().is_empty());
    assert!(fx.page().editor().unwrap().notice().is_none());
    assert!(!fx.page().tag_operation_busy());
}

#[test]
fn a_delete_shows_the_media_count_read_again_and_the_modal_stays_closed_after_it() {
    let mut fx = Fixture::renaming(None);
    fx.backend.on_get_tag_definition(|id| {
        Ok(Some(TagDefinitionRow {
            media_count: 40,
            ..row(id, "dana")
        }))
    });
    fx.send(TagsCommand::RequestDeleteTag);
    fx.settle();
    assert_eq!(fx.take_calls(), [Call::GetTagDefinition { tag_id: 7 }]);
    assert_eq!(
        fx.page().tag_delete_confirm(),
        Some(TagDeleteConfirm {
            name: "dana".into(),
            media_count: 40
        })
    );
    assert_eq!(fx.page().editor().unwrap().media_count(), Some(40));
    fx.send(TagsCommand::CancelDeleteTag);
    assert!(fx.page().tag_delete_confirm().is_none());

    fx.send(TagsCommand::RequestDeleteTag);
    fx.settle();
    fx.send(TagsCommand::ConfirmDeleteTag);
    fx.settle();
    assert_eq!(
        fx.asked(),
        [TagsEffect::DeleteTag {
            tag_id: 7,
            name: "dana".into()
        }]
    );
    fx.input(TagsInput::LibraryReset);
    fx.input(TagsInput::TagOperationEnded(TagOperationOutcome::Deleted {
        tag_id: 7,
        name: "dana".into(),
        summary: DeleteTagSummary {
            assets_updated: 40,
            revision: 3,
        },
    }));
    assert!(fx.page().editor().is_none());
    assert!(!fx.page().tag_operation_busy());
}

#[test]
fn a_delete_of_a_tag_that_is_gone_is_refused_in_the_modal() {
    let mut fx = Fixture::renaming(None);
    fx.backend.on_get_tag_definition(|_| Ok(None));
    fx.send(TagsCommand::RequestDeleteTag);
    fx.settle();
    assert!(fx.page().tag_delete_confirm().is_none());
    assert_eq!(
        fx.page().editor().unwrap().notice(),
        Some(&StatusMessage::failed(
            DELETE_TAG_ERROR,
            tag_errors::TAG_NOT_FOUND
        ))
    );
}

#[test]
fn the_pages_own_writes_go_out_before_the_operation_is_asked_for() {
    let mut fx = Fixture::renaming(None);
    fx.backend.on_update_tag_style(|id, text_color, bg_color| {
        Ok(TagInfo {
            text_color,
            bg_color,
            ..tag(id, "dana")
        })
    });
    // A colour waits for its timer when the rename is asked for.
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: Some(0x1122_33ff),
    });
    fx.send(TagsCommand::RenameTag("blond".into()));
    // The lookup answers; the colour is committed and sent, the rename waits for it.
    fx.executor.run_all();
    fx.driver.pump();
    assert!(fx.asked().is_empty());
    assert!(fx.page().writing());
    fx.settle();
    let calls = fx.take_calls();
    assert!(calls
        .iter()
        .any(|call| matches!(call, Call::UpdateTagStyle { tag_id: 7, .. })));
    // The colour's answer (which reads the known tags again) comes first.
    assert_eq!(
        fx.asked(),
        [
            TagsEffect::DefinitionsChanged,
            TagsEffect::RenameTag {
                tag_id: 7,
                from: "dana".into(),
                to: "blond".into()
            }
        ]
    );
}

#[test]
fn a_failed_operation_opens_the_modal_again_with_its_error_and_a_refused_one_says_why() {
    let mut fx = Fixture::renaming(None);
    fx.send(TagsCommand::RenameTag("blond".into()));
    fx.settle();
    fx.asked();
    fx.input(TagsInput::LibraryReset);
    let message = StatusMessage::failed(RENAME_TAG_ERROR, "i18n:tags.errors.notFound");
    fx.input(TagsInput::TagOperationEnded(TagOperationOutcome::Failed {
        tag_id: 7,
        message: message.clone(),
    }));
    let editor = fx.page().editor().expect("open again");
    assert_eq!((editor.tag_id(), editor.notice()), (7, Some(&message)));

    // The runner refused it: no reset came, the modal stayed and says so.
    fx.settle();
    fx.send(TagsCommand::RenameTag("blond".into()));
    fx.settle();
    assert_eq!(fx.asked().len(), 1);
    fx.input(TagsInput::TagOperationEnded(TagOperationOutcome::Refused {
        tag_id: 7,
    }));
    assert_eq!(
        fx.page().editor().unwrap().notice(),
        Some(&StatusMessage::FailedKey {
            prefix: RENAME_TAG_ERROR,
            key: OPERATION_BUSY,
            params: crate::i18n::Params::new(),
        })
    );
    assert!(!fx.page().tag_operation_busy());
}

#[test]
fn a_closed_modal_is_not_opened_again_and_another_reset_drops_a_waiting_confirmation() {
    let mut fx = Fixture::renaming(Some(row(9, "cat")));
    fx.send(TagsCommand::RenameTag("cat".into()));
    fx.settle();
    assert!(fx.page().merge_confirm().is_some());
    // A reset of another operation (a restore) forgets the confirmation.
    fx.input(TagsInput::LibraryReset);
    assert!(fx.page().merge_confirm().is_none() && !fx.page().tag_operation_busy());

    let mut fx = Fixture::renaming(None);
    fx.send(TagsCommand::RenameTag("blond".into()));
    fx.settle();
    fx.asked();
    fx.send(TagsCommand::CloseEditor);
    assert!(
        fx.page().tag_operation_running(),
        "a confirmed operation runs on"
    );
    fx.input(TagsInput::LibraryReset);
    fx.input(TagsInput::TagOperationEnded(renamed(
        false,
        tag(7, "blond"),
    )));
    assert!(fx.page().editor().is_none());
    assert!(!fx.page().tag_operation_busy());
}

#[test]
fn a_stale_answer_to_an_earlier_rename_check_is_dropped_before_the_new_one_answers() {
    let mut fx = Fixture::rename_twice();
    // The first check ("x" is a tag) answers first: it must not open a merge
    // confirmation nor decide the second operation.
    fx.executor.run_next();
    fx.driver.pump();
    assert!(fx.page().merge_confirm().is_none());
    assert!(fx.asked().is_empty());
    fx.settle();
    assert!(fx.page().merge_confirm().is_none());
    assert_eq!(
        fx.asked(),
        [TagsEffect::RenameTag {
            tag_id: 7,
            from: "dana".into(),
            to: "y".into()
        }]
    );
}

#[test]
fn a_stale_answer_to_an_earlier_rename_check_after_the_new_one_changes_nothing() {
    let mut fx = Fixture::rename_twice();
    fx.executor.run_nth(1);
    fx.driver.pump();
    fx.settle_but_the_oldest();
    assert_eq!(
        fx.asked(),
        [TagsEffect::RenameTag {
            tag_id: 7,
            from: "dana".into(),
            to: "y".into()
        }]
    );
    fx.settle();
    assert!(fx.page().merge_confirm().is_none());
    assert!(fx.asked().is_empty());
}

#[test]
fn a_stale_media_count_of_an_earlier_delete_is_dropped() {
    let mut fx = Fixture::renaming(None);
    let count = Arc::new(AtomicI64::new(40));
    let shared = count.clone();
    fx.backend.on_get_tag_definition(move |id| {
        Ok(Some(TagDefinitionRow {
            media_count: shared.load(Ordering::SeqCst),
            ..row(id, "dana")
        }))
    });
    fx.send(TagsCommand::RequestDeleteTag);
    fx.send(TagsCommand::CloseEditor);
    fx.send(TagsCommand::OpenEditor(7));
    fx.settle_but_the_oldest();
    assert!(!fx.page().editor().unwrap().is_loading());
    fx.send(TagsCommand::RequestDeleteTag);

    // The first count (40) answers first and is dropped.
    fx.executor.run_next();
    fx.driver.pump();
    assert!(fx.page().tag_delete_confirm().is_none());
    count.store(50, Ordering::SeqCst);
    fx.settle();
    assert_eq!(
        fx.page().tag_delete_confirm(),
        Some(TagDeleteConfirm {
            name: "dana".into(),
            media_count: 50
        })
    );
}
