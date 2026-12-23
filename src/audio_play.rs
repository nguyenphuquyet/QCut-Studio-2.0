//! Phát tiếng trong stage preview, trộn giống bản export:
//! tiếng gốc (có ducking khi có giọng lồng) + giọng lồng TTS + nhạc nền (fade, loop, duck).
//!
//! Một tiến trình FFmpeg dựng filter graph từ playhead `t0`, xuất f32le 44.1 kHz stereo;
//! thread nền đẩy từng khối 0.1s vào rodio::Sink. Graph chỉ gói tối đa MAX_DUB câu lồng tiếng
//! mỗi lần; gần hết cửa sổ thì tự dựng lại từ playhead hiện tại.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::buffer::SamplesBuffer;
use rodio::{OutputStream, OutputStreamHandle, Sink};

use crate::db::Db;
use crate::model::*;
use crate::process::hidden_command;
use crate::render::{balanced_max, duck_expr};

const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const CHUNK_FRAMES: usize = (RATE / 10) as usize; // 0.1 s
const MAX_QUEUED: usize = 6;
const MAX_DUB: usize = 60;

struct MixPlan {
    args: Vec<String>,
    window_end: f64,
}

fn push_input(args: &mut Vec<String>, seek: f64, path: &Path, looped: bool) {
    if looped {
        args.push("-stream_loop".into());
        args.push("-1".into());
    }
    if seek > 0.001 {
        args.push("-ss".into());
        args.push(format!("{:.3}", seek));
    }
    args.push("-i".into());
    args.push(path.to_string_lossy().to_string());
}

