use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::{Mutex, Notify};
use tokio_util::sync::CancellationToken;

use crate::config::HARD_MAX_COMPRESSION;
use crate::encoding::ffmpeg::GpuCapabilities;
use crate::encoding::resources::{
    compute_adaptive_decision, AdaptivePolicy, ResourceMonitor, ResourceSnapshot,
};

#[derive(Debug, Clone, Serialize)]
pub struct CompressionMetricsSnapshot {
    pub active_compression: usize,
    pub queued_compression: usize,
    pub max_compression: usize,
    pub effective_target: usize,
    pub max_observed_active: usize,
    pub throttle_events: u64,
    pub gpu_available: bool,
    pub prefer_gpu: bool,
    pub gpu_encoder: Option<String>,
    pub gpu_detail: String,
    pub gpu_completed: u64,
    pub cpu_completed: u64,
    pub gpu_fallbacks: u64,
    pub copy_completed: u64,
    pub failed: u64,
    pub original_bytes_total: u64,
    pub final_bytes_total: u64,
    pub avg_compression_ms: u64,
    pub resources: ResourceSnapshot,
}

#[derive(Default)]
struct CompressionQueueState {
    user_order: VecDeque<String>,
    queues: HashMap<String, VecDeque<PendingCompression>>,
    active_global: usize,
    effective_target: usize,
    max_observed_active: usize,
}

struct PendingCompression {
    cancel: CancellationToken,
    grant: tokio::sync::oneshot::Sender<CompressionPermit>,
}

/// RAII compression slot held across the ENTIRE encoding call (including retries & GPU->CPU fallback).
/// Guarantees `active_gpu + active_cpu <= max_compression <= 8` at all times.
pub struct CompressionPermit {
    scheduler: Arc<CompressionSchedulerInner>,
    pub prefer_gpu: bool,
}

impl Drop for CompressionPermit {
    fn drop(&mut self) {
        let sched = self.scheduler.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                sched.release_slot().await;
            });
        }
    }
}

struct CompressionSchedulerInner {
    max_global: usize,
    gpu: GpuCapabilities,
    policy: AdaptivePolicy,
    prefer_gpu: AtomicBool,
    state: Mutex<CompressionQueueState>,
    resources: Mutex<ResourceSnapshot>,
    notify: Notify,
    active_atomic: AtomicUsize,
    max_observed_atomic: AtomicUsize,
    throttle_events: AtomicU64,
    gpu_completed: AtomicU64,
    cpu_completed: AtomicU64,
    copy_completed: AtomicU64,
    gpu_fallbacks: AtomicU64,
    failed: AtomicU64,
    total_encode_ms: AtomicU64,
    total_completed: AtomicU64,
    original_bytes_total: AtomicU64,
    final_bytes_total: AtomicU64,
}

impl CompressionSchedulerInner {
    async fn release_slot(&self) {
        {
            let mut st = self.state.lock().await;
            st.active_global = st.active_global.saturating_sub(1);
            self.active_atomic
                .store(st.active_global, Ordering::Relaxed);
        }
        self.notify.notify_one();
    }
}

#[derive(Clone)]
pub struct CompressionScheduler {
    inner: Arc<CompressionSchedulerInner>,
}

impl CompressionScheduler {
    #[allow(dead_code)] // Convenience constructor kept for unit tests and non-adaptive callers.
    pub fn new(max_global: usize, gpu: GpuCapabilities) -> Self {
        let clamped = max_global.clamp(1, HARD_MAX_COMPRESSION);
        let policy = AdaptivePolicy {
            max_concurrency: clamped,
            min_concurrency: 0,
            cpu_high: 75.0,
            cpu_critical: 92.0,
            gpu_high: 80.0,
            gpu_critical: 95.0,
            monitor_interval: std::time::Duration::from_secs(5),
            recovery_interval: std::time::Duration::from_secs(15),
        };
        Self::new_with_policy(clamped, gpu, policy, false)
    }

    pub fn new_with_policy(
        max_global: usize,
        gpu: GpuCapabilities,
        mut policy: AdaptivePolicy,
        spawn_monitor: bool,
    ) -> Self {
        let clamped = max_global.clamp(1, HARD_MAX_COMPRESSION);
        policy.max_concurrency = clamped;
        policy.min_concurrency = policy.min_concurrency.min(clamped);
        let gpu_avail = gpu.nvenc_available;

        let inner = Arc::new(CompressionSchedulerInner {
            max_global: clamped,
            gpu,
            policy,
            prefer_gpu: AtomicBool::new(gpu_avail),
            state: Mutex::new(CompressionQueueState {
                effective_target: clamped,
                ..Default::default()
            }),
            resources: Mutex::new(ResourceSnapshot::default()),
            notify: Notify::new(),
            active_atomic: AtomicUsize::new(0),
            max_observed_atomic: AtomicUsize::new(0),
            throttle_events: AtomicU64::new(0),
            gpu_completed: AtomicU64::new(0),
            cpu_completed: AtomicU64::new(0),
            copy_completed: AtomicU64::new(0),
            gpu_fallbacks: AtomicU64::new(0),
            failed: AtomicU64::new(0),
            total_encode_ms: AtomicU64::new(0),
            total_completed: AtomicU64::new(0),
            original_bytes_total: AtomicU64::new(0),
            final_bytes_total: AtomicU64::new(0),
        });
        let sched = Self { inner };
        sched.spawn_dispatcher();
        if spawn_monitor {
            sched.spawn_resource_monitor();
        }
        sched
    }

