use std::collections::HashSet;
use std::convert::Infallible;
use std::io::SeekFrom;

use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        Response,
    },
    Json,
};
use axum_extra::extract::CookieJar;
use chrono::Utc;
use futures::stream::Stream;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::api::AppState;
use crate::auth::{require_user, verify_origin};
use crate::encoding::ffmpeg::EncodingMode;
use crate::errors::AppError;
use crate::storage::unique_folder_name;
use crate::tiktok::discovery::{validate_collection_url, validate_profile_url};

#[derive(Debug, Deserialize)]
pub struct CreateJobCollection {
    pub collection_id: String,
    pub name: String,
    pub collection_url: String,
    #[serde(default)]
    pub is_favorites: bool,
    #[serde(default)]
    pub video_count: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateJobRequest {
    pub profile_url: String,
    pub collections: Vec<CreateJobCollection>,
    /// Optional encoding mode. When omitted, defaults strictly to `preserve_source` (NO compression).
    #[serde(default)]
    pub encoding_mode: Option<EncodingMode>,
    /// Optional maximum size per individual video in decimal MB (1 MB = 1,000,000 bytes).
    pub max_video_size_mb: Option<f64>,
    /// Archive publicly accessible text comments and replies (defaults to true).
    #[serde(default)]
    pub include_comments: Option<bool>,
    /// Prefer H.264/AVC and convert H.265/non-H.264 videos to H.264 yuv420p for maximum compatibility.
    #[serde(default)]
    pub avoid_h265: bool,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct JobSummary {
    pub id: String,
    pub profile_url: String,
    pub profile_username: String,
    pub encoding_mode: String,
    pub max_video_size_bytes: Option<i64>,
    pub include_comments: bool,
    pub avoid_h265: bool,
    pub status: String,
    pub stage_message: String,
    pub current_collection: Option<String>,
    pub current_video: Option<String>,
    pub total_collections: i64,
    pub total_videos: i64,
    pub completed_videos: i64,
    pub failed_videos: i64,
    pub comments_complete_videos: i64,
    pub comments_partial_videos: i64,
    pub comments_unavailable_videos: i64,
    pub comments_failed_videos: i64,
    pub total_text_comments: i64,
    pub total_replies_retrieved: i64,
    pub archive_size_bytes: Option<i64>,
    pub archive_ready: bool,
    pub archive_validated: bool,
    pub overall_progress: f64,
    pub video_progress: f64,
    pub comment_progress: f64,
    pub packaging_progress: f64,
    pub error_summary: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub artifacts_expire_at: Option<String>,
    pub artifacts_deleted_at: Option<String>,
    pub artifacts_status: String,
}

#[derive(Debug, Serialize)]
pub struct JobCollectionDto {
    pub id: String,
    pub collection_id: String,
    pub name: String,
    pub folder_name: String,
    pub is_favorites: bool,
    pub position: i64,
    pub reported_video_count: i64,
    pub discovered_video_count: i64,
    pub status: String,
}

#[derive(Debug, Serialize)]
pub struct JobVideoFailureDto {
    pub video_id: String,
    pub collection_name: String,
    pub title: String,
    pub error_message: String,
}

#[derive(Debug, Serialize, Default)]
pub struct JobPipelineCounts {
    pub queued_download: i64,
    pub downloading: i64,
    pub queued_compression: i64,
    pub encoding: i64,
    pub completed: i64,
    pub failed: i64,
    pub comments_pending: i64,
    pub comments_fetching: i64,
    pub comments_complete: i64,
    pub comments_partial: i64,
    pub comments_unavailable: i64,
    pub comments_failed: i64,
    pub comments_skipped: i64,
}

#[derive(Debug, Serialize)]
pub struct JobDetailResponse {
    #[serde(flatten)]
    pub job: JobSummary,
    pub collections: Vec<JobCollectionDto>,
    pub failures: Vec<JobVideoFailureDto>,
    pub pipeline: JobPipelineCounts,
}

pub async fn create_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(payload): Json<CreateJobRequest>,
) -> Result<(StatusCode, Json<JobSummary>), AppError> {
    let user = require_user(&state.pool, &jar).await?;
    verify_origin(&headers, state.config.public_origin.as_deref())?;

    let normalized = validate_profile_url(&payload.profile_url)?;
    if payload.collections.is_empty() {
        return Err(AppError::BadRequest(
            "Select at least one Collection to archive.".to_string(),
        ));
    }
    if payload.collections.len() > 200 {
        return Err(AppError::BadRequest(
            "Too many Collections selected in a single job.".to_string(),
        ));
    }

    // Validate optional per-video size limit (decimal MB: 1 MB = 1,000,000 bytes)
    let max_size_bytes: Option<i64> = match payload.max_video_size_mb {
        None => None,
        Some(mb) if !mb.is_finite() || mb <= 0.0 => {
            return Err(AppError::BadRequest(
                "Maximum video size must be a positive number in MB.".to_string(),
            ));
        }
        Some(mb) if mb < 0.25 => {
            return Err(AppError::BadRequest(
                "Maximum video size must be at least 0.25 MB.".to_string(),
            ));
        }
        Some(mb) if mb > 2048.0 => {
            return Err(AppError::BadRequest(
                "Maximum video size cannot exceed 2048 MB per video.".to_string(),
            ));
        }
        Some(mb) => Some((mb * 1_000_000.0).round() as i64),
    };

    for col in &payload.collections {
        validate_collection_url(&col.collection_url)?;
        if col.collection_id.is_empty() || !col.collection_id.chars().all(|c| c.is_ascii_digit()) {
            return Err(AppError::BadRequest("Invalid collection identifier".into()));
        }
    }

    let job_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let total_reported: i64 = payload
        .collections
        .iter()
        .map(|c| c.video_count.max(0))
        .sum();

    let mut tx = state.pool.begin().await?;
    let resolved_encoding_mode = payload
        .encoding_mode
        .unwrap_or(EncodingMode::PreserveSource);
    let include_comments = payload.include_comments.unwrap_or(true);
    let avoid_h265 = payload.avoid_h265;

    sqlx::query(
        r#"
        INSERT INTO jobs (
            id, user_id, profile_url, profile_username, encoding_mode, max_video_size_bytes,
            include_comments, avoid_h265, status, stage_message, total_collections, total_videos, created_at, updated_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'queued', 'Queued and waiting for worker...', ?, ?, ?, ?)
        "#,
    )
    .bind(&job_id)
    .bind(&user.id)
    .bind(&normalized.canonical_url)
    .bind(&normalized.username)
    .bind(resolved_encoding_mode.as_str())
    .bind(max_size_bytes)
    .bind(if include_comments { 1 } else { 0 })
    .bind(if avoid_h265 { 1 } else { 0 })
    .bind(payload.collections.len() as i64)
    .bind(total_reported)
    .bind(&now)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    let mut used_folders = HashSet::new();
    let mut seen_cols = HashSet::new();
    let mut pos = 0i64;
    for col in &payload.collections {
        if !seen_cols.insert(col.collection_id.clone()) {
            continue;
        }
        pos += 1;
        let folder_name = unique_folder_name(&col.name, &mut used_folders);
        let jc_id = Uuid::new_v4().to_string();
        sqlx::query(
            r#"
            INSERT INTO job_collections (
                id, job_id, collection_id, name, folder_name, collection_url,
                is_favorites, position, reported_video_count, status
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending')
            "#,
        )
        .bind(&jc_id)
        .bind(&job_id)
        .bind(&col.collection_id)
        .bind(col.name.trim())
        .bind(&folder_name)
        .bind(col.collection_url.trim())
        .bind(if col.is_favorites { 1 } else { 0 })
        .bind(pos)
        .bind(col.video_count.max(0))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    state.worker.wake();

    let summary = fetch_job_summary(&state.pool, &user.id, &job_id).await?;
    Ok((StatusCode::CREATED, Json(summary)))
}

pub async fn list_jobs(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<Vec<JobSummary>>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    let rows = sqlx::query_as::<_, JobSummary>(
        r#"
        SELECT id, profile_url, profile_username, encoding_mode, max_video_size_bytes,
               include_comments, avoid_h265, status, stage_message, current_collection, current_video,
               total_collections, total_videos, completed_videos, failed_videos,
               comments_complete_videos, comments_partial_videos, comments_unavailable_videos,
               comments_failed_videos, total_text_comments, total_replies_retrieved,
               archive_size_bytes, archive_ready, archive_validated,
               overall_progress, video_progress, comment_progress, packaging_progress,
               error_summary,
               created_at, updated_at, started_at, finished_at,
               artifacts_expire_at, artifacts_deleted_at, artifacts_status
        FROM jobs
        WHERE user_id = ?
        ORDER BY created_at DESC
        LIMIT 100
        "#,
    )
    .bind(&user.id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

pub async fn get_job(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(job_id): Path<String>,
) -> Result<Json<JobDetailResponse>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    let job = fetch_job_summary(&state.pool, &user.id, &job_id).await?;

    let cols = sqlx::query_as::<_, (String, String, String, String, i64, i64, i64, i64, String)>(
        r#"
        SELECT id, collection_id, name, folder_name, is_favorites, position,
               reported_video_count, discovered_video_count, status
        FROM job_collections
        WHERE job_id = ?
        ORDER BY position ASC
        "#,
    )
    .bind(&job_id)
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(
        |(id, collection_id, name, folder_name, is_fav, position, reported, discovered, status)| {
            JobCollectionDto {
                id,
                collection_id,
                name,
                folder_name,
                is_favorites: is_fav != 0,
                position,
                reported_video_count: reported,
                discovered_video_count: discovered,
                status,
            }
        },
    )
    .collect();

    let failures = sqlx::query_as::<_, (String, String, String, Option<String>)>(
        r#"
        SELECT v.video_id, c.name, v.title, v.error_message
        FROM job_videos v
        JOIN job_collections c ON c.id = v.job_collection_id
        WHERE v.job_id = ? AND v.status = 'failed'
        ORDER BY c.position ASC, v.position ASC
        LIMIT 200
        "#,
    )
    .bind(&job_id)
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .map(
        |(video_id, collection_name, title, err)| JobVideoFailureDto {
            video_id,
            collection_name,
            title,
            error_message: err.unwrap_or_else(|| "Unknown error".to_string()),
        },
    )
    .collect();

    let status_counts: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, COUNT(*) FROM job_videos WHERE job_id = ? GROUP BY status")
            .bind(&job_id)
            .fetch_all(&state.pool)
            .await?;

    let mut pipeline = JobPipelineCounts::default();
    for (st, cnt) in status_counts {
        match st.as_str() {
            "pending" => pipeline.queued_download = cnt,
            "downloading" => pipeline.downloading = cnt,
            "downloaded" => pipeline.queued_compression = cnt,
            "encoding" => pipeline.encoding = cnt,
            "completed" => pipeline.completed = cnt,
            "failed" => pipeline.failed = cnt,
            _ => {}
        }
    }

    let comment_counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT comment_status, COUNT(*) FROM job_videos WHERE job_id = ? GROUP BY comment_status",
    )
    .bind(&job_id)
    .fetch_all(&state.pool)
    .await?;
    for (st, cnt) in comment_counts {
        match st.as_str() {
            "pending" => pipeline.comments_pending = cnt,
            "fetching" => pipeline.comments_fetching = cnt,
            "complete" => pipeline.comments_complete = cnt,
            "partial" => pipeline.comments_partial = cnt,
            "unavailable" | "disabled" => pipeline.comments_unavailable += cnt,
            "failed" => pipeline.comments_failed = cnt,
            "skipped" => pipeline.comments_skipped = cnt,
            _ => {}
        }
    }

    Ok(Json(JobDetailResponse {
        job,
        collections: cols,
        failures,
        pipeline,
    }))
}

pub async fn pipeline_metrics(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<crate::downloads::worker::PipelineMetricsSnapshot>, AppError> {
    let _user = require_user(&state.pool, &jar).await?;
    Ok(Json(state.worker.pipeline_metrics().await))
}

pub async fn cancel_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Path(job_id): Path<String>,
) -> Result<Json<JobSummary>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let current = fetch_job_summary(&state.pool, &user.id, &job_id).await?;

    if matches!(
        current.status.as_str(),
        "completed" | "completed_with_warnings" | "failed" | "cancelled"
    ) {
        return Ok(Json(current));
    }

    state.worker.request_cancel(&job_id).await;
    let now_dt = Utc::now();
    let now = now_dt.to_rfc3339();
    let expire_at = crate::retention::compute_expire_at(now_dt).to_rfc3339();
    sqlx::query(
        r#"
        UPDATE jobs
        SET status = 'cancelled',
            stage_message = 'Cancellation requested...',
            finished_at = COALESCE(finished_at, ?),
            artifacts_expire_at = COALESCE(artifacts_expire_at, ?),
            artifacts_status = 'available',
            updated_at = ?
        WHERE id = ? AND user_id = ?
        "#,
    )
    .bind(&now)
    .bind(&expire_at)
    .bind(&now)
    .bind(&job_id)
    .bind(&user.id)
    .execute(&state.pool)
    .await?;

    Ok(Json(
        fetch_job_summary(&state.pool, &user.id, &job_id).await?,
    ))
}

pub async fn delete_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Path(job_id): Path<String>,
) -> Result<StatusCode, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let _existing = fetch_job_summary(&state.pool, &user.id, &job_id).await?;

