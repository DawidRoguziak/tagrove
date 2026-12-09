//! Import and export (`createImportExportSettings.ts`): the file dialogs an operation
//! asks the adapter for, the default names of exported files, and what the operations
//! report.
//!
//! The model never opens a dialog: it leaves a [`PathDialogRequest`] for the adapter
//! (`Settings::take_path_dialog_request`) and waits for
//! `SettingsInput::PathPicked`. A dialog that is cancelled ends its operation with a
//! cancellation line and without a backend call.

use media_tagger_core::models::{
    CsvImportSummary, DbBundleExportSummary, DbBundleImportSummary, DbBundleInspection,
};

use super::model::OperationId;
use crate::i18n::I18n;

/// Which dialog an operation waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathDialogKind {
    /// A save dialog. The suggested name is `<prefix>-<timestamp>.<extension>`
    /// ([`export_file_name`]); `extension` is also the dialog's file filter.
    SaveFile {
        prefix: &'static str,
        extension: &'static str,
    },
    /// One existing file with this extension.
    OpenFile { extension: &'static str },
    /// One existing folder.
    OpenFolder,
}

/// The title of a dialog, translated when the dialog opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogTitle {
    Key(&'static str),
    /// The target folder of one root of a backup: "Choose folder: <root>".
    MapRoot(String),
}

impl DialogTitle {
    pub fn resolve(&self, i18n: &I18n<'_>) -> String {
        match self {
            Self::Key(key) => i18n.t(key),
            Self::MapRoot(root) => format!("{}: {root}", i18n.t("settings.scan.chooseFolder")),
        }
    }
}

/// A file or folder dialog an operation waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathDialogRequest {
    pub op: OperationId,
    pub kind: PathDialogKind,
    pub title: DialogTitle,
}

/// The default name of a CSV export and of a backup archive.
pub const CSV_EXPORT_PREFIX: &str = "tags-export";
pub const BUNDLE_EXPORT_PREFIX: &str = "media-backup";

/// `formatExportTimestamp`: `YYYY-MM-DD_HH-mm`.
pub fn export_timestamp(year: i64, month: u32, day: u32, hours: u32, minutes: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}_{hours:02}-{minutes:02}")
}

/// The moment an export's default name is made for, as the adapter read it: the
/// model has no clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportClock {
    /// Seconds since 1970-01-01T00:00:00Z.
    pub unix_seconds: u64,
    /// How far the system's time zone is east of UTC at that moment, in seconds
    /// (`-Date.getTimezoneOffset() * 60`); `None` when the adapter could not tell,
    /// and the name then carries the time in UTC.
    pub utc_offset_seconds: Option<i32>,
}

impl ExportClock {
    /// `formatExportTimestamp(new Date())`: the wall-clock time of the system's time
    /// zone, or UTC without an offset.
    pub fn timestamp(self) -> String {
        match self.utc_offset_seconds {
            Some(offset) => local_export_timestamp(self.unix_seconds, offset),
            None => utc_export_timestamp(self.unix_seconds),
        }
    }
}

/// The timestamp of `unix_seconds` in UTC, for an adapter that cannot read the local
/// time.
pub fn utc_export_timestamp(unix_seconds: u64) -> String {
    local_export_timestamp(unix_seconds, 0)
}

/// The timestamp of `unix_seconds` on the wall clock of a time zone that is
/// `utc_offset_seconds` east of UTC (negative to the west), as the `getFullYear`,
/// `getMonth`, `getDate`, `getHours` and `getMinutes` of a JavaScript `Date` give it.
/// A moment the offset would put before 1970 is named 1970-01-01_00-00.
pub fn local_export_timestamp(unix_seconds: u64, utc_offset_seconds: i32) -> String {
    let local_seconds = i64::try_from(unix_seconds)
        .unwrap_or(i64::MAX)
        .saturating_add(i64::from(utc_offset_seconds))
        .max(0);
    let days = local_seconds / 86_400;
    let second_of_day = local_seconds % 86_400;
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    export_timestamp(
        year,
        month as u32,
        day as u32,
        (second_of_day / 3_600) as u32,
        (second_of_day % 3_600 / 60) as u32,
    )
}

/// `buildExportFileName`.
pub fn export_file_name(prefix: &str, timestamp: &str, extension: &str) -> String {
    format!("{prefix}-{timestamp}.{extension}")
}

/// `buildExportFileName(prefix, extension)` at the moment `clock` names: the name a
/// save dialog suggests.
pub fn export_file_name_at(prefix: &str, extension: &str, clock: ExportClock) -> String {
    export_file_name(prefix, &clock.timestamp(), extension)
}

/// What a CSV import did (`CsvImportSummary`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsvImported {
    pub rows_read: usize,
    pub rows_applied: usize,
    pub assets_matched: usize,
    pub assets_updated: usize,
}

impl From<&CsvImportSummary> for CsvImported {
    fn from(summary: &CsvImportSummary) -> Self {
        Self {
            rows_read: summary.rows_read,
            rows_applied: summary.rows_applied,
            assets_matched: summary.assets_matched,
            assets_updated: summary.assets_updated,
        }
    }
}

/// The files and thumbnails a backup export copied or a restore brought back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleCounts {
    pub files: usize,
    pub thumbnails: usize,
}

impl From<&DbBundleExportSummary> for BundleCounts {
    fn from(summary: &DbBundleExportSummary) -> Self {
        Self {
            files: summary.copied_files,
            thumbnails: summary.copied_thumbnails,
        }
    }
}

impl From<&DbBundleImportSummary> for BundleCounts {
    fn from(summary: &DbBundleImportSummary) -> Self {
        Self {
            files: summary.restored_files,
            thumbnails: summary.restored_thumbnails,
        }
    }
}

