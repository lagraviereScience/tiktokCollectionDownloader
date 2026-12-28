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
    pub authors_included: bool,
    pub linktree_included: bool,
    pub total_collections: usize,
    pub total_videos: usize,
    #[serde(default)]
    pub collection_memberships: usize,
    pub total_authors: usize,
    pub authors_complete: usize,
    pub authors_failed: usize,
    pub linktree_profiles_total: usize,
    pub linktree_links_total: usize,
    pub failed_videos: usize,
    pub total_text_comments: usize,
    pub total_replies: usize,
    pub authors: Vec<ManifestAuthorSummary>,
    pub collections: Vec<ManifestCollection>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManifestAuthorSummary {
    pub id: String,
    pub tiktok_user_id: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub profile_path: String,
    pub profile_url: Option<String>,
    pub verified: Option<bool>,
    pub status: String,
    pub has_bio: bool,
    pub link_count: usize,
    pub archived_video_count: usize,
    pub collection_count: usize,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub uploader: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at_precision: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hashtags: Vec<String>,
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

pub struct AuthorFileToPack {
    pub author_id: String,
    pub archive_path: String,
    pub disk_path: PathBuf,
}

pub struct ResearchFileToPack {
    pub archive_path: String,
    pub disk_path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveIndexAuthor {
    pub id: String,
    pub tiktok_user_id: Option<String>,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub profile_path: String,
    pub profile_script_path: String,
    pub profile_url: Option<String>,
    pub verified: Option<bool>,
    pub status: String,
    pub has_bio: bool,
    pub link_count: usize,
    pub video_count: usize,
    pub collection_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveStatsSummary {
    pub schema_version: u32,
    pub generated_at: String,
    pub total_collections: usize,
    pub total_videos: usize,
    pub unique_videos: usize,
    pub collection_memberships: usize,
    pub total_authors: usize,
    pub unknown_author_videos: usize,
    pub missing_date_videos: usize,
    pub total_size_bytes: u64,
    pub total_duration_secs: f64,
    pub total_text_comments: usize,
    pub total_replies: usize,
    pub top_hashtags: Vec<(String, usize)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveIndex {
    pub schema_version: u32,
    pub manifest_schema_version: u32,
    pub archive_name: String,
    pub generated_at: String,
    pub profile_username: String,
    pub profile_url: String,
    pub encoding_mode: String,
    pub max_video_size_bytes: Option<u64>,
    pub avoid_h265: bool,
    pub comments_included: bool,
    pub authors_included: bool,
    pub linktree_included: bool,
    pub total_collections: usize,
    pub total_videos: usize,
    #[serde(default)]
    pub collection_memberships: usize,
    pub total_authors: usize,
    pub authors_complete: usize,
    pub authors_failed: usize,
    pub linktree_profiles_total: usize,
    pub linktree_links_total: usize,
    pub failed_videos: usize,
    pub total_text_comments: usize,
    pub total_replies: usize,
    pub statistics_path: String,
    pub statistics_script_path: String,
    pub linktree_dataset_path: Option<String>,
    pub linktree_dataset_script_path: Option<String>,
    pub authors: Vec<ArchiveIndexAuthor>,
    pub collections: Vec<ArchiveIndexCollection>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveIndexCollection {
    pub id: String,
    pub name: String,
    pub folder_name: String,
    pub is_favorites: bool,
    pub position: i64,
    pub video_count: usize,
    pub videos: Vec<ArchiveIndexVideo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveIndexVideoComments {
    pub path: Option<String>,
    pub script_path: Option<String>,
    pub status: String,
    pub source: Option<String>,
    pub archived_at: Option<String>,
    pub root_comments: usize,
    pub replies: usize,
    pub total_text_comments: usize,
    pub media_only_skipped: usize,
    pub pages_retrieved: u32,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveIndexVideo {
    pub id: String,
    pub filename: String,
    pub path: String,
    pub title: String,
    pub description: Option<String>,
    pub uploader: Option<String>,
    pub author_id: Option<String>,
    pub published_at: Option<String>,
    pub published_at_precision: Option<String>,
    pub hashtags: Vec<String>,
    pub position: i64,
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub resolution: Option<String>,
    pub codec: Option<String>,
    pub file_size: u64,
    pub original_size: Option<u64>,
    pub size_limit_enforced: bool,
    pub audio_transcoded: bool,
    pub warnings: Vec<String>,
    pub comments: Option<ArchiveIndexVideoComments>,
}

/// Escape characters that could break out of classic `<script>` tags or JS parsers,
/// while producing 100% valid RFC 8259 JSON (`\u003c`, `\u003e`, `\u2028`, `\u2029`).
pub fn escape_json_for_js(raw_json: &str) -> String {
    raw_json
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn to_dot_relative(path: &str) -> String {
    if path.starts_with("./") {
        path.to_string()
    } else {
        format!("./{path}")
    }
}

fn comment_script_path_for(json_archive_path: &str) -> String {
    if let Some(stem) = json_archive_path.strip_suffix(".json") {
        format!("{stem}.js")
    } else {
        format!("{json_archive_path}.js")
    }
}

fn parse_resolution_dims(resolution: Option<&str>) -> (Option<u32>, Option<u32>) {
    let Some(res) = resolution else {
        return (None, None);
    };
    let mut parts = res.split(|c| c == 'x' || c == 'X' || c == '×');
    let w = parts.next().and_then(|s| s.trim().parse::<u32>().ok());
    let h = parts.next().and_then(|s| s.trim().parse::<u32>().ok());
    match (w, h) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (Some(w), Some(h)),
        _ => (None, None),
    }
}

/// Build and validate the classic-script `ArchiveIndex` from the authoritative `ArchiveManifest`.
pub fn build_archive_index(
    manifest: &ArchiveManifest,
    packed_comments: &std::collections::HashSet<String>,
    packed_authors: &std::collections::HashSet<String>,
) -> Result<ArchiveIndex, String> {
    let mut seen_col_ids = std::collections::HashSet::new();
    let mut seen_unique_vid_ids = std::collections::HashSet::new();
    let mut seen_author_ids = std::collections::HashSet::new();
    let mut collections = Vec::with_capacity(manifest.collections.len());

    let mut authors = Vec::with_capacity(manifest.authors.len());
    for a in &manifest.authors {
        if a.id.is_empty() || !seen_author_ids.insert(a.id.as_str()) {
            return Err(format!(
                "Duplicate or empty author id in manifest: '{}'",
                a.id
            ));
        }
        if !is_safe_archive_path(&a.profile_path) {
            return Err(format!("Unsafe author profile path: '{}'", a.profile_path));
        }
        if !packed_authors.contains(&a.profile_path) {
            return Err(format!(
                "Author profile file missing from pack list: '{}'",
                a.profile_path
            ));
        }
        authors.push(ArchiveIndexAuthor {
            id: a.id.clone(),
            tiktok_user_id: a.tiktok_user_id.clone(),
            username: a.username.clone(),
            display_name: a.display_name.clone(),
            profile_path: to_dot_relative(&a.profile_path),
            profile_script_path: to_dot_relative(&comment_script_path_for(&a.profile_path)),
            profile_url: a.profile_url.clone(),
            verified: a.verified,
            status: a.status.clone(),
            has_bio: a.has_bio,
            link_count: a.link_count,
            video_count: a.archived_video_count,
            collection_count: a.collection_count,
        });
    }

    for col in &manifest.collections {
        if col.id.is_empty() || !seen_col_ids.insert(col.id.as_str()) {
            return Err(format!(
                "Duplicate or empty collection id in manifest: '{}'",
                col.id
            ));
        }
        let mut seen_col_vids = std::collections::HashSet::new();
        let mut videos = Vec::with_capacity(col.videos.len());
        for v in &col.videos {
            if v.id.is_empty() || !seen_col_vids.insert(v.id.as_str()) {
                return Err(format!(
                    "Duplicate or empty video id '{}' in collection '{}'",
                    v.id, col.id
                ));
            }
            seen_unique_vid_ids.insert(v.id.as_str());
            if !is_safe_archive_path(&v.relative_path) {
                return Err(format!("Unsafe video relative path: '{}'", v.relative_path));
            }
            if let Some(ref aid) = v.author_id {
                if !aid.is_empty() && !seen_author_ids.contains(aid.as_str()) {
                    return Err(format!("Dangling author_id '{aid}' on video '{}'", v.id));
                }
            }
            let (width, height) = parse_resolution_dims(v.resolution.as_deref());
            let comments = v.comments.as_ref().map(|c| {
                let (path, script_path) = match c.path.as_deref() {
                    Some(p) if is_safe_archive_path(p) && packed_comments.contains(p) => (
                        Some(to_dot_relative(p)),
                        Some(to_dot_relative(&comment_script_path_for(p))),
                    ),
                    _ => (None, None),
                };
                ArchiveIndexVideoComments {
                    path,
                    script_path,
                    status: c.status.clone(),
                    source: c.source.clone(),
                    archived_at: c.archived_at.clone(),
                    root_comments: c.root_comments,
                    replies: c.replies,
                    total_text_comments: c.total_text_comments,
                    media_only_skipped: c.media_only_skipped,
                    pages_retrieved: c.pages_retrieved,
                    error: c.error.clone(),
                }
            });
            videos.push(ArchiveIndexVideo {
                id: v.id.clone(),
                filename: v.filename.clone(),
                path: to_dot_relative(&v.relative_path),
                title: v.title.clone(),
                description: v.description.clone(),
                uploader: v.uploader.clone(),
                author_id: v.author_id.clone(),
                published_at: v.published_at.clone(),
                published_at_precision: v.published_at_precision.clone(),
                hashtags: v.hashtags.clone(),
                position: v.position,
                duration: v.duration_secs,
                width,
                height,
                resolution: v.resolution.clone(),
                codec: v.codecs.clone(),
                file_size: v.file_size_bytes,
                original_size: v.original_size_bytes,
                size_limit_enforced: v.size_limit_enforced,
                audio_transcoded: v.audio_transcoded,
                warnings: v.warnings.clone(),
                comments,
            });
        }
        collections.push(ArchiveIndexCollection {
            id: col.id.clone(),
            name: col.name.clone(),
            folder_name: col.folder_name.clone(),
            is_favorites: col.is_favorites,
            position: col.position,
            video_count: videos.len(),
            videos,
        });
    }

    let archive_name = if manifest.profile_username.trim().is_empty() {
        "Exit TikTok Archive".to_string()
    } else {
        format!(
            "@{} — Exit TikTok Archive",
            manifest.profile_username.trim()
        )
    };

    Ok(ArchiveIndex {
        schema_version: 3,
        manifest_schema_version: manifest.schema_version,
        archive_name,
        generated_at: manifest.generated_at.clone(),
        profile_username: manifest.profile_username.clone(),
        profile_url: manifest.profile_url.clone(),
        encoding_mode: manifest.encoding_mode.clone(),
        max_video_size_bytes: manifest.max_video_size_bytes,
        avoid_h265: manifest.avoid_h265,
        comments_included: manifest.comments_included,
        authors_included: manifest.authors_included,
        linktree_included: manifest.linktree_included,
        total_collections: collections.len(),
        total_videos: seen_unique_vid_ids.len(),
        collection_memberships: manifest.collection_memberships,
        total_authors: authors.len(),
        authors_complete: manifest.authors_complete,
        authors_failed: manifest.authors_failed,
        linktree_profiles_total: manifest.linktree_profiles_total,
        linktree_links_total: manifest.linktree_links_total,
        failed_videos: manifest.failed_videos,
        total_text_comments: manifest.total_text_comments,
        total_replies: manifest.total_replies,
        statistics_path: "./statistics/summary.json".to_string(),
        statistics_script_path: "./statistics/summary.js".to_string(),
        linktree_dataset_path: if manifest.linktree_included {
            Some("./research/linktree_dataset.json".to_string())
        } else {
            None
        },
        linktree_dataset_script_path: if manifest.linktree_included {
            Some("./research/linktree_dataset.js".to_string())
        } else {
            None
        },
        authors,
        collections,
    })
}

pub fn build_stats_summary(manifest: &ArchiveManifest) -> ArchiveStatsSummary {
    let mut seen_vids = std::collections::HashSet::new();
    let mut collection_memberships = 0usize;
    let mut total_size_bytes = 0u64;
    let mut total_duration_secs = 0.0f64;
    let mut unknown_author_videos = 0usize;
    let mut missing_date_videos = 0usize;
    let mut tag_counts: std::collections::HashMap<String, (String, usize)> =
        std::collections::HashMap::new();

    for c in &manifest.collections {
        for v in &c.videos {
            collection_memberships += 1;
            if !seen_vids.insert(v.id.as_str()) {
                continue;
            }
            total_size_bytes += v.file_size_bytes;
            if let Some(d) = v.duration_secs {
                if d.is_finite() && d > 0.0 {
                    total_duration_secs += d;
                }
            }
            let author_missing = v
                .author_id
                .as_deref()
                .map(crate::authors::is_unknown_author_key)
                .unwrap_or(true);
            if author_missing {
                unknown_author_videos += 1;
            }
            if v.published_at.as_deref().map(str::is_empty).unwrap_or(true) {
                missing_date_videos += 1;
            }
            for tag in &v.hashtags {
                let key = tag.to_lowercase();
                let entry = tag_counts.entry(key).or_insert_with(|| (tag.clone(), 0));
                entry.1 += 1;
            }
        }
    }
    let mut top_hashtags: Vec<(String, usize)> = tag_counts.into_values().collect();
    top_hashtags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_hashtags.truncate(50);

    ArchiveStatsSummary {
        schema_version: 1,
        generated_at: manifest.generated_at.clone(),
        total_collections: manifest.total_collections,
        total_videos: seen_vids.len(),
        unique_videos: seen_vids.len(),
        collection_memberships,
        total_authors: manifest.total_authors,
        unknown_author_videos,
        missing_date_videos,
        total_size_bytes,
        total_duration_secs,
        total_text_comments: manifest.total_text_comments,
        total_replies: manifest.total_replies,
        top_hashtags,
    }
}

pub fn render_author_js(author_id: &str, raw_json: &str) -> Result<String, String> {
    let id_json = serde_json::to_string(author_id)
        .map_err(|e| format!("Failed to serialize author id: {e}"))?;
    let _: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|e| format!("Author JSON for '{author_id}' is invalid: {e}"))?;
    let safe_id = escape_json_for_js(&id_json);
    let safe_body = escape_json_for_js(raw_json);
    Ok(format!(
        "(window.ExitTikTokAuthors = window.ExitTikTokAuthors || Object.create(null))[{safe_id}] = {safe_body};\n"
    ))
}

pub fn render_stats_js(summary: &ArchiveStatsSummary) -> Result<String, String> {
    let raw = serde_json::to_string_pretty(summary)
        .map_err(|e| format!("Failed to serialize stats summary: {e}"))?;
    Ok(format!(
        "window.ExitTikTokStats = {};\n",
        escape_json_for_js(&raw)
    ))
}

pub fn render_linktree_dataset_js(raw_json: &str) -> Result<String, String> {
    let _: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|e| format!("Linktree research dataset JSON is invalid: {e}"))?;
    Ok(format!(
        "window.ExitTikTokLinktree = {};\n",
        escape_json_for_js(raw_json)
    ))
}

pub fn render_archive_index_js(index: &ArchiveIndex) -> Result<String, String> {
    let raw = serde_json::to_string_pretty(index)
        .map_err(|e| format!("Failed to serialize archive index: {e}"))?;
    Ok(format!(
        "window.ExitTikTokArchive = {};\n",
        escape_json_for_js(&raw)
    ))
}

pub fn render_comment_js(video_id: &str, raw_json: &str) -> Result<String, String> {
    let id_json = serde_json::to_string(video_id)
        .map_err(|e| format!("Failed to serialize comment video id: {e}"))?;
    let _: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|e| format!("Comment JSON for '{video_id}' is invalid: {e}"))?;
    let safe_id = escape_json_for_js(&id_json);
    let safe_body = escape_json_for_js(raw_json);
    Ok(format!(
        "(window.ExitTikTokComments = window.ExitTikTokComments || Object.create(null))[{safe_id}] = {safe_body};\n"
    ))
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
    author_files: &[AuthorFileToPack],
    research_files: &[ResearchFileToPack],
    mut on_progress: FP,
    mut on_validating: FV,
) -> Result<u64, String>
where
    FP: FnMut(ZipPackProgress),
    FV: FnMut(),
{
    if let Some(parent) = final_zip.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create archive dir: {e}"))?;
    }

    let manifest_json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("Failed to serialize manifest: {e}"))?;

    let packed_comment_set: std::collections::HashSet<String> = comment_files
        .iter()
        .map(|c| c.archive_path.clone())
        .collect();
    let packed_author_set: std::collections::HashSet<String> = author_files
        .iter()
        .map(|a| a.archive_path.clone())
        .collect();
    let archive_index = build_archive_index(manifest, &packed_comment_set, &packed_author_set)?;
    let archive_index_js = render_archive_index_js(&archive_index)?;
    let archive_index_bytes = archive_index_js.as_bytes();
    let stats_summary = build_stats_summary(manifest);
    let stats_json = serde_json::to_vec_pretty(&stats_summary)
        .map_err(|e| format!("Failed to serialize statistics summary: {e}"))?;
    let stats_js = render_stats_js(&stats_summary)?;
    let stats_js_bytes = stats_js.as_bytes();

    // Map video_id -> json archive path so we can emit matching classic .js comment scripts.
    let mut comment_id_by_path = std::collections::HashMap::new();
    for col in &manifest.collections {
        for v in &col.videos {
            if let Some(ref cm) = v.comments {
                if let Some(ref p) = cm.path {
                    comment_id_by_path.insert(p.clone(), v.id.clone());
                }
            }
        }
    }

    let mut total_bytes = manifest_json.len() as u64
        + archive_index_bytes.len() as u64
        + stats_json.len() as u64
        + stats_js_bytes.len() as u64;
    let mut total_files = 4usize; // manifest.json + archive-index.js + statistics/summary.{json,js}
    for v in videos {
        total_bytes += std::fs::metadata(&v.disk_path)
            .map(|m| m.len())
            .unwrap_or(0);
        total_files += 1;
    }
    for cf in comment_files {
        let len = std::fs::metadata(&cf.disk_path)
            .map(|m| m.len())
            .unwrap_or(0);
        total_bytes += len * 2; // .json + .js wrapper
        total_files += 2;
    }
    for af in author_files {
        let len = std::fs::metadata(&af.disk_path)
            .map(|m| m.len())
            .unwrap_or(0);
        total_bytes += len * 2; // .json + .js wrapper
        total_files += 2;
    }
    for rf in research_files {
        let len = std::fs::metadata(&rf.disk_path)
            .map(|m| m.len())
            .unwrap_or(0);
        let mult = if rf.archive_path == "research/linktree_dataset.json" {
            2
        } else {
            1
        };
        total_bytes += len * mult;
        total_files += mult as usize;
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

    // 1. Write manifest.json (preserved for external tools and interoperability)
    zip.start_file(format!("{root}/manifest.json"), deflate_opts)
        .map_err(|e| format!("ZIP write error (manifest): {e}"))?;
    zip.write_all(&manifest_json)
        .map_err(|e| format!("ZIP write error (manifest bytes): {e}"))?;
    bytes_written += manifest_json.len() as u64;
    files_packed += 1;
    report(bytes_written, files_packed);

    // 1b. Write archive-index.js (classic script bootstrap for automatic file:// loading)
    zip.start_file(format!("{root}/archive-index.js"), deflate_opts)
        .map_err(|e| format!("ZIP write error (archive-index.js): {e}"))?;
    zip.write_all(archive_index_bytes)
        .map_err(|e| format!("ZIP write error (archive-index.js bytes): {e}"))?;
    bytes_written += archive_index_bytes.len() as u64;
    files_packed += 1;
    report(bytes_written, files_packed);

    // 2. Copy self-contained offline viewer files
    if offline_viewer_dir.exists() {
        let (vb, vf) = add_dir_recursive(
            &mut zip,
            offline_viewer_dir,
            offline_viewer_dir,
            root,
            deflate_opts,
        )?;
        bytes_written += vb;
        files_packed += vf;
        report(bytes_written, files_packed);
    }

    // 3. Stream every processed video into collections/<folder>/<filename>
    let mut buf = vec![0u8; 256 * 1024];
    for item in videos {
        if !is_safe_archive_path(&item.archive_path) {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!(
                "Refusing unsafe archive path: {}",
                item.archive_path
            ));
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

    // 4. Stream every archived comment JSON file AND a lazy classic-script .js wrapper (Deflated)
    for cf in comment_files {
        if !is_safe_archive_path(&cf.archive_path) {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!(
                "Refusing unsafe comment archive path: {}",
                cf.archive_path
            ));
        }
        let raw_comment_json = std::fs::read_to_string(&cf.disk_path).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("Failed to read comments file {:?}: {e}", cf.disk_path)
        })?;
        let raw_bytes = raw_comment_json.as_bytes();

        // 4a. Original JSON file (kept for external tooling & manual folder-open compatibility)
        let entry_name = format!("{root}/{}", cf.archive_path);
        zip.start_file(entry_name, deflate_opts).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (comments header): {e}")
        })?;
        zip.write_all(raw_bytes).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (comments data): {e}")
        })?;
        bytes_written += raw_bytes.len() as u64;
        files_packed += 1;
        report(bytes_written, files_packed);

        // 4b. Classic script wrapper for lazy zero-fetch loading under file://
        let js_rel_path = comment_script_path_for(&cf.archive_path);
        if !is_safe_archive_path(&js_rel_path) {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!(
                "Refusing unsafe comment script path: {js_rel_path}"
            ));
        }
        let video_id = comment_id_by_path
            .get(&cf.archive_path)
            .cloned()
            .unwrap_or_else(|| {
                Path::new(&cf.archive_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unknown")
                    .to_string()
            });
        let wrapper_js = render_comment_js(&video_id, &raw_comment_json).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            e
        })?;
        let js_entry_name = format!("{root}/{js_rel_path}");
        zip.start_file(js_entry_name, deflate_opts).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (comment script header): {e}")
        })?;
        zip.write_all(wrapper_js.as_bytes()).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (comment script data): {e}")
        })?;
        bytes_written += wrapper_js.len() as u64;
        files_packed += 1;
        report(bytes_written, files_packed);
    }

    // 4c. Pack centralized ReplicatedBio author records (.json + lazy classic .js wrapper)
    for af in author_files {
        if !is_safe_archive_path(&af.archive_path) {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!(
                "Refusing unsafe author archive path: {}",
                af.archive_path
            ));
        }
        let raw_author_json = std::fs::read_to_string(&af.disk_path).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("Failed to read author file {:?}: {e}", af.disk_path)
        })?;
        let raw_bytes = raw_author_json.as_bytes();
        let entry_name = format!("{root}/{}", af.archive_path);
        zip.start_file(entry_name, deflate_opts).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (author header): {e}")
        })?;
        zip.write_all(raw_bytes).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (author data): {e}")
        })?;
        bytes_written += raw_bytes.len() as u64;
        files_packed += 1;

        let js_rel_path = comment_script_path_for(&af.archive_path);
        if !is_safe_archive_path(&js_rel_path) {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!("Refusing unsafe author script path: {js_rel_path}"));
        }
        let wrapper_js = render_author_js(&af.author_id, &raw_author_json).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            e
        })?;
        zip.start_file(format!("{root}/{js_rel_path}"), deflate_opts)
            .map_err(|e| {
                let _ = std::fs::remove_file(tmp_zip);
                format!("ZIP write error (author script header): {e}")
            })?;
        zip.write_all(wrapper_js.as_bytes()).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (author script data): {e}")
        })?;
        bytes_written += wrapper_js.len() as u64;
        files_packed += 1;
        report(bytes_written, files_packed);
    }

    // 4d. Pack precomputed statistics summary (.json + classic .js bootstrap)
    zip.start_file(format!("{root}/statistics/summary.json"), deflate_opts)
        .map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (stats json): {e}")
        })?;
    zip.write_all(&stats_json).map_err(|e| {
        let _ = std::fs::remove_file(tmp_zip);
        format!("ZIP write error (stats json bytes): {e}")
    })?;
    bytes_written += stats_json.len() as u64;
    files_packed += 1;
    zip.start_file(format!("{root}/statistics/summary.js"), deflate_opts)
        .map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (stats js): {e}")
        })?;
    zip.write_all(stats_js_bytes).map_err(|e| {
        let _ = std::fs::remove_file(tmp_zip);
        format!("ZIP write error (stats js bytes): {e}")
    })?;
    bytes_written += stats_js_bytes.len() as u64;
    files_packed += 1;
    report(bytes_written, files_packed);

    // 4e. Pack research-grade CSV exports, data dictionary, and Linktree dataset (.json + .js)
    const MAX_RESEARCH_FILE_BYTES: u64 = 64 * 1024 * 1024;
    for rf in research_files {
        if !is_safe_archive_path(&rf.archive_path) || !rf.archive_path.starts_with("research/") {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!(
                "Refusing unsafe research archive path: {}",
                rf.archive_path
            ));
        }
        let r_len = std::fs::metadata(&rf.disk_path)
            .map(|m| m.len())
            .unwrap_or(0);
        if r_len > MAX_RESEARCH_FILE_BYTES {
            let _ = std::fs::remove_file(tmp_zip);
            return Err(format!(
                "Research file exceeds 64 MiB cap: {}",
                rf.archive_path
            ));
        }
        let raw_bytes = std::fs::read(&rf.disk_path).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("Failed to read research file {:?}: {e}", rf.disk_path)
        })?;
        zip.start_file(format!("{root}/{}", rf.archive_path), deflate_opts)
            .map_err(|e| {
                let _ = std::fs::remove_file(tmp_zip);
                format!("ZIP write error (research header): {e}")
            })?;
        zip.write_all(&raw_bytes).map_err(|e| {
            let _ = std::fs::remove_file(tmp_zip);
            format!("ZIP write error (research data): {e}")
        })?;
        bytes_written += raw_bytes.len() as u64;
        files_packed += 1;

        if rf.archive_path == "research/linktree_dataset.json" {
            let raw_str = std::str::from_utf8(&raw_bytes).map_err(|e| {
                let _ = std::fs::remove_file(tmp_zip);
                format!("Research Linktree dataset is not valid UTF-8: {e}")
            })?;
            let wrapper_js = render_linktree_dataset_js(raw_str).map_err(|e| {
                let _ = std::fs::remove_file(tmp_zip);
                e
            })?;
            zip.start_file(format!("{root}/research/linktree_dataset.js"), deflate_opts)
                .map_err(|e| {
                    let _ = std::fs::remove_file(tmp_zip);
                    format!("ZIP write error (linktree dataset js header): {e}")
                })?;
            zip.write_all(wrapper_js.as_bytes()).map_err(|e| {
                let _ = std::fs::remove_file(tmp_zip);
                format!("ZIP write error (linktree dataset js data): {e}")
            })?;
            bytes_written += wrapper_js.len() as u64;
            files_packed += 1;
        }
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
    finished.get_ref().sync_all().map_err(|e| {
        let _ = std::fs::remove_file(tmp_zip);
        format!("Failed to fsync ZIP: {e}")
    })?;
    drop(finished);

    // 5. Mandatory integrity validation BEFORE publishing archive.zip
    on_validating();
    if let Err(e) = validate_archive_zip(
        tmp_zip,
        root,
        videos,
        comment_files,
        author_files,
        research_files,
    ) {
        let _ = std::fs::remove_file(tmp_zip);
        return Err(format!("ZIP validation failed: {e}"));
    }

    // 6. Atomic publish once validated
    std::fs::rename(tmp_zip, final_zip).map_err(|e| {
        let _ = std::fs::remove_file(tmp_zip);
        format!("Failed to move validated ZIP into place: {e}")
    })?;

    let size = std::fs::metadata(final_zip)
        .map_err(|e| format!("Failed to stat final ZIP: {e}"))?
        .len();
    if size == 0 {
        let _ = std::fs::remove_file(final_zip);
        return Err("Final ZIP archive is unexpectedly empty (0 bytes)".to_string());
    }
    Ok(size)
}

