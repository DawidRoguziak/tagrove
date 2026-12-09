//! Import of metadata with tag definitions (plan csv-tag-definitions): the categories,
//! tags, icons and meta-tag links of an export archive, then its `assets.csv` records, in
//! one immediate transaction. The file only fills gaps: a value the library already has
//! always wins and nothing is removed. The caller parsed and validated the whole
//! document before it calls in here.

use super::*;
use crate::models::CsvImportSummary;

/// A category of the file: the name is normalized, a colour is `0xRRGGBBAA`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryImport {
    pub name: String,
    pub text_color: Option<u32>,
    pub bg_color: Option<u32>,
}

/// A defined tag of the file; `icon_png` is an icon already encoded for storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagImport {
    pub name: String,
    pub category: Option<String>,
    pub text_color: Option<u32>,
    pub bg_color: Option<u32>,
    pub icon_png: Option<Vec<u8>>,
}

/// "`tag` has the meta-tag `meta_tag`"; both names are normalized and differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkImport {
    pub tag: String,
    pub meta_tag: String,
}

/// The parsed document, read in batches from `offset` (empty at the end). A batch is
/// read again from offset 0 when the transaction is retried.
pub trait MetadataImportSource {
    /// In the order the categories are appended.
    fn categories(&mut self, offset: usize) -> anyhow::Result<Vec<CategoryImport>>;
    fn tags(&mut self, offset: usize) -> anyhow::Result<Vec<TagImport>>;
    /// In file order: a link that closes a cycle with the ones before it is skipped.
    fn links(&mut self, offset: usize) -> anyhow::Result<Vec<LinkImport>>;
    fn records(&mut self, offset: usize) -> anyhow::Result<Vec<CsvImportRecord>>;
}

/// What the definitions of a document changed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DefinitionCounts {
    pub categories_created: usize,
    pub categories_updated: usize,
    pub tags_created: usize,
    pub tags_updated: usize,
    pub icons_set: usize,
    pub links_added: usize,
    pub links_skipped: usize,
}

impl DefinitionCounts {
    /// Whether the library changed (a skipped link changes nothing).
    pub fn changed(&self) -> bool {
        self.categories_created
            + self.categories_updated
            + self.tags_created
            + self.tags_updated
            + self.icons_set
            + self.links_added
            > 0
    }
}

/// Imports a document in one transaction: categories, tags, icons, meta-tag links, the
/// `assets.csv` records, the orphan sweep, and one library revision bump when anything
/// changed. Busy databases are retried like every write.
pub fn import_metadata(
    conn: &mut Connection,
    source: &mut impl MetadataImportSource,
) -> anyhow::Result<CsvImportSummary> {
    retry_immediate_transaction(conn, |tx| {
        let definitions = apply_definitions(tx, source)?;
        let records = apply_csv_record_batches(tx, |offset| source.records(offset))?;
        cleanup_orphan_tags(tx)?;
        if definitions.changed() || records.assets_updated > 0 {
            bump_library_revision_in_tx(tx)?;
        }
        Ok(CsvImportSummary {
            rows_read: records.rows_read,
            rows_applied: records.rows_applied,
            assets_matched: records.assets_matched,
            assets_updated: records.assets_updated,
            categories_created: definitions.categories_created,
            categories_updated: definitions.categories_updated,
            tags_created: definitions.tags_created,
            tags_updated: definitions.tags_updated,
            icons_set: definitions.icons_set,
            links_added: definitions.links_added,
            links_skipped: definitions.links_skipped,
        })
    })
}

fn for_each_batch<T>(
    mut read: impl FnMut(usize) -> anyhow::Result<Vec<T>>,
    mut apply: impl FnMut(T) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut offset = 0;
    loop {
        let batch = read(offset)?;
        if batch.is_empty() {
            return Ok(());
        }
        offset += batch.len();
        for item in batch {
            apply(item)?;
        }
    }
}

fn apply_definitions(
    tx: &rusqlite::Transaction<'_>,
    source: &mut impl MetadataImportSource,
) -> anyhow::Result<DefinitionCounts> {
    let mut counts = DefinitionCounts::default();
    for_each_batch(
        |offset| source.categories(offset),
        |category| {
            fill_category(tx, &category, &mut counts)?;
            Ok(())
        },
    )?;
    for_each_batch(
        |offset| source.tags(offset),
        |tag| apply_tag(tx, &tag, &mut counts),
    )?;
    for_each_batch(
        |offset| source.links(offset),
        |link| apply_link(tx, &link, &mut counts),
    )?;
    Ok(counts)
}

