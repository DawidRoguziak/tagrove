//! The tooltip: the text an element shows while the pointer rests on it. The Solid
//! interface sets it with the `title` attribute and WebKitGTK draws GTK's tooltip; the
//! GPUI interface draws its own from the theme tokens, so it looks like the
//! application in both themes.
//!
//! [`TOOLTIP_SITES`] lists every `title` of the Solid sources with what it shows and
//! where the GPUI interface shows the same. The Solid sources are gone since the cutover
//! (E22); the list is the inventory frozen then, and the adapter checks every listed site
//! against its views.
//!
//! [`TooltipPresses`] is what the pointer's buttons do to tooltips: a press takes away
//! the one that shows and the one that waits to show, and none shows while a button is
//! held.

use std::time::Duration;

use crate::theme::{Rgba, Shadow, ThemeTokens, RADII, TYPOGRAPHY};

/// How long the pointer rests on an element before its tooltip shows: GTK's
/// `gtk-tooltip-timeout`, which WebKitGTK's `title` tooltips follow.
pub const TOOLTIP_SHOW_DELAY: Duration = Duration::from_millis(500);

/// Colours and measures of a tooltip. Lengths are CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TooltipVisuals {
    /// `inverse_surface`: a tooltip lies over any content, so it is opaque.
    pub background: Rgba,
    /// The 1px edge, in the fill's colour.
    pub border: Rgba,
    pub border_width: f32,
    /// `inverse_on_surface`
    pub text: Rgba,
    /// The popover shadow of the theme.
    pub shadows: &'static [Shadow],
    /// `rounded-sm` (6).
    pub radius: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    /// `label-md`: 12/16 at semibold.
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: f32,
    /// The widest a tooltip gets, borders and padding included; longer text wraps.
    pub max_width: f32,
    /// How far right of the pointer's hot spot the tooltip starts, and how far below:
    /// clear of the arrow, as GTK places its tooltip.
    pub offset_x: f32,
    pub offset_y: f32,
}

impl TooltipVisuals {
    /// The widest line of text that fits a tooltip.
    pub fn max_text_width(&self) -> f32 {
        self.max_width - 2.0 * (self.padding_x + self.border_width)
    }

    /// The width of a tooltip whose text is `text_width` wide on one line: as wide
    /// as its text until [`Self::max_width`].
    pub fn width_for(&self, text_width: f32) -> f32 {
        let chrome = 2.0 * (self.padding_x + self.border_width);
        (text_width.max(0.0).ceil() + chrome).min(self.max_width)
    }
}

pub fn tooltip_visuals(tokens: &ThemeTokens) -> TooltipVisuals {
    let roles = &tokens.roles;
    TooltipVisuals {
        background: roles.inverse_surface,
        border: roles.inverse_surface,
        border_width: 1.0,
        text: roles.inverse_on_surface,
        shadows: tokens.shadows.popover,
        radius: RADII.sm,
        padding_x: 8.0,
        padding_y: 4.0,
        font_size: TYPOGRAPHY.label_md.size,
        line_height: TYPOGRAPHY.label_md.line_height_px(),
        font_weight: TYPOGRAPHY.weight_semibold,
        max_width: 320.0,
        offset_x: 8.0,
        offset_y: 18.0,
    }
}

/// The text of a tooltip as an element shows it: none for an empty `title`.
pub fn tooltip_text(text: &str) -> Option<&str> {
    (!text.trim().is_empty()).then_some(text)
}

