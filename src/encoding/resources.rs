use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct ResourceSnapshot {
    pub cpu_util_pct: f64,
    pub gpu_util_pct: Option<f64>,
    pub gpu_encoder_pct: Option<f64>,
    pub gpu_mem_used_mb: Option<u64>,
    pub gpu_mem_total_mb: Option<u64>,
    pub load_avg_1m: Option<f64>,
    pub sampled_at_ms: u64,
}

impl Default for ResourceSnapshot {
    fn default() -> Self {
        Self {
            cpu_util_pct: 0.0,
            gpu_util_pct: None,
            gpu_encoder_pct: None,
            gpu_mem_used_mb: None,
            gpu_mem_total_mb: None,
            load_avg_1m: None,
            sampled_at_ms: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AdaptivePolicy {
    pub max_concurrency: usize,
    pub min_concurrency: usize,
    pub cpu_high: f64,
    pub cpu_critical: f64,
    pub gpu_high: f64,
    pub gpu_critical: f64,
    pub monitor_interval: Duration,
    pub recovery_interval: Duration,
}

#[derive(Debug, Clone, Copy, Default)]
struct CpuTotals {
    idle: u64,
    total: u64,
}

/// Read host/system CPU ticks from `/proc/stat`.
/// Excludes I/O-wait from active CPU pressure so disk-bound work is not misclassified as CPU saturation.
fn read_cpu_totals() -> Option<CpuTotals> {
    let text = std::fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let vals: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if vals.len() < 4 {
        return None;
    }
    let idle = vals[3] + vals.get(4).copied().unwrap_or(0); // idle + iowait
    let total: u64 = vals.iter().sum();
    Some(CpuTotals { idle, total })
}

fn read_load_avg_1m() -> Option<f64> {
    let text = std::fs::read_to_string("/proc/loadavg").ok()?;
    text.split_whitespace().next()?.parse::<f64>().ok()
}

/// Query NVIDIA GPU utilization & memory via `nvidia-smi` (if available inside container).
async fn read_gpu_metrics() -> (Option<f64>, Option<f64>, Option<u64>, Option<u64>) {
    let res = tokio::time::timeout(
        Duration::from_secs(3),
        Command::new("nvidia-smi")
            .kill_on_drop(true)
            .arg("--query-gpu=utilization.gpu,utilization.encoder,memory.used,memory.total")
            .arg("--format=csv,noheader,nounits")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output(),
    )
    .await;

    let Ok(Ok(out)) = res else {
        return (None, None, None, None);
    };
    if !out.status.success() {
        return (None, None, None, None);
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let Some(line) = text.lines().next() else {
        return (None, None, None, None);
    };
    let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if parts.len() < 4 {
        return (None, None, None, None);
    }

    let gpu_u = parts[0].parse::<f64>().ok();
    let enc_u = parts[1].parse::<f64>().ok();
    let mem_used = parts[2].parse::<u64>().ok();
    let mem_total = parts[3].parse::<u64>().ok();
    (gpu_u, enc_u, mem_used, mem_total)
}

/// Pure, testable hysteresis function computing the next effective compression concurrency target
/// and whether GPU should be preferred over CPU.
pub fn compute_adaptive_decision(
    current_target: usize,
    cpu_pct: f64,
    gpu_pct: Option<f64>,
    gpu_available: bool,
    policy: &AdaptivePolicy,
    secs_since_last_increase: f64,
) -> (usize, bool, Option<&'static str>) {
    let gpu_eff = gpu_pct.unwrap_or(0.0);
    let cpu_crit = cpu_pct >= policy.cpu_critical;
    let cpu_high = cpu_pct >= policy.cpu_high;
    let gpu_crit = gpu_available && gpu_eff >= policy.gpu_critical;
    let gpu_high = gpu_available && gpu_eff >= policy.gpu_high;

    // Decide hardware preference independently
    let prefer_gpu = if !gpu_available {
        false
    } else if gpu_high && !cpu_high {
        false // GPU is hot while CPU has headroom -> prefer CPU
    } else {
        true // Prefer NVENC when GPU is available & not saturated
    };

    // Critical pressure on ALL available compute -> pause new admissions (down to min_concurrency)
    if (cpu_crit && (!gpu_available || gpu_crit)) || (cpu_crit && gpu_high) {
        let next = policy.min_concurrency;
        let reason = if next < current_target {
            Some("critical CPU+GPU pressure")
        } else {
            None
        };
        return (next, prefer_gpu, reason);
    }

    // High pressure -> step down gradually without killing running jobs
    if cpu_high && (!gpu_available || gpu_high) {
        let next = current_target
            .saturating_sub(2)
            .max(policy.min_concurrency.max(1).min(policy.max_concurrency));
        let reason = if next < current_target {
            Some("high CPU+GPU pressure")
        } else {
            None
        };
        return (next, prefer_gpu, reason);
    }

    if cpu_high && !gpu_available {
        let next = current_target.saturating_sub(1).max(policy.min_concurrency);
        let reason = if next < current_target {
            Some("high CPU pressure (CPU-only mode)")
        } else {
            None
        };
        return (next, false, reason);
    }

    // Both healthy -> recover cautiously by +1 after recovery interval (hysteresis)
    let cpu_ok_to_recover = cpu_pct < (policy.cpu_high - 10.0).max(10.0);
    let gpu_ok_to_recover = !gpu_available || gpu_eff < (policy.gpu_high - 10.0).max(10.0);
    if cpu_ok_to_recover
        && gpu_ok_to_recover
        && current_target < policy.max_concurrency
        && secs_since_last_increase >= policy.recovery_interval.as_secs_f64()
    {
        return (current_target + 1, prefer_gpu, None);
    }

    (current_target, prefer_gpu, None)
}

pub struct ResourceMonitor {
    prev_cpu: Option<CpuTotals>,
    smoothed_cpu: f64,
    smoothed_gpu: Option<f64>,
    last_increase_at: Instant,
}

impl ResourceMonitor {
    pub fn new() -> Self {
        Self {
            prev_cpu: read_cpu_totals(),
            smoothed_cpu: 0.0,
            smoothed_gpu: None,
            last_increase_at: Instant::now(),
        }
    }

    pub async fn sample(&mut self, query_gpu: bool) -> ResourceSnapshot {
        let cur_cpu = read_cpu_totals();
        let raw_cpu = match (self.prev_cpu, cur_cpu) {
            (Some(p), Some(c)) => {
                let d_total = c.total.saturating_sub(p.total);
                let d_idle = c.idle.saturating_sub(p.idle);
                if d_total > 0 {
                    ((d_total.saturating_sub(d_idle)) as f64 / d_total as f64) * 100.0
                } else {
                    self.smoothed_cpu
                }
            }
            _ => 0.0,
        };
        self.prev_cpu = cur_cpu;
        // Exponential moving average (alpha = 0.4) to avoid oscillation
        self.smoothed_cpu = (self.smoothed_cpu * 0.6) + (raw_cpu * 0.4);

        let (gpu_u, gpu_enc, mem_used, mem_total) = if query_gpu {
            read_gpu_metrics().await
        } else {
            (None, None, None, None)
        };

        if let Some(g) = gpu_u {
            let eff = gpu_enc.map(|e| e.max(g)).unwrap_or(g);
            self.smoothed_gpu = Some(match self.smoothed_gpu {
                Some(prev) => prev * 0.6 + eff * 0.4,
                None => eff,
            });
        }

        ResourceSnapshot {
            cpu_util_pct: (self.smoothed_cpu * 10.0).round() / 10.0,
            gpu_util_pct: self.smoothed_gpu.map(|v| (v * 10.0).round() / 10.0),
            gpu_encoder_pct: gpu_enc,
            gpu_mem_used_mb: mem_used,
            gpu_mem_total_mb: mem_total,
            load_avg_1m: read_load_avg_1m(),
            sampled_at_ms: chrono::Utc::now().timestamp_millis() as u64,
        }
    }

    pub fn mark_increased(&mut self) {
        self.last_increase_at = Instant::now();
    }

    pub fn secs_since_last_increase(&self) -> f64 {
        self.last_increase_at.elapsed().as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_policy() -> AdaptivePolicy {
        AdaptivePolicy {
            max_concurrency: 8,
            min_concurrency: 0,
            cpu_high: 75.0,
            cpu_critical: 92.0,
            gpu_high: 80.0,
            gpu_critical: 95.0,
            monitor_interval: Duration::from_secs(5),
            recovery_interval: Duration::from_secs(15),
        }
    }

    #[test]
    fn throttles_on_critical_and_high_pressure() {
        let p = test_policy();
        // Critical CPU + critical GPU -> pause new admissions (0)
        let (target, _, reason) = compute_adaptive_decision(8, 95.0, Some(96.0), true, &p, 0.0);
        assert_eq!(target, 0);
        assert!(reason.is_some());

        // High CPU + high GPU -> step down by 2
        let (target, _, _) = compute_adaptive_decision(6, 82.0, Some(85.0), true, &p, 0.0);
        assert_eq!(target, 4);

        // GPU hot while CPU idle -> prefer CPU without pausing
        let (target, prefer_gpu, _) = compute_adaptive_decision(8, 25.0, Some(88.0), true, &p, 0.0);
        assert_eq!(target, 8);
        assert!(!prefer_gpu);

        // CPU hot while GPU idle -> prefer GPU without pausing
        let (target, prefer_gpu, _) = compute_adaptive_decision(8, 84.0, Some(15.0), true, &p, 0.0);
        assert_eq!(target, 8);
        assert!(prefer_gpu);
    }

    #[test]
    fn recovers_gradually_with_hysteresis() {
        let p = test_policy();
        // Too soon since last increase -> hold steady
        let (t1, _, _) = compute_adaptive_decision(4, 20.0, Some(10.0), true, &p, 5.0);
        assert_eq!(t1, 4);

        // After recovery interval with healthy load -> step up by +1
        let (t2, _, _) = compute_adaptive_decision(4, 20.0, Some(10.0), true, &p, 20.0);
        assert_eq!(t2, 5);

        // Never exceeds max_concurrency (8)
        let (t3, _, _) = compute_adaptive_decision(8, 10.0, Some(5.0), true, &p, 60.0);
        assert_eq!(t3, 8);
    }
}
