//! The file format of a metadata export (ADR 0084): entry names, headers, limits, the
//! manifest, the `#RRGGBBAA` colours and the parser every table shares.

use std::{cell::Cell, io::Read};

use crate::error::{AppError, AppResult};

/// `manifest.json`'s `format`: the file is one of ours.
pub(super) const FORMAT_ID: &str = "io.github.mediatagger.tags-export";
/// The newest version this build reads (and writes).
pub(super) const FORMAT_VERSION: u64 = 1;

pub(super) const MANIFEST: &str = "manifest.json";
pub(super) const ASSETS: &str = "assets.csv";
pub(super) const CATEGORIES: &str = "categories.csv";
pub(super) const TAGS: &str = "tags.csv";
pub(super) const META_TAGS: &str = "meta_tags.csv";
pub(super) const ICON_DIR: &str = "icons/";

pub(super) const CATEGORY_HEADERS: [&str; 4] = ["name", "position", "text_color", "bg_color"];
pub(super) const TAG_HEADERS: [&str; 5] = ["name", "category", "text_color", "bg_color", "icon"];
pub(super) const META_TAG_HEADERS: [&str; 2] = ["tag", "meta_tag"];

/// The limits of an archive, far below a backup's. Tests pass smaller ones.
#[derive(Debug, Clone, Copy)]
pub(super) struct Limits {
    pub max_archive_bytes: u64,
    pub max_entries: u64,
    /// `assets.csv` unpacked.
    pub max_assets_bytes: u64,
    pub max_assets_records: usize,
    /// Each of the other CSV files unpacked.
    pub max_table_bytes: u64,
    pub max_table_records: usize,
    pub max_manifest_bytes: u64,
    pub max_icon_bytes: u64,
    /// Everything read from the archive, summed.
    pub max_expanded_bytes: u64,
    pub max_field_bytes: usize,
}

impl Limits {
    pub(super) const DEFAULT: Limits = Limits {
        max_archive_bytes: 4 * 1024 * 1024 * 1024,
        max_entries: 2_000_000 + 3,
        max_assets_bytes: 4 * 1024 * 1024 * 1024,
        max_assets_records: 2_000_000,
        max_table_bytes: 256 * 1024 * 1024,
        max_table_records: 2_000_000,
        max_manifest_bytes: 64 * 1024,
        max_icon_bytes: 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024 * 1024,
        max_field_bytes: 1024 * 1024,
    };
}

/// The `manifest.json` of an export written now.
pub(super) fn manifest_json() -> String {
    serde_json::json!({
        "format": FORMAT_ID,
        "version": FORMAT_VERSION,
        "exported_at": rfc3339_utc(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs()),
        ),
    })
    .to_string()
}

/// Checks a manifest: ours, and a version this build reads. Other fields are ignored.
pub(super) fn check_manifest(bytes: &[u8]) -> AppResult<()> {
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("{MANIFEST} is not valid JSON: {error}"))?;
    if value.get("format").and_then(serde_json::Value::as_str) != Some(FORMAT_ID) {
        return Err(format!("{MANIFEST} is not a Tagrove metadata export").into());
    }
    match value.get("version").and_then(serde_json::Value::as_u64) {
        Some(0) | None => Err(format!("{MANIFEST} has no valid version").into()),
        Some(version) if version > FORMAT_VERSION => Err(format!(
            "The metadata export has version {version}; this build reads up to {FORMAT_VERSION}"
        )
        .into()),
        Some(_) => Ok(()),
    }
}

/// `1970-01-01T00:00:00Z` style UTC time of a Unix timestamp (civil-from-days).
pub(super) fn rfc3339_utc(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64;
    let seconds = unix_seconds % 86_400;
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
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3_600,
        seconds % 3_600 / 60,
        seconds % 60
    )
}

/// `#RRGGBBAA` (upper case) for a stored colour; empty for none (the theme's look).
pub(super) fn format_color(value: Option<u32>) -> String {
    value.map_or_else(String::new, |color| format!("#{color:08X}"))
}

/// A colour cell: empty (none) or `#RRGGBBAA`, hex digits of either case.
pub(super) fn parse_color(raw: &str) -> Result<Option<u32>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let digits = raw.strip_prefix('#').unwrap_or("");
    if digits.len() != 8 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("invalid colour '{raw}' (expected #RRGGBBAA)"));
    }
    u32::from_str_radix(digits, 16)
        .map(Some)
        .map_err(|_| format!("invalid colour '{raw}' (expected #RRGGBBAA)"))
}

/// A colour of the database as a `u32`; a value outside the range cannot be exported.
pub(super) fn stored_color(value: Option<i64>) -> AppResult<Option<u32>> {
    value
        .map(|value| {
            u32::try_from(value)
                .map_err(|_| AppError::from(format!("invalid stored colour {value}")))
        })
        .transpose()
}

