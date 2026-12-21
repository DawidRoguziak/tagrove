mod connections;
pub use connections::*;
mod schema;
pub use schema::*;
mod queries;
pub use queries::*;
mod query_revisions;
pub use query_revisions::*;
mod mutations;
pub use mutations::*;
mod scan_membership;
pub use scan_membership::*;
mod thumbnails;
pub use thumbnails::*;
mod animation_flags;
pub use animation_flags::*;
mod query_sections;
mod tag_definitions;
pub use tag_definitions::*;
mod tag_catalog;
pub use tag_catalog::*;
mod tag_import;
pub use tag_import::*;
#[cfg(test)]
mod meta_tag_search_tests;
#[cfg(test)]
mod schema_edge_tests;
#[cfg(test)]
mod write_query_edge_tests;

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    thread,
    time::Duration,
};

use anyhow::Context;
use rusqlite::{params, Connection, ErrorCode, OpenFlags, OptionalExtension, TransactionBehavior};

use crate::models::{
    AssetDetails, AssetSummary, AssetTagResult, DuplicateAsset, DuplicateGroup, NewAsset,
    SetAssetTagsSummary, TagQueryImpact, ThumbnailAsset,
};
use crate::utils::{
    tags::{
        merge_tags, normalize_and_validate_tags, normalize_tags, parse_legacy_tags,
        split_legacy_feff,
    },
    text::canonical_key,
};

pub struct CsvAssetRow {
    pub path: String,
    pub tags: Vec<String>,
    pub is_favorite: bool,
    pub media_group_key: Option<String>,
    pub media_group_order: Option<f64>,
}

pub struct AssetPathRow {
    pub id: i64,
    pub path: String,
}

pub struct VideoAssetSource {
    pub path: String,
    pub kind: String,
    pub scan_roots: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CsvImportRecord {
    pub file_name_key: String,
    pub tags: Vec<String>,
    pub favorite: Option<bool>,
    #[serde(with = "csv_optional_update")]
    pub media_group_key: Option<Option<String>>,
    #[serde(with = "csv_optional_update")]
    pub media_group_order: Option<Option<f64>>,
}

mod csv_optional_update {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Option<Option<T>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        (value.is_some(), value.as_ref().and_then(Option::as_ref)).serialize(serializer)
    }
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        let (present, value) = <(bool, Option<T>)>::deserialize(deserializer)?;
        Ok(present.then_some(value))
    }
}

pub const APPLICATION_ID: i64 = 0x4d54_4147;
/// `PRAGMA user_version` of the current schema. 4 adds the tag definitions (ADR 0076);
/// an older build refuses a library or backup at 4, and there is no way back.
pub const SCHEMA_VERSION: i64 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupSchemaCompatibility {
    Current,
    Version1,
    Version2,
    Version3,
    Legacy,
}

#[derive(Debug, Clone)]
pub struct BackupAssetPath {
    pub id: i64,
    pub path: String,
    pub thumb_path: Option<String>,
}

pub struct DuplicateFileNameCount {
    pub file_name_key: String,
    pub file_name_display: String,
    pub asset_count: usize,
}

pub struct DuplicateAssetRow {
    pub id: i64,
    pub path: String,
}

#[derive(Debug, Clone)]
pub struct FileMutationAsset {
    pub id: i64,
    pub path: String,
    pub thumb_path: Option<String>,
    pub record_version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingFileOperation {
    pub operation_id: String,
    pub asset_id: i64,
    pub action: String,
    pub original_path: String,
    pub staging_path: String,
    pub final_path: Option<String>,
    pub committed: bool,
}

pub enum DbFileMutation<'a> {
    Rename {
        asset_id: i64,
        expected_path: &'a str,
        expected_record_version: i64,
        new_path: &'a str,
        new_file_name: &'a str,
    },
    Delete {
        asset_id: i64,
        expected_path: &'a str,
        expected_record_version: i64,
    },
}

#[derive(Debug, Clone)]
pub enum AssetMetaFilter {
    HasNoTags { tag_count: i64 },
    GroupName { group_name: String },
}

#[derive(Debug, Clone)]
pub struct ExistingAssetFingerprint {
    pub id: i64,
    pub path: String,
    pub kind: String,
    pub size_bytes: i64,
    pub modified_at_ns: i64,
}

/// Outcome of a compare-and-set thumbnail write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbnailCasOutcome {
    /// The asset still matches the expected source version; the path was
    /// stored (or already equaled the requested value).
    Applied,
    /// The record was re-indexed after the task snapshot was taken; nothing
    /// was written and any produced file must be discarded by the caller.
    VersionMismatch,
}

/// Test-only view of a query session: the ordered session vector (the gallery's
/// own path), cut to one page and read through `get_asset_details`. It replaced
/// the removed `list_assets` OFFSET query in tests (ADR 0009).
#[cfg(test)]
pub(crate) mod test_support {
    use rusqlite::Connection;

    use super::{get_asset_details, list_ordered_asset_ids_with_meta, AssetMetaFilter};

    pub(crate) struct SessionAsset {
        pub id: i64,
        pub path: String,
        pub thumb_path: Option<String>,
        pub is_favorite: bool,
        pub media_group_key: Option<String>,
        pub media_group_order: Option<f64>,
        pub tags: Vec<String>,
    }

    pub(crate) struct SessionPage {
        pub items: Vec<SessionAsset>,
        pub total: usize,
    }

    pub(crate) fn session_page(
        conn: &Connection,
        offset: usize,
        limit: usize,
        tags_and: &[String],
        tags_not: &[String],
        kind: Option<&str>,
        favorites_only: bool,
    ) -> anyhow::Result<SessionPage> {
        session_page_with_meta(
            conn,
            offset,
            limit,
            tags_and,
            tags_not,
            kind,
            favorites_only,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn session_page_with_meta(
        conn: &Connection,
        offset: usize,
        limit: usize,
        tags_and: &[String],
        tags_not: &[String],
        kind: Option<&str>,
        favorites_only: bool,
        meta_filter: Option<&AssetMetaFilter>,
    ) -> anyhow::Result<SessionPage> {
        let ids = list_ordered_asset_ids_with_meta(
            conn,
            tags_and,
            tags_not,
            kind,
            favorites_only,
            meta_filter,
        )?;
        let items = ids
            .iter()
            .skip(offset)
            .take(limit)
            .map(|id| {
                let details = get_asset_details(conn, *id)?
                    .ok_or_else(|| anyhow::anyhow!("asset {id} has no details"))?;
                Ok(SessionAsset {
                    id: details.summary.id,
                    path: details.path,
                    thumb_path: details.thumb_path,
                    is_favorite: details.summary.is_favorite,
                    media_group_key: details.summary.media_group_key,
                    media_group_order: details.summary.media_group_order,
                    tags: details.tags,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(SessionPage {
            items,
            total: ids.len(),
        })
    }

    /// What [`commit_revision_bump_before_every_statement`] observed.
    #[derive(Default)]
    pub(crate) struct ConcurrentBumps {
        /// Bumps that committed between two statements of the observed connection.
        pub committed: std::sync::atomic::AtomicUsize,
        /// Bumps refused because the observed connection held the write lock.
        pub locked_out: std::sync::atomic::AtomicUsize,
    }

    /// Makes another connection to `db_path` commit a library-revision bump each time `conn`
    /// prepares a statement, the way a concurrent tag or favorite save can land between any two
    /// statements of a workflow. A bump that finds the database write-locked is counted and
    /// skipped (busy timeout zero), so it never waits on `conn`. Remove the hook with
    /// `conn.authorizer(None::<fn(rusqlite::hooks::AuthContext<'_>) -> rusqlite::hooks::Authorization>)`.
    pub(crate) fn commit_revision_bump_before_every_statement(
        conn: &mut Connection,
        db_path: &std::path::Path,
    ) -> std::sync::Arc<ConcurrentBumps> {
        use std::sync::{atomic::Ordering, Arc};

        let other = super::open_connection(db_path).expect("open concurrent writer");
        other
            .busy_timeout(std::time::Duration::ZERO)
            .expect("concurrent writer busy timeout");
        let bumps = Arc::new(ConcurrentBumps::default());
        let observed = Arc::clone(&bumps);
        conn.authorizer(Some(move |_: rusqlite::hooks::AuthContext<'_>| {
            match other.execute(
                "UPDATE library_metadata SET value = value + 1 WHERE key = 'revision'",
                [],
            ) {
                Ok(_) => observed.committed.fetch_add(1, Ordering::SeqCst),
                Err(_) => observed.locked_out.fetch_add(1, Ordering::SeqCst),
            };
            rusqlite::hooks::Authorization::Allow
        }))
        .expect("install concurrent writer");
        bumps
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::{params, Connection};

    use crate::models::NewAsset;

    use super::test_support::{session_page, session_page_with_meta};
    use super::{
        add_scan_root, clear_thumbnail_failure, count_inconsistent_sort_keys,
        current_library_revision, delete_asset_by_id_with_thumb,
        delete_assets_by_prefix_with_thumbs, get_asset_media_group, get_asset_path_and_thumb_by_id,
        init_schema, list_asset_summaries_by_ids, list_assets_for_csv_export,
        list_assets_for_thumbnail_render, list_duplicate_assets_by_file_name_key,
        list_duplicate_file_name_counts, list_failed_assets_for_thumbnail_render,
        list_failed_thumbnail_asset_ids, list_ordered_asset_ids_with_meta, list_tags_page,
        merge_asset_tags_bulk, merge_asset_tags_bulk_with_revision,
        prune_completed_scan_root_generation, record_thumbnail_failure, rename_asset_file_by_id,
        root_descendant_like_pattern, set_asset_favorite, set_asset_favorite_with_revision,
        set_asset_media_group, set_asset_media_group_with_revision, set_asset_tags,
        set_asset_tags_with_revision, set_assets_media_group_bulk,
        try_list_ordered_asset_ids_with_meta, update_asset_thumbnail_path_if_version_matches,
        upsert_asset, upsert_scanned_asset, validate_backup_database, AssetMetaFilter,
        ThumbnailCasOutcome, ThumbnailWrite, ThumbnailWriteOutcome,
    };

    #[test]
    fn descendant_pattern_preserves_the_root_separator_style() {
        assert_eq!(root_descendant_like_pattern("C:\\media\\"), "C:\\media\\%");
        assert_eq!(root_descendant_like_pattern("/srv/media/"), "/srv/media/%");
        assert_eq!(root_descendant_like_pattern("/"), "/%");
        assert_eq!(
            root_descendant_like_pattern("/srv/100%_media"),
            "/srv/100^%^_media/%"
        );
    }

    #[test]
    fn completed_scan_prune_bumps_revision_only_when_it_removes_an_asset() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        add_scan_root(&conn, "/media").expect("root");
        upsert_scanned_asset(
            &conn,
            &NewAsset {
                path: "/media/stale.jpg".to_string(),
                kind: "image".to_string(),
                size_bytes: 1,
                modified_at: 1,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: None,
            },
            1,
            "/media",
            1,
        )
        .expect("asset");
        let baseline = current_library_revision(&conn).expect("baseline");

        assert_eq!(
            prune_completed_scan_root_generation(&conn, "/media", 1).expect("no-op prune"),
            0
        );
        assert_eq!(
            current_library_revision(&conn).expect("no-op revision"),
            baseline
        );

        assert_eq!(
            prune_completed_scan_root_generation(&conn, "/media", 2).expect("prune"),
            1
        );
        assert_eq!(
            current_library_revision(&conn).expect("pruned revision"),
            baseline + 1
        );
    }

    #[test]
    fn completed_scan_prune_sweeps_orphans_only_when_the_root_lost_a_mapping() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        add_scan_root(&conn, "/media").expect("root");
        let image = |path: &str| NewAsset {
            path: path.to_string(),
            kind: "image".to_string(),
            size_bytes: 1,
            modified_at: 1,
            width: None,
            height: None,
            duration_ms: None,
            thumb_path: None,
        };
        upsert_scanned_asset(&conn, &image("/media/kept.jpg"), 1, "/media", 2).expect("kept");
        upsert_scanned_asset(&conn, &image("/media/stale.jpg"), 1, "/media", 2).expect("stale");
        // Orphans the sweeps would find: an asset without any mapping, a tag
        // without any asset, and a failure row of a missing asset.
        upsert_asset(&conn, &image("/elsewhere/unmapped.jpg")).expect("unmapped");
        conn.execute_batch(
            "INSERT INTO tags(name) VALUES ('orphan-tag');
             INSERT INTO thumbnail_failures(
               asset_id, failure_count, last_failed_at, asset_modified_at, source_record_version
             ) VALUES (9999, 1, 1, 1, 1);",
        )
        .expect("orphans");
        let counts = |conn: &Connection| -> (i64, i64, i64) {
            conn.query_row(
                "SELECT (SELECT COUNT(*) FROM assets), (SELECT COUNT(*) FROM tags),
                        (SELECT COUNT(*) FROM thumbnail_failures)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("counts")
        };
        let baseline = current_library_revision(&conn).expect("baseline");

        // Every mapping of the root is current: no sweep, unrelated orphans stay.
        assert_eq!(
            prune_completed_scan_root_generation(&conn, "/media", 2).expect("no-op prune"),
            0
        );
        assert_eq!(counts(&conn), (3, 1, 1));
        assert_eq!(current_library_revision(&conn).expect("revision"), baseline);

        // A stale mapping still runs the library-wide sweeps.
        conn.execute(
            "UPDATE asset_scan_roots SET last_seen_generation = 1
             WHERE asset_id = (SELECT id FROM assets WHERE path = '/media/stale.jpg')",
            [],
        )
        .expect("stale generation");
        assert_eq!(
            prune_completed_scan_root_generation(&conn, "/media", 2).expect("prune"),
            2
        );
        assert_eq!(counts(&conn), (1, 0, 0));
        assert_eq!(
            current_library_revision(&conn).expect("pruned revision"),
            baseline + 1
        );
    }

    #[test]
    fn completed_scan_prune_rolls_back_asset_removal_when_revision_bump_fails() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        add_scan_root(&conn, "/media").expect("root");
        upsert_scanned_asset(
            &conn,
            &NewAsset {
                path: "/media/stale.jpg".to_string(),
                kind: "image".to_string(),
                size_bytes: 1,
                modified_at: 1,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: None,
            },
            1,
            "/media",
            1,
        )
        .expect("asset");
        let baseline = current_library_revision(&conn).expect("baseline");
        conn.execute_batch(
            "CREATE TEMP TRIGGER fail_prune_revision
             BEFORE UPDATE ON library_metadata
             WHEN OLD.key = 'revision'
             BEGIN SELECT RAISE(ABORT, 'injected revision failure'); END;",
        )
        .expect("trigger");

        assert!(prune_completed_scan_root_generation(&conn, "/media", 2).is_err());
        assert_eq!(
            session_page(&conn, 0, 10, &[], &[], None, false)
                .expect("assets")
                .total,
            1
        );
        assert_eq!(current_library_revision(&conn).expect("revision"), baseline);
    }

    fn insert_asset(conn: &Connection, path: &str, kind: &str, modified_at: i64) {
        upsert_asset(
            conn,
            &NewAsset {
                path: path.to_string(),
                kind: kind.to_string(),
                size_bytes: 1,
                modified_at,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: None,
            },
        )
        .expect("upsert asset");
    }

    #[test]
    fn summary_preview_paths_include_video_and_gif_sources_only() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "/media/still.jpg", "image", 30);
        insert_asset(&conn, "/media/clip.mp4", "video", 20);
        insert_asset(&conn, "/media/animation.gif", "gif", 10);

        let summaries = list_asset_summaries_by_ids(&conn, &[2, 999, 3, 1]).expect("summaries");

        assert_eq!(
            summaries.iter().map(|item| item.id).collect::<Vec<_>>(),
            vec![2, 3, 1]
        );
        assert_eq!(
            summaries[0].preview_path.as_deref(),
            Some("/media/clip.mp4")
        );
        assert_eq!(
            summaries[1].preview_path.as_deref(),
            Some("/media/animation.gif")
        );
        assert_eq!(summaries[2].preview_path, None);
    }

    #[test]
    fn delete_by_prefix_does_not_match_similar_root() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        conn.execute(
            "INSERT INTO assets(path, kind, size_bytes, modified_at, width, height, duration_ms, thumb_path, indexed_at) VALUES (?1, 'image', 1, 1, NULL, NULL, NULL, NULL, unixepoch())",
            ["C:\\media\\a.jpg"],
        )
        .expect("insert 1");
        conn.execute(
            "INSERT INTO assets(path, kind, size_bytes, modified_at, width, height, duration_ms, thumb_path, indexed_at) VALUES (?1, 'image', 1, 1, NULL, NULL, NULL, NULL, unixepoch())",
            ["C:\\media2\\b.jpg"],
        )
        .expect("insert 2");

        let (removed, _) = delete_assets_by_prefix_with_thumbs(&conn, "C:\\media").expect("delete");
        assert_eq!(removed, 1);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM assets", [], |row| row.get(0))
            .expect("count");
        assert_eq!(count, 1);
    }

    #[test]
    fn session_order_respects_kind_and_tag_filters_with_and_not_logic() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 30);
        insert_asset(&conn, "C:\\media\\b.mp4", "video", 20);
        insert_asset(&conn, "C:\\media\\c.jpg", "image", 10);

