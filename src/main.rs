mod api;
mod archives;
mod auth;
mod authors;
mod comments;
mod config;
mod database;
mod downloads;
mod encoding;
mod errors;
mod linktree;
mod retention;
mod storage;
mod tiktok;

use std::sync::Arc;

use axum::{
    http::{header, HeaderValue},
    routing::{delete, get, post},
    Router,
};
use tower_http::{
    limit::RequestBodyLimitLayer,
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
    trace::TraceLayer,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::api::AppState;
use crate::auth::{cleanup_expired_sessions, RateLimiter};
use crate::config::AppConfig;
use crate::downloads::worker::WorkerHandle;
use crate::storage::Storage;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "exit_tiktok=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = Arc::new(AppConfig::from_env());
    let storage = Storage::new(config.data_dir.clone());
    storage.ensure_base_dirs().await?;

    let pool = database::init_db(&config.db_path()).await?;
    let _ = cleanup_expired_sessions(&pool).await;

    let gpu_caps =
        encoding::ffmpeg::probe_gpu_encoder(&config.ffmpeg_bin, config.enable_gpu_encoding).await;
    tracing::info!(
        nvenc_available = gpu_caps.nvenc_available,
        encoder = ?gpu_caps.encoder_name,
        detail = %gpu_caps.detail,
        "GPU encoder capability probe finished"
    );

    let worker = WorkerHandle::new(pool.clone(), config.clone(), storage.clone(), gpu_caps);
    worker.recover_interrupted_jobs().await;

    // 24-hour artifact retention: run one pass at startup to catch jobs that expired while offline,
    // then schedule periodic background cleanup independent of user sessions.
    let retention_metrics = Arc::new(retention::CleanupMetrics::new());
    let _ =
        retention::run_cleanup_once(&pool, &storage, &retention_metrics, chrono::Utc::now()).await;
    retention::spawn_cleanup_loop(
        pool.clone(),
        storage.clone(),
        retention_metrics.clone(),
        config.retention_cleanup_interval_secs,
    );

    worker.clone().spawn_loop();

    // Periodic expired-session cleanup
    let cleanup_pool = pool.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            interval.tick().await;
            let _ = cleanup_expired_sessions(&cleanup_pool).await;
        }
    });

    let state = AppState {
        pool,
        config: config.clone(),
        storage,
        worker,
        auth_limiter: RateLimiter::new(20, 60),
        import_limiter: RateLimiter::new(30, 60),
    };

    let index_html = config.frontend_dir.join("index.html");
    let static_service =
        ServeDir::new(&config.frontend_dir).not_found_service(ServeFile::new(index_html));

    let import_routes = Router::new()
        .route(
            "/api/linktree/import",
            post(api::linktree::import_linktree_handler),
        )
        .layer(axum::extract::DefaultBodyLimit::max(4 * 1024 * 1024))
        .layer(RequestBodyLimitLayer::new(4 * 1024 * 1024));

    let general_routes = Router::new()
        .route("/api/health", get(api::health::health_check))
        .route("/api/auth/register", post(api::auth::register))
        .route("/api/auth/login", post(api::auth::login))
        .route("/api/auth/logout", post(api::auth::logout))
        .route("/api/auth/me", get(api::auth::me))
        .route("/api/auth/account", delete(api::auth::delete_account))
        .route("/api/discover", post(api::discovery::discover_collections))
        .route(
            "/api/profiles/recent",
            get(api::recent_profiles::get_recent_profiles_handler)
                .post(api::recent_profiles::save_recent_profile_handler)
                .delete(api::recent_profiles::clear_recent_profiles_handler),
        )
        .route(
            "/api/profiles/recent/:id",
            delete(api::recent_profiles::delete_recent_profile_handler),
        )
        .route(
            "/api/linktree/snapshots",
            get(api::linktree::list_linktree_snapshots_handler),
        )
        .route(
            "/api/linktree/metrics",
            get(api::linktree::get_linktree_metrics_handler),
        )
        .route(
            "/api/jobs",
            post(api::jobs::create_job).get(api::jobs::list_jobs),
        )
        .route(
            "/api/jobs/:id",
            get(api::jobs::get_job).delete(api::jobs::delete_job),
        )
        .route("/api/jobs/:id/events", get(api::jobs::job_events))
        .route("/api/jobs/:id/cancel", post(api::jobs::cancel_job))
        .route("/api/jobs/:id/archive", get(api::jobs::download_archive))
        .route("/api/metrics/pipeline", get(api::jobs::pipeline_metrics))
        .fallback_service(static_service)
        .layer(RequestBodyLimitLayer::new(2 * 1024 * 1024));

    let mut app = Router::new()
        .merge(import_routes)
        .merge(general_routes)
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self';",
            ),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("same-origin"),
        ))
        .layer(TraceLayer::new_for_http());

    if config.cookie_secure {
        app = app.layer(SetResponseHeaderLayer::overriding(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        ));
    }

    let app = app.with_state(state);

    let listener = tokio::net::TcpListener::bind(&config.bind_addr).await?;
    tracing::info!("Exit TikTok listening on {}", config.bind_addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received, draining server...");
}
