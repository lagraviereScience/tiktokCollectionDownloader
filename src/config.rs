use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: String,
    pub data_dir: PathBuf,
    pub frontend_dir: PathBuf,
    pub offline_viewer_dir: PathBuf,
    pub cookie_secure: bool,
    pub public_origin: Option<String>,
    pub max_concurrent_jobs: usize,
    pub max_concurrent_ffmpeg: usize,
    pub session_ttl_days: i64,
    pub retention_cleanup_interval_secs: u64,
    pub ytdlp_bin: String,
    pub ffmpeg_bin: String,
    pub ffprobe_bin: String,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let bind_addr =
            std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
        let data_dir = std::env::var("DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/data"));
        let frontend_dir = std::env::var("FRONTEND_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/app/frontend/dist"));
        let offline_viewer_dir = std::env::var("OFFLINE_VIEWER_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/app/offline-viewer"));
        let cookie_secure = std::env::var("COOKIE_SECURE")
            .map(|v| !matches!(v.to_lowercase().as_str(), "false" | "0" | "no"))
            .unwrap_or(true);
        let public_origin = std::env::var("PUBLIC_ORIGIN")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty());
        let max_concurrent_jobs = std::env::var("MAX_CONCURRENT_JOBS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v >= 1 && *v <= 16)
            .unwrap_or(2);
        let max_concurrent_ffmpeg = std::env::var("MAX_CONCURRENT_FFMPEG")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v >= 1 && *v <= 8)
            .unwrap_or(2);
        let session_ttl_days = std::env::var("SESSION_TTL_DAYS")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| *v >= 1 && *v <= 365)
            .unwrap_or(30);
        let retention_cleanup_interval_secs = std::env::var("RETENTION_CLEANUP_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|v| *v >= 60 && *v <= 3600)
            .unwrap_or(600);
        let ytdlp_bin = std::env::var("YTDLP_BIN").unwrap_or_else(|_| "yt-dlp".to_string());
        let ffmpeg_bin = std::env::var("FFMPEG_BIN").unwrap_or_else(|_| "ffmpeg".to_string());
        let ffprobe_bin = std::env::var("FFPROBE_BIN").unwrap_or_else(|_| "ffprobe".to_string());

        Self {
            bind_addr,
            data_dir,
            frontend_dir,
            offline_viewer_dir,
            cookie_secure,
            public_origin,
            max_concurrent_jobs,
            max_concurrent_ffmpeg,
            session_ttl_days,
            retention_cleanup_interval_secs,
            ytdlp_bin,
            ffmpeg_bin,
            ffprobe_bin,
        }
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("database").join("exit-tiktok.db")
    }
}
