use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use anyhow::Context;

use crate::{
    db::{self, CsvImportRecord},
    error::AppResult,
    models::CsvImportSummary,
    utils::{
        tags::{normalize_and_validate_tags, parse_csv_tags, split_legacy_feff},
        text::canonical_key,
    },
};

const CSV_HEADERS: [&str; 5] = [
    "file_name",
    "tags",
    "favorite",
    "media_group_key",
    "media_group_order",
];
pub(super) const MAX_CSV_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
pub(super) const MAX_CSV_RECORDS: usize = 2_000_000;
pub(super) const MAX_CSV_FIELD_BYTES: usize = 1024 * 1024;

/// Writes the `assets.csv` document (a header and a row per asset, by ID) to `writer` and
/// returns the number of rows. More than `max_records` rows is refused.
pub(super) fn write_assets_csv(
    conn: &rusqlite::Connection,
    writer: impl Write,
    max_records: usize,
) -> AppResult<usize> {
    let mut writer = csv::WriterBuilder::new()
        .has_headers(true)
        .from_writer(writer);
    writer.write_record(CSV_HEADERS)?;
    let mut rows = 0usize;
    db::for_each_asset_for_csv_export(conn, |row| {
        let tags = normalize_and_validate_tags(split_legacy_feff(&row.tags))?;
        let file_name = Path::new(&row.path)
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        writer.write_record([
            file_name,
            tags.join(" "),
            if row.is_favorite { "1" } else { "0" }.to_string(),
            row.media_group_key.unwrap_or_default(),
            row.media_group_order
                .map(|value| value.to_string())
                .unwrap_or_default(),
        ])?;
        rows += 1;
        anyhow::ensure!(rows <= max_records, "CSV record limit exceeded");
        Ok(())
    })?;
    writer.flush()?;
    Ok(rows)
}

/// The legacy single-CSV import: the document is parsed and validated into a temporary
/// database first, then applied in one transaction. A metadata archive goes through
/// `tag_transfer`, which falls back to this for any other content.
pub fn import_tags_csv(
    path: &str,
    permit: &crate::services::db_pool::OperationPermit,
) -> AppResult<CsvImportSummary> {
    let source = PathBuf::from(path.trim());
    let file = fs::File::open(&source)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err("CSV import path does not exist or is not a file".into());
    }
    validate_csv_file_size(metadata.len())?;
    // SQLite's empty filename creates an automatically deleted disk database.
    let staging = open_record_staging()?;
    let tx = staging.unchecked_transaction()?;
    parse_csv_to_sink(
        LimitedReader::new(file, MAX_CSV_FILE_BYTES),
        MAX_CSV_RECORDS,
        MAX_CSV_FIELD_BYTES,
        |record| stage_record(&tx, &record),
    )?;
    tx.commit()?;
    let mut conn = permit.connection()?;
    db::import_csv_record_batches(&mut conn, |offset| staged_records(&staging, offset))
        .map_err(Into::into)
}

/// A temporary database for the parsed records. SQLite's empty filename creates an
/// automatically deleted disk database.
pub(super) fn open_record_staging() -> AppResult<rusqlite::Connection> {
    let staging = rusqlite::Connection::open("")?;
    staging.pragma_update(None, "cache_size", -2048)?;
    staging
        .execute_batch("CREATE TABLE records (id INTEGER PRIMARY KEY, payload TEXT NOT NULL)")?;
    Ok(staging)
}

/// Appends one parsed record to the `records` table of [`open_record_staging`].
pub(super) fn stage_record(conn: &rusqlite::Connection, record: &CsvImportRecord) -> AppResult<()> {
    conn.prepare_cached("INSERT INTO records(payload) VALUES (?1)")?
        .execute([serde_json::to_string(record).map_err(|e| e.to_string())?])?;
    Ok(())
}

