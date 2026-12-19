//! Every method of the `Backend` port on the real core: a temporary profile, a
//! temporary media directory and synthetic images (`TempCore`). The tests go through
//! the port only, as a model does. Destructive calls (delete, clear, restore,
//! duplicate resolution) therefore never see anything but their own temporary files.

use std::{
    fs,
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

use media_tagger_core::models::{
    tag_errors, AssetQueryPageResult, AssetQueryPositionResult, AssetQuerySectionsResult,
    AssetSummary, DbRootMapping, DeleteSourceStatus, DuplicateResolutionBatchInput,
    DuplicateResolutionBatchStatus, DuplicateResolutionChangeInput, DuplicateResolutionItemStatus,
    ScanProgress, SelectionMutationResult, StartAssetQueryResult, TagCategoryFilter,
    TagCategoryMove, TagQueryImpact,
};

use super::{
    core_backend::{test_support::TempCore, AttachError},
    AssetIdRange, AssetQueryRequest, Backend, BackendErrorKind, CoreBackend, MediaGroupUpdate,
    MediaKind, MetaFilter, SelectionMutation, SelectionSpec, ThumbnailReply, ThumbnailRequest,
    ThumbnailResponder,
};
use crate::{
    exec::{Executor, ThreadExecutor},
    model::Driver,
    thumbs::{
        ThumbnailEvent, ThumbnailFetcher, ThumbnailInput, ThumbnailKey, ThumbnailMode,
        ThumbnailPipeline,
    },
};

const WAIT: Duration = Duration::from_secs(60);

/// A core with `count` indexed images `image-00.png`, `image-01.png`, ...
fn library(count: usize) -> TempCore {
    let core = TempCore::start();
    for index in 0..count {
        core.write_image(&format!("image-{index:02}.png"));
    }
    let summary = core
        .backend()
        .scan_folder(TempCore::text(&core.media_dir()))
        .expect("scan the media directory");
    assert_eq!(summary.indexed, count);
    core
}

struct Session {
    id: u64,
    total: usize,
    items: Vec<AssetSummary>,
}

fn query(backend: &CoreBackend, request: AssetQueryRequest) -> Session {
    match backend.start_asset_query(request).expect("start the query") {
        StartAssetQueryResult::Ready {
            session_id,
            total,
            items,
            ..
        } => Session {
            id: session_id,
            total,
            items,
        },
        StartAssetQueryResult::Superseded => panic!("the query was superseded"),
    }
}

/// The session of an unfiltered query by a fresh owner.
fn everything(backend: &CoreBackend, owner: &str) -> Session {
    query(backend, AssetQueryRequest::new(owner, 1))
}

fn ids(items: &[AssetSummary]) -> Vec<i64> {
    items.iter().map(|item| item.id).collect()
}

fn names(items: &[AssetSummary]) -> Vec<&str> {
    let mut names: Vec<&str> = items.iter().map(|item| item.file_name.as_str()).collect();
    names.sort_unstable();
    names
}

fn tags_of(backend: &CoreBackend, asset_id: i64) -> Vec<String> {
    backend
        .get_asset_details(asset_id)
        .expect("read the details")
        .expect("the asset exists")
        .tags
}

/// Collects the progress phases published while the returned guard lives.
fn phases(
    backend: &CoreBackend,
) -> (
    Arc<Mutex<Vec<String>>>,
    crate::progress::ProgressSubscription,
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let subscription = backend.subscribe_progress(Arc::new(move |progress: &ScanProgress| {
        sink.lock().unwrap().push(progress.phase.clone());
    }));
    (seen, subscription)
}

fn thumbnail(backend: &CoreBackend, request: ThumbnailRequest) -> ThumbnailReply {
    let (sender, receiver) = mpsc::channel();
    backend.request_thumbnail(
        request,
        ThumbnailResponder::new(move |reply| {
            let _ = sender.send(reply);
        }),
    );
    receiver
        .recv_timeout(WAIT)
        .expect("the request is answered")
}

fn visible(asset: &AssetSummary) -> ThumbnailRequest {
    ThumbnailRequest {
        asset_id: asset.id,
        version: asset.thumb_version.clone(),
        cached_only: false,
        prefetch: false,
        retry: 0,
    }
}

fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0xd8, 0xff])
}

fn out_file(core: &TempCore, name: &str) -> String {
    let directory = core.root().join("out");
    fs::create_dir_all(&directory).expect("create the output directory");
    TempCore::text(&directory.join(name))
}

// Query sessions and reads.

#[test]
fn start_asset_query_returns_the_first_page_of_a_session() {
    let core = library(5);
    let backend = core.backend();

    let mut request = AssetQueryRequest::new("gallery", 1);
    request.page_size = 3;
    let session = query(backend, request);

    assert_eq!(session.total, 5);
    assert_eq!(session.items.len(), 3);
    assert!(session.items.iter().all(|item| item.kind == "image"));
    assert!(session
        .items
        .iter()
        .all(|item| item.thumb_version.len() == super::THUMB_VERSION_LEN));
    assert_eq!(
        (session.items[0].width, session.items[0].height),
        (Some(8), Some(6))
    );
}

#[test]
fn start_asset_query_applies_filters_and_the_anchor_offset() {
    let core = library(4);
    let backend = core.backend();
    let all = everything(backend, "seed");
    backend
        .set_asset_tags(all.items[0].id, vec!["cat".into()], None)
        .unwrap();
    backend.set_asset_favorite(all.items[1].id, true).unwrap();

    let mut tagged = AssetQueryRequest::new("tagged", 1);
    tagged.tags_and = vec!["cat".into()];
    assert_eq!(ids(&query(backend, tagged).items), [all.items[0].id]);

    let mut without = AssetQueryRequest::new("without", 1);
    without.tags_not = vec!["cat".into()];
    assert_eq!(query(backend, without).total, 3);

    let mut favorites = AssetQueryRequest::new("favorites", 1);
    favorites.favorites_only = true;
    assert_eq!(ids(&query(backend, favorites).items), [all.items[1].id]);

    let mut untagged = AssetQueryRequest::new("untagged", 1);
    untagged.meta_filter = Some(MetaFilter::HasNoTags { tag_count: 0 });
    assert_eq!(query(backend, untagged).total, 3);

    let mut videos = AssetQueryRequest::new("videos", 1);
    videos.kind = Some(MediaKind::Video);
    assert_eq!(query(backend, videos).total, 0);

    let mut anchored = AssetQueryRequest::new("anchored", 1);
    anchored.page_size = 2;
    anchored.anchor_offset = Some(3);
    let StartAssetQueryResult::Ready { offset, items, .. } =
        backend.start_asset_query(anchored).unwrap()
    else {
        panic!("the anchored query is ready");
    };
    assert_eq!(offset, 2);
    assert_eq!(ids(&items), ids(&all.items[2..4]));
}

#[test]
fn start_asset_query_supersedes_an_older_generation_of_the_same_owner() {
    let core = library(2);
    let backend = core.backend();

    // The newer generation was admitted first, as when two calls of one owner
    // run out of order on the executor.
    assert!(matches!(
        backend.start_asset_query(AssetQueryRequest::new("owner", 2)),
        Ok(StartAssetQueryResult::Ready { .. })
    ));
    assert_eq!(
        backend.start_asset_query(AssetQueryRequest::new("owner", 1)),
        Ok(StartAssetQueryResult::Superseded)
    );
    // Another owner has its own generations.
    assert!(matches!(
        backend.start_asset_query(AssetQueryRequest::new("other", 1)),
        Ok(StartAssetQueryResult::Ready { .. })
    ));
}

#[test]
fn start_asset_query_passes_validation_errors_on_with_the_core_text() {
    let core = library(1);
    let backend = core.backend();

    let error = backend
        .start_asset_query(AssetQueryRequest::new("", 1))
        .unwrap_err();
    assert_eq!(error.kind(), BackendErrorKind::Rejected);
    assert_eq!(error.text(), "Invalid query owner ID");

    let mut negative = AssetQueryRequest::new("owner", 1);
    negative.meta_filter = Some(MetaFilter::HasNoTags { tag_count: -1 });
    assert_eq!(
        backend.start_asset_query(negative).unwrap_err().text(),
        "Invalid hasNoTags meta filter"
    );

    let mut blank = AssetQueryRequest::new("owner", 2);
    blank.meta_filter = Some(MetaFilter::GroupName {
        group_name: "  ".into(),
    });
    assert_eq!(
        backend.start_asset_query(blank).unwrap_err().text(),
        "Invalid groupName meta filter"
    );
}

#[test]
fn get_asset_query_page_reads_later_pages_and_reports_a_stale_session() {
    let core = library(5);
    let backend = core.backend();
    let session = everything(backend, "gallery");

    let AssetQueryPageResult::Ready {
        session_id,
        total,
        offset,
        items,
        ..
    } = backend.get_asset_query_page(session.id, 3, 10).unwrap()
    else {
        panic!("the page is ready");
    };

    assert_eq!((session_id, total, offset), (session.id, 5, 3));
    assert_eq!(ids(&items), ids(&session.items[3..]));
    assert_eq!(
        backend.get_asset_query_page(session.id + 1000, 0, 10),
        Ok(AssetQueryPageResult::Stale)
    );
}

#[test]
fn get_asset_query_position_resolves_an_asset_in_its_session() {
    let core = library(3);
    let backend = core.backend();
    let session = everything(backend, "gallery");

    assert_eq!(
        backend.get_asset_query_position(session.id, session.items[2].id),
        Ok(AssetQueryPositionResult::Resolved { index: 2 })
    );
    assert_eq!(
        backend.get_asset_query_position(session.id, 9_999_999),
        Ok(AssetQueryPositionResult::Missing)
    );
    assert_eq!(
        backend.get_asset_query_position(session.id + 1000, session.items[0].id),
        Ok(AssetQueryPositionResult::Stale)
    );
}

