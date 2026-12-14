//! The tag list in the window (epic E13): the launcher opens the dialog with the focus in
//! its filter, tags are chosen with clicks, double clicks and Shift+Enter, Apply submits
//! the search and closes the dialog, and the focus goes back to the launcher. The
//! scripted backend runs on the deterministic executor, timers too.

use std::{sync::Arc, time::Duration};

use gpui::{
    point, px, Focusable as _, KeyContext, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, WindowHandle,
};
use media_tagger_client::{
    backend::{fake::Call, FakeBackend},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    prefs::MemoryPrefsStore,
    runtime::RuntimeConfig,
    search::tag_list::{TagSelectionMode, SINGLE_CLICK_DELAY},
    shortcuts::types_a_character,
    theme::ThemeName,
};
use media_tagger_core::models::{StartAssetQueryResult, TagCategory, TagInfo, TagListPage};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui::text_input,
    views::{search, shell::ShellView, tag_list},
    window::{init_application, open_main_window, open_main_window_started, ShellStart},
};

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
}

impl Fixture {
    fn new(tags: &[&str]) -> Self {
        let backend = Arc::new(FakeBackend::new());
        let items: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
        backend
            .on_start_asset_query(|_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: 0,
                    offset: 0,
                    items: Vec::new(),
                })
            })
            .on_list_tags(move |_, _, _| {
                Ok(TagListPage::of_names(items.clone(), items.len() as i64))
            })
            .on_scan_startup_roots(|| Ok(None))
            .on_list_scan_roots(|| Ok(Vec::new()));
        Self {
            backend,
            executor: Arc::new(ManualExecutor::new()),
        }
    }

    fn parts(&self) -> RuntimeParts {
        RuntimeParts {
            config: RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: true,
            },
            backend: self.backend.clone(),
            prefs: Arc::new(MemoryPrefsStore::default()),
            executor: self.executor.clone() as Arc<dyn Executor>,
        }
    }

    fn last_query(&self) -> media_tagger_client::backend::AssetQueryRequest {
        self.backend
            .calls()
            .into_iter()
            .rev()
            .find_map(|call| match call {
                Call::StartAssetQuery { request } => Some(request),
                _ => None,
            })
            .expect("a query")
    }
}

fn open(
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, fixture.parts(), cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    (window, cx)
}

/// Runs the background and delivers the next frame, as the platform does after
/// drawing: a dialog takes and gives back the focus one frame later.
fn settle(fixture: &Fixture, cx: &mut VisualTestContext) {
    for _ in 0..2 {
        loop {
            cx.run_until_parked();
            if fixture.executor.run_all() == 0 {
                break;
            }
        }
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

/// A press and release with the click count of the second click of a double click.
fn double_click(fixture: &Fixture, selector: &'static str, cx: &mut VisualTestContext) {
    let position = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    for click_count in 1..=2 {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::none(),
            click_count,
        });
    }
    settle(fixture, cx);
}

fn click(fixture: &Fixture, selector: &'static str, cx: &mut VisualTestContext) {
    let point = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    cx.simulate_click(point, Modifiers::none());
    settle(fixture, cx);
}

fn chip(index: usize) -> &'static str {
    Box::leak(tag_list::chip_selector(index).into_boxed_str())
}

fn is_open(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> bool {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery
                .search()
                .read(cx)
                .tag_list()
                .read(cx)
                .modal()
                .read(cx)
                .is_open()
        })
        .unwrap()
}

fn mode(
    window: &WindowHandle<ShellView>,
    tag: &str,
    cx: &mut VisualTestContext,
) -> Option<TagSelectionMode> {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let runtime = gallery.search().read(cx).runtime().clone();
            runtime.read(cx).model().tag_list().selections().mode(tag)
        })
        .unwrap()
}

/// Which of the filter and the launcher has the focus.
fn focus(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> (bool, bool) {
    window
        .update(cx, |shell, window, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            (
                list.input().focus_handle(cx).is_focused(window),
                list.launcher_focus().is_focused(window),
            )
        })
        .unwrap()
}

#[gpui::test]
fn the_launcher_opens_the_list_with_the_focus_in_the_filter(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    assert!(cx.debug_bounds(tag_list::LIST_SELECTOR).is_none());

    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    assert!(is_open(&window, &mut cx));
    assert!(cx.debug_bounds(tag_list::LIST_SELECTOR).is_some());
    assert!(cx.debug_bounds(chip(2)).is_some());
    assert!(cx.debug_bounds(chip(3)).is_none());
    assert_eq!(focus(&window, &mut cx), (true, false));
    assert!(fixture.backend.calls().iter().any(|call| matches!(
        call,
        Call::ListTags { query, offset: 0, limit: 100 } if query.is_empty()
    )));
}

#[gpui::test]
fn clicks_choose_tags_and_apply_searches_closes_and_restores_the_focus(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);

    click(&fixture, chip(0), &mut cx);
    assert_eq!(mode(&window, "camera", &mut cx), None, "a click waits");
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    assert_eq!(
        mode(&window, "camera", &mut cx),
        Some(TagSelectionMode::Include)
    );

    double_click(&fixture, chip(2), &mut cx);
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    assert_eq!(
        mode(&window, "cat", &mut cx),
        Some(TagSelectionMode::Exclude)
    );

    click(&fixture, tag_list::APPLY_ID, &mut cx);
    let query = fixture.last_query();
    assert_eq!(
        (query.tags_and, query.tags_not),
        (vec!["camera".to_owned()], vec!["cat".to_owned()])
    );
    assert!(!is_open(&window, &mut cx));
    settle(&fixture, &mut cx);
    assert_eq!(focus(&window, &mut cx), (false, true));
    let filter = window
        .update(&mut cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery.search().read(cx).field_text(cx)
        })
        .unwrap();
    assert_eq!(filter, "camera -cat");
}

#[gpui::test]
fn escape_closes_the_list_and_the_launcher_gets_the_focus_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera"]);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    cx.simulate_input("cam");
    settle(&fixture, &mut cx);
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!is_open(&window, &mut cx));
    assert_eq!(focus(&window, &mut cx), (false, true));

    // Opened again, the filter is empty.
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    let text = window
        .update(&mut cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            list.input().read(cx).text().to_owned()
        })
        .unwrap();
    assert_eq!(text, "");
}

/// The tag buttons' keys follow the rule of `text_input`: each binding is in the
/// buttons' context, and a key that types a character (Shift+Space) is bound with
/// `outside_text_input`, so it would not fire with a text field on the focus path.
#[test]
fn the_tag_button_keys_stay_out_of_text_fields() {
    let chip = KeyContext::parse(tag_list::CHIP_KEY_CONTEXT).unwrap();
    let field = KeyContext::parse(text_input::KEY_CONTEXT).unwrap();
    let bindings = tag_list::key_bindings();
    for key in ["shift-enter", "shift-space"] {
        let typed = [Keystroke::parse(key).unwrap()];
        let binding = bindings
            .iter()
            .find(|binding| binding.match_keystrokes(&typed) == Some(false))
            .unwrap_or_else(|| panic!("no binding for {key}"));
        let predicate = binding.predicate().expect("a context");
        // `depth_of` is how dispatch matches a binding against the focus path.
        assert!(
            predicate.depth_of(std::slice::from_ref(&chip)).is_some(),
            "{key} on a tag button"
        );
        assert_eq!(
            predicate.depth_of(&[chip.clone(), field.clone()]).is_some(),
            !types_a_character(key),
            "{key} with a text field on the focus path"
        );
    }
    assert_eq!(bindings.len(), 2);
}