        set_asset_tags(&conn, 1, &["cat".to_string(), "vacation".to_string()]).expect("tags 1");
        set_asset_tags(&conn, 2, &["cat".to_string()]).expect("tags 2");
        set_asset_tags(
            &conn,
            3,
            &["cat".to_string(), "vacation".to_string(), "dog".to_string()],
        )
        .expect("tags 3");

        let page = session_page(
            &conn,
            0,
            50,
            &["cat".to_string(), "vacation".to_string()],
            &["dog".to_string()],
            Some("image"),
            false,
        )
        .expect("list");

        assert_eq!(page.total, 1);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].path, "C:\\media\\a.jpg");
    }

    #[test]
    fn session_order_paginates_in_modified_desc_order() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 30);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 20);
        insert_asset(&conn, "C:\\media\\c.jpg", "image", 10);

        let page = session_page(&conn, 1, 1, &[], &[], None, false).expect("list");
        assert_eq!(page.total, 3);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].path, "C:\\media\\b.jpg");
    }

    #[test]
    fn session_order_keeps_media_group_adjacent_and_sorts_by_group_order() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\top.jpg", "image", 100);
        insert_asset(&conn, "C:\\media\\group-second.jpg", "image", 95);
        insert_asset(&conn, "C:\\media\\group-null.jpg", "image", 96);
        insert_asset(&conn, "C:\\media\\group-first.jpg", "image", 97);
        insert_asset(&conn, "C:\\media\\bottom.jpg", "image", 90);

        set_asset_media_group(&conn, 2, Some("group-alpha"), Some(2.0)).expect("set order 2");
        set_asset_media_group(&conn, 3, Some("group-alpha"), None).expect("set null order");
        set_asset_media_group(&conn, 4, Some("group-alpha"), Some(1.0)).expect("set order 1");

        let page = session_page(&conn, 0, 50, &[], &[], None, false).expect("list");
        let ordered_paths = page
            .items
            .iter()
            .map(|asset| asset.path.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            ordered_paths,
            vec![
                "C:\\media\\top.jpg",
                "C:\\media\\group-first.jpg",
                "C:\\media\\group-second.jpg",
                "C:\\media\\group-null.jpg",
                "C:\\media\\bottom.jpg",
            ]
        );
    }

    #[test]
    fn session_order_positions_group_by_newest_asset_in_group() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\group-old-a.jpg", "image", 70);
        insert_asset(&conn, "C:\\media\\group-old-b.jpg", "image", 60);
        insert_asset(&conn, "C:\\media\\single.jpg", "image", 75);
        insert_asset(&conn, "C:\\media\\group-new-a.jpg", "image", 80);
        insert_asset(&conn, "C:\\media\\group-new-b.jpg", "image", 10);

        set_asset_media_group(&conn, 1, Some("group-old"), Some(1.0)).expect("old 1");
        set_asset_media_group(&conn, 2, Some("group-old"), Some(2.0)).expect("old 2");
        set_asset_media_group(&conn, 4, Some("group-new"), Some(1.0)).expect("new 1");
        set_asset_media_group(&conn, 5, Some("group-new"), Some(2.0)).expect("new 2");

        let page = session_page(&conn, 0, 50, &[], &[], None, false).expect("list");
        let ordered_paths = page
            .items
            .iter()
            .map(|asset| asset.path.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            ordered_paths,
            vec![
                "C:\\media\\group-new-a.jpg",
                "C:\\media\\group-new-b.jpg",
                "C:\\media\\single.jpg",
                "C:\\media\\group-old-a.jpg",
                "C:\\media\\group-old-b.jpg",
            ]
        );
    }

    #[test]
    fn session_order_filters_favorites_only() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 30);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 20);

        set_asset_favorite(&conn, 2, true).expect("favorite b");

        let page = session_page(&conn, 0, 50, &[], &[], None, true).expect("list favorites");
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].path, "C:\\media\\b.jpg");
        assert!(page.items[0].is_favorite);
    }

    #[test]
    fn session_order_filters_exact_tag_count_metatags() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\zero.jpg", "image", 30);
        insert_asset(&conn, "C:\\media\\two.jpg", "image", 20);
        insert_asset(&conn, "C:\\media\\three.jpg", "image", 10);

        set_asset_tags(&conn, 2, &["cat".to_string(), "travel".to_string()]).expect("tags 2");
        set_asset_tags(
            &conn,
            3,
            &["cat".to_string(), "travel".to_string(), "dog".to_string()],
        )
        .expect("tags 3");

        let zero_tags = session_page_with_meta(
            &conn,
            0,
            50,
            &[],
            &[],
            None,
            false,
            Some(&AssetMetaFilter::HasNoTags { tag_count: 0 }),
        )
        .expect("zero tags");
        assert_eq!(zero_tags.total, 1);
        assert_eq!(zero_tags.items[0].path, "C:\\media\\zero.jpg");

        let two_tags = session_page_with_meta(
            &conn,
            0,
            50,
            &[],
            &[],
            None,
            false,
            Some(&AssetMetaFilter::HasNoTags { tag_count: 2 }),
        )
        .expect("two tags");
        assert_eq!(two_tags.total, 1);
        assert_eq!(two_tags.items[0].path, "C:\\media\\two.jpg");
    }

    #[test]
    fn session_order_filters_group_name_as_exact_case_insensitive_match() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\match-a.jpg", "image", 30);
        insert_asset(&conn, "C:\\media\\match-b.jpg", "image", 20);
        insert_asset(&conn, "C:\\media\\other.jpg", "image", 10);

        set_asset_media_group(&conn, 1, Some("Trip-2026"), Some(1.0)).expect("group a");
        set_asset_media_group(&conn, 2, Some("trip-2026"), Some(2.0)).expect("group b");
        set_asset_media_group(&conn, 3, Some("Trip-2027"), Some(1.0)).expect("group other");

        let page = session_page_with_meta(
            &conn,
            0,
            50,
            &[],
            &[],
            None,
            false,
            Some(&AssetMetaFilter::GroupName {
                group_name: "  TRIP-2026  ".to_string(),
            }),
        )
        .expect("group match");

        let paths = page
            .items
            .iter()
            .map(|asset| asset.path.as_str())
            .collect::<Vec<_>>();
        assert_eq!(page.total, 2);
        assert_eq!(
            paths,
            vec!["C:\\media\\match-a.jpg", "C:\\media\\match-b.jpg"]
        );
    }

    #[test]
    fn ordered_asset_ids_preserve_group_and_singleton_sort_tuple() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        for (path, modified_at) in [
            ("C:\\media\\group-a-second.jpg", 100),
            ("C:\\media\\group-a-null.jpg", 90),
            ("C:\\media\\group-a-first.jpg", 80),
            ("C:\\media\\null-key.jpg", 95),
            ("C:\\media\\blank-key.jpg", 110),
            ("C:\\media\\whitespace-key.jpg", 100),
            ("C:\\media\\case-second.jpg", 70),
            ("C:\\media\\case-first.jpg", 70),
            ("C:\\media\\lowercase-case.jpg", 70),
            ("C:\\media\\tie-singleton.jpg", 70),
            ("C:\\media\\group-b-null.jpg", 60),
            ("C:\\media\\group-b-ordered.jpg", 61),
        ] {
            insert_asset(&conn, path, "image", modified_at);
        }

        for (id, group_key, group_order) in [
            (1, Some("group-a"), Some(2.0)),
            (2, Some("group-a"), None),
            (3, Some("group-a"), Some(1.0)),
            (4, None, Some(-10.0)),
            (5, Some(""), Some(-20.0)),
            (6, Some("   "), None),
            (7, Some("Case"), Some(2.0)),
            (8, Some("Case"), Some(1.0)),
            (9, Some("case"), None),
            (10, None, None),
            (11, Some("group-b"), None),
            (12, Some("group-b"), Some(2.0)),
        ] {
            conn.execute(
                "UPDATE assets SET media_group_key = ?1, media_group_order = ?2 WHERE id = ?3",
                params![group_key, group_order, id],
            )
            .expect("seed raw group values");
        }

        let ids = list_ordered_asset_ids_with_meta(&conn, &[], &[], None, false, None)
            .expect("ordered ids");

        assert_eq!(ids, vec![5, 6, 3, 1, 2, 4, 10, 9, 8, 7, 12, 11]);
    }

    #[test]
    fn ordered_asset_ids_coerce_text_and_blob_group_keys_like_legacy_buckets() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\text-group.jpg", "image", 50);
        insert_asset(&conn, "C:\\media\\blob-group.jpg", "image", 200);
        insert_asset(&conn, "C:\\media\\singleton.jpg", "image", 100);

        conn.execute(
            "UPDATE assets SET media_group_key = 'same', media_group_order = 2 WHERE id = 1",
            [],
        )
        .expect("seed text group key");
        conn.execute(
            "UPDATE assets SET media_group_key = x'73616d65', media_group_order = 1 WHERE id = 2",
            [],
        )
        .expect("seed blob group key");

        let storage_classes = conn
            .prepare("SELECT typeof(media_group_key) FROM assets WHERE id IN (1, 2) ORDER BY id")
            .expect("storage class query")
            .query_map([], |row| row.get::<_, String>(0))
            .expect("storage class rows")
            .collect::<Result<Vec<_>, _>>()
            .expect("storage classes");
        assert_eq!(storage_classes, vec!["text", "blob"]);

        let ids = list_ordered_asset_ids_with_meta(&conn, &[], &[], None, false, None)
            .expect("ordered ids");

        assert_eq!(ids, vec![2, 1, 3]);
    }

    #[test]
    fn sort_keys_treat_blank_group_keys_as_singleton_buckets() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        for (path, modified_at) in [
            ("C:\\media\\null.jpg", 50),
            ("C:\\media\\empty.jpg", 40),
            ("C:\\media\\blank.jpg", 30),
            ("C:\\media\\group-a.jpg", 20),
            ("C:\\media\\group-b.jpg", 10),
        ] {
            insert_asset(&conn, path, "image", modified_at);
        }
        conn.execute("UPDATE assets SET media_group_key = '' WHERE id = 2", [])
            .expect("seed empty key");
        conn.execute("UPDATE assets SET media_group_key = '   ' WHERE id = 3", [])
            .expect("seed blank key");
        conn.execute(
            "UPDATE assets SET media_group_key = 'real-group' WHERE id IN (4, 5)",
            [],
        )
        .expect("seed real group");

        let keys = conn
            .prepare(
                "SELECT id, sort_bucket_time, sort_bucket_id, sort_group_null_order
                 FROM assets ORDER BY id",
            )
            .expect("sort key query")
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .expect("sort key rows")
            .collect::<Result<Vec<(i64, i64, i64, i64)>, _>>()
            .expect("sort keys");

        assert_eq!(
            keys,
            vec![
                (1, 50, 1, 0),
                (2, 40, 2, 0),
                (3, 30, 3, 0),
                (4, 20, 5, 1),
                (5, 20, 5, 1),
            ]
        );
        assert_eq!(count_inconsistent_sort_keys(&conn).expect("consistency"), 0);
    }

    #[test]
    fn ordered_asset_ids_filter_before_computing_group_stats() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        for (path, kind, modified_at) in [
            ("C:\\media\\excluded-new-group-member.mp4", "video", 200),
            ("C:\\media\\included-group-second.jpg", "image", 50),
            ("C:\\media\\included-singleton.jpg", "image", 100),
            ("C:\\media\\included-group-first.jpg", "image", 40),
            ("C:\\media\\excluded-dog.jpg", "image", 110),
            ("C:\\media\\excluded-not-favorite.jpg", "image", 120),
        ] {
            insert_asset(&conn, path, kind, modified_at);
        }

        set_asset_media_group(&conn, 1, Some("trip"), Some(0.0)).expect("excluded group");
        set_asset_media_group(&conn, 2, Some("trip"), Some(2.0)).expect("group second");
        set_asset_media_group(&conn, 4, Some("trip"), Some(1.0)).expect("group first");

        for id in 1..=6 {
            set_asset_tags(&conn, id, &["cat".to_string()]).expect("cat tag");
        }
        set_asset_tags(&conn, 5, &["cat".to_string(), "dog".to_string()])
            .expect("excluded dog tags");
        for id in [2, 3, 4, 5] {
            set_asset_favorite(&conn, id, true).expect("favorite");
        }

        let ids = list_ordered_asset_ids_with_meta(
            &conn,
            &["cat".to_string()],
            &["dog".to_string()],
            Some("image"),
            true,
            Some(&AssetMetaFilter::HasNoTags { tag_count: 1 }),
        )
        .expect("filtered ordered ids");

        assert_eq!(ids, vec![3, 4, 2]);
    }

    #[test]
    fn init_schema_adds_new_columns_to_legacy_assets_table() {
        let conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(
            "
            CREATE TABLE assets (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              path TEXT NOT NULL UNIQUE,
              kind TEXT NOT NULL,
              size_bytes INTEGER NOT NULL,
              modified_at INTEGER NOT NULL,
              width INTEGER,
              height INTEGER,
              duration_ms INTEGER,
              thumb_path TEXT,
              indexed_at INTEGER NOT NULL DEFAULT (unixepoch())
            );
            ",
        )
        .expect("legacy assets schema");

        init_schema(&conn).expect("schema");

        let mut columns = Vec::new();
        let mut stmt = conn
            .prepare("PRAGMA table_info(assets)")
            .expect("table info");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("table info rows");
        for row in rows {
            columns.push(row.expect("column name"));
        }

        assert!(columns.iter().any(|name| name == "is_favorite"));
        assert!(columns.iter().any(|name| name == "media_group_key"));
        assert!(columns.iter().any(|name| name == "media_group_order"));
        assert!(columns.iter().any(|name| name == "file_name"));
    }

    /// The assets table of a library written before `file_name` existed.
    const LEGACY_ASSETS_WITHOUT_FILE_NAME: &str = "
        CREATE TABLE assets (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          path TEXT NOT NULL UNIQUE,
          kind TEXT NOT NULL,
          size_bytes INTEGER NOT NULL,
          modified_at INTEGER NOT NULL,
          width INTEGER,
          height INTEGER,
          duration_ms INTEGER,
          thumb_path TEXT,
          indexed_at INTEGER NOT NULL DEFAULT (unixepoch())
        );
        INSERT INTO assets(path, kind, size_bytes, modified_at)
        VALUES ('/library/album/photo.jpg', 'image', 10, 20);
    ";

    fn file_name_column(conn: &Connection) -> (bool, Option<String>) {
        conn.query_row(
            "SELECT \"notnull\", dflt_value FROM pragma_table_info('assets') WHERE name = 'file_name'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("file_name column")
    }

    #[test]
    fn legacy_file_name_migration_declares_the_fresh_column_and_validates_as_a_backup() {
        let conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(LEGACY_ASSETS_WITHOUT_FILE_NAME)
            .expect("legacy assets schema");

        for _ in 0..2 {
            init_schema(&conn).expect("schema");

            assert_eq!(file_name_column(&conn), (true, Some("''".to_string())));
            assert_eq!(
                conn.query_row("SELECT file_name, file_name_key FROM assets", [], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .expect("migrated names"),
                ("photo.jpg".to_string(), "photo.jpg".to_string())
            );
            assert_eq!(
                validate_backup_database(&conn, false).expect("migrated library is a backup"),
                super::BackupSchemaCompatibility::Current
            );
        }
    }

    #[test]
    fn backup_validation_accepts_the_nullable_file_name_column_of_an_earlier_migration() {
        let conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(LEGACY_ASSETS_WITHOUT_FILE_NAME)
            .expect("legacy assets schema");
        // What builds before the NOT NULL declaration ran on this shape.
        conn.execute_batch("ALTER TABLE assets ADD COLUMN file_name TEXT;")
            .expect("earlier migration");
        init_schema(&conn).expect("schema");

        assert_eq!(file_name_column(&conn), (false, None));
        assert_eq!(
            validate_backup_database(&conn, false).expect("earlier migration is a backup"),
            super::BackupSchemaCompatibility::Current
        );

        // The value check is what the relaxed declaration relies on.
        conn.execute("UPDATE assets SET file_name = NULL", [])
            .expect("null file name");
        let error = validate_backup_database(&conn, false).expect_err("null file name");
        assert!(
            error
                .to_string()
                .contains("invalid current-schema asset values"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn backup_validation_rejects_file_name_as_part_of_the_primary_key() {
        let conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(
            "
            CREATE TABLE assets (
              id INTEGER UNIQUE,
              path TEXT NOT NULL UNIQUE,
              file_name TEXT NOT NULL DEFAULT '',
              kind TEXT NOT NULL,
              size_bytes INTEGER NOT NULL,
              modified_at INTEGER NOT NULL,
              width INTEGER,
              height INTEGER,
              duration_ms INTEGER,
              thumb_path TEXT,
              indexed_at INTEGER NOT NULL DEFAULT (unixepoch()),
              PRIMARY KEY(id, file_name)
            );
            ",
        )
        .expect("foreign assets schema");
        init_schema(&conn).expect("schema");

        let error = super::schema::validate_backup_constraints(
            &conn,
            super::BackupSchemaCompatibility::Current,
        )
        .expect_err("file_name in the key");
        assert_eq!(
            error.to_string(),
            "backup column assets.file_name has incompatible constraints"
        );
    }

    #[test]
    fn version_three_migration_splits_legacy_control_character_tags() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        conn.execute(
            "INSERT INTO tags(name) VALUES (?1)",
            params!["cat\0dog\u{7}bird"],
        )
        .expect("legacy tag");
        conn.execute(
            "INSERT INTO asset_tags(asset_id, tag_id) SELECT 1, id FROM tags",
            [],
        )
        .expect("legacy mapping");
        conn.execute("UPDATE assets SET tag_count = 1 WHERE id = 1", [])
            .expect("legacy count");
        conn.execute(
            "UPDATE library_metadata SET value = 2 WHERE key = 'performance_schema_version'",
            [],
        )
        .expect("legacy performance version");

        init_schema(&conn).expect("migrate schema");

        assert_eq!(
            super::list_asset_tags(&conn, 1).expect("migrated tags"),
            vec!["bird".to_string(), "cat".to_string(), "dog".to_string()]
        );
        assert_eq!(
            conn.query_row(
                "SELECT value FROM library_metadata WHERE key = 'performance_schema_version'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .expect("performance version"),
            4
        );
    }

    /// Inserts `count` filled assets `/library/n.jpg` in one statement.
    fn insert_filled_assets(conn: &Connection, count: i64) {
        conn.execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO assets(path, file_name, file_name_key, kind, size_bytes, modified_at)
             SELECT '/library/' || i || '.jpg', i || '.jpg', i || '.jpg', 'image', 1, i FROM n",
            params![count],
        )
        .expect("filled assets");
    }

    /// Progress-handler callbacks (one per 100 VM instructions) spent in `run`.
    fn vm_work(conn: &mut Connection, run: impl FnOnce(&Connection)) -> usize {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let ticks = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&ticks);
        conn.progress_handler(
            100,
            Some(move || {
                counter.fetch_add(1, Ordering::Relaxed);
                false
            }),
        )
        .expect("install progress handler");
        run(conn);
        conn.progress_handler(100, None::<fn() -> bool>)
            .expect("remove progress handler");
        ticks.load(Ordering::Relaxed)
    }

    fn file_names(conn: &Connection) -> Vec<(String, Option<String>)> {
        let mut stmt = conn
            .prepare("SELECT path, file_name FROM assets ORDER BY id")
            .expect("names");
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("name rows")
            .collect::<Result<Vec<_>, _>>()
            .expect("names")
    }

    #[test]
    fn startup_file_name_fill_does_no_table_scan_when_every_name_is_filled() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        // 5,000 rows give the scan below well over its 200 ticks; the gate's bound does not grow with rows.
        insert_filled_assets(&conn, 5_000);
        // Filled names the range search still visits and must leave alone.
        conn.execute_batch(
            "INSERT INTO assets(path, file_name, file_name_key, kind, size_bytes, modified_at)
             VALUES ('/library/ lead.jpg', ' lead.jpg', ' lead.jpg', 'image', 1, 1),
                    ('/library/tab.jpg', char(9) || 'tab.jpg', char(9) || 'tab.jpg', 'image', 1, 1);",
        )
        .expect("edge names");
        let before = file_names(&conn);
        let changes = conn.total_changes();

        let gate_work = vm_work(&mut conn, |conn| {
            super::schema::ensure_assets_file_name_column(conn).expect("ensure column");
        });
        // The pre-K26 statement on the same library, to show the measure sees a scan.
        let scan_work = vm_work(&mut conn, |conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, path FROM assets WHERE file_name IS NULL OR trim(file_name) = ''",
                )
                .expect("scan");
            let rows = stmt.query_map([], |_| Ok(())).expect("scan rows");
            assert_eq!(rows.count(), 0);
        });

        assert!(gate_work < 10, "gate work {gate_work}");
        assert!(scan_work > 200, "scan work {scan_work}");
        assert_eq!(conn.total_changes(), changes);
        assert_eq!(file_names(&conn), before);

        // SQLite folds `IS NULL` on the NOT NULL column to false, so its
        // "SCAN" never steps; the two range branches are index searches.
        let plan = blank_file_name_gate_plan(&conn);
        assert_eq!(
            plan.iter()
                .filter(|step| step
                    .starts_with("SEARCH assets USING COVERING INDEX idx_assets_file_name"))
                .count(),
            2,
            "{plan:?}"
        );
    }

    fn blank_file_name_gate_plan(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare(&format!(
                "EXPLAIN QUERY PLAN {}",
                super::schema::BLANK_FILE_NAME_EXISTS_SQL
            ))
            .expect("plan");
        stmt.query_map([], |row| row.get::<_, String>(3))
            .expect("plan rows")
            .collect::<Result<Vec<_>, _>>()
            .expect("plan")
    }

    #[test]
    fn startup_file_name_fill_does_no_table_scan_on_an_earlier_nullable_column() {
        let mut conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(LEGACY_ASSETS_WITHOUT_FILE_NAME)
            .expect("legacy assets schema");
        conn.execute_batch("ALTER TABLE assets ADD COLUMN file_name TEXT;")
            .expect("earlier migration");
        init_schema(&conn).expect("schema");
        conn.execute("DELETE FROM assets", []).expect("reset");
        // A table scan of 5,000 rows would cost far more than the gate's 10 ticks.
        insert_filled_assets(&conn, 5_000);
        let changes = conn.total_changes();

        let gate_work = vm_work(&mut conn, |conn| {
            super::schema::ensure_assets_file_name_column(conn).expect("ensure column");
        });

        assert!(gate_work < 10, "gate work {gate_work}");
        assert_eq!(conn.total_changes(), changes);
        let plan = blank_file_name_gate_plan(&conn);
        assert!(
            plan.iter().all(|step| !step.starts_with("SCAN assets")),
            "{plan:?}"
        );
        assert_eq!(
            plan.iter()
                .filter(|step| step
                    .starts_with("SEARCH assets USING COVERING INDEX idx_assets_file_name"))
                .count(),
            3,
            "{plan:?}"
        );
    }

    #[test]
    fn startup_file_name_fill_still_repairs_blank_names_of_a_current_library() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_filled_assets(&conn, 3);
        // What an import or a legacy restore could leave behind.
        conn.execute_batch(
            "INSERT INTO assets(path, file_name, kind, size_bytes, modified_at)
             VALUES ('/library/a/empty.jpg', '', 'image', 1, 1),
                    ('C:\\media\\spaces.png', '   ', 'image', 1, 1),
                    ('/library/b/blob.gif', x'2020', 'gif', 1, 1),
                    ('/library/ lead.jpg', ' lead.jpg', 'image', 1, 1);",
        )
        .expect("blank names");

        for _ in 0..2 {
            init_schema(&conn).expect("schema");
            assert_eq!(
                file_names(&conn)
                    .into_iter()
                    .map(|(_, name)| name.expect("filled"))
                    .collect::<Vec<_>>(),
                vec![
                    "1.jpg",
                    "2.jpg",
                    "3.jpg",
                    "empty.jpg",
                    "spaces.png",
                    "blob.gif",
                    " lead.jpg"
                ]
            );
        }
    }

    #[test]
    fn startup_file_name_fill_repairs_null_names_of_an_earlier_nullable_column() {
        let conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(LEGACY_ASSETS_WITHOUT_FILE_NAME)
            .expect("legacy assets schema");
        conn.execute_batch("ALTER TABLE assets ADD COLUMN file_name TEXT;")
            .expect("earlier migration");
        init_schema(&conn).expect("schema");
        assert_eq!(file_name_column(&conn), (false, None));
        assert_eq!(file_names(&conn)[0].1.as_deref(), Some("photo.jpg"));

        // A later NULL (crafted or legacy restore) is caught by the gate.
        conn.execute(
            "INSERT INTO assets(path, file_name, kind, size_bytes, modified_at)
             VALUES ('/library/later.webp', NULL, 'image', 1, 1)",
            [],
        )
        .expect("null name");
        for _ in 0..2 {
            init_schema(&conn).expect("schema");
            assert_eq!(
                file_names(&conn)
                    .into_iter()
                    .map(|(_, name)| name.expect("filled"))
                    .collect::<Vec<_>>(),
                vec!["photo.jpg", "later.webp"]
            );
        }
    }

    /// The version-3 migration as it was before K26: every asset went through
    /// the rewrite. Kept as the reference for the equivalence test.
    fn reference_version_three_migration(conn: &Connection) {
        use super::{
            bump_library_revision_in_tx, canonical_key, cleanup_orphan_tags, list_asset_tags,
            normalize_tags, parse_legacy_tags, set_asset_tags_in_tx,
        };
        let tx = conn.unchecked_transaction().expect("tx");
        let mut changed = false;
        let filename_updates = {
            let mut stmt = tx
                .prepare("SELECT id, file_name, file_name_key FROM assets")
                .expect("names");
            stmt.query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .expect("name rows")
            .collect::<Result<Vec<_>, _>>()
            .expect("names")
        };
        for (asset_id, file_name, existing_key) in filename_updates {
            let key = canonical_key(&file_name);
            if key == existing_key {
                continue;
            }
            tx.execute(
                "UPDATE assets SET file_name_key = ?1 WHERE id = ?2",
                params![key, asset_id],
            )
            .expect("key");
            changed = true;
        }
        let asset_ids = {
            let mut stmt = tx
                .prepare("SELECT id FROM assets ORDER BY id")
                .expect("ids");
            stmt.query_map([], |row| row.get::<_, i64>(0))
                .expect("id rows")
                .collect::<Result<Vec<_>, _>>()
                .expect("ids")
        };
        let asset_tags = asset_ids
            .into_iter()
            .map(|asset_id| {
                let legacy = list_asset_tags(&tx, asset_id).expect("tags");
                let normalized = normalize_tags(
                    legacy
                        .iter()
                        .flat_map(|tag| parse_legacy_tags(tag))
                        .collect(),
                );
                (asset_id, normalized)
            })
            .collect::<Vec<_>>();
        for (asset_id, tags) in asset_tags {
            changed |= set_asset_tags_in_tx(&tx, asset_id, &tags)
                .expect("rewrite")
                .changed;
        }
        cleanup_orphan_tags(&tx).expect("orphans");
        if changed {
            bump_library_revision_in_tx(&tx).expect("revision");
        }
        tx.execute(
            "UPDATE library_metadata SET value = 3 WHERE key = 'performance_schema_version'",
            [],
        )
        .expect("version");
        tx.commit().expect("commit");
    }

    /// A pre-version-3 library mixing clean assets with every kind of row the
    /// migration repairs.
    fn version_two_library_with_mixed_tags() -> Connection {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        conn.execute_batch(
            "
            INSERT INTO assets(id, path, file_name, file_name_key, kind, size_bytes, modified_at, tag_count) VALUES
              (1, '/l/clean.jpg', 'clean.jpg', 'clean.jpg', 'image', 1, 1, 1),
              (2, '/l/spaced.jpg', 'spaced.jpg', 'spaced.jpg', 'image', 1, 2, 1),
              (3, '/l/legacy.jpg', 'legacy.jpg', 'legacy.jpg', 'image', 1, 3, 2),
              (4, '/l/ÉCOLE.JPG', 'ÉCOLE.JPG', 'École.jpg', 'image', 1, 4, 1),
              (5, '/l/lower.jpg', 'lower.jpg', 'lower.jpg', 'image', 1, 5, 1),
              (6, '/l/blank.jpg', 'blank.jpg', 'blank.jpg', 'image', 1, 6, 2),
              (7, '/l/tree.jpg', 'tree.jpg', 'tree.jpg', 'image', 1, 7, 1),
              (8, '/l/badcount.jpg', 'badcount.jpg', 'badcount.jpg', 'image', 1, 8, 3),
              (9, '/l/untagged.jpg', 'untagged.jpg', 'untagged.jpg', 'image', 1, 9, 0),
              (10, '/l/tab.jpg', 'tab.jpg', 'tab.jpg', 'image', 1, 10, 1),
              (11, '/l/both.jpg', 'both.jpg', 'both.jpg', 'image', 1, 11, 2);
            INSERT INTO tags(id, name) VALUES
              (1, 'cat'), (2, ' cat'), (3, 'dog,bird'), (4, 'Ä'), (5, 'ä'), (6, ''),
              (7, 'tree'), (8, ' tree '), (9, 'x' || char(9) || 'y'), (10, 'sky'), (11, 'Sky,sea');
            INSERT INTO asset_tags(asset_id, tag_id) VALUES
              (1, 1), (2, 2), (3, 3), (3, 1), (4, 4), (5, 5), (6, 6), (6, 10),
              (7, 7), (10, 9), (11, 10), (11, 11);
            UPDATE library_metadata SET value = 2 WHERE key = 'performance_schema_version';
            ",
        )
        .expect("fixture");
        conn
    }

    fn library_dump(conn: &Connection) -> Vec<String> {
        let mut out = Vec::new();
        for sql in [
            "SELECT 'asset', id, file_name_key, tag_count FROM assets ORDER BY id",
            "SELECT 'tag', id, name, NULL FROM tags ORDER BY id",
            "SELECT 'map', asset_id, tag_id, NULL FROM asset_tags ORDER BY asset_id, tag_id",
            "SELECT 'meta', key, value, NULL FROM library_metadata ORDER BY key",
        ] {
            let mut stmt = conn.prepare(sql).expect("dump");
            let rows = stmt
                .query_map([], |row| {
                    Ok(format!(
                        "{:?}|{:?}|{:?}|{:?}",
                        row.get::<_, rusqlite::types::Value>(0)?,
                        row.get::<_, rusqlite::types::Value>(1)?,
                        row.get::<_, rusqlite::types::Value>(2)?,
                        row.get::<_, rusqlite::types::Value>(3)?
                    ))
                })
                .expect("dump rows");
            for row in rows {
                out.push(row.expect("dump row"));
            }
        }
        out
    }

    #[test]
    fn version_three_migration_rewrites_only_assets_needing_it_with_the_previous_result() {
        let reference = version_two_library_with_mixed_tags();
        let migrated = version_two_library_with_mixed_tags();
        {
            let tx = migrated.unchecked_transaction().expect("tx");
            assert_eq!(
                super::schema::assets_needing_tag_migration(&tx)
                    .expect("candidates")
                    .into_iter()
                    .collect::<Vec<_>>(),
                // 1 holds `cat` of the ` cat` group and 7 `tree` of the orphan
                // ` tree ` group; 5 (`ä`), 9 and the clean side of 11 are not
                // dirty, but 11 holds `Sky,sea`.
                vec![1, 2, 3, 4, 6, 7, 8, 10, 11]
            );
        }

        reference_version_three_migration(&reference);
        super::schema::migrate_canonical_keys_and_tags(&migrated).expect("migration");

        assert_eq!(library_dump(&migrated), library_dump(&reference));
        assert_eq!(
            super::list_asset_tags(&migrated, 3).expect("tags"),
            vec!["bird", "cat", "dog"]
        );
        assert_eq!(
            super::list_asset_tags(&migrated, 11).expect("tags"),
            vec!["sea", "sky"]
        );
        assert_eq!(
            super::list_asset_tags(&migrated, 4).expect("tags"),
            vec!["ä"]
        );
        assert_eq!(
            migrated
                .query_row("SELECT file_name_key FROM assets WHERE id = 4", [], |row| {
                    row.get::<_, String>(0)
                })
                .expect("key"),
            "école.jpg"
        );

        // Through init_schema, twice: the second run is a no-op.
        let full = version_two_library_with_mixed_tags();
        init_schema(&full).expect("migrate");
        let after_first = library_dump(&full);
        init_schema(&full).expect("rerun");
        assert_eq!(library_dump(&full), after_first);
    }

    #[test]
    fn startup_preference_migrates_and_survives_reopen_and_duplicate_add() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("media.db");
        {
            let conn = super::open_connection(&path).unwrap();
            super::init_schema(&conn).unwrap();
            super::add_scan_root(&conn, "/media").unwrap();
            conn.execute_batch(
                "ALTER TABLE scan_roots DROP COLUMN auto_scan_on_startup; PRAGMA user_version = 1;",
            )
            .unwrap();
            assert_eq!(
                super::validate_backup_database(&conn, false).unwrap(),
                super::BackupSchemaCompatibility::Version1
            );
            super::init_schema(&conn).unwrap();
            assert!(!super::list_scan_root_settings(&conn).unwrap()[0].auto_scan_on_startup);
            let revision = super::current_library_revision(&conn).unwrap();
            super::set_scan_root_auto_scan(&conn, "/media", true).unwrap();
            super::add_scan_root(&conn, "/media").unwrap();
            assert_eq!(revision, super::current_library_revision(&conn).unwrap());
            assert!(super::set_scan_root_auto_scan(&conn, "/missing", true).is_err());
        }
        let conn = super::open_connection(&path).unwrap();
        super::init_schema(&conn).unwrap();
        assert!(super::list_scan_root_settings(&conn).unwrap()[0].auto_scan_on_startup);
        assert_eq!(
            super::validate_backup_database(&conn, false).unwrap(),
            super::BackupSchemaCompatibility::Current
        );
        super::remove_scan_root(&conn, "/media").unwrap();
        super::add_scan_root(&conn, "/media").unwrap();
        assert!(!super::list_scan_root_settings(&conn).unwrap()[0].auto_scan_on_startup);
    }

    #[test]
    fn backup_validation_rejects_invalid_startup_preferences() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        super::init_schema(&conn).unwrap();
        super::add_scan_root(&conn, "/media").unwrap();
        conn.execute_batch(
            "PRAGMA ignore_check_constraints = ON; UPDATE scan_roots SET auto_scan_on_startup = 2;",
        )
        .unwrap();
        assert!(super::validate_backup_database(&conn, false)
            .unwrap_err()
            .to_string()
            .contains("startup scan preferences"));
    }

    fn grouped_backup_fixture() -> Connection {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        for (path, modified_at) in [
            ("/media/a.jpg", 10),
            ("/media/b.jpg", 30),
            ("/media/c.jpg", 20),
        ] {
            insert_asset(&conn, path, "image", modified_at);
        }
        set_asset_media_group(&conn, 1, Some("trip"), Some(1.0)).expect("group 1");
        set_asset_media_group(&conn, 2, Some("trip"), None).expect("group 2");
        conn
    }

    #[test]
    fn backup_validation_accepts_consistent_sort_keys() {
        let conn = grouped_backup_fixture();
        validate_backup_database(&conn, false).expect("consistent backup");
    }

    #[test]
    fn backup_validation_rejects_a_journal_that_restore_validation_requires() {
        let conn = grouped_backup_fixture();
        let operation = |operation_id: &str, committed: bool| super::PendingFileOperation {
            operation_id: operation_id.to_string(),
            asset_id: 41,
            action: "delete".to_string(),
            original_path: "/media/gone.jpg".to_string(),
            staging_path: "/media/.mediatagger-000000000000000000000000.pending".to_string(),
            final_path: None,
            committed,
        };
        let carried = [operation("first", true), operation("second", false)];
        super::validate_restored_generation(&conn, &[]).expect("empty journal, nothing carried");
        let error = super::validate_restored_generation(&conn, &carried).expect_err("rows lost");
        assert!(error.to_string().contains("carried"), "{error}");

        super::insert_pending_file_operations(&conn, &carried).expect("journal rows");
        let error = validate_backup_database(&conn, false).expect_err("a bundle has no journal");
        assert!(error.to_string().contains("pending local file operations"));
        super::validate_restored_generation(&conn, &carried).expect("exactly the carried rows");
        for other in [
            &carried[..1],
            &[][..],
            &[operation("first", false), operation("second", false)][..],
        ] {
            super::validate_restored_generation(&conn, other).expect_err("a different journal");
        }
        // Every other backup check still applies to the restored generation.
        conn.execute("UPDATE assets SET sort_bucket_time = 999 WHERE id = 1", [])
            .expect("tamper");
        let error = super::validate_restored_generation(&conn, &carried).expect_err("tampered");
        assert!(error
            .to_string()
            .contains("inconsistent asset ordering keys"));
    }

    #[test]
    fn backup_validation_rejects_inconsistent_sort_keys() {
        let conn = grouped_backup_fixture();
        // Writing only the derived column bypasses the triggers.
        conn.execute("UPDATE assets SET sort_bucket_time = 999 WHERE id = 1", [])
            .expect("tamper");
        let error = validate_backup_database(&conn, false).expect_err("tampered keys");
        assert!(error
            .to_string()
            .contains("inconsistent asset ordering keys"));
    }

    #[test]
    fn backup_validation_rejects_missing_sort_key_columns_at_version_four() {
        let conn = grouped_backup_fixture();
        for name in super::SORT_KEY_TRIGGERS {
            conn.execute_batch(&format!("DROP TRIGGER {name};"))
                .expect("drop trigger");
        }
        conn.execute_batch(
            "DROP INDEX idx_assets_sort_key; DROP INDEX IF EXISTS idx_assets_favorites_sort; ALTER TABLE assets DROP COLUMN sort_bucket_time;",
        )
        .expect("drop column");
        assert!(validate_backup_database(&conn, false).is_err());
    }

    #[test]
    fn backup_validation_rejects_unexpected_triggers_and_views() {
        for statement in [
            "CREATE TRIGGER foreign_trigger AFTER INSERT ON tags BEGIN SELECT 1; END;",
            "CREATE VIEW foreign_view AS SELECT id FROM assets;",
        ] {
            let conn = grouped_backup_fixture();
            conn.execute_batch(statement).expect("foreign object");
            let error = validate_backup_database(&conn, false).expect_err("foreign object");
            assert!(error.to_string().contains("unexpected database"), "{error}");
        }
    }

    #[test]
    fn init_schema_replaces_a_trigger_body_stored_under_a_sort_key_name() {
        let conn = grouped_backup_fixture();
        conn.execute_batch(
            "DROP TRIGGER assets_sort_key_insert_singleton;
             CREATE TRIGGER assets_sort_key_insert_singleton AFTER INSERT ON assets
             BEGIN UPDATE library_metadata SET value = -1 WHERE key = 'revision'; END;",
        )
        .expect("planted trigger");
        init_schema(&conn).expect("reinit");
        insert_asset(&conn, "/media/d.jpg", "image", 40);
        assert!(current_library_revision(&conn).expect("revision") > 0);
        assert_eq!(count_inconsistent_sort_keys(&conn).expect("consistency"), 0);
    }

    #[test]
    fn init_schema_repairs_keys_after_a_stray_deferral_marker() {
        let conn = grouped_backup_fixture();
        conn.execute(
            "INSERT INTO library_metadata(key, value) VALUES ('sort_keys_deferred', 1)",
            [],
        )
        .expect("marker");
        // Group triggers are off while the marker exists.
        set_asset_media_group(&conn, 3, Some("trip"), Some(2.0)).expect("group 3");
        assert!(count_inconsistent_sort_keys(&conn).expect("count") > 0);
        init_schema(&conn).expect("reinit");
        assert_eq!(count_inconsistent_sort_keys(&conn).expect("count"), 0);
        let markers: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM library_metadata WHERE key = 'sort_keys_deferred'",
                [],
                |row| row.get(0),
            )
            .expect("markers");
        assert_eq!(markers, 0);
    }

    #[test]
    fn failed_bulk_group_rolls_back_the_deferral_marker() {
        let mut conn = grouped_backup_fixture();
        conn.execute_batch(
            "CREATE TEMP TRIGGER fail_bulk BEFORE UPDATE OF media_group_key ON assets
             WHEN NEW.id = 3 BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END;",
        )
        .expect("failure trigger");
        assert!(set_assets_media_group_bulk(
            &mut conn,
            &[(1, Some(1.0)), (3, Some(2.0))],
            Some("other")
        )
        .is_err());
        let markers: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM library_metadata WHERE key = 'sort_keys_deferred'",
                [],
                |row| row.get(0),
            )
            .expect("markers");
        assert_eq!(markers, 0);
        assert_eq!(count_inconsistent_sort_keys(&conn).expect("count"), 0);
    }

    #[test]
    fn unfiltered_order_streams_the_sort_key_index_without_a_temp_sort() {
        let conn = grouped_backup_fixture();
        conn.execute_batch("ANALYZE;").expect("analyze");
        let plan = conn
            .prepare(&format!(
                "EXPLAIN QUERY PLAN SELECT id FROM assets ORDER BY {}",
                super::queries::SORT_KEY_ORDER_SQL
            ))
            .expect("explain")
            .query_map([], |row| row.get::<_, String>(3))
            .expect("plan rows")
            .collect::<Result<Vec<_>, _>>()
            .expect("plan");
        let plan = plan.join(" | ");
        assert!(plan.contains("idx_assets_sort_key"), "{plan}");
        assert!(!plan.contains("TEMP B-TREE"), "{plan}");
    }

    #[test]
    fn summaries_by_ids_keep_order_across_padded_chunks() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        for index in 0..600 {
            insert_asset(&conn, &format!("/media/{index}.jpg"), "image", index);
        }
        let mut ids = (1..=600).rev().collect::<Vec<i64>>();
        ids.push(9_999);
        ids.insert(3, 5);
        let summaries = list_asset_summaries_by_ids(&conn, &ids).expect("summaries");
        let returned = summaries
            .iter()
            .map(|summary| summary.id)
            .collect::<Vec<_>>();
        // Request order, first occurrence of a duplicate, unknown IDs skipped.
        let mut expected = (1..=600).rev().filter(|id| *id != 5).collect::<Vec<i64>>();
        expected.insert(3, 5);
        assert_eq!(returned, expected);
    }

    #[test]
    fn backup_validation_rejects_noncanonical_unicode_tag_names() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        conn.execute("INSERT INTO tags(name) VALUES ('ŻÓŁW')", [])
            .expect("noncanonical tag");

        let error = validate_backup_database(&conn, false).expect_err("invalid backup tag");
        assert!(error.to_string().contains("noncanonical tag names"));
    }

    #[test]
    fn backup_validation_accepts_a_legacy_tag_name_containing_u_feff() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        init_schema(&conn).expect("schema is idempotent");
        conn.execute("INSERT INTO tags(name) VALUES ('ca\u{FEFF}t')", [])
            .expect("legacy tag");

        validate_backup_database(&conn, false).expect("legacy tag stays restorable");

        conn.execute("INSERT INTO tags(name) VALUES ('\u{FEFF}')", [])
            .expect("tag made only of U+FEFF");
        validate_backup_database(&conn, false).expect("U+FEFF-only tag stays restorable");
    }

    #[test]
    fn bulk_tag_merge_splits_a_legacy_u_feff_tag_instead_of_failing() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        let asset = |path: &str| NewAsset {
            path: path.to_string(),
            kind: "image".to_string(),
            size_bytes: 1,
            modified_at: 1,
            width: None,
            height: None,
            duration_ms: None,
            thumb_path: None,
        };
        upsert_asset(&conn, &asset("/a.jpg")).expect("asset");
        conn.execute("INSERT INTO tags(name) VALUES ('ca\u{FEFF}t')", [])
            .expect("legacy tag");
        conn.execute("INSERT INTO asset_tags(asset_id, tag_id) VALUES (1, 1)", [])
            .expect("mapping");

        merge_asset_tags_bulk_with_revision(&mut conn, &[1], &["dog".to_string()]).expect("merge");

        assert_eq!(
            crate::db::list_asset_tags(&conn, 1).expect("tags"),
            vec!["ca", "dog", "t"]
        );
    }

    #[test]
    fn upsert_replaces_thumbnail_when_size_changes_within_same_second() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        upsert_asset(
            &conn,
            &NewAsset {
                path: "C:\\media\\a.jpg".to_string(),
                kind: "image".to_string(),
                size_bytes: 1,
                modified_at: 123,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: Some("thumb-old.jpg".to_string()),
            },
        )
        .expect("first upsert");

        upsert_asset(
            &conn,
            &NewAsset {
                path: "C:\\media\\a.jpg".to_string(),
                kind: "image".to_string(),
                size_bytes: 99,
                modified_at: 123,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: Some("thumb-new.jpg".to_string()),
            },
        )
        .expect("second upsert");

        let thumb_path: Option<String> = conn
            .query_row(
                "SELECT thumb_path FROM assets WHERE path = ?1",
                params!["C:\\media\\a.jpg"],
                |row| row.get(0),
            )
            .expect("thumb path");
        assert_eq!(thumb_path.as_deref(), Some("thumb-new.jpg"));
    }

    #[test]
    fn list_tags_page_filters_case_insensitively() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        set_asset_tags(&conn, 1, &["cat".to_string(), "Vacation".to_string()]).expect("tags");

        let filtered = list_tags_page(&conn, "vaC", 0, 100).expect("filtered tags");
        assert_eq!(filtered.names(), vec!["vacation".to_string()]);
    }

    #[test]
    fn list_tags_page_filter_treats_like_wildcards_literally() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        let tags: Vec<String> = [
            "axb",
            "a_b",
            "50%",
            "500",
            "back\\slash",
            "plain",
            "Hello_World",
        ]
        .iter()
        .map(|t| t.to_string())
        .collect();
        set_asset_tags(&conn, 1, &tags).expect("tags");

        let names = |q: &str| {
            let page = list_tags_page(&conn, q, 0, 100).expect("page");
            (page.names(), page.total)
        };
        assert_eq!(names("%"), (vec!["50%".to_string()], 1));
        assert_eq!(
            names("_"),
            (vec!["a_b".to_string(), "hello_world".to_string()], 2)
        );
        assert_eq!(names("\\"), (vec!["back\\slash".to_string()], 1));
        assert_eq!(names("a_b"), (vec!["a_b".to_string()], 1));
        assert_eq!(names("50%"), (vec!["50%".to_string()], 1));
        assert_eq!(names("O_W"), (vec!["hello_world".to_string()], 1));
        assert_eq!(names("pla"), (vec!["plain".to_string()], 1));
        assert_eq!(names("lai"), (vec!["plain".to_string()], 1));
        assert_eq!(names("PLAIN").1, 1);
        assert_eq!(names("zzz"), (Vec::<String>::new(), 0));
    }

    #[test]
    fn set_asset_tags_normalizes_defensively_and_rejects_missing_assets() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);

        set_asset_tags(
            &conn,
            1,
            &[
                " Cat ".to_string(),
                "cat".to_string(),
                "".to_string(),
                "travel".to_string(),
            ],
        )
        .expect("normalized tags");
        let count: i64 = conn
            .query_row("SELECT tag_count FROM assets WHERE id = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        let mapping_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM asset_tags WHERE asset_id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
        assert_eq!(mapping_count, 2);
        assert!(set_asset_tags(&conn, 1, &["new york".to_string()]).is_err());
        assert!(set_asset_tags(&conn, 999, &[]).is_err());
        assert!(set_asset_tags(&conn, 999, &["cat".to_string()]).is_err());
    }

    #[test]
    fn semantic_noop_repairs_tag_count_and_canonicalizes_legacy_tag_spelling() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        conn.execute("INSERT INTO tags(name) VALUES ('Cat')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO asset_tags(asset_id, tag_id) SELECT 1, id FROM tags WHERE name = 'Cat'",
            [],
        )
        .unwrap();
        conn.execute("UPDATE assets SET tag_count = 99 WHERE id = 1", [])
            .unwrap();
        let initial = current_library_revision(&conn).unwrap();

        let repaired = set_asset_tags_with_revision(&mut conn, 1, &[" CAT ".to_string()]).unwrap();
        assert!(repaired.changed);
        assert!(repaired.vocabulary_changed);
        assert_eq!(repaired.query_impact, crate::models::TagQueryImpact::All);
        assert_eq!(repaired.tags, vec!["cat".to_string()]);
        assert_eq!(repaired.revision, initial + 1);
        let stored: (String, i64) = conn
            .query_row(
                "SELECT t.name, a.tag_count FROM assets a
                 JOIN asset_tags at ON at.asset_id = a.id
                 JOIN tags t ON t.id = at.tag_id WHERE a.id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored, ("cat".to_string(), 1));

        let noop = set_asset_tags_with_revision(&mut conn, 1, &["cat".to_string()]).unwrap();
        assert!(!noop.changed);
        assert!(!noop.vocabulary_changed);
        assert_eq!(noop.revision, repaired.revision);
    }

    #[test]
    fn canonicalization_consolidates_colliding_rows_and_preserves_shared_mappings() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 2);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 1);
        insert_asset(&conn, "C:\\media\\c.jpg", "image", 1);
        conn.execute("INSERT INTO tags(name) VALUES ('cat')", [])
            .unwrap();
        conn.execute("INSERT INTO tags(name) VALUES (' Cat ')", [])
            .unwrap();
        let canonical_id: i64 = conn
            .query_row(
                "SELECT id FROM tags WHERE name = 'cat' COLLATE BINARY",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let legacy_id: i64 = conn
            .query_row(
                "SELECT id FROM tags WHERE name = ' Cat ' COLLATE BINARY",
                [],
                |row| row.get(0),
            )
            .unwrap();
        conn.execute(
            "INSERT INTO asset_tags(asset_id, tag_id) VALUES (1, ?1), (1, ?2), (2, ?2), (3, ?1)",
            params![canonical_id, legacy_id],
        )
        .unwrap();
        conn.execute("UPDATE assets SET tag_count = 2 WHERE id = 1", [])
            .unwrap();
        conn.execute("UPDATE assets SET tag_count = 1 WHERE id IN (2, 3)", [])
            .unwrap();

        let result = set_asset_tags_with_revision(&mut conn, 1, &["cat".to_string()]).unwrap();
        assert!(result.changed);
        assert_eq!(result.tags, vec!["cat".to_string()]);
        assert_eq!(result.query_impact, crate::models::TagQueryImpact::All);
        let tag_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tags WHERE lower(trim(name)) = 'cat'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tag_rows, 1);
        let mappings = conn
            .prepare(
                "SELECT at.asset_id, t.name FROM asset_tags at JOIN tags t ON t.id = at.tag_id
                 ORDER BY at.asset_id",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            mappings,
            vec![
                (1, "cat".to_string()),
                (2, "cat".to_string()),
                (3, "cat".to_string()),
            ]
        );
        let counts = conn
            .prepare("SELECT id, tag_count FROM assets ORDER BY id")
            .unwrap()
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(counts, vec![(1, 1), (2, 1), (3, 1)]);
    }

    #[test]
    fn tag_revision_mutations_are_noop_aware_and_return_partial_bulk_results() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 2);
        let initial = current_library_revision(&conn).unwrap();
        let first = set_asset_tags_with_revision(&mut conn, 1, &["cat".to_string()]).unwrap();
        assert!(first.changed);
        assert_eq!(first.revision, initial + 1);
        let noop = set_asset_tags_with_revision(&mut conn, 1, &[" CAT ".to_string()]).unwrap();
        assert!(!noop.changed);
        assert!(!noop.vocabulary_changed);
        assert_eq!(noop.revision, first.revision);

        let (results, revision, _, vocabulary_changed) =
            merge_asset_tags_bulk_with_revision(&mut conn, &[1, 999, 2], &["travel".to_string()])
                .unwrap();
        assert_eq!(
            results
                .iter()
                .map(|result| result.asset_id)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert!(results.iter().all(|result| result.changed));
        assert_eq!(revision, first.revision + 1);
        assert!(vocabulary_changed);
    }

    #[test]
    fn bulk_tag_merge_with_revision_short_circuits_empty_inputs_without_repairs() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        conn.execute("INSERT INTO tags(name) VALUES (' Legacy ')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO asset_tags(asset_id, tag_id) SELECT 1, id FROM tags WHERE name = ' Legacy '",
            [],
        )
        .unwrap();
        conn.execute("UPDATE assets SET tag_count = 99 WHERE id = 1", [])
            .unwrap();
        let initial_revision = current_library_revision(&conn).unwrap();

        let (empty_id_results, empty_id_revision, _, empty_vocabulary_changed) =
            merge_asset_tags_bulk_with_revision(&mut conn, &[], &["travel".to_string()]).unwrap();
        let (blank_tag_results, blank_tag_revision, _, blank_vocabulary_changed) =
            merge_asset_tags_bulk_with_revision(
                &mut conn,
                &[1],
                &["  ".to_string(), "".to_string()],
            )
            .unwrap();

        assert!(!empty_vocabulary_changed && !blank_vocabulary_changed);
        assert!(empty_id_results.is_empty());
        assert!(blank_tag_results.is_empty());
        assert_eq!(empty_id_revision, initial_revision);
        assert_eq!(blank_tag_revision, initial_revision);
        let stored: (String, i64) = conn
            .query_row(
                "SELECT t.name, a.tag_count FROM assets a
                 JOIN asset_tags at ON at.asset_id = a.id
                 JOIN tags t ON t.id = at.tag_id WHERE a.id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored, (" Legacy ".to_string(), 99));
    }

    #[test]
    fn merge_asset_tags_bulk_merges_tags_and_is_idempotent_for_duplicates() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 3);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 2);

        set_asset_tags(&conn, 1, &["cat".to_string()]).expect("set tags 1");
        set_asset_tags(&conn, 2, &["dog".to_string(), "cat".to_string()]).expect("set tags 2");

        let (processed, updated) = merge_asset_tags_bulk(
            &conn,
            &[1, 2, 999],
            &[
                "cat".to_string(),
                "travel".to_string(),
                "  TRAVEL ".to_string(),
            ],
        )
        .expect("merge bulk");

        assert_eq!(processed, 2);
        assert_eq!(updated, 2);

        let a_tags = session_page(&conn, 0, 10, &[], &[], None, false)
            .expect("list")
            .items
            .into_iter()
            .find(|asset| asset.id == 1)
            .expect("asset 1")
            .tags;
        let b_tags = session_page(&conn, 0, 10, &[], &[], None, false)
            .expect("list")
            .items
            .into_iter()
            .find(|asset| asset.id == 2)
            .expect("asset 2")
            .tags;

        assert!(a_tags.iter().any(|tag| tag == "cat"));
        assert!(a_tags.iter().any(|tag| tag == "travel"));
        assert!(b_tags.iter().any(|tag| tag == "dog"));
        assert!(b_tags.iter().any(|tag| tag == "travel"));

        let (processed_second, updated_second) =
            merge_asset_tags_bulk(&conn, &[1, 2], &["travel".to_string(), "cat".to_string()])
                .expect("merge second");

        assert_eq!(processed_second, 2);
        assert_eq!(updated_second, 0);

        // An empty tag list is no write at all.
        assert_eq!(
            merge_asset_tags_bulk(&conn, &[1, 2], &[]).expect("empty merge"),
            (0, 0)
        );
    }

    #[test]
    fn set_asset_media_group_updates_values() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);

        set_asset_media_group(&conn, 1, Some("group-alpha"), Some(10.5)).expect("set media group");

        let (group_key, group_order) = get_asset_media_group(&conn, 1).expect("get media group");
        assert_eq!(group_key.as_deref(), Some("group-alpha"));
        assert_eq!(group_order, Some(10.5));

        set_asset_media_group(&conn, 1, None, None).expect("clear media group");
        let (group_key_cleared, group_order_cleared) =
            get_asset_media_group(&conn, 1).expect("get cleared media group");
        assert_eq!(group_key_cleared, None);
        assert_eq!(group_order_cleared, None);
    }

    #[test]
    fn blank_or_none_media_group_key_clears_media_group_order_across_setters() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "/media/a.jpg", "image", 1);

        set_asset_media_group(&conn, 1, Some("group-alpha"), Some(2.0)).expect("seed");
        set_asset_media_group(&conn, 1, Some("   "), Some(5.0)).expect("blank single");
        assert_eq!(get_asset_media_group(&conn, 1).expect("read"), (None, None));

        set_asset_media_group_with_revision(&mut conn, 1, Some("group-alpha"), Some(2.0))
            .expect("seed rev");
        set_asset_media_group_with_revision(&mut conn, 1, None, Some(5.0)).expect("none rev");
        assert_eq!(get_asset_media_group(&conn, 1).expect("read"), (None, None));

        set_assets_media_group_bulk(&mut conn, &[(1, Some(2.0))], Some("group-alpha"))
            .expect("seed bulk");
        set_assets_media_group_bulk(&mut conn, &[(1, Some(5.0))], Some("   ")).expect("blank bulk");
        assert_eq!(get_asset_media_group(&conn, 1).expect("read"), (None, None));

        set_assets_media_group_bulk(&mut conn, &[(1, Some(2.0))], Some("group-alpha"))
            .expect("seed selection");
        {
            let tx = conn.unchecked_transaction().expect("tx");
            super::set_selection_media_group_in_tx(&tx, &[1], Some("   "))
                .expect("blank selection");
            tx.commit().expect("commit");
        }
        assert_eq!(get_asset_media_group(&conn, 1).expect("read"), (None, None));
    }

    #[test]
    fn set_assets_media_group_bulk_updates_multiple_assets_in_order() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 3);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 2);
        insert_asset(&conn, "C:\\media\\c.jpg", "image", 1);
        set_asset_media_group(&conn, 1, Some("legacy"), Some(7.0)).expect("seed group");

        let (processed, updated) = set_assets_media_group_bulk(
            &mut conn,
            &[(2, Some(1.0)), (1, Some(2.0)), (999, Some(3.0))],
            Some("trip-2026"),
        )
        .expect("bulk set");

        assert_eq!(processed, vec![2, 1]);
        assert_eq!(updated, 2);

        let page = session_page(&conn, 0, 10, &[], &[], None, false).expect("list");
        let first = page
            .items
            .iter()
            .find(|asset| asset.id == 1)
            .expect("first asset");
        let second = page
            .items
            .iter()
            .find(|asset| asset.id == 2)
            .expect("second asset");
        let third = page
            .items
            .iter()
            .find(|asset| asset.id == 3)
            .expect("third asset");

        assert_eq!(first.media_group_key.as_deref(), Some("trip-2026"));
        assert_eq!(first.media_group_order, Some(2.0));
        assert_eq!(second.media_group_key.as_deref(), Some("trip-2026"));
        assert_eq!(second.media_group_order, Some(1.0));
        assert_eq!(third.media_group_key, None);
        assert_eq!(third.media_group_order, None);
    }

    #[test]
    fn set_assets_media_group_bulk_clears_keys_and_orders() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 2);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 1);
        set_asset_media_group(&conn, 1, Some("legacy-a"), Some(4.0)).expect("seed first group");
        set_asset_media_group(&conn, 2, Some("legacy-b"), Some(7.0)).expect("seed second group");

        let (processed, updated) =
            set_assets_media_group_bulk(&mut conn, &[(1, None), (2, None)], None)
                .expect("clear bulk groups");

        assert_eq!(processed, vec![1, 2]);
        assert_eq!(updated, 2);
        assert_eq!(
            get_asset_media_group(&conn, 1).expect("first group"),
            (None, None)
        );
        assert_eq!(
            get_asset_media_group(&conn, 2).expect("second group"),
            (None, None)
        );
    }

    #[test]
    fn list_assets_for_csv_export_includes_media_group_fields() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        set_asset_tags(&conn, 1, &["cat".to_string()]).expect("set tags");
        set_asset_favorite(&conn, 1, true).expect("set favorite");
        set_asset_media_group(&conn, 1, Some("group-alpha"), Some(7.25)).expect("set media group");

        let rows = list_assets_for_csv_export(&conn).expect("csv rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].media_group_key.as_deref(), Some("group-alpha"));
        assert_eq!(rows[0].media_group_order, Some(7.25));
    }

    #[test]
    fn list_assets_for_thumbnail_render_includes_gifs() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.gif", "gif", 1);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 2);

        let assets = list_assets_for_thumbnail_render(&conn).expect("thumbnail assets");
        let kinds = assets
            .into_iter()
            .map(|asset| asset.kind)
            .collect::<Vec<_>>();

        assert_eq!(kinds, vec!["gif".to_string(), "image".to_string()]);
    }

    #[test]
    fn thumbnail_failures_track_and_filter_by_asset_version() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 2);

        record_thumbnail_failure(&conn, 1, 1, Some("decode error")).expect("record fail a");
        record_thumbnail_failure(&conn, 1, 1, Some("decode error again"))
            .expect("record fail a again");
        record_thumbnail_failure(&conn, 2, 2, Some("missing source")).expect("record fail b");

        let failed_ids = list_failed_thumbnail_asset_ids(&conn).expect("failed ids");
        assert_eq!(failed_ids, vec![1, 2]);

        let failed_assets = list_failed_assets_for_thumbnail_render(&conn).expect("failed assets");
        assert_eq!(failed_assets.len(), 2);
        assert_eq!(failed_assets[0].id, 1);
        assert_eq!(failed_assets[1].id, 2);

        upsert_asset(
            &conn,
            &NewAsset {
                path: "C:\\media\\a.jpg".to_string(),
                kind: "image".to_string(),
                size_bytes: 1,
                modified_at: 99,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: None,
            },
        )
        .expect("upsert changed a");

        let failed_ids_after_change =
            list_failed_thumbnail_asset_ids(&conn).expect("failed ids after change");
        assert_eq!(failed_ids_after_change, vec![2]);

        clear_thumbnail_failure(&conn, 2).expect("clear fail b");
        let final_failed = list_failed_thumbnail_asset_ids(&conn).expect("final failed ids");
        assert!(final_failed.is_empty());
    }

    #[test]
    fn delete_by_prefix_removes_thumbnail_failures() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 10);
        insert_asset(&conn, "C:\\other\\b.jpg", "image", 11);

        record_thumbnail_failure(&conn, 1, 10, Some("broken a")).expect("record a");
        record_thumbnail_failure(&conn, 2, 11, Some("broken b")).expect("record b");

        let (_removed, _thumbs) =
            delete_assets_by_prefix_with_thumbs(&conn, "C:\\media").expect("delete media");

        let failed_ids = list_failed_thumbnail_asset_ids(&conn).expect("failed ids after delete");
        assert_eq!(failed_ids, vec![2]);
    }

    fn insert_scanned_asset(
        conn: &Connection,
        path: &str,
        size_bytes: i64,
        modified_at: i64,
        mtime_ns: i64,
        thumb_path: Option<&str>,
    ) {
        add_scan_root(conn, "C:\\media").expect("add scan root");
        upsert_scanned_asset(
            conn,
            &NewAsset {
                path: path.to_string(),
                kind: "image".to_string(),
                size_bytes,
                modified_at,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: thumb_path.map(str::to_string),
            },
            mtime_ns,
            "C:\\media",
            1,
        )
        .expect("insert scanned asset");
    }

    #[test]
    fn thumbnail_cas_applies_when_source_version_matches() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_scanned_asset(&conn, "C:\\media\\a.jpg", 100, 5, 5_000_000_000, None);

        let version = crate::thumbs::SourceVersion::new("C:\\media\\a.jpg", 100, 5_000_000_000);
        let outcome = update_asset_thumbnail_path_if_version_matches(
            &conn,
            1,
            Some("C:\\thumbs\\a.jpg"),
            &version,
        )
        .expect("cas apply");
        assert_eq!(outcome, ThumbnailCasOutcome::Applied);

        // Applying the same value again is still a successful no-op.
        let repeat = update_asset_thumbnail_path_if_version_matches(
            &conn,
            1,
            Some("C:\\thumbs\\a.jpg"),
            &version,
        )
        .expect("cas repeat");
        assert_eq!(repeat, ThumbnailCasOutcome::Applied);
    }

    #[test]
    fn thumbnail_cas_rejects_result_of_reindexed_version() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_scanned_asset(&conn, "C:\\media\\a.jpg", 100, 5, 5_000_000_000, None);

        // Render started for this snapshot...
        let stale_version =
            crate::thumbs::SourceVersion::new("C:\\media\\a.jpg", 100, 5_000_000_000);
        // ...but a scan re-indexed the file (same second, new nanosecond
        // fingerprint and size) before the render completed.
        insert_scanned_asset(&conn, "C:\\media\\a.jpg", 200, 5, 5_999_999_999, None);

        let outcome = update_asset_thumbnail_path_if_version_matches(
            &conn,
            1,
            Some("C:\\thumbs\\stale.jpg"),
            &stale_version,
        )
        .expect("cas stale");
        assert_eq!(outcome, ThumbnailCasOutcome::VersionMismatch);

        let stored: Option<String> = conn
            .query_row("SELECT thumb_path FROM assets WHERE id = 1", [], |row| {
                row.get(0)
            })
            .expect("read thumb path");
        assert_eq!(
            stored, None,
            "a stale-version result must never be published"
        );
    }

    #[test]
    fn thumbnail_batch_cas_reports_stale_ids_for_cleanup() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_scanned_asset(&conn, "C:\\media\\a.jpg", 10, 1, 1_000_000_000, None);
        insert_scanned_asset(&conn, "C:\\media\\b.jpg", 20, 2, 2_000_000_000, None);

        let fresh = crate::thumbs::SourceVersion::new("C:\\media\\a.jpg", 10, 1_000_000_000);
        let stale = crate::thumbs::SourceVersion::new("C:\\media\\b.jpg", 20, 9_999_999_999);
        let stale_ids = super::commit_thumbnail_results(
            &conn,
            &[
                ThumbnailWrite {
                    asset_id: 1,
                    version: fresh,
                    record_version: 1,
                    outcome: ThumbnailWriteOutcome::Ready("C:\\thumbs\\a.jpg".to_string()),
                },
                ThumbnailWrite {
                    asset_id: 2,
                    version: stale,
                    record_version: 1,
                    outcome: ThumbnailWriteOutcome::Ready("C:\\thumbs\\b-stale.jpg".to_string()),
                },
            ],
        )
        .expect("batch cas");

        assert_eq!(stale_ids, vec![2]);
    }

    #[test]
    fn rescan_clears_thumb_reference_when_precise_fingerprint_changes_within_same_second() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_scanned_asset(&conn, "C:\\media\\a.jpg", 10, 7, 7_000_000_001, None);
        update_asset_thumbnail_path_if_version_matches(
            &conn,
            1,
            Some("C:\\thumbs\\old.jpg"),
            &crate::thumbs::SourceVersion::new("C:\\media\\a.jpg", 10, 7_000_000_001),
        )
        .expect("store old thumb");

        // Same seconds-resolution modified_at, changed file contents.
        insert_scanned_asset(&conn, "C:\\media\\a.jpg", 30, 7, 7_500_000_000, None);

        let stored: Option<String> = conn
            .query_row("SELECT thumb_path FROM assets WHERE id = 1", [], |row| {
                row.get(0)
            })
            .expect("read thumb path");
        assert_eq!(
            stored, None,
            "same-second modification must release the stale thumbnail reference"
        );
    }

    #[test]
    fn delete_asset_by_id_returns_paths_and_removes_row() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a.jpg", "image", 1);
        conn.execute(
            "UPDATE assets SET thumb_path = ?1 WHERE id = ?2",
            params!["thumb-a.jpg", 1],
        )
        .expect("set thumb");

        let result = delete_asset_by_id_with_thumb(&conn, 1).expect("delete by id");
        assert_eq!(
            result,
            Some((
                "C:\\media\\a.jpg".to_string(),
                Some("thumb-a.jpg".to_string())
            ))
        );

        let page = session_page(&conn, 0, 10, &[], &[], None, false).expect("list after delete");
        assert!(page.items.is_empty());
    }

    #[test]
    fn delete_asset_by_id_returns_none_for_missing_asset() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        let result = delete_asset_by_id_with_thumb(&conn, 999).expect("delete missing");
        assert!(result.is_none());
    }

    #[test]
    fn duplicate_file_name_queries_return_expected_groups() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\a\\same.jpg", "image", 10);
        insert_asset(&conn, "C:\\media\\b\\same.jpg", "image", 20);
        insert_asset(&conn, "C:\\media\\c\\other.jpg", "image", 30);

        let groups = list_duplicate_file_name_counts(&conn).expect("duplicate groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].file_name_key, "same.jpg");
        assert_eq!(groups[0].asset_count, 2);

        let assets =
            list_duplicate_assets_by_file_name_key(&conn, "same.jpg").expect("duplicate assets");
        assert_eq!(assets.len(), 2);
        assert_eq!(assets[0].path, "C:\\media\\b\\same.jpg");
        assert_eq!(assets[1].path, "C:\\media\\a\\same.jpg");
    }

    #[test]
    fn duplicate_queries_use_covering_index_after_analyze_and_pick_min_display_name() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        // Mixed-case duplicates: ASCII 'P' (0x50) < 'p' (0x70), even when lowercase is newer.
        insert_asset(&conn, "/media/a/Photo.jpg", "image", 10);
        insert_asset(&conn, "/media/b/photo.jpg", "image", 20);
        for i in 0..100 {
            insert_asset(&conn, &format!("/media/u/unique_{i}.jpg"), "image", 100 + i);
        }
        conn.execute_batch("ANALYZE;").expect("analyze");

        for (label, sql) in [
            ("counts", super::queries::DUPLICATE_FILE_NAME_COUNTS_SQL),
            ("groups", super::queries::DUPLICATE_GROUPS_SQL),
        ] {
            let mut stmt = conn
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .expect("explain");
            let plan = stmt
                .query_map([], |row| row.get::<_, String>(3))
                .expect("plan")
                .map(|r| r.expect("row"))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                plan.contains("COVERING INDEX idx_assets_file_name_key"),
                "{label} must scan idx_assets_file_name_key as a covering index:\n{plan}"
            );
        }

        let counts = list_duplicate_file_name_counts(&conn).expect("counts");
        assert_eq!(counts.len(), 1);
        assert_eq!(counts[0].file_name_key, "photo.jpg");
        assert_eq!(counts[0].file_name_display, "Photo.jpg");
        assert_eq!(counts[0].asset_count, 2);

        let groups = super::list_duplicate_groups(&conn).expect("groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].file_name, "Photo.jpg");
        assert_eq!(groups[0].assets.len(), 2);
    }

    #[test]
    fn rename_asset_file_updates_path_and_clears_thumbnail_reference() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");

        insert_asset(&conn, "C:\\media\\same.jpg", "image", 1);
        conn.execute(
            "UPDATE assets SET thumb_path = ?1 WHERE id = ?2",
            params!["thumb-same.jpg", 1],
        )
        .expect("set thumb");

        let result = rename_asset_file_by_id(&conn, 1, "C:\\media\\renamed.jpg", "renamed.jpg")
            .expect("rename in db");
        assert_eq!(
            result,
            Some((
                "C:\\media\\same.jpg".to_string(),
                Some("thumb-same.jpg".to_string())
            ))
        );

        let updated = get_asset_path_and_thumb_by_id(&conn, 1)
            .expect("query asset")
            .expect("asset exists");
        assert_eq!(updated.0, "C:\\media\\renamed.jpg");
        assert_eq!(updated.1, None);

        let file_name: String = conn
            .query_row("SELECT file_name FROM assets WHERE id = 1", [], |row| {
                row.get(0)
            })
            .expect("file name");
        assert_eq!(file_name, "renamed.jpg");
    }

    #[test]
    fn try_list_ordered_asset_ids_supports_cooperative_cancellation() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("init schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 30);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 20);
        insert_asset(&conn, "C:\\media\\c.jpg", "image", 10);

        let cancelled =
            try_list_ordered_asset_ids_with_meta(&conn, &[], &[], None, false, None, || true)
                .expect("cancelled build");
        assert_eq!(cancelled, None);

        let completed =
            try_list_ordered_asset_ids_with_meta(&conn, &[], &[], None, false, None, || false)
                .expect("completed build");
        assert_eq!(
            completed.map(|ordered| ordered.ids).as_deref(),
            Some(&[1_i64, 2_i64, 3_i64][..])
        );
    }

    #[test]
    fn bulk_favorite_toggle_handles_mixed_selection_missing_ids_and_revision() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "/tmp/a.png", "image", 1);
        insert_asset(&conn, "/tmp/b.png", "image", 2);
        insert_asset(&conn, "/tmp/c.png", "image", 3);
        set_asset_favorite(&conn, 2, true).expect("favorite");
        let revision = current_library_revision(&conn).expect("revision");
        let result = super::toggle_assets_favorite_bulk(&mut conn, &[1, 2, 2, 999, 0, -1])
            .expect("toggle mixed");
        assert_eq!(result.processed_asset_ids, vec![1, 2]);
        assert!(result.is_favorite);
        assert_eq!(result.revision, revision + 1);
        assert!(
            super::get_asset_details(&conn, 1)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );
        assert!(
            super::get_asset_details(&conn, 2)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );
        assert!(
            !super::get_asset_details(&conn, 3)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );
        let serialized = serde_json::to_value(&result).expect("serialize IPC result");
        assert_eq!(
            serialized,
            serde_json::json!({
                "processed_asset_ids": [1, 2], "is_favorite": true, "revision": revision + 1
            })
        );
        let result =
            super::toggle_assets_favorite_bulk(&mut conn, &[1, 2, 999]).expect("toggle all");
        assert!(!result.is_favorite);
        assert_eq!(result.revision, revision + 2);
        assert!(
            !super::get_asset_details(&conn, 1)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );
        assert!(
            !super::get_asset_details(&conn, 2)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );
        let result = super::toggle_assets_favorite_bulk(&mut conn, &[1]).expect("toggle single");
        assert!(result.is_favorite);
        assert_eq!(result.revision, revision + 3);
        for ids in [&[][..], &[999][..]] {
            let result = super::toggle_assets_favorite_bulk(&mut conn, ids).expect("empty");
            assert!(result.processed_asset_ids.is_empty());
            assert_eq!(result.revision, revision + 3);
        }
    }

    #[test]
    fn selection_favorite_toggle_matches_bulk_for_contiguous_sparse_and_edge_inputs() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        for i in 1..=520i64 {
            insert_asset(&conn, &format!("/tmp/f_{i:04}.png"), "image", i);
        }
        // Pre-favorite one element in a contiguous run and one in a sparse set.
        set_asset_favorite(&conn, 5, true).expect("favorite");
        set_asset_favorite(&conn, 102, true).expect("favorite");
        let rev0 = current_library_revision(&conn).expect("revision");

        // Mix a contiguous run (1..=12), sparse odd/even IDs spanning > 500 elements
        // (100, 102, ..., 520), duplicates, missing IDs, and non-positive IDs.
        let mut ids: Vec<i64> = (1..=12).collect();
        ids.extend((100..=520).step_by(2));
        ids.extend([12, 100, 0, -5, 9999]);
        let expected_existing = 12 + ((520 - 100) / 2 + 1);

        let (processed, updated, is_favorite, rev1) = {
            let tx = conn.unchecked_transaction().expect("tx");
            let out = super::toggle_selection_favorite_in_tx(&tx, &ids).expect("toggle on");
            tx.commit().expect("commit");
            out
        };
        assert_eq!(processed, expected_existing);
        assert_eq!(updated, expected_existing - 2);
        assert!(is_favorite);
        assert_eq!(rev1, rev0 + 1);
        for id in (1..=12).chain((100..=520).step_by(2)) {
            assert!(
                super::get_asset_details(&conn, id)
                    .unwrap()
                    .unwrap()
                    .summary
                    .is_favorite,
                "asset {id} should be favorited"
            );
        }
        // Untouched neighbor stays unfavorited.
        assert!(
            !super::get_asset_details(&conn, 13)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );
        assert!(
            !super::get_asset_details(&conn, 101)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );

        // Second toggle over the same set clears all selected favorites.
        let (processed, updated, is_favorite, rev2) = {
            let tx = conn.unchecked_transaction().expect("tx");
            let out = super::toggle_selection_favorite_in_tx(&tx, &ids).expect("toggle off");
            tx.commit().expect("commit");
            out
        };
        assert_eq!(processed, expected_existing);
        assert_eq!(updated, expected_existing);
        assert!(!is_favorite);
        assert_eq!(rev2, rev1 + 1);
        for id in (1..=12).chain((100..=520).step_by(2)) {
            assert!(
                !super::get_asset_details(&conn, id)
                    .unwrap()
                    .unwrap()
                    .summary
                    .is_favorite,
                "asset {id} should be unfavorited"
            );
        }

        // Empty or missing-only selections are no-ops without bumping revision.
        for empty in [&[][..], &[0, -2, 9999][..]] {
            let tx = conn.unchecked_transaction().expect("tx");
            let (count, updated_count, fav, rev) =
                super::toggle_selection_favorite_in_tx(&tx, empty).expect("noop");
            tx.commit().expect("commit");
            assert_eq!(count, 0);
            assert_eq!(updated_count, 0);
            assert!(!fav);
            assert_eq!(rev, rev2);
        }
    }

    #[test]
    fn csv_import_batches_delta_merges_tags_skips_noop_and_splits_legacy_feff() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "/tmp/delta.png", "image", 1);
        insert_asset(&conn, "/tmp/legacy.png", "image", 2);
        // Seed asset 1 with an existing tag and asset 2 with a legacy U+FEFF compound tag.
        super::set_asset_tags(&conn, 1, &["alpha".to_string()]).expect("seed tag");
        conn.execute("INSERT INTO tags(name) VALUES (?1)", ["one\u{FEFF}two"])
            .expect("legacy tag");
        let legacy_tag_id: i64 = conn
            .query_row(
                "SELECT id FROM tags WHERE name = ?1",
                ["one\u{FEFF}two"],
                |r| r.get(0),
            )
            .expect("legacy tag id");
        conn.execute(
            "INSERT INTO asset_tags(asset_id, tag_id) VALUES (2, ?1)",
            [legacy_tag_id],
        )
        .expect("assign legacy");
        conn.execute("UPDATE assets SET tag_count = 1 WHERE id = 2", [])
            .expect("tag_count");

        let rev_before = current_library_revision(&conn).expect("rev");
        let summary = super::import_csv_records(
            &mut conn,
            &[
                super::CsvImportRecord {
                    file_name_key: "delta.png".to_string(),
                    tags: vec![
                        "alpha".to_string(),
                        "beta".to_string(),
                        "beta".to_string(),
                        "gamma".to_string(),
                    ],
                    favorite: Some(true),
                    media_group_key: Some(Some("set-a".to_string())),
                    media_group_order: Some(Some(1.0)),
                },
                super::CsvImportRecord {
                    file_name_key: "legacy.png".to_string(),
                    tags: vec!["three".to_string()],
                    favorite: None,
                    media_group_key: None,
                    media_group_order: None,
                },
            ],
        )
        .expect("import");
        assert_eq!(summary.assets_matched, 2);
        assert_eq!(summary.assets_updated, 2);
        assert_eq!(
            current_library_revision(&conn).expect("rev"),
            rev_before + 1
        );

        let d1 = super::get_asset_details(&conn, 1).unwrap().unwrap();
        assert_eq!(d1.tags, vec!["alpha", "beta", "gamma"]);
        let tc1: i64 = conn
            .query_row("SELECT tag_count FROM assets WHERE id = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(tc1, 3);
        assert!(d1.summary.is_favorite);
        assert_eq!(d1.summary.media_group_key.as_deref(), Some("set-a"));

        let d2 = super::get_asset_details(&conn, 2).unwrap().unwrap();
        assert_eq!(d2.tags, vec!["one", "three", "two"]);
        let tc2: i64 = conn
            .query_row("SELECT tag_count FROM assets WHERE id = 2", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(tc2, 3);

        // Re-importing the exact same state for asset 1 is a no-op and does not bump revision.
        let rev_mid = current_library_revision(&conn).expect("rev");
        let noop = super::import_csv_records(
            &mut conn,
            &[super::CsvImportRecord {
                file_name_key: "delta.png".to_string(),
                tags: vec!["alpha".to_string(), "gamma".to_string()],
                favorite: Some(true),
                media_group_key: Some(Some("set-a".to_string())),
                media_group_order: Some(Some(1.0)),
            }],
        )
        .expect("noop import");
        assert_eq!(noop.assets_matched, 1);
        assert_eq!(noop.assets_updated, 0);
        assert_eq!(current_library_revision(&conn).expect("rev"), rev_mid);
    }

    #[test]
    fn bulk_favorite_toggle_rolls_back_rows_and_revision_on_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut conn = super::open_connection(&dir.path().join("media.db")).expect("db");
        init_schema(&conn).expect("schema");
        insert_asset(&conn, "/tmp/a.png", "image", 1);
        insert_asset(&conn, "/tmp/b.png", "image", 2);
        let revision = current_library_revision(&conn).expect("revision");
        conn.execute_batch(
            "CREATE TRIGGER reject_second_favorite BEFORE UPDATE OF is_favorite ON assets
            WHEN NEW.id = 2 BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
        )
        .expect("trigger");
        assert!(super::toggle_assets_favorite_bulk(&mut conn, &[1, 2]).is_err());
        assert!(
            !super::get_asset_details(&conn, 1)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );
        assert!(
            !super::get_asset_details(&conn, 2)
                .unwrap()
                .unwrap()
                .summary
                .is_favorite
        );
        assert_eq!(current_library_revision(&conn).unwrap(), revision);
    }

    #[test]
    fn favorite_and_group_mutations_bump_revision_in_the_same_transaction() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("init schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 10);

        let baseline = current_library_revision(&conn).expect("baseline revision");

        set_asset_favorite_with_revision(&mut conn, 1, true).expect("favorite");
        let after_favorite = current_library_revision(&conn).expect("revision after favorite");
        assert_eq!(after_favorite, baseline + 1);
        assert_eq!(
            session_page_with_meta(&conn, 0, 50, &[], &[], None, true, None)
                .expect("favorites page")
                .total,
            1
        );

        set_asset_media_group_with_revision(&mut conn, 1, Some("trip"), Some(1.0)).expect("group");
        let after_group = current_library_revision(&conn).expect("revision after group");
        assert_eq!(after_group, baseline + 2);
    }

    #[test]
    fn bulk_media_group_bumps_revision_only_when_rows_change_in_one_transaction() {
        let mut conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("init schema");
        insert_asset(&conn, "C:\\media\\a.jpg", "image", 10);
        insert_asset(&conn, "C:\\media\\b.jpg", "image", 9);

        let baseline = current_library_revision(&conn).expect("baseline revision");

        let (processed, updated) =
            set_assets_media_group_bulk(&mut conn, &[(999, Some(1.0))], Some("trip"))
                .expect("bulk with only missing ids");
        assert_eq!((processed, updated), (vec![], 0));
        assert_eq!(
            current_library_revision(&conn).expect("noop revision"),
            baseline
        );

        let (processed, updated) =
            set_assets_media_group_bulk(&mut conn, &[(1, Some(1.0)), (2, Some(2.0))], Some("trip"))
                .expect("bulk change");
        assert_eq!((processed, updated), (vec![1, 2], 2));
        assert_eq!(
            current_library_revision(&conn).expect("bumped revision"),
            baseline + 1
        );
    }

    #[test]
    fn tag_impacts_use_actual_sets_and_bulk_unions() {
        use crate::models::TagQueryImpact;
        let mut conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        for id in 1..=3 {
            insert_asset(&conn, &format!("/library/{id}.png"), "image", id);
        }
        let first = set_asset_tags_with_revision(
            &mut conn,
            1,
            &[" CAT ".into(), "dog".into(), "cat".into()],
        )
        .unwrap();
        assert_eq!(
            first.query_impact,
            TagQueryImpact::Tags {
                changed_tags: vec!["cat".into(), "dog".into()],
                tag_count_changed: true
            }
        );
        let noop =
            set_asset_tags_with_revision(&mut conn, 1, &["DOG".into(), "cat".into()]).unwrap();
        assert_eq!(noop.query_impact, TagQueryImpact::None);
        assert_eq!(noop.revision, first.revision);
        let replacement =
            set_asset_tags_with_revision(&mut conn, 1, &["cat".into(), "żółć|%_:'新".into()])
                .unwrap();
        assert_eq!(
            replacement.query_impact,
            TagQueryImpact::Tags {
                changed_tags: vec!["dog".into(), "żółć|%_:'新".into()],
                tag_count_changed: false
            }
        );
        set_asset_tags_with_revision(&mut conn, 2, &["cat".into()]).unwrap();
        let (results, _, impact, _) =
            merge_asset_tags_bulk_with_revision(&mut conn, &[1, 2, 999], &["żółć|%_:'新".into()])
                .unwrap();
        assert!(!results[0].changed);
        assert!(results[1].changed);
        assert_eq!(
            impact,
            TagQueryImpact::Tags {
                changed_tags: vec!["żółć|%_:'新".into()],
                tag_count_changed: true
            }
        );
        conn.execute("UPDATE assets SET tag_count = 99 WHERE id = 2", [])
            .unwrap();
        let (_, _, impact, _) =
            merge_asset_tags_bulk_with_revision(&mut conn, &[1, 2], &["cat".into()]).unwrap();
        assert_eq!(impact, TagQueryImpact::All);
        for (impact, value) in [
            (TagQueryImpact::None, serde_json::json!({"type":"none"})),
            (TagQueryImpact::All, serde_json::json!({"type":"all"})),
            (
                TagQueryImpact::Tags {
                    changed_tags: vec!["cat".into()],
                    tag_count_changed: false,
                },
                serde_json::json!({"type":"tags","changed_tags":["cat"],"tag_count_changed":false}),
            ),
        ] {
            assert_eq!(serde_json::to_value(impact).unwrap(), value);
        }
    }

    #[test]
    fn marker_write_failure_rolls_back_metadata_and_global_revision() {
        for operation in [
            "single_tag",
            "bulk_tag",
            "favorite",
            "bulk_favorite",
            "general",
        ] {
            let mut conn = Connection::open_in_memory().unwrap();
            init_schema(&conn).unwrap();
            insert_asset(&conn, "/library/1.png", "image", 1);
            let revision = current_library_revision(&conn).unwrap();
            conn.execute_batch(
                "CREATE TRIGGER reject_marker BEFORE INSERT ON library_metadata
                WHEN substr(NEW.key, 1, 15) = 'query_revision:'
                BEGIN SELECT RAISE(ABORT, 'marker failure'); END;",
            )
            .unwrap();
            let failed = match operation {
                "single_tag" => {
                    set_asset_tags_with_revision(&mut conn, 1, &["cat".into()]).is_err()
                }
                "bulk_tag" => {
                    merge_asset_tags_bulk_with_revision(&mut conn, &[1], &["cat".into()]).is_err()
                }
                "favorite" => set_asset_favorite_with_revision(&mut conn, 1, true).is_err(),
                "bulk_favorite" => super::toggle_assets_favorite_bulk(&mut conn, &[1]).is_err(),
                _ => super::bump_library_revision(&conn).is_err(),
            };
            assert!(failed, "{operation}");
            assert_eq!(current_library_revision(&conn).unwrap(), revision);
            let detail = super::get_asset_details(&conn, 1).unwrap().unwrap();
            assert!(!detail.summary.is_favorite);
            assert!(detail.tags.is_empty());
            assert_eq!(
                super::query_dependency_revision(
                    &conn,
                    &[
                        "general".into(),
                        "favorites".into(),
                        "tag_count".into(),
                        "tag:cat".into()
                    ]
                )
                .unwrap(),
                revision
            );
        }
    }

    #[test]
    fn initialization_rebuilds_only_dependency_namespace_and_batches_exact_keys() {
        let mut conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        insert_asset(&conn, "/library/1.png", "image", 1);
        set_asset_tags_with_revision(&mut conn, 1, &["cat".into()]).unwrap();
        conn.execute(
            "INSERT INTO library_metadata(key, value) VALUES ('extension', 77)",
            [],
        )
        .unwrap();
        for absent in [true, false] {
            conn.execute(
                "DELETE FROM library_metadata WHERE substr(key,1,15) = 'query_revision:'",
                [],
            )
            .unwrap();
            if !absent {
                conn.execute_batch("INSERT INTO library_metadata VALUES ('query_revision:general', 9999), ('query_revision:obsolete', 9999), ('query_revision:tag:cat', 9999)").unwrap();
            }
            for _ in 0..2 {
                init_schema(&conn).unwrap();
                let revision = current_library_revision(&conn).unwrap();
                let mut stmt = conn.prepare("SELECT key,value FROM library_metadata WHERE substr(key,1,15) = 'query_revision:' ORDER BY key").unwrap();
                let markers = stmt
                    .query_map([], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                    })
                    .unwrap()
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap();
                assert_eq!(
                    markers,
                    vec![
                        ("query_revision:favorites".into(), revision),
                        ("query_revision:general".into(), revision),
                        ("query_revision:tag_count".into(), revision)
                    ]
                );
                assert_eq!(
                    conn.query_row(
                        "SELECT value FROM library_metadata WHERE key='extension'",
                        [],
                        |row| row.get::<_, i64>(0)
                    )
                    .unwrap(),
                    77
                );
                assert_eq!(
                    super::get_asset_details(&conn, 1).unwrap().unwrap().tags,
                    vec!["cat"]
                );
            }
        }
        let names = (0..1200)
            .map(|n| format!("tag:tag-{n}"))
            .collect::<Vec<_>>();
        conn.execute(
            "INSERT INTO library_metadata VALUES ('query_revision:tag:tag-1199', 123)",
            [],
        )
        .unwrap();
        assert_eq!(
            super::query_dependency_revision(&conn, &names).unwrap(),
            123
        );
        conn.execute("INSERT INTO library_metadata VALUES ('query_revision:tag:a_b', 222), ('query_revision:tag:axb', 333)", []).unwrap();
        assert_eq!(
            super::query_dependency_revision(&conn, &["tag:a_b".into()]).unwrap(),
            222
        );
        assert_eq!(
            super::query_dependency_revision(&conn, &["tag:%".into()]).unwrap(),
            0
        );
    }

    #[test]
    fn file_mutation_commit_survives_a_writer_committing_between_its_statements() {
        use std::sync::atomic::Ordering;

        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("media.db");
        let mut conn = super::open_connection(&db_path).expect("open db");
        init_schema(&conn).expect("schema");
        add_scan_root(&conn, "/media").expect("root");
        upsert_scanned_asset(
            &conn,
            &NewAsset {
                path: "/media/before.jpg".into(),
                kind: "image".into(),
                size_bytes: 1,
                modified_at: 1,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: None,
            },
            1,
            "/media",
            1,
        )
        .expect("asset");
        let asset = super::get_file_mutation_asset(&conn, 1)
            .expect("asset query")
            .expect("indexed asset");

        // A rename reads before it writes. A deferred transaction would take its read snapshot
        // there, and a commit by the other connection would then refuse the upgrade to a write
        // (SQLITE_BUSY_SNAPSHOT) instead of waiting.
        let bumps =
            super::test_support::commit_revision_bump_before_every_statement(&mut conn, &db_path);
        let revision = super::apply_file_mutations(
            &conn,
            "rename-op",
            &[super::DbFileMutation::Rename {
                asset_id: asset.id,
                expected_path: &asset.path,
                expected_record_version: asset.record_version,
                new_path: "/media/after.jpg",
                new_file_name: "after.jpg",
            }],
        )
        .expect("a concurrent commit must not fail the file-mutation transaction");
        conn.authorizer(
            None::<fn(rusqlite::hooks::AuthContext<'_>) -> rusqlite::hooks::Authorization>,
        )
        .expect("remove concurrent writer");

        assert!(bumps.committed.load(Ordering::SeqCst) > 0);
        assert!(
            bumps.locked_out.load(Ordering::SeqCst) > 0,
            "the transaction must hold the write lock from its first statement"
        );
        let renamed = super::get_file_mutation_asset(&conn, 1)
            .expect("asset query")
            .expect("renamed asset");
        assert_eq!(renamed.path, "/media/after.jpg");
        assert_eq!(renamed.record_version, asset.record_version + 1);
        assert_eq!(current_library_revision(&conn).expect("revision"), revision);
    }

    #[test]
    fn a_failed_revision_bump_rolls_back_the_file_mutation_and_its_journal_flag() {
        for rename in [false, true] {
            let conn = Connection::open_in_memory().expect("db");
            init_schema(&conn).expect("schema");
            add_scan_root(&conn, "/media").expect("root");
            insert_asset(&conn, "/media/before.jpg", "image", 1);
            let asset = super::get_file_mutation_asset(&conn, 1)
                .expect("asset query")
                .expect("indexed asset");
            super::insert_pending_file_operations(
                &conn,
                &[super::PendingFileOperation {
                    operation_id: "op-1".into(),
                    asset_id: asset.id,
                    action: if rename { "rename" } else { "delete" }.into(),
                    original_path: asset.path.clone(),
                    staging_path: "/media/.mediatagger-before.pending".into(),
                    final_path: rename.then(|| "/media/after.jpg".into()),
                    committed: false,
                }],
            )
            .expect("journal");
            let revision = current_library_revision(&conn).expect("revision");
            conn.execute_batch(
                "CREATE TEMP TRIGGER fail_revision BEFORE UPDATE ON library_metadata
                 WHEN OLD.key = 'revision'
                 BEGIN SELECT RAISE(ABORT, 'injected revision failure'); END;",
            )
            .expect("trigger");

            let mutation = if rename {
                super::DbFileMutation::Rename {
                    asset_id: asset.id,
                    expected_path: &asset.path,
                    expected_record_version: asset.record_version,
                    new_path: "/media/after.jpg",
                    new_file_name: "after.jpg",
                }
            } else {
                super::DbFileMutation::Delete {
                    asset_id: asset.id,
                    expected_path: &asset.path,
                    expected_record_version: asset.record_version,
                }
            };
            assert!(
                super::apply_file_mutations(&conn, "op-1", &[mutation]).is_err(),
                "rename={rename}"
            );

            let kept = super::get_file_mutation_asset(&conn, 1)
                .expect("asset query")
                .expect("the row survives a failed commit");
            assert_eq!(kept.path, asset.path, "rename={rename}");
            assert_eq!(kept.record_version, asset.record_version, "rename={rename}");
            let journal = super::list_pending_file_operations(&conn).expect("journal");
            assert_eq!(journal.len(), 1, "rename={rename}");
            assert!(!journal[0].committed, "rename={rename}");
            assert_eq!(current_library_revision(&conn).expect("revision"), revision);
        }
    }

    #[test]
    fn a_failed_revision_bump_keeps_a_removed_root_its_mappings_and_assets() {
        let conn = Connection::open_in_memory().expect("db");
        init_schema(&conn).expect("schema");
        add_scan_root(&conn, "/media").expect("root");
        upsert_scanned_asset(
            &conn,
            &NewAsset {
                path: "/media/only.jpg".into(),
                kind: "image".into(),
                size_bytes: 1,
                modified_at: 1,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: None,
            },
            1,
            "/media",
            1,
        )
        .expect("asset");
        let revision = current_library_revision(&conn).expect("revision");
        conn.execute_batch(
            "CREATE TEMP TRIGGER fail_revision BEFORE UPDATE ON library_metadata
             WHEN OLD.key = 'revision'
             BEGIN SELECT RAISE(ABORT, 'injected revision failure'); END;",
        )
        .expect("trigger");

        assert!(super::remove_scan_root_and_orphan_assets(&conn, "/media").is_err());

        assert_eq!(
            super::list_scan_roots(&conn).expect("roots"),
            vec!["/media"]
        );
        let mappings: i64 = conn
            .query_row("SELECT COUNT(*) FROM asset_scan_roots", [], |row| {
                row.get(0)
            })
            .expect("mappings");
        assert_eq!(mappings, 1);
        assert!(super::get_file_mutation_asset(&conn, 1)
            .expect("asset query")
            .is_some());
        assert_eq!(current_library_revision(&conn).expect("revision"), revision);
    }

    /// A library for the ranged group write: ties and a zero in `modified_at`,
    /// a target group `Trip` with members inside and outside the selection
    /// (one already at the order the selection gives it), a group `Beach`
    /// entirely inside it, a group `Hike` split by it, a differently cased
    /// `trip` bucket, a blank key with an order, and an ungrouped row that
    /// kept an order. Statistics exist, so a rebuild has to put them back.
    fn ranged_group_fixture(conn: &Connection) {
        init_schema(conn).expect("schema");
        conn.execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 40)
             INSERT INTO assets(id, path, file_name, file_name_key, kind, size_bytes,
               modified_at, fingerprint_mtime_ns)
             SELECT i, '/media/' || i || '.jpg', i || '.jpg', i || '.jpg', 'image', 1,
               CASE WHEN i = 13 THEN 0 ELSE 1000 + (i * 7) % 23 END, 0 FROM n;",
        )
        .expect("assets");
        for (key, members) in [
            ("Trip", &[(3, 2.0), (21, 1.0), (30, 5.0), (31, 4.0)][..]),
            ("Beach", &[(4, 1.0), (5, 2.0)][..]),
            ("Hike", &[(6, 1.0), (7, 2.0), (8, 3.0), (33, 4.0)][..]),
            ("trip", &[(9, 1.0), (34, 2.0)][..]),
            ("  ", &[(10, 6.0)][..]),
        ] {
            for &(id, order) in members {
                set_asset_media_group(conn, id, Some(key), Some(order)).expect("seed group");
            }
        }
        set_asset_media_group(conn, 11, None, Some(3.0)).expect("order without key");
        conn.execute_batch("ANALYZE;").expect("statistics");
        assert_eq!(count_inconsistent_sort_keys(conn).expect("keys"), 0);
    }

    /// Every stored group and ordering field with its SQLite type, the index
    /// definitions, the statistics and the revision: all a group write may
    /// change.
    fn group_write_state(conn: &Connection) -> (Vec<String>, Vec<String>, Vec<String>, i64) {
        let collect = |sql: &str| -> Vec<String> {
            conn.prepare(sql)
                .expect("prepare")
                .query_map([], |row| row.get::<_, String>(0))
                .expect("query")
                .collect::<Result<_, _>>()
                .expect("rows")
        };
        (
            collect(
                "SELECT id || '|' || quote(media_group_key) || '|' || quote(media_group_order)
                   || '|' || quote(media_group_key_normalized) || '|' || quote(sort_bucket_time)
                   || '|' || quote(sort_bucket_id) || '|' || quote(sort_group_null_order)
                 FROM assets ORDER BY id",
            ),
            collect(
                "SELECT name || ': ' || sql FROM sqlite_schema
                 WHERE type = 'index' AND sql IS NOT NULL ORDER BY name",
            ),
            collect("SELECT tbl || '/' || idx || '=' || stat FROM sqlite_stat1 ORDER BY tbl, idx"),
            current_library_revision(conn).expect("revision"),
        )
    }

    #[test]
    fn ranged_group_write_matches_the_per_asset_path_with_and_without_an_index_rebuild() {
        let mut reference = Connection::open_in_memory().expect("db");
        ranged_group_fixture(&reference);
        let mut set_based: Vec<(bool, Connection)> = [false, true]
            .into_iter()
            .map(|rebuild| {
                let conn = Connection::open_in_memory().expect("db");
                ranged_group_fixture(&conn);
                (rebuild, conn)
            })
            .collect();
        // Selection order is not ID order; 999 and 998 are missing, so the
        // later orders have gaps. Asset 21 already has the order 1 it gets.
        let selection: Vec<i64> = vec![21, 999, 3, 4, 5, 6, 7, 10, 11, 998, 12, 13, 9, 40, 1];
        let steps: [(&[i64], Option<&str>); 9] = [
            (&selection, Some("Trip")),
            (&selection, Some("Trip")),
            (&selection[3..9], Some("Hike")),
            (&[34, 33, 2], Some("trip")),
            (&selection, None),
            (&selection, None),
            (&[30, 31, 999, 32], Some("  ")),
            (&[999, 998], Some("Trip")),
            (&[], Some("Trip")),
        ];
        for (step, (ids, key)) in steps.into_iter().enumerate() {
            let before = current_library_revision(&reference).expect("revision");
            let updates: Vec<(i64, Option<f64>)> = ids
                .iter()
                .enumerate()
                .map(|(index, id)| (*id, key.map(|_| (index + 1) as f64)))
                .collect();
            let tx = reference
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .expect("tx");
            let (processed, updated) =
                super::set_assets_media_group_bulk_in_tx(&tx, &updates, key).expect("reference");
            tx.commit().expect("commit");
            let expected = group_write_state(&reference);
            assert_eq!(
                expected.3 - before,
                i64::from(updated > 0),
                "step {step}: one bump, only for a change"
            );
            assert_eq!(count_inconsistent_sort_keys(&reference).expect("keys"), 0);

            for (rebuild, conn) in &mut set_based {
                let tx = conn
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                    .expect("tx");
                let counts = super::set_selection_media_group_with(&tx, ids, key, Some(*rebuild))
                    .expect("set-based");
                tx.commit().expect("commit");
                assert_eq!(
                    counts,
                    (processed.len(), updated),
                    "step {step} rebuild={rebuild}: counts"
                );
                assert_eq!(
                    group_write_state(conn),
                    expected,
                    "step {step} rebuild={rebuild}: rows, indexes, statistics, revision"
                );
                assert_eq!(count_inconsistent_sort_keys(conn).expect("keys"), 0);
                let integrity: String = conn
                    .query_row("PRAGMA integrity_check", [], |row| row.get(0))
                    .expect("integrity");
                assert_eq!(integrity, "ok");
                let staged: i64 = conn
                    .query_row("SELECT COUNT(*) FROM temp.selection_group_ids", [], |row| {
                        row.get(0)
                    })
                    .unwrap_or(0);
                assert_eq!(staged, 0, "step {step}: nothing stays staged");
            }
        }
        // The rebuilt indexes serve the gallery order and group lookups again.
        let (_, conn) = &set_based[1];
        let plan: String = conn
            .query_row(
                "EXPLAIN QUERY PLAN SELECT id FROM assets ORDER BY sort_bucket_time DESC,
                   sort_bucket_id DESC, sort_group_null_order ASC, media_group_order ASC,
                   modified_at DESC, id DESC",
                [],
                |row| row.get(3),
            )
            .expect("plan");
        assert!(plan.contains("idx_assets_sort_key"), "{plan}");
    }

    #[test]
    fn a_rebuilding_group_write_holds_the_write_lock_from_its_first_statement() {
        use std::sync::atomic::Ordering;

        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("media.db");
        let mut conn = super::open_connection(&db_path).expect("open db");
        ranged_group_fixture(&conn);
        let before = current_library_revision(&conn).expect("revision");
        let ids: Vec<i64> = (1..=40).rev().collect();

        let bumps =
            super::test_support::commit_revision_bump_before_every_statement(&mut conn, &db_path);
        let counts = super::retry_immediate_transaction(&mut conn, |tx| {
            super::set_selection_media_group_with(tx, &ids, Some("All"), Some(true))
        })
        .expect("group write");
        conn.authorizer(
            None::<fn(rusqlite::hooks::AuthContext<'_>) -> rusqlite::hooks::Authorization>,
        )
        .expect("remove concurrent writer");

        assert_eq!(counts, (40, 40));
        let committed = bumps.committed.load(Ordering::SeqCst);
        assert!(
            bumps.locked_out.load(Ordering::SeqCst) > 0,
            "the transaction must hold the write lock from its first statement"
        );
        // Only the bump before BEGIN lands; the write adds exactly one.
        assert_eq!(committed, 1);
        assert_eq!(
            current_library_revision(&conn).expect("revision"),
            before + committed as i64 + 1
        );
        assert_eq!(count_inconsistent_sort_keys(&conn).expect("keys"), 0);
    }
}