#[test]
fn get_asset_query_id_range_returns_typed_ids_in_session_order() {
    let core = library(5);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    let all = ids(&session.items);

    assert_eq!(
        backend.get_asset_query_id_range(session.id, 1, 3),
        Ok(AssetIdRange::Ready(all[1..=3].to_vec()))
    );
    // The backend clamps the end and answers an empty range past the snapshot.
    assert_eq!(
        backend.get_asset_query_id_range(session.id, 3, 99),
        Ok(AssetIdRange::Ready(all[3..].to_vec()))
    );
    assert_eq!(
        backend.get_asset_query_id_range(session.id, 7, 9),
        Ok(AssetIdRange::Ready(Vec::new()))
    );
    assert_eq!(
        backend.get_asset_query_id_range(session.id + 1000, 0, 4),
        Ok(AssetIdRange::Stale)
    );
}

#[test]
fn get_asset_query_sections_covers_the_whole_session() {
    let core = library(4);
    let backend = core.backend();
    let session = everything(backend, "gallery");

    let AssetQuerySectionsResult::Ready {
        session_id,
        total,
        sections,
    } = backend.get_asset_query_sections(session.id).unwrap()
    else {
        panic!("the sections are ready");
    };

    assert_eq!((session_id, total), (session.id, 4));
    assert_eq!(
        sections.iter().map(|section| section.count).sum::<usize>(),
        4
    );
    assert_eq!(sections[0].start, 0);
    assert_eq!(
        backend.get_asset_query_sections(session.id + 1000),
        Ok(AssetQuerySectionsResult::Stale)
    );
}

#[test]
fn get_asset_summaries_by_ids_skips_unknown_ids_and_limits_the_batch() {
    let core = library(3);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    let wanted = vec![session.items[2].id, session.items[0].id, 9_999_999];

    let summaries = backend.get_asset_summaries_by_ids(wanted).unwrap();

    let mut found = ids(&summaries);
    found.sort_unstable();
    let mut expected = vec![session.items[0].id, session.items[2].id];
    expected.sort_unstable();
    assert_eq!(found, expected);
    assert_eq!(
        backend
            .get_asset_summaries_by_ids(vec![1; super::MAX_SUMMARY_BATCH + 1])
            .unwrap_err()
            .text(),
        "At most 256 asset IDs are allowed"
    );
    assert!(backend
        .get_asset_summaries_by_ids(vec![session.items[0].id; super::MAX_SUMMARY_BATCH])
        .is_ok());
}

/// `resolve_video_source` is the core part of `open_video`: the canonical path of an
/// indexed video, and the core's own refusal for everything else, with its text.
#[test]
fn resolve_video_source_authorizes_a_video_and_refuses_with_the_cores_text() {
    let core = TempCore::start();
    core.write_image("image-00.png");
    let clip = core.media_dir().join("clip.mp4");
    fs::write(&clip, b"not decoded here").expect("write the clip");
    let backend = core.backend();
    backend
        .scan_folder(TempCore::text(&core.media_dir()))
        .expect("scan the media directory");
    let items = everything(backend, "video").items;
    let video = items
        .iter()
        .find(|asset| asset.kind == "video")
        .expect("the clip is indexed as a video");
    let image = items
        .iter()
        .find(|asset| asset.kind == "image")
        .expect("the image is indexed");

    assert_eq!(
        backend.resolve_video_source(video.id).unwrap(),
        clip.canonicalize().unwrap()
    );
    for (asset_id, text) in [
        (image.id, format!("asset {} is not a video", image.id)),
        (0, "asset id must be positive".to_owned()),
        (9_999, "asset 9999 not found".to_owned()),
    ] {
        let error = backend.resolve_video_source(asset_id).unwrap_err();
        assert_eq!(error.kind(), BackendErrorKind::Rejected, "{asset_id}");
        assert_eq!(error.to_string(), text);
    }
    // A video whose file went away is refused, not opened.
    fs::remove_file(&clip).unwrap();
    assert_eq!(
        backend
            .resolve_video_source(video.id)
            .unwrap_err()
            .to_string(),
        "video file is unavailable"
    );
}

#[test]
fn get_asset_details_reads_the_path_and_tags_of_one_asset() {
    let core = library(1);
    let backend = core.backend();
    let asset = &everything(backend, "gallery").items[0];
    backend
        .set_asset_tags(asset.id, vec!["cat".into()], None)
        .unwrap();

    let details = backend.get_asset_details(asset.id).unwrap().unwrap();

    assert_eq!(details.summary.id, asset.id);
    assert_eq!(details.summary.file_name, "image-00.png");
    assert_eq!(
        Path::new(&details.path),
        core.media_dir().join("image-00.png")
    );
    assert_eq!(
        details.size_bytes,
        super::core_backend::test_support::PNG_FIXTURE.len() as i64
    );
    assert_eq!(details.tags, ["cat"]);
    assert!(backend.get_asset_details(9_999_999).unwrap().is_none());
}

#[test]
fn list_tags_pages_the_vocabulary_and_filters_by_text() {
    let core = library(1);
    let backend = core.backend();
    let asset = &everything(backend, "gallery").items[0];
    backend
        .set_asset_tags(
            asset.id,
            vec!["cat".into(), "castle".into(), "dog".into()],
            None,
        )
        .unwrap();

    let all = backend.list_tags(String::new(), 0, 10).unwrap();
    assert_eq!(all.total, 3);
    assert_eq!(all.items.len(), 3);

    let matching = backend.list_tags("ca".into(), 0, 10).unwrap();
    assert_eq!(matching.total, 2);
    let mut found = matching.names();
    found.sort_unstable();
    assert_eq!(found, ["castle", "cat"]);

    let second = backend.list_tags(String::new(), 2, 10).unwrap();
    assert_eq!((second.total, second.items.len()), (3, 1));
}

#[test]
fn list_all_tags_returns_complete_sorted_vocabulary_with_definitions() {
    let core = library(1);
    let backend = core.backend();
    let category = backend
        .create_tag_category("Places".into(), Some(0x1122_33ff), None)
        .unwrap();
    let mut expected_names = Vec::with_capacity(250);
    for i in 0..250usize {
        let name = format!("t_{i:03}");
        let cat = (i % 5 == 0).then_some(category.id);
        let created = backend.create_tag(name.clone(), cat).unwrap();
        if i == 0 {
            backend
                .update_tag_style(created.id, Some(0xaabb_ccff), None)
                .unwrap();
        }
        expected_names.push(name);
    }

    let all = backend.list_all_tags().unwrap();
    let names: Vec<String> = all.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, expected_names);
    assert_eq!(all[0].category_id, Some(category.id));
    assert_eq!(all[0].text_color, Some(0xaabb_ccff));
    assert_eq!(all[1].category_id, None);
}

// Tag definitions (tags v2).

fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

/// The ID of the tag `name`, read through `list_tags`.
fn tag_id(backend: &CoreBackend, name: &str) -> i64 {
    backend
        .list_tags(name.into(), 0, 200)
        .unwrap()
        .items
        .into_iter()
        .find(|tag| tag.name == name)
        .unwrap_or_else(|| panic!("tag {name}"))
        .id
}

fn refused_with<T: std::fmt::Debug>(result: super::BackendResult<T>, text: &str) {
    let error = result.expect_err("refused");
    assert_eq!(error.kind(), BackendErrorKind::Rejected);
    assert_eq!(error.text(), text);
    assert!(error.i18n_key().is_some(), "{text} names a locale key");
}

#[test]
fn list_tags_returns_each_tag_with_its_definition() {
    let core = library(1);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items[0].id;
    backend
        .set_asset_tags(asset, vec!["cat".into(), "dog".into()], None)
        .unwrap();
    let pets = backend
        .create_tag_category("Pets".into(), None, None)
        .unwrap();
    let cat = tag_id(backend, "cat");
    backend.set_tag_category(cat, Some(pets.id)).unwrap();
    backend
        .update_tag_style(cat, Some(0x0000_00ff), Some(0xffcc_0080))
        .unwrap();
    backend
        .set_tag_icon(cat, TempCore::text(&core.write_image("icon.png")))
        .unwrap();
    backend
        .set_tag_meta_tags(tag_id(backend, "dog"), vec!["animal".into()])
        .unwrap();

    let page = backend.list_tags(String::new(), 0, 10).unwrap();
    assert_eq!(page.names(), ["animal", "cat", "dog"]);
    let cat = &page.items[1];
    assert_eq!(cat.category_id, Some(pets.id));
    assert_eq!(
        (cat.text_color, cat.bg_color),
        (Some(0xff), Some(0xffcc_0080))
    );
    assert!(cat.icon_version.is_some() && !cat.has_links);
    assert!(page.items[0].has_links && page.items[2].has_links);
}

#[test]
fn list_tag_definitions_pages_tags_with_counts_and_get_tag_definition_reads_one() {
    let core = library(2);
    let backend = core.backend();
    let assets = ids(&everything(backend, "gallery").items);
    backend
        .set_asset_tags(assets[0], vec!["anna".into(), "zoo".into()], None)
        .unwrap();
    backend
        .set_asset_tags(assets[1], vec!["anna".into()], None)
        .unwrap();
    let people = backend
        .create_tag_category("People".into(), None, None)
        .unwrap();
    let bob = backend.create_tag("bob".into(), Some(people.id)).unwrap();
    backend
        .set_tag_category(tag_id(backend, "anna"), Some(people.id))
        .unwrap();
    backend
        .set_tag_meta_tags(tag_id(backend, "anna"), vec!["person".into()])
        .unwrap();

    let page = backend
        .list_tag_definitions(String::new(), TagCategoryFilter::All, 0, 10)
        .unwrap();
    let rows: Vec<_> = page
        .items
        .iter()
        .map(|row| (row.tag.name.as_str(), row.media_count, row.meta_tag_count))
        .collect();
    assert_eq!(
        rows,
        [
            ("anna", 2, 1),
            ("bob", 0, 0),
            ("person", 0, 0),
            ("zoo", 1, 0)
        ]
    );
    let people_page = backend
        .list_tag_definitions("B".into(), TagCategoryFilter::Category(people.id), 0, 10)
        .unwrap();
    assert_eq!(people_page.total, 1);
    assert_eq!(people_page.items[0].tag, bob);
    let uncategorized = backend
        .list_tag_definitions(String::new(), TagCategoryFilter::Uncategorized, 1, 10)
        .unwrap();
    assert_eq!(uncategorized.total, 2);
    assert_eq!(uncategorized.items[0].tag.name, "zoo");

    let anna = backend
        .get_tag_definition(tag_id(backend, "anna"))
        .unwrap()
        .unwrap();
    assert_eq!((anna.media_count, anna.meta_tag_count), (2, 1));
    assert_eq!(backend.get_tag_definition(9_999).unwrap(), None);
}