/// The next batch of staged records after the `offset` already read.
pub(super) fn staged_records(
    conn: &rusqlite::Connection,
    offset: usize,
) -> anyhow::Result<Vec<CsvImportRecord>> {
    let mut stmt =
        conn.prepare_cached("SELECT payload FROM records WHERE id > ?1 ORDER BY id LIMIT 512")?;
    let rows = stmt.query_map([offset as i64], |row| row.get::<_, String>(0))?;
    rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
}

struct LimitedReader<R> {
    reader: R,
    remaining: u64,
}
impl<R> LimitedReader<R> {
    fn new(reader: R, remaining: u64) -> Self {
        Self { reader, remaining }
    }
}
impl<R: Read> Read for LimitedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            let mut probe = [0];
            return if self.reader.read(&mut probe)? == 0 {
                Ok(0)
            } else {
                Err(std::io::Error::other("CSV byte limit exceeded"))
            };
        }
        let length = buf
            .len()
            .min(self.remaining.min(usize::MAX as u64) as usize);
        let count = self.reader.read(&mut buf[..length])?;
        self.remaining -= count as u64;
        Ok(count)
    }
}

/// Strips a single leading UTF-8 BOM (`0xEF 0xBB 0xBF`) from a byte stream so
/// spreadsheet-exported CSVs parse cleanly even when the first header is quoted.
pub(super) struct BomStrippingReader<R> {
    inner: R,
    checked: bool,
    prefix: [u8; 3],
    prefix_pos: usize,
    prefix_len: usize,
}

impl<R> BomStrippingReader<R> {
    pub(super) fn new(inner: R) -> Self {
        Self {
            inner,
            checked: false,
            prefix: [0; 3],
            prefix_pos: 0,
            prefix_len: 0,
        }
    }
}

impl<R: Read> Read for BomStrippingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if !self.checked {
            let mut len = 0;
            while len < self.prefix.len() {
                match self.inner.read(&mut self.prefix[len..]) {
                    Ok(0) => break,
                    Ok(count) => len += count,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                }
            }
            self.checked = true;
            self.prefix_len = if len == 3 && self.prefix == [0xEF, 0xBB, 0xBF] {
                0
            } else {
                len
            };
        }
        if self.prefix_pos < self.prefix_len {
            let available = self.prefix_len - self.prefix_pos;
            let count = buf.len().min(available);
            buf[..count].copy_from_slice(&self.prefix[self.prefix_pos..self.prefix_pos + count]);
            self.prefix_pos += count;
            return Ok(count);
        }
        self.inner.read(buf)
    }
}

#[cfg(test)]
fn parse_csv_document(reader: impl Read) -> AppResult<Vec<CsvImportRecord>> {
    parse_csv_document_with_limits(reader, MAX_CSV_RECORDS, MAX_CSV_FIELD_BYTES)
}

#[cfg(test)]
fn parse_csv_document_with_limits(
    reader: impl Read,
    max_records: usize,
    max_field_bytes: usize,
) -> AppResult<Vec<CsvImportRecord>> {
    let mut parsed = Vec::new();
    parse_csv_to_sink(reader, max_records, max_field_bytes, |record| {
        parsed.push(record);
        Ok(())
    })?;
    Ok(parsed)
}

