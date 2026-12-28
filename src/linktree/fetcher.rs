use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use reqwest::Client;
use serde::Serialize;
use tokio::sync::{Mutex, Notify, Semaphore};

use crate::authors::ssrf::{
    build_safe_client, fetch_conditional_safe_with_policy, normalize_host, validate_external_url,
    MAX_HTML_RESPONSE_BYTES,
};
use crate::linktree::models::{
    canonicalize_linktree_key, make_snapshot_id, rekey_snapshot, LinktreeExtractionStatus,
    LinktreeProfileSnapshot,
};
use crate::linktree::parser::parse_linktree_document;
use crate::linktree::{CLASSIFIER_VERSION, PARSER_VERSION};

const MAX_CACHE_ENTRIES: usize = 512;
const COMPLETE_CACHE_TTL: Duration = Duration::from_secs(3600);
const DEGRADED_CACHE_TTL: Duration = Duration::from_secs(300);
const MAX_TRANSIENT_RETRIES: usize = 1;

#[derive(Debug, Clone)]
pub struct CachedLinktreeEntry {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub cached_at: Instant,
    pub ttl: Duration,
    pub snapshot: LinktreeProfileSnapshot,
}

#[derive(Default)]
struct CacheInner {
    entries: HashMap<String, CachedLinktreeEntry>,
    order: VecDeque<String>,
}

/// Bounded LRU/TTL Linktree cache scoped by `(user_scope, canonical_url)` to avoid
/// unbounded RAM growth, permanent pinning of degraded parses, and cross-user leakage.
pub struct LinktreeCache {
    inner: Mutex<CacheInner>,
    max_entries: usize,
}

impl Default for LinktreeCache {
    fn default() -> Self {
        Self::new(MAX_CACHE_ENTRIES)
    }
}

impl LinktreeCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            inner: Mutex::new(CacheInner::default()),
            max_entries: max_entries.max(1),
        }
    }

    pub async fn get(&self, key: &str) -> Option<CachedLinktreeEntry> {
        let mut inner = self.inner.lock().await;
        let entry = inner.entries.get(key)?.clone();
        inner.order.retain(|k| k != key);
        inner.order.push_back(key.to_string());
        Some(entry)
    }

    pub async fn put(&self, key: String, entry: CachedLinktreeEntry) {
        let mut inner = self.inner.lock().await;
        inner.order.retain(|k| k != &key);
        if inner.entries.len() >= self.max_entries && !inner.entries.contains_key(&key) {
            if let Some(oldest) = inner.order.pop_front() {
                inner.entries.remove(&oldest);
            }
        }
        inner.order.push_back(key.clone());
        inner.entries.insert(key, entry);
    }
}

#[allow(dead_code)] // Metrics snapshot API exposed for diagnostics/tests.
#[derive(Debug, Clone, Serialize)]
pub struct LinktreeMetricsSnapshot {
    pub profiles_processed: u64,
    pub links_extracted: u64,
    pub http_requests: u64,
    pub cache_hits: u64,
    pub not_modified_304: u64,
    pub coalesced_waiters: u64,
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
    coalesced_waiters: AtomicU64,
    failures: AtomicU64,
    access_denied_403: AtomicU64,
    rate_limited_429: AtomicU64,
    total_latency_ms: AtomicU64,
    total_parse_ms: AtomicU64,
}

