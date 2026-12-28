use regex::Regex;
use reqwest::header::{COOKIE, REFERER, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::errors::AppError;

const DESKTOP_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedProfile {
    pub username: String,
    pub canonical_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredCollection {
    pub collection_id: String,
    pub name: String,
    pub video_count: u64,
    pub is_favorites: bool,
    pub collection_url: String,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileDiscoveryResult {
    pub profile_url: String,
    pub username: String,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
    pub private_account: bool,
    pub open_favorite: bool,
    pub favorites_available: bool,
    pub favorites_note: Option<String>,
    pub collections: Vec<DiscoveredCollection>,
    pub warnings: Vec<String>,
}

/// Strictly validate and normalize a TikTok profile URL.
/// Rejects arbitrary URLs, non-HTTPS/HTTP schemes, credentials, and non-TikTok hosts.
pub fn validate_profile_url(input: &str) -> Result<NormalizedProfile, AppError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest(
            "Please enter a TikTok profile URL".to_string(),
        ));
    }

    // Allow users to enter "@username" directly as a convenience
    let candidate = if trimmed.starts_with('@') && !trimmed.contains('/') && !trimmed.contains(':')
    {
        format!("https://www.tiktok.com/{trimmed}")
    } else if !trimmed.contains("://") && trimmed.to_ascii_lowercase().starts_with("tiktok.com/@") {
        format!("https://www.{trimmed}")
    } else if !trimmed.contains("://")
        && trimmed.to_ascii_lowercase().starts_with("www.tiktok.com/@")
    {
        format!("https://{trimmed}")
    } else {
        trimmed.to_string()
    };

    let parsed = Url::parse(&candidate).map_err(|_| {
        AppError::BadRequest("Invalid URL format. Example: https://www.tiktok.com/@username".into())
    })?;

    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(AppError::BadRequest(
            "Only http/https TikTok profile URLs are allowed".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::BadRequest(
            "URLs with embedded credentials are not allowed".to_string(),
        ));
    }

    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if !matches!(
        host.as_str(),
        "tiktok.com" | "www.tiktok.com" | "m.tiktok.com"
    ) {
        return Err(AppError::BadRequest(
            "Only tiktok.com profile URLs are supported".to_string(),
        ));
    }

    let mut segments = parsed.path().split('/').filter(|s| !s.is_empty());
    let first = segments.next().ok_or_else(|| {
        AppError::BadRequest("Missing @username in TikTok profile URL".to_string())
    })?;

    // Reject video/collection/tag paths as profile URLs
    if !first.starts_with('@') {
        return Err(AppError::BadRequest(
            "Expected a TikTok profile URL such as https://www.tiktok.com/@username".to_string(),
        ));
    }
    if segments.next().is_some() {
        return Err(AppError::BadRequest(
            "Please enter the profile URL itself (https://www.tiktok.com/@username), not a video or sub-page"
                .to_string(),
        ));
    }

    let username = first.trim_start_matches('@').to_string();
    let username_re = Regex::new(r"^[A-Za-z0-9._]{2,24}$").unwrap();
    if !username_re.is_match(&username) {
        return Err(AppError::BadRequest(
            "Invalid TikTok username format".to_string(),
        ));
    }

    Ok(NormalizedProfile {
        canonical_url: format!("https://www.tiktok.com/@{username}"),
        username,
    })
}

pub fn build_collection_url(username: &str, name: &str, collection_id: &str) -> String {
    let encoded_name = urlencoding::encode(name);
    format!("https://www.tiktok.com/@{username}/collection/{encoded_name}-{collection_id}")
}

