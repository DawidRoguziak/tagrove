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
    rows_in_view, run_tags_call, same_names, ColorSlot, IconSource, ListKey, ListState,
    MergeConfirm, RowState, TagDeleteConfirm, TagEditor, TagOperationOutcome, TagRows, TagsCommand,
    TagsEffect, TagsInput, TagsPage, CATEGORIES_LOAD_ERROR, CLIPBOARD_NO_PICTURE,
    CLIPBOARD_UNSUPPORTED, COLOR_WRITE_DELAY, CREATE_TAG_ERROR, DELETE_TAG_ERROR,
    EDITOR_LOAD_ERROR, EDITOR_SAVE_ERROR, EMPTY_NAME, FILTER_DEBOUNCE, ICON_DIALOG_TITLE,
    INVALID_NAME, MAX_CACHED_PAGES, OPERATION_BUSY, RENAME_TAG_ERROR, TAGS_DIALOG_BASE,
    TAG_PAGE_SIZE, TAG_ROW_HEIGHT,
};
use crate::{
    backend::{fake::Call, Backend, BackendError, FakeBackend},
    exec::{Executor, ManualExecutor},
    library::TagStyle,
    model::{Dispatch, Driver, Runner, Tokens},
    settings::{
        model::OperationId, status::StatusMessage, DialogTitle, PathDialogKind, PathDialogRequest,
    },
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
fn a_pasted_picture_or_file_sets_the_icon_and_anything_else_says_why_not() {
    let mut fx = Fixture::new();
    fx.open_dana();
    let version = Arc::new(AtomicI64::new(0));
    let next = {
        let version = version.clone();
        move |id: i64| {
            Ok(TagInfo {
                icon_version: Some(version.fetch_add(1, Ordering::SeqCst) + 1),
                ..tag(id, "dana")
            })
        }
    };
    fx.backend
        .on_set_tag_icon_bytes({
            let next = next.clone();
            move |id, _| next(id)
        })
        .on_set_tag_icon(move |id, _| next(id));

    // Nothing to paste: a line in the modal, no call.
    fx.send(TagsCommand::PasteIcon(IconSource::Empty));
    fx.settle();
    assert!(fx.take_calls().is_empty());
    let notice = fx.page().editor().unwrap().notice().unwrap();
    assert_eq!(notice.summary_key(), Some(CLIPBOARD_NO_PICTURE));
    fx.send(TagsCommand::PasteIcon(IconSource::Unsupported));
    assert_eq!(
        fx.page().editor().unwrap().notice().unwrap().summary_key(),
        Some(CLIPBOARD_UNSUPPORTED)
    );
    fx.send(TagsCommand::PasteIcon(IconSource::TooLarge));
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert!(matches!(
        fx.page().editor().unwrap().notice(),
        Some(StatusMessage::Failed { prefix, detail, .. })
            if *prefix == EDITOR_SAVE_ERROR && detail == tag_errors::ICON_FILE_TOO_LARGE
    ));

    // A picture: its bytes go to the port, the line clears, the answer is published.
    fx.send(TagsCommand::PasteIcon(IconSource::Bytes(b"png".to_vec())));
    assert!(fx.page().editor().unwrap().notice().is_none());
    fx.settle();
    assert_eq!(
        fx.take_calls(),
        [Call::SetTagIconBytes {
            tag_id: 7,
            bytes: b"png".to_vec()
        }]
    );
    assert_eq!(
        fx.page().editor().unwrap().tag().unwrap().icon_version,
        Some(1)
    );
    assert!(fx.asked().contains(&TagsEffect::DefinitionsChanged));

    // A file copied in a file manager: its path, as the file dialog would give it.
    fx.send(TagsCommand::PasteIcon(IconSource::Path(
        "/tmp/synthetic/cat.png".into(),
    )));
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
        Some(2)
    );
}

#[test]
fn pastes_that_wait_behind_a_running_icon_write_send_only_the_last() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend.on_set_tag_icon_bytes(|id, _| {
        Ok(TagInfo {
            icon_version: Some(1),
            ..tag(id, "dana")
        })
    });
    for picture in [b"one", b"two", b"six"] {
        fx.send(TagsCommand::PasteIcon(IconSource::Bytes(picture.to_vec())));
    }
    fx.settle();
    let sent: Vec<Vec<u8>> = fx
        .take_calls()
        .into_iter()
        .map(|call| match call {
            Call::SetTagIconBytes { bytes, .. } => bytes,
            other => panic!("unexpected call {other:?}"),
        })
        .collect();
    assert_eq!(sent, [b"one".to_vec(), b"six".to_vec()]);
}

#[test]
fn a_refused_paste_is_the_modals_error_and_keeps_the_icon() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend
        .on_set_tag_icon_bytes(|_, _| Err(BackendError::rejected(tag_errors::ICON_UNREADABLE)));
    fx.send(TagsCommand::PasteIcon(IconSource::Bytes(b"junk".to_vec())));
    fx.settle();
    assert_eq!(fx.take_calls().len(), 1);
    let editor = fx.page().editor().unwrap();
    assert!(matches!(
        editor.notice(),
        Some(StatusMessage::Failed { prefix, detail, .. })
            if *prefix == EDITOR_SAVE_ERROR && detail == tag_errors::ICON_UNREADABLE
    ));
    assert_eq!(editor.tag().unwrap().icon_version, None);
    assert!(!fx.asked().contains(&TagsEffect::DefinitionsChanged));
}