/// Dựng lệnh FFmpeg cho preview từ thời điểm `t0`. None nếu không có gì để phát.
fn build_plan(db: &Db, p: &Project, t0: f64) -> Option<MixPlan> {
    let media = p.media.as_ref()?;
    let duration = p.timeline_duration();
    let mut args: Vec<String> = vec!["-v".into(), "error".into(), "-nostdin".into()];
    let mut filters: Vec<String> = Vec::new();
    let mut inputs = 0usize;
    let mut audio_path = String::new();
    let mut window_end = f64::INFINITY;
    let norm = "aresample=44100,aformat=channel_layouts=stereo,asetpts=N/SR/TB";

    // --- giọng lồng ---
    let mut timeline: Vec<AudioEntry> =
        if p.features.dubbing && p.mix.mode != "original" {
            audio_timeline(p, false).unwrap_or_default()
        } else {
            Vec::new()
        };
    timeline.retain(|e| e.end > t0 + 0.02);
    timeline.sort_by_key(|e| e.delay_samples);
    if timeline.len() > MAX_DUB {
        window_end = timeline[MAX_DUB].start;
        timeline.truncate(MAX_DUB);
    }
    let mut dub_labels: Vec<String> = Vec::new();
    let mut speech_exprs: Vec<String> = Vec::new();
    let mut dub_inputs: Vec<(usize, f64, f64, f64)> = Vec::new();
    for e in &timeline {
        let Ok(path) = db.asset(&e.segment.audio) else { continue };
        let skip = (t0 - e.start).max(0.0);
        let delay_ms = (e.start - t0).max(0.0) * 1000.0;
        push_input(&mut args, skip, &path, false);
        dub_inputs.push((inputs, delay_ms, e.segment.volume * p.mix.dub, skip));
        inputs += 1;
        speech_exprs.push(duck_expr(
            e.start - t0,
            e.end - t0,
            p.mix.fade_in,
            p.mix.fade_out,
        ));
    }
    for (k, (idx, delay_ms, vol, _)) in dub_inputs.iter().enumerate() {
        // adelay takes integer milliseconds per channel.
        let delay_ms = delay_ms.round() as i64;
        filters.push(format!(
            "[{}:a:0]{},volume={},adelay={}|{}[d{}]",
            idx, norm, vol, delay_ms, delay_ms, k
        ));
        dub_labels.push(format!("[d{}]", k));
    }
    let has_dub = !dub_labels.is_empty();
    if has_dub {
        if dub_labels.len() == 1 {
            filters.push(format!("{}anull[dubmix]", dub_labels[0]));
        } else {
            filters.push(format!(
                "{}amix=inputs={}:normalize=0:duration=longest:dropout_transition=0[dubmix]",
                dub_labels.concat(),
                dub_labels.len()
            ));
        }
        audio_path = "dubmix".into();
    }
    let speech = if has_dub {
        balanced_max(&speech_exprs)
    } else {
        String::new()
    };

    // --- tiếng gốc ---
    if p.features.original && media.has_audio && p.mix.mode != "dub" {
        if let Ok(path) = db.asset(&media.file) {
            let mut original_label = String::new();
            if p.video_is_full_source() {
                push_input(&mut args, t0, &path, false);
                let idx = inputs;
                inputs += 1;
                filters.push(format!(
                    "[{}:a:0]{},volume={}[original]",
                    idx, norm, p.mix.original
                ));
                original_label = "original".into();
            } else {
                // Timeline đã cắt/xoá đoạn: dựng audio gốc từ đúng các clip còn lại.
                let clips = p.effective_video_clips();
                let mut labels: Vec<String> = Vec::new();
                let mut cursor = 0.0;
                let mut k = 0usize;
                for c in &clips {
                    let len = (c.source_end - c.source_start).max(0.0);
                    let ts = cursor;
                    let te = cursor + len;
                    cursor = te;
                    if len <= 0.001 || te <= t0 + 0.001 {
                        continue;
                    }
                    let begin_tl = ts.max(t0);
                    let avail = te - begin_tl;
                    if avail <= 0.02 {
                        continue;
                    }
                    let seek = c.source_start + (begin_tl - ts);
                    args.push("-ss".into());
                    args.push(format!("{:.3}", seek.max(0.0)));
                    args.push("-t".into());
                    args.push(format!("{:.3}", avail));
                    args.push("-i".into());
                    args.push(path.to_string_lossy().to_string());
                    let idx = inputs;
                    inputs += 1;
                    let tag = format!("orig{}", k);
                    k += 1;
                    filters.push(format!(
                        "[{}:a:0]aresample=44100,aformat=channel_layouts=stereo,atrim=duration={:.3},asetpts=N/SR/TB[{}]",
                        idx, avail, tag
                    ));
                    labels.push(tag);
                }
                if !labels.is_empty() {
                    let cat = if labels.len() == 1 {
                        labels[0].clone()
                    } else {
                        let joined: String =
                            labels.iter().map(|x| format!("[{}]", x)).collect();
                        filters.push(format!(
                            "{}concat=n={}:v=0:a=1[origcat]",
                            joined,
                            labels.len()
                        ));
                        "origcat".to_string()
                    };
                    filters.push(format!(
                        "[{}]volume={}[original]",
                        cat, p.mix.original
                    ));
                    original_label = "original".into();
                }
            }
            if !original_label.is_empty() {
                if has_dub {
                    if p.mix.mode == "voiceover" {
                        filters.push(format!(
                            "[original]volume='1-(1-{})*({})':eval=frame[ducked]",
                            p.mix.duck, speech
                        ));
                        filters.push(
                            "[ducked][dubmix]amix=inputs=2:normalize=0:duration=longest[aout]"
                                .into(),
                        );
                    } else {
                        filters.push(
                            "[original][dubmix]amix=inputs=2:normalize=0:duration=longest[aout]"
                                .into(),
                        );
                    }
                    audio_path = "aout".into();
                } else {
                    audio_path = "original".into();
                }
            }
        }
    }

    // --- nhạc nền ---
    let mut bus: Vec<String> = Vec::new();
    if p.features.music {
        for m in &p.music {
            if m.muted || m.asset.is_empty() || m.volume <= 0.0 {
                continue;
            }
            let at = m.start.max(0.0);
            let end_abs = duration.min(m.end);
            let begin = at.max(t0);
            let len = end_abs - begin;
            if len <= 0.05 {
                continue;
            }
            // Nhạc thư viện chưa tải về thì bỏ qua trong preview (export sẽ tải).
            let Ok(path) = db.asset(&m.asset) else { continue };
            if !path.is_file() {
                continue;
            }
            push_input(&mut args, begin - at, &path, m.r#loop);
            let idx = inputs;
            inputs += 1;
            let fin = if at >= t0 { m.fade_in.min(len / 2.0) } else { 0.0 };
            let fout = m.fade_out.min(len / 2.0);
            let mut chain: Vec<String> = vec![
                "aresample=44100".into(),
                "aformat=channel_layouts=stereo".into(),
                format!("atrim=duration={}", len),
                "asetpts=N/SR/TB".into(),
                format!("volume={}", m.volume),
            ];
            if fin > 0.0 {
                chain.push(format!("afade=t=in:st=0:d={}", fin));
            }
            if fout > 0.0 {
                chain.push(format!("afade=t=out:st={}:d={}", len - fout, fout));
            }
            let delay_ms = ((begin - t0) * 1000.0).round() as i64;
            if delay_ms > 0 {
                chain.push(format!("adelay={}|{}", delay_ms, delay_ms));
            }
            if m.duck && has_dub {
                chain.push(format!(
                    "volume='1-(1-{})*({})':eval=frame",
                    m.duck_to, speech
                ));
            }
            let tag = format!("music{}", bus.len());
            filters.push(format!("[{}:a:0]{}[{}]", idx, chain.join(","), tag));
            bus.push(tag);
        }
    }
    if !bus.is_empty() {
        let music_out = if bus.len() > 1 {
            let labels: String = bus.iter().map(|x| format!("[{}]", x)).collect();
            filters.push(format!(
                "{}amix=inputs={}:normalize=0:duration=longest[musicbus]",
                labels,
                bus.len()
            ));
            "musicbus".to_string()
        } else {
            bus[0].clone()
        };
        if !audio_path.is_empty() {
            filters.push(format!(
                "[{}][{}]amix=inputs=2:normalize=0:duration=longest[withmusic]",
                audio_path, music_out
            ));
            audio_path = "withmusic".into();
        } else {
            audio_path = music_out;
        }
    }
    if audio_path.is_empty() || inputs == 0 {
        return None;
    }
    filters.push(format!(
        "[{}]aformat=sample_fmts=flt:channel_layouts=stereo,aresample=44100[final]",
        audio_path
    ));
    args.extend([
        "-filter_complex".into(),
        filters.join(";"),
        "-map".into(),
        "[final]".into(),
        "-f".into(),
        "f32le".into(),
        "-ar".into(),
        "44100".into(),
        "-ac".into(),
        "2".into(),
        "pipe:1".into(),
    ]);
    Some(MixPlan { args, window_end })
}

struct Playback {
    sink: Arc<Sink>,
    stop: Arc<AtomicBool>,
    child: Child,
    window_end: f64,
    /// Set by the reader thread once the first decoded audio chunk is queued.
    primed: Arc<AtomicBool>,
    /// True once the sink has been started (after priming).
    started: bool,
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.sink.stop();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct AudioPlayer {
    ffmpeg: String,
    out: Option<(OutputStream, OutputStreamHandle)>,
    out_failed: bool,
    current: Option<Playback>,
    /// Đang phát nhưng không có nguồn tiếng nào (tránh dựng lại graph mỗi frame).
    silent: bool,
    /// Playhead ở lần update trước, để phát hiện seek/nhảy vị trí khi đang phát.
    last_t: f64,
    pub last_error: String,
}

impl AudioPlayer {
    pub fn new(ffmpeg: String) -> Self {
        Self {
            ffmpeg,
            out: None,
            out_failed: false,
            current: None,
            silent: false,
            last_t: f64::NAN,
            last_error: String::new(),
        }
    }

    pub fn set_ffmpeg(&mut self, ffmpeg: String) {
        if self.ffmpeg != ffmpeg {
            self.ffmpeg = ffmpeg;
            self.stop();
        }
    }

    pub fn stop(&mut self) {
        self.current = None;
        self.silent = false;
    }

    fn start(&mut self, db: &Db, p: &Project, t: f64) {
        let Some(plan) = build_plan(db, p, t) else {
            self.silent = true;
            return;
        };
        if self.out.is_none() && !self.out_failed {
            match OutputStream::try_default() {
                Ok(o) => self.out = Some(o),
                Err(e) => {
                    self.out_failed = true;
                    self.last_error = format!("Không mở được thiết bị âm thanh: {}", e);
                }
            }
        }
        let Some((_, handle)) = &self.out else {
            self.silent = true;
            return;
        };
        let sink = match Sink::try_new(handle) {
            Ok(s) => Arc::new(s),
            Err(e) => {
                self.last_error = format!("Không tạo được luồng phát âm thanh: {}", e);
                self.silent = true;
                return;
            }
        };
        // Keep the audio paused while FFmpeg starts and decodes the first
        // chunk; the playback clock is held until `primed` is set so video and
        // sound always start from the same playhead position.
        sink.pause();
        let mut cmd = hidden_command(&self.ffmpeg);
        cmd.args(&plan.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                self.last_error = format!("Không chạy được FFmpeg để phát tiếng: {}", e);
                self.silent = true;
                return;
            }
        };
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            self.silent = true;
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let primed = Arc::new(AtomicBool::new(false));
        {
            let sink = Arc::clone(&sink);
            let stop = Arc::clone(&stop);
            let primed = Arc::clone(&primed);
            std::thread::spawn(move || {
                let mut raw = vec![0u8; CHUNK_FRAMES * CHANNELS as usize * 4];
                // Sink::len() counts queued samples, so bound the queue in
                // samples (MAX_QUEUED chunks of audio ≈ 0.6 s of headroom).
                let max_queued_samples = MAX_QUEUED * CHUNK_FRAMES * CHANNELS as usize;
                loop {
                    while sink.len() > max_queued_samples && !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    if stop.load(Ordering::Relaxed) || stdout.read_exact(&mut raw).is_err() {
                        break;
                    }
                    let samples: Vec<f32> = raw
                        .chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .collect();
                    sink.append(SamplesBuffer::new(CHANNELS, RATE, samples));
                    primed.store(true, Ordering::Relaxed);
                }
                // Never leave the playback clock waiting if FFmpeg produced no
                // output (e.g. a filter error): fall back to silent playback.
                primed.store(true, Ordering::Relaxed);
            });
        }
        self.last_error.clear();
        self.current = Some(Playback {
            sink,
            stop,
            child,
            window_end: plan.window_end,
            primed,
            started: false,
        });
    }

    /// Gọi mỗi frame trong `poll`. Trả về `true` khi đồng hồ phát (video/phụ đề)
    /// được phép chạy tiếp; trả về `false` trong lúc chờ FFmpeg nạp chunk âm
    /// thanh đầu tiên để hình và tiếng luôn khớp nhau.
    pub fn update(
        &mut self,
        db: &Db,
        project: Option<&Project>,
        t: f64,
        playing: bool,
        volume: f32,
        muted: bool,
    ) -> bool {
        let Some(p) = project else {
            self.stop();
            return true;
        };
        if !playing {
            self.stop();
            return true;
        }
        if let Some(c) = &self.current {
            // Hết cửa sổ câu lồng tiếng hoặc playhead nhảy (seek/skip): dựng
            // lại audio từ đúng vị trí playhead hiện tại.
            if t >= c.window_end - 1.0 || (t - self.last_t).abs() > 0.5 {
                self.current = None;
            }
        }
        self.last_t = t;
        if self.current.is_none() && !self.silent && !self.ffmpeg.trim().is_empty() {
            self.start(db, p, t);
        }
        if let Some(c) = &mut self.current {
            c.sink
                .set_volume(if muted { 0.0 } else { volume.clamp(0.0, 1.0) });
            if !c.started {
                if c.primed.load(Ordering::Relaxed) {
                    c.sink.play();
                    c.started = true;
                } else {
                    return false;
                }
            }
        }
        true
    }
}
