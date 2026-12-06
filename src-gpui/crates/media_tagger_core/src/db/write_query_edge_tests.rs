//! Edges of the database writes and reads that the other test modules leave open: the retry
//! of IMMEDIATE transactions, CSV import records and batches, duplicate-name groups, scan
//! fingerprints and mappings, selection-wide tag merges and the cancellation poll of the
//! session vector.

use std::cell::Cell;
use std::time::{Duration, Instant};

use rusqlite::{ffi, Connection, ErrorCode};

use super::{
    add_scan_root, asset_path_exists, current_library_revision, get_asset_favorite,
    get_asset_media_group, import_csv_record_batches, import_csv_records, init_schema,
    list_asset_fingerprints_by_paths, list_asset_tags, list_duplicate_groups,
    merge_tags_into_selection_in_tx, prune_completed_scan_root_generation,
    retry_immediate_transaction, set_asset_media_group, set_asset_tags,
    try_list_ordered_asset_ids_with_meta, upsert_asset, upsert_scanned_asset, CsvImportRecord,
};
use crate::models::{NewAsset, TagQueryImpact};

fn image(path: &str, modified_at: i64) -> NewAsset {
    NewAsset {
        path: path.to_string(),
        kind: "image".to_string(),
        size_bytes: 1,
        modified_at,
        width: None,
        height: None,
        duration_ms: None,
        thumb_path: None,
    }
}

