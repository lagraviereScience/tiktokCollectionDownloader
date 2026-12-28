use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};
use std::path::Path;

pub async fn init_db(db_path: &Path) -> Result<SqlitePool, sqlx::Error> {
    if let Some(parent) = db_path.parent() {
        tokio::fs::create_dir_all(parent).await.ok();
    }

    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(std::time::Duration::from_secs(10));

    let pool = SqlitePoolOptions::new()
        .max_connections(10)
        .connect_with(options)
        .await?;

    run_migrations(&pool).await?;
    Ok(pool)
}

async fn run_migrations(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let stmts = [
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            login TEXT NOT NULL UNIQUE COLLATE NOCASE,
            password_hash TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS sessions (
            token_hash TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            created_at TEXT NOT NULL,
            expires_at TEXT NOT NULL,
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
        );
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions(user_id);
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions(expires_at);
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS jobs (
            id TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            profile_url TEXT NOT NULL,
            profile_username TEXT NOT NULL,
            encoding_mode TEXT NOT NULL,
            max_video_size_bytes INTEGER,
            status TEXT NOT NULL,
            stage_message TEXT NOT NULL DEFAULT '',
            current_collection TEXT,
            current_video TEXT,
            current_item_progress REAL,
            total_collections INTEGER NOT NULL DEFAULT 0,
            total_videos INTEGER NOT NULL DEFAULT 0,
            completed_videos INTEGER NOT NULL DEFAULT 0,
            failed_videos INTEGER NOT NULL DEFAULT 0,
            archive_size_bytes INTEGER,
            archive_ready INTEGER NOT NULL DEFAULT 0,
            error_summary TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            started_at TEXT,
            finished_at TEXT,
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
        );
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_jobs_user_created ON jobs(user_id, created_at DESC);
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_jobs_status ON jobs(status);
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS job_collections (
            id TEXT PRIMARY KEY,
            job_id TEXT NOT NULL,
            collection_id TEXT NOT NULL,
            name TEXT NOT NULL,
            folder_name TEXT NOT NULL,
            collection_url TEXT NOT NULL,
            is_favorites INTEGER NOT NULL DEFAULT 0,
            position INTEGER NOT NULL,
            reported_video_count INTEGER NOT NULL DEFAULT 0,
            discovered_video_count INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'pending',
            FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE CASCADE
        );
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_job_collections_job ON job_collections(job_id, position);
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS job_videos (
            id TEXT PRIMARY KEY,
            job_id TEXT NOT NULL,
            job_collection_id TEXT NOT NULL,
            video_id TEXT NOT NULL,
            source_url TEXT NOT NULL,
            title TEXT NOT NULL,
            uploader TEXT,
            position INTEGER NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            output_filename TEXT,
            relative_path TEXT,
            original_size_bytes INTEGER,
            final_size_bytes INTEGER,
            original_resolution TEXT,
            final_resolution TEXT,
            original_codecs TEXT,
            final_codecs TEXT,
            duration_secs REAL,
            applied_encoding_mode TEXT,
            size_limit_enforced INTEGER NOT NULL DEFAULT 0,
            audio_transcoded INTEGER NOT NULL DEFAULT 0,
            warnings TEXT,
            error_message TEXT,
            attempts INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE CASCADE,
            FOREIGN KEY (job_collection_id) REFERENCES job_collections(id) ON DELETE CASCADE
        );
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_job_videos_job ON job_videos(job_id, status);
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_job_videos_collection ON job_videos(job_collection_id, position);
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS user_recent_profiles (
            id TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            profile_url TEXT NOT NULL,
            username TEXT NOT NULL,
            display_name TEXT,
            created_at TEXT NOT NULL,
            last_used_at TEXT NOT NULL,
            UNIQUE(user_id, profile_url),
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
        );
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_recent_profiles_user_used
            ON user_recent_profiles(user_id, last_used_at DESC);
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS job_authors (
            id TEXT PRIMARY KEY,
            job_id TEXT NOT NULL,
            author_key TEXT NOT NULL,
            tiktok_user_id TEXT,
            username TEXT,
            display_name TEXT,
            bio TEXT,
            profile_url TEXT,
            verified INTEGER,
            is_private INTEGER NOT NULL DEFAULT 0,
            links_json TEXT NOT NULL DEFAULT '[]',
            status TEXT NOT NULL DEFAULT 'pending',
            source TEXT,
            error_message TEXT,
            archived_at TEXT,
            profile_last_checked_at TEXT,
            UNIQUE(job_id, author_key),
            FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE CASCADE
        );
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_job_authors_job ON job_authors(job_id, status);
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS linktree_snapshots (
            id TEXT PRIMARY KEY,
            user_id TEXT,
            job_id TEXT,
            author_key TEXT NOT NULL,
            original_url TEXT NOT NULL,
            canonical_url TEXT,
            provider TEXT NOT NULL DEFAULT 'linktree',
            username TEXT,
            display_name TEXT,
            bio_description TEXT,
            is_verified INTEGER,
            has_page_password INTEGER,
            has_sensitive_content INTEGER,
            country TEXT,
            locale TEXT,
            vertical TEXT,
            tier TEXT,
            linktree_created_at TEXT,
            linktree_updated_at TEXT,
            status TEXT NOT NULL,
            extraction_method TEXT NOT NULL,
            parser_version TEXT NOT NULL,
            http_status INTEGER,
            etag TEXT,
            last_modified TEXT,
            content_sha256 TEXT,
            completeness REAL NOT NULL DEFAULT 0.0,
            link_count INTEGER NOT NULL DEFAULT 0,
            unique_destination_count INTEGER NOT NULL DEFAULT 0,
            duplicate_link_count INTEGER NOT NULL DEFAULT 0,
            social_link_count INTEGER NOT NULL DEFAULT 0,
            warnings_json TEXT NOT NULL DEFAULT '[]',
            source_fragment_json TEXT,
            extracted_at TEXT NOT NULL,
            last_successful_at TEXT,
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
            FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE SET NULL
        );
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_linktree_snapshots_author ON linktree_snapshots(author_key, extracted_at DESC);
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_linktree_snapshots_user ON linktree_snapshots(user_id, extracted_at DESC);
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS linktree_links (
            id TEXT PRIMARY KEY,
            snapshot_id TEXT NOT NULL,
            author_key TEXT NOT NULL,
            title TEXT,
            description TEXT,
            original_url TEXT NOT NULL,
            normalized_url TEXT NOT NULL,
            original_hostname TEXT NOT NULL,
            registrable_domain TEXT NOT NULL,
            resolved_hostname TEXT,
            platform TEXT NOT NULL,
            platform_confidence TEXT NOT NULL,
            category TEXT NOT NULL,
            category_basis TEXT NOT NULL,
            position INTEGER NOT NULL,
            group_header TEXT,
            link_type TEXT,
            source_section TEXT NOT NULL,
            icon_or_type TEXT,
            thumbnail_url TEXT,
            is_active INTEGER,
            is_locked INTEGER,
            is_duplicate INTEGER NOT NULL DEFAULT 0,
            duplicate_of_id TEXT,
            validation_status TEXT NOT NULL,
            extracted_at TEXT NOT NULL,
            FOREIGN KEY (snapshot_id) REFERENCES linktree_snapshots(id) ON DELETE CASCADE
        );
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_linktree_links_snapshot ON linktree_links(snapshot_id, position);
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_linktree_links_platform ON linktree_links(platform, category);
        "#,
    ];

    for sql in stmts {
        sqlx::query(sql).execute(pool).await?;
    }

    // Additive retention columns for existing databases
    add_column_if_missing(pool, "jobs", "artifacts_expire_at", "TEXT").await?;
    add_column_if_missing(pool, "jobs", "artifacts_deleted_at", "TEXT").await?;
    add_column_if_missing(
        pool,
        "jobs",
        "artifacts_status",
        "TEXT NOT NULL DEFAULT 'active'",
    )
    .await?;

    // Additive pipeline recovery column so downloaded videos survive restarts
    // and jump straight to the compression queue without re-downloading.
    add_column_if_missing(pool, "job_videos", "raw_path", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "encoder_used", "TEXT").await?;

    // Additive comment-archiving columns (enabled by default for new jobs;
    // existing legacy jobs default to include_comments = 0 if needed via backfill? Actually keep DEFAULT 1 for new jobs;
    // existing schema has no active jobs in prod.)
    add_column_if_missing(
        pool,
        "jobs",
        "include_comments",
        "INTEGER NOT NULL DEFAULT 1",
    )
    .await?;
    add_column_if_missing(pool, "jobs", "avoid_h265", "INTEGER NOT NULL DEFAULT 0").await?;
    add_column_if_missing(
        pool,
        "jobs",
        "overall_progress",
        "REAL NOT NULL DEFAULT 0.0",
    )
    .await?;
    add_column_if_missing(pool, "jobs", "video_progress", "REAL NOT NULL DEFAULT 0.0").await?;
    add_column_if_missing(
        pool,
        "jobs",
        "comment_progress",
        "REAL NOT NULL DEFAULT 0.0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "jobs",
        "packaging_progress",
        "REAL NOT NULL DEFAULT 0.0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "jobs",
        "archive_validated",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;

    // Backfill completed existing jobs so their persisted unified progress matches reality
    let _ = sqlx::query(
        r#"
        UPDATE jobs
        SET overall_progress = 100.0,
            video_progress = 100.0,
            comment_progress = CASE WHEN include_comments = 1 THEN 100.0 ELSE 0.0 END,
            packaging_progress = 100.0,
            archive_validated = 1
        WHERE status IN ('completed', 'completed_with_warnings')
          AND archive_ready = 1
          AND archive_validated = 0
        "#,
    )
    .execute(pool)
    .await;
    add_column_if_missing(
        pool,
        "jobs",
        "comments_complete_videos",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "jobs",
        "comments_partial_videos",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "jobs",
        "comments_unavailable_videos",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "jobs",
        "comments_failed_videos",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "jobs",
        "total_text_comments",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "jobs",
        "total_replies_retrieved",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;

    add_column_if_missing(
        pool,
        "job_videos",
        "comment_status",
        "TEXT NOT NULL DEFAULT 'pending'",
    )
    .await?;
    add_column_if_missing(pool, "job_videos", "comment_source", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "comment_relative_path", "TEXT").await?;
    add_column_if_missing(
        pool,
        "job_videos",
        "comment_root_count",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "job_videos",
        "comment_reply_count",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "job_videos",
        "comment_text_retained",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "job_videos",
        "comment_media_skipped",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "job_videos",
        "comment_pages_retrieved",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(pool, "job_videos", "comment_error", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "comment_archived_at", "TEXT").await?;

    // Additive author-profile and publication-date metadata for ReplicatedBio & Your Statistics
    add_column_if_missing(pool, "jobs", "authors_total", "INTEGER NOT NULL DEFAULT 0").await?;
    add_column_if_missing(
        pool,
        "jobs",
        "authors_complete",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(pool, "jobs", "authors_failed", "INTEGER NOT NULL DEFAULT 0").await?;
    add_column_if_missing(
        pool,
        "job_authors",
        "linktree_status",
        "TEXT NOT NULL DEFAULT 'pending'",
    )
    .await?;
    add_column_if_missing(pool, "job_videos", "description", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "uploader_id", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "uploader_display_name", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "author_key", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "published_at", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "published_at_precision", "TEXT").await?;
    add_column_if_missing(pool, "job_videos", "hashtags_json", "TEXT").await?;

    // Additive Linktree v0.15.0 provenance, reclassification & completeness diagnostics columns
    add_column_if_missing(pool, "linktree_snapshots", "author_id", "TEXT").await?;
    add_column_if_missing(
        pool,
        "linktree_snapshots",
        "classifier_version",
        "TEXT NOT NULL DEFAULT 'linktree-classifier/1.0.0'",
    )
    .await?;
    add_column_if_missing(
        pool,
        "linktree_snapshots",
        "ingest_source",
        "TEXT NOT NULL DEFAULT 'live_fetch'",
    )
    .await?;
    add_column_if_missing(
        pool,
        "linktree_snapshots",
        "strategies_attempted_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )
    .await?;
    add_column_if_missing(
        pool,
        "linktree_snapshots",
        "truncated",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "linktree_snapshots",
        "notes_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )
    .await?;
    add_column_if_missing(
        pool,
        "linktree_links",
        "stable_link_key",
        "TEXT NOT NULL DEFAULT ''",
    )
    .await?;
    add_column_if_missing(
        pool,
        "linktree_links",
        "classifier_version",
        "TEXT NOT NULL DEFAULT 'linktree-classifier/1.0.0'",
    )
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_jobs_artifacts_expire ON jobs(artifacts_expire_at);",
    )
    .execute(pool)
    .await?;

    // Uniqueness & query indexes for crash-recovery idempotency, research queries, and author lookups.
    for idx_sql in [
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_job_collections_unique ON job_collections(job_id, collection_id);",
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_job_videos_unique_per_col ON job_videos(job_id, job_collection_id, video_id);",
        "CREATE INDEX IF NOT EXISTS idx_job_videos_job_author ON job_videos(job_id, author_key);",
        "CREATE INDEX IF NOT EXISTS idx_linktree_snapshots_user_author_ts ON linktree_snapshots(user_id, author_key, extracted_at DESC, id DESC);",
        "CREATE INDEX IF NOT EXISTS idx_linktree_snapshots_user_author_url_ts ON linktree_snapshots(user_id, author_key, original_url, extracted_at DESC, id DESC);",
        "CREATE INDEX IF NOT EXISTS idx_linktree_snapshots_job ON linktree_snapshots(job_id);",
        "CREATE INDEX IF NOT EXISTS idx_linktree_links_author ON linktree_links(author_key);",
        "CREATE INDEX IF NOT EXISTS idx_linktree_links_domain ON linktree_links(registrable_domain);",
        "CREATE INDEX IF NOT EXISTS idx_linktree_links_norm_url ON linktree_links(normalized_url);",
    ] {
        if let Err(e) = sqlx::query(idx_sql).execute(pool).await {
            tracing::warn!(sql = idx_sql, error = %e, "could not create optional index on existing database");
        }
    }

    // Safe backfill for existing terminal jobs that have a valid finished_at timestamp.
    // Jobs without a reliable finished_at are NOT deleted automatically (conservative fallback).
    backfill_retention_timestamps(pool).await?;

    Ok(())
}

async fn add_column_if_missing(
    pool: &SqlitePool,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), sqlx::Error> {
    let pragma = format!("PRAGMA table_info({table})");
    let rows: Vec<(i64, String)> = sqlx::query_as(&pragma).fetch_all(pool).await?;
    if rows.iter().any(|(_, name)| name == column) {
        return Ok(());
    }
    let alter = format!("ALTER TABLE {table} ADD COLUMN {column} {definition}");
    sqlx::query(&alter).execute(pool).await?;
    Ok(())
}

async fn backfill_retention_timestamps(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT id, finished_at
        FROM jobs
        WHERE status IN ('completed', 'completed_with_warnings', 'failed', 'cancelled')
          AND artifacts_expire_at IS NULL
        "#,
    )
    .fetch_all(pool)
    .await?;

    for (job_id, finished_at_opt) in rows {
        let Some(finished_str) = finished_at_opt else {
            tracing::warn!(
                job_id = %job_id,
                "existing terminal job has no finished_at timestamp; skipping automatic expiration backfill (conservative fallback)"
            );
            continue;
        };
        match chrono::DateTime::parse_from_rfc3339(&finished_str) {
            Ok(dt) => {
                let expire = (dt.with_timezone(&chrono::Utc)
                    + chrono::Duration::seconds(crate::retention::RETENTION_SECONDS))
                .to_rfc3339();
                sqlx::query(
                    r#"
                    UPDATE jobs
                    SET artifacts_expire_at = ?,
                        artifacts_status = CASE WHEN artifacts_deleted_at IS NULL THEN 'available' ELSE 'deleted' END
                    WHERE id = ? AND artifacts_expire_at IS NULL
                    "#,
                )
                .bind(&expire)
                .bind(&job_id)
                .execute(pool)
                .await?;
                tracing::info!(job_id = %job_id, expire_at = %expire, "backfilled 24h artifact expiration timestamp");
            }
            Err(e) => {
                tracing::warn!(
                    job_id = %job_id,
                    finished_at = %finished_str,
                    error = %e,
                    "unparseable finished_at timestamp on existing terminal job; skipping backfill"
                );
            }
        }
    }
    Ok(())
}
