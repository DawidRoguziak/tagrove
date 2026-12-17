//! Memory and timing of the metadata queries at 1,000 and 10,000 rows (moved out of
//! the core's `backend_runtime` checks; a measurement, not a check).

use media_tagger_core::{db, models::NewAsset};

fn asset() -> NewAsset {
    NewAsset {
        path: "/media/image.png".into(),
        kind: "image".into(),
        size_bytes: 12,
        modified_at: 7,
        width: Some(2),
        height: Some(2),
        duration_ms: None,
        thumb_path: None,
    }
}

#[test]
#[ignore = "isolated memory and timing measurements; run with --ignored --nocapture --test-threads=1"]
fn metadata_scale_measurements() {
    for count in [1_000, 10_000] {
        let dir = tempfile::tempdir().unwrap();
        let conn = db::open_connection(&dir.path().join("media.db")).unwrap();
        db::init_schema(&conn).unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        for id in 0..count {
            let mut image = asset();
            image.path = format!("/media/{id}.png");
            image.modified_at = id;
            db::upsert_asset(&tx, &image).unwrap();
        }
        tx.commit().unwrap();
        let plan: String = conn
            .query_row(
                "EXPLAIN QUERY PLAN SELECT id, path FROM assets WHERE file_name_key = '123.png'",
                [],
                |row| row.get(3),
            )
            .unwrap();
        assert!(plan.contains("idx_assets_file_name_key"), "{plan}");
        let steps = |sql: &str| {
            let mut stmt = conn.prepare(sql).unwrap();
            {
                let mut rows = stmt.query([]).unwrap();
                while rows.next().unwrap().is_some() {}
            }
            stmt.get_status(rusqlite::StatementStatus::VmStep)
        };
        let full_path_steps = steps("SELECT id, path FROM assets");
        let indexed_path_steps =
            steps("SELECT id, path FROM assets WHERE file_name_key = '123.png'");
        assert!(indexed_path_steps < full_path_steps / 10);
        let mut current = 0;
        let mut highwater = 0;
        // SAFETY: pointers are valid; this ignored test runs in isolation to measure SQLite allocations.
        unsafe {
            rusqlite::ffi::sqlite3_status64(
                rusqlite::ffi::SQLITE_STATUS_MEMORY_USED,
                &mut current,
                &mut highwater,
                1,
            );
        }
        let before = current;
        let started = std::time::Instant::now();
        let ids = db::list_ordered_asset_ids_with_meta(&conn, &[], &[], None, false, None).unwrap();
        let query_us = started.elapsed().as_micros();
        unsafe {
            rusqlite::ffi::sqlite3_status64(
                rusqlite::ffi::SQLITE_STATUS_MEMORY_USED,
                &mut current,
                &mut highwater,
                0,
            );
        }
        assert_eq!(ids.len(), count as usize);
        let mut after = 0;
        let mut pages = 0;
        let mut seen = 0;
        loop {
            let page = db::thumbnail_candidates_page(
                &conn,
                after,
                i64::MAX,
                7,
                db::ThumbnailCandidates::All,
            )
            .unwrap();
            if page.is_empty() {
                break;
            }
            assert!(page.len() <= 7);
            after = page.last().unwrap().0.id;
            seen += page.len();
            pages += 1;
        }
        assert_eq!(seen, count as usize);
        println!("rows={count} query_us={query_us} retained_vector_bytes={} sqlite_peak_delta_bytes={} candidate_pages={pages} max_page=7 full_path_steps={full_path_steps} indexed_path_steps={indexed_path_steps} filename_plan={plan}", ids.capacity() * 8, highwater - before);
    }
}
