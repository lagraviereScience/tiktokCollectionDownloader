use axum::{extract::State, http::HeaderMap, Json};
use axum_extra::extract::CookieJar;
use serde::Deserialize;

use crate::api::recent_profiles::record_recent_profile;
use crate::api::AppState;
use crate::auth::{require_user, verify_origin};
use crate::errors::AppError;
use crate::tiktok::discovery::{
    discover_profile_collections, validate_profile_url, ProfileDiscoveryResult,
};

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
    let user = require_user(&state.pool, &jar).await?;
    verify_origin(&headers, state.config.public_origin.as_deref())?;

    // Validate before reaching TikTok so invalid URLs are never saved or fetched.
    let normalized = validate_profile_url(&payload.profile_url)?;

    match discover_profile_collections(&normalized.canonical_url).await {
        Ok(result) => {
            if let Err(e) = record_recent_profile(
                &state.pool,
                &user.id,
                &result.profile_url,
                result.nickname.as_deref(),
                state.config.max_recent_profiles,
            )
            .await
            {
                tracing::warn!(user_id = %user.id, error = %e, "failed to record recent profile");
            }
            Ok(Json(result))
        }
        Err(AppError::BadGateway(msg)) => {
            // Retain valid submitted profile so user can retry when TikTok is temporarily unavailable.
            if let Err(e) = record_recent_profile(
                &state.pool,
                &user.id,
                &normalized.canonical_url,
                None,
                state.config.max_recent_profiles,
            )
            .await
            {
                tracing::warn!(user_id = %user.id, error = %e, "failed to record recent profile on transient error");
            }
            Err(AppError::BadGateway(msg))
        }
        Err(e) => Err(e),
    }
}
