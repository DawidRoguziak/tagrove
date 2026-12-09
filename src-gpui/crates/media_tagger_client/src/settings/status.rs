//! The status line of a settings section (`statusMessage.ts`,
//! `operationStateService.ts`, `SectionOperationStatus.tsx`).
//!
//! A message is stored as data and translated each time it is shown, so a pending
//! line, a progress line, a summary or an error follows a language switch.

use media_tagger_core::models::{ScanCompletion, ScanProgress, ScanSummary};

use super::{
    progress::{progress_message, thumbnail_summary, ThumbnailCounts},
    scan::folder_add_message,
    transfer::{csv_exported_message, csv_imported_message, CsvExported, CsvImported, DialogTitle},
};
use crate::i18n::{I18n, Params};

/// The sections with an operation status (`SettingsOperationSection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperationSection {
    Scan,
    ImportExport,
    Danger,
    Duplicates,
    /// Renaming, merging and deleting a tag on the tags page.
    Tags,
}

impl OperationSection {
    pub const ALL: [Self; 5] = [
        Self::Scan,
        Self::ImportExport,
        Self::Danger,
        Self::Duplicates,
        Self::Tags,
    ];

    /// `SECTION_READY_MESSAGE_KEYS`: the line of a section with nothing running.
    pub const fn ready_key(self) -> &'static str {
        match self {
            Self::Scan => "settings.status.ready.scan",
            Self::ImportExport => "settings.status.ready.importExport",
            Self::Danger => "settings.status.ready.danger",
            Self::Duplicates => "settings.status.ready.duplicates",
            Self::Tags => "settings.status.ready.tags",
        }
    }

    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Scan => 0,
            Self::ImportExport => 1,
            Self::Danger => 2,
            Self::Duplicates => 3,
            Self::Tags => 4,
        }
    }

    /// The settings page the section's status is shown on.
    pub const fn page(self) -> super::SettingsSection {
        use super::SettingsSection as Page;
        match self {
            Self::Scan => Page::Scan,
            Self::ImportExport => Page::ImportExport,
            Self::Danger => Page::Danger,
            Self::Duplicates => Page::Duplicates,
            Self::Tags => Page::Tags,
        }
    }
}

/// A progress event as a section keeps it: `ScanProgress` with equality.
#[derive(Debug, Clone)]
pub struct ProgressEvent(pub ScanProgress);

impl PartialEq for ProgressEvent {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (&self.0, &other.0);
        a.phase == b.phase
            && a.processed == b.processed
            && a.total == b.total
            && a.message == b.message
    }
}

impl std::ops::Deref for ProgressEvent {
    type Target = ScanProgress;

    fn deref(&self) -> &ScanProgress {
        &self.0
    }
}

/// A status line, untranslated.
#[derive(Debug, Clone, PartialEq)]
pub enum StatusMessage {
    /// The section's ready line.
    Ready(OperationSection),
    /// Literal text (the startup scan without work leaves the line empty).
    Text(String),
    /// A locale key with its parameters.
    Key { key: &'static str, params: Params },
    /// The live line of a progress event.
    Progress(ProgressEvent),
    /// `formatScanSummary`.
    ScanSummary {
        partial: bool,
        indexed: usize,
        removed: usize,
        failed: usize,
    },
    /// `formatThumbnailSummary` with the locale key of its label.
    ThumbnailSummary {
        label_key: &'static str,
        counts: ThumbnailCounts,
    },
    /// `formatFolderAddMessage`.
    FoldersAdded {
        selected: Vec<String>,
        added: Vec<String>,
        skipped: usize,
    },
    /// The summary of a tags export: the rows and the definitions it carries.
    CsvExported(CsvExported),
    /// The summary of a tags import: the rows and what its definitions did.
    CsvImported(CsvImported),
    /// `<prefix>: <detail>`. The detail is the backend's text, translated when it
    /// names a locale key (`translateBackendText`), unless `raw`.
    Failed {
        prefix: &'static str,
        detail: String,
        raw: bool,
    },
    /// The title of the file dialog an operation waits for, where the dialog cannot
    /// show it itself.
    Dialog(DialogTitle),
    /// `<prefix>: <text of key>`: an error the interface found itself.
    FailedKey {
        prefix: &'static str,
        key: &'static str,
        params: Params,
    },
    /// A committed duplicate batch: how many changes were applied and how many groups
    /// are left, and how many of the files were already gone.
    DuplicatesApplied {
        changes: usize,
        groups: usize,
        source_missing: usize,
    },
    /// A duplicate batch that could not be undone completely: the assets with a
    /// reported recovery path.
    DuplicateRecovery { items: Vec<(i64, String)> },
}

impl StatusMessage {
    /// A locale key without parameters.
    pub fn key(key: &'static str) -> Self {
        Self::Key {
            key,
            params: Params::new(),
        }
    }

