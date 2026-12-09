//! Metadata import: the format is detected by content (a ZIP signature, else the legacy
//! single CSV), the whole document is parsed and validated into a temporary database,
//! and only then does `db::import_metadata` apply it in one transaction.

use std::{
    cell::Cell,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use rusqlite::{params, Connection};

use super::format::{
    self, check_manifest, is_icon_entry_name, parse_color, parse_table, BudgetReader, Limits,
};
use crate::{
    db::{self, CategoryImport, LinkImport, MetadataImportSource, TagImport},
    error::AppResult,
    models::CsvImportSummary,
    services::{csv_service, db_pool::OperationPermit, tag_icon::encode_tag_icon, zip_archive},
};

const ARCHIVE_SUBJECT: &str = "Metadata archive";
const ZIP_SIGNATURE: [u8; 4] = *b"PK\x03\x04";
const BATCH: usize = 512;

/// Imports the file at `path`: a metadata archive (ZIP) or, for any other content, a
/// legacy `assets.csv`-format CSV, which behaves as it always did.
pub fn import_metadata(path: &str, permit: &OperationPermit) -> AppResult<CsvImportSummary> {
    let source = PathBuf::from(path.trim());
    let mut file = fs::File::open(&source)?;
    if !file.metadata()?.is_file() {
        return Err("CSV import path does not exist or is not a file".into());
    }
    let mut signature = [0u8; 4];
    let mut read = 0;
    while read < signature.len() {
        match file.read(&mut signature[read..])? {
            0 => break,
            count => read += count,
        }
    }
    drop(file);
    if signature == ZIP_SIGNATURE {
        import_archive(&source, permit, &Limits::DEFAULT)
    } else {
        csv_service::import_tags_csv(path, permit)
    }
}

fn import_archive(
    source: &Path,
    permit: &OperationPermit,
    limits: &Limits,
) -> AppResult<CsvImportSummary> {
    let mut staging = Staging::open()?;
    parse_archive_file(source, limits, &staging)?;
    staging.finish()?;
    let mut conn = permit.connection()?;
    db::import_metadata(&mut conn, &mut staging).map_err(Into::into)
}

/// Opens and parses the whole archive into `staging` (the staging transaction stays
/// open). Nothing touches the library.
pub(super) fn parse_archive_file(
    path: &Path,
    limits: &Limits,
    staging: &Staging,
) -> AppResult<StagedCounts> {
    let size = fs::metadata(path)?.len();
    if size > limits.max_archive_bytes {
        return Err(format!(
            "The metadata archive exceeds the {}-byte file size limit",
            limits.max_archive_bytes
        )
        .into());
    }
    let mut archive = zip_archive::open_archive(path, limits.max_entries, ARCHIVE_SUBJECT)?;
    parse_archive(&mut archive, limits, staging)
}

/// Reads the entry `name` through `f` within `limit` bytes and the shared `budget`;
/// `None` when the archive has no such entry.
fn with_entry<T>(
    archive: &mut zip::ZipArchive<fs::File>,
    name: &str,
    limit: u64,
    budget: &Cell<u64>,
    f: impl FnOnce(BudgetReader<'_, &mut dyn Read>) -> AppResult<T>,
) -> AppResult<Option<T>> {
    let mut entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if entry.is_dir() {
        return Err(format!("{name} is a directory, not a file").into());
    }
    if entry.size() > limit {
        return Err(format!("{name} exceeds the {limit}-byte size limit").into());
    }
    let reader: &mut dyn Read = &mut entry;
    f(BudgetReader::new(reader, limit, budget)).map(Some)
}

fn parse_archive(
    archive: &mut zip::ZipArchive<fs::File>,
    limits: &Limits,
    staging: &Staging,
) -> AppResult<StagedCounts> {
    let budget = Cell::new(limits.max_expanded_bytes);
    with_entry(
        archive,
        format::MANIFEST,
        limits.max_manifest_bytes,
        &budget,
        |mut reader| {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes)?;
            check_manifest(&bytes)
        },
    )?
    .ok_or_else(|| format!("The archive has no {}", format::MANIFEST))?;

    with_entry(
        archive,
        format::ASSETS,
        limits.max_assets_bytes,
        &budget,
        |reader| {
            csv_service::parse_csv_to_sink(
                reader,
                limits.max_assets_records,
                limits.max_field_bytes,
                |record| csv_service::stage_record(&staging.conn, &record),
            )
        },
    )?;

    with_entry(
        archive,
        format::CATEGORIES,
        limits.max_table_bytes,
        &budget,
        |reader| {
            parse_table(
                format::CATEGORIES,
                reader,
                format::CATEGORY_HEADERS,
                limits.max_table_records,
                limits.max_field_bytes,
                |row, [name, position, text_color, bg_color]| {
                    let at =
                        |message: String| format!("{}: row {row}: {message}", format::CATEGORIES);
                    let name = db::normalize_category_name(name)
                        .map_err(|_| at("invalid category name".to_string()))?;
                    let position = if position.is_empty() {
                        0
                    } else {
                        position
                            .parse::<i64>()
                            .map_err(|_| at(format!("invalid position '{position}'")))?
                    };
                    let text_color = parse_color(text_color).map_err(&at)?;
                    let bg_color = parse_color(bg_color).map_err(&at)?;
                    staging
                        .insert_category(&name, position, text_color, bg_color)
                        .map_err(|error| {
                            if is_constraint(&error) {
                                at(format!("duplicate category '{name}'")).into()
                            } else {
                                error
                            }
                        })
                },
            )
        },
    )?;

    with_entry(
        archive,
        format::TAGS,
        limits.max_table_bytes,
        &budget,
        |reader| {
            parse_table(
                format::TAGS,
                reader,
                format::TAG_HEADERS,
                limits.max_table_records,
                limits.max_field_bytes,
                |row, [name, category, text_color, bg_color, icon]| {
                    let at = |message: String| format!("{}: row {row}: {message}", format::TAGS);
                    let name =
                        db::normalize_tag_name(name).map_err(|error| at(error.to_string()))?;
                    let category = if category.is_empty() {
                        None
                    } else {
                        Some(
                            db::normalize_category_name(category)
                                .map_err(|_| at("invalid category name".to_string()))?,
                        )
                    };
                    let text_color = parse_color(text_color).map_err(&at)?;
                    let bg_color = parse_color(bg_color).map_err(&at)?;
                    let icon = if icon.is_empty() {
                        None
                    } else if is_icon_entry_name(icon) {
                        Some(icon.to_string())
                    } else {
                        return Err(at(format!("invalid icon entry '{icon}'")).into());
                    };
                    staging
                        .insert_tag(
                            &name,
                            category.as_deref(),
                            text_color,
                            bg_color,
                            icon.as_deref(),
                        )
                        .map_err(|error| {
                            if is_constraint(&error) {
                                at(format!("duplicate tag '{name}'")).into()
                            } else {
                                error
                            }
                        })
                },
            )
        },
    )?;
    stage_icons(archive, limits, &budget, staging)?;

    with_entry(
        archive,
        format::META_TAGS,
        limits.max_table_bytes,
        &budget,
        |reader| {
            parse_table(
                format::META_TAGS,
                reader,
                format::META_TAG_HEADERS,
                limits.max_table_records,
                limits.max_field_bytes,
                |row, [tag, meta_tag]| {
                    let at =
                        |message: String| format!("{}: row {row}: {message}", format::META_TAGS);
                    let tag = db::normalize_tag_name(tag).map_err(|error| at(error.to_string()))?;
                    let meta_tag =
                        db::normalize_tag_name(meta_tag).map_err(|error| at(error.to_string()))?;
                    if crate::utils::text::canonical_key(&tag)
                        == crate::utils::text::canonical_key(&meta_tag)
                    {
                        return Err(at(format!("tag '{tag}' cannot be its own meta-tag")).into());
                    }
                    staging.insert_link(&tag, &meta_tag)
                },
            )
        },
    )?;
    staging.counts()
}

/// Reads every icon entry `tags.csv` names (once), makes the stored icon of it and
/// attaches it to the tags that use it. A missing entry or a file that is not a picture
/// refuses the document.
fn stage_icons(
    archive: &mut zip::ZipArchive<fs::File>,
    limits: &Limits,
    budget: &Cell<u64>,
    staging: &Staging,
) -> AppResult<()> {
    let mut after = String::new();
    loop {
        let names = staging.icon_names_after(&after)?;
        let Some(last) = names.last().cloned() else {
            return Ok(());
        };
        for name in names {
            let bytes = with_entry(
                archive,
                &name,
                limits.max_icon_bytes,
                budget,
                |mut reader| {
                    let mut bytes = Vec::new();
                    reader.read_to_end(&mut bytes)?;
                    Ok(bytes)
                },
            )?
            .ok_or_else(|| format!("{}: the icon entry '{name}' is missing", format::TAGS))?;
            let png = encode_tag_icon(&bytes)?;
            staging.set_icon(&name, &png)?;
        }
        after = last;
    }
}

fn is_constraint(error: &crate::error::AppError) -> bool {
    matches!(
        error,
        crate::error::AppError::Db(rusqlite::Error::SqliteFailure(inner, _))
            if inner.code == rusqlite::ErrorCode::ConstraintViolation
    )
}

/// What a parsed document holds.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct StagedCounts {
    pub categories: usize,
    pub tags: usize,
    pub icons: usize,
    pub links: usize,
    pub records: usize,
}

