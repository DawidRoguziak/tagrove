//! Thumbnail maintenance use cases: tool status, bulk renders and clearing.
//! Called by `commands/thumbs.rs`.
//!
//! The thumb lock is taken here, inside the command's blocking task, so it is
//! never held across an await. Render services take the shared guard per
//! short section (`thumb_read_section`), not while waiting.

use crate::{
    app::{locks::with_thumb_lock, locks::with_thumb_operation, state::AppState},
    models::{ThumbnailRenderSummary, VideoToolStatus},
    services::{progress::ProgressSink, thumb_service},
    thumbs,
};

pub fn get_video_tool_status_service(state: &AppState) -> Result<VideoToolStatus, String> {
    let (ffmpeg_available, ffprobe_available) = thumbs::video_tool_status(&state.ffmpeg_path);
    Ok(VideoToolStatus {
        ffmpeg_available,
        ffprobe_available,
    })
}

pub fn render_all_thumbnails_service(
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<ThumbnailRenderSummary, String> {
    with_thumb_operation(state, |permit| {
        thumb_service::render_all_thumbnails(state, permit, progress)
    })
    .map_err(|e| e.to_string())
}

pub fn render_failed_thumbnails_service(
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<ThumbnailRenderSummary, String> {
    with_thumb_operation(state, |permit| {
        thumb_service::render_failed_thumbnails(state, permit, progress)
    })
    .map_err(|e| e.to_string())
}

/// Renders every video and GIF thumbnail again, replacing the current ones.
/// Shares the bulk coordinator (one bulk operation at a time) and the Stop
/// action (`cancel_render_all_thumbnails`) with the two renders above.
pub fn render_video_thumbnails_service(
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<ThumbnailRenderSummary, String> {
    with_thumb_operation(state, |permit| {
        thumb_service::render_video_thumbnails(state, permit, progress)
    })
    .map_err(|e| e.to_string())
}

pub fn clear_all_thumbnails_service(
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<usize, String> {
    with_thumb_lock(state, |permit| {
        thumb_service::clear_all_thumbnails(state, permit, progress)
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use crate::{db, test_support::app_state};

    use super::clear_all_thumbnails_service;

    #[test]
    fn clearing_all_thumbnails_reports_how_many_files_it_removed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = app_state(dir.path(), 1);
        let conn = db::open_connection(&state.db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");
        drop(conn);
        std::fs::create_dir_all(&state.thumbs_dir).expect("thumbs dir");
        let files: Vec<_> = (0..3)
            .map(|index| state.thumbs_dir.join(format!("thumb-{index}.jpg")))
            .collect();
        for file in &files {
            std::fs::write(file, b"thumb").expect("write thumbnail");
        }
        let sink =
            |_progress: crate::models::ScanProgress| -> crate::error::AppResult<()> { Ok(()) };

        assert_eq!(clear_all_thumbnails_service(&state, &sink), Ok(3));
        assert!(files.iter().all(|file| !file.exists()));
        assert_eq!(clear_all_thumbnails_service(&state, &sink), Ok(0));
    }
}
