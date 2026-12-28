use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::authors::ssrf::normalize_host;
use crate::linktree::classifier::generalize_domain_for_pseudonymization;

/// Exhaustive extraction outcome categories required for sociological research integrity.
/// Missing or inaccessible values MUST remain distinct from measured zeros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinktreeExtractionStatus {
    Complete,
    Partial,
    NoLinksFound,
    NotFound,
    TemporarilyUnavailable,
    AccessDenied,
    RateLimited,
    UnsupportedStructure,
    InvalidUrl,
    NetworkFailure,
    ParseFailure,
}

impl LinktreeExtractionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::NoLinksFound => "no_links_found",
            Self::NotFound => "not_found",
            Self::TemporarilyUnavailable => "temporarily_unavailable",
            Self::AccessDenied => "access_denied",
            Self::RateLimited => "rate_limited",
            Self::UnsupportedStructure => "unsupported_structure",
            Self::InvalidUrl => "invalid_url",
            Self::NetworkFailure => "network_failure",
            Self::ParseFailure => "parse_failure",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "complete" => Self::Complete,
            "partial" => Self::Partial,
            "no_links_found" => Self::NoLinksFound,
            "not_found" => Self::NotFound,
            "temporarily_unavailable" => Self::TemporarilyUnavailable,
            "access_denied" => Self::AccessDenied,
            "rate_limited" => Self::RateLimited,
            "unsupported_structure" => Self::UnsupportedStructure,
            "invalid_url" => Self::InvalidUrl,
            "network_failure" => Self::NetworkFailure,
            "parse_failure" => Self::ParseFailure,
            other => {
                tracing::warn!(status = %other, "unknown linktree status in database; treating as unsupported_structure");
                Self::UnsupportedStructure
            }
        }
    }

    /// True ONLY when the profile page was legitimately retrieved and parsed.
    pub fn is_successfully_analyzed(&self) -> bool {
        matches!(self, Self::Complete | Self::Partial | Self::NoLinksFound)
    }
}

/// Confidence level for inferred destination platform classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformConfidence {
    /// Source-declared platform icon/type corroborated by matching destination domain.
    Confirmed,
    /// Exact or subdomain match against the maintained platform domain registry.
    HighConfidenceDomain,
    /// Inferred from URL path, custom subdomain hint, or source label without domain match.
    Heuristic,
    /// No reliable platform match (never silently relabeled as known).
    Unknown,
}

impl PlatformConfidence {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::HighConfidenceDomain => "high_confidence_domain",
            Self::Heuristic => "heuristic",
            Self::Unknown => "unknown",
        }
    }
}

/// Structured, auditable Linktree profile observation (append-only historical snapshot).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinktreeProfileSnapshot {
    pub id: String,
    pub author_id: String,
    pub author_key: String,
    pub original_url: String,
    pub canonical_url: Option<String>,
    pub provider: String,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub bio_description: Option<String>,
    pub is_verified: Option<bool>,
    pub has_page_password: Option<bool>,
    pub has_sensitive_content: Option<bool>,
    pub country: Option<String>,
    pub locale: Option<String>,
    pub vertical: Option<String>,
    pub tier: Option<String>,
    pub linktree_created_at: Option<String>,
    pub linktree_updated_at: Option<String>,
    pub extracted_at: String,
    pub last_successful_at: Option<String>,
    pub status: LinktreeExtractionStatus,
    /// Actual parse strategy used: "next_data", "hydration_json", "json_ld", "semantic_html", "none"
    pub extraction_method: String,
    /// Origin of the document: "live_fetch", "cache", "not_modified_304", "manual_import"
    pub ingest_source: String,
    pub parser_version: String,
    pub classifier_version: String,
    pub strategies_attempted: Vec<String>,
    pub truncated: bool,
    pub http_status: Option<u16>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_sha256: Option<String>,
    pub completeness: f64,
    pub link_count: usize,
    pub unique_destination_count: usize,
    pub duplicate_link_count: usize,
    pub social_link_count: usize,
    /// Structural parse warnings / errors (affect status).
    pub warnings: Vec<String>,
    /// Non-error informational observations (e.g., active Leap Link).
    pub notes: Vec<String>,
    /// Sanitized structural metadata only (NO cookies, tokens, handles, or URLs).
    pub source_fragment_json: Option<String>,
    pub links: Vec<LinktreeLinkRecord>,
}