#[test]
fn a_paste_is_ignored_while_the_icon_dialog_is_open_or_no_tag_is() {
    let mut fx = Fixture::new();
    // No modal: nothing to give an icon.
    fx.send(TagsCommand::PasteIcon(IconSource::Bytes(b"png".to_vec())));
    fx.settle();
    assert!(fx.take_calls().is_empty());

    fx.open_dana();
    fx.send(TagsCommand::ChooseIcon);
    let request = fx.driver.model_mut().take_dialog_request().unwrap();
    fx.send(TagsCommand::PasteIcon(IconSource::Bytes(b"png".to_vec())));
    fx.send(TagsCommand::PasteIcon(IconSource::Empty));
    fx.settle();
    assert!(
        fx.take_calls().is_empty(),
        "the dialog's answer is the icon"
    );
    assert!(fx.page().editor().unwrap().notice().is_none());
    assert!(fx.page().dialog_pending());

    fx.driver.handle(TagsInput::IconPicked {
        op: request.op,
        result: Ok(None),
    });
    fx.backend.on_set_tag_icon_bytes(|id, _| {
        Ok(TagInfo {
            icon_version: Some(1),
            ..tag(id, "dana")
        })
    });
    fx.send(TagsCommand::PasteIcon(IconSource::Bytes(b"png".to_vec())));
    fx.settle();
    assert_eq!(fx.take_calls().len(), 1, "after the dialog closed");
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

// Mutation coverage (K9): the page's accessors, drafts and answers.

fn coloured_categories() -> Vec<TagCategory> {
    vec![
        TagCategory {
            text_color: Some(0x1111_11ff),
            bg_color: Some(0x2222_22ff),
            ..category(1, "people", 0)
        },
        TagCategory {
            text_color: Some(0x3333_33ff),
            bg_color: Some(0x4444_44ff),
            ..category(2, "places", 1)
        },
    ]
}

/// A backend that stores the colours of a category and of a tag as asked.
fn echo_colours(fx: &Fixture) {
    fx.backend
        .on_update_tag_category(|id, name, text, bg| {
            Ok(TagCategory {
                text_color: text,
                bg_color: bg,
                ..category(id, &name, 0)
            })
        })
        .on_update_tag_style(|id, text, bg| {
            Ok(TagInfo {
                text_color: text,
                bg_color: bg,
                ..tag(id, "dana")
            })
        });
}

fn category_updates(calls: Vec<Call>) -> Vec<(i64, Option<u32>, Option<u32>)> {
    calls
        .into_iter()
        .filter_map(|call| match call {
            Call::UpdateTagCategory {
                category_id,
                text_color,
                bg_color,
                ..
            } => Some((category_id, text_color, bg_color)),
            _ => None,
        })
        .collect()
}

fn style_updates(calls: Vec<Call>) -> Vec<(Option<u32>, Option<u32>)> {
    calls
        .into_iter()
        .filter_map(|call| match call {
            Call::UpdateTagStyle {
                text_color,
                bg_color,
                ..
            } => Some((text_color, bg_color)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_renamed_tag_names_the_name_no_tag_has_any_more_unless_only_its_case_changed() {
    assert_eq!(renamed(false, tag(7, "blond")).removed_name(), Some("dana"));
    assert_eq!(renamed(true, tag(9, "cat")).removed_name(), Some("dana"));
    // The tag keeps its name in another case: no name is gone.
    assert_eq!(renamed(false, tag(7, "DANA")).removed_name(), None);

    let deleted = TagOperationOutcome::Deleted {
        tag_id: 7,
        name: "dana".into(),
        summary: DeleteTagSummary {
            assets_updated: 1,
            revision: 3,
        },
    };
    assert_eq!(deleted.removed_name(), Some("dana"));
    let failed = TagOperationOutcome::Failed {
        tag_id: 7,
        message: StatusMessage::failed(RENAME_TAG_ERROR, "synthetic"),
    };
    assert_eq!(failed.removed_name(), None);
    assert_eq!(
        TagOperationOutcome::Refused { tag_id: 7 }.removed_name(),
        None
    );
}

#[test]
fn meta_tag_names_are_the_same_whatever_their_order_and_case() {
    let names = |list: &[&str]| -> Vec<String> { list.iter().map(|name| (*name).into()).collect() };
    assert!(same_names(&names(&[]), &names(&[])));
    assert!(same_names(
        &names(&["Zeta", "alpha"]),
        &names(&["ALPHA", "zeta"])
    ));
    assert!(!same_names(&names(&["a"]), &names(&["b"])));
    assert!(!same_names(&names(&["a"]), &names(&["a", "b"])));
    assert!(!same_names(&names(&["a", "b"]), &names(&["a", "c"])));
    assert!(!same_names(&names(&[]), &names(&["a"])));
}

#[test]
fn a_new_page_has_read_and_created_nothing() {
    let page = TagsPage::new();
    assert!(!page.categories_loaded());
    assert!(page.categories_error().is_none());
    assert_eq!(page.category_creations(), 0);
    assert_eq!(page.tag_creations(), 0);
    assert!(page.dialog_request().is_none());
    assert_eq!(page.editor_preview_style(), TagStyle::default());
}

#[test]
fn a_failed_category_read_is_an_error_until_the_retry_answers() {
    let mut fx = Fixture::library(1);
    let failing = Arc::new(Mutex::new(true));
    let fail = failing.clone();
    fx.backend.on_list_tag_categories(move || {
        if *fail.lock().unwrap() {
            Err(BackendError::rejected("synthetic read failure"))
        } else {
            Ok(vec![category(1, "people", 0)])
        }
    });
    fx.send(TagsCommand::Show);
    fx.settle();
    assert!(!fx.page().categories_loaded());
    assert_eq!(
        fx.page()
            .categories_error()
            .and_then(StatusMessage::error_key),
        Some(CATEGORIES_LOAD_ERROR)
    );

    *failing.lock().unwrap() = false;
    fx.send(TagsCommand::RetryCategories);
    fx.settle();
    assert!(fx.page().categories_loaded());
    assert!(fx.page().categories_error().is_none());
    assert_eq!(fx.page().categories().len(), 1);
}

#[test]
fn asking_for_the_categories_again_leaves_the_other_reads_on_their_way() {
    let mut fx = Fixture::library(3);
    fx.send(TagsCommand::Show);
    // The first page of the list is on its way when the categories are asked again.
    fx.send(TagsCommand::RetryCategories);
    fx.settle();
    assert_eq!(fx.page().rows().state(), ListState::Rows(3));
    assert_eq!(fx.page().categories().len(), 2);
    assert_eq!(
        fx.take_calls()
            .iter()
            .filter(|call| matches!(call, Call::ListTagCategories {}))
            .count(),
        2
    );
}

#[test]
fn the_draft_colours_of_one_category_show_on_no_other() {
    let mut fx = Fixture::library(1);
    fx.backend
        .on_list_tag_categories(|| Ok(coloured_categories()));
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: Some(0x5555_55ff),
    });
    assert_eq!(
        fx.page().category_colors(1),
        (Some(0x1111_11ff), Some(0x5555_55ff))
    );
    assert_eq!(
        fx.page().category_colors(2),
        (Some(0x3333_33ff), Some(0x4444_44ff))
    );
    assert_eq!(fx.page().category_colors(99), (None, None));
}

#[test]
fn a_chip_resolves_its_colours_with_the_pages_categories() {
    let mut fx = Fixture::library(1);
    fx.backend
        .on_list_tag_categories(|| Ok(coloured_categories()));
    fx.send(TagsCommand::Show);
    fx.settle();
    let in_places = TagInfo {
        category_id: Some(2),
        ..tag(5, "cat")
    };
    assert_eq!(
        fx.page().style_of(&in_places),
        TagStyle {
            text_color: Some(0x3333_33ff),
            bg_color: Some(0x4444_44ff)
        }
    );
    assert_eq!(fx.page().style_of(&tag(6, "dog")), TagStyle::default());
}

#[test]
fn the_live_preview_shows_the_pickers_colours_over_the_tags_category() {
    let mut fx = Fixture::library(1);
    fx.backend
        .on_list_tag_categories(|| Ok(coloured_categories()))
        .on_get_tag_definition(|id| {
            Ok(Some(TagDefinitionRow {
                tag: TagInfo {
                    category_id: Some(1),
                    ..tag(id, "dana")
                },
                ..row(id, "dana")
            }))
        })
        .on_get_tag_links(|_| {
            Ok(TagLinks {
                meta_tags: Vec::new(),
                members: Vec::new(),
            })
        });
    fx.send(TagsCommand::Show);
    fx.settle();
    assert_eq!(fx.page().editor_preview_style(), TagStyle::default());

    fx.send(TagsCommand::OpenEditor(7));
    fx.settle();
    let category_style = TagStyle {
        text_color: Some(0x1111_11ff),
        bg_color: Some(0x2222_22ff),
    };
    assert_eq!(fx.page().editor_preview_style(), category_style);
    assert_eq!(
        fx.page()
            .editor()
            .unwrap()
            .preview_style(fx.page().categories()),
        category_style
    );

    // A background of the picker is the tag's own: the category's text colour is not
    // inherited.
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: Some(0x9999_99ff),
    });
    assert_eq!(
        fx.page().editor_preview_style(),
        TagStyle {
            text_color: None,
            bg_color: Some(0x9999_99ff)
        }
    );
}

#[test]
fn the_icon_dialog_waits_to_be_opened_and_each_asks_with_an_id_of_its_own() {
    let mut fx = Fixture::new();
    fx.open_dana();
    assert!(fx.page().dialog_request().is_none());

    for number in 1..=2 {
        fx.send(TagsCommand::ChooseIcon);
        let expected = PathDialogRequest {
            op: OperationId::from_value(TAGS_DIALOG_BASE + number),
            kind: PathDialogKind::OpenFile {
                extensions: &["png"],
            },
            title: DialogTitle::Key(ICON_DIALOG_TITLE),
        };
        assert_eq!(fx.page().dialog_request(), Some(&expected));
        assert_eq!(
            fx.driver.model_mut().take_dialog_request(),
            Some(expected.clone())
        );
        assert!(fx.page().dialog_request().is_none());
        fx.driver.handle(TagsInput::IconPicked {
            op: expected.op,
            result: Ok(None),
        });
        assert!(!fx.page().dialog_pending());
    }
}

#[test]
fn an_answer_of_an_icon_dialog_that_is_not_waiting_writes_nothing() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.send(TagsCommand::ChooseIcon);
    let request = fx.driver.model_mut().take_dialog_request().unwrap();
    // Another dialog's answer (a CSV import's, an earlier icon's) is not this one's.
    fx.driver.handle(TagsInput::IconPicked {
        op: OperationId::from_value(request.op.value() + 1),
        result: Ok(Some("/tmp/synthetic/cat.png".into())),
    });
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert!(fx.page().dialog_pending());
}

