#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct ScanRoot {
    pub path: String,
    pub auto_scan_on_startup: bool,
}

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssetSummary {
    pub id: i64,
    pub file_name: String,
    pub preview_path: Option<String>,
    pub kind: String,
    pub modified_at: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_ms: Option<i64>,
    /// Short token of the source version; the `v` parameter of `thumb://` URLs.
    pub thumb_version: String,
    pub is_favorite: bool,
    pub media_group_key: Option<String>,
    pub media_group_order: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetDetails {
    #[serde(flatten)]
    pub summary: AssetSummary,
    pub path: String,
    pub size_bytes: i64,
    pub thumb_path: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum StartAssetQueryResult {
    Ready {
        session_id: u64,
        revision: i64,
        total: usize,
        offset: usize,
        items: Vec<AssetSummary>,
    },
    Superseded,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum AssetQueryPageResult {
    Ready {
        session_id: u64,
        revision: i64,
        total: usize,
        offset: usize,
        items: Vec<AssetSummary>,
    },
    Stale,
}

/// One timeline section of a query session: `count` rows from `start` whose
/// bucket month is `t` (`yyyymm` in UTC, `0` for no date). Adjacent sections
/// may share a month when a large month is split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AssetQuerySection {
    pub t: u32,
    pub start: usize,
    pub count: usize,
}

/// `Ready` with no sections while `total > 0` means the sections are
/// unavailable for this snapshot and the session stays valid (ADR 0027).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum AssetQuerySectionsResult {
    Ready {
        session_id: u64,
        total: usize,
        sections: Vec<AssetQuerySection>,
    },
    Stale,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AssetQueryPositionResult {
    Resolved { index: usize },
    Missing,
    Stale,
}

/// A tag with its definition (ADR 0076), as every list of tags returns it. Colours are
/// `0xRRGGBBAA`; `None` is the look of the theme (or of the category). The icon itself
/// is read with `get_tag_icons`; `icon_version` changes with every new icon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TagInfo {
    pub id: i64,
    pub name: String,
    pub category_id: Option<i64>,
    pub text_color: Option<u32>,
    pub bg_color: Option<u32>,
    pub icon_version: Option<i64>,
    /// The tag has meta-tags or is the meta-tag of another tag.
    pub has_links: bool,
}

impl TagInfo {
    /// A tag without a definition: no category, colours, icon or links.
    pub fn plain(id: i64, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            category_id: None,
            text_color: None,
            bg_color: None,
            icon_version: None,
            has_links: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TagListPage {
    pub items: Vec<TagInfo>,
    pub total: i64,
}

impl TagListPage {
    /// The names of the page's tags, in order.
    pub fn names(&self) -> Vec<String> {
        self.items.iter().map(|tag| tag.name.clone()).collect()
    }

    /// A page of tags without definitions named `names` (ids from 1), for fixtures.
    pub fn of_names<S: Into<String>>(names: impl IntoIterator<Item = S>, total: i64) -> Self {
        Self {
            items: names
                .into_iter()
                .zip(1..)
                .map(|(name, id)| TagInfo::plain(id, name))
                .collect(),
            total,
        }
    }
}

/// A category of tags (a "bucket"): its tags get their own field in the lightbox, in
/// `position` order. Colours are the default of its tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TagCategory {
    pub id: i64,
    pub name: String,
    pub position: i64,
    pub text_color: Option<u32>,
    pub bg_color: Option<u32>,
}

/// Which tags `list_tag_definitions` lists by category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagCategoryFilter {
    All,
    /// Tags without a category.
    Uncategorized,
    Category(i64),
}

/// A row of the tags page: the tag, how many assets carry it and how many meta-tags it
/// has (direct links only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TagDefinitionRow {
    pub tag: TagInfo,
    pub media_count: i64,
    pub meta_tag_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TagDefinitionPage {
    pub items: Vec<TagDefinitionRow>,
    pub total: i64,
}

/// The direct links of one tag: its meta-tags and the tags that have it as a meta-tag
/// (its members), each ordered by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TagLinks {
    pub meta_tags: Vec<TagInfo>,
    pub members: Vec<TagInfo>,
}

/// Side of a stored tag icon in pixels. Backup validation and the interface's decoder
/// both hold a stored icon to exactly this size.
pub const TAG_ICON_SIZE: u32 = 32;

