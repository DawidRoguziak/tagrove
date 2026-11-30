use media_tagger_core::{
    app::state::AppState,
    db,
    models::{NewAsset, ScanCompletion},
    services::{db_pool::DatabaseRuntime, scan_service},
};
use std::{path::PathBuf, sync::atomic::AtomicBool};

fn state(path: PathBuf, thumbs: PathBuf) -> AppState {
    media_tagger_core::test_support::app_state_at(&path, &thumbs, 1)
}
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
fn precise_changes_invalidate_mutations_and_old_failure_workers() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    db::init_schema(&conn).unwrap();
    db::add_scan_root(&conn, "/media").unwrap();
    let image = asset();
    db::upsert_scanned_asset(&conn, &image, 7_000_000_000, "/media", 1).unwrap();
    let first = db::get_file_mutation_asset(&conn, 1).unwrap().unwrap();
    conn.execute("UPDATE assets SET thumb_path = 'old.jpg'", [])
        .unwrap();
    db::upsert_scanned_asset(&conn, &image, 7_000_000_001, "/media", 2).unwrap();
    let second = db::get_file_mutation_asset(&conn, 1).unwrap().unwrap();
    assert_eq!(second.record_version, first.record_version + 1);
    assert!(second.thumb_path.is_none());
    db::upsert_scanned_asset(&conn, &image, 7_000_000_001, "/media", 3).unwrap();
    assert_eq!(
        db::get_file_mutation_asset(&conn, 1)
            .unwrap()
            .unwrap()
            .record_version,
        second.record_version
    );
    db::record_thumbnail_failure_if_version_matches(
        &conn,
        1,
        second.record_version,
        Some("new failure"),
    )
    .unwrap();
    db::record_thumbnail_failure_if_version_matches(
        &conn,
        1,
        first.record_version,
        Some("old failure"),
    )
    .unwrap();
    db::clear_thumbnail_failure_if_version_matches(&conn, 1, first.record_version).unwrap();
    assert_eq!(
        conn.query_row("SELECT last_error FROM thumbnail_failures", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap(),
        "new failure"
    );
}

#[test]
fn version_two_failure_migration_preserves_metadata() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    db::init_schema(&conn).unwrap();
    db::upsert_asset(&conn, &asset()).unwrap();
    db::set_asset_tags(&conn, 1, &["retained".into()]).unwrap();
    db::record_thumbnail_failure(&conn, 1, 7, Some("legacy")).unwrap();
    conn.execute_batch("ALTER TABLE thumbnail_failures DROP COLUMN source_record_version; PRAGMA user_version = 2;").unwrap();
    assert_eq!(
        db::validate_backup_database(&conn, false).unwrap(),
        db::BackupSchemaCompatibility::Version2
    );
    db::init_schema(&conn).unwrap();
    assert!(db::list_failed_thumbnail_asset_ids(&conn)
        .unwrap()
        .is_empty());
    assert_eq!(db::list_asset_tags(&conn, 1).unwrap(), ["retained"]);
    db::validate_backup_database(&conn, false).unwrap();
}