/// Strictly validate a TikTok collection URL built by or passed back to our API.
pub fn validate_collection_url(url: &str) -> Result<(), AppError> {
    let parsed = Url::parse(url.trim())
        .map_err(|_| AppError::BadRequest("Invalid collection URL".to_string()))?;
    if !matches!(parsed.scheme(), "https") {
        return Err(AppError::BadRequest(
            "Collection URL must use https".to_string(),
        ));
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if !matches!(host.as_str(), "www.tiktok.com" | "tiktok.com") {
        return Err(AppError::BadRequest(
            "Collection URL must be on tiktok.com".to_string(),
        ));
    }
    let segs: Vec<&str> = parsed.path().split('/').filter(|s| !s.is_empty()).collect();
    if segs.len() < 3 || !segs[0].starts_with('@') || segs[1] != "collection" {
        return Err(AppError::BadRequest(
            "Invalid TikTok collection URL path".to_string(),
        ));
    }
    Ok(())
}

/// Strictly validate a TikTok video URL returned by yt-dlp before downloading it.
pub fn validate_video_url(url: &str) -> Result<(), AppError> {
    let parsed = Url::parse(url.trim())
        .map_err(|_| AppError::BadRequest("Invalid video URL".to_string()))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(AppError::BadRequest("Invalid video URL scheme".to_string()));
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if !matches!(
        host.as_str(),
        "www.tiktok.com" | "tiktok.com" | "m.tiktok.com"
    ) {
        return Err(AppError::BadRequest("Unexpected video host".to_string()));
    }
    Ok(())
}

/// Discover publicly accessible Collections for a TikTok profile without requiring login or Chromium.
pub async fn discover_profile_collections(
    input_url: &str,
) -> Result<ProfileDiscoveryResult, AppError> {
    let normalized = validate_profile_url(input_url)?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(AppError::internal)?;

    let resp = client
        .get(&normalized.canonical_url)
        .header(USER_AGENT, DESKTOP_UA)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .map_err(|e| AppError::BadGateway(format!("Failed to reach TikTok: {e}")))?;

    if !resp.status().is_success() {
        return Err(AppError::BadGateway(format!(
            "TikTok returned HTTP {} while loading profile @{}",
            resp.status(),
            normalized.username
        )));
    }

    let cookie_header = resp
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|s| s.split(';').next())
        .collect::<Vec<_>>()
        .join("; ");

    let html = resp
        .text()
        .await
        .map_err(|e| AppError::BadGateway(format!("Failed to read TikTok profile page: {e}")))?;

    let (sec_uid, nickname, avatar_url, private_account, open_favorite) =
        parse_user_detail_from_html(&html, &normalized.username)?;

    let mut warnings = Vec::new();
    let mut collections = Vec::new();

    if private_account {
        warnings.push(
            "This TikTok account is private. Public Collections cannot be discovered without authorization."
                .to_string(),
        );
    }

    // Fetch public Collections via paginated /api/user/collection_list/
    let mut cursor = "0".to_string();
    let mut pages = 0u32;
    let mut seen_ids = std::collections::HashSet::new();

    while pages < 20 {
        pages += 1;
        let api_url = format!(
            "https://www.tiktok.com/api/user/collection_list/?aid=1988&count=30&cursor={}&secUid={}",
            urlencoding::encode(&cursor),
            urlencoding::encode(&sec_uid)
        );
        let mut req = client
            .get(&api_url)
            .header(USER_AGENT, DESKTOP_UA)
            .header(REFERER, &normalized.canonical_url)
            .header("Accept", "application/json");
        if !cookie_header.is_empty() {
            req = req.header(COOKIE, &cookie_header);
        }

        let api_resp = match req.send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                warnings.push(format!(
                    "TikTok returned HTTP {} while listing Collections (page {pages}).",
                    r.status()
                ));
                break;
            }
            Err(e) => {
                warnings.push(format!("Network error while listing Collections: {e}"));
                break;
            }
        };

        let body: Value = match api_resp.json().await {
            Ok(v) => v,
            Err(e) => {
                warnings.push(format!(
                    "Unexpected Collection list response from TikTok: {e}"
                ));
                break;
            }
        };

        let list = body
            .get("collectionList")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        for item in list {
            let cid = match item.get("collectionId").and_then(|v| v.as_str()) {
                Some(s) if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) => s.to_string(),
                _ => continue,
            };
            if !seen_ids.insert(cid.clone()) {
                continue;
            }
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Untitled Collection")
                .trim()
                .to_string();
            let total = item
                .get("total")
                .and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                })
                .unwrap_or(0);
            let cover_url = item
                .get("cover")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            let collection_url = build_collection_url(&normalized.username, &name, &cid);
            collections.push(DiscoveredCollection {
                collection_id: cid,
                name,
                video_count: total,
                is_favorites: false,
                collection_url,
                cover_url,
            });
        }

        let has_more = body
            .get("hasMore")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let next_cursor = body
            .get("cursor")
            .and_then(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .unwrap_or_default();

        if !has_more || next_cursor.is_empty() || next_cursor == cursor {
            break;
        }
        cursor = next_cursor;
    }

    // Order Favorites first (when available), then preserve source order.
    collections.sort_by_key(|c| !c.is_favorites);

    let (favorites_available, favorites_note) = if open_favorite {
        (
            false,
            Some(
                "This profile has public Likes/Favorites enabled, but TikTok does not expose the unauthenticated Favorites list through yt-dlp without login cookies. Public Collections can still be archived."
                    .to_string(),
            ),
        )
    } else {
        (
            false,
            Some(
                "Favorites are not publicly exposed on this TikTok profile (openFavorite is disabled). Make a Collection public on TikTok to archive it."
                    .to_string(),
            ),
        )
    };

    if collections.is_empty() && !private_account {
        warnings.push(
            "No public Collections were found on this profile. Only Collections set to Public on TikTok can be discovered without logging in."
                .to_string(),
        );
    }

    Ok(ProfileDiscoveryResult {
        profile_url: normalized.canonical_url,
        username: normalized.username,
        nickname,
        avatar_url,
        private_account,
        open_favorite,
        favorites_available,
        favorites_note,
        collections,
        warnings,
    })
}