/// The ID of the category `category.name`, created at the end when the library has none;
/// a colour the library's category lacks is filled from the file.
fn fill_category(
    tx: &rusqlite::Transaction<'_>,
    category: &CategoryImport,
    counts: &mut DefinitionCounts,
) -> anyhow::Result<i64> {
    let existing = tx
        .prepare_cached("SELECT id FROM tag_categories WHERE name = ?1 COLLATE NOCASE")?
        .query_row(params![category.name], |row| row.get::<_, i64>(0))
        .optional()?;
    let Some(id) = existing else {
        let position: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM tag_categories",
            [],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO tag_categories(name, position, text_color, bg_color)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                category.name,
                position,
                category.text_color,
                category.bg_color
            ],
        )?;
        counts.categories_created += 1;
        return Ok(tx.last_insert_rowid());
    };
    let filled = tx
        .prepare_cached(
            "UPDATE tag_categories SET
               text_color = COALESCE(text_color, ?2),
               bg_color = COALESCE(bg_color, ?3)
             WHERE id = ?1
               AND ((text_color IS NULL AND ?2 IS NOT NULL)
                    OR (bg_color IS NULL AND ?3 IS NOT NULL))",
        )?
        .execute(params![id, category.text_color, category.bg_color])?;
    counts.categories_updated += filled;
    Ok(id)
}

/// The ID of the tag `name`; a missing one is created as a defined tag.
fn tag_for_import(
    tx: &rusqlite::Transaction<'_>,
    name: &str,
    counts: &mut DefinitionCounts,
) -> anyhow::Result<i64> {
    if let Some(id) = tag_id_by_name(tx, name)? {
        return Ok(id);
    }
    tx.prepare_cached("INSERT INTO tags(name) VALUES (?1)")?
        .execute(params![name])?;
    let id = tx.last_insert_rowid();
    define_tag_in_tx(tx, id)?;
    counts.tags_created += 1;
    Ok(id)
}

fn apply_tag(
    tx: &rusqlite::Transaction<'_>,
    tag: &TagImport,
    counts: &mut DefinitionCounts,
) -> anyhow::Result<()> {
    let created_before = counts.tags_created;
    let tag_id = tag_for_import(tx, &tag.name, counts)?;
    let created = counts.tags_created != created_before;
    let mut changed = false;
    changed |= tx
        .prepare_cached("INSERT INTO tag_meta(tag_id) VALUES (?1) ON CONFLICT(tag_id) DO NOTHING")?
        .execute(params![tag_id])?
        > 0;
    if let Some(name) = &tag.category {
        let category_id = fill_category(
            tx,
            &CategoryImport {
                name: name.clone(),
                text_color: None,
                bg_color: None,
            },
            counts,
        )?;
        changed |= tx
            .prepare_cached(
                "UPDATE tag_meta SET category_id = ?2 WHERE tag_id = ?1 AND category_id IS NULL",
            )?
            .execute(params![tag_id, category_id])?
            > 0;
    }
    changed |= tx
        .prepare_cached(
            "UPDATE tag_meta SET
               text_color = COALESCE(text_color, ?2),
               bg_color = COALESCE(bg_color, ?3)
             WHERE tag_id = ?1
               AND ((text_color IS NULL AND ?2 IS NOT NULL)
                    OR (bg_color IS NULL AND ?3 IS NOT NULL))",
        )?
        .execute(params![tag_id, tag.text_color, tag.bg_color])?
        > 0;
    if let Some(png) = &tag.icon_png {
        anyhow::ensure!(
            png.len() <= MAX_TAG_ICON_BYTES,
            "{}",
            crate::models::tag_errors::ICON_FILE_TOO_LARGE
        );
        let has_icon = tx
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM tag_icons WHERE tag_id = ?1)")?
            .query_row(params![tag_id], |row| row.get::<_, bool>(0))?;
        if !has_icon {
            set_tag_icon_in_tx(tx, tag_id, png)?;
            counts.icons_set += 1;
            changed = true;
        }
    }
    if changed && !created {
        counts.tags_updated += 1;
    }
    Ok(())
}

