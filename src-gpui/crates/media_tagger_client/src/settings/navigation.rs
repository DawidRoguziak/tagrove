//! The sections of the settings page and its navigation (`SettingsNavigation.tsx`).
//!
//! The navigation marks the section the reader is in: the last section whose top has
//! passed a line 24 px below the scroll margin, or the last section once the page is
//! scrolled to its end. A click scrolls its section to the scroll margin, where the
//! first section starts below the header (124 px from the page's top, design v2).
//!
//! What a click leaves marked ([`NavigationMark`]) follows the two handlers of
//! `SettingsNavigation.tsx`. The click handler scrolls and then marks the clicked
//! section. A click that moved the page is followed by a scroll event, whose handler
//! marks by position again, before the frame is painted: a section that reached the
//! scroll margin is the one the position rule marks anyway, and a section that could
//! not reach it, because the page ended first, gives way to the last section. A click
//! that moved nothing (the page already was where the click would bring it) fires no
//! scroll event, so the clicked section stays marked until the page scrolls or the
//! window is resized. A window that only moves is not resized: its viewport keeps its
//! size, the webview fires no `resize` event and the mark stays.

use crate::icons::IconName;

/// A section of the settings page, in page order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsSection {
    #[default]
    Scan,
    Appearance,
    Language,
    ImportExport,
    Duplicates,
    Danger,
    About,
}

impl SettingsSection {
    pub const ALL: [Self; 7] = [
        Self::Scan,
        Self::Appearance,
        Self::Language,
        Self::ImportExport,
        Self::Duplicates,
        Self::Danger,
        Self::About,
    ];

    /// The id of the section's anchor (`settings-<id>`).
    pub const fn id(self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::Appearance => "appearance",
            Self::Language => "language",
            Self::ImportExport => "import-export",
            Self::Duplicates => "duplicates",
            Self::Danger => "danger",
            Self::About => "about",
        }
    }

    /// The navigation's label, the heading of the section.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Scan => "settings.scan.heading",
            Self::Appearance => "settings.appearance.heading",
            Self::Language => "settings.language.heading",
            Self::ImportExport => "settings.importExport.heading",
            Self::Duplicates => "settings.duplicates.heading",
            Self::Danger => "settings.danger.heading",
            Self::About => "settings.about.heading",
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            Self::Scan => IconName::FolderOpen,
            Self::Appearance => IconName::Palette,
            Self::Language => IconName::Languages,
            Self::ImportExport => IconName::Swap,
            Self::Duplicates => IconName::Duplicates,
            Self::Danger => IconName::TrashX,
            Self::About => IconName::Info,
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Scan => 0,
            Self::Appearance => 1,
            Self::Language => 2,
            Self::ImportExport => 3,
            Self::Duplicates => 4,
            Self::Danger => 5,
            Self::About => 6,
        }
    }

    /// The section with this anchor id.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.id() == id)
    }
}

/// Where a section scrolled to by the navigation starts, from the top of the page:
/// where the first section starts at the top of the page, below the header.
pub const SCROLL_MARGIN_TOP: f32 = crate::shell::settings_header::BODY_TOP;
/// How far below the top of the page a section's top must have passed to be the
/// current one: 24 px below the scroll margin, as the Tauri page's line lay below its
/// margin.
pub const ACTIVE_LINE: f32 = SCROLL_MARGIN_TOP + 24.0;

/// Where the page is scrolled: every length in pixels, measured from the top of the
/// page (the window's top, where the Tauri page's scroll port begins).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollMetrics {
    /// How far the content is scrolled.
    pub offset: f32,
    /// The furthest it can be scrolled; 0 when everything fits.
    pub max_offset: f32,
}

impl ScrollMetrics {
    /// Scrolled to the end of a page that scrolls (`scrollTop + clientHeight >=
    /// scrollHeight - 1`).
    pub fn at_end(&self) -> bool {
        self.max_offset > 0.0 && self.offset >= self.max_offset - 1.0
    }
}

