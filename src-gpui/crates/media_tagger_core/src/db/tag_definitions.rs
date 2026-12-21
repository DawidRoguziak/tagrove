//! Tag definitions (ADR 0076): categories, a tag's own style and category, its icon and
//! its meta-tags. A tag with a `tag_meta` row is *defined* and outlives its last
//! asset; so does a tag named by a link on either side. Every place that removes tags
//! without assets uses the one predicate below.

use super::*;

/// The four tables and three indexes of tag definitions, created by `init_schema`
/// (schema version 4). `tags`, `asset_tags` and `assets` are unchanged.
/// `idx_tag_icons_version` covers the icon version, so a list of tags reads it without
/// the icon's bytes (`tag_catalog.rs`).
pub(super) const TAG_DEFINITION_SCHEMA_SQL: &str = "
    CREATE TABLE IF NOT EXISTS tag_categories (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      name TEXT NOT NULL UNIQUE COLLATE NOCASE,
      position INTEGER NOT NULL,
      text_color INTEGER NULL,
      bg_color INTEGER NULL
    );
    CREATE TABLE IF NOT EXISTS tag_meta (
      tag_id INTEGER PRIMARY KEY REFERENCES tags(id) ON DELETE CASCADE,
      category_id INTEGER NULL REFERENCES tag_categories(id) ON DELETE SET NULL,
      text_color INTEGER NULL,
      bg_color INTEGER NULL
    );
    CREATE TABLE IF NOT EXISTS tag_icons (
      tag_id INTEGER PRIMARY KEY REFERENCES tag_meta(tag_id) ON DELETE CASCADE,
      png BLOB NOT NULL,
      version INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS tag_links (
      tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
      meta_tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
      PRIMARY KEY (tag_id, meta_tag_id),
      CHECK (tag_id <> meta_tag_id)
    );
    CREATE INDEX IF NOT EXISTS idx_tag_links_meta ON tag_links(meta_tag_id, tag_id);
    CREATE INDEX IF NOT EXISTS idx_tag_meta_category ON tag_meta(category_id);
    DROP INDEX IF EXISTS idx_tag_icons_version;
    CREATE INDEX idx_tag_icons_version ON tag_icons(tag_id, version);
";

/// The tables of tag definitions. A database has all of them or none (a backup of a
/// version before 4).
pub(super) const TAG_DEFINITION_TABLES: [&str; 4] =
    ["tag_categories", "tag_meta", "tag_icons", "tag_links"];

/// The largest stored tag icon in bytes. The icon writer stores a 32×32 PNG, far below
/// it; backup validation rejects a larger one.
pub const MAX_TAG_ICON_BYTES: usize = 256 * 1024;

/// The orphan rule, for the row alias `tags`: a tag that no asset carries, that has no
/// definition and that no link names on either side. Only such a tag is ever deleted
/// for lack of assets.
macro_rules! orphan_tag {
    () => {
        "NOT EXISTS (SELECT 1 FROM asset_tags WHERE asset_tags.tag_id = tags.id)
         AND NOT EXISTS (SELECT 1 FROM tag_meta WHERE tag_meta.tag_id = tags.id)
         AND NOT EXISTS (SELECT 1 FROM tag_links WHERE tag_links.tag_id = tags.id)
         AND NOT EXISTS (SELECT 1 FROM tag_links WHERE tag_links.meta_tag_id = tags.id)"
    };
}

/// Deletes every tag the orphan rule allows (the library-wide sweep).
pub const DELETE_ORPHAN_TAGS_SQL: &str = concat!("DELETE FROM tags WHERE ", orphan_tag!());

/// Deletes the tag `?1` when the orphan rule allows it (a removed candidate of a tag
/// write). Every lookup is an index search.
pub const DELETE_ORPHAN_TAG_BY_ID_SQL: &str =
    concat!("DELETE FROM tags WHERE id = ?1 AND ", orphan_tag!());

/// Whether the link "`tag_id` has the meta-tag `meta_tag_id`" would close a cycle:
/// `tag_id` is `meta_tag_id` or is reachable from it along the existing links.
pub(crate) fn tag_link_would_cycle(
    conn: &Connection,
    tag_id: i64,
    meta_tag_id: i64,
) -> anyhow::Result<bool> {
    if tag_id == meta_tag_id {
        return Ok(true);
    }
    Ok(conn
        .prepare_cached(
            "WITH RECURSIVE reach(id) AS (
               SELECT ?1
               UNION
               SELECT l.meta_tag_id FROM tag_links l JOIN reach ON l.tag_id = reach.id
             )
             SELECT EXISTS(SELECT 1 FROM reach WHERE id = ?2)",
        )?
        .query_row(params![meta_tag_id, tag_id], |row| row.get::<_, bool>(0))?)
}

