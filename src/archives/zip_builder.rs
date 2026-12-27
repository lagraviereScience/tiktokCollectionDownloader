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

#[derive(Debug, Clone, Copy)]
pub struct ZipPackProgress {
    pub bytes_written: u64,
    pub total_bytes: u64,
    pub files_packed: usize,
    pub total_files: usize,
}

impl ZipPackProgress {
    pub fn fraction(&self) -> f64 {
        if self.total_bytes > 0 {
            (self.bytes_written as f64 / self.total_bytes as f64).clamp(0.0, 1.0)
        } else if self.total_files > 0 {
            (self.files_packed as f64 / self.total_files as f64).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Build the archive ZIP atomically (writes to `tmp_zip`, finalizes central directory,
/// reopens and validates integrity & manifest & every referenced entry, then renames to `final_zip`).
/// Streams video files using a fixed buffer so RAM usage stays constant even for multi-GB archives.
/// Videos use `CompressionMethod::Stored` because MP4/H.264/AAC are already compressed.
/// Comment JSON files use `CompressionMethod::Deflated`.
#[allow(clippy::too_many_arguments)]
pub fn build_archive_zip<FP, FV>(
    tmp_zip: &Path,
    final_zip: &Path,
    offline_viewer_dir: &Path,
    manifest: &ArchiveManifest,
    videos: &[VideoToPack],
    comment_files: &[CommentFileToPack],
    mut on_progress: FP,
    mut on_validating: FV,
) -> Result<u64, String>
where
    FP: FnMut(ZipPackProgress),
    FV: FnMut(),
{
    if let Some(parent) = final_zip.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create archive dir: {e}"))?;
    }

    let manifest_json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("Failed to serialize manifest: {e}"))?;

    let mut total_bytes = manifest_json.len() as u64;
    let mut total_files = 1usize; // manifest.json
    for v in videos {
        total_bytes += std::fs::metadata(&v.disk_path).map(|m| m.len()).unwrap_or(0);
        total_files += 1;
    }
    for cf in comment_files {
        total_bytes += std::fs::metadata(&cf.disk_path).map(|m| m.len()).unwrap_or(0);
        total_files += 1;
    }
    if offline_viewer_dir.exists() {
        let (vb, vf) = sum_dir_bytes(offline_viewer_dir);
        total_bytes += vb;
        total_files += vf;
    }

    let mut bytes_written = 0u64;
    let mut files_packed = 0usize;
    let mut last_reported_pct = -1i32;

    let mut report = |bw: u64, fp: usize| {
        let p = ZipPackProgress {
            bytes_written: bw,
            total_bytes,
            files_packed: fp,
            total_files,
        };
        let pct_bucket = (p.fraction() * 20.0).floor() as i32; // every ~5%
        if pct_bucket > last_reported_pct || fp == total_files {
            last_reported_pct = pct_bucket;
            on_progress(p);
        }
    };

    let file = File::create(tmp_zip).map_err(|e| format!("Failed to create temp ZIP: {e}"))?;
    let writer = BufWriter::with_capacity(256 * 1024, file);
    let mut zip = ZipWriter::new(writer);

    let root = "Exit-TikTok-Archive";

    let deflate_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let store_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    // 1. Write manifest.json
    zip.start_file(format!("{root}/manifest.json"), deflate_opts)
        .map_err(|e| format!("ZIP write error (manifest): {e}"))?;
    zip.write_all(&manifest_json)
        .map_err(|e| format!("ZIP write error (manifest bytes): {e}"))?;
    bytes_written += manifest_json.len() as u64;
    files_packed += 1;
    report(bytes_written, files_packed);

    // 2. Copy self-contained offline viewer files
    if offline_viewer_dir.exists() {
        let (vb, vf) =
            add_dir_recursive(&mut zip, offline_viewer_dir, offline_viewer_dir, root, deflate_opts)?;
        bytes_written += vb;
        files_packed += vf;
        report(bytes_written, files_packed);
    }

    // 3. Stream every processed video into collections/<folder>/<filename>
    let mut buf = vec![0u8; 256 * 1024];
    for item in videos {
        if !is_safe_archive_path(&item.archive_path) {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!("Refusing unsafe archive path: {}", item.archive_path));
        }
        let mut f = File::open(&item.disk_path).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("Failed to open processed video {:?}: {e}", item.disk_path)
        })?;
        let entry_name = format!("{root}/{}", item.archive_path);
        zip.start_file(entry_name, store_opts).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (video header): {e}")
        })?;
        loop {
            let n = f.read(&mut buf).map_err(|e| {
                let _ = std::fs::remove_file(tmp_zip);
                format!("Failed reading video {:?}: {e}", item.disk_path)
            })?;
            if n == 0 {
                break;
            }
            zip.write_all(&buf[..n]).map_err(|e| {
                let _ = std::fs::remove_file(tmp_zip);
                format!("ZIP write error (video data): {e}")
            })?;
            bytes_written += n as u64;
            report(bytes_written, files_packed);
        }
        files_packed += 1;
        report(bytes_written, files_packed);
    }

    // 4. Stream every archived comment JSON file into comments/<video_id>.json (Deflated)
    for cf in comment_files {
        if !is_safe_archive_path(&cf.archive_path) {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!("Refusing unsafe comment archive path: {}", cf.archive_path));
        }
        let mut f = File::open(&cf.disk_path).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("Failed to open comments file {:?}: {e}", cf.disk_path)
        })?;
        let entry_name = format!("{root}/{}", cf.archive_path);
        zip.start_file(entry_name, deflate_opts).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (comments header): {e}")
        })?;
        let copied = io::copy(&mut f, &mut zip).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (comments data): {e}")
        })?;
        bytes_written += copied;
        files_packed += 1;
        report(bytes_written, files_packed);
    }

    let mut finished = zip.finish().map_err(|e| {
        let _ = std::fs::remove_file(tmp_zip);
        format!("Failed to finalize ZIP: {e}")
    })?;
    finished.flush().map_err(|e| {
        let _ = std::fs::remove_file(tmp_zip);
        format!("Failed to flush ZIP: {e}")
    })?;
    drop(finished);

    // 5. Mandatory integrity validation BEFORE publishing archive.zip
    on_validating();
    if let Err(e) = validate_archive_zip(tmp_zip, root, videos, comment_files) {
        let _ = std::fs::remove_file(tmp_zip);
        return Err(format!("ZIP validation failed: {e}"));
    }

    // 6. Atomic publish once validated
    std::fs::rename(tmp_zip, final_zip)
        .map_err(|e| format!("Failed to move validated ZIP into place: {e}"))?;

    let size = std::fs::metadata(final_zip)
        .map_err(|e| format!("Failed to stat final ZIP: {e}"))?
        .len();
    if size == 0 {
        let _ = std::fs::remove_file(final_zip);
        return Err("Final ZIP archive is unexpectedly empty (0 bytes)".to_string());
    }
    Ok(size)
}