#[test]
fn source_journal_connections_are_full_and_pool_connections_remain_normal() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = DatabaseRuntime::new(dir.path().join("media.db"));
    let operation = runtime.admit().unwrap();
    let synchronous = |conn: &rusqlite::Connection| {
        conn.query_row("PRAGMA synchronous", [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    assert_eq!(synchronous(&operation.durable_connection().unwrap()), 2);
    assert_eq!(synchronous(&operation.connection().unwrap()), 1);
}

fn runtime_with_asset(dir: &std::path::Path) -> std::sync::Arc<DatabaseRuntime> {
    let runtime = DatabaseRuntime::new(dir.join("media.db"));
    {
        let conn = runtime.admit().unwrap().connection().unwrap();
        db::init_schema(&conn).unwrap();
        db::upsert_asset(&conn, &asset()).unwrap();
    }
    runtime
}

#[test]
fn favorite_write_uses_the_reserve_when_ordinary_checkouts_are_exhausted() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = runtime_with_asset(dir.path());
    // A scan, query rebuilds and thumbnail work hold every ordinary checkout.
    let busy = runtime.admit().unwrap();
    let held: Vec<_> = (0..6).map(|_| busy.connection().unwrap()).collect();

    // The same steps as `set_asset_favorite_service`.
    let started = std::time::Instant::now();
    let mut conn = runtime.admit().unwrap().user_write_connection().unwrap();
    db::set_asset_favorite_with_revision(&mut conn, 1, true).unwrap();
    drop(conn);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    drop(held);
}

#[test]
fn user_write_is_not_starved_by_back_to_back_background_transactions() {
    use std::{
        sync::{atomic::Ordering, Arc},
        time::{Duration, Instant},
    };
    let dir = tempfile::tempdir().unwrap();
    let runtime = runtime_with_asset(dir.path());
    let stop = Arc::new(AtomicBool::new(false));
    let background_runtime = runtime.clone();
    let background_stop = stop.clone();
    // Shaped like scan batches: each holds the write lock for ~30 ms and the
    // next one begins right after the commit.
    let background = std::thread::spawn(move || {
        let permit = background_runtime.admit().unwrap();
        let conn = permit.connection().unwrap();
        let mut batches = 0;
        while !background_stop.load(Ordering::SeqCst) {
            permit.yield_to_user_writes();
            let tx = rusqlite::Transaction::new_unchecked(
                &conn,
                rusqlite::TransactionBehavior::Immediate,
            )
            .unwrap();
            std::thread::sleep(Duration::from_millis(30));
            tx.commit().unwrap();
            batches += 1;
        }
        batches
    });
    std::thread::sleep(Duration::from_millis(100));

    let mut worst = Duration::ZERO;
    for step in 0..10 {
        let started = Instant::now();
        let mut conn = runtime.admit().unwrap().user_write_connection().unwrap();
        db::set_asset_favorite_with_revision(&mut conn, 1, step % 2 == 0).unwrap();
        drop(conn);
        worst = worst.max(started.elapsed());
        std::thread::sleep(Duration::from_millis(20));
    }
    stop.store(true, Ordering::SeqCst);
    let batches = background.join().unwrap();
    assert!(batches >= 5, "background writer ran {batches} batches");
    // At most the batch in progress plus millisecond polling, not the
    // default busy handler's 100 ms naps that can miss every gap.
    assert!(
        worst < Duration::from_millis(250),
        "worst user write {worst:?}"
    );
}

#[test]
fn real_scan_crosses_batches_preserves_overlapping_membership_and_reports_partial_roots() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("media");
    let nested = root.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    let seed = nested.join("seed.png");
    image::RgbImage::new(2, 2).save(&seed).unwrap();
    for id in 0..513 {
        std::fs::copy(&seed, root.join(format!("{id}.png"))).unwrap();
    }
    let state = state(dir.path().join("media.db"), dir.path().join("thumbs"));
    let permit = state.database.admit().unwrap();
    {
        let conn = permit.connection().unwrap();
        db::init_schema(&conn).unwrap();
        db::add_scan_root(&conn, root.to_str().unwrap()).unwrap();
        db::add_scan_root(&conn, nested.to_str().unwrap()).unwrap();
    }
    let report = scan_service::scan_roots(
        &[
            root.to_string_lossy().into(),
            nested.to_string_lossy().into(),
        ],
        &state,
        &permit,
        &|_| Ok(()),
    )
    .unwrap();
    assert_eq!(report.failed, 0);
    {
        let conn = permit.connection().unwrap();
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM assets", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            514
        );
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM asset_scan_roots", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            515
        );
    }
    std::fs::remove_file(root.join("0.png")).unwrap();
    let report = scan_service::scan_roots(
        &[
            root.to_string_lossy().into(),
            dir.path().join("missing").to_string_lossy().into(),
        ],
        &state,
        &permit,
        &|_| Ok(()),
    )
    .unwrap();
    assert!(matches!(
        report.completion,
        media_tagger_core::models::ScanCompletion::Partial
    ));
    let conn = permit.connection().unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM assets", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        513
    );
    assert_eq!(
        db::remove_scan_root_and_orphan_assets(&conn, root.to_str().unwrap())
            .unwrap()
            .0,
        512
    );
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM assets", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}