#[test]
fn create_tag_makes_a_defined_tag_and_refuses_a_taken_name() {
    let core = library(0);
    let backend = core.backend();

    let created = backend.create_tag(" Blond ".into(), None).unwrap();
    assert_eq!(created.name, "blond");
    assert_eq!(
        backend.list_tags(String::new(), 0, 10).unwrap().items,
        [created]
    );
    refused_with(
        backend.create_tag("BLOND".into(), None),
        tag_errors::TAG_EXISTS,
    );
    refused_with(
        backend.create_tag("red".into(), Some(77)),
        tag_errors::CATEGORY_NOT_FOUND,
    );
    let invalid = backend.create_tag("two words".into(), None).unwrap_err();
    assert!(invalid.text().contains("Invalid tag"), "{invalid}");
}

#[test]
fn update_tag_style_and_set_tag_category_store_the_definition() {
    let core = library(0);
    let backend = core.backend();
    let tag = backend.create_tag("sky".into(), None).unwrap();
    let places = backend
        .create_tag_category("Places".into(), None, None)
        .unwrap();

    let styled = backend
        .update_tag_style(tag.id, Some(0x1122_33ff), None)
        .unwrap();
    assert_eq!(
        (styled.text_color, styled.bg_color),
        (Some(0x1122_33ff), None)
    );
    let filed = backend.set_tag_category(tag.id, Some(places.id)).unwrap();
    assert_eq!(filed.category_id, Some(places.id));
    assert_eq!(filed.text_color, Some(0x1122_33ff));
    assert_eq!(
        backend.set_tag_category(tag.id, None).unwrap().category_id,
        None
    );
    refused_with(
        backend.update_tag_style(9_999, None, None),
        tag_errors::TAG_NOT_FOUND,
    );
    refused_with(
        backend.set_tag_category(tag.id, Some(9_999)),
        tag_errors::CATEGORY_NOT_FOUND,
    );
}

#[test]
fn set_tag_icon_stores_a_32_pixel_png_that_get_tag_icons_reads() {
    let core = library(0);
    let backend = core.backend();
    let first = backend.create_tag("first".into(), None).unwrap().id;
    let second = backend.create_tag("second".into(), None).unwrap().id;
    let picture = TempCore::text(&core.write_image("picture.png"));

    let with_icon = backend.set_tag_icon(first, picture.clone()).unwrap();
    let version = with_icon.icon_version.expect("an icon version");
    let icons = backend.get_tag_icons(vec![first, second]).unwrap();
    assert_eq!(icons.len(), 1);
    assert_eq!((icons[0].tag_id, icons[0].version), (first, version));
    assert!(is_png(&icons[0].png));
    // The IHDR chunk: width and height.
    assert_eq!(icons[0].png[16..24], [0, 0, 0, 32, 0, 0, 0, 32]);

    let replaced = backend.set_tag_icon(first, picture).unwrap();
    assert!(replaced.icon_version > Some(version));
    assert_eq!(backend.clear_tag_icon(first).unwrap().icon_version, None);
    assert!(backend.get_tag_icons(vec![first]).unwrap().is_empty());

    let not_a_picture = core.root().join("notes.png");
    fs::write(&not_a_picture, b"not a picture").unwrap();
    refused_with(
        backend.set_tag_icon(first, TempCore::text(&not_a_picture)),
        tag_errors::ICON_UNREADABLE,
    );
    refused_with(
        backend.get_tag_icons(vec![first; super::MAX_TAG_ICON_BATCH + 1]),
        tag_errors::ICON_BATCH_TOO_LARGE,
    );
}

#[test]
fn set_tag_icon_bytes_stores_the_icon_a_file_of_the_same_picture_makes() {
    let core = library(0);
    let backend = core.backend();
    let from_file = backend.create_tag("from-file".into(), None).unwrap().id;
    let pasted = backend.create_tag("pasted".into(), None).unwrap().id;
    let path = core.write_image("picture.png");
    let bytes = fs::read(&path).unwrap();

    backend
        .set_tag_icon(from_file, TempCore::text(&path))
        .unwrap();
    let with_icon = backend.set_tag_icon_bytes(pasted, bytes.clone()).unwrap();
    let version = with_icon.icon_version.expect("an icon version");
    let icons = backend.get_tag_icons(vec![from_file, pasted]).unwrap();
    assert_eq!(icons.len(), 2);
    assert_eq!((icons[1].tag_id, icons[1].version), (pasted, version));
    assert_eq!(
        icons[0].png, icons[1].png,
        "the same picture, the same icon"
    );
    assert_eq!(icons[1].png[16..24], [0, 0, 0, 32, 0, 0, 0, 32]);

    refused_with(
        backend.set_tag_icon_bytes(pasted, b"not a picture".to_vec()),
        tag_errors::ICON_UNREADABLE,
    );
    refused_with(
        backend.set_tag_icon_bytes(pasted, vec![0; 32 * 1024 * 1024 + 1]),
        tag_errors::ICON_FILE_TOO_LARGE,
    );
    refused_with(
        backend.set_tag_icon_bytes(9_999, bytes),
        tag_errors::TAG_NOT_FOUND,
    );
}

#[test]
fn set_tag_meta_tags_replaces_the_links_and_refuses_a_cycle() {
    let core = library(1);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items[0].id;
    backend
        .set_asset_tags(asset, vec!["dana".into()], None)
        .unwrap();
    let dana = tag_id(backend, "dana");

    let linked = backend
        .set_tag_meta_tags(dana, vec!["Blond".into()])
        .unwrap();
    assert!(linked.vocabulary_changed && linked.tag.has_links);
    assert_eq!(linked.meta_tags.len(), 1);
    let blond = linked.meta_tags[0].id;
    let links = backend.get_tag_links(blond).unwrap();
    assert!(links.meta_tags.is_empty());
    assert_eq!(links.members, std::slice::from_ref(&linked.tag));

    refused_with(
        backend.set_tag_meta_tags(blond, vec!["dana".into()]),
        tag_errors::LINK_CYCLE,
    );
    refused_with(
        backend.set_tag_meta_tags(blond, vec!["blond".into()]),
        tag_errors::SELF_LINK,
    );
    let cleared = backend.set_tag_meta_tags(dana, Vec::new()).unwrap();
    assert!(cleared.meta_tags.is_empty() && cleared.revision > linked.revision);
    // The created meta-tag is defined: it stays without assets and links.
    assert_eq!(
        backend.list_tags(String::new(), 0, 10).unwrap().names(),
        ["blond", "dana"]
    );
    refused_with(backend.get_tag_links(9_999), tag_errors::TAG_NOT_FOUND);
}

#[test]
fn a_search_for_a_meta_tag_finds_its_members_and_a_member_write_reports_the_meta_tag() {
    let core = library(3);
    let backend = core.backend();
    let all = everything(backend, "gallery");
    let [dana, blond, cat] = [0, 1, 2].map(|index| all.items[index].id);
    backend
        .set_asset_tags(dana, vec!["dana".into()], None)
        .unwrap();
    backend
        .set_asset_tags(blond, vec!["blond".into()], None)
        .unwrap();
    backend
        .set_asset_tags(cat, vec!["cat".into()], None)
        .unwrap();
    backend
        .set_tag_meta_tags(tag_id(backend, "dana"), vec!["blond".into()])
        .unwrap();

    let mut included = AssetQueryRequest::new("included", 1);
    included.tags_and = vec!["blond".into()];
    let session = query(backend, included);
    let mut found = ids(&session.items);
    found.sort_unstable();
    let mut expected = vec![dana, blond];
    expected.sort_unstable();
    assert_eq!(found, expected);
    let mut excluded = AssetQueryRequest::new("excluded", 1);
    excluded.tags_not = vec!["blond".into()];
    assert_eq!(ids(&query(backend, excluded).items), [cat]);

    // The impact names the meta-tag too, so the client's rule refreshes a
    // filter on `blond`; the session of `blond` is stale in the core.
    let written = backend
        .set_asset_tags(cat, vec!["dana".into()], None)
        .unwrap();
    assert_eq!(
        written.query_impact,
        TagQueryImpact::Tags {
            changed_tags: vec!["blond".into(), "cat".into(), "dana".into()],
            tag_count_changed: false,
        }
    );
    assert!(matches!(
        backend.get_asset_query_page(session.id, 0, 10).unwrap(),
        AssetQueryPageResult::Stale
    ));
}

#[test]
fn tag_categories_are_created_edited_ordered_and_deleted() {
    let core = library(0);
    let backend = core.backend();
    let people = backend
        .create_tag_category("People".into(), Some(0xff), None)
        .unwrap();
    let places = backend
        .create_tag_category("Places".into(), None, None)
        .unwrap();
    refused_with(
        backend.create_tag_category("people".into(), None, None),
        tag_errors::CATEGORY_EXISTS,
    );
    refused_with(
        backend.create_tag_category("  ".into(), None, None),
        tag_errors::CATEGORY_NAME_INVALID,
    );

    let renamed = backend
        .update_tag_category(places.id, "Places to go".into(), None, Some(0x00ff_00ff))
        .unwrap();
    assert_eq!(
        (renamed.name.as_str(), renamed.bg_color),
        ("Places to go", Some(0x00ff_00ff))
    );
    let moved = backend
        .move_tag_category(places.id, TagCategoryMove::Up)
        .unwrap();
    assert_eq!(
        moved.iter().map(|c| (c.id, c.position)).collect::<Vec<_>>(),
        [(places.id, 0), (people.id, 1)]
    );
    assert_eq!(backend.list_tag_categories().unwrap(), moved);

    let anna = backend.create_tag("anna".into(), Some(people.id)).unwrap();
    assert_eq!(backend.delete_tag_category(people.id).unwrap(), 1);
    let categories = backend.list_tag_categories().unwrap();
    assert_eq!(categories.len(), 1);
    assert_eq!(categories[0].position, 0);
    let row = backend.get_tag_definition(anna.id).unwrap().unwrap();
    assert_eq!(row.tag.category_id, None, "its tags stay, uncategorized");
    refused_with(
        backend.delete_tag_category(people.id),
        tag_errors::CATEGORY_NOT_FOUND,
    );
}

