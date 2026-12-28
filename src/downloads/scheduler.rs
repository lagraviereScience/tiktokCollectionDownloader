use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rand::Rng;
use serde::Serialize;
use tokio::sync::{Mutex, Notify};
use tokio_util::sync::CancellationToken;

use crate::config::HARD_MAX_DOWNLOADS;
use crate::downloads::ytdlp::{DownloadError, DownloadErrorKind};

#[derive(Debug, Clone, Serialize)]
pub struct DownloadMetricsSnapshot {
    pub active_downloads: usize,
    pub queued_downloads: usize,
    pub configured_max_downloads: usize,
    pub effective_max_downloads: usize,
    pub max_per_origin: usize,
    pub max_observed_active: usize,
    pub start_interval_ms: u64,
    pub adaptive_extra_delay_ms: u64,
    pub succeeded: u64,
    pub failed: u64,
    pub http_429_count: u64,
    pub http_403_count: u64,
    pub retry_count: u64,
    pub bytes_downloaded: u64,
    pub avg_download_ms: u64,
    pub avg_speed_kbps: u64,
}

#[derive(Default)]
struct SchedulerState {
    /// Round-robin user order queue
    user_order: VecDeque<String>,
    /// Per-user FIFO queue of pending download entries
    queues: HashMap<String, VecDeque<PendingDownload>>,
    active_global: usize,
    active_per_origin: HashMap<String, usize>,
    max_observed_active: usize,
    effective_limit: usize,
    consecutive_successes: u32,
    consecutive_429s: u32,
    extra_delay_ms: u64,
    cooldown_until: Option<Instant>,
    last_start_at: Option<Instant>,
}

struct PendingDownload {
    origin: String,
    cancel: CancellationToken,
    grant: tokio::sync::oneshot::Sender<DownloadPermit>,
}

/// RAII slot held for the entire duration of an active download (including subprocess lifetime).
/// Automatically decrements global and per-origin counters when dropped — even on cancellation or panic!
pub struct DownloadPermit {
    scheduler: Arc<DownloadSchedulerInner>,
    origin: String,
}

impl Drop for DownloadPermit {
    fn drop(&mut self) {
        let sched = self.scheduler.clone();
        let origin = self.origin.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                sched.release_slot(&origin).await;
            });
        }
    }
}

struct DownloadSchedulerInner {
    max_global: usize,
    max_per_origin: usize,
    base_interval_ms: u64,
    backoff_base_secs: u64,
    backoff_max_secs: u64,
    max_retries: u32,
    state: Mutex<SchedulerState>,
    notify: Notify,
    succeeded: AtomicU64,
    failed: AtomicU64,
    http_429_count: AtomicU64,
    http_403_count: AtomicU64,
    retry_count: AtomicU64,
    bytes_downloaded: AtomicU64,
    total_download_ms: AtomicU64,
    active_atomic: AtomicUsize,
}

impl DownloadSchedulerInner {
    async fn release_slot(&self, origin: &str) {
        {
            let mut st = self.state.lock().await;
            st.active_global = st.active_global.saturating_sub(1);
            if let Some(cnt) = st.active_per_origin.get_mut(origin) {
                *cnt = cnt.saturating_sub(1);
                if *cnt == 0 {
                    st.active_per_origin.remove(origin);
                }
            }
            self.active_atomic
                .store(st.active_global, Ordering::Relaxed);
        }
        self.notify.notify_one();
    }

    fn compute_backoff(&self, attempt: u32, rate_limited: bool) -> Duration {
        let shift = attempt.min(6);
        let mult = if rate_limited { 2u64 } else { 1u64 };
        let exp_secs = self
            .backoff_base_secs
            .saturating_mul(1u64 << shift)
            .saturating_mul(mult)
            .min(self.backoff_max_secs);
        let jitter_ms = rand::thread_rng().gen_range(100..=750);
        Duration::from_secs(exp_secs) + Duration::from_millis(jitter_ms)
    }

    async fn record_success(&self, bytes: u64, elapsed_ms: u64) {
        self.succeeded.fetch_add(1, Ordering::Relaxed);
        self.bytes_downloaded.fetch_add(bytes, Ordering::Relaxed);
        self.total_download_ms
            .fetch_add(elapsed_ms, Ordering::Relaxed);

        let mut st = self.state.lock().await;
        st.consecutive_successes += 1;
        st.consecutive_429s = 0;

        // Cautiously restore concurrency after sustained clean downloads
        if st.consecutive_successes >= 10 {
            st.consecutive_successes = 0;
            if st.effective_limit < self.max_global {
                st.effective_limit += 1;
                tracing::info!(
                    effective_max_downloads = st.effective_limit,
                    "TikTok responses healthy; stepping adaptive download concurrency up"
                );
            }
            if st.extra_delay_ms > 0 {
                st.extra_delay_ms = st.extra_delay_ms.saturating_sub(250);
            }
        }
    }

