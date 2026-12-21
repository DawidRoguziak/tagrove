//! The tags page of the settings (plan "tags v2", stage 7; ADR 0080) on GPUI's test
//! platform with the scripted backend and the deterministic executor: the page and its
//! two cards, the virtual list, the filters, the edit modal and what each of its controls
//! asks of the model, the colour pickers inside it, the icon dialog, the keyboard and both
//! themes.

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use gpui::{
    point, px, ClipboardItem, Focusable as _, Image, ImageFormat, Modifiers, MouseButton,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, WindowHandle,
};
use media_tagger_client::{
    backend::{fake::Call, BackendError},
    i18n::Language,
    runtime::RuntimeInput,
    settings::{
        layout::tags as measures,
        tags::{ColorSlot, TagsCommand, TagsInput, TAG_ROW_HEIGHT},
        SettingsSection,
    },
    theme::ThemeName,
};
use media_tagger_core::models::{
    DeleteTagSummary, RenameTagSummary, SetTagMetaTagsSummary, TagCategory, TagCategoryFilter,
    TagCategoryMove, TagDefinitionPage, TagDefinitionRow, TagInfo, TagLinks, TagListPage,
};
use media_tagger_gpui::{
    profile,
    views::{
        settings::{self, CategoryControl},
        shell::ShellView,
        tag_editor::remove_selector,
    },
    window::{init_application, open_main_window},
};

use crate::support::{
    drawn,
    shell_helpers::{settle, Fixture},
    view,
};

/// The synthetic library: tags `tag-<index>` with IDs from 1, the even ones in category
/// 1; tag 5 has an icon; "kit" (900) and "cat" (901) are the meta-tag partners of tags 3
/// and 4.
const TOTAL: usize = 500;
/// Tag 6 has 60 members, "member-000" and on, with IDs from `MEMBER_BASE`.
const MEMBER_BASE: i64 = 1000;
const MEMBER_LAST: i64 = MEMBER_BASE + 59;

fn row_of(id: i64) -> TagDefinitionRow {
    let index = (id - 1) as usize;
    let (name, category_id, icon_version) = match id {
        900 => ("kit".to_owned(), None, None),
        901 => ("cat".to_owned(), None, None),
        MEMBER_BASE..=MEMBER_LAST => (format!("member-{:03}", id - MEMBER_BASE), None, None),
        _ => (
            format!("tag-{index}"),
            index.is_multiple_of(2).then_some(1),
            (id == 5).then_some(3),
        ),
    };
    TagDefinitionRow {
        tag: TagInfo {
            category_id,
            icon_version,
            ..TagInfo::plain(id, name)
        },
        media_count: id * 2,
        meta_tag_count: i64::from(id == 4),
    }
}

fn info(id: i64) -> TagInfo {
    row_of(id).tag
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

struct Tags {
    fixture: Fixture,
    window: WindowHandle<ShellView>,
    cx: VisualTestContext,
    categories: Arc<Mutex<Vec<TagCategory>>>,
}

impl Tags {
    /// The settings on the tags page of a library of [`TOTAL`] tags.
    fn open(theme: ThemeName, cx: &mut TestAppContext) -> Self {
        let fixture = Fixture::empty();
        let categories = Arc::new(Mutex::new(vec![
            category(1, "people", 0),
            category(2, "places", 1),
        ]));
        let listed = categories.clone();
        let created = categories.clone();
        let updated = categories.clone();
        let deleted = categories.clone();
        let moved = categories.clone();
        // Tags created in the test: the list grows by one for each.
        let extra = Arc::new(AtomicUsize::new(0));
        let listed_extra = extra.clone();
        fixture
            .backend
            .on_list_tag_definitions(move |query, filter, offset, limit| {
                let total = TOTAL + listed_extra.load(Ordering::Relaxed);
                let rows: Vec<TagDefinitionRow> = (1..=total as i64)
                    .map(row_of)
                    .filter(|row| row.tag.name.contains(&query))
                    .filter(|row| match filter {
                        TagCategoryFilter::All => true,
                        TagCategoryFilter::Uncategorized => row.tag.category_id.is_none(),
                        TagCategoryFilter::Category(id) => row.tag.category_id == Some(id),
                    })
                    .collect();
                let total = rows.len() as i64;
                Ok(TagDefinitionPage {
                    items: rows
                        .into_iter()
                        .skip(offset as usize)
                        .take(limit as usize)
                        .collect(),
                    total,
                })
            })
            .on_list_tag_categories(move || Ok(listed.lock().unwrap().clone()))
            .on_create_tag_category(move |name, text_color, bg_color| {
                let mut all = created.lock().unwrap();
                let next = TagCategory {
                    id: 10 + all.len() as i64,
                    name,
                    position: all.len() as i64,
                    text_color,
                    bg_color,
                };
                all.push(next.clone());
                Ok(next)
            })
            .on_update_tag_category(move |id, name, text_color, bg_color| {
                let mut all = updated.lock().unwrap();
                let slot = all.iter_mut().find(|category| category.id == id).unwrap();
                slot.name = name;
                slot.text_color = text_color;
                slot.bg_color = bg_color;
                Ok(slot.clone())
            })
            .on_delete_tag_category(move |id| {
                deleted.lock().unwrap().retain(|category| category.id != id);
                Ok(0)
            })
            .on_move_tag_category(move |id, direction| {
                let mut all = moved.lock().unwrap();
                let at = all.iter().position(|category| category.id == id).unwrap();
                let to = match direction {
                    TagCategoryMove::Up => at - 1,
                    TagCategoryMove::Down => at + 1,
                };
                all.swap(at, to);
                for (position, category) in all.iter_mut().enumerate() {
                    category.position = position as i64;
                }
                Ok(all.clone())
            })
            .on_get_tag_definition(|id| Ok(Some(row_of(id))))
            .on_get_tag_links(|id| {
                Ok(TagLinks {
                    meta_tags: if id == 4 { vec![info(901)] } else { Vec::new() },
                    members: match id {
                        3 => vec![info(900)],
                        6 => (MEMBER_BASE..=MEMBER_LAST).map(info).collect(),
                        _ => Vec::new(),
                    },
                })
            })
            .on_get_tag_icons(|_| Ok(Vec::new()))
            .on_create_tag(move |name, category_id| {
                extra.fetch_add(1, Ordering::Relaxed);
                Ok(TagInfo {
                    category_id,
                    ..TagInfo::plain(700, name)
                })
            })
            .on_update_tag_style(|id, text_color, bg_color| {
                Ok(TagInfo {
                    text_color,
                    bg_color,
                    ..info(id)
                })
            })
            .on_set_tag_category(|id, category_id| {
                Ok(TagInfo {
                    category_id,
                    ..info(id)
                })
            })
            .on_set_tag_icon(|id, _| {
                Ok(TagInfo {
                    icon_version: Some(7),
                    ..info(id)
                })
            })
            .on_clear_tag_icon(|id| {
                Ok(TagInfo {
                    icon_version: None,
                    ..info(id)
                })
            })
            .on_set_tag_meta_tags(|id, names| {
                Ok(SetTagMetaTagsSummary {
                    tag: TagInfo {
                        has_links: !names.is_empty(),
                        ..info(id)
                    },
                    meta_tags: names
                        .iter()
                        .enumerate()
                        .map(|(index, name)| TagInfo::plain(800 + index as i64, name.clone()))
                        .collect(),
                    vocabulary_changed: false,
                    revision: 2,
                })
            });
        let window = cx
            .update(|cx| {
                init_application(theme, cx)?;
                open_main_window(profile::E2E, fixture.parts(theme), cx)
            })
            .expect("open the main window");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        settle(&fixture, &mut cx);
        let mut page = Self {
            fixture,
            window,
            cx,
            categories,
        };
        page.send(RuntimeInput::OpenSettings);
        page.click(&settings::nav_link_id(SettingsSection::Tags));
        page
    }

    fn settle(&mut self) {
        settle(&self.fixture, &mut self.cx);
        // A scroll through a handle marks nothing dirty: draw the frame again.
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        // What a layer does one frame later (the dialog's focus) is done.
        self.cx.update(|window, cx| {
            window.simulate_next_frame(cx);
        });
        self.cx.run_until_parked();
    }

    fn send(&mut self, input: RuntimeInput) {
        let runtime = self
            .window
            .read_with(&self.cx, |shell, _| shell.runtime().clone())
            .expect("the window is open");
        runtime.update(&mut self.cx, |runtime, cx| runtime.send(input, cx));
        self.settle();
    }

    fn page(&self) -> gpui::Entity<settings::SettingsView> {
        view(&self.window, &self.cx)
    }

    fn bounds(&mut self, selector: &str) -> gpui::Bounds<gpui::Pixels> {
        let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
    }

    fn drawn(&mut self, selector: &str) -> bool {
        drawn(selector, &mut self.cx)
    }

    fn click(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.settle();
    }

    fn key(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.settle();
    }

    /// Lets time pass and draws what is due then.
    fn wait(&mut self, by: Duration) {
        // The window's timers (a modal's fade) and the models' (the debounce).
        self.cx.executor().advance_clock(by);
        self.fixture.executor.advance(by);
        self.settle();
    }

    fn fade_out(&mut self) {
        self.wait(Duration::from_millis(500));
    }

    fn calls(&self) -> Vec<Call> {
        self.fixture.backend.calls()
    }

    fn take_calls(&self) -> Vec<Call> {
        self.fixture.backend.take_calls()
    }

    fn wheel(&mut self, at: gpui::Point<gpui::Pixels>, delta: f32) {
        self.cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(delta))),
            modifiers: Modifiers::none(),
            ..Default::default()
        });
        self.settle();
    }

    /// Scrolls the page so that the list lies in the window, and returns its bounds.
    fn reveal_list(&mut self) -> gpui::Bounds<gpui::Pixels> {
        let top = f32::from(self.bounds(settings::LIST_SELECTOR).top());
        let page = self.page();
        page.read_with(&self.cx, |page, _| {
            let handle = page.scroll_handle();
            let offset = handle.offset();
            handle.set_offset(point(offset.x, offset.y - px(top - 250.0)));
        });
        self.settle();
        self.bounds(settings::LIST_SELECTOR)
    }

    /// Scrolls the modal's body so that the element lies at its top.
    fn reveal(&mut self, selector: &str) {
        let body = self.bounds(settings::EDITOR_BODY_ID);
        let element = self.bounds(selector);
        let page = self.page();
        page.read_with(&self.cx, |page, _| {
            let handle = &page.tag_editor_scroll().handle;
            let offset = handle.offset();
            let wanted = offset.y + (body.top() + px(8.0) - element.top());
            let max = handle.max_offset().y;
            handle.set_offset(point(offset.x, wanted.clamp(-max, px(0.0))));
        });
        self.settle();
    }

    fn focus(&mut self, handle: &gpui::FocusHandle) {
        self.cx.update(|window, cx| window.focus(handle, cx));
        self.settle();
    }

    /// A key pressed and released: GPUI's keyboard click (Enter, Space) fires on the
    /// release.
    fn activate(&mut self, key: &'static str) {
        self.cx.simulate_keystrokes(key);
        self.cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).expect("a key"),
        });
        self.settle();
    }

    /// Draws frames without running the executor: the backend's replies wait.
    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| {
                window.refresh();
                window.simulate_next_frame(cx);
            });
        }
        self.cx.run_until_parked();
    }

    /// A click whose consequences the backend has not answered yet.
    fn click_held(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.frames(3);
    }

    /// The focus handle of the modal's name field.
    fn name_focus(&mut self) -> gpui::FocusHandle {
        let name = self.name_input();
        self.cx.update(|_, cx| name.read(cx).focus_handle(cx))
    }

    /// Chooses the colour slot the modal shows inside Advanced, through its segment.
    fn pick_slot(&mut self, slot: ColorSlot) {
        let index = match slot {
            ColorSlot::Background => 0,
            ColorSlot::Text => 1,
        };
        self.reveal(settings::EDITOR_SLOT_SELECTOR);
        self.click(&format!("segment-dot-{index}"));
    }

    /// Expands the Tag Editor's `Advanced` disclosure and waits for its 150 ms transition.
    fn expand_advanced(&mut self) {
        self.reveal(settings::EDITOR_ADVANCED_TRIGGER_ID);
        self.click(settings::EDITOR_ADVANCED_TRIGGER_ID);
        self.wait(Duration::from_millis(200));
    }

    /// Collapses the Tag Editor's `Advanced` disclosure and waits for its 110 ms transition.
    fn collapse_advanced(&mut self) {
        self.reveal(settings::EDITOR_ADVANCED_TRIGGER_ID);
        self.click(settings::EDITOR_ADVANCED_TRIGGER_ID);
        self.wait(Duration::from_millis(160));
    }

    fn slot(&mut self) -> ColorSlot {
        self.page()
            .read_with(&self.cx, |page, _| page.tag_editor_slot())
            .expect("the modal has opened")
    }

    /// The focus handle that has the focus now.
    fn focused(&mut self) -> Option<gpui::FocusHandle> {
        self.cx.update(|window, cx| window.focused(cx))
    }

    fn editor_open(&mut self) -> bool {
        self.window
            .read_with(&self.cx, |shell, cx| {
                shell
                    .runtime()
                    .read(cx)
                    .model()
                    .tags_page()
                    .editor()
                    .is_some()
            })
            .unwrap()
    }

    /// Opens the modal of the tag with ID `id` through its row.
    fn open_editor(&mut self, id: i64) {
        let name = row_of(id).tag.name;
        self.reveal_list();
        self.click(&settings::row_id(&name));
        assert!(self.editor_open());
        assert!(self.drawn(settings::EDITOR_DIALOG_ID));
    }

    fn close_editor(&mut self) {
        self.click(settings::EDITOR_CLOSE_ID);
        self.fade_out();
    }

    /// The text of a field.
    fn text(
        &mut self,
        input: gpui::Entity<media_tagger_gpui::ui::text_input::TextInput>,
    ) -> String {
        input.read_with(&self.cx, |input, _| input.text().to_owned())
    }

    fn set_text(
        &mut self,
        input: &gpui::Entity<media_tagger_gpui::ui::text_input::TextInput>,
        text: &str,
    ) {
        let text = text.to_owned();
        input.update(&mut self.cx, |input, cx| input.set_text(&text, cx));
        self.settle();
    }

    fn definition_reads(&self) -> Vec<(String, TagCategoryFilter, i64)> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::ListTagDefinitions {
                    query,
                    category,
                    offset,
                    ..
                } => Some((query, category, offset)),
                _ => None,
            })
            .collect()
    }

    fn list_scroll_top(&mut self) -> f32 {
        let page = self.page();
        page.read_with(&self.cx, |page, _| {
            -f32::from(page.tags_list().scroll_px_offset_for_scrollbar().y)
        })
    }
}

