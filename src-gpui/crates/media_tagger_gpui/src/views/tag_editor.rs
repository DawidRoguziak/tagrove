//! The tag editor (`TagEditor.tsx`): the assigned tags as chips and a field for a new
//! one, with the suggestions of the search field. The lightbox (epic E16) and the bulk
//! dock (epic E14) own one each. The dock draws chips and a borderless field in one
//! frame; the lightbox's side panel draws the chips as a row of their own and a boxed
//! field under them (`TagEditorVariant::separate_field`).
//!
//! The owner gives the editor its [`TagEditorProps`] (tags, texts, disabled, loading)
//! and listens to [`TagEditorEvent`]: a typed or picked tag to add, a chip's tag to
//! remove, a changed draft. The editor never writes anything itself. Its field's session
//! is a [`Combobox`] with [`TAG_EDITOR_COMBOBOX`]; suggestions are searched by the
//! runtime's suggestion client on the executor and never include the assigned tags.
//! The list is drawn over the window next to the field (the `viewport` strategy), so
//! the frame's own scrolling never clips it.

use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    canvas, deferred, div, prelude::*, px, AnyElement, App, Bounds, Context, Entity, EventEmitter,
    FocusHandle, Focusable, MouseButton, Pixels, ScrollHandle, SharedString, Subscription, Task,
    Window,
};
use media_tagger_client::{
    controls::{tag_chip_colors, ButtonVariant, TagChipSize, TooltipContent, TooltipPlacement},
    i18n::Params,
    icons::IconName,
    overlay::{ModalMotion, ModalPresence},
    probe::Busy,
    runtime::RuntimeInput,
    search::{Combobox, ComboboxEffect, ComboboxKey, EditorId, TagSuggestion},
    tagging::{
        editing_disabled, editor_content, editor_visuals, layout, list_placement, EditorContent,
        ListPlacement, Rect, SuggestionPlacement, TagEditorVariant, TAG_EDITOR_COMBOBOX,
    },
    text::FieldChrome,
    theme::{Shadow, TYPOGRAPHY},
};
use media_tagger_core::models::TagCategoryFilter;

use super::search::{suggestion_list_body, SuggestionListIds};
use crate::control::hooks::{self, Target};
use crate::tag_icons::TagIcons;
use crate::{
    runtime::Runtime,
    ui::{
        button::Button,
        layers, motion,
        scrollbar::{OverlayScrollbar, ScrollArea},
        tag_chip::{icon_of, looks_of, option_decor, show_icons, OptionDecor, TagChip, TagLook},
        text_input::{actions as field_actions, TextInput, TextInputEvent},
        theme::{self, box_shadows, color, fading_shadows},
    },
};

/// The accessible name of a chip's remove button, from its tag.
pub type RemoveLabel = Rc<dyn Fn(&str) -> SharedString>;

/// What the owner decides.
#[derive(Clone, Default)]
pub struct TagEditorProps {
    pub variant: TagEditorVariant,
    /// The assigned tags, shown as chips and never suggested.
    pub tags: Vec<String>,
    /// Shown without tags (`emptyText`).
    pub empty_text: Option<SharedString>,
    /// Shown instead of the chips while the tags load; editing is disabled then
    /// (`loadingText`).
    pub loading_text: Option<SharedString>,
    pub disabled: bool,
    /// The field's accessible name (`inputAriaLabel`).
    pub input_label: SharedString,
    /// The suggestion list's accessible name (`listboxAriaLabel`).
    pub list_label: SharedString,
    pub placeholder: SharedString,
    /// Chips get a remove button with this name; `None`: add-only chips.
    pub remove_label: Option<RemoveLabel>,
    pub placement: SuggestionPlacement,
    /// What the field suggests: the whole vocabulary (`None`), the tags without a
    /// category or those of one category (plan "tags v2", decision 2).
    pub scope: Option<TagCategoryFilter>,
    /// The category whose field this is (the lightbox's side panel has one per
    /// category): its debug selectors end in `:<id>` and its E2E name in `-<id>`
    /// ([`suffixed`]). `None`: the plain names.
    pub category: Option<i64>,
    /// An icon inside the field, before the text (the tag dialog's meta-tag field).
    pub leading_icon: Option<IconName>,
    /// Tab and Shift+Tab in the field ask the owner for the next or the previous scope
    /// ([`TagEditorEvent::CycleScope`]) instead of moving the focus (the bulk dock's
    /// field with categories). `false`: they move the focus as anywhere else.
    pub tab_cycles: bool,
}

