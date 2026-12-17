use media_tagger_core::{app::state::AppState, db, models::NewAsset, services::thumb_service};
use std::{fs, path::Path, process::Command};

fn index_fixture(conn: &rusqlite::Connection, path: &Path, kind: &str) -> i64 {
    db::upsert_asset(
        conn,
        &NewAsset {
            path: path.to_string_lossy().into_owned(),
            kind: kind.into(),
            size_bytes: fs::metadata(path).unwrap().len() as i64,
            modified_at: 1,
            width: Some(32),
            height: Some(24),
            duration_ms: (kind == "video").then_some(500),
            thumb_path: None,
        },
    )
    .unwrap();
    conn.query_row(
        "SELECT id FROM assets WHERE path = ?1",
        [path.to_string_lossy().as_ref()],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn bulk_render_and_retry_publish_decodable_jpegs_for_temporary_media() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("media.db");
    let thumbs_dir = dir.path().join("thumbs");
    fs::create_dir(&thumbs_dir).unwrap();
    let conn = db::open_connection(&db_path).unwrap();
    db::init_schema(&conn).unwrap();
    let image = image::RgbImage::from_pixel(32, 24, image::Rgb([20, 160, 230]));
    let mut png_bytes = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    let mut prefailed = 0;
    for id in 0..36 {
        let source = dir.path().join(format!("image-{id}.png"));
        fs::write(&source, &png_bytes).unwrap();
        prefailed = index_fixture(&conn, &source, "image");
    }
    db::record_thumbnail_failure(&conn, prefailed, 1, Some("retry fixture")).unwrap();
    let gif = dir.path().join("animation.gif");
    image.save(&gif).unwrap();
    index_fixture(&conn, &gif, "gif");
    let video = dir.path().join("clip.mp4");
    let output = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=32x24:d=0.1:r=5",
            "-c:v",
            "mpeg4",
            "-threads",
            "1",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&video)
        .output()
        .expect("ffmpeg must be installed for the temporary-video smoke test");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    index_fixture(&conn, &video, "video");
    let corrupt = dir.path().join("repair.png");
    fs::write(&corrupt, b"invalid image").unwrap();
    index_fixture(&conn, &corrupt, "image");
    // Two workers: the property is every asset rendered and published, not the pool size.
    let state = media_tagger_core::test_support::app_state_at(&db_path, &thumbs_dir, 2);
    assert!(state.thumb_scheduler.is_healthy());
    let permit = state.database.admit().unwrap();
    // Thumbnail publication never bumps the library revision: open sessions stay current.
    let revision = db::current_library_revision(&conn).unwrap();
    let all = thumb_service::render_all_thumbnails(&state, &permit, &|_| Ok(())).unwrap();
    assert_eq!(
        (
            all.total,
            all.processed,
            all.generated,
            all.failed,
            all.skipped_failed
        ),
        (39, 39, 37, 1, 1)
    );
    assert!(!all.cancelled);
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM assets WHERE thumb_path IS NOT NULL",
            [],
            |row| row.get::<_, usize>(0)
        )
        .unwrap(),
        37
    );
    // Repair the decoder input without re-indexing, so Retry failed exercises
    // the same source-version failure markers as the failed first pass.
    fs::write(&corrupt, &png_bytes).unwrap();
    let retry = thumb_service::render_failed_thumbnails(&state, &permit, &|_| Ok(())).unwrap();
    assert_eq!(
        (retry.total, retry.processed, retry.generated, retry.failed),
        (2, 2, 2, 0)
    );
    assert_eq!(db::current_library_revision(&conn).unwrap(), revision);
    let mut statement = conn
        .prepare("SELECT thumb_path FROM assets ORDER BY id")
        .unwrap();
    let paths: Vec<String> = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(paths.len(), 39);
    for path in paths {
        assert!(Path::new(&path).starts_with(&state.thumbs_dir));
        let bytes = fs::read(path).unwrap();
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Jpeg
        );
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert!(decoded.width() > 0 && decoded.width() <= 390);
        assert!(decoded.height() > 0 && decoded.height() <= 390);
    }
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM thumbnail_failures", [], |row| row
            .get::<_, usize>(
            0
        ))
        .unwrap(),
        0
    );
    assert_eq!(fs::read_dir(&state.thumbs_dir).unwrap().count(), 39);
    eprintln!("Rendered 39 temporary image/GIF/video assets; decoded every published JPEG and verified SQLite paths and cleared failure markers.");
}

fn bulk_state(dir: &Path) -> AppState {
    media_tagger_core::test_support::app_state(dir, 2)
}