/// Parses an `assets.csv` document, record by record; the first malformed row ends it.
pub(super) fn parse_csv_to_sink(
    reader: impl Read,
    max_records: usize,
    max_field_bytes: usize,
    mut consume: impl FnMut(CsvImportRecord) -> AppResult<()>,
) -> AppResult<()> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(BomStrippingReader::new(reader));
    let headers = reader.headers()?.clone();
    validate_csv_fields(&headers, 1, max_field_bytes)?;
    let mut indices = [None; CSV_HEADERS.len()];
    for (index, raw_header) in headers.iter().enumerate() {
        let header = raw_header.trim();
        if let Some(position) = CSV_HEADERS
            .iter()
            .position(|expected| header.eq_ignore_ascii_case(expected))
        {
            if indices[position].replace(index).is_some() {
                return Err(format!("CSV header '{}' is duplicated", CSV_HEADERS[position]).into());
            }
        }
    }
    for (position, header) in CSV_HEADERS.iter().enumerate() {
        if indices[position].is_none() {
            return Err(format!("CSV is missing required header '{header}'").into());
        }
    }
    let indices = indices.map(Option::unwrap);

    for (row_index, record) in reader.records().enumerate() {
        if row_index >= max_records {
            return Err(format!("CSV exceeds the limit of {max_records} records").into());
        }
        let record =
            record.with_context(|| format!("Invalid CSV record at row {}", row_index + 2))?;
        validate_csv_fields(&record, row_index + 2, max_field_bytes)?;
        let value = |header_index: usize| record.get(indices[header_index]).unwrap_or("").trim();
        let favorite = parse_favorite(value(2), row_index + 2)?;
        let media_group_order = parse_group_order(value(4), row_index + 2)?;
        let media_group_key = value(3);
        consume(CsvImportRecord {
            file_name_key: canonical_key(value(0)),
            tags: normalize_and_validate_tags(parse_csv_tags(value(1)))?,
            favorite,
            media_group_key: Some(if media_group_key.is_empty() {
                None
            } else {
                Some(media_group_key.to_string())
            }),
            media_group_order: Some(media_group_order),
        })?;
    }
    Ok(())
}

fn validate_csv_file_size(size: u64) -> AppResult<()> {
    if size > MAX_CSV_FILE_BYTES {
        return Err(format!("CSV exceeds the {MAX_CSV_FILE_BYTES}-byte file size limit").into());
    }
    Ok(())
}

fn validate_csv_fields(
    record: &csv::StringRecord,
    row: usize,
    max_field_bytes: usize,
) -> AppResult<()> {
    if record.iter().any(|field| field.len() > max_field_bytes) {
        return Err(
            format!("CSV field at row {row} exceeds the {max_field_bytes}-byte limit").into(),
        );
    }
    Ok(())
}

fn parse_favorite(raw: &str, row: usize) -> AppResult<Option<bool>> {
    if raw.is_empty() {
        return Ok(None);
    }
    match canonical_key(raw).as_str() {
        "1" | "true" | "yes" | "y" | "on" => Ok(Some(true)),
        "0" | "false" | "no" | "n" | "off" => Ok(Some(false)),
        _ => Err(format!("Invalid favorite value at CSV row {row}").into()),
    }
}