type ParsedUserDetail = (String, Option<String>, Option<String>, bool, bool);

fn parse_user_detail_from_html(html: &str, username: &str) -> Result<ParsedUserDetail, AppError> {
    let re = Regex::new(
        r#"(?s)<script[^>]*id=["']__UNIVERSAL_DATA_FOR_REHYDRATION__["'][^>]*>(.*?)</script>"#,
    )
    .unwrap();
    let captures = re.captures(html).ok_or_else(|| {
        AppError::BadGateway(
            "TikTok did not return profile metadata (page structure may have changed or request was rate-limited)."
                .to_string(),
        )
    })?;

    let json_text = captures.get(1).map(|m| m.as_str()).unwrap_or("");
    let root: Value = serde_json::from_str(json_text).map_err(|_| {
        AppError::BadGateway("Failed to parse TikTok profile metadata JSON".to_string())
    })?;

    let detail = root
        .get("__DEFAULT_SCOPE__")
        .and_then(|v| v.get("webapp.user-detail"))
        .ok_or_else(|| AppError::NotFound(format!("TikTok profile @{username} was not found")))?;

    let status_code = detail
        .get("statusCode")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);
    if status_code != 0 {
        return Err(AppError::NotFound(format!(
            "TikTok profile @{username} could not be accessed (statusCode {status_code})"
        )));
    }

    let user = detail
        .get("userInfo")
        .and_then(|v| v.get("user"))
        .ok_or_else(|| AppError::NotFound(format!("TikTok user @{username} not found")))?;

    let sec_uid = user
        .get("secUid")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::BadGateway("TikTok profile metadata is missing secUid".to_string())
        })?
        .to_string();

    let nickname = user
        .get("nickname")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let avatar_url = user
        .get("avatarLarger")
        .or_else(|| user.get("avatarMedium"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let private_account = user
        .get("privateAccount")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let open_favorite = user
        .get("openFavorite")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    Ok((
        sec_uid,
        nickname,
        avatar_url,
        private_account,
        open_favorite,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_profile_urls() {
        let p = validate_profile_url("https://www.tiktok.com/@mrjay42__").unwrap();
        assert_eq!(p.username, "mrjay42__");
        assert_eq!(p.canonical_url, "https://www.tiktok.com/@mrjay42__");

        let p2 = validate_profile_url("  @mrjay42__  ").unwrap();
        assert_eq!(p2.canonical_url, "https://www.tiktok.com/@mrjay42__");

        let p3 = validate_profile_url("https://tiktok.com/@alice.smith/?lang=en").unwrap();
        assert_eq!(p3.username, "alice.smith");
        assert_eq!(p3.canonical_url, "https://www.tiktok.com/@alice.smith");
    }

    #[test]
    fn rejects_invalid_and_ssrf_urls() {
        assert!(validate_profile_url("https://evil.com/@alice").is_err());
        assert!(validate_profile_url("file:///etc/passwd").is_err());
        assert!(validate_profile_url("http://127.0.0.1:9999/@admin").is_err());
        assert!(validate_profile_url("https://www.tiktok.com/@alice/video/12345").is_err());
        assert!(validate_profile_url("https://user:pass@www.tiktok.com/@alice").is_err());
        assert!(validate_profile_url("https://www.tiktok.com/tag/funny").is_err());
    }

    #[test]
    fn validates_collection_urls() {
        assert!(validate_collection_url(
            "https://www.tiktok.com/@mrjay42__/collection/to%20watch-7095313297293052677"
        )
        .is_ok());
        assert!(validate_collection_url("https://evil.com/@a/collection/b-1").is_err());
        assert!(validate_collection_url("http://www.tiktok.com/@a/collection/b-1").is_err());
        assert!(validate_collection_url("https://www.tiktok.com/@a/video/1").is_err());
    }
}