/// Moves the definition of `redundant_id` onto `keeper_id` before canonicalization
/// deletes the duplicate. The kept tag wins every conflict: a style or category field
/// is taken from the duplicate only where the kept tag has none, its icon only when the
/// kept tag has none. Links move too, except one that would become a self-link, repeat a
/// link the kept tag has, or close a cycle.
pub(super) fn merge_tag_definition_in_tx(
    tx: &rusqlite::Transaction<'_>,
    keeper_id: i64,
    redundant_id: i64,
) -> anyhow::Result<()> {
    tx.execute(
        "INSERT INTO tag_meta(tag_id, category_id, text_color, bg_color)
         SELECT ?1, category_id, text_color, bg_color FROM tag_meta WHERE tag_id = ?2
         ON CONFLICT(tag_id) DO UPDATE SET
           category_id = COALESCE(tag_meta.category_id, excluded.category_id),
           text_color = COALESCE(tag_meta.text_color, excluded.text_color),
           bg_color = COALESCE(tag_meta.bg_color, excluded.bg_color)",
        params![keeper_id, redundant_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO tag_icons(tag_id, png, version)
         SELECT ?1, png, version FROM tag_icons
         WHERE tag_id = ?2 AND EXISTS (SELECT 1 FROM tag_meta WHERE tag_id = ?1)",
        params![keeper_id, redundant_id],
    )?;

    let collect = |sql: &str| -> anyhow::Result<Vec<i64>> {
        let mut stmt = tx.prepare(sql)?;
        let rows = stmt.query_map(params![redundant_id], |row| row.get::<_, i64>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    };
    let metas =
        collect("SELECT meta_tag_id FROM tag_links WHERE tag_id = ?1 ORDER BY meta_tag_id")?;
    let members = collect("SELECT tag_id FROM tag_links WHERE meta_tag_id = ?1 ORDER BY tag_id")?;
    // Off the graph first, so the cycle checks below see the merged graph.
    tx.execute(
        "DELETE FROM tag_links WHERE tag_id = ?1 OR meta_tag_id = ?1",
        params![redundant_id],
    )?;
    let links = metas
        .into_iter()
        .map(|meta| (keeper_id, meta))
        .chain(members.into_iter().map(|member| (member, keeper_id)));
    for (tag_id, meta_tag_id) in links {
        if tag_link_would_cycle(tx, tag_id, meta_tag_id)? {
            continue;
        }
        tx.prepare_cached("INSERT OR IGNORE INTO tag_links(tag_id, meta_tag_id) VALUES (?1, ?2)")?
            .execute(params![tag_id, meta_tag_id])?;
    }
    tx.execute(
        "DELETE FROM tag_icons WHERE tag_id = ?1",
        params![redundant_id],
    )?;
    tx.execute(
        "DELETE FROM tag_meta WHERE tag_id = ?1",
        params![redundant_id],
    )?;
    Ok(())
}

/// Whether the table `name` exists.
fn table_exists(conn: &Connection, name: &str) -> anyhow::Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get::<_, bool>(0),
    )?)
}

