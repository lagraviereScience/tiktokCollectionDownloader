use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rand::Rng;
use serde::Serialize;
use tokio::sync::{Mutex, Notify};
use tokio_util::sync::CancellationToken;

use crate::comments::models::{CommentError, CommentErrorKind};

#[derive(Debug, Clone, Serialize)]
pub struct CommentMetricsSnapshot {
    pub active_requests: usize,
    pub queued_requests: usize,
    pub configured_max_concurrency: usize,
    pub effective_max_concurrency: usize,
    pub start_interval_ms: u64,
    pub adaptive_extra_delay_ms: u64,
    pub requests_succeeded: u64,
    pub requests_failed: u64,
    pub http_429_count: u64,
    pub http_403_count: u64,
    pub retry_count: u64,
    pub videos_archived: u64,
    pub text_comments_retained: u64,
    pub replies_retained: u64,
    pub media_only_skipped: u64,
}

#[derive(Default)]
struct SchedulerState {
    user_order: VecDeque<String>,
    queues: HashMap<String, VecDeque<PendingRequest>>,
    active_global: usize,
    effective_limit: usize,
    consecutive_successes: u32,
    consecutive_429s: u32,
    extra_delay_ms: u64,
    cooldown_until: Option<Instant>,
    last_start_at: Option<Instant>,
}

struct PendingRequest {
    cancel: CancellationToken,
    grant: tokio::sync::oneshot::Sender<CommentPermit>,
}

/// RAII permit held for one outbound TikTok comment API request.
pub struct CommentPermit {
    inner: Arc<CommentSchedulerInner>,
}

impl Drop for CommentPermit {
    fn drop(&mut self) {
        let inner = self.inner.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                inner.release().await;
            });
        }
    }
}

struct CommentSchedulerInner {
    max_global: usize,
    base_interval_ms: u64,
    backoff_base_secs: u64,
    backoff_max_secs: u64,
    max_retries: u32,
    state: Mutex<SchedulerState>,
    notify: Notify,
    active_atomic: AtomicUsize,
    requests_succeeded: AtomicU64,
    requests_failed: AtomicU64,
    http_429_count: AtomicU64,
    http_403_count: AtomicU64,
    retry_count: AtomicU64,
    videos_archived: AtomicU64,
    text_comments_retained: AtomicU64,
    replies_retained: AtomicU64,
    media_only_skipped: AtomicU64,
}

impl CommentSchedulerInner {
    async fn release(&self) {
        {
            let mut st = self.state.lock().await;
            st.active_global = st.active_global.saturating_sub(1);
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
        let jitter_ms = rand::thread_rng().gen_range(150..=850);
        Duration::from_secs(exp_secs) + Duration::from_millis(jitter_ms)
    }

    async fn record_request_success(&self) {
        self.requests_succeeded.fetch_add(1, Ordering::Relaxed);
        let mut st = self.state.lock().await;
        st.consecutive_successes += 1;
        st.consecutive_429s = 0;
        if st.consecutive_successes >= 15 {
            st.consecutive_successes = 0;
            if st.effective_limit < self.max_global {
                st.effective_limit += 1;
            }
            if st.extra_delay_ms > 0 {
                st.extra_delay_ms = st.extra_delay_ms.saturating_sub(200);
            }
        }
    }

    async fn record_request_error(&self, err: &CommentError) {
        let mut st = self.state.lock().await;
        st.consecutive_successes = 0;
        match err.kind {
            CommentErrorKind::RateLimited => {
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
                    "comment endpoint HTTP 429; reducing comment concurrency and applying cooldown"
                );
            }
            CommentErrorKind::Forbidden => {
                self.http_403_count.fetch_add(1, Ordering::Relaxed);
                st.extra_delay_ms = (st.extra_delay_ms + 250).min(5_000);
            }
            _ => {}
        }
    }
}

/// Bounded, fair, adaptive global scheduler for public TikTok comment API requests.
/// Does NOT share or consume video compression slots (`active_compression_operations <= 8`).
#[derive(Clone)]
pub struct CommentScheduler {
    inner: Arc<CommentSchedulerInner>,
}

