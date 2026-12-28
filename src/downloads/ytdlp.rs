use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;

use crate::tiktok::discovery::{validate_collection_url, validate_video_url};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionVideoEntry {
    pub video_id: String,
    pub source_url: String,
    pub title: String,
    pub description: Option<String>,
    pub uploader: Option<String>,
    pub uploader_id: Option<String>,
    pub display_name: Option<String>,
    pub published_at: Option<String>,
    pub published_at_precision: Option<String>,
    pub hashtags: Vec<String>,
    pub duration_secs: Option<f64>,
    pub position: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadErrorKind {
    RateLimited, // HTTP 429
    Forbidden,   // HTTP 403
    Transient,   // 5xx, timeout, reset, DNS, temp network failure
    Permanent,   // Deleted, private, unavailable, invalid URL
}

#[derive(Debug, Clone)]
pub struct DownloadError {
    pub kind: DownloadErrorKind,
    pub message: String,
}

impl DownloadError {
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            DownloadErrorKind::RateLimited
                | DownloadErrorKind::Forbidden
                | DownloadErrorKind::Transient
        )
    }
}

pub fn classify_ytdlp_error(stderr: &str) -> DownloadError {
    let msg = stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Download failed")
        .trim()
        .to_string();
    let lower = stderr.to_ascii_lowercase();

    let kind = if lower.contains("video not available")
        || lower.contains("private video")
        || lower.contains("this video is private")
        || lower.contains("deleted")
        || lower.contains("has been removed")
        || lower.contains("status code 10204")
        || lower.contains("unsupported url")
        || lower.contains("no video formats found")
        || lower.contains("invalid video")
        || lower.contains("unexpected video host")
    {
        DownloadErrorKind::Permanent
    } else if lower.contains("http error 429")
        || lower.contains("status code 429")
        || lower.contains("too many requests")
        || lower.contains("rate limit")
    {
        DownloadErrorKind::RateLimited
    } else if lower.contains("http error 403") || lower.contains("403 forbidden") {
        DownloadErrorKind::Forbidden
    } else if lower.contains("unexpected response from webpage request")
        || lower.contains("unable to extract universal data")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("connection reset")
        || lower.contains("connection refused")
        || lower.contains("temporary failure in name resolution")
        || lower.contains("name or service not known")
        || lower.contains("http error 500")
        || lower.contains("http error 502")
        || lower.contains("http error 503")
        || lower.contains("http error 504")
        || lower.contains("status code 500")
        || lower.contains("status code 502")
        || lower.contains("status code 503")
        || lower.contains("status code 504")
        || lower.contains("ssl")
        || lower.contains("eof")
        || lower.contains("unable to download webpage")
    {
        DownloadErrorKind::Transient
    } else {
        DownloadErrorKind::Permanent
    };

    DownloadError { kind, message: msg }
}

/// Extract origin host from a validated URL for per-origin concurrency control.
pub fn extract_origin_host(url_str: &str) -> String {
    url::Url::parse(url_str)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .unwrap_or_else(|| "tiktok.com".to_string())
}

