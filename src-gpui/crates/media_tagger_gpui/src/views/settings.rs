//! The settings Split-Pane (`docs/design/layouts.md` §3, ADR 0086): a full-height
//! 232 px left navigation rail (Back to library + 3 groups: General, Library, System)
//! beside a fluid scrollable right canvas (`max-width: 740px`) with top-right window
//! controls overlay and `110ms` page-switch cross-reveal (`Busy::UiTransition`, `0ms`
//! under reduced motion).
//!
//! Sub-modules:
//! - [`import_export`]: Metadata (ZIP/CSV) and Full database backup sections + overwrite modal.
//! - [`duplicates`]: Duplicate manager page, `780px` Resolver modal, and delete confirmation.
//! - [`tags`]: Tags & Categories page (`740px` canvas, 1 Primary CTA) and compact `460px`
//!   Basic + Advanced Tag Editor modal with anchored `260px` delete popover.
//!
//! The page is a non-modal layer of the layer stack while it is shown, so Escape closes it;
//! the shell registers and releases that layer, because it outlives the page and knows
//! where the focus goes back to.
//!
//! Everything that must outlive the page (the operations, their statuses, the
//! confirmations, the video tools, and the active page `AppRuntime::settings_page`) lives
//! in the runtime's settings model; the view keeps only per-opening UI state (scroll
//! positions, root expansion, legal disclosure states, link opening fallback, page
//! transition state, and the duplicate resolver's form).

use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::{
    actions, canvas, div, point, prelude::*, px, relative, AnyElement, App, Context, Entity,
    FocusHandle, Focusable as _, KeyBinding, Role, ScrollHandle, SharedString, Subscription, Task,
    Toggled, Window,
};
use media_tagger_client::{
    controls::{
        BadgeTone, ButtonSize, ButtonVariant, FocusRing, ProgressValue, SpinnerSize,
        TooltipContent, TooltipPlacement,
    },
    i18n::{I18n, Language, Params},
    icons::IconName,
    overlay::{ModalSize, ModalSnapshot},
    prefs::MotionPreference,
    probe::Busy,
    runtime::RuntimeInput,
    settings::{
        about::{self, AboutLink, LegalText},
        layout,
        progress::progress_label,
        scan::{expand_toggle_key, has_expand_toggle, video_tool_line, visible_roots},
        status::progress_bar,
        OperationSection, SectionStatus, SettingsCommand, SettingsGroup, SettingsSection,
    },
    shell::PRODUCT_NAME,
    shortcuts::KeyContext,
    theme::{Palette, TextStep, Theme, ThemeName, MOTION, RADII, TYPOGRAPHY},
    tutorial::TutorialInput,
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
        alert::Alert,
        badge::Badge,
        button::Button,
        disclosure::{Disclosure, DisclosureState},
        empty_state::EmptyState,
        fonts,
        icon::Icon,
        layers,
        logo::logo,
        modal::{self, Modal, ModalEvent, ModalState},
        motion,
        progress::ProgressBar,
        scrollbar::{OverlayScrollbar, ScrollArea},
        segmented::{SegmentedControl, SegmentedEvent, SegmentedOption},
        spinner::Spinner,
        switch::Switch,
        text_input::TextInput,
        theme::{self, color, focus_ring, weight, RingBorder},
        tooltip::TooltipExt,
        window_frame,
    },
};

mod duplicates;
mod import_export;
mod tags;

pub use duplicates::{
    asset_control_id, group_ready_selector, group_selector, rename_outline_selector, AssetControl,
    DUPLICATES_LAST_RESULT_SELECTOR, DUPLICATES_LOADER_SELECTOR, DUPLICATES_SECTION_SELECTOR,
    DUPLICATE_DELETE_CANCEL_ID, DUPLICATE_DELETE_CONFIRM_ID, OPEN_DUPLICATES_RESOLVER_ID,
    RESOLVER_CLOSE_ID, RESOLVER_DISCARD_ID, RESOLVER_EMPTY_SELECTOR, RESOLVER_HINT_SELECTOR,
    RESOLVER_LIST_SELECTOR, RESOLVER_LOADER_SELECTOR, RESOLVER_RESCAN_ID, RESOLVER_SAVE_ID,
    RESOLVER_SUMMARY_SELECTOR, START_DUPLICATES_ID,
};
pub use import_export::{
    EXPORT_CSV_ID, EXPORT_DB_BUNDLE_ID, IMPORT_CSV_ID, IMPORT_DB_BUNDLE_ID,
    IMPORT_EXPORT_LOADER_SELECTOR, IMPORT_EXPORT_SECTION_SELECTOR, IMPORT_OVERWRITE_CANCEL_ID,
    IMPORT_OVERWRITE_CONFIRM_ID,
};
pub use tags::{
    category_choice_id, category_control_id, category_filter_id, member_id, row_edit_id,
    row_gallery_id, row_id, CategoryControl, ADD_CATEGORY_ID, CATEGORIES_CARD_SELECTOR,
    CATEGORIES_ERROR_SELECTOR, CATEGORIES_LOADER_SELECTOR, CATEGORIES_NOTICE_SELECTOR,
    CATEGORIES_RETRY_ID, CATEGORY_COLORS_DRAWER_SELECTOR, CATEGORY_DELETE_CANCEL_ID,
    CATEGORY_DELETE_CONFIRM_ID, CATEGORY_FILTER_SELECTOR, EDITOR_ADVANCED_PANEL_SELECTOR,
    EDITOR_ADVANCED_SUMMARY_SELECTOR, EDITOR_ADVANCED_TRIGGER_ID, EDITOR_BACKGROUND_COLOR_SELECTOR,
    EDITOR_BASIC_RESET_COLOR_ID, EDITOR_BODY_ID, EDITOR_CATEGORY_SELECTOR, EDITOR_CLOSE_ID,
    EDITOR_CLOSE_X_ID, EDITOR_COLOR_DEFAULT_ID, EDITOR_DELETE_ID, EDITOR_DIALOG_ID,
    EDITOR_ICON_CHOOSE_ID, EDITOR_ICON_PASTE_KBD_ID, EDITOR_ICON_PREVIEW_SELECTOR,
    EDITOR_ICON_REMOVE_ID, EDITOR_LIVE_CHIP_PULSE_SELECTOR, EDITOR_LIVE_CHIP_SELECTOR,
    EDITOR_LOADER_SELECTOR, EDITOR_MEDIA_COUNT_SELECTOR, EDITOR_MEMBERS_LABEL_ID,
    EDITOR_MEMBERS_MORE_SELECTOR, EDITOR_MEMBERS_SELECTOR, EDITOR_META_TAGS_SELECTOR,
    EDITOR_NAME_ID, EDITOR_NOTICE_SELECTOR, EDITOR_OPERATION_SELECTOR, EDITOR_RENAME_ID,
    EDITOR_SHOW_ID, EDITOR_SLOT_SELECTOR, EDITOR_TEXT_COLOR_SELECTOR, FILTER_BAR_SELECTOR,
    FILTER_CLEAR_ID, FILTER_FIELD_ID, LIST_CLEAR_FILTERS_ID, LIST_EMPTY_SELECTOR,
    LIST_ERROR_SELECTOR, LIST_LOADER_SELECTOR, LIST_NOTICE_SELECTOR, LIST_RETRY_ID, LIST_SELECTOR,
    MAINTENANCE_NOTICE_SELECTOR, MERGE_CANCEL_ID, MERGE_CONFIRM_ID, MERGE_MESSAGE_SELECTOR,
    NEW_CATEGORY_FIELD_ID, NEW_TAG_FIELD_ID, NEW_TAG_ID, TABLE_HEADER_SELECTOR, TABLE_SELECTOR,
    TAGS_CARD_SELECTOR, TAGS_SECTION_SELECTOR, TAGS_STATUS_SELECTOR, TAG_DELETE_CANCEL_ID,
    TAG_DELETE_CONFIRM_ID, TAG_DELETE_MESSAGE_SELECTOR, TAG_DELETE_POPOVER_SELECTOR,
    TAG_DELETE_SCRIM_SELECTOR, TOTAL_BADGE_SELECTOR,
};

/// Element id of the Back to library button.
pub const BACK_ID: &str = "settings-back";
/// Debug selectors (`VisualTestContext::debug_bounds`).
pub const SIDEBAR_SELECTOR: &str = "settings-sidebar";
pub const TOPBAR_SELECTOR: &str = "settings-topbar";
pub const BODY_SELECTOR: &str = "settings-body";
pub const NAV_SELECTOR: &str = "settings-nav";
pub const MOTION_CONTROL_SELECTOR: &str = "settings-motion-control";
pub const LANGUAGE_GRID_SELECTOR: &str = "settings-language-grid";
/// The focus ring of the section the keyboard moved the focus to.
pub const SECTION_FOCUS_RING_SELECTOR: &str = "settings-section-focus-ring";
/// The scan section (`data-testid="scan-settings-section"`).
pub const SCAN_SECTION_SELECTOR: &str = "scan-settings-section";
pub const SCAN_EMPTY_SELECTOR: &str = "scan-settings-empty";
pub const SCAN_LOADER_SELECTOR: &str = "scan-section-loader";
pub const DANGER_LOADER_SELECTOR: &str = "danger-section-loader";
pub const VIDEO_TOOLS_SELECTOR: &str = "video-tool-status";
/// Element ids of the actions.
pub const CHOOSE_FOLDER_ID: &str = "settings-choose-folder";
pub const RESCAN_ALL_ID: &str = "settings-rescan-all";
pub const RENDER_ALL_ID: &str = "settings-render-all-thumbnails";
pub const RENDER_FAILED_ID: &str = "settings-render-failed-thumbnails";
pub const RERENDER_ID: &str = "settings-rerender-animated-thumbnails";
pub const RERENDER_CONFIRM_ID: &str = "settings-rerender-animated-confirm";
pub const RERENDER_CANCEL_ID: &str = "settings-rerender-animated-cancel";
pub const STOP_RENDER_ID: &str = "settings-stop-thumbnail-render";
pub const EXPAND_ROOTS_ID: &str = "settings-roots-expand";

/// Debug selector of the About page's brand logo, by the palette it is drawn in.
pub fn about_logo_selector(palette: Palette) -> String {
    format!("settings-about-logo-{}", palette.css_name())
}

/// Debug selector of a navigation group heading (`general`, `library`, `system`).
pub fn nav_group_selector(group: SettingsGroup) -> &'static str {
    match group {
        SettingsGroup::General => "settings-nav-group-general",
        SettingsGroup::Library => "settings-nav-group-library",
        SettingsGroup::System => "settings-nav-group-system",
    }
}

/// The path of the scan root in row `index` of the list; its tooltip is the whole path.
pub fn root_path_selector(index: usize) -> String {
    format!("settings-root-path-{index}")
}

/// The address of an About link that could not be opened, with its message (`role="alert"`).
pub const ABOUT_OPEN_ERROR_SELECTOR: &str = "settings-about-open-error";
/// Element id and debug selector of the "Replay tutorial" button in Settings → About.
pub const REPLAY_TUTORIAL_ID: &str = "settings-about-replay-tutorial";
pub const CLEAR_LIBRARY_ID: &str = "settings-clear-library";
pub const REMOVE_CONFIRM_ID: &str = "settings-remove-root-confirm";
pub const REMOVE_CANCEL_ID: &str = "settings-remove-root-cancel";
pub const CLEAR_CONFIRM_ID: &str = "settings-clear-confirm";
pub const CLEAR_CANCEL_ID: &str = "settings-clear-cancel";

