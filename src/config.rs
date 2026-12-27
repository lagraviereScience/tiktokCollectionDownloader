use std::path::PathBuf;

/// Non-negotiable global ceilings enforced on startup.
pub const HARD_MAX_DOWNLOADS: usize = 20;
pub const HARD_MAX_COMPRESSION: usize = 8;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: String,
    pub data_dir: PathBuf,
    pub frontend_dir: PathBuf,
    pub offline_viewer_dir: PathBuf,
    pub cookie_secure: bool,
    pub public_origin: Option<String>,
    pub max_concurrent_jobs: usize,
    pub max_concurrent_downloads: usize,
    pub max_concurrent_downloads_per_origin: usize,
    pub max_concurrent_compression: usize,
    pub download_start_interval_ms: u64,
    pub download_retry_backoff_base_secs: u64,
    pub download_retry_backoff_max_secs: u64,
    pub download_max_retries: u32,
    pub ytdlp_concurrent_fragments: u32,
    pub enable_gpu_encoding: bool,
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

        let max_concurrent_jobs = parse_clamped_usize("MAX_CONCURRENT_JOBS", 4, 1, 32);
        let max_concurrent_downloads =
            parse_clamped_usize("MAX_CONCURRENT_DOWNLOADS", 6, 1, HARD_MAX_DOWNLOADS);
        let max_concurrent_downloads_per_origin = parse_clamped_usize(
            "MAX_CONCURRENT_DOWNLOADS_PER_ORIGIN",
            4,
            1,
            max_concurrent_downloads,
        );

        // Support MAX_CONCURRENT_COMPRESSION (preferred) with fallback to legacy MAX_CONCURRENT_FFMPEG.
        // Strictly capped at HARD_MAX_COMPRESSION (8).
        let max_concurrent_compression = if std::env::var("MAX_CONCURRENT_COMPRESSION").is_ok() {
            parse_clamped_usize("MAX_CONCURRENT_COMPRESSION", 8, 1, HARD_MAX_COMPRESSION)
        } else {
            parse_clamped_usize("MAX_CONCURRENT_FFMPEG", 8, 1, HARD_MAX_COMPRESSION)
        };

        let download_start_interval_ms =
            parse_clamped_u64("DOWNLOAD_START_INTERVAL_MS", 250, 0, 10_000);
        let download_retry_backoff_base_secs =
            parse_clamped_u64("DOWNLOAD_RETRY_BACKOFF_BASE_SECONDS", 2, 1, 60);
        let download_retry_backoff_max_secs = parse_clamped_u64(
            "DOWNLOAD_RETRY_BACKOFF_MAX_SECONDS",
            60,
            download_retry_backoff_base_secs,
            600,
        );
        let download_max_retries = parse_clamped_u64("DOWNLOAD_MAX_RETRIES", 3, 0, 6) as u32;
        let ytdlp_concurrent_fragments =
            parse_clamped_u64("YTDLP_CONCURRENT_FRAGMENTS", 1, 1, 4) as u32;
        let enable_gpu_encoding = std::env::var("ENABLE_GPU_ENCODING")
            .map(|v| !matches!(v.to_lowercase().as_str(), "false" | "0" | "no"))
            .unwrap_or(true);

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
            max_concurrent_downloads,
            max_concurrent_downloads_per_origin,
            max_concurrent_compression,
            download_start_interval_ms,
            download_retry_backoff_base_secs,
            download_retry_backoff_max_secs,
            download_max_retries,
            ytdlp_concurrent_fragments,
            enable_gpu_encoding,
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

pub fn parse_clamped_usize(name: &str, default: usize, min: usize, max: usize) -> usize {
    match std::env::var(name) {
        Ok(raw) => match raw.trim().parse::<usize>() {
            Ok(val) => {
                if val < min {
                    tracing::warn!("{name}={val} is below minimum {min}; clamping to {min}");
                    min
                } else if val > max {
                    tracing::warn!("{name}={val} exceeds hard ceiling {max}; clamping to {max}");
                    max
                } else {
                    val
                }
            }
            Err(_) => {
                tracing::warn!("invalid {name}='{raw}'; using default {default}");
                default
            }
        },
        Err(_) => default,
    }
}

pub fn parse_clamped_u64(name: &str, default: u64, min: u64, max: u64) -> u64 {
    match std::env::var(name) {
        Ok(raw) => match raw.trim().parse::<u64>() {
            Ok(val) => {
                if val < min {
                    tracing::warn!("{name}={val} is below minimum {min}; clamping to {min}");
                    min
                } else if val > max {
                    tracing::warn!("{name}={val} exceeds hard ceiling {max}; clamping to {max}");
                    max
                } else {
                    val
                }
            }
            Err(_) => {
                tracing::warn!("invalid {name}='{raw}'; using default {default}");
                default
            }
        },
        Err(_) => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_ceilings_are_enforced() {
        std::env::set_var("TEST_CLAMP_DL", "99");
        assert_eq!(parse_clamped_usize("TEST_CLAMP_DL", 6, 1, HARD_MAX_DOWNLOADS), 20);
        std::env::set_var("TEST_CLAMP_CMP", "32");
        assert_eq!(parse_clamped_usize("TEST_CLAMP_CMP", 8, 1, HARD_MAX_COMPRESSION), 8);
        std::env::set_var("TEST_CLAMP_ZERO", "0");
        assert_eq!(parse_clamped_usize("TEST_CLAMP_ZERO", 8, 1, HARD_MAX_COMPRESSION), 1);
        std::env::set_var("TEST_CLAMP_BAD", "notanumber");
        assert_eq!(parse_clamped_usize("TEST_CLAMP_BAD", 6, 1, HARD_MAX_DOWNLOADS), 6);
        for k in ["TEST_CLAMP_DL", "TEST_CLAMP_CMP", "TEST_CLAMP_ZERO", "TEST_CLAMP_BAD"] {
            std::env::remove_var(k);
        }
    }
}
