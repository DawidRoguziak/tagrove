//! The search header (`SearchTagatorWrapper.tsx` with `SearchTagator.tsx`): the
//! search field with its suggestion list, the key hint, Clear and Search, and in the
//! tools row the media kind and favourites.
//!
//! The view only draws and forwards: the draft and the applied filters are the
//! runtime's [`Search`](media_tagger_client::search::Search), the suggestion session
//! is a [`Combobox`] of the client crate, and the suggestions are searched by the
//! runtime's suggestion client on the executor, never on the UI thread. The field
//! holds the text being edited; every change goes to the runtime as the draft at once.
//! A change of the draft that did not come from the field (Clear) is written back into
//! it.
//!
//! The completed tokens of the draft are drawn as chips before the input, which holds
//! only the rest ([`split_draft`]; plan new-design-v2, D14–D16; ADR 0072). The
//! suggestion session works on the whole draft, so its offsets are offsets into the
//! draft; the view moves them by where the input's text starts. A chip's × removes its
//! token and submits; Backspace in the empty input pulls the last chip back as text.
//!
//! The view lives as long as the gallery view; its session state (focus, open list,
//! active item) goes with it, the draft stays in the runtime.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    actions, canvas, deferred, div, prelude::*, px, relative, AnyElement, App, Context, Div,
    Entity, FocusHandle, Focusable, FontWeight, HighlightStyle, KeyBinding, MouseButton, Role,
    SharedString, Stateful, StyledText, Subscription, Task, WeakEntity, Window,
};
use media_tagger_client::{
    controls::{AlertTone, ButtonVariant, TagChipSize, TooltipContent, TooltipPlacement},
    i18n::{I18n, Language, Params},
    icons::IconName,
    overlay::{ModalMotion, ModalPresence},
    probe::Busy,
    runtime::RuntimeInput,
    search::{
        layout::{
            self, chip as chip_layout, field, highlight_runs, list, shortcut_hint, SYNTAX_HINTS,
        },
        media_kind_label_key, media_kind_value, parse_media_kind_value, read_tag_token,
        split_draft, unchip_last, Chip, ChipKind, Combobox, ComboboxConfig, ComboboxEffect,
        ComboboxKey, EditorId, SearchCommand, SearchNotice, TagSuggestion, MEDIA_KIND_OPTIONS,
    },
    shell::{search_row, tools_row},
    shortcuts::{ShortcutCommand, SHORTCUTS},
    text::{Edit, FieldChrome},
    theme::{Theme, RADII, TYPOGRAPHY},
};

use super::tag_list::TagListModal;
use crate::control::hooks::{self, Target};
use crate::tag_icons::TagIcons;
use crate::{
    runtime::Runtime,
    ui::{
        alert::Alert,
        button::Button,
        fonts,
        icon::Icon,
        motion::effective_reduce_motion,
        scrollbar::ScrollArea,
        segmented::{SegmentedControl, SegmentedEvent, SegmentedOption},
        tag_chip::{
            icon_element, icon_of, looks_of, option_decor, show_icons, OptionDecor, TagChip,
            TagLook,
        },
        text_input::{actions as field_actions, TextInput, TextInputEvent},
        theme::{self, color, fading_shadows},
        tooltip::{TooltipExt, TooltipOptions},
    },
};

actions!(
    search,
    [
        /// Ctrl+K: the focus goes to the search field.
        FocusSearch,
    ]
);

/// Element ids and debug selectors.
pub const FIELD_SELECTOR: &str = "search-field";
/// The input's box inside the field (`SearchTagator`'s `relative` wrapper).
pub const INPUT_SELECTOR: &str = "search-input";
/// The divider before the tag list's button in the tools row.
pub const DIVIDER_SELECTOR: &str = "search-tools-divider";
/// The Ctrl K hint.
pub const HINT_SELECTOR: &str = "search-shortcut-hint";
pub const LIST_SELECTOR: &str = "search-suggestions";
/// The quiet bottom syntax bar inside the search autocomplete popover.
pub const SYNTAX_BAR_SELECTOR: &str = "search-syntax-bar";
/// The bordered frame of the field (`.workspace-search-field`); its tooltip is the
/// syntax hint.
pub const FRAME_ID: &str = "search-field-frame";
pub const CLEAR_ID: &str = "search-clear";
pub const SUBMIT_ID: &str = "search-submit";
pub const RETRY_ID: &str = "search-suggestions-retry";
pub const FAVORITES_ID: &str = "search-favorites";
pub const VALIDATION_SELECTOR: &str = "search-validation";
/// The notice under the field that is not an error: a search cleared because the tag it
/// named was renamed, merged or deleted.
pub const NOTICE_SELECTOR: &str = "search-notice";
/// The box of the chips before the input; drawn only while there are chips.
pub const CHIPS_SELECTOR: &str = "search-chips";
/// The compact `+N` hidden-chip count badge drawn before `CHIPS_SELECTOR` when leading
/// chips overflow completely out of view on the left.
pub const CHIPS_OVERFLOW_SELECTOR: &str = "search-chips-overflow";

/// The debug selector of the chip at `index`.
pub fn chip_selector(index: usize) -> String {
    format!("search-chip-{index}")
}

/// The debug selector of the × of the chip at `index`.
pub fn chip_remove_selector(index: usize) -> String {
    format!("search-chip-remove-{index}")
}

/// The debug selector of the icon of the chip at `index`.
pub fn chip_icon_selector(index: usize) -> String {
    format!("search-chip-icon-{index}")
}

/// The window driver's name for the × of the chip at `index`
/// (`@button:search.removeToken.<index>`).
pub fn chip_remove_target(index: usize) -> String {
    format!("search.removeToken.{index}")
}

/// The debug selector of the suggestion at `index`.
pub fn option_selector(index: usize) -> String {
    format!("search-suggestion-{index}")
}

/// The debug selector of a clickable syntax mini-chip in the popover's bottom bar.
pub fn syntax_hint_selector(id: &str) -> String {
    format!("search-syntax-{id}")
}

/// The shell's Ctrl+K and Meta+K from the shortcut registry.
pub fn key_bindings() -> Vec<KeyBinding> {
    SHORTCUTS
        .iter()
        .filter(|shortcut| shortcut.command == ShortcutCommand::FocusSearch)
        .map(|shortcut| {
            KeyBinding::new(
                shortcut.keystroke,
                FocusSearch,
                Some(shortcut.context.name()),
            )
        })
        .collect()
}

/// Binds the search keys. Part of `views::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