/// Whether a icon entry name is `icons/<file>` with no further path.
pub(super) fn is_icon_entry_name(name: &str) -> bool {
    name.strip_prefix(ICON_DIR).is_some_and(|rest| {
        !rest.is_empty()
            && rest != "."
            && rest != ".."
            && !rest.contains(['/', '\\'])
            && !rest.chars().any(char::is_control)
    })
}

/// A reader bounded by the entry's own limit and by what is left of the archive's total
/// (`budget`, shared by every entry read): a byte past either is an error, so a lying
/// archive cannot expand beyond the limits.
pub(super) struct BudgetReader<'a, R> {
    inner: R,
    entry_remaining: u64,
    budget: &'a Cell<u64>,
}

impl<'a, R> BudgetReader<'a, R> {
    pub(super) fn new(inner: R, entry_limit: u64, budget: &'a Cell<u64>) -> Self {
        Self {
            inner,
            entry_remaining: entry_limit,
            budget,
        }
    }
}

impl<R: Read> Read for BudgetReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let allowed = self.entry_remaining.min(self.budget.get());
        if allowed == 0 {
            let mut probe = [0];
            return if self.inner.read(&mut probe)? == 0 {
                Ok(0)
            } else {
                Err(std::io::Error::other("archive entry size limit exceeded"))
            };
        }
        let length = buf.len().min(allowed.min(usize::MAX as u64) as usize);
        let count = self.inner.read(&mut buf[..length])?;
        self.entry_remaining -= count as u64;
        self.budget.set(self.budget.get() - count as u64);
        Ok(count)
    }
}

/// Parses a CSV table whose columns are `headers`: matched without regard to case and
/// whitespace, each exactly once, in any order, other columns ignored. `row` gets the
/// row number (the header is row 1) and the trimmed cells in `headers` order. The first
/// malformed row ends the parse; every error names `file`.
pub(super) fn parse_table<const N: usize>(
    file: &str,
    reader: impl Read,
    headers: [&str; N],
    max_records: usize,
    max_field_bytes: usize,
    mut row: impl FnMut(usize, [&str; N]) -> AppResult<()>,
) -> AppResult<()> {
    let mut reader = csv::ReaderBuilder::new().trim(csv::Trim::All).from_reader(
        crate::services::csv_service::BomStrippingReader::new(reader),
    );
    let found = reader
        .headers()
        .map_err(|error| format!("{file}: invalid CSV header: {error}"))?
        .clone();
    check_field_sizes(file, &found, 1, max_field_bytes)?;
    let mut indices = [None; N];
    for (index, raw) in found.iter().enumerate() {
        if let Some(position) = headers
            .iter()
            .position(|expected| raw.trim().eq_ignore_ascii_case(expected))
        {
            if indices[position].replace(index).is_some() {
                return Err(format!("{file}: header '{}' is duplicated", headers[position]).into());
            }
        }
    }
    let mut columns = [0usize; N];
    for (position, header) in headers.iter().enumerate() {
        columns[position] = indices[position]
            .ok_or_else(|| format!("{file} is missing required header '{header}'"))?;
    }
    for (index, record) in reader.records().enumerate() {
        let number = index + 2;
        if index >= max_records {
            return Err(format!("{file} exceeds the limit of {max_records} records").into());
        }
        let record = record
            .map_err(|error| format!("{file}: invalid CSV record at row {number}: {error}"))?;
        check_field_sizes(file, &record, number, max_field_bytes)?;
        let cells: [&str; N] =
            std::array::from_fn(|at| record.get(columns[at]).unwrap_or("").trim());
        row(number, cells)?;
    }
    Ok(())
}