fn thumb_rows(conn: &rusqlite::Connection) -> Vec<(i64, Option<String>)> {
    let mut statement = conn
        .prepare("SELECT id, thumb_path FROM assets ORDER BY id")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn failure_ids(conn: &rusqlite::Connection) -> Vec<i64> {
    db::list_failed_thumbnail_asset_ids(conn).unwrap()
}

/// An indexed folder goes offline (an unmounted drive) between two Render all
/// runs and comes back before a third: the cached thumbnails, their paths and
/// their files survive, no failure marker is left behind, and nothing is
/// rendered again once the folder is back.
#[test]
fn render_all_keeps_cached_thumbnails_of_an_offline_folder_and_recovers_after_remount() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("thumbs")).unwrap();
    let drive = dir.path().join("drive");
    let offline = dir.path().join("drive-offline");
    fs::create_dir(&drive).unwrap();
    let conn = db::open_connection(&dir.path().join("media.db")).unwrap();
    db::init_schema(&conn).unwrap();
    let image = image::RgbImage::from_pixel(32, 24, image::Rgb([200, 40, 90]));
    let mut cached_ids = Vec::new();
    for id in 0..3 {
        let source = drive.join(format!("image-{id}.png"));
        image.save(&source).unwrap();
        cached_ids.push(index_fixture(&conn, &source, "image"));
    }
    // Indexed but absent on disk: without a cached thumbnail a missing source
    // is still a failure.
    let missing = drive.join("missing.png");
    image.save(&missing).unwrap();
    let missing_id = index_fixture(&conn, &missing, "image");
    fs::remove_file(&missing).unwrap();
    let state = bulk_state(dir.path());
    let permit = state.database.admit().unwrap();

    let first = thumb_service::render_all_thumbnails(&state, &permit, &|_| Ok(())).unwrap();
    assert_eq!((first.processed, first.generated, first.failed), (4, 3, 1));
    let rendered = thumb_rows(&conn);
    let cached: Vec<String> = rendered
        .iter()
        .filter(|(id, _)| cached_ids.contains(id))
        .map(|(_, path)| path.clone().expect("rendered path"))
        .collect();
    assert_eq!(cached.len(), 3);
    let modified: Vec<_> = cached
        .iter()
        .map(|path| fs::metadata(path).unwrap().modified().unwrap())
        .collect();
    assert_eq!(failure_ids(&conn), vec![missing_id]);

    fs::rename(&drive, &offline).unwrap();
    let offline_run = thumb_service::render_all_thumbnails(&state, &permit, &|_| Ok(())).unwrap();
    assert_eq!(
        (
            offline_run.processed,
            offline_run.generated,
            offline_run.failed,
            offline_run.skipped_failed,
            offline_run.stale
        ),
        (4, 3, 1, 0, 0)
    );
    assert_eq!(thumb_rows(&conn), rendered);
    for path in &cached {
        assert!(Path::new(path).is_file(), "{path} was removed");
    }
    assert_eq!(failure_ids(&conn), vec![missing_id]);

    fs::rename(&offline, &drive).unwrap();
    let remounted = thumb_service::render_all_thumbnails(&state, &permit, &|_| Ok(())).unwrap();
    assert_eq!(
        (
            remounted.generated,
            remounted.failed,
            remounted.skipped_failed
        ),
        (3, 1, 0)
    );
    assert_eq!(thumb_rows(&conn), rendered);
    for (path, before) in cached.iter().zip(modified) {
        assert_eq!(
            fs::metadata(path).unwrap().modified().unwrap(),
            before,
            "{path} was rendered again"
        );
    }
    assert_eq!(failure_ids(&conn), vec![missing_id]);
}

/// The core's flat-frame rule (ADR 0089) on a published thumbnail.
fn is_flat(path: &Path) -> bool {
    media_tagger_core::thumbs::is_flat_frame(&image::open(path).unwrap().to_rgb8())
}