#[test]
fn find_tag_definition_and_rename_tag_merging_into_an_existing_name_and_delete_tag() {
    let core = library(2);
    let backend = core.backend();
    let assets = ids(&everything(backend, "gallery").items);
    backend
        .set_asset_tags(assets[0], vec!["kitty".into(), "cat".into()], None)
        .unwrap();
    backend
        .set_asset_tags(assets[1], vec!["kitty".into()], None)
        .unwrap();
    let kitty = tag_id(backend, "kitty");
    let found = backend
        .find_tag_definition(" CAT ".into())
        .unwrap()
        .unwrap();
    assert_eq!((found.tag.name.as_str(), found.media_count), ("cat", 1));
    assert_eq!(backend.find_tag_definition("blond".into()).unwrap(), None);
    assert!(backend.find_tag_definition("two words".into()).is_err());

    let renamed = backend.rename_tag(kitty, "kitten".into()).unwrap();
    assert!(!renamed.merged);
    assert_eq!(
        (renamed.tag.id, renamed.tag.name.as_str()),
        (kitty, "kitten")
    );
    assert_eq!(renamed.assets_updated, 2);

    let merged = backend.rename_tag(kitty, "CAT".into()).unwrap();
    assert!(merged.merged && merged.revision > renamed.revision);
    assert_eq!(merged.tag.name, "cat");
    assert_eq!(tags_of(backend, assets[0]), ["cat"]);
    assert_eq!(tags_of(backend, assets[1]), ["cat"]);
    let mut cats = AssetQueryRequest::new("cats", 1);
    cats.tags_and = vec!["cat".into()];
    assert_eq!(query(backend, cats).total, 2);
    refused_with(
        backend.rename_tag(kitty, "x".into()),
        tag_errors::TAG_NOT_FOUND,
    );

    let deleted = backend.delete_tag(merged.tag.id).unwrap();
    assert_eq!(deleted.assets_updated, 2);
    assert!(deleted.revision > merged.revision);
    assert!(tags_of(backend, assets[0]).is_empty());
    assert_eq!(backend.list_tags(String::new(), 0, 10).unwrap().total, 0);
    let mut untagged = AssetQueryRequest::new("untagged", 1);
    untagged.meta_filter = Some(MetaFilter::HasNoTags { tag_count: 0 });
    assert_eq!(query(backend, untagged).total, 2);
}

#[test]
fn set_asset_tags_puts_the_tags_it_creates_in_the_given_category() {
    let core = library(1);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items[0].id;
    backend
        .set_asset_tags(asset, vec!["old".into()], None)
        .unwrap();
    let people = backend
        .create_tag_category("People".into(), None, None)
        .unwrap();

    let saved = backend
        .set_asset_tags(asset, vec!["old".into(), "anna".into()], Some(people.id))
        .unwrap();
    assert!(saved.vocabulary_changed);
    let page = backend.list_tags(String::new(), 0, 10).unwrap();
    let categories: Vec<_> = page
        .items
        .iter()
        .map(|tag| (tag.name.as_str(), tag.category_id))
        .collect();
    assert_eq!(categories, [("anna", Some(people.id)), ("old", None)]);
    refused_with(
        backend.set_asset_tags(asset, vec!["new".into()], Some(9_999)),
        tag_errors::CATEGORY_NOT_FOUND,
    );
    assert_eq!(tags_of(backend, asset), ["anna", "old"]);
}

// Tags, favorites and media groups.

#[test]
fn set_asset_tags_stores_the_normalized_tags_and_returns_the_canonical_result() {
    let core = library(1);
    let backend = core.backend();
    let asset = &everything(backend, "gallery").items[0];

    let summary = backend
        .set_asset_tags(
            asset.id,
            vec!["  Cat ".into(), "dog".into(), "cat".into()],
            None,
        )
        .unwrap();

    assert_eq!(summary.asset_id, asset.id);
    assert!(summary.changed && summary.vocabulary_changed);
    let mut tags = summary.tags.clone();
    tags.sort_unstable();
    assert_eq!(tags, ["cat", "dog"]);
    assert!(matches!(summary.query_impact, TagQueryImpact::Tags { .. }));
    assert!(summary.revision > 0);
    let mut stored = tags_of(backend, asset.id);
    stored.sort_unstable();
    assert_eq!(stored, ["cat", "dog"]);

    let again = backend
        .set_asset_tags(asset.id, vec!["dog".into(), "cat".into()], None)
        .unwrap();
    assert!(!again.changed);
    assert!(backend
        .set_asset_tags(asset.id, vec!["two words".into()], None)
        .is_err());
    let mut unchanged = tags_of(backend, asset.id);
    unchanged.sort_unstable();
    assert_eq!(unchanged, ["cat", "dog"]);
}

#[test]
fn merge_asset_tags_bulk_adds_tags_without_removing_any() {
    let core = library(3);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    let (first, second) = (session.items[0].id, session.items[1].id);
    backend
        .set_asset_tags(first, vec!["cat".into()], None)
        .unwrap();

    let summary = backend
        .merge_asset_tags_bulk(vec![first, second, first], vec!["Travel".into()])
        .unwrap();

    assert_eq!((summary.processed_assets, summary.updated_assets), (2, 2));
    assert_eq!(summary.processed_asset_ids, [first, second]);
    assert_eq!(summary.results.len(), 2);
    let mut merged = tags_of(backend, first);
    merged.sort_unstable();
    assert_eq!(merged, ["cat", "travel"]);
    assert_eq!(tags_of(backend, second), ["travel"]);
    assert!(tags_of(backend, session.items[2].id).is_empty());
}

#[test]
fn set_asset_favorite_marks_and_unmarks_one_asset() {
    let core = library(2);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items[0].id;
    let favorite = |backend: &CoreBackend| {
        backend
            .get_asset_details(asset)
            .unwrap()
            .unwrap()
            .summary
            .is_favorite
    };

    backend.set_asset_favorite(asset, true).unwrap();
    assert!(favorite(backend));
    backend.set_asset_favorite(asset, false).unwrap();
    assert!(!favorite(backend));
}

#[test]
fn toggle_assets_favorite_bulk_favorites_all_unless_all_already_are() {
    let core = library(3);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    let selected = vec![session.items[0].id, session.items[1].id];
    backend.set_asset_favorite(selected[0], true).unwrap();

    let mixed = backend
        .toggle_assets_favorite_bulk(selected.clone())
        .unwrap();
    assert!(mixed.is_favorite);
    assert_eq!(mixed.processed_asset_ids, selected);

    let all = backend
        .toggle_assets_favorite_bulk(selected.clone())
        .unwrap();
    assert!(!all.is_favorite);
    assert!(all.revision > mixed.revision);
    let summaries = backend.get_asset_summaries_by_ids(selected).unwrap();
    assert!(summaries.iter().all(|summary| !summary.is_favorite));
}

#[test]
fn set_asset_media_group_assigns_and_clears_the_group_of_one_asset() {
    let core = library(2);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items[0].id;
    let group = |backend: &CoreBackend| {
        let summary = backend.get_asset_details(asset).unwrap().unwrap().summary;
        (summary.media_group_key, summary.media_group_order)
    };

    backend
        .set_asset_media_group(asset, Some("  trip ".into()), Some(2.0))
        .unwrap();
    assert_eq!(group(backend), (Some("trip".into()), Some(2.0)));

    let mut grouped = AssetQueryRequest::new("grouped", 1);
    grouped.meta_filter = Some(MetaFilter::GroupName {
        group_name: "trip".into(),
    });
    assert_eq!(ids(&query(backend, grouped).items), [asset]);

    backend.set_asset_media_group(asset, None, None).unwrap();
    assert_eq!(group(backend), (None, None));
}

#[test]
fn set_assets_media_group_bulk_groups_assets_in_the_given_order() {
    let core = library(3);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    let (first, second) = (session.items[0].id, session.items[1].id);

    let summary = backend
        .set_assets_media_group_bulk(
            vec![
                MediaGroupUpdate {
                    asset_id: second,
                    media_group_order: Some(1.0),
                },
                MediaGroupUpdate {
                    asset_id: first,
                    media_group_order: Some(2.0),
                },
            ],
            Some("trip".into()),
        )
        .unwrap();

    assert_eq!((summary.processed_assets, summary.updated_assets), (2, 2));
    assert_eq!(summary.media_group_key.as_deref(), Some("trip"));
    let mut processed = summary.processed_asset_ids;
    processed.sort_unstable();
    let mut expected = vec![first, second];
    expected.sort_unstable();
    assert_eq!(processed, expected);
    let details = backend.get_asset_details(second).unwrap().unwrap();
    assert_eq!(details.summary.media_group_key.as_deref(), Some("trip"));
    assert_eq!(details.summary.media_group_order, Some(1.0));
    let untouched = backend
        .get_asset_details(session.items[2].id)
        .unwrap()
        .unwrap();
    assert_eq!(untouched.summary.media_group_key, None);
}

// Selection.

