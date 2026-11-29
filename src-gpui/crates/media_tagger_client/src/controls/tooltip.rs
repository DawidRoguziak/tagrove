//! The tooltip: the text an element shows while the pointer rests on it. The Solid
//! interface sets it with the `title` attribute and WebKitGTK draws GTK's tooltip; the
//! GPUI interface draws its own from the theme tokens, so it looks like the
//! application in both themes.
//!
//! [`TOOLTIP_SITES`] lists every `title` of the Solid sources with what it shows and
//! where the GPUI interface shows the same; a test reads the Solid sources and fails
//! when a site is added or removed without the list.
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
    /// `--surface-solid`: a tooltip lies over any content, so it is opaque.
    pub background: Rgba,
    /// `--border-strong`
    pub border: Rgba,
    pub border_width: f32,
    /// `--color-base-content`
    pub text: Rgba,
    /// `--shadow-popover`
    pub shadows: &'static [Shadow],
    /// `--radius-control`
    pub radius: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    /// `text-xs`
    pub font_size: f32,
    pub line_height: f32,
    /// The weight of body text.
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
    let colors = &tokens.colors;
    TooltipVisuals {
        background: colors.surface_solid,
        border: colors.border_strong,
        border_width: 1.0,
        text: colors.base_content,
        shadows: tokens.shadows.popover,
        radius: RADII.control,
        padding_x: 8.0,
        padding_y: 4.0,
        font_size: TYPOGRAPHY.xs.size,
        line_height: TYPOGRAPHY.xs.line_height_px(),
        font_weight: 400.0,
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
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::{
        i18n::{I18n, Language, Params},
        theme::{ThemeName, DARK, LIGHT},
    };

    #[test]
    fn a_tooltip_is_drawn_from_the_tokens_of_its_theme() {
        for theme in ThemeName::ALL {
            let tokens = theme.tokens();
            let visuals = tooltip_visuals(tokens);
            assert_eq!(visuals.background, tokens.colors.surface_solid);
            assert!(visuals.background.is_opaque(), "content shows through");
            assert_eq!(visuals.border, tokens.colors.border_strong);
            assert_eq!(visuals.text, tokens.colors.base_content);
            assert_eq!(visuals.shadows, tokens.shadows.popover);
            assert_eq!(visuals.radius, RADII.control);
            assert_eq!(
                (visuals.font_size, visuals.line_height),
                (TYPOGRAPHY.xs.size, TYPOGRAPHY.xs.line_height_px())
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

    fn solid_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src")
    }

    /// Every `.tsx` source of the Solid interface that is not a test, with its path
    /// below `src`.
    fn solid_sources() -> Vec<(String, String)> {
        fn walk(dir: &Path, root: &Path, found: &mut Vec<(String, String)>) {
            let entries =
                std::fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
            for entry in entries {
                let path = entry.expect("a directory entry").path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if path.is_dir() {
                    if name != "__tests__" && name != "test" {
                        walk(&path, root, found);
                    }
                } else if name.ends_with(".tsx") && !name.contains(".test.") {
                    let relative = path.strip_prefix(root).unwrap();
                    let relative = relative.to_string_lossy().replace('\\', "/");
                    let source = std::fs::read_to_string(&path)
                        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                    found.push((relative, source));
                }
            }
        }
        let root = solid_root().canonicalize().expect("the Solid sources");
        let mut found = Vec::new();
        walk(&root, &root, &mut found);
        found.sort();
        assert!(found.len() > 50, "the Solid sources moved: {}", found.len());
        found
    }

    /// The value that starts at `source`: a braced expression or a quoted string.
    fn attribute_value(source: &str) -> &str {
        let mut depth = 0usize;
        let quoted = source.starts_with('"');
        for (index, character) in source.char_indices() {
            match character {
                '"' if quoted && index > 0 => return &source[..=index],
                '{' if !quoted => depth += 1,
                '}' if !quoted => {
                    depth -= 1;
                    if depth == 0 {
                        return &source[..=index];
                    }
                }
                _ => {}
            }
        }
        panic!(
            "an attribute value that does not end: {}",
            &source[..40.min(source.len())]
        );
    }

    /// The name of the JSX element whose opening tag holds the byte `at`.
    fn element_at(source: &str, at: usize) -> &str {
        let before = &source[..at];
        let mut end = before.len();
        while let Some(open) = before[..end].rfind('<') {
            let name = &before[open + 1..];
            let length = name
                .find(|character: char| !character.is_ascii_alphanumeric())
                .unwrap_or(name.len());
            if length > 0 && name.as_bytes()[0].is_ascii_alphabetic() {
                return &name[..length];
            }
            end = open;
        }
        panic!("no element before byte {at}");
    }

    /// Every `title` attribute of the Solid sources: file, element, value.
    fn solid_titles() -> Vec<(String, String, String)> {
        let mut titles = Vec::new();
        for (file, source) in solid_sources() {
            let mut from = 0;
            while let Some(found) = source[from..].find("title=") {
                let at = from + found;
                from = at + "title=".len();
                let attribute = source[..at]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace);
                if !attribute {
                    continue;
                }
                let value = attribute_value(&source[from..]);
                let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
                titles.push((file.clone(), element_at(&source, at).to_owned(), value));
            }
        }
        titles
    }

    #[test]
    fn the_inventory_lists_every_title_of_the_solid_sources() {
        let not_tooltips: Vec<&str> = TITLE_PROPERTIES_THAT_ARE_NOT_TOOLTIPS
            .iter()
            .map(|(component, _, _)| *component)
            .collect();
        let mut found: Vec<(String, String)> = solid_titles()
            .into_iter()
            .filter(|(_, element, _)| !not_tooltips.contains(&element.as_str()))
            .map(|(file, _, value)| (file, value))
            .collect();
        found.sort();
        let mut listed: Vec<(String, String)> = TOOLTIP_SITES
            .iter()
            .map(|site| (site.solid.to_owned(), site.title.to_owned()))
            .collect();
        listed.sort();

        let missing: Vec<_> = found.iter().filter(|site| !listed.contains(site)).collect();
        let gone: Vec<_> = listed.iter().filter(|site| !found.contains(site)).collect();
        assert!(
            missing.is_empty() && gone.is_empty(),
            "TOOLTIP_SITES is out of step with the Solid sources.\n\
             A title the list does not have (add it, and its tooltip to the GPUI view): {missing:#?}\n\
             A listed title the sources no longer have (remove it, and its tooltip): {gone:#?}"
        );
        assert_eq!(found, listed, "a title is listed or set twice");
    }

    #[test]
    fn the_title_properties_that_are_not_tooltips_still_are_not() {
        let titles = solid_titles();
        for (component, file, line) in TITLE_PROPERTIES_THAT_ARE_NOT_TOOLTIPS {
            let source = std::fs::read_to_string(solid_root().join(file))
                .unwrap_or_else(|error| panic!("{file}: {error}"));
            assert!(source.contains(line), "{file} lost: {line}");
            assert!(
                titles.iter().any(|(_, element, _)| element == component),
                "{component} is no longer given a title"
            );
        }
        // An icon's `title` would be an SVG `<title>`, which is a tooltip too; nothing
        // sets one, or the inventory test above fails on it.
        assert!(titles.iter().all(|(_, element, _)| element != "UiIcon"));
    }

    #[test]
    fn the_solid_sources_have_no_other_kind_of_tooltip() {
        for (file, source) in solid_sources() {
            for other in ["data-tip", "tooltip", "<abbr", "setAttribute(\"title\""] {
                assert!(!source.contains(other), "{file} has {other}");
            }
            if file != "ui/controls/UiIcon.tsx" {
                assert!(!source.contains("<title"), "{file} has an SVG title");
            }
        }
        let styles = crate::controls::STYLESHEET;
        assert!(!styles.contains("tooltip") && !styles.contains("data-tip"));
    }

    #[test]
    fn every_listed_text_is_a_key_the_solid_sources_name() {
        let i18n = I18n::new(Language::default());
        let sources = solid_sources();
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
                assert!(
                    sources.iter().any(|(_, source)| source.contains(key)),
                    "{}: no Solid source names {key}",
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