/// Backup validation of tag definitions. A backup of a version before 4 has none of the
/// tables and passes; `init_schema` creates them in staging. When they are present, all
/// four must be, with the created declarations, valid values, icons within
/// [`MAX_TAG_ICON_BYTES`], categories that exist and no cycle of links.
pub(super) fn validate_backup_tag_definitions(conn: &Connection) -> anyhow::Result<()> {
    let mut present = 0;
    for table in TAG_DEFINITION_TABLES {
        present += usize::from(table_exists(conn, table)?);
    }
    if present == 0 {
        return Ok(());
    }
    anyhow::ensure!(
        present == TAG_DEFINITION_TABLES.len(),
        "backup contains an incomplete set of tag definition tables"
    );

    for (table, columns) in [
        (
            "tag_categories",
            &["id", "name", "position", "text_color", "bg_color"][..],
        ),
        (
            "tag_meta",
            &["tag_id", "category_id", "text_color", "bg_color"][..],
        ),
        ("tag_icons", &["tag_id", "png", "version"][..]),
        ("tag_links", &["tag_id", "meta_tag_id"][..]),
    ] {
        validate_table_columns(conn, table, columns)?;
    }
    for (table, column, not_null, primary_key_position) in [
        ("tag_categories", "id", false, 1),
        ("tag_categories", "name", true, 0),
        ("tag_categories", "position", true, 0),
        ("tag_categories", "text_color", false, 0),
        ("tag_categories", "bg_color", false, 0),
        ("tag_meta", "tag_id", false, 1),
        ("tag_meta", "category_id", false, 0),
        ("tag_meta", "text_color", false, 0),
        ("tag_meta", "bg_color", false, 0),
        ("tag_icons", "tag_id", false, 1),
        ("tag_icons", "png", true, 0),
        ("tag_icons", "version", true, 0),
        ("tag_links", "tag_id", true, 1),
        ("tag_links", "meta_tag_id", true, 2),
    ] {
        validate_column_constraints(conn, table, column, not_null, primary_key_position)?;
    }
    for (table, columns) in [
        ("tag_categories", &["name"][..]),
        ("tag_links", &["tag_id", "meta_tag_id"][..]),
    ] {
        anyhow::ensure!(
            has_unique_index(conn, table, columns)?,
            "backup table {table} is missing a required unique key"
        );
    }
    for (table, from, target, to, on_delete) in [
        ("tag_meta", "tag_id", "tags", "id", "CASCADE"),
        (
            "tag_meta",
            "category_id",
            "tag_categories",
            "id",
            "SET NULL",
        ),
        ("tag_icons", "tag_id", "tag_meta", "tag_id", "CASCADE"),
        ("tag_links", "tag_id", "tags", "id", "CASCADE"),
        ("tag_links", "meta_tag_id", "tags", "id", "CASCADE"),
    ] {
        anyhow::ensure!(
            has_foreign_key(conn, table, from, target, to, on_delete)?,
            "backup table {table} is missing a required foreign key"
        );
    }

    macro_rules! color {
        ($column:literal) => {
            concat!(
                "(",
                $column,
                " IS NOT NULL AND (typeof(",
                $column,
                ") <> 'integer' OR ",
                $column,
                " NOT BETWEEN 0 AND 4294967295))"
            )
        };
    }
    for (table, predicate) in [
        (
            "tag_categories",
            concat!(
                "typeof(id) <> 'integer' OR typeof(name) <> 'text' OR trim(name) = ''
                 OR typeof(position) <> 'integer' OR ",
                color!("text_color"),
                " OR ",
                color!("bg_color")
            ),
        ),
        (
            "tag_meta",
            concat!(
                "typeof(tag_id) <> 'integer'
                 OR (category_id IS NOT NULL AND typeof(category_id) <> 'integer') OR ",
                color!("text_color"),
                " OR ",
                color!("bg_color")
            ),
        ),
        (
            "tag_icons",
            "typeof(tag_id) <> 'integer' OR typeof(png) <> 'blob'
             OR substr(png, 1, 8) <> x'89504E470D0A1A0A'
             OR typeof(version) <> 'integer' OR version < 1",
        ),
        (
            "tag_links",
            "typeof(tag_id) <> 'integer' OR typeof(meta_tag_id) <> 'integer'
             OR tag_id = meta_tag_id",
        ),
    ] {
        let sql = format!("SELECT COUNT(*) FROM {table} WHERE {predicate}");
        let invalid = conn.query_row(&sql, [], |row| row.get::<_, i64>(0))?;
        anyhow::ensure!(invalid == 0, "backup table {table} contains invalid values");
    }
    {
        let mut stmt = conn.prepare("SELECT name FROM tag_categories")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            anyhow::ensure!(
                normalize_category_name(&name).is_ok(),
                "backup table tag_categories contains invalid values"
            );
        }
    }
    let oversized = conn.query_row(
        "SELECT COUNT(*) FROM tag_icons WHERE length(png) > ?1",
        [MAX_TAG_ICON_BYTES as i64],
        |row| row.get::<_, i64>(0),
    )?;
    anyhow::ensure!(
        oversized == 0,
        "backup contains a tag icon over the size limit"
    );
    // A stored icon is exactly TAG_ICON_SIZE square: a hand-made backup could declare
    // huge dimensions in a few bytes and make the interface decode a giant picture. The
    // IHDR chunk follows the 8-byte signature: length (4), "IHDR" (4), width (4),
    // height (4), the numbers big-endian.
    let mut size = Vec::with_capacity(8);
    size.extend_from_slice(&crate::models::TAG_ICON_SIZE.to_be_bytes());
    size.extend_from_slice(&crate::models::TAG_ICON_SIZE.to_be_bytes());
    let misshapen = conn.query_row(
        "SELECT COUNT(*) FROM tag_icons
         WHERE length(png) < 24 OR substr(png, 13, 4) <> x'49484452' OR substr(png, 17, 8) <> ?1",
        [size],
        |row| row.get::<_, i64>(0),
    )?;
    anyhow::ensure!(
        misshapen == 0,
        "backup contains a tag icon that is not {0}x{0} pixels",
        crate::models::TAG_ICON_SIZE
    );
    // `foreign_key_check` covers this too; kept explicit for a database whose
    // declaration it does not see.
    let lost_categories = conn.query_row(
        "SELECT COUNT(*) FROM tag_meta m WHERE m.category_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM tag_categories c WHERE c.id = m.category_id)",
        [],
        |row| row.get::<_, i64>(0),
    )?;
    anyhow::ensure!(
        lost_categories == 0,
        "backup contains a tag in a category that does not exist"
    );
    anyhow::ensure!(
        !tag_links_have_cycle(conn)?,
        "backup contains a cycle of tag links"
    );
    Ok(())
}