#[test]
fn apply_selection_mutation_writes_to_the_assets_the_spec_denotes() {
    let core = library(5);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    let all = ids(&session.items);
    let spec = SelectionSpec {
        session_id: session.id,
        ranges: vec![[0, 2]],
        excluded: vec![all[1]],
        included: vec![all[4]],
    };

    let merged = backend
        .apply_selection_mutation(
            spec.clone(),
            SelectionMutation::MergeTags {
                tags: vec!["Trip".into()],
            },
        )
        .unwrap();

    let SelectionMutationResult::Ready {
        processed_assets,
        updated_assets,
        vocabulary_changed,
        ..
    } = merged
    else {
        panic!("the selection is current");
    };
    assert_eq!((processed_assets, updated_assets), (3, 3));
    assert!(vocabulary_changed);
    for (index, id) in all.iter().enumerate() {
        let expected: &[&str] = if [0, 2, 4].contains(&index) {
            &["trip"]
        } else {
            &[]
        };
        assert_eq!(tags_of(backend, *id), expected, "asset at {index}");
    }
}

#[test]
fn apply_selection_mutation_toggles_favorites_and_groups_a_selection() {
    let core = library(3);
    let backend = core.backend();
    let spec = |backend: &CoreBackend, owner: &str| SelectionSpec {
        session_id: everything(backend, owner).id,
        ranges: vec![[0, 1]],
        ..SelectionSpec::default()
    };

    let favorite = backend
        .apply_selection_mutation(spec(backend, "first"), SelectionMutation::ToggleFavorite)
        .unwrap();
    assert!(matches!(
        favorite,
        SelectionMutationResult::Ready {
            processed_assets: 2,
            is_favorite: Some(true),
            ..
        }
    ));

    let grouped = backend
        .apply_selection_mutation(
            spec(backend, "second"),
            SelectionMutation::SetMediaGroup {
                media_group_key: Some(" trip ".into()),
            },
        )
        .unwrap();
    let SelectionMutationResult::Ready {
        processed_assets,
        media_group_key,
        ..
    } = grouped
    else {
        panic!("the selection is current");
    };
    assert_eq!(processed_assets, 2);
    assert_eq!(media_group_key.as_deref(), Some("trip"));
}

#[test]
fn apply_selection_mutation_refuses_a_stale_session_and_an_empty_tag_list() {
    let core = library(2);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    let spec = |session_id| SelectionSpec {
        session_id,
        ranges: vec![[0, 1]],
        ..SelectionSpec::default()
    };

    assert_eq!(
        backend
            .apply_selection_mutation(spec(session.id + 1000), SelectionMutation::ToggleFavorite),
        Ok(SelectionMutationResult::Stale)
    );
    assert_eq!(
        backend
            .apply_selection_mutation(
                spec(session.id),
                SelectionMutation::MergeTags { tags: Vec::new() }
            )
            .unwrap_err()
            .text(),
        "Enter at least one tag."
    );
    let summaries = backend
        .get_asset_summaries_by_ids(ids(&session.items))
        .unwrap();
    assert!(summaries.iter().all(|summary| !summary.is_favorite));
}

// Deleting and duplicates.

#[test]
fn delete_asset_removes_the_source_file_and_the_asset() {
    let core = library(2);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    let victim = &session.items[0];
    let source = core.media_dir().join(&victim.file_name);
    assert!(source.is_file());

    let summary = backend.delete_asset(victim.id).unwrap();

    assert_eq!(summary.removed_assets, 1);
    assert!(matches!(summary.source_status, DeleteSourceStatus::Deleted));
    assert_eq!(summary.recovery_path, None);
    assert!(!source.exists());
    assert!(backend.get_asset_details(victim.id).unwrap().is_none());
    assert_eq!(everything(backend, "after").total, 1);
    // The other file of the temporary root is untouched.
    assert!(core.media_dir().join(&session.items[1].file_name).is_file());
}

#[test]
fn find_duplicate_assets_groups_equal_file_names_and_reports_progress() {
    let core = TempCore::start();
    core.write_image("a/same.png");
    core.write_image("b/same.png");
    core.write_image("a/unique.png");
    let backend = core.backend();
    backend
        .scan_folder(TempCore::text(&core.media_dir()))
        .unwrap();
    let (seen, subscription) = phases(backend);

    let summary = backend.find_duplicate_assets().unwrap();
    drop(subscription);

    assert_eq!((summary.duplicate_groups, summary.duplicate_assets), (1, 2));
    assert_eq!(summary.groups[0].file_name, "same.png");
    assert_eq!(summary.groups[0].assets.len(), 2);
    assert_eq!(
        *seen.lock().unwrap(),
        ["duplicates-scan", "duplicates-scan-done"]
    );
}

#[test]
fn apply_duplicate_resolution_batch_renames_and_deletes_on_temporary_roots() {
    let core = TempCore::start();
    let kept = core.write_image("a/same.png");
    let renamed = core.write_image("b/same.png");
    let deleted = core.write_image("c/same.png");
    let backend = core.backend();
    backend
        .scan_folder(TempCore::text(&core.media_dir()))
        .unwrap();
    let scan = backend.find_duplicate_assets().unwrap();
    let asset = |path: &Path| {
        scan.groups[0]
            .assets
            .iter()
            .find(|asset| Path::new(&asset.path) == path)
            .expect("the duplicate is listed")
            .clone()
    };
    let (rename, delete) = (asset(&renamed), asset(&deleted));

    let summary = backend
        .apply_duplicate_resolution_batch(DuplicateResolutionBatchInput {
            scan_revision: scan.revision,
            changes: vec![
                DuplicateResolutionChangeInput::Rename {
                    asset_id: rename.id,
                    expected_path: rename.path.clone(),
                    expected_record_version: rename.record_version,
                    new_file_name: "renamed.png".into(),
                },
                DuplicateResolutionChangeInput::Delete {
                    asset_id: delete.id,
                    expected_path: delete.path.clone(),
                    expected_record_version: delete.record_version,
                },
            ],
        })
        .unwrap();

    assert!(matches!(
        summary.status,
        DuplicateResolutionBatchStatus::Committed
    ));
    assert!(matches!(
        summary.results[0].status,
        DuplicateResolutionItemStatus::Renamed
    ));
    assert!(matches!(
        summary.results[1].status,
        DuplicateResolutionItemStatus::Deleted
    ));
    assert!(kept.is_file());
    assert!(!renamed.exists());
    assert!(core.media_dir().join("b/renamed.png").is_file());
    assert!(!deleted.exists());
    assert_eq!(backend.find_duplicate_assets().unwrap().duplicate_groups, 0);
}

// Scanning.

#[test]
fn scan_folder_adds_the_root_indexes_it_and_reports_progress() {
    let core = TempCore::start();
    core.write_image("one.png");
    core.write_image("nested/two.png");
    fs::write(core.media_dir().join("notes.txt"), b"not media").unwrap();
    let backend = core.backend();
    let (seen, subscription) = phases(backend);

    let summary = backend
        .scan_folder(TempCore::text(&core.media_dir()))
        .unwrap();
    drop(subscription);

    assert_eq!(
        (summary.indexed, summary.removed, summary.failed),
        (2, 0, 0)
    );
    let roots = backend.list_scan_roots().unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(Path::new(&roots[0].path), core.media_dir());
    assert_eq!(
        names(&everything(backend, "gallery").items),
        ["one.png", "two.png"]
    );
    let seen = seen.lock().unwrap();
    // `cleanup` ends the scan of a root; `scanning` is only published when the
    // scan had to wait for an indexing worker.
    assert_eq!(seen.last().map(String::as_str), Some("cleanup"), "{seen:?}");
}

#[test]
fn scan_folder_refuses_a_missing_folder_with_the_core_text() {
    let core = TempCore::start();
    let backend = core.backend();
    let missing = TempCore::text(&core.media_dir().join("missing"));

    let error = backend.scan_folder(missing.clone()).unwrap_err();

    assert_eq!(
        error.text(),
        "Folder path does not exist or is not a directory"
    );
    assert_eq!(backend.add_scan_root(missing).unwrap_err(), error);
    assert!(backend.list_scan_roots().unwrap().is_empty());
}

#[test]
fn add_scan_root_and_list_scan_roots_keep_roots_without_scanning() {
    let core = TempCore::start();
    core.write_image("one.png");
    let backend = core.backend();

    backend
        .add_scan_root(format!("  {}/", TempCore::text(&core.media_dir())))
        .unwrap();

    let roots = backend.list_scan_roots().unwrap();
    assert_eq!(roots.len(), 1);
    assert_eq!(Path::new(&roots[0].path), core.media_dir());
    assert!(!roots[0].auto_scan_on_startup);
    assert_eq!(everything(backend, "gallery").total, 0);
}

#[test]
fn set_scan_root_auto_scan_changes_the_setting_of_one_root() {
    let core = TempCore::start();
    let backend = core.backend();
    let root = TempCore::text(&core.media_dir());
    backend.add_scan_root(root.clone()).unwrap();

    backend.set_scan_root_auto_scan(root.clone(), true).unwrap();
    assert!(backend.list_scan_roots().unwrap()[0].auto_scan_on_startup);
    backend.set_scan_root_auto_scan(root, false).unwrap();
    assert!(!backend.list_scan_roots().unwrap()[0].auto_scan_on_startup);
}

#[test]
fn rescan_all_roots_picks_up_new_files_and_drops_removed_ones() {
    let core = library(2);
    let backend = core.backend();
    core.write_image("new.png");
    fs::remove_file(core.media_dir().join("image-00.png")).unwrap();
    let (seen, subscription) = phases(backend);

    let summary = backend.rescan_all_roots().unwrap();
    drop(subscription);

    assert_eq!(summary.removed, 1);
    assert_eq!(
        names(&everything(backend, "gallery").items),
        ["image-01.png", "new.png"]
    );
    assert!(!seen.lock().unwrap().is_empty());
}

#[test]
fn remove_scan_root_removes_the_root_and_its_assets_but_no_source_file() {
    let core = library(2);
    let backend = core.backend();

    let summary = backend
        .remove_scan_root(TempCore::text(&core.media_dir()))
        .unwrap();

    assert_eq!(summary.removed_assets, 2);
    assert!(backend.list_scan_roots().unwrap().is_empty());
    assert_eq!(everything(backend, "gallery").total, 0);
    assert!(core.media_dir().join("image-00.png").is_file());
    assert!(core.media_dir().join("image-01.png").is_file());
}

