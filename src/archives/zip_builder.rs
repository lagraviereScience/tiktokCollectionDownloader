use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveManifest {
    pub app: String,
    pub schema_version: u32,
    pub generated_at: String,
    pub profile_username: String,
    pub profile_url: String,
    pub encoding_mode: String,
    pub max_video_size_bytes: Option<u64>,
    pub avoid_h265: bool,
    pub comments_included: bool,
    pub total_collections: usize,
    pub total_videos: usize,
    pub failed_videos: usize,
    pub total_text_comments: usize,
    pub total_replies: usize,
    pub collections: Vec<ManifestCollection>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManifestCollection {
    pub id: String,
    pub name: String,
    pub folder_name: String,
    pub is_favorites: bool,
    pub position: i64,
    pub video_count: usize,
    pub videos: Vec<ManifestVideo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManifestVideoComments {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    pub root_comments: usize,
    pub replies: usize,
    pub total_text_comments: usize,
    pub media_only_skipped: usize,
    pub pages_retrieved: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManifestVideo {
    pub id: String,
    pub filename: String,
    pub relative_path: String,
    pub title: String,
    pub uploader: Option<String>,
    pub position: i64,
    pub duration_secs: Option<f64>,
    pub resolution: Option<String>,
    pub file_size_bytes: u64,
    pub original_size_bytes: Option<u64>,
    pub codecs: Option<String>,
    pub size_limit_enforced: bool,
    pub audio_transcoded: bool,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments: Option<ManifestVideoComments>,
}

pub struct VideoToPack {
    pub archive_path: String,
    pub disk_path: PathBuf,
}

pub struct CommentFileToPack {
    pub archive_path: String,
    pub disk_path: PathBuf,
}

/// Build the archive ZIP atomically (writes to `tmp_zip`, verifies finish, renames to `final_zip`).
/// Streams video files using a fixed buffer so RAM usage stays constant even for multi-GB archives.
/// Videos use `CompressionMethod::Stored` because MP4/H.264/AAC are already compressed.
/// Comment JSON files use `CompressionMethod::Deflated`.
pub fn build_archive_zip(
    tmp_zip: &Path,
    final_zip: &Path,
    offline_viewer_dir: &Path,
    manifest: &ArchiveManifest,
    videos: &[VideoToPack],
    comment_files: &[CommentFileToPack],
) -> Result<u64, String> {
    if let Some(parent) = final_zip.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create archive dir: {e}"))?;
    }

    let file = File::create(tmp_zip).map_err(|e| format!("Failed to create temp ZIP: {e}"))?;
    let writer = BufWriter::with_capacity(256 * 1024, file);
    let mut zip = ZipWriter::new(writer);

    let root = "Exit-TikTok-Archive";

    let deflate_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let store_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    // 1. Write manifest.json
    let manifest_json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("Failed to serialize manifest: {e}"))?;
    zip.start_file(format!("{root}/manifest.json"), deflate_opts)
        .map_err(|e| format!("ZIP write error (manifest): {e}"))?;
    zip.write_all(&manifest_json)
        .map_err(|e| format!("ZIP write error (manifest bytes): {e}"))?;

    // 2. Copy self-contained offline viewer files
    if offline_viewer_dir.exists() {
        add_dir_recursive(&mut zip, offline_viewer_dir, offline_viewer_dir, root, deflate_opts)?;
    }

    // 3. Stream every processed video into collections/<folder>/<filename>
    let mut buf = vec![0u8; 256 * 1024];
    for item in videos {
        if !is_safe_archive_path(&item.archive_path) {
            return Err(format!("Refusing unsafe archive path: {}", item.archive_path));
        }
        let mut f = File::open(&item.disk_path)
            .map_err(|e| format!("Failed to open processed video {:?}: {e}", item.disk_path))?;
        let entry_name = format!("{root}/{}", item.archive_path);
        zip.start_file(entry_name, store_opts)
            .map_err(|e| format!("ZIP write error (video header): {e}"))?;
        loop {
            let n = f
                .read(&mut buf)
                .map_err(|e| format!("Failed reading video {:?}: {e}", item.disk_path))?;
            if n == 0 {
                break;
            }
            zip.write_all(&buf[..n])
                .map_err(|e| format!("ZIP write error (video data): {e}"))?;
        }
    }

    // 4. Stream every archived comment JSON file into comments/<video_id>.json (Deflated)
    for cf in comment_files {
        if !is_safe_archive_path(&cf.archive_path) {
            return Err(format!("Refusing unsafe comment archive path: {}", cf.archive_path));
        }
        let mut f = File::open(&cf.disk_path)
            .map_err(|e| format!("Failed to open comments file {:?}: {e}", cf.disk_path))?;
        let entry_name = format!("{root}/{}", cf.archive_path);
        zip.start_file(entry_name, deflate_opts)
            .map_err(|e| format!("ZIP write error (comments header): {e}"))?;
        io::copy(&mut f, &mut zip)
            .map_err(|e| format!("ZIP write error (comments data): {e}"))?;
    }

    let mut finished = zip
        .finish()
        .map_err(|e| format!("Failed to finalize ZIP: {e}"))?;
    finished
        .flush()
        .map_err(|e| format!("Failed to flush ZIP: {e}"))?;
    drop(finished);

    // Atomic rename once complete
    std::fs::rename(tmp_zip, final_zip)
        .map_err(|e| format!("Failed to move ZIP into place: {e}"))?;

    let size = std::fs::metadata(final_zip)
        .map_err(|e| format!("Failed to stat final ZIP: {e}"))?
        .len();
    Ok(size)
}

fn add_dir_recursive<W: Write + io::Seek>(
    zip: &mut ZipWriter<W>,
    base_dir: &Path,
    current_dir: &Path,
    archive_root: &str,
    opts: SimpleFileOptions,
) -> Result<(), String> {
    let entries = std::fs::read_dir(current_dir)
        .map_err(|e| format!("Failed to read offline viewer dir {:?}: {e}", current_dir))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Dir entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            add_dir_recursive(zip, base_dir, &path, archive_root, opts)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(base_dir)
                .map_err(|e| format!("Strip prefix error: {e}"))?;
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/");
            if !is_safe_archive_path(&rel_str) {
                return Err(format!("Unsafe offline viewer path: {rel_str}"));
            }
            let entry_name = format!("{archive_root}/{rel_str}");
            zip.start_file(entry_name, opts)
                .map_err(|e| format!("ZIP write error (viewer {rel_str}): {e}"))?;
            let mut f = File::open(&path)
                .map_err(|e| format!("Failed reading viewer asset {rel_str}: {e}"))?;
            io::copy(&mut f, zip)
                .map_err(|e| format!("ZIP copy error (viewer {rel_str}): {e}"))?;
        }
    }
    Ok(())
}