/// Individual structured link observation extracted from a Linktree profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinktreeLinkRecord {
    pub id: String,
    /// Cross-snapshot stable join key derived from `(source_section, normalized_url)`.
    pub stable_link_key: String,
    pub author_id: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub original_url: String,
    pub normalized_url: String,
    pub original_hostname: String,
    pub registrable_domain: String,
    pub resolved_hostname: Option<String>,
    pub platform: String,
    pub platform_confidence: PlatformConfidence,
    pub category: String,
    /// Exact provenance of classification (e.g., "registry:instagram.com", "source_type:TIKTOK+domain").
    pub category_basis: String,
    pub classifier_version: String,
    /// Display order scoped to `source_section` (1-based).
    pub position: usize,
    pub group_header: Option<String>,
    pub link_type: Option<String>,
    /// "links", "social_links", "pinned_links", "shop_links", "page_links", "leap_link", "json_ld", "semantic_html"
    pub source_section: String,
    pub icon_or_type: Option<String>,
    pub thumbnail_url: Option<String>,
    pub is_active: Option<bool>,
    pub is_locked: Option<bool>,
    pub is_duplicate: bool,
    pub duplicate_of_id: Option<String>,
    /// "valid", "invalid_url", "blocked_ssrf"
    pub validation_status: String,
    pub extracted_at: String,
}

/// Longitudinal change summary between two successfully analyzed snapshots of the SAME URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinktreeSnapshotDiff {
    pub from_snapshot_id: String,
    pub to_snapshot_id: String,
    pub from_extracted_at: String,
    pub to_extracted_at: String,
    pub link_count_delta: i64,
    pub added_urls: Vec<String>,
    pub removed_urls: Vec<String>,
    pub reordered_urls: Vec<(String, usize, usize)>,
    pub changed_titles: Vec<(String, Option<String>, Option<String>)>,
    pub changed_descriptions: Vec<(String, Option<String>, Option<String>)>,
    pub platforms_added: Vec<String>,
    pub platforms_removed: Vec<String>,
}

/// Deterministic SHA-256 hex digest helper.
pub fn sha256_hex(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hex::encode(hasher.finalize())
}

/// Unique intra-snapshot link identifier using monotonic 0-based `ordinal` so duplicate URLs
/// or mixed section positions can never collide or self-reference.
pub fn make_link_id(snapshot_id: &str, ordinal: usize, source_section: &str, url: &str) -> String {
    let digest = sha256_hex(format!("{snapshot_id}|{ordinal}|{source_section}|{url}").as_bytes());
    format!("lnk_{}", &digest[..16])
}

/// Stable cross-snapshot key for tracking the same link across longitudinal observations.
pub fn make_stable_link_key(source_section: &str, normalized_url: &str) -> String {
    let digest = sha256_hex(format!("{source_section}|{normalized_url}").as_bytes());
    format!("lsk_{}", &digest[..16])
}

/// Globally unique snapshot observation identifier (nonce prevents PK collision on identical timestamps/cache hits).
pub fn make_snapshot_id(author_key: &str, original_url: &str, extracted_at: &str) -> String {
    let nonce = uuid::Uuid::new_v4();
    let digest =
        sha256_hex(format!("{author_key}|{original_url}|{extracted_at}|{nonce}").as_bytes());
    format!("lts_{}", &digest[..20])
}

/// Canonical deduplication/cache key for Linktree profile URLs:
/// always `https`, strips `www.` and trailing dot, lowercases path, trims trailing `/`, drops `#fragment`.
pub fn canonicalize_linktree_key(url: &Url) -> String {
    let host = normalize_host(url.host_str().unwrap_or(""));
    let bare = host.strip_prefix("www.").unwrap_or(&host);
    let path = url.path().trim_end_matches('/').to_ascii_lowercase();
    if path.is_empty() {
        format!("https://{bare}/")
    } else {
        format!("https://{bare}{path}")
    }
}