    async fn record_error(&self, err: &DownloadError) {
        let mut st = self.state.lock().await;
        st.consecutive_successes = 0;
        match err.kind {
            DownloadErrorKind::RateLimited => {
                self.http_429_count.fetch_add(1, Ordering::Relaxed);
                st.consecutive_429s += 1;
                let prev = st.effective_limit;
                st.effective_limit = (st.effective_limit / 2).max(1);
                st.extra_delay_ms = (st.extra_delay_ms + 750).min(5_000);
                let cooldown = self.compute_backoff(st.consecutive_429s.saturating_sub(1), true);
                let target = Instant::now() + cooldown;
                st.cooldown_until = Some(match st.cooldown_until {
                    Some(existing) if existing > target => existing,
                    _ => target,
                });
                tracing::warn!(
                    prev_limit = prev,
                    new_limit = st.effective_limit,
                    extra_delay_ms = st.extra_delay_ms,
                    cooldown_ms = cooldown.as_millis() as u64,
                    "HTTP 429 rate limit detected; reducing download concurrency and applying cooldown"
                );
            }
            DownloadErrorKind::Forbidden => {
                self.http_403_count.fetch_add(1, Ordering::Relaxed);
                st.extra_delay_ms = (st.extra_delay_ms + 250).min(5_000);
            }
            DownloadErrorKind::Transient | DownloadErrorKind::Permanent => {}
        }
    }
}

#[derive(Clone)]
pub struct DownloadScheduler {
    inner: Arc<DownloadSchedulerInner>,
}

impl DownloadScheduler {
    pub fn new(
        max_global: usize,
        max_per_origin: usize,
        base_interval_ms: u64,
        backoff_base_secs: u64,
        backoff_max_secs: u64,
        max_retries: u32,
    ) -> Self {
        let clamped_global = max_global.clamp(1, HARD_MAX_DOWNLOADS);
        let clamped_origin = max_per_origin.clamp(1, clamped_global);

        let inner = Arc::new(DownloadSchedulerInner {
            max_global: clamped_global,
            max_per_origin: clamped_origin,
            base_interval_ms,
            backoff_base_secs: backoff_base_secs.max(1),
            backoff_max_secs: backoff_max_secs.max(backoff_base_secs.max(1)),
            max_retries,
            state: Mutex::new(SchedulerState {
                effective_limit: clamped_global,
                ..Default::default()
            }),
            notify: Notify::new(),
            succeeded: AtomicU64::new(0),
            failed: AtomicU64::new(0),
            http_429_count: AtomicU64::new(0),
            http_403_count: AtomicU64::new(0),
            retry_count: AtomicU64::new(0),
            bytes_downloaded: AtomicU64::new(0),
            total_download_ms: AtomicU64::new(0),
            active_atomic: AtomicUsize::new(0),
        });

        let sched = Self { inner };
        sched.spawn_dispatcher();
        sched
    }

    pub fn max_retries(&self) -> u32 {
        self.inner.max_retries
    }

    pub fn backoff_delay(&self, attempt: u32, rate_limited: bool) -> Duration {
        self.inner.compute_backoff(attempt, rate_limited)
    }

    fn spawn_dispatcher(&self) {
        let inner = self.inner.clone();
        tokio::spawn(async move {
            loop {
                let wait_dur = {
                    let mut st = inner.state.lock().await;
                    let now = Instant::now();

                    // Drop any cancelled entries from the queues promptly
                    let users: Vec<String> = st.user_order.iter().cloned().collect();
                    for u in users {
                        if let Some(q) = st.queues.get_mut(&u) {
                            q.retain(|item| !item.cancel.is_cancelled() && !item.grant.is_closed());
                            if q.is_empty() {
                                st.queues.remove(&u);
                            }
                        }
                    }
                    let active_users: Vec<String> = st
                        .user_order
                        .iter()
                        .filter(|u| st.queues.contains_key(*u))
                        .cloned()
                        .collect();
                    st.user_order = active_users.into();

                    if st.user_order.is_empty() {
                        None
                    } else if let Some(cd) = st.cooldown_until {
                        if cd > now {
                            Some(cd.duration_since(now))
                        } else {
                            st.cooldown_until = None;
                            dispatch_one(&inner, &mut st, now)
                        }
                    } else {
                        dispatch_one(&inner, &mut st, now)
                    }
                };

                match wait_dur {
                    Some(d) => {
                        tokio::select! {
                            _ = tokio::time::sleep(d) => {}
                            _ = inner.notify.notified() => {}
                        }
                    }
                    None => {
                        inner.notify.notified().await;
                    }
                }
            }
        });
    }

