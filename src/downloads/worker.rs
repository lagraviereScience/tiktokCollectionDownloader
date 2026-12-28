use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use sqlx::SqlitePool;
use tokio::sync::{broadcast, Mutex, Notify, Semaphore};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::archives::zip_builder::{
    build_archive_zip, ArchiveManifest, AuthorFileToPack, CommentFileToPack, ManifestAuthorSummary,
    ManifestCollection, ManifestVideo, ManifestVideoComments, ResearchFileToPack, VideoToPack,
};
use crate::authors::extractor::fetch_author_profile_snapshot;
use crate::authors::links::{detect_link_aggregator, merge_author_links, LinkAggregator};
use crate::authors::{
    compute_author_key_for_video, is_unknown_author_key, sanitize_tiktok_handle, AuthorLink,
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
use crate::linktree::exports::{
    build_data_dictionary, render_authors_csv, render_links_csv, render_platform_summary_csv,
    render_profiles_csv, AuthorExportRow,
};
use crate::linktree::{
    canonicalize_linktree_key, compute_snapshot_diff, models::pseudonymize_diff,
    pseudonymize_snapshot, LinktreeFetcher, LinktreeProfileSnapshot, CLASSIFIER_VERSION,
    PARSER_VERSION, RESEARCH_SCHEMA_VERSION,
};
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

    let raw_overall =
        (video_frac * w_video + comment_frac * w_comment + pack_frac * w_pack) * 100.0;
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
    author_sem: Arc<Semaphore>,
    author_next_start: Arc<Mutex<Instant>>,
    author_client: Option<reqwest::Client>,
    linktree_fetcher: LinktreeFetcher,
    cancel_tokens: Arc<Mutex<HashMap<String, CancellationToken>>>,
    active_jobs: Arc<std::sync::atomic::AtomicUsize>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct JobAuthorRow {
    author_key: String,
    tiktok_user_id: Option<String>,
    username: Option<String>,
    display_name: Option<String>,
    bio: Option<String>,
    profile_url: Option<String>,
    verified: Option<i64>,
    is_private: i64,
    links_json: String,
    status: String,
    source: Option<String>,
    error_message: Option<String>,
    archived_at: Option<String>,
    profile_last_checked_at: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct CompletedVideoRow {
    video_id: String,
    output_filename: String,
    title: String,
    description: Option<String>,
    uploader: Option<String>,
    uploader_id: Option<String>,
    uploader_display_name: Option<String>,
    author_key: Option<String>,
    published_at: Option<String>,
    published_at_precision: Option<String>,
    hashtags_json: Option<String>,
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
            recovery_interval: std::time::Duration::from_secs(
                config.resource_recovery_interval_secs,
            ),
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
        let author_sem = Arc::new(Semaphore::new(config.max_concurrent_authors.max(1)));
        let author_client = crate::authors::ssrf::build_safe_client()
            .map_err(|e| tracing::warn!("author HTTP client init failed: {e}"))
            .ok();
        let linktree_fetcher = LinktreeFetcher::new(2, 500);

        tracing::info!(
            max_concurrent_jobs = config.max_concurrent_jobs,
            max_concurrent_discovery = config.max_concurrent_discovery,
            max_concurrent_downloads = config.max_concurrent_downloads,
            max_downloads_per_origin = config.max_concurrent_downloads_per_origin,
            max_concurrent_compression = compression_scheduler.max_global(),
            min_concurrent_compression = config.min_concurrent_compression,
            max_concurrent_comments = config.max_concurrent_comments,
            max_concurrent_authors = config.max_concurrent_authors,
            comment_page_size = config.comment_page_size,
            cpu_high = config.cpu_high_watermark,
            cpu_critical = config.cpu_critical_watermark,
            gpu_high = config.gpu_high_watermark,
            gpu_critical = config.gpu_critical_watermark,
            gpu_nvenc_enabled = compression_scheduler.gpu_enabled(),
            download_start_interval_ms = config.download_start_interval_ms,
            author_start_interval_ms = config.author_start_interval_ms,
            ytdlp_concurrent_fragments = config.ytdlp_concurrent_fragments,
            "initialized global discovery, download, comment, author, and adaptive compression schedulers"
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
            author_sem,
            author_next_start: Arc::new(Mutex::new(Instant::now())),
            author_client,
            linktree_fetcher,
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
                tracing::info!(
                    "recovered {} interrupted job(s) to queued state",
                    r.rows_affected()
                );
            }
        }

        // Videos interrupted while encoding that still have their raw_path on disk
        // revert to 'downloaded' so they skip re-downloading.
        let enc_rows: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT id, raw_path FROM job_videos WHERE status = 'encoding'")
                .fetch_all(&self.pool)
                .await
                .unwrap_or_default();

        for (vid_id, raw_opt) in enc_rows {
            let has_raw = raw_opt
                .as_deref()
                .map(|p| std::path::Path::new(p).exists())
                .unwrap_or(false);
            let next_status = if has_raw { "downloaded" } else { "pending" };
            let _ = sqlx::query("UPDATE job_videos SET status = ?, updated_at = ? WHERE id = ?")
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

        // Authors interrupted mid-fetch (or mid-Linktree-fetch) revert to pending so profiles resume cleanly
        let _ = sqlx::query("UPDATE job_authors SET status = 'pending' WHERE status = 'fetching'")
            .execute(&self.pool)
            .await;
        let _ = sqlx::query(
            "UPDATE job_authors SET linktree_status = 'pending' WHERE linktree_status = 'fetching'",
        )
        .execute(&self.pool)
        .await;
    }

    pub fn spawn_loop(self) {
        let sem = Arc::new(Semaphore::new(self.config.max_concurrent_jobs));
        tokio::spawn(async move {
            loop {
                match self.claim_next_job().await {
                    Ok(Some(job_id)) => {
                        let Ok(permit) = sem.clone().acquire_owned().await else {
                            tracing::error!("job semaphore closed unexpectedly");
                            break;
                        };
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
        #[allow(clippy::type_complexity)]
        let job_row: Option<(String, String, String, String, Option<i64>, i64, i64)> = sqlx::query_as(
            "SELECT user_id, profile_url, profile_username, encoding_mode, max_video_size_bytes, include_comments, avoid_h265 FROM jobs WHERE id = ?",
        )
        .bind(job_id)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        let Some((
            user_id,
            profile_url,
            profile_username,
            encoding_mode_str,
            max_size_opt,
            include_comments_int,
            avoid_h265_int,
        )) = job_row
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
        let authors_dir = match self.storage.job_authors_dir(&user_id, job_id) {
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
        #[allow(clippy::type_complexity)]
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
        let mut author_tasks: JoinSet<()> = JoinSet::new();
        let mut authors_scheduled: HashSet<String> = HashSet::new();
        let mut spawned_any_work = false;

        // Backfill any missing job_authors rows left by a crash between inserting job_videos and upserting authors.
        #[allow(clippy::type_complexity)]
        let orphan_authors: Vec<(String, Option<String>, Option<String>, Option<String>)> =
            sqlx::query_as(
                r#"
                SELECT DISTINCT author_key, uploader_id, uploader, uploader_display_name
                FROM job_videos
                WHERE job_id = ?
                  AND author_key IS NOT NULL
                  AND author_key != ''
                  AND author_key != 'unknown'
                  AND author_key NOT LIKE 'unknown:%'
                  AND NOT EXISTS (
                      SELECT 1 FROM job_authors a
                      WHERE a.job_id = job_videos.job_id AND a.author_key = job_videos.author_key
                  )
                "#,
            )
            .bind(job_id)
            .fetch_all(&self.pool)
            .await
            .unwrap_or_default();
        for (akey, uid, uname, dname) in orphan_authors {
            let purl = sanitize_tiktok_handle(uname.as_deref())
                .map(|u| format!("https://www.tiktok.com/@{u}"));
            let _ = sqlx::query(
                r#"
                INSERT OR IGNORE INTO job_authors (
                    id, job_id, author_key, tiktok_user_id, username, display_name,
                    profile_url, status, source
                ) VALUES (?, ?, ?, ?, ?, ?, ?, 'pending', 'video_metadata')
                "#,
            )
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(job_id)
            .bind(&akey)
            .bind(&uid)
            .bind(&uname)
            .bind(&dname)
            .bind(&purl)
            .execute(&self.pool)
            .await;
        }

        // Resume any pending author profile or Linktree extractions left by crash recovery / upgrades.
        #[allow(clippy::type_complexity)]
        let pending_authors: Vec<(String, Option<String>, Option<String>, Option<String>)> =
            sqlx::query_as(
                "SELECT author_key, tiktok_user_id, username, display_name FROM job_authors WHERE job_id = ? AND (status IN ('pending', 'fetching') OR linktree_status != 'done')",
            )
            .bind(job_id)
            .fetch_all(&self.pool)
            .await
            .unwrap_or_default();
        for (akey, uid, uname, dname) in pending_authors {
            if !is_unknown_author_key(&akey)
                && sanitize_tiktok_handle(uname.as_deref()).is_some()
                && authors_scheduled.insert(akey.clone())
            {
                let worker = self.clone();
                let jid = job_id.to_string();
                let user_id_c = user_id.clone();
                let tok = cancel.clone();
                author_tasks.spawn(async move {
                    worker
                        .fetch_and_store_author(&user_id_c, &jid, &akey, uid, uname, dname, tok)
                        .await;
                });
            }
        }

        // Immediately enqueue any already-discovered videos needing video or comment work (resume/recovery path).
        #[allow(clippy::type_complexity)]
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

        for (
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
        ) in existing_work
        {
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
            #[allow(clippy::type_complexity)]
            let mut disc_set: JoinSet<(
                String,
                String,
                String,
                Result<Vec<crate::downloads::ytdlp::CollectionVideoEntry>, String>,
            )> = JoinSet::new();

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
                    author_tasks.abort_all();
                    while disc_set.join_next().await.is_some() {}
                    while pipeline_tasks.join_next().await.is_some() {}
                    while author_tasks.join_next().await.is_some() {}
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
                        let initial_comment_status = if include_comments {
                            "pending"
                        } else {
                            "skipped"
                        };
                        let mut new_items = Vec::with_capacity(entries.len());
                        for entry in &entries {
                            let vid_row_id = uuid::Uuid::new_v4().to_string();
                            let author_key = compute_author_key_for_video(
                                entry.uploader_id.as_deref(),
                                entry.uploader.as_deref(),
                                &entry.video_id,
                            );
                            let hashtags_json = if entry.hashtags.is_empty() {
                                None
                            } else {
                                serde_json::to_string(&entry.hashtags).ok()
                            };
                            let ins = sqlx::query(
                                r#"
                                INSERT OR IGNORE INTO job_videos (
                                    id, job_id, job_collection_id, video_id, source_url, title, description,
                                    uploader, uploader_id, uploader_display_name, author_key,
                                    published_at, published_at_precision, hashtags_json,
                                    position, status, comment_status, duration_secs, created_at, updated_at
                                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?, ?, ?)
                                "#,
                            )
                            .bind(&vid_row_id)
                            .bind(job_id)
                            .bind(&jc_id)
                            .bind(&entry.video_id)
                            .bind(&entry.source_url)
                            .bind(&entry.title)
                            .bind(&entry.description)
                            .bind(&entry.uploader)
                            .bind(&entry.uploader_id)
                            .bind(&entry.display_name)
                            .bind(&author_key)
                            .bind(&entry.published_at)
                            .bind(&entry.published_at_precision)
                            .bind(&hashtags_json)
                            .bind(entry.position)
                            .bind(initial_comment_status)
                            .bind(entry.duration_secs)
                            .bind(&now)
                            .bind(&now)
                            .execute(&self.pool)
                            .await;
                            if let Ok(res) = ins {
                                if res.rows_affected() == 1 {
                                    if !is_unknown_author_key(&author_key) {
                                        self.upsert_and_schedule_author(
                                            &user_id,
                                            job_id,
                                            &author_key,
                                            entry.uploader_id.as_deref(),
                                            entry.uploader.as_deref(),
                                            entry.display_name.as_deref(),
                                            &mut authors_scheduled,
                                            &mut author_tasks,
                                            &cancel,
                                        )
                                        .await;
                                    }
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
                        let next_status = if spawned_any_work {
                            "downloading"
                        } else {
                            "discovering"
                        };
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
            author_tasks.abort_all();
            while pipeline_tasks.join_next().await.is_some() {}
            while author_tasks.join_next().await.is_some() {}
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
                    author_tasks.abort_all();
                    // Wait for aborted tasks to unwind & kill child processes before continuing
                    while pipeline_tasks.join_next().await.is_some() {}
                    while author_tasks.join_next().await.is_some() {}
                    self.finish_cancelled(job_id).await;
                    return;
                }
            }
        }

        // Wait for any remaining deduplicated author profile fetches before packaging
        if !author_tasks.is_empty() {
            while author_tasks.join_next().await.is_some() {
                if self.is_cancelled(job_id, &cancel).await {
                    author_tasks.abort_all();
                    while author_tasks.join_next().await.is_some() {}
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

        // Load job_authors first so packaging can reconcile `handle:<name>` into `id:<uid>` when known.
        let author_rows: Vec<JobAuthorRow> = match sqlx::query_as(
            r#"
            SELECT author_key, tiktok_user_id, username, display_name, bio, profile_url,
                   verified, is_private, links_json, status, source, error_message,
                   archived_at, profile_last_checked_at
            FROM job_authors
            WHERE job_id = ?
            "#,
        )
        .bind(job_id)
        .fetch_all(&self.pool)
        .await
        {
            Ok(rows) => rows,
            Err(e) => {
                self.fail_job(job_id, &format!("Database error loading authors: {e}"))
                    .await;
                return;
            }
        };
        let author_row_by_key: HashMap<String, JobAuthorRow> = author_rows
            .into_iter()
            .map(|r| (r.author_key.clone(), r))
            .collect();
        let mut id_by_handle: HashMap<String, String> = HashMap::new();
        for (k, r) in &author_row_by_key {
            if k.starts_with("id:") {
                if let Some(u) = sanitize_tiktok_handle(r.username.as_deref()) {
                    id_by_handle.insert(u.to_ascii_lowercase(), k.clone());
                }
            }
        }

        // Track per-author archived videos & stats while building collections (real attributed authors only)
        struct AuthorAgg {
            videos: Vec<serde_json::Value>,
            by_collection: BTreeMap<String, usize>,
            earliest_pub: Option<String>,
            latest_pub: Option<String>,
            total_text_comments: usize,
            total_replies: usize,
            seed_uid: Option<String>,
            seed_username: Option<String>,
            seed_display: Option<String>,
        }
        let mut author_aggs: BTreeMap<String, AuthorAgg> = BTreeMap::new();
        let mut author_id_map: BTreeMap<String, String> = BTreeMap::new();
        let mut next_author_num = 1usize;
        let mut assign_author_id = |key: &str| -> Option<String> {
            if is_unknown_author_key(key) {
                return None;
            }
            if let Some(existing) = author_id_map.get(key) {
                return Some(existing.clone());
            }
            let id = format!("author-{next_author_num:03}");
            next_author_num += 1;
            author_id_map.insert(key.to_string(), id.clone());
            Some(id)
        };

        for (jc_id, cid, name, folder_name, _url, is_fav, pos, _st) in &collections {
            let vids: Vec<CompletedVideoRow> = sqlx::query_as(
                r#"
                SELECT video_id, output_filename, title, description, uploader,
                       uploader_id, uploader_display_name, author_key,
                       published_at, published_at_precision, hashtags_json,
                       position, duration_secs,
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
                    description,
                    uploader,
                    uploader_id,
                    uploader_display_name,
                    author_key: db_author_key,
                    published_at,
                    published_at_precision,
                    hashtags_json,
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
                let hashtags: Vec<String> = hashtags_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_else(|| {
                        crate::authors::extract_hashtags(description.as_deref().unwrap_or(&title))
                    });

                let raw_author_key = db_author_key.filter(|s| !s.is_empty()).unwrap_or_else(|| {
                    compute_author_key_for_video(uploader_id.as_deref(), uploader.as_deref(), &vid)
                });
                // Reconcile `handle:<uname>` onto canonical `id:<uid>` when resolved!
                let effective_author_key = if let Some(h) = raw_author_key.strip_prefix("handle:") {
                    id_by_handle.get(h).cloned().unwrap_or(raw_author_key)
                } else {
                    raw_author_key
                };
                let assigned_author_id = assign_author_id(&effective_author_key);

                videos_to_pack.push(VideoToPack {
                    archive_path: rel_path.clone(),
                    disk_path,
                });

                let mut video_text_comments = 0usize;
                let mut video_replies = 0usize;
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
                            video_text_comments = c_text.max(0) as usize;
                            video_replies = c_replies.max(0) as usize;
                        } else {
                            tracing::warn!(job_id = %job_id, video_id = %vid, path = %crel, "comment JSON missing on disk during packaging");
                        }
                    }
                    total_text_comments += video_text_comments;
                    total_replies += video_replies;
                    Some(ManifestVideoComments {
                        path: packed_path,
                        status: c_status,
                        source: c_source,
                        archived_at: c_archived_at,
                        root_comments: if video_text_comments > 0 || video_replies > 0 {
                            c_roots.max(0) as usize
                        } else {
                            0
                        },
                        replies: video_replies,
                        total_text_comments: video_text_comments,
                        media_only_skipped: c_media_skipped.max(0) as usize,
                        pages_retrieved: c_pages.max(0) as u32,
                        error: c_err,
                    })
                } else {
                    None
                };

                if assigned_author_id.is_some() {
                    let agg = author_aggs
                        .entry(effective_author_key.clone())
                        .or_insert_with(|| AuthorAgg {
                            videos: Vec::new(),
                            by_collection: BTreeMap::new(),
                            earliest_pub: None,
                            latest_pub: None,
                            total_text_comments: 0,
                            total_replies: 0,
                            seed_uid: uploader_id.clone(),
                            seed_username: uploader.clone(),
                            seed_display: uploader_display_name.clone(),
                        });
                    if agg.seed_uid.is_none() {
                        agg.seed_uid = uploader_id.clone();
                    }
                    if agg.seed_username.is_none() {
                        agg.seed_username = uploader.clone();
                    }
                    if agg.seed_display.is_none() {
                        agg.seed_display = uploader_display_name.clone();
                    }
                    *agg.by_collection.entry(name.clone()).or_insert(0) += 1;
                    if let Some(ref pub_ts) = published_at {
                        if agg
                            .earliest_pub
                            .as_deref()
                            .map(|e| pub_ts.as_str() < e)
                            .unwrap_or(true)
                        {
                            agg.earliest_pub = Some(pub_ts.clone());
                        }
                        if agg
                            .latest_pub
                            .as_deref()
                            .map(|l| pub_ts.as_str() > l)
                            .unwrap_or(true)
                        {
                            agg.latest_pub = Some(pub_ts.clone());
                        }
                    }
                    if include_comments {
                        agg.total_text_comments += video_text_comments;
                        agg.total_replies += video_replies;
                    }
                    agg.videos.push(serde_json::json!({
                        "id": vid,
                        "collection_id": cid,
                        "collection_name": name,
                        "title": title,
                        "relative_path": format!("./{rel_path}"),
                        "published_at": published_at,
                        "published_at_precision": published_at_precision,
                        "duration_secs": dur,
                        "file_size_bytes": fsize,
                        "total_text_comments": video_text_comments,
                    }));
                }

                m_vids.push(ManifestVideo {
                    id: vid,
                    filename,
                    relative_path: rel_path,
                    title,
                    description,
                    uploader,
                    author_id: assigned_author_id,
                    published_at,
                    published_at_precision,
                    hashtags,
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

        // Build inverse alias map so `handle:<name>` -> `id:<uid>` reconciliation NEVER orphans
        // same-job or historical Linktree snapshots.
        let mut alias_to_effective: HashMap<String, String> = HashMap::new();
        let mut lookup_keys_set: HashSet<String> = HashSet::new();
        for akey in author_id_map.keys() {
            alias_to_effective.insert(akey.clone(), akey.clone());
            lookup_keys_set.insert(akey.clone());
        }
        for (handle_lower, uid_key) in &id_by_handle {
            if author_id_map.contains_key(uid_key) {
                let handle_key = format!("handle:{handle_lower}");
                alias_to_effective.insert(handle_key.clone(), uid_key.clone());
                lookup_keys_set.insert(handle_key);
            }
        }
        let job_author_keys: Vec<String> = lookup_keys_set.into_iter().collect();
        let mut all_lt_snapshots = crate::api::linktree::load_snapshots_for_authors(
            &self.pool,
            &user_id,
            &job_author_keys,
        )
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(job_id = %job_id, error = %e, "failed loading linktree snapshots for packaging");
            Vec::new()
        });
        // Remap internal `author_key` (including reconciled `handle:` aliases) to assigned archive ID (`author-001`, ...)
        for snap in &mut all_lt_snapshots {
            if let Some(eff_key) = alias_to_effective.get(&snap.author_key) {
                if let Some(assigned) = author_id_map.get(eff_key) {
                    snap.author_id = assigned.clone();
                    for l in &mut snap.links {
                        l.author_id = assigned.clone();
                    }
                }
            }
        }

        // Group snapshots by `(author_id, canonical_url)` keeping newest first.
        // Separate `latest_successful` from `latest_attempt` so a failed retry (403/timeout)
        // NEVER erases prior valid links or fabricates destructive "all links removed" diffs!
        let mut lt_by_author_url: BTreeMap<(String, String), Vec<LinktreeProfileSnapshot>> =
            BTreeMap::new();
        for snap in all_lt_snapshots {
            let canon = url::Url::parse(&snap.original_url)
                .map(|u| canonicalize_linktree_key(&u))
                .unwrap_or_else(|_| snap.original_url.to_ascii_lowercase());
            lt_by_author_url
                .entry((snap.author_id.clone(), canon))
                .or_default()
                .push(snap);
        }

        let mut latest_lt_snapshots: Vec<LinktreeProfileSnapshot> = Vec::new();
        let mut latest_lt_ids: HashSet<String> = HashSet::new();
        let mut lt_diffs = Vec::new();
        let mut lt_history_flat: Vec<LinktreeProfileSnapshot> = Vec::new();

        for mut grp in lt_by_author_url.into_values() {
            grp.sort_by(|a, b| {
                b.extracted_at
                    .cmp(&a.extracted_at)
                    .then_with(|| b.id.cmp(&a.id))
            });
            let newest_ok_idx = grp.iter().position(|s| s.status.is_successfully_analyzed());
            if let Some(ok_idx) = newest_ok_idx {
                let chosen = grp[ok_idx].clone();
                latest_lt_ids.insert(chosen.id.clone());
                latest_lt_snapshots.push(chosen);
            } else if let Some(first) = grp.first() {
                latest_lt_ids.insert(first.id.clone());
                latest_lt_snapshots.push(first.clone());
            }

            // Compute longitudinal diffs STRICTLY between the two newest SUCCESSFUL observations
            let successful: Vec<&LinktreeProfileSnapshot> = grp
                .iter()
                .filter(|s| s.status.is_successfully_analyzed())
                .collect();
            if successful.len() >= 2 {
                lt_diffs.push(compute_snapshot_diff(successful[1], successful[0]));
            }
            for s in grp {
                lt_history_flat.push(s);
            }
        }
        latest_lt_snapshots
            .sort_by(|a, b| a.author_id.cmp(&b.author_id).then_with(|| a.id.cmp(&b.id)));
        lt_history_flat.sort_by(|a, b| {
            a.author_id
                .cmp(&b.author_id)
                .then_with(|| b.extracted_at.cmp(&a.extracted_at))
                .then_with(|| b.id.cmp(&a.id))
        });

        // Write centralized ReplicatedBio author JSON files atomically (.part + sync_all + rename)
        let mut manifest_authors = Vec::new();
        let mut authors_to_pack = Vec::new();
        let mut author_export_rows = Vec::new();
        let packed_now = Utc::now().to_rfc3339();

        for (akey, assigned_id) in &author_id_map {
            let Some(agg) = author_aggs.get(akey) else {
                continue;
            };
            let db_row = author_row_by_key.get(akey);
            let links: Vec<AuthorLink> = db_row
                .and_then(|r| serde_json::from_str(&r.links_json).ok())
                .unwrap_or_default();
            let status_str = db_row.map(|r| r.status.as_str()).unwrap_or("partial");
            let bio = db_row
                .and_then(|r| r.bio.clone())
                .filter(|b| !b.trim().is_empty());
            let username = db_row
                .and_then(|r| r.username.clone())
                .or_else(|| agg.seed_username.clone());
            let display_name = db_row
                .and_then(|r| r.display_name.clone())
                .or_else(|| agg.seed_display.clone())
                .or_else(|| username.clone())
                .unwrap_or_else(|| assigned_id.clone());
            let tiktok_user_id = db_row
                .and_then(|r| r.tiktok_user_id.clone())
                .or_else(|| agg.seed_uid.clone());
            let profile_url = db_row.and_then(|r| r.profile_url.clone()).or_else(|| {
                sanitize_tiktok_handle(username.as_deref())
                    .map(|u| format!("https://www.tiktok.com/@{u}"))
            });
            let verified = db_row.and_then(|r| r.verified.map(|v| v != 0));
            let is_private = db_row.map(|r| r.is_private != 0).unwrap_or(false);
            let source = db_row
                .and_then(|r| r.source.clone())
                .unwrap_or_else(|| "video_metadata".to_string());
            let error_msg = db_row.and_then(|r| r.error_message.clone());
            let archived_at = db_row.and_then(|r| r.archived_at.clone());
            let last_checked_at = db_row
                .and_then(|r| r.profile_last_checked_at.clone())
                .unwrap_or_else(|| packed_now.clone());

            let author_lt_latest: Vec<&LinktreeProfileSnapshot> = latest_lt_snapshots
                .iter()
                .filter(|s| s.author_id == *assigned_id)
                .collect();
            let has_linktree = !author_lt_latest.is_empty()
                || links
                    .iter()
                    .any(|l| detect_link_aggregator(&l.url) == Some(LinkAggregator::Linktree));

            let author_doc = serde_json::json!({
                "schema_version": 2,
                "author_id": assigned_id,
                "author_key": akey,
                "tiktok_user_id": tiktok_user_id,
                "username": username,
                "display_name": display_name,
                "bio": bio,
                "profile_url": profile_url,
                "verified": verified,
                "is_private": is_private,
                "links": links,
                "linktree_profiles": author_lt_latest,
                "status": status_str,
                "source": source,
                "error": error_msg,
                "archived_at": archived_at,
                "profile_last_checked_at": last_checked_at,
                "statistics": {
                    "archived_video_count": agg.videos.len(),
                    "collection_count": agg.by_collection.len(),
                    "videos_per_collection": agg.by_collection,
                    "earliest_published_at": agg.earliest_pub,
                    "latest_published_at": agg.latest_pub,
                    "total_text_comments": agg.total_text_comments,
                    "total_replies": agg.total_replies,
                },
                "archived_videos": agg.videos,
            });

            author_export_rows.push(AuthorExportRow {
                author_id: assigned_id.clone(),
                username: username.clone(),
                display_name: Some(display_name.clone()),
                profile_url: profile_url.clone(),
                status: status_str.to_string(),
                verified,
                is_private,
                has_bio: bio.is_some(),
                link_count: links.len(),
                has_linktree,
                archived_video_count: agg.videos.len(),
                collection_count: agg.by_collection.len(),
            });

            let rel_author_path = format!("authors/{assigned_id}.json");
            let disk_author_path = authors_dir.join(format!("{assigned_id}.json"));
            let part_author_path = authors_dir.join(format!("{assigned_id}.json.part"));
            let bytes = match serde_json::to_vec_pretty(&author_doc) {
                Ok(b) => b,
                Err(e) => {
                    self.fail_job(
                        job_id,
                        &format!("Failed to serialize author snapshot '{assigned_id}': {e}"),
                    )
                    .await;
                    return;
                }
            };
            if let Err(e) = write_bytes_atomic(&part_author_path, &disk_author_path, &bytes).await {
                self.fail_job(
                    job_id,
                    &format!("Failed to persist author snapshot '{assigned_id}': {e}"),
                )
                .await;
                return;
            }
            authors_to_pack.push(AuthorFileToPack {
                author_id: assigned_id.clone(),
                archive_path: rel_author_path.clone(),
                disk_path: disk_author_path,
            });
            manifest_authors.push(ManifestAuthorSummary {
                id: assigned_id.clone(),
                tiktok_user_id,
                username,
                display_name: Some(display_name),
                profile_path: rel_author_path,
                profile_url,
                verified,
                status: status_str.to_string(),
                has_bio: bio.is_some(),
                link_count: links.len(),
                archived_video_count: agg.videos.len(),
                collection_count: agg.by_collection.len(),
            });
        }
        manifest_authors.sort_by(|a, b| {
            b.archived_video_count
                .cmp(&a.archived_video_count)
                .then_with(|| a.id.cmp(&b.id))
        });

        let total_authors = manifest_authors.len();
        let authors_complete = manifest_authors
            .iter()
            .filter(|a| a.status == "complete")
            .count();
        let authors_failed = manifest_authors
            .iter()
            .filter(|a| matches!(a.status.as_str(), "failed" | "unavailable"))
            .count();
        let _ = sqlx::query(
            "UPDATE jobs SET authors_total = ?, authors_complete = ?, authors_failed = ? WHERE id = ?",
        )
        .bind(total_authors as i64)
        .bind(authors_complete as i64)
        .bind(authors_failed as i64)
        .bind(job_id)
        .execute(&self.pool)
        .await;

        // Deterministic ordering by archive `author_id` (no hidden handle order leak!)
        author_export_rows.sort_by(|a, b| a.author_id.cmp(&b.author_id));

        // Build research-ready CSVs, data dictionary, and genuinely pseudonymized Linktree dataset on blocking pool
        let lt_profiles_total = latest_lt_snapshots.len();
        let lt_links_total: usize = latest_lt_snapshots
            .iter()
            .filter(|s| s.status.is_successfully_analyzed())
            .map(|s| s.links.len())
            .sum();
        let authors_with_lt = author_export_rows.iter().filter(|a| a.has_linktree).count();
        let unique_vid_count: usize = manifest_cols
            .iter()
            .flat_map(|c| c.videos.iter().map(|v| v.id.as_str()))
            .collect::<HashSet<_>>()
            .len();
        let collection_memberships = videos_to_pack.len();
        let packed_now_c = packed_now.clone();

        let research_items: Vec<(&'static str, Vec<u8>)> = tokio::task::spawn_blocking(move || {
            let data_dict = build_data_dictionary();
            let pseudo_profiles: Vec<serde_json::Value> = latest_lt_snapshots
                .iter()
                .map(pseudonymize_snapshot)
                .collect();
            let pseudo_history: Vec<serde_json::Value> =
                lt_history_flat.iter().map(pseudonymize_snapshot).collect();
            let pseudo_diffs: Vec<serde_json::Value> =
                lt_diffs.iter().map(pseudonymize_diff).collect();
            let lt_dataset = serde_json::json!({
                "schema_version": RESEARCH_SCHEMA_VERSION,
                "parser_version": PARSER_VERSION,
                "classifier_version": CLASSIFIER_VERSION,
                "generated_at": packed_now_c,
                "pseudonymized_default": true,
                "total_all_authors": total_authors,
                "authors_with_linktree": authors_with_lt,
                "profiles": pseudo_profiles,
                "snapshots": pseudo_history,
                "diffs": pseudo_diffs,
                "data_dictionary": data_dict,
            });
            vec![
                (
                    "authors.csv",
                    render_authors_csv(&author_export_rows, true).into_bytes(),
                ),
                (
                    "linktree_profiles.csv",
                    render_profiles_csv(&lt_history_flat, &latest_lt_ids, true).into_bytes(),
                ),
                (
                    "linktree_links.csv",
                    render_links_csv(&latest_lt_snapshots, true).into_bytes(),
                ),
                (
                    "platform_summary.csv",
                    render_platform_summary_csv(&latest_lt_snapshots).into_bytes(),
                ),
                (
                    "data_dictionary.json",
                    serde_json::to_vec_pretty(&data_dict).unwrap_or_else(|_| b"{}".to_vec()),
                ),
                (
                    "linktree_dataset.json",
                    serde_json::to_vec_pretty(&lt_dataset).unwrap_or_else(|_| b"{}".to_vec()),
                ),
            ]
        })
        .await
        .unwrap_or_else(|e| {
            tracing::error!(job_id = %job_id, error = %e, "research export task panicked");
            Vec::new()
        });
        if research_items.is_empty() {
            self.fail_job(job_id, "Failed to generate research exports.")
                .await;
            return;
        }
        let research_dir = authors_dir.join("research");
        let mut research_to_pack = Vec::with_capacity(research_items.len());
        for (fname, bytes) in research_items {
            let disk = research_dir.join(fname);
            let part = research_dir.join(format!("{fname}.part"));
            if let Err(e) = write_bytes_atomic(&part, &disk, &bytes).await {
                self.fail_job(
                    job_id,
                    &format!("Failed to write research artifact '{fname}': {e}"),
                )
                .await;
                return;
            }
            research_to_pack.push(ResearchFileToPack {
                archive_path: format!("research/{fname}"),
                disk_path: disk,
            });
        }

        let manifest = ArchiveManifest {
            app: "Exit TikTok".to_string(),
            schema_version: 4,
            generated_at: packed_now,
            profile_username,
            profile_url,
            encoding_mode: encoding_mode.as_str().to_string(),
            max_video_size_bytes: max_size_bytes,
            avoid_h265,
            comments_included: include_comments,
            authors_included: true,
            linktree_included: true,
            total_collections: manifest_cols.len(),
            total_videos: unique_vid_count,
            collection_memberships,
            total_authors,
            authors_complete,
            authors_failed,
            linktree_profiles_total: lt_profiles_total,
            linktree_links_total: lt_links_total,
            failed_videos: failed_count as usize,
            total_text_comments,
            total_replies,
            authors: manifest_authors,
            collections: manifest_cols,
        };

        let tmp_zip = match self.storage.job_archive_tmp_path(&user_id, job_id) {
            Ok(p) => p,
            Err(e) => {
                self.fail_job(job_id, &format!("Storage path error: {e}"))
                    .await;
                return;
            }
        };
        let final_zip = match self.storage.job_archive_path(&user_id, job_id) {
            Ok(p) => p,
            Err(e) => {
                self.fail_job(job_id, &format!("Storage path error: {e}"))
                    .await;
                return;
            }
        };
        let offline_dir = self.config.offline_viewer_dir.clone();

        let (pack_tx, mut pack_rx) = tokio::sync::mpsc::channel::<(f64, bool)>(64);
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
                &authors_to_pack,
                &research_to_pack,
                move |p| {
                    let _ = pack_tx_prog.try_send((p.fraction() * 92.0, false));
                },
                move || {
                    let _ = pack_tx_val.try_send((96.0, true));
                },
            )
        })
        .await
        .map_err(|e| format!("Archive task panicked: {e}"))
        .and_then(|r| r);

        let _ = progress_task.await;

        match pack_result {
            Ok(zip_size) => {
                let has_warnings = failed_count > 0
                    || !discovery_errors.is_empty()
                    || partial_or_failed_comments > 0;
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
                self.fail_job(job_id, &format!("ZIP packaging failed: {e}"))
                    .await;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn upsert_and_schedule_author(
        &self,
        user_id: &str,
        job_id: &str,
        author_key: &str,
        tiktok_user_id: Option<&str>,
        username: Option<&str>,
        display_name: Option<&str>,
        scheduled: &mut HashSet<String>,
        author_tasks: &mut JoinSet<()>,
        cancel: &CancellationToken,
    ) {
        let clean_handle = sanitize_tiktok_handle(username);
        let profile_url = clean_handle
            .as_deref()
            .map(|u| format!("https://www.tiktok.com/@{u}"));
        let row_id = uuid::Uuid::new_v4().to_string();
        let _ = sqlx::query(
            r#"
            INSERT OR IGNORE INTO job_authors (
                id, job_id, author_key, tiktok_user_id, username, display_name,
                profile_url, status, source
            ) VALUES (?, ?, ?, ?, ?, ?, ?, 'pending', 'video_metadata')
            "#,
        )
        .bind(&row_id)
        .bind(job_id)
        .bind(author_key)
        .bind(tiktok_user_id)
        .bind(clean_handle.as_deref())
        .bind(display_name)
        .bind(&profile_url)
        .execute(&self.pool)
        .await;

        let _ = sqlx::query(
            r#"
            UPDATE job_authors
            SET tiktok_user_id = COALESCE(tiktok_user_id, ?),
                username = COALESCE(username, ?),
                display_name = COALESCE(display_name, ?),
                profile_url = COALESCE(profile_url, ?)
            WHERE job_id = ? AND author_key = ?
            "#,
        )
        .bind(tiktok_user_id)
        .bind(clean_handle.as_deref())
        .bind(display_name)
        .bind(&profile_url)
        .bind(job_id)
        .bind(author_key)
        .execute(&self.pool)
        .await;

        // Only schedule HTTP profile fetch once we actually have a valid TikTok handle!
        // If an earlier video lacked a handle and a later video provides one, it schedules now.
        if let Some(handle) = clean_handle {
            if scheduled.insert(author_key.to_string()) {
                let worker = self.clone();
                let user_id_c = user_id.to_string();
                let jid = job_id.to_string();
                let akey = author_key.to_string();
                let uid = tiktok_user_id.map(ToString::to_string);
                let dname = display_name.map(ToString::to_string);
                let tok = cancel.clone();
                author_tasks.spawn(async move {
                    worker
                        .fetch_and_store_author(
                            &user_id_c,
                            &jid,
                            &akey,
                            uid,
                            Some(handle),
                            dname,
                            tok,
                        )
                        .await;
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_and_store_author(
        &self,
        user_id: &str,
        job_id: &str,
        author_key: &str,
        seed_uid: Option<String>,
        seed_username: Option<String>,
        seed_display: Option<String>,
        cancel: CancellationToken,
    ) {
        if cancel.is_cancelled() {
            return;
        }
        let permit = tokio::select! {
            p = self.author_sem.acquire() => p.ok(),
            _ = cancel.cancelled() => None,
        };
        if permit.is_none() || cancel.is_cancelled() {
            return;
        }

        // Serialized pacing gate prevents concurrent burst after sleeping together
        if self.config.author_start_interval_ms > 0 {
            let interval = std::time::Duration::from_millis(self.config.author_start_interval_ms);
            let sleep_dur = {
                let mut next = self.author_next_start.lock().await;
                let now = Instant::now();
                let target = if *next > now { *next } else { now };
                *next = target + interval;
                target.saturating_duration_since(now)
            };
            if !sleep_dur.is_zero() {
                tokio::select! {
                    _ = tokio::time::sleep(sleep_dur) => {}
                    _ = cancel.cancelled() => {
                        drop(permit);
                        return;
                    }
                }
            }
        }

        let _ = sqlx::query(
            "UPDATE job_authors SET status = 'fetching' WHERE job_id = ? AND author_key = ?",
        )
        .bind(job_id)
        .bind(author_key)
        .execute(&self.pool)
        .await;

        let snapshot = tokio::select! {
            s = fetch_author_profile_snapshot(
                self.author_client.as_ref(),
                author_key,
                seed_uid.as_deref(),
                seed_username.as_deref(),
                seed_display.as_deref(),
            ) => s,
            _ = cancel.cancelled() => {
                drop(permit);
                let _ = sqlx::query(
                    "UPDATE job_authors SET status = 'pending' WHERE job_id = ? AND author_key = ? AND status = 'fetching'",
                )
                .bind(job_id)
                .bind(author_key)
                .execute(&self.pool)
                .await;
                return;
            }
        };
        drop(permit);

        // Fetch previous snapshot so failed retries NEVER destroy valid bio/links/source/archived_at.
        #[allow(clippy::type_complexity)]
        let prev: Option<(Option<String>, String, Option<String>, Option<String>, i64)> = sqlx::query_as(
            "SELECT bio, links_json, archived_at, source, is_private FROM job_authors WHERE job_id = ? AND author_key = ?",
        )
        .bind(job_id)
        .bind(author_key)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        let (prev_bio, prev_links_json, prev_archived_at, prev_source, prev_is_private) =
            prev.unwrap_or((None, "[]".to_string(), None, None, 0));
        let prev_links: Vec<AuthorLink> =
            serde_json::from_str(&prev_links_json).unwrap_or_default();
        let fetch_succeeded = snapshot.archived_at.is_some();

        let (merged_bio, merged_links, merged_archived_at, merged_source, merged_is_private) =
            if fetch_succeeded {
                let merged_links = merge_author_links(&prev_links, &snapshot.links, true);
                (
                    snapshot.bio,
                    merged_links,
                    snapshot.archived_at,
                    snapshot.source,
                    if snapshot.is_private { 1i64 } else { 0i64 },
                )
            } else {
                (
                    prev_bio,
                    prev_links,
                    prev_archived_at,
                    prev_source.unwrap_or(snapshot.source),
                    prev_is_private,
                )
            };
        let merged_links_json =
            serde_json::to_string(&merged_links).unwrap_or_else(|_| "[]".to_string());

        let _ = sqlx::query(
            r#"
            UPDATE job_authors
            SET tiktok_user_id = COALESCE(?, tiktok_user_id),
                username = COALESCE(?, username),
                display_name = COALESCE(?, display_name),
                bio = ?,
                profile_url = COALESCE(?, profile_url),
                verified = COALESCE(?, verified),
                is_private = ?,
                links_json = ?,
                status = ?,
                source = ?,
                error_message = ?,
                archived_at = ?,
                profile_last_checked_at = ?
            WHERE job_id = ? AND author_key = ?
            "#,
        )
        .bind(&snapshot.tiktok_user_id)
        .bind(&snapshot.username)
        .bind(&snapshot.display_name)
        .bind(&merged_bio)
        .bind(&snapshot.profile_url)
        .bind(snapshot.verified.map(|v| if v { 1i64 } else { 0i64 }))
        .bind(merged_is_private)
        .bind(&merged_links_json)
        .bind(snapshot.status.as_str())
        .bind(&merged_source)
        .bind(&snapshot.error)
        .bind(&merged_archived_at)
        .bind(&snapshot.profile_last_checked_at)
        .bind(job_id)
        .bind(author_key)
        .execute(&self.pool)
        .await;

        // Fetch structured Linktree snapshots concurrently (single fetch per canonical URL,
        // tracked via `job_authors.linktree_status` for reliable crash recovery).
        const MAX_LINKTREE_URLS_PER_AUTHOR: usize = 5;
        let _ = sqlx::query(
            "UPDATE job_authors SET linktree_status = 'fetching' WHERE job_id = ? AND author_key = ?",
        )
        .bind(job_id)
        .bind(author_key)
        .execute(&self.pool)
        .await;

        let mut seen_lt_urls: HashSet<String> = HashSet::new();
        let mut skipped_lt_cap = 0usize;
        for lnk in &merged_links {
            if detect_link_aggregator(&lnk.url) != Some(LinkAggregator::Linktree) {
                continue;
            }
            let norm_key = url::Url::parse(&lnk.url)
                .map(|u| canonicalize_linktree_key(&u))
                .unwrap_or_else(|_| lnk.url.trim().to_ascii_lowercase());
            if !seen_lt_urls.insert(norm_key) {
                continue;
            }
            if seen_lt_urls.len() > MAX_LINKTREE_URLS_PER_AUTHOR {
                skipped_lt_cap += 1;
                continue;
            }
            let lt_snap = tokio::select! {
                s = self.linktree_fetcher.fetch_profile(user_id, author_key, author_key, &lnk.url, true) => s,
                _ = cancel.cancelled() => {
                    let _ = sqlx::query(
                        "UPDATE job_authors SET linktree_status = 'pending' WHERE job_id = ? AND author_key = ?",
                    )
                    .bind(job_id)
                    .bind(author_key)
                    .execute(&self.pool)
                    .await;
                    return;
                }
            };
            if let Err(e) = crate::api::linktree::persist_linktree_snapshot(
                &self.pool,
                Some(user_id),
                Some(job_id),
                &lt_snap,
            )
            .await
            {
                tracing::warn!(job_id = %job_id, author_key = %author_key, error = %e, "failed persisting linktree snapshot");
            }
        }
        if skipped_lt_cap > 0 {
            tracing::warn!(
                job_id = %job_id,
                author_key = %author_key,
                skipped = skipped_lt_cap,
                cap = MAX_LINKTREE_URLS_PER_AUTHOR,
                "author exceeded per-author Linktree URL cap"
            );
        }
        let _ = sqlx::query(
            "UPDATE job_authors SET linktree_status = 'done' WHERE job_id = ? AND author_key = ?",
        )
        .bind(job_id)
        .bind(author_key)
        .execute(&self.pool)
        .await;
    }

    #[allow(clippy::too_many_arguments)]
    async fn process_single_video_pipeline(
        &self,
        job_id: &str,
        user_id: &str,
        item: VideoWorkItem,
        downloads_dir: &Path,
        processed_dir: &Path,
        comments_dir: &Path,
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
        let need_comments =
            include_comments && matches!(item.comment_status.as_str(), "pending" | "fetching");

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
        comments_dir: &Path,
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
        downloads_dir: &Path,
        processed_dir: &Path,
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
                _ => match self
                    .download_with_retries(
                        job_id,
                        user_id,
                        item,
                        downloads_dir,
                        format_selector,
                        &cancel,
                    )
                    .await
                {
                    Some(p) => p,
                    None => return,
                },
            }
        } else {
            match self
                .download_with_retries(
                    job_id,
                    user_id,
                    item,
                    downloads_dir,
                    format_selector,
                    &cancel,
                )
                .await
            {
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

        let raw_size = tokio::fs::metadata(&raw_path)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        let needs_compat = if avoid_h265 {
            match crate::encoding::ffmpeg::probe_media(&self.config.ffprobe_bin, &raw_path).await {
                Ok(info) => !crate::encoding::ffmpeg::is_browser_compatible_h264(&info),
                Err(_) => true,
            }
        } else {
            false
        };
        let needs_compression = !encoding_mode.is_no_compression()
            || max_size_bytes
                .map(|limit| raw_size > limit)
                .unwrap_or(false)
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

        let _ =
            sqlx::query("UPDATE job_videos SET status = 'encoding', updated_at = ? WHERE id = ?")
                .bind(Utc::now().to_rfc3339())
                .bind(&item.row_id)
                .execute(&self.pool)
                .await;

        let stage_msg = if needs_compat && encoding_mode.is_no_compression() {
            format!(
                "Converting video from '{}' to H.264 for compatibility...",
                item.col_name
            )
        } else if needs_compression {
            format!(
                "Compressing video from '{}' ({})...",
                item.col_name,
                encoding_mode.as_str()
            )
        } else {
            format!(
                "Preserving original streams from '{}' (no compression)...",
                item.col_name
            )
        };
        self.update_job_status(
            job_id,
            if needs_compression {
                "encoding"
            } else {
                "downloading"
            },
            &stage_msg,
            Some(&item.col_name),
            Some(&item.title),
        )
        .await;

        let use_gpu = comp_permit.as_ref().map(|p| p.prefer_gpu).unwrap_or(false);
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
        downloads_dir: &Path,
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

            let dl_permit = self
                .download_scheduler
                .acquire(user_id, &origin, cancel)
                .await?;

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
                    self.download_scheduler
                        .record_success(bytes, elapsed_ms)
                        .await;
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

async fn write_bytes_atomic(
    part_path: &std::path::Path,
    final_path: &std::path::Path,
    bytes: &[u8],
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    if let Some(parent) = final_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("create_dir_all failed: {e}"))?;
    }
    let mut f = tokio::fs::File::create(part_path)
        .await
        .map_err(|e| format!("create part file failed: {e}"))?;
    f.write_all(bytes)
        .await
        .map_err(|e| format!("write part file failed: {e}"))?;
    f.sync_all()
        .await
        .map_err(|e| format!("sync part file failed: {e}"))?;
    drop(f);
    tokio::fs::rename(part_path, final_path).await.map_err(|e| {
        let _ = std::fs::remove_file(part_path);
        format!("atomic rename failed: {e}")
    })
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
        let root =
            std::env::temp_dir().join(format!("exit-tiktok-cancel-{}", uuid::Uuid::new_v4()));
        let storage = Storage::new(root.clone());
        storage.ensure_base_dirs().await.unwrap();
        let pool = crate::database::init_db(&root.join("database/exit-tiktok.db"))
            .await
            .unwrap();

        let now = Utc::now().to_rfc3339();
        let job_id = "cancel-job-1".to_string();
        sqlx::query(
            "INSERT INTO users (id, login, password_hash, created_at) VALUES ('u1', 'u1', 'h', ?)",
        )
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
        std::fs::write(
            &fake_ytdlp,
            format!(
                "#!/bin/sh\necho $$ > {}\nexec sleep 60\n",
                pid_file.display()
            ),
        )
        .unwrap();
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
            pid = std::fs::read_to_string(&pid_file)
                .unwrap_or_default()
                .trim()
                .to_string();
            if !pid.is_empty() {
                break;
            }
        }
        assert!(
            !pid.is_empty() && process_alive(&pid),
            "subprocess never started"
        );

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