/// The presses of the pointer on elements with a tooltip, for one pointer.
///
/// A press takes a tooltip away: the one that shows, and the one that waits for the
/// pointer to have rested long enough, as GTK cancels its tooltip on a press. The
/// toolkit that draws the tooltips keeps a waiting one through a press and shows it
/// afterwards, so the adapter asks here instead: an element takes a [`TooltipMark`]
/// each time it is drawn, hands it to the tooltip it asks for, and the tooltip shows
/// only while [`Self::allows`] the mark. A press makes every earlier mark stale, so a
/// tooltip that waited at the press never shows; and while a button is held nothing
/// shows at all, so none appears in the middle of a drag.
///
/// The marks say when a tooltip may show, not what it shows. A title can change long
/// after the press that caused it (a toggle whose state follows the reply to a
/// write), and a tooltip asked for between the press and the reply has a mark that
/// is allowed and was asked for with the old title. The adapter therefore gives a
/// tooltip no text of its own: it reads the title its element has whenever it is
/// drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TooltipPresses {
    count: u64,
    held: bool,
}

/// What an element with a tooltip remembers of [`TooltipPresses`] when it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooltipMark(u64);

impl TooltipPresses {
    /// A button of the pointer, any of them, went down on an element with a tooltip.
    pub fn press(&mut self) {
        self.count = self.count.wrapping_add(1);
        self.held = true;
    }

    /// The pointer moved over an element with a tooltip, with a button held or with
    /// none. A release alone changes nothing: tooltips stay away until the pointer
    /// has moved again.
    pub fn pointer_moved(&mut self, button_held: bool) {
        self.held = button_held;
    }

    /// The mark of an element that is drawn now.
    pub fn mark(&self) -> TooltipMark {
        TooltipMark(self.count)
    }

    /// Whether the tooltip of an element drawn at `mark` may show: no button is held
    /// and no press has happened since the element was drawn.
    pub fn allows(&self, mark: TooltipMark) -> bool {
        !self.held && mark.0 == self.count
    }
}

/// What a tooltip of the Solid interface shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooltipText {
    /// A text of the locale files; more than one key when the text follows a state.
    Keys(&'static [&'static str]),
    /// A value of the library: what it is.
    Data(&'static str),
}

/// One `title` attribute of the Solid interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooltipSite {
    /// The Solid source below `src`.
    pub solid: &'static str,
    /// The value of the attribute as the source writes it, white space collapsed.
    pub title: &'static str,
    pub text: TooltipText,
    /// The source below `media_tagger_gpui/src` that sets the same tooltip.
    pub gpui: &'static str,
}

const fn site(
    solid: &'static str,
    title: &'static str,
    text: TooltipText,
    gpui: &'static str,
) -> TooltipSite {
    TooltipSite {
        solid,
        title,
        text,
        gpui,
    }
}

use TooltipText::{Data, Keys};

