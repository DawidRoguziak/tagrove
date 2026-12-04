//! The settings page (`AppSettingsView.tsx`, `SettingsPanel.tsx`): its header with
//! Back, the logo, the heading and the window controls, the navigation, the sections
//! and the dialogs of the page. The import/export section is in [`import_export`],
//! the duplicate section with its resolver in [`duplicates`].
//!
//! The page is a non-modal layer of the layer stack while it is shown, so Escape
//! closes it; the shell registers and releases that layer, because it outlives the
//! page and knows where the focus goes back to.
//!
//! Everything that must outlive the page (the operations, their statuses, the
//! confirmations, the video tools) lives in the runtime's settings model; the page
//! keeps only what the Solid page loses when it unmounts: the scroll position, the
//! expanded root list, the open language list, the open legal texts, the address of a
//! link that could not be opened and the form of the duplicate resolver.
//!
//! Layout (design v2, `docs/design/mockups/settings.html`): the header card above a
//! page at most 1152 px wide and centred; the sections scroll below the header and the
//! navigation stays beside the first section, 124 px below the top of the window. The
//! scrolled container spans the window and its children are exactly the seven sections,
//! in page order, so the scroll handle knows where each one is; its padding puts them in
//! the page's column (`layout::columns`).
//!
//! Focus: Tab goes through the header, the navigation links and then the controls of
//! the sections, the order of the Tauri page's DOM. A section is focusable without
//! being a tab stop (`tabindex="-1"` of `SettingsPanel.tsx`). Activating a navigation link, by pointer or by keyboard, moves
//! the focus to its section, so the next Tab reaches the first control of that section;
//! the section shows the focus ring only while the keyboard is in use.
//!
//! Scrolling by code: a navigation link jumps to its section, as the Tauri page's
//! `behavior: "instant"` does. A page opened by "Add first folder" brings its scan
//! section to the middle once, animated as WebKit animates it unless motion is reduced
//! (`media_tagger_client::settings::scroll`); frames are asked for only while that
//! scroll runs.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    actions, anchored, canvas, deferred, div, point, prelude::*, px, relative, AnyElement, App,
    ClickEvent, Context, Entity, FocusHandle, KeyBinding, MouseButton, MouseDownEvent, PathBuilder,
    Pixels, Point, Role, ScrollHandle, SharedString, Subscription, Toggled, Window,
};
use media_tagger_client::text::{field_visuals, FieldChrome, FieldState};
use media_tagger_client::{
    controls::{ButtonVariant, FocusRing, ProgressValue, SpinnerSize},
    i18n::{I18n, Language},
    icons::IconName,
    overlay::{LayerId, ModalSize, ModalSnapshot},
    runtime::RuntimeInput,
    settings::{
        about::{self, AboutLink, LegalText},
        layout,
        navigation::{scroll_target, NavigationMark, ScrollMetrics},
        progress::progress_label,
        scan::{expand_toggle_key, has_expand_toggle, video_tool_line, visible_roots},
        scroll::{center_scroll_target, ScrollAnimator},
        status::progress_bar,
        OperationSection, SectionStatus, SettingsCommand, SettingsSection,
    },
    shell::{settings_header, PRODUCT_NAME},
    shortcuts::KeyContext,
    theme::{Palette, TextStep, Theme, ThemeName, RADII, TYPOGRAPHY},
    window_chrome::DragSurface,
};

use super::chrome::{self, drag_surface, no_drag};
use crate::control::hooks::{self, Target};
use crate::ui::focus_visible;
use crate::{
    opener,
    runtime::{self, Runtime},
    thumbs::Thumbnails,
    ui::{
        button::Button,
        fonts,
        icon::Icon,
        layers::{self, LayerOptions},
        logo::logo,
        modal::{self, Modal, ModalEvent, ModalState},
        progress::ProgressBar,
        scrollbar::{OverlayScrollbar, ScrollArea},
        spinner::Spinner,
        switch::Switch,
        text_input::TextInput,
        theme::{self, box_shadows, color, focus_ring, weight, RingBorder},
        tooltip::TooltipExt,
    },
};

mod duplicates;
mod import_export;

pub use duplicates::{
    asset_control_id, group_ready_selector, group_selector, rename_outline_selector, AssetControl,
    DUPLICATES_LAST_RESULT_SELECTOR, DUPLICATES_LOADER_SELECTOR, DUPLICATES_SECTION_SELECTOR,
    DUPLICATE_DELETE_CANCEL_ID, DUPLICATE_DELETE_CONFIRM_ID, RESOLVER_CLOSE_ID,
    RESOLVER_DISCARD_ID, RESOLVER_EMPTY_SELECTOR, RESOLVER_HINT_SELECTOR, RESOLVER_LIST_SELECTOR,
    RESOLVER_LOADER_SELECTOR, RESOLVER_RESCAN_ID, RESOLVER_SAVE_ID, RESOLVER_SUMMARY_SELECTOR,
    START_DUPLICATES_ID,
};
pub use import_export::{
    EXPORT_CSV_ID, EXPORT_DB_BUNDLE_ID, IMPORT_CSV_ID, IMPORT_DB_BUNDLE_ID,
    IMPORT_EXPORT_LOADER_SELECTOR, IMPORT_EXPORT_SECTION_SELECTOR, IMPORT_OVERWRITE_CANCEL_ID,
    IMPORT_OVERWRITE_CONFIRM_ID,
};

/// Element id of the Back button.
pub const BACK_ID: &str = "settings-back";
/// Debug selectors (`VisualTestContext::debug_bounds`).
pub const HEADER_SELECTOR: &str = "settings-header";
pub const HEADING_SELECTOR: &str = "settings-heading";
pub const BODY_SELECTOR: &str = "settings-body";
pub const NAV_SELECTOR: &str = "settings-nav";
/// The focus ring of the section the keyboard moved the focus to.
pub const SECTION_FOCUS_RING_SELECTOR: &str = "settings-section-focus-ring";
/// The scan section card (`data-testid="scan-settings-section"`).
pub const SCAN_SECTION_SELECTOR: &str = "scan-settings-section";
pub const SCAN_LOADER_SELECTOR: &str = "scan-section-loader";
pub const DANGER_LOADER_SELECTOR: &str = "danger-section-loader";
pub const VIDEO_TOOLS_SELECTOR: &str = "video-tool-status";
/// Element ids of the actions.
pub const CHOOSE_FOLDER_ID: &str = "settings-choose-folder";
pub const RESCAN_ALL_ID: &str = "settings-rescan-all";
pub const RENDER_ALL_ID: &str = "settings-render-all-thumbnails";
pub const RENDER_FAILED_ID: &str = "settings-render-failed-thumbnails";
pub const STOP_RENDER_ID: &str = "settings-stop-thumbnail-render";
pub const EXPAND_ROOTS_ID: &str = "settings-roots-expand";

/// The header's logo, by the palette it is drawn in.
pub fn header_logo_selector(palette: Palette) -> String {
    format!("settings-header-logo-{}", palette.css_name())
}

/// The path of the scan root in row `index` of the list; its tooltip is the whole path.
pub fn root_path_selector(index: usize) -> String {
    format!("settings-root-path-{index}")
}
/// The address of an About link that could not be opened, with its message
/// (`role="alert"` of `AboutSection.tsx`).
pub const ABOUT_OPEN_ERROR_SELECTOR: &str = "settings-about-open-error";
pub const CLEAR_LIBRARY_ID: &str = "settings-clear-library";
pub const LANGUAGE_SELECT_ID: &str = "settings-language-select";
pub const REMOVE_CONFIRM_ID: &str = "settings-remove-root-confirm";
pub const REMOVE_CANCEL_ID: &str = "settings-remove-root-cancel";
pub const CLEAR_CONFIRM_ID: &str = "settings-clear-confirm";
pub const CLEAR_CANCEL_ID: &str = "settings-clear-cancel";

/// The key context of the theme cards, of the palette cards and of the language field.
pub const THEME_KEY_CONTEXT: &str = "SettingsThemeChoice";
pub const PALETTE_KEY_CONTEXT: &str = "SettingsPaletteChoice";
pub const LANGUAGE_KEY_CONTEXT: &str = "SettingsLanguageSelect";

actions!(
    settings_page,
    [
        /// Right and Down on a theme card: the next card, selected (a radio group).
        NextTheme,
        /// Left and Up on a theme card: the previous card, selected.
        PreviousTheme,
        /// Right and Down on a palette card: the next card, selected (a radio group).
        NextPalette,
        /// Left and Up on a palette card: the previous card, selected.
        PreviousPalette,
        /// Down on the language field: opens the list, or marks the next language.
        NextLanguage,
        /// Up on the language field: opens the list, or marks the previous language.
        PreviousLanguage,
        /// Home on the language field: opens the list, or marks the first language.
        FirstLanguage,
        /// End on the language field: opens the list, or marks the last language.
        LastLanguage,
    ]
);

/// The keys of the theme cards and of the palette cards (two radio groups, each one tab
/// stop whose arrows move and select, as the radios of `AppearanceSection.tsx`) and of
/// the language field (the list of the `<select>` of
/// `LanguageSection.tsx`). Enter and Space on these controls, on a navigation link and on
/// a legal text's summary are GPUI's keyboard click.
pub fn key_bindings() -> Vec<KeyBinding> {
    let theme = Some(THEME_KEY_CONTEXT);
    let palette = Some(PALETTE_KEY_CONTEXT);
    let language = Some(LANGUAGE_KEY_CONTEXT);
    vec![
        KeyBinding::new("right", NextTheme, theme),
        KeyBinding::new("down", NextTheme, theme),
        KeyBinding::new("left", PreviousTheme, theme),
        KeyBinding::new("up", PreviousTheme, theme),
        KeyBinding::new("right", NextPalette, palette),
        KeyBinding::new("down", NextPalette, palette),
        KeyBinding::new("left", PreviousPalette, palette),
        KeyBinding::new("up", PreviousPalette, palette),
        KeyBinding::new("down", NextLanguage, language),
        KeyBinding::new("up", PreviousLanguage, language),
        KeyBinding::new("home", FirstLanguage, language),
        KeyBinding::new("end", LastLanguage, language),
    ]
}

/// Binds the page's keys. Part of `views::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

/// The theme cards in page order.
const THEME_CHOICES: [ThemeName; 2] = [ThemeName::Light, ThemeName::Dark];

/// The element id of a section's anchor (`settings-<id>`).
pub fn section_id(section: SettingsSection) -> SharedString {
    format!("settings-{}", section.id()).into()
}

