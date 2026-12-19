//! The animation flags of pictures of kind `image` (`assets.is_animated`, ADR 0067):
//! the queries of the backfill that reads them for rows indexed before the column
//! existed (`usecases::assets::backfill_animation_flags_service`).

use super::*;

/// A row whose flag is still to be read from its file, with the fingerprint it was
/// indexed with: a write of the flag applies only while the row still shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnprobedAnimation {
    pub id: i64,
    pub path: String,
    pub size_bytes: i64,
    pub fingerprint_mtime_ns: i64,
}

const MARK_STILL_UNPROBED_SQL: &str = "UPDATE assets SET is_animated = 0
         WHERE id IN (
           SELECT id FROM assets INDEXED BY idx_assets_animation_unprobed
           WHERE kind = 'image' AND is_animated IS NULL
             AND lower(path) NOT LIKE '%.png' AND lower(path) NOT LIKE '%.webp'
           LIMIT ?1)";

/// Marks as still (`0`), without reading a file, up to `limit` rows of kind `image`
/// with no flag whose file is no PNG and no WebP by its extension. Returns how many.
/// The flag `0` changes no query result: no revision.
pub fn mark_still_unprobed_assets(conn: &Connection, limit: usize) -> anyhow::Result<usize> {
    let mut stmt = conn.prepare_cached(MARK_STILL_UNPROBED_SQL)?;
    Ok(stmt.execute(params![limit as i64])?)
}