/// The parsed document in a temporary database (a disk database SQLite deletes when
/// the connection closes). Rows keep the file order; the staging transaction is open
/// from `open` until `finish`.
pub(super) struct Staging {
    conn: Connection,
}

impl Staging {
    pub(super) fn open() -> AppResult<Self> {
        let conn = csv_service::open_record_staging()?;
        conn.execute_batch(
            "CREATE TABLE categories (
               id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
               position INTEGER NOT NULL, text_color INTEGER, bg_color INTEGER);
             CREATE TABLE tags (
               id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
               category TEXT, text_color INTEGER, bg_color INTEGER,
               icon_name TEXT, icon BLOB);
             CREATE INDEX tags_icon_name ON tags(icon_name);
             CREATE TABLE links (
               id INTEGER PRIMARY KEY, tag TEXT NOT NULL, meta_tag TEXT NOT NULL,
               UNIQUE (tag, meta_tag));
             BEGIN",
        )?;
        Ok(Self { conn })
    }

    pub(super) fn finish(&self) -> AppResult<()> {
        self.conn.execute_batch("COMMIT")?;
        Ok(())
    }

    fn insert_category(
        &self,
        name: &str,
        position: i64,
        text_color: Option<u32>,
        bg_color: Option<u32>,
    ) -> AppResult<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO categories(name, position, text_color, bg_color)
                 VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute(params![name, position, text_color, bg_color])?;
        Ok(())
    }

    fn insert_tag(
        &self,
        name: &str,
        category: Option<&str>,
        text_color: Option<u32>,
        bg_color: Option<u32>,
        icon_name: Option<&str>,
    ) -> AppResult<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO tags(name, category, text_color, bg_color, icon_name)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?
            .execute(params![name, category, text_color, bg_color, icon_name])?;
        Ok(())
    }

    fn insert_link(&self, tag: &str, meta_tag: &str) -> AppResult<()> {
        self.conn
            .prepare_cached("INSERT OR IGNORE INTO links(tag, meta_tag) VALUES (?1, ?2)")?
            .execute(params![tag, meta_tag])?;
        Ok(())
    }

    fn icon_names_after(&self, after: &str) -> AppResult<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT DISTINCT icon_name FROM tags WHERE icon_name > ?1 ORDER BY icon_name LIMIT 256",
        )?;
        let rows = stmt.query_map([after], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn set_icon(&self, icon_name: &str, png: &[u8]) -> AppResult<()> {
        self.conn
            .prepare_cached("UPDATE tags SET icon = ?2 WHERE icon_name = ?1")?
            .execute(params![icon_name, png])?;
        Ok(())
    }

    pub(super) fn counts(&self) -> AppResult<StagedCounts> {
        let count = |sql: &str| -> AppResult<usize> {
            Ok(
                usize::try_from(self.conn.query_row(sql, [], |row| row.get::<_, i64>(0))?)
                    .unwrap_or(0),
            )
        };
        Ok(StagedCounts {
            categories: count("SELECT COUNT(*) FROM categories")?,
            tags: count("SELECT COUNT(*) FROM tags")?,
            icons: count("SELECT COUNT(*) FROM tags WHERE icon IS NOT NULL")?,
            links: count("SELECT COUNT(*) FROM links")?,
            records: count("SELECT COUNT(*) FROM records")?,
        })
    }
}

