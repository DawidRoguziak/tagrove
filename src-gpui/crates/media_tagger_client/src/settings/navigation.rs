//! The pages of the settings and their navigation.
//!
//! The settings show one page at a time: a link of the navigation shows its page and
//! marks it. The page shown is kept by the runtime (`AppRuntime::settings_page`), so
//! the settings open on the page they were left on; "Add first folder" opens the scan
//! page. The ids are those of the former single page's anchors (`settings-<id>`), and
//! the window driver names the links by them (`settings-nav:<id>`).

use crate::icons::IconName;

/// Where a page starts, from the top of the window: below the header card.
pub const PAGE_TOP: f32 = crate::shell::settings_header::BODY_TOP;

/// A page of the settings, in the order of the navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsSection {
    #[default]
    Scan,
    Appearance,
    Language,
    ImportExport,
    Duplicates,
    /// The tags page (tags v2, ADR 0080): categories, every tag and the edit modal.
    Tags,
    Danger,
    About,
}

impl SettingsSection {
    pub const ALL: [Self; 8] = [
        Self::Scan,
        Self::Appearance,
        Self::Language,
        Self::ImportExport,
        Self::Duplicates,
        Self::Tags,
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
            Self::Tags => "tags",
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
            Self::Tags => "settings.tags.heading",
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
            Self::Tags => IconName::Tag,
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
            Self::Tags => 5,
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
                "tags",
                "danger",
                "about"
            ]
        );
        for section in SettingsSection::ALL {
            assert_eq!(SettingsSection::from_id(section.id()), Some(section));
            assert_eq!(SettingsSection::ALL[section.index()], section);
        }
    }

    // The navigation's label is the heading of the section it opens.
    #[test]
    fn a_section_is_labelled_with_its_own_heading() {
        let i18n = crate::i18n::I18n::new(crate::i18n::Language::En);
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
                "Import / Export",
                "Duplicate manager",
                "Tags",
                "Danger zone",
                "About"
            ]
        );
    }
}