/// A library of `paths`; the asset at index `i` has ID `i + 1` and `modified_at` `i + 1`.
fn library(paths: &[&str]) -> Connection {
    let conn = Connection::open_in_memory().expect("db");
    init_schema(&conn).expect("schema");
    for (index, path) in paths.iter().enumerate() {
        upsert_asset(&conn, &image(path, index as i64 + 1)).expect("asset");
    }
    conn
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

fn sqlite_failure(code: std::os::raw::c_int) -> anyhow::Error {
    rusqlite::Error::SqliteFailure(ffi::Error::new(code), None).into()
}

fn sqlite_code(error: &anyhow::Error) -> Option<ErrorCode> {
    error
        .chain()
        .find_map(|cause| match cause.downcast_ref::<rusqlite::Error>() {
            Some(rusqlite::Error::SqliteFailure(inner, _)) => Some(inner.code),
            _ => None,
        })
}

#[test]
fn busy_and_locked_transactions_are_retried_from_a_clean_state() {
    let mut conn = Connection::open_in_memory().expect("db");
    conn.execute_batch("CREATE TABLE writes(attempt INTEGER)")
        .expect("table");
    let mut attempts = 0;
    let value = retry_immediate_transaction(&mut conn, |tx| {
        attempts += 1;
        tx.execute("INSERT INTO writes(attempt) VALUES (?1)", [attempts])?;
        match attempts {
            1 => Err(sqlite_failure(ffi::SQLITE_BUSY)),
            2 => Err(sqlite_failure(ffi::SQLITE_LOCKED).context("while writing")),
            _ => Ok(attempts),
        }
    })
    .expect("the third attempt commits");
    assert_eq!(value, 3);
    // The failed attempts rolled back: only the committed one wrote.
    let written: Vec<i64> = conn
        .prepare("SELECT attempt FROM writes")
        .expect("select")
        .query_map([], |row| row.get(0))
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("attempts");
    assert_eq!(written, vec![3]);
}

#[test]
fn a_transaction_that_stays_busy_gives_up_after_four_attempts_with_a_growing_backoff() {
    let mut conn = Connection::open_in_memory().expect("db");
    let mut attempts = 0;
    let started = Instant::now();
    let error = retry_immediate_transaction(&mut conn, |_| -> anyhow::Result<()> {
        attempts += 1;
        Err(sqlite_failure(ffi::SQLITE_BUSY))
    })
    .expect_err("the database stays busy");
    let waited = started.elapsed();
    assert_eq!(attempts, 4);
    assert_eq!(sqlite_code(&error), Some(ErrorCode::DatabaseBusy));
    // 20, 40 and 60 ms between the attempts give the other writer time to finish.
    assert!(waited >= Duration::from_millis(120), "waited {waited:?}");
}

#[test]
fn other_transaction_errors_are_not_retried() {
    let mut conn = Connection::open_in_memory().expect("db");
    let failures: [fn() -> anyhow::Error; 3] = [
        || sqlite_failure(ffi::SQLITE_CONSTRAINT),
        || sqlite_failure(ffi::SQLITE_READONLY),
        || anyhow::anyhow!("not a database error"),
    ];
    for failure in failures {
        let mut attempts = 0;
        let result = retry_immediate_transaction(&mut conn, |_| -> anyhow::Result<()> {
            attempts += 1;
            Err(failure())
        });
        assert!(result.is_err());
        assert_eq!(attempts, 1, "{:?}", result.unwrap_err());
    }
}

fn record(file_name_key: &str) -> CsvImportRecord {
    CsvImportRecord {
        file_name_key: file_name_key.to_string(),
        tags: Vec::new(),
        favorite: None,
        media_group_key: None,
        media_group_order: None,
    }
}

#[test]
fn csv_records_apply_each_field_alone_and_skip_records_without_an_update() {
    let mut conn = library(&[
        "/m/none.jpg",
        "/m/tags.jpg",
        "/m/favorite.jpg",
        "/m/key.jpg",
        "/m/order.jpg",
    ]);
    set_asset_media_group(&conn, 5, Some("pair"), Some(1.0)).expect("group");

    let summary = import_csv_records(
        &mut conn,
        &[
            record("none.jpg"),
            CsvImportRecord {
                tags: strings(&["cat"]),
                ..record("tags.jpg")
            },
            CsvImportRecord {
                favorite: Some(true),
                ..record("favorite.jpg")
            },
            CsvImportRecord {
                media_group_key: Some(Some("trip".to_string())),
                ..record("key.jpg")
            },
            CsvImportRecord {
                media_group_order: Some(Some(2.5)),
                ..record("order.jpg")
            },
            CsvImportRecord {
                tags: strings(&["dog"]),
                ..record("")
            },
        ],
    )
    .expect("import");

    assert_eq!(
        (
            summary.rows_read,
            summary.rows_applied,
            summary.assets_matched,
            summary.assets_updated
        ),
        (6, 4, 4, 4)
    );
    assert!(list_asset_tags(&conn, 1).expect("tags").is_empty());
    assert!(!get_asset_favorite(&conn, 1).expect("favorite"));
    assert_eq!(
        get_asset_media_group(&conn, 1).expect("group"),
        (None, None)
    );
    assert_eq!(list_asset_tags(&conn, 2).expect("tags"), strings(&["cat"]));
    assert!(get_asset_favorite(&conn, 3).expect("favorite"));
    assert_eq!(
        get_asset_media_group(&conn, 4).expect("group"),
        (Some("trip".to_string()), None)
    );
    // An order alone keeps the group the asset is in.
    assert_eq!(
        get_asset_media_group(&conn, 5).expect("group"),
        (Some("pair".to_string()), Some(2.5))
    );
}

#[test]
fn csv_batches_are_read_at_consecutive_offsets_until_an_empty_batch() {
    let mut conn = library(&["/m/a.jpg", "/m/b.jpg", "/m/c.jpg"]);
    let records: Vec<CsvImportRecord> = ["a.jpg", "b.jpg", "c.jpg"]
        .into_iter()
        .map(|name| CsvImportRecord {
            tags: strings(&["cat"]),
            ..record(name)
        })
        .collect();
    let mut offsets = Vec::new();
    let summary = import_csv_record_batches(&mut conn, |offset| {
        offsets.push(offset);
        anyhow::ensure!(
            offsets.len() <= 3,
            "the reader was called again: {offsets:?}"
        );
        Ok(records.iter().skip(offset).take(2).cloned().collect())
    })
    .expect("import");
    assert_eq!(offsets, vec![0, 2, 3]);
    assert_eq!((summary.rows_read, summary.assets_updated), (3, 3));
}

#[test]
fn duplicate_groups_list_the_largest_group_first_and_its_newest_asset_first() {
    let conn = library(&[
        "/a/Same.jpg",
        "/b/same.jpg",
        "/a/dup.png",
        "/b/dup.png",
        "/c/dup.png",
        "/c/single.jpg",
    ]);
    let groups = list_duplicate_groups(&conn).expect("groups");
    let shape: Vec<(&str, Vec<i64>)> = groups
        .iter()
        .map(|group| {
            (
                group.file_name.as_str(),
                group.assets.iter().map(|asset| asset.id).collect(),
            )
        })
        .collect();
    // Names compare case-insensitively; a group shows the smallest spelling.
    assert_eq!(
        shape,
        vec![("dup.png", vec![5, 4, 3]), ("Same.jpg", vec![2, 1])]
    );
    assert_eq!(groups[0].assets[0].path, "/c/dup.png");
    assert!(list_duplicate_groups(&library(&["/a/x.jpg", "/a/y.jpg"]))
        .expect("no groups")
        .is_empty());
}

#[test]
fn asset_path_exists_matches_a_stored_path_exactly() {
    let conn = library(&["/m/a.jpg"]);
    assert!(asset_path_exists(&conn, "/m/a.jpg").expect("stored"));
    assert!(!asset_path_exists(&conn, "/m/b.jpg").expect("missing"));
    assert!(!asset_path_exists(&conn, "/m").expect("prefix"));
}

#[test]
fn fingerprints_by_paths_return_the_stored_fingerprints_of_known_paths_only() {
    let conn = library(&[]);
    add_scan_root(&conn, "/m").expect("root");
    let video = NewAsset {
        kind: "video".to_string(),
        size_bytes: 20,
        ..image("/m/b.mp4", 2)
    };
    let picture = NewAsset {
        size_bytes: 10,
        ..image("/m/a.jpg", 1)
    };
    upsert_scanned_asset(&conn, &picture, 111, "/m", 1).expect("picture");
    upsert_scanned_asset(&conn, &video, 222, "/m", 1).expect("video");

    assert!(list_asset_fingerprints_by_paths(&conn, &[])
        .expect("nothing asked")
        .is_empty());
    let found = list_asset_fingerprints_by_paths(
        &conn,
        &strings(&["/m/b.mp4", "/m/missing.jpg", "/m/a.jpg"]),
    )
    .expect("fingerprints");
    let mut rows: Vec<(&str, i64, &str, i64, i64)> = found
        .iter()
        .map(|(path, fingerprint)| {
            assert_eq!(path, &fingerprint.path);
            (
                path.as_str(),
                fingerprint.id,
                fingerprint.kind.as_str(),
                fingerprint.size_bytes,
                fingerprint.modified_at_ns,
            )
        })
        .collect();
    rows.sort();
    assert_eq!(
        rows,
        vec![
            ("/m/a.jpg", 1, "image", 10, 111),
            ("/m/b.mp4", 2, "video", 20, 222)
        ]
    );
}

#[test]
fn a_prune_that_only_drops_a_mapping_keeps_the_asset_and_the_revision() {
    let conn = library(&[]);
    add_scan_root(&conn, "/media").expect("root");
    add_scan_root(&conn, "/media/sub").expect("nested root");
    let shared = image("/media/sub/a.jpg", 1);
    upsert_scanned_asset(&conn, &shared, 1, "/media", 1).expect("outer mapping");
    upsert_scanned_asset(&conn, &shared, 1, "/media/sub", 1).expect("inner mapping");
    let baseline = current_library_revision(&conn).expect("baseline");

    // A complete scan of the outer root in generation 2 no longer saw the file.
    assert_eq!(
        prune_completed_scan_root_generation(&conn, "/media", 2).expect("prune"),
        0
    );
    let roots: Vec<String> = conn
        .prepare("SELECT root_path FROM asset_scan_roots")
        .expect("select")
        .query_map([], |row| row.get(0))
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("roots");
    assert_eq!(roots, strings(&["/media/sub"]));
    assert!(asset_path_exists(&conn, "/media/sub/a.jpg").expect("asset"));
    assert_eq!(current_library_revision(&conn).expect("revision"), baseline);
}

#[test]
fn a_selection_merge_reports_new_names_and_ignores_tags_every_asset_already_has() {
    let mut conn = library(&["/m/a.jpg", "/m/b.jpg", "/m/c.jpg"]);
    set_asset_tags(&conn, 1, &strings(&["cat"])).expect("tags");
    let before = current_library_revision(&conn).expect("revision");
    let tx = conn.transaction().expect("transaction");

    let fresh =
        merge_tags_into_selection_in_tx(&tx, &[1, 2, 99], &strings(&["dog"])).expect("new name");
    assert!(fresh.vocabulary_changed);
    assert_eq!((fresh.processed, fresh.updated), (2, 2));
    assert_eq!(
        fresh.query_impact,
        TagQueryImpact::Tags {
            changed_tags: strings(&["dog"]),
            tag_count_changed: true,
        }
    );
    assert!(fresh.revision > before);

    let present = merge_tags_into_selection_in_tx(&tx, &[1, 2], &strings(&["cat", "dog"]))
        .expect("known names");
    assert!(!present.vocabulary_changed);
    assert_eq!((present.processed, present.updated), (2, 1));
    assert_eq!(
        present.query_impact,
        TagQueryImpact::Tags {
            changed_tags: strings(&["cat"]),
            tag_count_changed: true,
        }
    );

    let nothing = merge_tags_into_selection_in_tx(&tx, &[1, 2], &strings(&["cat", "dog"]))
        .expect("no change");
    assert!(!nothing.vocabulary_changed);
    assert_eq!(nothing.updated, 0);
    assert_eq!(nothing.query_impact, TagQueryImpact::None);
    assert_eq!(nothing.revision, present.revision);
    tx.commit().expect("commit");
}

#[test]
fn building_the_session_vector_polls_for_cancellation_every_few_hundred_rows() {
    const ROWS: usize = 1_000;
    let conn = library(&[]);
    for index in 0..ROWS {
        upsert_asset(&conn, &image(&format!("/m/{index}.jpg"), index as i64 + 1)).expect("asset");
    }
    // No kind is the unfiltered index path; `image` builds the filtered statement.
    for kind in [None, Some("image")] {
        let polls = Cell::new(0_usize);
        let ordered =
            try_list_ordered_asset_ids_with_meta(&conn, &[], &[], kind, false, None, || {
                polls.set(polls.get() + 1);
                false
            })
            .expect("ordered")
            .expect("not cancelled");
        assert_eq!(ordered.ids.len(), ROWS);
        // Once per 256 streamed rows, so a cancel waits at most that long, plus the checks
        // after the scan; never once per row.
        let polls = polls.get();
        assert!(
            (ROWS / 256..=ROWS.div_ceil(256) + 2).contains(&polls),
            "{kind:?}: {polls} polls"
        );
    }
}