/// Enumerate videos in a public TikTok Collection using yt-dlp's `tiktok:collection` extractor.
/// Runs with explicit argument lists (no shell interpolation).
pub async fn enumerate_collection_videos(
    ytdlp_bin: &str,
    collection_url: &str,
) -> Result<Vec<CollectionVideoEntry>, String> {
    validate_collection_url(collection_url).map_err(|e| e.to_string())?;

    let output = tokio::time::timeout(
        std::time::Duration::from_secs(180),
        Command::new(ytdlp_bin)
            .kill_on_drop(true)
            .arg("--no-update")
            .arg("--flat-playlist")
            .arg("--dump-json")
            .arg("--no-warnings")
            .arg("--retries")
            .arg("2")
            .arg("--retry-sleep")
            .arg("http:exp=1:15")
            .arg("--")
            .arg(collection_url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| "Timed out enumerating collection videos".to_string())?
    .map_err(|e| format!("Failed to spawn yt-dlp: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("yt-dlp enumeration failed: {}", stderr.trim()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (idx, line) in stdout.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let video_id = match val.get("id").and_then(|v| v.as_str()) {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => continue,
        };
        if !seen.insert(video_id.clone()) {
            continue;
        }
        let source_url = val
            .get("webpage_url")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                val.get("url")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or("")
            .to_string();
        if validate_video_url(&source_url).is_err() {
            continue;
        }
        let description = val
            .get("description")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| description.clone())
            .unwrap_or_else(|| format!("video-{video_id}"));
        let uploader = val
            .get("uploader")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let uploader_id = val
            .get("uploader_id")
            .and_then(|v| {
                v.as_str()
                    .map(ToString::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let display_name = val
            .get("channel")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                val.get("creator")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .map(|s| s.to_string());
        let (published_at, published_at_precision) = parse_publication_date(&val);
        let hashtags = crate::authors::extract_hashtags(description.as_deref().unwrap_or(&title));
        let duration_secs = val.get("duration").and_then(|v| v.as_f64());
        let position = val
            .get("playlist_index")
            .and_then(|v| v.as_i64())
            .unwrap_or((idx + 1) as i64);

        entries.push(CollectionVideoEntry {
            video_id,
            source_url,
            title,
            description,
            uploader,
            uploader_id,
            display_name,
            published_at,
            published_at_precision,
            hashtags,
            duration_secs,
            position,
        });
    }

    Ok(entries)
}

/// Extract publication timestamp faithfully without inventing time-of-day for date-only inputs.
/// Validates calendar dates strictly and rejects bogus epoch timestamps.
pub fn parse_publication_date(val: &Value) -> (Option<String>, Option<String>) {
    if let Some(ts) = val.get("timestamp").and_then(|v| v.as_i64()) {
        // Reject implausible timestamps (before ~2014 or after 2100)
        if (1_400_000_000..=4_102_444_800).contains(&ts) {
            if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                return (Some(dt.to_rfc3339()), Some("timestamp".to_string()));
            }
        }
    }
    if let Some(d) = val
        .get("upload_date")
        .and_then(|v| v.as_str())
        .map(str::trim)
    {
        if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(nd) = chrono::NaiveDate::parse_from_str(d, "%Y%m%d") {
                return (
                    Some(nd.format("%Y-%m-%d").to_string()),
                    Some("date".to_string()),
                );
            }
        }
    }
    (None, Some("unknown".to_string()))
}

/// Choose the best yt-dlp format selector for the requested encoding mode and H.265 preference.
/// - When `avoid_h265` is true: strictly prefer non-watermarked H.264/AVC formats first
///   (matching both `h264` and `avc` codec labels exposed by yt-dlp on TikTok), falling back
///   to best non-watermarked source so FFmpeg can transcode to H.264 `yuv420p` when needed.
/// - `preserve_source` (default, no compression): prefer mid-level <=720p H.264 (non-watermarked)
///   for broad offline playback without transcoding; fall back to <=720p any codec, then best
///   available non-watermarked source (including audio-only TikTok posts).
/// - `as_is` / `normal` / `aggressive`: best non-watermarked source.
pub fn format_selector_for_mode(
    mode: crate::encoding::ffmpeg::EncodingMode,
    avoid_h265: bool,
) -> &'static str {
    if avoid_h265 {
        return "bestvideo[vcodec^=h264][format_id!=download]+bestaudio/best[vcodec^=h264][format_id!=download]/bestvideo[vcodec^=avc][format_id!=download]+bestaudio/best[vcodec^=avc][format_id!=download]/bestvideo[format_id!=download]+bestaudio/best[format_id!=download]/best";
    }
    match mode {
        crate::encoding::ffmpeg::EncodingMode::PreserveSource => {
            "bestvideo[height<=720][vcodec^=h264][format_id!=download]+bestaudio/best[height<=720][vcodec^=h264][format_id!=download]/bestvideo[height<=720][vcodec^=avc][format_id!=download]+bestaudio/best[height<=720][vcodec^=avc][format_id!=download]/bestvideo[height<=720][format_id!=download]+bestaudio/best[height<=720][format_id!=download]/best[format_id!=download]/best"
        }
        _ => "bestvideo[format_id!=download]+bestaudio/best[format_id!=download]/best",
    }
}

