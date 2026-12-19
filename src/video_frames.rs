//! Hiển thị khung hình video thật trong stage preview (thay cho thumbnail tĩnh).
//!
//! - Đang dừng / kéo playhead: giải mã 1 frame tại thời điểm `t` (FFmpeg, chạy nền, chỉ giữ yêu cầu mới nhất).
//! - Đang phát: một tiến trình FFmpeg stream rawvideo RGBA 24 fps từ `t`; UI chọn frame theo playhead.
//!
//! Dùng chung proxy `media.file` mà worker đã tạo (h264/mp4) nên codec nào cũng giải mã được.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

use crate::process::hidden_command;

const STREAM_FPS: f64 = 24.0;
const MAX_W: u32 = 640;
const BUFFER_FRAMES: usize = 12;

struct Stream {
    child: Child,
    rx: Receiver<Vec<u8>>,
    start: f64,
    received: u64,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct VideoFrames {
    ffmpeg: String,
    path: Option<PathBuf>,
    w: u32,
    h: u32,
    tex: Option<TextureHandle>,
    last_rgba: Option<Arc<Vec<u8>>>,
    frame_id: u64,
    shown_t: f64,
    // phát
    stream: Option<Stream>,
    queue: VecDeque<(f64, Vec<u8>)>,
    // frame tĩnh
    still_tx: Sender<(PathBuf, f64, Option<Vec<u8>>)>,
    still_rx: Receiver<(PathBuf, f64, Option<Vec<u8>>)>,
    still_inflight: bool,
    pub last_error: String,
}

fn even(v: f64) -> u32 {
    let n = (v / 2.0).round() as u32 * 2;
    n.max(2)
}

fn scale_args(w: u32, h: u32) -> String {
    format!("scale={}:{}", w, h)
}

impl VideoFrames {
    pub fn new(ffmpeg: String) -> Self {
        let (still_tx, still_rx) = channel();
        Self {
            ffmpeg,
            path: None,
            w: 0,
            h: 0,
            tex: None,
            last_rgba: None,
            frame_id: 0,
            shown_t: -1.0,
            stream: None,
            queue: VecDeque::new(),
            still_tx,
            still_rx,
            still_inflight: false,
            last_error: String::new(),
        }
    }

    pub fn set_ffmpeg(&mut self, ffmpeg: String) {
        if self.ffmpeg != ffmpeg {
            self.ffmpeg = ffmpeg;
            self.reset();
        }
    }

    pub fn reset(&mut self) {
        self.stream = None;
        self.queue.clear();
        self.tex = None;
        self.last_rgba = None;
        self.shown_t = -1.0;
        self.path = None;
    }

    /// CPU copy of the frame currently shown (for glass blur). Key changes with every new frame.
    pub fn cpu_frame(&self) -> Option<crate::preview::Frame> {
        let rgba = self.last_rgba.as_ref()?;
        Some(crate::preview::Frame {
            key: format!("v{}", self.frame_id),
            w: self.w,
            h: self.h,
            rgba: Arc::clone(rgba),
        })
    }

    fn upload(&mut self, ctx: &Context, rgba: Vec<u8>) {
        let (w, h) = (self.w as usize, self.h as usize);
        if rgba.len() != w * h * 4 {
            return;
        }
        let img = ColorImage::from_rgba_unmultiplied([w, h], &rgba);
        self.frame_id += 1;
        self.last_rgba = Some(Arc::new(rgba));
        match &mut self.tex {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => self.tex = Some(ctx.load_texture("qcut-video-frame", img, TextureOptions::LINEAR)),
        }
    }

