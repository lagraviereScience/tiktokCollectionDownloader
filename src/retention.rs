use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::storage::Storage;

/// Exact retention period for all job-related downloaded and generated artifacts: 24 hours.
pub const RETENTION_SECONDS: i64 = 86_400;

/// Statuses for which the 24-hour retention policy applies.
pub const TERMINAL_STATUSES: [&str; 4] = [
    "completed",
    "completed_with_warnings",
    "failed",
    "cancelled",
];

pub fn is_terminal_status(status: &str) -> bool {
    TERMINAL_STATUSES.contains(&status)
}

/// Compute the fixed expiration timestamp from a terminal completion timestamp.
pub fn compute_expire_at(finished_at: DateTime<Utc>) -> DateTime<Utc> {
    finished_at + ChronoDuration::seconds(RETENTION_SECONDS)
}

/// Check whether a persisted RFC3339 expiration timestamp has elapsed relative to `now`.
pub fn is_expired_at(expire_at_rfc3339: Option<&str>, now: DateTime<Utc>) -> bool {
    let Some(s) = expire_at_rfc3339 else {
        return false;
    };
    match DateTime::parse_from_rfc3339(s) {
        Ok(dt) => now >= dt.with_timezone(&Utc),
        Err(_) => false,
    }
}

#[derive(Debug, Default)]
pub struct CleanupMetrics {
    pub jobs_cleaned: AtomicU64,
    pub cleanup_failures: AtomicU64,
    pub files_removed: AtomicU64,
    pub bytes_reclaimed: AtomicU64,
    pub last_run_at: Mutex<Option<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CleanupReport {
    pub jobs_checked: u64,
    pub jobs_cleaned: u64,
    pub jobs_failed: u64,
    pub files_removed: u64,
    pub bytes_reclaimed: u64,
}

impl CleanupMetrics {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn record(&self, report: &CleanupReport, now: DateTime<Utc>) {
        self.jobs_cleaned
            .fetch_add(report.jobs_cleaned, Ordering::Relaxed);
        self.cleanup_failures
            .fetch_add(report.jobs_failed, Ordering::Relaxed);
        self.files_removed
            .fetch_add(report.files_removed, Ordering::Relaxed);
        self.bytes_reclaimed
            .fetch_add(report.bytes_reclaimed, Ordering::Relaxed);
        *self.last_run_at.lock().await = Some(now.to_rfc3339());
    }
}

/// Execute one pass of the 24-hour artifact retention cleanup.
/// Uses an injectable `now` timestamp so tests can verify boundary behavior deterministically.
pub async fn run_cleanup_once(
    pool: &SqlitePool,
    storage: &Storage,
    metrics: &CleanupMetrics,
    now: DateTime<Utc>,
) -> CleanupReport {
    let mut report = CleanupReport::default();

    let candidates: Vec<(String, String, String, String)> = match sqlx::query_as(
        r#"
        SELECT id, user_id, status, artifacts_expire_at
        FROM jobs
        WHERE status IN ('completed', 'completed_with_warnings', 'failed', 'cancelled')
          AND artifacts_deleted_at IS NULL
          AND artifacts_expire_at IS NOT NULL
        ORDER BY artifacts_expire_at ASC
        "#,
    )
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, "retention cleanup failed to query expired jobs");
            report.jobs_failed += 1;
            metrics.record(&report, now).await;
            return report;
        }
    };

    for (job_id, user_id, status, expire_at_str) in candidates {
        report.jobs_checked += 1;

        if !is_terminal_status(&status) {
            continue;
        }
        if !is_expired_at(Some(&expire_at_str), now) {
            continue;
        }

        // Re-verify directly in DB right before touching the filesystem to guard against races
        let still_eligible: Option<(String, Option<String>)> = match sqlx::query_as(
            r#"
            SELECT status, artifacts_deleted_at
            FROM jobs
            WHERE id = ? AND user_id = ?
            "#,
        )
        .bind(&job_id)
        .bind(&user_id)
        .fetch_optional(pool)
        .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::error!(job_id = %job_id, error = %e, "retention cleanup failed to re-check job");
                report.jobs_failed += 1;
                continue;
            }
        };

        match still_eligible {
            Some((cur_status, None)) if is_terminal_status(&cur_status) => {}
            _ => continue,
        }

        tracing::info!(
            job_id = %job_id,
            status = %status,
            expire_at = %expire_at_str,
            "expired job identified for 24h artifact cleanup"
        );

        match storage.remove_job_dir_safe(&user_id, &job_id).await {
            Ok(stats) => {
                let now_str = now.to_rfc3339();
                let update_res = sqlx::query(
                    r#"
                    UPDATE jobs
                    SET archive_ready = 0,
                        artifacts_deleted_at = ?,
                        artifacts_status = 'deleted',
                        updated_at = ?
                    WHERE id = ?
                      AND user_id = ?
                      AND status IN ('completed', 'completed_with_warnings', 'failed', 'cancelled')
                      AND artifacts_deleted_at IS NULL
                    "#,
                )
                .bind(&now_str)
                .bind(&now_str)
                .bind(&job_id)
                .bind(&user_id)
                .execute(pool)
                .await;

                match update_res {
                    Ok(_) => {
                        report.jobs_cleaned += 1;
                        report.files_removed += stats.files_removed;
                        report.bytes_reclaimed += stats.bytes_reclaimed;
                        tracing::info!(
                            job_id = %job_id,
                            files_removed = stats.files_removed,
                            bytes_reclaimed = stats.bytes_reclaimed,
                            "job artifacts deleted under 24h retention policy"
                        );
                    }
                    Err(e) => {
                        report.jobs_failed += 1;
                        tracing::error!(
                            job_id = %job_id,
                            error = %e,
                            "deleted job files but failed to update DB record; will retry"
                        );
                    }
                }
            }
            Err(e) => {
                report.jobs_failed += 1;
                tracing::error!(
                    job_id = %job_id,
                    error = %e,
                    "failed to delete expired job artifacts; will retry on next cleanup cycle"
                );
            }
        }
    }

    if report.jobs_cleaned > 0 || report.jobs_failed > 0 {
        tracing::info!(
            jobs_checked = report.jobs_checked,
            jobs_cleaned = report.jobs_cleaned,
            jobs_failed = report.jobs_failed,
            files_removed = report.files_removed,
            bytes_reclaimed = report.bytes_reclaimed,
            "retention cleanup cycle finished"
        );
    }

    metrics.record(&report, now).await;
    report
}