/// Clone and re-key a cached/304 snapshot into a brand-new distinct historical observation
/// so SQLite inserts never collide via PK reuse across jobs, users, or authors.
pub fn rekey_snapshot(
    mut snap: LinktreeProfileSnapshot,
    author_id: &str,
    author_key: &str,
    extracted_at: &str,
    http_status_override: Option<u16>,
    ingest_source: &str,
) -> LinktreeProfileSnapshot {
    let new_sid = make_snapshot_id(author_key, &snap.original_url, extracted_at);
    let mut id_map: HashMap<String, String> = HashMap::with_capacity(snap.links.len());

    for (ordinal, l) in snap.links.iter_mut().enumerate() {
        let old_id = l.id.clone();
        let new_id = make_link_id(&new_sid, ordinal, &l.source_section, &l.normalized_url);
        id_map.insert(old_id, new_id.clone());
        l.id = new_id;
        l.author_id = author_id.to_string();
        l.extracted_at = extracted_at.to_string();
    }
    for l in &mut snap.links {
        if let Some(ref old_dup) = l.duplicate_of_id {
            l.duplicate_of_id = id_map.get(old_dup).cloned();
        }
    }

    snap.id = new_sid;
    snap.author_id = author_id.to_string();
    snap.author_key = author_key.to_string();
    snap.extracted_at = extracted_at.to_string();
    snap.ingest_source = ingest_source.to_string();
    if let Some(st) = http_status_override {
        snap.http_status = Some(st);
    }
    snap
}

/// Strict allowlist pseudonymized JSON representation (omits ALL direct identifiers,
/// handles, raw URLs, free-text fields, `author_key`, `content_sha256`, and identifying subdomains).
pub fn pseudonymize_snapshot(snap: &LinktreeProfileSnapshot) -> serde_json::Value {
    let links: Vec<serde_json::Value> = snap
        .links
        .iter()
        .map(|l| {
            let safe_dom =
                generalize_domain_for_pseudonymization(&l.registrable_domain, &l.platform);
            serde_json::json!({
                "id": l.id,
                "stable_link_key": l.stable_link_key,
                "author_id": l.author_id,
                "position": l.position,
                "source_section": l.source_section,
                "link_type": l.link_type,
                "platform": l.platform,
                "platform_confidence": l.platform_confidence,
                "category": l.category,
                "category_basis": l.category_basis,
                "classifier_version": l.classifier_version,
                "registrable_domain_generalized": safe_dom,
                "has_title": l.title.is_some(),
                "has_description": l.description.is_some(),
                "has_group_header": l.group_header.is_some(),
                "has_thumbnail": l.thumbnail_url.is_some(),
                "is_active": l.is_active,
                "is_locked": l.is_locked,
                "is_duplicate": l.is_duplicate,
                "duplicate_of_id": l.duplicate_of_id,
                "validation_status": l.validation_status,
                "extracted_at": l.extracted_at,
            })
        })
        .collect();

    serde_json::json!({
        "id": snap.id,
        "author_id": snap.author_id,
        "provider": snap.provider,
        "is_verified": snap.is_verified,
        "has_page_password": snap.has_page_password,
        "has_sensitive_content": snap.has_sensitive_content,
        "country": snap.country,
        "locale": snap.locale,
        "vertical": snap.vertical,
        "tier": snap.tier,
        "linktree_created_at": snap.linktree_created_at,
        "linktree_updated_at": snap.linktree_updated_at,
        "extracted_at": snap.extracted_at,
        "last_successful_at": snap.last_successful_at,
        "status": snap.status,
        "extraction_method": snap.extraction_method,
        "ingest_source": snap.ingest_source,
        "parser_version": snap.parser_version,
        "classifier_version": snap.classifier_version,
        "strategies_attempted": snap.strategies_attempted,
        "truncated": snap.truncated,
        "http_status": snap.http_status,
        "completeness": snap.completeness,
        "link_count": snap.link_count,
        "unique_destination_count": snap.unique_destination_count,
        "duplicate_link_count": snap.duplicate_link_count,
        "social_link_count": snap.social_link_count,
        "warning_count": snap.warnings.len(),
        "note_count": snap.notes.len(),
        "links": links,
    })
}

