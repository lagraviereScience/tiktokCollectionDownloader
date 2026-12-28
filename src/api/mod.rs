pub mod auth;
pub mod discovery;
pub mod health;
pub mod jobs;
pub mod linktree;
pub mod recent_profiles;

use std::sync::Arc;

use sqlx::SqlitePool;

use crate::auth::RateLimiter;
use crate::config::AppConfig;
use crate::downloads::worker::WorkerHandle;
use crate::storage::Storage;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub config: Arc<AppConfig>,
    pub storage: Storage,
    pub worker: WorkerHandle,
    pub auth_limiter: RateLimiter,
    pub import_limiter: RateLimiter,
}