#[test]
fn a_picked_icon_clears_the_notice_of_the_modal_that_asked_for_it() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend.on_set_tag_icon(|id, _| {
        Ok(TagInfo {
            icon_version: Some(1),
            ..tag(id, "dana")
        })
    });
    // A refusal is on the modal's line.
    fx.send(TagsCommand::AddMetaTag("Dana".into()));
    assert!(fx.page().editor().unwrap().notice().is_some());

    fx.send(TagsCommand::ChooseIcon);
    let request = fx.driver.model_mut().take_dialog_request().unwrap();
    fx.driver.handle(TagsInput::IconPicked {
        op: request.op,
        result: Ok(Some("/tmp/synthetic/cat.png".into())),
    });
    assert!(fx.page().editor().unwrap().notice().is_none());
}

#[test]
fn a_picked_icon_leaves_the_notice_of_another_tags_modal_alone() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend.on_set_tag_icon(|id, _| {
        Ok(TagInfo {
            icon_version: Some(1),
            ..tag(id, "dana")
        })
    });
    fx.send(TagsCommand::ChooseIcon);
    let request = fx.driver.model_mut().take_dialog_request().unwrap();

    // The modal of tag 8 opens before the dialog answers.
    fx.send(TagsCommand::OpenEditor(8));
    fx.settle();
    fx.send(TagsCommand::AddMetaTag("Dana".into()));
    assert!(fx.page().editor().unwrap().notice().is_some());
    fx.driver.handle(TagsInput::IconPicked {
        op: request.op,
        result: Ok(Some("/tmp/synthetic/cat.png".into())),
    });
    assert_eq!(fx.page().editor().unwrap().tag_id(), 8);
    assert!(fx.page().editor().unwrap().notice().is_some());
    fx.settle();
    assert!(fx.take_calls().contains(&Call::SetTagIcon {
        tag_id: 7,
        path: "/tmp/synthetic/cat.png".into()
    }));
}

#[test]
fn deleting_a_category_drops_its_own_colour_draft_only() {
    let delete_with_draft_on = |draft: i64| {
        let mut fx = Fixture::library(1);
        echo_colours(&fx);
        fx.backend.on_delete_tag_category(|_| Ok(0));
        fx.send(TagsCommand::Show);
        fx.settle();
        fx.take_calls();
        fx.send(TagsCommand::SetCategoryColor {
            id: draft,
            slot: ColorSlot::Text,
            value: Some(0x1122_33ff),
        });
        fx.send(TagsCommand::RequestDeleteCategory(2));
        fx.send(TagsCommand::ConfirmDeleteCategory);
        fx
    };

    // The draft of category 1 stays and is written by its own timer.
    let mut fx = delete_with_draft_on(1);
    assert_eq!(fx.page().category_colors(1), (Some(0x1122_33ff), None));
    fx.settle();
    fx.take_calls();
    fx.advance(COLOR_WRITE_DELAY);
    assert_eq!(
        category_updates(fx.take_calls()),
        [(1, Some(0x1122_33ff), None)]
    );

    // The draft of the deleted category goes with it, and its timer writes nothing.
    let mut fx = delete_with_draft_on(2);
    assert_eq!(fx.page().category_colors(2), (None, None));
    fx.settle();
    fx.take_calls();
    fx.advance(COLOR_WRITE_DELAY);
    assert!(category_updates(fx.take_calls()).is_empty());
}

#[test]
fn a_category_colour_set_back_to_the_stored_one_while_another_is_on_its_way_is_written_too() {
    let mut fx = Fixture::library(1);
    echo_colours(&fx);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    let red = Some(0xef44_44ff);
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: red,
    });
    fx.send(TagsCommand::CommitCategoryColors { id: 1 });
    // The write of red runs; the stored colours are still the theme's.
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: None,
    });
    fx.send(TagsCommand::CommitCategoryColors { id: 1 });
    fx.settle();
    assert_eq!(
        category_updates(fx.take_calls()),
        [(1, None, red), (1, None, None)]
    );
    assert_eq!(fx.page().category(1).unwrap().bg_color, None);
}

#[test]
fn a_category_colour_set_back_to_the_stored_one_while_another_waits_in_the_queue_is_written_too() {
    let mut fx = Fixture::library(1);
    echo_colours(&fx);
    fx.backend
        .on_move_tag_category(|_, _| Ok(vec![category(2, "places", 0), category(1, "people", 1)]));
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    // A move runs, so the colour writes wait behind it.
    fx.send(TagsCommand::MoveCategory {
        id: 2,
        direction: TagCategoryMove::Up,
    });
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: Some(0xef44_44ff),
    });
    fx.send(TagsCommand::CommitCategoryColors { id: 1 });
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: None,
    });
    fx.send(TagsCommand::CommitCategoryColors { id: 1 });
    fx.settle();
    // The waiting write is the newest colours: the stored ones.
    assert_eq!(category_updates(fx.take_calls()), [(1, None, None)]);
    assert_eq!(fx.page().category(1).unwrap().bg_color, None);
}

#[test]
fn a_category_colour_equal_to_the_stored_one_writes_nothing() {
    let mut fx = Fixture::library(1);
    echo_colours(&fx);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: None,
    });
    fx.send(TagsCommand::CommitCategoryColors { id: 1 });
    fx.advance(COLOR_WRITE_DELAY);
    assert!(fx.take_calls().is_empty());
    assert_eq!(fx.page().category_colors(1), (None, None));
}

#[test]
fn a_tag_colour_set_back_to_the_stored_one_while_another_is_on_its_way_is_written_too() {
    let mut fx = Fixture::new();
    fx.open_dana();
    echo_colours(&fx);
    let red = Some(0xef44_44ff);
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: red,
    });
    fx.send(TagsCommand::CommitTagColors);
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: None,
    });
    fx.send(TagsCommand::CommitTagColors);
    fx.settle();
    assert_eq!(style_updates(fx.take_calls()), [(None, red), (None, None)]);
    assert_eq!(fx.page().editor().unwrap().stored_colors(), (None, None));
}

#[test]
fn a_tag_colour_set_back_to_the_stored_one_while_another_waits_in_the_queue_is_written_too() {
    let mut fx = Fixture::new();
    fx.open_dana();
    echo_colours(&fx);
    set_category_backend(&fx);
    // A category write runs, so the colour writes wait behind it.
    fx.send(TagsCommand::SetTagCategory(Some(1)));
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: Some(0xef44_44ff),
    });
    fx.send(TagsCommand::CommitTagColors);
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: None,
    });
    fx.send(TagsCommand::CommitTagColors);
    fx.settle();
    assert_eq!(style_updates(fx.take_calls()), [(None, None)]);
    assert_eq!(fx.page().editor().unwrap().stored_colors(), (None, None));
}