/// Every `title` attribute of the Solid interface that is a tooltip, in the order of
/// the sources' paths.
pub const TOOLTIP_SITES: &[TooltipSite] = &[
    site(
        "app/AppGalleryView.tsx",
        r#"{t("topBar.openSettings")}"#,
        Keys(&["topBar.openSettings"]),
        "views/gallery.rs",
    ),
    site(
        "app/AppSettingsView.tsx",
        r#"{t("common.back")}"#,
        Keys(&["common.back"]),
        "views/settings.rs",
    ),
    site(
        "app/WindowControls.tsx",
        r#"{t("window.minimize")}"#,
        Keys(&["window.minimize"]),
        "views/chrome.rs",
    ),
    site(
        "app/WindowControls.tsx",
        r#"{t(state().maximized ? "window.restore" : "window.maximize")}"#,
        Keys(&["window.restore", "window.maximize"]),
        "views/chrome.rs",
    ),
    site(
        "app/WindowControls.tsx",
        r#"{t("window.close")}"#,
        Keys(&["window.close"]),
        "views/chrome.rs",
    ),
    site(
        "features/bulk/BulkDock.tsx",
        r#"{t( props.controller.allSelectedFavorites ? "bulk.favorite.remove" : "bulk.favorite.toggle" )}"#,
        Keys(&["bulk.favorite.remove", "bulk.favorite.toggle"]),
        "views/bulk_dock.rs",
    ),
    site(
        "features/bulk/BulkDock.tsx",
        r#"{t("bulk.dock.clearSelectionAria", { count: props.controller.selectedCount })}"#,
        Keys(&["bulk.dock.clearSelectionAria"]),
        "views/bulk_dock.rs",
    ),
    site(
        "features/bulk/BulkDock.tsx",
        r#"{t("bulk.groupModal.generateUuid")}"#,
        Keys(&["bulk.groupModal.generateUuid"]),
        "views/bulk_dock.rs",
    ),
    site(
        "features/bulk/GroupOrderBoard.tsx",
        "{asset()?.file_name}",
        Data("the file name of an order tile"),
        "views/bulk_dock/board.rs",
    ),
    site(
        "features/bulk/GroupOrderModal.tsx",
        "{visible().key}",
        Data("the key of the media group being ordered"),
        "views/bulk_dock.rs",
    ),
    site(
        "features/gallery/TileSizeSlider.tsx",
        "{bulkActionsToggleLabel()}",
        Keys(&["controls.disableBulkActions", "controls.enableBulkActions"]),
        "views/gallery/selection.rs",
    ),
    site(
        "features/lightbox/LightboxActionRail.tsx",
        r#"{ props.selected.is_favorite ? props.t("lightbox.favorite.on") : props.t("lightbox.favorite.off") }"#,
        Keys(&["lightbox.favorite.on", "lightbox.favorite.off"]),
        "views/lightbox/stage.rs",
    ),
    site(
        "features/lightbox/LightboxActionRail.tsx",
        r#"{props.t("lightbox.reset")}"#,
        Keys(&["lightbox.reset"]),
        "views/lightbox/stage.rs",
    ),
    site(
        "features/lightbox/LightboxActionRail.tsx",
        r#"{ props.isFullscreen ? props.t("lightbox.exitFullscreen") : props.t("lightbox.fullscreen") }"#,
        Keys(&["lightbox.exitFullscreen", "lightbox.fullscreen"]),
        "views/lightbox/stage.rs",
    ),
    site(
        "features/lightbox/LightboxActionRail.tsx",
        r#"{props.t("lightbox.deleteMedia")}"#,
        Keys(&["lightbox.deleteMedia"]),
        "views/lightbox/stage.rs",
    ),
    site(
        "features/lightbox/LightboxModal.tsx",
        r#"{t("lightbox.openPanel")}"#,
        Keys(&["lightbox.openPanel"]),
        "views/lightbox/stage.rs",
    ),
    site(
        "features/lightbox/LightboxModal.tsx",
        r#"{t("common.close")}"#,
        Keys(&["common.close"]),
        "views/lightbox/stage.rs",
    ),
    site(
        "features/lightbox/LightboxToolbar.tsx",
        "{props.selected.file_name}",
        Data("the file name of the open medium"),
        "views/lightbox/sidebar.rs",
    ),
    site(
        "features/lightbox/LightboxToolbar.tsx",
        r#"{props.t("lightbox.closePanel")}"#,
        Keys(&["lightbox.closePanel"]),
        "views/lightbox/sidebar.rs",
    ),
    site(
        "features/lightbox/LightboxToolbar.tsx",
        r#"{props.t("common.close")}"#,
        Keys(&["common.close"]),
        "views/lightbox/sidebar.rs",
    ),
    site(
        "features/lightbox/MediaGroupSetter.tsx",
        "{props.copyMediaGroupTitle}",
        Keys(&[
            "lightbox.copyMediaGroup.copied",
            "lightbox.copyMediaGroup.title",
            "lightbox.copyMediaGroup.unavailable",
        ]),
        "views/lightbox/sidebar.rs",
    ),
    site(
        "features/lightbox/MediaGroupSetter.tsx",
        r#"{t("bulk.groupModal.generateUuid")}"#,
        Keys(&["bulk.groupModal.generateUuid"]),
        "views/lightbox/sidebar.rs",
    ),
    site(
        "features/search/SearchTagatorWrapper.tsx",
        r#"{t("search.syntaxHint")}"#,
        Keys(&["search.syntaxHint"]),
        "views/search.rs",
    ),
    site(
        "features/search/SearchTagatorWrapper.tsx",
        r#"{t("search.clear")}"#,
        Keys(&["search.clear"]),
        "views/search.rs",
    ),
    site(
        "features/search/SearchTagatorWrapper.tsx",
        r#"{ props.favoritesOnly ? t("search.favoritesOnly.enabled") : t("search.favoritesOnly.label") }"#,
        Keys(&["search.favoritesOnly.enabled", "search.favoritesOnly.label"]),
        "views/search.rs",
    ),
    site(
        "features/search/tag-list/TagListChipList.tsx",
        "{title()}",
        Keys(&[
            "tagList.tagButtonTitle",
            "tagList.states.included",
            "tagList.states.excluded",
            "tagList.states.inactive",
        ]),
        "views/tag_list.rs",
    ),
    site(
        "features/search/tag-list/TagListModal.tsx",
        r#"{t("tagList.closeModal")}"#,
        Keys(&["tagList.closeModal"]),
        "views/tag_list.rs",
    ),
    site(
        "features/search/tag-list/TagListSearchLauncher.tsx",
        r#"{t("tagList.open")}"#,
        Keys(&["tagList.open"]),
        "views/tag_list.rs",
    ),
    site(
        "features/settings/sections/ScanSettingsSection.tsx",
        "{path}",
        Data("the path of a scan root"),
        "views/settings.rs",
    ),
];