impl CommentScheduler {
    pub fn new(
        max_global: usize,
        base_interval_ms: u64,
        backoff_base_secs: u64,
        backoff_max_secs: u64,
        max_retries: u32,
    ) -> Self {
        let clamped_global = max_global.clamp(1, 32);
        let inner = Arc::new(CommentSchedulerInner {
            max_global: clamped_global,
            base_interval_ms,
            backoff_base_secs: backoff_base_secs.max(1),
            backoff_max_secs: backoff_max_secs.max(backoff_base_secs.max(1)),
            max_retries,
            state: Mutex::new(SchedulerState {
                effective_limit: clamped_global,
                ..Default::default()
            }),
            notify: Notify::new(),
            active_atomic: AtomicUsize::new(0),
            requests_succeeded: AtomicU64::new(0),
            requests_failed: AtomicU64::new(0),
            http_429_count: AtomicU64::new(0),
            http_403_count: AtomicU64::new(0),
            retry_count: AtomicU64::new(0),
            videos_archived: AtomicU64::new(0),
            text_comments_retained: AtomicU64::new(0),
            replies_retained: AtomicU64::new(0),
            media_only_skipped: AtomicU64::new(0),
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

                    let users: Vec<String> = st.user_order.iter().cloned().collect();
                    for u in users {
                        if let Some(q) = st.queues.get_mut(&u) {
                            q.retain(|item| !item.cancel.is_cancelled() && !item.grant.is_closed());
                            if q.is_empty() {
                                st.queues.remove(&u);
                            }
                        }
                    }
                    let alive: Vec<String> = st
                        .user_order
                        .iter()
                        .filter(|u| st.queues.contains_key(*u))
                        .cloned()
                        .collect();
                    st.user_order = alive.into();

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

    pub async fn acquire(
        &self,
        user_id: &str,
        cancel: &CancellationToken,
    ) -> Option<CommentPermit> {
        if cancel.is_cancelled() {
            return None;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        {
            let mut st = self.inner.state.lock().await;
            let q = st.queues.entry(user_id.to_string()).or_default();
            q.push_back(PendingRequest {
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

    pub async fn record_request_success(&self) {
        self.inner.record_request_success().await;
    }

    pub async fn record_request_error(&self, err: &CommentError) {
        self.inner.record_request_error(err).await;
    }

    pub fn record_retry(&self) {
        self.inner.retry_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_request_failure(&self) {
        self.inner.requests_failed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_video_archived(
        &self,
        text_retained: usize,
        replies_retained: usize,
        media_skipped: usize,
    ) {
        self.inner.videos_archived.fetch_add(1, Ordering::Relaxed);
        self.inner
            .text_comments_retained
            .fetch_add(text_retained as u64, Ordering::Relaxed);
        self.inner
            .replies_retained
            .fetch_add(replies_retained as u64, Ordering::Relaxed);
        self.inner
            .media_only_skipped
            .fetch_add(media_skipped as u64, Ordering::Relaxed);
    }

    pub async fn snapshot(&self) -> CommentMetricsSnapshot {
        let st = self.inner.state.lock().await;
        let queued: usize = st.queues.values().map(|q| q.len()).sum();
        CommentMetricsSnapshot {
            active_requests: st.active_global,
            queued_requests: queued,
            configured_max_concurrency: self.inner.max_global,
            effective_max_concurrency: st.effective_limit,
            start_interval_ms: self.inner.base_interval_ms,
            adaptive_extra_delay_ms: st.extra_delay_ms,
            requests_succeeded: self.inner.requests_succeeded.load(Ordering::Relaxed),
            requests_failed: self.inner.requests_failed.load(Ordering::Relaxed),
            http_429_count: self.inner.http_429_count.load(Ordering::Relaxed),
            http_403_count: self.inner.http_403_count.load(Ordering::Relaxed),
            retry_count: self.inner.retry_count.load(Ordering::Relaxed),
            videos_archived: self.inner.videos_archived.load(Ordering::Relaxed),
            text_comments_retained: self.inner.text_comments_retained.load(Ordering::Relaxed),
            replies_retained: self.inner.replies_retained.load(Ordering::Relaxed),
            media_only_skipped: self.inner.media_only_skipped.load(Ordering::Relaxed),
        }
    }
}

fn dispatch_one(
    inner: &Arc<CommentSchedulerInner>,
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
            if let Some(item) = q.pop_front() {
                if !item.cancel.is_cancelled() && !item.grant.is_closed() {
                    st.active_global += 1;
                    st.last_start_at = Some(now);
                    inner
                        .active_atomic
                        .store(st.active_global, Ordering::Relaxed);
                    let permit = CommentPermit {
                        inner: inner.clone(),
                    };
                    if item.grant.send(permit).is_err() {
                        st.active_global = st.active_global.saturating_sub(1);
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
            if !st.user_order.is_empty() && st.active_global < st.effective_limit {
                return Some(min_gap.max(Duration::from_millis(1)));
            }
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn clamps_concurrency_and_throttles_on_429() {
        let sched = CommentScheduler::new(99, 0, 1, 2, 2);
        assert_eq!(sched.snapshot().await.configured_max_concurrency, 32);
        sched
            .record_request_error(&CommentError::new(
                CommentErrorKind::RateLimited,
                "HTTP 429",
            ))
            .await;
        let snap = sched.snapshot().await;
        assert_eq!(snap.effective_max_concurrency, 16);
        assert_eq!(snap.http_429_count, 1);
    }

    #[tokio::test]
    async fn allows_20_concurrent_permits_and_caps_global_limit() {
        let sched = CommentScheduler::new(20, 0, 1, 2, 2);
        let cancel = CancellationToken::new();
        let mut permits = Vec::with_capacity(20);

        for i in 0..20 {
            let user = format!("user-{}", i % 3);
            let permit =
                tokio::time::timeout(Duration::from_secs(2), sched.acquire(&user, &cancel))
                    .await
                    .expect("acquire should not time out within global limit")
                    .expect("permit should be granted");
            permits.push(permit);
        }

        let snap = sched.snapshot().await;
        assert_eq!(snap.configured_max_concurrency, 20);
        assert_eq!(snap.effective_max_concurrency, 20);
        assert_eq!(snap.active_requests, 20);

        // A 21st request across any user must wait until a slot is released.
        let sched_21 = sched.clone();
        let cancel_21 = cancel.clone();
        let waiter =
            tokio::spawn(async move { sched_21.acquire("user-overflow", &cancel_21).await });
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(
            !waiter.is_finished(),
            "21st permit must block while 20 are active"
        );
        assert_eq!(sched.snapshot().await.queued_requests, 1);

        // Releasing one permit allows the 21st to proceed without exceeding 20 active.
        drop(permits.pop());
        let p21 = tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .expect("21st waiter should complete once a slot frees")
            .expect("waiter task should succeed")
            .expect("21st permit should be granted");
        assert_eq!(sched.snapshot().await.active_requests, 20);
        drop(p21);
        drop(permits);
    }
}