#[test]
fn a_tag_colour_equal_to_the_stored_one_writes_nothing_and_leaves_no_draft() {
    let mut fx = Fixture::new();
    fx.open_dana();
    echo_colours(&fx);
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Text,
        value: None,
    });
    assert!(fx.page().editor().unwrap().colors_pending());
    fx.send(TagsCommand::CommitTagColors);
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert!(!fx.page().editor().unwrap().colors_pending());
}

#[test]
fn another_category_picker_writes_the_colours_waiting_for_the_first_one_at_once() {
    let mut fx = Fixture::library(1);
    echo_colours(&fx);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Text,
        value: Some(0x1122_33ff),
    });
    // Another change of the same category waits for the timer.
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: Some(0x4455_66ff),
    });
    fx.settle();
    assert!(fx.take_calls().is_empty());

    // A picker of category 2: the waiting colours of category 1 go out now.
    fx.send(TagsCommand::SetCategoryColor {
        id: 2,
        slot: ColorSlot::Text,
        value: Some(0x7788_99ff),
    });
    fx.settle();
    assert_eq!(
        category_updates(fx.take_calls()),
        [(1, Some(0x1122_33ff), Some(0x4455_66ff))]
    );
    // The answer to category 1's write leaves the draft of category 2 alone.
    assert_eq!(fx.page().category_colors(2), (Some(0x7788_99ff), None));
    fx.advance(COLOR_WRITE_DELAY);
    assert_eq!(
        category_updates(fx.take_calls()),
        [(2, Some(0x7788_99ff), None)]
    );
}

#[test]
fn a_modal_whose_definition_or_links_are_still_on_their_way_takes_no_change() {
    // Which of the two reads answers first: the definition is the oldest task.
    for first in [0, 1] {
        let mut fx = Fixture::new();
        fx.backend
            .on_get_tag_definition(|id| Ok(Some(row(id, "dana"))))
            .on_get_tag_links(|_| {
                Ok(TagLinks {
                    meta_tags: Vec::new(),
                    members: Vec::new(),
                })
            });
        fx.send(TagsCommand::OpenEditor(7));
        assert!(fx.executor.run_nth(first));
        fx.driver.pump();
        let editor = fx.page().editor().unwrap();
        assert!(editor.is_loading());
        assert!(!editor.can_rename() && !editor.can_delete());

        fx.send(TagsCommand::SetTagColor {
            slot: ColorSlot::Text,
            value: Some(0x1122_33ff),
        });
        fx.send(TagsCommand::AddMetaTag("kit".into()));
        fx.send(TagsCommand::SetTagCategory(Some(1)));
        fx.send(TagsCommand::ClearIcon);
        fx.send(TagsCommand::ChooseIcon);
        fx.send(TagsCommand::RenameTag("blond".into()));
        fx.send(TagsCommand::RequestDeleteTag);
        fx.send(TagsCommand::ShowInGallery);
        let editor = fx.page().editor().expect("the modal stays open");
        assert!(!editor.colors_pending());
        assert!(!editor.meta_tags_pending());
        assert!(!fx.page().writing());
        assert!(!fx.page().dialog_pending());
        assert!(!fx.page().tag_operation_busy());
        assert!(fx.asked().is_empty());
        assert_eq!(fx.executor.pending(), 1, "only the other read is left");
    }
}

#[test]
fn an_operation_of_another_tag_or_one_not_running_does_not_end_this_one() {
    let mut fx = Fixture::renaming(None);
    fx.send(TagsCommand::RenameTag("blond".into()));
    fx.settle();
    assert!(fx.page().tag_operation_running());
    // The end of an operation of tag 99 is not the end of this one.
    fx.input(TagsInput::TagOperationEnded(TagOperationOutcome::Refused {
        tag_id: 99,
    }));
    assert!(fx.page().tag_operation_running());
    fx.input(TagsInput::TagOperationEnded(TagOperationOutcome::Refused {
        tag_id: 7,
    }));
    assert!(!fx.page().tag_operation_busy());

    // An operation still asking for its confirmation is not one that ended.
    let mut fx = Fixture::renaming(Some(row(9, "cat")));
    fx.send(TagsCommand::RenameTag("cat".into()));
    fx.settle();
    assert!(fx.page().merge_confirm().is_some());
    fx.input(TagsInput::TagOperationEnded(TagOperationOutcome::Failed {
        tag_id: 7,
        message: StatusMessage::failed(RENAME_TAG_ERROR, "synthetic"),
    }));
    assert!(fx.page().merge_confirm().is_some());
    assert!(fx.page().editor().unwrap().notice().is_none());
}

#[test]
fn a_rename_check_given_up_by_cancel_decides_nothing_when_it_answers_late() {
    let mut fx = Fixture::renaming(None);
    fx.backend
        .on_find_tag_definition(|name| Ok((name == "x").then(|| row(9, "x"))));
    fx.send(TagsCommand::RenameTag("x".into()));
    fx.send(TagsCommand::CancelTagMerge);
    fx.send(TagsCommand::RenameTag("y".into()));
    // The check of "x" ("x" is a tag) answers first, for an operation that is gone.
    fx.executor.run_next();
    fx.driver.pump();
    assert!(fx.page().merge_confirm().is_none());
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
fn a_rename_that_finds_the_tag_itself_has_nothing_to_do() {
    let mut fx = Fixture::renaming(Some(row(7, "dana")));
    fx.send(TagsCommand::RenameTag("blond".into()));
    fx.settle();
    assert!(fx.page().merge_confirm().is_none());
    assert!(!fx.page().tag_operation_busy());
    assert!(fx.asked().is_empty());
}

#[test]
fn a_media_count_of_a_delete_given_up_by_cancel_decides_nothing_when_it_answers_late() {
    let mut fx = Fixture::renaming(None);
    let reads = Arc::new(AtomicI64::new(0));
    let counted = reads.clone();
    fx.backend.on_get_tag_definition(move |id| {
        // The first read says 40, every later one 50.
        let media_count = if counted.fetch_add(1, Ordering::SeqCst) == 0 {
            40
        } else {
            50
        };
        Ok(Some(TagDefinitionRow {
            media_count,
            ..row(id, "dana")
        }))
    });
    fx.send(TagsCommand::RequestDeleteTag);
    fx.send(TagsCommand::CancelDeleteTag);
    fx.send(TagsCommand::RequestDeleteTag);
    fx.executor.run_next();
    fx.driver.pump();
    assert!(fx.page().tag_delete_confirm().is_none());
    fx.settle();
    assert_eq!(
        fx.page().tag_delete_confirm(),
        Some(TagDeleteConfirm {
            name: "dana".into(),
            media_count: 50
        })
    );
}

#[test]
fn a_deleted_category_leaves_the_list_and_the_filter_when_the_delete_answers() {
    let mut fx = Fixture::library(5);
    fx.backend.on_delete_tag_category(|_| Ok(4));
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.send(TagsCommand::SetCategoryFilter(TagCategoryFilter::Category(
        2,
    )));
    fx.settle();
    fx.send(TagsCommand::RequestDeleteCategory(2));
    fx.send(TagsCommand::ConfirmDeleteCategory);
    // The delete answers; the categories read after it is still on its way.
    fx.executor.run_next();
    fx.driver.pump();
    let ids: Vec<i64> = fx.page().categories().iter().map(|c| c.id).collect();
    assert_eq!(ids, [1]);
    assert_eq!(fx.page().category_filter(), TagCategoryFilter::All);

    // The filter of another category stays.
    let mut fx = Fixture::library(5);
    fx.backend.on_delete_tag_category(|_| Ok(4));
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.send(TagsCommand::SetCategoryFilter(TagCategoryFilter::Category(
        1,
    )));
    fx.send(TagsCommand::RequestDeleteCategory(2));
    fx.send(TagsCommand::ConfirmDeleteCategory);
    fx.settle();
    assert_eq!(fx.page().category_filter(), TagCategoryFilter::Category(1));
}

/// Fails the first category write and stores every later one as asked.
fn first_category_write_fails(fx: &Fixture) {
    let writes = Arc::new(AtomicI64::new(0));
    fx.backend
        .on_update_tag_category(move |id, name, text, bg| {
            if writes.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(BackendError::rejected("synthetic write failure"))
            } else {
                Ok(TagCategory {
                    text_color: text,
                    bg_color: bg,
                    ..category(id, &name, 0)
                })
            }
        });
}