/// The stored icon of a tag: a 32×32 PNG with alpha.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct TagIcon {
    pub tag_id: i64,
    pub version: i64,
    pub png: Vec<u8>,
}

impl std::fmt::Debug for TagIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TagIcon")
            .field("tag_id", &self.tag_id)
            .field("version", &self.version)
            .field("png", &self.png.len())
            .finish()
    }
}

/// Result of `set_tag_meta_tags`: the tag and its meta-tags as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetTagMetaTagsSummary {
    pub tag: TagInfo,
    pub meta_tags: Vec<TagInfo>,
    /// A meta-tag was created by this write.
    pub vocabulary_changed: bool,
    pub revision: i64,
}

/// Direction of `move_tag_category`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagCategoryMove {
    Up,
    Down,
}

/// Result of `rename_tag`. `merged`: the new name was another tag's, which now
/// carries the assets and the definition of both; `tag` is that surviving tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RenameTagSummary {
    pub tag: TagInfo,
    pub merged: bool,
    /// Assets that carried the renamed tag.
    pub assets_updated: usize,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeleteTagSummary {
    /// Assets the tag was removed from.
    pub assets_updated: usize,
    pub revision: i64,
}

/// Backend texts of refused tag-definition writes, in the `i18n:<key>` format the
/// client translates and may match on.
pub mod tag_errors {
    /// Another tag already has the name (`create_tag`).
    pub const TAG_EXISTS: &str = "i18n:tags.errors.exists";
    /// No tag has the ID.
    pub const TAG_NOT_FOUND: &str = "i18n:tags.errors.notFound";
    /// A tag cannot be its own meta-tag.
    pub const SELF_LINK: &str = "i18n:tags.errors.selfLink";
    /// The meta-tag would close a cycle of meta-tags.
    pub const LINK_CYCLE: &str = "i18n:tags.errors.cycle";
    /// No category has the ID.
    pub const CATEGORY_NOT_FOUND: &str = "i18n:tags.errors.categoryNotFound";
    /// Another category already has the name.
    pub const CATEGORY_EXISTS: &str = "i18n:tags.errors.categoryExists";
    /// A category name is blank, too long or has a control character.
    pub const CATEGORY_NAME_INVALID: &str = "i18n:tags.errors.categoryName";
    /// The icon file is larger than `MAX_TAG_ICON_SOURCE_BYTES`.
    pub const ICON_FILE_TOO_LARGE: &str = "i18n:tags.errors.iconFileTooLarge";
    /// The icon picture has more than `MAX_TAG_ICON_SOURCE_PIXELS`.
    pub const ICON_TOO_MANY_PIXELS: &str = "i18n:tags.errors.iconTooLarge";
    /// The icon file is not a PNG, JPEG, WebP or GIF picture that decodes.
    pub const ICON_UNREADABLE: &str = "i18n:tags.errors.iconUnreadable";
    /// More than `MAX_TAG_ICON_BATCH` icons asked for at once.
    pub const ICON_BATCH_TOO_LARGE: &str = "i18n:tags.errors.iconBatch";
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScanCompletion {
    Complete,
    Partial,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanSummary {
    pub completion: ScanCompletion,
    pub indexed: usize,
    pub removed: usize,
    pub failed: usize,
}

#[derive(Debug, Serialize)]
pub struct RemoveRootSummary {
    pub removed_assets: usize,
    pub removed_thumbnails: usize,
}

#[derive(Debug, Serialize)]
pub struct DeleteAssetSummary {
    pub removed_assets: usize,
    pub removed_thumbnails: usize,
    pub source_status: DeleteSourceStatus,
    pub revision: i64,
    pub recovery_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteSourceStatus {
    Deleted,
    Missing,
    CleanupPending,
}

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateAsset {
    pub id: i64,
    pub path: String,
    pub record_version: i64,
    pub size_bytes: i64,
    pub thumb_version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DuplicateGroup {
    pub file_name: String,
    pub assets: Vec<DuplicateAsset>,
}

#[derive(Debug, Serialize)]
pub struct DuplicateScanSummary {
    pub groups: Vec<DuplicateGroup>,
    pub duplicate_groups: usize,
    pub duplicate_assets: usize,
    pub revision: i64,
}

#[derive(Debug, Serialize)]
pub struct RenameAssetSummary {
    pub asset_id: i64,
    pub old_path: String,
    pub new_path: String,
    pub removed_thumbnails: usize,
    pub revision: i64,
    pub status: RenameAssetStatus,
    pub recovery_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RenameAssetStatus {
    Renamed,
    CleanupPending,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DuplicateResolutionChangeInput {
    Rename {
        asset_id: i64,
        expected_path: String,
        expected_record_version: i64,
        new_file_name: String,
    },
    Delete {
        asset_id: i64,
        expected_path: String,
        expected_record_version: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateResolutionBatchInput {
    pub scan_revision: i64,
    pub changes: Vec<DuplicateResolutionChangeInput>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateResolutionBatchStatus {
    Committed,
    RolledBack,
    RecoveryRequired,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DuplicateResolutionItemStatus {
    Renamed,
    Deleted,
    SourceMissing,
    RolledBack,
    RollbackFailed,
    CleanupPending,
}

#[derive(Debug, Serialize)]
pub struct DuplicateResolutionItemResult {
    pub asset_id: i64,
    pub status: DuplicateResolutionItemStatus,
    pub old_path: String,
    pub new_path: Option<String>,
    pub recovery_path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DuplicateResolutionBatchSummary {
    pub status: DuplicateResolutionBatchStatus,
    pub revision: i64,
    pub results: Vec<DuplicateResolutionItemResult>,
    pub removed_thumbnails: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssetTagResult {
    pub asset_id: i64,
    pub changed: bool,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TagQueryImpact {
    None,
    Tags {
        changed_tags: Vec<String>,
        tag_count_changed: bool,
    },
    All,
}

impl TagQueryImpact {
    pub(crate) fn union(&mut self, other: Self) {
        match (&mut *self, other) {
            (Self::All, _) | (_, Self::None) => {}
            (_, Self::All) => *self = Self::All,
            (Self::None, impact) => *self = impact,
            (
                Self::Tags {
                    changed_tags,
                    tag_count_changed,
                },
                Self::Tags {
                    changed_tags: names,
                    tag_count_changed: count,
                },
            ) => {
                changed_tags.extend(names);
                changed_tags.sort();
                changed_tags.dedup();
                *tag_count_changed |= count;
            }
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SetAssetTagsSummary {
    pub vocabulary_changed: bool,
    pub query_impact: TagQueryImpact,
    pub asset_id: i64,
    pub changed: bool,
    pub tags: Vec<String>,
    pub revision: i64,
}

#[derive(Debug, Serialize)]
pub struct BulkTagMergeSummary {
    pub vocabulary_changed: bool,
    pub query_impact: TagQueryImpact,
    pub processed_assets: usize,
    pub updated_assets: usize,
    pub processed_asset_ids: Vec<i64>,
    pub updated_asset_ids: Vec<i64>,
    pub results: Vec<AssetTagResult>,
    pub revision: i64,
}

/// Result of `apply_selection_mutation` (stage 09). `stale` means the
/// selection's query session changed or is gone and nothing was written.
/// `query_impact` is the tag impact of a tag merge (`none` for the other
/// mutations); `is_favorite` and `media_group_key` are set only by their
/// mutation.
#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum SelectionMutationResult {
    Ready {
        processed_assets: usize,
        updated_assets: usize,
        revision: i64,
        query_impact: TagQueryImpact,
        vocabulary_changed: bool,
        is_favorite: Option<bool>,
        media_group_key: Option<String>,
    },
    Stale,
}

#[derive(Debug, Serialize)]
pub struct BulkFavoriteSummary {
    pub processed_asset_ids: Vec<i64>,
    pub is_favorite: bool,
    pub revision: i64,
}

#[derive(Debug, Serialize)]
pub struct BulkMediaGroupSummary {
    pub processed_asset_ids: Vec<i64>,
    pub processed_assets: usize,
    pub updated_assets: usize,
    pub media_group_key: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ThumbnailRenderSummary {
    pub stale: usize,
    pub generated: usize,
    pub failed: usize,
    pub skipped_failed: usize,
    pub processed: usize,
    pub total: usize,
    pub cancelled: bool,
    /// Published thumbnails drawn from a later frame because the first one was
    /// flat (videos and GIFs); a part of `generated`.
    pub later_frame: usize,
    /// Published thumbnails that stayed on a flat first frame because no later
    /// frame within the search bounds was better; a part of `generated`.
    pub flat_fallback: usize,
}

#[derive(Debug, Serialize)]
pub struct ClearLibrarySummary {
    pub removed_assets: usize,
    pub removed_roots: usize,
    pub removed_thumbnails: usize,
}

/// What a metadata export wrote: `rows` are the rows of `assets.csv`; the others count
/// the tag definitions of the archive (categories, defined tags, icons, meta-tag links).
#[derive(Debug, Default, Serialize)]
pub struct CsvExportSummary {
    pub rows: usize,
    pub categories: usize,
    pub tags: usize,
    pub icons: usize,
    pub links: usize,
}

/// What a metadata import did. The first four count the `assets.csv` rows (a legacy
/// single CSV has only those); the rest count the tag definitions of an archive
/// (zero for a legacy CSV).
#[derive(Debug, Default, Serialize)]
pub struct CsvImportSummary {
    pub rows_read: usize,
    pub rows_applied: usize,
    pub assets_matched: usize,
    pub assets_updated: usize,
    pub categories_created: usize,
    pub categories_updated: usize,
    pub tags_created: usize,
    pub tags_updated: usize,
    pub icons_set: usize,
    pub links_added: usize,
    pub links_skipped: usize,
}

#[derive(Debug, Serialize)]
pub struct DbBundleExportSummary {
    pub copied_files: usize,
    pub copied_thumbnails: usize,
}

#[derive(Debug, Serialize)]
pub struct DbBundleImportSummary {
    pub restored_files: usize,
    pub restored_thumbnails: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbRootMapping {
    pub source_root: String,
    pub target_root: String,
}

#[derive(Debug, Serialize)]
pub struct DbBundleInspection {
    pub format_version: Option<u32>,
    pub source_platform: Option<String>,
    pub source_thumbs_dir: Option<String>,
    pub roots: Vec<String>,
    pub requires_mapping: bool,
}

#[derive(Debug, Serialize)]
pub struct VideoToolStatus {
    pub ffmpeg_available: bool,
    pub ffprobe_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanProgress {
    pub phase: String,
    pub processed: usize,
    pub total: usize,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct NewAsset {
    pub path: String,
    pub kind: String,
    pub size_bytes: i64,
    pub modified_at: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_ms: Option<i64>,
    pub thumb_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ThumbnailAsset {
    pub id: i64,
    pub path: String,
    pub kind: String,
    pub modified_at: i64,
    pub duration_ms: Option<i64>,
    pub thumb_path: Option<String>,
    pub size_bytes: i64,
    pub fingerprint_mtime_ns: i64,
    pub record_version: i64,
}

/// One batch of the backfill of animation flags (ADR 0067,
/// `backfill_animation_flags_service`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AnimationBackfill {
    /// The id to pass to the next batch.
    pub next_cursor: i64,
    /// Files whose header this batch read.
    pub probed: usize,
    /// Rows that became animated.
    pub animated: usize,
    /// Whether another batch may find work.
    pub more: bool,
}

#[cfg(test)]
mod tests {
    use super::TagQueryImpact;

    fn tags(names: &[&str], tag_count_changed: bool) -> TagQueryImpact {
        TagQueryImpact::Tags {
            changed_tags: names.iter().map(ToString::to_string).collect(),
            tag_count_changed,
        }
    }

    #[test]
    fn a_union_of_tag_impacts_merges_sorted_names_and_keeps_a_changed_count() {
        for (left, right) in [(true, false), (false, true), (true, true)] {
            let mut impact = tags(&["b", "a"], left);
            impact.union(tags(&["c", "a"], right));
            assert_eq!(impact, tags(&["a", "b", "c"], true), "{left} {right}");
        }
        let mut impact = tags(&["a"], false);
        impact.union(tags(&["a"], false));
        assert_eq!(impact, tags(&["a"], false));
    }

    #[test]
    fn a_union_with_none_or_all_keeps_the_wider_impact() {
        let mut impact = TagQueryImpact::None;
        impact.union(tags(&["a"], true));
        assert_eq!(impact, tags(&["a"], true));
        impact.union(TagQueryImpact::None);
        assert_eq!(impact, tags(&["a"], true));
        impact.union(TagQueryImpact::All);
        assert_eq!(impact, TagQueryImpact::All);
        impact.union(tags(&["a"], false));
        assert_eq!(impact, TagQueryImpact::All);
    }
}