/// Whether the links form a cycle (Kahn's algorithm over every link).
fn tag_links_have_cycle(conn: &Connection) -> anyhow::Result<bool> {
    let mut stmt = conn.prepare("SELECT tag_id, meta_tag_id FROM tag_links")?;
    let mut out_edges = HashMap::<i64, Vec<i64>>::new();
    let mut in_degree = HashMap::<i64, usize>::new();
    let mut edges = 0usize;
    for row in stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))? {
        let (tag_id, meta_tag_id) = row?;
        out_edges.entry(tag_id).or_default().push(meta_tag_id);
        in_degree.entry(tag_id).or_default();
        *in_degree.entry(meta_tag_id).or_default() += 1;
        edges += 1;
    }
    let mut ready = in_degree
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    let mut removed = 0usize;
    while let Some(id) = ready.pop() {
        for next in out_edges.remove(&id).unwrap_or_default() {
            removed += 1;
            let degree = in_degree.get_mut(&next).expect("every target has a degree");
            *degree -= 1;
            if *degree == 0 {
                ready.push(next);
            }
        }
    }
    Ok(removed != edges)
}

/// Turns a database of the current schema into one of version 3 for tests: the tag
/// definition tables were added by version 4.
#[cfg(any(test, feature = "test-support"))]
pub const DROP_TAG_DEFINITION_TABLES_SQL: &str = "DROP TABLE tag_links; DROP TABLE tag_icons;
     DROP TABLE tag_meta; DROP TABLE tag_categories;";

#[cfg(test)]
mod tests {
    use super::*;

    /// The signature and the IHDR chunk's header of a 32 by 32 PNG: all the validation reads.
    const PNG: &str = "x'89504E470D0A1A0A0000000D494844520000002000000020'";

    fn open() -> Connection {
        let conn = Connection::open_in_memory().expect("db");
        conn.pragma_update(None, "foreign_keys", "ON")
            .expect("foreign keys");
        init_schema(&conn).expect("schema");
        conn
    }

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