/// The key contexts of the theme radio group, palette radio group, and language grid.
pub const THEME_KEY_CONTEXT: &str = "SettingsThemeChoice";
pub const PALETTE_KEY_CONTEXT: &str = "SettingsPaletteChoice";
pub const LANGUAGE_KEY_CONTEXT: &str = "SettingsLanguageGrid";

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
        /// Right on the language grid: next language (wrapping).
        NextLanguage,
        /// Left on the language grid: previous language (wrapping).
        PreviousLanguage,
        /// Down on the language grid: same column in next row (or last cell).
        NextLanguageRow,
        /// Up on the language grid: same column in previous row (or first cell).
        PreviousLanguageRow,
        /// Home on the language grid: first language.
        FirstLanguage,
        /// End on the language grid: last language.
        LastLanguage,
    ]
);

/// The keyboard bindings of the theme cards, palette cards, and 2-column language grid.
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
        KeyBinding::new("right", NextLanguage, language),
        KeyBinding::new("left", PreviousLanguage, language),
        KeyBinding::new("down", NextLanguageRow, language),
        KeyBinding::new("up", PreviousLanguageRow, language),
        KeyBinding::new("home", FirstLanguage, language),
        KeyBinding::new("end", LastLanguage, language),
    ]
}

/// Binds the page's keys and those of the tags page's edit modal. Part of `views::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
    cx.bind_keys(tags::key_bindings());
}

/// The theme cards in page order.
const THEME_CHOICES: [ThemeName; 2] = [ThemeName::Light, ThemeName::Dark];

/// The spinner of a navigation link whose page has an operation running.
pub fn nav_busy_selector(section: SettingsSection) -> String {
    format!("settings-nav-busy-{}", section.id())
}

/// The element id of a page (`settings-<id>`).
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
/// Element id of a theme card, of a palette card, and of a language grid cell.
pub fn theme_choice_id(theme: ThemeName) -> SharedString {
    format!("settings-theme-{}", theme.css_name()).into()
}
pub fn palette_choice_id(palette: Palette) -> SharedString {
    format!("settings-palette-{}", palette.css_name()).into()
}
pub fn language_option_id(language: Language) -> SharedString {
    format!("settings-language-{}", language.code()).into()
}
/// Debug selector of the active check mark inside a language grid cell.
pub fn language_check_selector(language: Language) -> String {
    format!("settings-language-{}-check", language.code())
}
/// Element id of a link button and of a legal disclosure trigger.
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
pub fn legal_text_selector(text: LegalText) -> String {
    format!("{}-text", legal_summary_id(text))
}

fn motion_options(i18n: &I18n<'_>) -> Vec<SegmentedOption> {
    MotionPreference::ALL
        .into_iter()
        .map(|pref| {
            let key = match pref {
                MotionPreference::System => "settings.appearance.motion.system",
                MotionPreference::Reduce => "settings.appearance.motion.reduce",
                MotionPreference::Full => "settings.appearance.motion.full",
            };
            SegmentedOption::new(pref.css_name(), i18n.t(key))
                .target(format!("settings-motion-{}", pref.css_name()))
        })
        .collect()
}

pub struct SettingsView {
    runtime: Entity<Runtime>,
    drag: Rc<Cell<DragSurface>>,
    nav_scroll: ScrollHandle,
    nav_scroll_bar: OverlayScrollbar,
    scroll: ScrollHandle,
    /// The overlay bar of the right canvas scroller.
    scroll_bar: OverlayScrollbar,
    roots_expanded: bool,
    /// Expand/collapse height transition for scan roots beyond `COLLAPSED_ROOTS`.
    roots_disclosure: Entity<DisclosureState>,
    /// Last page seen by the view, for scroll-to-top and `110ms` page cross-reveal.
    last_page: SettingsSection,
    page_transition_generation: u64,
    page_transition_started: Option<Instant>,
    page_transition_timer: Option<Task<()>>,
    /// Motion preference segmented control (`System | Reduce | Full`).
    motion_control: Entity<SegmentedControl>,
    /// Shared `DisclosureState` entities for the two About legal sections.
    legal_disclosure: [Entity<DisclosureState>; 2],
    /// The scroll state of each unfolded legal text.
    legal_scroll: [ScrollArea; 2],
    /// The link of the About section that is being opened, and the address of one
    /// that could not be.
    link_opening: about::LinkOpening,
    /// The read-only field that shows that address.
    link_address: Entity<TextInput>,
    /// The link whose button had the focus when it was asked for.
    link_focus_return: Option<AboutLink>,
    /// The page shown: focusable, not a tab stop (`tabindex="-1"`).
    page_focus: FocusHandle,
    /// Tab stops of the page's own controls: navigation links, theme cards, palette cards,
    /// language grid radio group, and About link buttons.
    nav_focus: [FocusHandle; SettingsSection::ALL.len()],
    theme_focus: [FocusHandle; 2],
    palette_focus: [FocusHandle; Palette::ALL.len()],
    language_focus: [FocusHandle; Language::ALL.len()],
    about_link_focus: [FocusHandle; 2],
    remove_modal: Entity<ModalState>,
    clear_modal: Entity<ModalState>,
    /// The confirmation of "Render video and GIF thumbnails again".
    rerender_modal: Entity<ModalState>,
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
    /// The tags page: its fields, list, modal and pickers.
    tags: tags::TagsState,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(runtime: Entity<Runtime>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page_focus = cx.focus_handle();
        let remove_modal = cx.new(ModalState::new);
        let clear_modal = cx.new(ModalState::new);
        let rerender_modal = cx.new(ModalState::new);
        let resolver_modal = cx.new(|cx| {
            let mut modal = ModalState::new(cx);
            modal.set_restore_focus(Some(page_focus.clone()));
            modal
        });
        let duplicate_delete_modal = cx.new(ModalState::new);
        let import_overwrite_modal = cx.new(ModalState::new);
        let thumbnails = runtime.read(cx).thumbnails().clone();
        let initial_page = runtime.read(cx).model().settings_page();
        let initial_motion = runtime.read(cx).model().motion();
        let initial_i18n = runtime.read(cx).i18n();
        let motion_control = cx.new(|cx| {
            SegmentedControl::new(
                initial_i18n.t("settings.appearance.motion.ariaLabel"),
                motion_options(&initial_i18n),
                Some(SharedString::from(initial_motion.css_name())),
                cx,
            )
        });
        let roots_disclosure = cx.new(|cx| DisclosureState::new(false, cx));
        let legal_disclosure = [
            cx.new(|cx| DisclosureState::new(false, cx)),
            cx.new(|cx| DisclosureState::new(false, cx)),
        ];
        let link_address = cx.new(|cx| {
            let mut input = TextInput::themed(window, cx);
            input.set_read_only(true, cx);
            input
        });
        let (tags, tag_subscriptions) = tags::TagsState::new(&runtime, window, cx);
        let mut subscriptions = vec![
            // A preview of the resolver arrived.
            cx.observe(&thumbnails, |_, _, cx| cx.notify()),
            cx.observe(&legal_disclosure[0], |_, _, cx| cx.notify()),
            cx.observe(&legal_disclosure[1], |_, _, cx| cx.notify()),
            cx.subscribe_in(&motion_control, window, |view, _, event, _, cx| {
                let SegmentedEvent::Change(value) = event;
                if let Some(pref) = MotionPreference::from_css_name(value.as_ref()) {
                    view.runtime.update(cx, |runtime, cx| {
                        runtime.send(RuntimeInput::SetMotionPreference(pref), cx)
                    });
                }
            }),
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
            cx.observe(&roots_disclosure, |_, _, cx| cx.notify()),
            cx.observe_in(&runtime, window, |view, _, window, cx| {
                view.sync(window, cx)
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
            cx.subscribe_in(&rerender_modal, window, |view, _, event, _, cx| {
                if *event == ModalEvent::Dismiss {
                    view.command(SettingsCommand::CancelRerenderVideoThumbnails, cx);
                }
            }),
        ];
        subscriptions.extend(tag_subscriptions);
        // A page that goes away with the resolver or tag delete popover open releases
        // its previews and layers cleanly.
        cx.on_release(|view: &mut Self, cx| {
            duplicates::forget_previews(view, cx);
            tags::cleanup_layers(view, cx);
        })
        .detach();
        let mut view = Self {
            runtime,
            drag: Rc::default(),
            nav_scroll: ScrollHandle::new(),
            nav_scroll_bar: OverlayScrollbar::new(),
            scroll: ScrollHandle::new(),
            scroll_bar: OverlayScrollbar::new(),
            roots_expanded: false,
            roots_disclosure,
            last_page: initial_page,
            page_transition_generation: 0,
            page_transition_started: None,
            page_transition_timer: None,
            motion_control,
            legal_disclosure,
            legal_scroll: Default::default(),
            link_opening: about::LinkOpening::new(),
            link_address,
            link_focus_return: None,
            page_focus,
            nav_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            theme_focus: std::array::from_fn(|_| cx.focus_handle()),
            palette_focus: std::array::from_fn(|_| cx.focus_handle()),
            language_focus: std::array::from_fn(|_| cx.focus_handle()),
            about_link_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            remove_modal,
            clear_modal,
            rerender_modal,
            remove_snapshot: ModalSnapshot::new(),
            resolver_modal,
            duplicate_delete_modal,
            import_overwrite_modal,
            delete_snapshot: ModalSnapshot::new(),
            resolver: duplicates::ResolverState::new(),
            thumbnails,
            tags,
            _subscriptions: subscriptions,
        };
        view.sync(window, cx);
        view
    }

    /// Whether the scan section is to be highlighted (opened by "Add first folder").
    pub fn highlights_scan(&self, cx: &App) -> bool {
        self.runtime.read(cx).model().highlight_scan()
    }

    /// The scroll handle of the right canvas body.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// The overlay bar of the right canvas scroller.
    pub fn scrollbar(&self) -> &OverlayScrollbar {
        &self.scroll_bar
    }

    /// Whether a `110ms` page-switch cross-reveal is currently in progress.
    pub fn page_transition_active(&self) -> bool {
        self.page_transition_started.is_some()
    }

    /// The Motion preference segmented control on the Appearance page.
    pub fn motion_control(&self) -> &Entity<SegmentedControl> {
        &self.motion_control
    }

    /// The scroll state of an unfolded legal text, with its bar.
    pub fn legal_scroll(&self, text: LegalText) -> &ScrollArea {
        &self.legal_scroll[text as usize]
    }

    /// The shared `DisclosureState` of a legal text on the About page.
    pub fn legal_disclosure(&self, text: LegalText) -> &Entity<DisclosureState> {
        &self.legal_disclosure[text as usize]
    }

    /// The shared `DisclosureState` driving the extra scan-roots drawer on the Scan page.
    pub fn roots_disclosure(&self) -> &Entity<DisclosureState> {
        &self.roots_disclosure
    }

    /// The remove confirmation's dialog.
    pub fn remove_modal(&self) -> &Entity<ModalState> {
        &self.remove_modal
    }

    /// The clear confirmation's dialog.
    pub fn clear_modal(&self) -> &Entity<ModalState> {
        &self.clear_modal
    }

    /// The confirmation of "Render video and GIF thumbnails again".
    pub fn rerender_modal(&self) -> &Entity<ModalState> {
        &self.rerender_modal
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

    /// The focus handle of a navigation link.
    pub fn nav_focus(&self, section: SettingsSection) -> &FocusHandle {
        &self.nav_focus[section.index()]
    }

    /// The focus handle of the page shown: where the focus goes when a navigation link
    /// is activated.
    pub fn page_focus(&self) -> &FocusHandle {
        &self.page_focus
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

    /// The focus handle of a language cell in the 2-column grid.
    pub fn language_focus(&self, language: Language) -> &FocusHandle {
        &self.language_focus[language_index(language)]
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

    /// The focus handle of a legal disclosure trigger.
    pub fn legal_focus(&self, text: LegalText, cx: &App) -> FocusHandle {
        self.legal_disclosure[text as usize]
            .read(cx)
            .focus_handle(cx)
    }

    /// Whether a legal text disclosure is expanded.
    pub fn legal_open(&self, text: LegalText, cx: &App) -> bool {
        self.legal_disclosure[text as usize].read(cx).is_open()
    }

    /// Whether the root list shows every root.
    pub fn roots_expanded(&self) -> bool {
        self.roots_expanded
    }

    /// The page shown, which the navigation marks: the runtime's, so the settings open
    /// where they were left.
    pub fn page(&self, cx: &App) -> SettingsSection {
        self.runtime.read(cx).model().settings_page()
    }

    /// A navigation link activated by pointer or by keyboard: its page is shown from
    /// its top, and the focus moves to the page, so the next Tab reaches its first
    /// control.
    pub fn activate_section(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_page(section, cx);
        window.focus(&self.page_focus, cx);
    }

    /// Shows `section`'s page from its top; the page shown already stays where it is.
    pub fn show_page(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        if self.page(cx) != section {
            self.runtime.update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::ShowSettingsPage(section), cx)
            });
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    fn start_page_transition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if motion::effective_reduce_motion(cx) {
            self.page_transition_started = None;
            self.page_transition_timer = None;
            return;
        }
        self.page_transition_generation = self.page_transition_generation.wrapping_add(1);
        let generation = self.page_transition_generation;
        let duration = layout::PAGE_TRANSITION_DURATION;
        self.page_transition_started = Some(cx.background_executor().now());
        hooks::busy_for(Busy::UiTransition, duration);
        self.page_transition_timer = Some(cx.spawn_in(window, async move |view, cx| {
            cx.background_executor().timer(duration).await;
            view.update_in(cx, |view, window, cx| {
                if view.page_transition_generation == generation {
                    view.page_transition_started = None;
                    view.page_transition_timer = None;
                    cx.notify();
                    window.refresh();
                }
            })
            .ok();
        }));
    }

    /// Evaluates the current `(opacity, offset_y)` of the `110ms` page cross-reveal and
    /// schedules the next frame only while active (zero frames at rest).
    fn sample_page_transition(&mut self, window: &mut Window, cx: &App) -> (f32, f32) {
        let Some(started) = self.page_transition_started else {
            return (1.0, 0.0);
        };
        if motion::effective_reduce_motion(cx) {
            self.page_transition_started = None;
            self.page_transition_timer = None;
            return (1.0, 0.0);
        }
        let elapsed = cx
            .background_executor()
            .now()
            .saturating_duration_since(started);
        let total = layout::PAGE_TRANSITION_DURATION;
        if elapsed >= total {
            self.page_transition_started = None;
            return (1.0, 0.0);
        }
        let raw = (elapsed.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0);
        let eased = MOTION.easings.out.sample(raw);
        let opacity = layout::PAGE_TRANSITION_START_OPACITY
            + (1.0 - layout::PAGE_TRANSITION_START_OPACITY) * eased;
        let offset_y = layout::PAGE_TRANSITION_OFFSET_Y * (1.0 - eased);
        window.request_animation_frame();
        (opacity, offset_y)
    }

    /// A click on a link of the About section: the installed opener is asked on a
    /// background thread, both buttons are disabled until it answers, and a link it
    /// could not open leaves its address in the section.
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

    /// Follows the model's page, motion preference, confirmations, and resolver with the
    /// view's entities.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_resolver_form(cx);
        self.sync_tags(window, cx);
        self.sync_link_address(cx);

        let (page, motion_pref, i18n) = {
            let rt = self.runtime.read(cx);
            (rt.model().settings_page(), rt.model().motion(), rt.i18n())
        };
        if page != self.last_page {
            self.last_page = page;
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.start_page_transition(window, cx);
        }

        let options = motion_options(&i18n);
        let motion_label = i18n.t("settings.appearance.motion.ariaLabel");
        self.motion_control.update(cx, |control, cx| {
            if control.options() != options.as_slice() {
                control.set_options(options, cx);
                control.set_label(motion_label, cx);
            }
            control.set_value(Some(SharedString::from(motion_pref.css_name())), cx);
        });

        let settings = self.runtime.read(cx).model().settings();
        let locked = settings.is_locked();
        let remove_open = settings.remove_root_confirm().is_some();
        let clear_open = settings.clear_confirm_open();
        let rerender_open = settings.rerender_confirm_open();
        let resolver_open = settings.duplicate_dialog_open();
        let delete_open = settings.pending_duplicate_delete().is_some();
        let overwrite_open = settings.pending_import_db_source().is_some();
        // The resolver before the confirmation that lies over it.
        for (modal, open) in [
            (self.remove_modal.clone(), remove_open),
            (self.clear_modal.clone(), clear_open),
            (self.rerender_modal.clone(), rerender_open),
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

    fn step_language(
        &mut self,
        target: impl FnOnce(usize, usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.runtime.read(cx).model().language();
        let from = self
            .language_focus
            .iter()
            .position(|handle| handle.is_focused(window))
            .unwrap_or_else(|| language_index(current));
        let count = Language::ALL.len();
        let next = target(from, count).min(count - 1);
        window.focus(&self.language_focus[next], cx);
        let choice = Language::ALL[next];
        if choice != current {
            self.choose_language(choice, cx);
        }
        cx.notify();
    }

    fn choose_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::SetLanguage(language), cx)
        });
    }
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

/// A text in the size and line height of `step`.
fn text_step(step: TextStep) -> gpui::Div {
    div()
        .text_size(px(step.size))
        .line_height(px(step.line_height_px()))
}

/// Page header: `page_title` (`20/26 600`) + `body_sm` description on the left, optional
/// single Primary CTA on the right.
fn page_head(
    theme: Theme,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    action: Option<AnyElement>,
) -> gpui::Div {
    let roles = &theme.tokens().roles;
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(16.0))
        .mb(px(layout::group_card::PAGE_HEAD_GAP))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(
                    text_step(layout::group_card::PAGE_TITLE)
                        .font_family(fonts::SANS)
                        .font_weight(weight(TYPOGRAPHY.heading_weight))
                        .text_color(color(roles.text_primary))
                        .child(title.into()),
                )
                .child(
                    text_step(layout::group_card::PAGE_DESCRIPTION)
                        .mt(px(4.0))
                        .text_color(color(roles.text_secondary))
                        .child(subtitle.into()),
                ),
        )
        .when_some(action, |head, action| {
            head.child(div().flex_none().child(action))
        })
}