    pub fn key_with(key: &'static str, params: Params) -> Self {
        Self::Key { key, params }
    }

    pub fn scan_summary(summary: &ScanSummary) -> Self {
        Self::ScanSummary {
            partial: matches!(summary.completion, ScanCompletion::Partial),
            indexed: summary.indexed,
            removed: summary.removed,
            failed: summary.failed,
        }
    }

    /// An error line whose detail is backend text.
    pub fn failed(prefix: &'static str, detail: impl Into<String>) -> Self {
        Self::Failed {
            prefix,
            detail: detail.into(),
            raw: false,
        }
    }

    /// The locale key of a line that is not an error (`operation.summaryKey` of the
    /// E2E probe): the key the line is made from, or the key of its main text. `None`
    /// for literal text and for an error.
    pub fn summary_key(&self) -> Option<&'static str> {
        match self {
            Self::Ready(section) => Some(section.ready_key()),
            Self::Text(_) | Self::Failed { .. } | Self::FailedKey { .. } => None,
            Self::Key { key, .. } => Some(key),
            Self::Progress(progress) => super::progress::phase_key(&progress.phase),
            Self::ScanSummary { partial, .. } => Some(if *partial {
                "settings.actions.summary.doneIndexedPartial"
            } else {
                "settings.actions.summary.doneIndexed"
            }),
            Self::ThumbnailSummary { label_key, .. } => Some(label_key),
            Self::FoldersAdded { added, skipped, .. } => {
                Some(super::scan::folder_add_key(added.len(), *skipped))
            }
            Self::CsvExported(_) => Some("settings.actions.summary.csvExported"),
            Self::CsvImported(_) => Some("settings.actions.summary.csvImported"),
            Self::Dialog(title) => Some(match title {
                DialogTitle::Key(key) => key,
                DialogTitle::MapRoot(_) => "settings.scan.chooseFolder",
            }),
            Self::DuplicatesApplied { .. } => Some("settings.actions.summary.duplicateApplied"),
            Self::DuplicateRecovery { .. } => {
                Some("settings.actions.summary.duplicateRecoveryRequired")
            }
        }
    }

    /// The locale key of an error line (`operation.errorKey` of the E2E probe): the
    /// prefix of an error whose detail is the backend's text, the key of an error the
    /// interface found itself. `None` for every other line.
    pub fn error_key(&self) -> Option<&'static str> {
        match self {
            Self::Failed { prefix, .. } => Some(prefix),
            Self::FailedKey { key, .. } => Some(key),
            _ => None,
        }
    }

    /// The line in the language of `i18n`.
    pub fn resolve(&self, i18n: &I18n<'_>) -> String {
        match self {
            Self::Ready(section) => i18n.t(section.ready_key()),
            Self::Text(text) => text.clone(),
            Self::Key { key, params } => i18n.t_with(key, params),
            Self::Progress(progress) => progress_message(progress, i18n),
            Self::ScanSummary {
                partial,
                indexed,
                removed,
                failed,
            } => i18n.t_with(
                if *partial {
                    "settings.actions.summary.doneIndexedPartial"
                } else {
                    "settings.actions.summary.doneIndexed"
                },
                &Params::new()
                    .with("indexed", indexed)
                    .with("removed", removed)
                    .with("failed", failed),
            ),
            Self::ThumbnailSummary { label_key, counts } => {
                thumbnail_summary(&i18n.t(label_key), counts, i18n)
            }
            Self::FoldersAdded {
                selected,
                added,
                skipped,
            } => folder_add_message(i18n, selected, added, *skipped),
            Self::Failed {
                prefix,
                detail,
                raw,
            } => {
                let detail = if *raw {
                    detail.clone()
                } else {
                    i18n.backend_text(detail)
                };
                format!("{}: {detail}", i18n.t(prefix))
            }
            Self::CsvExported(exported) => csv_exported_message(exported, i18n),
            Self::CsvImported(imported) => csv_imported_message(imported, i18n),
            Self::Dialog(title) => title.resolve(i18n),
            Self::FailedKey {
                prefix,
                key,
                params,
            } => format!("{}: {}", i18n.t(prefix), i18n.t_with(key, params)),
            Self::DuplicatesApplied {
                changes,
                groups,
                source_missing,
            } => {
                let applied = i18n.t_with(
                    "settings.actions.summary.duplicateApplied",
                    &Params::new()
                        .with_count(count(*changes))
                        .with("groups", groups),
                );
                if *source_missing > 0 {
                    format!(
                        "{applied} {} ({source_missing})",
                        i18n.t("lightbox.deleteConfirm.sourceMissing")
                    )
                } else {
                    applied
                }
            }
            Self::DuplicateRecovery { items } => {
                let details = items
                    .iter()
                    .map(|(asset_id, path)| format!("#{asset_id}: {path}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                format!(
                    "{} {details}",
                    i18n.t_with(
                        "settings.actions.summary.duplicateRecoveryRequired",
                        &Params::new().with_count(count(items.len())),
                    )
                )
                .trim()
                .to_owned()
            }
        }
    }
}

