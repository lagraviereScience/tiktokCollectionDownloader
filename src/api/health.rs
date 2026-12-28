use axum::{extract::State, http::StatusCode, Json};
use serde_json::{json, Value};

use crate::api::AppState;

pub async fn health_check(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    let db_ok = sqlx::query("SELECT 1").execute(&state.pool).await.is_ok();
    let status = if db_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({
            "status": if db_ok { "ok" } else { "degraded" },
            "database": db_ok,
            "service": "exit-tiktok",
            "version": env!("CARGO_PKG_VERSION")
        })),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn crate_version_is_valid_semver() {
        let v = env!("CARGO_PKG_VERSION");
        let core = v.split('-').next().unwrap_or(v);
        let parts: Vec<&str> = core.split('.').collect();
        assert_eq!(parts.len(), 3, "version must have MAJOR.MINOR.PATCH: {v}");
        for part in parts {
            part.parse::<u32>()
                .unwrap_or_else(|_| panic!("invalid semver component '{part}' in {v}"));
        }
    }
}