#[test]
fn scan_startup_roots_without_an_enabled_root_answers_none() {
    let core = library(1);
    let backend = core.backend();

    assert!(backend.scan_startup_roots().unwrap().is_none());
    assert!(backend.scan_startup_roots().unwrap().is_none());
}

#[test]
fn scan_startup_roots_scans_the_launch_snapshot_once_and_replays_the_result() {
    let core = TempCore::start();
    core.write_image("one.png");
    let root = TempCore::text(&core.media_dir());
    core.backend().add_scan_root(root.clone()).unwrap();
    core.backend()
        .set_scan_root_auto_scan(root.clone(), true)
        .unwrap();
    // The setting belongs to the next launch.
    assert!(core.backend().scan_startup_roots().unwrap().is_none());

    let core = core.relaunch();
    let backend = core.backend();
    // Turning the setting off now does not change this launch's snapshot.
    backend.set_scan_root_auto_scan(root, false).unwrap();

    let (seen, subscription) = phases(backend);
    let results: Vec<_> = std::thread::scope(|scope| {
        let callers: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| backend.scan_startup_roots()))
            .collect();
        callers
            .into_iter()
            .map(|caller| caller.join().unwrap().unwrap().expect("a summary"))
            .collect()
    });
    assert!(results.iter().all(|summary| summary.indexed == 1));
    assert_eq!(everything(backend, "gallery").total, 1);

    // A file added afterwards is not picked up: the result is replayed.
    core.write_image("two.png");
    let replay = backend.scan_startup_roots().unwrap().unwrap();
    assert_eq!(replay.indexed, 1);
    assert_eq!(everything(backend, "after").total, 1);
    drop(subscription);

    // Four callers and a replay published the progress of exactly one scan.
    let startup = seen.lock().unwrap().clone();
    fs::remove_file(core.media_dir().join("two.png")).unwrap();
    let (one_scan, subscription) = phases(backend);
    backend.rescan_all_roots().unwrap();
    drop(subscription);
    let ends = |phases: &[String]| phases.iter().filter(|phase| *phase == "cleanup").count();
    // A scan publishes `cleanup` once per root; `scanning` only when it had to
    // wait for an indexing worker.
    assert_eq!(ends(&one_scan.lock().unwrap()), 1);
    assert_eq!(
        ends(&startup),
        ends(&one_scan.lock().unwrap()),
        "{startup:?}"
    );
}

// Thumbnails.

#[test]
fn get_video_tool_status_reports_missing_tools() {
    let core = TempCore::start();

    let status = core.backend().get_video_tool_status().unwrap();

    // The temporary core has no ffmpeg; ffprobe is looked up on the machine.
    assert!(!status.ffmpeg_available);
}

#[test]
fn render_all_thumbnails_renders_every_image_and_reports_progress() {
    let core = library(3);
    let backend = core.backend();
    let (seen, subscription) = phases(backend);

    let summary = backend.render_all_thumbnails().unwrap();
    drop(subscription);

    assert_eq!((summary.generated, summary.failed), (3, 0));
    assert_eq!(summary.total, 3);
    assert!(!summary.cancelled);
    assert_eq!(
        seen.lock().unwrap().first().map(String::as_str),
        Some("thumbs-start")
    );
    assert_eq!(
        seen.lock().unwrap().last().map(String::as_str),
        Some("thumbs-done")
    );
    let details = backend
        .get_asset_details(everything(backend, "gallery").items[0].id)
        .unwrap()
        .unwrap();
    let thumb = details.thumb_path.expect("the thumbnail is recorded");
    assert!(core.thumbs_dir().is_dir());
    assert!(Path::new(&thumb).starts_with(core.thumbs_dir()));
    assert!(is_jpeg(&fs::read(thumb).unwrap()));
}

#[test]
fn render_failed_thumbnails_retries_only_failed_ones() {
    let core = TempCore::start();
    core.write_image("good.png");
    fs::write(core.media_dir().join("broken.png"), b"not a png").unwrap();
    let backend = core.backend();
    backend
        .scan_folder(TempCore::text(&core.media_dir()))
        .unwrap();
    let first = backend.render_all_thumbnails().unwrap();
    assert_eq!((first.generated, first.failed), (1, 1));
    let (seen, subscription) = phases(backend);

    let retry = backend.render_failed_thumbnails().unwrap();
    drop(subscription);

    assert_eq!(retry.total, 1);
    assert_eq!((retry.generated, retry.failed), (0, 1));
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|phase| phase == "thumbs-failed-done"));
}

/// Writes `name` in the media directory with the system ffmpeg: `sources`
/// (lavfi inputs) one after the other.
fn ffmpeg_media(ffmpeg: &Path, core: &TempCore, name: &str, sources: &[&str], codec: &[&str]) {
    let mut command = std::process::Command::new(ffmpeg);
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    for source in sources {
        command.args(["-f", "lavfi", "-i", source]);
    }
    let concat = format!("concat=n={}:v=1:a=0", sources.len());
    let status = command
        .args(["-filter_complex", &concat])
        .args(codec)
        .arg("-y")
        .arg(core.media_dir().join(name))
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg could not write {name}");
}

#[test]
fn rerender_video_thumbnails_draws_videos_and_gifs_again_and_leaves_pictures() {
    let ffmpeg = Path::new("/usr/bin/ffmpeg");
    if !ffmpeg.is_file() {
        return;
    }
    let core = TempCore::start_with_ffmpeg(ffmpeg);
    core.write_image("picture.png");
    // Both open on black, then show a test picture.
    ffmpeg_media(
        ffmpeg,
        &core,
        "intro.mp4",
        &[
            "color=c=black:s=160x120:r=10:d=12",
            "testsrc2=s=160x120:r=10:d=6",
        ],
        &["-g", "10", "-c:v", "mpeg4", "-pix_fmt", "yuv420p"],
    );
    ffmpeg_media(
        ffmpeg,
        &core,
        "intro.gif",
        &[
            "color=c=black:s=64x48:r=10:d=0.3",
            "testsrc2=s=64x48:r=10:d=0.3",
        ],
        &[],
    );
    let backend = core.backend();
    backend
        .scan_folder(TempCore::text(&core.media_dir()))
        .unwrap();
    let first = backend.render_all_thumbnails().unwrap();
    assert_eq!((first.total, first.generated, first.failed), (3, 3, 0));
    let gallery = everything(backend, "gallery").items;
    let thumb_of = |name: &str| -> String {
        let id = gallery
            .iter()
            .find(|item| item.file_name == name)
            .expect("indexed")
            .id;
        backend
            .get_asset_details(id)
            .unwrap()
            .unwrap()
            .thumb_path
            .expect("a recorded thumbnail")
    };
    let picture = thumb_of("picture.png");
    let picture_bytes = fs::read(&picture).unwrap();
    let picture_modified = fs::metadata(&picture).unwrap().modified().unwrap();
    // Stand-ins for thumbnails drawn before the flat-frame rule.
    for name in ["intro.mp4", "intro.gif"] {
        fs::write(thumb_of(name), b"an older thumbnail").unwrap();
    }
    let (seen, subscription) = phases(backend);

    let summary = backend.rerender_video_thumbnails().unwrap();
    drop(subscription);

    assert_eq!(
        (
            summary.total,
            summary.processed,
            summary.generated,
            summary.failed,
            summary.later_frame,
            summary.flat_fallback,
            summary.cancelled
        ),
        (2, 2, 2, 0, 2, 0, false)
    );
    for name in ["intro.mp4", "intro.gif"] {
        assert!(is_jpeg(&fs::read(thumb_of(name)).unwrap()), "{name}");
    }
    assert_eq!(fs::read(&picture).unwrap(), picture_bytes);
    assert_eq!(
        fs::metadata(&picture).unwrap().modified().unwrap(),
        picture_modified
    );
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.first().map(String::as_str),
        Some("thumbs-rerender-start")
    );
    assert_eq!(
        seen.last().map(String::as_str),
        Some("thumbs-rerender-done")
    );
    assert!(seen.iter().any(|phase| phase == "thumbs-rerender"));
    // One file per asset: no temporary file is left.
    assert_eq!(fs::read_dir(core.thumbs_dir()).unwrap().count(), 3);
}

#[test]
fn rerender_video_thumbnails_of_a_library_without_videos_or_gifs_renders_nothing() {
    let core = library(2);
    let summary = core.backend().rerender_video_thumbnails().unwrap();
    assert_eq!(
        (summary.total, summary.processed, summary.generated),
        (0, 0, 0)
    );
    assert!(!summary.cancelled);
}

#[test]
fn cancel_render_all_thumbnails_answers_false_when_no_render_runs() {
    let core = library(1);

    assert_eq!(core.backend().cancel_render_all_thumbnails(), Ok(false));
}

#[test]
fn clear_all_thumbnails_removes_the_files_and_reports_progress() {
    let core = library(2);
    let backend = core.backend();
    backend.render_all_thumbnails().unwrap();
    let (seen, subscription) = phases(backend);

    let removed = backend.clear_all_thumbnails().unwrap();
    drop(subscription);

    assert_eq!(removed, 2);
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .all(|phase| phase == "thumbs-clear"));
    assert!(!seen.lock().unwrap().is_empty());
    let asset = &everything(backend, "gallery").items[0];
    assert_eq!(
        backend
            .get_asset_details(asset.id)
            .unwrap()
            .unwrap()
            .thumb_path,
        None
    );
    // The source files of the temporary root are untouched.
    assert!(core.media_dir().join("image-00.png").is_file());
}

#[test]
fn request_thumbnail_renders_on_demand_and_then_serves_the_file() {
    let core = library(1);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items.remove(0);

    let ThumbnailReply::Ready(rendered) = thumbnail(backend, visible(&asset)) else {
        panic!("the first request renders the thumbnail");
    };
    assert!(is_jpeg(&rendered.bytes));
    assert_eq!(rendered.version, asset.thumb_version);

    let ThumbnailReply::Ready(served) = thumbnail(backend, visible(&asset)) else {
        panic!("the second request serves the file");
    };
    assert_eq!(served, rendered);

    // A cached-only request and a prefetch are served from the same file.
    for (cached_only, prefetch) in [(true, false), (false, true)] {
        let request = ThumbnailRequest {
            cached_only,
            prefetch,
            ..visible(&asset)
        };
        assert_eq!(
            thumbnail(backend, request),
            ThumbnailReply::Ready(rendered.clone())
        );
    }
}