    fn tag_id(conn: &Connection, name: &str) -> i64 {
        conn.query_row("SELECT id FROM tags WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .unwrap_or_else(|_| panic!("tag {name}"))
    }

    fn define(conn: &Connection, name: &str) {
        conn.execute(
            "INSERT INTO tag_meta(tag_id) VALUES (?1)",
            [tag_id(conn, name)],
        )
        .expect("define");
    }

    fn link(conn: &Connection, tag: &str, meta: &str) {
        conn.execute(
            "INSERT INTO tag_links(tag_id, meta_tag_id) VALUES (?1, ?2)",
            [tag_id(conn, tag), tag_id(conn, meta)],
        )
        .expect("link");
    }

    fn names(conn: &Connection) -> Vec<String> {
        let mut stmt = conn.prepare("SELECT name FROM tags ORDER BY name").unwrap();
        let rows = stmt.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    fn rows(conn: &Connection, sql: &str) -> Vec<String> {
        let mut stmt = conn.prepare(sql).unwrap();
        let rows = stmt.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    /// One asset in the root `/media` with a defined tag, a member and its meta-tag
    /// (linked, both without a definition) and a plain tag.
    fn library() -> Connection {
        let conn = open();
        add_scan_root(&conn, "/media").unwrap();
        upsert_scanned_asset(&conn, &asset("/media/a.jpg"), 1, "/media", 1).unwrap();
        let tags = ["defined", "member", "meta", "plain"].map(String::from);
        set_asset_tags(&conn, 1, &tags).unwrap();
        define(&conn, "defined");
        link(&conn, "member", "meta");
        conn
    }

    fn unassign_all(conn: &Connection) {
        conn.execute_batch("DELETE FROM asset_tags; UPDATE assets SET tag_count = 0;")
            .unwrap();
    }

    #[test]
    fn every_site_that_removes_tags_keeps_defined_and_linked_ones() {
        type Site = fn(&mut Connection);
        let sites: [(&str, Site); 9] = [
            ("last assignment removed", |conn| {
                set_asset_tags(conn, 1, &[]).unwrap();
            }),
            ("asset deleted", |conn| {
                delete_asset_by_id_with_thumb(conn, 1).unwrap();
            }),
            ("assets deleted by prefix", |conn| {
                delete_assets_by_prefix_with_thumbs(conn, "/media").unwrap();
            }),
            ("journaled file deletion", |conn| {
                apply_file_mutations(
                    conn,
                    "operation",
                    &[DbFileMutation::Delete {
                        asset_id: 1,
                        expected_path: "/media/a.jpg",
                        expected_record_version: 1,
                    }],
                )
                .unwrap();
            }),
            ("CSV import", |conn| {
                unassign_all(conn);
                import_csv_records(conn, &[]).unwrap();
            }),
            ("scan root removed", |conn| {
                remove_scan_root_and_orphan_assets(conn, "/media").unwrap();
            }),
            ("completed scan pruned", |conn| {
                assert_eq!(
                    prune_completed_scan_root_generation(conn, "/media", 2).unwrap(),
                    1
                );
            }),
            ("schema migration", |conn| {
                unassign_all(conn);
                super::super::schema::migrate_canonical_keys_and_tags(conn).unwrap();
            }),
            ("library cleared", |conn| {
                clear_library_data(conn).unwrap();
            }),
        ];
        for (site, remove) in sites {
            let mut conn = library();
            remove(&mut conn);
            assert_eq!(
                conn.query_row("SELECT COUNT(*) FROM asset_tags", [], |row| row
                    .get::<_, i64>(0))
                    .unwrap(),
                0,
                "{site}"
            );
            assert_eq!(names(&conn), ["defined", "member", "meta"], "{site}");
        }
    }

    #[test]
    fn clearing_the_library_keeps_categories_icons_and_links() {
        let conn = library();
        conn.execute_batch(&format!(
            "INSERT INTO tag_categories(name, position, text_color) VALUES ('People', 0, 255);
             UPDATE tag_meta SET category_id = 1, bg_color = 65535;
             INSERT INTO tag_icons(tag_id, png, version) SELECT tag_id, {PNG}, 1 FROM tag_meta;"
        ))
        .unwrap();
        let dump = |conn: &Connection| {
            rows(
                conn,
                "SELECT 'c' || id || name || position || ifnull(text_color, '-') FROM tag_categories
                 UNION ALL SELECT 'm' || tag_id || category_id || bg_color FROM tag_meta
                 UNION ALL SELECT 'i' || tag_id || hex(png) || version FROM tag_icons
                 UNION ALL SELECT 'l' || tag_id || '>' || meta_tag_id FROM tag_links",
            )
        };
        let before = dump(&conn);
        assert_eq!(before.len(), 4);
        let (assets, roots, _) = clear_library_data(&conn).unwrap();
        assert_eq!((assets, roots), (1, 1));
        assert_eq!(dump(&conn), before);
    }

    #[test]
    fn the_orphan_sweep_and_the_candidate_delete_search_indexes() {
        let conn = library();
        for sql in [DELETE_ORPHAN_TAGS_SQL, DELETE_ORPHAN_TAG_BY_ID_SQL] {
            let mut stmt = conn
                .prepare(&format!("EXPLAIN QUERY PLAN {}", sql.replace("?1", "1")))
                .unwrap();
            let steps = stmt
                .query_map([], |row| row.get::<_, String>(3))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            for table in ["asset_tags", "tag_meta", "tag_links"] {
                assert!(
                    steps
                        .iter()
                        .any(|step| step.starts_with(&format!("SEARCH {table}"))),
                    "{table}: {steps:?}"
                );
                assert!(
                    !steps
                        .iter()
                        .any(|step| step.starts_with(&format!("SCAN {table}"))),
                    "{table}: {steps:?}"
                );
            }
        }
    }

    #[test]
    fn canonicalization_merges_a_duplicate_definition_into_the_kept_tag() {
        let conn = open();
        upsert_asset(&conn, &asset("/media/a.jpg")).unwrap();
        conn.execute_batch(
            "INSERT INTO tags(id, name) VALUES
               (1, 'cat'), (2, ' cat'), (3, 'blond'), (4, 'dana'), (5, 'x'), (6, 'dog'), (7, ' dog');
             INSERT INTO asset_tags(asset_id, tag_id) VALUES (1, 2), (1, 7);
             UPDATE assets SET tag_count = 2;
             INSERT INTO tag_categories(id, name, position) VALUES (1, 'People', 0);
             INSERT INTO tag_meta(tag_id, category_id, text_color, bg_color) VALUES
               (1, NULL, 17, NULL), (2, 1, 34, 51), (6, NULL, NULL, NULL), (7, 1, NULL, NULL);
             INSERT INTO tag_icons(tag_id, png, version) VALUES
               (2, x'89504E470D0A1A0A02', 3), (6, x'89504E470D0A1A0A06', 1),
               (7, x'89504E470D0A1A0A07', 2);
             INSERT INTO tag_links(tag_id, meta_tag_id) VALUES
               (2, 3), (1, 3), (4, 2), (2, 1), (1, 5), (5, 2);",
        )
        .unwrap();

        set_asset_tags(&conn, 1, &["cat".into(), "dog".into()]).unwrap();

        assert_eq!(names(&conn), ["blond", "cat", "dana", "dog", "x"]);
        assert_eq!(list_asset_tags(&conn, 1).unwrap(), ["cat", "dog"]);
        // Fields the kept tag has stay; the ones it lacks come from the duplicate.
        assert_eq!(
            rows(
                &conn,
                "SELECT tag_id || ':' || ifnull(category_id, '-') || ':'
                   || ifnull(text_color, '-') || ':' || ifnull(bg_color, '-')
                 FROM tag_meta ORDER BY tag_id"
            ),
            ["1:1:17:51", "6:1:-:-"]
        );
        // The duplicate's icon moves only to a kept tag without one.
        assert_eq!(
            rows(
                &conn,
                "SELECT tag_id || ':' || hex(png) || ':' || version FROM tag_icons ORDER BY tag_id"
            ),
            ["1:89504E470D0A1A0A02:3", "6:89504E470D0A1A0A06:1"]
        );
        // 2 > 1 would be a self-link and 5 > 2 would close the cycle 1 > 5 > 1; 2 > 3
        // repeats 1 > 3. The kept tag's links all stay.
        assert_eq!(
            rows(
                &conn,
                "SELECT tag_id || '>' || meta_tag_id FROM tag_links ORDER BY tag_id, meta_tag_id"
            ),
            ["1>3", "1>5", "4>1"]
        );
        let foreign_key_violation = conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap();
        assert!(!foreign_key_violation);
    }

    #[test]
    fn a_link_would_cycle_when_its_tag_is_reachable_from_its_meta_tag() {
        let conn = open();
        conn.execute_batch(
            "INSERT INTO tags(id, name) VALUES (1, 'a'), (2, 'b'), (3, 'c'), (4, 'd');
             INSERT INTO tag_links VALUES (1, 2), (2, 3);",
        )
        .unwrap();
        assert!(tag_link_would_cycle(&conn, 1, 1).unwrap());
        assert!(tag_link_would_cycle(&conn, 3, 1).unwrap());
        assert!(tag_link_would_cycle(&conn, 2, 1).unwrap());
        assert!(!tag_link_would_cycle(&conn, 1, 3).unwrap());
        assert!(!tag_link_would_cycle(&conn, 4, 1).unwrap());
        assert!(!tag_link_would_cycle(&conn, 3, 4).unwrap());
    }

    /// Takes a library of the current schema back to `version`: what each later version
    /// added is removed.
    fn downgrade(conn: &Connection, version: i64) {
        conn.execute_batch(DROP_TAG_DEFINITION_TABLES_SQL).unwrap();
        if version <= 2 {
            conn.execute_batch("ALTER TABLE thumbnail_failures DROP COLUMN source_record_version;")
                .unwrap();
        }
        if version <= 1 {
            conn.execute_batch("ALTER TABLE scan_roots DROP COLUMN auto_scan_on_startup;")
                .unwrap();
        }
        conn.pragma_update(None, "user_version", version).unwrap();
    }

    fn schema_objects(conn: &Connection) -> Vec<String> {
        rows(
            conn,
            "SELECT type || ' ' || name || ': ' || ifnull(sql, '') FROM sqlite_schema
             ORDER BY type, name",
        )
    }

    fn tag_definition_objects(conn: &Connection) -> Vec<String> {
        schema_objects(conn)
            .into_iter()
            .filter(|object| {
                object.contains("tag_categories")
                    || object.contains("tag_meta")
                    || object.contains("tag_icons")
                    || object.contains("tag_links")
            })
            .collect()
    }

    fn library_dump(conn: &Connection) -> Vec<String> {
        rows(
            conn,
            "SELECT a.path || '|' || a.tag_count || '|' || ifnull((SELECT group_concat(t.name)
               FROM asset_tags at JOIN tags t ON t.id = at.tag_id WHERE at.asset_id = a.id), '')
             FROM assets a ORDER BY a.id",
        )
    }

    #[test]
    fn an_older_library_upgrades_to_version_4_in_place_and_again_without_change() {
        let fresh = tag_definition_objects(&open());
        // Four tables, three indexes and the two automatic ones of the unique keys.
        assert_eq!(fresh.len(), 9, "{fresh:?}");
        for (version, compatibility) in [
            (1, BackupSchemaCompatibility::Version1),
            (2, BackupSchemaCompatibility::Version2),
            (3, BackupSchemaCompatibility::Version3),
        ] {
            let conn = Connection::open_in_memory().unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            init_schema(&conn).unwrap();
            add_scan_root(&conn, "/media").unwrap();
            for path in ["/media/a.jpg", "/media/b.jpg"] {
                upsert_scanned_asset(&conn, &asset(path), 1, "/media", 1).unwrap();
            }
            set_asset_tags(&conn, 1, &["cat".into(), "dog".into()]).unwrap();
            set_asset_tags(&conn, 2, &["cat".into()]).unwrap();
            downgrade(&conn, version);
            assert_eq!(
                validate_backup_database(&conn, false).unwrap(),
                compatibility,
                "the fixture is a library of version {version}"
            );
            let data = library_dump(&conn);

            init_schema(&conn).unwrap();
            assert_eq!(tag_definition_objects(&conn), fresh, "version {version}");
            let upgraded = schema_objects(&conn);
            init_schema(&conn).unwrap();
            assert_eq!(schema_objects(&conn), upgraded, "version {version}, again");
            assert_eq!(library_dump(&conn), data, "version {version}");
            assert_eq!(
                conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
                    .unwrap(),
                SCHEMA_VERSION
            );
            assert_eq!(
                validate_backup_database(&conn, false).unwrap(),
                BackupSchemaCompatibility::Current
            );
            for table in TAG_DEFINITION_TABLES {
                let count = conn
                    .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                        row.get::<_, i64>(0)
                    })
                    .unwrap();
                assert_eq!(count, 0, "{table} of version {version}");
            }
        }
    }

    #[test]
    fn a_newer_library_is_still_refused() {
        let conn = open();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        let error = init_schema(&conn).expect_err("a newer schema");
        assert!(
            error.to_string().contains("newer than supported"),
            "{error}"
        );
        let error = validate_backup_database(&conn, false).expect_err("a newer backup");
        assert!(
            error.to_string().contains("newer than supported"),
            "{error}"
        );
    }

    /// A library of the current schema with every kind of definition.
    fn defined_library() -> Connection {
        let conn = library();
        conn.execute_batch(&format!(
            "INSERT INTO tag_categories(name, position, text_color, bg_color)
               VALUES ('People', 0, 4294967295, 0);
             UPDATE tag_meta SET category_id = 1, text_color = 255;
             INSERT INTO tag_icons(tag_id, png, version) SELECT tag_id, {PNG}, 1 FROM tag_meta;"
        ))
        .unwrap();
        assert_eq!(
            validate_backup_database(&conn, false).unwrap(),
            BackupSchemaCompatibility::Current
        );
        conn
    }

    #[test]
    fn backup_validation_rejects_broken_tag_definitions() {
        let cases: [(&str, String, &str); 8] = [
            (
                "cycle",
                "INSERT INTO tag_links(tag_id, meta_tag_id)
                   SELECT meta_tag_id, tag_id FROM tag_links"
                    .into(),
                "cycle of tag links",
            ),
            (
                "category that does not exist",
                "PRAGMA foreign_keys = OFF; UPDATE tag_meta SET category_id = 99;".into(),
                "foreign key",
            ),
            (
                "icon that is no PNG",
                "UPDATE tag_icons SET png = x'FFD8FFE0';".into(),
                "tag_icons contains invalid values",
            ),
            (
                "color stored as text",
                "UPDATE tag_meta SET text_color = 'red';".into(),
                "tag_meta contains invalid values",
            ),
            (
                "color out of range",
                "UPDATE tag_categories SET bg_color = 4294967296;".into(),
                "tag_categories contains invalid values",
            ),
            (
                "blank category name",
                "UPDATE tag_categories SET name = ' ';".into(),
                "tag_categories contains invalid values",
            ),
            (
                "icon column declared as text",
                "DROP TABLE tag_icons;
                 CREATE TABLE tag_icons (
                   tag_id INTEGER PRIMARY KEY REFERENCES tag_meta(tag_id) ON DELETE CASCADE,
                   png TEXT NOT NULL, version INTEGER NOT NULL);"
                    .into(),
                "incompatible declared type",
            ),
            (
                "a table missing",
                "DROP TABLE tag_icons;".into(),
                "incomplete set",
            ),
        ];
        for (case, sql, expected) in cases {
            let conn = defined_library();
            conn.execute_batch(&sql)
                .unwrap_or_else(|error| panic!("{case}: {error}"));
            let error = validate_backup_database(&conn, false)
                .expect_err(case)
                .to_string();
            assert!(error.contains(expected), "{case}: {error}");
        }

        let icon = |len: usize| {
            let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            png.extend_from_slice(&[
                0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 32, 0, 0, 0, 32,
            ]);
            png.resize(len, 0);
            let conn = defined_library();
            conn.execute("UPDATE tag_icons SET png = ?1", [png])
                .unwrap();
            validate_backup_database(&conn, false)
        };
        icon(MAX_TAG_ICON_BYTES).expect("an icon at the limit");
        let error = icon(MAX_TAG_ICON_BYTES + 1)
            .expect_err("one byte more")
            .to_string();
        assert!(error.contains("size limit"), "{error}");

        // The declared size of the picture is checked from the header alone.
        let sized = |width: u32, height: u32| {
            let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            png.extend_from_slice(&[0, 0, 0, 13, b'I', b'H', b'D', b'R']);
            png.extend_from_slice(&width.to_be_bytes());
            png.extend_from_slice(&height.to_be_bytes());
            let conn = defined_library();
            conn.execute("UPDATE tag_icons SET png = ?1", [png])
                .unwrap();
            validate_backup_database(&conn, false)
        };
        sized(32, 32).expect("a 32 by 32 icon");
        for (width, height) in [(33, 32), (32, 31), (64, 64), (u32::MAX, u32::MAX), (0, 0)] {
            let error = sized(width, height).expect_err("another size").to_string();
            assert!(error.contains("32x32"), "{width}x{height}: {error}");
        }
        // A signature with nothing after it has no header to read.
        let conn = defined_library();
        conn.execute("UPDATE tag_icons SET png = x'89504E470D0A1A0A'", [])
            .unwrap();
        let error = validate_backup_database(&conn, false)
            .expect_err("a PNG without a header")
            .to_string();
        assert!(error.contains("32x32"), "{error}");

        // Category names must obey normalize_category_name: at most
        // MAX_TAG_CATEGORY_NAME_CHARS Unicode characters and no control characters.
        let at_limit = "ż".repeat(MAX_TAG_CATEGORY_NAME_CHARS);
        let conn = defined_library();
        conn.execute("UPDATE tag_categories SET name = ?1", [&at_limit])
            .unwrap();
        assert_eq!(
            validate_backup_database(&conn, false).unwrap(),
            BackupSchemaCompatibility::Current
        );

        let over_ascii = "x".repeat(MAX_TAG_CATEGORY_NAME_CHARS + 1);
        let over_unicode = "ż".repeat(MAX_TAG_CATEGORY_NAME_CHARS + 1);
        for (case, bad_name) in [
            ("over 64 ASCII chars", over_ascii.as_str()),
            ("over 64 Unicode chars", over_unicode.as_str()),
            ("embedded tab control char", "People\tList"),
            ("embedded newline control char", "People\nList"),
            ("embedded NUL control char", "People\u{0000}List"),
            ("embedded BEL control char", "People\u{0007}List"),
            ("Unicode whitespace only", "\u{2003}\u{2003}"),
        ] {
            let conn = defined_library();
            conn.execute("UPDATE tag_categories SET name = ?1", [bad_name])
                .unwrap();
            let error = validate_backup_database(&conn, false)
                .expect_err(case)
                .to_string();
            assert!(
                error.contains("tag_categories contains invalid values"),
                "{case}: {error}"
            );
        }
    }

    #[test]
    fn backup_validation_accepts_chains_and_diamonds_of_tag_links() {
        let conn = open();
        add_scan_root(&conn, "/media").unwrap();
        upsert_scanned_asset(&conn, &asset("/media/a.jpg"), 1, "/media", 1).unwrap();
        let tags = ["a", "b", "c", "d"].map(String::from);
        set_asset_tags(&conn, 1, &tags).unwrap();

        // A chain a -> b -> c is deeper than one link.
        link(&conn, "a", "b");
        link(&conn, "b", "c");
        assert_eq!(
            validate_backup_database(&conn, false).unwrap(),
            BackupSchemaCompatibility::Current
        );

        // A diamond: c has two incoming links and a meta-tag of its own.
        link(&conn, "a", "c");
        link(&conn, "c", "d");
        assert_eq!(
            validate_backup_database(&conn, false).unwrap(),
            BackupSchemaCompatibility::Current
        );

        // The same graph with one link back is still refused.
        link(&conn, "d", "a");
        let error = validate_backup_database(&conn, false)
            .expect_err("a cycle through the chain")
            .to_string();
        assert!(error.contains("cycle of tag links"), "{error}");
    }

    #[test]
    fn backup_validation_takes_a_backup_without_tag_definitions() {
        let conn = library();
        downgrade(&conn, 3);
        assert_eq!(
            validate_backup_database(&conn, false).unwrap(),
            BackupSchemaCompatibility::Version3
        );
    }
}
