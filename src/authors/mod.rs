pub mod extractor;
pub mod links;
pub mod ssrf;

use serde::{Deserialize, Serialize};

pub const MAX_HASHTAGS_PER_VIDEO: usize = 100;

/// Extraction lifecycle state for an archived creator profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorExtractionStatus {
    Pending,
    Fetching,
    Complete,
    Partial,
    Private,
    Unavailable,
    Failed,
}

impl AuthorExtractionStatus {
    #[allow(dead_code)] // Public status label helper kept alongside `from_db`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Fetching => "fetching",
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Private => "private",
            Self::Unavailable => "unavailable",
            Self::Failed => "failed",
        }
    }

    #[allow(dead_code)] // Symmetric DB helper kept alongside `as_str`.
    pub fn from_db(s: &str) -> Self {
        match s {
            "fetching" => Self::Fetching,
            "complete" => Self::Complete,
            "partial" => Self::Partial,
            "private" => Self::Private,
            "unavailable" => Self::Unavailable,
            "failed" => Self::Failed,
            _ => Self::Pending,
        }
    }
}

/// Retrieval status of an individual external link or link-aggregator page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkExtractionStatus {
    Available,
    NoLinksFound,
    Partial,
    Unavailable,
    Failed,
    NotApplicable,
}

impl LinkExtractionStatus {
    #[allow(dead_code)] // Public status label helper kept alongside `from_db`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::NoLinksFound => "no_links_found",
            Self::Partial => "partial",
            Self::Unavailable => "unavailable",
            Self::Failed => "failed",
            Self::NotApplicable => "not_applicable",
        }
    }
}

/// Public link preserved inside an author's ReplicatedBio snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorLink {
    pub title: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// "bio", "bio_link", "linktree", "beacons", "biosite", "carrd"
    pub source: String,
    pub status: LinkExtractionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Snapshot of a creator's publicly accessible TikTok profile metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorProfileSnapshot {
    pub author_key: String,
    pub tiktok_user_id: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub bio: Option<String>,
    pub profile_url: Option<String>,
    pub verified: Option<bool>,
    pub is_private: bool,
    pub links: Vec<AuthorLink>,
    pub status: AuthorExtractionStatus,
    pub source: String,
    pub error: Option<String>,
    /// Timestamp when profile metadata was last *successfully* archived (`None` if never succeeded).
    pub archived_at: Option<String>,
    /// Timestamp of the most recent extraction attempt.
    pub profile_last_checked_at: String,
}

/// Strictly validate a TikTok handle before interpolating it into a `https://www.tiktok.com/@...` URL.
pub fn sanitize_tiktok_handle(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().trim_start_matches('@');
    if trimmed.is_empty() || trimmed.len() > 64 || trimmed.contains("..") {
        return None;
    }
    if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Build a canonical numeric TikTok user ID if present and valid.
pub fn sanitize_tiktok_user_id(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if !trimmed.is_empty() && trimmed.len() <= 32 && trimmed.chars().all(|c| c.is_ascii_digit()) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Stable deduplication key for an author inside a single archive/job.
/// Strongly prefers the numeric TikTok user ID; falls back to validated lowercase username.
pub fn compute_author_key(tiktok_user_id: Option<&str>, username: Option<&str>) -> String {
    if let Some(uid) = sanitize_tiktok_user_id(tiktok_user_id) {
        return format!("id:{uid}");
    }
    if let Some(uname) = sanitize_tiktok_handle(username) {
        return format!("handle:{}", uname.to_ascii_lowercase());
    }
    "unknown".to_string()
}

/// Safe per-video author key: ensures unrelated videos with no usable user ID or handle
/// NEVER collide into one shared fake creator record (`unknown:<video_id>`).
pub fn compute_author_key_for_video(
    tiktok_user_id: Option<&str>,
    username: Option<&str>,
    video_id: &str,
) -> String {
    let base = compute_author_key(tiktok_user_id, username);
    if base == "unknown" {
        let vid = video_id.trim();
        if vid.is_empty() {
            "unknown".to_string()
        } else {
            format!("unknown:{vid}")
        }
    } else {
        base
    }
}

/// Returns `true` when an author key represents an unattributed/unknown video creator.
pub fn is_unknown_author_key(key: &str) -> bool {
    key.is_empty() || key == "unknown" || key.starts_with("unknown:") || key == "author-unknown"
}

/// Extract deduplicated Unicode hashtags from caption/description text (capped at `MAX_HASHTAGS_PER_VIDEO`).
pub fn extract_hashtags(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() && out.len() < MAX_HASHTAGS_PER_VIDEO {
        if chars[i] == '#' {
            let prev_ok = i == 0
                || chars[i - 1].is_whitespace()
                || matches!(chars[i - 1], '(' | '[' | '"' | '\'' | '—' | '-' | ',');
            if prev_ok {
                let mut j = i + 1;
                while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
                    j += 1;
                }
                if j > i + 1 {
                    let tag: String = chars[i + 1..j].iter().collect();
                    let lower = tag.to_lowercase();
                    if lower.chars().count() <= 64 && seen.insert(lower) {
                        out.push(tag);
                    }
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn author_key_prefers_stable_numeric_id_and_isolates_unknowns() {
        assert_eq!(
            compute_author_key(Some("6906848873604891649"), Some("itsjustcinema")),
            "id:6906848873604891649"
        );
        assert_eq!(
            compute_author_key(Some("6906848873604891649"), Some("renamed_handle")),
            "id:6906848873604891649"
        );
        assert_eq!(
            compute_author_key(None, Some("@Alice_Dev")),
            "handle:alice_dev"
        );
        assert_eq!(
            compute_author_key(Some("not-a-number"), Some("@")),
            "unknown"
        );
        assert_eq!(compute_author_key(None, Some("   ")), "unknown");
        assert_eq!(compute_author_key(None, Some("bad/handle?x=1")), "unknown");

        // Distinct unidentified videos MUST NOT collapse into one creator
        let k1 = compute_author_key_for_video(None, None, "111");
        let k2 = compute_author_key_for_video(None, None, "222");
        assert_ne!(k1, k2);
        assert!(is_unknown_author_key(&k1));
        assert!(is_unknown_author_key(&k2));
        assert!(is_unknown_author_key("unknown"));
        assert!(is_unknown_author_key("author-unknown"));
        assert!(!is_unknown_author_key("id:123"));
        assert!(!is_unknown_author_key("handle:alice"));
    }

    #[test]
    fn sanitizes_tiktok_handles_strictly() {
        assert_eq!(
            sanitize_tiktok_handle(Some("@alice.dev_1")),
            Some("alice.dev_1".to_string())
        );
        assert_eq!(sanitize_tiktok_handle(Some("alice/evil")), None);
        assert_eq!(sanitize_tiktok_handle(Some("alice?x=1")), None);
        assert_eq!(sanitize_tiktok_handle(Some("alice#frag")), None);
        assert_eq!(sanitize_tiktok_handle(Some("alice..bob")), None);
        assert_eq!(sanitize_tiktok_handle(Some("")), None);
    }

    #[test]
    fn extracts_unicode_hashtags_without_duplicates_or_url_fragments() {
        let tags = extract_hashtags(
            "Amazing #Rust #rust #cinéma #tech_2026 https://example.com/#frag (#AI)",
        );
        assert_eq!(tags, vec!["Rust", "cinéma", "tech_2026", "AI"]);
    }
}
