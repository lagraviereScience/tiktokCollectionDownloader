use std::path::Path;

use chrono::Utc;
use tokio_util::sync::CancellationToken;

use crate::comments::filtering::filter_text_only;
use crate::comments::models::{
    CommentCompleteness, CommentErrorKind, CommentFetchOptions, CommentStatus,
    VideoCommentsArchive, COMMENT_SCHEMA_VERSION,
};
use crate::comments::normalization::normalize_comment_tree;
use crate::comments::scheduler::CommentScheduler;
use crate::comments::storage::write_comments_archive_atomic;
use crate::comments::CommentProvider;

#[derive(Debug, Clone)]
pub struct CommentSummary {
    pub status: CommentStatus,
    pub source: String,
    pub relative_path: Option<String>,
    pub root_comments: usize,
    pub replies: usize,
    pub text_retained: usize,
    pub media_skipped: usize,
    pub pages_retrieved: u32,
    #[allow(dead_code)] // Completion flags retained on CommentSummary for callers/diagnostics.
    pub root_comments_complete: bool,
    #[allow(dead_code)] // Completion flags retained on CommentSummary for callers/diagnostics.
    pub replies_complete: bool,
    pub error: Option<String>,
    pub archived_at: String,
}

/// Fetch, filter (text-only), normalize (dedup + reply tree), and atomically persist
/// public comments for a single video.
/// Errors are returned inside `CommentSummary` so comment failures never abort video archiving.
#[allow(clippy::too_many_arguments)] // Direct orchestrator entry point passing explicit dependencies.
pub async fn archive_video_comments(
    provider: &dyn CommentProvider,
    scheduler: &CommentScheduler,
    comments_dir: &Path,
    user_id: &str,
    video_id: &str,
    video_url: &str,
    options: &CommentFetchOptions,
    cancel: &CancellationToken,
) -> CommentSummary {
    let archived_at = Utc::now().to_rfc3339();
    let source = provider.source_name().to_string();

    let fetched = match provider
        .fetch_comments(video_id, video_url, user_id, options, scheduler, cancel)
        .await
    {
        Ok(res) => res,
        Err(err) => {
            let status = match err.kind {
                CommentErrorKind::Disabled => CommentStatus::Disabled,
                CommentErrorKind::Unavailable | CommentErrorKind::Forbidden => {
                    CommentStatus::Unavailable
                }
                CommentErrorKind::RateLimited
                | CommentErrorKind::Transient
                | CommentErrorKind::Permanent => CommentStatus::Failed,
            };
            return CommentSummary {
                status,
                source,
                relative_path: None,
                root_comments: 0,
                replies: 0,
                text_retained: 0,
                media_skipped: 0,
                pages_retrieved: 0,
                root_comments_complete: false,
                replies_complete: false,
                error: Some(err.message),
                archived_at,
            };
        }
    };

    let root_filtered = filter_text_only(fetched.root_comments);
    let reply_filtered = filter_text_only(fetched.replies);
    let media_skipped = root_filtered.media_only_skipped + reply_filtered.media_only_skipped;

    let tree = normalize_comment_tree(root_filtered.kept, reply_filtered.kept);
    let text_retained = tree.root_count + tree.reply_count;

    let archive = VideoCommentsArchive {
        schema_version: COMMENT_SCHEMA_VERSION,
        video_id: video_id.to_string(),
        archived_at: archived_at.clone(),
        source: fetched.source.clone(),
        status: fetched.status,
        completeness: CommentCompleteness {
            root_comments_complete: fetched.root_comments_complete,
            replies_complete: fetched.replies_complete,
            pages_retrieved: fetched.pages_retrieved,
            root_comments_retrieved: tree.root_count,
            replies_retrieved: tree.reply_count,
            text_comments_retained: text_retained,
            media_only_comments_skipped: media_skipped,
            reported_total: fetched.reported_total,
            note: fetched.note.clone(),
        },
        comments: tree.roots,
    };

    match write_comments_archive_atomic(comments_dir, &archive).await {
        Ok((_path, _bytes)) => {
            scheduler.record_video_archived(text_retained, tree.reply_count, media_skipped);
            CommentSummary {
                status: fetched.status,
                source: fetched.source,
                relative_path: Some(format!("comments/{video_id}.json")),
                root_comments: tree.root_count,
                replies: tree.reply_count,
                text_retained,
                media_skipped,
                pages_retrieved: fetched.pages_retrieved,
                root_comments_complete: fetched.root_comments_complete,
                replies_complete: fetched.replies_complete,
                error: fetched.note,
                archived_at,
            }
        }
        Err(e) => CommentSummary {
            status: CommentStatus::Failed,
            source: fetched.source,
            relative_path: None,
            root_comments: 0,
            replies: 0,
            text_retained: 0,
            media_skipped,
            pages_retrieved: fetched.pages_retrieved,
            root_comments_complete: false,
            replies_complete: false,
            error: Some(format!("Failed to write comments file: {e}")),
            archived_at,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::models::{CommentError, CommentFetchResult, RawComment};
    use crate::comments::BoxFuture;

    struct MockProvider {
        fail: bool,
    }

    impl CommentProvider for MockProvider {
        fn source_name(&self) -> &'static str {
            "mock"
        }

        fn fetch_comments<'a>(
            &'a self,
            video_id: &'a str,
            _video_url: &'a str,
            _user_id: &'a str,
            _options: &'a CommentFetchOptions,
            _scheduler: &'a CommentScheduler,
            _cancel: &'a CancellationToken,
        ) -> BoxFuture<'a, Result<CommentFetchResult, CommentError>> {
            let fail = self.fail;
            let vid = video_id.to_string();
            Box::pin(async move {
                if fail {
                    return Err(CommentError::new(
                        CommentErrorKind::Unavailable,
                        "Comments disabled or unavailable",
                    ));
                }
                Ok(CommentFetchResult {
                    source: "mock".to_string(),
                    status: CommentStatus::Complete,
                    root_comments_complete: true,
                    replies_complete: true,
                    reported_total: Some(4),
                    pages_retrieved: 2,
                    root_comments: vec![
                        RawComment {
                            id: "100".to_string(),
                            video_id: vid.clone(),
                            parent_id: None,
                            reply_to_comment_id: None,
                            author_display_name: Some("Alice".to_string()),
                            author_username: Some("alice".to_string()),
                            text: "Hello <script>alert(1)</script> 🔥".to_string(),
                            created_at_unix: Some(1_700_000_000),
                            like_count: Some(10),
                            reply_count: Some(1),
                            pinned: true,
                            has_media_attachment: true,
                            source_index: 0,
                        },
                        RawComment {
                            id: "101".to_string(),
                            video_id: vid.clone(),
                            parent_id: None,
                            reply_to_comment_id: None,
                            author_display_name: Some("Bob".to_string()),
                            author_username: Some("bob".to_string()),
                            text: "   ".to_string(),
                            created_at_unix: Some(1_700_000_001),
                            like_count: Some(0),
                            reply_count: Some(0),
                            pinned: false,
                            has_media_attachment: true,
                            source_index: 1,
                        },
                    ],
                    replies: vec![RawComment {
                        id: "200".to_string(),
                        video_id: vid,
                        parent_id: Some("100".to_string()),
                        reply_to_comment_id: None,
                        author_display_name: Some("Carol".to_string()),
                        author_username: Some("carol".to_string()),
                        text: "Reply text kept!".to_string(),
                        created_at_unix: Some(1_700_000_100),
                        like_count: Some(2),
                        reply_count: Some(0),
                        pinned: false,
                        has_media_attachment: false,
                        source_index: 0,
                    }],
                    note: None,
                })
            })
        }
    }

    #[tokio::test]
    async fn archives_text_only_tree_and_isolates_provider_failures() {
        let tmp = std::env::temp_dir().join(format!("exit-tiktok-cmt-{}", uuid::Uuid::new_v4()));
        let sched = CommentScheduler::new(2, 0, 1, 2, 1);
        let cancel = CancellationToken::new();
        let opts = CommentFetchOptions::default();

        let ok_sum = archive_video_comments(
            &MockProvider { fail: false },
            &sched,
            &tmp,
            "u1",
            "7681775125745700118",
            "https://www.tiktok.com/@u/video/7681775125745700118",
            &opts,
            &cancel,
        )
        .await;
        assert_eq!(ok_sum.status, CommentStatus::Complete);
        assert_eq!(ok_sum.root_comments, 1);
        assert_eq!(ok_sum.replies, 1);
        assert_eq!(ok_sum.text_retained, 2);
        assert_eq!(ok_sum.media_skipped, 1);
        let json_path = tmp.join("7681775125745700118.json");
        assert!(json_path.exists());
        let saved: VideoCommentsArchive =
            serde_json::from_slice(&std::fs::read(&json_path).unwrap()).unwrap();
        assert_eq!(saved.schema_version, COMMENT_SCHEMA_VERSION);
        assert_eq!(saved.comments.len(), 1);
        assert_eq!(saved.comments[0].children.len(), 1);
        assert_eq!(saved.comments[0].text, "Hello <script>alert(1)</script> 🔥");

        let fail_sum = archive_video_comments(
            &MockProvider { fail: true },
            &sched,
            &tmp,
            "u1",
            "7681775125745700119",
            "https://www.tiktok.com/@u/video/7681775125745700119",
            &opts,
            &cancel,
        )
        .await;
        assert_eq!(fail_sum.status, CommentStatus::Unavailable);
        assert!(fail_sum.relative_path.is_none());
        assert!(!tmp.join("7681775125745700119.json").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
