pub mod filtering;
pub mod models;
pub mod normalization;
pub mod pagination;
pub mod public_web;
pub mod scheduler;
pub mod service;
pub mod storage;

use std::future::Future;
use std::pin::Pin;

use tokio_util::sync::CancellationToken;

pub use models::{CommentError, CommentFetchOptions, CommentFetchResult, CommentStatus};
pub use public_web::PublicWebCommentProvider;
pub use scheduler::{CommentMetricsSnapshot, CommentScheduler};
pub use service::archive_video_comments;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Modular provider trait for fetching publicly accessible comments for a single TikTok video.
/// Keeps extraction decoupled from video downloading so providers can be replaced cleanly.
pub trait CommentProvider: Send + Sync {
    fn source_name(&self) -> &'static str;

    fn fetch_comments<'a>(
        &'a self,
        video_id: &'a str,
        video_url: &'a str,
        user_id: &'a str,
        options: &'a CommentFetchOptions,
        scheduler: &'a CommentScheduler,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<CommentFetchResult, CommentError>>;
}