    pub fn gpu_enabled(&self) -> bool {
        self.inner.gpu.nvenc_available
    }

    pub fn max_global(&self) -> usize {
        self.inner.max_global
    }

    fn spawn_resource_monitor(&self) {
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let mut monitor = ResourceMonitor::new();
            let mut interval = tokio::time::interval(inner.policy.monitor_interval);
            loop {
                interval.tick().await;
                let snap = monitor.sample(inner.gpu.nvenc_available).await;

                let (prev_target, next_target, prefer_gpu, reason) = {
                    let mut st = inner.state.lock().await;
                    let prev = st.effective_target;
                    let (next, pref, rsn) = compute_adaptive_decision(
                        prev,
                        snap.cpu_util_pct,
                        snap.gpu_util_pct,
                        inner.gpu.nvenc_available,
                        &inner.policy,
                        monitor.secs_since_last_increase(),
                    );
                    st.effective_target = next.min(inner.max_global);
                    (prev, st.effective_target, pref, rsn)
                };

                inner.prefer_gpu.store(prefer_gpu, Ordering::Relaxed);
                *inner.resources.lock().await = snap.clone();

                if next_target < prev_target {
                    inner.throttle_events.fetch_add(1, Ordering::Relaxed);
                    tracing::info!(
                        prev_target,
                        next_target,
                        cpu_pct = snap.cpu_util_pct,
                        gpu_pct = ?snap.gpu_util_pct,
                        reason = reason.unwrap_or("pressure"),
                        "adaptive compression scheduler throttled new admissions"
                    );
                } else if next_target > prev_target {
                    monitor.mark_increased();
                    tracing::info!(
                        prev_target,
                        next_target,
                        cpu_pct = snap.cpu_util_pct,
                        gpu_pct = ?snap.gpu_util_pct,
                        "adaptive compression scheduler stepped target back up"
                    );
                    inner.notify.notify_one();
                }
            }
        });
    }

    fn spawn_dispatcher(&self) {
        let inner = self.inner.clone();
        tokio::spawn(async move {
            loop {
                {
                    let mut st = inner.state.lock().await;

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

                    // Admit up to min(effective_target, max_global <= 8) in fair round-robin order
                    let limit = st.effective_target.min(inner.max_global);
                    while st.active_global < limit && !st.user_order.is_empty() {
                        let Some(uid) = st.user_order.pop_front() else {
                            break;
                        };
                        let (maybe_item, keep) = match st.queues.get_mut(&uid) {
                            Some(q) => {
                                let popped = q.pop_front();
                                let empty = q.is_empty();
                                (popped, !empty)
                            }
                            None => (None, false),
                        };
                        if !keep {
                            st.queues.remove(&uid);
                        } else {
                            st.user_order.push_back(uid);
                        }

                        if let Some(item) = maybe_item {
                            if !item.cancel.is_cancelled() && !item.grant.is_closed() {
                                st.active_global += 1;
                                if st.active_global > st.max_observed_active {
                                    st.max_observed_active = st.active_global;
                                }
                                inner
                                    .active_atomic
                                    .store(st.active_global, Ordering::Relaxed);
                                inner
                                    .max_observed_atomic
                                    .fetch_max(st.active_global, Ordering::Relaxed);

                                let permit = CompressionPermit {
                                    scheduler: inner.clone(),
                                    prefer_gpu: inner.prefer_gpu.load(Ordering::Relaxed),
                                };
                                if item.grant.send(permit).is_err() {
                                    st.active_global = st.active_global.saturating_sub(1);
                                    inner
                                        .active_atomic
                                        .store(st.active_global, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                }
                inner.notify.notified().await;
            }
        });
    }

    /// Acquire one of the globally shared compression slots (max 8 across all users/jobs/hardware).
    pub async fn acquire(
        &self,
        user_id: &str,
        cancel: &CancellationToken,
    ) -> Option<CompressionPermit> {
        if cancel.is_cancelled() {
            return None;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        {
            let mut st = self.inner.state.lock().await;
            let q = st.queues.entry(user_id.to_string()).or_default();
            q.push_back(PendingCompression {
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

    pub fn record_success(
        &self,
        encoder_used: &str,
        gpu_fallback: bool,
        elapsed_ms: u64,
        orig_bytes: u64,
        final_bytes: u64,
    ) {
        self.inner.total_completed.fetch_add(1, Ordering::Relaxed);
        self.inner
            .total_encode_ms
            .fetch_add(elapsed_ms, Ordering::Relaxed);
        self.inner
            .original_bytes_total
            .fetch_add(orig_bytes, Ordering::Relaxed);
        self.inner
            .final_bytes_total
            .fetch_add(final_bytes, Ordering::Relaxed);
        if gpu_fallback {
            self.inner.gpu_fallbacks.fetch_add(1, Ordering::Relaxed);
        }
        match encoder_used {
            "h264_nvenc" => {
                self.inner.gpu_completed.fetch_add(1, Ordering::Relaxed);
            }
            "copy" | "aac" => {
                self.inner.copy_completed.fetch_add(1, Ordering::Relaxed);
            }
            _ => {
                self.inner.cpu_completed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub fn record_failure(&self) {
        self.inner.failed.fetch_add(1, Ordering::Relaxed);
    }

    pub async fn snapshot(&self) -> CompressionMetricsSnapshot {
        let st = self.inner.state.lock().await;
        let queued: usize = st.queues.values().map(|q| q.len()).sum();
        let completed = self.inner.total_completed.load(Ordering::Relaxed);
        let total_ms = self.inner.total_encode_ms.load(Ordering::Relaxed);
        let resources = self.inner.resources.lock().await.clone();

        CompressionMetricsSnapshot {
            active_compression: st.active_global,
            queued_compression: queued,
            max_compression: self.inner.max_global,
            effective_target: st.effective_target,
            max_observed_active: st.max_observed_active,
            throttle_events: self.inner.throttle_events.load(Ordering::Relaxed),
            gpu_available: self.inner.gpu.nvenc_available,
            prefer_gpu: self.inner.prefer_gpu.load(Ordering::Relaxed),
            gpu_encoder: self.inner.gpu.encoder_name.clone(),
            gpu_detail: self.inner.gpu.detail.clone(),
            gpu_completed: self.inner.gpu_completed.load(Ordering::Relaxed),
            cpu_completed: self.inner.cpu_completed.load(Ordering::Relaxed),
            gpu_fallbacks: self.inner.gpu_fallbacks.load(Ordering::Relaxed),
            copy_completed: self.inner.copy_completed.load(Ordering::Relaxed),
            failed: self.inner.failed.load(Ordering::Relaxed),
            original_bytes_total: self.inner.original_bytes_total.load(Ordering::Relaxed),
            final_bytes_total: self.inner.final_bytes_total.load(Ordering::Relaxed),
            avg_compression_ms: total_ms.checked_div(completed).unwrap_or(0),
            resources,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn strictly_enforces_hard_limit_of_8_across_users_and_jobs() {
        let sched = CompressionScheduler::new(32, GpuCapabilities::cpu_only("test"));
        assert_eq!(sched.max_global(), 8);

        let active = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));
        let cancel = CancellationToken::new();

        let mut handles = Vec::new();
        for i in 0..24 {
            let s = sched.clone();
            let c = cancel.clone();
            let a = active.clone();
            let m = max_seen.clone();
            let user = format!("user-{}", i % 4);
            handles.push(tokio::spawn(async move {
                let _permit = s.acquire(&user, &c).await.unwrap();
                let cur = a.fetch_add(1, Ordering::SeqCst) + 1;
                m.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(40)).await;
                a.fetch_sub(1, Ordering::SeqCst);
                s.record_success("libx264", false, 40, 1000, 500);
            }));
        }

        for h in handles {
            h.await.unwrap();
        }

        let observed = max_seen.load(Ordering::SeqCst);
        let snap = sched.snapshot().await;
        assert!(
            observed <= 8,
            "observed {observed} > 8 concurrent compressions!"
        );
        assert!(snap.max_observed_active <= 8);
        assert_eq!(snap.cpu_completed, 24);
        assert_eq!(snap.active_compression, 0);
    }

    #[tokio::test]
    async fn cancellation_releases_queued_compression_slot() {
        let sched = CompressionScheduler::new(8, GpuCapabilities::cpu_only("test"));
        let c_hold = CancellationToken::new();
        let mut permits = Vec::new();
        for i in 0..8 {
            permits.push(sched.acquire(&format!("u-{i}"), &c_hold).await.unwrap());
        }

        let c_wait = CancellationToken::new();
        let s2 = sched.clone();
        let c2 = c_wait.clone();
        let waiter = tokio::spawn(async move { s2.acquire("u-wait", &c2).await });

        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(sched.snapshot().await.queued_compression, 1);

        c_wait.cancel();
        let res = tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .unwrap()
            .unwrap();
        assert!(res.is_none());

        drop(permits);
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(sched.snapshot().await.active_compression, 0);
    }
}
