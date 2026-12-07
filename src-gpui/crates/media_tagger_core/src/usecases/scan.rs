//! Scan root use cases: scan, rescan, startup scan, root settings and root
//! removal. Called by `commands/scan.rs`.

use std::path::PathBuf;

use crate::{
    app::{locks::with_scan_and_thumb_lock, locks::with_scan_lock, state::AppState},
    db,
    models::{RemoveRootSummary, ScanRoot, ScanSummary},
    services::{progress::ProgressSink, scan_service, thumb_service},
    utils::paths::normalize_root_path,
};

pub fn scan_folder_service(
    path: String,
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<ScanSummary, String> {
    with_scan_lock(state, |permit| {
        let normalized = normalize_root_path(&path);
        let root = PathBuf::from(&normalized);
        if !root.exists() || !root.is_dir() {
            return Err("Folder path does not exist or is not a directory".into());
        }
        // Return this connection before the scan takes its own, so a scan
        // occupies one pooled connection.
        {
            let conn = permit.connection()?;
            db::add_scan_root(&conn, &normalized)?;
        }
        scan_service::scan_roots(&[normalized], state, permit, progress)
    })
    .map_err(|e| e.to_string())
}

pub fn list_scan_roots_service(state: &AppState) -> Result<Vec<ScanRoot>, String> {
    (|| {
        let conn = state.database.admit()?.connection()?;
        let roots = db::list_scan_root_settings(&conn)?;
        Ok(scan_service::sort_scan_roots_by_created_desc(roots))
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

pub fn add_scan_root_service(path: String, state: &AppState) -> Result<(), String> {
    (|| {
        let normalized = normalize_root_path(&path);
        let root = PathBuf::from(&normalized);
        if !root.exists() || !root.is_dir() {
            return Err("Folder path does not exist or is not a directory".into());
        }

        let conn = state.database.admit()?.connection()?;
        db::add_scan_root(&conn, &normalized)?;
        Ok(())
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

pub fn remove_scan_root_service(
    path: String,
    state: &AppState,
) -> Result<RemoveRootSummary, String> {
    with_scan_and_thumb_lock(state, |permit| {
        let normalized = normalize_root_path(&path);
        let conn = permit.connection()?;

        // The revision bump is committed atomically with the removal inside
        // remove_scan_root_and_orphan_assets.
        let (removed_assets, thumbs) = db::remove_scan_root_and_orphan_assets(&conn, &normalized)?;
        let removed_thumbnails =
            thumb_service::delete_thumbnail_files_in_root(&state.thumbs_dir, thumbs);

        Ok(RemoveRootSummary {
            removed_assets,
            removed_thumbnails,
        })
    })
    .map_err(|e| e.to_string())
}

pub fn rescan_all_roots_service(
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<ScanSummary, String> {
    with_scan_lock(state, |permit| {
        let roots = {
            let conn = permit.connection()?;
            db::list_scan_roots(&conn)?
        };
        scan_service::scan_roots(&roots, state, permit, progress)
    })
    .map_err(|e| e.to_string())
}

pub fn set_scan_root_auto_scan_service(
    path: String,
    enabled: bool,
    state: &AppState,
) -> Result<(), String> {
    let conn = state
        .database
        .admit()
        .and_then(|permit| permit.connection())
        .map_err(|e| e.to_string())?;
    db::set_scan_root_auto_scan(&conn, &normalize_root_path(&path), enabled)
        .map_err(|e| e.to_string())
}

/// The scan of the startup roots that `adapter::startup_scan::run_startup_scan`
/// runs once on the blocking pool.
pub fn scan_startup_roots_service(
    roots: &[String],
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<ScanSummary, String> {
    with_scan_lock(state, |permit| {
        scan_service::scan_roots(roots, state, permit, progress)
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use crate::{
        db,
        test_support::{app_state_at, new_asset},
    };

    use super::{
        add_scan_root_service, list_scan_roots_service, remove_scan_root_service,
        rescan_all_roots_service, scan_folder_service, set_scan_root_auto_scan_service,
    };

    #[test]
    fn scan_commands_hold_one_connection_while_scanning() {
        let tmp = tempdir().expect("tempdir");
        let db_path = tmp.path().join("media.db");
        let thumbs_dir = tmp.path().join("thumbs");
        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");
        drop(conn);
        let root = tmp.path().join("library");
        fs::create_dir_all(&root).expect("create root");
        image::RgbImage::new(2, 2)
            .save(root.join("seed.png"))
            .expect("seed image");
        for index in 0..150 {
            fs::copy(
                root.join("seed.png"),
                root.join(format!("copy-{index}.png")),
            )
            .expect("copy image");
        }
        let state = app_state_at(&db_path, &thumbs_dir, 1);
        let most = std::sync::atomic::AtomicUsize::new(0);
        let events = std::sync::atomic::AtomicUsize::new(0);
        let sink = |_progress: crate::models::ScanProgress| -> crate::error::AppResult<()> {
            events.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            most.fetch_max(
                state.database.checked_out_connections(),
                std::sync::atomic::Ordering::SeqCst,
            );
            Ok(())
        };

        let first =
            scan_folder_service(root.to_string_lossy().into(), &state, &sink).expect("scan folder");
        assert_eq!(first.indexed, 151);
        let again = rescan_all_roots_service(&state, &sink).expect("rescan");
        assert_eq!(again.indexed, 151);
        assert!(events.load(std::sync::atomic::Ordering::SeqCst) > 0);
        assert_eq!(most.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(state.database.checked_out_connections(), 0);
    }

    #[test]
    fn add_scan_root_rejects_invalid_folder_and_does_not_persist_root() {
        let tmp = tempdir().expect("tempdir");
        let db_path = tmp.path().join("media.db");
        let thumbs_dir = tmp.path().join("thumbs");
        fs::create_dir_all(&thumbs_dir).expect("create thumbs dir");

        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");

        let state = app_state_at(&db_path, &thumbs_dir, 1);
        let invalid_path = tmp
            .path()
            .join("missing-root")
            .to_string_lossy()
            .to_string();

        let error = add_scan_root_service(invalid_path, &state).expect_err("must fail");
        assert!(
            error.contains("does not exist") || error.contains("not a directory"),
            "unexpected error: {error}"
        );

        let roots = list_scan_roots_service(&state).expect("list roots");
        assert!(roots.is_empty());
    }

    #[test]
    fn missing_folder_is_rejected_with_its_wire_text() {
        let tmp = tempdir().expect("tempdir");
        let db_path = tmp.path().join("media.db");
        let thumbs_dir = tmp.path().join("thumbs");
        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");
        drop(conn);
        let state = app_state_at(&db_path, &thumbs_dir, 1);
        let missing = tmp
            .path()
            .join("missing-root")
            .to_string_lossy()
            .to_string();
        let sink =
            |_progress: crate::models::ScanProgress| -> crate::error::AppResult<()> { Ok(()) };

        let expected = "Folder path does not exist or is not a directory".to_string();
        assert_eq!(
            scan_folder_service(missing.clone(), &state, &sink).map(|_| ()),
            Err(expected.clone())
        );
        assert_eq!(add_scan_root_service(missing, &state), Err(expected));
        assert!(list_scan_roots_service(&state)
            .expect("list roots")
            .is_empty());
    }

    #[test]
    fn a_regular_file_is_refused_as_a_scan_folder_and_registers_no_root() {
        let tmp = tempdir().expect("tempdir");
        let db_path = tmp.path().join("media.db");
        let thumbs_dir = tmp.path().join("thumbs");
        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");
        drop(conn);
        let state = app_state_at(&db_path, &thumbs_dir, 1);
        let file = tmp.path().join("photo.jpg");
        fs::write(&file, b"not a folder").expect("write file");
        let file = file.to_string_lossy().to_string();
        let sink =
            |_progress: crate::models::ScanProgress| -> crate::error::AppResult<()> { Ok(()) };

        let expected = "Folder path does not exist or is not a directory".to_string();
        assert_eq!(
            scan_folder_service(file.clone(), &state, &sink).map(|_| ()),
            Err(expected.clone())
        );
        assert_eq!(add_scan_root_service(file, &state), Err(expected));
        assert!(list_scan_roots_service(&state)
            .expect("list roots")
            .is_empty());
    }

    #[test]
    fn the_auto_scan_flag_of_a_root_is_stored_in_both_directions() {
        let tmp = tempdir().expect("tempdir");
        let db_path = tmp.path().join("media.db");
        let thumbs_dir = tmp.path().join("thumbs");
        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");
        drop(conn);
        let root = tmp.path().join("library");
        fs::create_dir_all(&root).expect("create root");
        let root = root.to_string_lossy().to_string();
        let state = app_state_at(&db_path, &thumbs_dir, 1);
        add_scan_root_service(root.clone(), &state).expect("add root");
        let flag = || list_scan_roots_service(&state).expect("list roots")[0].auto_scan_on_startup;
        assert!(!flag(), "a new root does not scan on startup");
        set_scan_root_auto_scan_service(root.clone(), true, &state).expect("enable");
        assert!(flag());
        set_scan_root_auto_scan_service(root, false, &state).expect("disable");
        assert!(!flag());
    }

    #[test]
    fn add_scan_root_persists_valid_folder() {
        let tmp = tempdir().expect("tempdir");
        let db_path = tmp.path().join("media.db");
        let thumbs_dir = tmp.path().join("thumbs");
        fs::create_dir_all(&thumbs_dir).expect("create thumbs dir");

        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");

        let scan_root = tmp.path().join("library");
        fs::create_dir_all(&scan_root).expect("create scan root");
        let state = app_state_at(&db_path, &thumbs_dir, 1);
        add_scan_root_service(
            format!(
                "  {}{}",
                scan_root.to_string_lossy(),
                std::path::MAIN_SEPARATOR
            ),
            &state,
        )
        .expect("add valid root");

        let roots = list_scan_roots_service(&state).expect("list roots");
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].path, scan_root.to_string_lossy().to_string());
        assert!(!roots[0].auto_scan_on_startup);
    }

    #[test]
    fn remove_scan_root_deletes_assets_and_thumbnail_files() {
        let tmp = tempdir().expect("tempdir");
        let db_path = tmp.path().join("media.db");
        let thumbs_dir = tmp.path().join("thumbs");
        fs::create_dir_all(&thumbs_dir).expect("create thumbs dir");

        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");

        let scan_root = tmp.path().join("library");
        fs::create_dir_all(&scan_root).expect("create scan root");
        db::add_scan_root(&conn, &scan_root.to_string_lossy()).expect("add scan root");

        let media_file = scan_root.join("asset.jpg");
        fs::write(&media_file, b"asset").expect("write media file");

        let thumb_file = thumbs_dir.join("thumb-a.jpg");
        fs::write(&thumb_file, b"thumb").expect("write thumb file");

        db::upsert_asset(
            &conn,
            &new_asset(&media_file, "image", 42, Some(&thumb_file)),
        )
        .expect("upsert asset");

        let state = app_state_at(&db_path, &thumbs_dir, 1);
        let summary = remove_scan_root_service(scan_root.to_string_lossy().to_string(), &state)
            .expect("remove root");

        assert_eq!(summary.removed_assets, 1);
        assert_eq!(summary.removed_thumbnails, 1);
        assert!(!thumb_file.exists());

        let roots = list_scan_roots_service(&state).expect("list roots");
        assert!(roots.is_empty());

        let conn = db::open_connection(&db_path).expect("reopen db");
        let page = db::test_support::session_page(&conn, 0, 50, &[], &[], None, false)
            .expect("list assets");
        assert_eq!(page.total, 0);
    }

    #[test]
    fn removing_an_overlapping_root_deletes_only_global_orphans_and_bumps_only_when_it_removed() {
        for outer_first in [false, true] {
            let tmp = tempdir().expect("tempdir");
            let db_path = tmp.path().join("media.db");
            let thumbs_dir = tmp.path().join("thumbs");
            fs::create_dir_all(&thumbs_dir).expect("create thumbs dir");
            let outer = tmp.path().join("lib");
            let inner = outer.join("sub");
            fs::create_dir_all(&inner).expect("create roots");
            let outer_root = outer.to_string_lossy().into_owned();
            let inner_root = inner.to_string_lossy().into_owned();
            // `a` is mapped to the outer root only, `b` to both.
            let (a, b) = (outer.join("a.jpg"), inner.join("b.jpg"));
            let (thumb_a, thumb_b) = (thumbs_dir.join("a.jpg"), thumbs_dir.join("b.jpg"));
            for path in [&a, &b, &thumb_a, &thumb_b] {
                fs::write(path, b"bytes").expect("write file");
            }
            let conn = db::open_connection(&db_path).expect("open db");
            db::init_schema(&conn).expect("init schema");
            db::add_scan_root(&conn, &outer_root).expect("outer root");
            db::add_scan_root(&conn, &inner_root).expect("inner root");
            let asset_a = new_asset(&a, "image", 1, Some(&thumb_a));
            let asset_b = new_asset(&b, "image", 1, Some(&thumb_b));
            db::upsert_scanned_asset(&conn, &asset_a, 1, &outer_root, 1).expect("a under outer");
            db::upsert_scanned_asset(&conn, &asset_b, 1, &outer_root, 1).expect("b under outer");
            db::upsert_scanned_asset(&conn, &asset_b, 1, &inner_root, 1).expect("b under inner");
            let id_of = |path: &std::path::Path| -> Option<i64> {
                conn.query_row(
                    "SELECT id FROM assets WHERE path = ?1",
                    [path.to_string_lossy()],
                    |row| row.get(0),
                )
                .ok()
            };
            let b_id = id_of(&b).expect("b indexed");
            db::set_asset_tags(&conn, b_id, &["keep".into()]).expect("tag b");
            let state = app_state_at(&db_path, &thumbs_dir, 1);
            let revision = db::current_library_revision(&conn).expect("revision");

            let removed_root = if outer_first { outer_root } else { inner_root };
            let summary = remove_scan_root_service(removed_root, &state).expect("remove root");

            let case = format!("outer_first={outer_first}");
            let removed = usize::from(outer_first);
            assert_eq!(summary.removed_assets, removed, "{case}");
            assert_eq!(summary.removed_thumbnails, removed, "{case}");
            assert_eq!(
                db::current_library_revision(&conn).expect("revision"),
                revision + i64::from(outer_first),
                "{case}"
            );
            assert_eq!(id_of(&a).is_some(), !outer_first, "{case}");
            assert_eq!(thumb_a.exists(), !outer_first, "{case}");
            assert!(thumb_b.exists(), "{case}");
            assert_eq!(
                db::get_asset_details(&conn, b_id)
                    .expect("details")
                    .expect("b stays indexed through its other root")
                    .tags,
                vec!["keep"],
                "{case}"
            );
            assert!(
                a.exists() && b.exists(),
                "{case}: source files are never touched"
            );
        }
    }
}
