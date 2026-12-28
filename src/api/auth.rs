use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use axum_extra::extract::CookieJar;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::AppState;
use crate::auth::{
    build_session_cookie, clear_session_cookie, create_session, delete_session, hash_password,
    require_user, validate_login, validate_password, verify_origin, verify_password,
    SESSION_COOKIE_NAME,
};
use crate::errors::AppError;

#[derive(Debug, Deserialize)]
pub struct AuthPayload {
    pub login: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct UserResponse {
    pub id: String,
    pub login: String,
}

fn rate_limit_key(headers: &HeaderMap, action: &str, login: &str) -> String {
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim())
        .unwrap_or("local");
    format!("{action}:{ip}:{}", login.trim().to_ascii_lowercase())
}

pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(payload): Json<AuthPayload>,
) -> Result<(StatusCode, CookieJar, Json<UserResponse>), AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let rl_key = rate_limit_key(&headers, "register", &payload.login);
    state.auth_limiter.check(&rl_key).await?;

    let login = validate_login(&payload.login)?;
    validate_password(&payload.password)?;

    let existing: Option<(String,)> =
        sqlx::query_as("SELECT id FROM users WHERE login = ? COLLATE NOCASE")
            .bind(&login)
            .fetch_optional(&state.pool)
            .await?;
    if existing.is_some() {
        return Err(AppError::Conflict(
            "An account with that login already exists".to_string(),
        ));
    }

    let password_hash = hash_password(&payload.password)?;
    let user_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    sqlx::query("INSERT INTO users (id, login, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind(&user_id)
        .bind(&login)
        .bind(&password_hash)
        .bind(&now)
        .execute(&state.pool)
        .await?;

    let token = create_session(&state.pool, &user_id, state.config.session_ttl_days).await?;
    let cookie = build_session_cookie(
        token,
        state.config.cookie_secure,
        state.config.session_ttl_days,
    );

    Ok((
        StatusCode::CREATED,
        jar.add(cookie),
        Json(UserResponse { id: user_id, login }),
    ))
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(payload): Json<AuthPayload>,
) -> Result<(CookieJar, Json<UserResponse>), AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let rl_key = rate_limit_key(&headers, "login", &payload.login);
    state.auth_limiter.check(&rl_key).await?;

    let login = payload.login.trim();
    if login.is_empty() || payload.password.is_empty() {
        return Err(AppError::InvalidCredentials);
    }

    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT id, login, password_hash FROM users WHERE login = ? COLLATE NOCASE")
            .bind(login)
            .fetch_optional(&state.pool)
            .await?;

    let Some((user_id, canonical_login, hash)) = row else {
        return Err(AppError::InvalidCredentials);
    };

    if !verify_password(&payload.password, &hash) {
        return Err(AppError::InvalidCredentials);
    }

    let token = create_session(&state.pool, &user_id, state.config.session_ttl_days).await?;
    let cookie = build_session_cookie(
        token,
        state.config.cookie_secure,
        state.config.session_ttl_days,
    );

    Ok((
        jar.add(cookie),
        Json(UserResponse {
            id: user_id,
            login: canonical_login,
        }),
    ))
}

pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    if let Some(cookie) = jar.get(SESSION_COOKIE_NAME) {
        delete_session(&state.pool, cookie.value()).await?;
    }
    Ok((
        jar.add(clear_session_cookie(state.config.cookie_secure)),
        StatusCode::NO_CONTENT,
    ))
}

pub async fn me(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<UserResponse>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    Ok(Json(UserResponse {
        id: user.id,
        login: user.login,
    }))
}

pub async fn delete_account(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let user = require_user(&state.pool, &jar).await?;

    // Cancel any running jobs for this user first
    let active: Vec<(String,)> = sqlx::query_as(
        "SELECT id FROM jobs WHERE user_id = ? AND status IN ('queued','discovering','downloading','encoding','packaging','validating')",
    )
    .bind(&user.id)
    .fetch_all(&state.pool)
    .await?;
    for (jid,) in active {
        state.worker.request_cancel(&jid).await;
    }

    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(&user.id)
        .execute(&state.pool)
        .await?;

    let _ = state.storage.remove_user_dir(&user.id).await;

    Ok((
        jar.add(clear_session_cookie(state.config.cookie_secure)),
        StatusCode::NO_CONTENT,
    ))
}