/// The element id of a navigation link.
pub fn nav_link_id(section: SettingsSection) -> SharedString {
    format!("settings-nav-{}", section.id()).into()
}

/// Element ids of a root row's controls, by the row's index.
pub fn root_switch_id(index: usize) -> SharedString {
    format!("settings-root-{index}-auto-scan").into()
}
pub fn root_rescan_id(index: usize) -> SharedString {
    format!("settings-root-{index}-rescan").into()
}
pub fn root_remove_id(index: usize) -> SharedString {
    format!("settings-root-{index}-remove").into()
}
/// Element id of a theme card, of a palette card and of a language option.
pub fn theme_choice_id(theme: ThemeName) -> SharedString {
    format!("settings-theme-{}", theme.css_name()).into()
}
pub fn palette_choice_id(palette: Palette) -> SharedString {
    format!("settings-palette-{}", palette.css_name()).into()
}
pub fn language_option_id(language: Language) -> SharedString {
    format!("settings-language-{}", language.code()).into()
}
/// Element id of a link button and of a folding legal text's summary.
pub fn about_link_id(link: AboutLink) -> SharedString {
    match link {
        AboutLink::Source => "settings-about-source".into(),
        AboutLink::Contact => "settings-about-contact".into(),
    }
}
pub fn legal_summary_id(text: LegalText) -> SharedString {
    match text {
        LegalText::License => "settings-about-license".into(),
        LegalText::Privacy => "settings-about-privacy".into(),
    }
}
/// Debug selector of a legal text's disclosure marker, by the state it is drawn in, and
/// of the unfolded text itself.
pub fn legal_marker_selector(text: LegalText, open: bool) -> String {
    let state = if open { "open" } else { "closed" };
    format!("{}-marker-{state}", legal_summary_id(text))
}
pub fn legal_text_selector(text: LegalText) -> String {
    format!("{}-text", legal_summary_id(text))
}