pub fn is_safe_archive_path(p: &str) -> bool {
    if p.is_empty() || p.starts_with('/') || p.starts_with('\\') || p.contains('\\') || p.contains('\0') {
        return false;
    }
    !p.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_path_safety() {
        assert!(is_safe_archive_path("collections/Favorites/video-001.mp4"));
        assert!(is_safe_archive_path("assets/js/app.js"));
        assert!(is_safe_archive_path("comments/7681775125745700118.json"));
        assert!(!is_safe_archive_path("../secret"));
        assert!(!is_safe_archive_path("/etc/passwd"));
        assert!(!is_safe_archive_path("collections/../evil.mp4"));
        assert!(!is_safe_archive_path("collections\\evil.mp4"));
    }

    #[test]
    fn packs_manifest_v2_video_and_comments_json() {
        let dir = std::env::temp_dir().join(format!("exit-tiktok-zip-{}", uuid::Uuid::new_v4()));
        let viewer_dir = dir.join("viewer");
        std::fs::create_dir_all(&viewer_dir).unwrap();
        std::fs::write(viewer_dir.join("index.html"), b"<html></html>").unwrap();

        let vid_file = dir.join("v1.mp4");
        std::fs::write(&vid_file, b"fake-mp4-data").unwrap();
        let cmt_file = dir.join("123.json");
        std::fs::write(&cmt_file, br#"{"schema_version":1,"comments":[]}"#).unwrap();

        let tmp_zip = dir.join("out.zip.part");
        let final_zip = dir.join("out.zip");

        let manifest = ArchiveManifest {
            app: "Exit TikTok".to_string(),
            schema_version: 2,
            generated_at: "2026-12-27T14:00:00Z".to_string(),
            profile_username: "demo".to_string(),
            profile_url: "https://www.tiktok.com/@demo".to_string(),
            encoding_mode: "preserve_source".to_string(),
            max_video_size_bytes: None,
            avoid_h265: false,
            comments_included: true,
            total_collections: 1,
            total_videos: 1,
            failed_videos: 0,
            total_text_comments: 0,
            total_replies: 0,
            collections: vec![ManifestCollection {
                id: "1".to_string(),
                name: "Tech".to_string(),
                folder_name: "Tech".to_string(),
                is_favorites: false,
                position: 1,
                video_count: 1,
                videos: vec![ManifestVideo {
                    id: "123".to_string(),
                    filename: "video-001.mp4".to_string(),
                    relative_path: "collections/Tech/video-001.mp4".to_string(),
                    title: "Demo".to_string(),
                    uploader: Some("demo".to_string()),
                    position: 1,
                    duration_secs: Some(12.0),
                    resolution: Some("720x1280".to_string()),
                    file_size_bytes: 13,
                    original_size_bytes: Some(13),
                    codecs: Some("h264/aac".to_string()),
                    size_limit_enforced: false,
                    audio_transcoded: false,
                    warnings: vec![],
                    comments: Some(ManifestVideoComments {
                        path: Some("comments/123.json".to_string()),
                        status: "complete".to_string(),
                        source: Some("public_web".to_string()),
                        archived_at: Some("2026-12-27T14:00:00Z".to_string()),
                        root_comments: 0,
                        replies: 0,
                        total_text_comments: 0,
                        media_only_skipped: 0,
                        pages_retrieved: 1,
                        error: None,
                    }),
                }],
            }],
        };

        let size = build_archive_zip(
            &tmp_zip,
            &final_zip,
            &viewer_dir,
            &manifest,
            &[VideoToPack {
                archive_path: "collections/Tech/video-001.mp4".to_string(),
                disk_path: vid_file,
            }],
            &[CommentFileToPack {
                archive_path: "comments/123.json".to_string(),
                disk_path: cmt_file,
            }],
        )
        .unwrap();
        assert!(size > 0);

        let f = File::open(&final_zip).unwrap();
        let archive = zip::ZipArchive::new(f).unwrap();
        let names: Vec<String> = archive.file_names().map(ToString::to_string).collect();
        assert!(names.contains(&"Exit-TikTok-Archive/manifest.json".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/collections/Tech/video-001.mp4".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/comments/123.json".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