#[gpui::test]
fn shift_enter_on_a_tag_excludes_it_and_keeps_its_focus(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["cherry"]);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    cx.simulate_keystrokes("shift-enter");
    settle(&fixture, &mut cx);
    assert_eq!(
        mode(&window, "cherry", &mut cx),
        Some(TagSelectionMode::Exclude)
    );
    let focused = window
        .update(&mut cx, |shell, window, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            list.chip_focus("cherry")
                .is_some_and(|handle| handle.is_focused(window))
        })
        .unwrap();
    assert!(focused);
    cx.simulate_keystrokes("shift-space");
    settle(&fixture, &mut cx);
    assert_eq!(
        mode(&window, "cherry", &mut cx),
        Some(TagSelectionMode::Include)
    );
}

#[gpui::test]
fn the_comparison_scenario_starts_with_the_list_open_and_two_tags_chosen(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window_started(
                profile::E2E,
                fixture.parts(),
                ShellStart {
                    tag_list: Some(media_tagger_client::scenario::TAG_LIST_MODAL),
                    ..ShellStart::default()
                },
                cx,
            )
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    settle(&fixture, &mut cx);
    assert!(is_open(&window, &mut cx));
    assert!(cx.debug_bounds(chip(2)).is_some());
    assert_eq!(
        mode(&window, "camera", &mut cx),
        Some(TagSelectionMode::Include)
    );
    assert_eq!(
        mode(&window, "cat", &mut cx),
        Some(TagSelectionMode::Exclude)
    );
    assert_eq!(mode(&window, "car", &mut cx), None);
    // The Tauri steps end with a double click on cat, which takes the focus from the
    // filter; a mouse focus draws no ring.
    assert_eq!(focus(&window, &mut cx), (false, false));
    let cat = window
        .update(&mut cx, |shell, window, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            list.chip_focus("cat")
                .is_some_and(|handle| handle.is_focused(window))
        })
        .unwrap();
    assert!(cat, "the button of cat has the focus");
    assert!(!cx.update(|window, _| window.last_input_was_keyboard()));
}

// Behaviour tests added from the specification (TagListModal.test.tsx and the
// acceptance criteria of E13) beyond the implementer's.

impl Fixture {
    /// A library of `tags` whose `list_tags` filters by the query and answers at most
    /// `page` tags from the offset, as the core does with its limit.
    fn paged(tags: Vec<String>, page: usize) -> Self {
        let fixture = Self::new(&[]);
        fixture.backend.on_list_tags(move |query, offset, limit| {
            let needle = query.trim().to_lowercase();
            let matching: Vec<&String> = tags
                .iter()
                .filter(|tag| tag.to_lowercase().contains(&needle))
                .collect();
            let start = usize::try_from(offset).unwrap_or(0).min(matching.len());
            let count = page.min(usize::try_from(limit).unwrap_or(0));
            Ok(TagListPage::of_names(
                matching
                    .iter()
                    .skip(start)
                    .take(count)
                    .map(|tag| (*tag).clone())
                    .collect::<Vec<String>>(),
                matching.len() as i64,
            ))
        });
        fixture
    }

    /// The offsets of the `list_tags` calls of the tag list (the library's own
    /// vocabulary load asks with a limit other than 100).
    fn page_offsets(&self) -> Vec<i64> {
        self.backend
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::ListTags {
                    offset, limit: 100, ..
                } => Some(offset),
                _ => None,
            })
            .collect()
    }
}

fn model_applying(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> bool {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let runtime = gallery.search().read(cx).runtime().clone();
            runtime.read(cx).model().tag_list().applying()
        })
        .unwrap()
}

fn shown(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> Vec<String> {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let runtime = gallery.search().read(cx).runtime().clone();
            runtime.read(cx).model().tag_list().page().items.clone()
        })
        .unwrap()
}

fn filter_disabled(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> bool {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            list.input().read(cx).is_disabled()
        })
        .unwrap()
}

fn list_scroll_top(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> f32 {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            -f32::from(list.scroll_handle().offset().y)
        })
        .unwrap()
}

/// A click whose work stays queued on the executor: only the UI thread runs.
fn click_without_backend(selector: &'static str, cx: &mut VisualTestContext) {
    let point = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    cx.simulate_click(point, Modifiers::none());
    cx.run_until_parked();
}

/// Acceptance "focus returns to the trigger after closing the modal" for the Cancel
/// button and the close button of the header (`onClose` of both).
#[gpui::test]
fn cancel_and_the_close_button_give_the_launcher_the_focus_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    for closer in [tag_list::CANCEL_ID, tag_list::CLOSE_ID] {
        click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
        assert!(is_open(&window, &mut cx), "{closer}");
        assert_eq!(focus(&window, &mut cx), (true, false), "{closer}");
        double_click(&fixture, chip(1), &mut cx);
        click(&fixture, closer, &mut cx);
        assert!(!is_open(&window, &mut cx), "{closer}");
        // Gone once the dialog has faded out.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        settle(&fixture, &mut cx);
        assert!(
            cx.debug_bounds(tag_list::LIST_SELECTOR).is_none(),
            "{closer}"
        );
        assert_eq!(focus(&window, &mut cx), (false, true), "{closer}");
        assert_eq!(
            mode(&window, "cat", &mut cx),
            None,
            "closing forgets the choices ({closer})"
        );
    }
    assert!(
        fixture
            .backend
            .calls()
            .iter()
            .all(|call| !matches!(call, Call::StartAssetQuery { request } if !request.tags_not.is_empty())),
        "closing searches nothing"
    );
}

/// TagListModal "keeps the modal open when applying the search fails", in the window:
/// while Apply runs, Escape and Cancel do not close the list and the filter is
/// disabled; a failed query leaves the list open with its choices and the controls
/// enabled again.
#[gpui::test]
fn while_apply_runs_the_list_stays_and_a_failed_search_keeps_the_choices(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["Alpha"]);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    double_click(&fixture, chip(0), &mut cx);
    assert_eq!(
        mode(&window, "Alpha", &mut cx),
        Some(TagSelectionMode::Exclude)
    );
    fixture.backend.on_start_asset_query(|_| {
        Err(media_tagger_client::backend::BackendError::rejected(
            "save failed",
        ))
    });

    click_without_backend(tag_list::APPLY_ID, &mut cx);
    assert!(model_applying(&window, &mut cx));
    assert!(filter_disabled(&window, &mut cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(
        is_open(&window, &mut cx),
        "Escape is refused while applying"
    );
    click_without_backend(tag_list::CANCEL_ID, &mut cx);
    assert!(
        is_open(&window, &mut cx),
        "Cancel is refused while applying"
    );

    settle(&fixture, &mut cx);
    assert!(is_open(&window, &mut cx));
    assert!(!model_applying(&window, &mut cx));
    assert!(!filter_disabled(&window, &mut cx));
    assert_eq!(
        mode(&window, "Alpha", &mut cx),
        Some(TagSelectionMode::Exclude)
    );
    assert!(cx.debug_bounds(chip(0)).is_some());

    click(&fixture, tag_list::CANCEL_ID, &mut cx);
    assert!(!is_open(&window, &mut cx));
    assert_eq!(focus(&window, &mut cx), (false, true));
}

/// TagListModal "applies literal constructor/__proto__ through keyboard selection":
/// Tab reaches the tags in order, Shift+Enter excludes each, and Apply searches for
/// both literal names.
#[gpui::test]
fn shift_enter_excludes_literal_names_and_apply_searches_for_them(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["__proto__", "constructor"]);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    for _ in 0..2 {
        cx.simulate_keystrokes("tab");
        settle(&fixture, &mut cx);
        cx.simulate_keystrokes("shift-enter");
        settle(&fixture, &mut cx);
    }
    for name in ["__proto__", "constructor"] {
        assert_eq!(
            mode(&window, name, &mut cx),
            Some(TagSelectionMode::Exclude),
            "{name}"
        );
    }
    click(&fixture, tag_list::APPLY_ID, &mut cx);
    assert!(!is_open(&window, &mut cx));
    let mut excluded = fixture.last_query().tags_not;
    excluded.sort();
    assert_eq!(excluded, ["__proto__", "constructor"]);
    let filter = window
        .update(&mut cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery.search().read(cx).field_text(cx)
        })
        .unwrap();
    assert_eq!(filter, "-__proto__ -constructor");
}

