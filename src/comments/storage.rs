use std::path::{Path, PathBuf};

use crate::comments::models::VideoCommentsArchive;
use crate::errors::AppError;

/// Validate that a TikTok video ID is strictly numeric before using it as a filename.
pub fn validate_video_id_filename(video_id: &str) -> Result<(), AppError> {
    if video_id.is_empty() || video_id.len() > 40 || !video_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::BadRequest(
            "Invalid TikTok video ID for comment file".to_string(),
        ));
    }
    Ok(())
}

/// Atomically persist a video's comments JSON archive to `<comments_dir>/<video_id>.json`.
/// Writes to a `.part` sibling file first and renames into place so crashes never leave truncated JSON.
pub async fn write_comments_archive_atomic(
    comments_dir: &Path,
    archive: &VideoCommentsArchive,
) -> Result<(PathBuf, u64), AppError> {
    validate_video_id_filename(&archive.video_id)?;
    tokio::fs::create_dir_all(comments_dir).await?;

    let final_path = comments_dir.join(format!("{}.json", archive.video_id));
    let tmp_path = comments_dir.join(format!("{}.json.part", archive.video_id));

    let payload = serde_json::to_vec(archive)
        .map_err(|e| AppError::internal(format!("Failed to serialize comments JSON: {e}")))?;
    let bytes_len = payload.len() as u64;

    tokio::fs::write(&tmp_path, &payload).await?;
    tokio::fs::rename(&tmp_path, &final_path).await?;
    Ok((final_path, bytes_len))
}