impl LinktreeMetrics {
    #[allow(dead_code)] // Metrics snapshot API exposed for diagnostics/tests.
    pub fn snapshot(&self) -> LinktreeMetricsSnapshot {
        let profiles = self.profiles_processed.load(Ordering::Relaxed);
        let links = self.links_extracted.load(Ordering::Relaxed);
        let reqs = self.http_requests.load(Ordering::Relaxed);
        let hits = self.cache_hits.load(Ordering::Relaxed);
        let not_mod = self.not_modified_304.load(Ordering::Relaxed);
        let coal = self.coalesced_waiters.load(Ordering::Relaxed);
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
            coalesced_waiters: coal,
            failures: fails,
            access_denied_403: denied,
            rate_limited_429: rl,
            avg_latency_ms: if reqs > 0 {
                lat as f64 / reqs as f64
            } else {
                0.0
            },
            avg_parse_ms: if profiles > 0 {
                parse as f64 / profiles as f64
            } else {
                0.0
            },
            cache_hit_rate: if profiles > 0 {
                (hits + not_mod + coal) as f64 / profiles as f64
            } else {
                0.0
            },
            failure_rate: if profiles > 0 {
                fails as f64 / profiles as f64
            } else {
                0.0
            },
            http_requests_per_profile: if profiles > 0 {
                reqs as f64 / profiles as f64
            } else {
                0.0
            },
        }
    }
}