/// Restores a folder's permissions when the test ends, even on a failed assert.
struct Readable<'a>(&'a std::path::Path);

impl Drop for Readable<'_> {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(self.0, std::fs::Permissions::from_mode(0o755));
    }
}

#[test]
fn a_partial_root_and_an_unreachable_root_keep_their_rows() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    let sub = a.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let pictures = [a.join("1.png"), sub.join("2.png"), b.join("3.png")];
    for picture in &pictures {
        image::RgbImage::new(2, 2).save(picture).unwrap();
    }
    let (root_a, root_b) = (
        a.to_string_lossy().into_owned(),
        b.to_string_lossy().into_owned(),
    );
    let state = state(dir.path().join("media.db"), dir.path().join("thumbs"));
    let permit = state.database.admit().unwrap();
    {
        let conn = permit.connection().unwrap();
        db::init_schema(&conn).unwrap();
        db::add_scan_root(&conn, &root_a).unwrap();
        db::add_scan_root(&conn, &root_b).unwrap();
    }
    let scan = |roots: &[&String]| {
        let roots = roots.iter().map(|root| (*root).clone()).collect::<Vec<_>>();
        scan_service::scan_roots(&roots, &state, &permit, &|_| Ok(())).unwrap()
    };
    let first = scan(&[&root_a, &root_b]);
    assert_eq!((first.indexed, first.failed), (3, 0));
    let conn = permit.connection().unwrap();
    let id_of = |path: &std::path::Path| -> Option<i64> {
        conn.query_row(
            "SELECT id FROM assets WHERE path = ?1",
            [path.to_string_lossy()],
            |row| row.get(0),
        )
        .ok()
    };
    for picture in &pictures {
        db::set_asset_tags(&conn, id_of(picture).unwrap(), &["kept".into()]).unwrap();
    }
    let tags_of = |path: &std::path::Path| {
        db::get_asset_details(&conn, id_of(path).expect("row kept"))
            .unwrap()
            .expect("details")
            .tags
    };
    let count = || {
        conn.query_row("SELECT COUNT(*) FROM assets", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    };

    // (1) An unreadable folder inside a root makes it partial; nothing is pruned.
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o000)).unwrap();
    let restore = Readable(&sub);
    if std::fs::read_dir(&sub).is_ok() {
        eprintln!("skipping the unreadable-folder case: permissions are not enforced (root?)");
    } else {
        let report = scan(&[&root_a]);
        assert!(matches!(report.completion, ScanCompletion::Partial));
        assert!(report.failed >= 1);
        assert_eq!(report.removed, 0);
        assert_eq!(count(), 3);
        assert_eq!(tags_of(&pictures[1]), vec!["kept"]);
    }
    drop(restore);

    // (2) A root that is gone (an unplugged drive) is partial and keeps its rows.
    let offline = dir.path().join("b-offline");
    std::fs::rename(&b, &offline).unwrap();
    let report = scan(&[&root_a, &root_b]);
    assert!(matches!(report.completion, ScanCompletion::Partial));
    assert_eq!(report.removed, 0);
    assert_eq!(count(), 3);
    assert_eq!(tags_of(&pictures[2]), vec!["kept"]);

    // (3) Once the root scans completely, a really deleted file is pruned.
    std::fs::rename(&offline, &b).unwrap();
    std::fs::remove_file(&pictures[2]).unwrap();
    let report = scan(&[&root_b]);
    assert!(matches!(report.completion, ScanCompletion::Complete));
    assert_eq!(report.removed, 1);
    assert_eq!(count(), 2);
    assert_eq!(id_of(&pictures[2]), None);
}