/// Uppercase section block (`label_xs`, `text_muted`) with optional right-aligned badges/meta.
fn section_block(
    theme: Theme,
    title: impl Into<SharedString>,
    right: Option<AnyElement>,
    body: AnyElement,
) -> gpui::Div {
    let roles = &theme.tokens().roles;
    div()
        .flex()
        .flex_col()
        .mb(px(layout::group_card::SECTION_GAP))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .mb(px(layout::group_card::SECTION_HEAD_GAP))
                .child(
                    text_step(layout::group_card::SECTION_TITLE)
                        .font_family(fonts::SANS)
                        .font_weight(weight(TYPOGRAPHY.weight_semibold))
                        .text_color(color(roles.text_muted))
                        .child(title.into().to_uppercase()),
                )
                .children(right),
        )
        .child(body)
}

/// Precision Studio grouped card (`.group-card`): `bg_surface`, `1px border_subtle`,
/// `RADII.md (8px)`.
fn group_card(theme: Theme) -> gpui::Div {
    let tokens = theme.tokens();
    div()
        .flex()
        .flex_col()
        .rounded(px(layout::group_card::RADIUS))
        .border_1()
        .border_color(color(tokens.roles.border_subtle))
        .bg(color(layout::card_fill(tokens)))
        .overflow_hidden()
}

/// One row inside [`group_card`]: `1px` top hairline after the first row, explicit
/// `rounded_t`/`rounded_b(RADII.md)` on outer rows so GPUI's rectangular `overflow_hidden`
/// never clips corners square.
fn group_row(theme: Theme, first: bool, last: bool) -> gpui::Div {
    let roles = &theme.tokens().roles;
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(layout::group_card::ROW_GAP))
        .min_h(px(layout::group_card::ROW_MIN_HEIGHT))
        .px(px(layout::group_card::ROW_PADDING_X))
        .py(px(layout::group_card::ROW_PADDING_Y))
        .when(!first, |row| {
            row.border_t_1().border_color(color(roles.border_subtle))
        })
        .when(first, |row| row.rounded_t(px(layout::group_card::RADIUS)))
        .when(last, |row| row.rounded_b(px(layout::group_card::RADIUS)))
}

/// Title + 1-line description column on the left side of a [`group_row`].
fn row_label(theme: Theme, title: String, desc: String) -> gpui::Div {
    let roles = &theme.tokens().roles;
    div()
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            text_step(layout::group_card::ROW_TITLE)
                .font_weight(weight(TYPOGRAPHY.weight_medium))
                .text_color(color(roles.text_primary))
                .child(title),
        )
        .child(
            text_step(layout::group_card::ROW_DESCRIPTION)
                .text_color(color(roles.text_secondary))
                .child(desc),
        )
}

/// Nested row helper used by `duplicates.rs` (`RESOLVER_EMPTY_SELECTOR`).
fn row(theme: Theme) -> gpui::Div {
    let tokens = theme.tokens();
    div()
        .rounded(px(layout::group_card::RADIUS))
        .border_1()
        .border_color(color(tokens.roles.border_subtle))
        .bg(color(layout::row_fill(tokens)))
}

/// A paragraph of a confirmation modal: `body_sm` in `text_secondary`.
fn confirm_text(theme: Theme, text: String) -> gpui::Div {
    text_step(layout::confirm::DESCRIPTION)
        .text_color(color(theme.tokens().roles.text_secondary))
        .child(text)
}

