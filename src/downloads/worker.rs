use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use sqlx::SqlitePool;
use tokio::sync::{broadcast, Mutex, Notify, Semaphore};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::archives::zip_builder::{
    build_archive_zip, ArchiveManifest, CommentFileToPack, ManifestCollection, ManifestVideo,
    ManifestVideoComments, VideoToPack,
};
use crate::comments::{
    archive_video_comments, CommentFetchOptions, CommentMetricsSnapshot, CommentProvider,
    CommentScheduler, CommentStatus, PublicWebCommentProvider,
};
use crate::config::AppConfig;
use crate::downloads::scheduler::{DownloadMetricsSnapshot, DownloadScheduler};
use crate::downloads::ytdlp::{
    download_single_video, enumerate_collection_videos, extract_origin_host,
    format_selector_for_mode, DownloadError,
};
use crate::encoding::ffmpeg::{process_video, EncodingMode, GpuCapabilities};
use crate::encoding::resources::AdaptivePolicy;
use crate::encoding::scheduler::{CompressionMetricsSnapshot, CompressionScheduler};
use crate::storage::{sanitize_path_component, Storage};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressBreakdown {
    pub overall: f64,
    pub video: f64,
    pub comments: f64,
    pub packaging: f64,
}

/// Compute a unified, monotonic progress breakdown across video processing,
/// comment extraction, and ZIP packaging/validation.
/// Strict invariant: `overall` reaches 100.0 ONLY when `archive_validated_and_ready` is true;
/// otherwise it is clamped to at most 99.0.
pub fn compute_unified_progress(
    video_units: f64,
    comment_units: f64,
    total_videos: i64,
    include_comments: bool,
    packaging_fraction: f64,
    archive_validated_and_ready: bool,
    previous_overall: f64,
) -> ProgressBreakdown {
    let denom = total_videos.max(0) as f64;
    let video_frac = if denom > 0.0 {
        (video_units / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let comment_frac = if include_comments {
        if denom > 0.0 {
            (comment_units / denom).clamp(0.0, 1.0)
        } else {
            0.0
        }
    } else {
        0.0
    };
    let pack_frac = packaging_fraction.clamp(0.0, 1.0);

    let (w_video, w_comment, w_pack) = if include_comments {
        (0.65, 0.20, 0.15)
    } else {
        (0.82, 0.0, 0.18)
    };

    if archive_validated_and_ready {
        return ProgressBreakdown {
            overall: 100.0,
            video: 100.0,
            comments: if include_comments { 100.0 } else { 0.0 },
            packaging: 100.0,
        };
    }

    let raw_overall = (video_frac * w_video + comment_frac * w_comment + pack_frac * w_pack) * 100.0;
    let overall = raw_overall
        .max(previous_overall.clamp(0.0, 99.0))
        .clamp(0.0, 99.0);

    ProgressBreakdown {
        overall,
        video: video_frac * 100.0,
        comments: comment_frac * 100.0,
        packaging: pack_frac * 100.0,
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct JobEventRow {
    status: String,
    stage_message: String,
    current_collection: Option<String>,
    current_video: Option<String>,
    total_videos: i64,
    completed_videos: i64,
    failed_videos: i64,
    comments_complete_videos: i64,
    comments_partial_videos: i64,
    comments_unavailable_videos: i64,
    comments_failed_videos: i64,
    total_text_comments: i64,
    total_replies_retrieved: i64,
    overall_progress: f64,
    video_progress: f64,
    comment_progress: f64,
    packaging_progress: f64,
    archive_validated: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct JobEvent {
    pub job_id: String,
    pub status: String,
    pub stage_message: String,
    pub current_collection: Option<String>,
    pub current_video: Option<String>,
    pub total_videos: i64,
    pub completed_videos: i64,
    pub failed_videos: i64,
    pub comments_complete_videos: i64,
    pub comments_partial_videos: i64,
    pub comments_unavailable_videos: i64,
    pub comments_failed_videos: i64,
    pub total_text_comments: i64,
    pub total_replies_retrieved: i64,
    pub overall_progress: f64,
    pub video_progress: f64,
    pub comment_progress: f64,
    pub packaging_progress: f64,
    pub archive_validated: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PipelineMetricsSnapshot {
    pub active_jobs: usize,
    pub downloads: DownloadMetricsSnapshot,
    pub compression: CompressionMetricsSnapshot,
    pub comments: CommentMetricsSnapshot,
}

#[derive(Clone)]
pub struct WorkerHandle {
    pool: SqlitePool,
    config: Arc<AppConfig>,
    storage: Storage,
    notify: Arc<Notify>,
    events_tx: broadcast::Sender<JobEvent>,
    download_scheduler: DownloadScheduler,
    compression_scheduler: CompressionScheduler,
    comment_scheduler: CommentScheduler,
    comment_video_sem: Arc<Semaphore>,
    comment_provider: Arc<dyn CommentProvider>,
    cancel_tokens: Arc<Mutex<HashMap<String, CancellationToken>>>,
    active_jobs: Arc<std::sync::atomic::AtomicUsize>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct CompletedVideoRow {
    video_id: String,
    output_filename: String,
    title: String,
    uploader: Option<String>,
    position: i64,
    duration_secs: Option<f64>,
    final_resolution: Option<String>,
    final_size_bytes: i64,
    original_size_bytes: Option<i64>,
    final_codecs: Option<String>,
    size_limit_enforced: i64,
    audio_transcoded: i64,
    warnings: Option<String>,
    relative_path: String,
    comment_status: String,
    comment_source: Option<String>,
    comment_relative_path: Option<String>,
    comment_root_count: i64,
    comment_reply_count: i64,
    comment_text_retained: i64,
    comment_media_skipped: i64,
    comment_pages_retrieved: i64,
    comment_error: Option<String>,
    comment_archived_at: Option<String>,
}

#[derive(Debug, Clone)]
struct VideoWorkItem {
    row_id: String,
    video_id: String,
    source_url: String,
    title: String,
    col_name: String,
    folder_name: String,
    pos: i64,
    status: String,
    raw_path: Option<String>,
    comment_status: String,
}

impl WorkerHandle {
    pub fn new(
        pool: SqlitePool,
        config: Arc<AppConfig>,
        storage: Storage,
        gpu: GpuCapabilities,
    ) -> Self {
        let (events_tx, _) = broadcast::channel(512);
        let download_scheduler = DownloadScheduler::new(
            config.max_concurrent_downloads,
            config.max_concurrent_downloads_per_origin,
            config.download_start_interval_ms,
            config.download_retry_backoff_base_secs,
            config.download_retry_backoff_max_secs,
            config.download_max_retries,
        );
        let adaptive_policy = AdaptivePolicy {
            max_concurrency: config.max_concurrent_compression,
            min_concurrency: config.min_concurrent_compression,
            cpu_high: config.cpu_high_watermark,
            cpu_critical: config.cpu_critical_watermark,
            gpu_high: config.gpu_high_watermark,
            gpu_critical: config.gpu_critical_watermark,
            monitor_interval: std::time::Duration::from_secs(config.resource_monitor_interval_secs),
            recovery_interval: std::time::Duration::from_secs(config.resource_recovery_interval_secs),
        };
        let compression_scheduler = CompressionScheduler::new_with_policy(
            config.max_concurrent_compression,
            gpu,
            adaptive_policy,
            true,
        );
        let comment_scheduler = CommentScheduler::new(
            config.max_concurrent_comments,
            config.comment_start_interval_ms,
            config.comment_retry_backoff_base_secs,
            config.comment_retry_backoff_max_secs,
            config.comment_max_retries,
        );
        let comment_video_sem = Arc::new(Semaphore::new(config.max_concurrent_comments.max(1)));
        let comment_provider: Arc<dyn CommentProvider> = Arc::new(PublicWebCommentProvider::new());

        tracing::info!(
            max_concurrent_jobs = config.max_concurrent_jobs,
            max_concurrent_discovery = config.max_concurrent_discovery,
            max_concurrent_downloads = config.max_concurrent_downloads,
            max_downloads_per_origin = config.max_concurrent_downloads_per_origin,
            max_concurrent_compression = compression_scheduler.max_global(),
            min_concurrent_compression = config.min_concurrent_compression,
            max_concurrent_comments = config.max_concurrent_comments,
            comment_page_size = config.comment_page_size,
            cpu_high = config.cpu_high_watermark,
            cpu_critical = config.cpu_critical_watermark,
            gpu_high = config.gpu_high_watermark,
            gpu_critical = config.gpu_critical_watermark,
            gpu_nvenc_enabled = compression_scheduler.gpu_enabled(),
            download_start_interval_ms = config.download_start_interval_ms,
            ytdlp_concurrent_fragments = config.ytdlp_concurrent_fragments,
            "initialized global discovery, download, comment, and adaptive compression schedulers"
        );

        Self {
            pool,
            config,
            storage,
            notify: Arc::new(Notify::new()),
            events_tx,
            download_scheduler,
            compression_scheduler,
            comment_scheduler,
            comment_video_sem,
            comment_provider,
            cancel_tokens: Arc::new(Mutex::new(HashMap::new())),
            active_jobs: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.events_tx.subscribe()
    }

    pub fn wake(&self) {
        self.notify.notify_waiters();
    }

    pub async fn pipeline_metrics(&self) -> PipelineMetricsSnapshot {
        PipelineMetricsSnapshot {
            active_jobs: self.active_jobs.load(std::sync::atomic::Ordering::Relaxed),
            downloads: self.download_scheduler.snapshot().await,
            compression: self.compression_scheduler.snapshot().await,
            comments: self.comment_scheduler.snapshot().await,
        }
    }

    pub async fn request_cancel(&self, job_id: &str) {
        if let Some(tok) = self.cancel_tokens.lock().await.get(job_id) {
            tok.cancel();
        }
    }

    async fn register_cancel_token(&self, job_id: &str) -> CancellationToken {
        let tok = CancellationToken::new();
        self.cancel_tokens
            .lock()
            .await
            .insert(job_id.to_string(), tok.clone());
        tok
    }

    async fn unregister_cancel_token(&self, job_id: &str) {
        self.cancel_tokens.lock().await.remove(job_id);
    }

    async fn is_cancelled(&self, job_id: &str, tok: &CancellationToken) -> bool {
        if tok.is_cancelled() {
            return true;
        }
        let status: Option<(String,)> = sqlx::query_as("SELECT status FROM jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten();
        if matches!(status.as_ref().map(|(s,)| s.as_str()), Some("cancelled")) {
            tok.cancel();
            true
        } else {
            false
        }
    }

    /// Re-queue any jobs left mid-flight when the container restarted.
    /// Completed videos remain `completed`. Videos with `status = 'downloaded'` and a valid
    /// `raw_path` on disk resume straight at compression without re-downloading!
    pub async fn recover_interrupted_jobs(&self) {
        let now = Utc::now().to_rfc3339();
        let interrupted: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, user_id FROM jobs WHERE status IN ('discovering', 'downloading', 'encoding', 'packaging', 'validating')",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();

        for (job_id, user_id) in &interrupted {
            if let Ok(tmp_zip) = self.storage.job_archive_tmp_path(user_id, job_id) {
                if tmp_zip.exists() {
                    let _ = tokio::fs::remove_file(&tmp_zip).await;
                }
            }
        }

        let res = sqlx::query(
            r#"
            UPDATE jobs
            SET status = 'queued',
                stage_message = 'Recovered after server restart; resuming remaining work.',
                archive_ready = 0,
                archive_validated = 0,
                packaging_progress = 0.0,
                overall_progress = MIN(overall_progress, 99.0),
                updated_at = ?
            WHERE status IN ('discovering', 'downloading', 'encoding', 'packaging', 'validating')
            "#,
        )
        .bind(&now)
        .execute(&self.pool)
        .await;

        if let Ok(r) = res {
            if r.rows_affected() > 0 {
                tracing::info!("recovered {} interrupted job(s) to queued state", r.rows_affected());
            }
        }

        // Videos interrupted while encoding that still have their raw_path on disk
        // revert to 'downloaded' so they skip re-downloading.
        let enc_rows: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT id, raw_path FROM job_videos WHERE status = 'encoding'",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();

        for (vid_id, raw_opt) in enc_rows {
            let has_raw = raw_opt
                .as_deref()
                .map(|p| std::path::Path::new(p).exists())
                .unwrap_or(false);
            let next_status = if has_raw { "downloaded" } else { "pending" };
            let _ = sqlx::query(
                "UPDATE job_videos SET status = ?, updated_at = ? WHERE id = ?",
            )
            .bind(next_status)
            .bind(&now)
            .bind(&vid_id)
            .execute(&self.pool)
            .await;
        }

        // Videos interrupted mid-download revert to pending
        let _ = sqlx::query(
            "UPDATE job_videos SET status = 'pending', updated_at = ? WHERE status = 'downloading'",
        )
        .bind(&now)
        .execute(&self.pool)
        .await;

        // Videos interrupted mid-comment-fetch revert to pending so comments resume cleanly
        let _ = sqlx::query(
            "UPDATE job_videos SET comment_status = 'pending', updated_at = ? WHERE comment_status = 'fetching'",
        )
        .bind(&now)
        .execute(&self.pool)
        .await;
    }

    pub fn spawn_loop(self) {
        let sem = Arc::new(Semaphore::new(self.config.max_concurrent_jobs));
        tokio::spawn(async move {
            loop {
                match self.claim_next_job().await {
                    Ok(Some(job_id)) => {
                        let permit = sem.clone().acquire_owned().await.unwrap();
                        let worker = self.clone();
                        tokio::spawn(async move {
                            worker
                                .active_jobs
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let cancel = worker.register_cancel_token(&job_id).await;
                            // Dropping run_job kills every active yt-dlp and ffmpeg task (kill_on_drop).
                            tokio::select! {
                                _ = worker.run_job(&job_id, cancel.clone()) => {}
                                _ = cancel.cancelled() => {
                                    worker.finish_cancelled(&job_id).await;
                                }
                            }
                            worker.unregister_cancel_token(&job_id).await;
                            worker
                                .active_jobs
                                .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                            drop(permit);
                            worker.wake();
                        });
                    }
                    Ok(None) => {
                        tokio::select! {
                            _ = self.notify.notified() => {}
                            _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {}
                        }
                    }
                    Err(e) => {
                        tracing::error!("worker claim error: {e}");
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    }
                }
            }
        });
    }

    async fn claim_next_job(&self) -> Result<Option<String>, sqlx::Error> {
        let row: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM jobs WHERE status = 'queued' ORDER BY created_at ASC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await?;

        let Some((job_id,)) = row else {
            return Ok(None);
        };

        let now = Utc::now().to_rfc3339();
        let res = sqlx::query(
            r#"
            UPDATE jobs
            SET status = 'discovering',
                stage_message = 'Starting job...',
                started_at = COALESCE(started_at, ?),
                updated_at = ?
            WHERE id = ? AND status = 'queued'
            "#,
        )
        .bind(&now)
        .bind(&now)
        .bind(&job_id)
        .execute(&self.pool)
        .await?;

        if res.rows_affected() == 1 {
            Ok(Some(job_id))
        } else {
            Ok(None)
        }
    }

    async fn emit(&self, job_id: &str) {
        let row: Option<JobEventRow> = sqlx::query_as(
            r#"
            SELECT status, stage_message, current_collection, current_video,
                   total_videos, completed_videos, failed_videos,
                   comments_complete_videos, comments_partial_videos, comments_unavailable_videos,
                   comments_failed_videos, total_text_comments, total_replies_retrieved,
                   overall_progress, video_progress, comment_progress, packaging_progress,
                   archive_validated
            FROM jobs WHERE id = ?
            "#,
        )
        .bind(job_id)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        if let Some(r) = row {
            let _ = self.events_tx.send(JobEvent {
                job_id: job_id.to_string(),
                status: r.status,
                stage_message: r.stage_message,
                current_collection: r.current_collection,
                current_video: r.current_video,
                total_videos: r.total_videos,
                completed_videos: r.completed_videos,
                failed_videos: r.failed_videos,
                comments_complete_videos: r.comments_complete_videos,
                comments_partial_videos: r.comments_partial_videos,
                comments_unavailable_videos: r.comments_unavailable_videos,
                comments_failed_videos: r.comments_failed_videos,
                total_text_comments: r.total_text_comments,
                total_replies_retrieved: r.total_replies_retrieved,
                overall_progress: r.overall_progress,
                video_progress: r.video_progress,
                comment_progress: r.comment_progress,
                packaging_progress: r.packaging_progress,
                archive_validated: r.archive_validated != 0,
            });
        }
    }

    async fn update_job_status(
        &self,
        job_id: &str,
        status: &str,
        stage_message: &str,
        current_collection: Option<&str>,
        current_video: Option<&str>,
    ) {
        let now = Utc::now().to_rfc3339();
        let _ = sqlx::query(
            r#"
            UPDATE jobs
            SET status = ?, stage_message = ?, current_collection = ?, current_video = ?, updated_at = ?
            WHERE id = ?
            "#,
        )
        .bind(status)
        .bind(stage_message)
        .bind(current_collection)
        .bind(current_video)
        .bind(&now)
        .bind(job_id)
        .execute(&self.pool)
        .await;
        self.emit(job_id).await;
    }

    async fn refresh_counts(&self, job_id: &str) -> (i64, i64, i64) {
        let counts: (i64, i64, i64, i64, i64, i64, i64, i64, i64, f64, f64) = sqlx::query_as(
            r#"
            SELECT
                COUNT(*) AS total,
                COALESCE(SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END), 0) AS completed,
                COALESCE(SUM(CASE WHEN status = 'failed' THEN 1 ELSE 0 END), 0) AS failed,
                COALESCE(SUM(CASE WHEN comment_status = 'complete' THEN 1 ELSE 0 END), 0) AS c_complete,
                COALESCE(SUM(CASE WHEN comment_status = 'partial' THEN 1 ELSE 0 END), 0) AS c_partial,
                COALESCE(SUM(CASE WHEN comment_status IN ('unavailable', 'disabled') THEN 1 ELSE 0 END), 0) AS c_unavail,
                COALESCE(SUM(CASE WHEN comment_status = 'failed' THEN 1 ELSE 0 END), 0) AS c_failed,
                COALESCE(SUM(comment_text_retained), 0) AS c_text,
                COALESCE(SUM(comment_reply_count), 0) AS c_replies,
                COALESCE(SUM(CASE status
                    WHEN 'completed' THEN 1.0
                    WHEN 'failed' THEN 1.0
                    WHEN 'encoding' THEN 0.80
                    WHEN 'downloaded' THEN 0.65
                    WHEN 'downloading' THEN 0.25
                    ELSE 0.0
                END), 0.0) AS video_units,
                COALESCE(SUM(CASE comment_status
                    WHEN 'complete' THEN 1.0
                    WHEN 'partial' THEN 1.0
                    WHEN 'unavailable' THEN 1.0
                    WHEN 'disabled' THEN 1.0
                    WHEN 'failed' THEN 1.0
                    WHEN 'skipped' THEN 1.0
                    WHEN 'fetching' THEN 0.35
                    ELSE 0.0
                END), 0.0) AS comment_units
            FROM job_videos
            WHERE job_id = ?
            "#,
        )
        .bind(job_id)
        .fetch_one(&self.pool)
        .await
        .unwrap_or((0, 0, 0, 0, 0, 0, 0, 0, 0, 0.0, 0.0));

        let (reported_total, pending_cols): (i64, i64) = sqlx::query_as(
            r#"
            SELECT
                COALESCE(SUM(reported_video_count), 0),
                COALESCE(SUM(CASE WHEN status NOT IN ('discovered', 'completed', 'failed') THEN 1 ELSE 0 END), 0)
            FROM job_collections
            WHERE job_id = ?
            "#,
        )
        .bind(job_id)
        .fetch_one(&self.pool)
        .await
        .unwrap_or((0, 0));

        let job_meta: Option<(i64, f64, i64, i64, f64)> = sqlx::query_as(
            "SELECT include_comments, packaging_progress, archive_ready, archive_validated, overall_progress FROM jobs WHERE id = ?",
        )
        .bind(job_id)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        let (include_comments, pack_pct, archive_ready, archive_validated, prev_overall) =
            job_meta.unwrap_or((0, 0.0, 0, 0, 0.0));

        let expected_total = if pending_cols > 0 {
            reported_total.max(counts.0)
        } else {
            counts.0
        };
        let breakdown = compute_unified_progress(
            counts.9,
            counts.10,
            expected_total,
            include_comments != 0,
            pack_pct / 100.0,
            archive_ready != 0 && archive_validated != 0,
            prev_overall,
        );

        let now = Utc::now().to_rfc3339();
        let _ = sqlx::query(
            r#"
            UPDATE jobs
            SET total_videos = ?,
                completed_videos = ?,
                failed_videos = ?,
                comments_complete_videos = ?,
                comments_partial_videos = ?,
                comments_unavailable_videos = ?,
                comments_failed_videos = ?,
                total_text_comments = ?,
                total_replies_retrieved = ?,
                overall_progress = ?,
                video_progress = ?,
                comment_progress = ?,
                updated_at = ?
            WHERE id = ?
            "#,
        )
        .bind(counts.0)
        .bind(counts.1)
        .bind(counts.2)
        .bind(counts.3)
        .bind(counts.4)
        .bind(counts.5)
        .bind(counts.6)
        .bind(counts.7)
        .bind(counts.8)
        .bind(breakdown.overall)
        .bind(breakdown.video)
        .bind(breakdown.comments)
        .bind(&now)
        .bind(job_id)
        .execute(&self.pool)
        .await;
        (counts.0, counts.1, counts.2)
    }

    async fn run_job(&self, job_id: &str, cancel: CancellationToken) {
        let job_row: Option<(String, String, String, String, Option<i64>, i64, i64)> = sqlx::query_as(
            "SELECT user_id, profile_url, profile_username, encoding_mode, max_video_size_bytes, include_comments, avoid_h265 FROM jobs WHERE id = ?",
        )
        .bind(job_id)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        let Some((user_id, profile_url, profile_username, encoding_mode_str, max_size_opt, include_comments_int, avoid_h265_int)) =
            job_row
        else {
            return;
        };

        let include_comments = include_comments_int != 0;
        let avoid_h265 = avoid_h265_int != 0;
        let encoding_mode = EncodingMode::from_db(&encoding_mode_str);
        let max_size_bytes = max_size_opt.map(|v| v as u64).filter(|v| *v > 0);

        if let Err(e) = self.storage.ensure_job_dirs(&user_id, job_id).await {
            self.fail_job(job_id, &format!("Storage error: {e}")).await;
            return;
        }

        let downloads_dir = match self.storage.job_downloads_dir(&user_id, job_id) {
            Ok(p) => p,
            Err(e) => {
                self.fail_job(job_id, &e.to_string()).await;
                return;
            }
        };
        let processed_dir = match self.storage.job_processed_dir(&user_id, job_id) {
            Ok(p) => p,
            Err(e) => {
                self.fail_job(job_id, &e.to_string()).await;
                return;
            }
        };
        let comments_dir = match self.storage.job_comments_dir(&user_id, job_id) {
            Ok(p) => p,
            Err(e) => {
                self.fail_job(job_id, &e.to_string()).await;
                return;
            }
        };

        // Mark comments skipped immediately if disabled for this job
        if !include_comments {
            let _ = sqlx::query(
                "UPDATE job_videos SET comment_status = 'skipped' WHERE job_id = ? AND comment_status = 'pending'",
            )
            .bind(job_id)
            .execute(&self.pool)
            .await;
        }

        // Phase 1 + 2 (Concurrent): Start a shared pipeline JoinSet BEFORE discovery so each
        // video immediately enters video download/encoding AND comment extraction as soon as
        // its Collection finishes discovery (without waiting for all other Collections).
        let collections: Vec<(String, String, String, String, String, i64, i64, String)> =
            sqlx::query_as(
                r#"
                SELECT id, collection_id, name, folder_name, collection_url, is_favorites, position, status
                FROM job_collections
                WHERE job_id = ?
                ORDER BY position ASC
                "#,
            )
            .bind(job_id)
            .fetch_all(&self.pool)
            .await
            .unwrap_or_default();

        let mut pipeline_tasks: JoinSet<()> = JoinSet::new();
        let mut spawned_any_work = false;

        // Immediately enqueue any already-discovered videos needing video or comment work (resume/recovery path).
        let existing_work: Vec<(String, String, String, String, String, String, i64, String, Option<String>, String)> =
            sqlx::query_as(
                r#"
                SELECT v.id, v.video_id, v.source_url, v.title, c.name, c.folder_name,
                       v.position, v.status, v.raw_path, v.comment_status
                FROM job_videos v
                JOIN job_collections c ON c.id = v.job_collection_id
                WHERE v.job_id = ?
                  AND (v.status IN ('pending', 'downloaded') OR (? = 1 AND v.comment_status IN ('pending', 'fetching')))
                ORDER BY c.position ASC, v.position ASC
                "#,
            )
            .bind(job_id)
            .bind(if include_comments { 1 } else { 0 })
            .fetch_all(&self.pool)
            .await
            .unwrap_or_default();

        for (row_id, video_id, source_url, title, col_name, folder_name, pos, status, raw_path, comment_status) in existing_work {
            spawned_any_work = true;
            let item = VideoWorkItem {
                row_id,
                video_id,
                source_url,
                title,
                col_name,
                folder_name,
                pos,
                status,
                raw_path,
                comment_status,
            };
            let worker = self.clone();
            let jid = job_id.to_string();
            let uid = user_id.clone();
            let dl_dir = downloads_dir.clone();
            let proc_dir = processed_dir.clone();
            let cmt_dir = comments_dir.clone();
            let tok = cancel.clone();
            pipeline_tasks.spawn(async move {
                worker
                    .process_single_video_pipeline(
                        &jid,
                        &uid,
                        item,
                        &dl_dir,
                        &proc_dir,
                        &cmt_dir,
                        encoding_mode,
                        max_size_bytes,
                        include_comments,
                        avoid_h265,
                        tok,
                    )
                    .await;
            });
        }

        let mut discovery_errors = Vec::new();
        let pending_cols: Vec<_> = collections
            .iter()
            .filter(|(_, _, _, _, _, _, _, col_status)| {
                col_status != "discovered" && col_status != "completed"
            })
            .cloned()
            .collect();
        let already_done = collections.len() - pending_cols.len();
        let total_cols = collections.len();

        if !pending_cols.is_empty() {
            if !spawned_any_work {
                self.update_job_status(
                    job_id,
                    "discovering",
                    &format!(
                        "Discovering videos in {} collection(s) in parallel ({already_done}/{total_cols} done)...",
                        pending_cols.len()
                    ),
                    None,
                    None,
                )
                .await;
            }

            let disc_sem = Arc::new(Semaphore::new(self.config.max_concurrent_discovery));
            let mut disc_set: JoinSet<(String, String, String, Result<Vec<crate::downloads::ytdlp::CollectionVideoEntry>, String>)> =
                JoinSet::new();

            for (jc_id, _cid, name, folder_name, col_url, _is_fav, _pos, _st) in pending_cols {
                let sem = disc_sem.clone();
                let ytdlp_bin = self.config.ytdlp_bin.clone();
                let tok = cancel.clone();
                disc_set.spawn(async move {
                    let permit = tokio::select! {
                        p = sem.acquire_owned() => p.ok(),
                        _ = tok.cancelled() => None,
                    };
                    if permit.is_none() || tok.is_cancelled() {
                        return (jc_id, name, folder_name, Err("Cancelled".to_string()));
                    }
                    let res = tokio::select! {
                        r = enumerate_collection_videos(&ytdlp_bin, &col_url) => r,
                        _ = tok.cancelled() => Err("Cancelled".to_string()),
                    };
                    drop(permit);
                    (jc_id, name, folder_name, res)
                });
            }

            let mut finished_cols = already_done;
            while let Some(joined) = disc_set.join_next().await {
                if self.is_cancelled(job_id, &cancel).await {
                    disc_set.abort_all();
                    pipeline_tasks.abort_all();
                    while disc_set.join_next().await.is_some() {}
                    while pipeline_tasks.join_next().await.is_some() {}
                    self.finish_cancelled(job_id).await;
                    return;
                }
                let Ok((jc_id, name, folder_name, res)) = joined else {
                    continue;
                };
                finished_cols += 1;

                match res {
                    Ok(entries) => {
                        let now = Utc::now().to_rfc3339();
                        let initial_comment_status = if include_comments { "pending" } else { "skipped" };
                        let mut new_items = Vec::with_capacity(entries.len());
                        for entry in &entries {
                            let vid_row_id = uuid::Uuid::new_v4().to_string();
                            let ins = sqlx::query(
                                r#"
                                INSERT INTO job_videos (
                                    id, job_id, job_collection_id, video_id, source_url, title, uploader,
                                    position, status, comment_status, duration_secs, created_at, updated_at
                                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?, ?, ?)
                                "#,
                            )
                            .bind(&vid_row_id)
                            .bind(job_id)
                            .bind(&jc_id)
                            .bind(&entry.video_id)
                            .bind(&entry.source_url)
                            .bind(&entry.title)
                            .bind(&entry.uploader)
                            .bind(entry.position)
                            .bind(initial_comment_status)
                            .bind(entry.duration_secs)
                            .bind(&now)
                            .bind(&now)
                            .execute(&self.pool)
                            .await;
                            if ins.is_ok() {
                                new_items.push(VideoWorkItem {
                                    row_id: vid_row_id,
                                    video_id: entry.video_id.clone(),
                                    source_url: entry.source_url.clone(),
                                    title: entry.title.clone(),
                                    col_name: name.clone(),
                                    folder_name: folder_name.clone(),
                                    pos: entry.position,
                                    status: "pending".to_string(),
                                    raw_path: None,
                                    comment_status: initial_comment_status.to_string(),
                                });
                            }
                        }
                        let _ = sqlx::query(
                            "UPDATE job_collections SET discovered_video_count = ?, status = 'discovered' WHERE id = ?",
                        )
                        .bind(entries.len() as i64)
                        .bind(&jc_id)
                        .execute(&self.pool)
                        .await;

                        // Immediately schedule every discovered video for parallel download/encoding + comments!
                        for item in new_items {
                            spawned_any_work = true;
                            let worker = self.clone();
                            let jid = job_id.to_string();
                            let uid = user_id.clone();
                            let dl_dir = downloads_dir.clone();
                            let proc_dir = processed_dir.clone();
                            let cmt_dir = comments_dir.clone();
                            let tok = cancel.clone();
                            pipeline_tasks.spawn(async move {
                                worker
                                    .process_single_video_pipeline(
                                        &jid,
                                        &uid,
                                        item,
                                        &dl_dir,
                                        &proc_dir,
                                        &cmt_dir,
                                        encoding_mode,
                                        max_size_bytes,
                                        include_comments,
                                        avoid_h265,
                                        tok,
                                    )
                                    .await;
                            });
                        }

                        let (total_found, _, _) = self.refresh_counts(job_id).await;
                        let next_status = if spawned_any_work { "downloading" } else { "discovering" };
                        let msg = if include_comments && spawned_any_work {
                            format!(
                                "Discovered {finished_cols}/{total_cols} collections ({total_found} videos) — downloading videos & fetching comments in parallel..."
                            )
                        } else {
                            format!(
                                "Discovered {finished_cols}/{total_cols} collections ({total_found} videos found)..."
                            )
                        };
                        self.update_job_status(job_id, next_status, &msg, Some(&name), None)
                            .await;
                    }
                    Err(e) => {
                        tracing::warn!("job {job_id} collection '{name}' discovery failed: {e}");
                        discovery_errors.push(format!("Collection '{name}': {e}"));
                        let _ = sqlx::query(
                            "UPDATE job_collections SET status = 'failed' WHERE id = ?",
                        )
                        .bind(&jc_id)
                        .execute(&self.pool)
                        .await;
                        self.refresh_counts(job_id).await;
                    }
                }
            }
        }

        let (total_videos, _, _) = self.refresh_counts(job_id).await;
        if total_videos == 0 {
            pipeline_tasks.abort_all();
            while pipeline_tasks.join_next().await.is_some() {}
            let reason = if discovery_errors.is_empty() {
                "No downloadable videos were found in the selected Collections.".to_string()
            } else {
                format!("Discovery failed: {}", discovery_errors.join(" | "))
            };
            self.fail_job(job_id, &reason).await;
            return;
        }

        // Wait for every spawned video & comment pipeline task to finish or cancel
        if !pipeline_tasks.is_empty() {
            while pipeline_tasks.join_next().await.is_some() {
                if self.is_cancelled(job_id, &cancel).await {
                    pipeline_tasks.abort_all();
                    // Wait for aborted tasks to unwind & kill child processes before continuing
                    while pipeline_tasks.join_next().await.is_some() {}
                    self.finish_cancelled(job_id).await;
                    return;
                }
            }
        }

        // Phase 3: Build manifest & stream ZIP archive
        if self.is_cancelled(job_id, &cancel).await {
            self.finish_cancelled(job_id).await;
            return;
        }

        let (_, completed_count, failed_count) = self.refresh_counts(job_id).await;
        if completed_count == 0 {
            self.fail_job(
                job_id,
                "All videos failed to download or encode under the selected constraints.",
            )
            .await;
            return;
        }

        self.update_job_status(
            job_id,
            "packaging",
            "Packaging videos and offline viewer into ZIP archive...",
            None,
            None,
        )
        .await;

        let mut manifest_cols = Vec::new();
        let mut videos_to_pack = Vec::new();
        let mut comments_to_pack = Vec::new();
        let mut total_text_comments = 0usize;
        let mut total_replies = 0usize;
        let mut partial_or_failed_comments = 0usize;

        for (jc_id, cid, name, folder_name, _url, is_fav, pos, _st) in &collections {
            let vids: Vec<CompletedVideoRow> = sqlx::query_as(
                r#"
                SELECT video_id, output_filename, title, uploader, position, duration_secs,
                       final_resolution, final_size_bytes, original_size_bytes, final_codecs,
                       size_limit_enforced, audio_transcoded, warnings, relative_path,
                       comment_status, comment_source, comment_relative_path,
                       comment_root_count, comment_reply_count, comment_text_retained,
                       comment_media_skipped, comment_pages_retrieved, comment_error,
                       comment_archived_at
                FROM job_videos
                WHERE job_collection_id = ? AND status = 'completed'
                ORDER BY position ASC
                "#,
            )
            .bind(jc_id)
            .fetch_all(&self.pool)
            .await
            .unwrap_or_default();

            if vids.is_empty() {
                continue;
            }

            let mut m_vids = Vec::with_capacity(vids.len());
            for row in vids {
                let CompletedVideoRow {
                    video_id: vid,
                    output_filename: filename,
                    title,
                    uploader,
                    position: vpos,
                    duration_secs: dur,
                    final_resolution: res,
                    final_size_bytes: fsize,
                    original_size_bytes: osize,
                    final_codecs: codecs,
                    size_limit_enforced: enforced,
                    audio_transcoded: atrans,
                    warnings: warns_json,
                    relative_path: rel_path,
                    comment_status: c_status,
                    comment_source: c_source,
                    comment_relative_path: c_rel_path,
                    comment_root_count: c_roots,
                    comment_reply_count: c_replies,
                    comment_text_retained: c_text,
                    comment_media_skipped: c_media_skipped,
                    comment_pages_retrieved: c_pages,
                    comment_error: c_err,
                    comment_archived_at: c_archived_at,
                } = row;
                let disk_path = processed_dir.join(folder_name).join(&filename);
                if !disk_path.exists() {
                    continue;
                }
                let warns: Vec<String> = warns_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_default();
                videos_to_pack.push(VideoToPack {
                    archive_path: rel_path.clone(),
                    disk_path,
                });

                let comments_meta = if include_comments {
                    if matches!(c_status.as_str(), "partial" | "failed") {
                        partial_or_failed_comments += 1;
                    }
                    let mut packed_path = None;
                    if let Some(ref crel) = c_rel_path {
                        let cfile = comments_dir.join(format!("{vid}.json"));
                        if cfile.exists() {
                            comments_to_pack.push(CommentFileToPack {
                                archive_path: crel.clone(),
                                disk_path: cfile,
                            });
                            packed_path = Some(crel.clone());
                        }
                    }
                    total_text_comments += c_text.max(0) as usize;
                    total_replies += c_replies.max(0) as usize;
                    Some(ManifestVideoComments {
                        path: packed_path,
                        status: c_status,
                        source: c_source,
                        archived_at: c_archived_at,
                        root_comments: c_roots.max(0) as usize,
                        replies: c_replies.max(0) as usize,
                        total_text_comments: c_text.max(0) as usize,
                        media_only_skipped: c_media_skipped.max(0) as usize,
                        pages_retrieved: c_pages.max(0) as u32,
                        error: c_err,
                    })
                } else {
                    None
                };

                m_vids.push(ManifestVideo {
                    id: vid,
                    filename,
                    relative_path: rel_path,
                    title,
                    uploader,
                    position: vpos,
                    duration_secs: dur,
                    resolution: res,
                    file_size_bytes: fsize as u64,
                    original_size_bytes: osize.map(|n| n as u64),
                    codecs,
                    size_limit_enforced: enforced != 0,
                    audio_transcoded: atrans != 0,
                    warnings: warns,
                    comments: comments_meta,
                });
            }

            if !m_vids.is_empty() {
                manifest_cols.push(ManifestCollection {
                    id: cid.clone(),
                    name: name.clone(),
                    folder_name: folder_name.clone(),
                    is_favorites: *is_fav != 0,
                    position: *pos,
                    video_count: m_vids.len(),
                    videos: m_vids,
                });
            }
        }

        let manifest = ArchiveManifest {
            app: "Exit TikTok".to_string(),
            schema_version: 2,
            generated_at: Utc::now().to_rfc3339(),
            profile_username,
            profile_url,
            encoding_mode: encoding_mode.as_str().to_string(),
            max_video_size_bytes: max_size_bytes,
            avoid_h265,
            comments_included: include_comments,
            total_collections: manifest_cols.len(),
            total_videos: videos_to_pack.len(),
            failed_videos: failed_count as usize,
            total_text_comments,
            total_replies,
            collections: manifest_cols,
        };

        let tmp_zip = self.storage.job_archive_tmp_path(&user_id, job_id).unwrap();
        let final_zip = self.storage.job_archive_path(&user_id, job_id).unwrap();
        let offline_dir = self.config.offline_viewer_dir.clone();

        let (pack_tx, mut pack_rx) = tokio::sync::mpsc::unbounded_channel::<(f64, bool)>();
        let pack_tx_prog = pack_tx.clone();
        let pack_tx_val = pack_tx.clone();
        drop(pack_tx);

        let progress_worker = self.clone();
        let progress_job_id = job_id.to_string();
        let progress_task = tokio::spawn(async move {
            while let Some((pct, is_validating)) = pack_rx.recv().await {
                let clamped_pct = pct.clamp(0.0, if is_validating { 96.0 } else { 92.0 });
                let now = Utc::now().to_rfc3339();
                if is_validating {
                    let _ = sqlx::query(
                        r#"
                        UPDATE jobs
                        SET status = 'validating',
                            stage_message = 'Validating ZIP archive integrity and manifest...',
                            packaging_progress = MAX(packaging_progress, ?),
                            updated_at = ?
                        WHERE id = ?
                        "#,
                    )
                    .bind(clamped_pct)
                    .bind(&now)
                    .bind(&progress_job_id)
                    .execute(&progress_worker.pool)
                    .await;
                } else {
                    let msg = format!("Packaging ZIP archive ({:.0}%)...", clamped_pct);
                    let _ = sqlx::query(
                        r#"
                        UPDATE jobs
                        SET status = 'packaging',
                            stage_message = ?,
                            packaging_progress = MAX(packaging_progress, ?),
                            updated_at = ?
                        WHERE id = ?
                        "#,
                    )
                    .bind(&msg)
                    .bind(clamped_pct)
                    .bind(&now)
                    .bind(&progress_job_id)
                    .execute(&progress_worker.pool)
                    .await;
                }
                progress_worker.refresh_counts(&progress_job_id).await;
                progress_worker.emit(&progress_job_id).await;
            }
        });

        let pack_result = tokio::task::spawn_blocking(move || {
            build_archive_zip(
                &tmp_zip,
                &final_zip,
                &offline_dir,
                &manifest,
                &videos_to_pack,
                &comments_to_pack,
                move |p| {
                    let _ = pack_tx_prog.send((p.fraction() * 92.0, false));
                },
                move || {
                    let _ = pack_tx_val.send((96.0, true));
                },
            )
        })
        .await
        .map_err(|e| format!("Archive task panicked: {e}"))
        .and_then(|r| r);

        let _ = progress_task.await;

        match pack_result {
            Ok(zip_size) => {
                let has_warnings =
                    failed_count > 0 || !discovery_errors.is_empty() || partial_or_failed_comments > 0;
                let final_status = if has_warnings {
                    "completed_with_warnings"
                } else {
                    "completed"
                };
                let summary = if final_status == "completed_with_warnings" {
                    let mut parts = Vec::new();
                    if failed_count > 0 {
                        parts.push(format!("{failed_count} video(s) could not be archived."));
                    }
                    if partial_or_failed_comments > 0 {
                        parts.push(format!(
                            "{partial_or_failed_comments} video(s) had partial or failed comment extraction."
                        ));
                    }
                    if !discovery_errors.is_empty() {
                        parts.push(discovery_errors.join(" | "));
                    }
                    Some(parts.join(" "))
                } else {
                    None
                };
                let msg = if final_status == "completed" {
                    "Archive ready for download.".to_string()
                } else if failed_count > 0 {
                    format!("Archive ready with warnings ({failed_count} video(s) skipped).")
                } else {
                    format!(
                        "Archive ready with warnings ({partial_or_failed_comments} comment set(s) partial or unavailable)."
                    )
                };
                let now_dt = Utc::now();
                let now = now_dt.to_rfc3339();
                let expire_at = crate::retention::compute_expire_at(now_dt).to_rfc3339();
                let _ = sqlx::query(
                    r#"
                    UPDATE jobs
                    SET status = ?,
                        stage_message = ?,
                        current_collection = NULL,
                        current_video = NULL,
                        archive_size_bytes = ?,
                        archive_ready = 1,
                        archive_validated = 1,
                        video_progress = 100.0,
                        comment_progress = CASE WHEN include_comments != 0 THEN 100.0 ELSE 0.0 END,
                        packaging_progress = 100.0,
                        overall_progress = 100.0,
                        error_summary = ?,
                        finished_at = ?,
                        artifacts_expire_at = ?,
                        artifacts_status = 'available',
                        updated_at = ?
                    WHERE id = ?
                    "#,
                )
                .bind(final_status)
                .bind(&msg)
                .bind(zip_size as i64)
                .bind(summary)
                .bind(&now)
                .bind(&expire_at)
                .bind(&now)
                .bind(job_id)
                .execute(&self.pool)
                .await;

                self.emit(job_id).await;
            }
            Err(e) => {
                self.fail_job(job_id, &format!("ZIP packaging failed: {e}")).await;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn process_single_video_pipeline(
        &self,
        job_id: &str,
        user_id: &str,
        item: VideoWorkItem,
        downloads_dir: &PathBuf,
        processed_dir: &PathBuf,
        comments_dir: &PathBuf,
        encoding_mode: EncodingMode,
        max_size_bytes: Option<u64>,
        include_comments: bool,
        avoid_h265: bool,
        cancel: CancellationToken,
    ) {
        if cancel.is_cancelled() {
            return;
        }

        let need_video = item.status != "completed" && item.status != "failed";
        let need_comments = include_comments
            && matches!(item.comment_status.as_str(), "pending" | "fetching");

        let video_fut = async {
            if need_video {
                self.download_and_encode_video(
                    job_id,
                    user_id,
                    &item,
                    downloads_dir,
                    processed_dir,
                    encoding_mode,
                    max_size_bytes,
                    avoid_h265,
                    cancel.clone(),
                )
                .await;
            }
        };

        let comment_fut = async {
            if need_comments {
                self.fetch_and_store_comments(job_id, user_id, &item, comments_dir, cancel.clone())
                    .await;
            }
        };

        // Run video download/encoding and comment extraction concurrently!
        // Failure in comment extraction NEVER aborts or fails the video.
        tokio::join!(video_fut, comment_fut);
    }

    async fn fetch_and_store_comments(
        &self,
        job_id: &str,
        user_id: &str,
        item: &VideoWorkItem,
        comments_dir: &PathBuf,
        cancel: CancellationToken,
    ) {
        if cancel.is_cancelled() {
            return;
        }

        // Acquire a concurrency slot BEFORE marking 'fetching' so queued comments stay 'pending'
        // in the database and UI counters accurately reflect active comment fetches.
        let comment_permit = tokio::select! {
            p = self.comment_video_sem.acquire() => p.ok(),
            _ = cancel.cancelled() => None,
        };
        if comment_permit.is_none() || cancel.is_cancelled() {
            return;
        }

        let _ = sqlx::query(
            "UPDATE job_videos SET comment_status = 'fetching', updated_at = ? WHERE id = ?",
        )
        .bind(Utc::now().to_rfc3339())
        .bind(&item.row_id)
        .execute(&self.pool)
        .await;
        self.refresh_counts(job_id).await;
        self.emit(job_id).await;

        let options = CommentFetchOptions {
            page_size: self.config.comment_page_size,
            max_root_pages: self.config.comment_max_root_pages,
            max_reply_pages: self.config.comment_max_reply_pages,
        };

        let summary = archive_video_comments(
            self.comment_provider.as_ref(),
            &self.comment_scheduler,
            comments_dir,
            user_id,
            &item.video_id,
            &item.source_url,
            &options,
            &cancel,
        )
        .await;
        drop(comment_permit);

        if cancel.is_cancelled() && summary.status == CommentStatus::Failed {
            let _ = sqlx::query(
                "UPDATE job_videos SET comment_status = 'pending', updated_at = ? WHERE id = ?",
            )
            .bind(Utc::now().to_rfc3339())
            .bind(&item.row_id)
            .execute(&self.pool)
            .await;
            return;
        }

        let _ = sqlx::query(
            r#"
            UPDATE job_videos
            SET comment_status = ?,
                comment_source = ?,
                comment_relative_path = ?,
                comment_root_count = ?,
                comment_reply_count = ?,
                comment_text_retained = ?,
                comment_media_skipped = ?,
                comment_pages_retrieved = ?,
                comment_error = ?,
                comment_archived_at = ?,
                updated_at = ?
            WHERE id = ?
            "#,
        )
        .bind(summary.status.as_str())
        .bind(&summary.source)
        .bind(&summary.relative_path)
        .bind(summary.root_comments as i64)
        .bind(summary.replies as i64)
        .bind(summary.text_retained as i64)
        .bind(summary.media_skipped as i64)
        .bind(summary.pages_retrieved as i64)
        .bind(&summary.error)
        .bind(&summary.archived_at)
        .bind(Utc::now().to_rfc3339())
        .bind(&item.row_id)
        .execute(&self.pool)
        .await;

        self.refresh_counts(job_id).await;
        self.emit(job_id).await;
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_and_encode_video(
        &self,
        job_id: &str,
        user_id: &str,
        item: &VideoWorkItem,
        downloads_dir: &PathBuf,
        processed_dir: &PathBuf,
        encoding_mode: EncodingMode,
        max_size_bytes: Option<u64>,
        avoid_h265: bool,
        cancel: CancellationToken,
    ) {
        if cancel.is_cancelled() {
            return;
        }

        // Stage 1: Download (skip if already downloaded & file still exists from crash recovery)
        let format_selector = format_selector_for_mode(encoding_mode, avoid_h265);
        let raw_path = if item.status == "downloaded" {
            match item.raw_path.as_deref().map(PathBuf::from) {
                Some(p) if p.exists() => p,
                _ => match self.download_with_retries(job_id, user_id, item, downloads_dir, format_selector, &cancel).await {
                    Some(p) => p,
                    None => return,
                },
            }
        } else {
            match self.download_with_retries(job_id, user_id, item, downloads_dir, format_selector, &cancel).await {
                Some(p) => p,
                None => return,
            }
        };

        if cancel.is_cancelled() {
            let _ = tokio::fs::remove_file(&raw_path).await;
            return;
        }

        // Stage 2: Persist downloaded state & decide whether compression is needed
        let _ = sqlx::query(
            "UPDATE job_videos SET status = 'downloaded', raw_path = ?, updated_at = ? WHERE id = ?",
        )
        .bind(raw_path.to_string_lossy().to_string())
        .bind(Utc::now().to_rfc3339())
        .bind(&item.row_id)
        .execute(&self.pool)
        .await;
        self.emit(job_id).await;

        let safe_title = sanitize_path_component(&item.title, &item.video_id, 48);
        let output_filename = format!("video-{:03}-{safe_title}.mp4", item.pos);
        let col_proc_dir = processed_dir.join(&item.folder_name);
        let out_path = col_proc_dir.join(&output_filename);
        let relative_path = format!("collections/{}/{output_filename}", item.folder_name);
        let passlog_prefix = downloads_dir.join(format!("passlog-{}", item.row_id));

        let raw_size = tokio::fs::metadata(&raw_path).await.map(|m| m.len()).unwrap_or(0);
        let needs_compat = if avoid_h265 {
            match crate::encoding::ffmpeg::probe_media(&self.config.ffprobe_bin, &raw_path).await {
                Ok(info) => !crate::encoding::ffmpeg::is_browser_compatible_h264(&info),
                Err(_) => true,
            }
        } else {
            false
        };
        let needs_compression = !encoding_mode.is_no_compression()
            || max_size_bytes.map(|limit| raw_size > limit).unwrap_or(false)
            || needs_compat;

        let comp_permit = if needs_compression {
            let Some(p) = self.compression_scheduler.acquire(user_id, &cancel).await else {
                return;
            };
            Some(p)
        } else {
            None
        };

        if cancel.is_cancelled() {
            drop(comp_permit);
            return;
        }

        let _ = sqlx::query(
            "UPDATE job_videos SET status = 'encoding', updated_at = ? WHERE id = ?",
        )
        .bind(Utc::now().to_rfc3339())
        .bind(&item.row_id)
        .execute(&self.pool)
        .await;

        let stage_msg = if needs_compat && encoding_mode.is_no_compression() {
            format!("Converting video from '{}' to H.264 for compatibility...", item.col_name)
        } else if needs_compression {
            format!("Compressing video from '{}' ({})...", item.col_name, encoding_mode.as_str())
        } else {
            format!("Preserving original streams from '{}' (no compression)...", item.col_name)
        };
        self.update_job_status(
            job_id,
            if needs_compression { "encoding" } else { "downloading" },
            &stage_msg,
            Some(&item.col_name),
            Some(&item.title),
        )
        .await;

        let use_gpu = comp_permit
            .as_ref()
            .map(|p| p.prefer_gpu)
            .unwrap_or(false);
        let enc_start = Instant::now();
        let enc_res = process_video(
            &self.config.ffmpeg_bin,
            &self.config.ffprobe_bin,
            &raw_path,
            &out_path,
            encoding_mode,
            max_size_bytes,
            &passlog_prefix,
            use_gpu,
            avoid_h265,
        )
        .await;
        let enc_elapsed_ms = enc_start.elapsed().as_millis() as u64;

        // Release compression slot ONLY AFTER FFmpeg has fully exited
        drop(comp_permit);

        // Clean up raw downloaded source once processed (saves disk space)
        let _ = tokio::fs::remove_file(&raw_path).await;

        match enc_res {
            Ok(info) => {
                self.compression_scheduler.record_success(
                    &info.encoder_used,
                    info.gpu_fallback,
                    enc_elapsed_ms,
                    info.original_size_bytes,
                    info.final_size_bytes,
                );
                let warnings_json = if info.warnings.is_empty() {
                    None
                } else {
                    serde_json::to_string(&info.warnings).ok()
                };
                let _ = sqlx::query(
                    r#"
                    UPDATE job_videos
                    SET status = 'completed',
                        raw_path = NULL,
                        output_filename = ?,
                        relative_path = ?,
                        original_size_bytes = ?,
                        final_size_bytes = ?,
                        original_resolution = ?,
                        final_resolution = ?,
                        original_codecs = ?,
                        final_codecs = ?,
                        duration_secs = ?,
                        applied_encoding_mode = ?,
                        size_limit_enforced = ?,
                        audio_transcoded = ?,
                        encoder_used = ?,
                        warnings = ?,
                        error_message = NULL,
                        updated_at = ?
                    WHERE id = ?
                    "#,
                )
                .bind(&output_filename)
                .bind(&relative_path)
                .bind(info.original_size_bytes as i64)
                .bind(info.final_size_bytes as i64)
                .bind(&info.original_resolution)
                .bind(&info.final_resolution)
                .bind(&info.original_codecs)
                .bind(&info.final_codecs)
                .bind(info.duration_secs)
                .bind(&info.applied_encoding_mode)
                .bind(if info.size_limit_enforced { 1 } else { 0 })
                .bind(if info.audio_transcoded { 1 } else { 0 })
                .bind(&info.encoder_used)
                .bind(warnings_json)
                .bind(Utc::now().to_rfc3339())
                .bind(&item.row_id)
                .execute(&self.pool)
                .await;
            }
            Err(e) => {
                self.compression_scheduler.record_failure();
                self.mark_video_failed(&item.row_id, &e).await;
            }
        }
        self.refresh_counts(job_id).await;
        self.emit(job_id).await;
    }

    async fn download_with_retries(
        &self,
        job_id: &str,
        user_id: &str,
        item: &VideoWorkItem,
        downloads_dir: &PathBuf,
        format_selector: &str,
        cancel: &CancellationToken,
    ) -> Option<PathBuf> {
        let origin = extract_origin_host(&item.source_url);
        let max_retries = self.download_scheduler.max_retries();
        let mut last_err: Option<DownloadError> = None;

        for attempt in 0..=max_retries {
            if cancel.is_cancelled() {
                return None;
            }

            let Some(dl_permit) = self
                .download_scheduler
                .acquire(user_id, &origin, cancel)
                .await
            else {
                return None;
            };

            let _ = sqlx::query(
                "UPDATE job_videos SET status = 'downloading', attempts = attempts + 1, updated_at = ? WHERE id = ?",
            )
            .bind(Utc::now().to_rfc3339())
            .bind(&item.row_id)
            .execute(&self.pool)
            .await;

            self.update_job_status(
                job_id,
                "downloading",
                &format!("Downloading from '{}'...", item.col_name),
                Some(&item.col_name),
                Some(&item.title),
            )
            .await;

            let started = Instant::now();
            let res = tokio::select! {
                r = download_single_video(
                    &self.config.ytdlp_bin,
                    &item.source_url,
                    downloads_dir,
                    &item.video_id,
                    self.config.ytdlp_concurrent_fragments,
                    format_selector,
                ) => r,
                _ = cancel.cancelled() => {
                    drop(dl_permit);
                    return None;
                }
            };
            let elapsed_ms = started.elapsed().as_millis() as u64;
            drop(dl_permit);

            match res {
                Ok((path, bytes)) => {
                    self.download_scheduler.record_success(bytes, elapsed_ms).await;
                    return Some(path);
                }
                Err(err) => {
                    self.download_scheduler.record_error(&err).await;
                    let can_retry = err.is_retryable() && attempt < max_retries;
                    last_err = Some(err.clone());
                    if !can_retry {
                        break;
                    }
                    self.download_scheduler.record_retry();
                    let rate_limited =
                        err.kind == crate::downloads::ytdlp::DownloadErrorKind::RateLimited;
                    let backoff = self.download_scheduler.backoff_delay(attempt, rate_limited);
                    tracing::warn!(
                        job_id = %job_id,
                        video_id = %item.video_id,
                        attempt = attempt + 1,
                        backoff_ms = backoff.as_millis() as u64,
                        error = %err.message,
                        "transient download error; backing off before retry"
                    );
                    let _ = sqlx::query(
                        "UPDATE job_videos SET status = 'pending', updated_at = ? WHERE id = ?",
                    )
                    .bind(Utc::now().to_rfc3339())
                    .bind(&item.row_id)
                    .execute(&self.pool)
                    .await;
                    tokio::select! {
                        _ = tokio::time::sleep(backoff) => {}
                        _ = cancel.cancelled() => return None,
                    }
                }
            }
        }

        self.download_scheduler.record_permanent_failure();
        let msg = last_err
            .map(|e| e.message)
            .unwrap_or_else(|| "Download failed".to_string());
        self.mark_video_failed(&item.row_id, &msg).await;
        self.refresh_counts(job_id).await;
        self.emit(job_id).await;
        None
    }

    async fn mark_video_failed(&self, vrow_id: &str, err: &str) {
        let now = Utc::now().to_rfc3339();
        let _ = sqlx::query(
            "UPDATE job_videos SET status = 'failed', error_message = ?, updated_at = ? WHERE id = ?",
        )
        .bind(err)
        .bind(&now)
        .bind(vrow_id)
        .execute(&self.pool)
        .await;
    }

    async fn fail_job(&self, job_id: &str, reason: &str) {
        let now_dt = Utc::now();
        let now = now_dt.to_rfc3339();
        let expire_at = crate::retention::compute_expire_at(now_dt).to_rfc3339();
        let _ = sqlx::query(
            r#"
            UPDATE jobs
            SET status = 'failed',
                stage_message = ?,
                error_summary = ?,
                current_collection = NULL,
                current_video = NULL,
                archive_ready = 0,
                archive_validated = 0,
                overall_progress = MIN(overall_progress, 99.0),
                finished_at = ?,
                artifacts_expire_at = ?,
                artifacts_status = 'available',
                updated_at = ?
            WHERE id = ?
            "#,
        )
        .bind(reason)
        .bind(reason)
        .bind(&now)
        .bind(&expire_at)
        .bind(&now)
        .bind(job_id)
        .execute(&self.pool)
        .await;
        self.emit(job_id).await;
    }

    async fn finish_cancelled(&self, job_id: &str) {
        let now_dt = Utc::now();
        let now = now_dt.to_rfc3339();
        let expire_at = crate::retention::compute_expire_at(now_dt).to_rfc3339();
        let _ = sqlx::query(
            r#"
            UPDATE jobs
            SET status = 'cancelled',
                stage_message = 'Job cancelled by user.',
                current_collection = NULL,
                current_video = NULL,
                finished_at = COALESCE(finished_at, ?),
                artifacts_expire_at = COALESCE(artifacts_expire_at, ?),
                artifacts_status = CASE WHEN artifacts_deleted_at IS NULL THEN 'available' ELSE artifacts_status END,
                updated_at = ?
            WHERE id = ?
            "#,
        )
        .bind(&now)
        .bind(&expire_at)
        .bind(&now)
        .bind(job_id)
        .execute(&self.pool)
        .await;
        self.emit(job_id).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    fn process_alive(pid: &str) -> bool {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        !stat.contains(") Z ")
    }

    #[test]
    fn unified_progress_weights_with_comments() {
        let p = compute_unified_progress(5.0, 10.0, 10, true, 0.0, false, 0.0);
        // 0.5*65 + 1.0*20 + 0*15 = 52.5
        assert!((p.video - 50.0).abs() < 1e-6);
        assert!((p.comments - 100.0).abs() < 1e-6);
        assert!((p.packaging - 0.0).abs() < 1e-6);
        assert!((p.overall - 52.5).abs() < 1e-6);
    }

    #[test]
    fn unified_progress_weights_without_comments() {
        let p = compute_unified_progress(5.0, 0.0, 10, false, 0.5, false, 0.0);
        // 0.5*82 + 0.5*18 = 50.0
        assert!((p.video - 50.0).abs() < 1e-6);
        assert!((p.comments - 0.0).abs() < 1e-6);
        assert!((p.packaging - 50.0).abs() < 1e-6);
        assert!((p.overall - 50.0).abs() < 1e-6);
    }

    #[test]
    fn unified_progress_is_monotonic() {
        let p = compute_unified_progress(2.0, 2.0, 10, true, 0.0, false, 64.0);
        assert!((p.overall - 64.0).abs() < 1e-6);
    }

    #[test]
    fn unified_progress_never_reaches_100_until_validated_and_ready() {
        let p_pack_done = compute_unified_progress(10.0, 10.0, 10, true, 1.0, false, 98.5);
        assert!(p_pack_done.overall <= 99.0);
        assert!((p_pack_done.overall - 99.0).abs() < 1e-6);

        let p_prev_100 = compute_unified_progress(10.0, 10.0, 10, false, 1.0, false, 100.0);
        assert!(p_prev_100.overall <= 99.0);

        let p_ready = compute_unified_progress(10.0, 10.0, 10, true, 1.0, true, 99.0);
        assert!((p_ready.overall - 100.0).abs() < 1e-6);
        assert!((p_ready.packaging - 100.0).abs() < 1e-6);
    }

    #[tokio::test]
    async fn cancelling_job_kills_running_subprocess() {
        let root = std::env::temp_dir().join(format!("exit-tiktok-cancel-{}", uuid::Uuid::new_v4()));
        let storage = Storage::new(root.clone());
        storage.ensure_base_dirs().await.unwrap();
        let pool = crate::database::init_db(&root.join("database/exit-tiktok.db"))
            .await
            .unwrap();

        let now = Utc::now().to_rfc3339();
        let job_id = "cancel-job-1".to_string();
        sqlx::query("INSERT INTO users (id, login, password_hash, created_at) VALUES ('u1', 'u1', 'h', ?)")
            .bind(&now)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO jobs (id, user_id, profile_url, profile_username, encoding_mode, status, created_at, updated_at) VALUES (?, 'u1', 'https://www.tiktok.com/@u', 'u', 'normal', 'queued', ?, ?)",
        )
        .bind(&job_id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO job_collections (id, job_id, collection_id, name, folder_name, collection_url, position, status) VALUES ('c1', ?, '1', 'c', 'c', 'https://www.tiktok.com/@u/collection/c-1', 1, 'pending')",
        )
        .bind(&job_id)
        .execute(&pool)
        .await
        .unwrap();

        let pid_file = root.join("ytdlp.pid");
        let fake_ytdlp = root.join("fake-ytdlp.sh");
        std::fs::write(&fake_ytdlp, format!("#!/bin/sh\necho $$ > {}\nexec sleep 60\n", pid_file.display())).unwrap();
        std::fs::set_permissions(&fake_ytdlp, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut config = AppConfig::from_env();
        config.data_dir = root.clone();
        config.ytdlp_bin = fake_ytdlp.to_string_lossy().into_owned();
        let worker = WorkerHandle::new(
            pool.clone(),
            Arc::new(config),
            storage,
            GpuCapabilities::cpu_only("test"),
        );
        worker.clone().spawn_loop();

        let mut pid = String::new();
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            pid = std::fs::read_to_string(&pid_file).unwrap_or_default().trim().to_string();
            if !pid.is_empty() {
                break;
            }
        }
        assert!(!pid.is_empty() && process_alive(&pid), "subprocess never started");

        worker.request_cancel(&job_id).await;
        tokio::time::sleep(Duration::from_secs(2)).await;

        assert!(!process_alive(&pid), "subprocess survived cancellation");
        let (status,): (String,) = sqlx::query_as("SELECT status FROM jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "cancelled");
        let _ = std::fs::remove_dir_all(&root);
    }
}