/// Re-open and validate a finalized ZIP archive thoroughly:
/// - non-zero size & readable central directory
/// - no duplicate ZIP entry names
/// - required LocalApp HTML/CSS/JS assets present
/// - manifest.json, archive-index.js, statistics/summary.{json,js}, every author.{json,js},
///   and every comment.{json,js} decompress cleanly and contain valid JSON + matching schema
/// - manifest vs archive-index vs statistics counts agree
/// - every packed video, comment, and author entry exists in the ZIP index
pub fn validate_archive_zip(
    zip_path: &Path,
    root: &str,
    videos: &[VideoToPack],
    comment_files: &[CommentFileToPack],
    author_files: &[AuthorFileToPack],
    research_files: &[ResearchFileToPack],
) -> Result<(), String> {
    const MAX_JSON_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
    let meta = std::fs::metadata(zip_path).map_err(|e| format!("Cannot stat archive: {e}"))?;
    if meta.len() == 0 {
        return Err("Archive file is empty".to_string());
    }

    let f = File::open(zip_path).map_err(|e| format!("Cannot reopen archive: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(f).map_err(|e| format!("Corrupt ZIP central directory: {e}"))?;

    let mut entries = std::collections::HashSet::with_capacity(archive.len());
    let mut entries_lower = std::collections::HashSet::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Cannot inspect ZIP entry #{i}: {e}"))?;
        let name = entry.name().to_string();
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(format!("ZIP contains forbidden symlink entry: {name}"));
            }
        }
        if !name.ends_with('/') && !is_safe_archive_path(&name) {
            return Err(format!("Unsafe path inside ZIP entry: {name}"));
        }
        if !entries.insert(name.clone()) {
            return Err(format!("Duplicate ZIP entry detected: {name}"));
        }
        if !entries_lower.insert(name.to_ascii_lowercase()) {
            return Err(format!(
                "Case-insensitive duplicate ZIP entry detected: {name}"
            ));
        }
    }

    let read_entry_capped =
        |arch: &mut zip::ZipArchive<File>, name: &str| -> Result<String, String> {
            let entry = arch
                .by_name(name)
                .map_err(|e| format!("Cannot read ZIP entry '{name}': {e}"))?;
            let mut text = String::new();
            entry
                .take(MAX_JSON_ENTRY_BYTES)
                .read_to_string(&mut text)
                .map_err(|e| format!("Cannot decompress ZIP entry '{name}': {e}"))?;
            Ok(text)
        };

    let manifest_name = format!("{root}/manifest.json");
    if !entries.contains(&manifest_name) {
        return Err("Missing manifest.json in archive".to_string());
    }
    let archive_index_name = format!("{root}/archive-index.js");
    if !entries.contains(&archive_index_name) {
        return Err("Missing archive-index.js in archive".to_string());
    }
    let index_name = format!("{root}/index.html");
    if !entries.contains(&index_name) {
        return Err("Missing offline viewer index.html in archive".to_string());
    }
    for req_asset in [
        "assets/css/app.css",
        "assets/js/app.js",
        "assets/js/authors.js",
        "assets/js/stats.js",
        "assets/js/linktree_stats.js",
    ] {
        let full = format!("{root}/{req_asset}");
        if !entries.contains(&full) {
            return Err(format!(
                "Missing required offline viewer asset in archive: {full}"
            ));
        }
    }

    let manifest_text = read_entry_capped(&mut archive, &manifest_name)?;
    let manifest_val: serde_json::Value = serde_json::from_str(&manifest_text)
        .map_err(|e| format!("manifest.json inside ZIP is invalid JSON: {e}"))?;
    let m_schema = manifest_val["schema_version"].as_u64().unwrap_or(0);
    if m_schema != 3 && m_schema != 4 {
        return Err(format!("Unexpected manifest schema_version: {m_schema}"));
    }

    let idx_text = read_entry_capped(&mut archive, &archive_index_name)?;
    let json_body = idx_text
        .trim()
        .strip_prefix("window.ExitTikTokArchive = ")
        .and_then(|s| s.strip_suffix(';'))
        .ok_or_else(|| "archive-index.js has unexpected bootstrap format".to_string())?;
    let idx_val: serde_json::Value = serde_json::from_str(json_body)
        .map_err(|e| format!("archive-index.js payload is invalid JSON: {e}"))?;
    let i_schema = idx_val["schemaVersion"].as_u64().unwrap_or(0);
    if i_schema != 2 && i_schema != 3 {
        return Err(format!(
            "archive-index.js schemaVersion must be 2 or 3 (got {i_schema})"
        ));
    }
    if idx_val["manifestSchemaVersion"].as_u64() != Some(m_schema) {
        return Err(
            "archive-index.js manifestSchemaVersion does not match manifest.json".to_string(),
        );
    }
    if idx_val["totalCollections"] != manifest_val["total_collections"]
        || idx_val["totalAuthors"] != manifest_val["total_authors"]
        || idx_val["totalVideos"] != manifest_val["total_videos"]
    {
        return Err("archive-index.js counts do not match manifest.json".to_string());
    }

    let stats_json_name = format!("{root}/statistics/summary.json");
    let stats_js_name = format!("{root}/statistics/summary.js");
    if !entries.contains(&stats_json_name) || !entries.contains(&stats_js_name) {
        return Err("Missing statistics summary files in archive".to_string());
    }
    let stats_text = read_entry_capped(&mut archive, &stats_json_name)?;
    let stats_val: serde_json::Value = serde_json::from_str(&stats_text)
        .map_err(|e| format!("statistics/summary.json is invalid JSON: {e}"))?;
    if stats_val["totalCollections"] != manifest_val["total_collections"]
        || stats_val["totalAuthors"] != manifest_val["total_authors"]
    {
        return Err("statistics/summary.json counts do not match manifest.json".to_string());
    }
    let stats_js_text = read_entry_capped(&mut archive, &stats_js_name)?;
    let stats_js_body = stats_js_text
        .trim()
        .strip_prefix("window.ExitTikTokStats = ")
        .and_then(|s| s.strip_suffix(';'))
        .ok_or_else(|| "statistics/summary.js has unexpected bootstrap format".to_string())?;
    let _: serde_json::Value = serde_json::from_str(stats_js_body)
        .map_err(|e| format!("statistics/summary.js payload is invalid JSON: {e}"))?;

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
        let c_text = read_entry_capped(&mut archive, &expected)?;
        let _: serde_json::Value = serde_json::from_str(&c_text)
            .map_err(|e| format!("Comment JSON '{expected}' is invalid: {e}"))?;
        let expected_js = format!("{root}/{}", comment_script_path_for(&cf.archive_path));
        if !entries.contains(&expected_js) {
            return Err(format!(
                "Missing comment script entry in archive: {expected_js}"
            ));
        }
        let cj_text = read_entry_capped(&mut archive, &expected_js)?;
        let Some((_, c_json)) = cj_text.trim().split_once("] = ") else {
            return Err(format!(
                "Comment script '{expected_js}' missing bootstrap assignment"
            ));
        };
        let c_body = c_json
            .strip_suffix(';')
            .ok_or_else(|| format!("Comment script '{expected_js}' missing trailing semicolon"))?;
        let _: serde_json::Value = serde_json::from_str(c_body)
            .map_err(|e| format!("Comment script '{expected_js}' payload is invalid JSON: {e}"))?;
        if !cj_text.contains("window.ExitTikTokComments") {
            return Err(format!(
                "Comment script '{expected_js}' missing bootstrap wrapper"
            ));
        }
    }
    for af in author_files {
        let expected = format!("{root}/{}", af.archive_path);
        if !entries.contains(&expected) {
            return Err(format!("Missing author entry in archive: {expected}"));
        }
        let a_text = read_entry_capped(&mut archive, &expected)?;
        let a_val: serde_json::Value = serde_json::from_str(&a_text)
            .map_err(|e| format!("Author JSON '{expected}' is invalid: {e}"))?;
        if a_val["author_id"].as_str() != Some(af.author_id.as_str()) {
            return Err(format!("Author JSON '{expected}' author_id mismatch"));
        }
        let expected_js = format!("{root}/{}", comment_script_path_for(&af.archive_path));
        if !entries.contains(&expected_js) {
            return Err(format!(
                "Missing author script entry in archive: {expected_js}"
            ));
        }
        let aj_text = read_entry_capped(&mut archive, &expected_js)?;
        let Some((_, a_json)) = aj_text.trim().split_once("] = ") else {
            return Err(format!(
                "Author script '{expected_js}' missing bootstrap assignment"
            ));
        };
        let a_body = a_json
            .strip_suffix(';')
            .ok_or_else(|| format!("Author script '{expected_js}' missing trailing semicolon"))?;
        let _: serde_json::Value = serde_json::from_str(a_body)
            .map_err(|e| format!("Author script '{expected_js}' payload is invalid JSON: {e}"))?;
        if !aj_text.contains("window.ExitTikTokAuthors") {
            return Err(format!(
                "Author script '{expected_js}' missing bootstrap wrapper"
            ));
        }
    }
    for rf in research_files {
        let expected = format!("{root}/{}", rf.archive_path);
        if !entries.contains(&expected) {
            return Err(format!("Missing research entry in archive: {expected}"));
        }
        if rf.archive_path.ends_with(".json") {
            let r_text = read_entry_capped(&mut archive, &expected)?;
            let _: serde_json::Value = serde_json::from_str(&r_text)
                .map_err(|e| format!("Research JSON '{expected}' is invalid: {e}"))?;
        }
        if rf.archive_path == "research/linktree_dataset.json" {
            let expected_js = format!("{root}/research/linktree_dataset.js");
            if !entries.contains(&expected_js) {
                return Err(format!(
                    "Missing Linktree research script entry: {expected_js}"
                ));
            }
            let rj_text = read_entry_capped(&mut archive, &expected_js)?;
            let rj_body = rj_text
                .trim()
                .strip_prefix("window.ExitTikTokLinktree = ")
                .and_then(|s| s.strip_suffix(';'))
                .ok_or_else(|| {
                    "research/linktree_dataset.js has unexpected bootstrap format".to_string()
                })?;
            let _: serde_json::Value = serde_json::from_str(rj_body).map_err(|e| {
                format!("research/linktree_dataset.js payload is invalid JSON: {e}")
            })?;
        }
    }

    if manifest_val["linktree_included"].as_bool() == Some(true) {
        for req_rf in [
            "research/authors.csv",
            "research/linktree_profiles.csv",
            "research/linktree_links.csv",
            "research/platform_summary.csv",
            "research/data_dictionary.json",
            "research/linktree_dataset.json",
            "research/linktree_dataset.js",
        ] {
            let full = format!("{root}/{req_rf}");
            if !entries.contains(&full) {
                return Err(format!(
                    "Missing required research entry in archive: {full}"
                ));
            }
        }
        let author_ids: std::collections::HashSet<&str> = manifest_val["authors"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x["id"].as_str()).collect())
            .unwrap_or_default();
        let ds_text = read_entry_capped(
            &mut archive,
            &format!("{root}/research/linktree_dataset.json"),
        )?;
        let ds_val: serde_json::Value = serde_json::from_str(&ds_text)
            .map_err(|e| format!("research/linktree_dataset.json is invalid JSON: {e}"))?;
        if let Some(profs) = ds_val["profiles"].as_array() {
            if let Some(expected_total) = manifest_val["linktree_profiles_total"].as_u64() {
                if profs.len() as u64 != expected_total {
                    return Err(
                        "linktree_dataset.json profile count does not match manifest.json"
                            .to_string(),
                    );
                }
            }
            for p in profs {
                if let Some(aid) = p["author_id"].as_str() {
                    if !author_ids.is_empty() && !author_ids.contains(aid) {
                        return Err(format!(
                            "Dangling author_id '{aid}' in linktree_dataset.json"
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}

fn sum_dir_bytes(dir: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut files = 0usize;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let p = entry.path();
            if ft.is_dir() {
                let (b, f) = sum_dir_bytes(&p);
                bytes += b;
                files += f;
            } else if ft.is_file() {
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
    let mut entries: Vec<_> = std::fs::read_dir(current_dir)
        .map_err(|e| format!("Failed to read offline viewer dir {:?}: {e}", current_dir))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Dir entry error: {e}"))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let ft = entry
            .file_type()
            .map_err(|e| format!("File type error: {e}"))?;
        if ft.is_symlink() {
            return Err(format!(
                "Refusing symlink inside offline viewer dir: {:?}",
                entry.path()
            ));
        }
        let path = entry.path();
        if ft.is_dir() {
            let (sb, sf) = add_dir_recursive(zip, base_dir, &path, archive_root, opts)?;
            bytes += sb;
            files += sf;
        } else if ft.is_file() {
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
    if p.is_empty()
        || p.starts_with('/')
        || p.starts_with('\\')
        || p.contains('\\')
        || p.contains(':')
        || p.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
                )
        })
    {
        return false;
    }
    !p.split('/').any(|seg| {
        if seg.is_empty() || seg == "." || seg == ".." || seg.ends_with('.') || seg.ends_with(' ') {
            return true;
        }
        let stem = seg.split('.').next().unwrap_or("").to_ascii_uppercase();
        matches!(
            stem.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
    })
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
        assert!(!is_safe_archive_path("file:///etc/passwd"));
        assert!(!is_safe_archive_path("https://evil.com/video.mp4"));
        assert!(!is_safe_archive_path("C:/Windows/win.ini"));
        assert!(!is_safe_archive_path("collections/CON/v1.mp4"));
        assert!(!is_safe_archive_path("collections/NUL.mp4"));
        assert!(!is_safe_archive_path("collections/a\u{202E}4pm.mp4"));
    }

    #[test]
    fn escapes_script_breakout_and_preserves_valid_rfc8259_json() {
        let dangerous =
            "{\"title\":\"</script><script>alert(1)</script><!--x-->\u{2028}\u{2029}\"}";
        let escaped = escape_json_for_js(dangerous);
        assert!(!escaped.contains("</script>"));
        assert!(!escaped.contains("<!--"));
        assert!(!escaped.contains('\u{2028}'));
        assert!(!escaped.contains('\u{2029}'));
        // CRITICAL regression test: escaped JS payload MUST remain valid RFC 8259 JSON!
        let roundtrip: serde_json::Value = serde_json::from_str(&escaped)
            .expect("escape_json_for_js output must remain valid JSON");
        assert_eq!(
            roundtrip["title"].as_str(),
            Some("</script><script>alert(1)</script><!--x-->\u{2028}\u{2029}")
        );

        let cmt_js = render_comment_js("123", r#"{"text":"hi </script><!--comment-->"}"#).unwrap();
        assert!(cmt_js.starts_with("(window.ExitTikTokComments = window.ExitTikTokComments || Object.create(null))[\"123\"] = "));
        assert!(!cmt_js.contains("</script>"));
        assert!(!cmt_js.contains("<!--"));
        assert!(render_comment_js("123", "not json").is_err());

        // Regression test: build_stats_summary must count author-unknown & None & unknown:<vid>
        let m = ArchiveManifest {
            app: "Exit TikTok".into(),
            schema_version: 3,
            generated_at: "2026-12-28T00:00:00Z".into(),
            profile_username: "u".into(),
            profile_url: "https://www.tiktok.com/@u".into(),
            encoding_mode: "preserve_source".into(),
            max_video_size_bytes: None,
            avoid_h265: false,
            comments_included: false,
            authors_included: true,
            linktree_included: false,
            total_collections: 1,
            total_videos: 2,
            collection_memberships: 2,
            total_authors: 0,
            authors_complete: 0,
            authors_failed: 0,
            linktree_profiles_total: 0,
            linktree_links_total: 0,
            failed_videos: 0,
            total_text_comments: 0,
            total_replies: 0,
            authors: vec![],
            collections: vec![ManifestCollection {
                id: "c1".into(),
                name: "C1".into(),
                folder_name: "C1".into(),
                is_favorites: false,
                position: 1,
                video_count: 2,
                videos: vec![
                    ManifestVideo {
                        id: "v1".into(),
                        filename: "v1.mp4".into(),
                        relative_path: "collections/C1/v1.mp4".into(),
                        title: "t".into(),
                        description: None,
                        uploader: None,
                        author_id: None,
                        published_at: None,
                        published_at_precision: Some("unknown".into()),
                        hashtags: vec![],
                        position: 1,
                        duration_secs: Some(10.0),
                        resolution: None,
                        file_size_bytes: 100,
                        original_size_bytes: None,
                        codecs: None,
                        size_limit_enforced: false,
                        audio_transcoded: false,
                        warnings: vec![],
                        comments: None,
                    },
                    ManifestVideo {
                        id: "v2".into(),
                        filename: "v2.mp4".into(),
                        relative_path: "collections/C1/v2.mp4".into(),
                        title: "t2".into(),
                        description: None,
                        uploader: None,
                        author_id: Some("author-unknown".into()),
                        published_at: None,
                        published_at_precision: Some("unknown".into()),
                        hashtags: vec![],
                        position: 2,
                        duration_secs: Some(10.0),
                        resolution: None,
                        file_size_bytes: 200,
                        original_size_bytes: None,
                        codecs: None,
                        size_limit_enforced: false,
                        audio_transcoded: false,
                        warnings: vec![],
                        comments: None,
                    },
                ],
            }],
        };
        let s = build_stats_summary(&m);
        assert_eq!(s.unknown_author_videos, 2);
        assert_eq!(s.missing_date_videos, 2);
        assert_eq!(s.unique_videos, 2);
        assert_eq!(s.collection_memberships, 2);
    }

    #[test]
    fn packs_manifest_v2_video_and_comments_json() {
        let dir = std::env::temp_dir().join(format!("exit-tiktok-zip-{}", uuid::Uuid::new_v4()));
        let viewer_dir = dir.join("viewer");
        std::fs::create_dir_all(viewer_dir.join("assets/css")).unwrap();
        std::fs::create_dir_all(viewer_dir.join("assets/js")).unwrap();
        std::fs::write(viewer_dir.join("index.html"), b"<html></html>").unwrap();
        std::fs::write(viewer_dir.join("assets/css/app.css"), b"body{}").unwrap();
        std::fs::write(viewer_dir.join("assets/js/app.js"), b"").unwrap();
        std::fs::write(viewer_dir.join("assets/js/authors.js"), b"").unwrap();
        std::fs::write(viewer_dir.join("assets/js/stats.js"), b"").unwrap();
        std::fs::write(viewer_dir.join("assets/js/linktree_stats.js"), b"").unwrap();

        let vid_file = dir.join("v1.mp4");
        std::fs::write(&vid_file, b"fake-mp4-data").unwrap();
        let cmt_file = dir.join("123.json");
        std::fs::write(&cmt_file, br#"{"schema_version":1,"comments":[]}"#).unwrap();

        let tmp_zip = dir.join("out.zip.part");
        let final_zip = dir.join("out.zip");

        let manifest = ArchiveManifest {
            app: "Exit TikTok".to_string(),
            schema_version: 4,
            generated_at: "2026-12-27T14:00:00Z".to_string(),
            profile_username: "demo".to_string(),
            profile_url: "https://www.tiktok.com/@demo".to_string(),
            encoding_mode: "preserve_source".to_string(),
            max_video_size_bytes: None,
            avoid_h265: false,
            comments_included: true,
            authors_included: true,
            linktree_included: true,
            total_collections: 1,
            total_videos: 1,
            collection_memberships: 1,
            total_authors: 1,
            authors_complete: 1,
            authors_failed: 0,
            linktree_profiles_total: 0,
            linktree_links_total: 0,
            failed_videos: 0,
            total_text_comments: 0,
            total_replies: 0,
            authors: vec![ManifestAuthorSummary {
                id: "author-001".to_string(),
                tiktok_user_id: Some("999".to_string()),
                username: Some("demo".to_string()),
                display_name: Some("Demo Creator".to_string()),
                profile_path: "authors/author-001.json".to_string(),
                profile_url: Some("https://www.tiktok.com/@demo".to_string()),
                verified: Some(false),
                status: "complete".to_string(),
                has_bio: true,
                link_count: 1,
                archived_video_count: 1,
                collection_count: 1,
            }],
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
                    description: Some("Demo #rust".to_string()),
                    uploader: Some("demo".to_string()),
                    author_id: Some("author-001".to_string()),
                    published_at: Some("2026-12-01T12:00:00Z".to_string()),
                    published_at_precision: Some("timestamp".to_string()),
                    hashtags: vec!["rust".to_string()],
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

        let author_file = dir.join("author-001.json");
        std::fs::write(
            &author_file,
            br#"{"schema_version":1,"author_id":"author-001","bio":"Hi </script>","links":[]}"#,
        )
        .unwrap();
        let lt_dataset_file = dir.join("linktree_dataset.json");
        std::fs::write(
            &lt_dataset_file,
            br#"{"schema_version":2,"profiles":[],"snapshots":[],"diffs":[]}"#,
        )
        .unwrap();
        let lt_csv_file = dir.join("linktree_profiles.csv");
        std::fs::write(&lt_csv_file, b"snapshot_id,author_id\r\n").unwrap();
        let auth_csv = dir.join("authors.csv");
        std::fs::write(&auth_csv, b"author_id\r\n").unwrap();
        let links_csv = dir.join("linktree_links.csv");
        std::fs::write(&links_csv, b"link_id\r\n").unwrap();
        let plat_csv = dir.join("platform_summary.csv");
        std::fs::write(&plat_csv, b"platform\r\n").unwrap();
        let dict_json = dir.join("data_dictionary.json");
        std::fs::write(&dict_json, br#"{"schema_version":2}"#).unwrap();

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
            &[AuthorFileToPack {
                author_id: "author-001".to_string(),
                archive_path: "authors/author-001.json".to_string(),
                disk_path: author_file,
            }],
            &[
                ResearchFileToPack {
                    archive_path: "research/authors.csv".to_string(),
                    disk_path: auth_csv,
                },
                ResearchFileToPack {
                    archive_path: "research/linktree_profiles.csv".to_string(),
                    disk_path: lt_csv_file,
                },
                ResearchFileToPack {
                    archive_path: "research/linktree_links.csv".to_string(),
                    disk_path: links_csv,
                },
                ResearchFileToPack {
                    archive_path: "research/platform_summary.csv".to_string(),
                    disk_path: plat_csv,
                },
                ResearchFileToPack {
                    archive_path: "research/data_dictionary.json".to_string(),
                    disk_path: dict_json,
                },
                ResearchFileToPack {
                    archive_path: "research/linktree_dataset.json".to_string(),
                    disk_path: lt_dataset_file,
                },
            ],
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
        assert!(validate_archive_zip(&bad, "Exit-TikTok-Archive", &[], &[], &[], &[]).is_err());

        let f = File::open(&final_zip).unwrap();
        let mut archive = zip::ZipArchive::new(f).unwrap();
        let names: Vec<String> = archive.file_names().map(ToString::to_string).collect();
        assert!(names.contains(&"Exit-TikTok-Archive/manifest.json".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/archive-index.js".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/collections/Tech/video-001.mp4".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/comments/123.json".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/comments/123.js".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/authors/author-001.json".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/authors/author-001.js".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/statistics/summary.json".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/statistics/summary.js".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/research/linktree_dataset.json".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/research/linktree_dataset.js".to_string()));
        assert!(names.contains(&"Exit-TikTok-Archive/research/linktree_profiles.csv".to_string()));

        // Verify archive-index.js contents and relative paths
        let mut idx_text = String::new();
        archive
            .by_name("Exit-TikTok-Archive/archive-index.js")
            .unwrap()
            .read_to_string(&mut idx_text)
            .unwrap();
        let json_part = idx_text
            .trim()
            .strip_prefix("window.ExitTikTokArchive = ")
            .unwrap()
            .strip_suffix(';')
            .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(json_part).unwrap();
        assert_eq!(parsed["schemaVersion"], 3);
        assert_eq!(
            parsed["linktreeDatasetScriptPath"],
            "./research/linktree_dataset.js"
        );
        assert_eq!(
            parsed["authors"][0]["profileScriptPath"],
            "./authors/author-001.js"
        );
        assert_eq!(
            parsed["collections"][0]["videos"][0]["authorId"],
            "author-001"
        );
        assert_eq!(
            parsed["collections"][0]["videos"][0]["path"],
            "./collections/Tech/video-001.mp4"
        );
        assert_eq!(
            parsed["collections"][0]["videos"][0]["comments"]["scriptPath"],
            "./comments/123.js"
        );
        assert_eq!(parsed["collections"][0]["videos"][0]["width"], 720);
        assert_eq!(parsed["collections"][0]["videos"][0]["height"], 1280);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