#[test]
fn request_thumbnail_serves_the_current_picture_for_a_stale_version() {
    let core = library(1);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items.remove(0);
    let stale = ThumbnailRequest {
        version: "0000000000000000".into(),
        ..visible(&asset)
    };

    let ThumbnailReply::Ready(image) = thumbnail(backend, stale) else {
        panic!("a stale version still gets the current picture");
    };

    assert_eq!(image.version, asset.thumb_version);
}

#[test]
fn request_thumbnail_answers_not_found_without_rendering_when_cached_only() {
    let core = library(1);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items.remove(0);
    let cached_only = ThumbnailRequest {
        cached_only: true,
        ..visible(&asset)
    };

    assert_eq!(thumbnail(backend, cached_only), ThumbnailReply::NotFound);
    assert_eq!(
        backend
            .get_asset_details(asset.id)
            .unwrap()
            .unwrap()
            .thumb_path,
        None,
        "a cached-only miss must not render"
    );
}

#[test]
fn request_thumbnail_answers_not_found_for_an_unknown_asset_and_a_broken_source() {
    let core = TempCore::start();
    fs::write(core.media_dir().join("broken.png"), b"not a png").unwrap();
    let backend = core.backend();
    backend
        .scan_folder(TempCore::text(&core.media_dir()))
        .unwrap();
    let broken = everything(backend, "gallery").items.remove(0);

    assert_eq!(
        thumbnail(backend, visible(&broken)),
        ThumbnailReply::NotFound
    );
    let unknown = ThumbnailRequest {
        asset_id: 9_999_999,
        ..visible(&broken)
    };
    assert_eq!(thumbnail(backend, unknown), ThumbnailReply::NotFound);
}

#[test]
fn request_thumbnail_refuses_a_malformed_request() {
    let core = library(1);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items.remove(0);

    for request in [
        ThumbnailRequest {
            asset_id: 0,
            ..visible(&asset)
        },
        ThumbnailRequest {
            version: "../thumbs/x.jpg".into(),
            ..visible(&asset)
        },
    ] {
        assert_eq!(thumbnail(backend, request), ThumbnailReply::BadRequest);
    }
}

#[test]
fn many_thumbnail_requests_at_once_are_all_answered() {
    let core = library(24);
    let backend = core.backend();
    let assets = everything(backend, "gallery").items;
    let (sender, receiver) = mpsc::channel();

    for asset in &assets {
        let sender = sender.clone();
        let asset_id = asset.id;
        backend.request_thumbnail(
            visible(asset),
            ThumbnailResponder::new(move |reply| {
                let _ = sender.send((asset_id, reply));
            }),
        );
    }

    let mut answered = Vec::new();
    for _ in &assets {
        let (asset_id, reply) = receiver
            .recv_timeout(WAIT)
            .expect("every request is answered");
        assert!(
            matches!(&reply, ThumbnailReply::Ready(image) if is_jpeg(&image.bytes)),
            "asset {asset_id}: {reply:?}"
        );
        answered.push(asset_id);
    }
    answered.sort_unstable();
    let mut expected = ids(&assets);
    expected.sort_unstable();
    assert_eq!(answered, expected);
}

// The not-ready window.

#[test]
fn a_backend_without_its_core_answers_unavailable_and_not_ready() {
    let backend = CoreBackend::starting();
    assert!(!backend.is_ready());

    let request = ThumbnailRequest {
        asset_id: 1,
        version: "0123456789abcdef".into(),
        cached_only: false,
        prefetch: false,
        retry: 0,
    };
    assert_eq!(thumbnail(&backend, request), ThumbnailReply::Unavailable);

    let error = backend.list_scan_roots().unwrap_err();
    assert_eq!(error.kind(), BackendErrorKind::NotReady);
    assert_eq!(error.i18n_key(), Some("common.loading"));
    assert_eq!(
        backend.scan_startup_roots().unwrap_err().kind(),
        BackendErrorKind::NotReady
    );
    assert_eq!(
        backend
            .start_asset_query(AssetQueryRequest::new("owner", 1))
            .unwrap_err()
            .kind(),
        BackendErrorKind::NotReady
    );
    assert_eq!(
        backend.cancel_render_all_thumbnails().unwrap_err().kind(),
        BackendErrorKind::NotReady
    );
}

#[test]
fn a_tile_requested_during_startup_gets_its_picture_once_the_core_is_attached() {
    let core = library(1);
    let asset = everything(core.backend(), "gallery").items.remove(0);
    // A second backend over the same profile that has not been attached yet
    // stands for the application before its startup has finished.
    let starting = CoreBackend::starting();
    let executor = Arc::new(ThreadExecutor::new());
    let mut driver = Driver::new(
        ThumbnailPipeline::new(),
        ThumbnailFetcher::new(Arc::new(starting.clone())),
        Arc::clone(&executor) as Arc<dyn Executor>,
    );
    let key = ThumbnailKey::new(asset.id, asset.thumb_version.clone());

    driver.handle(ThumbnailInput::Request {
        key: key.clone(),
        mode: ThumbnailMode::Visible,
    });
    // The first answer is Unavailable; the model schedules its quick retry.
    assert!(driver.pump_one(WAIT));
    assert!(driver.model_mut().take_events().is_empty());

    core.attach_to(&starting).expect("attach the started core");
    assert!(starting.is_ready());
    assert!(matches!(
        core.attach_to(&starting),
        Err(AttachError::AlreadyAttached)
    ));

    let mut events = Vec::new();
    while events.is_empty() {
        assert!(driver.pump_one(WAIT), "the retry is answered");
        events = driver.model_mut().take_events();
    }
    assert!(matches!(
        &events[..],
        [ThumbnailEvent::Ready { key: ready, image, current: true }]
            if *ready == key && is_jpeg(&image.bytes)
    ));
}

// Library transfer and maintenance.

#[test]
fn export_tags_csv_and_import_tags_csv_carry_tags_between_libraries() {
    let core = library(2);
    let backend = core.backend();
    let session = everything(backend, "gallery");
    backend
        .set_asset_tags(session.items[0].id, vec!["cat".into(), "trip".into()], None)
        .unwrap();
    let csv = out_file(&core, "tags.zip");

    let exported = backend.export_tags_csv(csv.clone()).unwrap();
    assert!(exported.rows >= 1);
    assert!(Path::new(&csv).is_file());

    backend
        .set_asset_tags(session.items[0].id, Vec::new(), None)
        .unwrap();
    assert!(tags_of(backend, session.items[0].id).is_empty());
    let imported = backend.import_tags_csv(csv).unwrap();

    assert!(imported.assets_updated >= 1);
    let mut restored = tags_of(backend, session.items[0].id);
    restored.sort_unstable();
    assert_eq!(restored, ["cat", "trip"]);
    assert!(backend
        .import_tags_csv(out_file(&core, "missing.csv"))
        .is_err());
}

// The archive of an export carries the tag definitions: a category with colours, a tag
// with its category, colours and icon, a link between two tags and a tag without media.
// A second library gets them, the counters say so, and a repeated import changes nothing.
#[test]
fn a_tags_archive_carries_the_definitions_into_another_library() {
    let source = library(2);
    let backend = source.backend();
    let session = everything(backend, "gallery");
    let tagged_name = session.items[0].file_name.clone();
    backend
        .set_asset_tags(session.items[0].id, vec!["dog".into()], None)
        .unwrap();
    let pets = backend
        .create_tag_category("Pets".into(), Some(0x0000_00ff), Some(0xffcc_0080))
        .unwrap();
    let dog = tag_id(backend, "dog");
    backend.set_tag_category(dog, Some(pets.id)).unwrap();
    backend
        .update_tag_style(dog, Some(0x1122_33ff), Some(0x4455_66ff))
        .unwrap();
    backend
        .set_tag_icon(dog, TempCore::text(&source.write_image("icon.png")))
        .unwrap();
    backend
        .set_tag_meta_tags(dog, vec!["animal".into()])
        .unwrap();
    backend.create_tag("loose".into(), None).unwrap();
    let archive = out_file(&source, "tags.zip");

    let exported = backend.export_tags_csv(archive.clone()).unwrap();
    assert!(exported.rows >= 1);
    // The archive names its definitions: dog, its meta-tag animal and the tag without media.
    assert_eq!(
        (
            exported.categories,
            exported.tags,
            exported.icons,
            exported.links
        ),
        (1, 3, 1, 1)
    );
    let bytes = fs::read(&archive).unwrap();
    assert!(
        bytes.starts_with(b"PK\x03\x04"),
        "the export is a ZIP archive"
    );

    let target = library(2);
    let other = target.backend();
    let imported = other.import_tags_csv(archive.clone()).unwrap();
    assert_eq!(imported.rows_read, exported.rows);
    assert!(imported.assets_updated >= 1);
    assert_eq!(
        (
            imported.categories_created,
            imported.categories_updated,
            imported.tags_created,
            imported.tags_updated,
            imported.icons_set,
            imported.links_added,
            imported.links_skipped,
        ),
        (1, 0, 3, 0, 1, 1, 0)
    );

    let categories = other.list_tag_categories().unwrap();
    assert_eq!(categories.len(), 1);
    assert_eq!(categories[0].name, "Pets");
    assert_eq!(
        (categories[0].text_color, categories[0].bg_color),
        (Some(0x0000_00ff), Some(0xffcc_0080))
    );
    let imported_dog = other
        .get_tag_definition(tag_id(other, "dog"))
        .unwrap()
        .expect("the tag came with the archive")
        .tag;
    assert_eq!(imported_dog.category_id, Some(categories[0].id));
    assert_eq!(
        (imported_dog.text_color, imported_dog.bg_color),
        (Some(0x1122_33ff), Some(0x4455_66ff))
    );
    assert!(imported_dog.icon_version.is_some());
    let links = other.get_tag_links(imported_dog.id).unwrap();
    assert_eq!(
        links
            .meta_tags
            .iter()
            .map(|tag| tag.name.as_str())
            .collect::<Vec<_>>(),
        ["animal"]
    );
    assert!(other
        .get_tag_definition(tag_id(other, "loose"))
        .unwrap()
        .is_some());
    let target_session = everything(other, "gallery");
    let imported_asset = target_session
        .items
        .iter()
        .find(|item| item.file_name == tagged_name)
        .expect("matching asset in target library");
    assert_eq!(tags_of(other, imported_asset.id), ["dog"]);

    // The file only fills gaps: a second import adds nothing.
    let again = other.import_tags_csv(archive).unwrap();
    assert_eq!(
        (
            again.categories_created,
            again.categories_updated,
            again.tags_created,
            again.tags_updated,
            again.icons_set,
            again.links_added,
            again.links_skipped,
        ),
        (0, 0, 0, 0, 0, 0, 0)
    );
}