/// Re-open and validate a finalized ZIP archive:
/// - non-zero size
/// - readable central directory
/// - valid JSON manifest present
/// - offline viewer index.html present
/// - every packed video and comment file entry present in the ZIP index
pub fn validate_archive_zip(
    zip_path: &Path,
    root: &str,
    videos: &[VideoToPack],
    comment_files: &[CommentFileToPack],
) -> Result<(), String> {
    let meta = std::fs::metadata(zip_path).map_err(|e| format!("Cannot stat archive: {e}"))?;
    if meta.len() == 0 {
        return Err("Archive file is empty".to_string());
    }

    let f = File::open(zip_path).map_err(|e| format!("Cannot reopen archive: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(f).map_err(|e| format!("Corrupt ZIP central directory: {e}"))?;

    let entries: std::collections::HashSet<String> =
        archive.file_names().map(ToString::to_string).collect();

    let manifest_name = format!("{root}/manifest.json");
    if !entries.contains(&manifest_name) {
        return Err("Missing manifest.json in archive".to_string());
    }
    let index_name = format!("{root}/index.html");
    if !entries.contains(&index_name) {
        return Err("Missing offline viewer index.html in archive".to_string());
    }

    // Ensure manifest.json decompresses and parses cleanly
    {
        let mut mf = archive
            .by_name(&manifest_name)
            .map_err(|e| format!("Cannot read manifest.json entry: {e}"))?;
        let mut buf = Vec::new();
        mf.read_to_end(&mut buf)
            .map_err(|e| format!("Cannot decompress manifest.json: {e}"))?;
        let _: serde_json::Value = serde_json::from_slice(&buf)
            .map_err(|e| format!("manifest.json inside ZIP is invalid JSON: {e}"))?;
    }

    for v in videos {
        let expected = format!("{root}/{}", v.archive_path);
        if !entries.contains(&expected) {
            return Err(format!("Missing video entry in archive: {expected}"));
        }
    }
    for cf in comment_files {
        let expected = format!("{root}/{}", cf.archive_path);
        if !entries.contains(&expected) {
            return Err(format!("Missing comment entry in archive: {expected}"));
        }
    }

    Ok(())
}

fn sum_dir_bytes(dir: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut files = 0usize;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let (b, f) = sum_dir_bytes(&p);
                bytes += b;
                files += f;
            } else if p.is_file() {
                bytes += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                files += 1;
            }
        }
    }
    (bytes, files)
}

fn add_dir_recursive<W: Write + io::Seek>(
    zip: &mut ZipWriter<W>,
    base_dir: &Path,
    current_dir: &Path,
    archive_root: &str,
    opts: SimpleFileOptions,
) -> Result<(u64, usize), String> {
    let mut bytes = 0u64;
    let mut files = 0usize;
    let entries = std::fs::read_dir(current_dir)
        .map_err(|e| format!("Failed to read offline viewer dir {:?}: {e}", current_dir))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Dir entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            let (sb, sf) = add_dir_recursive(zip, base_dir, &path, archive_root, opts)?;
            bytes += sb;
            files += sf;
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
            let copied = io::copy(&mut f, zip)
                .map_err(|e| format!("ZIP copy error (viewer {rel_str}): {e}"))?;
            bytes += copied;
            files += 1;
        }
    }
    Ok((bytes, files))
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

        let mut saw_validating = false;
        let mut saw_progress = false;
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
            |p| {
                if p.files_packed > 0 {
                    saw_progress = true;
                }
            },
            || {
                saw_validating = true;
            },
        )
        .unwrap();
        assert!(size > 0);
        assert!(saw_progress);
        assert!(saw_validating);
        assert!(!tmp_zip.exists(), "temp .part file must be renamed away");

        // Corrupt ZIP must fail validation cleanly
        let bad = dir.join("bad.zip");
        std::fs::write(&bad, b"not a zip").unwrap();
        assert!(validate_archive_zip(&bad, "Exit-TikTok-Archive", &[], &[]).is_err());

        let f = File::open(&final_zip).unwrap();
        let archive = zip::ZipArchive::new(f).unwrap();
        let names: Vec<String> = archive.file_names().map(ToString::to_string).collect();
        assert!(names.contains(&"Exit-TikTok-Archive/manifest.json".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/collections/Tech/video-001.mp4".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/comments/123.json".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