/// Up to `limit` rows of kind `image` with no flag and an id after `after`, in id
/// order.
pub fn unprobed_animation_assets(
    conn: &Connection,
    after: i64,
    limit: usize,
) -> anyhow::Result<Vec<UnprobedAnimation>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, path, size_bytes, fingerprint_mtime_ns FROM assets
         WHERE kind = 'image' AND is_animated IS NULL AND id > ?1
         ORDER BY id LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![after, limit as i64], |row| {
        Ok(UnprobedAnimation {
            id: row.get(0)?,
            path: row.get(1)?,
            size_bytes: row.get(2)?,
            fingerprint_mtime_ns: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Writes the flags read for `probed` rows, each only while the row has no flag and
/// shows the fingerprint it was read for (a file that a scan changed in between keeps
/// the scan's value). A row that becomes animated changes its `preview_path`, a
/// query result: the revision is bumped in the same transaction when one did.
/// Returns how many rows became animated.
pub fn record_animation_flags(
    tx: &rusqlite::Transaction<'_>,
    probed: &[(UnprobedAnimation, bool)],
) -> anyhow::Result<usize> {
    let mut animated = 0;
    {
        let mut stmt = tx.prepare_cached(
            "UPDATE assets SET is_animated = ?1
             WHERE id = ?2 AND kind = 'image' AND is_animated IS NULL
               AND size_bytes = ?3 AND fingerprint_mtime_ns = ?4",
        )?;
        for (row, flag) in probed {
            let changed = stmt.execute(params![
                i64::from(*flag),
                row.id,
                row.size_bytes,
                row.fingerprint_mtime_ns
            ])?;
            if *flag {
                animated += changed;
            }
        }
    }
    if animated > 0 {
        bump_library_revision_in_tx(tx)?;
    }
    Ok(animated)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use rusqlite::Connection;

    use super::*;
    use crate::{indexer, media_header::PNG_SIGNATURE, models::NewAsset};

    fn chunk(name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(data);
        bytes.extend_from_slice(&[0; 4]);
        bytes
    }

    /// The header of a PNG, with an `acTL` of `frames` before its picture.
    pub(crate) fn png(frames: Option<u32>) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
        if let Some(frames) = frames {
            let mut data = frames.to_be_bytes().to_vec();
            data.extend_from_slice(&0u32.to_be_bytes());
            bytes.extend(chunk(b"acTL", &data));
        }
        bytes.extend(chunk(b"IDAT", &[]));
        bytes.extend(chunk(b"IEND", &[]));
        bytes
    }

    /// The first chunk of a WebP: `VP8X` with the animation flag or not.
    pub(crate) fn webp(animated: bool) -> Vec<u8> {
        let mut body = b"WEBPVP8X".to_vec();
        body.extend_from_slice(&10u32.to_le_bytes());
        body.extend_from_slice(&[if animated { 0x02 } else { 0 }, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }

    /// A library in memory with the roots the tests index under.
    fn library() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        add_scan_root(&conn, "/media").unwrap();
        add_scan_root(&conn, "/m").unwrap();
        conn
    }

    fn asset(path: &Path, kind: &str) -> NewAsset {
        NewAsset {
            path: path.to_string_lossy().into_owned(),
            kind: kind.to_string(),
            size_bytes: 10,
            modified_at: 1,
            width: None,
            height: None,
            duration_ms: None,
            thumb_path: None,
        }
    }

    fn flag(conn: &Connection, path: &Path) -> Option<i64> {
        conn.query_row(
            "SELECT is_animated FROM assets WHERE path = ?1",
            [path.to_string_lossy()],
            |row| row.get(0),
        )
        .expect("a row")
    }

    fn revision(conn: &Connection) -> i64 {
        conn.query_row(
            "SELECT value FROM library_metadata WHERE key = 'revision'",
            [],
            |row| row.get(0),
        )
        .expect("revision")
    }

    #[test]
    fn the_indexer_reads_the_flag_of_a_png_or_webp_and_marks_other_pictures_still() {
        let media = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = media.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        assert_eq!(
            indexer::animation_flag(&write("a.png", &png(Some(2)))),
            Some(true)
        );
        assert_eq!(
            indexer::animation_flag(&write("b.PNG", &png(None))),
            Some(false)
        );
        assert_eq!(
            indexer::animation_flag(&write("c.webp", &webp(true))),
            Some(true)
        );
        assert_eq!(
            indexer::animation_flag(&write("d.webp", &webp(false))),
            Some(false)
        );
        assert_eq!(
            indexer::animation_flag(&write("e.jpg", b"\xff\xd8")),
            Some(false)
        );
        assert_eq!(
            indexer::animation_flag(&write("f.png", &png(Some(2))[..12])),
            None,
            "cut off"
        );
        assert_eq!(
            indexer::animation_flag(&media.path().join("missing.png")),
            None
        );
    }

    #[test]
    fn a_scan_writes_the_flag_and_keeps_it_while_the_file_is_unchanged() {
        let conn = library();
        init_schema(&conn).expect("twice");
        let path = Path::new("/media/a.png");
        let image = asset(path, "image");
        upsert_indexed_asset(&conn, &image, 5, Some(true), "/media", 1).unwrap();
        assert_eq!(flag(&conn, path), Some(1));
        upsert_indexed_asset(&conn, &image, 5, None, "/media", 2).unwrap();
        assert_eq!(flag(&conn, path), Some(1), "an unchanged file keeps it");
        upsert_indexed_asset(&conn, &image, 6, None, "/media", 3).unwrap();
        assert_eq!(flag(&conn, path), None, "a changed file is read again");
        upsert_indexed_asset(&conn, &image, 7, Some(false), "/media", 4).unwrap();
        assert_eq!(flag(&conn, path), Some(0));
    }

    #[test]
    fn an_animated_image_has_a_preview_path_and_a_still_or_unknown_one_none() {
        let conn = library();
        for (name, value) in [
            ("a.png", Some(true)),
            ("b.png", Some(false)),
            ("c.png", None),
        ] {
            let path = format!("/media/{name}");
            upsert_indexed_asset(
                &conn,
                &asset(Path::new(&path), "image"),
                1,
                value,
                "/media",
                1,
            )
            .unwrap();
        }
        let summaries = list_asset_summaries_by_ids(&conn, &[1, 2, 3]).unwrap();
        let previews: Vec<_> = summaries
            .iter()
            .map(|summary| summary.preview_path.as_deref())
            .collect();
        assert_eq!(previews, [Some("/media/a.png"), None, None]);
        let details = get_asset_details(&conn, 1).unwrap().unwrap();
        assert_eq!(
            details.summary.preview_path.as_deref(),
            Some("/media/a.png")
        );
        assert_eq!(
            get_asset_details(&conn, 2)
                .unwrap()
                .unwrap()
                .summary
                .preview_path,
            None
        );
    }

    #[test]
    fn the_column_is_added_to_a_database_that_lacks_it() {
        let conn = library();
        conn.execute_batch(
            "DROP INDEX idx_assets_animation_unprobed; ALTER TABLE assets DROP COLUMN is_animated;",
        )
        .unwrap();
        let version: i64 = conn
            .query_row(
                "SELECT value FROM library_metadata WHERE key = 'performance_schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        init_schema(&conn).unwrap();
        let after: i64 = conn
            .query_row(
                "SELECT value FROM library_metadata WHERE key = 'performance_schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, after, "no new performance_schema_version");
        upsert_scanned_asset(&conn, &asset(Path::new("/m/a.png"), "image"), 1, "/m", 1).unwrap();
        assert_eq!(flag(&conn, Path::new("/m/a.png")), None);
        assert!(
            conn.execute("UPDATE assets SET is_animated = 2", [])
                .is_err(),
            "the check holds"
        );
    }

    #[test]
    fn still_formats_are_marked_without_a_file_and_the_rest_listed_by_id() {
        let conn = library();
        for name in ["a.jpg", "b.PNG", "c.bmp", "d.webp", "e.jpeg"] {
            let path = format!("/media/{name}");
            upsert_scanned_asset(&conn, &asset(Path::new(&path), "image"), 1, "/media", 1).unwrap();
        }
        upsert_scanned_asset(
            &conn,
            &asset(Path::new("/media/f.gif"), "gif"),
            1,
            "/media",
            1,
        )
        .unwrap();
        let before = revision(&conn);
        assert_eq!(mark_still_unprobed_assets(&conn, 2).unwrap(), 2);
        assert_eq!(mark_still_unprobed_assets(&conn, 512).unwrap(), 1);
        assert_eq!(mark_still_unprobed_assets(&conn, 512).unwrap(), 0);
        assert_eq!(revision(&conn), before, "a 0 changes no result");
        let rows = unprobed_animation_assets(&conn, 0, 512).unwrap();
        assert_eq!(
            rows.iter().map(|row| row.path.as_str()).collect::<Vec<_>>(),
            ["/media/b.PNG", "/media/d.webp"]
        );
        assert_eq!(
            unprobed_animation_assets(&conn, rows[0].id, 1).unwrap()[0].path,
            "/media/d.webp"
        );
        assert_eq!(
            flag(&conn, Path::new("/media/f.gif")),
            None,
            "a GIF is not marked"
        );
    }

    #[test]
    fn a_flag_is_written_only_over_the_fingerprint_it_was_read_for_and_bumps_only_for_one() {
        let mut conn = library();
        for name in ["a.png", "b.png", "c.png"] {
            let path = format!("/media/{name}");
            upsert_scanned_asset(&conn, &asset(Path::new(&path), "image"), 1, "/media", 1).unwrap();
        }
        let rows = unprobed_animation_assets(&conn, 0, 512).unwrap();
        // A scan changed b.png after it was read.
        upsert_scanned_asset(
            &conn,
            &asset(Path::new("/media/b.png"), "image"),
            2,
            "/media",
            2,
        )
        .unwrap();
        let before = revision(&conn);
        let tx = conn.transaction().unwrap();
        let animated =
            record_animation_flags(&tx, &[(rows[0].clone(), false), (rows[1].clone(), true)])
                .unwrap();
        tx.commit().unwrap();
        assert_eq!(animated, 0);
        assert_eq!(revision(&conn), before, "no 1 written: no revision");
        assert_eq!(flag(&conn, Path::new("/media/a.png")), Some(0));
        assert_eq!(
            flag(&conn, Path::new("/media/b.png")),
            None,
            "the scan's row is kept"
        );

        let tx = conn.transaction().unwrap();
        assert_eq!(
            record_animation_flags(&tx, &[(rows[2].clone(), true)]).unwrap(),
            1
        );
        tx.rollback().unwrap();
        assert_eq!(revision(&conn), before, "the bump goes with the write");
        assert_eq!(flag(&conn, Path::new("/media/c.png")), None);
        let tx = conn.transaction().unwrap();
        assert_eq!(
            record_animation_flags(&tx, &[(rows[2].clone(), true)]).unwrap(),
            1
        );
        tx.commit().unwrap();
        assert!(revision(&conn) > before);
        assert_eq!(flag(&conn, Path::new("/media/c.png")), Some(1));
    }

    #[test]
    fn a_backup_with_or_without_the_column_is_valid_and_one_with_another_value_not() {
        let conn = library();
        upsert_indexed_asset(
            &conn,
            &asset(Path::new("/media/a.png"), "image"),
            1,
            Some(true),
            "/media",
            1,
        )
        .unwrap();
        validate_backup_database(&conn, false).expect("with the column");
        conn.execute_batch(
            "DROP INDEX idx_assets_animation_unprobed; ALTER TABLE assets DROP COLUMN is_animated;",
        )
        .unwrap();
        validate_backup_database(&conn, false).expect("a bundle of an older build");
        // A bundle whose column lost its check.
        conn.execute_batch(
            "ALTER TABLE assets ADD COLUMN is_animated INTEGER; UPDATE assets SET is_animated = 2;",
        )
        .unwrap();
        let error = validate_backup_database(&conn, false).expect_err("2 is no flag");
        assert!(
            error.to_string().contains("invalid animation flags"),
            "{error}"
        );
    }

    #[test]
    fn mark_still_unprobed_uses_partial_index_even_after_analyze_on_empty_unprobed_set() {
        let conn = library();
        for i in 1..=100 {
            let p = format!("/media/{i}.jpg");
            upsert_indexed_asset(
                &conn,
                &asset(Path::new(&p), "image"),
                1,
                Some(false),
                "/media",
                1,
            )
            .unwrap();
        }
        conn.execute_batch("ANALYZE;").unwrap();
        let mut stmt = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {MARK_STILL_UNPROBED_SQL}"))
            .unwrap();
        let plan = stmt
            .query_map(params![512i64], |row| row.get::<_, String>(3))
            .unwrap()
            .map(|r| r.unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            plan.contains("idx_assets_animation_unprobed"),
            "mark_still_unprobed_assets must use partial index after ANALYZE:\n{plan}"
        );
        assert_eq!(mark_still_unprobed_assets(&conn, 512).unwrap(), 0);
    }

    #[test]
    fn init_schema_rebuilds_colliding_animation_unprobed_index_from_backup() {
        let conn = library();
        upsert_scanned_asset(
            &conn,
            &asset(Path::new("/media/a.jpg"), "image"),
            1,
            "/media",
            1,
        )
        .unwrap();

        // Case 1: colliding index on a foreign table (as in a crafted/legacy backup).
        conn.execute_batch(
            "DROP INDEX idx_assets_animation_unprobed;
             CREATE INDEX idx_assets_animation_unprobed ON tags(name);",
        )
        .unwrap();
        assert!(
            mark_still_unprobed_assets(&conn, 512).is_err(),
            "INDEXED BY must reject a foreign-table index before init_schema heals it"
        );
        init_schema(&conn).unwrap();
        assert_eq!(mark_still_unprobed_assets(&conn, 512).unwrap(), 1);
        let (tbl, sql): (String, String) = conn
            .query_row(
                "SELECT tbl_name, sql FROM sqlite_schema
                 WHERE type = 'index' AND name = 'idx_assets_animation_unprobed'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(tbl, "assets");
        assert!(
            sql.contains("WHERE kind = 'image' AND is_animated IS NULL"),
            "{sql}"
        );

        // Case 2: colliding index on `assets` with a non-canonical definition.
        conn.execute_batch(
            "DROP INDEX idx_assets_animation_unprobed;
             CREATE INDEX idx_assets_animation_unprobed ON assets(path);",
        )
        .unwrap();
        init_schema(&conn).unwrap();
        let (tbl, sql): (String, String) = conn
            .query_row(
                "SELECT tbl_name, sql FROM sqlite_schema
                 WHERE type = 'index' AND name = 'idx_assets_animation_unprobed'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(tbl, "assets");
        assert!(sql.contains("ON assets(id)"), "{sql}");
        assert!(
            sql.contains("WHERE kind = 'image' AND is_animated IS NULL"),
            "{sql}"
        );
        assert_eq!(mark_still_unprobed_assets(&conn, 512).unwrap(), 0);
    }
}