    state.worker.request_cancel(&job_id).await;
    sqlx::query("DELETE FROM jobs WHERE id = ? AND user_id = ?")
        .bind(&job_id)
        .bind(&user.id)
        .execute(&state.pool)
        .await?;
    let _ = state.storage.remove_job_dir(&user.id, &job_id).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn job_events(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(job_id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    let _ = fetch_job_summary(&state.pool, &user.id, &job_id).await?;

    let rx = state.worker.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(move |msg| match msg {
        Ok(ev) if ev.job_id == job_id => {
            let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".to_string());
            Some(Ok(Event::default().event("progress").data(data)))
        }
        _ => None,
    });

    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

/// Stream the completed ZIP archive with HTTP Range support for reliable large downloads.
pub async fn download_archive(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Path(job_id): Path<String>,
) -> Result<Response, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    let job = fetch_job_summary(&state.pool, &user.id, &job_id).await?;
    if job.artifacts_deleted_at.is_some()
        || job.artifacts_status == "deleted"
        || crate::retention::is_expired_at(job.artifacts_expire_at.as_deref(), Utc::now())
    {
        return Err(AppError::Gone(
            "Your archive expired and was automatically deleted after 24 hours. Create a new download to access these videos again."
                .to_string(),
        ));
    }
    if !job.archive_ready || !job.archive_validated {
        return Err(AppError::NotFound(
            "Archive is still being packaged or validated.".to_string(),
        ));
    }

    let archive_path = state.storage.job_archive_path(&user.id, &job_id)?;
    let mut file = tokio::fs::File::open(&archive_path)
        .await
        .map_err(|_| AppError::NotFound("Archive file could not be found on disk.".to_string()))?;
    let meta = file.metadata().await?;
    let file_size = meta.len();

    let download_name = format!(
        "exit-tiktok-{}.zip",
        job.profile_username
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || *c == '.')
            .collect::<String>()
    );
    let content_disp = format!("attachment; filename=\"{download_name}\"");

    if let Some(range_hdr) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_byte_range(range_hdr, file_size) {
            let len = end - start + 1;
            file.seek(SeekFrom::Start(start)).await?;
            let stream = ReaderStream::new(file.take(len));
            return Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, "application/zip")
                .header(header::CONTENT_DISPOSITION, content_disp)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_LENGTH, len.to_string())
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {start}-{end}/{file_size}"),
                )
                .body(Body::from_stream(stream))
                .map_err(AppError::internal);
        }
    }

    let stream = ReaderStream::new(file);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_DISPOSITION, content_disp)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, file_size.to_string())
        .body(Body::from_stream(stream))
        .map_err(AppError::internal)
}

