use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use axum_extra::extract::CookieJar;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::api::AppState;
use crate::auth::{require_user, verify_origin};
use crate::errors::AppError;
use crate::tiktok::discovery::validate_profile_url;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct RecentProfileDto {
    pub id: String,
    pub profile_url: String,
    pub username: String,
    pub display_name: Option<String>,
    pub created_at: String,
    pub last_used_at: String,
}

#[derive(Debug, Serialize)]
pub struct RecentProfilesResponse {
    pub profiles: Vec<RecentProfileDto>,
}

#[derive(Debug, Deserialize)]
pub struct SaveRecentProfileRequest {
    pub profile_url: String,
    pub display_name: Option<String>,
}

pub async fn list_recent_profiles(
    pool: &SqlitePool,
    user_id: &str,
    max_profiles: usize,
) -> Result<Vec<RecentProfileDto>, AppError> {
    let limit = max_profiles.max(1) as i64;
    let rows: Vec<RecentProfileDto> = sqlx::query_as(
        r#"
        SELECT id, profile_url, username, display_name, created_at, last_used_at
        FROM user_recent_profiles
        WHERE user_id = ?
        ORDER BY last_used_at DESC, rowid DESC
        LIMIT ?
        "#,
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn record_recent_profile(
    pool: &SqlitePool,
    user_id: &str,
    raw_url: &str,
    display_name: Option<&str>,
    max_profiles: usize,
) -> Result<RecentProfileDto, AppError> {
    let normalized = validate_profile_url(raw_url)?;
    let now = Utc::now().to_rfc3339();
    let clean_display = display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(120).collect::<String>());
    let new_id = Uuid::new_v4().to_string();

    sqlx::query(
        r#"
        INSERT INTO user_recent_profiles (
            id, user_id, profile_url, username, display_name, created_at, last_used_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(user_id, profile_url) DO UPDATE SET
            username = excluded.username,
            display_name = COALESCE(excluded.display_name, user_recent_profiles.display_name),
            last_used_at = excluded.last_used_at
        "#,
    )
    .bind(&new_id)
    .bind(user_id)
    .bind(&normalized.canonical_url)
    .bind(&normalized.username)
    .bind(&clean_display)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    // Prune older entries strictly for this user beyond max_profiles
    let keep = max_profiles.max(1) as i64;
    sqlx::query(
        r#"
        DELETE FROM user_recent_profiles
        WHERE user_id = ?
          AND id NOT IN (
              SELECT id FROM user_recent_profiles
              WHERE user_id = ?
              ORDER BY last_used_at DESC, rowid DESC
              LIMIT ?
          )
        "#,
    )
    .bind(user_id)
    .bind(user_id)
    .bind(keep)
    .execute(pool)
    .await?;

    let row: RecentProfileDto = sqlx::query_as(
        r#"
        SELECT id, profile_url, username, display_name, created_at, last_used_at
        FROM user_recent_profiles
        WHERE user_id = ? AND profile_url = ?
        "#,
    )
    .bind(user_id)
    .bind(&normalized.canonical_url)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

pub async fn get_recent_profiles_handler(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<RecentProfilesResponse>, AppError> {
    let user = require_user(&state.pool, &jar).await?;
    let profiles =
        list_recent_profiles(&state.pool, &user.id, state.config.max_recent_profiles).await?;
    Ok(Json(RecentProfilesResponse { profiles }))
}

pub async fn save_recent_profile_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(payload): Json<SaveRecentProfileRequest>,
) -> Result<Json<RecentProfileDto>, AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let user = require_user(&state.pool, &jar).await?;
    let saved = record_recent_profile(
        &state.pool,
        &user.id,
        &payload.profile_url,
        payload.display_name.as_deref(),
        state.config.max_recent_profiles,
    )
    .await?;
    Ok(Json(saved))
}

pub async fn delete_recent_profile_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let user = require_user(&state.pool, &jar).await?;
    let res = sqlx::query("DELETE FROM user_recent_profiles WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(
            "Saved profile suggestion not found".to_string(),
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn clear_recent_profiles_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<StatusCode, AppError> {
    verify_origin(&headers, state.config.public_origin.as_deref())?;
    let user = require_user(&state.pool, &jar).await?;
    sqlx::query("DELETE FROM user_recent_profiles WHERE user_id = ?")
        .bind(&user.id)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::init_db;

    async fn setup_test_db() -> (std::path::PathBuf, SqlitePool) {
        let dir = std::env::temp_dir().join(format!("exit-tiktok-profiles-{}", Uuid::new_v4()));
        let db_path = dir.join("exit-tiktok.db");
        let pool = init_db(&db_path).await.unwrap();
        let now = Utc::now().to_rfc3339();
        for (uid, login) in [("u1", "alice"), ("u2", "bob")] {
            sqlx::query(
                "INSERT INTO users (id, login, password_hash, created_at) VALUES (?, ?, 'hash', ?)",
            )
            .bind(uid)
            .bind(login)
            .bind(&now)
            .execute(&pool)
            .await
            .unwrap();
        }
        (dir, pool)
    }

    #[tokio::test]
    async fn new_user_has_empty_history_and_valid_profiles_deduplicate_and_reorder() {
        let (dir, pool) = setup_test_db().await;

        assert!(list_recent_profiles(&pool, "u1", 20)
            .await
            .unwrap()
            .is_empty());

        let p1 = record_recent_profile(
            &pool,
            "u1",
            "https://www.tiktok.com/@mrjay42__/?lang=en&is_from_webapp=1#top",
            Some("Mr Jay"),
            20,
        )
        .await
        .unwrap();
        assert_eq!(p1.profile_url, "https://www.tiktok.com/@mrjay42__");
        assert_eq!(p1.username, "mrjay42__");
        assert_eq!(p1.display_name.as_deref(), Some("Mr Jay"));

        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        record_recent_profile(&pool, "u1", "https://tiktok.com/@second_account/", None, 20)
            .await
            .unwrap();

        let list = list_recent_profiles(&pool, "u1", 20).await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].username, "second_account");
        assert_eq!(list[1].username, "mrjay42__");

        // Reusing normalized equivalent moves it back to top without duplicating or erasing display_name
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        let reused =
            record_recent_profile(&pool, "u1", "https://m.tiktok.com/@mrjay42__/", None, 20)
                .await
                .unwrap();
        assert_eq!(reused.id, p1.id);
        assert_eq!(reused.display_name.as_deref(), Some("Mr Jay"));

        let list2 = list_recent_profiles(&pool, "u1", 20).await.unwrap();
        assert_eq!(list2.len(), 2);
        assert_eq!(list2[0].username, "mrjay42__");
        assert_eq!(list2[1].username, "second_account");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn rejects_invalid_and_non_profile_urls() {
        let (dir, pool) = setup_test_db().await;

        assert!(
            record_recent_profile(&pool, "u1", "https://evil.com/@alice", None, 20)
                .await
                .is_err()
        );
        assert!(record_recent_profile(
            &pool,
            "u1",
            "https://www.tiktok.com/@alice/video/123",
            None,
            20
        )
        .await
        .is_err());
        assert!(record_recent_profile(
            &pool,
            "u1",
            "https://www.tiktok.com/@alice/collection/test-1",
            None,
            20
        )
        .await
        .is_err());
        assert!(record_recent_profile(&pool, "u1", "not a url", None, 20)
            .await
            .is_err());
        assert!(
            record_recent_profile(&pool, "u1", "file:///etc/passwd", None, 20)
                .await
                .is_err()
        );
        assert!(list_recent_profiles(&pool, "u1", 20)
            .await
            .unwrap()
            .is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn isolates_users_prunes_limit_and_cascades_on_account_delete() {
        let (dir, pool) = setup_test_db().await;

        let u1_p = record_recent_profile(&pool, "u1", "@alice_one", None, 2)
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        record_recent_profile(&pool, "u1", "@alice_two", None, 2)
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        record_recent_profile(&pool, "u1", "@alice_three", None, 2)
            .await
            .unwrap();

        let u1_list = list_recent_profiles(&pool, "u1", 20).await.unwrap();
        assert_eq!(u1_list.len(), 2);
        assert_eq!(u1_list[0].username, "alice_three");
        assert_eq!(u1_list[1].username, "alice_two");

        // Bob cannot see or delete Alice's saved profiles
        record_recent_profile(&pool, "u2", "@bob_only", None, 20)
            .await
            .unwrap();
        let u2_list = list_recent_profiles(&pool, "u2", 20).await.unwrap();
        assert_eq!(u2_list.len(), 1);
        assert_eq!(u2_list[0].username, "bob_only");

        let del = sqlx::query("DELETE FROM user_recent_profiles WHERE id = ? AND user_id = ?")
            .bind(&u1_list[0].id)
            .bind("u2")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(del.rows_affected(), 0);
        assert_eq!(
            list_recent_profiles(&pool, "u1", 20).await.unwrap().len(),
            2
        );

        // Removing one entry works strictly for owner
        let _ = u1_p;
        let del_own = sqlx::query("DELETE FROM user_recent_profiles WHERE id = ? AND user_id = ?")
            .bind(&u1_list[0].id)
            .bind("u1")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(del_own.rows_affected(), 1);
        assert_eq!(
            list_recent_profiles(&pool, "u1", 20).await.unwrap().len(),
            1
        );

        // Clearing u1 history leaves u2 untouched
        sqlx::query("DELETE FROM user_recent_profiles WHERE user_id = ?")
            .bind("u1")
            .execute(&pool)
            .await
            .unwrap();
        assert!(list_recent_profiles(&pool, "u1", 20)
            .await
            .unwrap()
            .is_empty());
        assert_eq!(
            list_recent_profiles(&pool, "u2", 20).await.unwrap().len(),
            1
        );

        // Deleting account cascades profile history
        sqlx::query("DELETE FROM users WHERE id = ?")
            .bind("u2")
            .execute(&pool)
            .await
            .unwrap();
        assert!(list_recent_profiles(&pool, "u2", 20)
            .await
            .unwrap()
            .is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