/// createTagList's automatic pagination in the window: a list whose content fits loads
/// its next pages on its own, from the measurement the view reports after layout, until
/// every tag is shown.
#[gpui::test]
fn a_list_that_fits_loads_its_next_pages_on_its_own(cx: &mut TestAppContext) {
    let tags: Vec<String> = (1..=9).map(|index| format!("tag-{index}")).collect();
    let fixture = Fixture::paged(tags.clone(), 3);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    for _ in 0..6 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(fixture.page_offsets(), [0, 3, 6]);
    assert_eq!(shown(&window, &mut cx), tags);
    assert!(cx.debug_bounds(chip(8)).is_some());
    assert!(cx.debug_bounds(tag_list::LOADING_MORE_SELECTOR).is_none());
}

/// TagListModal "loads the next page on scroll and merges it without duplicates" in the
/// window: a list taller than the dialog loads nothing on its own; scrolling it to its
/// end asks for the page at the end of the shown tags; a new filter starts over at the
/// top of the list.
#[gpui::test]
fn scrolling_to_the_end_loads_the_next_page_and_a_new_filter_scrolls_back(cx: &mut TestAppContext) {
    let tags: Vec<String> = (0..250)
        .map(|index| format!("synthetic-tag-number-{index:03}-with-a-longer-name"))
        .collect();
    let fixture = Fixture::paged(tags, 100);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(
        fixture.page_offsets(),
        [0],
        "a list taller than the dialog waits for a scroll"
    );
    assert_eq!(shown(&window, &mut cx).len(), 100);

    let list = cx
        .debug_bounds(tag_list::LIST_SELECTOR)
        .expect("the list is drawn");
    cx.simulate_event(ScrollEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-20_000.0))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert!(list_scroll_top(&window, &mut cx) > 0.0);
    assert_eq!(fixture.page_offsets(), [0, 100]);
    let items = shown(&window, &mut cx);
    assert_eq!(items.len(), 200);
    assert_eq!(
        label_builds(&window, &mut cx),
        200,
        "a next page labels only its own tags"
    );
    let mut unique = items.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 200);

    cx.simulate_input("number-1");
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(fixture.page_offsets().last(), Some(&0));
    assert_eq!(
        list_scroll_top(&window, &mut cx),
        0.0,
        "the list starts over at the top"
    );
    assert!(shown(&window, &mut cx)
        .iter()
        .all(|tag| tag.contains("number-1")));
}

fn label_builds(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> u64 {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery.search().read(cx).tag_list().read(cx).label_builds()
        })
        .unwrap()
}

fn model_scroll_top(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> Option<f32> {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let runtime = gallery.search().read(cx).runtime().clone();
            runtime
                .read(cx)
                .model()
                .tag_list()
                .metrics()
                .map(|metrics| metrics.scroll_top)
        })
        .unwrap()
}

/// Review finding r1-perf-1: the buttons' states and labels are worked out once per
/// page and again only for the tag whose choice changed; a scroll in the middle of a
/// long list works out none and reports nothing to the runtime (no second render).
#[gpui::test]
fn a_scroll_in_the_middle_of_the_list_works_out_no_labels_and_reports_nothing(
    cx: &mut TestAppContext,
) {
    let tags: Vec<String> = (0..100)
        .map(|index| format!("synthetic-tag-number-{index:03}-with-a-longer-name"))
        .collect();
    let fixture = Fixture::paged(tags, 100);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(
        label_builds(&window, &mut cx),
        100,
        "once per tag of the page"
    );
    assert_eq!(model_scroll_top(&window, &mut cx), Some(0.0));

    click(&fixture, chip(0), &mut cx);
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    assert_eq!(
        mode(
            &window,
            "synthetic-tag-number-000-with-a-longer-name",
            &mut cx
        ),
        Some(TagSelectionMode::Include)
    );
    assert_eq!(
        label_builds(&window, &mut cx),
        101,
        "a choice relabels only its own tag"
    );

    let list = cx
        .debug_bounds(tag_list::LIST_SELECTOR)
        .expect("the list is drawn");
    cx.simulate_event(ScrollEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-40.0))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    settle(&fixture, &mut cx);
    assert!(list_scroll_top(&window, &mut cx) > 0.0);
    assert_eq!(fixture.page_offsets(), [0], "far from the end");
    assert_eq!(
        model_scroll_top(&window, &mut cx),
        Some(0.0),
        "a scroll in the middle goes no further than the view"
    );
    assert_eq!(
        label_builds(&window, &mut cx),
        101,
        "scrolling relabels nothing"
    );
}

fn focused_chip_index(
    window: &WindowHandle<ShellView>,
    tags: &[String],
    cx: &mut VisualTestContext,
) -> Option<usize> {
    window
        .update(cx, |shell, window, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            tags.iter().position(|tag| {
                list.chip_focus(tag)
                    .is_some_and(|handle| handle.is_focused(window))
            })
        })
        .unwrap()
}

/// The tag list by keyboard alone, as the browser gives the Solid list: Tab to a button
/// below the list's edge scrolls it into view, and Page Down, End, Home and the arrows
/// on a tag scroll the list; reaching its end loads the next page.
#[gpui::test]
fn the_keyboard_reaches_every_tag_by_focus_and_scroll_keys(cx: &mut TestAppContext) {
    let tags: Vec<String> = (0..250)
        .map(|index| format!("synthetic-tag-number-{index:03}-with-a-longer-name"))
        .collect();
    let fixture = Fixture::paged(tags.clone(), 100);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(fixture.page_offsets(), [0]);

    let mut scrolled = false;
    for step in 0..40 {
        cx.simulate_keystrokes("tab");
        settle(&fixture, &mut cx);
        let index = focused_chip_index(&window, &tags, &mut cx).expect("a tag has the focus");
        assert_eq!(index, step, "Tab reaches the tags in order");
        let list = cx
            .debug_bounds(tag_list::LIST_SELECTOR)
            .expect("the list is drawn");
        let chip = cx.debug_bounds(chip(index)).expect("the tag is drawn");
        assert!(
            chip.top() >= list.top() && chip.bottom() <= list.bottom(),
            "tag {index} is in view"
        );
        scrolled |= list_scroll_top(&window, &mut cx) > 0.0;
    }
    assert!(scrolled, "the focus moved past the first screen of tags");
    let focused = focused_chip_index(&window, &tags, &mut cx);

    let before = list_scroll_top(&window, &mut cx);
    cx.simulate_keystrokes("pagedown");
    settle(&fixture, &mut cx);
    let paged = list_scroll_top(&window, &mut cx);
    assert!(paged > before, "Page Down scrolls the list");
    cx.simulate_keystrokes("up");
    settle(&fixture, &mut cx);
    assert!(list_scroll_top(&window, &mut cx) < paged, "Up scrolls back");
    assert_eq!(
        focused_chip_index(&window, &tags, &mut cx),
        focused,
        "the keys move the list, not the focus"
    );

    cx.simulate_keystrokes("end");
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(
        fixture.page_offsets(),
        [0, 100],
        "the end of the list loads the next page"
    );
    cx.simulate_keystrokes("home");
    settle(&fixture, &mut cx);
    assert_eq!(list_scroll_top(&window, &mut cx), 0.0);
    assert!(is_open(&window, &mut cx));
}