/// What a restore needs to know of an archive before it asks for confirmation
/// (`DbBundleInspection`): the scan roots it holds, and whether each needs a folder
/// on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleInspection {
    pub roots: Vec<String>,
    pub requires_mapping: bool,
}

impl From<DbBundleInspection> for BundleInspection {
    fn from(inspection: DbBundleInspection) -> Self {
        Self {
            roots: inspection.roots,
            requires_mapping: inspection.requires_mapping,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn an_export_is_named_after_its_minute() {
        let timestamp = export_timestamp(2026, 3, 7, 9, 5);
        assert_eq!(timestamp, "2026-03-07_09-05");
        assert_eq!(
            export_file_name(CSV_EXPORT_PREFIX, &timestamp, "csv"),
            "tags-export-2026-03-07_09-05.csv"
        );
        assert_eq!(
            export_file_name(BUNDLE_EXPORT_PREFIX, &timestamp, "zip"),
            "media-backup-2026-03-07_09-05.zip"
        );
    }

    // createImportExportSettings.ts, `formatExportTimestamp(new Date())`: the fields of
    // a `Date` are those of the system's time zone.
    #[test]
    fn a_local_timestamp_is_the_wall_clock_of_its_offset() {
        // 2026-11-24T12:34:00Z.
        const NOON: u64 = 1_795_523_640;
        assert_eq!(local_export_timestamp(NOON, 0), "2026-11-24_12-34");
        assert_eq!(local_export_timestamp(NOON, 3_600), "2026-11-24_13-34");
        assert_eq!(local_export_timestamp(NOON, -8 * 3_600), "2026-11-24_04-34");
        // A zone that is not a whole hour from UTC.
        assert_eq!(local_export_timestamp(NOON, 19_800), "2026-11-24_18-04");
        // The date is the local one on both sides of midnight.
        assert_eq!(local_export_timestamp(NOON, 12 * 3_600), "2026-11-25_00-34");
        assert_eq!(
            local_export_timestamp(NOON, -13 * 3_600),
            "2026-11-23_23-34"
        );
        // 2024-12-31T23:30:00Z: the year, the month and a leap day follow.
        assert_eq!(
            local_export_timestamp(1_735_687_800, 3_600),
            "2025-01-01_00-30"
        );
        // 2024-03-01T00:30:00Z, an hour to the west: the leap day.
        assert_eq!(
            local_export_timestamp(1_709_253_000, -3_600),
            "2024-02-29_23-30"
        );
        // Seconds are dropped, not rounded.
        assert_eq!(local_export_timestamp(NOON + 59, 0), "2026-11-24_12-34");
        // Before 1970 on the local clock: the first minute there is.
        assert_eq!(local_export_timestamp(0, -3_600), "1970-01-01_00-00");
    }

    // The civil date follows the century and the 400-year rules of the calendar: 2000 and
    // 2400 have a 29 February, 2100 and 2200 do not.
    #[test]
    fn a_local_timestamp_follows_the_leap_rules_of_the_calendar() {
        let cases = [
            (946_684_740, "1999-12-31_23-59"),
            (951_825_600, "2000-02-29_12-00"),
            (951_868_800, "2000-03-01_00-00"),
            (68_173_320, "1972-02-29_01-02"),
            (1_709_186_820, "2024-02-29_06-07"),
            (4_107_542_340, "2100-02-28_23-59"),
            (4_107_542_400, "2100-03-01_00-00"),
            (7_263_216_000, "2200-03-01_00-00"),
            (13_574_606_400, "2400-02-29_12-00"),
            (13_574_649_660, "2400-03-01_00-01"),
        ];
        for (seconds, expected) in cases {
            assert_eq!(local_export_timestamp(seconds, 0), expected, "{seconds}");
            assert_eq!(utc_export_timestamp(seconds), expected, "{seconds}");
        }
        // One day before 2100-03-01 in a zone a day to the west: still no 29 February.
        assert_eq!(
            local_export_timestamp(4_107_542_400, -86_400),
            "2100-02-28_00-00"
        );
    }

    #[test]
    fn a_clock_names_the_export_in_local_time_and_in_utc_without_an_offset() {
        let utc = ExportClock {
            unix_seconds: 1_795_523_640,
            utc_offset_seconds: None,
        };
        assert_eq!(utc.timestamp(), "2026-11-24_12-34");
        assert_eq!(
            export_file_name_at(CSV_EXPORT_PREFIX, "csv", utc),
            "tags-export-2026-11-24_12-34.csv"
        );
        let local = ExportClock {
            utc_offset_seconds: Some(3_600),
            ..utc
        };
        assert_eq!(
            export_file_name_at(BUNDLE_EXPORT_PREFIX, "zip", local),
            "media-backup-2026-11-24_13-34.zip"
        );
    }

    #[test]
    fn utc_timestamps_follow_the_calendar() {
        assert_eq!(utc_export_timestamp(0), "1970-01-01_00-00");
        // 2020-02-29T23:59:59Z and the second after it.
        assert_eq!(utc_export_timestamp(1_583_020_799), "2020-02-29_23-59");
        assert_eq!(utc_export_timestamp(1_583_020_800), "2020-03-01_00-00");
        // 2026-11-24T12:34:00Z.
        assert_eq!(utc_export_timestamp(1_795_523_640), "2026-11-24_12-34");
    }

    #[test]
    fn a_mapping_dialog_names_the_root_it_asks_for() {
        let i18n = I18n::new(Language::En);
        assert_eq!(
            DialogTitle::Key("settings.actions.dialogs.selectDbArchive").resolve(&i18n),
            "Select DB backup archive"
        );
        assert_eq!(
            DialogTitle::MapRoot("/media/photos".into()).resolve(&i18n),
            "Choose folder: /media/photos"
        );
    }
}
