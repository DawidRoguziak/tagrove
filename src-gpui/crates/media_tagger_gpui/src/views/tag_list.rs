//! The tag list (`TagListSearchLauncher.tsx`, `TagListModal.tsx`, `TagListChipList.tsx`):
//! the launcher in the tools row and the dialog it opens.
//!
//! The view only draws and forwards. Everything the list decides (its pages, the
//! filter, the choices, the click timer, Apply) is the runtime's
//! [`TagList`](media_tagger_client::search::tag_list::TagList); pages are loaded on the
//! executor. The view follows the model's open state with its [`ModalState`], gives
//! the filter field the focus when the dialog opens and the launcher back when it
//! closes, reports the list's scroll metrics after layout, and scrolls the list back
//! to the top when the model starts over. A tag button that gets the keyboard focus is
//! scrolled into view, and the Arrow, Page, Home and End keys on a tag scroll the list,
//! as the browser does with the Solid list's overflow box.
//!
//! The buttons are packed into rows from their measured widths
//! ([`ChipRows`](media_tagger_client::search::tag_list::rows::ChipRows)), and a frame
//! draws only the rows near the visible part of the list, plus the row of the focused
//! button and its neighbours; the rows above and below take their height as margin. A
//! frame's work then follows the list's height, not the number of loaded tags.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use gpui::{
    actions, canvas, div, point, prelude::*, px, AnyElement, App, BoxShadow, ClickEvent, Context,
    Entity, FocusHandle, Focusable, KeyBinding, Pixels, Role, ScrollHandle, SharedString,
    Subscription, TextRun, TextStyle, Toggled, Window,
};
use media_tagger_client::{
    controls::{
        dialog_visuals, tag_chip_colors, ButtonVariant, TagChipSize, TooltipContent,
        TooltipPlacement,
    },
    i18n::{I18n, Language, Params},
    icons::IconName,
    library::KnownTags,
    overlay::ModalSize,
    runtime::RuntimeInput,
    search::tag_list::{
        layout::{
            chip, chip_visuals, content_max_height, dialog, key_scroll_top, reveal_scroll_top,
            section, state_key, ListScrollKey,
        },
        rows::{ChipRows, ChipSize, PackItem},
        sections::{group_by_category, headers_shown},
        ListMetrics, TagListInput, TagSelectionMode, TagSelections,
    },
    text::FieldChrome,
    theme::{RADII, TYPOGRAPHY},
};

use crate::ui::focus_visible;
use crate::{
    runtime::Runtime,
    ui::{
        button::Button,
        fonts,
        icon::Icon,
        modal::{self, Modal, ModalEvent, ModalState},
        scrollbar::OverlayScrollbar,
        tag_chip::{icon_of, look_of, looks_of, show_icons, TagChip, TagChipIcon, TagLook},
        text_input::{outside_text_input, TextInput, TextInputEvent},
        theme::{self, color, weight},
        tooltip::{TooltipExt, TooltipOptions},
    },
    views::gallery::{LineDown, LineUp, PageDown, PageUp, ScrollEnd, ScrollStart},
};

actions!(
    tag_list,
    [
        /// Shift+Enter or Shift+Space on a tag: what a double click does.
        ExcludeTag,
    ]
);

/// The key context of a tag button.
pub const CHIP_KEY_CONTEXT: &str = "TagListChip";

/// Element ids and debug selectors.
pub const LAUNCHER_ID: &str = "tag-list-open";
pub const MODAL_ID: &str = "tag-list-modal";
pub const FILTER_SELECTOR: &str = "tag-list-filter";
pub const SUMMARY_SELECTOR: &str = "tag-list-summary";
pub const LIST_SELECTOR: &str = "tag-list-results";
pub const MESSAGE_SELECTOR: &str = "tag-list-message";
pub const LOADING_MORE_SELECTOR: &str = "tag-list-loading-more";
pub const CLOSE_ID: &str = "tag-list-close";
pub const CANCEL_ID: &str = "tag-list-cancel";
pub const APPLY_ID: &str = "tag-list-apply";

/// The debug selector of the tag button at `index`.
pub fn chip_selector(index: usize) -> String {
    format!("tag-list-chip-{index}")
}

/// The debug selector of the header of the section at `index` (headers are drawn only
/// when the list has a category to show).
pub fn section_selector(index: usize) -> String {
    format!("tag-list-section-{index}")
}

/// The debug selector of the icon of the tag button at `index`.
pub fn chip_icon_selector(index: usize) -> String {
    format!("tag-list-chip-icon-{index}")
}

/// Shift+Enter and Shift+Space on a tag button. A plain Enter or Space activates the
/// button (a click); with Shift GPUI makes no click of it. Space types a character, so
/// its binding stays out of text fields (`outside_text_input`, as `text_input` asks).
pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("shift-enter", ExcludeTag, Some(CHIP_KEY_CONTEXT)),
        KeyBinding::new(
            "shift-space",
            ExcludeTag,
            Some(&outside_text_input(CHIP_KEY_CONTEXT)),
        ),
    ]
}

/// Binds the keys of the tag buttons. Part of `views::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

/// What a tag button shows: worked out once per page and kept until its choice or the
/// language changes (the memos of `TagListChipList`), so that a render, which every
/// scroll frame causes, does no work per tag beyond drawing it.
#[derive(Clone)]
struct ChipRow {
    tag: SharedString,
    mode: Option<TagSelectionMode>,
    label: SharedString,
    /// The tooltip: the tag with its state (`title`).
    title: SharedString,
    /// The width of the tag's text on one line, as the text element measures it.
    text_width: f32,
}

/// The text run of a tag button's label: the root's family (`theme::app_root`) at
/// `label-md`'s size, medium.
fn chip_text_run(len: usize) -> TextRun {
    TextStyle {
        font_family: fonts::SANS.into(),
        font_weight: weight(TYPOGRAPHY.weight_medium),
        ..TextStyle::default()
    }
    .to_run(len)
}

