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

pub fn clear_all_thumbnails_service(
    state: &AppState,
    progress: &impl ProgressSink,
) -> Result<usize, String> {
    with_thumb_lock(state, |permit| {
        thumb_service::clear_all_thumbnails(state, permit, progress)
    })
    .map_err(|e| e.to_string())
}