#[test]
fn a_refused_category_colour_write_goes_back_to_the_stored_colours() {
    let mut fx = Fixture::library(1);
    first_category_write_fails(&fx);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: Some(0xef44_44ff),
    });
    fx.send(TagsCommand::CommitCategoryColors { id: 1 });
    assert_eq!(fx.page().category_colors(1), (None, Some(0xef44_44ff)));
    fx.settle();
    assert_eq!(fx.page().category_colors(1), (None, None));
    assert_eq!(
        fx.page()
            .categories_notice()
            .and_then(StatusMessage::error_key),
        Some(super::CATEGORY_SAVE_ERROR)
    );
}

#[test]
fn a_refused_category_colour_write_keeps_a_newer_change_waiting_for_its_timer() {
    let mut fx = Fixture::library(1);
    first_category_write_fails(&fx);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: Some(0xef44_44ff),
    });
    fx.send(TagsCommand::CommitCategoryColors { id: 1 });
    // A newer change while the first write is on its way.
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Background,
        value: Some(0x3b82_f6ff),
    });
    fx.executor.run_next();
    fx.driver.pump();
    assert_eq!(fx.page().category_colors(1), (None, Some(0x3b82_f6ff)));

    fx.advance(COLOR_WRITE_DELAY);
    assert_eq!(
        category_updates(fx.take_calls()),
        [(1, None, Some(0xef44_44ff)), (1, None, Some(0x3b82_f6ff))]
    );
    assert_eq!(fx.page().category(1).unwrap().bg_color, Some(0x3b82_f6ff));
}

#[test]
fn a_refused_category_colour_write_keeps_the_draft_of_another_category() {
    let mut fx = Fixture::library(1);
    first_category_write_fails(&fx);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::SetCategoryColor {
        id: 1,
        slot: ColorSlot::Text,
        value: Some(0x1122_33ff),
    });
    // The picker of category 2 sends category 1's colours (the write that fails); then
    // category 2's own colours are committed and wait behind it.
    fx.send(TagsCommand::SetCategoryColor {
        id: 2,
        slot: ColorSlot::Text,
        value: Some(0x4455_66ff),
    });
    fx.send(TagsCommand::CommitCategoryColors { id: 2 });
    fx.executor.run_next();
    fx.driver.pump();
    assert_eq!(fx.page().category_colors(1), (None, None));
    assert_eq!(fx.page().category_colors(2), (Some(0x4455_66ff), None));
    fx.settle();
    assert_eq!(fx.page().category(2).unwrap().text_color, Some(0x4455_66ff));
}

#[test]
fn a_tag_colour_draft_stays_while_a_newer_change_waits_for_its_timer() {
    let mut fx = Fixture::new();
    fx.open_dana();
    echo_colours(&fx);
    let red = Some(0xef44_44ff);
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: red,
    });
    fx.send(TagsCommand::CommitTagColors);
    // Another change, then back to the colour that is being written.
    for value in [Some(0x3b82_f6ff), red] {
        fx.send(TagsCommand::SetTagColor {
            slot: ColorSlot::Background,
            value,
        });
    }
    fx.executor.run_next();
    fx.driver.pump();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.stored_colors(), (None, red));
    assert!(
        editor.colors_pending(),
        "the timer of the newer change is waiting"
    );

    // The timer finds the stored colours equal to the draft: nothing more is written.
    fx.advance(COLOR_WRITE_DELAY);
    assert!(!fx.page().editor().unwrap().colors_pending());
    assert_eq!(style_updates(fx.take_calls()), [(None, red)]);
}

#[test]
fn a_refused_tag_colour_write_keeps_a_newer_change_waiting_for_its_timer() {
    let mut fx = Fixture::new();
    fx.open_dana();
    fx.backend
        .on_update_tag_style(|_, _, _| Err(BackendError::rejected(tag_errors::TAG_NOT_FOUND)));
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: Some(0xef44_44ff),
    });
    fx.send(TagsCommand::CommitTagColors);
    fx.send(TagsCommand::SetTagColor {
        slot: ColorSlot::Background,
        value: Some(0x3b82_f6ff),
    });
    fx.executor.run_next();
    fx.driver.pump();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.colors(), (None, Some(0x3b82_f6ff)));
    assert_eq!(
        editor.notice().and_then(StatusMessage::error_key),
        Some(EDITOR_SAVE_ERROR)
    );
}

#[test]
fn a_meta_tag_draft_stays_while_a_later_write_of_the_tag_waits() {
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
            vocabulary_changed: false,
            revision: 3,
        })
    });
    fx.send(TagsCommand::AddMetaTag("a".into()));
    fx.send(TagsCommand::AddMetaTag("b".into()));
    // The queued write is changed back to the set that is on its way.
    fx.send(TagsCommand::RemoveMetaTag("b".into()));
    fx.executor.run_next();
    fx.driver.pump();
    let editor = fx.page().editor().unwrap();
    assert_eq!(editor.stored_meta_tags(), ["a"]);
    assert!(
        editor.meta_tags_pending(),
        "the later write is still to answer"
    );

    fx.settle();
    let editor = fx.page().editor().unwrap();
    assert!(!editor.meta_tags_pending());
    assert_eq!(editor.meta_tags(), ["a"]);
}

#[test]
fn choosing_the_category_a_tag_has_or_is_getting_writes_nothing() {
    let mut fx = Fixture::new();
    fx.open_dana();
    set_category_backend(&fx);
    // The tag has no category.
    fx.send(TagsCommand::SetTagCategory(None));
    fx.settle();
    assert!(fx.take_calls().is_empty());

    // The newest category asked for is the one to compare with.
    fx.send(TagsCommand::SetTagCategory(Some(2)));
    fx.send(TagsCommand::SetTagCategory(Some(2)));
    fx.settle();
    assert_eq!(fx.backend.called_methods(), ["set_tag_category"]);
    assert_eq!(
        fx.page().editor().unwrap().tag().unwrap().category_id,
        Some(2)
    );
    fx.take_calls();
    fx.send(TagsCommand::SetTagCategory(Some(2)));
    fx.settle();
    assert!(fx.take_calls().is_empty());
}

#[test]
fn a_category_asked_for_another_tag_does_not_count_for_the_tag_of_the_modal() {
    let mut fx = Fixture::new();
    fx.open_dana();
    set_category_backend(&fx);
    // Tag 7's write runs; its answer is held back while the modal moves to tag 8.
    fx.send(TagsCommand::SetTagCategory(Some(1)));
    fx.send(TagsCommand::OpenEditor(8));
    fx.settle_but_the_oldest();
    assert!(!fx.page().editor().unwrap().is_loading());
    fx.send(TagsCommand::SetTagCategory(Some(1)));
    fx.settle();
    let tags: Vec<i64> = fx
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::SetTagCategory { tag_id, .. } => Some(tag_id),
            _ => None,
        })
        .collect();
    assert_eq!(tags, [7, 8]);
}

