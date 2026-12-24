// SPDX-License-Identifier: MPL-2.0
//! Runtime measurements: simulation step duration, network bandwidth, and process memory.

use std::collections::VecDeque;

/// Rolling window size for step-time percentiles (about 10 seconds at 50 Hz).
const WINDOW: usize = 500;

/// Summary of simulation step durations.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepStats {
    /// Total frames stepped.
    pub frames: u64,
    /// Mean step time across all frames \[ms\].
    pub mean_ms: f64,
    /// 95th percentile step time in the recent window \[ms\].
    pub p95_ms: f64,
    /// Worst step time ever observed \[ms\].
    pub max_ms: f64,
    /// Frames that exceeded the 20 ms budget.
    pub overruns: u64,
}

/// Tracks frame execution times without heap churn in the hot loop.
#[derive(Debug)]
pub struct StepMetrics {
    frames: u64,
    total_ms: f64,
    max_ms: f64,
    overruns: u64,
    recent: VecDeque<f64>,
}

impl Default for StepMetrics {
    fn default() -> Self {
        Self {
            frames: 0,
            total_ms: 0.0,
            max_ms: 0.0,
            overruns: 0,
            recent: VecDeque::with_capacity(WINDOW),
        }
    }
}

impl StepMetrics {
    /// Records one completed simulation step duration \[ms\].
    pub fn record(&mut self, ms: f64) {
        self.frames += 1;
        self.total_ms += ms;
        if ms > self.max_ms {
            self.max_ms = ms;
        }
        if ms > 20.0 {
            self.overruns += 1;
        }
        if self.recent.len() == WINDOW {
            self.recent.pop_front();
        }
        self.recent.push_back(ms);
    }

    /// Computes a snapshot of current step timing statistics.
    pub fn snapshot(&self) -> StepStats {
        let mean_ms = if self.frames == 0 {
            0.0
        } else {
            self.total_ms / self.frames as f64
        };
        let p95_ms = if self.recent.is_empty() {
            0.0
        } else {
            let mut sorted: Vec<f64> = self.recent.iter().copied().collect();
            sorted.sort_by(f64::total_cmp);
            let idx = ((sorted.len() - 1) as f64 * 0.95).round() as usize;
            sorted[idx]
        };
        StepStats {
            frames: self.frames,
            mean_ms,
            p95_ms,
            max_ms: self.max_ms,
            overruns: self.overruns,
        }
    }
}

/// Returns current resident memory (RSS / Working Set) of this process in bytes, if available.
/// Intended for status queries and tests (not called on every simulation tick).
pub fn process_memory_bytes() -> Option<u64> {
    platform_memory_bytes()
}

#[cfg(target_os = "linux")]
fn platform_memory_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kib: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kib.saturating_mul(1024));
        }
    }
    None
}

#[cfg(windows)]
fn platform_memory_bytes() -> Option<u64> {
    let pid = std::process::id();
    let output = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("(Get-Process -Id {pid}).WorkingSet64"),
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    text.trim().parse::<u64>().ok()
}

#[cfg(not(any(target_os = "linux", windows)))]
fn platform_memory_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_metrics_computes_mean_p95_and_max() {
        let mut metrics = StepMetrics::default();
        for i in 1..=100 {
            metrics.record(f64::from(i) * 0.25);
        }
        let stats = metrics.snapshot();
        assert_eq!(stats.frames, 100);
        assert!((stats.max_ms - 25.0).abs() < 1e-6);
        assert!(stats.p95_ms >= 23.0 && stats.p95_ms <= 24.5);
        assert_eq!(stats.overruns, 20);
    }

    #[test]
    fn process_memory_is_readable() {
        let rss = process_memory_bytes();
        assert!(rss.is_some_and(|bytes| bytes > 1024 * 1024), "{rss:?}");
    }
}