/// Download a single TikTok video into `target_dir/<video_id>.<ext>` using yt-dlp.
/// Returns the actual downloaded file path and its size in bytes.
/// Retries & backoff are coordinated by the global DownloadScheduler; yt-dlp's own
/// internal concurrency is strictly bounded via `--concurrent-fragments`.
pub async fn download_single_video(
    ytdlp_bin: &str,
    video_url: &str,
    target_dir: &Path,
    video_id: &str,
    concurrent_fragments: u32,
    format_selector: &str,
) -> Result<(PathBuf, u64), DownloadError> {
    validate_video_url(video_url).map_err(|e| DownloadError {
        kind: DownloadErrorKind::Permanent,
        message: e.to_string(),
    })?;
    tokio::fs::create_dir_all(target_dir)
        .await
        .map_err(|e| DownloadError {
            kind: DownloadErrorKind::Transient,
            message: format!("Failed to create download directory: {e}"),
        })?;

    let safe_id: String = video_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(40)
        .collect();
    if safe_id.is_empty() {
        return Err(DownloadError {
            kind: DownloadErrorKind::Permanent,
            message: "Invalid video identifier".to_string(),
        });
    }

    let template = target_dir.join(format!("{safe_id}.%(ext)s"));
    let frags = concurrent_fragments.clamp(1, 4).to_string();

    let output = tokio::time::timeout(
        std::time::Duration::from_secs(240),
        Command::new(ytdlp_bin)
            .kill_on_drop(true)
            .arg("--no-update")
            .arg("--no-playlist")
            .arg("--no-part")
            .arg("--no-warnings")
            .arg("--concurrent-fragments")
            .arg(&frags)
            .arg("--retries")
            .arg("1")
            .arg("--fragment-retries")
            .arg("2")
            .arg("--retry-sleep")
            .arg("fragment:exp=1:10")
            .arg("-f")
            .arg(format_selector)
            .arg("--merge-output-format")
            .arg("mp4")
            .arg("-o")
            .arg(&template)
            .arg("--")
            .arg(video_url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| DownloadError {
        kind: DownloadErrorKind::Transient,
        message: "Video download timed out".to_string(),
    })?
    .map_err(|e| DownloadError {
        kind: DownloadErrorKind::Transient,
        message: format!("Failed to spawn yt-dlp: {e}"),
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(classify_ytdlp_error(&stderr));
    }

    // Locate the downloaded file matching safe_id.*
    let mut dir = tokio::fs::read_dir(target_dir)
        .await
        .map_err(|e| DownloadError {
            kind: DownloadErrorKind::Transient,
            message: format!("Failed to read download dir: {e}"),
        })?;
    let prefix = format!("{safe_id}.");
    while let Some(entry) = dir.next_entry().await.map_err(|e| DownloadError {
        kind: DownloadErrorKind::Transient,
        message: format!("Error scanning download dir: {e}"),
    })? {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(&prefix) && !name.ends_with(".part") && !name.ends_with(".ytdl") {
            let path = entry.path();
            let size = tokio::fs::metadata(&path)
                .await
                .map(|m| m.len())
                .unwrap_or(0);
            return Ok((path, size));
        }
    }

    Err(DownloadError {
        kind: DownloadErrorKind::Transient,
        message: "yt-dlp exited successfully but no output file was found".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_ytdlp_errors_accurately() {
        assert_eq!(
            classify_ytdlp_error("ERROR: HTTP Error 429: Too Many Requests").kind,
            DownloadErrorKind::RateLimited
        );
        assert_eq!(
            classify_ytdlp_error("ERROR: HTTP Error 403: Forbidden").kind,
            DownloadErrorKind::Forbidden
        );
        assert_eq!(
            classify_ytdlp_error("ERROR: HTTP Error 503: Service Unavailable").kind,
            DownloadErrorKind::Transient
        );
        assert_eq!(
            classify_ytdlp_error("ERROR: Video not available, status code 10204").kind,
            DownloadErrorKind::Permanent
        );
        assert_eq!(
            classify_ytdlp_error("ERROR: Connection reset by peer").kind,
            DownloadErrorKind::Transient
        );
        assert_eq!(
            classify_ytdlp_error(
                "ERROR: [TikTok] 7681775125745700118: Unexpected response from webpage request; please report this issue on https://github.com/yt-dlp/yt-dlp/issues?q="
            )
            .kind,
            DownloadErrorKind::Transient
        );
    }

    #[test]
    fn extracts_origin_host() {
        assert_eq!(
            extract_origin_host("https://www.tiktok.com/@user/video/123"),
            "www.tiktok.com"
        );
    }

    #[test]
    fn avoid_h265_selector_prefers_h264_and_avc_over_other_codecs() {
        let sel =
            format_selector_for_mode(crate::encoding::ffmpeg::EncodingMode::PreserveSource, true);
        assert!(sel.starts_with("bestvideo[vcodec^=h264][format_id!=download]"));
        assert!(sel.contains("vcodec^=avc"));
        assert!(sel.ends_with("/best"));
    }
}
