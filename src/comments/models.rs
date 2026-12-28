use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const COMMENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentStatus {
    Pending,
    Fetching,
    Complete,
    Partial,
    Unavailable,
    Disabled,
    Failed,
    Skipped,
}

impl CommentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Fetching => "fetching",
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Unavailable => "unavailable",
            Self::Disabled => "disabled",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    #[allow(dead_code)] // Symmetric DB helper kept alongside `as_str`.
    pub fn from_db(s: &str) -> Self {
        match s {
            "fetching" => Self::Fetching,
            "complete" => Self::Complete,
            "partial" => Self::Partial,
            "unavailable" => Self::Unavailable,
            "disabled" => Self::Disabled,
            "failed" => Self::Failed,
            "skipped" => Self::Skipped,
            _ => Self::Pending,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentErrorKind {
    RateLimited,
    Forbidden,
    Transient,
    Unavailable,
    Disabled,
    Permanent,
}

#[derive(Debug, Clone, Error)]
#[error("{message}")]
pub struct CommentError {
    pub kind: CommentErrorKind,
    pub message: String,
}

impl CommentError {
    pub fn new(kind: CommentErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            CommentErrorKind::RateLimited | CommentErrorKind::Transient
        )
    }
}

#[derive(Debug, Clone)]
pub struct CommentFetchOptions {
    pub page_size: u32,
    pub max_root_pages: u32,
    pub max_reply_pages: u32,
}

impl Default for CommentFetchOptions {
    fn default() -> Self {
        Self {
            page_size: 50,
            max_root_pages: 500,
            max_reply_pages: 100,
        }
    }
}

/// Raw comment representation emitted by a provider before text-only filtering and tree normalization.
#[derive(Debug, Clone)]
pub struct RawComment {
    pub id: String,
    #[allow(dead_code)] // Retained on RawComment for provider provenance and debugging.
    pub video_id: String,
    /// Root parent comment ID for replies (`None` or `"0"` for top-level comments).
    pub parent_id: Option<String>,
    /// Specific reply ID this reply responds to, if nested inside a thread.
    pub reply_to_comment_id: Option<String>,
    pub author_display_name: Option<String>,
    pub author_username: Option<String>,
    pub text: String,
    pub created_at_unix: Option<i64>,
    pub like_count: Option<u64>,
    pub reply_count: Option<u64>,
    pub pinned: bool,
    pub has_media_attachment: bool,
    pub source_index: usize,
}

#[derive(Debug, Clone)]
pub struct CommentFetchResult {
    pub source: String,
    pub status: CommentStatus,
    pub root_comments_complete: bool,
    pub replies_complete: bool,
    pub reported_total: Option<u64>,
    pub pages_retrieved: u32,
    pub root_comments: Vec<RawComment>,
    pub replies: Vec<RawComment>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommentAuthor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchivedComment {
    pub id: String,
    pub parent_comment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to_comment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to_username: Option<String>,
    pub author: CommentAuthor,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub like_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_count: Option<u64>,
    pub pinned: bool,
    #[serde(default)]
    pub children: Vec<ArchivedComment>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommentCompleteness {
    pub root_comments_complete: bool,
    pub replies_complete: bool,
    pub pages_retrieved: u32,
    pub root_comments_retrieved: usize,
    pub replies_retrieved: usize,
    pub text_comments_retained: usize,
    pub media_only_comments_skipped: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reported_total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Versioned JSON file persisted at `comments/<video_id>.json` inside each job & ZIP archive.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VideoCommentsArchive {
    pub schema_version: u32,
    #[allow(dead_code)] // Retained on RawComment for provider provenance and debugging.
    pub video_id: String,
    pub archived_at: String,
    pub source: String,
    pub status: CommentStatus,
    pub completeness: CommentCompleteness,
    pub comments: Vec<ArchivedComment>,
}