/// Spawn the independent background cleanup scheduler that runs on an interval
/// regardless of user sessions or browser activity.
pub fn spawn_cleanup_loop(
    pool: SqlitePool,
    storage: Storage,
    metrics: Arc<CleanupMetrics>,
    interval_secs: u64,
) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(interval_secs));
        // Skip immediate first tick since main() already runs an explicit startup cleanup pass
        interval.tick().await;
        loop {
            interval.tick().await;
            tracing::debug!("starting scheduled 24h retention cleanup cycle");
            let _ = run_cleanup_once(&pool, &storage, &metrics, Utc::now()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::init_db;
    use std::path::PathBuf;

    struct TempEnv {
        root: PathBuf,
        pool: SqlitePool,
        storage: Storage,
    }

    async fn setup_env() -> TempEnv {
        let root = std::env::temp_dir().join(format!("exit-tiktok-ret-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let storage = Storage::new(root.clone());
        storage.ensure_base_dirs().await.unwrap();
        let pool = init_db(&root.join("database").join("exit-tiktok.db"))
            .await
            .unwrap();
        TempEnv {
            root,
            pool,
            storage,
        }
    }

    impl Drop for TempEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    async fn insert_user(pool: &SqlitePool, user_id: &str, login: &str) {
        sqlx::query(
            "INSERT INTO users (id, login, password_hash, created_at) VALUES (?, ?, 'hash', ?)",
        )
        .bind(user_id)
        .bind(login)
        .bind(Utc::now().to_rfc3339())
        .execute(pool)
        .await
        .unwrap();
    }

    async fn insert_job(
        pool: &SqlitePool,
        job_id: &str,
        user_id: &str,
        status: &str,
        finished_at: Option<DateTime<Utc>>,
        expire_at: Option<DateTime<Utc>>,
        archive_ready: bool,
    ) {
        let now = Utc::now().to_rfc3339();
        let a_status = if is_terminal_status(status) {
            "available"
        } else {
            "active"
        };
        sqlx::query(
            r#"
            INSERT INTO jobs (
                id, user_id, profile_url, profile_username, encoding_mode,
                status, archive_ready, archive_size_bytes,
                created_at, updated_at, finished_at, artifacts_expire_at, artifacts_status
            ) VALUES (?, ?, 'https://www.tiktok.com/@u', 'u', 'normal', ?, ?, 1024, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(job_id)
        .bind(user_id)
        .bind(status)
        .bind(if archive_ready { 1 } else { 0 })
        .bind(&now)
        .bind(&now)
        .bind(finished_at.map(|d| d.to_rfc3339()))
        .bind(expire_at.map(|d| d.to_rfc3339()))
        .bind(a_status)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn create_job_files(storage: &Storage, user_id: &str, job_id: &str) {
        storage.ensure_job_dirs(user_id, job_id).await.unwrap();
        std::fs::write(
            storage
                .job_downloads_dir(user_id, job_id)
                .unwrap()
                .join("raw.mp4"),
            vec![1u8; 500],
        )
        .unwrap();
        std::fs::write(
            storage
                .job_processed_dir(user_id, job_id)
                .unwrap()
                .join("video-001.mp4"),
            vec![2u8; 300],
        )
        .unwrap();
        std::fs::write(
            storage
                .job_manifest_dir(user_id, job_id)
                .unwrap()
                .join("manifest.json"),
            b"{}",
        )
        .unwrap();
        std::fs::write(
            storage
                .job_comments_dir(user_id, job_id)
                .unwrap()
                .join("7681775125745700118.json"),
            b"{\"comments\":[]}",
        )
        .unwrap();
        std::fs::write(
            storage.job_archive_path(user_id, job_id).unwrap(),
            vec![3u8; 1024],
        )
        .unwrap();
    }

    #[tokio::test]
    async fn completed_job_retained_before_24h_and_deleted_after_24h() {
        let env = setup_env().await;
        let metrics = CleanupMetrics::new();
        let u = "user-1";
        let j = "job-1";
        insert_user(&env.pool, u, "alice").await;

        let finished = DateTime::parse_from_rfc3339("2026-12-24T14:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let expire = compute_expire_at(finished);
        insert_job(
            &env.pool,
            j,
            u,
            "completed",
            Some(finished),
            Some(expire),
            true,
        )
        .await;
        create_job_files(&env.storage, u, j).await;

        // 1 second before expiration: MUST be retained
        let r1 = run_cleanup_once(
            &env.pool,
            &env.storage,
            &metrics,
            expire - ChronoDuration::seconds(1),
        )
        .await;
        assert_eq!(r1.jobs_cleaned, 0);
        assert!(env.storage.job_archive_path(u, j).unwrap().exists());

        // Exactly at expiration: MUST be deleted
        let r2 = run_cleanup_once(&env.pool, &env.storage, &metrics, expire).await;
        assert_eq!(r2.jobs_cleaned, 1);
        assert_eq!(r2.files_removed, 5);
        assert_eq!(r2.bytes_reclaimed, 500 + 300 + 2 + 15 + 1024);
        assert!(!env.storage.job_dir(u, j).unwrap().exists());

        // Job history record MUST remain intact with deleted metadata
        let (status, archive_ready, deleted_at, a_status): (String, i64, Option<String>, String) =
            sqlx::query_as("SELECT status, archive_ready, artifacts_deleted_at, artifacts_status FROM jobs WHERE id = ?")
                .bind(j)
                .fetch_one(&env.pool)
                .await
                .unwrap();
        assert_eq!(status, "completed");
        assert_eq!(archive_ready, 0);
        assert!(deleted_at.is_some());
        assert_eq!(a_status, "deleted");
    }

    #[tokio::test]
    async fn all_terminal_states_expire_after_24h() {
        let env = setup_env().await;
        let metrics = CleanupMetrics::new();
        let u = "user-2";
        insert_user(&env.pool, u, "bob").await;

        let finished = Utc::now() - ChronoDuration::seconds(RETENTION_SECONDS + 10);
        let expire = compute_expire_at(finished);

        for (idx, st) in TERMINAL_STATUSES.iter().enumerate() {
            let jid = format!("term-{idx}");
            insert_job(&env.pool, &jid, u, st, Some(finished), Some(expire), true).await;
            create_job_files(&env.storage, u, &jid).await;
        }

        let r = run_cleanup_once(&env.pool, &env.storage, &metrics, Utc::now()).await;
        assert_eq!(r.jobs_cleaned, 4);
        for idx in 0..4 {
            assert!(!env
                .storage
                .job_dir(u, &format!("term-{idx}"))
                .unwrap()
                .exists());
        }
    }

    #[tokio::test]
    async fn active_queued_and_recoverable_jobs_are_never_deleted() {
        let env = setup_env().await;
        let metrics = CleanupMetrics::new();
        let u = "user-3";
        insert_user(&env.pool, u, "carol").await;

        // Even if someone mistakenly wrote an old expire_at, non-terminal jobs MUST stay untouched
        let past = Utc::now() - ChronoDuration::days(5);
        for (idx, st) in [
            "queued",
            "discovering",
            "downloading",
            "encoding",
            "packaging",
        ]
        .iter()
        .enumerate()
        {
            let jid = format!("active-{idx}");
            insert_job(&env.pool, &jid, u, st, Some(past), Some(past), false).await;
            create_job_files(&env.storage, u, &jid).await;
        }

        let r = run_cleanup_once(&env.pool, &env.storage, &metrics, Utc::now()).await;
        assert_eq!(r.jobs_cleaned, 0);
        for idx in 0..5 {
            assert!(env
                .storage
                .job_dir(u, &format!("active-{idx}"))
                .unwrap()
                .exists());
        }
    }

    #[tokio::test]
    async fn cross_user_isolation_and_path_traversal_safety() {
        let env = setup_env().await;
        let metrics = CleanupMetrics::new();
        insert_user(&env.pool, "user-a", "alice").await;
        insert_user(&env.pool, "user-b", "bob").await;

        let past = Utc::now() - ChronoDuration::seconds(RETENTION_SECONDS + 60);
        let future = Utc::now() + ChronoDuration::hours(12);

        // User A expired, User B still valid
        insert_job(
            &env.pool,
            "job-a",
            "user-a",
            "completed",
            Some(past),
            Some(compute_expire_at(past)),
            true,
        )
        .await;
        insert_job(
            &env.pool,
            "job-b",
            "user-b",
            "completed",
            Some(Utc::now()),
            Some(future),
            true,
        )
        .await;
        create_job_files(&env.storage, "user-a", "job-a").await;
        create_job_files(&env.storage, "user-b", "job-b").await;

        let r = run_cleanup_once(&env.pool, &env.storage, &metrics, Utc::now()).await;
        assert_eq!(r.jobs_cleaned, 1);
        assert!(!env.storage.job_dir("user-a", "job-a").unwrap().exists());
        assert!(env.storage.job_dir("user-b", "job-b").unwrap().exists());

        // Path traversal rejected
        assert!(env
            .storage
            .remove_job_dir_safe("../etc", "job-x")
            .await
            .is_err());
        assert!(env
            .storage
            .remove_job_dir_safe("user-b", "../../database")
            .await
            .is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cleanup_does_not_follow_symlinks_outside_job_dir() {
        let env = setup_env().await;
        let u = "user-sym";
        let j = "job-sym";
        insert_user(&env.pool, u, "sym").await;
        env.storage.ensure_job_dirs(u, j).await.unwrap();

        let outside_dir = env.root.join("outside_keep");
        std::fs::create_dir_all(&outside_dir).unwrap();
        let outside_file = outside_dir.join("secret.txt");
        std::fs::write(&outside_file, b"keep me").unwrap();

        let link_path = env
            .storage
            .job_downloads_dir(u, j)
            .unwrap()
            .join("evil-link");
        std::os::unix::fs::symlink(&outside_dir, &link_path).unwrap();

        let stats = env.storage.remove_job_dir_safe(u, j).await.unwrap();
        assert!(stats.files_removed >= 1);
        assert!(
            outside_file.exists(),
            "target outside job directory must NEVER be deleted"
        );
    }

    #[tokio::test]
    async fn backfill_is_conservative_when_finished_at_missing() {
        let env = setup_env().await;
        insert_user(&env.pool, "user-bf", "bf").await;
        let old = (Utc::now() - ChronoDuration::days(10)).to_rfc3339();
        sqlx::query(
            "INSERT INTO jobs (id, user_id, profile_url, profile_username, encoding_mode, status, created_at, updated_at, finished_at) VALUES ('legacy-no-ts', 'user-bf', 'https://www.tiktok.com/@u', 'u', 'normal', 'completed', ?, ?, NULL)",
        )
        .bind(&old)
        .bind(&old)
        .execute(&env.pool)
        .await
        .unwrap();
        create_job_files(&env.storage, "user-bf", "legacy-no-ts").await;

        // Re-running init_db runs backfill_retention_timestamps
        drop(env.pool.clone());
        let pool2 = init_db(&env.root.join("database").join("exit-tiktok.db"))
            .await
            .unwrap();
        let metrics = CleanupMetrics::new();
        let r = run_cleanup_once(&pool2, &env.storage, &metrics, Utc::now()).await;
        assert_eq!(r.jobs_cleaned, 0);
        assert!(env
            .storage
            .job_dir("user-bf", "legacy-no-ts")
            .unwrap()
            .exists());
    }

    #[tokio::test]
    async fn missing_or_partial_dir_retries_cleanly() {
        let env = setup_env().await;
        let metrics = CleanupMetrics::new();
        let u = "user-part";
        let j = "job-part";
        insert_user(&env.pool, u, "part").await;
        let past = Utc::now() - ChronoDuration::seconds(RETENTION_SECONDS + 30);
        insert_job(
            &env.pool,
            j,
            u,
            "completed",
            Some(past),
            Some(compute_expire_at(past)),
            true,
        )
        .await;
        // Intentionally no files on disk — simulates partial/already-removed directory
        let r = run_cleanup_once(&env.pool, &env.storage, &metrics, Utc::now()).await;
        assert_eq!(r.jobs_cleaned, 1);
        assert_eq!(r.jobs_failed, 0);
    }

    #[tokio::test]
    async fn expiration_boundary_is_fixed_not_sliding() {
        let finished = DateTime::parse_from_rfc3339("2026-12-24T14:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let expire = compute_expire_at(finished);
        assert_eq!(expire.to_rfc3339(), "2026-12-25T14:00:00+00:00");
        assert!(!is_expired_at(
            Some(&expire.to_rfc3339()),
            finished + ChronoDuration::seconds(86_399)
        ));
        assert!(is_expired_at(
            Some(&expire.to_rfc3339()),
            finished + ChronoDuration::seconds(86_400)
        ));
    }
}
