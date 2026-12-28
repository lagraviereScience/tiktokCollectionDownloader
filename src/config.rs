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
    pub max_concurrent_discovery: usize,
    pub max_concurrent_downloads: usize,
    pub max_concurrent_downloads_per_origin: usize,
    pub max_concurrent_compression: usize,
    pub min_concurrent_compression: usize,
    pub cpu_high_watermark: f64,
    pub cpu_critical_watermark: f64,
    pub gpu_high_watermark: f64,
    pub gpu_critical_watermark: f64,
    pub resource_monitor_interval_secs: u64,
    pub resource_recovery_interval_secs: u64,
    pub download_start_interval_ms: u64,
    pub download_retry_backoff_base_secs: u64,
    pub download_retry_backoff_max_secs: u64,
    pub download_max_retries: u32,
    pub ytdlp_concurrent_fragments: u32,
    pub max_concurrent_comments: usize,
    pub comment_start_interval_ms: u64,
    pub comment_page_size: u32,
    pub comment_max_root_pages: u32,
    pub comment_max_reply_pages: u32,
    pub comment_retry_backoff_base_secs: u64,
    pub comment_retry_backoff_max_secs: u64,
    pub comment_max_retries: u32,
    pub max_concurrent_authors: usize,
    pub author_start_interval_ms: u64,
    pub enable_gpu_encoding: bool,
    pub session_ttl_days: i64,
    pub retention_cleanup_interval_secs: u64,
    pub max_recent_profiles: usize,
    pub ytdlp_bin: String,
    pub ffmpeg_bin: String,
    pub ffprobe_bin: String,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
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
        let max_concurrent_discovery = parse_clamped_usize("MAX_CONCURRENT_DISCOVERY", 4, 1, 8);
        let max_concurrent_downloads =
            parse_clamped_usize("MAX_CONCURRENT_DOWNLOADS", 10, 1, HARD_MAX_DOWNLOADS);
        let max_concurrent_downloads_per_origin = parse_clamped_usize(
            "MAX_CONCURRENT_DOWNLOADS_PER_ORIGIN",
            6,
            1,
            max_concurrent_downloads,
        );

        let max_concurrent_compression = if std::env::var("COMPRESSION_MAX_CONCURRENCY").is_ok() {
            parse_clamped_usize("COMPRESSION_MAX_CONCURRENCY", 8, 1, HARD_MAX_COMPRESSION)
        } else if std::env::var("MAX_CONCURRENT_COMPRESSION").is_ok() {
            parse_clamped_usize("MAX_CONCURRENT_COMPRESSION", 8, 1, HARD_MAX_COMPRESSION)
        } else {
            parse_clamped_usize("MAX_CONCURRENT_FFMPEG", 8, 1, HARD_MAX_COMPRESSION)
        };
        let min_concurrent_compression = parse_clamped_usize(
            "COMPRESSION_MIN_CONCURRENCY",
            0,
            0,
            max_concurrent_compression,
        );

        let cpu_high_watermark = parse_clamped_f64("CPU_HIGH_WATERMARK", 75.0, 20.0, 99.0);
        let cpu_critical_watermark =
            parse_clamped_f64("CPU_CRITICAL_WATERMARK", 92.0, cpu_high_watermark, 100.0);
        let gpu_high_watermark = parse_clamped_f64("GPU_HIGH_WATERMARK", 80.0, 20.0, 99.0);
        let gpu_critical_watermark =
            parse_clamped_f64("GPU_CRITICAL_WATERMARK", 95.0, gpu_high_watermark, 100.0);
        let resource_monitor_interval_secs =
            parse_clamped_u64("RESOURCE_MONITOR_INTERVAL_SECONDS", 5, 1, 60);
        let resource_recovery_interval_secs =
            parse_clamped_u64("RESOURCE_RECOVERY_INTERVAL_SECONDS", 15, 3, 300);

        let download_start_interval_ms =
            parse_clamped_u64("DOWNLOAD_START_INTERVAL_MS", 150, 0, 10_000);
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
        let max_concurrent_comments = parse_clamped_usize("MAX_CONCURRENT_COMMENTS", 4, 1, 32);
        let comment_start_interval_ms =
            parse_clamped_u64("COMMENT_START_INTERVAL_MS", 250, 0, 10_000);
        let comment_page_size = parse_clamped_u64("COMMENT_PAGE_SIZE", 50, 10, 50) as u32;
        let comment_max_root_pages =
            parse_clamped_u64("COMMENT_MAX_ROOT_PAGES", 500, 1, 5_000) as u32;
        let comment_max_reply_pages =
            parse_clamped_u64("COMMENT_MAX_REPLY_PAGES", 100, 1, 1_000) as u32;
        let comment_retry_backoff_base_secs =
            parse_clamped_u64("COMMENT_RETRY_BACKOFF_BASE_SECONDS", 2, 1, 60);
        let comment_retry_backoff_max_secs = parse_clamped_u64(
            "COMMENT_RETRY_BACKOFF_MAX_SECONDS",
            60,
            comment_retry_backoff_base_secs,
            600,
        );
        let comment_max_retries = parse_clamped_u64("COMMENT_MAX_RETRIES", 3, 0, 6) as u32;
        let max_concurrent_authors = parse_clamped_usize("MAX_CONCURRENT_AUTHORS", 3, 1, 6);
        let author_start_interval_ms = parse_clamped_u64("AUTHOR_START_INTERVAL_MS", 300, 0, 5_000);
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
        let max_recent_profiles = parse_clamped_usize("MAX_RECENT_PROFILES", 20, 1, 100);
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
            max_concurrent_discovery,
            max_concurrent_downloads,
            max_concurrent_downloads_per_origin,
            max_concurrent_compression,
            min_concurrent_compression,
            cpu_high_watermark,
            cpu_critical_watermark,
            gpu_high_watermark,
            gpu_critical_watermark,
            resource_monitor_interval_secs,
            resource_recovery_interval_secs,
            download_start_interval_ms,
            download_retry_backoff_base_secs,
            download_retry_backoff_max_secs,
            download_max_retries,
            ytdlp_concurrent_fragments,
            max_concurrent_comments,
            comment_start_interval_ms,
            comment_page_size,
            comment_max_root_pages,
            comment_max_reply_pages,
            comment_retry_backoff_base_secs,
            comment_retry_backoff_max_secs,
            comment_max_retries,
            max_concurrent_authors,
            author_start_interval_ms,
            enable_gpu_encoding,
            session_ttl_days,
            retention_cleanup_interval_secs,
            max_recent_profiles,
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