pub struct SettingsView {
    runtime: Entity<Runtime>,
    drag: Rc<Cell<DragSurface>>,
    scroll: ScrollHandle,
    /// The overlay bar of the page.
    scroll_bar: OverlayScrollbar,
    /// What the last navigation click left marked: its section, when the click moved
    /// nothing, until the page scrolls or the window is resized.
    mark: NavigationMark,
    roots_expanded: bool,
    language_layer: Option<LayerId>,
    /// Where the last press outside the open list closed it. The field's own mouse down
    /// turns it into `press_closed_language_list`, so the click that follows the press
    /// does not open the list again.
    language_closed_at: Option<Point<Pixels>>,
    /// The current press on the language field closed the open list.
    press_closed_language_list: bool,
    /// The language the open list marks for Enter (an index into `Language::ALL`).
    language_highlight: usize,
    legal_open: [bool; 2],
    /// The scroll state of each unfolded text.
    legal_scroll: [ScrollArea; 2],
    /// The link of the About section that is being opened, and the address of one
    /// that could not be.
    link_opening: about::LinkOpening,
    /// The read-only field that shows that address.
    link_address: Entity<TextInput>,
    /// The link whose button had the focus when it was asked for. The buttons are
    /// disabled while a link is opened and a disabled button gives the focus up; it
    /// gets it back with the answer.
    link_focus_return: Option<AboutLink>,
    /// The page was opened by "Add first folder" and has not brought its scan section
    /// to the middle yet: that waits for the first frame that laid the page out.
    highlight_scroll_pending: bool,
    /// The animated scroll of the page.
    scroll_animation: ScrollAnimator,
    /// The start of the clock the animated scroll is asked with.
    clock_origin: Instant,
    /// A scenario's navigation click waits for the frame that lays out the page the
    /// launch's work left; that frame has been drawn.
    scripted_page_laid_out: bool,
    /// The sections: focusable, not tab stops (`tabindex="-1"`).
    section_focus: [FocusHandle; SettingsSection::ALL.len()],
    /// Tab stops of the page's own controls: the navigation links, the theme cards (the
    /// checked one is the group's only stop), the language field and the legal summaries.
    nav_focus: [FocusHandle; SettingsSection::ALL.len()],
    theme_focus: [FocusHandle; 2],
    palette_focus: [FocusHandle; Palette::ALL.len()],
    language_focus: FocusHandle,
    about_link_focus: [FocusHandle; 2],
    legal_focus: [FocusHandle; 2],
    remove_modal: Entity<ModalState>,
    clear_modal: Entity<ModalState>,
    remove_snapshot: ModalSnapshot<String>,
    /// The duplicate resolver, the confirmation of a batch with deletes that lies over
    /// it, and the overwrite confirmation of a restore.
    resolver_modal: Entity<ModalState>,
    duplicate_delete_modal: Entity<ModalState>,
    import_overwrite_modal: Entity<ModalState>,
    /// The changes and deletes the delete confirmation asked about.
    delete_snapshot: ModalSnapshot<(usize, usize)>,
    /// The resolver's form, list and rename fields.
    resolver: duplicates::ResolverState,
    /// The previews of the resolver's cards.
    thumbnails: Entity<Thumbnails>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(runtime: Entity<Runtime>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let remove_modal = cx.new(ModalState::new);
        let clear_modal = cx.new(ModalState::new);
        let resolver_modal = cx.new(ModalState::new);
        let duplicate_delete_modal = cx.new(ModalState::new);
        let import_overwrite_modal = cx.new(ModalState::new);
        let thumbnails = runtime.read(cx).thumbnails().clone();
        let highlight_scroll_pending = runtime.read(cx).model().highlight_scan();
        let link_address = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            input.set_read_only(true, cx);
            input
        });
        let subscriptions = vec![
            // A preview of the resolver arrived.
            cx.observe(&thumbnails, |_, _, cx| cx.notify()),
            cx.subscribe_in(&resolver_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.command(SettingsCommand::CloseDuplicateDialog, cx);
                }
            }),
            cx.subscribe_in(&duplicate_delete_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.command(SettingsCommand::CancelDuplicateDelete, cx);
                }
            }),
            cx.subscribe_in(&import_overwrite_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.command(SettingsCommand::CancelImportDbOverwrite, cx);
                }
            }),
            cx.observe_in(&runtime, window, |view, _, window, cx| {
                view.sync(window, cx)
            }),
            // The `resize` listener of `SettingsNavigation.tsx`: the navigation marks
            // by position again. GPUI calls a bounds observer for a window that only
            // moved as well, which is no resize: the size of the viewport decides.
            cx.observe_window_bounds(window, |view, window, cx| {
                if view.mark.window_bounds_changed(window_viewport(window)) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&remove_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.command(SettingsCommand::CancelRemoveRoot, cx);
                }
            }),
            cx.subscribe_in(&clear_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.command(SettingsCommand::CloseClearConfirm, cx);
                }
            }),
        ];
        // A page that goes away with its language list open leaves no layer behind,
        // and one that goes away with the resolver open asks for no preview any more.
        cx.on_release(|view: &mut Self, cx| {
            if let Some(layer) = view.language_layer.take() {
                layers::forget(layer, cx);
            }
            duplicates::forget_previews(view, cx);
        })
        .detach();
        let mut view = Self {
            runtime,
            drag: Rc::default(),
            scroll: ScrollHandle::new(),
            scroll_bar: OverlayScrollbar::new(),
            mark: NavigationMark::new(window_viewport(window)),
            roots_expanded: false,
            language_layer: None,
            language_closed_at: None,
            press_closed_language_list: false,
            language_highlight: 0,
            legal_open: [false; 2],
            legal_scroll: Default::default(),
            link_opening: about::LinkOpening::new(),
            link_address,
            link_focus_return: None,
            highlight_scroll_pending,
            scroll_animation: ScrollAnimator::new(),
            clock_origin: cx.background_executor().now(),
            scripted_page_laid_out: false,
            section_focus: std::array::from_fn(|_| cx.focus_handle()),
            nav_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            theme_focus: std::array::from_fn(|_| cx.focus_handle()),
            palette_focus: std::array::from_fn(|_| cx.focus_handle()),
            language_focus: cx.focus_handle().tab_stop(true),
            about_link_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            legal_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            remove_modal,
            clear_modal,
            remove_snapshot: ModalSnapshot::new(),
            resolver_modal,
            duplicate_delete_modal,
            import_overwrite_modal,
            delete_snapshot: ModalSnapshot::new(),
            resolver: duplicates::ResolverState::new(),
            thumbnails,
            _subscriptions: subscriptions,
        };
        view.sync(window, cx);
        view
    }

    /// Whether the scan section is to be highlighted (opened by "Add first folder").
    pub fn highlights_scan(&self, cx: &gpui::App) -> bool {
        self.runtime.read(cx).model().highlight_scan()
    }

    /// The scroll handle of the sections.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// The overlay bar of the sections' scroller.
    pub fn scrollbar(&self) -> &OverlayScrollbar {
        &self.scroll_bar
    }

    /// The scroll state of an unfolded legal text, with its bar.
    pub fn legal_scroll(&self, text: LegalText) -> &ScrollArea {
        &self.legal_scroll[text as usize]
    }

    /// The remove confirmation's dialog.
    pub fn remove_modal(&self) -> &Entity<ModalState> {
        &self.remove_modal
    }

    /// The clear confirmation's dialog.
    pub fn clear_modal(&self) -> &Entity<ModalState> {
        &self.clear_modal
    }

    /// The duplicate resolver's dialog.
    pub fn resolver_modal(&self) -> &Entity<ModalState> {
        &self.resolver_modal
    }

    /// The dialog that confirms a duplicate batch with deletes.
    pub fn duplicate_delete_modal(&self) -> &Entity<ModalState> {
        &self.duplicate_delete_modal
    }

    /// The dialog that confirms a restore.
    pub fn import_overwrite_modal(&self) -> &Entity<ModalState> {
        &self.import_overwrite_modal
    }

    /// Whether the language list is open.
    pub fn language_list_open(&self) -> bool {
        self.language_layer.is_some()
    }

    /// The language the open list marks for Enter.
    pub fn highlighted_language(&self) -> Language {
        Language::ALL[self.language_highlight]
    }

    /// The focus handle of a navigation link.
    pub fn nav_focus(&self, section: SettingsSection) -> &FocusHandle {
        &self.nav_focus[section.index()]
    }

    /// The focus handle of a section: where the focus goes when its navigation link is
    /// activated.
    pub fn section_focus(&self, section: SettingsSection) -> &FocusHandle {
        &self.section_focus[section.index()]
    }

    /// The path the remove confirmation shows: the root it asks about, kept while the
    /// closed dialog fades out. Empty before the first question.
    pub fn remove_dialog_path(&self) -> String {
        self.remove_snapshot
            .clone()
            .update(false, String::new)
            .clone()
    }

    /// The focus handle of a theme card.
    pub fn theme_focus(&self, choice: ThemeName) -> &FocusHandle {
        &self.theme_focus[theme_index(choice)]
    }

    /// The focus handle of a palette card.
    pub fn palette_focus(&self, palette: Palette) -> &FocusHandle {
        &self.palette_focus[palette_index(palette)]
    }

    /// The focus handle of the language field.
    pub fn language_focus(&self) -> &FocusHandle {
        &self.language_focus
    }

    /// The focus handle of the button of an About link.
    pub fn about_link_focus(&self, link: AboutLink) -> &FocusHandle {
        &self.about_link_focus[link as usize]
    }

    /// The links the About section asked the system to open.
    pub fn link_opening(&self) -> &about::LinkOpening {
        &self.link_opening
    }

    /// The field that shows the address of a link that could not be opened.
    pub fn link_address(&self) -> &Entity<TextInput> {
        &self.link_address
    }

    /// The page is scrolling by itself and asks for frames.
    pub fn scroll_animation_running(&self) -> bool {
        self.scroll_animation.is_running()
    }

    /// The focus handle of a legal text's summary.
    pub fn legal_focus(&self, text: LegalText) -> &FocusHandle {
        &self.legal_focus[text as usize]
    }

    /// Whether a legal text is unfolded.
    pub fn legal_open(&self, text: LegalText) -> bool {
        self.legal_open[text as usize]
    }

    /// Whether the root list shows every root.
    pub fn roots_expanded(&self) -> bool {
        self.roots_expanded
    }

    /// The section the navigation marks now.
    pub fn active_section(&self) -> SettingsSection {
        let offset = f32::from(self.scroll.offset().y);
        let tops: Vec<f32> = (0..SettingsSection::ALL.len())
            .map_while(|index| self.scroll.bounds_for_item(index))
            .map(|bounds| f32::from(bounds.top()) + offset)
            .collect();
        self.mark.active(&tops, self.metrics())
    }

    fn metrics(&self) -> ScrollMetrics {
        ScrollMetrics {
            offset: -f32::from(self.scroll.offset().y),
            max_offset: f32::from(self.scroll.max_offset().y).max(0.0),
        }
    }

    /// A navigation link activated by pointer or by keyboard (`onClick` of
    /// `SettingsNavigation.tsx`): the focus moves to the link's section, which is then
    /// scrolled to and marked ([`Self::navigate`]).
    pub fn activate_section(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.section_focus[section.index()], cx);
        self.navigate(section, cx);
    }

    /// The scrolling of an activated navigation link: its section to the top of the
    /// page, below the header (`scrollIntoView({ block: "start" })` with the section's
    /// scroll margin). What is marked afterwards is [`NavigationMark`]'s: the position
    /// when the page moved, as after the scroll event of the Tauri page, and the
    /// clicked section when it did not.
    ///
    /// The scroll is a jump (`behavior: "instant"`), and it ends a scroll the page was
    /// making by itself.
    pub fn navigate(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.highlight_scroll_pending = false;
        self.scroll_animation.cancel();
        let metrics = self.metrics();
        let mut after = metrics.offset;
        if let Some(bounds) = self.scroll.bounds_for_item(section.index()) {
            let top = f32::from(bounds.top()) - metrics.offset;
            let viewport_top = f32::from(self.scroll.bounds().top());
            after = scroll_target(top, viewport_top, metrics);
            self.scroll.set_offset(point(px(0.), px(-after)));
        }
        self.mark.click(section, metrics.offset, after);
        cx.notify();
    }

    /// The time on the clock the animated scroll is asked with: the executor's, which
    /// a test advances by hand.
    fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.clock_origin)
    }

    /// The scrolls the page makes by itself, once a frame. A page opened by "Add first
    /// folder" brings the middle of its scan section to the middle of the window
    /// (`scrollIntoView({ block: "center" })` in `ScanSettingsSection.tsx`), in the
    /// first frame that knows where the section lies: animated, or at once with
    /// reduced motion. A running scroll then moves the page and asks for the next
    /// frame; anything else that moved the page since the last one ended it.
    fn drive_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        if self.highlight_scroll_pending {
            // The places are those of the frame before; the last section is there
            // once the whole page was laid out.
            let laid_out = self
                .scroll
                .bounds_for_item(SettingsSection::ALL.len() - 1)
                .is_some();
            match self.scroll.bounds_for_item(SettingsSection::Scan.index()) {
                Some(section) if laid_out => {
                    self.highlight_scroll_pending = false;
                    let metrics = self.metrics();
                    let target = center_scroll_target(
                        f32::from(section.top()) - metrics.offset,
                        f32::from(section.size.height),
                        f32::from(window.viewport_size().height),
                        metrics,
                    );
                    let jump = self.scroll_animation.scroll_to(
                        metrics.offset,
                        target,
                        now,
                        cx.reduce_motion(),
                    );
                    if let Some(offset) = jump {
                        self.scroll.set_offset(point(px(0.), px(-offset)));
                    }
                }
                _ => window.request_animation_frame(),
            }
        }
        let frame = self.scroll_animation.frame(self.metrics().offset, now);
        if let Some(offset) = frame.offset() {
            self.scroll.set_offset(point(px(0.), px(-offset)));
        }
        if self.scroll_animation.is_running() {
            window.request_animation_frame();
        }
    }

    /// A click on a link of the About section (`openLink` of `AboutSection.tsx`): the
    /// installed opener is asked on a background thread, both buttons are disabled
    /// until it answers, and a link it could not open leaves its address in the
    /// section. The request outlives the page, so a link clicked just before the page
    /// is left is still opened.
    pub fn open_link(&mut self, link: AboutLink, window: &mut Window, cx: &mut Context<Self>) {
        let Some(request) = self.link_opening.start(link) else {
            return;
        };
        self.link_focus_return = self.about_link_focus[link as usize]
            .is_focused(window)
            .then_some(link);
        self.sync_link_address(cx);
        cx.notify();
        let opener = opener::installed(cx);
        let url = request.url;
        let opened = cx.background_spawn(async move { opener::open(opener.as_deref(), &url) });
        cx.spawn_in(window, async move |view, cx| {
            let opened = opened.await;
            view.update_in(cx, |view, window, cx| {
                view.link_answered(request.id, opened, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// The opener answered. The button that had the focus gets it back, unless
    /// something else took it while the buttons were disabled: a focus that was only
    /// lost lies on the layer root, where the shell puts it.
    fn link_answered(
        &mut self,
        id: u64,
        opened: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.link_opening.finished(id, opened);
        self.sync_link_address(cx);
        if let Some(link) = self.link_focus_return.take() {
            let lost = window
                .focused(cx)
                .is_none_or(|focused| focused == layers::root_focus_handle(cx));
            if lost {
                window.focus(&self.about_link_focus[link as usize], cx);
            }
        }
        cx.notify();
    }

    /// Gives the address field the address that could not be opened and its name in
    /// the page's language.
    fn sync_link_address(&mut self, cx: &mut Context<Self>) {
        let address = self
            .link_opening
            .failed_url()
            .unwrap_or_default()
            .to_owned();
        let label = self.runtime.read(cx).i18n().t(about::LINK_ADDRESS_KEY);
        self.link_address.update(cx, |input, cx| {
            input.set_text(&address, cx);
            input.set_label(label, cx);
        });
    }

    fn command(&mut self, command: SettingsCommand, cx: &mut Context<Self>) {
        self.runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::settings(command), cx)
        });
    }

    /// Follows the model's confirmations and its resolver with the dialogs, and starts
    /// the resolver's form over when the dialog opened or its groups were replaced.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_resolver_form(cx);
        // The name of the address field follows the language.
        self.sync_link_address(cx);
        let settings = self.runtime.read(cx).model().settings();
        let locked = settings.is_locked();
        let remove_open = settings.remove_root_confirm().is_some();
        let clear_open = settings.clear_confirm_open();
        let resolver_open = settings.duplicate_dialog_open();
        let delete_open = settings.pending_duplicate_delete().is_some();
        let overwrite_open = settings.pending_import_db_source().is_some();
        // The resolver before the confirmation that lies over it.
        for (modal, open) in [
            (self.remove_modal.clone(), remove_open),
            (self.clear_modal.clone(), clear_open),
            (self.resolver_modal.clone(), resolver_open),
            (self.duplicate_delete_modal.clone(), delete_open),
            (self.import_overwrite_modal.clone(), overwrite_open),
        ] {
            modal.update(cx, |modal, cx| {
                modal.set_close_on_escape(!locked, cx);
                modal.set_close_on_overlay_click(!locked);
                if modal.is_open() != open {
                    modal.set_open(open, window, cx);
                }
            });
        }
        cx.notify();
    }

    fn toggle_language_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(layer) = self.language_layer.take() {
            layers::release(layer, None, window, cx);
        } else {
            let current = self.runtime.read(cx).i18n().language();
            self.language_highlight = language_index(current);
            let view = cx.entity().downgrade();
            self.language_layer = Some(layers::register(
                LayerOptions::nonmodal(move |window, cx| {
                    view.update(cx, |view, cx| view.close_language_list(window, cx))
                        .ok();
                }),
                window,
                cx,
            ));
        }
        cx.notify();
    }

    fn close_language_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(layer) = self.language_layer.take() {
            layers::release(layer, None, window, cx);
            cx.notify();
        }
    }

    /// A press outside the open list closes it and remembers where, for the field.
    fn press_out_of_language_list(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.language_layer.is_some() {
            self.language_closed_at = Some(event.position);
        }
        self.close_language_list(window, cx);
    }

    /// A press on the language field: the list's own press-out handler runs first (capture
    /// phase), so a press it closed the list with is the one recorded there.
    fn press_language_field(&mut self, event: &MouseDownEvent) {
        self.press_closed_language_list = self.language_closed_at.take() == Some(event.position);
    }

    /// A click on the language field: Enter or Space while the list is open picks the
    /// marked language, as in a `<select>`; otherwise the list opens or closes. A pointer
    /// click whose press already closed the list leaves it closed.
    fn click_language_field(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, ClickEvent::Mouse(_))
            && std::mem::take(&mut self.press_closed_language_list)
        {
            return;
        }
        if matches!(event, ClickEvent::Keyboard(_)) && self.language_layer.is_some() {
            self.choose_language(self.highlighted_language(), window, cx);
        } else {
            self.toggle_language_list(window, cx);
        }
    }

    /// An arrow, Home or End on the language field: the closed list opens on the current
    /// language, the open one marks the language the key asks for (no wrapping).
    fn step_language(
        &mut self,
        target: impl FnOnce(usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.language_layer.is_none() {
            self.toggle_language_list(window, cx);
            return;
        }
        self.language_highlight = target(self.language_highlight).min(Language::ALL.len() - 1);
        cx.notify();
    }

    /// An arrow on a theme card: the focus and the selection move to the next or previous
    /// card, wrapping, as in a radio group.
    fn step_theme(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.runtime.read(cx).model().theme();
        let from = self
            .theme_focus
            .iter()
            .position(|handle| handle.is_focused(window))
            .unwrap_or_else(|| theme_index(current));
        let count = THEME_CHOICES.len();
        let target = if forward {
            (from + 1) % count
        } else {
            (from + count - 1) % count
        };
        window.focus(&self.theme_focus[target], cx);
        let choice = THEME_CHOICES[target];
        if choice != current {
            self.runtime.update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::SetTheme(choice), cx)
            });
        }
        cx.notify();
    }

    /// An arrow on a palette card: the focus and the selection move to the next or
    /// previous card, wrapping, as in a radio group.
    fn step_palette(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.runtime.read(cx).model().palette();
        let from = self
            .palette_focus
            .iter()
            .position(|handle| handle.is_focused(window))
            .unwrap_or_else(|| palette_index(current));
        let count = Palette::ALL.len();
        let target = if forward {
            (from + 1) % count
        } else {
            (from + count - 1) % count
        };
        window.focus(&self.palette_focus[target], cx);
        let choice = Palette::ALL[target];
        if choice != current {
            self.runtime.update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::SetPalette(choice), cx)
            });
        }
        cx.notify();
    }

    fn choose_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        self.close_language_list(window, cx);
        self.runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::SetLanguage(language), cx)
        });
    }
}