struct SearchPopupSnapshot {
    items: Arc<[TagSuggestion]>,
    decor: Vec<OptionDecor>,
    active: Option<usize>,
}

#[derive(Clone)]
struct ValidationSnapshot {
    selector: &'static str,
    tone: AlertTone,
    message: String,
}

pub struct SearchBar {
    runtime: Entity<Runtime>,
    input: Entity<TextInput>,
    kind: Entity<SegmentedControl>,
    /// The tag list's launcher and dialog (epic E13).
    tag_list: Entity<TagListModal>,
    combobox: Combobox,
    /// The scroll state of the open suggestion list.
    suggestions_scroll: ScrollArea,
    /// Tracked by the field's frame: its border is the primary colour while the
    /// focus is anywhere in it (`focus-within`).
    frame_focus: FocusHandle,
    language: Language,
    /// The draft has chips, so the input shows no placeholder.
    chips_shown: bool,
    /// Whether the search chips currently overflow on the left edge (measured during
    /// prepaint so the left-edge fade scrim paints on the same frame).
    chips_overflowing: Rc<Cell<bool>>,
    /// Number of completely hidden leading chips shown in the compact `+N` badge.
    hidden_chips: usize,
    /// Popover open/close animation (`130ms`/`90ms`, `-4px -> 0`, `Busy::UiTransition`).
    popup_presence: ModalPresence,
    popup_started: Instant,
    popup_timer: Option<Task<()>>,
    popup_snapshot: Option<SearchPopupSnapshot>,
    /// Validation/notice banner enter/exit animation (`140ms`/`100ms`, `+8px -> 0`).
    validation_presence: ModalPresence,
    validation_timer: Option<Task<()>>,
    validation_snapshot: Option<ValidationSnapshot>,
    _subscriptions: Vec<Subscription>,
}

fn kind_options(i18n: &I18n<'_>) -> Vec<SegmentedOption> {
    MEDIA_KIND_OPTIONS
        .iter()
        .map(|kind| {
            SegmentedOption::new(media_kind_value(*kind), i18n.t(media_kind_label_key(*kind)))
        })
        .collect()
}

