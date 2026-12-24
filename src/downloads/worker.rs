use std::collections::HashSet;
use std::sync::Arc;

use chrono::Utc;
use sqlx::SqlitePool;
use tokio::sync::{broadcast, Mutex, Notify, Semaphore};

use crate::archives::zip_builder::{
    build_archive_zip, ArchiveManifest, ManifestCollection, ManifestVideo, VideoToPack,
};
use crate::config::AppConfig;
use crate::downloads::ytdlp::{download_single_video, enumerate_collection_videos};
use crate::encoding::ffmpeg::{process_video, EncodingMode};
use crate::storage::{sanitize_path_component, Storage};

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
}

#[derive(Clone)]
pub struct WorkerHandle {
    pool: SqlitePool,
    config: Arc<AppConfig>,
    storage: Storage,
    notify: Arc<Notify>,
    events_tx: broadcast::Sender<JobEvent>,
    ffmpeg_sem: Arc<Semaphore>,
    cancelled: Arc<Mutex<HashSet<String>>>,
}

impl WorkerHandle {
    pub fn new(pool: SqlitePool, config: Arc<AppConfig>, storage: Storage) -> Self {
        let (events_tx, _) = broadcast::channel(256);
        let ffmpeg_sem = Arc::new(Semaphore::new(config.max_concurrent_ffmpeg));
        Self {
            pool,
            config,
            storage,
            notify: Arc::new(Notify::new()),
            events_tx,
            ffmpeg_sem,
            cancelled: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.events_tx.subscribe()
    }

    pub fn wake(&self) {
        self.notify.notify_waiters();
    }

    pub async fn request_cancel(&self, job_id: &str) {
        self.cancelled.lock().await.insert(job_id.to_string());
    }

    async fn wait_cancel_requested(&self, job_id: &str) {
        while !self.cancelled.lock().await.contains(job_id) {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
    }

    async fn is_cancelled(&self, job_id: &str) -> bool {
        if self.cancelled.lock().await.contains(job_id) {
            return true;
        }
        let status: Option<(String,)> = sqlx::query_as("SELECT status FROM jobs WHERE id = ?")
            .bind(job_id)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten();
        matches!(status.as_ref().map(|(s,)| s.as_str()), Some("cancelled"))
    }

    /// Re-queue any jobs left mid-flight when the container restarted.
    /// Completed videos remain marked `completed` in SQLite and are NOT re-downloaded.
    pub async fn recover_interrupted_jobs(&self) {
        let now = Utc::now().to_rfc3339();
        let res = sqlx::query(
            r#"
            UPDATE jobs
            SET status = 'queued',
                stage_message = 'Recovered after server restart; resuming remaining work.',
                updated_at = ?
            WHERE status IN ('discovering', 'downloading', 'encoding', 'packaging')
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

        // Also reset any in-progress videos back to pending so they retry cleanly
        let _ = sqlx::query(
            r#"
            UPDATE job_videos
            SET status = 'pending', updated_at = ?
            WHERE status IN ('downloading', 'encoding')
            "#,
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
                            // Dropping run_job kills its running ffmpeg / yt-dlp (kill_on_drop).
                            tokio::select! {
                                _ = worker.run_job(&job_id) => {}
                                _ = worker.wait_cancel_requested(&job_id) => {
                                    worker.finish_cancelled(&job_id).await;
                                }
                            }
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
        let row: Option<(String, String, Option<String>, Option<String>, i64, i64, i64)> =
            sqlx::query_as(
                r#"
                SELECT status, stage_message, current_collection, current_video,
                       total_videos, completed_videos, failed_videos
                FROM jobs WHERE id = ?
                "#,
            )
            .bind(job_id)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten();

        if let Some((
            status,
            stage_message,
            current_collection,
            current_video,
            total_videos,
            completed_videos,
            failed_videos,
        )) = row
        {
            let _ = self.events_tx.send(JobEvent {
                job_id: job_id.to_string(),
                status,
                stage_message,
                current_collection,
                current_video,
                total_videos,
                completed_videos,
                failed_videos,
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
        let counts: (i64, i64, i64) = sqlx::query_as(
            r#"
            SELECT
                COUNT(*) AS total,
                COALESCE(SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END), 0) AS completed,
                COALESCE(SUM(CASE WHEN status = 'failed' THEN 1 ELSE 0 END), 0) AS failed
            FROM job_videos
            WHERE job_id = ?
            "#,
        )
        .bind(job_id)
        .fetch_one(&self.pool)
        .await
        .unwrap_or((0, 0, 0));

        let now = Utc::now().to_rfc3339();
        let _ = sqlx::query(
            "UPDATE jobs SET total_videos = ?, completed_videos = ?, failed_videos = ?, updated_at = ? WHERE id = ?",
        )
        .bind(counts.0)
        .bind(counts.1)
        .bind(counts.2)
        .bind(&now)
        .bind(job_id)
        .execute(&self.pool)
        .await;
        counts
    }

    async fn run_job(&self, job_id: &str) {
        let job_row: Option<(String, String, String, String, Option<i64>)> = sqlx::query_as(
            "SELECT user_id, profile_url, profile_username, encoding_mode, max_video_size_bytes FROM jobs WHERE id = ?",
        )
        .bind(job_id)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();

        let Some((user_id, profile_url, profile_username, encoding_mode_str, max_size_opt)) =
            job_row
        else {
            return;
        };

        let encoding_mode = EncodingMode::from_db(&encoding_mode_str);
        let max_size_bytes = max_size_opt.map(|v| v as u64).filter(|v| *v > 0);

        if let Err(e) = self.storage.ensure_job_dirs(&user_id, job_id).await {
            self.fail_job(job_id, &format!("Storage error: {e}")).await;
            return;
        }

        // Phase 1: Enumerate videos in each selected Collection (skip already discovered on resume)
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

        let mut discovery_errors = Vec::new();
        for (jc_id, _cid, name, _folder, col_url, _is_fav, _pos, col_status) in &collections {
            if self.is_cancelled(job_id).await {
                self.finish_cancelled(job_id).await;
                return;
            }
            if col_status == "discovered" || col_status == "completed" {
                continue;
            }
            self.update_job_status(
                job_id,
                "discovering",
                &format!("Discovering videos in '{name}'..."),
                Some(name),
                None,
            )
            .await;

            match enumerate_collection_videos(&self.config.ytdlp_bin, col_url).await {
                Ok(entries) => {
                    let now = Utc::now().to_rfc3339();
                    for entry in &entries {
                        let vid_row_id = uuid::Uuid::new_v4().to_string();
                        let _ = sqlx::query(
                            r#"
                            INSERT INTO job_videos (
                                id, job_id, job_collection_id, video_id, source_url, title, uploader,
                                position, status, duration_secs, created_at, updated_at
                            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?, ?, ?)
                            "#,
                        )
                        .bind(&vid_row_id)
                        .bind(job_id)
                        .bind(jc_id)
                        .bind(&entry.video_id)
                        .bind(&entry.source_url)
                        .bind(&entry.title)
                        .bind(&entry.uploader)
                        .bind(entry.position)
                        .bind(entry.duration_secs)
                        .bind(&now)
                        .bind(&now)
                        .execute(&self.pool)
                        .await;
                    }
                    let _ = sqlx::query(
                        "UPDATE job_collections SET discovered_video_count = ?, status = 'discovered' WHERE id = ?",
                    )
                    .bind(entries.len() as i64)
                    .bind(jc_id)
                    .execute(&self.pool)
                    .await;
                    self.refresh_counts(job_id).await;
                }
                Err(e) => {
                    tracing::warn!("job {job_id} collection '{name}' discovery failed: {e}");
                    discovery_errors.push(format!("Collection '{name}': {e}"));
                    let _ = sqlx::query(
                        "UPDATE job_collections SET status = 'failed' WHERE id = ?",
                    )
                    .bind(jc_id)
                    .execute(&self.pool)
                    .await;
                }
            }
        }

        let (total_videos, _, _) = self.refresh_counts(job_id).await;
        if total_videos == 0 {
            let reason = if discovery_errors.is_empty() {
                "No downloadable videos were found in the selected Collections.".to_string()
            } else {
                format!("Discovery failed: {}", discovery_errors.join(" | "))
            };
            self.fail_job(job_id, &reason).await;
            return;
        }

        // Phase 2: Download & encode pending videos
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

        let pending: Vec<(String, String, String, String, String, String, i64)> = sqlx::query_as(
            r#"
            SELECT v.id, v.video_id, v.source_url, v.title, c.name, c.folder_name, v.position
            FROM job_videos v
            JOIN job_collections c ON c.id = v.job_collection_id
            WHERE v.job_id = ? AND v.status = 'pending'
            ORDER BY c.position ASC, v.position ASC
            "#,
        )
        .bind(job_id)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();

        for (vrow_id, video_id, source_url, title, col_name, folder_name, pos) in pending {
            if self.is_cancelled(job_id).await {
                self.finish_cancelled(job_id).await;
                return;
            }

            let now = Utc::now().to_rfc3339();
            let _ = sqlx::query(
                "UPDATE job_videos SET status = 'downloading', attempts = attempts + 1, updated_at = ? WHERE id = ?",
            )
            .bind(&now)
            .bind(&vrow_id)
            .execute(&self.pool)
            .await;

            self.update_job_status(
                job_id,
                "downloading",
                &format!("Downloading from '{col_name}'..."),
                Some(&col_name),
                Some(&title),
            )
            .await;

            let raw_path = match download_single_video(
                &self.config.ytdlp_bin,
                &source_url,
                &downloads_dir,
                &video_id,
            )
            .await
            {
                Ok(p) => p,
                Err(e) => {
                    self.mark_video_failed(&vrow_id, &e).await;
                    self.refresh_counts(job_id).await;
                    continue;
                }
            };

            if self.is_cancelled(job_id).await {
                let _ = tokio::fs::remove_file(&raw_path).await;
                self.finish_cancelled(job_id).await;
                return;
            }

            let safe_title = sanitize_path_component(&title, &video_id, 48);
            let output_filename = format!("video-{pos:03}-{safe_title}.mp4");
            let col_proc_dir = processed_dir.join(&folder_name);
            let out_path = col_proc_dir.join(&output_filename);
            let relative_path = format!("collections/{folder_name}/{output_filename}");
            let passlog_prefix = downloads_dir.join(format!("passlog-{vrow_id}"));

            let _ = sqlx::query("UPDATE job_videos SET status = 'encoding', updated_at = ? WHERE id = ?")
                .bind(Utc::now().to_rfc3339())
                .bind(&vrow_id)
                .execute(&self.pool)
                .await;

            self.update_job_status(
                job_id,
                "encoding",
                &format!("Processing video from '{col_name}' ({})...", encoding_mode.as_str()),
                Some(&col_name),
                Some(&title),
            )
            .await;

            let _ff_permit = self.ffmpeg_sem.clone().acquire_owned().await.unwrap();
            let enc_res = process_video(
                &self.config.ffmpeg_bin,
                &self.config.ffprobe_bin,
                &raw_path,
                &out_path,
                encoding_mode,
                max_size_bytes,
                &passlog_prefix,
            )
            .await;
            drop(_ff_permit);

            // Clean up raw downloaded source once processed (saves disk space)
            let _ = tokio::fs::remove_file(&raw_path).await;

            match enc_res {
                Ok(info) => {
                    let warnings_json = if info.warnings.is_empty() {
                        None
                    } else {
                        serde_json::to_string(&info.warnings).ok()
                    };
                    let _ = sqlx::query(
                        r#"
                        UPDATE job_videos
                        SET status = 'completed',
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
                    .bind(warnings_json)
                    .bind(Utc::now().to_rfc3339())
                    .bind(&vrow_id)
                    .execute(&self.pool)
                    .await;
                }
                Err(e) => {
                    self.mark_video_failed(&vrow_id, &e).await;
                }
            }
            self.refresh_counts(job_id).await;
        }

        // Phase 3: Build manifest & stream ZIP archive
        if self.is_cancelled(job_id).await {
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

        for (jc_id, cid, name, folder_name, _url, is_fav, pos, _st) in &collections {
            let vids: Vec<(
                String,
                String,
                String,
                Option<String>,
                i64,
                Option<f64>,
                Option<String>,
                i64,
                Option<i64>,
                Option<String>,
                i64,
                i64,
                Option<String>,
                String,
            )> = sqlx::query_as(
                r#"
                SELECT video_id, output_filename, title, uploader, position, duration_secs,
                       final_resolution, final_size_bytes, original_size_bytes, final_codecs,
                       size_limit_enforced, audio_transcoded, warnings, relative_path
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
            for (
                vid,
                filename,
                title,
                uploader,
                vpos,
                dur,
                res,
                fsize,
                osize,
                codecs,
                enforced,
                atrans,
                warns_json,
                rel_path,
            ) in vids
            {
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
            schema_version: 1,
            generated_at: Utc::now().to_rfc3339(),
            profile_username,
            profile_url,
            encoding_mode: encoding_mode.as_str().to_string(),
            max_video_size_bytes: max_size_bytes,
            total_collections: manifest_cols.len(),
            total_videos: videos_to_pack.len(),
            failed_videos: failed_count as usize,
            collections: manifest_cols,
        };

        let tmp_zip = self.storage.job_archive_tmp_path(&user_id, job_id).unwrap();
        let final_zip = self.storage.job_archive_path(&user_id, job_id).unwrap();
        let offline_dir = self.config.offline_viewer_dir.clone();

        let pack_result = tokio::task::spawn_blocking(move || {
            build_archive_zip(&tmp_zip, &final_zip, &offline_dir, &manifest, &videos_to_pack)
        })
        .await
        .map_err(|e| format!("Archive task panicked: {e}"))
        .and_then(|r| r);

        match pack_result {
            Ok(zip_size) => {
                let final_status = if failed_count > 0 || !discovery_errors.is_empty() {
                    "completed_with_warnings"
                } else {
                    "completed"
                };
                let summary = if final_status == "completed_with_warnings" {
                    Some(format!(
                        "{failed_count} video(s) could not be archived. {}",
                        discovery_errors.join(" | ")
                    ))
                } else {
                    None
                };
                let msg = if final_status == "completed" {
                    "Archive ready for download.".to_string()
                } else {
                    format!("Archive ready with warnings ({failed_count} video(s) skipped).")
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

                self.cancelled.lock().await.remove(job_id);
                self.emit(job_id).await;
            }
            Err(e) => {
                self.fail_job(job_id, &format!("ZIP packaging failed: {e}")).await;
            }
        }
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
        self.cancelled.lock().await.remove(job_id);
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
        self.cancelled.lock().await.remove(job_id);
        self.emit(job_id).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    fn process_alive(pid: &str) -> bool {
        // A killed but unreaped process has an empty cmdline.
        std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| !c.is_empty())
    }

    #[tokio::test]
    async fn cancelling_a_job_kills_its_running_subprocess() {
        let root = std::env::temp_dir().join(format!("exit-tiktok-cancel-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let storage = Storage::new(root.clone());
        storage.ensure_base_dirs().await.unwrap();
        let pool = crate::database::init_db(&root.join("database").join("test.db"))
            .await
            .unwrap();

        let pid_file = root.join("pid");
        let fake_ytdlp = root.join("yt-dlp");
        std::fs::write(
            &fake_ytdlp,
            format!("#!/bin/sh\necho $$ > {}\nexec sleep 60\n", pid_file.display()),
        )
        .unwrap();
        std::fs::set_permissions(&fake_ytdlp, std::fs::Permissions::from_mode(0o755)).unwrap();

        let user_id = uuid::Uuid::new_v4().to_string();
        let job_id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO users (id, login, password_hash, created_at) VALUES (?, 'u', 'h', '')")
            .bind(&user_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO jobs (id, user_id, profile_url, profile_username, encoding_mode, status, created_at, updated_at) VALUES (?, ?, '', 'u', 'normal', 'queued', '', '')")
            .bind(&job_id)
            .bind(&user_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO job_collections (id, job_id, collection_id, name, folder_name, collection_url, position) VALUES ('c', ?, '123', 'n', 'n', 'https://www.tiktok.com/@u/collection/n-7123456789012345678', 1)")
            .bind(&job_id)
            .execute(&pool)
            .await
            .unwrap();

        let mut config = AppConfig::from_env();
        config.ytdlp_bin = fake_ytdlp.to_string_lossy().into_owned();
        let worker = WorkerHandle::new(pool.clone(), Arc::new(config), storage);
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