/// Inline operation status card: spinner while running, translated status line, and `4px`
/// progress bar while progress is known. Collapses to zero height when idle and blank.
fn status_block(
    id: &'static str,
    selector: &'static str,
    status: &SectionStatus,
    i18n: &I18n<'_>,
    theme: Theme,
) -> gpui::Div {
    let roles = &theme.tokens().roles;
    let muted = color(roles.text_secondary);
    let text = status.message.resolve(i18n);
    if !status.loading && text.is_empty() && status.progress.is_none() {
        return div();
    }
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
    } else {
        line.child(text).into_any_element()
    };
    div()
        .mt(px(layout::status::MARGIN_TOP))
        .px(px(layout::status::PADDING_X))
        .py(px(layout::status::PADDING_Y))
        .rounded(px(layout::status::RADIUS))
        .border_1()
        .border_color(color(roles.border_subtle))
        .bg(color(roles.bg_surface))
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

    /// Split-Pane navigation rail: `232px` on desktop (`>= 768px`), compressed `184px` on
    /// narrow (`640..768px`), and a compact full-width top navigation strip below `640px`.
    fn sidebar(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        compact: bool,
        narrow: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let shape = window_frame::shape(window, cx);
        let runtime = self.runtime.downgrade();
        let back_label = SharedString::from(i18n.t("tooltips.backToLibrary"));
        let back_topbar = drag_surface(
            div()
                .flex_none()
                .h(px(layout::nav::TOPBAR_HEIGHT))
                .pl(px(layout::nav::TOPBAR_PADDING_X))
                .pr(px(if compact {
                    116.0
                } else {
                    layout::nav::TOPBAR_PADDING_X
                }))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(color(roles.border_subtle))
                .when(shape.is_rounded(), |bar| {
                    let bar = bar.rounded_tl(px(shape.radius));
                    if compact {
                        bar.rounded_tr(px(shape.radius))
                    } else {
                        bar
                    }
                }),
            &self.drag,
        )
        .child(
            no_drag(div().id("settings-back-slot").flex_none()).child(
                Button::new(BACK_ID, back_label.clone())
                    .debug_selector(BACK_ID)
                    .variant(ButtonVariant::Ghost)
                    .button_size(ButtonSize::Sm)
                    .height(layout::nav::BACK_HEIGHT)
                    .leading_icon(IconName::ArrowLeft, layout::nav::BACK_ICON_SIZE)
                    .gap(layout::nav::BACK_GAP)
                    .tooltip_content(TooltipContent::with_shortcut(back_label.as_ref(), "Esc"))
                    .tooltip_placement(TooltipPlacement::Right)
                    .aria_label(back_label)
                    .on_click(move |_, _, cx| {
                        runtime::send(&runtime, RuntimeInput::CloseSettings, cx)
                    }),
            ),
        );

        let active = self.page(cx);
        let settings = self.runtime.read(cx).model().settings();
        let busy = SettingsSection::ALL.map(|section| settings.page_busy(section));
        let keyboard = focus_visible::is_visible(window, cx);

        let mut nav_items: Vec<AnyElement> = Vec::new();
        for (group_index, group) in SettingsGroup::ALL.into_iter().enumerate() {
            if !compact {
                let top_pad = if group_index == 0 {
                    layout::nav::GROUP_LABEL_TOP_FIRST
                } else {
                    layout::nav::GROUP_LABEL_TOP
                };
                nav_items.push(
                    text_step(layout::nav::GROUP_LABEL)
                        .debug_selector(move || nav_group_selector(group).to_owned())
                        .pt(px(top_pad))
                        .pb(px(layout::nav::GROUP_LABEL_BOTTOM))
                        .px(px(layout::nav::GROUP_LABEL_PADDING_X))
                        .font_weight(weight(TYPOGRAPHY.weight_semibold))
                        .text_color(color(roles.text_muted))
                        .child(i18n.t(group.label_key()).to_uppercase())
                        .into_any_element(),
                );
            }
            for &section in group.sections() {
                let current = section == active;
                let label = i18n.t(section.label_key());
                let is_busy = busy[section.index()] && !current;
                let danger = section == SettingsSection::Danger;
                let handle = &self.nav_focus[section.index()];
                let focus_visible = keyboard && handle.is_focused(window);
                let icon_color = if danger {
                    roles.danger
                } else if current {
                    roles.text_primary
                } else {
                    roles.text_secondary
                };
                let bar_color = if danger {
                    roles.danger_solid
                } else {
                    roles.accent
                };
                let nav_hover_group = SharedString::from(format!("settings-nav-{}", section.id()));
                let mut icon = Icon::new(section.icon())
                    .size(layout::nav::ICON_SIZE)
                    .color(color(icon_color));
                if !current && !danger {
                    icon =
                        icon.group_hover_color(nav_hover_group.clone(), color(roles.text_primary));
                }
                let link =
                    text_step(layout::nav::LINK_TEXT)
                        .id((nav_link_id(section), usize::from(current)))
                        .debug_selector(move || nav_link_id(section).to_string())
                        .role(Role::Link)
                        .track_focus(handle)
                        .relative()
                        .overflow_hidden()
                        .when(!compact, |link| {
                            link.w_full()
                                .h(px(layout::nav::LINK_HEIGHT))
                                .mb(px(layout::nav::GAP))
                        })
                        .when(compact, |link| link.h(px(28.0)))
                        .px(px(layout::nav::LINK_PADDING_X))
                        .flex()
                        .items_center()
                        .gap(px(layout::nav::LINK_GAP))
                        .rounded(px(layout::nav::LINK_RADIUS))
                        .border_1()
                        .font_weight(weight(TYPOGRAPHY.weight_medium))
                        .cursor_pointer()
                        .group(nav_hover_group)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.activate_section(section, window, cx)
                        }))
                        .when(current, |link| {
                            link.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(layout::nav::ACCENT_BAR_INSET_Y))
                                    .bottom(px(layout::nav::ACCENT_BAR_INSET_Y))
                                    .w(px(layout::nav::ACCENT_BAR_WIDTH))
                                    .rounded(px(2.0))
                                    .bg(color(bar_color)),
                            )
                        })
                        .child(icon)
                        .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                        .when(is_busy, |link| {
                            let muted = color(roles.text_secondary);
                            link.aria_label(SharedString::from(i18n.t_with(
                                "settings.page.busy",
                                &Params::new().with("section", &label),
                            )))
                            .child(
                                div()
                                    .id(("settings-nav-busy-slot", section.index()))
                                    .flex_none()
                                    .debug_selector(move || nav_busy_selector(section))
                                    .tooltip_content(
                                        TooltipContent::tier2(
                                            i18n.t("tooltips.operationRunning"),
                                            i18n.t("tooltips.operationRunningHint"),
                                        ),
                                        TooltipPlacement::Right,
                                        cx,
                                    )
                                    .child(
                                        Spinner::new(
                                            ("settings-nav-busy", section.index()),
                                            SpinnerSize::ExtraSmall,
                                        )
                                        .color(muted)
                                        .theme(theme),
                                    ),
                            )
                        })
                        .when(focus_visible, |link| {
                            let ring = FocusRing::base(tokens);
                            link.child(focus_ring(
                                FocusRing {
                                    offset: -ring.width,
                                    ..ring
                                },
                                layout::nav::LINK_RADIUS,
                                RingBorder::all(1.0),
                            ))
                        });
                let link = if current {
                    let active_bg = color(roles.bg_elevated);
                    let active_text = color(if danger {
                        roles.danger
                    } else {
                        roles.text_primary
                    });
                    link.aria_selected(true)
                        .bg(active_bg)
                        .border_color(color(roles.border_subtle))
                        .text_color(active_text)
                        .hover(move |style| style.bg(active_bg).text_color(active_text))
                } else if danger {
                    let hover = color(roles.danger_subtle);
                    link.border_color(gpui::transparent_black())
                        .text_color(color(roles.danger))
                        .hover(move |style| style.bg(hover))
                } else {
                    let hover_bg = color(roles.bg_hover);
                    let hover_text = color(roles.text_primary);
                    link.border_color(gpui::transparent_black())
                        .text_color(color(roles.text_secondary))
                        .hover(move |style| style.bg(hover_bg).text_color(hover_text))
                };
                nav_items.push(
                    hooks::target(Target::SettingsNav(section.id()), link).into_any_element(),
                );
            }
        }

        let nav = div()
            .id(NAV_SELECTOR)
            .debug_selector(|| NAV_SELECTOR.to_owned())
            .aria_label(SharedString::from(i18n.t("workspace.settingsNavigation")))
            .track_scroll(&self.nav_scroll)
            .overflow_y_scroll()
            .when(!compact, |nav| {
                nav.flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .px(px(layout::nav::PADDING_X))
                    .pt(px(layout::nav::PADDING_TOP))
                    .pb(px(layout::nav::PADDING_BOTTOM))
            })
            .when(compact, |nav| {
                nav.max_h(px(104.0))
                    .flex()
                    .flex_wrap()
                    .gap(px(4.0))
                    .px(px(layout::nav::PADDING_X))
                    .py(px(8.0))
            })
            .children(nav_items)
            .child(self.nav_scroll_bar.element(&self.nav_scroll));

        let sidebar_width = if narrow { 184.0 } else { layout::SIDEBAR_WIDTH };
        div()
            .debug_selector(|| SIDEBAR_SELECTOR.to_owned())
            .flex_none()
            .when(!compact, |rail| {
                rail.w(px(sidebar_width))
                    .h_full()
                    .border_r_1()
                    .when(shape.is_rounded(), |rail| {
                        rail.rounded_tl(px(shape.radius))
                            .rounded_bl(px(shape.radius))
                    })
            })
            .when(compact, |rail| {
                rail.w_full().border_b_1().when(shape.is_rounded(), |rail| {
                    rail.rounded_tl(px(shape.radius))
                        .rounded_tr(px(shape.radius))
                })
            })
            .flex()
            .flex_col()
            .bg(color(roles.bg_sidebar))
            .border_color(color(roles.border_subtle))
            .child(back_topbar)
            .child(nav)
            .into_any_element()
    }

    fn scan_section(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let model = self.runtime.read(cx).model();
        let settings = model.settings();
        let locked = settings.is_locked();
        let roots = model.scan_roots();
        let highlighted = model.highlight_scan();

        let choose_cta = hooks::target(
            Target::Button("settings.scan.chooseFolder"),
            Button::new(CHOOSE_FOLDER_ID, i18n.t("settings.scan.chooseFolder"))
                .debug_selector(CHOOSE_FOLDER_ID)
                .variant(ButtonVariant::Primary)
                .button_size(ButtonSize::Sm)
                .leading_icon(IconName::FolderPlus, layout::choose_folder::ICON_SIZE)
                .gap(layout::choose_folder::GAP)
                .disabled(locked)
                .on_click(
                    self.send_on_click(|| RuntimeInput::settings(SettingsCommand::PickFolder)),
                ),
        )
        .into_any_element();

        let expand_toggle = has_expand_toggle(roots);
        let base_roots = visible_roots(roots, false);
        let extra_roots = if roots.len() > base_roots.len() {
            &roots[base_roots.len()..]
        } else {
            &[]
        };
        let (
            extra_present,
            extra_open,
            extra_animating,
            extra_opacity,
            extra_measured,
            extra_panel_focus,
            extra_trigger_focus,
        ) = {
            let state = self.roots_disclosure.read(cx);
            (
                state.is_present(),
                state.is_open(),
                state.is_animating(cx),
                state.opacity(cx),
                state.measured_height(),
                state.panel_focus().clone(),
                state.focus_handle(cx),
            )
        };
        if extra_animating && !extra_roots.is_empty() {
            window.request_animation_frame();
        }
        let row_action = |button: Button| {
            button
                .button_size(ButtonSize::Sm)
                .height(layout::roots::ACTION_HEIGHT)
                .padding_x(layout::roots::ACTION_PADDING_X)
                .disabled(locked)
        };
        let build_root_row = |index: usize, path: &str, enabled: bool, last: bool| {
            let first = index == 0;
            let path = path.to_owned();
            let runtime = self.runtime.downgrade();
            let switch_path = path.clone();
            let rescan_path = path.clone();
            let remove_path = path.clone();
            group_row(theme, first, last)
                .px(px(layout::roots::ROW_PADDING_X))
                .py(px(layout::roots::ROW_PADDING_Y))
                .gap(px(layout::roots::ROW_GAP))
                .child(
                    div()
                        .flex_none()
                        .size(px(layout::roots::TILE_SIZE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(layout::roots::TILE_RADIUS))
                        .border_1()
                        .border_color(color(roles.border_subtle))
                        .bg(color(roles.bg_elevated))
                        .child(
                            Icon::new(IconName::Folder)
                                .size(layout::roots::ICON_SIZE)
                                .color(color(roles.text_secondary)),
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
                        .text_color(color(roles.text_primary))
                        .tooltip_content(
                            TooltipContent::mono(path.clone()),
                            TooltipPlacement::Top,
                            cx,
                        )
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
                            div().id(("settings-root-auto-scan-tip", index)).child(
                                text_step(layout::roots::SWITCH_TEXT)
                                    .text_color(color(roles.text_secondary))
                                    .child(hooks::target(
                                        Target::Button(&format!("settings.scan.autoScan.{index}")),
                                        Switch::new(
                                            root_switch_id(index),
                                            enabled,
                                            i18n.t_with(
                                                "settings.scan.autoScanLabel",
                                                &Params::new().with("path", &path),
                                            ),
                                        )
                                        .text(i18n.t("settings.scan.autoScan"))
                                        .debug_selector(root_switch_id(index))
                                        .tooltip_content(TooltipContent::tier2(
                                            i18n.t("tooltips.scanOnStartup"),
                                            i18n.t("tooltips.scanOnStartupHint"),
                                        ))
                                        .tooltip_placement(TooltipPlacement::Top)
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
                            ),
                        )
                        .child(
                            row_action(
                                Button::new(root_rescan_id(index), i18n.t("settings.scan.rescan"))
                                    .debug_selector(root_rescan_id(index))
                                    .variant(ButtonVariant::Ghost)
                                    .tooltip_content(TooltipContent::tier2(
                                        i18n.t("tooltips.rescanFolder"),
                                        i18n.t("tooltips.rescanFolderHint"),
                                    ))
                                    .tooltip_placement(TooltipPlacement::Top),
                            )
                            .on_click(self.send_on_click(move || {
                                RuntimeInput::settings(SettingsCommand::RescanRoot(
                                    rescan_path.clone(),
                                ))
                            })),
                        )
                        .child(hooks::target(
                            Target::Button(&format!("settings.scan.remove.{index}")),
                            row_action(
                                Button::new(root_remove_id(index), i18n.t("settings.scan.remove"))
                                    .debug_selector(root_remove_id(index))
                                    .variant(ButtonVariant::DangerSubtle)
                                    .tooltip_content(TooltipContent::tier2(
                                        i18n.t("tooltips.removeFolder"),
                                        i18n.t("tooltips.removeFolderHint"),
                                    ))
                                    .tooltip_placement(TooltipPlacement::Top),
                            )
                            .on_click(self.send_on_click(move || {
                                RuntimeInput::settings(SettingsCommand::RequestRemoveRoot(
                                    remove_path.clone(),
                                ))
                            })),
                        )),
                )
                .into_any_element()
        };

        let base_rows: Vec<AnyElement> = base_roots
            .iter()
            .enumerate()
            .map(|(index, root)| {
                let last = index + 1 == base_roots.len() && !expand_toggle;
                build_root_row(index, &root.path, root.auto_scan_on_startup, last)
            })
            .collect();

        let extra_drawer: Option<AnyElement> =
            (!extra_roots.is_empty() && extra_present).then(|| {
                let extra_rows: Vec<AnyElement> = extra_roots
                    .iter()
                    .enumerate()
                    .map(|(offset, root)| {
                        build_root_row(
                            base_roots.len() + offset,
                            &root.path,
                            root.auto_scan_on_startup,
                            false,
                        )
                    })
                    .collect();
                let measure_cell = extra_measured.clone();
                let measure = canvas(
                    move |laid, _, _| {
                        let h = f32::from(laid.size.height);
                        if h > 0.0 {
                            measure_cell.set(Some(h));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0();
                let inner = div()
                    .relative()
                    .track_focus(&extra_panel_focus)
                    .flex_none()
                    .w_full()
                    .flex()
                    .flex_col()
                    .children(extra_rows)
                    .when(extra_opacity < 1.0 || !extra_open, |panel| {
                        let veil = div().absolute().inset_0().when(extra_opacity < 1.0, |el| {
                            el.bg(color(roles.bg_surface)).opacity(1.0 - extra_opacity)
                        });
                        if !extra_open {
                            panel.child(veil.id("settings-roots-inert").occlude())
                        } else {
                            panel.child(veil)
                        }
                    })
                    .child(measure);
                div()
                    .debug_selector(|| "settings-scan-extra-roots".to_owned())
                    .w_full()
                    .flex()
                    .flex_col()
                    .when(
                        (extra_animating || !extra_open) && extra_opacity < 1.0,
                        |el| {
                            let target = extra_measured.get().unwrap_or(0.0);
                            el.h(px((target * extra_opacity).round())).overflow_hidden()
                        },
                    )
                    .child(inner)
                    .into_any_element()
            });

        let roots_card = if roots.is_empty() {
            group_card(theme).child(
                EmptyState::new(
                    IconName::Folder,
                    i18n.t("settings.scan.noPaths"),
                    i18n.t("settings.scan.noPathsDescription"),
                )
                .debug_selector(SCAN_EMPTY_SELECTOR)
                .theme(theme),
            )
        } else {
            group_card(theme)
                .children(base_rows)
                .children(extra_drawer)
                .when(expand_toggle, |card| {
                    card.child(
                        div()
                            .flex()
                            .justify_center()
                            .py(px(layout::roots::EXPAND_BAR_PADDING_Y))
                            .px(px(12.0))
                            .border_t_1()
                            .border_color(color(roles.border_subtle))
                            .bg(color(roles.bg_sidebar))
                            .rounded_b(px(layout::group_card::RADIUS))
                            .child(
                                Button::new(
                                    EXPAND_ROOTS_ID,
                                    i18n.t(expand_toggle_key(self.roots_expanded)),
                                )
                                .track_focus(&extra_trigger_focus)
                                .debug_selector(EXPAND_ROOTS_ID)
                                .variant(ButtonVariant::Ghost)
                                .button_size(ButtonSize::Xs)
                                .pressed(self.roots_expanded)
                                .on_click(cx.listener(
                                    |view, _, window, cx| {
                                        let next = !view.roots_expanded;
                                        view.roots_expanded = next;
                                        view.roots_disclosure.update(cx, |state, cx| {
                                            state.set_open(next, window, cx)
                                        });
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                })
        };
        let roots_card_el: AnyElement = if highlighted {
            let highlight_ring = FocusRing {
                width: layout::group_card::HIGHLIGHT_RING,
                offset: 0.0,
                color: roles
                    .accent
                    .with_alpha_percent(layout::group_card::HIGHLIGHT_RING_PERCENT),
            };
            let card = roots_card.border_color(color(
                roles
                    .accent
                    .with_alpha_percent(layout::group_card::HIGHLIGHT_BORDER_PERCENT),
            ));
            div()
                .relative()
                .child(card)
                .child(
                    focus_ring(highlight_ring, layout::group_card::RADIUS, RingBorder::NONE)
                        .debug_selector(|| "settings-scan-highlight-ring".to_owned()),
                )
                .into_any_element()
        } else {
            roots_card.into_any_element()
        };

        let tool_badge = |index: usize, tool: &str, available: bool| {
            let tone = if available {
                BadgeTone::Success
            } else {
                BadgeTone::Danger
            };
            div()
                .id(("settings-video-tool-badge", index))
                .tooltip_content(
                    TooltipContent::tier2(
                        i18n.t("tooltips.videoSupport"),
                        i18n.t("tooltips.videoSupportHint"),
                    ),
                    TooltipPlacement::Top,
                    cx,
                )
                .child(
                    Badge::new(video_tool_line(i18n, tool, available))
                        .dot(tone)
                        .theme(theme),
                )
        };
        let video_tools = settings.video_tools().map(|tools| {
            div()
                .debug_selector(|| VIDEO_TOOLS_SELECTOR.to_owned())
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(layout::footer::BADGES_GAP))
                .child(tool_badge(0, "ffmpeg", tools.ffmpeg))
                .child(tool_badge(1, "ffprobe", tools.ffprobe))
                .into_any_element()
        });

        let indexing_card = group_card(theme)
            .child(
                group_row(theme, true, false)
                    .child(row_label(
                        theme,
                        i18n.t("settings.scan.rescanAll"),
                        i18n.t("settings.scan.rescanDescription"),
                    ))
                    .child(
                        div().flex_none().child(hooks::target(
                            Target::Button("settings.scan.rescanAll"),
                            Button::new(RESCAN_ALL_ID, i18n.t("settings.scan.rescanAll"))
                                .debug_selector(RESCAN_ALL_ID)
                                .variant(ButtonVariant::Secondary)
                                .button_size(ButtonSize::Sm)
                                .disabled(roots.is_empty() || locked)
                                .on_click(self.send_on_click(|| {
                                    RuntimeInput::settings(SettingsCommand::RescanAll)
                                })),
                        )),
                    ),
            )
            .child(
                group_row(theme, false, false)
                    .child(row_label(
                        theme,
                        i18n.t("settings.scan.renderAllThumbnails"),
                        i18n.t("settings.scan.thumbnailsDescription"),
                    ))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(layout::footer::ACTIONS_GAP))
                            .when(settings.thumbnail_render_running(), |actions| {
                                actions.child(
                                    Button::new(
                                        STOP_RENDER_ID,
                                        i18n.t("settings.scan.stopThumbnailRender"),
                                    )
                                    .debug_selector(STOP_RENDER_ID)
                                    .variant(ButtonVariant::DangerSubtle)
                                    .button_size(ButtonSize::Sm)
                                    .disabled(settings.cancel_thumbnail_pending())
                                    .on_click(
                                        self.send_on_click(|| {
                                            RuntimeInput::settings(
                                                SettingsCommand::CancelThumbnailRender,
                                            )
                                        }),
                                    ),
                                )
                            })
                            .child(hooks::target(
                                Target::Button("settings.scan.renderAllThumbnails"),
                                Button::new(
                                    RENDER_ALL_ID,
                                    i18n.t("settings.scan.renderAllThumbnails"),
                                )
                                .debug_selector(RENDER_ALL_ID)
                                .variant(ButtonVariant::Secondary)
                                .button_size(ButtonSize::Sm)
                                .disabled(locked)
                                .on_click(self.send_on_click(|| {
                                    RuntimeInput::settings(SettingsCommand::RenderAllThumbnails)
                                })),
                            )),
                    ),
            )
            .child(
                group_row(theme, false, false)
                    .child(row_label(
                        theme,
                        i18n.t("settings.thumbnails.rerenderAnimatedThumbnails"),
                        i18n.t("settings.thumbnails.rerenderAnimatedDescription"),
                    ))
                    .child(
                        div().flex_none().child(hooks::target(
                            Target::Button("settings.thumbnails.rerenderAnimatedThumbnails"),
                            Button::new(
                                RERENDER_ID,
                                i18n.t("settings.thumbnails.rerenderAnimatedThumbnails"),
                            )
                            .debug_selector(RERENDER_ID)
                            .variant(ButtonVariant::Secondary)
                            .button_size(ButtonSize::Sm)
                            .disabled(locked)
                            .on_click(self.send_on_click(|| {
                                RuntimeInput::settings(
                                    SettingsCommand::RequestRerenderVideoThumbnails,
                                )
                            })),
                        )),
                    ),
            )
            .child(
                group_row(theme, false, true)
                    .child(row_label(
                        theme,
                        i18n.t("settings.scan.retryFailedThumbnails"),
                        i18n.t("settings.scan.retryFailedDescription"),
                    ))
                    .child(
                        div().flex_none().child(
                            Button::new(
                                RENDER_FAILED_ID,
                                i18n.t("settings.scan.retryFailedThumbnails"),
                            )
                            .debug_selector(RENDER_FAILED_ID)
                            .variant(ButtonVariant::Ghost)
                            .button_size(ButtonSize::Sm)
                            .disabled(locked)
                            .on_click(self.send_on_click(|| {
                                RuntimeInput::settings(SettingsCommand::RenderFailedThumbnails)
                            })),
                        ),
                    ),
            );

        div()
            .debug_selector(|| SCAN_SECTION_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .child(page_head(
                theme,
                i18n.t("settings.scan.heading"),
                i18n.t("settings.scan.description"),
                Some(choose_cta),
            ))
            .child(section_block(
                theme,
                i18n.t("settings.scan.attachedPaths"),
                None,
                roots_card_el,
            ))
            .child(section_block(
                theme,
                i18n.t("settings.scan.indexingHeading"),
                video_tools,
                div()
                    .flex()
                    .flex_col()
                    .child(indexing_card)
                    .child(status_block(
                        "settings-scan-status",
                        SCAN_LOADER_SELECTOR,
                        settings.status(OperationSection::Scan),
                        i18n,
                        theme,
                    ))
                    .into_any_element(),
            ))
            .into_any_element()
    }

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
            .text_color(color(roles.text_primary))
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
            card.border_color(color(roles.accent))
        } else {
            let hover_border = color(roles.border_strong);
            let hover_bg = color(roles.bg_elevated);
            card.border_color(color(roles.border_default))
                .hover(move |style| style.border_color(hover_border).bg(hover_bg))
        }
    }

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
                        .color(color(theme.tokens().roles.accent_text)),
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

        // Light / Dark mini-window cards dynamically using the active palette's tokens.
        let mode_cards = THEME_CHOICES.map(|choice| {
            let checked = choice == theme.mode;
            let handle = self.theme_focus[theme_index(choice)]
                .clone()
                .tab_stop(checked);
            let focus_visible = keyboard && handle.is_focused(window);
            let preview_roles = &Theme::new(theme.palette, choice).tokens().roles;
            let tiles = (0..measures::PREVIEW_TILES).map(|_| {
                div()
                    .flex_1()
                    .rounded(px(measures::PREVIEW_TILE_RADIUS))
                    .bg(color(preview_roles.bg_hover))
            });
            let preview = div()
                .h(px(measures::PREVIEW_HEIGHT))
                .flex()
                .flex_col()
                .gap(px(measures::PREVIEW_GAP))
                .p(px(measures::PREVIEW_PADDING))
                .overflow_hidden()
                .border_1()
                .border_color(color(preview_roles.border_subtle))
                .rounded(px(measures::PREVIEW_RADIUS))
                .bg(color(preview_roles.bg_canvas))
                .child(
                    div()
                        .flex_none()
                        .w(px(measures::PREVIEW_BAR_WIDTH))
                        .max_w_full()
                        .h(px(measures::PREVIEW_BAR_HEIGHT))
                        .rounded(px(measures::PREVIEW_BAR_RADIUS))
                        .bg(color(preview_roles.accent)),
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
            .min_w(px(180.0))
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

        // 4 palette cards with palette logo and 3 swatches.
        let palette_cards = Palette::ALL.map(|palette| {
            let checked = palette == theme.palette;
            let handle = self.palette_focus[palette_index(palette)]
                .clone()
                .tab_stop(checked);
            let focus_visible = keyboard && handle.is_focused(window);
            let swatches = {
                let roles = &Theme::new(palette, theme.mode).tokens().roles;
                [roles.accent, roles.favorite, roles.bg_surface].map(|fill| {
                    div()
                        .flex_none()
                        .size(px(measures::SWATCH_SIZE))
                        .rounded(px(RADII.full))
                        .border_1()
                        .border_color(color(theme.tokens().roles.border_strong))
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
            .min_w(px(140.0))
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

        let theme_group = div()
            .id("settings-theme-choices")
            .aria_label(SharedString::from(
                i18n.t("settings.appearance.theme.ariaLabel"),
            ))
            .role(Role::RadioGroup)
            .key_context(THEME_KEY_CONTEXT)
            .on_action(
                cx.listener(|view, _: &NextTheme, window, cx| view.step_theme(true, window, cx)),
            )
            .on_action(
                cx.listener(|view, _: &PreviousTheme, window, cx| {
                    view.step_theme(false, window, cx)
                }),
            )
            .flex()
            .flex_wrap()
            .gap(px(measures::GAP))
            .children(
                mode_cards
                    .into_iter()
                    .zip(THEME_CHOICES)
                    .map(|(card, choice)| {
                        hooks::target(Target::ThemeCard(choice.css_name()), card)
                    }),
            );

        let palette_group =
            div()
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
                .flex()
                .flex_wrap()
                .gap(px(measures::PALETTE_GAP))
                .children(
                    palette_cards
                        .into_iter()
                        .zip(Palette::ALL)
                        .map(|(card, palette)| {
                            hooks::target(Target::Button(palette.label_key()), card)
                        }),
                );

        let motion_card = group_card(theme).child(
            group_row(theme, true, true)
                .child(row_label(
                    theme,
                    i18n.t("settings.appearance.motion.label"),
                    i18n.t("settings.appearance.motion.description"),
                ))
                .child(
                    div()
                        .flex_none()
                        .debug_selector(|| MOTION_CONTROL_SELECTOR.to_owned())
                        .child(self.motion_control.clone()),
                ),
        );

        div()
            .flex()
            .flex_col()
            .child(page_head(
                theme,
                i18n.t("settings.appearance.heading"),
                i18n.t("settings.appearance.description"),
                None,
            ))
            .child(section_block(
                theme,
                i18n.t("settings.appearance.theme.label"),
                None,
                theme_group.into_any_element(),
            ))
            .child(section_block(
                theme,
                i18n.t("settings.palette.label"),
                None,
                palette_group.into_any_element(),
            ))
            .child(section_block(
                theme,
                i18n.t("settings.appearance.motion.label"),
                None,
                motion_card.into_any_element(),
            ))
            .into_any_element()
    }

    fn language_section(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use layout::language as measures;
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let current = i18n.language();
        let keyboard = focus_visible::is_visible(window, cx);
        let row_count = Language::ALL.len().div_ceil(measures::COLUMNS);

        let rows: Vec<AnyElement> = Language::ALL
            .chunks(measures::COLUMNS)
            .enumerate()
            .map(|(row_idx, chunk)| {
                let is_first_row = row_idx == 0;
                let is_last_row = row_idx + 1 == row_count;
                let mut cells: Vec<AnyElement> = Vec::with_capacity(measures::COLUMNS);
                for col_idx in 0..measures::COLUMNS {
                    if let Some(&language) = chunk.get(col_idx) {
                        let idx = row_idx * measures::COLUMNS + col_idx;
                        let selected = language == current;
                        let handle = self.language_focus[idx].clone().tab_stop(selected);
                        let focus_visible = keyboard && handle.is_focused(window);
                        let option_id = language_option_id(language);
                        let selector = option_id.clone();
                        let hover_bg = color(roles.bg_hover);
                        let cell = div()
                            .id(option_id.clone())
                            .debug_selector(move || selector.to_string())
                            .role(Role::RadioButton)
                            .aria_toggled(if selected {
                                Toggled::True
                            } else {
                                Toggled::False
                            })
                            .track_focus(&handle)
                            .relative()
                            .w_1_2()
                            .flex_none()
                            .min_w_0()
                            .min_h(px(measures::CELL_MIN_HEIGHT))
                            .px(px(measures::CELL_PADDING_X))
                            .py(px(measures::CELL_PADDING_Y))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(measures::CELL_GAP))
                            .cursor_pointer()
                            .when(col_idx == 0, |cell| {
                                cell.border_r_1().border_color(color(roles.border_subtle))
                            })
                            .when(is_first_row && col_idx == 0, |cell| {
                                cell.rounded_tl(px(layout::group_card::RADIUS))
                            })
                            .when(is_first_row && col_idx + 1 == measures::COLUMNS, |cell| {
                                cell.rounded_tr(px(layout::group_card::RADIUS))
                            })
                            .when(is_last_row && col_idx == 0, |cell| {
                                cell.rounded_bl(px(layout::group_card::RADIUS))
                            })
                            .when(is_last_row && col_idx + 1 == measures::COLUMNS, |cell| {
                                cell.rounded_br(px(layout::group_card::RADIUS))
                            })
                            .when(selected, |cell| cell.bg(color(roles.accent_subtle)))
                            .when(!selected, |cell| {
                                cell.hover(move |style| style.bg(hover_bg))
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                window.focus(&view.language_focus[idx], cx);
                                view.choose_language(language, cx);
                            }))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        text_step(measures::NATIVE)
                                            .font_weight(weight(TYPOGRAPHY.weight_medium))
                                            .text_color(color(roles.text_primary))
                                            .truncate()
                                            .child(language.native_label()),
                                    )
                                    .child(
                                        text_step(measures::SUBTITLE)
                                            .text_color(color(roles.text_secondary))
                                            .truncate()
                                            .child(language.english_label()),
                                    ),
                            )
                            .when(selected, |cell| {
                                cell.child(
                                    div()
                                        .flex_none()
                                        .debug_selector(move || language_check_selector(language))
                                        .child(
                                            Icon::new(IconName::Check)
                                                .size(measures::CHECK_SIZE)
                                                .color(color(roles.accent_text)),
                                        ),
                                )
                            })
                            .when(focus_visible, |cell| {
                                let ring = FocusRing::base(tokens);
                                cell.child(focus_ring(
                                    FocusRing {
                                        offset: -ring.width,
                                        ..ring
                                    },
                                    RADII.xs,
                                    RingBorder::NONE,
                                ))
                            });
                        cells.push(
                            hooks::target(Target::Control(option_id.as_ref()), cell)
                                .into_any_element(),
                        );
                    } else {
                        // Trailing empty cell in the final row keeps the 2-column split even.
                        cells.push(
                            div()
                                .w_1_2()
                                .flex_none()
                                .min_w_0()
                                .when(is_last_row, |cell| {
                                    cell.rounded_br(px(layout::group_card::RADIUS))
                                })
                                .into_any_element(),
                        );
                    }
                }
                div()
                    .w_full()
                    .flex()
                    .when(!is_first_row, |row| {
                        row.border_t_1().border_color(color(roles.border_subtle))
                    })
                    .children(cells)
                    .into_any_element()
            })
            .collect();

        let grid = group_card(theme)
            .id(LANGUAGE_GRID_SELECTOR)
            .debug_selector(|| LANGUAGE_GRID_SELECTOR.to_owned())
            .role(Role::RadioGroup)
            .aria_label(SharedString::from(i18n.t("settings.language.ariaLabel")))
            .key_context(LANGUAGE_KEY_CONTEXT)
            .on_action(cx.listener(|view, _: &NextLanguage, window, cx| {
                view.step_language(|from, count| (from + 1) % count, window, cx)
            }))
            .on_action(cx.listener(|view, _: &PreviousLanguage, window, cx| {
                view.step_language(|from, count| (from + count - 1) % count, window, cx)
            }))
            .on_action(cx.listener(|view, _: &NextLanguageRow, window, cx| {
                view.step_language(
                    |from, count| (from + measures::COLUMNS).min(count - 1),
                    window,
                    cx,
                )
            }))
            .on_action(cx.listener(|view, _: &PreviousLanguageRow, window, cx| {
                view.step_language(|from, _| from.saturating_sub(measures::COLUMNS), window, cx)
            }))
            .on_action(cx.listener(|view, _: &FirstLanguage, window, cx| {
                view.step_language(|_, _| 0, window, cx)
            }))
            .on_action(cx.listener(|view, _: &LastLanguage, window, cx| {
                view.step_language(|_, count| count - 1, window, cx)
            }))
            .children(rows);

        div()
            .flex()
            .flex_col()
            .child(page_head(
                theme,
                i18n.t("settings.language.heading"),
                i18n.t("settings.language.description"),
                None,
            ))
            .child(grid)
            .into_any_element()
    }

    fn danger_section(&self, i18n: &I18n<'_>, theme: Theme, cx: &mut Context<Self>) -> AnyElement {
        let roles = &theme.tokens().roles;
        let settings = self.runtime.read(cx).model().settings();
        let locked = settings.is_locked();

        let danger_card = group_card(theme)
            .border_color(color(roles.danger_border))
            .bg(color(roles.danger_subtle))
            .child(
                group_row(theme, true, true)
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .max_w(px(layout::danger::HINT_MAX_WIDTH))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                text_step(layout::group_card::ROW_TITLE)
                                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                                    .text_color(color(roles.danger))
                                    .child(i18n.t("settings.danger.clearTitle")),
                            )
                            .child(
                                text_step(layout::group_card::ROW_DESCRIPTION)
                                    .text_color(color(roles.text_secondary))
                                    .child(i18n.t("settings.danger.hint")),
                            ),
                    )
                    .child(
                        div().flex_none().child(hooks::target(
                            Target::Button("settings.danger.clearLibrary"),
                            Button::new(CLEAR_LIBRARY_ID, i18n.t("settings.danger.clearLibrary"))
                                .debug_selector(CLEAR_LIBRARY_ID)
                                .variant(ButtonVariant::DangerSolid)
                                .button_size(ButtonSize::Sm)
                                .disabled(locked)
                                .on_click(self.send_on_click(|| {
                                    RuntimeInput::settings(SettingsCommand::OpenClearConfirm)
                                })),
                        )),
                    ),
            );

        div()
            .flex()
            .flex_col()
            .child(page_head(
                theme,
                i18n.t("settings.danger.heading"),
                i18n.t("settings.danger.description"),
                None,
            ))
            .child(danger_card)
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let muted = color(roles.text_secondary);
        let info = about::info();

        let brand_head = div()
            .flex()
            .items_center()
            .gap(px(layout::about::BRAND_GAP))
            .mb(px(layout::group_card::PAGE_HEAD_GAP))
            .child(
                div()
                    .flex_none()
                    .debug_selector(move || about_logo_selector(theme.palette))
                    .child(logo(theme.palette, layout::about::LOGO_SIZE)),
            )
            .child(
                div()
                    .min_w_0()
                    .child(
                        text_step(layout::about::NAME)
                            .font_family(fonts::SANS)
                            .font_weight(weight(TYPOGRAPHY.heading_weight))
                            .text_color(color(roles.text_primary))
                            .child(PRODUCT_NAME),
                    )
                    .child(
                        text_step(TYPOGRAPHY.mono_md)
                            .font_family(fonts::MONO)
                            .text_color(muted)
                            .child(format!("v{} · {}", info.version, info.license)),
                    ),
            );

        let meta_rows = [
            ("settings.about.version", info.version.clone(), true),
            ("settings.about.publisher", info.publisher.clone(), false),
            ("settings.about.license", info.license.clone(), true),
        ];
        let meta_card =
            group_card(theme)
                .children(meta_rows.into_iter().enumerate().map(
                    |(idx, (label_key, value, mono))| {
                        let first = idx == 0;
                        group_row(theme, first, false)
                            .child(
                                text_step(layout::group_card::ROW_TITLE)
                                    .font_weight(weight(TYPOGRAPHY.weight_medium))
                                    .text_color(color(roles.text_primary))
                                    .child(i18n.t(label_key)),
                            )
                            .child(
                                text_step(if mono {
                                    TYPOGRAPHY.mono_md
                                } else {
                                    TYPOGRAPHY.body_sm
                                })
                                .when(mono, |el| el.font_family(fonts::MONO))
                                .text_color(muted)
                                .child(value),
                            )
                    },
                ))
                .child(
                    group_row(theme, false, true).child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                text_step(layout::group_card::ROW_DESCRIPTION)
                                    .text_color(muted)
                                    .child(i18n.t("settings.about.rights")),
                            )
                            .child(
                                text_step(layout::group_card::ROW_DESCRIPTION)
                                    .text_color(muted)
                                    .child(i18n.t("settings.about.fileSafety")),
                            ),
                    ),
                );

        let opening = self.link_opening.is_opening();
        let links = AboutLink::ALL.map(|link| {
            Button::new(about_link_id(link), i18n.t(link.label_key()))
                .debug_selector(about_link_id(link))
                .variant(ButtonVariant::Secondary)
                .button_size(ButtonSize::Sm)
                .track_focus(&self.about_link_focus[link as usize])
                .disabled(opening)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.open_link(link, window, cx);
                }))
        });
        let open_error = Alert::animated_slot(
            "settings-about-open-error-slot",
            self.link_opening.failed_url().map(|_| {
                Alert::new(ABOUT_OPEN_ERROR_SELECTOR, "")
                    .debug_selector(ABOUT_OPEN_ERROR_SELECTOR)
                    .tone(media_tagger_client::controls::AlertTone::Error)
                    .theme(theme)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(layout::about::FALLBACK_GAP))
                            .child(
                                div()
                                    .text_size(px(layout::about::TEXT_SIZE))
                                    .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
                                    .text_color(color(roles.danger))
                                    .child(i18n.t(about::OPEN_ERROR_KEY)),
                            )
                            .child(self.link_address.clone()),
                    )
            }),
            window,
            cx,
        )
        .map(|alert| div().mt(px(10.0)).child(alert));
        let links_body = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(layout::about::LINKS_GAP))
                    .children(links),
            )
            .children(open_error);

        let legal_items = LegalText::ALL.map(|text| {
            let index = text as usize;
            let disclosure_state = self.legal_disclosure[index].clone();
            let scroll = self.legal_scroll[index].clone();
            let summary = match text {
                LegalText::License => info.license.clone(),
                LegalText::Privacy => i18n.t("settings.about.localOnly"),
            };
            let reset_scroll = scroll.handle.clone();
            let state_for_toggle = disclosure_state.clone();
            Disclosure::new(
                ("settings-about-disclosure", index),
                &disclosure_state,
                i18n.t(text.summary_key()),
            )
            .summary(summary, false)
            .trigger_selector(legal_summary_id(text))
            .trigger_button_target(text.summary_key())
            .theme(theme)
            .fade_surface(roles.bg_canvas)
            .on_toggle(move |next_open, window, cx| {
                if next_open {
                    reset_scroll.set_offset(point(px(0.0), px(0.0)));
                }
                state_for_toggle.update(cx, |state, cx| state.set_open(next_open, window, cx));
            })
            .child(
                div()
                    .id((legal_summary_id(text), 1usize))
                    .debug_selector(move || legal_text_selector(text))
                    .mt(px(layout::about::DETAILS_TEXT_MARGIN_TOP))
                    .p(px(layout::about::DETAILS_PADDING))
                    .max_h(px(layout::about::DETAILS_TEXT_MAX_HEIGHT))
                    .rounded(px(layout::about::DETAILS_RADIUS))
                    .border_1()
                    .border_color(color(roles.border_subtle))
                    .bg(color(roles.bg_sidebar))
                    .track_scroll(&scroll.handle)
                    .overflow_y_scroll()
                    .text_size(px(layout::about::DETAILS_TEXT_SIZE))
                    .line_height(relative(1.625))
                    .text_color(muted)
                    .child(text.text())
                    .child(scroll.bar_element()),
            )
        });
        let legal_body = div()
            .flex()
            .flex_col()
            .gap(px(layout::about::LEGAL_GAP))
            .children(legal_items);

        let tutorial_card = group_card(theme).child(
            group_row(theme, true, true)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            text_step(layout::group_card::ROW_TITLE)
                                .font_weight(weight(TYPOGRAPHY.weight_medium))
                                .text_color(color(roles.text_primary))
                                .child(i18n.t("settings.about.tutorialTitle")),
                        )
                        .child(
                            text_step(layout::group_card::ROW_DESCRIPTION)
                                .text_color(muted)
                                .child(i18n.t("settings.about.tutorialDescription")),
                        ),
                )
                .child(
                    div().flex_none().child(hooks::target(
                        Target::Control("tutorial-replay"),
                        Button::new(REPLAY_TUTORIAL_ID, i18n.t("settings.about.replayTutorial"))
                            .debug_selector(REPLAY_TUTORIAL_ID)
                            .variant(ButtonVariant::Secondary)
                            .button_size(ButtonSize::Sm)
                            .leading_icon(IconName::Sparkles, 14.0)
                            .on_click(
                                self.send_on_click(|| RuntimeInput::Tutorial(TutorialInput::Open)),
                            ),
                    )),
                ),
        );

        div()
            .flex()
            .flex_col()
            .child(brand_head)
            .child(section_block(
                theme,
                i18n.t("settings.about.applicationHeading"),
                None,
                meta_card.into_any_element(),
            ))
            .child(section_block(
                theme,
                i18n.t("settings.about.linksHeading"),
                None,
                links_body.into_any_element(),
            ))
            .child(section_block(
                theme,
                i18n.t("settings.about.legalHeading"),
                None,
                legal_body.into_any_element(),
            ))
            .child(tutorial_card)
            .into_any_element()
    }

    /// The remove-root, clear-library and re-render confirmation modals.
    fn dialogs(
        &mut self,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 3] {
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
        let remove = Modal::new("settings-remove-root-dialog", &self.remove_modal)
            .label(i18n.t("settings.dialogs.removeScanRoot.heading"))
            .size(ModalSize::Medium)
            .flush(true)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(modal::header_band(
                        theme,
                        None,
                        i18n.t("settings.dialogs.removeScanRoot.heading"),
                        None,
                        None,
                    ))
                    .child(
                        div()
                            .p(px(18.0))
                            .flex()
                            .flex_col()
                            .gap(px(layout::confirm::GAP))
                            .child(text("settings.dialogs.removeScanRoot.description"))
                            .child(
                                text_step(layout::confirm::PATH)
                                    .rounded(px(layout::confirm::PATH_RADIUS))
                                    .border_1()
                                    .border_color(color(roles.border_subtle))
                                    .bg(color(roles.bg_sidebar))
                                    .px(px(layout::confirm::PATH_PADDING_X))
                                    .py(px(layout::confirm::PATH_PADDING_Y))
                                    .font_family(fonts::MONO)
                                    .font_weight(weight(TYPOGRAPHY.weight_medium))
                                    .text_color(color(roles.text_primary))
                                    .child(path),
                            ),
                    )
                    .child(
                        modal::footer_band(theme)
                            .child(hooks::target(
                                Target::Button("common.cancel"),
                                Button::new(REMOVE_CANCEL_ID, i18n.t("common.cancel"))
                                    .debug_selector(REMOVE_CANCEL_ID)
                                    .variant(ButtonVariant::Secondary)
                                    .button_size(ButtonSize::Sm)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(SettingsCommand::CancelRemoveRoot)
                                    })),
                            ))
                            .child(hooks::target(
                                Target::Button("common.remove"),
                                Button::new(REMOVE_CONFIRM_ID, i18n.t("common.remove"))
                                    .debug_selector(REMOVE_CONFIRM_ID)
                                    .variant(ButtonVariant::DangerSolid)
                                    .button_size(ButtonSize::Sm)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(SettingsCommand::ConfirmRemoveRoot)
                                    })),
                            )),
                    ),
            );
        let clear = Modal::new("settings-clear-library-dialog", &self.clear_modal)
            .label(i18n.t("settings.dialogs.clearLibrary.heading"))
            .size(ModalSize::Small)
            .flush(true)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(modal::header_band(
                        theme,
                        None,
                        i18n.t("settings.dialogs.clearLibrary.heading"),
                        None,
                        None,
                    ))
                    .child(
                        div()
                            .p(px(18.0))
                            .child(text("settings.dialogs.clearLibrary.description")),
                    )
                    .child(
                        modal::footer_band(theme)
                            .child(hooks::target(
                                Target::Button("common.no"),
                                Button::new(CLEAR_CANCEL_ID, i18n.t("common.no"))
                                    .debug_selector(CLEAR_CANCEL_ID)
                                    .variant(ButtonVariant::Secondary)
                                    .button_size(ButtonSize::Sm)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(SettingsCommand::CloseClearConfirm)
                                    })),
                            ))
                            .child(hooks::target(
                                Target::Button("common.yes"),
                                Button::new(CLEAR_CONFIRM_ID, i18n.t("common.yes"))
                                    .debug_selector(CLEAR_CONFIRM_ID)
                                    .variant(ButtonVariant::DangerSolid)
                                    .button_size(ButtonSize::Sm)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(SettingsCommand::ConfirmClear)
                                    })),
                            )),
                    ),
            );
        let rerender = Modal::new("settings-rerender-thumbnails-dialog", &self.rerender_modal)
            .label(i18n.t("settings.dialogs.rerenderThumbnails.heading"))
            .size(ModalSize::Small)
            .flush(true)
            .theme(theme)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(modal::header_band(
                        theme,
                        None,
                        i18n.t("settings.dialogs.rerenderThumbnails.heading"),
                        None,
                        None,
                    ))
                    .child(
                        div()
                            .p(px(18.0))
                            .child(text("settings.dialogs.rerenderThumbnails.description")),
                    )
                    .child(
                        modal::footer_band(theme)
                            .child(
                                Button::new(RERENDER_CANCEL_ID, i18n.t("common.cancel"))
                                    .debug_selector(RERENDER_CANCEL_ID)
                                    .variant(ButtonVariant::Secondary)
                                    .button_size(ButtonSize::Sm)
                                    .disabled(locked)
                                    .on_click(self.send_on_click(|| {
                                        RuntimeInput::settings(
                                            SettingsCommand::CancelRerenderVideoThumbnails,
                                        )
                                    })),
                            )
                            .child(hooks::target(
                                Target::Button("settings.dialogs.rerenderThumbnails.confirm"),
                                Button::new(
                                    RERENDER_CONFIRM_ID,
                                    i18n.t("settings.dialogs.rerenderThumbnails.confirm"),
                                )
                                .debug_selector(RERENDER_CONFIRM_ID)
                                .variant(ButtonVariant::Primary)
                                .button_size(ButtonSize::Sm)
                                .disabled(locked)
                                .on_click(self.send_on_click(|| {
                                    RuntimeInput::settings(SettingsCommand::RerenderVideoThumbnails)
                                })),
                            )),
                    ),
            );
        [
            remove.into_any_element(),
            clear.into_any_element(),
            rerender.into_any_element(),
        ]
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::active(cx);
        let i18n = self.runtime.read(cx).i18n();
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let shape = window_frame::shape(window, cx);

        let viewport_width = f32::from(window.viewport_size().width);
        let compact = viewport_width < 640.0;
        let narrow = !compact && viewport_width < 768.0;
        let sidebar = self.sidebar(&i18n, theme, compact, narrow, window, cx);

        // Only the active page is rendered.
        let page = self.page(cx);
        let content = match page {
            SettingsSection::Scan => self.scan_section(&i18n, theme, window, cx),
            SettingsSection::Appearance => self.appearance_section(&i18n, theme, window, cx),
            SettingsSection::Language => self.language_section(&i18n, theme, window, cx),
            SettingsSection::Tags => self.tags_section(&i18n, theme, window, cx),
            SettingsSection::Duplicates => self.duplicates_section(&i18n, theme, cx),
            SettingsSection::ImportExport => self.import_export_section(&i18n, theme, cx),
            SettingsSection::Danger => self.danger_section(&i18n, theme, cx),
            SettingsSection::About => self.about_section(&i18n, theme, window, cx),
        };
        let (transition_opacity, transition_offset_y) = self.sample_page_transition(window, cx);
        // Keep `content` at full opacity so outer shadows on descendants (e.g., segmented
        // highlights or buttons) never bleed through `fs_shadow`; instead fade a purely
        // non-interactive `bg_canvas` veil over the content while revealing.
        let revealed_content = div()
            .relative()
            .when(transition_offset_y > 0.0, |el| {
                el.top(px(transition_offset_y))
            })
            .child(content)
            .when(transition_opacity < 1.0, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(color(roles.bg_canvas))
                        .opacity(1.0 - transition_opacity),
                )
            });

        let focus_visible =
            focus_visible::is_visible(window, cx) && self.page_focus.is_focused(window);
        let section_ring = FocusRing::base(tokens);
        let page_element = div()
            .id(section_id(page))
            .debug_selector(move || section_id(page).to_string())
            .track_focus(&self.page_focus)
            .relative()
            .w_full()
            .max_w(px(layout::CONTENT_MAX_WIDTH))
            .mx_auto()
            .min_w_0()
            .child(revealed_content)
            .when(focus_visible, |wrapper| {
                wrapper.child(
                    focus_ring(section_ring, layout::group_card::RADIUS, RingBorder::NONE)
                        .debug_selector(|| SECTION_FOCUS_RING_SELECTOR.to_owned()),
                )
            });

        let topbar = drag_surface(
            div()
                .debug_selector(|| TOPBAR_SELECTOR.to_owned())
                .flex_none()
                .h(px(layout::TOPBAR_HEIGHT))
                .w_full()
                .when(shape.is_rounded(), |bar| bar.rounded_tr(px(shape.radius))),
            &self.drag,
        );

        let content_padding_x = if compact {
            16.0
        } else if narrow {
            20.0
        } else {
            layout::CONTENT_PADDING_X
        };
        let body = div()
            .id(BODY_SELECTOR)
            .debug_selector(|| BODY_SELECTOR.to_owned())
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .px(px(content_padding_x))
            .pt(px(layout::CONTENT_PADDING_TOP))
            .pb(px(layout::PAGE_PADDING_BOTTOM))
            .child(page_element)
            .child(self.scroll_bar.element(&self.scroll));

        let canvas = div()
            .relative()
            .flex_1()
            .min_w_0()
            .when(!compact, |canvas| canvas.h_full())
            .when(compact, |canvas| canvas.min_h_0().w_full())
            .flex()
            .flex_col()
            .bg(color(roles.bg_canvas))
            .when(shape.is_rounded(), |canvas| {
                if compact {
                    canvas
                        .rounded_bl(px(shape.radius))
                        .rounded_br(px(shape.radius))
                } else {
                    canvas
                        .rounded_tr(px(shape.radius))
                        .rounded_br(px(shape.radius))
                }
            })
            .when(!compact, |canvas| canvas.child(topbar))
            .child(body);

        let mut dialogs: Vec<AnyElement> = self.dialogs(&i18n, theme, cx).into();
        // The resolver before the delete confirmation that lies over it.
        dialogs.push(self.duplicate_resolver_dialog(&i18n, theme, window, cx));
        dialogs.push(self.duplicate_delete_dialog(&i18n, theme, cx));
        dialogs.push(self.import_overwrite_dialog(&i18n, theme, cx));
        dialogs.push(self.tag_editor_dialog(&i18n, theme, window, cx));
        // The confirmations of a rename (a merge) and an anchored delete popover lie over
        // the Tag Editor modal.
        dialogs.push(self.tag_merge_dialog(&i18n, theme, cx));
        if let Some(popover) = self.tag_delete_popover(&i18n, theme, window, cx) {
            dialogs.push(popover);
        }
        dialogs.push(self.category_delete_dialog(&i18n, theme, cx));

        // Window controls overlay sits at the top-right corner of the window across both
        // desktop split-pane and compact stacked layouts, drawn after `canvas` so Tab
        // moves from Sidebar -> Page controls -> Window controls.
        div()
            .key_context(KeyContext::Settings.name())
            .relative()
            .size_full()
            .flex()
            .when(compact, |root| root.flex_col())
            .child(sidebar)
            .child(canvas)
            .child(chrome::window_controls_overlay(
                &i18n,
                theme,
                chrome::window_state(window),
            ))
            // In a box of no size: the dialogs draw themselves over the window.
            .child(div().absolute().size_0().children(dialogs))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use media_tagger_client::{
        backend::FakeBackend,
        exec::{Executor, ManualExecutor},
        i18n::Language,
        prefs::{MemoryPrefsStore, MotionPreference},
        probe::{Busy, Target},
        runtime::{RuntimeConfig, RuntimeInput},
        settings::SettingsSection,
        theme::ThemeName,
    };
    use media_tagger_core::models::{StartAssetQueryResult, VideoToolStatus};

    use super::{language_option_id, nav_link_id};
    use crate::{
        control::hooks,
        profile,
        runtime::RuntimeParts,
        window::{init_application, open_main_window},
    };

    fn settle(executor: &ManualExecutor, cx: &mut VisualTestContext) {
        loop {
            cx.run_until_parked();
            if executor.run_all() == 0 {
                break;
            }
        }
    }

    fn open_settings(
        cx: &mut TestAppContext,
    ) -> (
        gpui::WindowHandle<crate::views::shell::ShellView>,
        VisualTestContext,
        Arc<ManualExecutor>,
    ) {
        let backend = Arc::new(FakeBackend::new());
        backend
            .on_list_scan_roots(|| Ok(Vec::new()))
            .on_scan_startup_roots(|| Ok(None))
            .on_get_video_tool_status(|| {
                Ok(VideoToolStatus {
                    ffmpeg_available: true,
                    ffprobe_available: true,
                })
            })
            .on_start_asset_query(|_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: 0,
                    offset: 0,
                    items: Vec::new(),
                })
            });
        let executor = Arc::new(ManualExecutor::new());
        let parts = RuntimeParts {
            backend,
            executor: Arc::clone(&executor) as Arc<dyn Executor>,
            prefs: Arc::new(MemoryPrefsStore::default()),
            config: RuntimeConfig {
                tutorial_completed: true,
                ..RuntimeConfig::default()
            },
        };
        let window = cx
            .update(|cx| {
                init_application(ThemeName::Dark, cx)?;
                open_main_window(profile::E2E, parts, cx)
            })
            .expect("open window");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        settle(&executor, &mut cx);
        let runtime = window
            .read_with(&cx, |shell, _| shell.runtime().clone())
            .expect("window open");
        runtime.update(&mut cx, |rt, cx| {
            rt.send(RuntimeInput::OpenSettings, cx);
        });
        settle(&executor, &mut cx);
        (window, cx, executor)
    }

    #[gpui::test]
    fn page_switch_registers_ui_transition_busy_and_suppressed_on_reduced_motion(
        cx: &mut TestAppContext,
    ) {
        let (window, mut cx, executor) = open_settings(cx);
        let runtime = window
            .read_with(&cx, |shell, _| shell.runtime().clone())
            .expect("window open");

        runtime.update(&mut cx, |rt, cx| {
            rt.send(
                RuntimeInput::SetMotionPreference(MotionPreference::Full),
                cx,
            );
        });
        settle(&executor, &mut cx);
        hooks::clear_busy(Busy::UiTransition);
        hooks::clear_busy(Busy::Animation);

        let appearance_id = nav_link_id(SettingsSection::Appearance);
        let at = cx
            .debug_bounds(Box::leak(appearance_id.to_string().into_boxed_str()))
            .expect("appearance nav drawn")
            .center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();

        let pending = hooks::pending_busy(Instant::now());
        assert!(
            pending.contains(&Busy::UiTransition),
            "page switch must register Busy::UiTransition: {pending:?}"
        );
        assert!(
            !pending.contains(&Busy::Animation),
            "page switch must never register Busy::Animation"
        );

        cx.executor().advance_clock(Duration::from_millis(120));
        settle(&executor, &mut cx);

        // Reduced motion: instant snap, zero Busy::UiTransition.
        runtime.update(&mut cx, |rt, cx| {
            rt.send(
                RuntimeInput::SetMotionPreference(MotionPreference::Reduce),
                cx,
            );
        });
        settle(&executor, &mut cx);
        hooks::clear_busy(Busy::UiTransition);

        let language_id = nav_link_id(SettingsSection::Language);
        let at = cx
            .debug_bounds(Box::leak(language_id.to_string().into_boxed_str()))
            .expect("language nav drawn")
            .center();
        cx.simulate_click(at, Modifiers::none());
        settle(&executor, &mut cx);

        assert!(
            !hooks::pending_busy(Instant::now()).contains(&Busy::UiTransition),
            "reduced motion must register zero Busy::UiTransition"
        );

        // Verify all 11 deterministic E2E `@control:settings-language-<code>` targets.
        for language in Language::ALL {
            let id = language_option_id(language);
            let target = Target::Control(id.as_ref()).name();
            assert_eq!(
                target,
                format!("control:settings-language-{}", language.code())
            );
            assert!(
                hooks::located(&target).is_ok(),
                "expected unique E2E target {target}"
            );
        }
    }
}
