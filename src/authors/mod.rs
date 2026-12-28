pub mod extractor;
pub mod links;
pub mod ssrf;

use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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
    pub archived_at: String,
    pub profile_last_checked_at: String,
}

/// Stable deduplication key for an author inside a single archive/job.
/// Strongly prefers the numeric TikTok user ID; falls back to normalized username.
pub fn compute_author_key(tiktok_user_id: Option<&str>, username: Option<&str>) -> String {
    if let Some(uid) = tiktok_user_id.map(str::trim).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())) {
        return format!("id:{uid}");
    }
    if let Some(uname) = username.map(|s| s.trim().trim_start_matches('@').to_ascii_lowercase()).filter(|s| !s.is_empty()) {
        return format!("handle:{uname}");
    }
    "unknown".to_string()
}

/// Extract deduplicated Unicode hashtags from caption/description text (lowercased key, preserving display).
pub fn extract_hashtags(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' {
            // Avoid matching URL fragments or mid-word '#'
            let prev_ok = i == 0 || chars[i - 1].is_whitespace() || matches!(chars[i - 1], '(' | '[' | '"' | '\'' | '—' | '-' | ',');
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
    fn author_key_prefers_stable_numeric_id() {
        assert_eq!(compute_author_key(Some("6906848873604891649"), Some("itsjustcinema")), "id:6906848873604891649");
        assert_eq!(compute_author_key(Some("6906848873604891649"), Some("renamed_handle")), "id:6906848873604891649");
        assert_eq!(compute_author_key(None, Some("@Alice_Dev")), "handle:alice_dev");
        assert_eq!(compute_author_key(None, None), "unknown");
    }

    #[test]
    fn extracts_unicode_hashtags_without_duplicates_or_url_fragments() {
        let tags = extract_hashtags("Amazing #Rust #rust #cinéma #tech_2026 https://example.com/#frag (#AI)");
        assert_eq!(tags, vec!["Rust", "cinéma", "tech_2026", "AI"]);
    }
}
