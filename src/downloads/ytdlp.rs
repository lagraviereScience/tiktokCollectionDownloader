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
    pub uploader: Option<String>,
    pub duration_secs: Option<f64>,
    pub position: i64,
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
            .or_else(|| val.get("url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if validate_video_url(&source_url).is_err() {
            continue;
        }
        let title = val
            .get("title")
            .or_else(|| val.get("description"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("video-{video_id}"));
        let uploader = val
            .get("uploader")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let duration_secs = val.get("duration").and_then(|v| v.as_f64());
        let position = val
            .get("playlist_index")
            .and_then(|v| v.as_i64())
            .unwrap_or((idx + 1) as i64);

        entries.push(CollectionVideoEntry {
            video_id,
            source_url,
            title,
            uploader,
            duration_secs,
            position,
        });
    }

    Ok(entries)
}

/// Download a single TikTok video into `target_dir/<video_id>.<ext>` using yt-dlp.
/// Returns the actual downloaded file path.
pub async fn download_single_video(
    ytdlp_bin: &str,
    video_url: &str,
    target_dir: &Path,
    video_id: &str,
) -> Result<PathBuf, String> {
    validate_video_url(video_url).map_err(|e| e.to_string())?;
    tokio::fs::create_dir_all(target_dir)
        .await
        .map_err(|e| format!("Failed to create download directory: {e}"))?;

    let safe_id: String = video_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(40)
        .collect();
    if safe_id.is_empty() {
        return Err("Invalid video identifier".to_string());
    }

    let template = target_dir.join(format!("{safe_id}.%(ext)s"));

    let output = tokio::time::timeout(
        std::time::Duration::from_secs(240),
        Command::new(ytdlp_bin)
            .kill_on_drop(true)
            .arg("--no-update")
            .arg("--no-playlist")
            .arg("--no-part")
            .arg("--no-warnings")
            .arg("--retries")
            .arg("3")
            .arg("--fragment-retries")
            .arg("3")
            .arg("-f")
            .arg("bestvideo+bestaudio/best")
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
    .map_err(|_| "Video download timed out".to_string())?
    .map_err(|e| format!("Failed to spawn yt-dlp: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("Download failed");
        return Err(msg.trim().to_string());
    }

    // Locate the downloaded file matching safe_id.*
    let mut dir = tokio::fs::read_dir(target_dir)
        .await
        .map_err(|e| format!("Failed to read download dir: {e}"))?;
    let prefix = format!("{safe_id}.");
    while let Some(entry) = dir
        .next_entry()
        .await
        .map_err(|e| format!("Error scanning download dir: {e}"))?
    {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(&prefix) && !name.ends_with(".part") && !name.ends_with(".ytdl") {
            return Ok(entry.path());
        }
    }

    Err("yt-dlp exited successfully but no output file was found".to_string())
}