/// Indexes an 18 s clip: 12 s of black, then 6 s of a test picture, one
/// keyframe per second.
fn index_black_intro_clip(ffmpeg: &Path, dir: &Path, conn: &rusqlite::Connection) -> i64 {
    let video = dir.join("black-intro.mp4");
    let output = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(["-f", "lavfi", "-i", "color=c=black:s=160x120:r=10:d=12"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=160x120:r=10:d=6"])
        .args(["-filter_complex", "concat=n=2:v=1:a=0"])
        .args(["-g", "10", "-c:v", "mpeg4", "-pix_fmt", "yuv420p", "-y"])
        .arg(&video)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    {
        db::upsert_asset(
            conn,
            &NewAsset {
                path: video.to_string_lossy().into_owned(),
                kind: "video".into(),
                size_bytes: fs::metadata(&video).unwrap().len() as i64,
                modified_at: 1,
                width: Some(160),
                height: Some(120),
                duration_ms: Some(18_000),
                thumb_path: None,
            },
        )
        .unwrap();
        conn.query_row(
            "SELECT id FROM assets WHERE path = ?1",
            [video.to_string_lossy().as_ref()],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
    }
}

/// Indexes a GIF of three black frames, then a red and white one.
fn index_black_first_gif(dir: &Path, conn: &rusqlite::Connection) -> i64 {
    let gif = dir.join("black-first.gif");
    {
        let mut encoder =
            image::codecs::gif::GifEncoder::new_with_speed(fs::File::create(&gif).unwrap(), 30);
        let black = image::RgbaImage::from_pixel(32, 24, image::Rgba([0, 0, 0, 255]));
        let picture = image::RgbaImage::from_fn(32, 24, |x, _| {
            if x < 16 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        for frame in [&black, &black, &black, &picture] {
            encoder
                .encode_frame(image::Frame::new(frame.clone()))
                .unwrap();
        }
    }
    index_fixture(conn, &gif, "gif")
}

fn published(rows: &[(i64, Option<String>)], id: i64) -> String {
    rows.iter()
        .find(|(row_id, _)| *row_id == id)
        .and_then(|(_, path)| path.clone())
        .expect("published thumbnail")
}

/// A clip or GIF that opens on a black frame is drawn from a later frame by the
/// bulk renderer, and the published thumbnails are not flat.
#[test]
fn render_all_draws_a_black_intro_clip_and_gif_from_a_later_picture() {
    let ffmpeg = Path::new("/usr/bin/ffmpeg");
    if !ffmpeg.is_file() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("thumbs")).unwrap();
    let conn = db::open_connection(&dir.path().join("media.db")).unwrap();
    db::init_schema(&conn).unwrap();
    let video_id = index_black_intro_clip(ffmpeg, dir.path(), &conn);
    let gif_id = index_black_first_gif(dir.path(), &conn);

    let state = bulk_state(dir.path());
    let permit = state.database.admit().unwrap();
    let summary = thumb_service::render_all_thumbnails(&state, &permit, &|_| Ok(())).unwrap();
    assert_eq!(
        (summary.total, summary.generated, summary.failed),
        (2, 2, 0)
    );

    assert_eq!((summary.later_frame, summary.flat_fallback), (2, 0));

    let rows = thumb_rows(&conn);
    for id in [video_id, gif_id] {
        let path = published(&rows, id);
        let path = Path::new(&path);
        assert!(path.starts_with(&state.thumbs_dir));
        assert!(!is_flat(path), "{} is flat", path.display());
    }
    // The temporary files of the search are gone: one file per asset.
    assert_eq!(fs::read_dir(&state.thumbs_dir).unwrap().count(), 2);
}

/// Render all, then the forced re-render of every video and GIF over a library
/// whose clip and GIF thumbnails are flat (drawn before the flat-frame rule):
/// both are drawn again from a later picture in place, and the picture's
/// thumbnail and row are left alone.
#[test]
fn rerendering_video_and_gif_thumbnails_replaces_flat_ones_and_leaves_pictures() {
    let ffmpeg = Path::new("/usr/bin/ffmpeg");
    if !ffmpeg.is_file() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("thumbs")).unwrap();
    let conn = db::open_connection(&dir.path().join("media.db")).unwrap();
    db::init_schema(&conn).unwrap();
    let picture = dir.path().join("picture.png");
    image::RgbImage::from_fn(64, 48, |x, y| {
        image::Rgb([(x * 4) as u8, (y * 5) as u8, 128])
    })
    .save(&picture)
    .unwrap();
    let picture_id = index_fixture(&conn, &picture, "image");
    let video_id = index_black_intro_clip(ffmpeg, dir.path(), &conn);
    let gif_id = index_black_first_gif(dir.path(), &conn);
    let state = bulk_state(dir.path());
    let permit = state.database.admit().unwrap();

    let first = thumb_service::render_all_thumbnails(&state, &permit, &|_| Ok(())).unwrap();
    assert_eq!((first.total, first.generated, first.failed), (3, 3, 0));
    let rows_before = thumb_rows(&conn);
    let picture_thumb = published(&rows_before, picture_id);
    let picture_bytes = fs::read(&picture_thumb).unwrap();
    let picture_modified = fs::metadata(&picture_thumb).unwrap().modified().unwrap();
    // Thumbnails of the earlier rule: the black first frame.
    for id in [video_id, gif_id] {
        image::RgbImage::new(390, 220)
            .save_with_format(published(&rows_before, id), image::ImageFormat::Jpeg)
            .unwrap();
        assert!(is_flat(Path::new(&published(&rows_before, id))));
    }

    let summary = thumb_service::render_video_thumbnails(&state, &permit, &|_| Ok(())).unwrap();
    assert_eq!(
        (
            summary.total,
            summary.processed,
            summary.generated,
            summary.failed,
            summary.stale,
            summary.later_frame,
            summary.flat_fallback,
            summary.cancelled
        ),
        (2, 2, 2, 0, 0, 2, 0, false)
    );
    // The rows keep their paths: the files were replaced in place.
    assert_eq!(thumb_rows(&conn), rows_before);
    for id in [video_id, gif_id] {
        let path = published(&rows_before, id);
        assert!(!is_flat(Path::new(&path)), "{path} is still flat");
    }
    assert_eq!(fs::read(&picture_thumb).unwrap(), picture_bytes);
    assert_eq!(
        fs::metadata(&picture_thumb).unwrap().modified().unwrap(),
        picture_modified
    );
    // One file per asset: no temporary file of the forced renders is left.
    assert_eq!(fs::read_dir(&state.thumbs_dir).unwrap().count(), 3);
}