/// Pseudonymize a longitudinal snapshot diff (counts & platform changes only — no raw URLs/titles).
pub fn pseudonymize_diff(diff: &LinktreeSnapshotDiff) -> serde_json::Value {
    serde_json::json!({
        "from_snapshot_id": diff.from_snapshot_id,
        "to_snapshot_id": diff.to_snapshot_id,
        "from_extracted_at": diff.from_extracted_at,
        "to_extracted_at": diff.to_extracted_at,
        "link_count_delta": diff.link_count_delta,
        "added_count": diff.added_urls.len(),
        "removed_count": diff.removed_urls.len(),
        "reordered_count": diff.reordered_urls.len(),
        "changed_title_count": diff.changed_titles.len(),
        "changed_description_count": diff.changed_descriptions.len(),
        "platforms_added": diff.platforms_added,
        "platforms_removed": diff.platforms_removed,
    })
}

/// Compute a transparent longitudinal diff between two successfully analyzed snapshots.
pub fn compute_snapshot_diff(
    prev: &LinktreeProfileSnapshot,
    curr: &LinktreeProfileSnapshot,
) -> LinktreeSnapshotDiff {
    let prev_map: BTreeMap<&str, &LinktreeLinkRecord> = prev
        .links
        .iter()
        .filter(|l| !l.is_duplicate)
        .map(|l| (l.normalized_url.as_str(), l))
        .collect();
    let curr_map: BTreeMap<&str, &LinktreeLinkRecord> = curr
        .links
        .iter()
        .filter(|l| !l.is_duplicate)
        .map(|l| (l.normalized_url.as_str(), l))
        .collect();

    let added_urls: Vec<String> = curr_map
        .keys()
        .filter(|u| !prev_map.contains_key(*u))
        .map(|u| (*u).to_string())
        .collect();
    let removed_urls: Vec<String> = prev_map
        .keys()
        .filter(|u| !curr_map.contains_key(*u))
        .map(|u| (*u).to_string())
        .collect();

    let mut reordered_urls = Vec::new();
    let mut changed_titles = Vec::new();
    let mut changed_descriptions = Vec::new();
    for (u, c) in &curr_map {
        if let Some(p) = prev_map.get(u) {
            if p.position != c.position {
                reordered_urls.push(((*u).to_string(), p.position, c.position));
            }
            if p.title != c.title {
                changed_titles.push(((*u).to_string(), p.title.clone(), c.title.clone()));
            }
            if p.description != c.description {
                changed_descriptions.push((
                    (*u).to_string(),
                    p.description.clone(),
                    c.description.clone(),
                ));
            }
        }
    }

    let prev_platforms: HashSet<&str> = prev
        .links
        .iter()
        .filter(|l| l.platform != "unknown")
        .map(|l| l.platform.as_str())
        .collect();
    let curr_platforms: HashSet<&str> = curr
        .links
        .iter()
        .filter(|l| l.platform != "unknown")
        .map(|l| l.platform.as_str())
        .collect();

    let mut platforms_added: Vec<String> = curr_platforms
        .difference(&prev_platforms)
        .map(|s| (*s).to_string())
        .collect();
    platforms_added.sort();
    let mut platforms_removed: Vec<String> = prev_platforms
        .difference(&curr_platforms)
        .map(|s| (*s).to_string())
        .collect();
    platforms_removed.sort();

    LinktreeSnapshotDiff {
        from_snapshot_id: prev.id.clone(),
        to_snapshot_id: curr.id.clone(),
        from_extracted_at: prev.extracted_at.clone(),
        to_extracted_at: curr.extracted_at.clone(),
        link_count_delta: curr.link_count as i64 - prev.link_count as i64,
        added_urls,
        removed_urls,
        reordered_urls,
        changed_titles,
        changed_descriptions,
        platforms_added,
        platforms_removed,
    }
}
