use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};

use crate::api::AppState;
use crate::auth::{require_user, verify_origin};
use crate::authors::ssrf::validate_external_url;
use crate::errors::AppError;
use crate::linktree::models::{compute_snapshot_diff, LinktreeProfileSnapshot, LinktreeSnapshotDiff};
use crate::linktree::parser::parse_linktree_document;
use crate::linktree::LinktreeMetricsSnapshot;

const MAX_IMPORT_BYTES: usize = 3 * 1024 * 1024;

#[derive(Debug, Deserialize)]
pub struct ImportLinktreeRequest {
    pub author_id: Option<String>,
    pub author_key: String,
    pub original_url: String,
    pub content: String,
    pub job_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ImportLinktreeResponse {
    pub snapshot: LinktreeProfileSnapshot,
}

#[derive(Debug, Deserialize)]
pub struct ListSnapshotsQuery {
    pub author_key: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SnapshotsResponse {
    pub snapshots: Vec<LinktreeSnapshotSummary>,
    pub diffs: Vec<LinktreeSnapshotDiff>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct LinktreeSnapshotSummary {
    pub id: String,
    pub job_id: Option<String>,
    pub author_key: String,
    pub original_url: String,
    pub canonical_url: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub status: String,
    pub extraction_method: String,
    pub parser_version: String,
    pub http_status: Option<i64>,
    pub content_sha256: Option<String>,
    pub completeness: f64,
    pub link_count: i64,
    pub unique_destination_count: i64,
    pub duplicate_link_count: i64,
    pub social_link_count: i64,
    pub extracted_at: String,
    pub last_successful_at: Option<String>,
}

/// Authorized researcher import endpoint: accepts a legitimately obtained public Linktree
/// HTML page or `__NEXT_DATA__` JSON payload and processes it through the identical parser,
/// classifier, provenance hashing, and historical snapshot DB pipeline.
pub async fn import_linktree_handler(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(req): Json<ImportLinktreeRequest>,
) -> Result<(StatusCode, Json<ImportLinktreeResponse>), AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let user = require_user(&state.pool, &jar).await?;

    let author_key = req.author_key.trim();
    if author_key.is_empty() || author_key.len() > 128 {
        return Err(AppError::BadRequest("Invalid author_key.".to_string()));
    }
    if req.content.is_empty() || req.content.len() > MAX_IMPORT_BYTES {
        return Err(AppError::BadRequest(
            "Import content must be between 1 byte and 3 MiB.".to_string(),
        ));
    }
    let parsed_url = validate_external_url(&req.original_url)
        .map_err(|_| AppError::BadRequest("Invalid or disallowed Linktree URL.".to_string()))?;
    let host = parsed_url.host_str().unwrap_or("").to_ascii_lowercase();
    if host != "linktr.ee" && host != "www.linktr.ee" {
        return Err(AppError::BadRequest(
            "URL must be a linktr.ee profile URL.".to_string(),
        ));
    }

    // Verify job ownership if job_id is specified
    if let Some(ref jid) = req.job_id {
        let owns: Option<(String,)> =
            sqlx::query_as("SELECT id FROM jobs WHERE id = ? AND user_id = ?")
                .bind(jid)
                .bind(&user.id)
                .fetch_optional(&state.pool)
                .await?;
        if owns.is_none() {
            return Err(AppError::NotFound("Job not found.".to_string()));
        }
    }

    let aid = req
        .author_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(author_key);

    let outcome = parse_linktree_document(
        aid,
        author_key,
        parsed_url.as_str(),
        &req.content,
        None,
        None,
        None,
        Some("manual_import"),
    );

    persist_linktree_snapshot(
        &state.pool,
        Some(&user.id),
        req.job_id.as_deref(),
        &outcome.snapshot,
    )
    .await
    .map_err(AppError::internal)?;

    Ok((
        StatusCode::CREATED,
        Json(ImportLinktreeResponse {
            snapshot: outcome.snapshot,
        }),
    ))
}

/// List versioned historical Linktree snapshots belonging to the authenticated user.
pub async fn list_linktree_snapshots_handler(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<ListSnapshotsQuery>,
) -> Result<Json<SnapshotsResponse>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    let rows: Vec<LinktreeSnapshotSummary> = if let Some(ref akey) = q.author_key {
        sqlx::query_as(
            r#"
            SELECT id, job_id, author_key, original_url, canonical_url, username, display_name,
                   status, extraction_method, parser_version, http_status, content_sha256,
                   completeness, link_count, unique_destination_count, duplicate_link_count,
                   social_link_count, extracted_at, last_successful_at
            FROM linktree_snapshots
            WHERE user_id = ? AND author_key = ?
            ORDER BY extracted_at DESC
            LIMIT 200
            "#,
        )
        .bind(&user.id)
        .bind(akey.trim())
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT id, job_id, author_key, original_url, canonical_url, username, display_name,
                   status, extraction_method, parser_version, http_status, content_sha256,
                   completeness, link_count, unique_destination_count, duplicate_link_count,
                   social_link_count, extracted_at, last_successful_at
            FROM linktree_snapshots
            WHERE user_id = ?
            ORDER BY extracted_at DESC
            LIMIT 500
            "#,
        )
        .bind(&user.id)
        .fetch_all(&state.pool)
        .await?
    };