fn color(value: Option<i64>) -> anyhow::Result<Option<u32>> {
    format::stored_color(value).map_err(|error| anyhow::anyhow!(error.to_string()))
}

impl MetadataImportSource for Staging {
    fn categories(&mut self, offset: usize) -> anyhow::Result<Vec<CategoryImport>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT name, text_color, bg_color FROM categories
             ORDER BY position, id LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(params![BATCH as i64, offset as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<i64>>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (name, text, bg) = row?;
            Ok(CategoryImport {
                name,
                text_color: color(text)?,
                bg_color: color(bg)?,
            })
        })
        .collect()
    }

    // The rows of `tags`, `links` and `records` are numbered 1, 2, 3… in file order with
    // no gap (nothing is deleted and a failed insert ends the parse), so the rows read
    // so far are the last row ID.
    fn tags(&mut self, offset: usize) -> anyhow::Result<Vec<TagImport>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT name, category, text_color, bg_color, icon FROM tags
             WHERE id > ?1 ORDER BY id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![offset as i64, BATCH as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<Vec<u8>>>(4)?,
            ))
        })?;
        rows.map(|row| {
            let (name, category, text, bg, icon_png) = row?;
            Ok(TagImport {
                name,
                category,
                text_color: color(text)?,
                bg_color: color(bg)?,
                icon_png,
            })
        })
        .collect()
    }

    fn links(&mut self, offset: usize) -> anyhow::Result<Vec<LinkImport>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT tag, meta_tag FROM links WHERE id > ?1 ORDER BY id LIMIT ?2")?;
        let rows = stmt.query_map(params![offset as i64, BATCH as i64], |row| {
            Ok(LinkImport {
                tag: row.get(0)?,
                meta_tag: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn records(&mut self, offset: usize) -> anyhow::Result<Vec<db::CsvImportRecord>> {
        csv_service::staged_records(&self.conn, offset)
    }
}

/// Parses `path` into a fresh staging database and returns what it holds; the export
/// uses it to check the file it just wrote with the parser of the import.
pub(super) fn parse_for_validation(path: &Path, limits: &Limits) -> AppResult<StagedCounts> {
    let staging = Staging::open()?;
    let counts = parse_archive_file(path, limits, &staging)?;
    staging.finish()?;
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::test_support::{png, write_zip, Env, ASSETS_HEADER, MANIFEST};
    use super::*;
    use crate::db;

    const CATEGORIES: &str = "name,position,text_color,bg_color\n";
    const TAGS: &str = "name,category,text_color,bg_color,icon\n";
    const META: &str = "tag,meta_tag\n";

    fn import(env: &Env, entries: &[(&str, &[u8])]) -> AppResult<CsvImportSummary> {
        import_with(env, entries, &Limits::DEFAULT)
    }

    fn import_with(
        env: &Env,
        entries: &[(&str, &[u8])],
        limits: &Limits,
    ) -> AppResult<CsvImportSummary> {
        let path = env.path("in.zip");
        write_zip(&path, entries);
        import_archive(&path, &env.permit(), limits)
    }

    fn untouched(env: &Env, revision: i64) {
        assert_eq!(env.revision(), revision, "revision");
        for table in [
            "tags",
            "tag_meta",
            "tag_categories",
            "tag_links",
            "tag_icons",
        ] {
            assert_eq!(
                env.count(&format!("SELECT COUNT(*) FROM {table}")),
                0,
                "{table}"
            );
        }
    }

    #[test]
    fn an_archive_restores_definitions_icons_links_and_assignments() {
        let env = Env::new();
        env.add_asset("/media/Photo.JPG");
        let icon = png(64, 200);
        let categories = format!("{CATEGORIES}Mood,1,#FF0000FF,\nPlace,0,,#00FF00FF\n");
        let tags = format!("{TAGS}calm,Mood,#0000FFFF,,icons/1.png\nrome,Place,,,\nlonely,,,,\n");
        let meta = format!("{META}calm,feeling\nrome,city\n");
        let assets = format!("{ASSETS_HEADER}photo.jpg,\"sunny rome\",1,trip,2\n");

        let summary = import(
            &env,
            &[
                ("manifest.json", MANIFEST.as_bytes()),
                ("assets.csv", assets.as_bytes()),
                ("categories.csv", categories.as_bytes()),
                ("tags.csv", tags.as_bytes()),
                ("meta_tags.csv", meta.as_bytes()),
                ("icons/1.png", &icon),
                ("icons/unused.png", b"not read"),
                ("notes.txt", b"unknown entries are ignored"),
            ],
        )
        .unwrap();

        assert_eq!(summary.categories_created, 2);
        // calm, rome, lonely, feeling, city; sunny comes from the assets row.
        assert_eq!(summary.tags_created, 5);
        assert_eq!(
            (
                summary.icons_set,
                summary.links_added,
                summary.links_skipped
            ),
            (1, 2, 0)
        );
        assert_eq!((summary.rows_read, summary.assets_updated), (1, 1));
        env.with(|conn| {
            let names: Vec<_> = db::list_tag_categories(conn)
                .unwrap()
                .into_iter()
                .map(|c| (c.name, c.position, c.text_color, c.bg_color))
                .collect();
            assert_eq!(
                names,
                [
                    ("Place".to_string(), 0, None, Some(0x00FF_00FF)),
                    ("Mood".to_string(), 1, Some(0xFF00_00FF), None)
                ],
                "file order of the positions, renumbered after the existing ones"
            );
        });
        assert_eq!(env.count("SELECT COUNT(*) FROM tag_icons"), 1);
        assert_eq!(env.count("SELECT COUNT(*) FROM tag_links"), 2);
        let (width, height) = env.with(|conn| {
            let png: Vec<u8> = conn
                .query_row("SELECT png FROM tag_icons", [], |row| row.get(0))
                .unwrap();
            let picture = image::load_from_memory(&png).unwrap();
            (picture.width(), picture.height())
        });
        assert_eq!((width, height), (32, 32));
        assert_eq!(
            env.count("SELECT COUNT(*) FROM tags WHERE name = 'lonely' AND NOT EXISTS (SELECT 1 FROM asset_tags WHERE tag_id = tags.id)"),
            1,
            "a defined tag without media survives the orphan sweep"
        );
    }

    #[test]
    fn an_archive_with_only_a_manifest_is_a_valid_empty_import() {
        let env = Env::new();
        let revision = env.revision();
        let summary = import(&env, &[("manifest.json", MANIFEST.as_bytes())]).unwrap();
        assert_eq!(summary.rows_read + summary.tags_created, 0);
        assert_eq!(env.revision(), revision);
    }

    #[test]
    fn a_second_import_of_the_same_archive_changes_nothing() {
        let env = Env::new();
        env.add_asset("/media/a.jpg");
        let categories = format!("{CATEGORIES}Mood,0,#FF0000FF,\n");
        let tags = format!("{TAGS}calm,mood,#0000FFFF,#11223344,icons/1.png\n");
        let meta = format!("{META}calm,feeling\n");
        let assets = format!("{ASSETS_HEADER}a.jpg,calm,,,\n");
        let icon = png(32, 9);
        let entries: Vec<(&str, &[u8])> = vec![
            ("manifest.json", MANIFEST.as_bytes()),
            ("assets.csv", assets.as_bytes()),
            ("categories.csv", categories.as_bytes()),
            ("tags.csv", tags.as_bytes()),
            ("meta_tags.csv", meta.as_bytes()),
            ("icons/1.png", &icon),
        ];

        let first = import(&env, &entries).unwrap();
        let revision = env.revision();
        let second = import(&env, &entries).unwrap();

        assert!(first.tags_created > 0 && first.icons_set == 1);
        assert_eq!(
            (
                second.categories_created + second.categories_updated,
                second.tags_created + second.tags_updated,
                second.icons_set,
                second.links_added,
                second.assets_updated
            ),
            (0, 0, 0, 0, 0)
        );
        assert_eq!(
            env.revision(),
            revision,
            "nothing changed: no revision bump"
        );
    }

    #[test]
    fn the_library_wins_every_conflict_and_categories_match_without_case() {
        let env = Env::new();
        env.with(|conn| {
            let category = db::create_tag_category(conn, "Mood", Some(0x1111_11FF), None).unwrap();
            let tag = db::create_tag(conn, "calm", Some(category.id)).unwrap();
            db::update_tag_style(conn, tag.id, Some(0x2222_22FF), None).unwrap();
            db::set_tag_icon(
                conn,
                tag.id,
                &crate::services::tag_icon::encode_tag_icon(&png(32, 1)).unwrap(),
            )
            .unwrap();
            db::create_tag_category(conn, "Other", None, None).unwrap();
        });
        let icon_before: Vec<u8> = env.with(|conn| {
            conn.query_row("SELECT png FROM tag_icons", [], |row| row.get(0))
                .unwrap()
        });
        let categories = format!("{CATEGORIES}MOOD,5,#AAAAAAAA,#BBBBBBBB\n");
        let tags = format!("{TAGS}calm,other,#CCCCCCCC,#DDDDDDDD,icons/1.png\n");
        let icon = png(32, 99);

        let summary = import(
            &env,
            &[
                ("manifest.json", MANIFEST.as_bytes()),
                ("categories.csv", categories.as_bytes()),
                ("tags.csv", tags.as_bytes()),
                ("icons/1.png", &icon),
            ],
        )
        .unwrap();

        assert_eq!(
            (summary.categories_created, summary.categories_updated),
            (0, 1)
        );
        assert_eq!(
            (
                summary.tags_created,
                summary.tags_updated,
                summary.icons_set
            ),
            (0, 1, 0)
        );
        env.with(|conn| {
            let categories = db::list_tag_categories(conn).unwrap();
            assert_eq!(categories.len(), 2, "no duplicate of Mood");
            assert_eq!(categories[0].name, "Mood");
            assert_eq!(categories[0].position, 0, "position is the library's");
            assert_eq!(categories[0].text_color, Some(0x1111_11FF), "kept");
            assert_eq!(categories[0].bg_color, Some(0xBBBB_BBBB), "filled");
            let (category, text, bg): (i64, Option<i64>, Option<i64>) = conn
                .query_row(
                    "SELECT category_id, text_color, bg_color FROM tag_meta",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .unwrap();
            assert_eq!(category, categories[0].id, "the tag keeps its category");
            assert_eq!(text, Some(0x2222_22FF), "kept");
            assert_eq!(bg, Some(0xDDDD_DDDD), "filled");
            let icon_after: Vec<u8> = conn
                .query_row("SELECT png FROM tag_icons", [], |row| row.get(0))
                .unwrap();
            assert_eq!(icon_after, icon_before);
        });
    }

    #[test]
    fn a_link_that_would_cycle_with_the_library_is_skipped_and_counted_in_file_order() {
        let env = Env::new();
        env.with(|conn| {
            let a = db::create_tag(conn, "a", None).unwrap();
            db::set_tag_meta_tags(conn, a.id, &["b".to_string()]).unwrap();
        });
        let meta = format!("{META}b,c\nc,a\nb,a\n");

        let summary = import(
            &env,
            &[
                ("manifest.json", MANIFEST.as_bytes()),
                ("meta_tags.csv", meta.as_bytes()),
            ],
        )
        .unwrap();

        assert_eq!((summary.links_added, summary.links_skipped), (1, 2));
        assert_eq!(env.count("SELECT COUNT(*) FROM tag_links"), 2);
    }

    #[test]
    fn a_self_link_in_the_file_rejects_the_whole_document() {
        let env = Env::new();
        let revision = env.revision();
        let categories = format!("{CATEGORIES}Mood,0,,\n");
        let meta = format!("{META}calm,feeling\ncalm,CALM\n");
        let error = import(
            &env,
            &[
                ("manifest.json", MANIFEST.as_bytes()),
                ("categories.csv", categories.as_bytes()),
                ("meta_tags.csv", meta.as_bytes()),
            ],
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("meta_tags.csv: row 3"),
            "{error}"
        );
        untouched(&env, revision);
    }

    #[test]
    fn a_bad_manifest_rejects_the_document_before_any_database_work() {
        let env = Env::new();
        let revision = env.revision();
        let tags = format!("{TAGS}calm,,,,\n");
        for (entries, reason) in [
            (vec![("tags.csv", tags.as_bytes())], "no manifest.json"),
            (
                vec![
                    (
                        "manifest.json",
                        br#"{"format":"other","version":1}"# as &[u8],
                    ),
                    ("tags.csv", tags.as_bytes()),
                ],
                "not a Tagrove",
            ),
            (
                vec![
                    (
                        "manifest.json",
                        br#"{"format":"io.github.mediatagger.tags-export","version":2}"# as &[u8],
                    ),
                    ("tags.csv", tags.as_bytes()),
                ],
                "version 2",
            ),
        ] {
            let error = import(&env, &entries).unwrap_err();
            assert!(error.to_string().contains(reason), "{error}");
            untouched(&env, revision);
        }
    }

    #[test]
    fn invalid_cells_reject_the_document_and_name_the_file_and_row() {
        let env = Env::new();
        let revision = env.revision();
        let good = format!("{TAGS}fine,,,,\n");
        for (name, content, reason) in [
            (
                "tags.csv",
                format!("{good}bad name,,,,\n"),
                "tags.csv: row 3",
            ),
            ("tags.csv", format!("{good}x,,red,,\n"), "invalid colour"),
            ("tags.csv", format!("{good}FINE,,,,\n"), "duplicate tag"),
            (
                "tags.csv",
                format!("{good}x,,,,../evil.png\n"),
                "invalid icon entry",
            ),
            (
                "tags.csv",
                format!("{good}x,,,,icons/missing.png\n"),
                "missing",
            ),
            (
                "tags.csv",
                "name,category\nx,\n".to_string(),
                "missing required header",
            ),
            (
                "categories.csv",
                format!("{CATEGORIES}A,0,,\na,1,,\n"),
                "duplicate category",
            ),
            (
                "categories.csv",
                format!("{CATEGORIES}A,x,,\n"),
                "invalid position",
            ),
            (
                "categories.csv",
                format!("{CATEGORIES}  ,0,,\n"),
                "invalid category name",
            ),
            (
                "meta_tags.csv",
                format!("{META}a;b,c\n"),
                "meta_tags.csv: row 2",
            ),
        ] {
            let error = import(
                &env,
                &[
                    ("manifest.json", MANIFEST.as_bytes()),
                    (name, content.as_bytes()),
                ],
            )
            .unwrap_err();
            assert!(error.to_string().contains(reason), "{reason}: {error}");
            untouched(&env, revision);
        }
    }

    #[test]
    fn a_corrupt_picture_rejects_the_document() {
        let env = Env::new();
        let revision = env.revision();
        let categories = format!("{CATEGORIES}Mood,0,,\n");
        let tags = format!("{TAGS}calm,mood,,,icons/1.png\n");
        let mut broken = png(32, 5);
        broken.truncate(broken.len() / 2);
        for bytes in [broken, b"plain text".to_vec(), Vec::new()] {
            let error = import(
                &env,
                &[
                    ("manifest.json", MANIFEST.as_bytes()),
                    ("categories.csv", categories.as_bytes()),
                    ("tags.csv", tags.as_bytes()),
                    ("icons/1.png", &bytes),
                ],
            )
            .unwrap_err();
            assert!(error.to_string().contains("iconUnreadable"), "{error}");
            untouched(&env, revision);
        }
    }

    #[test]
    fn size_limits_apply_to_the_entry_the_total_and_the_archive() {
        let env = Env::new();
        let tags = format!("{TAGS}calm,,,,icons/1.png\n");
        let icon = png(32, 5);
        let entries: Vec<(&str, &[u8])> = vec![
            ("manifest.json", MANIFEST.as_bytes()),
            ("tags.csv", tags.as_bytes()),
            ("icons/1.png", &icon),
        ];
        let limits = Limits::DEFAULT;
        import_with(&env, &entries, &limits).unwrap();

        let too_small = |limits: Limits, reason: &str| {
            let fresh = Env::new();
            let error = import_with(&fresh, &entries, &limits)
                .unwrap_err()
                .to_string();
            assert!(error.contains(reason), "{reason}: {error}");
            assert_eq!(fresh.count("SELECT COUNT(*) FROM tags"), 0);
        };
        too_small(
            Limits {
                max_table_bytes: tags.len() as u64 - 1,
                ..limits
            },
            "tags.csv",
        );
        too_small(
            Limits {
                max_icon_bytes: icon.len() as u64 - 1,
                ..limits
            },
            "icons/1.png",
        );
        too_small(
            Limits {
                max_manifest_bytes: 10,
                ..limits
            },
            "manifest.json",
        );
        too_small(
            Limits {
                max_archive_bytes: 10,
                ..limits
            },
            "file size limit",
        );
        too_small(
            Limits {
                max_entries: 2,
                ..limits
            },
            "too many entries",
        );
        too_small(
            Limits {
                max_table_records: 0,
                ..limits
            },
            "limit of 0 records",
        );
        too_small(
            Limits {
                max_expanded_bytes: (MANIFEST.len() + tags.len() + icon.len() - 1) as u64,
                ..limits
            },
            "limit exceeded",
        );
        let exact = Limits {
            max_table_bytes: tags.len() as u64,
            max_icon_bytes: icon.len() as u64,
            max_expanded_bytes: (MANIFEST.len() + tags.len() + icon.len()) as u64,
            ..limits
        };
        import_with(&Env::new(), &entries, &exact).unwrap();
    }

    #[test]
    fn a_zip_is_recognized_by_content_and_any_other_file_is_the_legacy_csv() {
        let env = Env::new();
        env.add_asset("/media/a.jpg");
        let legacy = env.path("tags.zip");
        fs::write(&legacy, format!("{ASSETS_HEADER}a.jpg,cat,1,,\n")).unwrap();
        let summary = import_metadata(legacy.to_str().unwrap(), &env.permit()).unwrap();
        assert_eq!(
            (
                summary.rows_read,
                summary.rows_applied,
                summary.assets_updated
            ),
            (1, 1, 1)
        );
        assert_eq!(
            (
                summary.categories_created,
                summary.tags_created,
                summary.icons_set,
                summary.links_added
            ),
            (0, 0, 0, 0),
            "a legacy CSV leaves the definition counters at zero"
        );
        assert_eq!(
            env.count("SELECT COUNT(*) FROM tag_meta"),
            0,
            "a tag of a CSV is not defined"
        );

        let archive = env.path("archive.csv");
        write_zip(&archive, &[("manifest.json", MANIFEST.as_bytes())]);
        import_metadata(archive.to_str().unwrap(), &env.permit()).unwrap();

        let broken = env.path("broken.csv");
        fs::write(&broken, b"PK\x03\x04 this is not an archive").unwrap();
        let error = import_metadata(broken.to_str().unwrap(), &env.permit()).unwrap_err();
        assert!(
            !error.to_string().contains("missing required header"),
            "{error}"
        );

        let directory = env.path("exports");
        assert!(import_metadata(directory.to_str().unwrap(), &env.permit()).is_err());
        assert!(import_metadata(env.path("missing").to_str().unwrap(), &env.permit()).is_err());
    }

    #[test]
    fn the_legacy_csv_keeps_its_tag_without_definition_and_its_orphan_sweep() {
        let env = Env::new();
        env.add_asset("/media/a.jpg");
        env.with(|conn| {
            conn.execute("INSERT INTO tags(name) VALUES ('orphan')", [])
                .unwrap()
        });
        let path = env.path("legacy.csv");
        fs::write(&path, format!("{ASSETS_HEADER}a.jpg,cat dog,,,\n")).unwrap();
        let revision = env.revision();

        let summary = import_metadata(path.to_str().unwrap(), &env.permit()).unwrap();

        assert_eq!(summary.assets_updated, 1);
        assert_eq!(env.revision(), revision + 1);
        assert_eq!(
            env.count("SELECT COUNT(*) FROM tags WHERE name = 'orphan'"),
            0
        );
        assert_eq!(env.count("SELECT COUNT(*) FROM tags"), 2);
    }
}