impl SearchBar {
    pub fn new(runtime: Entity<Runtime>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (i18n, language, draft, kind, vocabulary) = {
            let runtime = runtime.read(cx);
            let model = runtime.model();
            (
                runtime.i18n(),
                model.language(),
                model.search().filter_input().to_owned(),
                model.search().media_kind(),
                model.library().known_tags().clone(),
            )
        };
        let split = split_draft(&draft);
        let chips_shown = !split.chips.is_empty();
        let input = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            input.set_chrome(FieldChrome::Bare, cx);
            input.set_height(Some(field::INPUT_HEIGHT), cx);
            if !chips_shown {
                input.set_placeholder(i18n.t("search.placeholder"), cx);
            }
            input.set_label(i18n.t("search.placeholder"), cx);
            input.set_text(split.remainder(&draft), cx);
            input
        });
        let kind = cx.new(|cx| {
            let mut control = SegmentedControl::new(
                i18n.t("search.mediaKind"),
                kind_options(&i18n),
                Some(media_kind_value(kind).into()),
                cx,
            );
            control.set_height(Some(tools_row::PILL_HEIGHT), cx);
            control
        });
        let tag_list = cx.new(|cx| TagListModal::new(runtime.clone(), window, cx));
        let mut combobox = Combobox::new(EditorId::next(), ComboboxConfig::SEARCH, vocabulary);
        // Nothing is focused or open yet, so this asks for nothing.
        let _ = combobox.set_value(&draft, draft.len());
        let input_focus = input.focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this, input, event, window, cx| {
                // The draft is the chips' part of the runtime's draft and the input's
                // text; the caret is an offset into it.
                let draft = this.draft(cx);
                let start = split_draft(&draft).remainder_start;
                let (value, caret) = {
                    let input = input.read(cx);
                    let mut value = String::with_capacity(start + input.text().len());
                    value.push_str(&draft[..start]);
                    value.push_str(input.text());
                    (value, start + input.selection_start())
                };
                let effects = match event {
                    // A change the combobox made itself (a picked suggestion, a draft
                    // written back, the input's text moved into chips) is no typing.
                    TextInputEvent::Changed if value != this.combobox.value() => {
                        this.send(
                            RuntimeInput::Search(SearchCommand::Change(value.clone())),
                            cx,
                        );
                        let effects = this.combobox.input(&value, caret);
                        // A token that whitespace completed becomes a chip.
                        this.show_draft(&value, caret, cx);
                        effects
                    }
                    _ => this.combobox.caret_moved(caret),
                };
                this.run(effects, window, cx);
            }),
            // GPUI calls focus listeners while it finishes drawing a frame, when a
            // `notify` marks nothing dirty and asks for no new frame (and reaches no
            // observer). The session's reaction therefore runs right after the draw,
            // in the same effect flush, before any further input: a closed list leaves
            // the next frame instead of staying drawn over the tools row.
            cx.on_focus_in(&input_focus, window, |_, window, cx| {
                cx.defer_in(window, |this, window, cx| {
                    let caret = this.caret(cx);
                    let effects = this.combobox.focus_in(caret);
                    this.run(effects, window, cx);
                });
            }),
            cx.on_focus_out(&input_focus, window, |_, _, window, cx| {
                cx.defer_in(window, |this, window, cx| {
                    let effects = this.combobox.focus_out();
                    this.run(effects, window, cx);
                });
            }),
            cx.subscribe(&kind, |this, _, event, cx| {
                let SegmentedEvent::Change(value) = event;
                if let Some(kind) = parse_media_kind_value(value) {
                    this.send(RuntimeInput::Search(SearchCommand::ApplyKind(kind)), cx);
                }
            }),
            // A decoded tag icon draws on the next frame.
            cx.observe(&runtime.read(cx).tag_icon_images().clone(), |_, _, cx| {
                cx.notify()
            }),
            cx.observe_in(&runtime, window, |this, _, window, cx| {
                this.sync(window, cx)
            }),
        ];
        cx.on_release(|this: &mut Self, cx| {
            let effects = this.combobox.dispose();
            for effect in effects {
                if let ComboboxEffect::Suggest(input) = effect {
                    this.runtime.update(cx, |runtime, cx| {
                        runtime.send(RuntimeInput::Suggestions(input), cx)
                    });
                }
            }
        })
        .detach();
        let started = cx.background_executor().now();
        let reduced = effective_reduce_motion(cx);
        Self {
            runtime,
            input,
            kind,
            tag_list,
            combobox,
            suggestions_scroll: ScrollArea::new(),
            frame_focus: cx.focus_handle(),
            language,
            chips_shown,
            chips_overflowing: Rc::new(Cell::new(false)),
            hidden_chips: 0,
            popup_presence: ModalPresence::new(
                false,
                reduced,
                ModalMotion::POPOVER,
                Duration::ZERO,
            ),
            popup_started: started,
            popup_timer: None,
            popup_snapshot: None,
            validation_presence: ModalPresence::new(
                false,
                reduced,
                ModalMotion::TOAST,
                Duration::ZERO,
            ),
            validation_timer: None,
            validation_snapshot: None,
            _subscriptions: subscriptions,
        }
    }

    /// The suggestion session.
    pub fn combobox(&self) -> &Combobox {
        &self.combobox
    }

    /// Whether the field's frame has the primary border: the focus is in it and the
    /// window is active. WebKit matches `focus-within` only in an active window, so
    /// the Tauri field of an inactive window keeps its normal border.
    pub fn frame_highlighted(&self, window: &Window, cx: &App) -> bool {
        self.frame_focus.contains_focused(window, cx) && window.is_window_active()
    }

    /// The input: the draft's text after its chips.
    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    /// The runtime's draft.
    fn draft(&self, cx: &App) -> String {
        self.runtime
            .read(cx)
            .model()
            .search()
            .filter_input()
            .to_owned()
    }

    /// The caret as an offset into the draft: the chips' part of the draft before the
    /// input's own caret. The combobox works on the whole draft, so a caret counted from
    /// the input's start would point into the chips.
    fn caret(&self, cx: &App) -> usize {
        split_draft(&self.draft(cx)).remainder_start + self.input.read(cx).selection_start()
    }

    /// The text the field shows: the chips' part of the draft, then the input's text.
    /// It is the draft whenever the view is in step with the runtime.
    pub fn field_text(&self, cx: &App) -> String {
        let draft = self.draft(cx);
        let start = split_draft(&draft).remainder_start;
        format!("{}{}", &draft[..start], self.input.read(cx).text())
    }

    /// Shows `draft` in the field: `render` draws its chips, the input gets the rest
    /// with the caret at `caret` (an offset into the draft), and the placeholder only
    /// while there is no chip.
    fn show_draft(&mut self, draft: &str, caret: usize, cx: &mut Context<Self>) {
        let split = split_draft(draft);
        let remainder = split.remainder(draft);
        if self.input.read(cx).text() != remainder {
            let at = caret
                .saturating_sub(split.remainder_start)
                .min(remainder.len());
            self.input.update(cx, |input, cx| {
                input.set_text(remainder, cx);
                input.set_selection(at..at, cx);
            });
        }
        let chips_shown = !split.chips.is_empty();
        if chips_shown != self.chips_shown {
            self.chips_shown = chips_shown;
            let placeholder = if chips_shown {
                String::new()
            } else {
                self.runtime.read(cx).i18n().t("search.placeholder")
            };
            self.input
                .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        }
        cx.notify();
    }

    /// Backspace in the empty input: the last chip becomes the input's text, not
    /// submitted (D15). `false` when there is nothing to pull back, so the key goes on.
    fn unchip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        {
            let input = self.input.read(cx);
            if !input.text().is_empty() || input.is_composing() {
                return false;
            }
        }
        let Some(next) = unchip_last(&self.draft(cx)) else {
            return false;
        };
        self.send(RuntimeInput::Search(SearchCommand::UnchipLast), cx);
        let effects = self.combobox.input(&next, next.len());
        self.show_draft(&next, next.len(), cx);
        self.run(effects, window, cx);
        true
    }

    pub fn kind_control(&self) -> &Entity<SegmentedControl> {
        &self.kind
    }

    pub fn runtime(&self) -> &Entity<Runtime> {
        &self.runtime
    }

    /// The scroll state of the suggestion list, with its bar.
    pub fn suggestions_scroll(&self) -> &ScrollArea {
        &self.suggestions_scroll
    }

    /// Whether the search chips currently overflow on the left edge (painted with the
    /// left-edge fade scrim).
    pub fn chips_overflowing(&self) -> bool {
        self.chips_overflowing.get()
    }

    /// Number of completely hidden leading chips reported in the `+N` indicator.
    pub fn hidden_chips(&self) -> usize {
        self.hidden_chips
    }

    /// The suggestion list's accessible name (`listboxAriaLabel` of
    /// `SearchTagatorWrapper`: `search.tagSuggestions`).
    pub fn suggestion_list_label(&self, cx: &App) -> SharedString {
        SharedString::from(self.runtime.read(cx).i18n().t("search.tagSuggestions"))
    }

    /// The tag list's launcher and dialog.
    pub fn tag_list(&self) -> &Entity<TagListModal> {
        &self.tag_list
    }

    /// Ctrl+K: the focus goes into the field.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.input.focus_handle(cx), cx);
    }

    fn send(&self, input: RuntimeInput, cx: &mut Context<Self>) {
        self.runtime
            .update(cx, |runtime, cx| runtime.send(input, cx));
    }

    /// Inserts a syntax operator prefix from the popover's quiet bottom bar into the
    /// draft, keeps focus in the input, and updates autocomplete state.
    fn insert_syntax_hint(&mut self, insert: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.draft(cx);
        if !next.is_empty() && !next.chars().last().is_some_and(char::is_whitespace) {
            next.push(' ');
        }
        next.push_str(insert);
        let caret = next.len();
        self.send(
            RuntimeInput::Search(SearchCommand::Change(next.clone())),
            cx,
        );
        let effects = self.combobox.input(&next, caret);
        self.show_draft(&next, caret, cx);
        self.focus(window, cx);
        self.run(effects, window, cx);
    }

    fn popup_now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.popup_started)
    }

    /// Whether the search autocomplete popover is currently drawn (open or fading out).
    pub fn popup_present(&self) -> bool {
        self.popup_presence.is_present()
    }

    /// Whether the search autocomplete popover is animating in or out.
    pub fn popup_animating(&self, cx: &App) -> bool {
        self.popup_presence.is_present() && !self.popup_presence.is_settled(self.popup_now(cx))
    }

    fn sync_popup_presence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.popup_now(cx);
        let open = self.combobox.popup();
        self.popup_presence
            .set_reduced_motion(effective_reduce_motion(cx));
        if let Some((generation, duration)) = self.popup_presence.set_open(open, now) {
            hooks::busy_for(Busy::UiTransition, duration);
            self.popup_timer = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update_in(cx, |view, window, cx| {
                    if view.popup_presence.finish(generation) {
                        if !view.popup_presence.is_present() {
                            view.popup_snapshot = None;
                        }
                        cx.notify();
                        window.refresh();
                    }
                })
                .ok();
            }));
        }
        if !self.popup_presence.is_present() {
            self.popup_snapshot = None;
        }
    }

    fn sync_validation_presence(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.popup_now(cx);
        self.validation_presence
            .set_reduced_motion(effective_reduce_motion(cx));
        if let Some((generation, duration)) = self.validation_presence.set_open(open, now) {
            // The strip moves the header (and the grid) until its exit ends.
            hooks::busy_for(Busy::UiTransition, duration);
            self.validation_timer = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(duration).await;
                this.update_in(cx, |view, window, cx| {
                    if view.validation_presence.finish(generation) {
                        if !view.validation_presence.is_present() {
                            view.validation_snapshot = None;
                        }
                        cx.notify();
                        window.refresh();
                    }
                })
                .ok();
            }));
        }
        if !self.validation_presence.is_present() {
            self.validation_snapshot = None;
        }
    }

    /// Runs what the combobox asks for.
    fn run(&mut self, effects: Vec<ComboboxEffect>, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_popup_presence(window, cx);
        for effect in effects {
            match effect {
                ComboboxEffect::Suggest(input) => self.send(RuntimeInput::Suggestions(input), cx),
                ComboboxEffect::ReplaceToken {
                    range,
                    text,
                    value,
                    caret,
                } => {
                    // The token is in the input: its range moves by the chips' part of
                    // the draft before the change.
                    let start = split_draft(&self.draft(cx)).remainder_start;
                    let range = range.start.saturating_sub(start)..range.end.saturating_sub(start);
                    self.input
                        .update(cx, |input, cx| input.replace_range(range, &text, cx));
                    self.send(
                        RuntimeInput::Search(SearchCommand::Change(value.clone())),
                        cx,
                    );
                    // A pick for the last token ends in a space: it becomes a chip.
                    self.show_draft(&value, caret, cx);
                }
                ComboboxEffect::Submit => {
                    self.send(RuntimeInput::Search(SearchCommand::Submit), cx)
                }
                ComboboxEffect::FocusInput => self.focus(window, cx),
                // The search field replaces the token itself.
                ComboboxEffect::Pick(_) => {}
            }
        }
        cx.notify();
    }

    /// Brings the view in line with the runtime: the known tags, the answers to this
    /// field, a draft changed elsewhere, the media kind and the language.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.combobox.editor();
        let (events, focus) = self.runtime.update(cx, |runtime, _| {
            (
                runtime.take_suggestion_events_for(editor),
                runtime.take_search_focus(),
            )
        });
        let mut effects = Vec::new();
        if focus {
            self.focus(window, cx);
            // Focus listeners run only in an active window, and the window of a
            // comparison scenario on a display without a window manager never
            // becomes one. WebKit sends `focusin` for a programmatic focus in an
            // inactive window, so the session hears of this focus here; an active
            // window's listener follows and repeats nothing (the request is the same).
            if !window.is_window_active() {
                let caret = self.caret(cx);
                effects.extend(self.combobox.focus_in(caret));
            }
        }
        let (vocabulary, draft, kind, language) = {
            let model = self.runtime.read(cx).model();
            (
                model.library().known_tags().clone(),
                model.search().filter_input().to_owned(),
                model.search().media_kind(),
                model.language(),
            )
        };
        effects.extend(self.combobox.set_vocabulary(&vocabulary));
        for event in events {
            effects.extend(self.combobox.receive(event));
        }
        if draft != self.combobox.value() {
            effects.extend(self.combobox.set_value(&draft, draft.len()));
        }
        self.show_draft(&draft, draft.len(), cx);
        self.kind.update(cx, |control, cx| {
            control.set_value(Some(media_kind_value(kind).into()), cx)
        });
        if language != self.language {
            self.language = language;
            let i18n = I18n::new(language);
            let placeholder = if self.chips_shown {
                String::new()
            } else {
                i18n.t("search.placeholder")
            };
            self.input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, cx);
                input.set_label(i18n.t("search.placeholder"), cx);
            });
            self.kind.update(cx, |control, cx| {
                control.set_label(i18n.t("search.mediaKind"), cx);
                control.set_options(kind_options(&i18n), cx);
            });
        }
        self.run(effects, window, cx);
    }

    fn key(&mut self, key: ComboboxKey, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (handled, effects) = self.combobox.key(key);
        if handled && matches!(key, ComboboxKey::Up | ComboboxKey::Down) {
            if let Some(index) = self.combobox.active() {
                self.suggestions_scroll.handle.scroll_to_item(index);
            }
        }
        self.run(effects, window, cx);
        handled
    }

    /// The search part of Row 2: the 26px media-kind segmented control, a 14px divider,
    /// Ghost `Tag list`, and Ghost `Favorites only` toggle (`GhostFavorite` when active).
    pub fn tools(&self, i18n: &I18n<'_>, theme: Theme, cx: &App) -> Vec<AnyElement> {
        let favorites = self.runtime.read(cx).model().search().favorites_only();
        let runtime = self.runtime.downgrade();
        // The accessible name says what a click does; the tooltip says the current state.
        let (label, title) = if favorites {
            (
                "search.favoritesOnly.disable",
                "tooltips.showingFavoritesOnly",
            )
        } else {
            ("search.favoritesOnly.enable", "search.favoritesOnly.label")
        };
        let favorites_button = Button::new(FAVORITES_ID, i18n.t("search.favoritesOnly.label"))
            .variant(if favorites {
                ButtonVariant::GhostFavorite
            } else {
                ButtonVariant::Ghost
            })
            .height(tools_row::PILL_HEIGHT)
            .padding_x(tools_row::QUIET_PILL_PADDING_X)
            .leading_icon(IconName::Heart, tools_row::PILL_ICON_SIZE)
            .leading_icon_filled(favorites)
            .gap(tools_row::QUIET_PILL_GAP)
            .aria_label(i18n.t(label))
            .tooltip_content(TooltipContent::tier2(
                i18n.t(title),
                i18n.t("tooltips.favoritesOnlyHint"),
            ))
            .tooltip_placement(TooltipPlacement::Bottom)
            .pressed(favorites)
            .debug_selector(FAVORITES_ID)
            .on_click(move |_, _, cx| {
                crate::runtime::send(
                    &runtime,
                    RuntimeInput::Search(SearchCommand::ApplyFavorites(!favorites)),
                    cx,
                )
            });
        vec![
            hooks::target(Target::Button("search.mediaKind"), self.kind.clone()).into_any_element(),
            tools_divider(theme)
                .debug_selector(|| DIVIDER_SELECTOR.to_owned())
                .into_any_element(),
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tools_row::GROUP_GAP))
                .child(self.tag_list.read(cx).launcher(i18n))
                .child(hooks::target(Target::Button(label), favorites_button))
                .into_any_element(),
        ]
    }

    /// The validation message at the bottom of the island, while a submit was refused;
    /// else the search's notice until the draft changes. Animates enter (`140ms`) and
    /// exit (`100ms`) with `toast_slide_y` (`+8px -> 0`).
    pub fn validation(
        &mut self,
        i18n: &I18n<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let current = {
            let search = self.runtime.read(cx).model().search();
            if let Some(error) = search.validation_error() {
                Some(ValidationSnapshot {
                    selector: VALIDATION_SELECTOR,
                    tone: AlertTone::Error,
                    message: i18n.t(error.i18n_key()),
                })
            } else {
                search
                    .notice()
                    .map(|SearchNotice::TagRemoved { name }| ValidationSnapshot {
                        selector: NOTICE_SELECTOR,
                        tone: AlertTone::Info,
                        message: i18n.t_with(
                            "search.notices.tagRemoved",
                            &Params::new().with("name", name),
                        ),
                    })
            }
        };
        let open = current.is_some();
        if let Some(snapshot) = current {
            self.validation_snapshot = Some(snapshot);
        }
        self.sync_validation_presence(open, window, cx);
        if !self.validation_presence.is_present() {
            return None;
        }
        let snapshot = self.validation_snapshot.as_ref()?;
        let now = self.popup_now(cx);
        let opacity = self.validation_presence.opacity(now);
        let offset_y = self.validation_presence.translate_y(now);
        if !self.validation_presence.is_settled(now) {
            window.request_animation_frame();
        }
        let selector = snapshot.selector;
        Some(
            div()
                .relative()
                .when(open, |el| el.debug_selector(move || selector.to_owned()))
                .when(offset_y != 0.0, |el| el.top(px(offset_y)))
                .opacity(opacity)
                .pt(px(layout::alert::PADDING_TOP))
                .child(
                    Alert::new(selector, snapshot.message.clone())
                        .tone(snapshot.tone)
                        .animate_enter(false),
                )
                .into_any_element(),
        )
    }

    fn suggestion_list(
        &mut self,
        decor: Vec<OptionDecor>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.popup_presence.is_present() {
            return None;
        }
        let now = self.popup_now(cx);
        let open = self.combobox.popup() && self.popup_presence.is_open();
        if open {
            self.popup_snapshot = Some(SearchPopupSnapshot {
                items: self.combobox.items().clone(),
                decor,
                active: self.combobox.active(),
            });
        }
        let snapshot = self.popup_snapshot.as_ref()?;
        let opacity = self.popup_presence.opacity(now);
        let offset_y = self.popup_presence.translate_y(now);
        if !self.popup_presence.is_settled(now) {
            window.request_animation_frame();
        }
        let this = cx.entity().downgrade();
        let max_height = list::max_height(f32::from(window.viewport_size().height));
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let body = suggestion_list_body(
            SuggestionListIds {
                label: self.suggestion_list_label(cx),
                list: LIST_SELECTOR,
                option: "search-suggestion",
                option_selector,
                open,
            },
            &snapshot.items,
            snapshot.decor.clone(),
            snapshot.active,
            theme,
            &self.suggestions_scroll,
            Rc::new({
                let this = this.clone();
                move |index, window, cx| {
                    if open {
                        this.update(cx, |this, cx| {
                            let effects = this.combobox.pick_at(index);
                            this.run(effects, window, cx);
                        })
                        .ok();
                    }
                }
            }),
        )
        .border_0()
        .shadow_none()
        .rounded_b_none()
        .max_h(px(max_height));

        let syntax_bar = div()
            .id(SYNTAX_BAR_SELECTOR)
            .when(open, |el| {
                el.debug_selector(|| SYNTAX_BAR_SELECTOR.to_owned())
            })
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(5.0))
            .border_t_1()
            .border_color(color(roles.border_subtle))
            .bg(color(roles.bg_sidebar))
            .rounded_b(px(RADII.md - 1.0))
            .children(SYNTAX_HINTS.iter().map(|hint| {
                let this = this.clone();
                let insert = hint.insert;
                let id = hint.id;
                let hover_bg = roles.bg_hover;
                let hover_border = roles.border_strong;
                div()
                    .id(SharedString::from(format!("search-syntax-hint-{id}")))
                    .when(open, |el| {
                        el.debug_selector(move || syntax_hint_selector(id))
                    })
                    .role(Role::Button)
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(RADII.xs))
                    .border_1()
                    .border_color(color(roles.border_subtle))
                    .bg(color(roles.bg_elevated))
                    .font_family(fonts::MONO)
                    .text_size(px(TYPOGRAPHY.mono_sm.size))
                    .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
                    .text_color(color(roles.text_secondary))
                    .when(open, |el| {
                        el.cursor_pointer()
                            .hover(move |style| {
                                style.bg(color(hover_bg)).border_color(color(hover_border))
                            })
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                                this.update(cx, |this, cx| {
                                    this.insert_syntax_hint(insert, window, cx)
                                })
                                .ok();
                            })
                    })
                    .child(hint.label)
            }));

        let slide = -offset_y;
        let popover = div()
            .id("search-popover")
            .when(open, |el| el.occlude())
            .relative()
            .when(slide != 0.0, |el| el.top(px(slide)))
            .opacity(opacity)
            .flex()
            .flex_col()
            .rounded(px(RADII.md))
            .border_1()
            .border_color(color(roles.border_default))
            .bg(color(roles.bg_elevated))
            .shadow(fading_shadows(
                tokens.shadows.md,
                roles.bg_elevated,
                opacity,
            ))
            .child(body)
            .child(syntax_bar);

        Some(
            deferred(
                div()
                    .absolute()
                    // Flush with FRAME_ID's outer 1px border box across its full width.
                    .left(px(-1.))
                    .right(px(-1.))
                    .min_w(px(list::MIN_WIDTH))
                    .top(relative(1.))
                    .mt(px(list::GAP + 1.0))
                    .child(popover),
            )
            .with_priority(crate::ui::layers::priority::POPOVER)
            .into_any_element(),
        )
    }
}