/// The section the navigation marks. `section_tops` are the tops of the sections in
/// page order, measured from the top of the page as they are drawn now (so they move
/// up as the page scrolls).
pub fn active_section(section_tops: &[f32], metrics: ScrollMetrics) -> SettingsSection {
    if metrics.at_end() {
        return SettingsSection::About;
    }
    section_tops
        .iter()
        .zip(SettingsSection::ALL)
        .rev()
        .find(|(top, _)| **top <= ACTIVE_LINE)
        .map(|(_, section)| section)
        .unwrap_or_default()
}

/// What a click on a navigation link leaves marked, until the page scrolls or the
/// window is resized (`activeSection` of `SettingsNavigation.tsx` between its click
/// handler and the next `scroll` or `resize` event).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NavigationMark {
    /// The clicked section and the scroll offset the click left the page at.
    clicked: Option<(SettingsSection, f32)>,
    /// The size of the window's viewport (width, height) as last told; `None` for a
    /// mark that was told none, whose first bounds change counts as a resize.
    viewport: Option<(f32, f32)>,
}

impl NavigationMark {
    /// The mark of a page in a window whose viewport is `viewport` (width, height).
    pub fn new(viewport: (f32, f32)) -> Self {
        Self {
            clicked: None,
            viewport: Some(viewport),
        }
    }

    /// A click on the link of `section` that scrolled the page from the offset
    /// `before` to `after`. A click that moved the page marks nothing of its own: the
    /// scroll event it fires marks by position. One that moved nothing marks its
    /// section.
    pub fn click(&mut self, section: SettingsSection, before: f32, after: f32) {
        self.clicked = (before == after).then_some((section, after));
    }

    /// The window's bounds changed and its viewport is now `viewport` (width, height).
    /// Another size is a resize: the page marks by position again (`resize` listener)
    /// and the answer is `true`. The same size is a window that only moved, which the
    /// webview reports with no `resize` event: the clicked section stays marked.
    pub fn window_bounds_changed(&mut self, viewport: (f32, f32)) -> bool {
        if self.viewport == Some(viewport) {
            return false;
        }
        self.viewport = Some(viewport);
        self.clicked = None;
        true
    }

    /// The section the navigation marks: the clicked one while the page is where the
    /// click left it, otherwise the one the position gives ([`active_section`]).
    /// `section_tops` that do not cover every section (a page not laid out yet) mark
    /// the first section.
    pub fn active(&self, section_tops: &[f32], metrics: ScrollMetrics) -> SettingsSection {
        if let Some((section, at)) = self.clicked {
            if at == metrics.offset {
                return section;
            }
        }
        if section_tops.len() < SettingsSection::ALL.len() {
            return SettingsSection::default();
        }
        active_section(section_tops, metrics)
    }
}

