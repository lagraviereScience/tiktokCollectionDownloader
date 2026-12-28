use chrono::Utc;
use regex::Regex;
use reqwest::Client;
use serde_json::Value;

use crate::authors::links::collect_author_links;
use crate::authors::ssrf::{build_safe_client, fetch_text_safe, MAX_HTML_RESPONSE_BYTES};
use crate::authors::{AuthorExtractionStatus, AuthorProfileSnapshot};

const MAX_PROFILE_HTML_BYTES: usize = 3 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ParsedTikTokProfile {
    pub tiktok_user_id: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub bio: Option<String>,
    pub bio_link: Option<String>,
    pub verified: Option<bool>,
    pub is_private: bool,
}

/// Parse TikTok's `__UNIVERSAL_DATA_FOR_REHYDRATION__` public profile metadata block.
pub fn parse_tiktok_author_html(html: &str) -> Result<ParsedTikTokProfile, String> {
    let re = Regex::new(
        r#"(?s)<script[^>]*id=["']__UNIVERSAL_DATA_FOR_REHYDRATION__["'][^>]*>(.*?)</script>"#,
    )
    .unwrap();
    let caps = re
        .captures(html)
        .ok_or_else(|| "Profile metadata block missing (rate-limited or page structure changed)".to_string())?;
    let json_text = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let root: Value = serde_json::from_str(json_text)
        .map_err(|_| "Invalid profile metadata JSON".to_string())?;

    let detail = root
        .get("__DEFAULT_SCOPE__")
        .and_then(|v| v.get("webapp.user-detail"))
        .ok_or_else(|| "Profile user-detail section not present".to_string())?;

    let status_code = detail.get("statusCode").and_then(|v| v.as_i64()).unwrap_or(-1);
    if status_code != 0 {
        return Err(format!("TikTok returned profile statusCode {status_code}"));
    }

    let user = detail
        .get("userInfo")
        .and_then(|v| v.get("user"))
        .ok_or_else(|| "Profile userInfo.user missing".to_string())?;

    let tiktok_user_id = user
        .get("id")
        .and_then(|v| v.as_str().map(ToString::to_string).or_else(|| v.as_u64().map(|n| n.to_string())))
        .filter(|s| !s.is_empty());
    let username = user
        .get("uniqueId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let display_name = user
        .get("nickname")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let bio = user
        .get("signature")
        .and_then(|v| v.as_str())
        .map(|s| s.trim_end().to_string())
        .filter(|s| !s.is_empty());
    let bio_link = user
        .get("bioLink")
        .and_then(|v| v.get("link"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let verified = user.get("verified").and_then(|v| v.as_bool());
    let is_private = user.get("privateAccount").and_then(|v| v.as_bool()).unwrap_or(false);

    Ok(ParsedTikTokProfile {
        tiktok_user_id,
        username,
        display_name,
        bio,
        bio_link,
        verified,
        is_private,
    })
}

/// Retrieve a creator's public TikTok biography and expand any public bio/Linktree links.
/// Always preserves seed identity from `yt-dlp` even if the profile page fails or is private.
pub async fn fetch_author_profile_snapshot(
    client_opt: Option<&Client>,
    author_key: &str,
    seed_user_id: Option<&str>,
    seed_username: Option<&str>,
    seed_display_name: Option<&str>,
) -> AuthorProfileSnapshot {
    let now = Utc::now().to_rfc3339();
    let clean_username = seed_username
        .map(|s| s.trim().trim_start_matches('@').to_string())
        .filter(|s| !s.is_empty());
    let profile_url = clean_username
        .as_deref()
        .map(|u| format!("https://www.tiktok.com/@{u}"));

    let Some(ref url) = profile_url else {
        return AuthorProfileSnapshot {
            author_key: author_key.to_string(),
            tiktok_user_id: seed_user_id.map(ToString::to_string),
            username: None,
            display_name: seed_display_name.map(ToString::to_string),
            bio: None,
            profile_url: None,
            verified: None,
            is_private: false,
            links: Vec::new(),
            status: AuthorExtractionStatus::Unavailable,
            source: "video_metadata".to_string(),
            error: Some("Author username was unavailable in video metadata.".to_string()),
            archived_at: now.clone(),
            profile_last_checked_at: now,
        };
    };

    let owned_client;
    let client = match client_opt {
        Some(c) => c,
        None => match build_safe_client() {
            Ok(c) => {
                owned_client = c;
                &owned_client
            }
            Err(e) => {
                return AuthorProfileSnapshot {
                    author_key: author_key.to_string(),
                    tiktok_user_id: seed_user_id.map(ToString::to_string),
                    username: clean_username,
                    display_name: seed_display_name.map(ToString::to_string),
                    bio: None,
                    profile_url,
                    verified: None,
                    is_private: false,
                    links: Vec::new(),
                    status: AuthorExtractionStatus::Failed,
                    source: "video_metadata".to_string(),
                    error: Some(e),
                    archived_at: now.clone(),
                    profile_last_checked_at: now,
                };
            }
        },
    };

    let fetched = fetch_text_safe(client, url, MAX_PROFILE_HTML_BYTES.max(MAX_HTML_RESPONSE_BYTES)).await;
    let (http_status, _final_url, html) = match fetched {
        Ok(res) => res,
        Err(e) => {
            return AuthorProfileSnapshot {
                author_key: author_key.to_string(),
                tiktok_user_id: seed_user_id.map(ToString::to_string),
                username: clean_username,
                display_name: seed_display_name.map(ToString::to_string),
                bio: None,
                profile_url,
                verified: None,
                is_private: false,
                links: Vec::new(),
                status: AuthorExtractionStatus::Failed,
                source: "video_metadata".to_string(),
                error: Some(e),
                archived_at: now.clone(),
                profile_last_checked_at: now,
            };
        }
    };

    if http_status == 404 {
        return AuthorProfileSnapshot {
            author_key: author_key.to_string(),
            tiktok_user_id: seed_user_id.map(ToString::to_string),
            username: clean_username,
            display_name: seed_display_name.map(ToString::to_string),
            bio: None,
            profile_url,
            verified: None,
            is_private: false,
            links: Vec::new(),
            status: AuthorExtractionStatus::Unavailable,
            source: "video_metadata".to_string(),
            error: Some("TikTok profile returned HTTP 404.".to_string()),
            archived_at: now.clone(),
            profile_last_checked_at: now,
        };
    }
    if http_status >= 400 {
        return AuthorProfileSnapshot {
            author_key: author_key.to_string(),
            tiktok_user_id: seed_user_id.map(ToString::to_string),
            username: clean_username,
            display_name: seed_display_name.map(ToString::to_string),
            bio: None,
            profile_url,
            verified: None,
            is_private: false,
            links: Vec::new(),
            status: AuthorExtractionStatus::Failed,
            source: "video_metadata".to_string(),
            error: Some(format!("TikTok profile returned HTTP {http_status}.")),
            archived_at: now.clone(),
            profile_last_checked_at: now,
        };
    }

    let parsed = match parse_tiktok_author_html(&html) {
        Ok(p) => p,
        Err(e) => {
            return AuthorProfileSnapshot {
                author_key: author_key.to_string(),
                tiktok_user_id: seed_user_id.map(ToString::to_string),
                username: clean_username,
                display_name: seed_display_name.map(ToString::to_string),
                bio: None,
                profile_url,
                verified: None,
                is_private: false,
                links: Vec::new(),
                status: AuthorExtractionStatus::Partial,
                source: "video_metadata".to_string(),
                error: Some(e),
                archived_at: now.clone(),
                profile_last_checked_at: now,
            };
        }
    };

    let final_username = parsed.username.or(clean_username);
    let final_profile_url = final_username
        .as_deref()
        .map(|u| format!("https://www.tiktok.com/@{u}"))
        .or(profile_url);

    let links = if parsed.is_private {
        Vec::new()
    } else {
        collect_author_links(client, parsed.bio.as_deref(), parsed.bio_link.as_deref()).await
    };

    let any_link_failed = links.iter().any(|l| {
        matches!(
            l.status,
            crate::authors::LinkExtractionStatus::Failed | crate::authors::LinkExtractionStatus::Unavailable
        )
    });

    let status = if parsed.is_private {
        AuthorExtractionStatus::Private
    } else if any_link_failed {
        AuthorExtractionStatus::Partial
    } else {
        AuthorExtractionStatus::Complete
    };

    AuthorProfileSnapshot {
        author_key: author_key.to_string(),
        tiktok_user_id: parsed.tiktok_user_id.or_else(|| seed_user_id.map(ToString::to_string)),
        username: final_username,
        display_name: parsed.display_name.or_else(|| seed_display_name.map(ToString::to_string)),
        bio: parsed.bio,
        profile_url: final_profile_url,
        verified: parsed.verified,
        is_private: parsed.is_private,
        links,
        status,
        source: "public_profile".to_string(),
        error: None,
        archived_at: now.clone(),
        profile_last_checked_at: now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_public_tiktok_profile_with_multiline_bio_and_biolink() {
        let html = r#"
        <html><body><script id="__UNIVERSAL_DATA_FOR_REHYDRATION__" type="application/json">
        {"__DEFAULT_SCOPE__":{"webapp.user-detail":{"statusCode":0,"userInfo":{"user":{
          "id":"6906848873604891649",
          "uniqueId":"itsjustcinema",
          "nickname":"It’s Just Cinema",
          "signature":"Line 1 🎬\nLine 2 https://example.org",
          "bioLink":{"link":"https://boxd.it/xkLN","risk":3},
          "verified":true,
          "privateAccount":false
        }}}}}
        </script></body></html>"#;

        let p = parse_tiktok_author_html(html).unwrap();
        assert_eq!(p.tiktok_user_id.as_deref(), Some("6906848873604891649"));
        assert_eq!(p.username.as_deref(), Some("itsjustcinema"));
        assert_eq!(p.display_name.as_deref(), Some("It’s Just Cinema"));
        assert_eq!(p.bio.as_deref(), Some("Line 1 🎬\nLine 2 https://example.org"));
        assert_eq!(p.bio_link.as_deref(), Some("https://boxd.it/xkLN"));
        assert_eq!(p.verified, Some(true));
        assert!(!p.is_private);
    }
}