    // Compute longitudinal diff when caller queries a single author with >=2 snapshots
    let mut diffs = Vec::new();
    if let Some(ref akey) = q.author_key {
        if rows.len() >= 2 {
            if let (Ok(Some(newer)), Ok(Some(older))) = (
                load_full_snapshot(&state.pool, &rows[0].id).await,
                load_full_snapshot(&state.pool, &rows[1].id).await,
            ) {
                diffs.push(compute_snapshot_diff(&older, &newer));
            }
        }
        let _ = akey;
    }

    Ok(Json(SnapshotsResponse {
        snapshots: rows,
        diffs,
    }))
}

pub async fn get_linktree_metrics_handler(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<LinktreeMetricsSnapshot>, AppError> {
    let _user = require_user(&state.pool, &jar).await?;
    Ok(Json(state.worker.linktree_metrics()))
}

/// Persist a versioned `LinktreeProfileSnapshot` and its child `linktree_links` rows atomically.
/// Never overwrites previous observations (historical snapshots are preserved for longitudinal analysis).
pub async fn persist_linktree_snapshot(
    pool: &sqlx::SqlitePool,
    user_id: Option<&str>,
    job_id: Option<&str>,
    snap: &LinktreeProfileSnapshot,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let warnings_json = serde_json::to_string(&snap.warnings).unwrap_or_else(|_| "[]".to_string());
    sqlx::query(
        r#"
        INSERT OR IGNORE INTO linktree_snapshots (
            id, user_id, job_id, author_key, original_url, canonical_url, provider,
            username, display_name, bio_description, is_verified, has_page_password,
            has_sensitive_content, country, locale, vertical, tier,
            linktree_created_at, linktree_updated_at, status, extraction_method,
            parser_version, http_status, etag, last_modified, content_sha256,
            completeness, link_count, unique_destination_count, duplicate_link_count,
            social_link_count, warnings_json, source_fragment_json,
            extracted_at, last_successful_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(&snap.id)
    .bind(user_id)
    .bind(job_id)
    .bind(&snap.author_key)
    .bind(&snap.original_url)
    .bind(&snap.canonical_url)
    .bind(&snap.provider)
    .bind(&snap.username)
    .bind(&snap.display_name)
    .bind(&snap.bio_description)
    .bind(snap.is_verified.map(|v| if v { 1i64 } else { 0i64 }))
    .bind(snap.has_page_password.map(|v| if v { 1i64 } else { 0i64 }))
    .bind(snap.has_sensitive_content.map(|v| if v { 1i64 } else { 0i64 }))
    .bind(&snap.country)
    .bind(&snap.locale)
    .bind(&snap.vertical)
    .bind(&snap.tier)
    .bind(&snap.linktree_created_at)
    .bind(&snap.linktree_updated_at)
    .bind(snap.status.as_str())
    .bind(&snap.extraction_method)
    .bind(&snap.parser_version)
    .bind(snap.http_status.map(|n| n as i64))
    .bind(&snap.etag)
    .bind(&snap.last_modified)
    .bind(&snap.content_sha256)
    .bind(snap.completeness)
    .bind(snap.link_count as i64)
    .bind(snap.unique_destination_count as i64)
    .bind(snap.duplicate_link_count as i64)
    .bind(snap.social_link_count as i64)
    .bind(&warnings_json)
    .bind(&snap.source_fragment_json)
    .bind(&snap.extracted_at)
    .bind(&snap.last_successful_at)
    .execute(&mut *tx)
    .await?;

    for l in &snap.links {
        sqlx::query(
            r#"
            INSERT OR IGNORE INTO linktree_links (
                id, snapshot_id, author_key, title, description, original_url,
                normalized_url, original_hostname, registrable_domain, resolved_hostname,
                platform, platform_confidence, category, category_basis,
                position, group_header, link_type, source_section, icon_or_type,
                thumbnail_url, is_active, is_locked, is_duplicate, duplicate_of_id,
                validation_status, extracted_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&l.id)
        .bind(&snap.id)
        .bind(&snap.author_key)
        .bind(&l.title)
        .bind(&l.description)
        .bind(&l.original_url)
        .bind(&l.normalized_url)
        .bind(&l.original_hostname)
        .bind(&l.registrable_domain)
        .bind(&l.resolved_hostname)
        .bind(&l.platform)
        .bind(l.platform_confidence.as_str())
        .bind(&l.category)
        .bind(&l.category_basis)
        .bind(l.position as i64)
        .bind(&l.group_header)
        .bind(&l.link_type)
        .bind(&l.source_section)
        .bind(&l.icon_or_type)
        .bind(&l.thumbnail_url)
        .bind(l.is_active.map(|v| if v { 1i64 } else { 0i64 }))
        .bind(l.is_locked.map(|v| if v { 1i64 } else { 0i64 }))
        .bind(if l.is_duplicate { 1i64 } else { 0i64 })
        .bind(&l.duplicate_of_id)
        .bind(&l.validation_status)
        .bind(&l.extracted_at)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct FullSnapshotRow {
    id: String,
    author_key: String,
    original_url: String,
    canonical_url: Option<String>,
    provider: String,
    username: Option<String>,
    display_name: Option<String>,
    bio_description: Option<String>,
    is_verified: Option<i64>,
    has_page_password: Option<i64>,
    has_sensitive_content: Option<i64>,
    country: Option<String>,
    locale: Option<String>,
    vertical: Option<String>,
    tier: Option<String>,
    linktree_created_at: Option<String>,
    linktree_updated_at: Option<String>,
    status: String,
    extraction_method: String,
    parser_version: String,
    http_status: Option<i64>,
    etag: Option<String>,
    last_modified: Option<String>,
    content_sha256: Option<String>,
    completeness: f64,
    link_count: i64,
    unique_destination_count: i64,
    duplicate_link_count: i64,
    social_link_count: i64,
    warnings_json: String,
    source_fragment_json: Option<String>,
    extracted_at: String,
    last_successful_at: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct FullLinkRow {
    id: String,
    title: Option<String>,
    description: Option<String>,
    original_url: String,
    normalized_url: String,
    original_hostname: String,
    registrable_domain: String,
    resolved_hostname: Option<String>,
    platform: String,
    platform_confidence: String,
    category: String,
    category_basis: String,
    position: i64,
    group_header: Option<String>,
    link_type: Option<String>,
    source_section: String,
    icon_or_type: Option<String>,
    thumbnail_url: Option<String>,
    is_active: Option<i64>,
    is_locked: Option<i64>,
    is_duplicate: i64,
    duplicate_of_id: Option<String>,
    validation_status: String,
    extracted_at: String,
}

async fn load_full_snapshot(
    pool: &sqlx::SqlitePool,
    snapshot_id: &str,
) -> Result<Option<LinktreeProfileSnapshot>, sqlx::Error> {
    let row: Option<FullSnapshotRow> = sqlx::query_as(
        r#"
        SELECT id, author_key, original_url, canonical_url, provider,
               username, display_name, bio_description, is_verified, has_page_password,
               has_sensitive_content, country, locale, vertical, tier,
               linktree_created_at, linktree_updated_at, status, extraction_method,
               parser_version, http_status, etag, last_modified, content_sha256,
               completeness, link_count, unique_destination_count, duplicate_link_count,
               social_link_count, warnings_json, source_fragment_json,
               extracted_at, last_successful_at
        FROM linktree_snapshots
        WHERE id = ?
        "#,
    )
    .bind(snapshot_id)
    .fetch_optional(pool)
    .await?;
    let Some(s) = row else {
        return Ok(None);
    };
    let link_rows: Vec<FullLinkRow> = sqlx::query_as(
        r#"
        SELECT id, title, description, original_url, normalized_url, original_hostname,
               registrable_domain, resolved_hostname, platform, platform_confidence,
               category, category_basis, position, group_header, link_type,
               source_section, icon_or_type, thumbnail_url, is_active, is_locked,
               is_duplicate, duplicate_of_id, validation_status, extracted_at
        FROM linktree_links
        WHERE snapshot_id = ?
        ORDER BY position ASC
        "#,
    )
    .bind(snapshot_id)
    .fetch_all(pool)
    .await?;

    let links = link_rows
        .into_iter()
        .map(|r| {
            let conf = match r.platform_confidence.as_str() {
                "confirmed" => crate::linktree::PlatformConfidence::Confirmed,
                "high_confidence_domain" => crate::linktree::PlatformConfidence::HighConfidenceDomain,
                "heuristic" => crate::linktree::PlatformConfidence::Heuristic,
                _ => crate::linktree::PlatformConfidence::Unknown,
            };
            crate::linktree::LinktreeLinkRecord {
                id: r.id,
                author_id: s.author_key.clone(),
                title: r.title,
                description: r.description,
                original_url: r.original_url,
                normalized_url: r.normalized_url,
                original_hostname: r.original_hostname,
                registrable_domain: r.registrable_domain,
                resolved_hostname: r.resolved_hostname,
                platform: r.platform,
                platform_confidence: conf,
                category: r.category,
                category_basis: r.category_basis,
                position: r.position.max(0) as usize,
                group_header: r.group_header,
                link_type: r.link_type,
                source_section: r.source_section,
                icon_or_type: r.icon_or_type,
                thumbnail_url: r.thumbnail_url,
                is_active: r.is_active.map(|v| v != 0),
                is_locked: r.is_locked.map(|v| v != 0),
                is_duplicate: r.is_duplicate != 0,
                duplicate_of_id: r.duplicate_of_id,
                validation_status: r.validation_status,
                extracted_at: r.extracted_at,
            }
        })
        .collect();
    let warnings: Vec<String> = serde_json::from_str(&s.warnings_json).unwrap_or_default();

    Ok(Some(LinktreeProfileSnapshot {
        id: s.id,
        author_id: s.author_key.clone(),
        author_key: s.author_key,
        original_url: s.original_url,
        canonical_url: s.canonical_url,
        provider: s.provider,
        username: s.username,
        display_name: s.display_name,
        bio_description: s.bio_description,
        is_verified: s.is_verified.map(|v| v != 0),
        has_page_password: s.has_page_password.map(|v| v != 0),
        has_sensitive_content: s.has_sensitive_content.map(|v| v != 0),
        country: s.country,
        locale: s.locale,
        vertical: s.vertical,
        tier: s.tier,
        linktree_created_at: s.linktree_created_at,
        linktree_updated_at: s.linktree_updated_at,
        extracted_at: s.extracted_at,
        last_successful_at: s.last_successful_at,
        status: crate::linktree::LinktreeExtractionStatus::from_db(&s.status),
        extraction_method: s.extraction_method,
        parser_version: s.parser_version,
        http_status: s.http_status.map(|n| n as u16),
        etag: s.etag,
        last_modified: s.last_modified,
        content_sha256: s.content_sha256,
        completeness: s.completeness,
        link_count: s.link_count.max(0) as usize,
        unique_destination_count: s.unique_destination_count.max(0) as usize,
        duplicate_link_count: s.duplicate_link_count.max(0) as usize,
        social_link_count: s.social_link_count.max(0) as usize,
        warnings,
        source_fragment_json: s.source_fragment_json,
        links,
    }))
}

/// Load all persisted Linktree snapshots (newest first) for a specific user & set of author_keys.
/// Preserves historical observations so longitudinal diffs can be included in research archives.
pub async fn load_snapshots_for_authors(
    pool: &sqlx::SqlitePool,
    user_id: &str,
    author_keys: &[String],
) -> Result<Vec<LinktreeProfileSnapshot>, sqlx::Error> {
    let mut all = Vec::new();
    for akey in author_keys {
        let ids: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM linktree_snapshots WHERE user_id = ? AND author_key = ? ORDER BY extracted_at DESC LIMIT 20",
        )
        .bind(user_id)
        .bind(akey)
        .fetch_all(pool)
        .await?;
        for (sid,) in ids {
            if let Some(snap) = load_full_snapshot(pool, &sid).await? {
                all.push(snap);
            }
        }
    }
    Ok(all)
}