fn parse_group_order(raw: &str, row: usize) -> AppResult<Option<f64>> {
    if raw.is_empty() {
        return Ok(None);
    }
    let value = raw
        .parse::<f64>()
        .with_context(|| format!("Invalid media_group_order at CSV row {row}"))?;
    if !value.is_finite() {
        return Err(format!("Invalid media_group_order at CSV row {row}").into());
    }
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Cursor, Read},
    };

    use tempfile::tempdir;

    use super::{
        parse_csv_document, parse_csv_document_with_limits, validate_csv_file_size, LimitedReader,
        MAX_CSV_FILE_BYTES,
    };
    use crate::{
        db::{self, CsvImportRecord},
        models::NewAsset,
        utils::text::canonical_key,
    };

    const HEADERS: &str = "file_name,tags,favorite,media_group_key,media_group_order\n";

    fn asset(path: &str) -> NewAsset {
        NewAsset {
            path: path.to_string(),
            kind: "image".to_string(),
            size_bytes: 1,
            modified_at: 1,
            width: None,
            height: None,
            duration_ms: None,
            thumb_path: None,
        }
    }

    #[test]
    fn parser_requires_each_known_header_exactly_once_and_allows_reordering() {
        let missing = parse_csv_document(Cursor::new("file_name,tags\na.jpg,cat\n"));
        assert!(missing.unwrap_err().to_string().contains("favorite"));

        let duplicate = parse_csv_document(Cursor::new(
            "file_name,tags,favorite,FAVORITE,media_group_key,media_group_order\na.jpg,cat,1,0,,\n",
        ));
        assert!(duplicate.unwrap_err().to_string().contains("duplicated"));

        let reordered = parse_csv_document(Cursor::new(
            "tags,media_group_order,file_name,media_group_key,favorite\ncat,2,A.JPG,trip,yes\n",
        ))
        .unwrap();
        assert_eq!(reordered.len(), 1);
        assert_eq!(reordered[0].file_name_key, "a.jpg");
        assert_eq!(reordered[0].tags, vec!["cat"]);
        assert_eq!(reordered[0].favorite, Some(true));
        assert_eq!(reordered[0].media_group_key, Some(Some("trip".to_string())));
        assert_eq!(reordered[0].media_group_order, Some(Some(2.0)));
    }

    #[test]
    fn parser_treats_u_feff_in_a_tags_field_as_a_separator() {
        let csv = format!("{HEADERS}a.jpg,\"cat\u{FEFF}dog \u{FEFF}Bird\u{FEFF}\",,,\n");
        let records = parse_csv_document(Cursor::new(csv)).unwrap();
        assert_eq!(records[0].tags, vec!["cat", "dog", "bird"]);
    }

    #[test]
    fn parser_rejects_a_malformed_late_row_before_any_database_work() {
        let csv = format!("{HEADERS}a.jpg,cat,1,trip,1\nb.jpg,\"unterminated,0,,\n");
        assert!(parse_csv_document(Cursor::new(csv)).is_err());
    }

    #[test]
    fn import_fans_out_by_unicode_canonical_basename_and_bumps_once() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();
        db::upsert_asset(&conn, &asset("/one/ŻÓŁW.JPG")).unwrap();
        db::upsert_asset(&conn, &asset("/two/żółw.jpg")).unwrap();
        let baseline = db::current_library_revision(&conn).unwrap();
        let records =
            parse_csv_document(Cursor::new(format!("{HEADERS}ŻÓŁW.JPG,animal,1,trip,2\n")))
                .unwrap();

        let summary = db::import_csv_records(&mut conn, &records).unwrap();

        assert_eq!(summary.rows_applied, 1);
        assert_eq!(summary.assets_matched, 2);
        assert_eq!(summary.assets_updated, 2);
        assert_eq!(db::current_library_revision(&conn).unwrap(), baseline + 1);
        assert_eq!(db::list_asset_tags(&conn, 1).unwrap(), vec!["animal"]);
        assert_eq!(db::list_asset_tags(&conn, 2).unwrap(), vec!["animal"]);
    }

    #[test]
    fn import_over_an_asset_with_a_legacy_u_feff_tag_is_not_rejected() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();
        db::upsert_asset(&conn, &asset("/one/a.jpg")).unwrap();
        conn.execute("INSERT INTO tags(name) VALUES ('ca\u{FEFF}t')", [])
            .unwrap();
        conn.execute("INSERT INTO asset_tags(asset_id, tag_id) VALUES (1, 1)", [])
            .unwrap();
        let records = parse_csv_document(Cursor::new(format!("{HEADERS}a.jpg,dog,,,\n"))).unwrap();

        let summary = db::import_csv_records(&mut conn, &records).unwrap();

        assert_eq!(summary.assets_matched, 1);
        assert!(db::list_asset_tags(&conn, 1)
            .unwrap()
            .contains(&"dog".to_string()));
    }

    #[test]
    fn database_failure_rolls_back_all_metadata_and_revision() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init_schema(&conn).unwrap();
        db::upsert_asset(&conn, &asset("/one/a.jpg")).unwrap();
        db::upsert_asset(&conn, &asset("/two/b.jpg")).unwrap();
        let baseline = db::current_library_revision(&conn).unwrap();
        conn.execute_batch(
            "CREATE TEMP TRIGGER fail_second_import
             BEFORE UPDATE OF tag_count ON assets
             WHEN OLD.id = 2
             BEGIN SELECT RAISE(ABORT, 'injected import failure'); END;",
        )
        .unwrap();
        let records = [
            CsvImportRecord {
                file_name_key: canonical_key("a.jpg"),
                tags: vec!["first".to_string()],
                favorite: Some(true),
                media_group_key: Some(Some("trip".to_string())),
                media_group_order: Some(Some(1.0)),
            },
            CsvImportRecord {
                file_name_key: canonical_key("b.jpg"),
                tags: vec!["second".to_string()],
                favorite: Some(true),
                media_group_key: Some(Some("trip".to_string())),
                media_group_order: Some(Some(2.0)),
            },
        ];

        assert!(db::import_csv_records(&mut conn, &records).is_err());
        assert_eq!(db::current_library_revision(&conn).unwrap(), baseline);
        assert!(db::list_asset_tags(&conn, 1).unwrap().is_empty());
        assert!(db::list_asset_tags(&conn, 2).unwrap().is_empty());
        assert!(!db::get_asset_favorite(&conn, 1).unwrap());
        assert_eq!(db::get_asset_media_group(&conn, 1).unwrap(), (None, None));
    }

    #[test]
    fn parser_rejects_invalid_optional_scalars() {
        for row in ["a.jpg,cat,maybe,,", "a.jpg,cat,1,,NaN"] {
            let csv = format!("{HEADERS}{row}\n");
            assert!(parse_csv_document(Cursor::new(csv)).is_err());
        }
    }

    #[test]
    fn csv_file_size_limit_accepts_boundary_and_rejects_next_byte() {
        assert!(validate_csv_file_size(MAX_CSV_FILE_BYTES).is_ok());
        assert!(validate_csv_file_size(MAX_CSV_FILE_BYTES + 1).is_err());
    }

    #[test]
    fn bounded_csv_read_accepts_boundary_and_rejects_next_byte() {
        let read_all = |bytes: &[u8], limit| {
            let mut document = Vec::new();
            LimitedReader::new(Cursor::new(bytes.to_vec()), limit)
                .read_to_end(&mut document)
                .map(|_| document)
        };
        assert_eq!(read_all(b"1234", 4).unwrap(), b"1234");
        assert_eq!(read_all(b"123", 4).unwrap(), b"123");
        assert_eq!(read_all(b"", 0).unwrap(), b"");
        let error = read_all(b"12345", 4).expect_err("one byte over the limit");
        assert!(error.to_string().contains("byte limit exceeded"), "{error}");
        assert!(read_all(b"1", 0).is_err());
    }

    #[test]
    fn parser_accepts_a_document_of_exactly_the_byte_limit_and_rejects_one_more_byte() {
        let document = format!("{HEADERS}a.jpg,cat,1,,\n");
        let limit = document.len() as u64;
        let parse = |text: &str, limit| {
            super::parse_csv_to_sink(
                LimitedReader::new(Cursor::new(text.to_string()), limit),
                10,
                64,
                |_| Ok(()),
            )
        };
        parse(&document, limit).expect("a document of exactly the limit parses");
        parse(&document, limit - 1).expect_err("a document one byte over the limit is rejected");
    }

    #[test]
    fn parser_errors_name_the_csv_row_with_the_header_as_row_one() {
        let first_field = format!("{HEADERS}a.jpg,cat,1,{},\n", "x".repeat(33));
        let second_field = format!("{HEADERS}a.jpg,cat,1,,\nb.jpg,cat,1,{},\n", "x".repeat(33));
        let first_favorite = format!("{HEADERS}a.jpg,cat,maybe,,\n");
        let second_favorite = format!("{HEADERS}a.jpg,cat,1,,\nb.jpg,cat,maybe,,\n");
        let first_order = format!("{HEADERS}a.jpg,cat,1,trip,NaN\n");
        let second_order = format!("{HEADERS}a.jpg,cat,1,,\nb.jpg,cat,1,trip,abc\n");
        for (case, document, row) in [
            ("field over the limit", first_field, "row 2"),
            ("field over the limit", second_field, "row 3"),
            ("invalid favorite", first_favorite, "row 2"),
            ("invalid favorite", second_favorite, "row 3"),
            ("invalid media_group_order", first_order, "row 2"),
            ("invalid media_group_order", second_order, "row 3"),
        ] {
            let error =
                parse_csv_document_with_limits(Cursor::new(document), 10, 32).expect_err(case);
            assert!(
                error.to_string().ends_with(row) || error.to_string().contains(&format!("{row} ")),
                "{case}: {error}"
            );
        }
    }

    #[test]
    fn parser_enforces_record_limit_at_boundary() {
        let at_limit = format!("{HEADERS}a.jpg,cat,1,,\nb.jpg,dog,0,,\n");
        assert_eq!(
            parse_csv_document_with_limits(Cursor::new(at_limit), 2, 64)
                .expect("records at limit")
                .len(),
            2
        );
        let over_limit = format!("{HEADERS}a.jpg,cat,1,,\nb.jpg,dog,0,,\nc.jpg,bird,1,,\n");
        assert!(parse_csv_document_with_limits(Cursor::new(over_limit), 2, 64).is_err());
    }

    #[test]
    fn parser_enforces_field_limit_at_boundary() {
        let at_limit = format!("{HEADERS}a.jpg,cat,1,{},\n", "x".repeat(32));
        assert!(parse_csv_document_with_limits(Cursor::new(at_limit), 1, 32).is_ok());
        let over_limit = format!("{HEADERS}a.jpg,cat,1,{},\n", "x".repeat(33));
        assert!(parse_csv_document_with_limits(Cursor::new(over_limit), 1, 32).is_err());
    }
    #[test]
    fn staged_import_keeps_record_order_and_explicit_group_clears_across_batches() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("media.db");
        let input = dir.path().join("input.csv");
        let runtime = crate::services::db_pool::DatabaseRuntime::new(path);
        let permit = runtime.admit().unwrap();
        {
            let conn = permit.connection().unwrap();
            db::init_schema(&conn).unwrap();
            db::upsert_asset(&conn, &asset("/one/a.jpg")).unwrap();
        }
        let mut document =
            String::from("file_name,tags,favorite,media_group_key,media_group_order\n");
        for _ in 0..513 {
            document.push_str("a.jpg,retained,true,group,2\n");
        }
        document.push_str("a.jpg,,false,,\n");
        std::fs::write(&input, document).unwrap();
        let before = db::current_library_revision(&permit.connection().unwrap()).unwrap();
        let summary = super::import_tags_csv(input.to_str().unwrap(), &permit).unwrap();
        assert_eq!(summary.rows_read, 514);
        let conn = permit.connection().unwrap();
        assert_eq!(db::get_asset_media_group(&conn, 1).unwrap(), (None, None));
        assert!(!db::get_asset_favorite(&conn, 1).unwrap());
        assert_eq!(db::list_asset_tags(&conn, 1).unwrap(), ["retained"]);
        assert_eq!(db::current_library_revision(&conn).unwrap(), before + 1);
        std::fs::write(&input, "file_name,tags,favorite,media_group_key,media_group_order\na.jpg,new,true,group,2\na.jpg,,invalid,,\n").unwrap();
        assert!(super::import_tags_csv(input.to_str().unwrap(), &permit).is_err());
        assert_eq!(db::list_asset_tags(&conn, 1).unwrap(), ["retained"]);
    }

    #[test]
    fn import_maintains_group_sort_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("media.db");
        let input = dir.path().join("input.csv");
        let runtime = crate::services::db_pool::DatabaseRuntime::new(path);
        let permit = runtime.admit().unwrap();
        {
            let conn = permit.connection().unwrap();
            db::init_schema(&conn).unwrap();
            db::upsert_asset(&conn, &asset("/one/a.jpg")).unwrap();
            db::upsert_asset(&conn, &asset("/one/b.jpg")).unwrap();
        }
        std::fs::write(
            &input,
            "file_name,tags,favorite,media_group_key,media_group_order\na.jpg,,false,trip,2\nb.jpg,,false,trip,\n",
        )
        .unwrap();
        super::import_tags_csv(input.to_str().unwrap(), &permit).unwrap();
        let conn = permit.connection().unwrap();
        assert_eq!(db::count_inconsistent_sort_keys(&conn).unwrap(), 0);
        let keys = conn
            .prepare("SELECT sort_bucket_id, sort_group_null_order FROM assets ORDER BY id")
            .unwrap()
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(keys, [(2, 0), (2, 1)]);
    }

    #[test]
    fn a_blank_favorite_an_unmatched_row_and_a_reimported_export_change_nothing() {
        let root = tempdir().unwrap();
        let profile = root.path().join("profile");
        let exports = root.path().join("exports");
        fs::create_dir_all(&profile).unwrap();
        fs::create_dir_all(&exports).unwrap();
        let db_path = profile.join("media.db");
        let conn = db::open_connection(&db_path).unwrap();
        db::init_schema(&conn).unwrap();
        db::upsert_asset(&conn, &asset("/source/a.jpg")).unwrap();
        db::set_asset_tags(&conn, 1, &["cat".into()]).unwrap();
        db::set_asset_favorite(&conn, 1, true).unwrap();
        db::set_asset_media_group(&conn, 1, Some("trip"), Some(1.0)).unwrap();
        let runtime = crate::services::db_pool::DatabaseRuntime::new(db_path.clone());
        let import = |name: &str, rows: &str| {
            let source = exports.join(name);
            fs::write(&source, format!("{HEADERS}{rows}")).unwrap();
            super::import_tags_csv(source.to_str().unwrap(), &runtime.admit().unwrap()).unwrap()
        };
        let revision = db::current_library_revision(&conn).unwrap();
        let unchanged = |case: &str| {
            let details = db::get_asset_details(&conn, 1).unwrap().unwrap();
            assert!(details.summary.is_favorite, "{case}: favorite kept");
            assert_eq!(details.tags, vec!["cat"], "{case}");
            assert_eq!(
                db::current_library_revision(&conn).unwrap(),
                revision,
                "{case}"
            );
        };

        // A blank favorite leaves the value alone; the row matched but changed nothing.
        let summary = import("blank.csv", "a.jpg,cat,,trip,1\n");
        assert_eq!(
            (
                summary.rows_read,
                summary.rows_applied,
                summary.assets_matched,
                summary.assets_updated
            ),
            (1, 1, 1, 0)
        );
        unchanged("blank favorite");

        // A row that matches no asset is read but not applied.
        let summary = import("unmatched.csv", "zzz.jpg,dog,1,,\n");
        assert_eq!(
            (
                summary.rows_read,
                summary.rows_applied,
                summary.assets_matched,
                summary.assets_updated
            ),
            (1, 0, 0, 0)
        );
        unchanged("unmatched row");

        // The library's own export (an archive) imported back is a no-op.
        let exported = exports.join("round-trip.csv");
        crate::services::tag_transfer::export_metadata(
            exported.to_str().unwrap(),
            &db_path,
            &runtime.admit().unwrap(),
        )
        .unwrap();
        let summary = crate::services::tag_transfer::import_metadata(
            exported.to_str().unwrap(),
            &runtime.admit().unwrap(),
        )
        .unwrap();
        assert_eq!(
            (
                summary.rows_read,
                summary.rows_applied,
                summary.assets_updated
            ),
            (1, 1, 0)
        );
        unchanged("re-imported export");
    }

    #[test]
    fn parser_and_import_accept_utf8_bom_prefixed_csvs() {
        let bom_plain = format!("\u{FEFF}{HEADERS}a.jpg,cat,1,trip,2\n");
        let parsed = parse_csv_document(Cursor::new(bom_plain)).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].file_name_key, "a.jpg");
        assert_eq!(parsed[0].tags, vec!["cat"]);
        assert_eq!(parsed[0].favorite, Some(true));
        assert_eq!(parsed[0].media_group_key, Some(Some("trip".to_string())));
        assert_eq!(parsed[0].media_group_order, Some(Some(2.0)));

        // Quoted first header right after the UTF-8 BOM parses cleanly too.
        let bom_quoted =
            "\u{FEFF}\"file_name\",tags,favorite,media_group_key,media_group_order\nb.jpg,dog,0,,\n";
        let quoted = parse_csv_document(Cursor::new(bom_quoted)).unwrap();
        assert_eq!(quoted.len(), 1);
        assert_eq!(quoted[0].file_name_key, "b.jpg");
        assert_eq!(quoted[0].tags, vec!["dog"]);

        // Full file import through `import_tags_csv` applies a BOM-prefixed file.
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("media.db");
        let input = dir.path().join("bom.csv");
        let runtime = crate::services::db_pool::DatabaseRuntime::new(db_path);
        let permit = runtime.admit().unwrap();
        {
            let conn = permit.connection().unwrap();
            db::init_schema(&conn).unwrap();
            db::upsert_asset(&conn, &asset("/one/a.jpg")).unwrap();
        }
        fs::write(&input, format!("\u{FEFF}{HEADERS}a.jpg,sunset,1,trip,3\n")).unwrap();
        let summary = super::import_tags_csv(input.to_str().unwrap(), &permit).unwrap();
        assert_eq!(
            (
                summary.rows_read,
                summary.rows_applied,
                summary.assets_updated
            ),
            (1, 1, 1)
        );
        let conn = permit.connection().unwrap();
        assert_eq!(db::list_asset_tags(&conn, 1).unwrap(), ["sunset"]);
        assert!(db::get_asset_favorite(&conn, 1).unwrap());
        assert_eq!(
            db::get_asset_media_group(&conn, 1).unwrap(),
            (Some("trip".to_string()), Some(3.0))
        );
    }

    #[test]
    fn bom_stripping_reader_preserves_short_and_non_bom_inputs_under_small_reads() {
        let read_byte_by_byte = |input: &[u8]| -> Vec<u8> {
            let mut reader = super::BomStrippingReader::new(Cursor::new(input.to_vec()));
            let mut out = Vec::new();
            let mut byte = [0u8; 1];
            loop {
                let count = reader.read(&mut byte).unwrap();
                if count == 0 {
                    break;
                }
                out.extend_from_slice(&byte[..count]);
            }
            out
        };
        assert_eq!(read_byte_by_byte(b""), b"");
        assert_eq!(read_byte_by_byte(b"\xEF"), b"\xEF");
        assert_eq!(read_byte_by_byte(b"\xEF\xBB"), b"\xEF\xBB");
        assert_eq!(read_byte_by_byte(b"\xEF\xBB\xBF"), b"");
        assert_eq!(read_byte_by_byte(b"\xEF\xBB\xBFabc"), b"abc");
        // Non-BOM 3-byte UTF-8 sequence starting with 0xEF (U+FFFD = EF BF BD).
        assert_eq!(read_byte_by_byte(b"\xEF\xBF\xBDabc"), b"\xEF\xBF\xBDabc");
        // Only a single leading BOM is stripped.
        assert_eq!(
            read_byte_by_byte(b"\xEF\xBB\xBF\xEF\xBB\xBFx"),
            b"\xEF\xBB\xBFx"
        );
    }
}
