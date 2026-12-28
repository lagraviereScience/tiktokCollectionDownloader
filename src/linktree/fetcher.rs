use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use reqwest::Client;
use serde::Serialize;
use tokio::sync::{Mutex, Semaphore};

use crate::authors::ssrf::{
    build_safe_client, normalize_host, validate_external_url, MAX_HTML_RESPONSE_BYTES,
};
use crate::linktree::models::{
    make_snapshot_id, LinktreeExtractionStatus, LinktreeProfileSnapshot,
};
use crate::linktree::parser::parse_linktree_document;
use crate::linktree::PARSER_VERSION;

#[derive(Debug, Clone)]
pub struct CachedLinktreeEntry {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub snapshot: LinktreeProfileSnapshot,
}

#[derive(Default)]
pub struct LinktreeCache {
    entries: Mutex<HashMap<String, CachedLinktreeEntry>>,
}

impl LinktreeCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get(&self, url: &str) -> Option<CachedLinktreeEntry> {
        self.entries.lock().await.get(url).cloned()
    }

    pub async fn put(&self, url: String, entry: CachedLinktreeEntry) {
        self.entries.lock().await.insert(url, entry);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LinktreeMetricsSnapshot {
    pub profiles_processed: u64,
    pub links_extracted: u64,
    pub http_requests: u64,
    pub cache_hits: u64,
    pub not_modified_304: u64,
    pub failures: u64,
    pub access_denied_403: u64,
    pub rate_limited_429: u64,
    pub avg_latency_ms: f64,
    pub avg_parse_ms: f64,
    pub cache_hit_rate: f64,
    pub failure_rate: f64,
    pub http_requests_per_profile: f64,
}

#[derive(Default)]
pub struct LinktreeMetrics {
    profiles_processed: AtomicU64,
    links_extracted: AtomicU64,
    http_requests: AtomicU64,
    cache_hits: AtomicU64,
    not_modified_304: AtomicU64,
    failures: AtomicU64,
    access_denied_403: AtomicU64,
    rate_limited_429: AtomicU64,
    total_latency_ms: AtomicU64,
    total_parse_ms: AtomicU64,
}

impl LinktreeMetrics {
    pub fn snapshot(&self) -> LinktreeMetricsSnapshot {
        let profiles = self.profiles_processed.load(Ordering::Relaxed);
        let links = self.links_extracted.load(Ordering::Relaxed);
        let reqs = self.http_requests.load(Ordering::Relaxed);
        let hits = self.cache_hits.load(Ordering::Relaxed);
        let not_mod = self.not_modified_304.load(Ordering::Relaxed);
        let fails = self.failures.load(Ordering::Relaxed);
        let denied = self.access_denied_403.load(Ordering::Relaxed);
        let rl = self.rate_limited_429.load(Ordering::Relaxed);
        let lat = self.total_latency_ms.load(Ordering::Relaxed);
        let parse = self.total_parse_ms.load(Ordering::Relaxed);

        LinktreeMetricsSnapshot {
            profiles_processed: profiles,
            links_extracted: links,
            http_requests: reqs,
            cache_hits: hits,
            not_modified_304: not_mod,
            failures: fails,
            access_denied_403: denied,
            rate_limited_429: rl,
            avg_latency_ms: if reqs > 0 { lat as f64 / reqs as f64 } else { 0.0 },
            avg_parse_ms: if profiles > 0 { parse as f64 / profiles as f64 } else { 0.0 },
            cache_hit_rate: if profiles > 0 { (hits + not_mod) as f64 / profiles as f64 } else { 0.0 },
            failure_rate: if profiles > 0 { fails as f64 / profiles as f64 } else { 0.0 },
            http_requests_per_profile: if profiles > 0 { reqs as f64 / profiles as f64 } else { 0.0 },
        }
    }
}

/// Shared, paced, cached, SSRF-safe Linktree fetcher.
/// Respects Linktree's restrictions strictly (NO stealth/CAPTCHA bypass/cookie stealing/TLS spoofing).
#[derive(Clone)]
pub struct LinktreeFetcher {
    client: Option<Client>,
    sem: Arc<Semaphore>,
    next_start: Arc<Mutex<Instant>>,
    min_interval: Duration,
    cache: Arc<LinktreeCache>,
    metrics: Arc<LinktreeMetrics>,
}

impl LinktreeFetcher {
    pub fn new(max_concurrency: usize, start_interval_ms: u64) -> Self {
        let client = build_safe_client()
            .map_err(|e| tracing::warn!("linktree safe client init failed: {e}"))
            .ok();
        Self {
            client,
            sem: Arc::new(Semaphore::new(max_concurrency.max(1))),
            next_start: Arc::new(Mutex::new(Instant::now())),
            min_interval: Duration::from_millis(start_interval_ms),
            cache: Arc::new(LinktreeCache::new()),
            metrics: Arc::new(LinktreeMetrics::new()),
        }
    }

    pub fn metrics(&self) -> LinktreeMetricsSnapshot {
        self.metrics.snapshot()
    }

    pub async fn fetch_profile(
        &self,
        author_id: &str,
        author_key: &str,
        raw_url: &str,
        use_cache: bool,
    ) -> LinktreeProfileSnapshot {
        let now = Utc::now().to_rfc3339();
        let Ok(parsed_url) = validate_external_url(raw_url) else {
            self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::InvalidUrl,
                None,
                "Invalid or blocked Linktree URL.",
                now,
            );
        };
        let host = normalize_host(parsed_url.host_str().unwrap_or(""));
        if host != "linktr.ee" && host != "www.linktr.ee" {
            self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::InvalidUrl,
                None,
                "URL is not a Linktree profile.",
                now,
            );
        }
        let cache_key = parsed_url.to_string();

        // Check in-memory cache first
        let cached = if use_cache {
            self.cache.get(&cache_key).await
        } else {
            None
        };
        if let Some(ref c) = cached {
            if c.snapshot.status.is_successfully_analyzed() {
                self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
                self.metrics.cache_hits.fetch_add(1, Ordering::Relaxed);
                let mut cloned = c.snapshot.clone();
                cloned.author_id = author_id.to_string();
                cloned.author_key = author_key.to_string();
                for l in &mut cloned.links {
                    l.author_id = author_id.to_string();
                }
                return cloned;
            }
        }

        let Some(ref client) = self.client else {
            self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::NetworkFailure,
                None,
                "HTTP client unavailable.",
                now,
            );
        };

        let Ok(_permit) = self.sem.acquire().await else {
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::NetworkFailure,
                None,
                "Fetcher shutdown.",
                now,
            );
        };

        // Per-domain pacing gate
        if !self.min_interval.is_zero() {
            let sleep_dur = {
                let mut next = self.next_start.lock().await;
                let cur = Instant::now();
                let target = if *next > cur { *next } else { cur };
                *next = target + self.min_interval;
                target.saturating_duration_since(cur)
            };
            if !sleep_dur.is_zero() {
                tokio::time::sleep(sleep_dur).await;
            }
        }

        let mut req = client
            .get(parsed_url.clone())
            .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
            .header("Accept-Language", "en-US,en;q=0.9")
            .header("Accept-Encoding", "identity");
        if let Some(ref c) = cached {
            if let Some(ref etag) = c.etag {
                req = req.header("If-None-Match", etag);
            }
            if let Some(ref lm) = c.last_modified {
                req = req.header("If-Modified-Since", lm);
            }
        }

        let started = Instant::now();
        self.metrics.http_requests.fetch_add(1, Ordering::Relaxed);
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                self.metrics
                    .total_latency_ms
                    .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
                self.metrics.failures.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(url = %parsed_url, error = %e, "Linktree network error");
                let msg = if e.is_timeout() {
                    "Linktree request timed out."
                } else {
                    "Linktree network connection failed."
                };
                return error_snapshot(
                    author_id,
                    author_key,
                    raw_url,
                    LinktreeExtractionStatus::NetworkFailure,
                    None,
                    msg,
                    now,
                );
            }
        };

        let status_code = resp.status().as_u16();
        let etag = resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        let last_modified = resp
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);

        if status_code == 304 {
            self.metrics
                .total_latency_ms
                .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);
            if let Some(c) = cached {
                self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
                self.metrics.not_modified_304.fetch_add(1, Ordering::Relaxed);
                let mut cloned = c.snapshot;
                cloned.author_id = author_id.to_string();
                cloned.author_key = author_key.to_string();
                cloned.extracted_at = now;
                cloned.http_status = Some(304);
                for l in &mut cloned.links {
                    l.author_id = author_id.to_string();
                }
                return cloned;
            }
        }

        if status_code == 403 {
            self.metrics
                .total_latency_ms
                .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);
            self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            self.metrics.access_denied_403.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::AccessDenied,
                Some(403),
                "Linktree returned HTTP 403 (access denied to automated client).",
                now,
            );
        }
        if status_code == 429 {
            self.metrics
                .total_latency_ms
                .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);
            self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            self.metrics.rate_limited_429.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::RateLimited,
                Some(429),
                "Linktree returned HTTP 429 (rate limited).",
                now,
            );
        }
        if status_code >= 400 {
            self.metrics
                .total_latency_ms
                .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);
            self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::TemporarilyUnavailable,
                Some(status_code),
                &format!("Linktree returned HTTP {status_code}."),
                now,
            );
        }

        // Body read capped at MAX_HTML_RESPONSE_BYTES
        let mut buf = Vec::new();
        let mut r = resp;
        while let Ok(Some(chunk)) = r.chunk().await {
            if buf.len().saturating_add(chunk.len()) > MAX_HTML_RESPONSE_BYTES {
                self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
                self.metrics.failures.fetch_add(1, Ordering::Relaxed);
                return error_snapshot(
                    author_id,
                    author_key,
                    raw_url,
                    LinktreeExtractionStatus::ParseFailure,
                    Some(status_code),
                    "Linktree response exceeded 2 MiB limit.",
                    now,
                );
            }
            buf.extend_from_slice(&chunk);
        }
        self.metrics
            .total_latency_ms
            .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);

        let body = String::from_utf8_lossy(&buf).into_owned();
        let parse_start = Instant::now();
        let outcome = parse_linktree_document(
            author_id,
            author_key,
            raw_url,
            &body,
            Some(status_code),
            etag.clone(),
            last_modified.clone(),
            None,
        );
        self.metrics
            .total_parse_ms
            .fetch_add(parse_start.elapsed().as_millis() as u64, Ordering::Relaxed);
        self.metrics.profiles_processed.fetch_add(1, Ordering::Relaxed);
        self.metrics
            .links_extracted
            .fetch_add(outcome.snapshot.link_count as u64, Ordering::Relaxed);
        if !outcome.snapshot.status.is_successfully_analyzed() {
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
        } else {
            self.cache
                .put(
                    cache_key,
                    CachedLinktreeEntry {
                        etag,
                        last_modified,
                        snapshot: outcome.snapshot.clone(),
                    },
                )
                .await;
        }
        outcome.snapshot
    }
}