    /// Fairly acquire a global + per-origin download slot for `(user_id, origin)`.
    /// Returns `None` if `cancel` is triggered before the slot is granted.
    pub async fn acquire(
        &self,
        user_id: &str,
        origin: &str,
        cancel: &CancellationToken,
    ) -> Option<DownloadPermit> {
        if cancel.is_cancelled() {
            return None;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        {
            let mut st = self.inner.state.lock().await;
            let q = st.queues.entry(user_id.to_string()).or_default();
            q.push_back(PendingDownload {
                origin: origin.to_string(),
                cancel: cancel.clone(),
                grant: tx,
            });
            if !st.user_order.iter().any(|u| u == user_id) {
                st.user_order.push_back(user_id.to_string());
            }
        }
        self.inner.notify.notify_one();

        tokio::select! {
            res = rx => res.ok(),
            _ = cancel.cancelled() => {
                self.inner.notify.notify_one();
                None
            }
        }
    }

    pub async fn record_success(&self, bytes: u64, elapsed_ms: u64) {
        self.inner.record_success(bytes, elapsed_ms).await;
    }

    pub async fn record_error(&self, err: &DownloadError) {
        self.inner.record_error(err).await;
    }

    pub fn record_retry(&self) {
        self.inner.retry_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_permanent_failure(&self) {
        self.inner.failed.fetch_add(1, Ordering::Relaxed);
    }

    pub async fn snapshot(&self) -> DownloadMetricsSnapshot {
        let st = self.inner.state.lock().await;
        let queued: usize = st.queues.values().map(|q| q.len()).sum();
        let succeeded = self.inner.succeeded.load(Ordering::Relaxed);
        let bytes = self.inner.bytes_downloaded.load(Ordering::Relaxed);
        let total_ms = self.inner.total_download_ms.load(Ordering::Relaxed);
        let avg_download_ms = if succeeded > 0 {
            total_ms / succeeded
        } else {
            0
        };
        let avg_speed_kbps = if total_ms > 0 {
            (bytes.saturating_mul(8)) / total_ms
        } else {
            0
        };

        DownloadMetricsSnapshot {
            active_downloads: st.active_global,
            queued_downloads: queued,
            configured_max_downloads: self.inner.max_global,
            effective_max_downloads: st.effective_limit,
            max_per_origin: self.inner.max_per_origin,
            max_observed_active: st.max_observed_active,
            start_interval_ms: self.inner.base_interval_ms,
            adaptive_extra_delay_ms: st.extra_delay_ms,
            succeeded,
            failed: self.inner.failed.load(Ordering::Relaxed),
            http_429_count: self.inner.http_429_count.load(Ordering::Relaxed),
            http_403_count: self.inner.http_403_count.load(Ordering::Relaxed),
            retry_count: self.inner.retry_count.load(Ordering::Relaxed),
            bytes_downloaded: bytes,
            avg_download_ms,
            avg_speed_kbps,
        }
    }
}

/// Attempt to dispatch one eligible pending download in strict round-robin user order.
/// Returns `Some(sleep_duration)` when pacing or capacity prevents immediate dispatch.
fn dispatch_one(
    inner: &Arc<DownloadSchedulerInner>,
    st: &mut SchedulerState,
    now: Instant,
) -> Option<Duration> {
    if st.active_global >= st.effective_limit {
        return Some(Duration::from_millis(50));
    }

    let min_gap = Duration::from_millis(inner.base_interval_ms.saturating_add(st.extra_delay_ms));
    if let Some(last) = st.last_start_at {
        let elapsed = now.saturating_duration_since(last);
        if elapsed < min_gap {
            return Some(min_gap - elapsed);
        }
    }

    let n_users = st.user_order.len();
    for _ in 0..n_users {
        let Some(uid) = st.user_order.pop_front() else {
            break;
        };
        let mut dispatched = false;
        let mut keep_user = false;

        if let Some(q) = st.queues.get_mut(&uid) {
            if let Some(pos) = q.iter().position(|item| {
                let cur_origin = st.active_per_origin.get(&item.origin).copied().unwrap_or(0);
                cur_origin < inner.max_per_origin
            }) {
                let item = q.remove(pos).unwrap();
                if !item.cancel.is_cancelled() && !item.grant.is_closed() {
                    let origin = item.origin.clone();
                    st.active_global += 1;
                    *st.active_per_origin.entry(origin.clone()).or_insert(0) += 1;
                    if st.active_global > st.max_observed_active {
                        st.max_observed_active = st.active_global;
                    }
                    st.last_start_at = Some(now);
                    inner
                        .active_atomic
                        .store(st.active_global, Ordering::Relaxed);

                    let permit = DownloadPermit {
                        scheduler: inner.clone(),
                        origin,
                    };
                    if item.grant.send(permit).is_err() {
                        // Receiver dropped synchronously; roll back immediately
                        st.active_global = st.active_global.saturating_sub(1);
                        if let Some(c) = st.active_per_origin.get_mut(&item.origin) {
                            *c = c.saturating_sub(1);
                            if *c == 0 {
                                st.active_per_origin.remove(&item.origin);
                            }
                        }
                        inner
                            .active_atomic
                            .store(st.active_global, Ordering::Relaxed);
                    } else {
                        dispatched = true;
                    }
                }
            }
            if !q.is_empty() {
                keep_user = true;
            } else {
                st.queues.remove(&uid);
            }
        }

        if keep_user {
            st.user_order.push_back(uid);
        }

        if dispatched {
            // Wake promptly for next slot if more room & items remain
            if !st.user_order.is_empty() && st.active_global < st.effective_limit {
                return Some(min_gap.max(Duration::from_millis(1)));
            }
            return None;
        }
    }

    // All queued users are currently capped by per-origin limit
    Some(Duration::from_millis(50))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn enforces_global_ceiling_of_20_and_per_origin_limit() {
        let sched = DownloadScheduler::new(99, 3, 0, 1, 5, 2);
        let snap0 = sched.snapshot().await;
        assert_eq!(snap0.configured_max_downloads, 20);
        assert_eq!(snap0.max_per_origin, 3);

        let cancel = CancellationToken::new();
        let active = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();

        for i in 0..15 {
            let s = sched.clone();
            let c = cancel.clone();
            let a = active.clone();
            let m = max_seen.clone();
            let user = format!("user-{}", i % 3);
            handles.push(tokio::spawn(async move {
                let _permit = s.acquire(&user, "www.tiktok.com", &c).await.unwrap();
                let cur = a.fetch_add(1, Ordering::SeqCst) + 1;
                m.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(35)).await;
                a.fetch_sub(1, Ordering::SeqCst);
                s.record_success(1000, 35).await;
            }));
        }

        for h in handles {
            h.await.unwrap();
        }
        assert!(max_seen.load(Ordering::SeqCst) <= 3);
        let snap = sched.snapshot().await;
        assert_eq!(snap.succeeded, 15);
        assert_eq!(snap.active_downloads, 0);
    }

    #[tokio::test]
    async fn http_429_reduces_effective_concurrency_and_recovers() {
        let sched = DownloadScheduler::new(8, 8, 0, 1, 2, 2);
        assert_eq!(sched.snapshot().await.effective_max_downloads, 8);

        sched
            .record_error(&DownloadError {
                kind: DownloadErrorKind::RateLimited,
                message: "HTTP Error 429: Too Many Requests".to_string(),
            })
            .await;

        let snap = sched.snapshot().await;
        assert_eq!(snap.effective_max_downloads, 4);
        assert_eq!(snap.http_429_count, 1);
        assert!(snap.adaptive_extra_delay_ms >= 750);

        for _ in 0..10 {
            sched.record_success(500, 100).await;
        }
        let snap2 = sched.snapshot().await;
        assert_eq!(snap2.effective_max_downloads, 5);
    }

    #[tokio::test]
    async fn cancellation_skips_queued_download() {
        let sched = DownloadScheduler::new(1, 1, 0, 1, 2, 1);
        let c1 = CancellationToken::new();
        let c2 = CancellationToken::new();

        let p1 = sched.acquire("u1", "www.tiktok.com", &c1).await.unwrap();
        let s2 = sched.clone();
        let c2_clone = c2.clone();
        let wait_task =
            tokio::spawn(async move { s2.acquire("u2", "www.tiktok.com", &c2_clone).await });

        tokio::time::sleep(Duration::from_millis(20)).await;
        c2.cancel();
        let res = tokio::time::timeout(Duration::from_secs(2), wait_task)
            .await
            .unwrap()
            .unwrap();
        assert!(res.is_none());
        drop(p1);
    }
}
