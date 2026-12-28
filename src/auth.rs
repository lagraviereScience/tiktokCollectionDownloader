use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::http::HeaderMap;
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use chrono::{Duration as ChronoDuration, Utc};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::errors::AppError;

pub const SESSION_COOKIE_NAME: &str = "exit_tiktok_session";
pub const MIN_LOGIN_LEN: usize = 2;
pub const MAX_LOGIN_LEN: usize = 64;
pub const MIN_PASSWORD_LEN: usize = 6;
pub const MAX_PASSWORD_LEN: usize = 255;

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: String,
    pub login: String,
}

pub fn validate_login(login: &str) -> Result<String, AppError> {
    let trimmed = login.trim();
    let len = trimmed.chars().count();
    if !(MIN_LOGIN_LEN..=MAX_LOGIN_LEN).contains(&len) {
        return Err(AppError::BadRequest(format!(
            "Login must be between {MIN_LOGIN_LEN} and {MAX_LOGIN_LEN} characters"
        )));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(AppError::BadRequest(
            "Login cannot contain control characters".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Exact specification: minimum 6 chars, maximum 255 chars, no complexity requirements.
/// Counts Unicode scalar values so frontend (Array.from(s).length) and backend agree.
pub fn validate_password(password: &str) -> Result<(), AppError> {
    let len = password.chars().count();
    if !(MIN_PASSWORD_LEN..=MAX_PASSWORD_LEN).contains(&len) {
        return Err(AppError::BadRequest(format!(
            "Password must be between {MIN_PASSWORD_LEN} and {MAX_PASSWORD_LEN} characters"
        )));
    }
    Ok(())
}

pub fn hash_password(password: &str) -> Result<String, AppError> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::internal(format!("argon2 hash failed: {e}")))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let parsed = match PasswordHash::new(hash) {
        Ok(p) => p,
        Err(_) => return false,
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn hash_session_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub async fn create_session(
    pool: &SqlitePool,
    user_id: &str,
    ttl_days: i64,
) -> Result<String, AppError> {
    let token = generate_session_token();
    let token_hash = hash_session_token(&token);
    let now = Utc::now();
    let expires = now + ChronoDuration::days(ttl_days);

    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)",
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(now.to_rfc3339())
    .bind(expires.to_rfc3339())
    .execute(pool)
    .await?;

    Ok(token)
}

pub async fn delete_session(pool: &SqlitePool, token: &str) -> Result<(), AppError> {
    let token_hash = hash_session_token(token);
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn cleanup_expired_sessions(pool: &SqlitePool) -> Result<(), AppError> {
    let now = Utc::now().to_rfc3339();
    sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

pub fn build_session_cookie(token: String, secure: bool, ttl_days: i64) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, token))
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(time_duration_days(ttl_days))
        .build()
}

pub fn clear_session_cookie(secure: bool) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, ""))
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(time_duration_zero())
        .build()
}

fn time_duration_days(days: i64) -> time::Duration {
    time::Duration::days(days)
}

fn time_duration_zero() -> time::Duration {
    time::Duration::seconds(0)
}

pub async fn require_user(pool: &SqlitePool, jar: &CookieJar) -> Result<AuthUser, AppError> {
    let token = jar
        .get(SESSION_COOKIE_NAME)
        .map(|c| c.value().to_string())
        .filter(|s| !s.is_empty())
        .ok_or(AppError::Unauthorized)?;

    let token_hash = hash_session_token(&token);
    let now = Utc::now().to_rfc3339();

    let row: Option<(String, String)> = sqlx::query_as(
        r#"
        SELECT u.id, u.login
        FROM sessions s
        JOIN users u ON u.id = s.user_id
        WHERE s.token_hash = ? AND s.expires_at > ?
        "#,
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pool)
    .await?;

    match row {
        Some((id, login)) => Ok(AuthUser { id, login }),
        None => Err(AppError::Unauthorized),
    }
}

