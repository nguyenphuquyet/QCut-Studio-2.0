//! Đọc tiến độ FFmpeg (`-progress pipe:1`) và tính ETA từ dữ liệu thật.

use std::time::{Duration, Instant};

/// Giá trị tiến độ mới nhất do FFmpeg báo qua `-progress pipe:1`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportProgress {
    pub frame: u64,
    pub fps: f64,
    /// Thời điểm đã encode (giây).
    pub out_time: f64,
    /// Tốc độ so với thời gian thực (1.0 = 1x).
    pub speed: f64,
    pub total_size_kb: f64,
    pub bitrate_kbps: f64,
}

/// Bộ phân tích dòng `key=value` của FFmpeg progress, có throttle theo thời gian.
pub struct ProgressTracker {
    pending: String,
    pub data: ExportProgress,
    last_emit: Option<Instant>,
    started: Instant,
}

impl Default for ProgressTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ProgressTracker {
    pub fn new() -> Self {
        Self {
            pending: String::new(),
            data: ExportProgress::default(),
            last_emit: None,
            started: Instant::now(),
        }
    }

    /// Nạp một chunk text từ stdout; trả về `true` nếu có ít nhất một trường đổi giá trị.
    pub fn feed(&mut self, chunk: &str) -> bool {
        self.pending.push_str(chunk);
        let mut changed = false;
        while let Some(pos) = self.pending.find('\n') {
            let line = self.pending[..pos].trim().to_string();
            self.pending.drain(..pos + 1);
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "frame" => {
                    if let Ok(n) = value.parse::<u64>() {
                        if n != self.data.frame {
                            self.data.frame = n;
                            changed = true;
                        }
                    }
                }
                "fps" => {
                    if let Ok(n) = value.parse::<f64>() {
                        if n.is_finite() && (n - self.data.fps).abs() > 1e-9 {
                            self.data.fps = n;
                            changed = true;
                        }
                    }
                }
                // FFmpeg ghi cả out_time_us và out_time_ms nhưng đều là micro-giây.
                "out_time_us" | "out_time_ms" => {
                    if let Ok(us) = value.parse::<f64>() {
                        let sec = (us / 1_000_000.0).max(0.0);
                        if (sec - self.data.out_time).abs() > 1e-9 {
                            self.data.out_time = sec;
                            changed = true;
                        }
                    }
                }
                "speed" => {
                    if let Ok(n) = value.trim_end_matches('x').trim().parse::<f64>() {
                        if n.is_finite() && (n - self.data.speed).abs() > 1e-9 {
                            self.data.speed = n;
                            changed = true;
                        }
                    }
                }
                "total_size" => {
                    if let Ok(n) = value.parse::<f64>() {
                        self.data.total_size_kb = n / 1024.0;
                        changed = true;
                    }
                }
                "bitrate" => {
                    if let Ok(n) = value
                        .trim_end_matches("kbits/s")
                        .trim()
                        .parse::<f64>()
                    {
                        if n.is_finite() {
                            self.data.bitrate_kbps = n;
                        }
                    }
                }
                _ => {}
            }
        }
        changed
    }

    /// True nếu đã đủ khoảng `min_interval` kể từ lần cập nhật DB gần nhất.
    pub fn should_emit(&mut self, min_interval: Duration) -> bool {
        let now = Instant::now();
        let due = self
            .last_emit
            .map(|t| now.duration_since(t) >= min_interval)
            .unwrap_or(true);
        if due {
            self.last_emit = Some(now);
        }
        due
    }

    /// Thời gian đã trôi qua kể từ khi tạo tracker.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Ước tính thời gian còn lại (giây) từ tốc độ FFmpeg báo; `None` nếu chưa đủ dữ liệu.
    pub fn eta_seconds(&self, total_duration: f64) -> Option<f64> {
        if !total_duration.is_finite()
            || total_duration <= 0.0
            || self.data.speed <= 0.001
            || self.data.out_time <= 0.0
        {
            return None;
        }
        let remain = total_duration - self.data.out_time;
        if remain <= 0.0 {
            return Some(0.0);
        }
        Some(remain / self.data.speed)
    }
}

/// Định dạng giây thành `mm:ss` hoặc `h:mm:ss`.
pub fn format_clock(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--:--".into();
    }
    let total = seconds.round() as i64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

/// Dựng dòng mô tả tiến độ ngắn gọn cho `job.step`.
pub fn progress_step(prefix: &str, data: &ExportProgress, total_duration: f64) -> String {
    let mut step = prefix.to_string();
    if data.fps > 0.0 {
        step.push_str(&format!(" · {:.1} fps", data.fps));
    }
    if let Some(eta) = eta_from(data, total_duration) {
        step.push_str(&format!(" · còn ~{}", format_clock(eta)));
    }
    step
}

/// Hàm thuần giúp tính ETA từ snapshot (dùng cho test và UI).
pub fn eta_from(data: &ExportProgress, total_duration: f64) -> Option<f64> {
    if !total_duration.is_finite()
        || total_duration <= 0.0
        || data.speed <= 0.001
        || data.out_time <= 0.0
    {
        return None;
    }
    let remain = total_duration - data.out_time;
    if remain <= 0.0 {
        return Some(0.0);
    }
    Some(remain / data.speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_progress_fields() {
        let mut t = ProgressTracker::new();
        assert!(t.feed("frame=12\nfps=24.5\nout_time_us=500000\nspeed=1.25x\n"));
        assert_eq!(t.data.frame, 12);
        assert!((t.data.fps - 24.5).abs() < 1e-9);
        assert!((t.data.out_time - 0.5).abs() < 1e-9);
        assert!((t.data.speed - 1.25).abs() < 1e-9);
        assert!(t.eta_seconds(2.5).unwrap() > 1.5);
    }

    #[test]
    fn handles_split_chunks_and_out_time_ms_alias() {
        let mut t = ProgressTracker::new();
        t.feed("out_time_ms=2000");
        t.feed("000\nframe=7\n");
        assert!((t.data.out_time - 2.0).abs() < 1e-9);
        assert_eq!(t.data.frame, 7);
    }

    #[test]
    fn formats_clock_and_eta() {
        assert_eq!(format_clock(0.0), "00:00");
        assert_eq!(format_clock(65.0), "01:05");
        assert_eq!(format_clock(3661.0), "1:01:01");
        let data = ExportProgress {
            speed: 2.0,
            out_time: 4.0,
            ..Default::default()
        };
        assert_eq!(eta_from(&data, 10.0), Some(3.0));
    }
}
