//! Asset use cases: query sessions, summaries and details, metadata writes,
//! delete, rename, duplicates and tags. Called by `commands/assets.rs`.

use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

use serde::Deserialize;

use crate::{
    app::{
        locks::{try_with_scan_and_thumb_lock, with_scan_and_thumb_lock},
        state::AppState,
    },
    db::{self, AssetMetaFilter},
    error::AppResult,
    models::{
        AnimationBackfill, AssetDetails, AssetQueryPageResult, AssetQueryPositionResult,
        AssetQuerySectionsResult, AssetSummary, BulkFavoriteSummary, BulkMediaGroupSummary,
        BulkTagMergeSummary, DeleteAssetSummary, DuplicateResolutionBatchInput,
        DuplicateResolutionBatchSummary, DuplicateScanSummary, RenameAssetSummary,
        SetAssetTagsSummary, StartAssetQueryResult, TagListPage,
    },
    services::{
        asset_mutation_service, asset_query_service,
        db_pool::DatabaseRuntime,
        progress::{emit_progress, ProgressSink},
    },
    utils::tags::normalize_and_validate_tags,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type")]
pub enum AssetMetaFilterInput {
    #[serde(rename = "hasNoTags")]
    HasNoTags {
        #[serde(rename = "tagCount")]
        tag_count: i64,
    },
    #[serde(rename = "groupName")]
    GroupName {
        #[serde(rename = "groupName")]
        group_name: String,
    },
}

/// Validation and admission of `start_asset_query`, run by the command before
/// its blocking task. Returns the normalized filters and the request token.
#[allow(clippy::too_many_arguments)]
pub fn begin_asset_query_service(
    database: &Arc<DatabaseRuntime>,
    tags_and: Vec<String>,
    tags_not: Vec<String>,
    kind: Option<String>,
    favorites_only: bool,
    meta_filter: Option<AssetMetaFilterInput>,
    owner_id: &str,
    generation: u64,
) -> Result<(asset_query_service::AssetQueryFilters, u64), String> {
    let filters = normalize_query_filters(tags_and, tags_not, kind, favorites_only, meta_filter)?;
    if owner_id.is_empty() || owner_id.len() > 128 {
        return Err("Invalid query owner ID".into());
    }
    // Async command admission may be reordered. Compare generations within
    // the frontend owner before assigning the process-wide request token.
    let request_id = database.queries.begin_request(owner_id, generation);
    Ok((filters, request_id))
}

pub fn start_asset_query_service(
    database: &Arc<DatabaseRuntime>,
    filters: asset_query_service::AssetQueryFilters,
    page_size: usize,
    request_id: u64,
    generation: u64,
    anchor_offset: Option<usize>,
) -> AppResult<StartAssetQueryResult> {
    database.queries.start_at(
        &database.admit()?,
        filters,
        page_size,
        request_id,
        generation,
        anchor_offset,
    )
}

pub fn get_asset_query_page_service(
    database: &Arc<DatabaseRuntime>,
    session_id: u64,
    offset: usize,
    limit: usize,
) -> AppResult<AssetQueryPageResult> {
    database
        .queries
        .page(&database.admit()?, session_id, offset, limit)
}

pub fn get_asset_query_position_service(
    database: &Arc<DatabaseRuntime>,
    session_id: u64,
    asset_id: i64,
) -> AppResult<AssetQueryPositionResult> {
    database
        .queries
        .position(&database.admit()?, session_id, asset_id)
}

/// Ordered session IDs for `start..=end` as raw bytes (see
/// `asset_query_service::id_range`): little-endian f64 `[count, ids..]`, or an
/// empty body when the session is stale.
pub fn get_asset_query_id_range_service(
    database: &Arc<DatabaseRuntime>,
    session_id: u64,
    start: usize,
    end: usize,
) -> AppResult<Vec<u8>> {
    let bytes = database
        .queries
        .id_range(&database.admit()?, session_id, start, end)?;
    Ok(bytes.unwrap_or_default())
}

/// Timeline sections of a query session (`asset_query_service::sections`).
pub fn get_asset_query_sections_service(
    database: &Arc<DatabaseRuntime>,
    session_id: u64,
) -> AppResult<AssetQuerySectionsResult> {
    database.queries.sections(&database.admit()?, session_id)
}

pub fn validate_summary_batch(asset_ids: &[i64]) -> Result<(), String> {
    if asset_ids.len() > 256 {
        return Err("At most 256 asset IDs are allowed".to_string());
    }
    Ok(())
}

pub fn get_asset_summaries_by_ids_service(
    database: &Arc<DatabaseRuntime>,
    asset_ids: &[i64],
) -> AppResult<Vec<AssetSummary>> {
    let conn = database.admit()?.connection()?;
    db::list_asset_summaries_by_ids(&conn, asset_ids).map_err(Into::into)
}

pub fn get_asset_details_service(
    database: &Arc<DatabaseRuntime>,
    asset_id: i64,
) -> AppResult<Option<AssetDetails>> {
    let conn = database.admit()?.connection()?;
    db::get_asset_details(&conn, asset_id).map_err(Into::into)
}

fn normalize_query_filters(
    tags_and: Vec<String>,
    tags_not: Vec<String>,
    kind: Option<String>,
    favorites_only: bool,
    meta_filter: Option<AssetMetaFilterInput>,
) -> Result<asset_query_service::AssetQueryFilters, String> {
    let normalized_kind = kind.and_then(|value| {
        let lowered = value.trim().to_lowercase();
        matches!(lowered.as_str(), "image" | "gif" | "video").then_some(lowered)
    });
    let normalized_meta_filter = match meta_filter {
        Some(AssetMetaFilterInput::HasNoTags { tag_count }) if tag_count >= 0 => {
            Some(AssetMetaFilter::HasNoTags { tag_count })
        }
        Some(AssetMetaFilterInput::HasNoTags { .. }) => {
            return Err("Invalid hasNoTags meta filter".to_string())
        }
        Some(AssetMetaFilterInput::GroupName { group_name }) => {
            let group_name = group_name.trim().to_string();
            if group_name.is_empty() {
                return Err("Invalid groupName meta filter".to_string());
            }
            Some(AssetMetaFilter::GroupName { group_name })
        }
        None => None,
    };
    Ok(asset_query_service::AssetQueryFilters {
        tags_and: normalize_and_validate_tags(tags_and).map_err(|error| error.to_string())?,
        tags_not: normalize_and_validate_tags(tags_not).map_err(|error| error.to_string())?,
        kind: normalized_kind,
        favorites_only,
        meta_filter: normalized_meta_filter,
    })
}

/// Replaces the tags of one asset. A tag this write creates gets the category
/// `new_tags_category` in the same transaction (`None`: no category); an existing tag
/// keeps its own.
pub fn set_asset_tags_service(
    asset_id: i64,
    tags: Vec<String>,
    new_tags_category: Option<i64>,
    state: &AppState,
) -> Result<SetAssetTagsSummary, String> {
    (|| {
        let tags = normalize_and_validate_tags(tags)?;
        let started = Instant::now();
        let mut conn = state.database.admit()?.user_write_connection()?;
        let pool_wait = started.elapsed();
        let summary = db::set_asset_tags_in_category_with_revision(
            &mut conn,
            asset_id,
            &tags,
            new_tags_category,
        )?;
        log_user_write_perf("set_asset_tags", started, pool_wait);
        Ok(summary)
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

pub fn merge_asset_tags_bulk_service(
    asset_ids: Vec<i64>,
    tags: Vec<String>,
    state: &AppState,
) -> Result<BulkTagMergeSummary, String> {
    (|| {
        let mut seen = HashSet::new();
        let normalized_asset_ids = asset_ids
            .into_iter()
            .filter(|asset_id| *asset_id > 0)
            .filter(|asset_id| seen.insert(*asset_id))
            .collect::<Vec<_>>();
        let normalized_tags = normalize_and_validate_tags(tags)?;
        let mut conn = state.database.admit()?.user_write_connection()?;

        let (results, revision, query_impact, vocabulary_changed) =
            db::merge_asset_tags_bulk_with_revision(
                &mut conn,
                &normalized_asset_ids,
                &normalized_tags,
            )?;
        let processed_asset_ids = results
            .iter()
            .map(|result| result.asset_id)
            .collect::<Vec<_>>();
        let updated_asset_ids = results
            .iter()
            .filter(|result| result.changed)
            .map(|result| result.asset_id)
            .collect::<Vec<_>>();

        Ok(BulkTagMergeSummary {
            vocabulary_changed,
            query_impact,
            processed_assets: processed_asset_ids.len(),
            updated_assets: updated_asset_ids.len(),
            processed_asset_ids,
            updated_asset_ids,
            results,
            revision,
        })
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

pub fn toggle_assets_favorite_bulk_service(
    database: &Arc<DatabaseRuntime>,
    asset_ids: &[i64],
) -> AppResult<BulkFavoriteSummary> {
    let mut conn = database.admit()?.user_write_connection()?;
    db::toggle_assets_favorite_bulk(&mut conn, asset_ids).map_err(crate::error::AppError::from)
}

/// `MEDIATAGGER_PERF=1` timing of one user metadata write: the wait for a
/// pooled connection and the write transaction. No paths or values.
fn log_user_write_perf(name: &str, started: Instant, pool_wait: Duration) {
    if std::env::var_os("MEDIATAGGER_PERF").is_some() {
        let write = started.elapsed().saturating_sub(pool_wait);
        eprintln!(
            "[perf] name={name} pool_wait_ms={:.2} write_ms={:.2}",
            pool_wait.as_secs_f64() * 1_000.0,
            write.as_secs_f64() * 1_000.0
        );
    }
}

pub fn set_asset_favorite_service(
    asset_id: i64,
    is_favorite: bool,
    state: &AppState,
) -> Result<(), String> {
    (|| {
        let started = Instant::now();
        let mut conn = state.database.admit()?.user_write_connection()?;
        let pool_wait = started.elapsed();
        db::set_asset_favorite_with_revision(&mut conn, asset_id, is_favorite)?;
        log_user_write_perf("set_asset_favorite", started, pool_wait);
        Ok(())
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

pub fn set_asset_media_group_service(
    asset_id: i64,
    media_group_key: Option<String>,
    media_group_order: Option<f64>,
    state: &AppState,
) -> Result<(), String> {
    (|| {
        let normalized_key = media_group_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let normalized_order = normalized_key
            .as_ref()
            .and_then(|_| media_group_order.filter(|value| value.is_finite()));
        let mut conn = state.database.admit()?.user_write_connection()?;
        db::set_asset_media_group_with_revision(
            &mut conn,
            asset_id,
            normalized_key.as_deref(),
            normalized_order,
        )?;
        Ok(())
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkMediaGroupUpdateInput {
    pub asset_id: i64,
    pub media_group_order: Option<f64>,
}

pub fn set_assets_media_group_bulk_service(
    updates: Vec<BulkMediaGroupUpdateInput>,
    media_group_key: Option<String>,
    state: &AppState,
) -> Result<BulkMediaGroupSummary, String> {
    (|| {
        let normalized_key = media_group_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);

        let mut seen = HashSet::new();
        let normalized_updates = updates
            .into_iter()
            .filter(|update| update.asset_id > 0)
            .filter(|update| seen.insert(update.asset_id))
            .map(|update| {
                (
                    update.asset_id,
                    normalized_key
                        .as_ref()
                        .and_then(|_| update.media_group_order.filter(|value| value.is_finite())),
                )
            })
            .collect::<Vec<_>>();

        let mut conn = state.database.admit()?.user_write_connection()?;
        let (processed_asset_ids, updated_assets) = db::set_assets_media_group_bulk(
            &mut conn,
            &normalized_updates,
            normalized_key.as_deref(),
        )?;

        Ok(BulkMediaGroupSummary {
            processed_assets: processed_asset_ids.len(),
            processed_asset_ids,
            updated_assets,
            media_group_key: normalized_key,
        })
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

pub fn list_tags_service(
    query: String,
    offset: i64,
    limit: i64,
    state: &AppState,
) -> Result<TagListPage, String> {
    (|| {
        let conn = state.database.admit()?.connection()?;
        db::list_tags_page(&conn, &query, offset, limit).map_err(Into::into)
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

/// Rejection text of a delete that found a scan or another combined workflow
/// running. It is backend display text in the `i18n:<key>` format, which the
/// frontend translates; nothing branches on it.
pub(crate) const LIBRARY_BUSY_ERROR: &str = "i18n:common.libraryBusy";

/// Fails fast instead of waiting for `scan_lock`: a scan holds it for its whole
/// run, and the lightbox keeps its confirmation locked while the delete is
/// pending. Nothing is staged or written before the lock is taken.
pub fn delete_asset_service(asset_id: i64, state: &AppState) -> Result<DeleteAssetSummary, String> {
    try_with_scan_and_thumb_lock(state, |permit| {
        let conn = permit.durable_connection()?;
        Ok(asset_mutation_service::delete_asset(
            &conn,
            &state.thumbs_dir,
            asset_id,
        )?)
    })
    .map_err(|e| e.to_string())?
    .ok_or_else(|| LIBRARY_BUSY_ERROR.to_string())
}

pub fn find_duplicate_assets_service(
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<DuplicateScanSummary, String> {
    (|| {
        let conn = state.database.admit()?.connection()?;
        let groups = db::list_duplicate_groups(&conn)?;
        let revision = db::current_library_revision(&conn)?;
        let total = groups.len();

        let _ = emit_progress(
            progress,
            "duplicates-scan",
            0,
            total,
            format!("Searching duplicates for {total} file names"),
        );

        let duplicate_assets = groups.iter().map(|group| group.assets.len()).sum::<usize>();

        let duplicate_groups = groups.len();
        let _ = emit_progress(
            progress,
            "duplicates-scan-done",
            total,
            total,
            format!(
                "Duplicate scan complete. Groups: {duplicate_groups}, assets: {duplicate_assets}"
            ),
        );

        Ok(DuplicateScanSummary {
            groups,
            duplicate_groups,
            duplicate_assets,
            revision,
        })
    })()
    .map_err(|e: crate::error::AppError| e.to_string())
}

pub fn rename_asset_file_service(
    asset_id: i64,
    new_file_name: String,
    state: &AppState,
) -> Result<RenameAssetSummary, String> {
    with_scan_and_thumb_lock(state, |permit| {
        let conn = permit.durable_connection()?;
        Ok(asset_mutation_service::rename_asset(
            &conn,
            &state.thumbs_dir,
            asset_id,
            new_file_name,
        )?)
    })
    .map_err(|e| e.to_string())
}

pub fn apply_duplicate_resolution_batch_service(
    input: DuplicateResolutionBatchInput,
    state: &AppState,
) -> Result<DuplicateResolutionBatchSummary, String> {
    with_scan_and_thumb_lock(state, |permit| {
        let conn = permit.durable_connection()?;
        Ok(asset_mutation_service::apply_duplicate_resolution_batch(
            &conn,
            &state.thumbs_dir,
            input,
        )?)
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
fn normalize_new_file_name(raw: &str) -> Result<String, crate::error::AppError> {
    asset_mutation_service::validate_file_name(raw).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::normalize_new_file_name;

    #[test]
    fn selection_summary_batch_limit_and_group_response_contract() {
        assert!(super::validate_summary_batch(&[]).is_ok());
        assert!(super::validate_summary_batch(&[1; 256]).is_ok());
        assert!(super::validate_summary_batch(&[1; 257]).is_err());
        let response = crate::models::BulkMediaGroupSummary {
            processed_asset_ids: vec![3, 1],
            processed_assets: 2,
            updated_assets: 1,
            media_group_key: Some("trip".into()),
        };
        let json = serde_json::to_value(response).expect("serialize");
        assert_eq!(json["processed_asset_ids"], serde_json::json!([3, 1]));
        assert_eq!(json["processed_assets"], 2);
    }

    /// The validation errors reach the user as backend text; the literals pin
    /// their wording (ADR 0034: error texts are part of the wire contract).
    #[test]
    fn validation_errors_keep_their_wire_text() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let database = crate::services::db_pool::DatabaseRuntime::new(tmp.path().join("media.db"));
        let begin = |meta_filter: Option<super::AssetMetaFilterInput>, owner_id: &str| {
            super::begin_asset_query_service(
                &database,
                Vec::new(),
                Vec::new(),
                None,
                false,
                meta_filter,
                owner_id,
                1,
            )
            .map(|_| ())
        };
        assert_eq!(begin(None, ""), Err("Invalid query owner ID".to_string()));
        assert_eq!(
            begin(None, &"o".repeat(129)),
            Err("Invalid query owner ID".to_string())
        );
        assert_eq!(begin(None, &"o".repeat(128)), Ok(()));
        assert_eq!(
            begin(
                Some(super::AssetMetaFilterInput::HasNoTags { tag_count: -1 }),
                "owner"
            ),
            Err("Invalid hasNoTags meta filter".to_string())
        );
        assert_eq!(
            begin(
                Some(super::AssetMetaFilterInput::HasNoTags { tag_count: 0 }),
                "owner"
            ),
            Ok(()),
            "an asset without any tag is a valid filter"
        );
        assert_eq!(
            super::validate_summary_batch(&[1; 257]),
            Err("At most 256 asset IDs are allowed".to_string())
        );
        assert_eq!(super::LIBRARY_BUSY_ERROR, "i18n:common.libraryBusy");
    }

    /// Validation runs before `begin_request`: a rejected start must not register its
    /// generation, or a later valid request with a lower generation would be refused.
    #[test]
    fn a_rejected_query_start_does_not_register_its_generation() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let database = crate::services::db_pool::DatabaseRuntime::new(tmp.path().join("media.db"));
        let begin = |meta_filter: Option<super::AssetMetaFilterInput>, generation: u64| {
            super::begin_asset_query_service(
                &database,
                Vec::new(),
                Vec::new(),
                None,
                false,
                meta_filter,
                "owner",
                generation,
            )
            .map(|(_, request_id)| request_id)
        };
        let invalid = Some(super::AssetMetaFilterInput::HasNoTags { tag_count: -1 });
        assert!(begin(invalid, 9).is_err());
        assert_ne!(
            begin(None, 8),
            Ok(0),
            "the rejected generation 9 was registered"
        );
        // Control: a registered newer generation does refuse an older one.
        assert_ne!(begin(None, 10), Ok(0));
        assert_eq!(begin(None, 9), Ok(0));
    }

    fn delete_test_state(tmp: &std::path::Path) -> (crate::app::state::AppState, i64, PathBuf) {
        use crate::{db, models::NewAsset};
        let root = tmp.join("library");
        std::fs::create_dir_all(&root).expect("create root");
        let source = root.join("photo.jpg");
        std::fs::write(&source, b"source").expect("write source");
        let db_path = tmp.join("media.db");
        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");
        let root_text = root.to_string_lossy().into_owned();
        db::add_scan_root(&conn, &root_text).expect("add scan root");
        let asset = NewAsset {
            path: source.to_string_lossy().into_owned(),
            kind: "image".to_string(),
            size_bytes: 6,
            modified_at: 1,
            width: None,
            height: None,
            duration_ms: None,
            thumb_path: None,
        };
        db::upsert_scanned_asset(&conn, &asset, 1, &root_text, 1).expect("index asset");
        let asset_id = conn
            .query_row("SELECT id FROM assets", [], |row| row.get(0))
            .expect("asset id");
        drop(conn);
        let state = crate::test_support::app_state_at(&db_path, &tmp.join("thumbs"), 1);
        (state, asset_id, source)
    }

    fn indexed_assets(state: &crate::app::state::AppState) -> i64 {
        let conn = state.database.admit().unwrap().connection().unwrap();
        conn.query_row("SELECT count(*) FROM assets", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn delete_fails_fast_while_a_scan_holds_the_scan_lock_and_changes_nothing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (state, asset_id, source) = delete_test_state(tmp.path());
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|scope| {
            // The scan side takes the lock through the same helper a scan uses.
            let state = &state;
            let scan = scope.spawn(move || {
                crate::app::locks::with_scan_lock(state, |_| {
                    held_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    Ok(())
                })
                .unwrap();
            });
            held_rx.recv().unwrap();

            let error = super::delete_asset_service(asset_id, state)
                .expect_err("a delete during a scan must not wait for it");
            assert_eq!(error, super::LIBRARY_BUSY_ERROR);
            assert!(source.exists(), "the source is not staged or removed");
            assert_eq!(indexed_assets(state), 1);
            let conn = state.database.admit().unwrap().connection().unwrap();
            assert!(crate::db::list_pending_file_operations(&conn)
                .unwrap()
                .is_empty());
            drop(conn);
            assert_eq!(state.database.checked_out_connections(), 0);

            release_tx.send(()).unwrap();
            scan.join().unwrap();
        });

        let summary = super::delete_asset_service(asset_id, &state).expect("delete after the scan");
        assert!(matches!(
            summary.source_status,
            crate::models::DeleteSourceStatus::Deleted
        ));
        assert!(!source.exists());
        assert_eq!(indexed_assets(&state), 0);
    }

    #[test]
    fn delete_recovers_a_scan_lock_poisoned_by_a_panicked_holder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (state, asset_id, source) = delete_test_state(tmp.path());
        std::thread::scope(|scope| {
            let _ = scope
                .spawn(|| {
                    let _guard = state.scan_lock.lock().unwrap();
                    panic!("poison the scan lock");
                })
                .join();
        });
        assert!(state.scan_lock.is_poisoned());

        super::delete_asset_service(asset_id, &state).expect("a poisoned lock is not busy");
        assert!(!source.exists());
        assert_eq!(indexed_assets(&state), 0);
    }

    fn favorite_of(state: &crate::app::state::AppState, asset_id: i64) -> bool {
        let conn = state.database.admit().unwrap().connection().unwrap();
        conn.query_row(
            "SELECT is_favorite FROM assets WHERE id = ?1",
            [asset_id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn media_group_of(
        state: &crate::app::state::AppState,
        asset_id: i64,
    ) -> (Option<String>, Option<f64>) {
        let conn = state.database.admit().unwrap().connection().unwrap();
        conn.query_row(
            "SELECT media_group_key, media_group_order FROM assets WHERE id = ?1",
            [asset_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
    }

    #[test]
    fn a_bulk_tag_merge_ignores_non_positive_ids_and_repeats() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (state, asset_id, _) = delete_test_state(tmp.path());
        let summary = super::merge_asset_tags_bulk_service(
            vec![0, -3, asset_id, asset_id],
            vec!["trip".to_string(), "beach".to_string()],
            &state,
        )
        .expect("merge");
        assert_eq!(summary.processed_asset_ids, [asset_id]);
        assert_eq!(summary.processed_assets, 1);
        assert_eq!(summary.updated_asset_ids, [asset_id]);
        let conn = state.database.admit().unwrap().connection().unwrap();
        let tags = crate::db::get_asset_details(&conn, asset_id)
            .unwrap()
            .expect("details")
            .tags;
        assert_eq!(tags, ["beach", "trip"]);
    }

    #[test]
    fn setting_a_favorite_stores_it_and_clearing_removes_it() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (state, asset_id, _) = delete_test_state(tmp.path());
        assert!(!favorite_of(&state, asset_id));
        super::set_asset_favorite_service(asset_id, true, &state).expect("favorite");
        assert!(favorite_of(&state, asset_id));
        super::set_asset_favorite_service(asset_id, false, &state).expect("unfavorite");
        assert!(!favorite_of(&state, asset_id));
    }

    #[test]
    fn a_media_group_key_is_trimmed_and_a_blank_or_non_finite_value_clears_it() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (state, asset_id, _) = delete_test_state(tmp.path());
        super::set_asset_media_group_service(
            asset_id,
            Some("  trip  ".to_string()),
            Some(2.5),
            &state,
        )
        .expect("set group");
        assert_eq!(
            media_group_of(&state, asset_id),
            (Some("trip".to_string()), Some(2.5))
        );

        super::set_asset_media_group_service(asset_id, Some("   ".to_string()), Some(5.0), &state)
            .expect("blank key");
        assert_eq!(
            media_group_of(&state, asset_id),
            (None, None),
            "a blank key clears both group key and group order"
        );

        super::set_asset_media_group_service(asset_id, Some("trip".to_string()), Some(2.0), &state)
            .expect("set group again");
        super::set_asset_media_group_service(asset_id, None, Some(5.0), &state).expect("none key");
        assert_eq!(
            media_group_of(&state, asset_id),
            (None, None),
            "a missing key clears both group key and group order"
        );

        super::set_asset_media_group_service(
            asset_id,
            Some("trip".to_string()),
            Some(f64::NAN),
            &state,
        )
        .expect("non-finite order");
        assert_eq!(
            media_group_of(&state, asset_id),
            (Some("trip".to_string()), None),
            "a non-finite order is stored as none"
        );
    }

    #[test]
    fn a_bulk_media_group_write_trims_the_key_and_ignores_non_positive_ids_and_repeats() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (state, asset_id, _) = delete_test_state(tmp.path());
        let update = |asset_id: i64, order: Option<f64>| super::BulkMediaGroupUpdateInput {
            asset_id,
            media_group_order: order,
        };
        let updates = || {
            vec![
                update(0, Some(9.0)),
                update(-1, Some(8.0)),
                update(asset_id, Some(1.0)),
                update(asset_id, Some(7.0)),
            ]
        };
        let summary =
            super::set_assets_media_group_bulk_service(updates(), Some("  trip ".into()), &state)
                .expect("bulk group");
        assert_eq!(summary.processed_asset_ids, [asset_id]);
        assert_eq!(summary.processed_assets, 1);
        assert_eq!(summary.updated_assets, 1);
        assert_eq!(summary.media_group_key.as_deref(), Some("trip"));
        assert_eq!(
            media_group_of(&state, asset_id),
            (Some("trip".to_string()), Some(1.0)),
            "the first update of an asset wins"
        );

        let cleared =
            super::set_assets_media_group_bulk_service(updates(), Some("  ".into()), &state)
                .expect("blank key");
        assert_eq!(cleared.media_group_key, None);
        assert_eq!(
            media_group_of(&state, asset_id),
            (None, None),
            "a blank bulk key clears both group key and group order"
        );

        super::set_assets_media_group_bulk_service(updates(), Some("trip".into()), &state)
            .expect("set bulk group again");
        let cleared_none = super::set_assets_media_group_bulk_service(updates(), None, &state)
            .expect("none bulk key");
        assert_eq!(cleared_none.media_group_key, None);
        assert_eq!(
            media_group_of(&state, asset_id),
            (None, None),
            "a None bulk key clears both group key and group order"
        );
    }

    #[test]
    fn normalize_new_file_name_trims_valid_input() {
        let normalized = normalize_new_file_name("  renamed.jpg  ").expect("must normalize");
        assert_eq!(normalized, "renamed.jpg");
    }

    #[test]
    fn normalize_new_file_name_rejects_empty_or_dot_names() {
        assert!(normalize_new_file_name("   ")
            .expect_err("empty")
            .to_string()
            .contains("empty"));
        assert!(normalize_new_file_name(".")
            .expect_err("dot")
            .to_string()
            .contains("invalid"));
        assert!(normalize_new_file_name("..")
            .expect_err("dot dot")
            .to_string()
            .contains("invalid"));
    }

    #[test]
    fn normalize_new_file_name_rejects_directory_separators() {
        assert!(normalize_new_file_name("nested/name.jpg")
            .expect_err("slash")
            .to_string()
            .contains("directory separators"));
        assert!(normalize_new_file_name("nested\\name.jpg")
            .expect_err("backslash")
            .to_string()
            .contains("directory separators"));
    }

    #[test]
    fn normalize_new_file_name_rejects_windows_reserved_chars() {
        assert!(normalize_new_file_name("bad:name.jpg")
            .expect_err("colon")
            .to_string()
            .contains("invalid characters"));
        assert!(normalize_new_file_name("bad|name.jpg")
            .expect_err("pipe")
            .to_string()
            .contains("invalid characters"));
    }
}

/// Rows of one batch of [`backfill_animation_flags_service`].
pub const ANIMATION_BACKFILL_BATCH: usize = 512;

/// One batch of the backfill of animation flags (ADR 0067): rows of kind `image`
/// indexed before the column existed, or restored without it, get the flag the
/// indexer gives a new file. Rows of formats that are never animated are marked
/// without reading a file; then the headers of up to [`ANIMATION_BACKFILL_BATCH`]
/// PNG and WebP files after `cursor` are read outside a transaction and written
/// in one, each only while its row still shows the fingerprint it was read for.
///
/// No workflow lock: the fingerprint condition keeps a scan's newer value, and the
/// maintenance gate (an operation permit) keeps backup and restore out. A file that
/// cannot be read keeps no flag and is read again by a later run; the cursor ends
/// this run after one pass.
pub fn backfill_animation_flags_service(
    database: &Arc<DatabaseRuntime>,
    cursor: i64,
) -> AppResult<AnimationBackfill> {
    let permit = database.admit()?;
    permit.yield_to_user_writes();
    let marked = db::mark_still_unprobed_assets(&*permit.connection()?, ANIMATION_BACKFILL_BATCH)?;
    let candidates =
        db::unprobed_animation_assets(&*permit.connection()?, cursor, ANIMATION_BACKFILL_BATCH)?;
    let next_cursor = candidates.last().map_or(cursor, |row| row.id);
    let probed: Vec<_> = candidates
        .into_iter()
        .filter_map(|row| {
            let flag = crate::indexer::animation_flag(std::path::Path::new(&row.path))?;
            Some((row, flag))
        })
        .collect();
    let read = probed.len();
    let more = marked == ANIMATION_BACKFILL_BATCH || next_cursor != cursor;
    if probed.is_empty() {
        return Ok(AnimationBackfill {
            next_cursor,
            probed: 0,
            animated: 0,
            more,
        });
    }
    permit.yield_to_user_writes();
    let mut conn = permit.connection()?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let animated = db::record_animation_flags(&tx, &probed)?;
    tx.commit()?;
    Ok(AnimationBackfill {
        next_cursor,
        probed: read,
        animated,
        more,
    })
}

#[cfg(test)]
mod animation_backfill_tests {
    use crate::{db, test_support::app_state};

    use super::backfill_animation_flags_service;

    fn png(frames: u32) -> Vec<u8> {
        let chunk = |name: &[u8], data: &[u8]| {
            let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
            bytes.extend_from_slice(name);
            bytes.extend_from_slice(data);
            bytes.extend_from_slice(&[0; 4]);
            bytes
        };
        let mut bytes = crate::media_header::PNG_SIGNATURE.to_vec();
        bytes.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
        let mut control = frames.to_be_bytes().to_vec();
        control.extend_from_slice(&[0; 4]);
        bytes.extend(chunk(b"acTL", &control));
        bytes.extend(chunk(b"IDAT", &[]));
        bytes
    }

    #[test]
    fn a_backfill_reads_unknown_flags_in_batches_and_ends_after_one_pass() {
        let dir = tempfile::tempdir().unwrap();
        let media = tempfile::tempdir().unwrap();
        let state = app_state(dir.path(), 1);
        let conn = db::open_connection(&state.db_path).unwrap();
        db::init_schema(&conn).unwrap();
        db::add_scan_root(&conn, "/").unwrap();
        let mut rows = Vec::new();
        for (name, bytes) in [
            ("a.png", Some(png(2))),
            ("b.png", Some(png(1))),
            ("c.png", None),
            ("d.jpg", Some(b"\xff\xd8".to_vec())),
        ] {
            let path = media.path().join(name);
            if let Some(bytes) = bytes {
                std::fs::write(&path, bytes).unwrap();
            }
            let asset = crate::test_support::new_asset(&path, "image", 1, None);
            db::upsert_scanned_asset(&conn, &asset, 1_000_000_000, "/", 1).unwrap();
            rows.push(path);
        }
        // The rows show the fingerprint of the files as they are now.
        for path in &rows[..2] {
            let fingerprint = crate::indexer::read_file_fingerprint(path).unwrap();
            conn.execute(
                "UPDATE assets SET size_bytes = ?1, fingerprint_mtime_ns = ?2 WHERE path = ?3",
                rusqlite::params![
                    fingerprint.size_bytes,
                    fingerprint.modified_at_ns,
                    path.to_string_lossy()
                ],
            )
            .unwrap();
        }
        let flags = || -> Vec<Option<i64>> {
            conn.prepare("SELECT is_animated FROM assets ORDER BY id")
                .unwrap()
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let mut cursor = 0;
        let mut batches = 0;
        let mut animated = 0;
        loop {
            let batch = backfill_animation_flags_service(&state.database, cursor).unwrap();
            batches += 1;
            animated += batch.animated;
            cursor = batch.next_cursor;
            if !batch.more {
                break;
            }
            assert!(batches < 10, "the run ends");
        }
        assert_eq!(
            batches, 2,
            "a batch that found candidates asks for another; the one past the cursor ends the run"
        );
        assert_eq!(animated, 1);
        assert_eq!(
            flags(),
            [Some(1), Some(0), None, Some(0)],
            "the missing file stays unknown"
        );
        let again = backfill_animation_flags_service(&state.database, 0).unwrap();
        assert_eq!(
            (again.probed, again.animated),
            (0, 0),
            "the missing file is tried again"
        );
    }
}