/// Hardened CSRF origin check for state-changing requests.
/// Rejects malformed/non-UTF-8 `Origin` and `Origin: null`; requires scheme+host+port match
/// against `public_origin` (when configured) or matching host against `Host`.
pub fn verify_origin(headers: &HeaderMap, public_origin: Option<&str>) -> Result<(), AppError> {
    let Some(origin_val) = headers.get("origin") else {
        // Absent Origin occurs on same-origin non-fetch navigations / curl; SameSite=Lax protects cookies.
        return Ok(());
    };
    let origin = origin_val.to_str().map_err(|_| AppError::Forbidden)?.trim();
    if origin.is_empty() || origin.eq_ignore_ascii_case("null") {
        return Err(AppError::Forbidden);
    }
    let origin_norm = origin.trim_end_matches('/');
    let Ok(parsed_origin) = url::Url::parse(origin_norm) else {
        return Err(AppError::Forbidden);
    };
    let origin_scheme = parsed_origin.scheme();
    if !matches!(origin_scheme, "https" | "http") {
        return Err(AppError::Forbidden);
    }
    if let Some(expected) = public_origin {
        let Ok(parsed_exp) = url::Url::parse(expected.trim().trim_end_matches('/')) else {
            return Err(AppError::Forbidden);
        };
        let same_scheme = parsed_origin
            .scheme()
            .eq_ignore_ascii_case(parsed_exp.scheme());
        let same_host = parsed_origin
            .host_str()
            .map(|h| h.eq_ignore_ascii_case(parsed_exp.host_str().unwrap_or("")))
            .unwrap_or(false);
        let same_port = parsed_origin.port_or_known_default() == parsed_exp.port_or_known_default();
        if same_scheme && same_host && same_port {
            return Ok(());
        }
        return Err(AppError::Forbidden);
    }
    let Some(host) = headers.get("host").and_then(|v| v.to_str().ok()) else {
        return Err(AppError::Forbidden);
    };
    let origin_host = match parsed_origin.port() {
        Some(p) => format!("{}:{p}", parsed_origin.host_str().unwrap_or_default()),
        None => parsed_origin.host_str().unwrap_or_default().to_string(),
    };
    if origin_host.eq_ignore_ascii_case(host) {
        return Ok(());
    }
    Err(AppError::Forbidden)
}

/// Simple sliding-window rate limiter for auth endpoints.
#[derive(Clone)]
pub struct RateLimiter {
    buckets: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
    max_requests: usize,
    window: Duration,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window_secs: u64) -> Self {
        Self {
            buckets: Arc::new(Mutex::new(HashMap::new())),
            max_requests,
            window: Duration::from_secs(window_secs),
        }
    }

    pub async fn check(&self, key: &str) -> Result<(), AppError> {
        let now = Instant::now();
        let mut buckets = self.buckets.lock().await;
        // Opportunistic cleanup when map grows large
        if buckets.len() > 2048 {
            buckets.retain(|_, v| v.iter().any(|t| now.duration_since(*t) < self.window));
        }
        let entries = buckets.entry(key.to_string()).or_default();
        entries.retain(|t| now.duration_since(*t) < self.window);
        if entries.len() >= self.max_requests {
            return Err(AppError::RateLimited);
        }
        entries.push(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_length_rules_match_spec() {
        assert!(validate_password("12345").is_err());
        assert!(validate_password("123456").is_ok());
        assert!(validate_password("aaaaaa").is_ok()); // no complexity requirement
        assert!(validate_password("éééééé").is_ok()); // 6 Unicode chars
        assert!(validate_password("ééééé").is_err()); // 5 Unicode chars even though 10 bytes
        assert!(validate_password(&"a".repeat(255)).is_ok());
        assert!(validate_password(&"a".repeat(256)).is_err());
    }

    #[test]
    fn login_validation() {
        assert!(validate_login("a").is_err());
        assert!(validate_login("  mrjay  ").unwrap() == "mrjay");
        assert!(validate_login("bad\nname").is_err());
    }

    #[test]
    fn argon2_roundtrip() {
        let hash = hash_password("hunter2").unwrap();
        assert!(verify_password("hunter2", &hash));
        assert!(!verify_password("wrong!", &hash));
    }
}