fn check_field_sizes(
    file: &str,
    record: &csv::StringRecord,
    row: usize,
    max_field_bytes: usize,
) -> AppResult<()> {
    if record.iter().any(|field| field.len() > max_field_bytes) {
        return Err(format!(
            "{file}: a field at row {row} exceeds the {max_field_bytes}-byte limit"
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn colours_round_trip_and_reject_anything_but_eight_hex_digits() {
        assert_eq!(parse_color("").unwrap(), None);
        assert_eq!(parse_color("  ").unwrap(), None);
        assert_eq!(parse_color("#FF8000CC").unwrap(), Some(0xFF80_00CC));
        assert_eq!(parse_color(" #ff8000cc ").unwrap(), Some(0xFF80_00CC));
        assert_eq!(parse_color("#00000000").unwrap(), Some(0));
        assert_eq!(format_color(Some(0xFF80_00CC)), "#FF8000CC");
        assert_eq!(format_color(Some(0xA)), "#0000000A");
        assert_eq!(format_color(None), "");
        for bad in [
            "FF8000CC",
            "#FF8000",
            "#FF8000CCDD",
            "#GG8000CC",
            "#+F8000CC",
            "red",
            "#",
            "##FF8000C",
            "#FF80 0CC",
        ] {
            assert!(parse_color(bad).is_err(), "{bad}");
        }
        for value in [0, 1, 0xFFFF_FFFF, 0x1234_5678] {
            assert_eq!(
                parse_color(&format_color(Some(value))).unwrap(),
                Some(value)
            );
        }
        assert_eq!(stored_color(Some(4_294_967_295)).unwrap(), Some(u32::MAX));
        assert!(stored_color(Some(4_294_967_296)).is_err());
        assert!(stored_color(Some(-1)).is_err());
    }

    #[test]
    fn timestamps_are_rfc3339_utc() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339_utc(1_000_000_000), "2001-09-09T01:46:40Z");
        assert_eq!(rfc3339_utc(1_781_049_599), "2026-06-09T23:59:59Z");
    }

    #[test]
    fn the_manifest_must_be_ours_and_not_newer() {
        check_manifest(manifest_json().as_bytes()).unwrap();
        check_manifest(
            br#"{"format":"io.github.mediatagger.tags-export","version":1,"extra":[1]}"#,
        )
        .unwrap();
        for (bad, reason) in [
            ("not json", "JSON"),
            (r#"{"format":"other","version":1}"#, "not a Tagrove"),
            (r#"{"version":1}"#, "not a Tagrove"),
            (
                r#"{"format":"io.github.mediatagger.tags-export"}"#,
                "version",
            ),
            (
                r#"{"format":"io.github.mediatagger.tags-export","version":0}"#,
                "version",
            ),
            (
                r#"{"format":"io.github.mediatagger.tags-export","version":"1"}"#,
                "version",
            ),
            (
                r#"{"format":"io.github.mediatagger.tags-export","version":2}"#,
                "version 2",
            ),
        ] {
            let error = check_manifest(bad.as_bytes()).unwrap_err().to_string();
            assert!(error.contains(reason), "{bad}: {error}");
        }
    }

    #[test]
    fn icon_entry_names_stay_inside_the_icons_directory() {
        assert!(is_icon_entry_name("icons/17.png"));
        assert!(is_icon_entry_name("icons/żółw.png"));
        for bad in [
            "icons/",
            "icons/..",
            "icons/a/b.png",
            "../icons/1.png",
            "1.png",
            "icons/a\\b",
            "/icons/1.png",
        ] {
            assert!(!is_icon_entry_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_table_matches_headers_loosely_and_reports_rows() {
        let mut seen = Vec::new();
        parse_table(
            "t.csv",
            Cursor::new(" B ,extra,A\n2, x ,1\n4,y,3\n"),
            ["a", "b"],
            10,
            64,
            |row, cells| {
                seen.push((row, cells[0].to_string(), cells[1].to_string()));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            seen,
            [(2, "1".into(), "2".into()), (3, "3".into(), "4".into())]
        );

        let parse = |text: &str, max_records, max_field| {
            parse_table(
                "t.csv",
                Cursor::new(text.to_string()),
                ["a", "b"],
                max_records,
                max_field,
                |_, _| Ok(()),
            )
            .map_err(|error| error.to_string())
        };
        assert!(parse("a\n1\n", 10, 64)
            .unwrap_err()
            .contains("missing required header 'b'"));
        assert!(parse("a,A,b\n", 10, 64).unwrap_err().contains("duplicated"));
        assert!(parse("a,b\n1,2\n3,4\n", 1, 64)
            .unwrap_err()
            .contains("limit of 1 records"));
        parse("a,b\n1,2\n", 1, 64).unwrap();
        assert!(parse("a,b\n1,xxxxx\n", 10, 4)
            .unwrap_err()
            .contains("row 2"));
        assert!(parse("a,b\n\"open,2\n", 10, 64)
            .unwrap_err()
            .contains("invalid CSV record at row 2"));

        // Leading UTF-8 BOM is stripped before matching headers.
        let mut bom_seen = Vec::new();
        parse_table(
            "t.csv",
            Cursor::new("\u{FEFF}\"a\",b\n1,2\n"),
            ["a", "b"],
            10,
            64,
            |row, cells| {
                bom_seen.push((row, cells[0].to_string(), cells[1].to_string()));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(bom_seen, [(2, "1".into(), "2".into())]);
    }

    #[test]
    fn a_budget_reader_stops_at_the_entry_limit_and_at_the_shared_budget() {
        let read = |bytes: &[u8], entry, budget: &Cell<u64>| {
            let mut out = Vec::new();
            BudgetReader::new(Cursor::new(bytes.to_vec()), entry, budget)
                .read_to_end(&mut out)
                .map(|_| out)
        };
        let budget = Cell::new(100);
        assert_eq!(read(b"1234", 4, &budget).unwrap(), b"1234");
        assert_eq!(budget.get(), 96);
        assert!(read(b"12345", 4, &budget).is_err());
        let small = Cell::new(3);
        assert!(read(b"1234", 10, &small).is_err());
        assert_eq!(read(b"123", 10, &Cell::new(3)).unwrap(), b"123");
    }
}
