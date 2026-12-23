use axum::{extract::State, http::HeaderMap, Json};
use axum_extra::extract::CookieJar;
use serde::Deserialize;

use crate::api::AppState;
use crate::auth::{require_user, verify_origin};
use crate::errors::AppError;
use crate::tiktok::discovery::{discover_profile_collections, ProfileDiscoveryResult};

#[derive(Debug, Deserialize)]
pub struct DiscoverRequest {
    pub profile_url: String,
}

pub async fn discover_collections(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(payload): Json<DiscoverRequest>,
) -> Result<Json<ProfileDiscoveryResult>, AppError> {
    let _user = require_user(&state.pool, &jar).await?;
    verify_origin(&headers, state.config.public_origin.as_deref())?;

    let result = discover_profile_collections(&payload.profile_url).await?;
    Ok(Json(result))
}