#[gpui::test]
fn the_tags_link_shows_the_page_with_both_cards_and_reads_what_it_shows(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    assert!(tags.drawn(settings::TAGS_SECTION_SELECTOR));
    assert!(tags.drawn(settings::CATEGORIES_CARD_SELECTOR));
    assert!(tags.drawn(settings::TAGS_CARD_SELECTOR));
    // The categories are listed with their rows, the first tags with theirs.
    for category in [1, 2] {
        let row = settings::category_control_id(CategoryControl::Row, category);
        assert!(tags.drawn(&row), "{row}");
    }
    assert!(tags.drawn(&settings::row_id("tag-0")));
    assert!(tags.drawn(&settings::row_id("tag-9")));
    let calls = tags.calls();
    assert!(calls.contains(&Call::ListTagCategories {}));
    assert_eq!(
        tags.definition_reads(),
        [(String::new(), TagCategoryFilter::All, 0)]
    );
    // The page after it keeps its place: leaving shows another page alone.
    tags.click(&settings::nav_link_id(SettingsSection::Scan));
    assert!(!tags.drawn(settings::TAGS_SECTION_SELECTOR));
}

#[gpui::test]
fn the_list_draws_the_rows_near_the_visible_part_and_reads_the_pages_it_scrolls_to(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    // Ten rows are in view and a few more drawn beyond them; no more.
    assert!(tags.drawn(&settings::row_id("tag-0")));
    assert!(!tags.drawn(&settings::row_id("tag-30")));
    tags.take_calls();

    let list = tags.reveal_list();
    assert_eq!(f32::from(list.size.height), measures::LIST_HEIGHT);
    tags.wheel(list.center(), -(200.0 * TAG_ROW_HEIGHT));
    eprintln!("scrolled to {}", tags.list_scroll_top());
    assert!(tags.list_scroll_top() > 150.0 * TAG_ROW_HEIGHT);
    let first = (tags.list_scroll_top() / TAG_ROW_HEIGHT) as usize;
    assert!(tags.drawn(&settings::row_id(&format!("tag-{}", first + 2))));
    assert!(!tags.drawn(&settings::row_id("tag-0")));
    // The pages of the rows in view were read, once each, and page 0 was not asked again.
    let reads = tags.definition_reads();
    assert!(!reads.is_empty());
    assert!(
        reads.iter().all(|(_, _, offset)| *offset >= 100),
        "{reads:?}"
    );
    let mut sorted = reads.clone();
    sorted.sort_by_key(|(_, _, offset)| *offset);
    sorted.dedup();
    assert_eq!(sorted.len(), reads.len(), "a page is read once: {reads:?}");
    // The list has an overlay scrollbar.
    let page = tags.page();
    assert!(page.read_with(&tags.cx, |page, _| page
        .tags_list_scrollbar()
        .frame()
        .is_some()));
}

#[gpui::test]
fn the_filters_narrow_the_list_and_send_it_back_to_its_top(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let list = tags.reveal_list();
    tags.wheel(list.center(), -(60.0 * TAG_ROW_HEIGHT));
    assert!(tags.list_scroll_top() > 0.0);
    tags.take_calls();

    // The name filter waits for the end of the typing.
    let filter = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_filter_input().clone());
    tags.set_text(&filter, "tag-1");
    assert!(tags.definition_reads().is_empty());
    tags.wait(Duration::from_millis(260));
    assert_eq!(
        tags.definition_reads(),
        [("tag-1".to_owned(), TagCategoryFilter::All, 0)]
    );
    assert_eq!(tags.list_scroll_top(), 0.0);
    assert!(tags.drawn(&settings::row_id("tag-1")));
    assert!(!tags.drawn(&settings::row_id("tag-2")));

    // The category filter applies at once.
    tags.take_calls();
    tags.click(&settings::category_filter_id(TagCategoryFilter::Category(
        1,
    )));
    assert_eq!(
        tags.definition_reads(),
        [("tag-1".to_owned(), TagCategoryFilter::Category(1), 0)]
    );
    assert!(
        !tags.drawn(&settings::row_id("tag-1")),
        "tag-1 has no category"
    );
    assert!(tags.drawn(&settings::row_id("tag-10")));

    // Nothing matches: the list says so.
    tags.set_text(&filter, "zzz");
    tags.wait(Duration::from_millis(260));
    assert!(tags.drawn(settings::LIST_EMPTY_SELECTOR));
    assert!(!tags.drawn(settings::LIST_SELECTOR));
    // Clearing both brings the whole list back.
    tags.set_text(&filter, "");
    tags.wait(Duration::from_millis(260));
    tags.click(&settings::category_filter_id(TagCategoryFilter::All));
    assert!(tags.drawn(&settings::row_id("tag-0")));
    assert!(tags.drawn(&settings::row_id("tag-1")));
}

#[gpui::test]
fn a_failed_read_is_shown_with_retry_and_a_retry_reads_again(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let failing = Arc::new(Mutex::new(true));
    let fail = failing.clone();
    tags.fixture
        .backend
        .on_list_tag_definitions(move |_, _, offset, limit| {
            if *fail.lock().unwrap() {
                return Err(BackendError::rejected("synthetic read failure"));
            }
            Ok(TagDefinitionPage {
                items: (offset + 1..=(offset + limit).min(TOTAL as i64))
                    .map(row_of)
                    .collect(),
                total: TOTAL as i64,
            })
        });
    // A filter nobody read yet reads again and fails.
    let filter = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_filter_input().clone());
    tags.set_text(&filter, "tag");
    tags.wait(Duration::from_millis(260));
    assert!(tags.drawn(settings::LIST_ERROR_SELECTOR));
    assert!(tags.drawn(settings::LIST_RETRY_ID));
    assert!(!tags.drawn(settings::LIST_SELECTOR));

    *failing.lock().unwrap() = false;
    tags.click(settings::LIST_RETRY_ID);
    assert!(!tags.drawn(settings::LIST_ERROR_SELECTOR));
    assert!(tags.drawn(&settings::row_id("tag-0")));
}

#[gpui::test]
fn a_row_opens_the_modal_with_everything_of_the_tag_and_escape_closes_it(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.take_calls();
    tags.open_editor(3);
    let calls = tags.calls();
    assert!(calls.contains(&Call::GetTagDefinition { tag_id: 3 }));
    assert!(calls.contains(&Call::GetTagLinks { tag_id: 3 }));
    // Tier 1 (Basic) and pinned header/footer controls are drawn immediately.
    for selector in [
        settings::EDITOR_LIVE_CHIP_SELECTOR,
        settings::EDITOR_MEDIA_COUNT_SELECTOR,
        settings::EDITOR_NAME_ID,
        settings::EDITOR_RENAME_ID,
        settings::EDITOR_CATEGORY_SELECTOR,
        settings::EDITOR_BASIC_RESET_COLOR_ID,
        settings::EDITOR_ICON_PREVIEW_SELECTOR,
        settings::EDITOR_ICON_PASTE_KBD_ID,
        settings::EDITOR_ICON_CHOOSE_ID,
        settings::EDITOR_ICON_REMOVE_ID,
        settings::EDITOR_ADVANCED_TRIGGER_ID,
        settings::EDITOR_ADVANCED_SUMMARY_SELECTOR,
        settings::EDITOR_SHOW_ID,
        settings::EDITOR_DELETE_ID,
        settings::EDITOR_CLOSE_ID,
        media_tagger_gpui::ui::modal::HEADER_CLOSE_SELECTOR,
    ] {
        assert!(tags.drawn(selector), "{selector} is drawn");
    }
    // Tier 2 (Advanced) is collapsed by default when the Tag Editor opens.
    for selector in [
        settings::EDITOR_ADVANCED_PANEL_SELECTOR,
        settings::EDITOR_SLOT_SELECTOR,
        settings::EDITOR_COLOR_DEFAULT_ID,
        settings::EDITOR_BACKGROUND_COLOR_SELECTOR,
        settings::EDITOR_TEXT_COLOR_SELECTOR,
        settings::EDITOR_META_TAGS_SELECTOR,
        settings::EDITOR_MEMBERS_SELECTOR,
    ] {
        assert!(
            !tags.drawn(selector),
            "{selector} is hidden until Advanced expands"
        );
    }

    // Expanding Advanced reveals the Precision RGBA Studio (Background active first),
    // Meta-tags, and Belongs here.
    tags.expand_advanced();
    for selector in [
        settings::EDITOR_ADVANCED_PANEL_SELECTOR,
        settings::EDITOR_SLOT_SELECTOR,
        settings::EDITOR_COLOR_DEFAULT_ID,
        settings::EDITOR_BACKGROUND_COLOR_SELECTOR,
        settings::EDITOR_META_TAGS_SELECTOR,
        settings::EDITOR_MEMBERS_SELECTOR,
    ] {
        assert!(
            tags.drawn(selector),
            "{selector} is drawn once Advanced expands"
        );
    }
    assert!(!tags.drawn(settings::EDITOR_TEXT_COLOR_SELECTOR));
    assert!(tags.drawn(&settings::member_id("kit")));

    // The name can be edited (Enter or Rename renames the tag).
    let page = tags.page();
    let (name, read_only) = page.read_with(&tags.cx, |page, cx| {
        let input = page.tag_editor_name().expect("the name field").read(cx);
        (input.text().to_owned(), input.is_read_only())
    });
    assert_eq!(name, "tag-2");
    assert!(!read_only);

    tags.key("escape");
    assert!(!tags.editor_open());
    // It fades out still drawn, then goes.
    assert!(tags.drawn(settings::EDITOR_DIALOG_ID));
    tags.fade_out();
    assert!(!tags.drawn(settings::EDITOR_DIALOG_ID));
}

#[gpui::test]
fn the_categories_of_the_modal_send_the_choice_and_the_icon_buttons_follow_the_icon(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.take_calls();

    tags.click(&settings::category_choice_id(Some(2)));
    assert!(tags.calls().contains(&Call::SetTagCategory {
        tag_id: 3,
        category_id: Some(2)
    }));
    tags.take_calls();
    tags.click(&settings::category_choice_id(None));
    assert!(tags.calls().contains(&Call::SetTagCategory {
        tag_id: 3,
        category_id: None
    }));

    // Tag 3 has no icon: Remove is off. Tag 5 has one.
    let remove = tags.bounds(settings::EDITOR_ICON_REMOVE_ID);
    tags.cx.simulate_click(remove.center(), Modifiers::none());
    tags.settle();
    assert!(!tags
        .calls()
        .iter()
        .any(|call| matches!(call, Call::ClearTagIcon { .. })));
    tags.close_editor();
    tags.open_editor(5);
    tags.take_calls();
    tags.click(settings::EDITOR_ICON_REMOVE_ID);
    assert!(tags.calls().contains(&Call::ClearTagIcon { tag_id: 5 }));
}

#[gpui::test]
fn choose_image_asks_the_dialog_and_writes_the_answer_and_a_cancel_writes_nothing(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.take_calls();

    tags.click(settings::EDITOR_ICON_CHOOSE_ID);
    assert!(tags.cx.did_prompt_for_paths(), "the image is asked for");
    tags.cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    tags.settle();
    assert!(!tags
        .calls()
        .iter()
        .any(|call| matches!(call, Call::SetTagIcon { .. })));

    tags.click(settings::EDITOR_ICON_CHOOSE_ID);
    tags.cx
        .simulate_path_prompt_response(|_| Some(vec![PathBuf::from("/synthetic/dana.png")]));
    tags.settle();
    assert!(tags.calls().contains(&Call::SetTagIcon {
        tag_id: 3,
        path: "/synthetic/dana.png".to_owned()
    }));
}

/// Ctrl+V in the modal: a picture on the clipboard is the icon wherever the focus is; a
/// text field with text on the clipboard pastes the text; a copied file is its path;
/// anything else is the modal's line.
#[gpui::test]
fn ctrl_v_in_the_modal_pastes_a_picture_as_the_icon_and_a_field_keeps_its_text(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.fixture.backend.on_set_tag_icon_bytes(|id, _| {
        Ok(TagInfo {
            icon_version: Some(8),
            ..info(id)
        })
    });
    tags.open_editor(3);
    tags.take_calls();
    // The calls that write an icon (each success reads the known tags again too).
    let icon_writes = |tags: &Tags| -> Vec<Call> {
        tags.take_calls()
            .into_iter()
            .filter(|call| matches!(call, Call::SetTagIcon { .. } | Call::SetTagIconBytes { .. }))
            .collect()
    };
    let clipboard = |tags: &mut Tags, item: ClipboardItem| {
        tags.cx.update(|_, cx| cx.write_to_clipboard(item));
    };
    let picture = |format: ImageFormat, bytes: &[u8]| {
        ClipboardItem::new_image(&Image::from_bytes(format, bytes.to_vec()))
    };

    // The name field has the focus when the modal opens; a picture has no text, so the
    // field passes the keys on.
    let name = tags.name_focus();
    assert_eq!(tags.focused(), Some(name.clone()));
    clipboard(&mut tags, picture(ImageFormat::Png, b"png"));
    tags.key("ctrl-v");
    assert_eq!(
        icon_writes(&tags),
        [Call::SetTagIconBytes {
            tag_id: 3,
            bytes: b"png".to_vec()
        }]
    );
    let input = tags.name_input();
    assert_eq!(tags.text(input.clone()), "tag-2", "the name is left alone");

    // Text on the clipboard: the field pastes it, and no icon is written.
    clipboard(&mut tags, ClipboardItem::new_string("-x".to_owned()));
    tags.key("ctrl-v");
    assert!(icon_writes(&tags).is_empty());
    assert!(tags.text(input).ends_with("-x"));

    // The focus on a control that is no text field: the header's ×.
    let close = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tag_editor_close_focus().cloned())
        .expect("the modal is open");
    tags.focus(&close);
    assert_ne!(tags.focused(), Some(name));
    tags.key("shift-insert");
    assert!(icon_writes(&tags).is_empty(), "text naming no file");
    assert!(tags.drawn(settings::EDITOR_NOTICE_SELECTOR));

    clipboard(
        &mut tags,
        ClipboardItem::new_string("file:///synthetic/dana%20cat.png".to_owned()),
    );
    tags.key("ctrl-v");
    assert_eq!(
        icon_writes(&tags),
        [Call::SetTagIcon {
            tag_id: 3,
            path: "/synthetic/dana cat.png".to_owned()
        }]
    );

    clipboard(&mut tags, picture(ImageFormat::Jpeg, b"jpeg"));
    tags.key("ctrl-v");
    assert_eq!(
        icon_writes(&tags),
        [Call::SetTagIconBytes {
            tag_id: 3,
            bytes: b"jpeg".to_vec()
        }]
    );

    // A format icons are not made from: the line, no call.
    clipboard(&mut tags, picture(ImageFormat::Bmp, b"bmp"));
    tags.key("ctrl-v");
    assert!(icon_writes(&tags).is_empty());
    assert!(tags.drawn(settings::EDITOR_NOTICE_SELECTOR));

    // Closed, the modal takes no paste.
    tags.close_editor();
    clipboard(&mut tags, picture(ImageFormat::Png, b"png"));
    tags.key("ctrl-v");
    assert!(icon_writes(&tags).is_empty());
}