fn parse_byte_range(hdr: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = hdr.strip_prefix("bytes=")?;
    let (s, e) = spec.split_once('-')?;
    if s.is_empty() {
        let suffix = e.parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        Some((start, total - 1))
    } else {
        let start = s.parse::<u64>().ok()?;
        if start >= total {
            return None;
        }
        let end = if e.is_empty() {
            total - 1
        } else {
            e.parse::<u64>().ok()?.min(total - 1)
        };
        if end < start {
            return None;
        }
        Some((start, end))
    }
}

async fn fetch_job_summary(
    pool: &sqlx::SqlitePool,
    user_id: &str,
    job_id: &str,
) -> Result<JobSummary, AppError> {
    let row = sqlx::query_as::<_, JobSummary>(
        r#"
        SELECT id, profile_url, profile_username, encoding_mode, max_video_size_bytes,
               include_comments, avoid_h265, status, stage_message, current_collection, current_video,
               total_collections, total_videos, completed_videos, failed_videos,
               comments_complete_videos, comments_partial_videos, comments_unavailable_videos,
               comments_failed_videos, total_text_comments, total_replies_retrieved,
               archive_size_bytes, archive_ready, archive_validated,
               overall_progress, video_progress, comment_progress, packaging_progress,
               error_summary,
               created_at, updated_at, started_at, finished_at,
               artifacts_expire_at, artifacts_deleted_at, artifacts_status
        FROM jobs
        WHERE id = ? AND user_id = ?
        "#,
    )
    .bind(job_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    match row {
        Some(r) => Ok(r),
        None => Err(AppError::NotFound("Job not found".to_string())),
    }
}
