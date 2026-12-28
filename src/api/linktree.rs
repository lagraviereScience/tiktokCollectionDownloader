use std::collections::{BTreeMap, HashMap};

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::api::AppState;
use crate::auth::{require_user, verify_origin};
use crate::authors::ssrf::{normalize_host, validate_external_url};
use crate::errors::AppError;
use crate::linktree::models::{
    canonicalize_linktree_key, compute_snapshot_diff, LinktreeProfileSnapshot, LinktreeSnapshotDiff,
};
use crate::linktree::parser::parse_linktree_document;

const MAX_IMPORT_BYTES: usize = 3 * 1024 * 1024;
const MAX_URL_LEN: usize = 2048;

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
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct SnapshotsResponse {
    pub snapshots: Vec<LinktreeSnapshotSummary>,
    pub diffs: Vec<LinktreeSnapshotDiff>,
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
pub struct UserLinktreeMetricsResponse {
    pub total_snapshots: i64,
    pub successful_snapshots: i64,
    pub access_denied_snapshots: i64,
    pub total_links: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct LinktreeSnapshotSummary {
    pub id: String,
    pub job_id: Option<String>,
    pub author_id: Option<String>,
    pub author_key: String,
    pub original_url: String,
    pub canonical_url: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub status: String,
    pub extraction_method: String,
    pub ingest_source: String,
    pub parser_version: String,
    pub classifier_version: String,
    pub truncated: i64,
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

/// Authorized researcher import endpoint:
/// Enforces CSRF Origin check, session auth, and per-user rate limit BEFORE deserializing JSON,
/// validates URL/host/job ownership, and runs parsing on `spawn_blocking`.
pub async fn import_linktree_handler(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Result<(StatusCode, Json<ImportLinktreeResponse>), AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let user = require_user(&state.pool, &jar).await?;
    state.import_limiter.check(&user.id).await?;

    let is_json = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
        .unwrap_or(false);
    if !is_json {
        return Err(AppError::BadRequest(
            "Content-Type must be application/json.".to_string(),
        ));
    }

    let req: ImportLinktreeRequest = serde_json::from_slice(&raw_body)
        .map_err(|_| AppError::BadRequest("Invalid JSON request body.".to_string()))?;

    let author_key = req.author_key.trim();
    if author_key.is_empty() || author_key.len() > 128 || author_key.chars().any(|c| c.is_control())
    {
        return Err(AppError::BadRequest("Invalid author_key.".to_string()));
    }
    if req.content.is_empty() || req.content.len() > MAX_IMPORT_BYTES {
        return Err(AppError::BadRequest(
            "Import content must be between 1 byte and 3 MiB.".to_string(),
        ));
    }
    if req.original_url.len() > MAX_URL_LEN {
        return Err(AppError::BadRequest(
            "original_url is too long.".to_string(),
        ));
    }
    let parsed_url = validate_external_url(&req.original_url)
        .map_err(|_| AppError::BadRequest("Invalid or disallowed Linktree URL.".to_string()))?;
    let host = normalize_host(parsed_url.host_str().unwrap_or(""));
    if host != "linktr.ee" && host != "www.linktr.ee" {
        return Err(AppError::BadRequest(
            "URL must be a linktr.ee profile URL.".to_string(),
        ));
    }
    if parsed_url.path().trim_matches('/').is_empty() {
        return Err(AppError::BadRequest(
            "URL must include a Linktree profile path.".to_string(),
        ));
    }
    let canonical_orig = canonicalize_linktree_key(&parsed_url);

    // Verify job ownership & optional author membership if job_id is specified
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
        .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(|c| c.is_control()))
        .unwrap_or(author_key)
        .to_string();
    let akey_owned = author_key.to_string();
    let content_owned = req.content;

    let outcome = tokio::task::spawn_blocking(move || {
        parse_linktree_document(
            &aid,
            &akey_owned,
            &canonical_orig,
            &content_owned,
            None,
            None,
            None,
            Some("manual_import"),
        )
    })
    .await
    .map_err(AppError::internal)?;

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

/// List paginated historical Linktree snapshots belonging to the authenticated user.
/// Longitudinal diffs are grouped strictly by canonical URL and computed ONLY across
/// successfully analyzed snapshots (`complete`, `partial`, `no_links_found`).
pub async fn list_linktree_snapshots_handler(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<ListSnapshotsQuery>,
) -> Result<Json<SnapshotsResponse>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let offset = q.offset.unwrap_or(0).max(0);
    let fetch_lim = limit + 1;

    let mut rows: Vec<LinktreeSnapshotSummary> = if let Some(ref akey) = q.author_key {
        let trimmed = akey.trim();
        if trimmed.len() > 128 {
            return Err(AppError::BadRequest("author_key is too long.".to_string()));
        }
        sqlx::query_as(
            r#"
            SELECT id, job_id, author_id, author_key, original_url, canonical_url, username, display_name,
                   status, extraction_method, ingest_source, parser_version, classifier_version,
                   truncated, http_status, content_sha256, completeness, link_count,
                   unique_destination_count, duplicate_link_count, social_link_count,
                   extracted_at, last_successful_at
            FROM linktree_snapshots
            WHERE user_id = ? AND author_key = ?
            ORDER BY extracted_at DESC, id DESC
            LIMIT ? OFFSET ?
            "#,
        )
        .bind(&user.id)
        .bind(trimmed)
        .bind(fetch_lim)
        .bind(offset)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT id, job_id, author_id, author_key, original_url, canonical_url, username, display_name,
                   status, extraction_method, ingest_source, parser_version, classifier_version,
                   truncated, http_status, content_sha256, completeness, link_count,
                   unique_destination_count, duplicate_link_count, social_link_count,
                   extracted_at, last_successful_at
            FROM linktree_snapshots
            WHERE user_id = ?
            ORDER BY extracted_at DESC, id DESC
            LIMIT ? OFFSET ?
            "#,
        )
        .bind(&user.id)
        .bind(fetch_lim)
        .bind(offset)
        .fetch_all(&state.pool)
        .await?
    };

    let has_more = rows.len() as i64 > limit;
    if has_more {
        rows.truncate(limit as usize);
    }

    // Compute longitudinal diffs per canonical URL across the two newest SUCCESSFUL snapshots.
    let mut diffs = Vec::new();
    if q.author_key.is_some() {
        let mut by_url: BTreeMap<String, Vec<&LinktreeSnapshotSummary>> = BTreeMap::new();
        for r in &rows {
            if matches!(r.status.as_str(), "complete" | "partial" | "no_links_found") {
                let norm = url::Url::parse(&r.original_url)
                    .map(|u| canonicalize_linktree_key(&u))
                    .unwrap_or_else(|_| r.original_url.to_ascii_lowercase());
                by_url.entry(norm).or_default().push(r);
            }
        }
        for grp in by_url.values() {
            if grp.len() >= 2 {
                match (
                    load_full_snapshot_scoped(&state.pool, &user.id, &grp[0].id).await,
                    load_full_snapshot_scoped(&state.pool, &user.id, &grp[1].id).await,
                ) {
                    (Ok(Some(newer)), Ok(Some(older))) => {
                        diffs.push(compute_snapshot_diff(&older, &newer));
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        tracing::warn!(error = %e, "failed loading snapshot pair for longitudinal diff");
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(Json(SnapshotsResponse {
        snapshots: rows,
        diffs,
        has_more,
    }))
}

/// User-scoped Linktree counts (never leaks cross-user scraping telemetry).
pub async fn get_linktree_metrics_handler(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<UserLinktreeMetricsResponse>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    let row: (i64, i64, i64, i64) = sqlx::query_as(
        r#"
        SELECT
            COUNT(*),
            COALESCE(SUM(CASE WHEN status IN ('complete', 'partial', 'no_links_found') THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN status = 'access_denied' THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN status IN ('complete', 'partial', 'no_links_found') THEN link_count ELSE 0 END), 0)
        FROM linktree_snapshots
        WHERE user_id = ?
        "#,
    )
    .bind(&user.id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(UserLinktreeMetricsResponse {
        total_snapshots: row.0,
        successful_snapshots: row.1,
        access_denied_snapshots: row.2,
        total_links: row.3,
    }))
}

/// Persist a versioned `LinktreeProfileSnapshot` and its child `linktree_links` rows atomically.
/// Never overwrites previous observations and fails explicitly if a row insert is unexpectedly rejected.
pub async fn persist_linktree_snapshot(
    pool: &SqlitePool,
    user_id: Option<&str>,
    job_id: Option<&str>,
    snap: &LinktreeProfileSnapshot,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let warnings_json = serde_json::to_string(&snap.warnings).unwrap_or_else(|e| {
        tracing::warn!(snapshot_id = %snap.id, error = %e, "failed serializing warnings_json");
        "[]".to_string()
    });
    let notes_json = serde_json::to_string(&snap.notes).unwrap_or_else(|_| "[]".to_string());
    let strategies_json =
        serde_json::to_string(&snap.strategies_attempted).unwrap_or_else(|_| "[]".to_string());

    let res = sqlx::query(
        r#"
        INSERT INTO linktree_snapshots (
            id, user_id, job_id, author_id, author_key, original_url, canonical_url, provider,
            username, display_name, bio_description, is_verified, has_page_password,
            has_sensitive_content, country, locale, vertical, tier,
            linktree_created_at, linktree_updated_at, status, extraction_method,
            ingest_source, parser_version, classifier_version, strategies_attempted_json,
            truncated, http_status, etag, last_modified, content_sha256,
            completeness, link_count, unique_destination_count, duplicate_link_count,
            social_link_count, warnings_json, notes_json, source_fragment_json,
            extracted_at, last_successful_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(&snap.id)
    .bind(user_id)
    .bind(job_id)
    .bind(&snap.author_id)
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
    .bind(&snap.ingest_source)
    .bind(&snap.parser_version)
    .bind(&snap.classifier_version)
    .bind(&strategies_json)
    .bind(if snap.truncated { 1i64 } else { 0i64 })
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
    .bind(&notes_json)
    .bind(&snap.source_fragment_json)
    .bind(&snap.extracted_at)
    .bind(&snap.last_successful_at)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() != 1 {
        return Err(sqlx::Error::Protocol(
            "linktree_snapshots insert affected unexpected row count".into(),
        ));
    }

    for l in &snap.links {
        sqlx::query(
            r#"
            INSERT INTO linktree_links (
                id, stable_link_key, snapshot_id, author_key, title, description, original_url,
                normalized_url, original_hostname, registrable_domain, resolved_hostname,
                platform, platform_confidence, category, category_basis, classifier_version,
                position, group_header, link_type, source_section, icon_or_type,
                thumbnail_url, is_active, is_locked, is_duplicate, duplicate_of_id,
                validation_status, extracted_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&l.id)
        .bind(&l.stable_link_key)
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
        .bind(&l.classifier_version)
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
    author_id: Option<String>,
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
    ingest_source: String,
    parser_version: String,
    classifier_version: String,
    strategies_attempted_json: String,
    truncated: i64,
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
    notes_json: String,
    source_fragment_json: Option<String>,
    extracted_at: String,
    last_successful_at: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct FullLinkRow {
    id: String,
    stable_link_key: String,
    snapshot_id: String,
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
    classifier_version: String,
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

fn map_link_row(author_id: &str, r: FullLinkRow) -> crate::linktree::LinktreeLinkRecord {
    let conf = match r.platform_confidence.as_str() {
        "confirmed" => crate::linktree::PlatformConfidence::Confirmed,
        "high_confidence_domain" => crate::linktree::PlatformConfidence::HighConfidenceDomain,
        "heuristic" => crate::linktree::PlatformConfidence::Heuristic,
        _ => crate::linktree::PlatformConfidence::Unknown,
    };
    crate::linktree::LinktreeLinkRecord {
        id: r.id,
        stable_link_key: r.stable_link_key,
        author_id: author_id.to_string(),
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
        classifier_version: r.classifier_version,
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
}

fn map_snapshot_row(
    s: FullSnapshotRow,
    links: Vec<crate::linktree::LinktreeLinkRecord>,
) -> LinktreeProfileSnapshot {
    let warnings: Vec<String> = serde_json::from_str(&s.warnings_json).unwrap_or_default();
    let notes: Vec<String> = serde_json::from_str(&s.notes_json).unwrap_or_default();
    let strategies_attempted: Vec<String> =
        serde_json::from_str(&s.strategies_attempted_json).unwrap_or_default();
    let aid = s.author_id.unwrap_or_else(|| s.author_key.clone());
    LinktreeProfileSnapshot {
        id: s.id,
        author_id: aid,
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
        ingest_source: s.ingest_source,
        parser_version: s.parser_version,
        classifier_version: s.classifier_version,
        strategies_attempted,
        truncated: s.truncated != 0,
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
        notes,
        source_fragment_json: s.source_fragment_json,
        links,
    }
}

async fn load_full_snapshot_scoped(
    pool: &SqlitePool,
    user_id: &str,
    snapshot_id: &str,
) -> Result<Option<LinktreeProfileSnapshot>, sqlx::Error> {
    let row: Option<FullSnapshotRow> = sqlx::query_as(
        r#"
        SELECT id, author_id, author_key, original_url, canonical_url, provider,
               username, display_name, bio_description, is_verified, has_page_password,
               has_sensitive_content, country, locale, vertical, tier,
               linktree_created_at, linktree_updated_at, status, extraction_method,
               ingest_source, parser_version, classifier_version, strategies_attempted_json,
               truncated, http_status, etag, last_modified, content_sha256,
               completeness, link_count, unique_destination_count, duplicate_link_count,
               social_link_count, warnings_json, notes_json, source_fragment_json,
               extracted_at, last_successful_at
        FROM linktree_snapshots
        WHERE id = ? AND user_id = ?
        "#,
    )
    .bind(snapshot_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    let Some(s) = row else {
        return Ok(None);
    };
    let aid = s.author_id.as_deref().unwrap_or(&s.author_key).to_string();
    let link_rows: Vec<FullLinkRow> = sqlx::query_as(
        r#"
        SELECT id, stable_link_key, snapshot_id, title, description, original_url,
               normalized_url, original_hostname, registrable_domain, resolved_hostname,
               platform, platform_confidence, category, category_basis, classifier_version,
               position, group_header, link_type, source_section, icon_or_type,
               thumbnail_url, is_active, is_locked, is_duplicate, duplicate_of_id,
               validation_status, extracted_at
        FROM linktree_links
        WHERE snapshot_id = ?
        ORDER BY source_section ASC, position ASC, id ASC
        "#,
    )
    .bind(snapshot_id)
    .fetch_all(pool)
    .await?;
    let links = link_rows
        .into_iter()
        .map(|r| map_link_row(&aid, r))
        .collect();
    Ok(Some(map_snapshot_row(s, links)))
}

/// Batched loader (eliminates N+1 queries and per-author history eviction!) for packaging.
/// Keeps up to `10` newest observations PER `(author_key, original_url)` deterministically.
pub async fn load_snapshots_for_authors(
    pool: &SqlitePool,
    user_id: &str,
    author_keys: &[String],
) -> Result<Vec<LinktreeProfileSnapshot>, sqlx::Error> {
    if author_keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut snap_rows: Vec<FullSnapshotRow> = Vec::new();
    for chunk in author_keys.chunks(100) {
        let placeholders = std::iter::repeat("?")
            .take(chunk.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            r#"
            SELECT id, author_id, author_key, original_url, canonical_url, provider,
                   username, display_name, bio_description, is_verified, has_page_password,
                   has_sensitive_content, country, locale, vertical, tier,
                   linktree_created_at, linktree_updated_at, status, extraction_method,
                   ingest_source, parser_version, classifier_version, strategies_attempted_json,
                   truncated, http_status, etag, last_modified, content_sha256,
                   completeness, link_count, unique_destination_count, duplicate_link_count,
                   social_link_count, warnings_json, notes_json, source_fragment_json,
                   extracted_at, last_successful_at
            FROM (
                SELECT *,
                       ROW_NUMBER() OVER (
                           PARTITION BY author_key, lower(original_url)
                           ORDER BY extracted_at DESC, id DESC
                       ) AS rn
                FROM linktree_snapshots
                WHERE user_id = ? AND author_key IN ({placeholders})
            )
            WHERE rn <= 10
            ORDER BY extracted_at DESC, id DESC
            "#
        );
        let mut q = sqlx::query_as::<_, FullSnapshotRow>(&sql).bind(user_id);
        for k in chunk {
            q = q.bind(k);
        }
        let mut part = q.fetch_all(pool).await?;
        snap_rows.append(&mut part);
    }

    if snap_rows.is_empty() {
        return Ok(Vec::new());
    }

    let snap_ids: Vec<String> = snap_rows.iter().map(|s| s.id.clone()).collect();
    let mut links_by_snap: HashMap<String, Vec<FullLinkRow>> = HashMap::new();
    for chunk in snap_ids.chunks(200) {
        let placeholders = std::iter::repeat("?")
            .take(chunk.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            r#"
            SELECT id, stable_link_key, snapshot_id, title, description, original_url,
                   normalized_url, original_hostname, registrable_domain, resolved_hostname,
                   platform, platform_confidence, category, category_basis, classifier_version,
                   position, group_header, link_type, source_section, icon_or_type,
                   thumbnail_url, is_active, is_locked, is_duplicate, duplicate_of_id,
                   validation_status, extracted_at
            FROM linktree_links
            WHERE snapshot_id IN ({placeholders})
            ORDER BY snapshot_id ASC, source_section ASC, position ASC, id ASC
            "#
        );
        let mut q = sqlx::query_as::<_, FullLinkRow>(&sql);
        for sid in chunk {
            q = q.bind(sid);
        }
        for lr in q.fetch_all(pool).await? {
            links_by_snap
                .entry(lr.snapshot_id.clone())
                .or_default()
                .push(lr);
        }
    }

    let out = snap_rows
        .into_iter()
        .map(|s| {
            let aid = s.author_id.as_deref().unwrap_or(&s.author_key).to_string();
            let raw_links = links_by_snap.remove(&s.id).unwrap_or_default();
            let links = raw_links
                .into_iter()
                .map(|r| map_link_row(&aid, r))
                .collect();
            map_snapshot_row(s, links)
        })
        .collect();
    Ok(out)
}