/// Shared, paced, bounded-cached, singleflight, SSRF-safe Linktree fetcher.
/// Strictly respects Linktree's responses (NO stealth/CAPTCHA bypass/cookies/TLS spoofing).
#[derive(Clone)]
pub struct LinktreeFetcher {
    client: Option<Client>,
    sem: Arc<Semaphore>,
    next_start: Arc<Mutex<Instant>>,
    cooldown_until: Arc<Mutex<Instant>>,
    min_interval: Duration,
    cache: Arc<LinktreeCache>,
    in_flight: Arc<Mutex<HashMap<String, Arc<Notify>>>>,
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
            cooldown_until: Arc::new(Mutex::new(Instant::now())),
            min_interval: Duration::from_millis(start_interval_ms),
            cache: Arc::new(LinktreeCache::default()),
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            metrics: Arc::new(LinktreeMetrics::default()),
        }
    }

    #[allow(dead_code)] // Metrics snapshot API exposed for diagnostics/tests.
    pub fn metrics(&self) -> LinktreeMetricsSnapshot {
        self.metrics.snapshot()
    }

    pub async fn fetch_profile(
        &self,
        scope: &str,
        author_id: &str,
        author_key: &str,
        raw_url: &str,
        use_cache: bool,
    ) -> LinktreeProfileSnapshot {
        let now_str = Utc::now().to_rfc3339();
        let Ok(parsed_url) = validate_external_url(raw_url) else {
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::InvalidUrl,
                None,
                "Invalid or blocked Linktree URL.",
                now_str,
            );
        };
        let host = normalize_host(parsed_url.host_str().unwrap_or(""));
        if host != "linktr.ee" && host != "www.linktr.ee" {
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::InvalidUrl,
                None,
                "URL is not a Linktree profile.",
                now_str,
            );
        }
        // Always upgrade plain http://linktr.ee to https://linktr.ee
        let canonical = canonicalize_linktree_key(&parsed_url);
        let cache_key = format!("{scope}|{canonical}");

        // Singleflight coalescing: wait for an in-flight request for the exact same (scope, canonical_url).
        let leader_notify = if use_cache {
            loop {
                if let Some(c) = self.cache.get(&cache_key).await {
                    if c.cached_at.elapsed() < c.ttl && c.snapshot.status.is_successfully_analyzed()
                    {
                        self.metrics
                            .profiles_processed
                            .fetch_add(1, Ordering::Relaxed);
                        self.metrics.cache_hits.fetch_add(1, Ordering::Relaxed);
                        return rekey_snapshot(
                            c.snapshot, author_id, author_key, &now_str, None, "cache",
                        );
                    }
                }
                let maybe_wait = {
                    let mut inflight = self.in_flight.lock().await;
                    if let Some(existing) = inflight.get(&cache_key) {
                        Some(existing.clone())
                    } else {
                        let n = Arc::new(Notify::new());
                        inflight.insert(cache_key.clone(), n.clone());
                        drop(inflight);
                        break Some(n);
                    }
                };
                if let Some(waiter) = maybe_wait {
                    waiter.notified().await;
                    self.metrics
                        .coalesced_waiters
                        .fetch_add(1, Ordering::Relaxed);
                    // Re-check cache once leader finishes
                    if let Some(c) = self.cache.get(&cache_key).await {
                        if c.snapshot.status.is_successfully_analyzed() {
                            self.metrics
                                .profiles_processed
                                .fetch_add(1, Ordering::Relaxed);
                            self.metrics.cache_hits.fetch_add(1, Ordering::Relaxed);
                            return rekey_snapshot(
                                c.snapshot, author_id, author_key, &now_str, None, "cache",
                            );
                        }
                    }
                    // Leader failed; proceed as new attempt once.
                    break None;
                }
            }
        } else {
            None
        };

        let result = self
            .fetch_and_parse_inner(
                &cache_key, &canonical, author_id, author_key, raw_url, use_cache, &now_str,
            )
            .await;

        if let Some(n) = leader_notify {
            self.in_flight.lock().await.remove(&cache_key);
            n.notify_waiters();
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_and_parse_inner(
        &self,
        cache_key: &str,
        canonical_url: &str,
        author_id: &str,
        author_key: &str,
        raw_url: &str,
        use_cache: bool,
        now_str: &str,
    ) -> LinktreeProfileSnapshot {
        let stale_cached = if use_cache {
            self.cache.get(cache_key).await
        } else {
            None
        };

        let Some(ref client) = self.client else {
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::NetworkFailure,
                None,
                "HTTP client unavailable.",
                now_str.to_string(),
            );
        };

        // Respect global rate-limit cooldown + pacing gate BEFORE acquiring semaphore permit
        let sleep_dur = {
            let cooldown = *self.cooldown_until.lock().await;
            let mut next = self.next_start.lock().await;
            let cur = Instant::now();
            let earliest = if cooldown > cur { cooldown } else { cur };
            let target = if *next > earliest { *next } else { earliest };
            *next = target + self.min_interval;
            target.saturating_duration_since(cur)
        };
        if !sleep_dur.is_zero() {
            tokio::time::sleep(sleep_dur).await;
        }

        let Ok(_permit) = self.sem.acquire().await else {
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::NetworkFailure,
                None,
                "Fetcher shutdown.",
                now_str.to_string(),
            );
        };

        let if_none_match = stale_cached.as_ref().and_then(|c| c.etag.as_deref());
        let if_modified_since = stale_cached
            .as_ref()
            .and_then(|c| c.last_modified.as_deref());

        let mut last_err: Option<String> = None;
        let mut fetched_opt = None;
        for attempt in 0..=MAX_TRANSIENT_RETRIES {
            let started = Instant::now();
            self.metrics.http_requests.fetch_add(1, Ordering::Relaxed);
            let res = fetch_conditional_safe_with_policy(
                client,
                canonical_url,
                MAX_HTML_RESPONSE_BYTES,
                if_none_match,
                if_modified_since,
                Some(|h: &str| h == "linktr.ee" || h == "www.linktr.ee"),
            )
            .await;
            self.metrics
                .total_latency_ms
                .fetch_add(started.elapsed().as_millis() as u64, Ordering::Relaxed);

            match res {
                Ok(f) if f.status >= 500 && attempt < MAX_TRANSIENT_RETRIES => {
                    last_err = Some(format!("Linktree returned HTTP {}.", f.status));
                    tokio::time::sleep(Duration::from_millis(600)).await;
                }
                Ok(f) => {
                    fetched_opt = Some(f);
                    break;
                }
                Err(e) if e == "Request timed out" && attempt < MAX_TRANSIENT_RETRIES => {
                    last_err = Some(e);
                    tokio::time::sleep(Duration::from_millis(600)).await;
                }
                Err(e) => {
                    last_err = Some(e);
                    break;
                }
            }
        }

        let Some(fetched) = fetched_opt else {
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::NetworkFailure,
                None,
                last_err.as_deref().unwrap_or("Linktree network failure."),
                now_str.to_string(),
            );
        };

        if fetched.status == 304 {
            if let Some(mut c) = stale_cached {
                c.cached_at = Instant::now();
                if fetched.etag.is_some() {
                    c.etag = fetched.etag;
                }
                if fetched.last_modified.is_some() {
                    c.last_modified = fetched.last_modified;
                }
                self.cache.put(cache_key.to_string(), c.clone()).await;
                self.metrics
                    .profiles_processed
                    .fetch_add(1, Ordering::Relaxed);
                self.metrics
                    .not_modified_304
                    .fetch_add(1, Ordering::Relaxed);
                return rekey_snapshot(
                    c.snapshot,
                    author_id,
                    author_key,
                    now_str,
                    Some(304),
                    "not_modified_304",
                );
            }
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::NetworkFailure,
                Some(304),
                "Received HTTP 304 without a valid cached snapshot.",
                now_str.to_string(),
            );
        }

        if fetched.status == 403 {
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            self.metrics
                .access_denied_403
                .fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::AccessDenied,
                Some(403),
                "Linktree returned HTTP 403 (access denied to automated client).",
                now_str.to_string(),
            );
        }
        if fetched.status == 429 {
            let wait_secs = fetched.retry_after_secs.unwrap_or(10);
            let mut cd = self.cooldown_until.lock().await;
            let until = Instant::now() + Duration::from_secs(wait_secs);
            if until > *cd {
                *cd = until;
            }
            drop(cd);
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            self.metrics
                .rate_limited_429
                .fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::RateLimited,
                Some(429),
                &format!("Linktree returned HTTP 429 (cooldown {wait_secs}s)."),
                now_str.to_string(),
            );
        }
        if fetched.status == 404 || fetched.status == 410 {
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::NotFound,
                Some(fetched.status),
                &format!(
                    "Linktree profile returned HTTP {} (not found).",
                    fetched.status
                ),
                now_str.to_string(),
            );
        }
        if fetched.status >= 400 {
            self.metrics
                .profiles_processed
                .fetch_add(1, Ordering::Relaxed);
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
            return error_snapshot(
                author_id,
                author_key,
                raw_url,
                LinktreeExtractionStatus::TemporarilyUnavailable,
                Some(fetched.status),
                &format!("Linktree returned HTTP {}.", fetched.status),
                now_str.to_string(),
            );
        }

        let parse_start = Instant::now();
        let outcome = parse_linktree_document(
            author_id,
            author_key,
            &fetched.final_url,
            &fetched.body,
            Some(fetched.status),
            fetched.etag.clone(),
            fetched.last_modified.clone(),
            Some("live_fetch"),
        );
        self.metrics
            .total_parse_ms
            .fetch_add(parse_start.elapsed().as_millis() as u64, Ordering::Relaxed);
        self.metrics
            .profiles_processed
            .fetch_add(1, Ordering::Relaxed);
        self.metrics
            .links_extracted
            .fetch_add(outcome.snapshot.link_count as u64, Ordering::Relaxed);

        if outcome.snapshot.status.is_successfully_analyzed() {
            let ttl = if outcome.snapshot.status == LinktreeExtractionStatus::Complete {
                COMPLETE_CACHE_TTL
            } else {
                DEGRADED_CACHE_TTL
            };
            self.cache
                .put(
                    cache_key.to_string(),
                    CachedLinktreeEntry {
                        etag: fetched.etag,
                        last_modified: fetched.last_modified,
                        cached_at: Instant::now(),
                        ttl,
                        snapshot: outcome.snapshot.clone(),
                    },
                )
                .await;
        } else {
            self.metrics.failures.fetch_add(1, Ordering::Relaxed);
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
        ingest_source: "live_fetch".to_string(),
        parser_version: PARSER_VERSION.to_string(),
        classifier_version: CLASSIFIER_VERSION.to_string(),
        strategies_attempted: Vec::new(),
        truncated: false,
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
        notes: Vec::new(),
        source_fragment_json: None,
        links: Vec::new(),
    }
}