#[test]
fn renaming_a_category_to_its_stored_name_writes_nothing_and_another_categorys_name_does_not_count()
{
    let mut fx = Fixture::library(1);
    echo_colours(&fx);
    fx.send(TagsCommand::Show);
    fx.settle();
    fx.take_calls();
    fx.send(TagsCommand::RenameCategory {
        id: 1,
        name: " people ".into(),
    });
    fx.settle();
    assert!(fx.take_calls().is_empty());

    // Category 1 is being renamed to "folks"; category 2 has a name of its own.
    fx.send(TagsCommand::RenameCategory {
        id: 1,
        name: "folks".into(),
    });
    fx.send(TagsCommand::RenameCategory {
        id: 2,
        name: "folks".into(),
    });
    fx.settle();
    let renamed: Vec<(i64, String)> = fx
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::UpdateTagCategory {
                category_id, name, ..
            } => Some((category_id, name)),
            _ => None,
        })
        .collect();
    assert_eq!(renamed, [(1, "folks".to_owned()), (2, "folks".to_owned())]);
}

// The list's cache (TagRows) without a page around it.

/// A list served by a library of `total` tags: `view` moves the viewport and answers
/// every page it asks for.
struct Served {
    rows: TagRows,
    tokens: Tokens,
    total: usize,
}

impl Served {
    fn new(total: usize) -> Self {
        Self {
            rows: TagRows::new(),
            tokens: Tokens::default(),
            total,
        }
    }

    fn filter(&mut self, query: &str) {
        self.rows.set_key(ListKey {
            query: query.into(),
            category: TagCategoryFilter::All,
        });
    }

    /// Asks and answers until nothing is asked (a page evicted again would loop, so the
    /// rounds are counted); the pages asked, in order.
    fn demand(&mut self) -> Vec<usize> {
        let mut pages = Vec::new();
        for _ in 0..4 {
            let tokens = &mut self.tokens;
            let asked = self.rows.demand(|| tokens.issue());
            if asked.is_empty() {
                break;
            }
            let key = self.rows.key().clone();
            for (token, page) in asked {
                let offset = i64::try_from(TagRows::offset(page)).unwrap();
                let answer = page_of(self.total, offset, TAG_PAGE_SIZE as i64);
                assert!(self.rows.answer(&key, page, token, Ok(answer)));
                pages.push(page);
            }
        }
        pages.sort_unstable();
        pages
    }

    fn view(&mut self, first: usize, count: usize) -> Vec<usize> {
        self.rows.set_viewport(first, count);
        self.demand()
    }

    /// Whether the first row of `page` of the shown filter is cached.
    fn has(&self, page: usize) -> bool {
        matches!(self.rows.row(page * TAG_PAGE_SIZE), RowState::Ready(_))
    }
}

/// The first row and row count that put exactly the pages `from..to` in the wanted
/// range: the overscan reaches 20 rows above the first row and below the last.
fn viewing_pages(from: usize, to: usize) -> (usize, usize) {
    let first = from * TAG_PAGE_SIZE + 20;
    let high = to * TAG_PAGE_SIZE;
    (first, high - 20 - first)
}

#[test]
fn the_list_counts_its_filter_changes_and_its_cached_pages() {
    let mut list = Served::new(10_000);
    assert_eq!(list.rows.scroll_resets(), 0);
    assert_eq!(list.rows.cached_pages(), 0);

    // Three pages in view.
    assert_eq!(list.view(0, 220), [0, 1, 2]);
    assert_eq!(list.rows.cached_pages(), 3);

    assert!(!list.rows.set_key(ListKey::default()));
    assert_eq!(list.rows.scroll_resets(), 0);
    list.filter("a");
    assert_eq!(list.rows.scroll_resets(), 1);
    list.filter("b");
    assert_eq!(list.rows.scroll_resets(), 2);
    assert_eq!(list.rows.cached_pages(), 3);
}

#[test]
fn a_row_is_loading_while_its_page_is_on_its_way_and_failed_once_the_page_failed() {
    let mut rows = TagRows::new();
    let mut tokens = Tokens::default();
    rows.set_viewport(0, 5);
    let asked = rows.demand(|| tokens.issue());
    assert_eq!(rows.row(0), RowState::Loading);
    assert!(rows.error().is_none());

    let (token, page) = asked[0];
    let key = rows.key().clone();
    rows.answer(&key, page, token, Err(BackendError::rejected("synthetic")));
    assert_eq!(rows.row(0), RowState::Failed);
    assert_eq!(rows.error().map(BackendError::text), Some("synthetic"));
    assert!(matches!(rows.state(), ListState::Failed(_)));
}

#[test]
fn only_the_failure_of_a_page_of_the_shown_filter_is_the_lists_error() {
    let mut rows = TagRows::new();
    let mut tokens = Tokens::default();
    rows.set_viewport(0, 5);
    let (token, page) = rows.demand(|| tokens.issue())[0];
    let key = rows.key().clone();
    rows.answer(&key, page, token, Err(BackendError::rejected("synthetic")));

    // Another filter shows no error of this one.
    rows.set_key(ListKey {
        query: "cat".into(),
        category: TagCategoryFilter::All,
    });
    assert!(rows.error().is_none());
    rows.set_key(ListKey::default());
    assert!(rows.error().is_some());
}

#[test]
fn the_pages_in_view_follow_the_overscan_and_a_total_that_shrank() {
    let mut list = Served::new(120);
    assert_eq!(list.view(0, 1), [0]);
    // Every cached page is stale, so the wanted ones are read again. A first row far
    // beyond the end (the list shrank) wants the pages of the last rows.
    list.rows.invalidate();
    assert_eq!(list.view(5_000, 10), [0, 1]);
    // The overscan reaches the page before the first row's.
    list.rows.invalidate();
    assert_eq!(list.view(100, 1), [0, 1]);
}

#[test]
fn a_list_of_exactly_one_page_asks_for_no_second_page() {
    let mut list = Served::new(TAG_PAGE_SIZE);
    assert_eq!(list.view(TAG_PAGE_SIZE - 10, 10), [0]);
    assert_eq!(list.rows.cached_pages(), 1);
}

#[test]
fn a_write_reaches_every_cached_row_of_the_tag_and_no_other() {
    let mut list = Served::new(300);
    list.view(0, 1);
    list.filter("b");
    list.view(0, 1);

    let own = TagInfo {
        bg_color: Some(0x1122_33ff),
        ..tag(3, "tag-2")
    };
    list.rows.patch(&own);
    list.rows.patch_meta_tag_count(3, 5);
    for query in ["b", ""] {
        list.filter(query);
        match list.rows.row(2) {
            RowState::Ready(row) => {
                assert_eq!(row.tag, own);
                assert_eq!(row.meta_tag_count, 5);
            }
            other => panic!("unexpected row {other:?}"),
        }
        match list.rows.row(1) {
            RowState::Ready(row) => {
                assert_eq!(row.tag, tag(2, "tag-1"));
                assert_eq!(row.meta_tag_count, 0);
            }
            other => panic!("unexpected row {other:?}"),
        }
    }
}