/// Synthetic tag names of mixed lengths, as a real vocabulary has.
fn synthetic_vocabulary(count: usize) -> Vec<String> {
    const WORDS: [&str; 8] = [
        "sky",
        "portrait",
        "landscape-evening",
        "macro",
        "black-and-white-film",
        "street",
        "architecture-detail",
        "pet",
    ];
    (0..count)
        .map(|index| format!("{}-{index:05}", WORDS[index % WORDS.len()]))
        .collect()
}

/// The bounds of the list of tags, from its scroll state: a release build, which the
/// measurement runs in, records no debug selector.
fn list_bounds(
    window: &WindowHandle<ShellView>,
    cx: &mut VisualTestContext,
) -> gpui::Bounds<gpui::Pixels> {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            list.scroll_handle().bounds()
        })
        .unwrap()
}

/// Scrolls the list of tags by `delta` pixels (a negative delta scrolls down).
fn wheel_list(window: &WindowHandle<ShellView>, delta: f32, cx: &mut VisualTestContext) {
    let list = list_bounds(window, cx);
    assert!(list.size.height > px(0.0), "the list is drawn");
    cx.simulate_event(ScrollEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(delta))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
}

/// What the last frame showed of the list's overlay scrollbar.
fn list_bar(
    window: &WindowHandle<ShellView>,
    cx: &mut VisualTestContext,
) -> Option<media_tagger_gpui::ui::scrollbar::BarFrame> {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            list.scrollbar().frame()
        })
        .unwrap()
}

/// The list's content height and how far it can be scrolled.
fn list_extent(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> (f32, f32) {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            let scroll = list.scroll_handle();
            let max = f32::from(scroll.max_offset().y);
            (f32::from(scroll.bounds().size.height) + max, max)
        })
        .unwrap()
}

#[gpui::test]
fn the_bar_shows_the_whole_list_and_a_press_at_its_end_loads_the_next_page(
    cx: &mut TestAppContext,
) {
    use media_tagger_client::controls::scrollbar::{
        OVERLAY_APPEAR, OVERLAY_FADE, OVERLAY_HOLD, OVERLAY_MIN_THUMB, OVERLAY_TRACK_INSET,
    };

    let tags: Vec<String> = (0..250)
        .map(|index| format!("synthetic-tag-number-{index:03}-with-a-longer-name"))
        .collect();
    let fixture = Fixture::paged(tags, 100);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(fixture.page_offsets(), [0]);
    assert_eq!(focus(&window, &mut cx), (true, false));

    // At rest nothing of the bar is drawn. Its thumb stands for every loaded row, not
    // only for the rows the frame drew.
    let rest = list_bar(&window, &mut cx).expect("the list scrolls");
    assert_eq!(rest.opacity, 0.0);
    let (content, max) = list_extent(&window, &mut cx);
    let viewport = f32::from(rest.viewport.size.height);
    assert!(
        drawn_chips(&window, &mut cx) < 100,
        "only the rows in view are drawn"
    );
    let track = viewport - 2.0 * OVERLAY_TRACK_INSET;
    let thumb = (track * viewport / content).max(OVERLAY_MIN_THUMB);
    assert!(
        (f32::from(rest.thumb.size.height) - thumb).abs() < 0.01,
        "{rest:?}"
    );

    // The wheel shows it; it rests and fades.
    wheel_list(&window, -40.0, &mut cx);
    settle(&fixture, &mut cx);
    cx.executor().advance_clock(OVERLAY_APPEAR);
    settle(&fixture, &mut cx);
    let shown_bar = list_bar(&window, &mut cx).expect("the list scrolls");
    assert_eq!(shown_bar.opacity, 1.0);
    assert_eq!(list_scroll_top(&window, &mut cx), 40.0);
    assert_eq!(
        fixture.page_offsets(),
        [0],
        "far from the end: no page is asked for"
    );
    cx.executor().advance_clock(OVERLAY_HOLD + OVERLAY_FADE);
    settle(&fixture, &mut cx);
    cx.executor().advance_clock(Duration::from_millis(1));
    settle(&fixture, &mut cx);
    assert_eq!(list_bar(&window, &mut cx).expect("the list").opacity, 0.0);

    // A press at the end of the track jumps to the end of what is loaded, the list
    // reports where it is, and the next page loads. The filter keeps the focus.
    let end = point(
        shown_bar.zone.center().x,
        shown_bar.viewport.bottom() - px(1.0),
    );
    cx.simulate_mouse_move(end, None, Modifiers::none());
    cx.simulate_click(end, Modifiers::none());
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert!(list_scroll_top(&window, &mut cx) >= max);
    assert_eq!(fixture.page_offsets(), [0, 100]);
    assert_eq!(shown(&window, &mut cx).len(), 200);
    assert_eq!(focus(&window, &mut cx), (true, false));
    assert!(is_open(&window, &mut cx));
    // The longer list has a shorter thumb, further up.
    let longer = list_bar(&window, &mut cx).expect("the list scrolls");
    assert!(longer.thumb.size.height <= shown_bar.thumb.size.height);
    assert!(longer.thumb.bottom() < longer.track.bottom());
}

fn drawn_chips(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> usize {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery.search().read(cx).tag_list().read(cx).drawn_chips()
        })
        .unwrap()
}

/// Review findings r2-perf-1, r4-gpui-3 and r6-gpui-1: a frame builds the buttons of
/// the rows near the visible part of the list only, so their number does not grow with
/// the loaded tags; scrolling draws the rows it reaches, the last tag included.
#[gpui::test]
fn a_frame_draws_the_rows_in_view_whatever_the_number_of_loaded_tags(cx: &mut TestAppContext) {
    // Four pages of 100 load far more rows than a frame draws, so the bound below shows
    // as well as with more pages; each page costs a scroll and three settles.
    let tags = synthetic_vocabulary(400);
    let fixture = Fixture::paged(tags.clone(), 100);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(shown(&window, &mut cx).len(), 100);
    let first_page = drawn_chips(&window, &mut cx);
    assert!(
        first_page > 0 && first_page < 100,
        "{first_page} of 100 tags drawn"
    );

    while shown(&window, &mut cx).len() < tags.len() {
        let before = fixture.page_offsets().len();
        wheel_list(&window, -1_000_000.0, &mut cx);
        for _ in 0..3 {
            settle(&fixture, &mut cx);
        }
        assert!(fixture.page_offsets().len() > before, "a page loads");
    }
    wheel_list(&window, -1_000_000.0, &mut cx);
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(chip(399)).is_some(),
        "the end of the list is drawn"
    );
    assert!(cx.debug_bounds(chip(0)).is_none());
    let at_the_end = drawn_chips(&window, &mut cx);
    assert!(at_the_end < 100, "{at_the_end} of 400 tags drawn");

    wheel_list(&window, 1_000_000.0, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(list_scroll_top(&window, &mut cx), 0.0);
    assert!(cx.debug_bounds(chip(0)).is_some());
    assert!(cx.debug_bounds(chip(399)).is_none());
    assert_eq!(
        drawn_chips(&window, &mut cx),
        first_page,
        "the top of 400 loaded tags draws what the top of 100 did"
    );

    // Hovering and clicking a drawn tag still work.
    let point = cx.debug_bounds(chip(1)).expect("tag 1 is drawn").center();
    cx.simulate_mouse_move(point, None, Modifiers::none());
    cx.simulate_click(point, Modifiers::none());
    settle(&fixture, &mut cx);
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    assert_eq!(
        mode(&window, &tags[1], &mut cx),
        Some(TagSelectionMode::Include)
    );
}

