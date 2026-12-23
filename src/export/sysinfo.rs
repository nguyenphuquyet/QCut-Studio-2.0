//! Lấy mẫu tài nguyên hệ thống thật trong lúc encode (không bịa số).
//!
//! - Linux: CPU% từ `/proc/stat`, RAM hệ thống từ `/proc/meminfo`, RSS tiến
//!   trình từ `/proc/self/status`.
//! - macOS: RSS tiến trình qua `ps` (CPU%/RAM hệ thống để trống = không khả dụng).
//! - Windows: chưa thu thập (báo không khả dụng thay vì đoán).
//! - GPU/VRAM: chỉ lấy khi `nvidia-smi` tồn tại và trả dữ liệu thật; nếu không
//!   thì báo không khả dụng.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

#[derive(Default)]
struct Samples {
    cpu_percent: Vec<f64>,
    ram_used_mb: Vec<f64>,
    process_rss_mb: Vec<f64>,
    gpu_percent: Vec<f64>,
    vram_used_mb: Vec<f64>,
    notes: Vec<String>,
}

pub struct ResourceMonitor {
    stop_tx: Option<Sender<()>>,
    handle: Option<JoinHandle<Samples>>,
    started: Instant,
}

#[cfg(target_os = "linux")]
fn read_cpu_times() -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?;
    let mut it = line.split_whitespace();
    if it.next()? != "cpu" {
        return None;
    }
    let nums: Vec<u64> = it.filter_map(|v| v.parse::<u64>().ok()).collect();
    if nums.len() < 5 {
        return None;
    }
    // user nice system idle iowait irq softirq steal
    let total: u64 = nums.iter().take(8).sum();
    let idle = nums[3] + nums[4];
    Some((total, idle))
}

#[cfg(not(target_os = "linux"))]
fn read_cpu_times() -> Option<(u64, u64)> {
    None
}

#[cfg(target_os = "linux")]
fn read_system_ram() -> Option<(f64, f64)> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = 0.0;
    let mut avail_kb = 0.0;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
        }
    }
    if total_kb <= 0.0 {
        return None;
    }
    let used_kb = (total_kb - avail_kb).max(0.0);
    Some((used_kb / 1024.0, total_kb / 1024.0))
}

#[cfg(not(target_os = "linux"))]
fn read_system_ram() -> Option<(f64, f64)> {
    None
}

#[cfg(target_os = "linux")]
fn read_process_rss_mb() -> Option<f64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok())?;
            return Some(kb / 1024.0);
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn read_process_rss_mb() -> Option<f64> {
    let pid = std::process::id().to_string();
    let out = crate::process::hidden_command("/bin/ps")
        .args(["-o", "rss=", "-p", pid.as_str()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let kb = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()?;
    Some(kb / 1024.0)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn read_process_rss_mb() -> Option<f64> {
    None
}

fn read_nvidia_gpu() -> Option<(f64, f64)> {
    let out = crate::process::hidden_command("nvidia-smi")
        .args([
            "--query-gpu=utilization.gpu,memory.used",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| !l.trim().is_empty())?;
    let mut parts = line.split(',');
    let util = parts.next()?.trim().parse::<f64>().ok()?;
    let mem = parts.next()?.trim().parse::<f64>().ok()?;
    Some((util, mem))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn avg(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        None
    } else {
        Some(v.iter().sum::<f64>() / v.len() as f64)
    }
}

fn max(v: &[f64]) -> Option<f64> {
    v.iter().copied().reduce(f64::max)
}

impl ResourceMonitor {
    pub fn start() -> Self {
        let (tx, rx) = channel::<()>();
        let started = Instant::now();
        let handle = std::thread::Builder::new()
            .name("qcut-export-res".into())
            .spawn(move || {
                let mut samples = Samples::default();
                let mut prev_cpu = read_cpu_times();
                let mut gpu_checked = false;
                let mut gpu_available = false;
                loop {
                    if let (Some(prev), Some(cur)) = (prev_cpu, read_cpu_times()) {
                        let d_total = cur.0.saturating_sub(prev.0) as f64;
                        let d_idle = cur.1.saturating_sub(prev.1) as f64;
                        if d_total > 0.0 {
                            let pct = ((d_total - d_idle) / d_total * 100.0).clamp(0.0, 100.0);
                            samples.cpu_percent.push(pct);
                        }
                        prev_cpu = Some(cur);
                    } else if prev_cpu.is_none() {
                        prev_cpu = read_cpu_times();
                    }
                    if let Some((used, _)) = read_system_ram() {
                        samples.ram_used_mb.push(used);
                    }
                    if let Some(rss) = read_process_rss_mb() {
                        samples.process_rss_mb.push(rss);
                    }
                    if !gpu_checked {
                        gpu_checked = true;
                        gpu_available = read_nvidia_gpu().is_some();
                        if !gpu_available {
                            samples
                                .notes
                                .push("GPU/VRAM: không có nvidia-smi hoặc không đọc được".into());
                        }
                    }
                    if gpu_available {
                        if let Some((u, m)) = read_nvidia_gpu() {
                            samples.gpu_percent.push(u);
                            samples.vram_used_mb.push(m);
                        }
                    }
                    match rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(_) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => continue,
                    }
                }
                samples
            })
            .ok();
        Self {
            stop_tx: Some(tx),
            handle,
            started,
        }
    }

    /// Dừng lấy mẫu và trả về JSON metrics thật (trường unavailable được bỏ qua).
    pub fn finish(mut self) -> Value {
        drop(self.stop_tx.take());
        let samples = match self.handle.take() {
            Some(h) => h.join().unwrap_or_default(),
            None => Samples::default(),
        };
        let mut notes = samples.notes;
        if samples.cpu_percent.is_empty() {
            notes.push("CPU%: không khả dụng (hoặc job quá ngắn để lấy mẫu)".into());
        }
        if samples.ram_used_mb.is_empty() {
            notes.push("RAM hệ thống: không khả dụng trên nền tảng này".into());
        }
        if samples.process_rss_mb.is_empty() {
            notes.push("RSS tiến trình: không khả dụng trên nền tảng này".into());
        }
        let available = !samples.cpu_percent.is_empty()
            || !samples.ram_used_mb.is_empty()
            || !samples.process_rss_mb.is_empty()
            || !samples.gpu_percent.is_empty()
            || !samples.vram_used_mb.is_empty();
        let sample_count = samples
            .cpu_percent
            .len()
            .max(samples.ram_used_mb.len())
            .max(samples.process_rss_mb.len())
            .max(samples.gpu_percent.len());
        let mut value = json!({
            "available": available,
            "samples": sample_count,
            "elapsedMs": self.started.elapsed().as_millis() as i64,
            "notes": notes,
        });
        if let Some(v) = avg(&samples.cpu_percent) {
            value["cpuPercentAvg"] = json!(round2(v));
        }
        if let Some(v) = max(&samples.cpu_percent) {
            value["cpuPercentPeak"] = json!(round2(v));
        }
        if let Some(v) = max(&samples.ram_used_mb) {
            value["ramUsedPeakMb"] = json!(round1(v));
        }
        if let Some(v) = max(&samples.process_rss_mb) {
            value["processRssPeakMb"] = json!(round1(v));
        }
        if let Some(v) = avg(&samples.gpu_percent) {
            value["gpuPercentAvg"] = json!(round1(v));
        }
        if let Some(v) = max(&samples.gpu_percent) {
            value["gpuPercentPeak"] = json!(round1(v));
        }
        if let Some(v) = max(&samples.vram_used_mb) {
            value["vramUsedPeakMb"] = json!(round1(v));
        }
        value
    }
}