fn apply_link(
    tx: &rusqlite::Transaction<'_>,
    link: &LinkImport,
    counts: &mut DefinitionCounts,
) -> anyhow::Result<()> {
    let tag_id = tag_for_import(tx, &link.tag, counts)?;
    let meta_id = tag_for_import(tx, &link.meta_tag, counts)?;
    let exists = tx
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM tag_links WHERE tag_id = ?1 AND meta_tag_id = ?2)",
        )?
        .query_row(params![tag_id, meta_id], |row| row.get::<_, bool>(0))?;
    if exists {
        return Ok(());
    }
    // The library wins: a pair that closes a cycle with the links already there is
    // skipped (and so is a pair of one tag, which only a legacy name can make).
    if tag_link_would_cycle(tx, tag_id, meta_id)? {
        counts.links_skipped += 1;
        return Ok(());
    }
    define_tag_in_tx(tx, tag_id)?;
    tx.prepare_cached("INSERT INTO tag_links(tag_id, meta_tag_id) VALUES (?1, ?2)")?
        .execute(params![tag_id, meta_id])?;
    counts.links_added += 1;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fixture {
        categories: Vec<CategoryImport>,
        tags: Vec<TagImport>,
        links: Vec<LinkImport>,
        records: Vec<CsvImportRecord>,
    }

    fn batch<T: Clone>(items: &[T], offset: usize) -> anyhow::Result<Vec<T>> {
        Ok(items.iter().skip(offset).take(512).cloned().collect())
    }

    impl MetadataImportSource for Fixture {
        fn categories(&mut self, offset: usize) -> anyhow::Result<Vec<CategoryImport>> {
            batch(&self.categories, offset)
        }
        fn tags(&mut self, offset: usize) -> anyhow::Result<Vec<TagImport>> {
            batch(&self.tags, offset)
        }
        fn links(&mut self, offset: usize) -> anyhow::Result<Vec<LinkImport>> {
            batch(&self.links, offset)
        }
        fn records(&mut self, offset: usize) -> anyhow::Result<Vec<CsvImportRecord>> {
            batch(&self.records, offset)
        }
    }

    fn open() -> Connection {
        let conn = Connection::open_in_memory().expect("db");
        conn.pragma_update(None, "foreign_keys", "ON").expect("fk");
        init_schema(&conn).expect("schema");
        conn
    }

    fn tag(name: &str) -> TagImport {
        TagImport {
            name: name.to_string(),
            category: None,
            text_color: None,
            bg_color: None,
            icon_png: None,
        }
    }

    fn link(tag: &str, meta_tag: &str) -> LinkImport {
        LinkImport {
            tag: tag.to_string(),
            meta_tag: meta_tag.to_string(),
        }
    }

    fn category(name: &str, text: Option<u32>, bg: Option<u32>) -> CategoryImport {
        CategoryImport {
            name: name.to_string(),
            text_color: text,
            bg_color: bg,
        }
    }

    #[test]
    fn an_existing_colour_is_never_overwritten_and_a_missing_one_is_filled() {
        let mut conn = open();
        create_tag_category(&mut conn, "Mood", Some(0x1111_11FF), None).unwrap();
        let mut source = Fixture {
            categories: vec![category("mood", Some(0x2222_22FF), Some(0x3333_33FF))],
            ..Fixture::default()
        };

        let summary = import_metadata(&mut conn, &mut source).unwrap();

        assert_eq!(
            (summary.categories_created, summary.categories_updated),
            (0, 1)
        );
        let categories = list_tag_categories(&conn).unwrap();
        assert_eq!(categories.len(), 1);
        assert_eq!(categories[0].name, "Mood", "the library's spelling stays");
        assert_eq!(categories[0].text_color, Some(0x1111_11FF));
        assert_eq!(categories[0].bg_color, Some(0x3333_33FF));
    }

    #[test]
    fn a_missing_category_is_appended_after_the_existing_ones_in_file_order() {
        let mut conn = open();
        create_tag_category(&mut conn, "First", None, None).unwrap();
        let mut source = Fixture {
            categories: vec![category("b", None, None), category("a", None, None)],
            ..Fixture::default()
        };

        import_metadata(&mut conn, &mut source).unwrap();

        let names: Vec<_> = list_tag_categories(&conn)
            .unwrap()
            .into_iter()
            .map(|category| category.name)
            .collect();
        assert_eq!(names, ["First", "b", "a"]);
    }

    #[test]
    fn a_tag_without_media_survives_and_a_second_import_changes_nothing() {
        let mut conn = open();
        let mut source = Fixture {
            categories: vec![category("Mood", Some(0xFF00_00FF), None)],
            tags: vec![TagImport {
                category: Some("mood".to_string()),
                text_color: Some(0x0000_FFFF),
                ..tag("calm")
            }],
            links: vec![link("calm", "feeling")],
            ..Fixture::default()
        };

        let first = import_metadata(&mut conn, &mut source).unwrap();
        let revision = current_library_revision(&conn).unwrap();
        let second = import_metadata(&mut conn, &mut source).unwrap();

        assert_eq!(
            (
                first.categories_created,
                first.tags_created,
                first.links_added
            ),
            (1, 2, 1),
            "the meta-tag of a link is created too"
        );
        assert_eq!(
            second.tags_created + second.tags_updated + second.links_added,
            0
        );
        assert_eq!(second.categories_created + second.categories_updated, 0);
        assert_eq!(current_library_revision(&conn).unwrap(), revision);
        let calm: i64 = conn
            .query_row("SELECT id FROM tags WHERE name = 'calm'", [], |row| {
                row.get(0)
            })
            .unwrap();
        let (category_id, text): (Option<i64>, Option<i64>) = conn
            .query_row(
                "SELECT category_id, text_color FROM tag_meta WHERE tag_id = ?1",
                [calm],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(category_id.is_some());
        assert_eq!(text, Some(0x0000_FFFF));
    }

    #[test]
    fn a_link_that_closes_a_cycle_with_the_library_is_skipped_and_counted() {
        let mut conn = open();
        let mut first = Fixture {
            links: vec![link("a", "b")],
            ..Fixture::default()
        };
        import_metadata(&mut conn, &mut first).unwrap();
        let mut second = Fixture {
            links: vec![link("b", "c"), link("c", "a"), link("b", "a")],
            ..Fixture::default()
        };

        let summary = import_metadata(&mut conn, &mut second).unwrap();

        assert_eq!((summary.links_added, summary.links_skipped), (1, 2));
        let links: i64 = conn
            .query_row("SELECT COUNT(*) FROM tag_links", [], |row| row.get(0))
            .unwrap();
        assert_eq!(links, 2);
    }

    #[test]
    fn an_existing_icon_is_kept_and_a_new_one_is_stored_once() {
        let mut conn = open();
        let png_a = b"\x89PNG\r\n\x1a\nA".to_vec();
        let png_b = b"\x89PNG\r\n\x1a\nB".to_vec();
        let mut source = Fixture {
            tags: vec![TagImport {
                icon_png: Some(png_a.clone()),
                ..tag("calm")
            }],
            ..Fixture::default()
        };
        assert_eq!(
            import_metadata(&mut conn, &mut source).unwrap().icons_set,
            1
        );
        source.tags[0].icon_png = Some(png_b);

        let summary = import_metadata(&mut conn, &mut source).unwrap();

        assert_eq!(summary.icons_set, 0);
        let stored: Vec<u8> = conn
            .query_row("SELECT png FROM tag_icons", [], |row| row.get(0))
            .unwrap();
        assert_eq!(stored, png_a);
    }

    #[test]
    fn a_database_failure_rolls_back_definitions_and_revision() {
        let mut conn = open();
        let revision = current_library_revision(&conn).unwrap();
        conn.execute_batch(
            "CREATE TEMP TRIGGER fail_links BEFORE INSERT ON tag_links
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
        )
        .unwrap();
        let mut source = Fixture {
            categories: vec![category("Mood", None, None)],
            tags: vec![tag("calm")],
            links: vec![link("calm", "feeling")],
            ..Fixture::default()
        };

        assert!(import_metadata(&mut conn, &mut source).is_err());

        assert_eq!(current_library_revision(&conn).unwrap(), revision);
        assert!(list_tag_categories(&conn).unwrap().is_empty());
        let tags: i64 = conn
            .query_row("SELECT COUNT(*) FROM tags", [], |row| row.get(0))
            .unwrap();
        assert_eq!(tags, 0);
    }
}