/// The rows the view packs are the rows flex-wrap makes (`flex flex-wrap gap-1.5`):
/// every drawn button stays inside the list, buttons of a row are one gap apart, a
/// button starts a new row only when it would not fit after the last one, rows are one
/// gap apart, and a tag wider than the list takes a taller row of its own.
#[gpui::test]
fn the_drawn_rows_are_the_rows_of_flex_wrap(cx: &mut TestAppContext) {
    let mut tags = synthetic_vocabulary(60);
    tags[7] = format!("long-{}", "x".repeat(150));
    let fixture = Fixture::paged(tags.clone(), 100);
    let (_window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    let list = cx
        .debug_bounds(tag_list::LIST_SELECTOR)
        .expect("the list is drawn");
    let padding = px(media_tagger_client::search::tag_list::layout::dialog::LIST_PADDING);
    let gap = px(media_tagger_client::search::tag_list::layout::chip::GAP);
    let (left, right) = (list.left() + padding, list.right() - padding);
    let drawn: Vec<_> = (0..tags.len())
        .map_while(|index| cx.debug_bounds(chip(index)))
        .collect();
    assert!(drawn.len() > 12, "{} tags drawn", drawn.len());
    let one_line = drawn[0].size.height;
    let long = drawn[7];
    assert_eq!(
        (long.left(), long.right()),
        (left, right),
        "as wide as the list"
    );
    assert!(long.size.height > one_line, "a long tag wraps");
    for pair in drawn.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        assert!(
            after.left() >= left && after.right() <= right,
            "inside the list"
        );
        if after.top() == before.top() {
            assert_eq!(after.left(), before.right() + gap, "one gap apart in a row");
        } else {
            assert_eq!(after.left(), left, "a row starts at the left edge");
            assert!(
                before.right() + gap + after.size.width > right,
                "a button wraps only when it does not fit"
            );
            assert_eq!(after.top(), before.bottom() + gap, "rows are one gap apart");
        }
    }
}

// ---------------------------------------------------------------------------
// Epic E19: keyboard and focus review, and parity of the dialog's filter.
// ---------------------------------------------------------------------------

/// What has the focus: the launcher, the dialog's filter, one of its tag buttons, or
/// something else of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Launcher,
    Filter,
    Chip,
    Other,
}

fn stop(window: &WindowHandle<ShellView>, tags: &[&str], cx: &mut VisualTestContext) -> Stop {
    window
        .update(cx, |shell, window, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            if list.launcher_focus().is_focused(window) {
                Stop::Launcher
            } else if list.input().focus_handle(cx).is_focused(window) {
                Stop::Filter
            } else if tags.iter().any(|tag| {
                list.chip_focus(tag)
                    .is_some_and(|focus| focus.is_focused(window))
            }) {
                Stop::Chip
            } else {
                Stop::Other
            }
        })
        .unwrap()
}

fn phase(
    window: &WindowHandle<ShellView>,
    cx: &mut VisualTestContext,
) -> media_tagger_client::overlay::Phase {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            gallery
                .search()
                .read(cx)
                .tag_list()
                .read(cx)
                .modal()
                .read(cx)
                .phase()
        })
        .unwrap()
}

/// `inert` on the closing `UiModal` content, for Tab in the real window: while the tag
/// list fades out after Escape, a whole round of Tab and of Shift+Tab from the launcher
/// passes over the dialog's filter and tag buttons and comes back to the launcher.
#[gpui::test]
fn tab_passes_over_the_tag_list_while_it_fades_out(cx: &mut TestAppContext) {
    use media_tagger_client::overlay::Phase;

    let tags = ["camera", "car", "cat"];
    let fixture = Fixture::new(&tags);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    assert_eq!(stop(&window, &tags, &mut cx), Stop::Filter);
    // Open, Tab reaches the tag buttons of the dialog.
    cx.simulate_keystrokes("tab");
    settle(&fixture, &mut cx);
    assert_eq!(stop(&window, &tags, &mut cx), Stop::Chip);

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(!is_open(&window, &mut cx));
    assert_eq!(phase(&window, &mut cx), Phase::Closing, "still fading out");
    assert_eq!(stop(&window, &tags, &mut cx), Stop::Launcher);

    for keystroke in ["tab", "shift-tab"] {
        let mut round = Vec::new();
        for _ in 0..200 {
            cx.simulate_keystrokes(keystroke);
            cx.run_until_parked();
            let at = stop(&window, &tags, &mut cx);
            round.push(at);
            if at == Stop::Launcher {
                break;
            }
        }
        assert_eq!(
            round.last(),
            Some(&Stop::Launcher),
            "{keystroke}: the round comes back to the launcher: {round:?}"
        );
        assert!(
            round
                .iter()
                .all(|at| !matches!(at, Stop::Filter | Stop::Chip)),
            "{keystroke}: no stop of the fading dialog: {round:?}"
        );
        assert_eq!(phase(&window, &mut cx), Phase::Closing);
    }
}

/// The filter of `TagListModal`: `border px-3 py-2.5 text-sm`, one `body-sm` line (13 px
/// on 18 px, design v2), 10 px above and below it and the border: 40 px. The field is
/// drawn in the deferred dialog, and its text sits in the middle of it in the dialog's
/// line height, not in the window's default 26 px.
#[gpui::test]
fn the_filter_is_one_small_line_high_with_its_text_in_the_middle(cx: &mut TestAppContext) {
    use media_tagger_client::theme::TYPOGRAPHY;

    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    cx.simulate_input("ca");
    settle(&fixture, &mut cx);

    let expected_height = media_tagger_client::search::tag_list::layout::dialog::INPUT_HEIGHT;
    let field = cx
        .debug_bounds(tag_list::FILTER_SELECTOR)
        .expect("the filter");
    let height = f32::from(field.size.height);
    assert!(
        (height - expected_height).abs() <= 0.5,
        "the field is {height} px high"
    );

    let (text, line_height) = window
        .update(&mut cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            let input = list.input().read(cx);
            (input.text_bounds(), input.painted_line_height())
        })
        .unwrap();
    let text = text.expect("the line was drawn");
    let line_height = f32::from(line_height.expect("the line was drawn"));
    assert!(
        (line_height - TYPOGRAPHY.body_sm.line_height_px()).abs() <= 0.5,
        "the line is {line_height} px high, the dialog's `body-sm` line"
    );
    let field_top = f32::from(field.top());
    let above = f32::from(text.top()) - field_top;
    let below = f32::from(field.bottom() - text.bottom());
    assert!((above - below).abs() <= 1.0, "{above} {below}");
}

/// Rests the pointer on `selector` for the delay of a tooltip and says whether the
/// tooltip that shows then has `text`.
fn tooltip_on(selector: &str, text: &str, fixture: &Fixture, cx: &mut VisualTestContext) -> bool {
    use media_tagger_gpui::ui::tooltip::tooltip_selector;
    let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    let at = cx
        .debug_bounds(leak(selector.to_owned()))
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    // Off the window first: the tooltip before goes and this one starts anew.
    let outside = gpui::point(gpui::px(-10.0), gpui::px(-10.0));
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    settle(fixture, cx);
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.executor()
        .advance_clock(media_tagger_client::controls::TOOLTIP_SHOW_DELAY);
    settle(fixture, cx);
    cx.debug_bounds(leak(tooltip_selector(text))).is_some()
}