fn error_snapshot(
    author_id: &str,
    author_key: &str,
    original_url: &str,
    status: LinktreeExtractionStatus,
    http_status: Option<u16>,
    warning: &str,
    extracted_at: String,
) -> LinktreeProfileSnapshot {
    let id = make_snapshot_id(author_key, original_url, &extracted_at);
    LinktreeProfileSnapshot {
        id,
        author_id: author_id.to_string(),
        author_key: author_key.to_string(),
        original_url: original_url.to_string(),
        canonical_url: None,
        provider: "linktree".to_string(),
        username: None,
        display_name: None,
        bio_description: None,
        is_verified: None,
        has_page_password: None,
        has_sensitive_content: None,
        country: None,
        locale: None,
        vertical: None,
        tier: None,
        linktree_created_at: None,
        linktree_updated_at: None,
        extracted_at,
        last_successful_at: None,
        status,
        extraction_method: "none".to_string(),
        parser_version: PARSER_VERSION.to_string(),
        http_status,
        etag: None,
        last_modified: None,
        content_sha256: None,
        completeness: 0.0,
        link_count: 0,
        unique_destination_count: 0,
        duplicate_link_count: 0,
        social_link_count: 0,
        warnings: vec![warning.to_string()],
        source_fragment_json: None,
        links: Vec::new(),
    }
}

impl LinktreeMetrics {
    pub fn new() -> Self {
        Self::default()
    }
}