/// What the editor asks of its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagEditorEvent {
    /// The field's text changed by typing (`onDraftChange`).
    DraftChanged(String),
    /// Enter without an active suggestion (the draft), or a picked suggestion
    /// (`onAddTag`).
    AddTag(String),
    /// A chip's remove button (`onRemoveTag`).
    RemoveTag(String),
    /// Tab (`forward`) or Shift+Tab in the field while [`TagEditorProps::tab_cycles`]:
    /// the owner switches the field to the next or the previous scope. The focus and
    /// the draft stay; an open suggestion list searches again in the new scope.
    CycleScope { forward: bool },
}

/// A debug selector of an editor: `base` for the plain names, `base:<id>` for the field
/// of category `id`.
pub fn suffixed(base: &str, category: Option<i64>) -> String {
    match category {
        None => base.to_owned(),
        Some(id) => format!("{base}:{id}"),
    }
}

/// The E2E name (`field:<id>`) of the field of a lightbox's tag editor: `lightbox-tag`
/// for the general field, `lightbox-tag-<id>` for the field of category `id`.
pub fn lightbox_field_target(category: Option<i64>) -> String {
    match category {
        None => "lightbox-tag".to_owned(),
        Some(id) => format!("lightbox-tag-{id}"),
    }
}

/// The debug selector of the field's box and of the suggestion list.
pub const INPUT_SELECTOR: &str = "tag-editor-input";
/// The debug selector of the chips' own row when the field stands apart from them.
pub const CHIPS_SELECTOR: &str = "tag-editor-chips";
pub const LIST_SELECTOR: &str = "tag-editor-suggestions";

/// The id and debug selector of the Retry button shown after a failed suggestion
/// search (`SearchTagator`'s button after the input).
pub const RETRY_ID: &str = "tag-editor-suggestions-retry";

/// The debug selector of the suggestion at `index`.
pub fn option_selector(index: usize) -> String {
    format!("tag-editor-suggestion-{index}")
}

/// The debug selector of the chip of the tag at `index` and of its remove button.
pub fn chip_selector(index: usize) -> String {
    format!("tag-editor-chip-{index}")
}

/// The debug selector of the icon of the chip at `index`.
pub fn icon_selector(index: usize) -> String {
    format!("tag-editor-chip-icon-{index}")
}

pub fn remove_selector(index: usize) -> String {
    format!("tag-editor-remove-{index}")
}

struct PopupSnapshot {
    items: Arc<[TagSuggestion]>,
    decor: Vec<OptionDecor>,
    active: Option<usize>,
    placement: ListPlacement,
}