/// `title` of `TagListChipList` (the tag with its state) and of the close button of
/// `TagListModal`.
#[gpui::test]
fn a_tag_button_shows_its_tag_and_state_as_its_tooltip(cx: &mut TestAppContext) {
    use media_tagger_client::i18n::{I18n, Params};

    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    click(&fixture, tag_list::LAUNCHER_ID, &mut cx);
    let en = I18n::new(Language::En);
    let title = |tag: &str, state: &str| {
        en.t_with(
            "tagList.tagButtonTitle",
            &Params::new().with("tag", tag).with("state", en.t(state)),
        )
    };
    assert_eq!(
        title("camera", "tagList.states.inactive"),
        format!("camera ({})", en.t("tagList.states.inactive"))
    );

    assert!(tooltip_on(
        chip(0),
        &title("camera", "tagList.states.inactive"),
        &fixture,
        &mut cx
    ));
    assert!(tooltip_on(
        tag_list::CLOSE_ID,
        &en.t("tagList.closeModal"),
        &fixture,
        &mut cx
    ));

    click(&fixture, chip(0), &mut cx);
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    double_click(&fixture, chip(2), &mut cx);
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    assert_eq!(
        mode(&window, "camera", &mut cx),
        Some(TagSelectionMode::Include)
    );
    assert!(tooltip_on(
        chip(0),
        &title("camera", "tagList.states.included"),
        &fixture,
        &mut cx
    ));
    assert!(tooltip_on(
        chip(2),
        &title("cat", "tagList.states.excluded"),
        &fixture,
        &mut cx
    ));
}

// ---------------------------------------------------------------------------
// Tags v2, stage 10: the list by category.
// ---------------------------------------------------------------------------

impl Fixture {
    /// A library whose tags have the given categories (`(name, category id)`, in name
    /// order); the categories are `(id, name)` in position order, so an id does not say
    /// where its section is. `list_tags` filters, pages and answers every tag with its
    /// definition, as the core does.
    fn categorized(tags: &[(&str, Option<i64>)], categories: &[(i64, &str)], page: usize) -> Self {
        let fixture = Self::new(&[]);
        let tags: Vec<(String, Option<i64>)> = tags
            .iter()
            .map(|(name, category)| ((*name).to_owned(), *category))
            .collect();
        let categories: Vec<TagCategory> = categories
            .iter()
            .zip(0..)
            .map(|((id, name), position)| TagCategory {
                id: *id,
                name: (*name).to_owned(),
                position,
                text_color: None,
                bg_color: None,
            })
            .collect();
        fixture
            .backend
            .on_list_tags(move |query, offset, limit| {
                let needle = query.trim().to_lowercase();
                let matching: Vec<TagInfo> = tags
                    .iter()
                    .zip(1..)
                    .filter(|((name, _), _)| name.to_lowercase().contains(&needle))
                    .map(|((name, category), id)| TagInfo {
                        category_id: *category,
                        ..TagInfo::plain(id, name.clone())
                    })
                    .collect();
                let start = usize::try_from(offset).unwrap_or(0).min(matching.len());
                let count = page.min(usize::try_from(limit).unwrap_or(0));
                Ok(TagListPage {
                    total: matching.len() as i64,
                    items: matching.iter().skip(start).take(count).cloned().collect(),
                })
            })
            .on_list_tag_categories(move || Ok(categories.clone()));
        fixture
    }
}

/// The titles of the section headers and the tags in reading order, as the view holds
/// them.
fn sections(
    window: &WindowHandle<ShellView>,
    cx: &mut VisualTestContext,
) -> (Vec<String>, Vec<String>) {
    window
        .update(cx, |shell, _, cx| {
            let gallery = shell.gallery().expect("the gallery").read(cx);
            let list = gallery.search().read(cx).tag_list().read(cx);
            (
                list.section_titles(cx)
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                list.reading_order()
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
            )
        })
        .unwrap()
}

fn sample_library() -> Fixture {
    // Places come before people although their id is higher.
    Fixture::categorized(
        &[
            ("cat", None),
            ("dana", Some(1)),
            ("dune", Some(2)),
            ("erin", Some(1)),
            ("fog", None),
        ],
        &[(2, "places"), (1, "people")],
        100,
    )
}

fn open_list(fixture: &Fixture, cx: &mut VisualTestContext) {
    click(fixture, tag_list::LAUNCHER_ID, cx);
    for _ in 0..3 {
        settle(fixture, cx);
    }
}

/// The list is sectioned: "Without category" first, then the categories in their
/// position order, each header above its tags, in reading order.
#[gpui::test]
fn the_list_is_sectioned_by_category_with_uncategorized_first(cx: &mut TestAppContext) {
    let fixture = sample_library();
    let (window, mut cx) = open(&fixture, cx);
    open_list(&fixture, &mut cx);
    let (titles, tags) = sections(&window, &mut cx);
    assert_eq!(titles, ["Without category", "places", "people"]);
    assert_eq!(tags, ["cat", "fog", "dune", "dana", "erin"]);

    let mut header = |index: usize| {
        cx.debug_bounds(Box::leak(
            tag_list::section_selector(index).into_boxed_str(),
        ))
        .unwrap_or_else(|| panic!("header {index} is drawn"))
    };
    let (h0, h1, h2) = (header(0), header(1), header(2));
    assert!(
        cx.debug_bounds(Box::leak(tag_list::section_selector(3).into_boxed_str()))
            .is_none(),
        "no header without a section"
    );
    let chips: Vec<_> = (0..5)
        .map(|index| cx.debug_bounds(chip(index)).expect("the tag is drawn"))
        .collect();
    // Top to bottom: header, its tags, the next header.
    assert!(h0.bottom() <= chips[0].top());
    assert!(chips[1].bottom() <= h1.top() && h1.bottom() <= chips[2].top());
    assert!(chips[2].bottom() <= h2.top() && h2.bottom() <= chips[3].top());
    // The tags of a section start on a new row, below the header.
    assert_eq!(chips[2].left(), chips[0].left());
    assert_eq!(chips[3].left(), chips[0].left());
    assert_eq!(
        chips[3].top(),
        chips[4].top(),
        "the tags of a section share a row"
    );
    assert_eq!(chips[0].top(), chips[1].top());
}

/// A library without categories keeps the list as it was: no header.
#[gpui::test]
fn a_list_without_categories_has_no_headers(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);
    open_list(&fixture, &mut cx);
    let (titles, tags) = sections(&window, &mut cx);
    assert!(titles.is_empty());
    assert_eq!(tags, ["camera", "car", "cat"]);
    assert!(cx
        .debug_bounds(Box::leak(tag_list::section_selector(0).into_boxed_str()))
        .is_none());
}

/// Choosing works in every section as before: a click includes, a double click
/// excludes, and Apply builds the same search from the choices of all sections.
#[gpui::test]
fn choosing_and_apply_work_across_sections(cx: &mut TestAppContext) {
    let fixture = sample_library();
    let (window, mut cx) = open(&fixture, cx);
    open_list(&fixture, &mut cx);
    // Reading order: cat, fog, dune, dana, erin.
    click(&fixture, chip(2), &mut cx);
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    double_click(&fixture, chip(4), &mut cx);
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    click(&fixture, chip(0), &mut cx);
    fixture.executor.advance_and_run(SINGLE_CLICK_DELAY);
    settle(&fixture, &mut cx);
    assert_eq!(
        mode(&window, "dune", &mut cx),
        Some(TagSelectionMode::Include)
    );
    assert_eq!(
        mode(&window, "erin", &mut cx),
        Some(TagSelectionMode::Exclude)
    );
    assert_eq!(
        mode(&window, "cat", &mut cx),
        Some(TagSelectionMode::Include)
    );
    assert_eq!(mode(&window, "dana", &mut cx), None);

    click(&fixture, tag_list::APPLY_ID, &mut cx);
    let query = fixture.last_query();
    let mut included = query.tags_and;
    included.sort();
    assert_eq!(included, ["cat", "dune"]);
    assert_eq!(query.tags_not, ["erin"]);
    assert!(!is_open(&window, &mut cx));
}

