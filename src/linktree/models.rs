use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Exhaustive extraction outcome categories required for sociological research integrity.
/// Missing or inaccessible values MUST remain distinct from measured zeros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinktreeExtractionStatus {
    Complete,
    Partial,
    NoLinksFound,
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
            "temporarily_unavailable" => Self::TemporarilyUnavailable,
            "access_denied" => Self::AccessDenied,
            "rate_limited" => Self::RateLimited,
            "unsupported_structure" => Self::UnsupportedStructure,
            "invalid_url" => Self::InvalidUrl,
            "network_failure" => Self::NetworkFailure,
            _ => Self::ParseFailure,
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

/// Structured, auditable Linktree profile observation (one snapshot per job/import).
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
    /// "next_data", "hydration_json", "json_ld", "semantic_html", "manual_import", "none"
    pub extraction_method: String,
    pub parser_version: String,
    pub http_status: Option<u16>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_sha256: Option<String>,
    pub completeness: f64,
    pub link_count: usize,
    pub unique_destination_count: usize,
    pub duplicate_link_count: usize,
    pub social_link_count: usize,
    pub warnings: Vec<String>,
    /// Sanitized provenance fragment (profile keys & counts only — no cookies/tokens/sensitive params).
    pub source_fragment_json: Option<String>,
    pub links: Vec<LinktreeLinkRecord>,
}

/// Individual structured link observation extracted from a Linktree profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinktreeLinkRecord {
    pub id: String,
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
    /// Explicit provenance of the classification (e.g., "registry:instagram.com", "social_type:TIKTOK+domain").
    pub category_basis: String,
    pub position: usize,
    pub group_header: Option<String>,
    pub link_type: Option<String>,
    /// "links", "social_links", "pinned_links", "shop_links", "page_links", "json_ld", "semantic_html"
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

/// Longitudinal change summary between two Linktree profile snapshots.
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

/// Stable deterministic hash helper for snapshot IDs, link IDs, and content provenance.
pub fn sha256_hex(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hex::encode(hasher.finalize())
}

pub fn make_link_id(snapshot_id: &str, position: usize, source_section: &str, url: &str) -> String {
    let digest = sha256_hex(format!("{snapshot_id}|{position}|{source_section}|{url}").as_bytes());
    format!("lnk_{}", &digest[..16])
}

pub fn make_snapshot_id(author_key: &str, original_url: &str, extracted_at: &str) -> String {
    let digest = sha256_hex(format!("{author_key}|{original_url}|{extracted_at}").as_bytes());
    format!("lts_{}", &digest[..16])
}

/// Compute a transparent longitudinal diff between an older and newer snapshot.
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