pub struct TagEditor {
    runtime: Entity<Runtime>,
    input: Entity<TextInput>,
    combobox: Combobox,
    props: TagEditorProps,
    scroll: ScrollHandle,
    scroll_bar: OverlayScrollbar,
    /// The scroll state of the open suggestion list.
    suggestions_scroll: ScrollArea,
    /// Where the field's box was last laid out, for the suggestion list.
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Popover open/close animation (`130ms`/`90ms`, `±4px`, `Busy::UiTransition`).
    popup_presence: ModalPresence,
    popup_started: Instant,
    popup_timer: Option<Task<()>>,
    popup_snapshot: Option<PopupSnapshot>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TagEditorEvent> for TagEditor {}

impl Focusable for TagEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl TagEditor {
    pub fn new(
        runtime: Entity<Runtime>,
        props: TagEditorProps,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let vocabulary = runtime.read(cx).model().library().known_tags().clone();
        let separate = props.variant.separate_field();
        let input = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            if separate {
                // A field of its own under the chips, as the panel's other fields.
                input.set_chrome(FieldChrome::Boxed, cx);
                input.set_height(Some(layout::LIGHTBOX_FIELD_HEIGHT), cx);
            } else {
                input.set_chrome(FieldChrome::Bare, cx);
                input.set_height(Some(layout::BULK_INPUT_HEIGHT), cx);
            }
            input
        });
        let combobox = Combobox::new(EditorId::next(), TAG_EDITOR_COMBOBOX, vocabulary);
        let input_focus = input.focus_handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this, input, event, window, cx| {
                let (text, caret) = {
                    let input = input.read(cx);
                    (input.text().to_owned(), input.selection_start())
                };
                let effects = match event {
                    TextInputEvent::Changed if text != this.combobox.value() => {
                        cx.emit(TagEditorEvent::DraftChanged(text.clone()));
                        this.combobox.input(&text, caret)
                    }
                    _ => this.combobox.caret_moved(caret),
                };
                this.run(effects, window, cx);
            }),
            // As in the search header: the session reacts right after the frame in
            // which the focus moved.
            cx.on_focus_in(&input_focus, window, |_, window, cx| {
                cx.defer_in(window, |this, window, cx| {
                    let caret = this.input.read(cx).selection_start();
                    let effects = this.combobox.focus_in(caret);
                    this.run(effects, window, cx);
                    this.reveal_input(window, cx);
                });
            }),
            cx.on_focus_out(&input_focus, window, |_, _, window, cx| {
                cx.defer_in(window, |this, window, cx| {
                    let effects = this.combobox.focus_out();
                    this.run(effects, window, cx);
                });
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
            for effect in this.combobox.dispose() {
                if let ComboboxEffect::Suggest(input) = effect {
                    this.runtime.update(cx, |runtime, cx| {
                        runtime.send(RuntimeInput::Suggestions(input), cx)
                    });
                }
            }
        })
        .detach();
        let mut editor = Self {
            runtime,
            input,
            combobox,
            props: TagEditorProps::default(),
            scroll: ScrollHandle::new(),
            scroll_bar: OverlayScrollbar::new(),
            suggestions_scroll: ScrollArea::new(),
            anchor: Rc::default(),
            popup_presence: ModalPresence::new(
                false,
                motion::effective_reduce_motion(cx),
                ModalMotion::POPOVER,
                Duration::ZERO,
            ),
            popup_started: cx.background_executor().now(),
            popup_timer: None,
            popup_snapshot: None,
            _subscriptions: subscriptions,
        };
        editor.set_props(props, window, cx);
        editor
    }

    pub fn props(&self) -> &TagEditorProps {
        &self.props
    }

    /// Tab or Shift+Tab in the field: the owner's next scope while
    /// [`TagEditorProps::tab_cycles`] (and the field takes input), otherwise the key
    /// goes on to the layer stack, which moves the focus.
    fn cycle_scope(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.props.tab_cycles && !self.editing_disabled() {
            cx.emit(TagEditorEvent::CycleScope { forward });
        } else {
            cx.propagate();
        }
    }

    /// The field's session.
    pub fn combobox(&self) -> &Combobox {
        &self.combobox
    }

    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    /// The field's text.
    pub fn draft<'a>(&self, cx: &'a App) -> &'a str {
        self.input.read(cx).text()
    }

    /// Whether the field and the remove buttons take input.
    pub fn editing_disabled(&self) -> bool {
        editing_disabled(self.props.disabled, self.props.loading_text.is_some())
    }

    /// The owner's new props: the assigned tags are no longer suggested, a disabled
    /// editor closes its list and gives up the focus.
    pub fn set_props(
        &mut self,
        props: TagEditorProps,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.props = props;
        let disabled = self.editing_disabled();
        let (label, placeholder, leading_icon) = (
            self.props.input_label.clone(),
            self.props.placeholder.clone(),
            self.props.leading_icon,
        );
        self.input.update(cx, |input, cx| {
            input.set_label(label, cx);
            input.set_placeholder(placeholder, cx);
            input.set_leading_icon(leading_icon, cx);
            input.set_disabled(disabled, window, cx);
        });
        let definitions = self
            .runtime
            .read(cx)
            .model()
            .library()
            .vocabulary()
            .tags()
            .clone();
        let mut effects = self.combobox.set_excluded(self.props.tags.clone());
        effects.extend(self.combobox.set_scope(self.props.scope, &definitions));
        effects.extend(self.combobox.set_disabled(disabled));
        self.run(effects, window, cx);
        self.reveal_input(window, cx);
    }

    /// The owner changed the draft (a tag was added and the field cleared); the list is
    /// not opened by it.
    pub fn set_draft(&mut self, draft: &str, window: &mut Window, cx: &mut Context<Self>) {
        if draft == self.input.read(cx).text() {
            return;
        }
        let effects = self.combobox.set_value(draft, draft.len());
        self.input.update(cx, |input, cx| input.set_text(draft, cx));
        self.run(effects, window, cx);
        self.reveal_input(window, cx);
    }

    /// The overlay bar of the frame of tags.
    pub fn scrollbar(&self) -> &OverlayScrollbar {
        &self.scroll_bar
    }

    /// The scroll state of the suggestion list, with its bar.
    pub fn suggestions_scroll(&self) -> &ScrollArea {
        &self.suggestions_scroll
    }

    /// Gives the field the focus (`inputRef` of the owner).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.input.focus_handle(cx), cx);
    }

    /// Keeps the field in view inside a frame that scrolls (`revealInput`): the field
    /// is the frame's last child. Only a focused field is revealed; an editor without the
    /// focus keeps the frame where the user scrolled it. A field apart from the chips is
    /// outside what scrolls and always in view.
    fn reveal_input(&self, window: &Window, cx: &App) {
        if self.props.variant.separate_field() || !self.input.focus_handle(cx).is_focused(window) {
            return;
        }
        self.scroll.scroll_to_item(self.field_index());
    }

    /// The field's place among the frame's children: after the chips or the status.
    fn field_index(&self) -> usize {
        match editor_content(
            self.props.loading_text.is_some(),
            self.props.tags.len(),
            self.props.empty_text.is_some(),
        ) {
            EditorContent::Tags => self.props.tags.len(),
            EditorContent::Loading | EditorContent::Empty => 1,
            EditorContent::Nothing => 0,
        }
    }

    fn send(&self, input: RuntimeInput, cx: &mut Context<Self>) {
        self.runtime
            .update(cx, |runtime, cx| runtime.send(input, cx));
    }

    fn popup_now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.popup_started)
    }

    /// Whether the autocomplete popover is currently animating in or out.
    pub fn popup_animating(&self, cx: &App) -> bool {
        self.popup_presence.is_present() && !self.popup_presence.is_settled(self.popup_now(cx))
    }

    /// Whether the autocomplete popover is currently drawn (open or fading out).
    pub fn popup_present(&self) -> bool {
        self.popup_presence.is_present()
    }

    fn sync_popup_presence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.popup_now(cx);
        let open = self.combobox.popup();
        let reduced = motion::effective_reduce_motion(cx);
        self.popup_presence.set_reduced_motion(reduced);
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

    fn run(&mut self, effects: Vec<ComboboxEffect>, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_popup_presence(window, cx);
        for effect in effects {
            match effect {
                ComboboxEffect::Suggest(input) => self.send(RuntimeInput::Suggestions(input), cx),
                ComboboxEffect::Pick(tag) => {
                    if !self.editing_disabled() {
                        cx.emit(TagEditorEvent::AddTag(tag));
                    }
                }
                ComboboxEffect::Submit => {
                    if !self.editing_disabled() {
                        let draft = self.input.read(cx).text().to_owned();
                        cx.emit(TagEditorEvent::AddTag(draft));
                    }
                }
                ComboboxEffect::FocusInput => self.focus(window, cx),
                // Picks go to the owner (`pick_to_owner`); nothing replaces a token.
                ComboboxEffect::ReplaceToken { .. } => {}
            }
        }
        cx.notify();
    }

    /// The known tags and the answers to this field.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.combobox.editor();
        let events = self
            .runtime
            .update(cx, |runtime, _| runtime.take_suggestion_events_for(editor));
        let (vocabulary, definitions) = {
            let known = self.runtime.read(cx).model().library().vocabulary();
            (known.known_tags().clone(), known.tags().clone())
        };
        let mut effects = self.combobox.set_vocabulary(&vocabulary);
        effects.extend(self.combobox.set_scope(self.props.scope, &definitions));
        for event in events {
            effects.extend(self.combobox.receive(event));
        }
        // The texts are the owner's; it gives new props when the language changes.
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

    fn chip(
        &self,
        index: usize,
        tag: &str,
        look: &TagLook,
        icons: &TagIcons,
        disabled: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = theme::active(cx);
        let visuals = editor_visuals(theme.tokens(), self.props.variant);
        let colors = tag_chip_colors(
            look.style,
            &theme.tokens().roles,
            (visuals.chip_background, visuals.chip_text),
            visuals.background,
        );
        let metrics = TagChipSize::Editor.metrics();
        let category = self.props.category;
        let i18n = self.runtime.read(cx).i18n();
        let remove = self.props.remove_label.as_ref().map(|label| {
            let owned = tag.to_owned();
            let this = cx.entity().downgrade();
            let field = match self.props.variant {
                TagEditorVariant::Lightbox => lightbox_field_target(category),
                TagEditorVariant::Bulk => "dock-tag".to_owned(),
            };
            let remove_tooltip = i18n.t_with("tooltips.removeTag", &Params::new().with("tag", tag));
            div()
                .debug_selector(move || suffixed(&remove_selector(index), category))
                .child(hooks::target(
                    Target::Control(&format!("{field}-remove-{index}")),
                    Button::icon(("tag-editor-remove", index), IconName::Close, label(tag))
                        .size(metrics.remove_size)
                        .icon_size(metrics.remove_icon_size)
                        // The heavier stroke keeps the small cross legible.
                        .icon_heavy(true)
                        .transparent(true)
                        // A tag with ink of its own colours its ×.
                        .tint(colors.custom_text.then_some(colors.text))
                        .tooltip_content(TooltipContent::tier1(remove_tooltip))
                        .tooltip_placement(TooltipPlacement::Top)
                        .disabled(disabled)
                        .on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| {
                                if !this.editing_disabled() {
                                    cx.emit(TagEditorEvent::RemoveTag(owned.clone()));
                                }
                            })
                            .ok();
                        }),
                ))
                .into_any_element()
        });
        TagChip::new(
            ("tag-editor-chip", index),
            tag.to_owned(),
            TagChipSize::Editor,
            colors,
            theme,
        )
        .icon(icon_of(look, icons))
        .icon_selector(suffixed(&icon_selector(index), category))
        .remove(remove)
        .element()
        .debug_selector(move || suffixed(&chip_selector(index), category))
        // A press on a chip is no press on the frame's blank space.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .into_any_element()
    }

    fn suggestion_list(
        &mut self,
        decor: Vec<OptionDecor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.popup_presence.is_present() {
            return None;
        }
        let now = self.popup_now(cx);
        let open = self.combobox.popup() && self.popup_presence.is_open();
        if open {
            let anchor = self.anchor.get()?;
            let viewport = window.viewport_size();
            let placement = list_placement(
                Rect {
                    left: f32::from(anchor.origin.x),
                    top: f32::from(anchor.origin.y),
                    width: f32::from(anchor.size.width),
                    height: f32::from(anchor.size.height),
                },
                f32::from(viewport.width),
                f32::from(viewport.height),
                self.props.placement,
            );
            self.popup_snapshot = Some(PopupSnapshot {
                items: self.combobox.items().clone(),
                decor,
                active: self.combobox.active(),
                placement,
            });
        }
        let snapshot = self.popup_snapshot.as_ref()?;
        let opacity = self.popup_presence.opacity(now);
        let offset_y = self.popup_presence.translate_y(now);
        if !self.popup_presence.is_settled(now) {
            window.request_animation_frame();
        }
        let slide_y = match snapshot.placement.placement {
            SuggestionPlacement::Below => -offset_y,
            SuggestionPlacement::Above => offset_y,
        };
        let theme = theme::active(cx);
        let tokens = theme.tokens();
        let this = cx.entity().downgrade();
        let body = suggestion_list_body(
            SuggestionListIds {
                label: self.props.list_label.clone(),
                list: LIST_SELECTOR,
                option: "tag-editor-suggestion",
                option_selector,
                open,
            },
            &snapshot.items,
            snapshot.decor.clone(),
            snapshot.active,
            theme,
            &self.suggestions_scroll,
            Rc::new(move |index, window, cx| {
                this.update(cx, |this, cx| {
                    let effects = this.combobox.pick_at(index);
                    this.run(effects, window, cx);
                })
                .ok();
            }),
        )
        .relative()
        .when(slide_y != 0.0, |el| el.top(px(slide_y)))
        .opacity(opacity)
        .shadow(fading_shadows(
            tokens.shadows.md,
            tokens.roles.bg_elevated,
            opacity,
        ))
        .w(px(snapshot.placement.width))
        .max_h(px(snapshot.placement.max_height));
        // The top edge of a list below the field, the bottom edge of one above it.
        let position = gpui::point(px(snapshot.placement.left), px(snapshot.placement.edge));
        let anchor_corner = match snapshot.placement.placement {
            SuggestionPlacement::Below => gpui::Anchor::TopLeft,
            SuggestionPlacement::Above => gpui::Anchor::BottomLeft,
        };
        Some(
            deferred(
                gpui::anchored()
                    .position(position)
                    .anchor(anchor_corner)
                    .snap_to_window()
                    .child(body),
            )
            .with_priority(crate::ui::layers::priority::MODAL_POPOVER)
            .into_any_element(),
        )
    }
}