/// Tab walks the tags in reading order, over the headers and from one section to the
/// next.
#[gpui::test]
fn tab_walks_the_tags_section_by_section(cx: &mut TestAppContext) {
    let fixture = sample_library();
    let (window, mut cx) = open(&fixture, cx);
    open_list(&fixture, &mut cx);
    let (_, tags) = sections(&window, &mut cx);
    for expected in 0..tags.len() {
        cx.simulate_keystrokes("tab");
        settle(&fixture, &mut cx);
        assert_eq!(
            focused_chip_index(&window, &tags, &mut cx),
            Some(expected),
            "Tab {expected}"
        );
    }
    // And back with Shift+Tab, across the headers.
    for expected in (0..tags.len() - 1).rev() {
        cx.simulate_keystrokes("shift-tab");
        settle(&fixture, &mut cx);
        assert_eq!(
            focused_chip_index(&window, &tags, &mut cx),
            Some(expected),
            "Shift+Tab to {expected}"
        );
    }
}

/// A filter keeps the sections of the tags that match and hides the ones left empty.
#[gpui::test]
fn a_filter_keeps_the_sections_and_hides_the_empty_ones(cx: &mut TestAppContext) {
    let fixture = sample_library();
    let (window, mut cx) = open(&fixture, cx);
    open_list(&fixture, &mut cx);
    cx.simulate_input("d");
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    let (titles, tags) = sections(&window, &mut cx);
    assert_eq!(titles, ["places", "people"], "no uncategorized tag has a d");
    assert_eq!(tags, ["dune", "dana"]);
    let first = cx.debug_bounds(chip(0)).expect("a tag is drawn");
    let header = cx
        .debug_bounds(Box::leak(tag_list::section_selector(0).into_boxed_str()))
        .expect("a header is drawn");
    assert!(header.bottom() <= first.top());

    cx.simulate_input("x");
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert!(
        cx.debug_bounds(tag_list::MESSAGE_SELECTOR).is_some(),
        "no tag matches: the list says so"
    );
}

/// A library whose tags are all categorized has headers too, and no section for tags
/// without a category.
#[gpui::test]
fn a_fully_categorized_library_shows_only_its_categories(cx: &mut TestAppContext) {
    let fixture = Fixture::categorized(
        &[("dana", Some(1)), ("dune", Some(2))],
        &[(1, "people"), (2, "places")],
        100,
    );
    let (window, mut cx) = open(&fixture, cx);
    open_list(&fixture, &mut cx);
    let (titles, tags) = sections(&window, &mut cx);
    assert_eq!(titles, ["people", "places"]);
    assert_eq!(tags, ["dana", "dune"]);
}

/// Tags that load above the ones in view (the pages come by name, the sections by
/// category) do not move what the user looks at.
#[gpui::test]
fn tags_that_load_above_the_view_do_not_move_it(cx: &mut TestAppContext) {
    // By name the people (`a-*`) come first; the next page brings uncategorized tags,
    // whose section is above them.
    let names: Vec<(String, Option<i64>)> = (0..120)
        .map(|index| {
            (
                format!("a-synthetic-tag-number-{index:03}-with-a-longer-name"),
                Some(1),
            )
        })
        .chain((0..120).map(|index| {
            (
                format!("b-synthetic-tag-number-{index:03}-with-a-longer-name"),
                None,
            )
        }))
        .collect();
    let tags: Vec<(&str, Option<i64>)> = names
        .iter()
        .map(|(name, category)| (name.as_str(), *category))
        .collect();
    let fixture = Fixture::categorized(&tags, &[(1, "people")], 100);
    let (window, mut cx) = open(&fixture, cx);
    open_list(&fixture, &mut cx);
    assert_eq!(fixture.page_offsets(), [0]);
    let list = cx
        .debug_bounds(tag_list::LIST_SELECTOR)
        .expect("the list is drawn");
    cx.simulate_event(ScrollEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-20_000.0))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
    // Only the UI thread runs: the page the scroll asked for stays queued.
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    // The last tag of the first page is in view, at some place in the list.
    let (_, before) = sections(&window, &mut cx);
    assert_eq!(before.len(), 100);
    let watched = before.last().cloned().expect("a tag");
    let index = before.len() - 1;
    let at = cx
        .debug_bounds(chip(index))
        .expect("the last tag is drawn")
        .top()
        - list.top();
    for _ in 0..3 {
        settle(&fixture, &mut cx);
    }
    assert_eq!(
        fixture.page_offsets(),
        [0, 100],
        "the end loaded the next page"
    );
    let (titles, after) = sections(&window, &mut cx);
    assert_eq!(titles, ["Without category", "people"]);
    let moved = after
        .iter()
        .position(|tag| *tag == watched)
        .expect("the tag is still listed");
    assert!(moved > index, "uncategorized tags came in above it");
    let now = cx
        .debug_bounds(chip(moved))
        .expect("the tag is still in view")
        .top()
        - list.top();
    assert!(
        (now - at).abs() < px(0.5),
        "the tag stayed at {at:?}, now {now:?}"
    );
}

/// Regression: opening the `Tag list` modal must not shift the main search field or
/// `Search` submit button in the docked header behind it (the modal lives in a
/// zero-size absolute wrapper outside `search-field-slot`'s flex flow).
#[gpui::test]
fn opening_tag_list_modal_does_not_shift_search_field_or_submit_button(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&["camera", "car", "cat"]);
    let (window, mut cx) = open(&fixture, cx);

    let field_before = cx
        .debug_bounds(search::FIELD_SELECTOR)
        .expect("search field slot is drawn");
    let submit_before = cx
        .debug_bounds(search::SUBMIT_ID)
        .expect("search submit button is drawn");

    open_list(&fixture, &mut cx);
    assert!(is_open(&window, &mut cx));
    assert!(cx.debug_bounds(tag_list::LIST_SELECTOR).is_some());

    let field_open = cx
        .debug_bounds(search::FIELD_SELECTOR)
        .expect("search field slot stays drawn");
    let submit_open = cx
        .debug_bounds(search::SUBMIT_ID)
        .expect("search submit button stays drawn");

    assert_eq!(
        field_open.origin.x, field_before.origin.x,
        "search field origin.x shifted when Tag list opened ({field_before:?} vs {field_open:?})"
    );
    assert_eq!(
        field_open.size.width, field_before.size.width,
        "search field width changed when Tag list opened ({field_before:?} vs {field_open:?})"
    );
    assert_eq!(
        submit_open.origin.x, submit_before.origin.x,
        "Search button origin.x shifted when Tag list opened ({submit_before:?} vs {submit_open:?})"
    );
    assert_eq!(
        submit_open.size.width, submit_before.size.width,
        "Search button width changed when Tag list opened ({submit_before:?} vs {submit_open:?})"
    );
}

