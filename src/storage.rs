use std::path::{Path, PathBuf};
use tokio::fs;

use crate::errors::AppError;

#[derive(Debug, Clone)]
pub struct Storage {
    root: PathBuf,
}

impl Storage {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    #[allow(dead_code)]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub async fn ensure_base_dirs(&self) -> Result<(), AppError> {
        for sub in ["database", "users", "temporary", "configuration"] {
            fs::create_dir_all(self.root.join(sub)).await?;
        }
        Ok(())
    }

    pub fn user_dir(&self, user_id: &str) -> Result<PathBuf, AppError> {
        validate_id(user_id, "user_id")?;
        Ok(self.root.join("users").join(user_id))
    }

    pub fn job_dir(&self, user_id: &str, job_id: &str) -> Result<PathBuf, AppError> {
        validate_id(job_id, "job_id")?;
        Ok(self.user_dir(user_id)?.join("jobs").join(job_id))
    }

    pub fn job_downloads_dir(&self, user_id: &str, job_id: &str) -> Result<PathBuf, AppError> {
        Ok(self.job_dir(user_id, job_id)?.join("downloads"))
    }

    pub fn job_processed_dir(&self, user_id: &str, job_id: &str) -> Result<PathBuf, AppError> {
        Ok(self.job_dir(user_id, job_id)?.join("processed"))
    }

    pub fn job_manifest_dir(&self, user_id: &str, job_id: &str) -> Result<PathBuf, AppError> {
        Ok(self.job_dir(user_id, job_id)?.join("manifest"))
    }

    pub fn job_archive_path(&self, user_id: &str, job_id: &str) -> Result<PathBuf, AppError> {
        Ok(self.job_dir(user_id, job_id)?.join("archive.zip"))
    }

    pub fn job_archive_tmp_path(&self, user_id: &str, job_id: &str) -> Result<PathBuf, AppError> {
        Ok(self.job_dir(user_id, job_id)?.join("archive.zip.part"))
    }

    pub async fn ensure_job_dirs(&self, user_id: &str, job_id: &str) -> Result<(), AppError> {
        fs::create_dir_all(self.job_downloads_dir(user_id, job_id)?).await?;
        fs::create_dir_all(self.job_processed_dir(user_id, job_id)?).await?;
        fs::create_dir_all(self.job_manifest_dir(user_id, job_id)?).await?;
        Ok(())
    }

    pub async fn remove_job_dir(&self, user_id: &str, job_id: &str) -> Result<(), AppError> {
        let dir = self.job_dir(user_id, job_id)?;
        if dir.exists() {
            fs::remove_dir_all(&dir).await?;
        }
        Ok(())
    }

    pub async fn remove_user_dir(&self, user_id: &str) -> Result<(), AppError> {
        let dir = self.user_dir(user_id)?;
        if dir.exists() {
            fs::remove_dir_all(&dir).await?;
        }
        Ok(())
    }
}

fn validate_id(id: &str, label: &str) -> Result<(), AppError> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::BadRequest(format!("Invalid {label}")));
    }
    Ok(())
}

/// Sanitize a TikTok collection name or video filename into a safe filesystem component.
/// Prevents path traversal, hidden files, reserved names, and excessive length.
pub fn sanitize_path_component(input: &str, fallback: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_chars));
    let mut last_sep = false;

    for ch in input.trim().chars() {
        let safe = match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '-',
            c if c.is_control() => continue,
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if safe == '-' || safe == ' ' {
            if !out.is_empty() && !last_sep {
                out.push(safe);
                last_sep = true;
            }
        } else {
            out.push(safe);
            last_sep = false;
        }
        if out.chars().count() >= max_chars {
            break;
        }
    }

    let cleaned = out.trim_matches(|c: char| c == ' ' || c == '-' || c == '.');
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        fallback.to_string()
    } else {
        cleaned.to_string()
    }
}

/// Allocate a unique folder name inside a collection set while preserving order and readability.
pub fn unique_folder_name(base: &str, used: &mut std::collections::HashSet<String>) -> String {
    let sanitized = sanitize_path_component(base, "Collection", 64);
    let key = sanitized.to_lowercase();
    if used.insert(key) {
        return sanitized;
    }
    for i in 2..10000 {
        let candidate = format!("{sanitized} ({i})");
        if used.insert(candidate.to_lowercase()) {
            return candidate;
        }
    }
    format!("{sanitized}-{}", uuid::Uuid::new_v4().simple())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_blocks_traversal_and_symbols() {
        assert_eq!(sanitize_path_component("../../etc/passwd", "col", 64), "etc-passwd");
        assert_eq!(sanitize_path_component("...", "col", 64), "col");
        assert_eq!(sanitize_path_component("  music: stuff?  ", "col", 64), "music-stuff");
        assert_eq!(sanitize_path_component("café 2026", "col", 64), "café 2026");
    }

    #[test]
    fn unique_folder_deduplicates_case_insensitively() {
        let mut used = std::collections::HashSet::new();
        assert_eq!(unique_folder_name("Music", &mut used), "Music");
        assert_eq!(unique_folder_name("music", &mut used), "music (2)");
        assert_eq!(unique_folder_name("MUSIC", &mut used), "MUSIC (3)");
    }
}