/// The size of the window's viewport (width, height), which tells a resized window from
/// a moved one for the navigation's mark.
fn window_viewport(window: &Window) -> (f32, f32) {
    let size = window.viewport_size();
    (f32::from(size.width), f32::from(size.height))
}

fn theme_index(choice: ThemeName) -> usize {
    THEME_CHOICES
        .iter()
        .position(|theme| *theme == choice)
        .unwrap_or(0)
}

fn palette_index(palette: Palette) -> usize {
    Palette::ALL
        .iter()
        .position(|candidate| *candidate == palette)
        .unwrap_or(0)
}

fn language_index(language: Language) -> usize {
    Language::ALL
        .iter()
        .position(|candidate| *candidate == language)
        .unwrap_or(0)
}

/// The chevron of the language select: `m6 9 6 6 6-6` on a 24-unit box.
fn chevron(theme: Theme) -> impl IntoElement {
    let stroke = color(theme.tokens().roles.on_surface_variant);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let unit = f32::from(bounds.size.width) / 24.0;
            let at = |x: f32, y: f32| bounds.origin + point(px(x * unit), px(y * unit));
            let mut path = PathBuilder::stroke(px(layout::select::CHEVRON_STROKE * unit));
            path.move_to(at(6.0, 9.0));
            path.line_to(at(12.0, 15.0));
            path.line_to(at(18.0, 9.0));
            if let Ok(path) = path.build() {
                window.paint_path(path, stroke);
            }
        },
    )
    .size(px(layout::select::CHEVRON_SIZE))
}

/// The disclosure marker of a folding text's `<summary>`: a filled triangle pointing
/// right while closed and down while open, in the text colour.
fn disclosure_marker(open: bool, fill: gpui::Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let side = layout::about::MARKER_TRIANGLE;
            let height = layout::about::MARKER_HEIGHT;
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut path = PathBuilder::fill();
            if open {
                let top = (height - side) / 2.0 + 1.0;
                path.move_to(at(0.0, top));
                path.line_to(at(height, top));
                path.line_to(at(height / 2.0, top + side - 1.0));
            } else {
                path.move_to(at(1.0, 0.0));
                path.line_to(at(1.0 + side, height / 2.0));
                path.line_to(at(1.0, height));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, fill);
            }
        },
    )
    .flex_none()
    .w(px(layout::about::MARKER_WIDTH))
    .h(px(layout::about::MARKER_HEIGHT))
}

/// A text in the size and line height of `step`.
fn text_step(step: TextStep) -> gpui::Div {
    div()
        .text_size(px(step.size))
        .line_height(px(step.line_height_px()))
}

/// A section card: `rounded-lg border p-6 flex-col gap-4` on the card fill with
/// `shadow-sm`.
fn card(theme: Theme) -> gpui::Div {
    let tokens = theme.tokens();
    div()
        .flex()
        .flex_col()
        .gap(px(layout::card::GAP))
        .rounded(px(layout::card::RADIUS))
        .border_1()
        .border_color(color(tokens.roles.outline_variant))
        .bg(color(layout::card_fill(tokens)))
        .p(px(layout::card::PADDING))
        .shadow(box_shadows(&layout::CARD_SHADOW))
}

/// A section's heading: `headline-md` in the display family.
fn heading(theme: Theme, text: impl Into<SharedString>) -> gpui::Div {
    text_step(layout::card::HEADING)
        .font_family(fonts::DISPLAY)
        .font_weight(weight(TYPOGRAPHY.heading_weight))
        .text_color(color(theme.tokens().roles.on_surface))
        .child(text.into())
}

/// The description under a section's heading: `body-sm` in `on_surface_variant`.
fn description(theme: Theme, text: impl Into<SharedString>) -> gpui::Div {
    text_step(layout::card::DESCRIPTION)
        .text_color(color(theme.tokens().roles.on_surface_variant))
        .child(text.into())
}

/// The label over a group of a card (`label-md` in `on_surface_variant`).
fn group_label(theme: Theme, text: impl Into<SharedString>) -> gpui::Div {
    text_step(layout::card::LABEL)
        .font_weight(weight(TYPOGRAPHY.weight_semibold))
        .text_color(color(theme.tokens().roles.on_surface_variant))
        .child(text.into())
}

/// A row inside a card: radius 12, an `outline_variant` edge on the row fill.
fn row(theme: Theme) -> gpui::Div {
    let tokens = theme.tokens();
    div()
        .rounded(px(layout::operation::RADIUS))
        .border_1()
        .border_color(color(tokens.roles.outline_variant))
        .bg(color(layout::row_fill(tokens)))
}

/// An operation row: its description and, added by the caller, its actions.
fn operation_row(theme: Theme, text: String) -> gpui::Div {
    row(theme)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(layout::operation::GAP))
        .p(px(layout::operation::PADDING))
        .child(
            text_step(layout::operation::TEXT)
                .min_w_0()
                .text_color(color(theme.tokens().roles.on_surface_variant))
                .child(text),
        )
}

/// The heading of a dialog: the dialog title of design v2 (`ui::modal::title`) in the
/// text colour of the dialog.
fn dialog_heading(text: String) -> gpui::Div {
    div()
        .text_size(px(layout::dialog::HEADING_SIZE))
        .line_height(px(layout::dialog::HEADING_LINE_HEIGHT))
        .font_family(fonts::DISPLAY)
        .font_weight(weight(TYPOGRAPHY.heading_weight))
        .child(text)
}

/// A paragraph of a confirmation: `body-sm` in `on_surface_variant`.
fn confirm_text(theme: Theme, text: String) -> gpui::Div {
    text_step(layout::confirm::DESCRIPTION)
        .text_color(color(theme.tokens().roles.on_surface_variant))
        .child(text)
}

/// The row of a confirmation's buttons: `flex items-center gap-2`.
fn confirm_buttons() -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(layout::confirm::BUTTONS_GAP))
}

/// `SectionOperationStatus`: the spinner while the operation runs, the line, and the
/// progress bar while progress is known.
fn status_block(
    id: &'static str,
    selector: &'static str,
    status: &SectionStatus,
    i18n: &I18n<'_>,
    theme: Theme,
) -> gpui::Div {
    let muted = color(theme.tokens().roles.on_surface_variant);
    let text = status.message.resolve(i18n);
    let line = text_step(layout::status::TEXT).text_color(muted);
    let line = if status.loading {
        line.id((id, 2usize))
            .debug_selector(move || selector.to_owned())
            .role(Role::Status)
            .flex()
            .items_center()
            .gap(px(layout::status::LOADER_GAP))
            .child(
                Spinner::new((id, 0usize), SpinnerSize::ExtraSmall)
                    .color(muted)
                    .theme(theme),
            )
            .child(text)
            .into_any_element()
    } else if text.is_empty() {
        // An empty line takes no room, as an empty block does on the Tauri page.
        div().into_any_element()
    } else {
        line.child(text).into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(layout::status::GAP))
        .child(line)
        .when_some(status.progress.as_ref(), |block, progress| {
            let (value, max) = progress_bar(progress);
            let value = match value {
                Some(value) => ProgressValue::Determinate {
                    value: value as f64,
                    max: max as f64,
                },
                None => ProgressValue::Indeterminate,
            };
            block.child(
                ProgressBar::new((id, 1usize), value)
                    .label(progress_label(progress))
                    .theme(theme),
            )
        })
}

impl SettingsView {
    fn send_on_click(
        &self,
        input: impl Fn() -> RuntimeInput + 'static,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let runtime = self.runtime.downgrade();
        move |_, _, cx| runtime::send(&runtime, input(), cx)
    }