#[test]
fn the_cache_evicts_the_pages_farthest_from_the_rows_in_view_below_as_well_as_above() {
    let mut list = Served::new(10_000);
    // Pages 0, 40 and 74 are cached, then 22 pages around the middle come in view.
    list.view(0, 1);
    list.view(4 * 1_000 + 50, 1);
    list.view(7_450, 1);
    assert_eq!(list.rows.cached_pages(), 3);
    let (first, count) = viewing_pages(50, 72);
    assert_eq!(list.view(first, count), (50..72).collect::<Vec<_>>());

    // 25 pages are one too many: the one farthest below goes, and nothing else.
    assert_eq!(list.rows.cached_pages(), MAX_CACHED_PAGES);
    assert!(!list.has(0));
    assert!(list.has(40));
    assert!(list.has(74));
    assert!((50..72).all(|page| list.has(page)));
}

#[test]
fn the_cache_keeps_exactly_its_budget_and_evicts_pages_out_of_view_only() {
    let mut list = Served::new(10_000);
    let (first, count) = viewing_pages(0, MAX_CACHED_PAGES);
    list.view(first, count);
    assert_eq!(
        list.rows.cached_pages(),
        MAX_CACHED_PAGES,
        "at the budget nothing goes"
    );
    assert!((0..MAX_CACHED_PAGES).all(|page| list.has(page)));

    // One more page, far above: the farthest page below goes.
    list.view(9_050, 1);
    assert_eq!(list.rows.cached_pages(), MAX_CACHED_PAGES);
    assert!(list.has(90));
    assert!(!list.has(0));
    assert!(list.has(1));
}

#[test]
fn pages_of_another_filter_go_before_pages_of_the_shown_one_that_are_out_of_view() {
    let mut list = Served::new(10_000);
    list.view(0, 1);
    list.filter("b");
    // Page 0 of "b" is read first, then pages 50..73 come in view.
    let (first, count) = viewing_pages(50, 73);
    list.view(first, count);
    assert_eq!(list.rows.cached_pages(), MAX_CACHED_PAGES);
    // The page of the other filter was the one to go: this filter's page 0 stays.
    assert!(list.has(0));
    list.filter("");
    assert!(!list.has(0));
}

#[test]
fn pages_of_another_filter_go_even_where_the_shown_filter_has_its_rows_in_view() {
    let mut list = Served::new(10_000);
    list.view(0, 1);
    list.filter("b");
    let (first, count) = viewing_pages(0, MAX_CACHED_PAGES);
    list.view(first, count);
    assert_eq!(list.rows.cached_pages(), MAX_CACHED_PAGES);
    // Every page of the shown filter is still there; the other filter lost its page.
    assert!((0..MAX_CACHED_PAGES).all(|page| list.has(page)));
    list.filter("");
    assert!(!list.has(0));
}

#[test]
fn other_filters_lose_their_least_recently_used_pages_first() {
    let mut list = Served::new(10_000);
    // Filter "a" is read first, then "b" (pages 0 and 90), then "c" fills the cache.
    list.filter("a");
    list.view(0, 1);
    list.filter("b");
    list.view(9_050, 1);
    list.filter("c");
    let (first, count) = viewing_pages(0, MAX_CACHED_PAGES - 2);
    list.view(first, count);
    assert_eq!(list.rows.cached_pages(), MAX_CACHED_PAGES);

    // The oldest page, of "a", went; "b" keeps both of its pages.
    list.filter("a");
    assert!(!list.has(0));
    list.filter("b");
    assert!(list.has(0) && list.has(90));
}

#[test]
fn a_filter_with_no_cached_page_left_forgets_its_total() {
    let mut list = Served::new(10_000);
    list.filter("a");
    list.view(0, 1);
    list.filter("b");
    list.view(0, 1);
    assert_eq!(list.rows.total(), Some(10_000));
    list.filter("c");
    let (first, count) = viewing_pages(0, MAX_CACHED_PAGES - 1);
    list.view(first, count);

    // The page of "a" is the oldest and went; the total with it.
    list.filter("a");
    assert_eq!(list.rows.total(), None);
    assert_eq!(list.rows.state(), ListState::Loading);
    // "b" kept its page and its total, and so did the shown filter "c" before.
    list.filter("b");
    assert_eq!(list.rows.state(), ListState::Rows(10_000));
    list.filter("c");
    assert_eq!(list.rows.state(), ListState::Rows(10_000));
}

// The edit modal's state (TagEditor) without a page around it.

fn loaded_editor() -> TagEditor {
    TagEditor {
        row: Some(row(7, "dana")),
        links: Some(Arc::new(TagLinks {
            meta_tags: vec![tag(100, "blond"), tag(101, "tall")],
            members: vec![tag(9, "kit"), tag(100, "blond")],
        })),
        ..TagEditor::loading(7)
    }
}

#[test]
fn a_modal_is_loading_until_its_definition_and_links_came_or_a_read_failed() {
    let mut editor = TagEditor::loading(7);
    assert!(editor.is_loading());
    editor.row = Some(row(7, "dana"));
    assert!(editor.is_loading(), "the links are still on their way");
    let ready = loaded_editor();
    assert!(!ready.is_loading());
    let mut links_only = TagEditor::loading(7);
    links_only.links = ready.links.clone();
    assert!(
        links_only.is_loading(),
        "the definition is still on its way"
    );

    let mut failed = TagEditor::loading(7);
    failed.load_error = Some(StatusMessage::failed(EDITOR_LOAD_ERROR, "synthetic"));
    assert!(!failed.is_loading());
}

#[test]
fn a_tag_is_renamed_or_deleted_only_when_it_is_loaded_without_a_failed_read() {
    let ready = loaded_editor();
    assert!(ready.can_rename() && ready.can_delete());

    // The definition came, the links did not.
    let mut waiting = TagEditor::loading(7);
    waiting.row = ready.row.clone();
    assert!(!waiting.can_rename() && !waiting.can_delete());

    // Nothing came.
    assert!(!TagEditor::loading(7).can_rename());

    // A read failed after both came (the definition read again).
    let mut failed = loaded_editor();
    failed.load_error = Some(StatusMessage::failed(EDITOR_LOAD_ERROR, "synthetic"));
    assert!(!failed.can_rename() && !failed.can_delete());
}

#[test]
fn a_colour_draft_is_pending_and_the_preview_shows_it_over_the_stored_tag() {
    let mut editor = loaded_editor();
    assert!(!editor.colors_pending());
    assert_eq!(editor.preview_tag(), editor.tag().cloned());

    editor.color_draft = Some((Some(0xaabb_ccff), Some(0x1122_33ff)));
    assert!(editor.colors_pending());
    let preview = editor.preview_tag().unwrap();
    assert_eq!(preview.text_color, Some(0xaabb_ccff));
    assert_eq!(preview.bg_color, Some(0x1122_33ff));
    assert_eq!((preview.id, preview.name.as_str()), (7, "dana"));
    assert_eq!(editor.stored_colors(), (None, None));
    assert!(TagEditor::loading(7).preview_tag().is_none());
}

#[test]
fn the_preview_style_is_the_drafts_colours_over_the_category_of_the_tag() {
    let categories = coloured_categories();
    let mut editor = loaded_editor();
    assert_eq!(
        editor.preview_style(&categories),
        TagStyle::default(),
        "no category: the theme's look"
    );

    editor.row.as_mut().unwrap().tag.category_id = Some(2);
    // The category found is the tag's own, not the first of the list.
    assert_eq!(
        editor.preview_style(&categories),
        TagStyle {
            text_color: Some(0x3333_33ff),
            bg_color: Some(0x4444_44ff)
        }
    );
    editor.color_draft = Some((Some(0xaabb_ccff), None));
    assert_eq!(
        editor.preview_style(&categories),
        TagStyle {
            text_color: Some(0xaabb_ccff),
            bg_color: Some(0x4444_44ff)
        }
    );
    // A category that is not in the list gives nothing.
    assert_eq!(
        editor.preview_style(&categories[..1]),
        TagStyle {
            text_color: Some(0xaabb_ccff),
            bg_color: None
        }
    );
    assert_eq!(
        TagEditor::loading(7).preview_style(&categories),
        TagStyle::default()
    );
}