    fn start_stream(&mut self, path: &Path, t: f64) {
        self.queue.clear();
        self.stream = None;
        let args = vec![
            "-v".to_string(),
            "error".into(),
            "-nostdin".into(),
            "-ss".into(),
            format!("{:.3}", t.max(0.0)),
            "-i".into(),
            path.to_string_lossy().to_string(),
            "-an".into(),
            "-vf".into(),
            format!("fps={},{}", STREAM_FPS, scale_args(self.w, self.h)),
            "-pix_fmt".into(),
            "rgba".into(),
            "-f".into(),
            "rawvideo".into(),
            "pipe:1".into(),
        ];
        let mut cmd = hidden_command(&self.ffmpeg);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                self.last_error = format!("Không chạy được FFmpeg để xem trước: {}", e);
                return;
            }
        };
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            return;
        };
        let frame_bytes = (self.w as usize) * (self.h as usize) * 4;
        // Kênh có giới hạn => FFmpeg bị chặn khi UI chưa lấy frame (không giải mã vượt tốc độ phát).
        let (tx, rx) = sync_channel::<Vec<u8>>(6);
        std::thread::spawn(move || loop {
            let mut buf = vec![0u8; frame_bytes];
            if stdout.read_exact(&mut buf).is_err() {
                break;
            }
            if tx.send(buf).is_err() {
                break;
            }
        });
        self.stream = Some(Stream {
            child,
            rx,
            start: t.max(0.0),
            received: 0,
        });
    }

    fn request_still(&mut self, path: &Path, t: f64) {
        self.still_inflight = true;
        let tx = self.still_tx.clone();
        let ffmpeg = self.ffmpeg.clone();
        let path = path.to_path_buf();
        let (w, h) = (self.w, self.h);
        std::thread::spawn(move || {
            let out = hidden_command(&ffmpeg)
                .args([
                    "-v",
                    "error",
                    "-nostdin",
                    "-ss",
                    &format!("{:.3}", t.max(0.0)),
                    "-i",
                    &path.to_string_lossy(),
                    "-an",
                    "-frames:v",
                    "1",
                    "-vf",
                    &scale_args(w, h),
                    "-pix_fmt",
                    "rgba",
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            let data = out
                .ok()
                .filter(|o| o.stdout.len() == (w as usize) * (h as usize) * 4)
                .map(|o| o.stdout);
            let _ = tx.send((path, t, data));
        });
    }

    /// Gọi mỗi frame UI. Trả về texture frame hiện tại (None nếu chưa có -> vẽ thumbnail).
    pub fn update(
        &mut self,
        ctx: &Context,
        path: &Path,
        media_w: f64,
        media_h: f64,
        t: f64,
        playing: bool,
    ) -> Option<TextureHandle> {
        if media_w < 2.0 || media_h < 2.0 || self.ffmpeg.trim().is_empty() {
            return None;
        }
        let w = even((media_w).min(MAX_W as f64));
        let h = even(w as f64 * media_h / media_w);
        if self.path.as_deref() != Some(path) || self.w != w || self.h != h {
            self.reset();
            self.path = Some(path.to_path_buf());
            self.w = w;
            self.h = h;
        }

        // Nhận kết quả frame tĩnh.
        while let Ok((p, ft, data)) = self.still_rx.try_recv() {
            self.still_inflight = false;
            if self.path.as_deref() == Some(p.as_path()) {
                if let Some(bytes) = data {
                    self.upload(ctx, bytes);
                    self.shown_t = ft;
                    self.last_error.clear();
                } else if self.tex.is_none() {
                    self.last_error = "Không giải mã được frame xem trước (kiểm tra FFmpeg/proxy).".into();
                }
            }
        }

        if playing {
            // Phát lại: stream liên tục.
            let need_restart = match &self.stream {
                None => true,
                Some(s) => {
                    let head = s.start + s.received as f64 / STREAM_FPS;
                    // playhead nhảy (seek) hoặc decoder tụt quá xa.
                    (t - head).abs() > 1.0 && self.queue.is_empty()
                        || t < s.start - 0.05
                }
            };
            if need_restart {
                self.start_stream(path, t);
            }
            if let Some(s) = &mut self.stream {
                while self.queue.len() < BUFFER_FRAMES {
                    match s.rx.try_recv() {
                        Ok(buf) => {
                            let ft = s.start + s.received as f64 / STREAM_FPS;
                            s.received += 1;
                            self.queue.push_back((ft, buf));
                        }
                        Err(_) => break,
                    }
                }
            }
            // Chọn frame mới nhất có thời gian <= playhead.
            let mut pick: Option<(f64, Vec<u8>)> = None;
            while let Some((ft, _)) = self.queue.front() {
                if *ft <= t + 0.001 {
                    pick = self.queue.pop_front();
                } else {
                    break;
                }
            }
            if let Some((ft, buf)) = pick {
                self.upload(ctx, buf);
                self.shown_t = ft;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        } else {
            // Dừng: bỏ stream, giữ frame cuối; chỉ giải mã frame mới khi playhead đổi.
            if self.stream.is_some() {
                self.stream = None;
                self.queue.clear();
            }
            if !self.still_inflight && (self.tex.is_none() || (self.shown_t - t).abs() > 0.03) {
                self.request_still(path, t);
            }
            if self.still_inflight {
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
            }
        }
        self.tex.clone()
    }
}