fn count(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// What a section shows below its actions: a spinner while its operation runs, the
/// line, and a progress bar while progress is known (`SectionStatusState`).
#[derive(Debug, Clone, PartialEq)]
pub struct SectionStatus {
    pub loading: bool,
    pub message: StatusMessage,
    pub progress: Option<ProgressEvent>,
}

impl SectionStatus {
    /// `createSectionStatusState`: idle, with the ready line.
    pub fn ready(section: OperationSection) -> Self {
        Self {
            loading: false,
            message: StatusMessage::Ready(section),
            progress: None,
        }
    }
}

/// The progress bar of a status: `value` is `None` (indeterminate) while the total
/// is unknown, and `max` is at least 1 (`SectionOperationStatus.tsx`).
pub fn progress_bar(progress: &ScanProgress) -> (Option<usize>, usize) {
    let value = (progress.total > 0).then_some(progress.processed);
    (value, progress.total.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;
    use crate::settings::SettingsSection;

    #[test]
    fn every_status_is_shown_on_the_page_of_its_name() {
        let pages = OperationSection::ALL.map(OperationSection::page);
        assert_eq!(
            pages,
            [
                SettingsSection::Scan,
                SettingsSection::ImportExport,
                SettingsSection::Danger,
                SettingsSection::Duplicates,
                SettingsSection::Tags,
            ]
        );
    }

    // Two events are equal only when phase, counts and message all agree.
    #[test]
    fn a_progress_event_differs_from_another_in_each_single_field() {
        let event = |phase: &str, processed: usize, total: usize, message: &str| {
            ProgressEvent(ScanProgress {
                phase: phase.to_owned(),
                processed,
                total,
                message: message.to_owned(),
            })
        };
        let base = event("scanning", 3, 9, "message");
        assert_eq!(base, event("scanning", 3, 9, "message"));
        assert_ne!(base, event("cleanup", 3, 9, "message"));
        assert_ne!(base, event("scanning", 4, 9, "message"));
        assert_ne!(base, event("scanning", 3, 10, "message"));
        assert_ne!(base, event("scanning", 3, 9, "other"));
    }

    #[test]
    fn every_section_starts_ready_and_its_line_follows_the_language() {
        for section in OperationSection::ALL {
            let status = SectionStatus::ready(section);
            assert!(!status.loading && status.progress.is_none());
            let english = status.message.resolve(&I18n::new(Language::En));
            let polish = status.message.resolve(&I18n::new(Language::Pl));
            assert!(!english.is_empty());
            assert_ne!(english, polish, "{section:?}");
        }
    }

    #[test]
    fn an_error_line_translates_a_backend_key_unless_it_is_raw() {
        let i18n = I18n::new(Language::En);
        assert_eq!(
            StatusMessage::failed(
                "settings.actions.errorPrefix.rescan",
                "i18n:common.libraryBusy"
            )
            .resolve(&i18n),
            "Rescan error: A scan or another library operation is running. Try again when it finishes."
        );
        assert_eq!(
            StatusMessage::Failed {
                prefix: "settings.actions.errorPrefix.cancelThumbRender",
                detail: "i18n:common.loading".into(),
                raw: true,
            }
            .resolve(&i18n),
            "Cancel thumbnail render error: i18n:common.loading"
        );
    }

    #[test]
    fn a_progress_bar_without_a_total_is_indeterminate() {
        let progress = |processed, total| ScanProgress {
            phase: "scanning".into(),
            processed,
            total,
            message: String::new(),
        };
        assert_eq!(progress_bar(&progress(3, 9)), (Some(3), 9));
        assert_eq!(progress_bar(&progress(0, 0)), (None, 1));
    }
}