/// A component of the Solid interface whose `title` property is not a tooltip, and the
/// line of its source that says what the property is instead.
pub const TITLE_PROPERTIES_THAT_ARE_NOT_TOOLTIPS: &[(&str, &str, &str)] = &[
    // A heading inside the alert.
    (
        "UiAlert",
        "ui/controls/UiAlert.tsx",
        r#"<p class="m-0 text-xs font-semibold leading-5 text-base-content">{props.title}</p>"#,
    ),
    // The accessible name of the video surface. The GPUI interface has no video player
    // yet (epic E21).
    (
        "LightboxVideoPlayer",
        "features/lightbox/video/LightboxVideoPlayer.tsx",
        "aria-label={props.title}",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        i18n::{I18n, Language, Params},
        theme::{Theme, DARK, LIGHT},
    };

    #[test]
    fn a_tooltip_is_drawn_from_the_tokens_of_its_theme() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let visuals = tooltip_visuals(tokens);
            assert_eq!(visuals.background, tokens.roles.inverse_surface);
            assert!(visuals.background.is_opaque(), "content shows through");
            assert_eq!(visuals.border, tokens.roles.inverse_surface);
            assert_eq!(visuals.text, tokens.roles.inverse_on_surface);
            assert_eq!(visuals.shadows, tokens.shadows.popover);
            assert_eq!(visuals.radius, RADII.sm);
            assert_eq!(
                (visuals.font_size, visuals.line_height, visuals.font_weight),
                (12.0, 16.0, TYPOGRAPHY.weight_semibold)
            );
        }
        assert_ne!(
            tooltip_visuals(&LIGHT).background,
            tooltip_visuals(&DARK).background
        );
        assert_ne!(tooltip_visuals(&LIGHT).text, tooltip_visuals(&DARK).text);
    }

    #[test]
    fn a_tooltip_is_as_wide_as_its_text_up_to_the_widest() {
        let visuals = tooltip_visuals(&DARK);
        assert_eq!(visuals.width_for(40.2), 41.0 + 18.0);
        assert_eq!(visuals.width_for(0.0), 18.0);
        assert_eq!(visuals.width_for(10_000.0), visuals.max_width);
        assert_eq!(visuals.max_text_width(), visuals.max_width - 18.0);
        assert_eq!(
            visuals.width_for(visuals.max_text_width()),
            visuals.max_width
        );
    }

    #[test]
    fn the_delay_is_the_one_of_a_gtk_tooltip() {
        assert_eq!(TOOLTIP_SHOW_DELAY, Duration::from_millis(500));
    }

    #[test]
    fn a_press_makes_the_marks_before_it_stale_for_good() {
        let mut presses = TooltipPresses::default();
        let before = presses.mark();
        assert!(presses.allows(before), "nothing was pressed");

        presses.press();
        assert!(!presses.allows(before));
        // Neither the release, which is no event here, nor a move brings it back: the
        // element had another text then.
        presses.pointer_moved(false);
        assert!(!presses.allows(before));
        presses.pointer_moved(false);
        assert!(!presses.allows(before));
    }

    #[test]
    fn an_element_drawn_after_a_press_waits_for_the_pointer_to_move_freely() {
        let mut presses = TooltipPresses::default();
        presses.press();
        let after = presses.mark();
        assert!(!presses.allows(after), "the button is held");
        // A drag: the pointer moves with the button held.
        presses.pointer_moved(true);
        assert!(!presses.allows(after));
        presses.pointer_moved(false);
        assert!(presses.allows(after));

        // The next press starts over, also for the mark of the press before.
        presses.press();
        assert!(!presses.allows(after));
        let last = presses.mark();
        assert_ne!(last, after);
        presses.pointer_moved(false);
        assert!(presses.allows(last) && !presses.allows(after));
    }

    #[test]
    fn a_drag_that_began_elsewhere_holds_tooltips_back_as_well() {
        let mut presses = TooltipPresses::default();
        let mark = presses.mark();
        presses.pointer_moved(true);
        assert!(!presses.allows(mark));
        assert_eq!(presses.mark(), mark, "a move is no press");
        presses.pointer_moved(false);
        assert!(presses.allows(mark));
    }

    #[test]
    fn an_empty_title_shows_no_tooltip() {
        assert_eq!(tooltip_text(""), None);
        assert_eq!(tooltip_text("  "), None);
        assert_eq!(tooltip_text("a.png"), Some("a.png"));
    }

    /// The inventory as it stood when the Solid sources were removed (E22): the test that
    /// read every `title` of those sources passed with exactly these sites.
    #[test]
    fn the_inventory_is_the_one_frozen_at_the_cutover() {
        assert_eq!(TOOLTIP_SITES.len(), 29);
        let mut pairs: Vec<(&str, &str)> = TOOLTIP_SITES
            .iter()
            .map(|site| (site.solid, site.title))
            .collect();
        pairs.sort();
        pairs.dedup();
        assert_eq!(pairs.len(), TOOLTIP_SITES.len(), "a title is listed twice");
        assert_eq!(
            TITLE_PROPERTIES_THAT_ARE_NOT_TOOLTIPS
                .iter()
                .map(|(component, _, _)| *component)
                .collect::<Vec<_>>(),
            ["UiAlert", "LightboxVideoPlayer"]
        );
    }

    #[test]
    fn every_listed_text_is_a_key_of_the_locale_files() {
        let i18n = I18n::new(Language::default());
        let params = Params::new().with_count(2);
        for site in TOOLTIP_SITES {
            let TooltipText::Keys(keys) = site.text else {
                continue;
            };
            assert!(!keys.is_empty(), "{}: no key", site.solid);
            for key in keys {
                assert!(
                    i18n.resolve(key, &params).is_some(),
                    "{}: {key} is not a text of the locale files",
                    site.solid
                );
            }
        }
    }

    #[test]
    fn sites_are_in_the_order_of_their_sources() {
        let files: Vec<&str> = TOOLTIP_SITES.iter().map(|site| site.solid).collect();
        let mut sorted = files.clone();
        sorted.sort();
        assert_eq!(files, sorted);
    }
}