/// The width of `tag` on one line, rounded up as the text element rounds it.
fn chip_text_width(tag: &SharedString, window: &Window) -> f32 {
    let line = window.text_system().shape_line(
        tag.clone(),
        px(TYPOGRAPHY.label_sm.size),
        &[chip_text_run(tag.len())],
        None,
    );
    f32::from(line.width()).ceil()
}

/// The height of `tag` wrapped at `wrap_width`, as the text element measures it.
fn chip_text_height(
    tag: &SharedString,
    wrap_width: f32,
    line_height: Pixels,
    window: &Window,
) -> f32 {
    window
        .text_system()
        .shape_text(
            tag.clone(),
            px(TYPOGRAPHY.label_sm.size),
            &[chip_text_run(tag.len())],
            Some(px(wrap_width)),
            None,
        )
        .map(|lines| {
            lines
                .iter()
                .map(|line| f32::from(line.size(line_height).height))
                .sum()
        })
        .unwrap_or(f32::from(line_height))
}

impl ChipRow {
    /// The accessible name and the tooltip of a tag button
    /// (`getButtonAriaLabel`, `getButtonTitle`).
    fn texts(
        i18n: &I18n<'_>,
        tag: &str,
        mode: Option<TagSelectionMode>,
    ) -> (SharedString, SharedString) {
        let state = i18n.t(state_key(mode));
        let params = Params::new().with("tag", tag).with("state", &state);
        (
            i18n.t_with("tagList.tagButtonAria", &params).into(),
            i18n.t_with("tagList.tagButtonTitle", &params).into(),
        )
    }
}

/// A section of the list: its category (`None`: uncategorized) and the index of its
/// first button in `rows`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SectionSpan {
    category: Option<i64>,
    start: usize,
}

/// What a tag button draws besides its label: the tag's colours and icon.
#[derive(Clone, Default)]
struct ChipDecor {
    look: TagLook,
    icon: Option<TagChipIcon>,
}

/// Snapshot of the modal's open summary, filter text, and placeholder kept frozen during
/// the `110ms` exit fade so closing the modal fades the whole list out smoothly instead of
/// clearing the chips to "No tags" and shrinking the dialog on the first closing frame.
#[derive(Debug, Clone, Default)]
struct ClosingSnapshot {
    placeholder: Option<&'static str>,
    loading_more: bool,
    included: usize,
    excluded: usize,
    filter_text: SharedString,
}

pub struct TagListModal {
    runtime: Entity<Runtime>,
    modal: Entity<ModalState>,
    input: Entity<TextInput>,
    /// The launcher's focus: the focus goes back to it when the dialog closes.
    launcher_focus: FocusHandle,
    scroll: ScrollHandle,
    scroll_bar: OverlayScrollbar,
    /// The model's starts that were applied to the scroll position.
    seen_resets: u64,
    /// The focus handles of the tag buttons, by tag.
    chip_focus: HashMap<String, FocusHandle>,
    /// The tag whose button had the focus at the last render: a button that gets the
    /// keyboard focus is scrolled into view once, not on every frame.
    focused_chip: Option<SharedString>,
    /// The buttons of the shown page in reading order (section by section, by name in
    /// each), and what they were worked out for.
    rows: Vec<ChipRow>,
    rows_page: Option<u64>,
    /// The vocabulary version the order of `rows` follows (the categories of tags).
    rows_known: u64,
    /// The sections of `rows`, and whether they get headers.
    sections: Vec<SectionSpan>,
    show_headers: bool,
    /// The first button in view before the buttons were arranged again, and how far
    /// below the list's top it was: the list keeps it there when tags load above it.
    anchor: Option<(SharedString, f32)>,
    rows_language: Language,
    rows_selections: TagSelections,
    /// Counts the times `rows` was built again: the packing below is kept until then.
    rows_version: u64,
    /// The buttons packed into rows, and the rows version and content width they were
    /// packed for.
    packed: ChipRows,
    packed_for: Option<(u64, u32, u64)>,
    /// The buttons drawn by the last render, and how many.
    drawn: Vec<Range<usize>>,
    drawn_chips: usize,
    /// How often a button's state and label were worked out.
    label_builds: u64,
    /// The tag whose button takes the focus once it is drawn (a comparison scenario
    /// whose Tauri steps end with a click on it).
    scripted_focus: Option<String>,
    /// Last open list state frozen while the dialog fades out (`!is_open && is_present`).
    closing: ClosingSnapshot,
    language: Language,
    _subscriptions: Vec<Subscription>,
}

