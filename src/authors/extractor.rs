use std::sync::OnceLock;
use std::time::Duration;

use chrono::Utc;
use regex::Regex;
use reqwest::Client;
use serde_json::Value;

use crate::authors::links::collect_author_links;
use crate::authors::ssrf::{build_safe_client, fetch_text_safe_with_policy};
use crate::authors::{
    sanitize_tiktok_handle, sanitize_tiktok_user_id, AuthorExtractionStatus, AuthorProfileSnapshot,
    LinkExtractionStatus,
};

const MAX_PROFILE_HTML_BYTES: usize = 3 * 1024 * 1024;
const AUTHOR_OVERALL_TIMEOUT_SECS: u64 = 35;

fn universal_data_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?is)<script\b[^>]*\bid=["']__UNIVERSAL_DATA_FOR_REHYDRATION__["'][^>]*>(.*?)</script>"#,
        )
        .expect("valid static universal data regex")
    })
}

fn is_tiktok_host(host: &str) -> bool {
    host == "tiktok.com" || host == "www.tiktok.com" || host == "m.tiktok.com"
}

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

#[derive(Debug, Clone)]
pub enum ProfileParseError {
    Unavailable(String),
    Failed(String),
}

/// Parse TikTok's `__UNIVERSAL_DATA_FOR_REHYDRATION__` public profile metadata block.
/// Iterates all matching script tags so empty/decoy blocks do not break parsing.
pub fn parse_tiktok_author_html(html: &str) -> Result<ParsedTikTokProfile, ProfileParseError> {
    let mut found_block = false;
    let mut last_err = "Profile metadata block missing".to_string();

    for caps in universal_data_re().captures_iter(html) {
        let json_text = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        if json_text.is_empty() {
            continue;
        }
        found_block = true;
        let root: Value = match serde_json::from_str(json_text) {
            Ok(v) => v,
            Err(e) => {
                last_err = format!(
                    "Invalid profile metadata JSON ({})",
                    if e.classify().eq(&serde_json::error::Category::Syntax) {
                        "syntax"
                    } else {
                        "parse"
                    }
                );
                continue;
            }
        };

        let Some(detail) = root
            .get("__DEFAULT_SCOPE__")
            .and_then(|v| v.get("webapp.user-detail"))
        else {
            last_err = "Profile user-detail section not present".to_string();
            continue;
        };

        // Accept integer or numeric-string statusCode; treat absent as 0 only if userInfo.user exists.
        let status_code = detail.get("statusCode").and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
        });
        if let Some(code) = status_code {
            if code != 0 {
                return match code {
                    10202 | 10221 => Err(ProfileParseError::Unavailable(
                        "TikTok profile was not found or has been deleted.".to_string(),
                    )),
                    10222 | 10223 => Err(ProfileParseError::Unavailable(
                        "TikTok profile is restricted or private.".to_string(),
                    )),
                    _ => Err(ProfileParseError::Failed(format!(
                        "TikTok returned profile status code {code}."
                    ))),
                };
            }
        }

        let Some(user) = detail.get("userInfo").and_then(|v| v.get("user")) else {
            last_err = "Profile userInfo.user missing".to_string();
            continue;
        };

        let tiktok_user_id = user
            .get("id")
            .and_then(|v| {
                v.as_str()
                    .map(ToString::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .and_then(|s| sanitize_tiktok_user_id(Some(&s)));
        let username = user
            .get("uniqueId")
            .and_then(|v| v.as_str())
            .and_then(|s| sanitize_tiktok_handle(Some(s)));
        let display_name = user
            .get("nickname")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let bio = user
            .get("signature")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let bio_link = user
            .get("bioLink")
            .and_then(|v| {
                v.get("link")
                    .and_then(|l| l.as_str())
                    .or_else(|| v.as_str())
            })
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let verified = user.get("verified").and_then(|v| v.as_bool());
        let is_private = user
            .get("privateAccount")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        return Ok(ParsedTikTokProfile {
            tiktok_user_id,
            username,
            display_name,
            bio,
            bio_link,
            verified,
            is_private,
        });
    }

    if !found_block {
        Err(ProfileParseError::Failed(
            "Profile metadata block missing (rate-limited or page structure changed).".to_string(),
        ))
    } else {
        Err(ProfileParseError::Failed(last_err))
    }
}

/// Retrieve a creator's public TikTok biography and expand any public bio/Linktree links.
/// Always preserves seed identity from `yt-dlp`, strictly validates TikTok handles & redirect hosts,
/// bounds total wall-clock time, retries transient failures once with backoff, and keeps
/// `archived_at` populated ONLY when profile metadata was actually retrieved.
pub async fn fetch_author_profile_snapshot(
    client_opt: Option<&Client>,
    author_key: &str,
    seed_user_id: Option<&str>,
    seed_username: Option<&str>,
    seed_display_name: Option<&str>,
) -> AuthorProfileSnapshot {
    let now = Utc::now().to_rfc3339();
    let clean_uid = sanitize_tiktok_user_id(seed_user_id);
    let clean_username = sanitize_tiktok_handle(seed_username);
    let clean_display = seed_display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let profile_url = clean_username
        .as_deref()
        .map(|u| format!("https://www.tiktok.com/@{u}"));

    let Some(ref url) = profile_url else {
        return AuthorProfileSnapshot {
            author_key: author_key.to_string(),
            tiktok_user_id: clean_uid,
            username: None,
            display_name: clean_display,
            bio: None,
            profile_url: None,
            verified: None,
            is_private: false,
            links: Vec::new(),
            status: AuthorExtractionStatus::Unavailable,
            source: "video_metadata".to_string(),
            error: Some(
                "Author username was unavailable or invalid in video metadata.".to_string(),
            ),
            archived_at: None,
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
                tracing::warn!(error = %e, "could not build safe HTTP client for author fetch");
                return AuthorProfileSnapshot {
                    author_key: author_key.to_string(),
                    tiktok_user_id: clean_uid,
                    username: clean_username,
                    display_name: clean_display,
                    bio: None,
                    profile_url,
                    verified: None,
                    is_private: false,
                    links: Vec::new(),
                    status: AuthorExtractionStatus::Failed,
                    source: "video_metadata".to_string(),
                    error: Some("HTTP client initialization failed.".to_string()),
                    archived_at: None,
                    profile_last_checked_at: now,
                };
            }
        },
    };

    let outcome = tokio::time::timeout(
        Duration::from_secs(AUTHOR_OVERALL_TIMEOUT_SECS),
        fetch_with_single_retry(client, url),
    )
    .await;

    let (http_status, _final_url, html) = match outcome {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => {
            return AuthorProfileSnapshot {
                author_key: author_key.to_string(),
                tiktok_user_id: clean_uid,
                username: clean_username,
                display_name: clean_display,
                bio: None,
                profile_url,
                verified: None,
                is_private: false,
                links: Vec::new(),
                status: AuthorExtractionStatus::Failed,
                source: "video_metadata".to_string(),
                error: Some(e),
                archived_at: None,
                profile_last_checked_at: now,
            };
        }
        Err(_) => {
            return AuthorProfileSnapshot {
                author_key: author_key.to_string(),
                tiktok_user_id: clean_uid,
                username: clean_username,
                display_name: clean_display,
                bio: None,
                profile_url,
                verified: None,
                is_private: false,
                links: Vec::new(),
                status: AuthorExtractionStatus::Failed,
                source: "video_metadata".to_string(),
                error: Some("Profile extraction timed out.".to_string()),
                archived_at: None,
                profile_last_checked_at: now,
            };
        }
    };

    if http_status == 404 || http_status == 410 {
        return AuthorProfileSnapshot {
            author_key: author_key.to_string(),
            tiktok_user_id: clean_uid,
            username: clean_username,
            display_name: clean_display,
            bio: None,
            profile_url,
            verified: None,
            is_private: false,
            links: Vec::new(),
            status: AuthorExtractionStatus::Unavailable,
            source: "video_metadata".to_string(),
            error: Some(format!("TikTok profile returned HTTP {http_status}.")),
            archived_at: None,
            profile_last_checked_at: now,
        };
    }
    if http_status >= 400 {
        return AuthorProfileSnapshot {
            author_key: author_key.to_string(),
            tiktok_user_id: clean_uid,
            username: clean_username,
            display_name: clean_display,
            bio: None,
            profile_url,
            verified: None,
            is_private: false,
            links: Vec::new(),
            status: AuthorExtractionStatus::Failed,
            source: "video_metadata".to_string(),
            error: Some(format!("TikTok profile returned HTTP {http_status}.")),
            archived_at: None,
            profile_last_checked_at: now,
        };
    }

    let parsed = match parse_tiktok_author_html(&html) {
        Ok(p) => p,
        Err(ProfileParseError::Unavailable(msg)) => {
            return AuthorProfileSnapshot {
                author_key: author_key.to_string(),
                tiktok_user_id: clean_uid,
                username: clean_username,
                display_name: clean_display,
                bio: None,
                profile_url,
                verified: None,
                is_private: false,
                links: Vec::new(),
                status: AuthorExtractionStatus::Unavailable,
                source: "video_metadata".to_string(),
                error: Some(msg),
                archived_at: None,
                profile_last_checked_at: now,
            };
        }
        Err(ProfileParseError::Failed(msg)) => {
            return AuthorProfileSnapshot {
                author_key: author_key.to_string(),
                tiktok_user_id: clean_uid,
                username: clean_username,
                display_name: clean_display,
                bio: None,
                profile_url,
                verified: None,
                is_private: false,
                links: Vec::new(),
                status: AuthorExtractionStatus::Failed,
                source: "video_metadata".to_string(),
                error: Some(msg),
                archived_at: None,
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

    let failed_links = links
        .iter()
        .filter(|l| {
            matches!(
                l.status,
                LinkExtractionStatus::Failed | LinkExtractionStatus::Unavailable
            )
        })
        .count();

    let (status, error) = if parsed.is_private {
        (AuthorExtractionStatus::Private, None)
    } else if failed_links > 0 {
        (
            AuthorExtractionStatus::Partial,
            Some(format!(
                "{failed_links} external link page(s) could not be expanded; original URLs preserved."
            )),
        )
    } else {
        (AuthorExtractionStatus::Complete, None)
    };

    AuthorProfileSnapshot {
        author_key: author_key.to_string(),
        tiktok_user_id: parsed.tiktok_user_id.or(clean_uid),
        username: final_username,
        display_name: parsed.display_name.or(clean_display),
        bio: parsed.bio,
        profile_url: final_profile_url,
        verified: parsed.verified,
        is_private: parsed.is_private,
        links,
        status,
        source: "public_profile".to_string(),
        error,
        archived_at: Some(now.clone()),
        profile_last_checked_at: now,
    }
}

async fn fetch_with_single_retry(
    client: &Client,
    url: &str,
) -> Result<(u16, String, String), String> {
    let first =
        fetch_text_safe_with_policy(client, url, MAX_PROFILE_HTML_BYTES, Some(is_tiktok_host))
            .await;
    let should_retry = match &first {
        Ok((code, _, _)) => *code == 429 || *code >= 500,
        Err(e) => e.contains("timed out"),
    };
    if !should_retry {
        return first;
    }
    tokio::time::sleep(Duration::from_millis(800)).await;
    fetch_text_safe_with_policy(client, url, MAX_PROFILE_HTML_BYTES, Some(is_tiktok_host)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_public_tiktok_profile_and_skips_empty_script_blocks() {
        let html = r#"
        <html><body>
        <script data-id="__UNIVERSAL_DATA_FOR_REHYDRATION__">{"decoy":true}</script>
        <SCRIPT ID="__UNIVERSAL_DATA_FOR_REHYDRATION__" type="application/json">   </SCRIPT>
        <script id="__UNIVERSAL_DATA_FOR_REHYDRATION__" type="application/json">
        {"__DEFAULT_SCOPE__":{"webapp.user-detail":{"statusCode":"0","userInfo":{"user":{
          "id":"6906848873604891649",
          "uniqueId":"itsjustcinema",
          "nickname":"It’s Just Cinema",
          "signature":"  Line 1 🎬\nLine 2 https://example.org  ",
          "bioLink":{"link":"https://boxd.it/xkLN","risk":3},
          "verified":true,
          "privateAccount":false
        }}}}}
        </script></body></html>"#;

        let p = parse_tiktok_author_html(html).unwrap();
        assert_eq!(p.tiktok_user_id.as_deref(), Some("6906848873604891649"));
        assert_eq!(p.username.as_deref(), Some("itsjustcinema"));
        assert_eq!(p.display_name.as_deref(), Some("It’s Just Cinema"));
        assert_eq!(
            p.bio.as_deref(),
            Some("Line 1 🎬\nLine 2 https://example.org")
        );
        assert_eq!(p.bio_link.as_deref(), Some("https://boxd.it/xkLN"));
        assert_eq!(p.verified, Some(true));
        assert!(!p.is_private);
    }

    #[test]
    fn classifies_deleted_profile_status_code_as_unavailable() {
        let html = r#"<script id="__UNIVERSAL_DATA_FOR_REHYDRATION__" type="application/json">
        {"__DEFAULT_SCOPE__":{"webapp.user-detail":{"statusCode":10202}}}
        </script>"#;
        assert!(matches!(
            parse_tiktok_author_html(html),
            Err(ProfileParseError::Unavailable(_))
        ));
    }
}