/// Regression: closing the Tag list modal must keep the loaded chips, counts, filter text,
/// and list height frozen throughout its `110ms` exit fade instead of replacing the list
/// with "No tags" and shrinking the dialog on the first closing frame.
#[gpui::test]
fn closing_tag_list_modal_keeps_chips_and_height_frozen_during_exit_fade(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
        "lambda", "mu",
    ]);
    let (window, mut cx) = open(&fixture, cx);

    open_list(&fixture, &mut cx);
    assert!(is_open(&window, &mut cx));
    let list_entity = crate::support::gallery_view(&window, &cx).read_with(&cx, |gallery, cx| {
        gallery.search().read(cx).tag_list().clone()
    });
    let list_open = cx
        .debug_bounds(tag_list::LIST_SELECTOR)
        .expect("tag list body is drawn while open");
    let open_chips = list_entity.read_with(&cx, |view, _| view.drawn_chips());
    assert!(open_chips > 0, "chips are rendered while open");

    // Start closing via Cancel and inspect mid-fade (50ms into the 110ms exit fade).
    let cancel = cx
        .debug_bounds(tag_list::CANCEL_ID)
        .expect("Cancel button")
        .center();
    cx.simulate_click(cancel, Modifiers::none());
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));

    let (modal_open, modal_present) = list_entity.read_with(&cx, |view, cx| {
        let modal = view.modal().read(cx);
        (modal.is_open(), modal.is_present())
    });
    assert!(!modal_open, "modal is closing");
    assert!(modal_present, "modal is still mid-fade at 50ms");
    assert!(
        cx.debug_bounds(tag_list::MESSAGE_SELECTOR).is_none(),
        "closing modal must NOT swap the chip list for a 'No tags' placeholder mid-fade"
    );
    let mid_chips = list_entity.read_with(&cx, |view, _| view.drawn_chips());
    assert_eq!(
        mid_chips, open_chips,
        "all visible chips remain drawn during the exit fade"
    );
    let list_mid = cx
        .debug_bounds(tag_list::LIST_SELECTOR)
        .expect("tag list body remains drawn during exit fade");
    assert_eq!(
        list_mid.size.height, list_open.size.height,
        "tag list height must not shrink while fading out ({list_open:?} vs {list_mid:?})"
    );

    // Finish the 110ms fade-out: the modal unmounts cleanly.
    cx.executor().advance_clock(Duration::from_millis(80));
    settle(&fixture, &mut cx);
    let present_after = list_entity.read_with(&cx, |view, cx| view.modal().read(cx).is_present());
    assert!(!present_after, "modal unmounts once exit fade completes");
}

/// Measurements, built only with the feature `measure` (ignored; they print numbers).
#[cfg(feature = "measure")]
mod measure {
    use super::*;

    use std::time::Instant;

    /// Review findings r2-perf-1, r4-gpui-3 and r6-gpui-1: prints the time of a frame of
    /// the tag list with about 1 000, 5 000 and 20 000 loaded tags, while the wheel scrolls
    /// the list and while the pointer moves over its tags. A frame is the event, the work
    /// it queues, and building, laying out, prepainting and painting the window on the
    /// test platform (no GPU, and text shaped by gpui's `NoopTextSystem`). The pages are
    /// loaded as a user loads them: by scrolling to the end of the list. Run it with
    /// `cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_gpui
    /// --features measure --test gallery tag_list_window::measure::frame_time -- --ignored
    /// --nocapture`.
    #[gpui::test]
    #[ignore = "a measurement; run it on its own with --ignored --nocapture"]
    fn frame_time_while_scrolling_and_hovering_a_long_tag_list(cx: &mut TestAppContext) {
        const FRAMES: usize = 300;
        let fixture = Fixture::paged(synthetic_vocabulary(20_000), 100);
        let (window, mut cx) = open(&fixture, cx);
        open_list(&window, &mut cx);
        for _ in 0..3 {
            settle(&fixture, &mut cx);
        }
        for size in [1_000, 5_000, 20_000] {
            let load_started = Instant::now();
            while shown(&window, &mut cx).len() < size {
                let before = fixture.page_offsets().len();
                wheel_list(&window, -10_000_000.0, &mut cx);
                for _ in 0..3 {
                    settle(&fixture, &mut cx);
                }
                assert!(fixture.page_offsets().len() > before, "a page loads");
            }
            let loading = load_started.elapsed();
            let tags = shown(&window, &mut cx).len();
            wheel_list(&window, 10_000_000.0, &mut cx);
            settle(&fixture, &mut cx);
            assert_eq!(list_scroll_top(&window, &mut cx), 0.0);
            let pages = fixture.page_offsets().len();

            // A redraw with nothing changed.
            let mut idle = Vec::with_capacity(FRAMES);
            for _ in 0..FRAMES {
                let started = Instant::now();
                cx.update(|window, cx| window.draw(cx).clear(cx));
                idle.push(started.elapsed());
            }

            // The wheel: 40 px a frame, down for 50 frames and up again, far from the end.
            let mut scroll = Vec::with_capacity(FRAMES);
            for frame in 0..FRAMES {
                let delta = if (frame / 50) % 2 == 0 { -40.0 } else { 40.0 };
                let started = Instant::now();
                wheel_list(&window, delta, &mut cx);
                fixture.executor.run_all();
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
                scroll.push(started.elapsed());
            }

            // The pointer over the tags: every frame it lands somewhere else in the list, so
            // a tag's hover starts or ends.
            let list = list_bounds(&window, &mut cx);
            let (width, height) = (f32::from(list.size.width), f32::from(list.size.height));
            let mut hover = Vec::with_capacity(FRAMES);
            for frame in 0..FRAMES {
                let position = point(
                    list.left() + px(8.0 + (frame * 37) as f32 % (width - 16.0)),
                    list.top() + px(8.0 + (frame * 13) as f32 % (height - 16.0)),
                );
                let started = Instant::now();
                cx.simulate_mouse_move(position, None, Modifiers::none());
                fixture.executor.run_all();
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
                hover.push(started.elapsed());
            }
            assert_eq!(
                fixture.page_offsets().len(),
                pages,
                "the frames load nothing"
            );
            let drawn = drawn_chips(&window, &mut cx);

            for (name, frames) in [
                ("redraw", &mut idle),
                ("scroll", &mut scroll),
                ("hover", &mut hover),
            ] {
                let (mean, p95, max) = frame_stats(frames);
                println!(
                    "tag list, {tags} tags loaded ({:.1} s to load), {drawn} buttons drawn, {name}: \
                     mean {mean:.2} ms, p95 {p95:.2} ms, max {max:.2} ms over {FRAMES} frames",
                    loading.as_secs_f64(),
                );
            }
        }
    }

    /// Opens the tag list as the launcher does, without its debug selector.
    fn open_list(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) {
        window
            .update(cx, |shell, _, cx| {
                let gallery = shell.gallery().expect("the gallery").read(cx);
                let runtime = gallery.search().read(cx).runtime().clone();
                runtime.update(cx, |runtime, cx| {
                    runtime.send(
                        media_tagger_client::runtime::RuntimeInput::TagList(
                            media_tagger_client::search::tag_list::TagListInput::Open,
                        ),
                        cx,
                    )
                });
            })
            .unwrap();
    }

    /// Mean, p95 and max of `frames`, in milliseconds.
    fn frame_stats(frames: &mut [Duration]) -> (f64, f64, f64) {
        frames.sort_unstable();
        let count = frames.len();
        let total: Duration = frames.iter().sum();
        (
            total.as_secs_f64() * 1_000.0 / count as f64,
            frames[count * 95 / 100].as_secs_f64() * 1_000.0,
            frames[count - 1].as_secs_f64() * 1_000.0,
        )
    }
}
