//! The pages of the settings and their navigation (Design System v3.1 Split-Pane, ADR 0086).
//!
//! The settings show one page at a time (ADR 0075): each link of the left 232 px rail
//! shows its page and marks it, grouped into General, Library, and System (D13). The page
//! shown is kept by the runtime (`AppRuntime::settings_page`), so the settings open on the
//! page they were left on; "Add first folder" opens the scan page. The ids are those of
//! the anchors (`settings-<id>`), and the window driver names the links by them
//! (`settings-nav:<id>`).

use crate::icons::IconName;

/// Where a page's content starts from the top of the window: below the 44 px canvas
/// top bar and the 12 px top content padding (`56px`).
pub const PAGE_TOP: f32 = crate::settings::layout::PAGE_TOP;

/// Navigation groups in the left 232 px Split-Pane rail (D13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsGroup {
    General,
    Library,
    System,
}

impl SettingsGroup {
    pub const ALL: [Self; 3] = [Self::General, Self::Library, Self::System];

    /// The locale key of the uppercase group heading.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::General => "settings.nav.general",
            Self::Library => "settings.nav.library",
            Self::System => "settings.nav.system",
        }
    }

    /// Sections belonging to this group, in navigation order.
    pub const fn sections(self) -> &'static [SettingsSection] {
        match self {
            Self::General => &[
                SettingsSection::Scan,
                SettingsSection::Appearance,
                SettingsSection::Language,
            ],
            Self::Library => &[
                SettingsSection::Tags,
                SettingsSection::Duplicates,
                SettingsSection::ImportExport,
            ],
            Self::System => &[SettingsSection::Danger, SettingsSection::About],
        }
    }
}

/// A page of the settings, in the order of the Split-Pane navigation (D13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsSection {
    #[default]
    Scan,
    Appearance,
    Language,
    /// The tags page (tags v2, ADR 0080): categories, every tag and the edit modal.
    Tags,
    Duplicates,
    ImportExport,
    Danger,
    About,
}

impl SettingsSection {
    pub const ALL: [Self; 8] = [
        Self::Scan,
        Self::Appearance,
        Self::Language,
        Self::Tags,
        Self::Duplicates,
        Self::ImportExport,
        Self::Danger,
        Self::About,
    ];

    /// The navigation group that owns this section.
    pub const fn group(self) -> SettingsGroup {
        match self {
            Self::Scan | Self::Appearance | Self::Language => SettingsGroup::General,
            Self::Tags | Self::Duplicates | Self::ImportExport => SettingsGroup::Library,
            Self::Danger | Self::About => SettingsGroup::System,
        }
    }

    /// The id of the section's anchor (`settings-<id>`).
    pub const fn id(self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::Appearance => "appearance",
            Self::Language => "language",
            Self::Tags => "tags",
            Self::Duplicates => "duplicates",
            Self::ImportExport => "import-export",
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
            Self::Tags => "settings.tags.heading",
            Self::Duplicates => "settings.duplicates.heading",
            Self::ImportExport => "settings.importExport.heading",
            Self::Danger => "settings.danger.heading",
            Self::About => "settings.about.heading",
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            Self::Scan => IconName::FolderOpen,
            Self::Appearance => IconName::Palette,
            Self::Language => IconName::Languages,
            Self::Tags => IconName::Tag,
            Self::Duplicates => IconName::Duplicates,
            Self::ImportExport => IconName::Swap,
            Self::Danger => IconName::TrashX,
            Self::About => IconName::Info,
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Scan => 0,
            Self::Appearance => 1,
            Self::Language => 2,
            Self::Tags => 3,
            Self::Duplicates => 4,
            Self::ImportExport => 5,
            Self::Danger => 6,
            Self::About => 7,
        }
    }

    /// The section with this anchor id.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.id() == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_keep_the_order_groups_and_ids_of_the_split_pane() {
        let ids: Vec<_> = SettingsSection::ALL.iter().map(|s| s.id()).collect();
        assert_eq!(
            ids,
            [
                "scan",
                "appearance",
                "language",
                "tags",
                "duplicates",
                "import-export",
                "danger",
                "about"
            ]
        );
        for section in SettingsSection::ALL {
            assert_eq!(SettingsSection::from_id(section.id()), Some(section));
            assert_eq!(SettingsSection::ALL[section.index()], section);
        }
        let grouped: Vec<SettingsSection> = SettingsGroup::ALL
            .into_iter()
            .flat_map(|group| {
                group.sections().iter().copied().inspect(move |section| {
                    assert_eq!(section.group(), group);
                })
            })
            .collect();
        assert_eq!(grouped, SettingsSection::ALL);
    }

    // The navigation's label is the heading of the section it opens, and every group
    // label exists in English.
    #[test]
    fn sections_and_groups_have_english_labels() {
        let i18n = crate::i18n::I18n::new(crate::i18n::Language::En);
        let group_labels: Vec<_> = SettingsGroup::ALL
            .iter()
            .map(|group| i18n.t(group.label_key()))
            .collect();
        assert_eq!(group_labels, ["General", "Library", "System"]);

        let labels: Vec<_> = SettingsSection::ALL
            .iter()
            .map(|section| i18n.t(section.label_key()))
            .collect();
        assert_eq!(
            labels,
            [
                "Scan settings",
                "Appearance",
                "Language",
                "Tags",
                "Duplicate manager",
                "Import / Export",
                "Danger zone",
                "About"
            ]
        );
    }
}