#[test]
fn the_meta_tags_of_the_modal_are_the_stored_ones_with_their_definitions() {
    let editor = loaded_editor();
    let names: Vec<&str> = editor
        .meta_tag_infos()
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(names, ["blond", "tall"]);
    assert_eq!(editor.members().len(), 2);
    assert!(TagEditor::loading(7).meta_tag_infos().is_empty());
}

#[test]
fn a_tag_written_is_put_where_the_modal_shows_it_by_its_id_only() {
    let mut editor = loaded_editor();
    let changed = TagInfo {
        bg_color: Some(0x1122_33ff),
        has_links: true,
        ..tag(100, "blond")
    };
    editor.patch(&changed);
    // The stored tag has another ID: it stays; the meta-tag and the member with the ID
    // change.
    assert_eq!(editor.tag(), Some(&tag(7, "dana")));
    assert_eq!(editor.meta_tag_infos(), [changed.clone(), tag(101, "tall")]);
    assert_eq!(editor.members(), [tag(9, "kit"), changed.clone()]);

    // The modal's own tag.
    let own = TagInfo {
        text_color: Some(0xaabb_ccff),
        ..tag(7, "dana")
    };
    editor.patch(&own);
    assert_eq!(editor.tag(), Some(&own));
    assert_eq!(editor.meta_tag_infos(), [changed, tag(101, "tall")]);
}

#[test]
fn unicode_tag_case_folding_applies_to_rename_and_meta_tags() {
    let mut fx = Fixture::new();
    fx.backend
        .on_get_tag_definition(|id| Ok(Some(row(id, "Żółw"))))
        .on_get_tag_links(|_| {
            Ok(TagLinks {
                meta_tags: Vec::new(),
                members: Vec::new(),
            })
        })
        .on_set_tag_meta_tags(|tag_id, names| {
            let meta_tags = names
                .into_iter()
                .enumerate()
                .map(|(index, name)| tag(100 + index as i64, &name))
                .collect();
            Ok(SetTagMetaTagsSummary {
                tag: tag(tag_id, "Żółw"),
                meta_tags,
                vocabulary_changed: false,
                revision: 2,
            })
        });
    fx.send(TagsCommand::Show);
    fx.send(TagsCommand::OpenEditor(7));
    fx.settle();
    fx.take_calls();

    // Case-only Unicode rename does nothing.
    fx.send(TagsCommand::RenameTag(" żółw ".into()));
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert!(!fx.page().tag_operation_busy());
    assert!(fx.page().editor().unwrap().notice().is_none());

    // Self-link check folds Unicode case ("żółw" == "Żółw").
    fx.send(TagsCommand::AddMetaTag("żółw".into()));
    fx.settle();
    assert!(fx.take_calls().is_empty());
    assert_eq!(
        fx.page().editor().unwrap().notice(),
        Some(&StatusMessage::failed(
            EDITOR_SAVE_ERROR,
            tag_errors::SELF_LINK,
        ))
    );

    // Adding a Unicode meta-tag clears meta_draft via Unicode-folded same_names,
    // deduplicates case variants, and RemoveMetaTag matches case-insensitively.
    fx.send(TagsCommand::AddMetaTag("Łoś".into()));
    fx.settle();
    let meta_calls = |fx: &mut Fixture| -> Vec<Vec<String>> {
        fx.take_calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::SetTagMetaTags {
                    tag_id: 7,
                    meta_tags,
                } => Some(meta_tags),
                _ => None,
            })
            .collect()
    };
    assert_eq!(meta_calls(&mut fx), [vec!["łoś".to_owned()]]);
    let editor = fx.page().editor().unwrap();
    assert!(!editor.meta_tags_pending());
    assert_eq!(editor.meta_tags(), ["łoś"]);

    // Adding an uppercase Unicode variant is a no-op duplicate.
    fx.send(TagsCommand::AddMetaTag("ŁOŚ".into()));
    fx.settle();
    assert!(fx.take_calls().is_empty());

    // Removing with uppercase Unicode removes the stored lowercase meta-tag.
    fx.send(TagsCommand::RemoveMetaTag("ŁOŚ".into()));
    fx.settle();
    assert_eq!(meta_calls(&mut fx), [Vec::<String>::new()]);
    assert!(fx.page().editor().unwrap().meta_tags().is_empty());
}

#[test]
fn merge_confirm_waits_for_fresh_from_count_when_find_tag_answers_first() {
    let mut fx = Fixture::renaming(Some(row(9, "cat")));
    assert_eq!(fx.page().editor().unwrap().media_count(), Some(14));

    // The source tag's count changed in the database since the modal opened.
    fx.backend.on_get_tag_definition(|id| {
        Ok(Some(TagDefinitionRow {
            media_count: 25,
            ..row(id, "dana")
        }))
    });
    fx.send(TagsCommand::RenameTag("cat".into()));
    assert_eq!(fx.executor.pending(), 2, "FindTag and GetDefinition queued");

    // Task 0 is FindTag; answering it first must NOT open merge_confirm with stale 14.
    assert!(fx.executor.run_nth(0));
    fx.driver.pump();
    assert!(
        fx.page().merge_confirm().is_none(),
        "waits for refreshed source media_count"
    );
    assert!(fx.page().tag_operation_busy());

    // Now GetDefinition answers with 25: merge_confirm opens with the fresh count.
    assert!(fx.executor.run_nth(0));
    fx.driver.pump();
    assert_eq!(
        fx.page().merge_confirm(),
        Some(MergeConfirm {
            from: "dana".into(),
            from_count: 25,
            to: "cat".into(),
            to_count: 18,
        })
    );

    // Reverse order: GetDefinition answers first, then FindTag.
    fx.send(TagsCommand::CancelTagMerge);
    fx.backend.on_get_tag_definition(|id| {
        Ok(Some(TagDefinitionRow {
            media_count: 31,
            ..row(id, "dana")
        }))
    });
    fx.send(TagsCommand::RenameTag("cat".into()));
    assert_eq!(fx.executor.pending(), 2);
    assert!(fx.executor.run_nth(1), "GetDefinition runs first");
    fx.driver.pump();
    assert!(fx.page().merge_confirm().is_none());
    assert!(fx.executor.run_nth(0), "FindTag runs second");
    fx.driver.pump();
    assert_eq!(
        fx.page().merge_confirm(),
        Some(MergeConfirm {
            from: "dana".into(),
            from_count: 31,
            to: "cat".into(),
            to_count: 18,
        })
    );

    // If GetDefinition fails while waiting after FindTag, the operation aborts cleanly.
    fx.send(TagsCommand::CancelTagMerge);
    fx.backend
        .on_get_tag_definition(|_| Err(BackendError::rejected("disk")));
    fx.send(TagsCommand::RenameTag("cat".into()));
    assert!(fx.executor.run_nth(0), "FindTag");
    fx.driver.pump();
    assert!(fx.page().tag_operation_busy());
    assert!(fx.executor.run_nth(0), "GetDefinition fails");
    fx.driver.pump();
    assert!(fx.page().merge_confirm().is_none());
    assert!(!fx.page().tag_operation_busy());
    assert_eq!(
        fx.page().editor().unwrap().notice(),
        Some(&StatusMessage::failed(RENAME_TAG_ERROR, "disk"))
    );
}