#[gpui::test]
fn a_hex_colour_in_the_modal_writes_once_and_a_drag_writes_when_it_ends(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.expand_advanced();
    tags.take_calls();
    let page = tags.page();
    let [text, background] = page.read_with(&tags.cx, |page, _| {
        let [text, background] = page.tag_editor_pickers().expect("the pickers");
        [text.clone(), background.clone()]
    });

    // Switch to Text colour: Enter in its hex field commits at once.
    tags.pick_slot(ColorSlot::Text);
    let hex = text.read_with(&tags.cx, |picker, _| picker.hex_input().clone());
    tags.set_text(&hex, "#ff0000ff");
    tags.cx.update(|window, cx| {
        let focus = hex.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    tags.key("enter");
    let writes: Vec<Call> = tags
        .calls()
        .into_iter()
        .filter(|call| matches!(call, Call::UpdateTagStyle { .. }))
        .collect();
    assert_eq!(
        writes,
        [Call::UpdateTagStyle {
            tag_id: 3,
            text_color: Some(0xff00_00ff),
            bg_color: None
        }]
    );
    assert_eq!(
        text.read_with(&tags.cx, |picker, _| picker.value()),
        Some(0xff00_00ff)
    );

    // A drag over the background picker's field changes the preview as it goes and
    // writes once, when the button is released.
    tags.take_calls();
    tags.pick_slot(ColorSlot::Background);
    tags.reveal(settings::EDITOR_BACKGROUND_COLOR_SELECTOR);
    let area = tags.bounds(settings::EDITOR_BACKGROUND_COLOR_SELECTOR);
    let from = point(area.left() + px(30.), area.top() + px(30.));
    tags.cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    tags.settle();
    for step in 1..=4 {
        let to = point(
            from.x + px(30. * step as f32),
            from.y + px(10. * step as f32),
        );
        tags.cx
            .simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        tags.settle();
    }
    let drafted = tags
        .window
        .read_with(&tags.cx, |shell, cx| {
            shell
                .runtime()
                .read(cx)
                .model()
                .tags_page()
                .editor()
                .unwrap()
                .colors_pending()
        })
        .unwrap();
    assert!(drafted, "the drag is a draft");
    assert!(!tags
        .calls()
        .iter()
        .any(|call| matches!(call, Call::UpdateTagStyle { .. })));
    let to = point(from.x + px(120.), from.y + px(40.));
    tags.cx
        .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    tags.settle();
    let writes: Vec<Call> = tags
        .calls()
        .into_iter()
        .filter(|call| matches!(call, Call::UpdateTagStyle { .. }))
        .collect();
    assert_eq!(writes.len(), 1, "{writes:?}");
    let Call::UpdateTagStyle { bg_color, .. } = writes[0] else {
        unreachable!()
    };
    assert!(bg_color.is_some());
    assert_eq!(
        background.read_with(&tags.cx, |picker, _| picker.value()),
        bg_color
    );

    // A keyboard nudge asks for no commit: the model writes it after its delay.
    tags.take_calls();
    tags.cx.update(|window, cx| {
        let focus = background.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    tags.key("left");
    assert!(tags.calls().is_empty());
    tags.wait(Duration::from_millis(450));
    assert_eq!(
        tags.calls()
            .iter()
            .filter(|call| matches!(call, Call::UpdateTagStyle { .. }))
            .count(),
        1
    );
}

/// A drag that began in the modal ends with it: the release that comes after the fade-out
/// reaches no picker, and the reopened modal must not take any later move of the left
/// button for the rest of that drag.
#[gpui::test]
fn a_drag_in_the_modal_does_not_outlive_the_modal(cx: &mut TestAppContext) {
    for slider in [false, true] {
        let mut tags = Tags::open(ThemeName::Dark, cx);
        tags.open_editor(3);
        tags.expand_advanced();
        let page = tags.page();
        let pickers = page.read_with(&tags.cx, |page, _| {
            let [text, background] = page.tag_editor_pickers().expect("the pickers");
            [text.clone(), background.clone()]
        });
        let values = |tags: &Tags| {
            pickers
                .clone()
                .map(|picker| picker.read_with(&tags.cx, |picker, _| *picker.state()))
        };
        let before = values(&tags);
        tags.take_calls();

        // The press in the field, or on the hue track, starts the drag.
        let selector = if slider {
            "color-hue"
        } else {
            settings::EDITOR_BACKGROUND_COLOR_SELECTOR
        };
        tags.reveal(selector);
        let area = tags.bounds(selector);
        let from = if slider {
            point(area.left() + px(30.), area.center().y)
        } else {
            point(area.left() + px(30.), area.top() + px(30.))
        };
        tags.cx
            .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        tags.settle();

        assert_ne!(
            values(&tags),
            before,
            "the press starts a drag (slider: {slider})"
        );
        // Escape closes the modal; the button is released after the fade-out, when no
        // picker is drawn.
        tags.key("escape");
        assert!(!tags.editor_open());
        tags.fade_out();
        tags.cx
            .simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
        tags.settle();
        tags.take_calls();

        // The modal opens again, on the background slot with Advanced collapsed, and
        // moving the left button over the window leaves both pickers untouched.
        tags.open_editor(3);
        assert_eq!(tags.slot(), ColorSlot::Background);
        tags.expand_advanced();
        let after_open = values(&tags);
        for step in 1..=3 {
            tags.cx.simulate_mouse_move(
                point(
                    from.x + px(25. * step as f32),
                    from.y + px(8. * step as f32),
                ),
                Some(MouseButton::Left),
                Modifiers::none(),
            );
            tags.settle();
        }
        tags.cx.simulate_mouse_up(
            point(from.x + px(80.), from.y + px(30.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        tags.settle();
        tags.wait(Duration::from_millis(450));
        assert_eq!(values(&tags), after_open, "slider: {slider}");
        assert_eq!(after_open[1].value(), before[1].value());
        assert!(
            !tags
                .calls()
                .iter()
                .any(|call| matches!(call, Call::UpdateTagStyle { .. })),
            "no colour is written (slider: {slider}): {:?}",
            tags.calls()
        );
    }
}

#[gpui::test]
fn the_compact_header_draws_one_live_chip_and_fits_basic_mode_without_scrolling(
    cx: &mut TestAppContext,
) {
    for theme in [ThemeName::Light, ThemeName::Dark] {
        let mut tags = Tags::open(theme, cx);
        tags.open_editor(3);
        let dialog = tags.bounds(settings::EDITOR_DIALOG_ID);
        assert!(
            (f32::from(dialog.size.width) - 460.0).abs() <= 2.0,
            "{theme:?}: compact 460px modal width, got {:?}",
            dialog.size.width
        );
        let chip = tags.bounds(settings::EDITOR_LIVE_CHIP_SELECTOR);
        let badge = tags.bounds(settings::EDITOR_MEDIA_COUNT_SELECTOR);
        let body = tags.bounds(settings::EDITOR_BODY_ID);
        assert!(
            chip.bottom() <= body.top(),
            "{theme:?}: live chip in pinned header"
        );
        assert!(
            chip.right() <= badge.left(),
            "{theme:?}: badge to right of live chip"
        );
        assert!(
            (f32::from(chip.size.height) - 27.0).abs() <= 1.0,
            "{theme:?}: TagChipSize::List (27px), got {:?}",
            chip.size.height
        );

        // Basic mode fits cleanly inside 680px without scrolling.
        let page = tags.page();
        let max_scroll = page.read_with(&tags.cx, |page, _| {
            page.tag_editor_scroll().handle.max_offset().y
        });
        assert_eq!(
            max_scroll,
            px(0.0),
            "{theme:?}: Basic mode fits without scroll"
        );

        // Typing into the name field widens the live header chip in place without saving.
        let initial_width = chip.size.width;
        let name = tags.name_input();
        tags.set_text(&name, "a-much-longer-live-tag-name");
        let updated_chip = tags.bounds(settings::EDITOR_LIVE_CHIP_SELECTOR);
        assert!(
            updated_chip.size.width > initial_width,
            "{theme:?}: live chip updates on typing ({initial_width:?} -> {:?})",
            updated_chip.size.width
        );
        // The page behind draws too.
        assert!(tags.drawn(&settings::row_id("tag-0")));
    }
}

#[gpui::test]
fn the_close_button_of_the_header_closes_the_modal_like_escape(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.take_calls();
    tags.click(media_tagger_gpui::ui::modal::HEADER_CLOSE_SELECTOR);
    assert!(!tags.editor_open());
    // It fades out, still drawn, then goes: as with Escape.
    assert!(tags.drawn(settings::EDITOR_DIALOG_ID));
    tags.fade_out();
    assert!(!tags.drawn(settings::EDITOR_DIALOG_ID));
    // The footer's Close does the same, and the two are told apart.
    tags.open_editor(3);
    tags.click(settings::EDITOR_CLOSE_ID);
    assert!(!tags.editor_open());
}

#[gpui::test]
fn the_header_shows_the_media_count_of_the_tag_in_a_badge(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    // Tag 3 has 6 media: the model's count is the badge's number.
    let media = tags.tags_page(|page| page.editor().and_then(|editor| editor.media_count()));
    assert_eq!(media, Some(6));
    // The badge stands in the header, above the body and beside the title; the name
    // section no longer carries the count.
    let badge = tags.bounds(settings::EDITOR_MEDIA_COUNT_SELECTOR);
    let body = tags.bounds(settings::EDITOR_BODY_ID);
    let close = tags.bounds(media_tagger_gpui::ui::modal::HEADER_CLOSE_SELECTOR);
    assert!(badge.bottom() <= body.top());
    assert!(badge.right() < close.left());
    assert!(badge.size.width > px(40.0));
    let name = tags.bounds(settings::EDITOR_NAME_ID);
    assert!(name.top() >= body.top());
}

#[gpui::test]
fn the_slot_switch_shows_the_other_picker_and_each_picker_keeps_its_value(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.expand_advanced();
    let page = tags.page();
    let [text, background] = page.read_with(&tags.cx, |page, _| {
        let [text, background] = page.tag_editor_pickers().expect("the pickers");
        [text.clone(), background.clone()]
    });
    assert_eq!(tags.slot(), ColorSlot::Background);
    assert!(tags.drawn(settings::EDITOR_BACKGROUND_COLOR_SELECTOR));
    assert!(!tags.drawn(settings::EDITOR_TEXT_COLOR_SELECTOR));

    // Give the background colour a value, then switch to Text colour.
    let hex = background.read_with(&tags.cx, |picker, _| picker.hex_input().clone());
    tags.set_text(&hex, "#0000ffff");
    tags.cx.update(|window, cx| {
        let focus = hex.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    tags.key("enter");
    assert_eq!(
        background.read_with(&tags.cx, |picker, _| picker.value()),
        Some(0x0000_ffff)
    );
    tags.pick_slot(ColorSlot::Text);
    assert_eq!(tags.slot(), ColorSlot::Text);
    assert!(tags.drawn(settings::EDITOR_TEXT_COLOR_SELECTOR));
    assert!(!tags.drawn(settings::EDITOR_BACKGROUND_COLOR_SELECTOR));
    assert_eq!(text.read_with(&tags.cx, |picker, _| picker.value()), None);
    assert_eq!(
        background.read_with(&tags.cx, |picker, _| picker.value()),
        Some(0x0000_ffff),
        "the hidden picker keeps its colour"
    );

    // Give the text colour a value, then switch back to Background: both are kept.
    let hex = text.read_with(&tags.cx, |picker, _| picker.hex_input().clone());
    tags.set_text(&hex, "#ff0000ff");
    tags.cx.update(|window, cx| {
        let focus = hex.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    tags.key("enter");
    assert_eq!(
        text.read_with(&tags.cx, |picker, _| picker.value()),
        Some(0xff00_00ff)
    );
    tags.pick_slot(ColorSlot::Background);
    assert_eq!(tags.slot(), ColorSlot::Background);
    assert_eq!(
        text.read_with(&tags.cx, |picker, _| picker.value()),
        Some(0xff00_00ff)
    );
    assert_eq!(
        background.read_with(&tags.cx, |picker, _| picker.value()),
        Some(0x0000_ffff)
    );

    // Reopening resets to Background with Advanced collapsed.
    tags.close_editor();
    tags.open_editor(3);
    assert_eq!(tags.slot(), ColorSlot::Background);
    assert!(!tags.drawn(settings::EDITOR_ADVANCED_PANEL_SELECTOR));
}

#[gpui::test]
fn default_theme_sets_the_slot_shown_to_the_theme_s_look(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.expand_advanced();
    let page = tags.page();
    let [text, background] = page.read_with(&tags.cx, |page, _| {
        let [text, background] = page.tag_editor_pickers().expect("the pickers");
        [text.clone(), background.clone()]
    });
    // A colour in each slot.
    for (slot, picker, value) in [
        (ColorSlot::Background, &background, "#0000ffff"),
        (ColorSlot::Text, &text, "#ff0000ff"),
    ] {
        tags.pick_slot(slot);
        let hex = picker.read_with(&tags.cx, |picker, _| picker.hex_input().clone());
        tags.set_text(&hex, value);
        tags.cx.update(|window, cx| {
            let focus = hex.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        tags.key("enter");
        assert!(!picker.read_with(&tags.cx, |picker, _| picker.is_default()));
    }
    // Default on the background slot clears the background only.
    tags.pick_slot(ColorSlot::Background);
    tags.take_calls();
    tags.reveal(settings::EDITOR_COLOR_DEFAULT_ID);
    tags.click(settings::EDITOR_COLOR_DEFAULT_ID);
    assert_eq!(
        background.read_with(&tags.cx, |picker, _| picker.value()),
        None
    );
    assert_eq!(
        text.read_with(&tags.cx, |picker, _| picker.value()),
        Some(0xff00_00ff)
    );
    assert!(background.read_with(&tags.cx, |picker, _| picker.is_default()));
    assert!(
        tags.calls().iter().any(|call| matches!(
            call,
            Call::UpdateTagStyle {
                tag_id: 3,
                text_color: Some(0xff00_00ff),
                bg_color: None
            }
        )),
        "{:?}",
        tags.calls()
    );
    // And on the text slot the text only.
    tags.pick_slot(ColorSlot::Text);
    tags.take_calls();
    tags.reveal(settings::EDITOR_COLOR_DEFAULT_ID);
    tags.click(settings::EDITOR_COLOR_DEFAULT_ID);
    assert_eq!(text.read_with(&tags.cx, |picker, _| picker.value()), None);
    assert!(
        tags.calls().iter().any(|call| matches!(
            call,
            Call::UpdateTagStyle {
                tag_id: 3,
                text_color: None,
                ..
            }
        )),
        "{:?}",
        tags.calls()
    );
}

#[gpui::test]
fn basic_quick_swatches_set_background_only_and_reset_clears_both(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.take_calls();

    // Clicking a preset swatch in Basic mode sets background only and keeps text default (None).
    tags.click("color-swatch-0");
    let expected = media_tagger_client::controls::color_picker::PRESETS[0];
    assert!(
        tags.calls().contains(&Call::UpdateTagStyle {
            tag_id: 3,
            text_color: None,
            bg_color: Some(expected),
        }),
        "Basic swatch sets bg_color only: {:?}",
        tags.calls()
    );

    // Basic Reset clears custom colours back to (None, None).
    tags.take_calls();
    tags.click(settings::EDITOR_BASIC_RESET_COLOR_ID);
    assert!(
        tags.calls().contains(&Call::UpdateTagStyle {
            tag_id: 3,
            text_color: None,
            bg_color: None,
        }),
        "Basic Reset clears both slots: {:?}",
        tags.calls()
    );
}

#[gpui::test]
fn the_dialog_is_as_high_as_its_content_and_scrolls_the_body_when_the_window_is_short(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    // In the tall window of the tests the columns fit: the dialog is lower than its
    // maximum and the body does not scroll.
    let dialog = tags.bounds(settings::EDITOR_DIALOG_ID);
    let most = measures::editor_height(900.0);
    assert!(
        f32::from(dialog.size.height) < most - 40.0,
        "{dialog:?} is as high as its content, not as the maximum {most}"
    );
    let max_offset = |tags: &mut Tags| {
        let page = tags.page();
        page.read_with(&tags.cx, |page, _| {
            page.tag_editor_scroll().handle.max_offset().y
        })
    };
    assert_eq!(max_offset(&mut tags), px(0.0));

    // In a window 440 px high (or with Advanced expanded in 560 px) the content is taller
    // than the dialog may be: the header and footer stay inside the window and the body
    // scrolls.
    tags.expand_advanced();
    tags.cx.simulate_resize(gpui::size(px(1440.0), px(560.0)));
    tags.settle();
    let footer = tags.bounds(settings::EDITOR_SHOW_ID);
    let close = tags.bounds(media_tagger_gpui::ui::modal::HEADER_CLOSE_SELECTOR);
    assert!(
        footer.bottom() <= px(560.0),
        "the footer is inside the window: {footer:?}"
    );
    assert!(
        close.top() >= px(0.0),
        "the header is inside the window: {close:?}"
    );
    let dialog = tags.bounds(settings::EDITOR_DIALOG_ID);
    assert!(
        dialog.size.height <= px(measures::editor_height(560.0)) + px(1.0),
        "{dialog:?}"
    );
    let body = tags.bounds(settings::EDITOR_BODY_ID);
    assert!(
        body.bottom() <= footer.top() + px(1.0),
        "the body ends above the footer: {body:?} {footer:?}"
    );
    assert!(max_offset(&mut tags) > px(0.0), "the body scrolls");
}

/// The dialog opens before its tag is read: while it loads, the name field is not drawn
/// and the layer's initial focus falls to the first tab stop, the header's ×. When the
/// tag arrives the focus goes to the name field, once.
#[gpui::test]
fn the_name_field_takes_the_focus_when_a_tag_that_opened_loading_has_loaded(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.script_operations();
    tags.reveal_list();
    tags.click_held(&settings::row_id(&row_of(3).tag.name));
    assert!(tags.editor_open());
    assert!(
        !tags.drawn(settings::EDITOR_NAME_ID),
        "the tag has not loaded"
    );
    let close = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tag_editor_close_focus().cloned())
        .expect("the modal has opened");
    // The fallback of the layer: the first tab stop, and Enter there would close the
    // dialog.
    assert_eq!(tags.focused(), Some(close));

    // The replies come.
    tags.settle();
    assert!(tags.drawn(settings::EDITOR_NAME_ID));
    let name = tags.name_focus();
    assert_eq!(
        tags.focused(),
        Some(name.clone()),
        "the name field has the focus"
    );

    // Once: a control the user moved the focus to keeps it through the frames that follow.
    tags.key("tab");
    let moved = tags.focused();
    assert_ne!(moved, Some(name));
    tags.wait(Duration::from_millis(300));
    assert_eq!(tags.focused(), moved);
}

/// A member chip replaces the tag of the open dialog: the chip's content goes while the
/// other tag loads, and the name field takes the focus when it has.
#[gpui::test]
fn the_name_field_takes_the_focus_again_for_a_tag_opened_from_a_member_chip(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.expand_advanced();
    tags.reveal(settings::EDITOR_MEMBERS_SELECTOR);
    let kit = settings::member_id("kit");
    tags.click_held(&kit);
    assert!(
        !tags.drawn(settings::EDITOR_NAME_ID),
        "the other tag has not loaded"
    );
    tags.settle();
    assert_eq!(tags.editor_tag(), Some(900));
    let name = tags.name_focus();
    assert_eq!(tags.focused(), Some(name), "the name field has the focus");
    let text = tags.name_input();
    assert_eq!(tags.text(text), "kit");
}

#[gpui::test]
fn tab_walks_single_column_basic_and_advanced_controls_then_footer(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.wait(Duration::from_millis(300));
    let page = tags.page();
    let (name, swatch, advanced, delete_btn, close_x) = page.read_with(&tags.cx, |page, cx| {
        (
            page.tag_editor_name()
                .expect("name")
                .read(cx)
                .focus_handle(cx),
            page.tag_editor_quick_swatches()
                .expect("quick swatches")
                .read(cx)
                .swatch_focus_handle(0)
                .expect("first quick swatch")
                .clone(),
            page.tag_editor_advanced()
                .expect("advanced disclosure")
                .read(cx)
                .focus_handle(cx),
            page.tag_editor_delete_focus()
                .expect("delete button")
                .clone(),
            page.tag_editor_close_focus().expect("header close").clone(),
        )
    });

    // Basic mode (Advanced collapsed): single column top to bottom, then footer, then header ×.
    assert_eq!(tags.focused(), Some(name.clone()));
    let mut basic_order = vec![name.clone()];
    for _ in 0..40 {
        tags.key("tab");
        let now = tags.focused().expect("a focus stays in the modal");
        if now == name {
            break;
        }
        basic_order.push(now);
    }
    let at = |order: &[gpui::FocusHandle], handle: &gpui::FocusHandle| {
        order
            .iter()
            .position(|stop| stop == handle)
            .unwrap_or_else(|| panic!("the stop is on the round: {order:?}"))
    };
    assert!(at(&basic_order, &name) < at(&basic_order, &swatch));
    assert!(at(&basic_order, &swatch) < at(&basic_order, &advanced));
    assert!(at(&basic_order, &advanced) < at(&basic_order, &delete_btn));
    assert_eq!(
        basic_order.len() - 1 - at(&basic_order, &delete_btn),
        3,
        "Close, Show in gallery, and header × follow Delete tag"
    );
    assert_eq!(basic_order.last(), Some(&close_x));

    // Expanded Advanced: continues in single-column order through slot switch, picker
    // (without duplicate swatches), meta-tags, and Belongs here before the footer.
    tags.expand_advanced();
    tags.focus(&name);
    let (segment, hex, meta, member) = page.read_with(&tags.cx, |page, cx| {
        let [_, background] = page.tag_editor_pickers().expect("the pickers");
        let background = background.read(cx);
        (
            page.tag_editor_slot_control()
                .expect("switch")
                .read(cx)
                .focus_handle(0)
                .expect("the first segment")
                .clone(),
            background.hex_input().read(cx).focus_handle(cx),
            page.tag_editor_meta()
                .expect("meta")
                .read(cx)
                .input()
                .read(cx)
                .focus_handle(cx),
            page.tags_member_focus(900)
                .expect("the member chip of tag 3")
                .clone(),
        )
    });
    let mut full_order = vec![name.clone()];
    for _ in 0..80 {
        tags.key("tab");
        let now = tags.focused().expect("a focus stays in the modal");
        if now == name {
            break;
        }
        full_order.push(now);
    }
    assert!(at(&full_order, &name) < at(&full_order, &swatch));
    assert!(at(&full_order, &swatch) < at(&full_order, &advanced));
    assert_eq!(
        at(&full_order, &segment),
        at(&full_order, &advanced) + 1,
        "slot switch directly follows Advanced trigger"
    );
    assert_eq!(
        at(&full_order, &hex) - at(&full_order, &segment),
        5,
        "default, field, hue, alpha, hex"
    );
    assert_eq!(
        at(&full_order, &meta),
        at(&full_order, &hex) + 1,
        "no duplicate swatches between hex and meta-tags"
    );
    assert!(at(&full_order, &meta) < at(&full_order, &member));
    assert_eq!(
        at(&full_order, &delete_btn),
        at(&full_order, &member) + 1,
        "footer Delete tag follows Belongs here"
    );
    assert_eq!(
        full_order.len() - 1 - at(&full_order, &member),
        4,
        "Delete, Close, Show in gallery and header ×"
    );
}

#[gpui::test]
fn meta_tags_are_added_from_the_field_and_removed_from_their_chips(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(4);
    tags.expand_advanced();
    // Tag 4 has the meta-tag "cat".
    assert!(tags.drawn(&media_tagger_gpui::views::tag_editor::chip_selector(0)));
    tags.take_calls();

    let page = tags.page();
    let meta = page
        .read_with(&tags.cx, |page, _| page.tag_editor_meta().cloned())
        .expect("the meta-tag editor");
    tags.cx
        .update(|window, cx| meta.update(cx, |editor, cx| editor.focus(window, cx)));
    tags.type_text("blond");
    tags.key("enter");
    assert!(tags.calls().contains(&Call::SetTagMetaTags {
        tag_id: 4,
        meta_tags: vec!["cat".to_owned(), "blond".to_owned()]
    }));
    // The field is empty again.
    let draft = meta.read_with(&tags.cx, |editor, cx| editor.draft(cx).to_owned());
    assert_eq!(draft, "");

    tags.take_calls();
    tags.reveal(settings::EDITOR_META_TAGS_SELECTOR);
    tags.click(&remove_selector(0));
    assert!(tags.calls().contains(&Call::SetTagMetaTags {
        tag_id: 4,
        meta_tags: vec!["blond".to_owned()]
    }));
}

#[gpui::test]
fn a_member_chip_opens_its_own_modal_and_show_in_gallery_searches_the_tag(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.expand_advanced();
    tags.take_calls();
    tags.reveal(settings::EDITOR_MEMBERS_SELECTOR);
    tags.click(&settings::member_id("kit"));
    assert!(tags
        .calls()
        .contains(&Call::GetTagDefinition { tag_id: 900 }));
    assert!(tags.drawn(settings::EDITOR_DIALOG_ID));

    tags.click(settings::EDITOR_SHOW_ID);
    assert!(!tags.editor_open());
    tags.fade_out();
    // The settings are closed and the search is the tag.
    let settings_shown = tags
        .window
        .read_with(&tags.cx, |shell, _| shell.settings().is_some())
        .unwrap();
    assert!(!settings_shown);
    assert_eq!(
        crate::support::search_helpers::text(&tags.window, &mut tags.cx).trim(),
        "kit"
    );
}

#[gpui::test]
fn the_categories_card_adds_renames_moves_and_deletes_with_a_confirmation(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.take_calls();

    // Add: the field is emptied by the creation.
    tags.click(settings::NEW_CATEGORY_FIELD_ID);
    tags.type_text("things");
    tags.key("enter");
    assert!(tags.calls().contains(&Call::CreateTagCategory {
        name: "things".to_owned(),
        text_color: None,
        bg_color: None
    }));
    let field = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_new_category_input().clone());
    assert_eq!(tags.text(field), "");
    assert!(tags.drawn(&settings::category_control_id(CategoryControl::Row, 12)));

    // Rename: the pencil makes the field, Enter writes.
    tags.click(&settings::category_control_id(CategoryControl::Rename, 2));
    let input = tags
        .page()
        .read_with(&tags.cx, |page, _| {
            page.tags_category_rename_input().cloned()
        })
        .expect("the rename field");
    tags.set_text(&input, "locations");
    tags.take_calls();
    tags.key("enter");
    assert!(tags.calls().contains(&Call::UpdateTagCategory {
        category_id: 2,
        name: "locations".to_owned(),
        text_color: None,
        bg_color: None
    }));

    // Order: the first cannot go up, the last cannot go down.
    tags.take_calls();
    tags.click(&settings::category_control_id(CategoryControl::Up, 1));
    tags.click(&settings::category_control_id(CategoryControl::Down, 12));
    assert!(!tags
        .calls()
        .iter()
        .any(|call| matches!(call, Call::MoveTagCategory { .. })));
    tags.click(&settings::category_control_id(CategoryControl::Up, 2));
    assert!(tags.calls().contains(&Call::MoveTagCategory {
        category_id: 2,
        direction: TagCategoryMove::Up
    }));
    assert_eq!(
        tags.categories
            .lock()
            .unwrap()
            .iter()
            .map(|category| category.id)
            .collect::<Vec<_>>(),
        [2, 1, 12]
    );

    // Delete asks first; Cancel deletes nothing.
    tags.take_calls();
    tags.click(&settings::category_control_id(CategoryControl::Delete, 1));
    assert!(tags.drawn(settings::CATEGORY_DELETE_CONFIRM_ID));
    tags.click(settings::CATEGORY_DELETE_CANCEL_ID);
    tags.fade_out();
    assert!(!tags
        .calls()
        .iter()
        .any(|call| matches!(call, Call::DeleteTagCategory { .. })));
    tags.click(&settings::category_control_id(CategoryControl::Delete, 1));
    tags.click(settings::CATEGORY_DELETE_CONFIRM_ID);
    assert!(tags
        .calls()
        .contains(&Call::DeleteTagCategory { category_id: 1 }));
    tags.fade_out();
    assert!(!tags.drawn(&settings::category_control_id(CategoryControl::Row, 1)));
}

#[gpui::test]
fn a_category_s_default_colours_open_its_pickers_and_write_on_commit(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let pickers = settings::category_control_id(CategoryControl::Pickers, 2);
    assert!(!tags.drawn(&pickers));
    tags.click(&settings::category_control_id(CategoryControl::Colors, 2));
    assert!(tags.drawn(&pickers));
    tags.take_calls();

    let page = tags.page();
    let [text, _] = page.read_with(&tags.cx, |page, _| {
        let [text, background] = page.category_pickers().expect("the pickers");
        [text.clone(), background.clone()]
    });
    let hex = text.read_with(&tags.cx, |picker, _| picker.hex_input().clone());
    tags.set_text(&hex, "#00ff00ff");
    tags.cx.update(|window, cx| {
        let focus = hex.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    tags.key("enter");
    assert!(tags.calls().contains(&Call::UpdateTagCategory {
        category_id: 2,
        name: "places".to_owned(),
        text_color: Some(0x00ff_00ff),
        bg_color: None
    }));
    // A second click on the button closes the Disclosure drawer.
    tags.click(&settings::category_control_id(CategoryControl::Colors, 2));
    tags.wait(Duration::from_millis(160));
    assert!(!tags.drawn(&pickers));
}

/// The id of the rename field's wrapper of category `id` and the label it replaces.
fn rename_ids(id: i64) -> (String, String, String) {
    (
        settings::category_control_id(CategoryControl::Rename, id).to_string(),
        settings::category_control_id(CategoryControl::Name, id).to_string(),
        settings::category_control_id(CategoryControl::Label, id).to_string(),
    )
}

impl Tags {
    fn renaming(&mut self) -> Option<i64> {
        self.page()
            .read_with(&self.cx, |page, _| page.tags_category_renaming())
    }

    fn rename_input(&mut self) -> gpui::Entity<media_tagger_gpui::ui::text_input::TextInput> {
        self.page()
            .read_with(&self.cx, |page, _| {
                page.tags_category_rename_input().cloned()
            })
            .expect("the rename field")
    }

    fn category_writes(&self) -> usize {
        self.calls()
            .iter()
            .filter(|call| matches!(call, Call::UpdateTagCategory { .. }))
            .count()
    }
}

#[gpui::test]
fn the_pencil_turns_the_name_into_a_focused_field_and_enter_writes_it(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let (pencil, name, label) = rename_ids(2);
    // At rest the name is text and no category is edited.
    assert!(tags.drawn(&label));
    assert!(!tags.drawn(&name));
    assert_eq!(tags.renaming(), None);

    // The pencil makes the field: focused, accessible by name, the whole text selected.
    tags.click(&pencil);
    assert!(tags.drawn(&name));
    assert!(!tags.drawn(&label));
    assert_eq!(tags.renaming(), Some(2));
    let input = tags.rename_input();
    let focus = tags.cx.update(|_, cx| input.read(cx).focus_handle(cx));
    assert!(tags.cx.update(|window, _| focus.is_focused(window)));
    let (start, cursor, length, aria) = input.read_with(&tags.cx, |input, _| {
        (
            input.selection_start(),
            input.cursor(),
            input.text().len(),
            input.label().map(ToString::to_string),
        )
    });
    assert_eq!((start, cursor, length), (0, 6, 6), "\"places\" is selected");
    assert_eq!(aria.as_deref(), Some("Category name"));

    // Typing replaces the selection; Enter writes the name, the tile shows text again
    // and the focus is on the pencil.
    tags.take_calls();
    tags.type_text("sites");
    assert_eq!(tags.text(input.clone()), "sites");
    tags.key("enter");
    assert!(tags.calls().contains(&Call::UpdateTagCategory {
        category_id: 2,
        name: "sites".to_owned(),
        text_color: None,
        bg_color: None
    }));
    assert_eq!(tags.renaming(), None);
    assert!(tags.drawn(&label));
    assert!(!tags.drawn(&name));
    assert!(tags.drawn(settings::TAGS_SECTION_SELECTOR));
    assert!(
        tags.focused().is_some(),
        "the focus did not fall out of the window"
    );
}

#[gpui::test]
fn escape_and_a_click_elsewhere_cancel_the_rename_and_one_category_is_edited_at_a_time(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let (pencil, name, label) = rename_ids(2);
    tags.take_calls();

    // Escape restores the name and asks for nothing; the page stays.
    tags.click(&pencil);
    tags.type_text("sites");
    tags.key("escape");
    assert_eq!(tags.renaming(), None);
    assert!(tags.drawn(&label));
    assert!(!tags.drawn(&name));
    assert!(tags.drawn(settings::TAGS_SECTION_SELECTOR));
    assert_eq!(tags.category_writes(), 0);

    // The name typed before is gone: a new edit starts from the stored name.
    tags.click(&pencil);
    let input = tags.rename_input();
    assert_eq!(tags.text(input), "places");
    // Enter with the name unchanged writes nothing.
    tags.key("enter");
    assert_eq!(tags.category_writes(), 0);
    assert_eq!(tags.renaming(), None);

    // A click on another control (the filter field) is a blur: cancelled, nothing written.
    tags.click(&pencil);
    tags.type_text("sites");
    tags.click(settings::FILTER_FIELD_ID);
    assert_eq!(tags.renaming(), None);
    assert!(tags.drawn(&label));
    assert_eq!(tags.category_writes(), 0);

    // Tab out of the field is a keyboard blur: cancelled, nothing written. Focus events
    // need an active window.
    tags.cx.update(|window, _| window.activate_window());
    tags.settle();
    tags.click(&pencil);
    tags.type_text("sites");
    assert_eq!(tags.renaming(), Some(2));
    // Leaving the active window (`Alt+Tab`) and coming back keeps the draft.
    tags.cx.deactivate_window();
    tags.settle();
    assert_eq!(tags.renaming(), Some(2));
    tags.cx.update(|window, _| window.activate_window());
    tags.settle();
    assert_eq!(tags.renaming(), Some(2));
    tags.key("tab");
    assert_eq!(tags.renaming(), None);
    assert!(tags.drawn(&label));
    assert!(!tags.drawn(&name));
    assert_eq!(tags.category_writes(), 0);

    // The pencil of another category ends the first edit and starts its own.
    tags.click(&pencil);
    assert_eq!(tags.renaming(), Some(2));
    tags.click(&rename_ids(1).0);
    assert_eq!(tags.renaming(), Some(1));
    assert!(tags.drawn(&rename_ids(1).1));
    assert!(!tags.drawn(&name));
    assert!(tags.drawn(&label));
    assert_eq!(tags.category_writes(), 0);
}

#[gpui::test]
fn the_category_tiles_lie_one_per_row_as_wide_as_the_card(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let first = tags.bounds(&settings::category_control_id(CategoryControl::Row, 1));
    let second = tags.bounds(&settings::category_control_id(CategoryControl::Row, 2));
    // The test window is wide: one under the other, equal, each as wide as the card's
    // content.
    assert_eq!(first.left(), second.left());
    assert!(second.top() >= first.bottom());
    assert!((first.size.width - second.size.width).abs() < px(1.0));
    let card = tags.bounds(settings::CATEGORIES_CARD_SELECTOR);
    assert!(first.size.width > card.size.width - px(60.0));
    assert!(first.left() > card.left() && first.right() < card.right());
    let field = tags.bounds(settings::NEW_CATEGORY_FIELD_ID);
    assert!(
        field.left() > card.left() + px(260.0) && field.center().x > card.center().x,
        "the new-category field is at the right of the header"
    );

    // In a window of 700 px the tiles still lie one per row, as wide as the narrower
    // card, and the header's field wraps under the title.
    tags.cx.simulate_resize(gpui::size(px(700.0), px(900.0)));
    tags.settle();
    let first = tags.bounds(&settings::category_control_id(CategoryControl::Row, 1));
    let second = tags.bounds(&settings::category_control_id(CategoryControl::Row, 2));
    assert_eq!(first.left(), second.left());
    assert_eq!(first.size.width, second.size.width);
    assert!(second.top() >= first.bottom());
    let card = tags.bounds(settings::CATEGORIES_CARD_SELECTOR);
    assert!(first.size.width > card.size.width - px(60.0));
    let field = tags.bounds(settings::NEW_CATEGORY_FIELD_ID);
    assert!(
        field.left() < card.left() + px(60.0),
        "the field wraps under the title"
    );
}

#[gpui::test]
fn the_pickers_of_a_category_lie_under_the_tiles_as_wide_as_the_card(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.click(&settings::category_control_id(CategoryControl::Colors, 1));
    let first = tags.bounds(&settings::category_control_id(CategoryControl::Row, 1));
    let second = tags.bounds(&settings::category_control_id(CategoryControl::Row, 2));
    let pickers = tags.bounds(&settings::category_control_id(CategoryControl::Pickers, 1));
    assert!(pickers.top() >= first.bottom().max(second.bottom()));
    assert!(pickers.left() <= first.left() + px(1.0));
    assert!(pickers.right() >= second.right() - px(1.0));
    assert!((pickers.size.width - second.size.width).abs() < px(1.0));
}

#[gpui::test]
fn the_row_actions_edit_and_show_in_the_gallery_without_a_click_on_the_row(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.reveal_list();
    tags.take_calls();

    // Edit opens the modal of its own row, once.
    tags.click(&settings::row_edit_id("tag-1"));
    assert!(tags.editor_open());
    assert_eq!(tags.editor_tag(), Some(2));
    assert!(tags.drawn(settings::EDITOR_DIALOG_ID));
    assert_eq!(
        tags.calls()
            .iter()
            .filter(|call| matches!(call, Call::GetTagDefinition { tag_id: 2 }))
            .count(),
        1
    );
    tags.close_editor();
    assert!(!tags.editor_open());

    // Show in gallery searches the tag and closes the settings; the row did not take
    // the click, so no modal opened.
    tags.take_calls();
    tags.reveal_list();
    tags.click(&settings::row_gallery_id("tag-2"));
    assert!(!tags.editor_open());
    assert!(!tags
        .calls()
        .iter()
        .any(|call| matches!(call, Call::GetTagDefinition { .. })));
    let settings_shown = tags
        .window
        .read_with(&tags.cx, |shell, _| shell.settings().is_some())
        .unwrap();
    assert!(!settings_shown);
    assert_eq!(
        crate::support::search_helpers::text(&tags.window, &mut tags.cx).trim(),
        "tag-2"
    );
}

#[gpui::test]
fn tab_walks_a_row_then_its_edit_button_then_its_gallery_button(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.reveal_list();
    let page = tags.page();
    let row = page
        .read_with(&tags.cx, |page, _| page.tags_row_focus(1).cloned())
        .expect("the row of tag-0 is drawn");
    // Enter on the row opens the modal, as a click does.
    tags.focus(&row);
    tags.activate("enter");
    assert!(tags.editor_open());
    tags.key("escape");
    tags.fade_out();
    assert!(!tags.editor_open());

    // The row, then the edit button, then the gallery button.
    tags.reveal_list();
    tags.focus(&row);
    tags.key("tab");
    let edit = tags.focused().expect("the edit button");
    assert_ne!(edit, row);
    tags.key("tab");
    let gallery = tags.focused().expect("the gallery button");
    assert_ne!(gallery, edit);
    tags.activate("enter");
    assert!(!tags.editor_open());
    let settings_shown = tags
        .window
        .read_with(&tags.cx, |shell, _| shell.settings().is_some())
        .unwrap();
    assert!(!settings_shown, "the gallery button closed the settings");
    assert_eq!(
        crate::support::search_helpers::text(&tags.window, &mut tags.cx).trim(),
        "tag-0"
    );
}

#[gpui::test]
fn the_card_header_shows_the_total_while_the_list_has_rows_and_the_filter_chips_choose(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    // "N total" stands in the header of the card, above the filter bar and the table.
    let badge = tags.bounds(settings::TOTAL_BADGE_SELECTOR);
    let bar = tags.bounds(settings::FILTER_BAR_SELECTOR);
    let table = tags.bounds(settings::TABLE_SELECTOR);
    let new_tag = tags.bounds(settings::NEW_TAG_FIELD_ID);
    assert!(badge.bottom() <= bar.top());
    assert!(bar.bottom() <= table.top());
    assert!(badge.right() < new_tag.left());
    // The filter bar holds the name field and the chips in one box.
    let filter = tags.bounds(settings::FILTER_FIELD_ID);
    let chips = tags.bounds(settings::CATEGORY_FILTER_SELECTOR);
    assert!(filter.left() >= bar.left() && chips.right() <= bar.right());
    assert!(filter.right() <= chips.left());
    // The band names the columns over the rows.
    let header = tags.bounds(settings::TABLE_HEADER_SELECTOR);
    assert!((header.top() - table.top()).abs() <= px(1.0));
    assert!(tags.tags_page(|page| matches!(
        page.rows().state(),
        media_tagger_client::settings::tags::ListState::Rows(total) if total == TOTAL
    )));

    // The chosen chip is the model's filter: one click chooses, another moves it.
    assert_eq!(
        tags.tags_page(|page| page.category_filter()),
        TagCategoryFilter::All
    );
    tags.click(&settings::category_filter_id(
        TagCategoryFilter::Uncategorized,
    ));
    assert_eq!(
        tags.tags_page(|page| page.category_filter()),
        TagCategoryFilter::Uncategorized
    );
    tags.click(&settings::category_filter_id(TagCategoryFilter::Category(
        2,
    )));
    assert_eq!(
        tags.tags_page(|page| page.category_filter()),
        TagCategoryFilter::Category(2)
    );

    // No match: the badge and the table go, the filter bar stays.
    tags.click(&settings::category_filter_id(TagCategoryFilter::All));
    let filter = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_filter_input().clone());
    tags.set_text(&filter, "zzz");
    tags.wait(Duration::from_millis(260));
    assert!(!tags.drawn(settings::TOTAL_BADGE_SELECTOR));
    assert!(!tags.drawn(settings::TABLE_SELECTOR));
    assert!(tags.drawn(settings::FILTER_BAR_SELECTOR));
}

#[gpui::test]
fn a_row_is_46_px_with_a_line_between_rows_and_the_list_is_ten_rows_high(cx: &mut TestAppContext) {
    assert_eq!(TAG_ROW_HEIGHT, 46.0);
    assert_eq!(measures::LIST_HEIGHT, 10.0 * TAG_ROW_HEIGHT);
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let list = tags.reveal_list();
    assert_eq!(f32::from(list.size.height), 460.0);
    let first = tags.bounds(&settings::row_id("tag-0"));
    let second = tags.bounds(&settings::row_id("tag-1"));
    assert_eq!(f32::from(first.size.height), TAG_ROW_HEIGHT);
    assert_eq!(f32::from(second.top() - first.top()), TAG_ROW_HEIGHT);
    // Ten rows are in view: the tenth is drawn inside the list, the thirty-first is not.
    let tenth = tags.bounds(&settings::row_id("tag-9"));
    assert!(tenth.bottom() <= list.bottom() + px(0.5));
    assert!(!tags.drawn(&settings::row_id("tag-30")));

    // A list of fewer rows is as high as they are; one of eleven is capped at ten.
    let filter = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_filter_input().clone());
    tags.set_text(&filter, "tag-49");
    tags.wait(Duration::from_millis(260));
    let list = tags.reveal_list();
    assert_eq!(f32::from(list.size.height), measures::LIST_HEIGHT);
    tags.set_text(&filter, "tag-499");
    tags.wait(Duration::from_millis(260));
    let list = tags.reveal_list();
    assert_eq!(f32::from(list.size.height), TAG_ROW_HEIGHT);
}

#[gpui::test]
fn new_tag_creates_it_empties_the_field_and_opens_its_modal(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.click(&settings::category_filter_id(TagCategoryFilter::Category(
        2,
    )));
    tags.take_calls();
    tags.click(settings::NEW_TAG_FIELD_ID);
    tags.type_text("blond");
    tags.click(settings::NEW_TAG_ID);
    // In the category the filter shows.
    assert!(tags.calls().contains(&Call::CreateTag {
        name: "blond".to_owned(),
        category_id: Some(2)
    }));
    let field = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_new_tag_input().clone());
    assert_eq!(tags.text(field), "");
    assert!(tags.editor_open());
    assert!(tags
        .calls()
        .contains(&Call::GetTagDefinition { tag_id: 700 }));
}

#[gpui::test]
fn a_tag_with_many_members_draws_the_first_ones_and_counts_the_rest(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(6);
    tags.expand_advanced();
    tags.take_calls();
    tags.reveal(settings::EDITOR_MEMBERS_SELECTOR);
    let shown = media_tagger_client::settings::tags::MEMBERS_SHOWN as i64;
    assert!(tags.drawn(&settings::member_id("member-000")));
    assert!(tags.drawn(&settings::member_id(&format!("member-{:03}", shown - 1))));
    assert!(!tags.drawn(&settings::member_id(&format!("member-{shown:03}"))));
    assert!(tags.drawn(settings::EDITOR_MEMBERS_MORE_SELECTOR));
    // A tag with few members has no such line.
    tags.close_editor();
    tags.open_editor(3);
    tags.expand_advanced();
    tags.reveal(settings::EDITOR_MEMBERS_SELECTOR);
    assert!(!tags.drawn(settings::EDITOR_MEMBERS_MORE_SELECTOR));
    tags.close_editor();

    // Tab walks from chip to chip and the chips keep their focus handles.
    tags.open_editor(6);
    tags.expand_advanced();
    tags.reveal(settings::EDITOR_MEMBERS_SELECTOR);
    let page = tags.page();
    let first = page
        .read_with(&tags.cx, |page, _| {
            page.tags_member_focus(MEMBER_BASE).cloned()
        })
        .expect("the first member was drawn");
    tags.focus(&first);
    assert!(tags.cx.update(|window, _| first.is_focused(window)));
    tags.key("tab");
    let second = page
        .read_with(&tags.cx, |page, _| {
            page.tags_member_focus(MEMBER_BASE + 1).cloned()
        })
        .expect("the second member was drawn");
    assert!(tags.cx.update(|window, _| second.is_focused(window)));
    tags.key("shift-tab");
    assert!(tags.cx.update(|window, _| first.is_focused(window)));
    assert_eq!(
        page.read_with(&tags.cx, |page, _| page
            .tags_member_focus(MEMBER_BASE)
            .cloned()),
        Some(first)
    );
}

#[gpui::test]
fn scrolling_through_many_rows_keeps_the_focus_on_a_row_in_view(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let page = tags.page();
    let list = tags.reveal_list();
    // Ten rows at a time through 480 of the 500 rows: the page draws well over 400
    // different rows, and lets go of the handles of the ones it no longer draws.
    for _ in 0..48 {
        tags.wheel(list.center(), -(10.0 * TAG_ROW_HEIGHT));
    }
    assert!(tags.list_scroll_top() > 450.0 * TAG_ROW_HEIGHT);
    let kept = page.read_with(&tags.cx, |page, _| page.tags_focus_count());
    assert!(
        kept < 250,
        "the handles of the rows out of view are let go: {kept}"
    );

    // A row in view takes the focus and keeps it, and its handle, while the list moves
    // a little and is drawn again.
    let first = (tags.list_scroll_top() / TAG_ROW_HEIGHT) as i64;
    let id = first + 4;
    let focus = page
        .read_with(&tags.cx, |page, _| page.tags_row_focus(id).cloned())
        .expect("the row is in view");
    tags.focus(&focus);
    assert!(tags.cx.update(|window, _| focus.is_focused(window)));
    tags.wheel(list.center(), TAG_ROW_HEIGHT);
    tags.wheel(list.center(), -TAG_ROW_HEIGHT);
    assert_eq!(
        page.read_with(&tags.cx, |page, _| page.tags_row_focus(id).cloned()),
        Some(focus.clone()),
        "the row has the same handle"
    );
    assert!(
        tags.cx.update(|window, _| focus.is_focused(window)),
        "the row keeps the focus"
    );
}

#[gpui::test]
fn the_filter_field_shows_the_filter_the_page_kept_when_the_settings_open_again(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let filter = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_filter_input().clone());
    tags.set_text(&filter, "tag-1");
    tags.wait(Duration::from_millis(260));
    tags.send(RuntimeInput::CloseSettings);
    tags.fade_out();
    tags.take_calls();
    tags.send(RuntimeInput::OpenSettings);
    let filter = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_filter_input().clone());
    assert_eq!(tags.text(filter), "tag-1");
    tags.wait(Duration::from_millis(260));
    // Showing the field did not ask for a filter again.
    assert!(tags
        .definition_reads()
        .iter()
        .all(|(query, _, _)| query == "tag-1"));
}

#[gpui::test]
fn the_name_field_of_the_modal_follows_a_language_change(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    let name = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tag_editor_name().cloned())
        .expect("the name field was made");
    let label = |tags: &mut Tags| {
        name.read_with(&tags.cx, |input, _| {
            input.label().map(|label| label.to_string())
        })
    };
    assert_eq!(label(&mut tags).as_deref(), Some("Name"));
    tags.send(RuntimeInput::SetLanguage(Language::Pl));
    assert_eq!(label(&mut tags).as_deref(), Some("Nazwa"));
}

#[gpui::test]
fn the_modal_keeps_the_focus_and_gives_it_back_to_the_row_on_escape(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let page = tags.page();
    // Open it from the keyboard: the row takes the focus and Enter opens it.
    let focus = page
        .read_with(&tags.cx, |page, _| page.tags_row_focus(3).cloned())
        .expect("row 3 was drawn");
    tags.focus(&focus);
    tags.activate("enter");
    assert!(tags.editor_open());
    // The dialog fades in and takes the focus one frame later.
    tags.wait(Duration::from_millis(300));
    let modal = page.read_with(&tags.cx, |page, _| page.tag_editor_modal().clone());
    let inside = |tags: &mut Tags| {
        tags.cx
            .update(|window, cx| modal.read(cx).focus_handle(cx).contains_focused(window, cx))
    };
    assert!(inside(&mut tags), "the modal takes the focus");
    for _ in 0..40 {
        tags.key("tab");
        assert!(inside(&mut tags), "Tab stays in the modal");
    }
    tags.key("escape");
    assert!(!tags.editor_open());
    tags.fade_out();
    assert!(
        tags.cx.update(|window, _| focus.is_focused(window)),
        "the row has the focus again"
    );
}

#[gpui::test]
fn tab_leaves_the_navigation_for_the_controls_of_the_page(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let page = tags.page();
    let nav = page.read_with(&tags.cx, |page, _| {
        SettingsSection::ALL.map(|section| page.nav_focus(section).clone())
    });
    let last = nav[SettingsSection::Tags.index()].clone();
    tags.cx.update(|window, cx| window.focus(&last, cx));
    tags.key("tab");
    // The next stop of the Tab round is a link, then the page's own controls; walk to
    // the end of the links and the next stop is a control of the page.
    let mut stops = 0;
    while tags
        .cx
        .update(|window, _| nav.iter().any(|handle| handle.is_focused(window)))
    {
        tags.key("tab");
        stops += 1;
        assert!(stops < 12, "the links end");
    }
    let in_page = tags.cx.update(|window, cx| window.focused(cx).is_some());
    assert!(in_page);
}

#[gpui::test]
fn the_unsent_text_of_the_meta_tag_field_does_not_follow_the_modal_to_another_tag(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.expand_advanced();
    let meta = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tag_editor_meta().cloned())
        .expect("the meta-tag editor");
    tags.cx
        .update(|window, cx| meta.update(cx, |editor, cx| editor.focus(window, cx)));
    tags.type_text("blond");
    let draft = |tags: &Tags| meta.read_with(&tags.cx, |editor, cx| editor.draft(cx).to_owned());
    assert_eq!(draft(&tags), "blond");

    // A member chip opens the modal of another tag over this one.
    tags.reveal(settings::EDITOR_MEMBERS_SELECTOR);
    tags.click(&settings::member_id("kit"));
    assert!(tags
        .calls()
        .contains(&Call::GetTagDefinition { tag_id: 900 }));
    assert_eq!(draft(&tags), "", "the text belonged to the other tag");

    // Typed again, closed and opened for the same tag: the field starts empty too.
    tags.expand_advanced();
    tags.cx
        .update(|window, cx| meta.update(cx, |editor, cx| editor.focus(window, cx)));
    tags.type_text("fair");
    assert_eq!(draft(&tags), "fair");
    tags.close_editor();
    tags.open_editor(4);
    assert_eq!(draft(&tags), "");
}

#[gpui::test]
fn a_new_tag_that_changes_the_total_keeps_the_scroll_of_the_list(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let list = tags.reveal_list();
    tags.wheel(list.center(), -(200.0 * TAG_ROW_HEIGHT));
    let before = tags.list_scroll_top();
    assert!(before > 150.0 * TAG_ROW_HEIGHT);
    tags.take_calls();

    tags.send(RuntimeInput::TagsPage(TagsInput::Command(
        TagsCommand::CreateTag {
            name: "blond".into(),
            category_id: None,
        },
    )));
    tags.wait(Duration::from_millis(50));
    assert!(
        !tags.definition_reads().is_empty(),
        "the list was read again with its new total"
    );
    tags.close_editor();
    assert_eq!(
        tags.list_scroll_top(),
        before,
        "the list stays where it was"
    );
}

#[gpui::test]
fn the_page_says_so_while_the_library_is_under_maintenance(cx: &mut TestAppContext) {
    use media_tagger_client::library::{LibraryInput, LibraryReset, Ticket};
    let mut tags = Tags::open(ThemeName::Dark, cx);
    assert!(!tags.drawn(settings::MAINTENANCE_NOTICE_SELECTOR));
    tags.send(RuntimeInput::library(LibraryInput::BeginMaintenance {
        ticket: Ticket(900),
    }));
    assert!(tags.drawn(settings::MAINTENANCE_NOTICE_SELECTOR));
    tags.send(RuntimeInput::library(LibraryInput::EndMaintenance {
        ticket: Ticket(900),
        reset: Some(LibraryReset::Restored),
    }));
    assert!(!tags.drawn(settings::MAINTENANCE_NOTICE_SELECTOR));
}

impl Tags {
    /// Scripts what a rename, a merge and a delete need: "cat" (901) is the one name
    /// another tag has; the library and its known tags read again after each.
    fn script_operations(&mut self) {
        self.fixture
            .backend
            .on_find_tag_definition(|name| Ok((name == "cat").then(|| row_of(901))))
            .on_rename_tag(|id, name| {
                let merged = name == "cat";
                Ok(RenameTagSummary {
                    tag: if merged {
                        info(901)
                    } else {
                        TagInfo::plain(id, name)
                    },
                    merged,
                    assets_updated: (id * 2) as usize,
                    revision: 5,
                })
            })
            .on_delete_tag(|id| {
                Ok(DeleteTagSummary {
                    assets_updated: (id * 2) as usize,
                    revision: 6,
                })
            })
            .on_list_tags(|_, _, _| {
                Ok(TagListPage {
                    items: Vec::new(),
                    total: 0,
                })
            });
    }

    fn editor_tag(&mut self) -> Option<i64> {
        self.window
            .read_with(&self.cx, |shell, cx| {
                shell
                    .runtime()
                    .read(cx)
                    .model()
                    .tags_page()
                    .editor()
                    .map(|editor| editor.tag_id())
            })
            .unwrap()
    }

    fn name_input(&mut self) -> gpui::Entity<media_tagger_gpui::ui::text_input::TextInput> {
        self.page()
            .read_with(&self.cx, |page, _| page.tag_editor_name().cloned())
            .expect("the name field")
    }

    /// Types `name` into the modal's name field and presses Enter in it.
    fn rename_with_enter(&mut self, name: &str) {
        let input = self.name_input();
        self.set_text(&input, name);
        self.cx.update(|window, cx| {
            let focus = input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        self.key("enter");
    }

    fn tags_page<T>(
        &mut self,
        read: impl FnOnce(&media_tagger_client::settings::tags::TagsPage) -> T,
    ) -> T {
        self.window
            .read_with(&self.cx, |shell, cx| {
                read(shell.runtime().read(cx).model().tags_page())
            })
            .unwrap()
    }

    /// The line of the runner's tags section, in English.
    fn operation_line(&mut self) -> String {
        self.window
            .read_with(&self.cx, |shell, cx| {
                shell
                    .runtime()
                    .read(cx)
                    .model()
                    .settings()
                    .status(media_tagger_client::settings::OperationSection::Tags)
                    .message
                    .resolve(&media_tagger_client::i18n::I18n::new(Language::En))
            })
            .unwrap()
    }
}

#[gpui::test]
fn enter_in_the_name_field_renames_a_tag_and_the_modal_stays_on_it(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.script_operations();
    tags.open_editor(3);
    tags.take_calls();

    tags.rename_with_enter("Blond");
    let calls = tags.calls();
    assert!(calls.contains(&Call::FindTagDefinition {
        name: "blond".to_owned()
    }));
    assert!(calls.contains(&Call::RenameTag {
        tag_id: 3,
        new_name: "blond".to_owned()
    }));
    assert!(
        !tags.drawn(settings::MERGE_CONFIRM_ID),
        "a free name asks nothing"
    );
    assert_eq!(tags.editor_tag(), Some(3));
    assert_eq!(
        tags.operation_line(),
        "Tag \"tag-2\" renamed to \"blond\". Media updated: 6."
    );
}

#[gpui::test]
fn a_taken_name_asks_to_merge_first_and_the_modal_then_shows_the_target(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.script_operations();
    tags.open_editor(3);
    tags.take_calls();

    tags.rename_with_enter("cat");
    assert!(tags.drawn(settings::MERGE_CONFIRM_ID));
    assert!(tags.drawn(settings::MERGE_MESSAGE_SELECTOR));
    let confirm = tags
        .tags_page(|page| page.merge_confirm())
        .expect("the merge is asked about");
    assert_eq!(
        (
            confirm.from.as_str(),
            confirm.from_count,
            confirm.to.as_str(),
            confirm.to_count
        ),
        ("tag-2", 6, "cat", 1802)
    );
    assert!(!tags
        .calls()
        .iter()
        .any(|call| call.method() == "rename_tag"));

    // Escape closes the confirmation alone; the modal stays.
    tags.key("escape");
    tags.fade_out();
    assert!(!tags.drawn(settings::MERGE_CONFIRM_ID));
    assert_eq!(tags.editor_tag(), Some(3));

    tags.click(settings::EDITOR_RENAME_ID);
    assert!(tags.drawn(settings::MERGE_CONFIRM_ID));
    tags.click(settings::MERGE_CONFIRM_ID);
    assert!(tags.calls().contains(&Call::RenameTag {
        tag_id: 3,
        new_name: "cat".to_owned()
    }));
    tags.fade_out();
    assert!(!tags.drawn(settings::MERGE_CONFIRM_ID));
    assert_eq!(tags.editor_tag(), Some(901), "the modal shows the target");
    let input = tags.name_input();
    assert_eq!(tags.text(input), "cat");
    assert!(tags.drawn(settings::EDITOR_NOTICE_SELECTOR));
}

#[gpui::test]
fn delete_tag_asks_with_the_media_count_and_closes_the_modal(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Light, cx);
    tags.script_operations();
    tags.open_editor(3);
    tags.take_calls();

    tags.click(settings::EDITOR_DELETE_ID);
    assert!(tags.drawn(settings::TAG_DELETE_CONFIRM_ID));
    assert!(tags.drawn(settings::TAG_DELETE_MESSAGE_SELECTOR));
    let confirm = tags
        .tags_page(|page| page.tag_delete_confirm())
        .expect("the delete is asked about");
    assert_eq!((confirm.name.as_str(), confirm.media_count), ("tag-2", 6));
    assert!(tags.calls().contains(&Call::GetTagDefinition { tag_id: 3 }));

    // Cancel deletes nothing and leaves the modal.
    tags.click(settings::TAG_DELETE_CANCEL_ID);
    tags.fade_out();
    assert!(!tags.drawn(settings::TAG_DELETE_CONFIRM_ID));
    assert!(tags.editor_open());
    assert!(!tags
        .calls()
        .iter()
        .any(|call| call.method() == "delete_tag"));

    tags.click(settings::EDITOR_DELETE_ID);
    tags.click(settings::TAG_DELETE_CONFIRM_ID);
    assert!(tags.calls().contains(&Call::DeleteTag { tag_id: 3 }));
    assert!(!tags.editor_open());
    tags.fade_out();
    assert!(!tags.drawn(settings::EDITOR_DIALOG_ID));
    assert!(!tags.drawn(settings::TAG_DELETE_CONFIRM_ID));
    assert!(tags.drawn(settings::TAGS_STATUS_SELECTOR));
    assert_eq!(
        tags.operation_line(),
        "Tag \"tag-2\" deleted. Media it was removed from: 6."
    );
}

#[gpui::test]
fn a_refused_name_is_the_modals_line_and_keeps_what_was_typed(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.script_operations();
    tags.open_editor(3);
    tags.take_calls();
    tags.rename_with_enter("two words");
    assert!(tags.drawn(settings::EDITOR_NOTICE_SELECTOR));
    assert!(tags.calls().is_empty());
    let input = tags.name_input();
    assert_eq!(tags.text(input), "two words");
}

#[gpui::test]
fn anchored_delete_popover_escape_closes_only_popover_and_restores_focus(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.script_operations();
    tags.open_editor(3);
    tags.take_calls();

    tags.click(settings::EDITOR_DELETE_ID);
    assert!(tags.drawn(settings::TAG_DELETE_POPOVER_SELECTOR));
    let popover = tags.bounds(settings::TAG_DELETE_POPOVER_SELECTOR);
    let trigger = tags.bounds(settings::EDITOR_DELETE_ID);
    assert!(
        (f32::from(popover.size.width) - measures::DELETE_POPOVER_WIDTH).abs() <= 2.0,
        "anchored delete popover is 260px wide: {popover:?}"
    );
    assert!(
        popover.bottom() <= trigger.top() + px(1.0),
        "anchored above Delete tag trigger: {popover:?} vs {trigger:?}"
    );

    // Escape closes ONLY the delete popover, keeps Tag Editor open, and restores focus to Delete tag.
    tags.key("escape");
    tags.fade_out();
    assert!(!tags.drawn(settings::TAG_DELETE_POPOVER_SELECTOR));
    assert!(
        tags.editor_open(),
        "Tag Editor stays open on popover Escape"
    );
    let delete_focus = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tag_editor_delete_focus().cloned())
        .expect("Delete tag focus handle");
    assert_eq!(
        tags.focused(),
        Some(delete_focus),
        "focus returns to Delete tag button"
    );
    assert!(!tags
        .calls()
        .iter()
        .any(|call| call.method() == "delete_tag"));
}

#[gpui::test]
fn advanced_disclosure_cancels_active_drag_on_slot_switch_and_collapse(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    tags.expand_advanced();

    let page = tags.page();
    let [_, background] = page.read_with(&tags.cx, |page, _| {
        let [text, background] = page.tag_editor_pickers().expect("the pickers");
        [text.clone(), background.clone()]
    });

    // Start dragging on the Background colour field.
    tags.reveal(settings::EDITOR_BACKGROUND_COLOR_SELECTOR);
    let area = tags.bounds(settings::EDITOR_BACKGROUND_COLOR_SELECTOR);
    let from = point(area.left() + px(25.), area.top() + px(25.));
    tags.cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    tags.settle();
    let after_down = background.read_with(&tags.cx, |picker, _| *picker.state());

    // Switch to Text colour while dragging: cancels the Background drag so later moves
    // do not keep mutating the Background picker.
    tags.pick_slot(ColorSlot::Text);
    assert_eq!(tags.slot(), ColorSlot::Text);
    tags.cx.simulate_mouse_move(
        point(from.x + px(60.), from.y + px(20.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    tags.settle();
    assert_eq!(
        background.read_with(&tags.cx, |picker, _| *picker.state()),
        after_down,
        "slot switch cancelled the Background picker drag"
    );

    // Switch back to Background, start another drag, and collapse Advanced: also cancels drag.
    tags.pick_slot(ColorSlot::Background);
    tags.reveal(settings::EDITOR_BACKGROUND_COLOR_SELECTOR);
    let area = tags.bounds(settings::EDITOR_BACKGROUND_COLOR_SELECTOR);
    let from = point(area.left() + px(20.), area.top() + px(20.));
    tags.cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    tags.settle();
    let before_collapse = background.read_with(&tags.cx, |picker, _| *picker.state());
    tags.collapse_advanced();
    assert!(!tags.drawn(settings::EDITOR_ADVANCED_PANEL_SELECTOR));
    tags.cx.simulate_mouse_move(
        point(from.x + px(70.), from.y + px(25.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    tags.settle();
    assert_eq!(
        background.read_with(&tags.cx, |picker, _| *picker.state()),
        before_collapse,
        "collapsing Advanced cancelled the active drag"
    );
}

#[gpui::test]
fn filtered_empty_state_offers_clear_filters_and_restores_the_table(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let filter = tags
        .page()
        .read_with(&tags.cx, |page, _| page.tags_filter_input().clone());
    tags.click(&settings::category_filter_id(TagCategoryFilter::Category(
        2,
    )));
    tags.set_text(&filter, "nonexistent-tag-xyz");
    tags.wait(Duration::from_millis(260));
    assert!(tags.drawn(settings::LIST_EMPTY_SELECTOR));
    assert!(tags.drawn(settings::LIST_CLEAR_FILTERS_ID));
    assert!(tags.drawn(settings::FILTER_CLEAR_ID));
    assert!(!tags.drawn(settings::TABLE_SELECTOR));

    tags.click(settings::LIST_CLEAR_FILTERS_ID);
    tags.wait(Duration::from_millis(260));
    assert_eq!(tags.text(filter), "");
    assert_eq!(
        tags.tags_page(|page| page.category_filter()),
        TagCategoryFilter::All
    );
    assert!(tags.drawn(settings::TABLE_SELECTOR));
    assert!(tags.drawn(&settings::row_id("tag-0")));
}

#[gpui::test]
fn tags_page_exposes_single_primary_cta_and_advanced_e2e_target(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    // Verify the Tags page renders within the 740px Split-Pane canvas.
    let section = tags.bounds(settings::TAGS_SECTION_SELECTOR);
    assert!(
        f32::from(section.size.width) <= 742.0,
        "Tags page aligned to 740px Split-Pane canvas: {section:?}"
    );
    assert!(tags.drawn(settings::ADD_CATEGORY_ID));
    assert!(tags.drawn(settings::NEW_TAG_ID));

    // Verify source invariant: on the Tags page, `+ New tag` is the sole Primary CTA
    // (and inside Tag Editor, `Show in gallery` is the sole Primary CTA).
    let src = include_str!("../../src/views/settings/tags.rs");
    let primary_count = src.matches("ButtonVariant::Primary").count();
    assert_eq!(
        primary_count, 2,
        "expected exactly 2 ButtonVariant::Primary sites (+ New tag on page, Show in gallery in Tag Editor), found {primary_count}"
    );

    // Verify the deterministic `@control:tag-editor-advanced` E2E target is mounted.
    tags.open_editor(3);
    assert!(tags.drawn(settings::EDITOR_ADVANCED_TRIGGER_ID));
    assert!(src.contains("trigger_target(\"tag-editor-advanced\")"));
}

#[gpui::test]
fn long_tag_name_truncates_in_compact_header_without_pushing_badge_or_close(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    let name = tags.name_input();
    tags.set_text(
        &name,
        "extremely-long-tag-name-that-must-truncate-cleanly-inside-the-460px-header",
    );

    let dialog = tags.bounds(settings::EDITOR_DIALOG_ID);
    let chip = tags.bounds(settings::EDITOR_LIVE_CHIP_SELECTOR);
    let badge = tags.bounds(settings::EDITOR_MEDIA_COUNT_SELECTOR);
    let close = tags.bounds(media_tagger_gpui::ui::modal::HEADER_CLOSE_SELECTOR);

    assert!(
        chip.right() <= badge.left() + px(1.0),
        "live chip truncates before usage badge: {chip:?} vs {badge:?}"
    );
    assert!(
        badge.right() <= close.left() + px(1.0),
        "usage badge never collides with close button: {badge:?} vs {close:?}"
    );
    assert!(
        close.right() <= dialog.right() + px(1.0),
        "close button stays inside the 460px modal: {close:?} vs {dialog:?}"
    );
}

#[gpui::test]
fn delete_popover_scrim_blocks_clicks_and_tag_switch_resets_scroll_and_popover(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.script_operations();
    tags.open_editor(3);

    // Clicking outside the delete popover hits its scrim, cancels only the popover,
    // and does not click through to the Tag Editor underneath.
    tags.click(settings::EDITOR_DELETE_ID);
    assert!(tags.drawn(settings::TAG_DELETE_POPOVER_SELECTOR));
    assert!(tags.drawn(settings::TAG_DELETE_SCRIM_SELECTOR));
    let show_btn = tags.bounds(settings::EDITOR_SHOW_ID);
    tags.cx.simulate_click(show_btn.center(), Modifiers::none());
    tags.settle();
    tags.fade_out();
    assert!(!tags.drawn(settings::TAG_DELETE_POPOVER_SELECTOR));
    assert!(
        tags.editor_open(),
        "scrim blocked click-through to Show in gallery"
    );

    // Scroll down in Advanced mode, open Delete popover, and switch to another tag:
    // scroll resets to top, delete popover snaps closed immediately (0ms), and Name gets focus.
    tags.expand_advanced();
    tags.cx.simulate_resize(gpui::size(px(1440.0), px(560.0)));
    tags.settle();
    tags.reveal(settings::EDITOR_MEMBERS_SELECTOR);
    let scrolled = tags.page().read_with(&tags.cx, |page, _| {
        page.tag_editor_scroll().handle.offset().y
    });
    assert!(scrolled < px(0.0), "body was scrolled before tag switch");

    tags.click(settings::EDITOR_DELETE_ID);
    assert!(tags.drawn(settings::TAG_DELETE_POPOVER_SELECTOR));

    tags.send(RuntimeInput::TagsPage(TagsInput::Command(
        TagsCommand::OpenEditor(900),
    )));
    assert_eq!(tags.editor_tag(), Some(900));
    assert!(
        !tags.drawn(settings::TAG_DELETE_POPOVER_SELECTOR),
        "stale delete popover snapped closed on tag switch"
    );
    let reset_scroll = tags.page().read_with(&tags.cx, |page, _| {
        page.tag_editor_scroll().handle.offset().y
    });
    assert_eq!(reset_scroll, px(0.0), "body scroll reset on tag switch");
    let name_focus = tags.name_focus();
    assert_eq!(
        tags.focused(),
        Some(name_focus),
        "new tag receives focus on Name field rather than Delete button"
    );
}

#[gpui::test]
fn category_color_drawer_can_be_reopened_mid_close(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let colors_btn = settings::category_control_id(CategoryControl::Colors, 2);
    tags.click(&colors_btn);
    tags.wait(Duration::from_millis(200));
    assert_eq!(
        tags.page()
            .read_with(&tags.cx, |page, _| page.category_colors_open()),
        Some(2)
    );

    // Begin closing (110ms) and click the drawer bar mid-transition (~45ms).
    tags.click(&colors_btn);
    tags.wait(Duration::from_millis(45));
    assert_eq!(
        tags.page()
            .read_with(&tags.cx, |page, _| page.category_colors_open()),
        None
    );
    assert!(tags.drawn(settings::CATEGORY_COLORS_DRAWER_SELECTOR));
    let drawer = tags.bounds(settings::CATEGORY_COLORS_DRAWER_SELECTOR);
    tags.cx.simulate_click(
        point(drawer.left() + px(40.0), drawer.top() + px(16.0)),
        Modifiers::none(),
    );
    tags.settle();
    tags.wait(Duration::from_millis(200));
    assert_eq!(
        tags.page()
            .read_with(&tags.cx, |page, _| page.category_colors_open()),
        Some(2),
        "clicking drawer header during 110ms close reopens it cleanly"
    );
}

/// Regression: clicking a quick color swatch or category chip in Tag Editor keeps the
/// transient `Saving…` indicator inline in the fixed-height header, so the vertically
/// centered modal's `origin.y` and `size.height` never shift (`0.0px`) during or after save.
#[gpui::test]
fn tag_editor_modal_height_and_position_stay_fixed_while_saving_color_or_category(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.open_editor(3);
    let before = tags.bounds(settings::EDITOR_DIALOG_ID);

    // Click a quick color swatch while holding the backend reply (`writing == true`).
    tags.click_held("color-swatch-0");
    assert!(
        tags.tags_page(|page| page.writing()),
        "swatch click enters writing state"
    );
    assert!(
        tags.drawn(settings::EDITOR_LOADER_SELECTOR),
        "inline saving indicator is still shown in the header"
    );
    let during_color = tags.bounds(settings::EDITOR_DIALOG_ID);
    assert_eq!(
        during_color.origin.y, before.origin.y,
        "modal origin.y must not shift during color save ({before:?} vs {during_color:?})"
    );
    assert_eq!(
        during_color.size.height, before.size.height,
        "modal height must not grow during color save ({before:?} vs {during_color:?})"
    );

    tags.settle();
    assert!(!tags.tags_page(|page| page.writing()));
    assert!(!tags.drawn(settings::EDITOR_LOADER_SELECTOR));
    let after_color = tags.bounds(settings::EDITOR_DIALOG_ID);
    assert_eq!(after_color.origin.y, before.origin.y);
    assert_eq!(after_color.size.height, before.size.height);

    // Click a category chip while holding the backend reply (`writing == true`).
    let cat_id = settings::category_choice_id(Some(2));
    tags.click_held(&cat_id);
    assert!(
        tags.tags_page(|page| page.writing()),
        "category click enters writing state"
    );
    assert!(tags.drawn(settings::EDITOR_LOADER_SELECTOR));
    let during_cat = tags.bounds(settings::EDITOR_DIALOG_ID);
    assert_eq!(
        during_cat.origin.y, before.origin.y,
        "modal origin.y must not shift during category save ({before:?} vs {during_cat:?})"
    );
    assert_eq!(
        during_cat.size.height, before.size.height,
        "modal height must not grow during category save ({before:?} vs {during_cat:?})"
    );

    tags.settle();
    let after_cat = tags.bounds(settings::EDITOR_DIALOG_ID);
    assert_eq!(after_cat.origin.y, before.origin.y);
    assert_eq!(after_cat.size.height, before.size.height);
}

#[gpui::test]
fn reset_color_keeps_focus_in_tag_editor_modal_and_inline_rename_survives_window_deactivation(
    cx: &mut TestAppContext,
) {
    use gpui::Focusable as _;

    let mut tags = Tags::open(ThemeName::Dark, cx);

    // 1. Inline category rename must survive OS window deactivation (`Alt+Tab`), and still
    //    cancel on Escape or outside click inside the window.
    let (pencil, name, _label) = rename_ids(2);
    tags.click(&pencil);
    tags.type_text("draft-name");
    assert_eq!(tags.renaming(), Some(2));
    tags.cx.update(|window, cx| {
        window.blur(cx);
        window.refresh();
    });
    tags.settle();
    assert_eq!(
        tags.renaming(),
        Some(2),
        "inline category rename must stay open across window deactivation / blur"
    );
    assert!(tags.drawn(&name));
    let rename_input = tags.rename_input();
    tags.cx.update(|window, cx| {
        let handle = rename_input.focus_handle(cx);
        window.focus(&handle, cx);
    });
    tags.settle();
    tags.key("escape");
    assert_eq!(tags.renaming(), None);

    // 2. Clicking Reset color inside Tag Editor disables the Reset button, yet focus must
    //    stay inside TagEditorDialog rather than dropping to the shell.
    tags.open_editor(3);
    tags.click("color-swatch-0");
    assert!(tags.drawn(settings::EDITOR_BASIC_RESET_COLOR_ID));
    tags.click(settings::EDITOR_BASIC_RESET_COLOR_ID);
    let page = tags.page();
    let modal_focused = tags.cx.update(|window, cx| {
        page.read(cx)
            .tag_editor_modal()
            .focus_handle(cx)
            .contains_focused(window, cx)
    });
    assert!(
        modal_focused,
        "clicking Reset color must keep focus inside TagEditorDialog"
    );
}

#[gpui::test]
fn closing_tag_editor_while_delete_popover_is_open_forgets_popover_layer_and_restores_focus(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.script_operations();
    tags.reveal_list();
    let row = settings::row_id(&row_of(3).tag.name);
    tags.click(&row);
    assert!(tags.editor_open());

    // Open the anchored delete popover (a stacked modal layer above the Tag Editor modal).
    tags.click(settings::EDITOR_DELETE_ID);
    assert!(tags.drawn(settings::TAG_DELETE_POPOVER_SELECTOR));
    let layers_with_popover = tags
        .cx
        .update(|_, cx| media_tagger_gpui::ui::layers::layer_ids(cx).len());
    assert!(
        layers_with_popover >= 2,
        "editor modal and delete popover layers should both be registered"
    );

    // Close the parent Tag Editor while the delete popover is still open.
    tags.send(RuntimeInput::TagsPage(TagsInput::Command(
        TagsCommand::CloseEditor,
    )));
    tags.fade_out();
    assert!(!tags.editor_open());
    assert!(!tags.drawn(settings::TAG_DELETE_POPOVER_SELECTOR));
    assert!(
        !tags
            .cx
            .update(|_, cx| media_tagger_gpui::ui::layers::has_modal(cx)),
        "no modal layer should remain after closing the Tag Editor"
    );
    // Focus should be restored to the tag row (not stranded on root) because the child
    // popover layer was forgotten before the parent modal layer released.
    let focused_after = tags.focused();
    assert!(
        focused_after.is_some(),
        "focus must be restored to the opener when editor closes with delete popover open"
    );
    let root_focus = tags
        .cx
        .update(|_, cx| media_tagger_gpui::ui::layers::root_focus_handle(cx));
    assert_ne!(
        focused_after,
        Some(root_focus),
        "focus must return to the page opener rather than staying on the layer root"
    );
}

/// Regression (BUG-10): clicking the active category's rename pencil toggles inline rename
/// closed instead of immediately reopening it; clicking another category's pencil still
/// switches inline rename cleanly to that category.
#[gpui::test]
fn clicking_active_category_rename_pencil_toggles_closed_and_other_pencil_switches(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let pencil_1 = settings::category_control_id(CategoryControl::Rename, 1);
    let field_1 = settings::category_control_id(CategoryControl::Name, 1);
    let label_1 = settings::category_control_id(CategoryControl::Label, 1);
    let pencil_2 = settings::category_control_id(CategoryControl::Rename, 2);
    let field_2 = settings::category_control_id(CategoryControl::Name, 2);

    // First click opens inline rename on category 1.
    tags.click(&pencil_1);
    assert_eq!(tags.renaming(), Some(1));
    assert!(tags.drawn(&field_1));

    // Second click on the same active pencil toggles inline rename closed.
    tags.click(&pencil_1);
    assert_eq!(
        tags.renaming(),
        None,
        "second click on active pencil must close inline rename"
    );
    assert!(!tags.drawn(&field_1));
    assert!(tags.drawn(&label_1));

    // Third click reopens inline rename on category 1.
    tags.click(&pencil_1);
    assert_eq!(tags.renaming(), Some(1));
    assert!(tags.drawn(&field_1));

    // Clicking a different category's pencil while category 1 is active switches to category 2.
    tags.click(&pencil_2);
    assert_eq!(
        tags.renaming(),
        Some(2),
        "clicking a different category's pencil must switch inline rename to that category"
    );
    assert!(!tags.drawn(&field_1));
    assert!(tags.drawn(&field_2));
}

/// Regression (BUG-24a): pasting an icon in the Tag Editor renders the 120ms accent
/// paste-pulse ring extending outside the live chip without an `overflow_hidden` clip on
/// `header_left`, and unmounts it once the 120ms pulse completes.
#[gpui::test]
fn tag_editor_paste_pulse_ring_renders_unclipped_around_live_chip(cx: &mut TestAppContext) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    tags.fixture.backend.on_set_tag_icon_bytes(|id, _| {
        Ok(TagInfo {
            icon_version: Some(9),
            ..info(id)
        })
    });
    tags.open_editor(3);
    assert!(!tags.drawn(settings::EDITOR_LIVE_CHIP_PULSE_SELECTOR));

    let image = ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, b"png".to_vec()));
    tags.cx.update(|_, cx| cx.write_to_clipboard(image));
    tags.key("ctrl-v");

    // Advance one frame (without crossing 120ms) so the pulse ring is active.
    assert!(
        tags.drawn(settings::EDITOR_LIVE_CHIP_PULSE_SELECTOR),
        "120ms paste-pulse ring must draw after pasted icon lands"
    );
    let dialog = tags.bounds(settings::EDITOR_DIALOG_ID);
    let chip = tags.bounds(settings::EDITOR_LIVE_CHIP_SELECTOR);
    let pulse = tags.bounds(settings::EDITOR_LIVE_CHIP_PULSE_SELECTOR);
    assert!(
        pulse.left() < chip.left()
            && pulse.top() < chip.top()
            && pulse.right() > chip.right()
            && pulse.bottom() > chip.bottom(),
        "pulse ring must extend outside the live chip on all sides: pulse={pulse:?} chip={chip:?}"
    );
    assert!(
        pulse.left() > dialog.left() && pulse.top() > dialog.top(),
        "pulse ring fits inside the modal header padding: pulse={pulse:?} dialog={dialog:?}"
    );

    // After 120ms the pulse ring finishes and unmounts.
    tags.wait(Duration::from_millis(140));
    assert!(!tags.drawn(settings::EDITOR_LIVE_CHIP_PULSE_SELECTOR));
}

/// Regression (BUG-24b): closing the category colours drawer keeps its sidebar surface
/// fade background, evacuates focus from the collapsing pickers back to the colours button,
/// prevents Tab from re-entering the collapsing pickers, and occludes pointer clicks on
/// the pickers during the 110ms close.
#[gpui::test]
fn closing_category_color_drawer_evacuates_focus_blocks_tab_and_occludes_pickers(
    cx: &mut TestAppContext,
) {
    let mut tags = Tags::open(ThemeName::Dark, cx);
    let colors_btn = settings::category_control_id(CategoryControl::Colors, 2);
    tags.click(&colors_btn);
    tags.wait(Duration::from_millis(200));
    assert!(tags.drawn(settings::CATEGORY_COLORS_DRAWER_SELECTOR));
    assert!(!tags.drawn("tags-category-colors-inert"));

    let panel_focus = tags.page().read_with(&tags.cx, |page, cx| {
        page.category_colors_disclosure()
            .read(cx)
            .panel_focus()
            .clone()
    });

    // Focus a control inside the category colour pickers (its hex input).
    let hex_bounds = tags.bounds("color-hex");
    tags.cx
        .simulate_click(hex_bounds.center(), Modifiers::none());
    tags.settle();
    assert!(
        tags.cx
            .update(|window, cx| panel_focus.contains_focused(window, cx)),
        "focus must be inside the category colour drawer before closing"
    );

    // Begin closing (110ms): focus evacuates, inert occlusion mounts over pickers, and
    // Tab cannot enter the collapsing pickers.
    tags.take_calls();
    tags.click(&colors_btn);
    assert!(tags.drawn(settings::CATEGORY_COLORS_DRAWER_SELECTOR));
    assert!(
        tags.drawn("tags-category-colors-inert"),
        "inert occlusion veil must cover collapsing pickers from frame 0"
    );
    assert!(
        !tags
            .cx
            .update(|window, cx| panel_focus.contains_focused(window, cx)),
        "closing drawer must evacuate focus from its pickers"
    );

    // Mid-close (~45ms): clicking a swatch inside the collapsing pickers is occluded, and
    // pressing Tab / Shift+Tab never focuses any control inside `panel_focus`.
    tags.wait(Duration::from_millis(45));
    assert!(tags.drawn("tags-category-colors-inert"));
    let swatch = tags.bounds("color-swatch-0");
    tags.cx.simulate_click(swatch.center(), Modifiers::none());
    tags.settle();
    assert!(
        !tags
            .take_calls()
            .iter()
            .any(|call| matches!(call, Call::UpdateTagCategory { .. })),
        "occluding veil must block pointer clicks on collapsing pickers"
    );
    for _ in 0..8 {
        tags.key("tab");
        assert!(
            !tags
                .cx
                .update(|window, cx| panel_focus.contains_focused(window, cx)),
            "Tab must never enter the collapsing category colour pickers"
        );
    }

    // Settle past 110ms: drawer unmounts cleanly.
    tags.wait(Duration::from_millis(100));
    assert!(!tags.drawn(settings::CATEGORY_COLORS_DRAWER_SELECTOR));
}