/// The scroll offset that brings a section whose top is `section_top` (from the top
/// of the page, as drawn at scroll offset `metrics.offset`) to the scroll margin,
/// within the page's range. `viewport_top` is where the scrolled area begins, below
/// a header that does not scroll.
pub fn scroll_target(section_top: f32, viewport_top: f32, metrics: ScrollMetrics) -> f32 {
    let margin = SCROLL_MARGIN_TOP.max(viewport_top);
    (metrics.offset + section_top - margin).clamp(0.0, metrics.max_offset.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn metrics(offset: f32, max_offset: f32) -> ScrollMetrics {
        ScrollMetrics { offset, max_offset }
    }

    #[test]
    fn sections_keep_the_order_and_ids_of_the_page() {
        let ids: Vec<_> = SettingsSection::ALL.iter().map(|s| s.id()).collect();
        assert_eq!(
            ids,
            [
                "scan",
                "appearance",
                "language",
                "import-export",
                "duplicates",
                "danger",
                "about"
            ]
        );
        for section in SettingsSection::ALL {
            assert_eq!(SettingsSection::from_id(section.id()), Some(section));
            assert_eq!(SettingsSection::ALL[section.index()], section);
        }
    }

    #[test]
    fn the_last_section_past_the_line_is_active() {
        let tops = [100.0, 400.0, 700.0, 900.0, 1100.0, 1300.0, 1500.0];
        assert_eq!(
            active_section(&tops, metrics(0.0, 1000.0)),
            SettingsSection::Scan
        );
        let scrolled = tops.map(|top| top - 290.0);
        assert_eq!(
            active_section(&scrolled, metrics(290.0, 1000.0)),
            SettingsSection::Appearance
        );
        // Nothing has passed the line: the first section.
        let low = tops.map(|top| top + 100.0);
        assert_eq!(
            active_section(&low, metrics(0.0, 0.0)),
            SettingsSection::Scan
        );
    }

    #[test]
    fn the_end_of_a_scrolling_page_marks_the_last_section() {
        let tops = [100.0, 400.0, 700.0, 900.0, 1100.0, 1300.0, 1500.0];
        assert_eq!(
            active_section(&tops, metrics(999.5, 1000.0)),
            SettingsSection::About
        );
        // A page that does not scroll is never at its end.
        assert_eq!(
            active_section(&tops, metrics(0.0, 0.0)),
            SettingsSection::Scan
        );
    }

    /// The tops of seven sections 200 px apart, the first at the scroll margin, drawn
    /// at scroll offset `offset`.
    fn tops_at(offset: f32) -> [f32; 7] {
        std::array::from_fn(|index| SCROLL_MARGIN_TOP + 200.0 * index as f32 - offset)
    }

    /// A click on `section` of a page whose sections are [`tops_at`], scrolled to
    /// `before` of at most `max`: where the page is afterwards and what is marked.
    fn click(
        mark: &mut NavigationMark,
        section: SettingsSection,
        before: f32,
        max: f32,
    ) -> (f32, SettingsSection) {
        let top = tops_at(before)[section.index()];
        let after = scroll_target(top, 80.0, metrics(before, max));
        mark.click(section, before, after);
        (after, mark.active(&tops_at(after), metrics(after, max)))
    }

    // SettingsNavigation.tsx: `scrollIntoView` then `setActiveSection(id)` in the click
    // handler, and `update` on the scroll event that follows a click that scrolled.
    #[test]
    fn a_click_that_brings_its_section_to_the_margin_marks_it() {
        let mut mark = NavigationMark::default();
        let (after, active) = click(&mut mark, SettingsSection::Language, 0.0, 1000.0);
        assert_eq!(after, 400.0);
        assert_eq!(active, SettingsSection::Language);
    }

    #[test]
    fn a_click_on_a_section_that_cannot_reach_the_margin_marks_the_last_section() {
        // The page ends at 900: "Danger zone" would need 1000.
        let mut mark = NavigationMark::default();
        let (after, active) = click(&mut mark, SettingsSection::Danger, 0.0, 900.0);
        assert_eq!(after, 900.0, "the page is at its end");
        assert!(tops_at(after)[SettingsSection::Danger.index()] > SCROLL_MARGIN_TOP);
        assert_eq!(
            active,
            SettingsSection::About,
            "the scroll event marks by position: the end of the page"
        );
    }

    #[test]
    fn a_click_that_scrolls_nothing_marks_its_section_until_the_page_moves() {
        // The page is at its end already, so the click on "Danger zone" fires no
        // scroll event and the click handler's mark stays.
        let mut mark = NavigationMark::default();
        let (after, active) = click(&mut mark, SettingsSection::Danger, 900.0, 900.0);
        assert_eq!(after, 900.0);
        assert_eq!(active, SettingsSection::Danger);
        // Drawn again where it is: still marked.
        assert_eq!(
            mark.active(&tops_at(900.0), metrics(900.0, 900.0)),
            SettingsSection::Danger
        );
        // Scrolled: the position decides, also back at the end.
        assert_eq!(
            mark.active(&tops_at(850.0), metrics(850.0, 900.0)),
            SettingsSection::Duplicates
        );
    }

    // SettingsNavigation.tsx listens to `scroll` and `resize` only; GPUI tells a bounds
    // observer of a window that moved as well.
    #[test]
    fn a_moved_window_keeps_the_clicked_section_and_a_resized_one_marks_by_position() {
        let at_end = |mark: &NavigationMark| mark.active(&tops_at(900.0), metrics(900.0, 900.0));
        let mut mark = NavigationMark::new((1280.0, 900.0));
        mark.click(SettingsSection::Danger, 900.0, 900.0);
        assert_eq!(at_end(&mark), SettingsSection::Danger);

        // Moved, as often as the platform tells of it: the same viewport.
        assert!(!mark.window_bounds_changed((1280.0, 900.0)));
        assert!(!mark.window_bounds_changed((1280.0, 900.0)));
        assert_eq!(
            at_end(&mark),
            SettingsSection::Danger,
            "a move keeps the mark"
        );

        // Resized in either direction: the position decides.
        assert!(mark.window_bounds_changed((1280.0, 840.0)));
        assert_eq!(at_end(&mark), SettingsSection::About);
        mark.click(SettingsSection::Danger, 900.0, 900.0);
        assert!(mark.window_bounds_changed((1200.0, 840.0)));
        assert_eq!(at_end(&mark), SettingsSection::About);

        // The new size is the one a later move is compared with.
        mark.click(SettingsSection::Danger, 900.0, 900.0);
        assert!(!mark.window_bounds_changed((1200.0, 840.0)));
        assert_eq!(at_end(&mark), SettingsSection::Danger);
        assert!(
            mark.window_bounds_changed((1280.0, 900.0)),
            "back at the first size"
        );
        assert_eq!(at_end(&mark), SettingsSection::About);
    }

    #[test]
    fn a_mark_that_was_told_no_viewport_takes_its_first_bounds_change_for_a_resize() {
        let mut mark = NavigationMark::default();
        mark.click(SettingsSection::Danger, 900.0, 900.0);
        assert!(mark.window_bounds_changed((1280.0, 900.0)));
        assert_eq!(
            mark.active(&tops_at(900.0), metrics(900.0, 900.0)),
            SettingsSection::About
        );
        mark.click(SettingsSection::Danger, 900.0, 900.0);
        assert!(!mark.window_bounds_changed((1280.0, 900.0)));
        assert_eq!(
            mark.active(&tops_at(900.0), metrics(900.0, 900.0)),
            SettingsSection::Danger
        );
    }

    #[test]
    fn a_page_that_is_not_laid_out_marks_the_first_or_the_clicked_section() {
        let mut mark = NavigationMark::default();
        assert_eq!(mark.active(&[], metrics(0.0, 0.0)), SettingsSection::Scan);
        mark.click(SettingsSection::Language, 0.0, 0.0);
        assert_eq!(
            mark.active(&[], metrics(0.0, 0.0)),
            SettingsSection::Language
        );
    }

    #[test]
    fn a_click_scrolls_the_section_to_the_margin_within_the_range() {
        assert_eq!(
            scroll_target(500.0, 80.0, metrics(0.0, 1000.0)),
            500.0 - SCROLL_MARGIN_TOP
        );
        assert_eq!(scroll_target(50.0, 80.0, metrics(0.0, 1000.0)), 0.0);
        assert_eq!(scroll_target(2000.0, 80.0, metrics(100.0, 1000.0)), 1000.0);
        // A header taller than the margin keeps the section below it.
        assert_eq!(scroll_target(500.0, 150.0, metrics(0.0, 1000.0)), 350.0);
    }
}