pub fn parse_clamped_f64(name: &str, default: f64, min: f64, max: f64) -> f64 {
    match std::env::var(name) {
        Ok(raw) => match raw.trim().parse::<f64>() {
            Ok(val) if val.is_finite() => val.clamp(min, max),
            _ => {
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
        assert_eq!(
            parse_clamped_usize("TEST_CLAMP_DL", 10, 1, HARD_MAX_DOWNLOADS),
            20
        );
        std::env::set_var("TEST_CLAMP_CMP", "32");
        assert_eq!(
            parse_clamped_usize("TEST_CLAMP_CMP", 8, 1, HARD_MAX_COMPRESSION),
            8
        );
        std::env::set_var("TEST_CLAMP_ZERO", "0");
        assert_eq!(
            parse_clamped_usize("TEST_CLAMP_ZERO", 8, 1, HARD_MAX_COMPRESSION),
            1
        );
        std::env::set_var("TEST_CLAMP_BAD", "notanumber");
        assert_eq!(
            parse_clamped_usize("TEST_CLAMP_BAD", 10, 1, HARD_MAX_DOWNLOADS),
            10
        );
        for k in [
            "TEST_CLAMP_DL",
            "TEST_CLAMP_CMP",
            "TEST_CLAMP_ZERO",
            "TEST_CLAMP_BAD",
        ] {
            std::env::remove_var(k);
        }
    }
}