impl TagListModal {
    pub fn new(runtime: Entity<Runtime>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (i18n, language, resets) = {
            let runtime = runtime.read(cx);
            (
                runtime.i18n(),
                runtime.model().language(),
                runtime.model().tag_list().scroll_resets(),
            )
        };
        let input = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            input.set_chrome(FieldChrome::Bare, cx);
            input.set_height(Some(dialog::INPUT_HEIGHT - 2.0), cx);
            input.set_placeholder(i18n.t("tagList.filterPlaceholder"), cx);
            input.set_label(i18n.t("tagList.filterLabel"), cx);
            input
        });
        let launcher_focus = cx.focus_handle().tab_stop(true);
        let modal = cx.new(|cx| {
            let mut modal = ModalState::new(cx);
            // `data-initial-focus` on the filter, and the launcher afterwards.
            modal.set_initial_focus(Some(input.focus_handle(cx)));
            modal.set_restore_focus(Some(launcher_focus.clone()));
            modal
        });
        let subscriptions = vec![
            cx.subscribe(&input, |this, input, event, cx| {
                if *event != TextInputEvent::Changed {
                    return;
                }
                let text = input.read(cx).text().to_owned();
                if text != this.runtime.read(cx).model().tag_list().query() {
                    this.send(TagListInput::SetQuery(text), cx);
                }
            }),
            cx.subscribe(&modal, |this, _, event, cx| {
                if *event == ModalEvent::Dismiss {
                    this.send(TagListInput::Close, cx);
                }
            }),
            cx.observe_in(&modal, window, |this, _, window, cx| {
                if !this.modal.read(cx).is_present() {
                    this.sync(window, cx);
                }
            }),
            // A decoded tag icon draws on the next frame.
            cx.observe(
                &runtime.read(cx).tag_icon_images().clone(),
                |this, _, cx| {
                    if this.modal.read(cx).is_present() {
                        cx.notify();
                    }
                },
            ),
            cx.observe_in(&runtime, window, |this, _, window, cx| {
                this.sync(window, cx)
            }),
        ];
        // The launcher's state goes with the view (`TagListSearchLauncher` keeps `open`
        // locally): a list left open is closed.
        cx.on_release(|this: &mut Self, cx| {
            if this.runtime.read(cx).model().tag_list().is_open() {
                this.runtime.update(cx, |runtime, cx| {
                    runtime.send(RuntimeInput::TagList(TagListInput::Close), cx)
                });
            }
        })
        .detach();
        let mut view = Self {
            runtime,
            modal,
            input,
            launcher_focus,
            scroll: ScrollHandle::new(),
            scroll_bar: OverlayScrollbar::new(),
            seen_resets: resets,
            chip_focus: HashMap::new(),
            focused_chip: None,
            rows: Vec::new(),
            rows_page: None,
            rows_known: 0,
            sections: Vec::new(),
            show_headers: false,
            anchor: None,
            rows_language: language,
            rows_selections: TagSelections::new(),
            rows_version: 0,
            packed: ChipRows::default(),
            packed_for: None,
            drawn: Vec::new(),
            drawn_chips: 0,
            label_builds: 0,
            scripted_focus: None,
            closing: ClosingSnapshot::default(),
            language,
            _subscriptions: subscriptions,
        };
        // A list the runtime opened before the view existed (a comparison scenario).
        view.sync(window, cx);
        view
    }

    pub fn modal(&self) -> &Entity<ModalState> {
        &self.modal
    }

    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    pub fn launcher_focus(&self) -> &FocusHandle {
        &self.launcher_focus
    }

    /// The scroll state of the list of tags.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// The overlay bar of the list of tags.
    pub fn scrollbar(&self) -> &OverlayScrollbar {
        &self.scroll_bar
    }

    /// The focus handle of the button of `tag`, once it has been drawn.
    pub fn chip_focus(&self, tag: &str) -> Option<&FocusHandle> {
        self.chip_focus.get(tag)
    }

    /// How often a tag button's state and label were worked out: once per tag of a new
    /// page, then only for the tags whose choice changed, or all of them for a new
    /// language. Scrolling works out none.
    pub fn label_builds(&self) -> u64 {
        self.label_builds
    }

    /// The titles of the section headers of the shown tags, in reading order; none
    /// while the list has no category to show (the only section is "uncategorized").
    pub fn section_titles(&self, cx: &App) -> Vec<SharedString> {
        if !self.show_headers {
            return Vec::new();
        }
        let runtime = self.runtime.read(cx);
        let i18n = runtime.i18n();
        let known = runtime.model().library().vocabulary();
        self.sections
            .iter()
            .map(
                |span| match span.category.and_then(|id| known.category(id)) {
                    Some(category) => SharedString::from(category.name.clone()),
                    None => SharedString::from(i18n.t("tagList.uncategorized")),
                },
            )
            .collect()
    }

    /// The tags of the last arrangement in reading order (the order of the buttons).
    pub fn reading_order(&self) -> Vec<SharedString> {
        self.rows.iter().map(|row| row.tag.clone()).collect()
    }

    /// How many tag buttons the last render built: the rows near the visible part of
    /// the list, whatever the number of loaded tags.
    pub fn drawn_chips(&self) -> usize {
        self.drawn_chips
    }

    fn send(&self, input: TagListInput, cx: &mut Context<Self>) {
        self.runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::TagList(input), cx)
        });
    }

    /// The launcher of Row 2: a 26px Ghost button with the tag icon and the list's
    /// title, paired with a Tier 2 tooltip.
    pub fn launcher(&self, i18n: &I18n<'_>) -> Button {
        use media_tagger_client::shell::tools_row;
        let runtime = self.runtime.downgrade();
        Button::new(LAUNCHER_ID, i18n.t("tagList.modalTitle"))
            .variant(ButtonVariant::Ghost)
            .height(tools_row::PILL_HEIGHT)
            .padding_x(tools_row::QUIET_PILL_PADDING_X)
            .leading_icon(IconName::Tag, tools_row::PILL_ICON_SIZE)
            .gap(tools_row::QUIET_PILL_GAP)
            .aria_label(i18n.t("tagList.open"))
            .tooltip_content(TooltipContent::tier2(
                i18n.t("tooltips.browseAllTags"),
                i18n.t("tooltips.browseAllTagsHint"),
            ))
            .tooltip_placement(TooltipPlacement::Bottom)
            .track_focus(&self.launcher_focus)
            .debug_selector(LAUNCHER_ID)
            .on_click(move |_, _, cx| {
                crate::runtime::send(&runtime, RuntimeInput::TagList(TagListInput::Open), cx)
            })
    }

    /// Brings the dialog in line with the model.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (open, applying, query, resets, language) = {
            let model = self.runtime.read(cx).model();
            let list = model.tag_list();
            (
                list.is_open(),
                list.applying(),
                list.query().to_owned(),
                list.scroll_resets(),
                model.language(),
            )
        };
        let modal_present = self.modal.read(cx).is_present();
        if !open && !modal_present && language == self.language && self.chip_focus.is_empty() {
            return;
        }
        self.modal.update(cx, |modal, cx| {
            modal.set_close_on_escape(!applying, cx);
            modal.set_close_on_overlay_click(!applying);
            if modal.is_open() != open {
                modal.set_open(open, window, cx);
            }
        });
        let fading_out = !open && self.modal.read(cx).is_present();
        self.input.update(cx, |input, cx| {
            if input.text() != query {
                input.set_text(&query, cx);
            }
            input.set_disabled(applying, window, cx);
        });
        if !fading_out && resets != self.seen_resets {
            self.seen_resets = resets;
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        if language != self.language {
            self.language = language;
            let i18n = I18n::new(language);
            self.input.update(cx, |input, cx| {
                input.set_placeholder(i18n.t("tagList.filterPlaceholder"), cx);
                input.set_label(i18n.t("tagList.filterLabel"), cx);
            });
        }
        if open {
            if let Some(tag) = self
                .runtime
                .update(cx, |runtime, _| runtime.take_tag_list_focus())
            {
                self.scripted_focus = Some(tag.to_owned());
            }
        } else if !fading_out {
            self.chip_focus.clear();
            self.focused_chip = None;
            self.scripted_focus = None;
        }
        cx.notify();
    }

    /// Brings the buttons in line with the page, the vocabulary, the choices and the
    /// language: a new page, or a vocabulary whose categories may have moved tags,
    /// arranges them again in sections (and forgets the focus of tags that left), a new
    /// choice relabels only the tags whose mode changed.
    fn refresh_rows(&mut self, window: &Window, cx: &App) {
        let runtime = self.runtime.read(cx);
        let i18n = runtime.i18n();
        let model = runtime.model();
        let list = model.tag_list();
        let known = model.library().vocabulary();
        let language = model.language();
        let selections = list.selections();
        if self.rows_page != Some(list.page_version()) || self.rows_known != known.version() {
            self.rows_page = Some(list.page_version());
            self.rows_known = known.version();
            self.rows_version += 1;
            self.anchor = self.scroll_anchor();
            // The tags go into sections: uncategorized first, then the categories in
            // their order. A next page appends to the shown tags, and the server's first
            // page often repeats the fallback's: the rows already worked out are kept.
            let tags = &list.page().items;
            let sections = group_by_category(
                tags,
                |name| known.info_by_name(name).and_then(|tag| tag.category_id),
                known.categories(),
            );
            let same_language = language == self.rows_language;
            let same_choices = *selections == self.rows_selections;
            let mut old: HashMap<SharedString, ChipRow> = std::mem::take(&mut self.rows)
                .into_iter()
                .map(|row| (row.tag.clone(), row))
                .collect();
            let mut builds = 0;
            let mut rows = Vec::with_capacity(tags.len());
            let mut spans = Vec::with_capacity(sections.len());
            for section in &sections {
                spans.push(SectionSpan {
                    category: section.category,
                    start: rows.len(),
                });
                for &at in &section.tags {
                    let tag = &tags[at];
                    if let Some(mut row) = old.remove(tag.as_str()).filter(|_| same_language) {
                        if !same_choices {
                            let mode = selections.mode(tag);
                            if mode != row.mode {
                                row.mode = mode;
                                (row.label, row.title) = ChipRow::texts(&i18n, tag, mode);
                                builds += 1;
                            }
                        }
                        rows.push(row);
                        continue;
                    }
                    let mode = selections.mode(tag);
                    builds += 1;
                    let tag = SharedString::from(tag.clone());
                    let (label, title) = ChipRow::texts(&i18n, &tag, mode);
                    rows.push(ChipRow {
                        text_width: chip_text_width(&tag, window),
                        label,
                        title,
                        tag,
                        mode,
                    });
                }
            }
            self.show_headers = headers_shown(&sections);
            self.sections = spans;
            self.rows = rows;
            self.label_builds += builds;
            if !old.is_empty() {
                // Some tag left the page: its focus handle goes too.
                let live: HashSet<&str> = tags.iter().map(String::as_str).collect();
                self.chip_focus.retain(|tag, _| live.contains(tag.as_str()));
            }
        } else {
            let relabel = language != self.rows_language;
            if !relabel && *selections == self.rows_selections {
                return;
            }
            for row in &mut self.rows {
                let mode = selections.mode(&row.tag);
                if relabel || mode != row.mode {
                    row.mode = mode;
                    (row.label, row.title) = ChipRow::texts(&i18n, &row.tag, mode);
                    self.label_builds += 1;
                }
            }
        }
        self.rows_language = language;
        if *selections != self.rows_selections {
            self.rows_selections = selections.clone();
        }
    }

    /// The first button in view and how far below the list's top it is, so that
    /// the list can keep it there when the buttons are arranged again; `None` at the top
    /// of the list, which stays there.
    fn scroll_anchor(&self) -> Option<(SharedString, f32)> {
        let scroll_top = -f32::from(self.scroll.offset().y);
        if scroll_top <= 0.0 || self.packed.chip_count() != self.rows.len() {
            return None;
        }
        let content_top = scroll_top - dialog::LIST_PADDING;
        let first = self
            .packed
            .rows_between(content_top, content_top + 1.0)
            .start;
        let row = (first..self.packed.len()).find(|row| !self.packed.chips(*row).is_empty())?;
        let chip = self.packed.chips(row).start;
        Some((
            self.rows[chip].tag.clone(),
            dialog::LIST_PADDING + self.packed.top(row) - scroll_top,
        ))
    }

    fn chip(
        &mut self,
        index: usize,
        row: &ChipRow,
        decor: &ChipDecor,
        disabled: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = theme::active(cx);
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let tag: &str = &row.tag;
        let mode = row.mode;
        let visuals = chip_visuals(tokens, mode);
        // The tag's own colours; a tag without any keeps the look of its mode.
        let colors = tag_chip_colors(
            decor.look.style,
            roles,
            (visuals.background, visuals.text),
            dialog_visuals(tokens).background,
        );
        let coloured = colors.custom_background;
        // A coloured tag shows its choice as an edge of the choice's colour on its
        // own fill; the tint of the mode would be lost on it.
        let border = match (coloured, mode) {
            (false, _) => visuals.border,
            (true, Some(TagSelectionMode::Include)) => roles.accent,
            (true, Some(TagSelectionMode::Exclude)) => roles.danger,
            (true, None) => colors.background,
        };
        let hover_border = match (coloured, mode) {
            (false, _) => visuals.hover_border,
            (true, None) => roles.border_strong,
            (true, Some(_)) => border,
        };
        let focus = match self.chip_focus.get(tag) {
            Some(focus) => focus.clone(),
            None => {
                let focus = cx.focus_handle().tab_stop(true);
                self.chip_focus.insert(tag.to_owned(), focus.clone());
                focus
            }
        };
        let focused = !disabled && focus.is_focused(window);
        let focus_visible = focused && focus_visible::is_visible(window, cx);
        if !disabled && self.scripted_focus.as_deref() == Some(tag) {
            self.scripted_focus = None;
            // After the dialog's own initial focus, which waits for the frame after
            // it opened and was asked for first.
            let focus = focus.clone();
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let owned = row.tag.clone();
        let on_click = cx.listener(move |this, event: &ClickEvent, _, cx| {
            let input = if event.click_count() == 2 {
                TagListInput::DoubleClick {
                    tag: owned.to_string(),
                }
            } else {
                TagListInput::Click {
                    tag: owned.to_string(),
                    count: event.click_count(),
                }
            };
            this.send(input, cx);
        });
        let owned = row.tag.clone();
        let on_exclude = cx.listener(move |this, _: &ExcludeTag, _, cx| {
            this.send(
                TagListInput::DoubleClick {
                    tag: owned.to_string(),
                },
                cx,
            );
        });
        let mut rings = Vec::new();
        if coloured && mode.is_some() {
            rings.push(BoxShadow {
                color: color(border),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(1.),
                inset: true,
            });
        }
        let chip_hint = self.runtime.read(cx).i18n().t("tooltips.tagListChipHint");
        let chip = TagChip::new(
            ("tag-list-chip", index),
            row.tag.clone(),
            TagChipSize::List,
            colors,
            theme,
        )
        .icon(decor.icon.clone())
        .icon_selector(chip_icon_selector(index))
        .border_color(Some(border))
        .element()
        .relative()
        .debug_selector(move || chip_selector(index))
        .key_context(CHIP_KEY_CONTEXT)
        .role(Role::Button)
        .aria_label(row.label.clone())
        .aria_toggled(if mode.is_some() {
            Toggled::True
        } else {
            Toggled::False
        })
        .when(!rings.is_empty(), |chip| chip.shadow(rings))
        .when(focus_visible, |chip| {
            chip.child(crate::ui::theme::focus_ring(
                visuals.focus_ring,
                TagChipSize::List.metrics().radius,
                crate::ui::theme::RingBorder::all(chip::BORDER),
            ))
        })
        // A disabled button shows its tooltip as well.
        .tooltip_with_options(
            TooltipContent::tier2(row.title.as_ref(), chip_hint),
            {
                let opts = TooltipOptions::new(TooltipPlacement::Top);
                if disabled {
                    opts
                } else {
                    opts.focus_handle(focus.clone())
                }
            },
            cx,
        );
        if disabled {
            return chip.opacity(0.5).cursor_not_allowed().into_any_element();
        }
        chip.track_focus(&focus)
            .cursor_pointer()
            .hover(move |style| {
                let style = style.border_color(color(hover_border));
                if coloured {
                    style
                } else {
                    style.bg(color(visuals.hover_background))
                }
            })
            .on_click(on_click)
            .on_action(on_exclude)
            .into_any_element()
    }

    /// What the buttons `indices` of `rows` draw besides their label: the tag's colours
    /// and icon. Asks for the icons it is about to draw.
    fn decor_of(
        &self,
        rows: &[ChipRow],
        indices: impl Iterator<Item = usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> HashMap<usize, ChipDecor> {
        let indices: Vec<usize> = indices.collect();
        let looks = looks_of(
            &self.runtime,
            indices.iter().map(|&index| &*rows[index].tag),
            cx,
        );
        show_icons(&self.runtime, &looks, window, cx);
        let icons = self.runtime.read(cx).tag_icon_images().clone();
        let icons = icons.read(cx);
        indices
            .into_iter()
            .zip(looks)
            .map(|(index, look)| {
                let icon = icon_of(&look, icons);
                (index, ChipDecor { look, icon })
            })
            .collect()
    }

    /// Packs the buttons into rows `width` wide, once per rows version, width and
    /// vocabulary: a tag that has an icon is wider by the icon's place.
    fn pack_rows(&mut self, width: f32, known: &KnownTags, window: &Window) {
        let key = (self.rows_version, width.to_bits(), known.version());
        if self.packed_for == Some(key) {
            return;
        }
        self.packed_for = Some(key);
        let metrics = TagChipSize::List.metrics();
        let line_height = window.pixel_snap(px(TYPOGRAPHY.label_sm.line_height_px()));
        let mut spans = self
            .sections
            .iter()
            .filter(|_| self.show_headers)
            .peekable();
        let mut items: Vec<PackItem> = Vec::with_capacity(self.rows.len() + self.sections.len());
        for (index, row) in self.rows.iter().enumerate() {
            // A section's header comes before its first button.
            if spans.next_if(|span| span.start == index).is_some() {
                items.push(PackItem::Header {
                    height: section::header_height(),
                    before: section::SPACE_BEFORE,
                });
            }
            items.push(PackItem::Chip({
                let has_icon = look_of(known, &row.tag).icon.is_some();
                let chip_width = metrics.chip_width(row.text_width, has_icon, false);
                // A tag wider than the row wraps inside its button (`max-w-full`).
                let height = if chip_width <= width {
                    metrics.chip_height(f32::from(line_height), has_icon)
                } else {
                    let wrap = width - metrics.chrome_width(has_icon, false);
                    metrics.chip_height(
                        chip_text_height(&row.tag, wrap, line_height, window),
                        has_icon,
                    )
                };
                ChipSize {
                    width: chip_width,
                    height,
                }
            }));
        }
        self.packed = ChipRows::pack_items(items, width, chip::GAP);
    }

    /// The button with the focus: one of those the last render drew (the focus moves
    /// only to a drawn button), else the one that had it, wherever it is now.
    fn focused_index(&self, rows: &[ChipRow], window: &Window) -> Option<usize> {
        let has_focus = |index: usize| {
            rows.get(index).is_some_and(|row| {
                self.chip_focus
                    .get(&*row.tag)
                    .is_some_and(|focus| focus.is_focused(window))
            })
        };
        if let Some(index) = self
            .drawn
            .iter()
            .flat_map(Clone::clone)
            .find(|index| has_focus(*index))
        {
            return Some(index);
        }
        let tag = self.focused_chip.as_ref()?;
        if !self
            .chip_focus
            .get(&**tag)
            .is_some_and(|focus| focus.is_focused(window))
        {
            return None;
        }
        rows.iter().position(|row| row.tag == *tag)
    }

    /// Scrolls the list so that its content's `top` is at the list's top edge.
    fn scroll_to(&mut self, top: f32, cx: &mut Context<Self>) {
        self.scroll.set_offset(point(px(0.), px(-top)));
        cx.notify();
    }

    /// A key that scrolls the list (Arrow, Page, Home, End on a tag button). It stops
    /// there: the gallery under the dialog does nothing with it.
    fn key_scroll(&mut self, key: ListScrollKey, cx: &mut Context<Self>) {
        let Some(metrics) = list_metrics(&self.scroll) else {
            return;
        };
        let top = key_scroll_top(metrics, key);
        if top != metrics.scroll_top {
            self.scroll_to(top, cx);
        }
    }

    /// The scroll container's metrics after layout, reported to the model when they are
    /// worth it ([`ListMetrics::worth_reporting`]): a scroll in the middle of the list
    /// goes no further than this view. `packed_width` is the content width the drawn
    /// buttons were packed for (`Some(None)`: drawn before the list had a width, `None`:
    /// no buttons); a list whose width is new is drawn again.
    fn measure(&self, packed_width: Option<Option<f32>>, cx: &Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let scroll = self.scroll.clone();
        let known = self.runtime.read(cx).model().tag_list().metrics();
        canvas(
            move |_, window, cx| {
                let width = content_width(&scroll);
                if packed_width.is_some_and(|packed| width > 0.0 && packed != Some(width)) {
                    let view = view.clone();
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
                let Some(metrics) = list_metrics(&scroll) else {
                    return;
                };
                if metrics.worth_reporting(known) {
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |view, cx| {
                            view.send(TagListInput::ListMetrics(metrics), cx)
                        })
                        .ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .w_full()
        .h(px(0.))
    }
}

/// The width of the list's content (inside its padding) at the last layout; zero or
/// less before the first.
fn content_width(scroll: &ScrollHandle) -> f32 {
    f32::from(scroll.bounds().size.width) - 2.0 * dialog::LIST_PADDING
}

/// The list's metrics from its scroll state after layout; `None` before the first.
fn list_metrics(scroll: &ScrollHandle) -> Option<ListMetrics> {
    let height = f32::from(scroll.bounds().size.height);
    (height > 0.0).then(|| ListMetrics {
        content_height: height + f32::from(scroll.max_offset().y),
        viewport_height: height,
        scroll_top: -f32::from(scroll.offset().y),
    })
}

impl Render for TagListModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::active(cx);
        let roles = &theme.tokens().roles;
        let i18n = self.runtime.read(cx).i18n();
        let (modal_open, modal_present) = {
            let modal = self.modal.read(cx);
            (modal.is_open(), modal.is_present())
        };
        if !modal_present {
            // Once the exit fade has finished, release focus handles and drop any stale
            // draft/scroll state left frozen for the closing animation.
            if !self.chip_focus.is_empty() || self.focused_chip.is_some() {
                self.chip_focus.clear();
                self.focused_chip = None;
                self.scripted_focus = None;
            }
            return div().into_any_element();
        }
        let (applying, placeholder, loading_more, included, excluded) = if modal_open {
            let list = self.runtime.read(cx).model().tag_list();
            let filter_text = SharedString::from(self.input.read(cx).text().to_owned());
            let snapshot = ClosingSnapshot {
                placeholder: list.placeholder_key(),
                loading_more: list.loading_more(),
                included: list.selections().included_count(),
                excluded: list.selections().excluded_count(),
                filter_text,
            };
            let values = (
                list.applying(),
                snapshot.placeholder,
                snapshot.loading_more,
                snapshot.included,
                snapshot.excluded,
            );
            self.closing = snapshot;
            values
        } else {
            (
                false,
                self.closing.placeholder,
                self.closing.loading_more,
                self.closing.included,
                self.closing.excluded,
            )
        };
        let viewport = window.viewport_size();
        let max_height = content_max_height(f32::from(viewport.width), f32::from(viewport.height));
        let muted = color(roles.text_secondary);
        let close = {
            let this = cx.entity().downgrade();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| this.send(TagListInput::Close, cx))
                    .ok();
            }
        };

        let close_btn = Button::icon(CLOSE_ID, IconName::Close, i18n.t("tagList.closeModal"))
            .size(modal::HEADER_CLOSE_SIZE)
            .tooltip_content(TooltipContent::with_shortcut(
                i18n.t("tagList.closeModal"),
                "Esc",
            ))
            .tooltip_placement(TooltipPlacement::Bottom)
            .disabled(applying)
            .debug_selector(CLOSE_ID)
            .theme(theme)
            .on_click(close.clone());
        let header = modal::header_band(
            theme,
            None,
            i18n.t("tagList.modalTitle"),
            None,
            Some(close_btn),
        );

        let filter_focused = modal_open && self.input.focus_handle(cx).is_focused(window);
        let filter_has_text = if modal_open {
            !self.input.read(cx).text().is_empty()
        } else {
            !self.closing.filter_text.is_empty()
        };
        let clear_filter = filter_has_text.then(|| {
            let this = cx.entity().downgrade();
            Button::icon(
                "tag-list-filter-clear",
                IconName::Close,
                i18n.t("search.clear"),
            )
            .size(22.0)
            .icon_size(12.0)
            .transparent(true)
            .disabled(applying)
            .on_click(move |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.send(TagListInput::SetQuery(String::new()), cx);
                    let handle = this.input.focus_handle(cx);
                    window.focus(&handle, cx);
                })
                .ok();
            })
        });
        let field = div()
            .debug_selector(|| FILTER_SELECTOR.to_owned())
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(dialog::INPUT_HEIGHT))
            .pl(px(10.0))
            .pr(px(4.0))
            .rounded(px(RADII.sm))
            .border_1()
            .border_color(color(if filter_focused {
                roles.accent
            } else {
                roles.border_default
            }))
            .bg(color(roles.bg_input))
            .child(
                Icon::new(IconName::Search)
                    .size(14.0)
                    .color(color(roles.text_secondary)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(TYPOGRAPHY.body_sm.size))
                    .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
                    .child(if modal_open {
                        self.input.clone().into_any_element()
                    } else if self.closing.filter_text.is_empty() {
                        div()
                            .truncate()
                            .text_color(color(roles.text_muted))
                            .child(i18n.t("tagList.filterPlaceholder"))
                            .into_any_element()
                    } else {
                        div()
                            .truncate()
                            .text_color(color(roles.text_primary))
                            .child(self.closing.filter_text.clone())
                            .into_any_element()
                    }),
            )
            .children(clear_filter);

        // The counts in mono (design v2, D8).
        let summary = div()
            .debug_selector(|| SUMMARY_SELECTOR.to_owned())
            .font_family(fonts::MONO)
            .text_size(px(TYPOGRAPHY.mono_sm.size))
            .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
            .font_weight(weight(TYPOGRAPHY.weight_medium))
            .text_color(muted)
            .child(
                i18n.t_with(
                    "tagList.selectionSummary",
                    &Params::new()
                        .with("included", included)
                        .with("excluded", excluded),
                ),
            );

        let message = |text: String, size: f32, line_height: f32, selector: &'static str| {
            div()
                .debug_selector(move || selector.to_owned())
                .px(px(dialog::MESSAGE_PADDING_X))
                .py(px(dialog::MESSAGE_PADDING_Y))
                .text_size(px(size))
                .line_height(px(line_height))
                .text_color(muted)
                .child(text)
        };
        let mut packed_width = None;
        let body = match placeholder {
            Some(key) => {
                self.focused_chip = None;
                self.drawn.clear();
                self.drawn_chips = 0;
                message(
                    i18n.t(key),
                    TYPOGRAPHY.body_sm.size,
                    TYPOGRAPHY.body_sm.line_height_px(),
                    MESSAGE_SELECTOR,
                )
                .into_any_element()
            }
            None => {
                if modal_open {
                    self.refresh_rows(window, cx);
                }
                let width = content_width(&self.scroll);
                let packed = width > 0.0;
                if packed && modal_open {
                    let runtime = self.runtime.clone();
                    let known = runtime.read(cx).model().library().vocabulary();
                    self.pack_rows(width, known, window);
                }
                packed_width = modal_open.then_some(packed.then_some(width));
                let rows = std::mem::take(&mut self.rows);
                let focused = self.focused_index(&rows, window);
                let focused_tag = focused.map(|index| rows[index].tag.clone());
                let reveal = focused.filter(|_| {
                    focused_tag != self.focused_chip && focus_visible::is_visible(window, cx)
                });
                self.focused_chip = focused_tag;
                let anchor = self.anchor.take();
                let body = if packed {
                    // Tags that loaded above the first button in view moved it: the
                    // list follows, so that what the user looks at stays where it was.
                    if let Some((tag, offset)) = anchor {
                        let moved = rows
                            .iter()
                            .position(|row| row.tag == tag)
                            .and_then(|index| self.packed.row_of(index));
                        if let Some(row) = moved {
                            let top =
                                (dialog::LIST_PADDING + self.packed.top(row) - offset).max(0.0);
                            if top != -f32::from(self.scroll.offset().y) {
                                self.scroll.set_offset(point(px(0.), px(-top)));
                            }
                        }
                    }
                    // A button that just got the keyboard focus is scrolled into view
                    // (the browser's focus scrolling); the list then reports its
                    // metrics as for any scroll, so a button near the end loads the
                    // next page.
                    if let (Some(row), Some(metrics)) = (
                        reveal.and_then(|index| self.packed.row_of(index)),
                        list_metrics(&self.scroll),
                    ) {
                        let item_top = dialog::LIST_PADDING + self.packed.top(row);
                        let top = reveal_scroll_top(metrics, item_top, self.packed.height(row));
                        if top != metrics.scroll_top {
                            self.scroll.set_offset(point(px(0.), px(-top)));
                        }
                    }
                    let scroll_top = -f32::from(self.scroll.offset().y) - dialog::LIST_PADDING;
                    let viewport = f32::from(self.scroll.bounds().size.height);
                    let segments = self.packed.rows_to_draw(scroll_top, viewport, focused);
                    let packed = std::mem::take(&mut self.packed);
                    let decor = self.decor_of(
                        &rows,
                        segments
                            .iter()
                            .flat_map(|segment| packed.chips_of_rows(segment.clone())),
                        window,
                        cx,
                    );
                    let titles = self.section_titles(cx);
                    let mut drawn = Vec::with_capacity(segments.len());
                    let mut lines = Vec::new();
                    let mut bottom = 0.0;
                    for segment in segments {
                        drawn.push(packed.chips_of_rows(segment.clone()));
                        for row in segment {
                            let chips: Vec<AnyElement> = match packed.header_of(row) {
                                Some(section) => vec![div()
                                    .debug_selector(move || section_selector(section))
                                    .w_full()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .pb(px(section::HEADER_PADDING_BOTTOM))
                                    .text_size(px(TYPOGRAPHY.label_sm.size))
                                    .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
                                    .font_weight(weight(TYPOGRAPHY.weight_medium))
                                    .text_color(muted)
                                    .child(titles[section].clone())
                                    .into_any_element()],
                                None => packed
                                    .chips(row)
                                    .map(|index| {
                                        let decor = decor.get(&index).cloned().unwrap_or_default();
                                        self.chip(index, &rows[index], &decor, applying, window, cx)
                                    })
                                    .collect(),
                            };
                            let top = packed.top(row);
                            let height = packed.height(row);
                            // The rows not drawn above this one take their place as
                            // its margin.
                            lines.push(
                                div()
                                    .flex()
                                    .flex_none()
                                    .w_full()
                                    .h(px(height))
                                    .mt(px(top - bottom))
                                    .gap(px(chip::GAP))
                                    .children(chips)
                                    .into_any_element(),
                            );
                            bottom = top + height;
                        }
                    }
                    let content_height = packed.content_height();
                    self.packed = packed;
                    self.drawn = drawn;
                    div()
                        .flex()
                        .flex_col()
                        .h(px(content_height))
                        .children(lines)
                        .into_any_element()
                } else {
                    // Before the list's first layout its width is unknown: the buttons
                    // are drawn in one flex-wrap, and the frame after packs them.
                    let decor = self.decor_of(&rows, 0..rows.len(), window, cx);
                    let chips: Vec<AnyElement> = rows
                        .iter()
                        .enumerate()
                        .map(|(index, row)| {
                            let decor = decor.get(&index).cloned().unwrap_or_default();
                            self.chip(index, row, &decor, applying, window, cx)
                        })
                        .collect();
                    self.drawn.clear();
                    self.drawn.push(0..rows.len());
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(chip::GAP))
                        .children(chips)
                        .into_any_element()
                };
                self.drawn_chips = self.drawn.iter().map(ExactSizeIterator::len).sum();
                self.rows = rows;
                body
            }
        };
        let list = div()
            .id(LIST_SELECTOR)
            .debug_selector(|| LIST_SELECTOR.to_owned())
            .aria_label(SharedString::from(i18n.t("tagList.listLabel")))
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .on_action(
                cx.listener(|this, _: &LineUp, _, cx| this.key_scroll(ListScrollKey::LineUp, cx)),
            )
            .on_action(
                cx.listener(|this, _: &LineDown, _, cx| {
                    this.key_scroll(ListScrollKey::LineDown, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &PageUp, _, cx| this.key_scroll(ListScrollKey::PageUp, cx)),
            )
            .on_action(
                cx.listener(|this, _: &PageDown, _, cx| {
                    this.key_scroll(ListScrollKey::PageDown, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &ScrollStart, _, cx| {
                    this.key_scroll(ListScrollKey::Start, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &ScrollEnd, _, cx| this.key_scroll(ListScrollKey::End, cx)),
            )
            .min_h_0()
            .flex_shrink_1()
            .p(px(dialog::LIST_PADDING))
            .rounded(px(RADII.md))
            .child(body)
            .when(loading_more, |list| {
                list.child(message(
                    i18n.t("tagList.loadingMore"),
                    TYPOGRAPHY.label_sm.size,
                    TYPOGRAPHY.label_sm.line_height_px(),
                    LOADING_MORE_SELECTOR,
                ))
            })
            .when(modal_open, |list| {
                list.child(self.measure(packed_width, cx))
            })
            // The list's content is as high as all its rows, drawn or not, so the bar
            // shows the whole list.
            .child(self.scroll_bar.element(&self.scroll));

        let apply = {
            let this = cx.entity().downgrade();
            Button::new(
                APPLY_ID,
                i18n.t(if applying {
                    "tagList.applying"
                } else {
                    "common.apply"
                }),
            )
            // The dialog's primary action (design v2, E4).
            .variant(ButtonVariant::Primary)
            .disabled(applying)
            .debug_selector(APPLY_ID)
            .on_click(move |_, _, cx| {
                this.update(cx, |this, cx| this.send(TagListInput::Apply, cx))
                    .ok();
            })
        };
        let footer = modal::footer_band(theme)
            .justify_between()
            .child(
                div()
                    .text_size(px(TYPOGRAPHY.label_xs.size))
                    .line_height(px(TYPOGRAPHY.label_xs.line_height_px()))
                    .text_color(color(roles.text_muted))
                    .child(i18n.t("tagList.legend")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(dialog::FOOTER_GAP))
                    .child(
                        Button::new(CANCEL_ID, i18n.t("common.cancel"))
                            .variant(ButtonVariant::Secondary)
                            .disabled(applying)
                            .debug_selector(CANCEL_ID)
                            .on_click(close),
                    )
                    .child(apply),
            );

        let body_band = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(10.0))
            .px(px(18.0))
            .py(px(12.0))
            .child(field)
            .child(summary)
            .child(list);

        Modal::new(MODAL_ID, &self.modal)
            .label(i18n.t("tagList.modalTitle"))
            .size(ModalSize::Medium)
            .max_width(dialog::WIDTH)
            .flush(true)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .max_h(px(max_height))
                    .overflow_hidden()
                    .child(header)
                    .child(body_band)
                    .child(footer),
            )
            .into_any_element()
    }
}