/// The tag a chip stands for: its token without the exclusion sign and the quotes.
/// An operator names no tag.
fn tag_name(chip: &Chip) -> Option<String> {
    (chip.kind != ChipKind::Operator).then(|| read_tag_token(&chip.label).value)
}

/// One chip (D16): the token as written on a [`TagChip`] coloured by its kind (a tag in
/// its own colours, an excluded tag always in the error colours, an operator in mono),
/// with the tag's icon, and a × that removes the token and submits. The × has an
/// accessible name and no tooltip of its own.
#[allow(clippy::too_many_arguments)]
fn chip_element(
    index: usize,
    chip: &Chip,
    look: &TagLook,
    icons: &TagIcons,
    i18n: &I18n<'_>,
    theme: Theme,
    bar: WeakEntity<SearchBar>,
    runtime: WeakEntity<Runtime>,
    chip_rights: Rc<RefCell<Vec<f32>>>,
) -> AnyElement {
    let roles = &theme.tokens().roles;
    let colors = chip_layout::tag_colors(roles, chip.kind, look.style);
    let metrics = TagChipSize::Search.metrics();
    let name = i18n.t_with(
        "search.removeToken",
        &Params::new().with("tag", chip.label.as_str()),
    );
    let remove = Button::icon(("search-chip-remove", index), IconName::Close, name)
        .size(metrics.remove_size)
        .icon_size(metrics.remove_icon_size)
        .transparent(true)
        .tint(Some(colors.text))
        .debug_selector(chip_remove_selector(index))
        .on_click(move |_, window, cx| {
            crate::runtime::send(
                &runtime,
                RuntimeInput::Search(SearchCommand::RemoveChip(index)),
                cx,
            );
            // The focus stays in the field, as after Clear.
            if let Some(bar) = bar.upgrade() {
                let handle = bar.read(cx).input.focus_handle(cx);
                window.focus(&handle, cx);
            }
        });
    let target = chip_remove_target(index);
    let border = chip_layout::border(theme.tokens(), chip.kind, colors.custom_background);
    TagChip::new(
        ("search-chip", index),
        chip.label.clone(),
        TagChipSize::Search,
        colors,
        theme,
    )
    .mono(chip.kind == ChipKind::Operator)
    .border_color(Some(border))
    .icon(icon_of(look, icons))
    .icon_selector(chip_icon_selector(index))
    .remove(Some(
        hooks::target(Target::Button(&target), remove).into_any_element(),
    ))
    .element()
    .relative()
    .debug_selector(move || chip_selector(index))
    .whitespace_nowrap()
    .child(
        canvas(
            move |bounds, _, _| {
                if let Some(slot) = chip_rights.borrow_mut().get_mut(index) {
                    *slot = f32::from(bounds.right()) + metrics.border;
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
    .into_any_element()
}

/// A thin vertical line between the groups of the tools row (`h-3.5 w-px
/// bg-outline-variant`). It is a filled box one pixel wide: GPUI draws no left border
/// on a box only as wide as that border.
pub fn tools_divider(theme: Theme) -> Div {
    div()
        .flex_none()
        .w(px(tools_row::DIVIDER_WIDTH))
        .h(px(tools_row::DIVIDER_HEIGHT))
        .bg(color(theme.tokens().roles.border_subtle))
}

/// What a press on the option at an index does.
pub(crate) type PickHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The ids of a suggestion list and its options.
pub(crate) struct SuggestionListIds {
    /// The list's accessible name (`listboxAriaLabel`).
    pub label: SharedString,
    /// The list's element id and debug selector.
    pub list: &'static str,
    /// The element id of the options, with their index.
    pub option: &'static str,
    /// The debug selector of the option at an index.
    pub option_selector: fn(usize) -> String,
    /// Whether the popup is logically open (`false` while fading out: non-interactive
    /// and without debug selectors).
    pub open: bool,
}

/// A suggestion list (`SearchSuggestionsList` with its options) without its place: the
/// caller positions it and sets its height. A press on an option calls `on_pick` with
/// its index and keeps the focus in the field (`mousedown` with `preventDefault`).
pub(crate) fn suggestion_list_body(
    ids: SuggestionListIds,
    items: &Arc<[TagSuggestion]>,
    decor: Vec<OptionDecor>,
    active: Option<usize>,
    theme: Theme,
    scroll: &ScrollArea,
    on_pick: PickHandler,
) -> Stateful<Div> {
    let tokens = theme.tokens();
    let roles = &tokens.roles;
    let highlight = HighlightStyle {
        color: Some(color(roles.accent_text)),
        font_weight: Some(FontWeight::BOLD),
        ..HighlightStyle::default()
    };
    let open = ids.open;
    let option_selector = ids.option_selector;
    let options = items.iter().enumerate().map(|(index, item)| {
        let decor = decor.get(index).cloned().unwrap_or_default();
        let icon_id = move || format!("{}-icon", option_selector(index));
        let mut highlights = Vec::new();
        let mut at = 0;
        for (text, bold) in highlight_runs(&item.value, &item.ranges) {
            if bold {
                highlights.push((at..at + text.len(), highlight));
            }
            at += text.len();
        }
        let is_active = active == Some(index);
        let on_pick = on_pick.clone();
        div()
            .id((ids.option, index))
            .when(open, |el| el.debug_selector(move || option_selector(index)))
            .role(Role::ListBoxOption)
            .aria_selected(is_active)
            .w_full()
            .flex()
            .items_center()
            .gap(px(list::OPTION_GAP))
            .px(px(list::OPTION_PADDING_X))
            .py(px(list::OPTION_PADDING_Y))
            .rounded(px(RADII.sm))
            .text_color(color(roles.text_primary))
            .when(open, |el| el.cursor_pointer())
            .map(|option| {
                if is_active {
                    option.bg(color(roles.accent_subtle))
                } else if open {
                    option.hover(|style| {
                        style.bg(color(
                            roles
                                .text_primary
                                .with_alpha_percent(list::HOVER_FILL_PERCENT),
                        ))
                    })
                } else {
                    option
                }
            })
            .when(open, |option| {
                option.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    on_pick(index, window, cx);
                })
            })
            // The icon of a tag that has one, the text, and a dot in the tag's colour.
            .children(
                decor
                    .icon
                    .map(|icon| icon_element(icon, list::OPTION_ICON_SIZE, theme, Some(icon_id()))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(StyledText::new(item.value.clone()).with_highlights(highlights)),
            )
            .children(decor.dot.map(|dot| {
                div()
                    .flex_none()
                    .size(px(list::OPTION_DOT_SIZE))
                    .rounded(px(list::OPTION_DOT_SIZE / 2.0))
                    .bg(color(dot))
            }))
    });
    let list_selector = ids.list;
    div()
        .id(ids.list)
        .when(open, |el| {
            el.debug_selector(move || list_selector.to_owned())
        })
        .role(Role::ListBox)
        .aria_label(ids.label)
        .when(open, |el| {
            el.occlude()
                .track_scroll(&scroll.handle)
                .overflow_y_scroll()
        })
        .when(!open, |el| el.overflow_hidden())
        // A deferred list is painted with the window's defaults: the font is set here.
        .font_family(fonts::SANS)
        .text_size(px(TYPOGRAPHY.body_size))
        .flex()
        .flex_col()
        .gap(px(list::ITEM_GAP))
        .p(px(list::PADDING))
        .rounded(px(RADII.md))
        .border_1()
        .border_color(color(roles.border_default))
        .bg(color(roles.bg_elevated))
        .shadow(theme::box_shadows(tokens.shadows.md))
        .children(options)
        .when(open, |el| el.child(scroll.bar_element()))
}

impl Render for SearchBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::active(cx);
        let roles = &theme.tokens().roles;
        let i18n = self.runtime.read(cx).i18n();
        let focused = self.frame_highlighted(window, cx);
        let runtime = self.runtime.downgrade();
        let this = cx.entity().downgrade();

        // The popover anchors to the full search field frame (`FRAME_ID`), so adding
        // chips never shifts it right or lets it protrude under the Search button.
        let decor = if self.combobox.popup() {
            option_decor(
                &self.runtime,
                self.combobox.items().iter().map(|item| item.value.as_str()),
                window,
                cx,
            )
        } else {
            Vec::new()
        };
        let list = self.suggestion_list(decor, theme, window, cx);
        let input = div()
            .debug_selector(|| INPUT_SELECTOR.to_owned())
            .relative()
            .flex_1()
            .min_w(px(chip_layout::INPUT_MIN_WIDTH))
            .text_size(px(TYPOGRAPHY.body_sm.size))
            // Backspace at the start of the empty input pulls the last chip back.
            .capture_action(
                cx.listener(|this, action: &field_actions::EditText, window, cx| {
                    if action.0 == Edit::DeleteBackward && this.unchip(window, cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &field_actions::Confirm, window, cx| {
                if !this.key(ComboboxKey::Enter, window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &field_actions::Cancel, window, cx| {
                if !this.key(ComboboxKey::Escape, window, cx) {
                    cx.propagate();
                }
            }))
            .capture_action(cx.listener(|this, _: &field_actions::Up, window, cx| {
                if this.key(ComboboxKey::Up, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &field_actions::Down, window, cx| {
                if this.key(ComboboxKey::Down, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let caret = this.caret(cx);
                    let effects = this.combobox.click(caret);
                    this.run(effects, window, cx);
                }),
            )
            .child(self.input.clone());

        // The chips stand before the input on one line. When they do not fit, their box
        // gives way down to nothing and shows their end, so the last chips and the
        // caret stay in view; a left-edge fade scrim and compact `+N` hidden-chip count
        // signal left overflow without hard-clipping text against the magnifier icon.
        let draft = self.draft(cx);
        let split = split_draft(&draft);
        if split.chips.is_empty() {
            self.chips_overflowing.set(false);
            self.hidden_chips = 0;
        } else {
            self.hidden_chips = self.hidden_chips.min(split.chips.len().saturating_sub(1));
        }
        let names: Vec<String> = split
            .chips
            .iter()
            .map(|chip| tag_name(chip).unwrap_or_default())
            .collect();
        let looks = looks_of(&self.runtime, names.iter().map(String::as_str), cx);
        show_icons(&self.runtime, &looks, window, cx);
        let icons = self.runtime.read(cx).tag_icon_images().clone();
        let icons = icons.read(cx);
        let tokens_width: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
        let overflow_badge = (self.hidden_chips > 0).then(|| {
            let hidden = self.hidden_chips;
            div()
                .id(CHIPS_OVERFLOW_SELECTOR)
                .debug_selector(|| CHIPS_OVERFLOW_SELECTOR.to_owned())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(chip_layout::height()))
                .px(px(chip_layout::OVERFLOW_BADGE_PADDING_X))
                .rounded(px(RADII.xs))
                .border_1()
                .border_color(color(roles.border_default))
                .bg(color(roles.bg_active))
                .font_family(fonts::MONO)
                .text_size(px(TYPOGRAPHY.mono_sm.size))
                .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
                .text_color(color(roles.text_secondary))
                .whitespace_nowrap()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        window.prevent_default();
                        this.focus(window, cx);
                    }),
                )
                .child(format!("+{hidden}"))
        });
        let chips = (!split.chips.is_empty()).then(|| {
            let content_left: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
            let content_width: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
            let chip_rights: Rc<RefCell<Vec<f32>>> =
                Rc::new(RefCell::new(vec![0.0; split.chips.len()]));
            let content_left_probe = content_left.clone();
            let content_width_probe = content_width.clone();
            let tokens_width_read = tokens_width.clone();
            let chip_rights_read = chip_rights.clone();
            let chips_overflowing = self.chips_overflowing.clone();
            let current_hidden = self.hidden_chips;
            let this_for_prepaint = this.clone();
            let bg_input = roles.bg_input;
            let inner_row = div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(chip_layout::ROW_GAP))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            content_left_probe.set(Some(f32::from(bounds.left())));
                            content_width_probe.set(Some(f32::from(bounds.size.width)));
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .children(split.chips.iter().zip(&looks).enumerate().map(
                    |(index, (chip, look))| {
                        chip_element(
                            index,
                            chip,
                            look,
                            icons,
                            &i18n,
                            theme,
                            this.clone(),
                            runtime.clone(),
                            chip_rights.clone(),
                        )
                    },
                ));
            let left_fade_scrim = canvas(
                move |bounds, window, cx| {
                    let chips_left = f32::from(bounds.left());
                    let overflowing = content_left
                        .get()
                        .is_some_and(|left| left < chips_left - 0.5);
                    chips_overflowing.set(overflowing);
                    let available_without_badge = tokens_width_read.get().map(|w| {
                        (w - chip_layout::INPUT_MIN_WIDTH - chip_layout::ROW_GAP).max(0.0)
                    });
                    let next_hidden = if overflowing {
                        match (content_width.get(), available_without_badge) {
                            (Some(cw), Some(avail)) => chip_layout::hidden_overflow_count(
                                &chip_rights_read.borrow(),
                                cw,
                                chips_left,
                                avail,
                            ),
                            _ => 0,
                        }
                    } else {
                        0
                    };
                    if next_hidden != current_hidden {
                        let view = this_for_prepaint.clone();
                        window.defer(cx, move |_, cx| {
                            view.update(cx, |this, cx| {
                                if this.hidden_chips != next_hidden {
                                    this.hidden_chips = next_hidden;
                                    cx.notify();
                                }
                            })
                            .ok();
                        });
                    }
                    overflowing
                },
                move |bounds, overflowing, window, _| {
                    if overflowing {
                        let fade = gpui::linear_gradient(
                            90.,
                            gpui::linear_color_stop(
                                color(bg_input),
                                chip_layout::OVERFLOW_FADE_SOLID_STOP,
                            ),
                            gpui::linear_color_stop(color(bg_input.with_alpha_percent(0)), 1.0),
                        );
                        window.paint_quad(gpui::fill(bounds, fade));
                    }
                },
            )
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(chip_layout::OVERFLOW_FADE_WIDTH))
            .max_w_full();
            div()
                .debug_selector(|| CHIPS_SELECTOR.to_owned())
                .relative()
                .flex()
                .min_w_0()
                .overflow_hidden()
                .justify_end()
                .items_center()
                // A press on a chip only puts the focus in the input (D15).
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        window.prevent_default();
                        this.focus(window, cx);
                    }),
                )
                .child(inner_row)
                .child(left_fade_scrim)
        });
        let tokens = div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(chip_layout::ROW_GAP))
            .child(
                canvas(
                    move |bounds, _, _| tokens_width.set(Some(f32::from(bounds.size.width))),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(overflow_badge)
            .children(chips)
            .child(hooks::target(Target::SearchField, input));

        let show_hint = !focused && draft.is_empty();
        let hint = show_hint.then(|| {
            div()
                .debug_selector(|| HINT_SELECTOR.to_owned())
                .flex_none()
                .rounded(px(shortcut_hint::RADIUS))
                .px(px(shortcut_hint::PADDING_X))
                .py(px(shortcut_hint::PADDING_Y))
                .bg(color(roles.bg_elevated))
                .text_color(color(roles.text_secondary))
                .font_family(fonts::MONO)
                .text_size(px(shortcut_hint::FONT_SIZE))
                .line_height(px(shortcut_hint::LINE_HEIGHT))
                .child(shortcut_hint::TEXT)
        });

        let show_clear = !draft.is_empty()
            || self
                .runtime
                .read(cx)
                .model()
                .search()
                .has_clearable_filters();
        let clear = show_clear.then(|| {
            let runtime = runtime.clone();
            let this = this.clone();
            Button::icon(CLEAR_ID, IconName::Close, i18n.t("search.clearFilters"))
                .size(field::CLEAR_SIZE)
                .icon_size(field::CLEAR_ICON_SIZE)
                .tooltip_content(TooltipContent::tier1(i18n.t("tooltips.clearSearch")))
                .tooltip_placement(TooltipPlacement::Bottom)
                // Inside the field, which has the syntax hint as its tooltip.
                .owns_pointer(true)
                .transparent(true)
                .debug_selector(CLEAR_ID)
                .on_click(move |_, window, cx| {
                    crate::runtime::send(&runtime, RuntimeInput::Search(SearchCommand::Clear), cx);
                    // The focus returns to the field (`requestAnimationFrame` in Solid).
                    if let Some(this) = this.upgrade() {
                        let handle = this.read(cx).input.focus_handle(cx);
                        window.focus(&handle, cx);
                    }
                })
        });

        let submit = Button::new(SUBMIT_ID, i18n.t("workspace.search"))
            .variant(ButtonVariant::Primary)
            .height(field::SUBMIT_HEIGHT)
            .text_size(field::SUBMIT_FONT_SIZE)
            .tooltip_content(TooltipContent::with_shortcut(
                i18n.t("tooltips.runSearch"),
                "Enter",
            ))
            .tooltip_placement(TooltipPlacement::Bottom)
            .debug_selector(SUBMIT_ID)
            .on_click(move |_, _, cx| {
                crate::runtime::send(&runtime, RuntimeInput::Search(SearchCommand::Submit), cx)
            });

        let retry = self.combobox.failed().then(|| {
            let this = this.clone();
            Button::new(RETRY_ID, i18n.t("search.suggestionsRetry"))
                .variant(ButtonVariant::Ghost)
                .debug_selector(RETRY_ID)
                .on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| {
                        let effects = this.combobox.retry();
                        this.run(effects, window, cx);
                    })
                    .ok();
                })
        });

        let frame = div()
            .id(FRAME_ID)
            .debug_selector(|| FRAME_ID.to_owned())
            .relative()
            .track_focus(&self.frame_focus)
            .flex()
            .flex_1()
            .min_w_0()
            .h(px(field::HEIGHT))
            .items_center()
            .gap(px(field::GAP))
            .pl(px(field::PADDING_LEFT))
            .pr(px(field::PADDING_RIGHT))
            .py(px(field::PADDING_Y))
            .rounded(px(field::RADIUS))
            .border_1()
            .border_color(color(if focused {
                roles.accent
            } else {
                roles.border_default
            }))
            .bg(color(roles.bg_input))
            .tooltip_with_options(
                TooltipContent::tier2_with_shortcut(
                    i18n.t("tooltips.searchByTags"),
                    i18n.t("tooltips.searchByTagsHint"),
                    shortcut_hint::TEXT,
                ),
                TooltipOptions::new(TooltipPlacement::Bottom)
                    .focus_handle(self.input.focus_handle(cx)),
                cx,
            )
            .child(
                Icon::new(IconName::Search)
                    .size(field::ICON_SIZE)
                    .color(color(roles.text_secondary)),
            )
            .child(tokens)
            .children(retry)
            .children(hint)
            .children(clear)
            .children(list);

        // The field and adjacent Search button are no drag surface of the header around
        // them; empty Row 1 space beside them moves and maximises the window.
        super::chrome::no_drag(
            div()
                .id("search-field-slot")
                .debug_selector(|| FIELD_SELECTOR.to_owned())
                .relative()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(field::SUBMIT_GAP))
                .min_w_0()
                .max_w(px(search_row::SEARCH_MAX_WIDTH)),
        )
        .child(frame)
        .child(hooks::target(Target::Button("workspace.search"), submit))
        // In a box of no size: the modal draws itself over the window without taking
        // a flex slot or adding `.gap(...)` beside the search input and Search button.
        .child(div().absolute().size_0().child(self.tag_list.clone()))
    }
}