#[test]
fn clear_library_data_empties_the_library_and_keeps_the_source_files() {
    let core = library(2);
    let backend = core.backend();
    backend.render_all_thumbnails().unwrap();
    let (seen, subscription) = phases(backend);

    let summary = backend.clear_library_data().unwrap();
    drop(subscription);

    assert_eq!(
        (
            summary.removed_assets,
            summary.removed_roots,
            summary.removed_thumbnails
        ),
        (2, 1, 2)
    );
    assert!(backend.list_scan_roots().unwrap().is_empty());
    assert_eq!(everything(backend, "gallery").total, 0);
    assert!(core.media_dir().join("image-00.png").is_file());
    let seen = seen.lock().unwrap();
    assert_eq!(seen.first().map(String::as_str), Some("library-clear"));
    assert_eq!(seen.last().map(String::as_str), Some("library-clear-done"));
}

#[test]
fn a_database_bundle_is_exported_inspected_and_restored() {
    let core = library(2);
    let backend = core.backend();
    let asset = everything(backend, "gallery").items[0].id;
    backend
        .set_asset_tags(asset, vec!["kept".into()], None)
        .unwrap();
    backend.render_all_thumbnails().unwrap();
    let bundle = out_file(&core, "backup.zip");

    let exported = backend.export_db_bundle(bundle.clone()).unwrap();
    assert!(exported.copied_files >= 1);
    assert_eq!(exported.copied_thumbnails, 2);

    let inspection = backend.inspect_db_bundle(bundle.clone()).unwrap();
    assert_eq!(inspection.roots.len(), 1);
    assert_eq!(Path::new(&inspection.roots[0]), core.media_dir());
    assert!(!inspection.requires_mapping);
    assert!(inspection.format_version.is_some());

    // Change the library, then restore the bundle over it.
    backend
        .set_asset_tags(asset, vec!["changed".into()], None)
        .unwrap();
    let restored = backend
        .import_db_bundle(bundle, Vec::<DbRootMapping>::new())
        .unwrap();

    assert!(restored.restored_files >= 1);
    assert_eq!(restored.restored_thumbnails, 2);
    let session = everything(backend, "restored");
    assert_eq!(session.total, 2);
    let tagged: Vec<_> = session
        .items
        .iter()
        .map(|item| tags_of(backend, item.id))
        .filter(|tags| !tags.is_empty())
        .collect();
    assert_eq!(tagged, [["kept"]]);
    assert!(backend
        .inspect_db_bundle(out_file(&core, "missing.zip"))
        .is_err());
}

// Progress.

#[test]
fn subscribe_progress_delivers_only_while_the_subscription_lives() {
    let core = TempCore::start();
    core.write_image("one.png");
    let backend = core.backend();
    let root = TempCore::text(&core.media_dir());

    // Subscribed before the call: the operation's first event is seen.
    let (seen, subscription) = phases(backend);
    backend.scan_folder(root).unwrap();
    let during = seen.lock().unwrap().clone();
    drop(subscription);
    backend.rescan_all_roots().unwrap();

    assert_eq!(during.last().map(String::as_str), Some("cleanup"));
    assert_eq!(*seen.lock().unwrap(), during);
}

// The executor boundary.

#[test]
fn no_workflow_lock_outlives_the_call_that_took_it() {
    let core = library(3);
    let backend = core.backend();
    let session = everything(backend, "gallery");

    // Each of these takes the scan lock, the thumbnail lock or the maintenance
    // gate inside the call. A delete fails at once with `libraryBusy` while the
    // scan lock is held, and a bundle export waits for every other operation, so
    // both succeeding right after proves that nothing was kept.
    backend.rescan_all_roots().unwrap();
    backend.render_all_thumbnails().unwrap();
    backend.clear_all_thumbnails().unwrap();
    assert!(matches!(
        thumbnail(backend, visible(&session.items[1])),
        ThumbnailReply::Ready(_)
    ));
    backend
        .export_db_bundle(out_file(&core, "after.zip"))
        .unwrap();
    backend.delete_asset(session.items[0].id).unwrap();
    backend.rescan_all_roots().unwrap();
    backend.clear_library_data().unwrap();
}

#[test]
fn calls_from_many_executor_threads_all_finish() {
    let core = library(6);
    let backend = core.backend().clone();
    let session = everything(&backend, "gallery");
    let executor = ThreadExecutor::new();
    let (sender, receiver) = mpsc::channel();
    let mut expected = 0;

    for round in 0..3 {
        for asset in &session.items {
            let (backend, sender, asset) = (backend.clone(), sender.clone(), asset.clone());
            expected += 1;
            executor.spawn(Box::new(move || {
                let outcome = match round {
                    0 => backend
                        .set_asset_tags(asset.id, vec![format!("tag-{}", asset.id)], None)
                        .map(|_| ()),
                    1 => backend.set_asset_favorite(asset.id, true),
                    _ => backend.get_asset_details(asset.id).map(|_| ()),
                };
                let _ = sender.send(outcome);
            }));
        }
        let (backend, sender) = (backend.clone(), sender.clone());
        expected += 1;
        executor.spawn(Box::new(move || {
            let outcome = match round {
                0 => backend.rescan_all_roots().map(|_| ()),
                1 => backend.render_all_thumbnails().map(|_| ()),
                _ => backend.find_duplicate_assets().map(|_| ()),
            };
            let _ = sender.send(outcome);
        }));
    }

    for _ in 0..expected {
        receiver
            .recv_timeout(WAIT)
            .expect("no call waits for a lock another task kept")
            .expect("the call succeeds");
    }
    assert!(executor.wait_until_quiet(WAIT));
}

/// `TempCore::seed_synthetic_library` gives the library the rows of the grid
/// baseline's seed: the running core sees them with its next query (the seed moves
/// the library revision), with the kinds, favourites and tags the measurements
/// filter by.
#[test]
fn the_synthetic_library_is_queried_like_an_indexed_one() {
    let core = TempCore::start();
    let backend = core.backend();
    assert_eq!(query(backend, AssetQueryRequest::new("seed", 1)).total, 0);

    core.seed_synthetic_library(2_000);
    let all = query(backend, AssetQueryRequest::new("seed", 2));
    assert_eq!(all.total, 2_000);
    assert_eq!(all.items.len(), 128);

    let mut generation = 2;
    let mut total = |change: &dyn Fn(&mut AssetQueryRequest)| {
        generation += 1;
        let mut request = AssetQueryRequest::new("seed", generation);
        change(&mut request);
        query(backend, request).total
    };
    // One video in 20, one favourite in 20, `common` on every fifth asset and
    // `rare` on every 200th.
    assert_eq!(total(&|request| request.kind = Some(MediaKind::Video)), 100);
    assert_eq!(total(&|request| request.favorites_only = true), 100);
    assert_eq!(
        total(&|request| request.tags_and = vec!["common".to_owned()]),
        400
    );
    assert_eq!(
        total(&|request| request.tags_and = vec!["rare".to_owned()]),
        10
    );
    assert_eq!(
        total(&|request| request.tags_not = vec!["common".to_owned()]),
        1_600
    );

    let roots = backend.list_scan_roots().expect("list the roots");
    assert_eq!(
        roots
            .iter()
            .map(|root| root.path.as_str())
            .collect::<Vec<_>>(),
        ["/synthetic/library"]
    );
    // The known tags: 2,000 of the vocabulary and the two the filters use.
    let tags = backend
        .list_tags(String::new(), 0, 100)
        .expect("list the tags");
    assert_eq!(tags.total, 2_002);
}

/// `backfill_animation_flags` is the core's backfill (ADR 0067): a scanned library
/// already has every flag, so a batch finds no work; an APNG has the path to play
/// from in its summary, and a still PNG none.
#[test]
fn backfill_animation_flags_finds_no_work_after_a_scan_that_read_the_flags() {
    let core = TempCore::start();
    core.write_image("still.png");
    let chunk = |name: &[u8], data: &[u8]| {
        let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(data);
        bytes.extend_from_slice(&[0; 4]);
        bytes
    };
    let mut apng = media_tagger_core::media_header::PNG_SIGNATURE.to_vec();
    apng.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
    apng.extend(chunk(b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]));
    apng.extend(chunk(b"IDAT", &[]));
    fs::write(core.media_dir().join("moving.png"), apng).expect("write the APNG");
    let backend = core.backend();
    backend
        .scan_folder(TempCore::text(&core.media_dir()))
        .expect("scan the media directory");
    let items = everything(backend, "image").items;
    let preview = |name: &str| {
        items
            .iter()
            .find(|asset| asset.file_name == name)
            .expect("indexed")
            .preview_path
            .clone()
    };
    assert!(preview("moving.png").is_some_and(|path| path.ends_with("moving.png")));
    assert_eq!(preview("still.png"), None);
    let batch = backend.backfill_animation_flags(0).expect("a batch");
    assert_eq!((batch.probed, batch.animated, batch.more), (0, 0, false));
}