impl Render for TagEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::active(cx);
        let tokens = theme.tokens();
        let visuals = editor_visuals(tokens, self.props.variant);
        let disabled = self.editing_disabled();
        let focused = self.input.focus_handle(cx).is_focused(window);
        let content = editor_content(
            self.props.loading_text.is_some(),
            self.props.tags.len(),
            self.props.empty_text.is_some(),
        );
        let status = |text: SharedString| {
            div()
                .px(px(visuals.status_padding_x))
                .text_size(px(TYPOGRAPHY.label_sm.size))
                .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
                .text_color(color(visuals.status_text))
                .child(text)
                .into_any_element()
        };
        let mut children: Vec<AnyElement> = match content {
            EditorContent::Loading => self
                .props
                .loading_text
                .clone()
                .map(status)
                .into_iter()
                .collect(),
            EditorContent::Tags => {
                let looks = looks_of(
                    &self.runtime,
                    self.props.tags.iter().map(String::as_str),
                    cx,
                );
                show_icons(&self.runtime, &looks, window, cx);
                let icons = self.runtime.read(cx).tag_icon_images().clone();
                let icons = icons.read(cx);
                self.props
                    .tags
                    .iter()
                    .zip(&looks)
                    .enumerate()
                    .map(|(index, (tag, look))| self.chip(index, tag, look, icons, disabled, cx))
                    .collect()
            }
            EditorContent::Empty => self
                .props
                .empty_text
                .clone()
                .map(status)
                .into_iter()
                .collect(),
            EditorContent::Nothing => Vec::new(),
        };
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
        let anchor = self.anchor.clone();
        // `TagEditor.tsx` also revealed the field from a `ResizeObserver`: when the
        // field's box changes size (the window or the panel narrowed or widened and the
        // chips wrapped anew), a focused field is brought back into view.
        let separate = self.props.variant.separate_field();
        let reveal = (focused && !separate).then(|| (self.scroll.clone(), self.field_index()));
        let measure = canvas(
            move |bounds, window, _| {
                let resized = anchor.get().is_some_and(|last| last.size != bounds.size);
                anchor.set(Some(bounds));
                if let (true, Some((scroll, index))) = (resized, reveal) {
                    scroll.scroll_to_item(index);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let category = self.props.category;
        let field = div()
            .debug_selector(move || suffixed(INPUT_SELECTOR, category))
            .relative()
            .when(separate, |field| field.w_full())
            .when(!separate, |field| {
                field
                    .flex_grow_1()
                    .flex_shrink_1()
                    .flex_basis(px(layout::INPUT_BASIS))
                    .max_w_full()
            })
            // The input inherits the font of its surroundings (`font: inherit`).
            .text_size(px(TYPOGRAPHY.body_md.size))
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
            // Ahead of the layer stack's own Tab, which the window's root handles.
            .on_action(cx.listener(|this, _: &layers::FocusNext, _, cx| {
                this.cycle_scope(true, cx);
            }))
            .on_action(cx.listener(|this, _: &layers::FocusPrevious, _, cx| {
                this.cycle_scope(false, cx);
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
                    let caret = this.input.read(cx).selection_start();
                    let effects = this.combobox.click(caret);
                    this.run(effects, window, cx);
                }),
            )
            .child(self.input.clone())
            .child(measure)
            .children(self.suggestion_list(decor, window, cx));
        let field_target = match self.props.variant {
            TagEditorVariant::Lightbox => lightbox_field_target(category),
            TagEditorVariant::Bulk => "dock-tag".to_owned(),
        };
        let field = hooks::target(Target::Field(&field_target), field).into_any_element();
        let mut after_field: Vec<AnyElement> = Vec::new();
        // After a failed suggestion search, until the context changes: focuses the
        // field, opens its session and searches again (`search.suggestionsRetry`).
        if self.combobox.failed() {
            let this = cx.entity().downgrade();
            let label = self.runtime.read(cx).i18n().t("search.suggestionsRetry");
            let retry = suffixed(RETRY_ID, category);
            after_field.push(
                Button::new(SharedString::from(retry.clone()), label)
                    .variant(ButtonVariant::Ghost)
                    .debug_selector(retry)
                    .on_click(move |_, window, cx| {
                        this.update(cx, |this, cx| {
                            let effects = this.combobox.retry();
                            this.run(effects, window, cx);
                        })
                        .ok();
                    })
                    .into_any_element(),
            );
        }
        let variant = self.props.variant;
        if separate {
            // The chips wrap in a row of their own, which scrolls past its height; the
            // boxed field and its Retry stand under it.
            let chips = (!children.is_empty()).then(|| {
                div()
                    .id(CHIPS_SELECTOR)
                    .debug_selector(move || suffixed(CHIPS_SELECTOR, category))
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(layout::GAP))
                    .max_h(px(visuals.max_height))
                    .children(children)
                    .child(self.scroll_bar.element(&self.scroll))
            });
            return div()
                .id("tag-editor")
                .debug_selector(move || suffixed(variant.test_id(), category))
                .flex()
                .flex_col()
                .gap(px(layout::LIGHTBOX_FIELD_GAP))
                .children(chips)
                .child(field)
                .children(after_field)
                .into_any_element();
        }
        children.push(field);
        children.extend(after_field);
        div()
            .id("tag-editor")
            .debug_selector(move || suffixed(variant.test_id(), category))
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(layout::GAP))
            .px(px(layout::PADDING))
            .py(px(layout::BULK_PADDING_Y))
            .min_h(px(visuals.min_height))
            .max_h(px(visuals.max_height))
            .rounded(px(layout::RADIUS))
            .border_1()
            .border_color(color(if focused {
                tokens.roles.accent
            } else {
                visuals.border
            }))
            .bg(color(visuals.background))
            .when(focused, |frame| {
                frame.shadow(box_shadows(&[Shadow::ring(true, 2.0, tokens.roles.accent)]))
            })
            // A press on the frame's blank space focuses the field; one on the field
            // or a button focused that already (`prevent_default`).
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if window.default_prevented() || this.editing_disabled() {
                        return;
                    }
                    this.focus(window, cx);
                    // The window's root would take the focus back otherwise.
                    window.prevent_default();
                }),
            )
            .children(children)
            // After the field, which `reveal_input` finds by its place.
            .child(self.scroll_bar.element(&self.scroll))
            .into_any_element()
    }
}
