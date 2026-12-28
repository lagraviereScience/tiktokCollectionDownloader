use std::collections::HashSet;
use std::time::Duration;

use reqwest::header::{ACCEPT, REFERER, USER_AGENT};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::comments::models::{
    CommentError, CommentErrorKind, CommentFetchOptions, CommentFetchResult, CommentStatus,
    RawComment,
};
use crate::comments::pagination::{
    decide_next_page, parse_cursor, parse_has_more, NextPageDecision,
};
use crate::comments::scheduler::CommentScheduler;
use crate::comments::{BoxFuture, CommentProvider};

const DESKTOP_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Extracts publicly accessible comments and replies from TikTok's ordinary public web endpoints
/// (`/api/comment/list/` and `/api/comment/list/reply/`).
///
/// Strict public-access boundary:
/// - No user TikTok password or personal cookies.
/// - No CAPTCHA circumvention, proxy rotation, or auth bypass.
/// - Uses only an ordinary unauthenticated HTTP client with bounded retries and HTTP 429 cooldowns.
#[derive(Debug, Default, Clone)]
pub struct PublicWebCommentProvider;

impl PublicWebCommentProvider {
    pub fn new() -> Self {
        Self
    }

    fn build_client() -> Result<reqwest::Client, CommentError> {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::limited(5))
            .cookie_store(true)
            .build()
            .map_err(|e| {
                CommentError::new(
                    CommentErrorKind::Permanent,
                    format!("HTTP client init failed: {e}"),
                )
            })
    }

    async fn get_json_with_retry(
        client: &reqwest::Client,
        url: &str,
        referer: &str,
        user_id: &str,
        scheduler: &CommentScheduler,
        cancel: &CancellationToken,
    ) -> Result<Value, CommentError> {
        let max_retries = scheduler.max_retries();
        let mut last_err: Option<CommentError> = None;

        for attempt in 0..=max_retries {
            if cancel.is_cancelled() {
                return Err(CommentError::new(CommentErrorKind::Permanent, "Cancelled"));
            }

            let Some(permit) = scheduler.acquire(user_id, cancel).await else {
                return Err(CommentError::new(CommentErrorKind::Permanent, "Cancelled"));
            };

            let req = client
                .get(url)
                .header(USER_AGENT, DESKTOP_UA)
                .header(REFERER, referer)
                .header(ACCEPT, "application/json");

            let resp_res = tokio::select! {
                r = req.send() => r,
                _ = cancel.cancelled() => {
                    drop(permit);
                    return Err(CommentError::new(CommentErrorKind::Permanent, "Cancelled"));
                }
            };

            let parsed_res = match resp_res {
                Ok(resp) => {
                    let status = resp.status();
                    if status.as_u16() == 429 {
                        Err(CommentError::new(
                            CommentErrorKind::RateLimited,
                            "TikTok returned HTTP 429 while fetching comments",
                        ))
                    } else if status.as_u16() == 403 {
                        Err(CommentError::new(
                            CommentErrorKind::Forbidden,
                            "TikTok returned HTTP 403 (public access restricted)",
                        ))
                    } else if status.as_u16() == 404 {
                        Err(CommentError::new(
                            CommentErrorKind::Unavailable,
                            "Comments endpoint returned HTTP 404",
                        ))
                    } else if status.is_server_error() {
                        Err(CommentError::new(
                            CommentErrorKind::Transient,
                            format!("TikTok returned HTTP {}", status.as_u16()),
                        ))
                    } else if !status.is_success() {
                        Err(CommentError::new(
                            CommentErrorKind::Permanent,
                            format!("TikTok returned HTTP {}", status.as_u16()),
                        ))
                    } else {
                        match resp.text().await {
                            Ok(text) if text.trim().is_empty() => Err(CommentError::new(
                                CommentErrorKind::Transient,
                                "TikTok returned an empty comment response",
                            )),
                            Ok(text) => serde_json::from_str::<Value>(&text).map_err(|_| {
                                CommentError::new(
                                    CommentErrorKind::Transient,
                                    "Unexpected non-JSON comment response from TikTok",
                                )
                            }),
                            Err(e) => Err(CommentError::new(
                                CommentErrorKind::Transient,
                                format!("Failed reading comment response: {e}"),
                            )),
                        }
                    }
                }
                Err(e) => Err(CommentError::new(
                    CommentErrorKind::Transient,
                    format!("Network error fetching comments: {e}"),
                )),
            };

            drop(permit);

            match parsed_res {
                Ok(json) => {
                    if let Some(sc) = json.get("status_code").and_then(|v| v.as_i64()) {
                        if sc != 0 {
                            let msg = json
                                .get("status_msg")
                                .and_then(|v| v.as_str())
                                .unwrap_or("non-zero status_code")
                                .to_string();
                            let kind =
                                if sc == 10000 || msg.to_ascii_lowercase().contains("disable") {
                                    CommentErrorKind::Disabled
                                } else {
                                    CommentErrorKind::Unavailable
                                };
                            return Err(CommentError::new(
                                kind,
                                format!("TikTok comment status_code {sc}: {msg}"),
                            ));
                        }
                    }
                    scheduler.record_request_success().await;
                    return Ok(json);
                }
                Err(err) => {
                    scheduler.record_request_error(&err).await;
                    let can_retry = err.is_retryable() && attempt < max_retries;
                    last_err = Some(err.clone());
                    if !can_retry {
                        break;
                    }
                    scheduler.record_retry();
                    let delay =
                        scheduler.backoff_delay(attempt, err.kind == CommentErrorKind::RateLimited);
                    tokio::select! {
                        _ = tokio::time::sleep(delay) => {}
                        _ = cancel.cancelled() => {
                            return Err(CommentError::new(CommentErrorKind::Permanent, "Cancelled"));
                        }
                    }
                }
            }
        }

        scheduler.record_request_failure();
        Err(last_err.unwrap_or_else(|| {
            CommentError::new(CommentErrorKind::Permanent, "Comment fetch failed")
        }))
    }

    pub fn parse_raw_comment(
        item: &Value,
        video_id: &str,
        source_index: usize,
    ) -> Option<RawComment> {
        let id = item
            .get("cid")
            .and_then(|v| {
                v.as_str()
                    .map(ToString::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .filter(|s| !s.is_empty())?;

        // Preserve exact text string (Unicode, emoji, newlines, mentions, hashtags, URLs as text).
        let text = item
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let parent_id = item
            .get("reply_id")
            .and_then(|v| {
                v.as_str()
                    .map(ToString::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .filter(|s| !s.is_empty() && s != "0");

        let reply_to_comment_id = item
            .get("reply_to_reply_id")
            .and_then(|v| {
                v.as_str()
                    .map(ToString::to_string)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .filter(|s| !s.is_empty() && s != "0");

        let user = item.get("user");
        let author_display_name = user
            .and_then(|u| u.get("nickname"))
            .and_then(|v| v.as_str())
            .map(ToString::to_string);
        let author_username = user
            .and_then(|u| u.get("unique_id"))
            .and_then(|v| v.as_str())
            .map(ToString::to_string);

        let created_at_unix = item.get("create_time").and_then(|v| v.as_i64());
        let like_count = item.get("digg_count").and_then(|v| v.as_u64());
        let reply_count = item.get("reply_comment_total").and_then(|v| v.as_u64());
        let pinned = item
            .get("author_pin")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || item
                .get("stick_position")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                > 0;

        let has_image = item
            .get("image_list")
            .and_then(|v| v.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false);
        let has_sticker = item.get("sticker").is_some_and(|v| !v.is_null())
            || item.get("sticker_id").is_some_and(|v| !v.is_null());

        Some(RawComment {
            id,
            video_id: video_id.to_string(),
            parent_id,
            reply_to_comment_id,
            author_display_name,
            author_username,
            text,
            created_at_unix,
            like_count,
            reply_count,
            pinned,
            has_media_attachment: has_image || has_sticker,
            source_index,
        })
    }
}

impl CommentProvider for PublicWebCommentProvider {
    fn source_name(&self) -> &'static str {
        "public_web"
    }

    fn fetch_comments<'a>(
        &'a self,
        video_id: &'a str,
        video_url: &'a str,
        user_id: &'a str,
        options: &'a CommentFetchOptions,
        scheduler: &'a CommentScheduler,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<CommentFetchResult, CommentError>> {
        Box::pin(async move {
            if !video_id.chars().all(|c| c.is_ascii_digit()) || video_id.is_empty() {
                return Err(CommentError::new(
                    CommentErrorKind::Permanent,
                    "Invalid TikTok video ID",
                ));
            }
            crate::tiktok::discovery::validate_video_url(video_url).map_err(|_| {
                CommentError::new(CommentErrorKind::Permanent, "Invalid TikTok video URL")
            })?;

            let client = Self::build_client()?;
            let page_size = options.page_size.clamp(10, 50);

            let mut root_comments = Vec::new();
            let mut seen_root_ids = HashSet::new();
            let mut seen_root_cursors = HashSet::new();
            seen_root_cursors.insert(0i64);

            let mut cursor = 0i64;
            let mut pages_retrieved = 0u32;
            let mut reported_total: Option<u64> = None;
            let mut root_complete = false;
            let mut note: Option<String> = None;

            // 1. Paginate root-level comments
            loop {
                let api_url = format!(
                    "https://www.tiktok.com/api/comment/list/?aid=1988&aweme_id={video_id}&count={page_size}&cursor={cursor}"
                );
                let body = match Self::get_json_with_retry(
                    &client, &api_url, video_url, user_id, scheduler, cancel,
                )
                .await
                {
                    Ok(v) => v,
                    Err(e) => {
                        if pages_retrieved == 0 {
                            return Err(e);
                        }
                        note = Some(format!("Stopped root comment pagination: {}", e.message));
                        break;
                    }
                };

                pages_retrieved += 1;
                if reported_total.is_none() {
                    reported_total = body.get("total").and_then(|v| v.as_u64());
                }

                let arr = body
                    .get("comments")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let page_item_count = arr.len();
                for item in &arr {
                    let idx = root_comments.len();
                    if let Some(rc) = Self::parse_raw_comment(item, video_id, idx) {
                        if seen_root_ids.insert(rc.id.clone()) {
                            root_comments.push(rc);
                        }
                    }
                }

                let has_more = parse_has_more(&body);
                let next_cur = parse_cursor(&body);
                match decide_next_page(
                    cursor,
                    next_cur,
                    has_more,
                    page_item_count,
                    pages_retrieved,
                    options.max_root_pages,
                    &mut seen_root_cursors,
                ) {
                    NextPageDecision::Continue(next) => {
                        cursor = next;
                    }
                    NextPageDecision::Complete => {
                        root_complete = true;
                        break;
                    }
                    NextPageDecision::StoppedAtCap => {
                        note = Some(format!(
                            "Reached configured root comment page limit ({} pages).",
                            options.max_root_pages
                        ));
                        break;
                    }
                    NextPageDecision::StoppedRepeatedCursor => {
                        note = Some("Pagination stopped because TikTok repeated or omitted the next cursor.".to_string());
                        break;
                    }
                }
            }

            // 2. Paginate replies for every root comment that reports replies > 0
            let reply_parents: Vec<(String, u64)> = root_comments
                .iter()
                .filter_map(|c| {
                    let cnt = c.reply_count.unwrap_or(0);
                    if cnt > 0 {
                        Some((c.id.clone(), cnt))
                    } else {
                        None
                    }
                })
                .collect();

            let mut replies = Vec::new();
            let mut seen_reply_ids = HashSet::new();
            let mut replies_complete = true;

            for (parent_cid, _expected) in reply_parents {
                if cancel.is_cancelled() {
                    replies_complete = false;
                    note = Some("Cancelled while fetching comment replies.".to_string());
                    break;
                }
                let mut r_cursor = 0i64;
                let mut r_pages = 0u32;
                let mut seen_r_cursors = HashSet::new();
                seen_r_cursors.insert(0i64);

                loop {
                    let r_url = format!(
                        "https://www.tiktok.com/api/comment/list/reply/?aid=1988&item_id={video_id}&comment_id={parent_cid}&count={page_size}&cursor={r_cursor}"
                    );
                    let body = match Self::get_json_with_retry(
                        &client, &r_url, video_url, user_id, scheduler, cancel,
                    )
                    .await
                    {
                        Ok(v) => v,
                        Err(e) => {
                            replies_complete = false;
                            if note.is_none() {
                                note = Some(format!(
                                    "Some replies could not be retrieved: {}",
                                    e.message
                                ));
                            }
                            break;
                        }
                    };

                    pages_retrieved += 1;
                    r_pages += 1;
                    let arr = body
                        .get("comments")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let page_item_count = arr.len();

                    for item in &arr {
                        let idx = replies.len();
                        if let Some(mut rc) = Self::parse_raw_comment(item, video_id, idx) {
                            if rc.parent_id.is_none() {
                                rc.parent_id = Some(parent_cid.clone());
                            }
                            if seen_reply_ids.insert(rc.id.clone()) {
                                replies.push(rc);
                            }
                        }
                    }

                    let has_more = parse_has_more(&body);
                    let next_cur = parse_cursor(&body);
                    match decide_next_page(
                        r_cursor,
                        next_cur,
                        has_more,
                        page_item_count,
                        r_pages,
                        options.max_reply_pages,
                        &mut seen_r_cursors,
                    ) {
                        NextPageDecision::Continue(next) => {
                            r_cursor = next;
                        }
                        NextPageDecision::Complete => {
                            break;
                        }
                        NextPageDecision::StoppedAtCap => {
                            replies_complete = false;
                            if note.is_none() {
                                note = Some(format!(
                                    "Reached configured reply page limit ({} pages) on at least one thread.",
                                    options.max_reply_pages
                                ));
                            }
                            break;
                        }
                        NextPageDecision::StoppedRepeatedCursor => {
                            replies_complete = false;
                            if note.is_none() {
                                note = Some(
                                    "Reply pagination stopped due to a repeated cursor."
                                        .to_string(),
                                );
                            }
                            break;
                        }
                    }
                }
            }

            let status = if root_complete && replies_complete {
                CommentStatus::Complete
            } else {
                CommentStatus::Partial
            };

            Ok(CommentFetchResult {
                source: self.source_name().to_string(),
                status,
                root_comments_complete: root_complete,
                replies_complete,
                reported_total,
                pages_retrieved,
                root_comments,
                replies,
                note,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_comment_and_strips_media_urls() {
        let item = json!({
            "cid": "7723427255255581462",
            "text": "Nice video!\nCheck this out 🔥",
            "create_time": 1798250641,
            "digg_count": 42,
            "reply_comment_total": 3,
            "author_pin": false,
            "stick_position": 1,
            "reply_id": "0",
            "reply_to_reply_id": "0",
            "image_list": [{"origin_url": {"url_list": ["https://example.com/secret.jpg"]}}],
            "user": {
                "nickname": "Joe Average",
                "unique_id": "joe.average.dude",
                "avatar_thumb": {"url_list": ["https://example.com/avatar.jpg"]}
            }
        });
        let rc = PublicWebCommentProvider::parse_raw_comment(&item, "123", 0).unwrap();
        assert_eq!(rc.id, "7723427255255581462");
        assert_eq!(rc.text, "Nice video!\nCheck this out 🔥");
        assert!(rc.pinned);
        assert!(rc.has_media_attachment);
        assert!(rc.parent_id.is_none());
        assert_eq!(rc.author_username.as_deref(), Some("joe.average.dude"));
    }
}