    fn nav(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let tint = layout::tint_percent(theme.mode);
        let active = self.active_section();
        let keyboard = focus_visible::is_visible(window, cx);
        let links = SettingsSection::ALL.map(|section| {
            let current = section == active;
            // "Danger zone" is drawn in the error colour, marked or not.
            let danger = section == SettingsSection::Danger;
            let handle = &self.nav_focus[section.index()];
            let focus_visible = keyboard && handle.is_focused(window);
            let link = text_step(layout::nav::LINK_TEXT)
                .id(nav_link_id(section))
                .debug_selector(move || nav_link_id(section).to_string())
                .role(Role::Link)
                .track_focus(handle)
                .relative()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(px(layout::nav::LINK_GAP))
                .px(px(layout::nav::LINK_PADDING_X))
                .py(px(layout::nav::LINK_PADDING_Y))
                .rounded(px(layout::nav::LINK_RADIUS))
                .font_weight(weight(TYPOGRAPHY.weight_semibold))
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.activate_section(section, window, cx)
                }))
                .child(Icon::new(section.icon()).size(layout::nav::ICON_SIZE))
                .child(i18n.t(section.label_key()))
                // The link clips its children, so the ring lies inside its edge.
                .when(focus_visible, |link| {
                    let ring = FocusRing::base(tokens);
                    link.child(focus_ring(
                        FocusRing {
                            offset: -ring.width,
                            ..ring
                        },
                        layout::nav::LINK_RADIUS,
                        RingBorder::NONE,
                    ))
                });
            let ink = if danger { roles.error } else { roles.primary };
            if current {
                link.aria_selected(true)
                    .bg(color(ink.with_alpha_percent(tint)))
                    .text_color(color(ink))
            } else if danger {
                let hover = color(
                    roles
                        .error_container
                        .with_alpha_percent(layout::nav::DANGER_HOVER_PERCENT),
                );
                link.text_color(color(roles.error))
                    .hover(move |style| style.bg(hover))
            } else {
                let hover_bg = color(roles.surface_container);
                let hover_text = color(roles.on_surface);
                link.text_color(color(roles.on_surface_variant))
                    .hover(move |style| style.bg(hover_bg).text_color(hover_text))
            }
        });
        let columns = layout::columns(f32::from(window.viewport_size().width));
        div()
            .id(NAV_SELECTOR)
            .debug_selector(|| NAV_SELECTOR.to_owned())
            .aria_label(SharedString::from(i18n.t("workspace.settingsNavigation")))
            .absolute()
            .top(px(layout::nav::TOP))
            .left(px(columns.nav_left))
            .w(px(layout::NAV_WIDTH))
            .flex()
            .flex_col()
            .gap(px(layout::nav::GAP))
            .p(px(layout::nav::PADDING))
            .border_1()
            .border_color(color(roles.outline_variant))
            .rounded(px(layout::nav::RADIUS))
            .bg(color(roles.surface_container_low))
            .children(
                links
                    .into_iter()
                    .zip(SettingsSection::ALL)
                    .map(|(link, section)| hooks::target(Target::SettingsNav(section.id()), link)),
            )
            .into_any_element()
    }

    fn scan_section(&self, i18n: &I18n<'_>, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let model = self.runtime.read(cx).model();
        let settings = model.settings();
        let locked = settings.is_locked();
        let roots = model.scan_roots();
        let highlighted = model.highlight_scan();
        let muted = color(roles.on_surface_variant);

        let header =
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(layout::card::HEADER_GAP))
                .child(
                    div()
                        .min_w_0()
                        .max_w(px(layout::card::SCAN_TEXT_MAX_WIDTH))
                        .child(heading(theme, i18n.t("settings.scan.heading")))
                        .child(description(theme, i18n.t("settings.scan.description"))),
                )
                .child(
                    div().flex_none().child(hooks::target(
                        Target::Button("settings.scan.chooseFolder"),
                        Button::new(CHOOSE_FOLDER_ID, i18n.t("settings.scan.chooseFolder"))
                            .debug_selector(CHOOSE_FOLDER_ID)
                            .variant(ButtonVariant::Primary)
                            .leading_icon(IconName::FolderPlus, layout::choose_folder::ICON_SIZE)
                            .gap(layout::choose_folder::GAP)
                            .height(layout::choose_folder::HEIGHT)
                            .padding_x(layout::choose_folder::PADDING_X)
                            .text_size(TYPOGRAPHY.label_lg.size)
                            .disabled(locked)
                            .on_click(self.send_on_click(|| {
                                RuntimeInput::settings(SettingsCommand::PickFolder)
                            })),
                    )),
                );

        let tile_fill = roles
            .primary
            .with_alpha_percent(layout::tint_percent(theme.mode));
        let row_action = |button: Button| {
            button
                .height(layout::roots::ACTION_HEIGHT)
                .padding_x(layout::roots::ACTION_PADDING_X)
                .disabled(locked)
        };
        let rows: Vec<AnyElement> = visible_roots(roots, self.roots_expanded)
            .iter()
            .enumerate()
            .map(|(index, root)| {
                let path = root.path.clone();
                let enabled = root.auto_scan_on_startup;
                let runtime = self.runtime.downgrade();
                let switch_path = path.clone();
                let rescan_path = path.clone();
                let remove_path = path.clone();
                row(theme)
                    .flex()
                    .items_center()
                    .gap(px(layout::roots::ROW_GAP))
                    .p(px(layout::roots::ROW_PADDING))
                    .child(
                        div()
                            .flex_none()
                            .size(px(layout::roots::TILE_SIZE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(layout::roots::TILE_RADIUS))
                            .bg(color(tile_fill))
                            .child(
                                Icon::new(IconName::Folder)
                                    .size(layout::roots::ICON_SIZE)
                                    .color(color(roles.primary)),
                            ),
                    )
                    .child(
                        text_step(layout::roots::PATH)
                            .id(("settings-root-path", index))
                            .debug_selector(move || root_path_selector(index))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(fonts::MONO)
                            .font_weight(weight(TYPOGRAPHY.weight_medium))
                            .text_color(color(roles.on_surface))
                            // The whole path, which the line may cut short.
                            .text_tooltip(path.clone(), cx)
                            .child(path.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(layout::roots::ACTIONS_GAP))
                            .child(
                                text_step(layout::roots::SWITCH_TEXT)
                                    .text_color(muted)
                                    .child(hooks::target(
                                        Target::Button(&format!("settings.scan.autoScan.{index}")),
                                        Switch::new(
                                            root_switch_id(index),
                                            enabled,
                                            i18n.t_with(
                                                "settings.scan.autoScanLabel",
                                                &media_tagger_client::i18n::Params::new()
                                                    .with("path", &path),
                                            ),
                                        )
                                        .text(i18n.t("settings.scan.autoScan"))
                                        .debug_selector(root_switch_id(index))
                                        .disabled(locked)
                                        .theme(theme)
                                        .on_change(
                                            move |enabled, _, cx| {
                                                runtime::send(
                                                    &runtime,
                                                    RuntimeInput::settings(
                                                        SettingsCommand::SetAutoScan {
                                                            path: switch_path.clone(),
                                                            enabled,
                                                        },
                                                    ),
                                                    cx,
                                                )
                                            },
                                        ),
                                    )),
                            )
                            .child(
                                row_action(
                                    Button::new(
                                        root_rescan_id(index),
                                        i18n.t("settings.scan.rescan"),
                                    )
                                    .debug_selector(root_rescan_id(index))
                                    .variant(ButtonVariant::Ghost),
                                )
                                .on_click(self.send_on_click(
                                    move || {
                                        RuntimeInput::settings(SettingsCommand::RescanRoot(
                                            rescan_path.clone(),
                                        ))
                                    },
                                )),
                            )
                            .child(hooks::target(
                                Target::Button(&format!("settings.scan.remove.{index}")),
                                row_action(
                                    Button::new(
                                        root_remove_id(index),
                                        i18n.t("settings.scan.remove"),
                                    )
                                    .debug_selector(root_remove_id(index))
                                    .variant(ButtonVariant::Danger),
                                )
                                .on_click(self.send_on_click(
                                    move || {
                                        RuntimeInput::settings(SettingsCommand::RequestRemoveRoot(
                                            remove_path.clone(),
                                        ))
                                    },
                                )),
                            )),
                    )
                    .into_any_element()
            })
            .collect();

        let list = if roots.is_empty() {
            row(theme).p(px(layout::roots::EMPTY_PADDING)).child(
                text_step(layout::roots::SWITCH_TEXT)
                    .text_color(muted)
                    .child(i18n.t("settings.scan.noPaths")),
            )
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(layout::roots::LIST_GAP))
                .children(rows)
        };
        let roots_block = div()
            .flex()
            .flex_col()
            .gap(px(layout::card::LABEL_GAP))
            .child(group_label(theme, i18n.t("settings.scan.attachedPaths")))
            .child(list)
            .when(has_expand_toggle(roots), |block| {
                block.child(
                    div().flex().justify_center().child(
                        Button::new(
                            EXPAND_ROOTS_ID,
                            i18n.t(expand_toggle_key(self.roots_expanded)),
                        )
                        .debug_selector(EXPAND_ROOTS_ID)
                        .variant(ButtonVariant::Ghost)
                        .pressed(self.roots_expanded)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.roots_expanded = !view.roots_expanded;
                            cx.notify();
                        })),
                    ),
                )
            });

        // The footer: the video tools as chips, the operations as pills.
        let tool_chip = |tool: &str, available: bool| {
            text_step(layout::footer::CHIP_TEXT)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(layout::footer::CHIP_GAP))
                .px(px(layout::footer::CHIP_PADDING_X))
                .py(px(layout::footer::CHIP_PADDING_Y))
                .rounded(px(RADII.full))
                .bg(color(roles.surface_container))
                .font_family(fonts::MONO)
                .font_weight(weight(TYPOGRAPHY.weight_medium))
                .text_color(color(roles.on_surface))
                .child(
                    div()
                        .flex_none()
                        .size(px(layout::footer::DOT_SIZE))
                        .rounded(px(RADII.full))
                        .bg(color(if available {
                            roles.success
                        } else {
                            roles.error
                        })),
                )
                .child(video_tool_line(i18n, tool, available))
        };
        let video_tools = settings.video_tools().map(|tools| {
            div()
                .debug_selector(|| VIDEO_TOOLS_SELECTOR.to_owned())
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(layout::footer::GAP))
                .child(tool_chip("ffmpeg", tools.ffmpeg))
                .child(tool_chip("ffprobe", tools.ffprobe))
        });
        let pill = |button: Button| button.padding_x(layout::footer::BUTTON_PADDING_X);
        let actions =
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(layout::footer::ACTIONS_GAP))
                .child(hooks::target(
                    Target::Button("settings.scan.renderAllThumbnails"),
                    pill(Button::new(
                        RENDER_ALL_ID,
                        i18n.t("settings.scan.renderAllThumbnails"),
                    ))
                    .debug_selector(RENDER_ALL_ID)
                    .disabled(locked)
                    .on_click(self.send_on_click(|| {
                        RuntimeInput::settings(SettingsCommand::RenderAllThumbnails)
                    })),
                ))
                .child(hooks::target(
                    Target::Button("settings.scan.rescanAll"),
                    pill(Button::new(
                        RESCAN_ALL_ID,
                        i18n.t("settings.scan.rescanAll"),
                    ))
                    .debug_selector(RESCAN_ALL_ID)
                    .disabled(roots.is_empty() || locked)
                    .on_click(
                        self.send_on_click(|| RuntimeInput::settings(SettingsCommand::RescanAll)),
                    ),
                ))
                .child(
                    pill(Button::new(
                        RENDER_FAILED_ID,
                        i18n.t("settings.scan.retryFailedThumbnails"),
                    ))
                    .debug_selector(RENDER_FAILED_ID)
                    .disabled(locked)
                    .on_click(self.send_on_click(|| {
                        RuntimeInput::settings(SettingsCommand::RenderFailedThumbnails)
                    })),
                )
                .when(settings.thumbnail_render_running(), |actions| {
                    actions.child(
                        pill(Button::new(
                            STOP_RENDER_ID,
                            i18n.t("settings.scan.stopThumbnailRender"),
                        ))
                        .debug_selector(STOP_RENDER_ID)
                        .variant(ButtonVariant::Danger)
                        .disabled(settings.cancel_thumbnail_pending())
                        .on_click(self.send_on_click(|| {
                            RuntimeInput::settings(SettingsCommand::CancelThumbnailRender)
                        })),
                    )
                });
        let footer = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(layout::footer::GAP))
            .pt(px(layout::footer::PADDING_TOP))
            .border_t_1()
            .border_color(color(roles.outline_variant))
            .child(video_tools.unwrap_or_else(div))
            .child(actions);
        let notes = div()
            .flex()
            .flex_col()
            .gap(px(layout::footer::NOTES_GAP))
            .children(
                [
                    "settings.scan.rescanDescription",
                    "settings.scan.thumbnailsDescription",
                ]
                .map(|key| {
                    text_step(layout::footer::NOTE)
                        .text_color(muted)
                        .child(i18n.t(key))
                }),
            );

        let mut section = card(theme)
            .debug_selector(|| SCAN_SECTION_SELECTOR.to_owned())
            .child(header)
            .child(roots_block)
            .child(footer)
            .child(notes)
            .child(status_block(
                "settings-scan-status",
                SCAN_LOADER_SELECTOR,
                settings.status(OperationSection::Scan),
                i18n,
                theme,
            ));
        if highlighted {
            let mut shadows = vec![gpui::BoxShadow {
                color: color(
                    roles
                        .primary
                        .with_alpha_percent(layout::card::HIGHLIGHT_RING_PERCENT),
                ),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(layout::card::HIGHLIGHT_RING),
                inset: false,
            }];
            shadows.extend(box_shadows(&layout::CARD_SHADOW));
            section = section
                .border_color(color(
                    roles
                        .primary
                        .with_alpha_percent(layout::card::HIGHLIGHT_BORDER_PERCENT),
                ))
                .shadow(shadows);
        }
        section.into_any_element()
    }

    /// A card of the appearance section's radio groups: `p-3 rounded-lg`, the chosen one
    /// with a 2 px `primary` edge, a focus ring 2 px off the edge.
    fn choice_card(
        id: SharedString,
        checked: bool,
        handle: &FocusHandle,
        focus_visible: bool,
        theme: Theme,
    ) -> gpui::Stateful<gpui::Div> {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let (border, padding) = layout::appearance::card_edge(checked);
        let debug = id.clone();
        let card = div()
            .id(id)
            .debug_selector(move || debug.to_string())
            .role(Role::RadioButton)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .track_focus(handle)
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(layout::appearance::CARD_GAP))
            .p(px(padding))
            .when(checked, |card| card.border_2())
            .when(!checked, |card| card.border_1())
            .rounded(px(layout::appearance::CARD_RADIUS))
            .bg(color(layout::appearance::card_fill(tokens, checked)))
            .text_color(color(roles.on_surface))
            .cursor_pointer()
            .when(focus_visible, |card| {
                card.child(focus_ring(
                    FocusRing {
                        offset: layout::appearance::FOCUS_OUTLINE_OFFSET,
                        ..FocusRing::base(tokens)
                    },
                    layout::appearance::CARD_RADIUS,
                    RingBorder::all(border),
                ))
            });
        if checked {
            card.border_color(color(roles.primary))
        } else {
            let hover = color(roles.primary);
            card.border_color(color(roles.outline_variant))
                .hover(move |style| style.border_color(hover))
        }
    }

    /// The line under a card: its label (`label-lg`) and, on the chosen card, a
    /// `check-circle` in `primary`.
    fn choice_label(label: String, checked: bool, theme: Theme) -> gpui::Div {
        text_step(layout::appearance::LABEL)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(layout::appearance::CARD_GAP))
            .font_weight(weight(TYPOGRAPHY.weight_semibold))
            .child(div().min_w_0().truncate().child(label))
            .when(checked, |line| {
                line.child(
                    Icon::new(IconName::CheckCircle)
                        .size(layout::appearance::CHECK_SIZE)
                        .color(color(theme.tokens().roles.primary)),
                )
            })
    }

    fn appearance_section(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use layout::appearance as measures;
        let keyboard = focus_visible::is_visible(window, cx);

        // The modes: the chosen one is the active one, each previewed in the active
        // palette from that mode's tokens.
        let mode_cards = THEME_CHOICES.map(|choice| {
            let checked = choice == theme.mode;
            // The checked card is the group's one tab stop.
            let handle = self.theme_focus[theme_index(choice)]
                .clone()
                .tab_stop(checked);
            let focus_visible = keyboard && handle.is_focused(window);
            let preview = &Theme::new(theme.palette, choice).tokens().roles;
            let tiles = (0..measures::PREVIEW_TILES).map(|_| {
                div()
                    .flex_1()
                    .rounded(px(measures::PREVIEW_TILE_RADIUS))
                    .bg(color(preview.surface_container_high))
            });
            let preview = div()
                .h(px(measures::PREVIEW_HEIGHT))
                .flex()
                .flex_col()
                .gap(px(measures::PREVIEW_GAP))
                .p(px(measures::PREVIEW_PADDING))
                .overflow_hidden()
                .border_1()
                .border_color(color(preview.outline_variant))
                .rounded(px(measures::PREVIEW_RADIUS))
                .bg(color(preview.surface))
                .child(
                    div()
                        .flex_none()
                        .w(px(measures::PREVIEW_BAR_WIDTH))
                        .max_w_full()
                        .h(px(measures::PREVIEW_BAR_HEIGHT))
                        .rounded(px(RADII.full))
                        .bg(color(preview.primary)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .gap(px(measures::PREVIEW_TILE_GAP))
                        .children(tiles),
                );
            let runtime = self.runtime.downgrade();
            Self::choice_card(
                theme_choice_id(choice),
                checked,
                &handle,
                focus_visible,
                theme,
            )
            .on_click(move |_, _, cx| runtime::send(&runtime, RuntimeInput::SetTheme(choice), cx))
            .child(preview)
            .child(Self::choice_label(
                i18n.t(match choice {
                    ThemeName::Light => "settings.appearance.theme.light",
                    ThemeName::Dark => "settings.appearance.theme.dark",
                }),
                checked,
                theme,
            ))
        });

        // The palettes: each card shows its logo and three swatches of the palette in the
        // current mode.
        let palette_cards = Palette::ALL.map(|palette| {
            let checked = palette == theme.palette;
            let handle = self.palette_focus[palette_index(palette)]
                .clone()
                .tab_stop(checked);
            let focus_visible = keyboard && handle.is_focused(window);
            let swatches = {
                let roles = &Theme::new(palette, theme.mode).tokens().roles;
                [roles.primary, roles.secondary, roles.surface].map(|fill| {
                    div()
                        .flex_none()
                        .size(px(measures::SWATCH_SIZE))
                        .rounded(px(RADII.full))
                        .border_1()
                        .border_color(color(theme.tokens().roles.outline_variant))
                        .bg(color(fill))
                })
            };
            let runtime = self.runtime.downgrade();
            Self::choice_card(
                palette_choice_id(palette),
                checked,
                &handle,
                focus_visible,
                theme,
            )
            .on_click(move |_, _, cx| {
                runtime::send(&runtime, RuntimeInput::SetPalette(palette), cx)
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(measures::CARD_GAP))
                    .child(logo(palette, measures::LOGO_SIZE).flex_none())
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(measures::SWATCH_GAP))
                            .children(swatches),
                    ),
            )
            .child(Self::choice_label(
                i18n.t(palette.label_key()),
                checked,
                theme,
            ))
        });

        let group = |label: String| {
            div()
                .flex()
                .flex_col()
                .gap(px(layout::card::LABEL_GAP))
                .child(group_label(theme, label))
        };
        card(theme)
            .child(
                div()
                    .child(heading(theme, i18n.t("settings.appearance.heading")))
                    .child(description(
                        theme,
                        i18n.t("settings.appearance.description"),
                    )),
            )
            .child(
                group(i18n.t("settings.appearance.theme.label"))
                    .id("settings-theme-choices")
                    .aria_label(SharedString::from(
                        i18n.t("settings.appearance.theme.ariaLabel"),
                    ))
                    .role(Role::RadioGroup)
                    .key_context(THEME_KEY_CONTEXT)
                    .on_action(cx.listener(|view, _: &NextTheme, window, cx| {
                        view.step_theme(true, window, cx)
                    }))
                    .on_action(cx.listener(|view, _: &PreviousTheme, window, cx| {
                        view.step_theme(false, window, cx)
                    }))
                    .child(
                        div().flex().gap(px(measures::GAP)).children(
                            mode_cards
                                .into_iter()
                                .zip(THEME_CHOICES)
                                .map(|(card, choice)| {
                                    hooks::target(Target::ThemeCard(choice.css_name()), card)
                                }),
                        ),
                    ),
            )
            .child(
                group(i18n.t("settings.palette.label"))
                    .id("settings-palette-choices")
                    .aria_label(SharedString::from(i18n.t("settings.palette.ariaLabel")))
                    .role(Role::RadioGroup)
                    .key_context(PALETTE_KEY_CONTEXT)
                    .on_action(cx.listener(|view, _: &NextPalette, window, cx| {
                        view.step_palette(true, window, cx)
                    }))
                    .on_action(cx.listener(|view, _: &PreviousPalette, window, cx| {
                        view.step_palette(false, window, cx)
                    }))
                    .child(
                        div().flex().gap(px(measures::GAP)).children(
                            palette_cards
                                .into_iter()
                                .zip(Palette::ALL)
                                .map(|(card, palette)| {
                                    hooks::target(Target::Button(palette.label_key()), card)
                                }),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn language_section(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let current = i18n.language();
        let open = self.language_layer.is_some();
        // `select:focus-visible`: WebKit gives a focused `select` the ring however the
        // focus came, also by a press (`shouldAlwaysHaveFocusVisibleWhenFocused`), as it
        // does a text field.
        let focus_visible = self.language_focus.is_focused(window);
        // The shared field's look, its focused edge while it has the focus or its list is
        // open.
        let look = field_visuals(
            tokens,
            FieldChrome::Boxed,
            FieldState {
                focused: open || focus_visible,
                ..FieldState::default()
            },
        );
        let field = div()
            .id(LANGUAGE_SELECT_ID)
            .debug_selector(|| LANGUAGE_SELECT_ID.to_owned())
            .role(Role::ComboBox)
            .aria_label(SharedString::from(i18n.t("settings.language.ariaLabel")))
            .aria_expanded(open)
            .track_focus(&self.language_focus)
            .key_context(LANGUAGE_KEY_CONTEXT)
            .on_action(cx.listener(|view, _: &NextLanguage, window, cx| {
                view.step_language(|index| index + 1, window, cx)
            }))
            .on_action(cx.listener(|view, _: &PreviousLanguage, window, cx| {
                view.step_language(|index| index.saturating_sub(1), window, cx)
            }))
            .on_action(cx.listener(|view, _: &FirstLanguage, window, cx| {
                view.step_language(|_| 0, window, cx)
            }))
            .on_action(cx.listener(|view, _: &LastLanguage, window, cx| {
                view.step_language(|_| Language::ALL.len() - 1, window, cx)
            }))
            .relative()
            .h(px(layout::select::HEIGHT))
            .w_full()
            .flex()
            .items_center()
            .pl(px(layout::select::PADDING_X))
            .pr(px(layout::select::PADDING_RIGHT))
            .rounded(px(layout::select::RADIUS))
            .bg(color(look.background))
            .shadow(box_shadows(look.shadows))
            .text_size(px(layout::select::FONT_SIZE))
            .text_color(color(look.text))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event, _, _| view.press_language_field(event)),
            )
            .on_click(
                cx.listener(|view, event, window, cx| view.click_language_field(event, window, cx)),
            )
            .child(current.native_label())
            .child(
                div()
                    .absolute()
                    .right(px(layout::select::CHEVRON_RIGHT))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(chevron(theme)),
            );
        let list = open.then(|| {
            let highlighted = self.highlighted_language();
            let options = Language::ALL.map(|language| {
                let selected = language == current;
                // The language Enter picks, marked as the pointer marks one.
                let marked = !selected && language == highlighted;
                let hover = color(roles.surface_container_high);
                div()
                    .id(language_option_id(language))
                    .debug_selector(move || language_option_id(language).to_string())
                    .role(Role::ListBoxOption)
                    .aria_selected(selected)
                    .h(px(layout::select::OPTION_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(layout::select::PADDING_X - layout::select::LIST_PADDING))
                    .rounded(px(layout::select::OPTION_RADIUS))
                    .text_size(px(layout::select::FONT_SIZE))
                    .cursor_pointer()
                    .when(selected, |option| {
                        option
                            .bg(color(
                                roles
                                    .primary
                                    .with_alpha_percent(layout::tint_percent(theme.mode)),
                            ))
                            .text_color(color(roles.primary))
                    })
                    .when(marked, |option| option.bg(hover))
                    .when(!selected, |option| {
                        option.hover(move |style| style.bg(hover))
                    })
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.choose_language(language, window, cx)
                    }))
                    .child(language.native_label())
            });
            deferred(
                anchored().snap_to_window().child(
                    div()
                        .id("settings-language-list")
                        .role(Role::ListBox)
                        .occlude()
                        .w(px(layout::select::MAX_WIDTH))
                        .mt(px(layout::select::LIST_OFFSET))
                        .p(px(layout::select::LIST_PADDING))
                        .rounded(px(layout::select::RADIUS))
                        .border_1()
                        .border_color(color(roles.outline_variant))
                        .bg(color(layout::card_fill(tokens)))
                        .text_color(color(roles.on_surface))
                        .shadow(box_shadows(tokens.shadows.popover))
                        .on_mouse_down_out(cx.listener(|view, event, window, cx| {
                            view.press_out_of_language_list(event, window, cx)
                        }))
                        .children(options),
                ),
            )
            .with_priority(1)
        });
        card(theme)
            .child(
                div()
                    .child(heading(theme, i18n.t("settings.language.heading")))
                    .child(description(theme, i18n.t("settings.language.description"))),
            )
            .child(
                div()
                    .max_w(px(layout::select::MAX_WIDTH))
                    .child(hooks::target(Target::LanguageField, field))
                    .children(list),
            )
            .into_any_element()
    }

    fn danger_section(&self, i18n: &I18n<'_>, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let roles = &theme.tokens().roles;
        let settings = self.runtime.read(cx).model().settings();
        let locked = settings.is_locked();
        card(theme)
            .border_color(color(roles.error))
            .bg(color(
                roles
                    .error_container
                    .with_alpha_percent(layout::danger::FILL_PERCENT),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(layout::card::HEADER_GAP))
                    .child(
                        div()
                            .min_w_0()
                            .max_w(px(layout::danger::HINT_MAX_WIDTH))
                            .child(
                                heading(theme, i18n.t("settings.danger.heading"))
                                    .text_color(color(roles.error)),
                            )
                            .child(description(theme, i18n.t("settings.danger.hint"))),
                    )
                    .child(
                        div().flex_none().child(hooks::target(
                            Target::Button("settings.danger.clearLibrary"),
                            Button::new(CLEAR_LIBRARY_ID, i18n.t("settings.danger.clearLibrary"))
                                .debug_selector(CLEAR_LIBRARY_ID)
                                .variant(ButtonVariant::Danger)
                                .disabled(locked)
                                .on_click(self.send_on_click(|| {
                                    RuntimeInput::settings(SettingsCommand::OpenClearConfirm)
                                })),
                        )),
                    ),
            )
            .child(status_block(
                "settings-danger-status",
                DANGER_LOADER_SELECTOR,
                settings.status(OperationSection::Danger),
                i18n,
                theme,
            ))
            .into_any_element()
    }

    fn about_section(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let keyboard = focus_visible::is_visible(window, cx);
        let muted = color(roles.on_surface_variant);
        let info = about::info();
        // `grid-cols-[auto_1fr]`: a column of labels as wide as the widest, and the values
        // beside it; every row is one line.
        let rows = [
            ("settings.about.version", info.version.clone()),
            ("settings.about.publisher", info.publisher.clone()),
            ("settings.about.license", info.license.clone()),
        ];
        let column = || div().flex().flex_col().gap(px(layout::about::LIST_GAP_Y));
        let list = div()
            .flex()
            .gap(px(layout::about::LIST_GAP_X))
            .text_size(px(layout::about::TEXT_SIZE))
            .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
            .child(
                column()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(muted)
                    .children(rows.iter().map(|(label, _)| i18n.t(label))),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .text_color(color(roles.on_surface))
                    .children(rows.iter().map(|(_, value)| value.clone())),
            );
        let opening = self.link_opening.is_opening();
        let links = AboutLink::ALL.map(|link| {
            Button::new(about_link_id(link), i18n.t(link.label_key()))
                .debug_selector(about_link_id(link))
                .track_focus(&self.about_link_focus[link as usize])
                .disabled(opening)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.open_link(link, window, cx);
                }))
        });
        // `failedUrl()`: the message, and the address in a read-only field to copy
        // it from. The field has the frame of every `input` of the stylesheet, and
        // with it the colour of a field's text, not the message's.
        let open_error = self.link_opening.failed_url().map(|_| {
            div()
                .id(ABOUT_OPEN_ERROR_SELECTOR)
                .debug_selector(|| ABOUT_OPEN_ERROR_SELECTOR.to_owned())
                .role(Role::Alert)
                .flex()
                .flex_col()
                .gap(px(layout::about::FALLBACK_GAP))
                .text_size(px(layout::about::TEXT_SIZE))
                .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
                .text_color(color(roles.error))
                .child(div().child(i18n.t(about::OPEN_ERROR_KEY)))
                .child(self.link_address.clone())
        });
        let paragraph = |key: &str| {
            text_step(layout::card::DESCRIPTION)
                .text_color(muted)
                .child(i18n.t(key))
        };
        let legal = LegalText::ALL.map(|text| {
            let index = text as usize;
            let open = self.legal_open[index];
            let scroll = self.legal_scroll[index].clone();
            let handle = &self.legal_focus[index];
            let focus_visible = keyboard && handle.is_focused(window);
            row(theme)
                .min_w_0()
                .rounded(px(layout::about::DETAILS_RADIUS))
                .p(px(layout::about::DETAILS_PADDING))
                .child(
                    div()
                        .id(legal_summary_id(text))
                        .debug_selector(move || legal_summary_id(text).to_string())
                        .role(Role::Button)
                        .aria_expanded(open)
                        .track_focus(handle)
                        .relative()
                        .cursor_pointer()
                        .text_size(px(layout::about::TEXT_SIZE))
                        .font_weight(weight(TYPOGRAPHY.weight_semibold))
                        .text_color(color(roles.on_surface))
                        .flex()
                        .items_center()
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.legal_open[index] = !view.legal_open[index];
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_none()
                                .debug_selector(move || legal_marker_selector(text, open))
                                .child(disclosure_marker(open, color(roles.on_surface))),
                        )
                        .child(i18n.t(text.summary_key()))
                        .when(focus_visible, |summary| {
                            summary.child(focus_ring(
                                FocusRing::base(tokens),
                                RADII.sm,
                                RingBorder::NONE,
                            ))
                        }),
                )
                .when(open, |details| {
                    details.child(
                        div()
                            .id((legal_summary_id(text), 1usize))
                            .debug_selector(move || legal_text_selector(text))
                            .mt(px(layout::about::DETAILS_TEXT_MARGIN_TOP))
                            .max_h(px(layout::about::DETAILS_TEXT_MAX_HEIGHT))
                            .track_scroll(&scroll.handle)
                            .overflow_y_scroll()
                            .text_size(px(layout::about::DETAILS_TEXT_SIZE))
                            .line_height(relative(1.625))
                            .text_color(muted)
                            .child(text.text())
                            .child(scroll.bar_element()),
                    )
                })
        });
        card(theme)
            .child(
                div()
                    .child(heading(theme, i18n.t("settings.about.heading")))
                    .child(
                        text_step(layout::about::NAME)
                            .font_family(fonts::DISPLAY)
                            .font_weight(weight(TYPOGRAPHY.weight_semibold))
                            .text_color(color(roles.on_surface))
                            .child(PRODUCT_NAME),
                    ),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(layout::about::LINKS_GAP))
                    .children(links),
            )
            .children(open_error)
            .child(paragraph("settings.about.rights"))
            .child(paragraph("settings.about.fileSafety"))
            .children(legal)
            .into_any_element()
    }

    /// The remove-root and clear-library confirmations.
    fn dialogs(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        let roles = &theme.tokens().roles;
        let settings = self.runtime.read(cx).model().settings();
        let locked = settings.is_locked();
        let remove_open = settings.remove_root_confirm().is_some();
        let current = settings
            .remove_root_confirm()
            .unwrap_or_default()
            .to_owned();
        let path = self.remove_snapshot.update(remove_open, || current).clone();
        let text = |key: &str| confirm_text(theme, i18n.t(key));
        let dialog_heading = |key: &str| modal::title(theme, i18n.t(key));
        let remove = Modal::new("settings-remove-root-dialog", &self.remove_modal)
            .label(i18n.t("settings.dialogs.removeScanRoot.heading"))
            .size(ModalSize::Medium)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(layout::confirm::GAP))
                    .child(dialog_heading("settings.dialogs.removeScanRoot.heading"))
                    .child(text("settings.dialogs.removeScanRoot.description"))
                    .child(
                        text_step(layout::confirm::PATH)
                            .rounded(px(layout::confirm::PATH_RADIUS))
                            .border_1()
                            .border_color(color(roles.outline_variant))
                            .bg(color(roles.surface_container))
                            .px(px(layout::confirm::PATH_PADDING_X))
                            .py(px(layout::confirm::PATH_PADDING_Y))
                            .font_family(fonts::MONO)
                            .font_weight(weight(TYPOGRAPHY.weight_medium))
                            .text_color(color(roles.on_surface))
                            .child(path),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(layout::confirm::BUTTONS_GAP))
                            .child(hooks::target(
                                Target::Button("common.remove"),
                                Button::new(REMOVE_CONFIRM_ID, i18n.t("common.remove"))
                                    .debug_selector(REMOVE_CONFIRM_ID)
                                    .variant(ButtonVariant::Danger)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(SettingsCommand::ConfirmRemoveRoot)
                                    })),
                            ))
                            .child(hooks::target(
                                Target::Button("common.cancel"),
                                Button::new(REMOVE_CANCEL_ID, i18n.t("common.cancel"))
                                    .debug_selector(REMOVE_CANCEL_ID)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(SettingsCommand::CancelRemoveRoot)
                                    })),
                            )),
                    ),
            );
        let clear = Modal::new("settings-clear-library-dialog", &self.clear_modal)
            .label(i18n.t("settings.dialogs.clearLibrary.heading"))
            .size(ModalSize::Small)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(layout::confirm::GAP))
                    .child(dialog_heading("settings.dialogs.clearLibrary.heading"))
                    .child(text("settings.dialogs.clearLibrary.description"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(layout::confirm::BUTTONS_GAP))
                            .child(hooks::target(
                                Target::Button("common.yes"),
                                Button::new(CLEAR_CONFIRM_ID, i18n.t("common.yes"))
                                    .debug_selector(CLEAR_CONFIRM_ID)
                                    .variant(ButtonVariant::Danger)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(SettingsCommand::ConfirmClear)
                                    })),
                            ))
                            .child(hooks::target(
                                Target::Button("common.no"),
                                Button::new(CLEAR_CANCEL_ID, i18n.t("common.no"))
                                    .debug_selector(CLEAR_CANCEL_ID)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(SettingsCommand::CloseClearConfirm)
                                    })),
                            )),
                    ),
            );
        [remove.into_any_element(), clear.into_any_element()]
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::active(cx);
        let i18n = self.runtime.read(cx).i18n();
        let runtime = self.runtime.downgrade();
        let back = SharedString::from(i18n.t("common.back"));

        self.drive_scroll(window, cx);

        // A scenario's navigation click. The runtime holds it back until the launch's
        // work has ended; the section's place is read from the frame before, so the
        // click is made one frame after the page that work left was laid out.
        if self.runtime.read(cx).scripted_settings_section().is_some() {
            let laid_out = self
                .scroll
                .bounds_for_item(SettingsSection::ALL.len() - 1)
                .is_some();
            if self.scripted_page_laid_out && laid_out {
                let section = self
                    .runtime
                    .update(cx, |runtime, _| runtime.take_scripted_settings_section());
                if let Some(section) = section {
                    self.activate_section(section, window, cx);
                    // A start state is a state at rest: its capture shows no scrollbar.
                    self.scroll_bar.rest();
                    // What the scenario does after the click can go on.
                    self.runtime
                        .update(cx, |runtime, cx| runtime.scripted_section_clicked(cx));
                }
            } else {
                self.scripted_page_laid_out = true;
                window.request_animation_frame();
            }
        } else {
            self.scripted_page_laid_out = false;
        }

        // The header card of design v2 (D17): Back, the logo, the heading and the window
        // buttons, at most as wide as the page and centred. The page does not scroll
        // under it. The strip around it and the card itself move the window.
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let header_box = div()
            .debug_selector(|| HEADER_SELECTOR.to_owned())
            .w_full()
            .max_w(px(settings_header::MAX_WIDTH))
            .rounded(px(settings_header::RADIUS))
            .bg(color(layout::card_fill(tokens)))
            .border_1()
            .border_color(color(roles.outline_variant))
            .shadow(box_shadows(&layout::CARD_SHADOW))
            .px(px(settings_header::PADDING_X))
            .py(px(settings_header::PADDING_Y))
            .child(
                div()
                    .flex()
                    .w_full()
                    .items_center()
                    .gap(px(settings_header::GAP))
                    .child(
                        no_drag(
                            div()
                                .id("settings-back-slot")
                                .flex_none()
                                .debug_selector(|| BACK_ID.to_owned()),
                        )
                        .child(
                            Button::new(BACK_ID, back.clone())
                                .leading_icon(IconName::ArrowLeft, settings_header::BACK_ICON_SIZE)
                                .gap(settings_header::BACK_GAP)
                                .tooltip(back.clone())
                                .aria_label(back)
                                .on_click(move |_, _, cx| {
                                    runtime::send(&runtime, RuntimeInput::CloseSettings, cx)
                                }),
                        ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .debug_selector(move || header_logo_selector(theme.palette))
                            .child(logo(theme.palette, settings_header::LOGO_SIZE)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                text_step(settings_header::HEADING)
                                    .debug_selector(|| HEADING_SELECTOR.to_owned())
                                    .truncate()
                                    .font_family(fonts::DISPLAY)
                                    .font_weight(weight(TYPOGRAPHY.heading_weight))
                                    .text_color(color(roles.on_surface))
                                    .child(i18n.t("settings.page.heading")),
                            )
                            .child(
                                text_step(settings_header::DESCRIPTION)
                                    .truncate()
                                    .text_color(color(roles.on_surface_variant))
                                    .child(i18n.t("settings.page.description")),
                            ),
                    )
                    // The window buttons: round 28 px buttons in one pill, as in the
                    // gallery's island.
                    .child(
                        no_drag(
                            div()
                                .id("settings-window-cluster")
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(settings_header::CLUSTER_GAP))
                                .p(px(settings_header::CLUSTER_PADDING))
                                .rounded(px(RADII.full))
                                .border_1()
                                .border_color(color(roles.outline_variant))
                                .bg(color(roles.surface_container_low)),
                        )
                        .child(chrome::window_controls(
                            &i18n,
                            theme,
                            chrome::window_state(window),
                            false,
                        )),
                    ),
            );
        let header = drag_surface(
            div()
                .flex_none()
                .flex()
                .justify_center()
                .pt(px(settings_header::TOP))
                .px(px(settings_header::SIDE)),
            &self.drag,
        )
        .child(header_box);

        let sections = [
            self.scan_section(&i18n, theme, cx),
            self.appearance_section(&i18n, theme, window, cx),
            self.language_section(&i18n, theme, window, cx),
            self.import_export_section(&i18n, theme, cx),
            self.duplicates_section(&i18n, theme, cx),
            self.danger_section(&i18n, theme, cx),
            self.about_section(&i18n, theme, window, cx),
        ];
        let keyboard = focus_visible::is_visible(window, cx);
        let section_ring = FocusRing::base(tokens);
        let sections = SettingsSection::ALL
            .into_iter()
            .zip(sections)
            .map(|(section, content)| {
                let handle = &self.section_focus[section.index()];
                let focus_visible = keyboard && handle.is_focused(window);
                div()
                    .id(section_id(section))
                    .debug_selector(move || section_id(section).to_string())
                    .track_focus(handle)
                    .relative()
                    .min_w_0()
                    .child(content)
                    // Around the section's card, with its radius.
                    .when(focus_visible, |wrapper| {
                        wrapper.child(
                            focus_ring(section_ring, layout::card::RADIUS, RingBorder::NONE)
                                .debug_selector(|| SECTION_FOCUS_RING_SELECTOR.to_owned()),
                        )
                    })
            })
            .collect::<Vec<_>>();
        let columns = layout::columns(f32::from(window.viewport_size().width));
        let body = div()
            .id(BODY_SELECTOR)
            .debug_selector(|| BODY_SELECTOR.to_owned())
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(layout::SECTIONS_GAP))
            .pt(px(settings_header::BODY_PADDING_TOP))
            .pb(px(layout::PAGE_PADDING_BOTTOM))
            .pl(px(columns.sections_left))
            .pr(px(columns.sections_right))
            // The navigation follows the scroll position.
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .children(sections)
            // After the sections: `active_section` and `navigate` find a section by
            // its place among the scroller's children.
            .child(self.scroll_bar.element(&self.scroll));

        let nav = self.nav(&i18n, theme, window, cx);
        let mut dialogs: Vec<AnyElement> = self.dialogs(&i18n, theme, cx).into();
        // The resolver before the delete confirmation that lies over it.
        dialogs.push(self.duplicate_resolver_dialog(&i18n, theme, window, cx));
        dialogs.push(self.duplicate_delete_dialog(&i18n, theme, cx));
        dialogs.push(self.import_overwrite_dialog(&i18n, theme, cx));
        div()
            .key_context(KeyContext::Settings.name())
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            // Before the sections, as in the page's DOM: the tab order is the order the
            // elements are drawn in, header, navigation links, section controls. The
            // navigation is positioned on its own and nothing of the sections reaches
            // it, so the order changes no pixel.
            .child(nav)
            .child(body)
            // In a box of no size: the dialogs draw themselves over the window.
            .child(div().absolute().size_0().children(dialogs))
    }
}
