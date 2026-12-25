//! Đường export dùng GPU compositor wgpu + pipeline đa luồng có bounded queue.
//!
//! Luồng dữ liệu:
//!   FFmpeg decode (rawvideo RGBA, pipe) --thread--> sync_channel(4) -->
//!   wgpu compositor (WGSL, từng frame) --> sync_channel(4) -->
//!   FFmpeg encode (rawvideo pipe + audio gốc/lồng tiếng/nhạc nền trộn) --> MP4.
//!
//! Phạm vi v1 (nếu không thỏa → trả `NotEligible` để `render()` tự dùng
//! đường FFmpeg filter_complex CPU như cũ):
//! - Đúng 1 lớp video identity, độ phân giải/canvas/fps = nguồn.
//! - Hỗ trợ timeline đã cắt EDL (nhiều clip): decode từng clip bằng input
//!   `-ss/-t` + concat filter, audio gốc ghép từng clip tương ứng; nhiều clip
//!   dùng decode CPU (không bật `-hwaccel`) để tránh lệch timestamp/thiết bị.
//! - Lớp phụ (chỉ hard subtitle/text/image) được raster bằng resvg (SVG) rồi
//!   composite trên GPU; không hỗ trợ glass/overlay/blend đặc biệt.
//! - Encoder chọn qua `hardware::select_encoder` (phần cứng nếu probe được, vd
//!   `h264_nvenc`, kèm decode phần cứng ưu tiên CUDA; nếu lỗi lúc chạy `render()`
//!   tự fallback filter graph CPU). Nhiều clip dùng decode CPU.
//! - Audio: tiếng gốc (kể cả EDL), lồng tiếng (mix/voiceover/dub, ducking) và
//!   nhạc nền (loop/fade/ducking) dựng bằng FFmpeg filter_complex rồi encode
//!   AAC như đường CPU; phụ đề mềm chưa hỗ trợ. Không phải zero-copy: frame đi
//!   qua CPU pipe (Level 3/4).
//! - TODO(màu): đường GPU hiện ép decode `-pix_fmt rgba` và encode `-pix_fmt yuv420p`
//!   theo mặc định, chưa chỉ định matrix/range và chưa gắn tag màu nguồn → có thể
//!   lệch màu/mất tag bt709/bt601. Cần probe ColorSpec và áp dụng cách tương tự
//!   filter CPU (scale in/out_color_matrix + out_range + setparams) trước khi bật mặc định.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};

use crate::db::Db;
use crate::export::gpu_compositor::{GpuCompositor, LayerSpec, RgbaImage};
use crate::export::{config, hardware, sysinfo};
use crate::model::*;
use crate::process::{self, hidden_command};

pub enum GpuAttempt {
    Done(String),
    NotEligible(String),
}

struct TempGuard(PathBuf);
impl Drop for TempGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn is_visible(l: &Layer, p: &Project, o: &ExportOptions) -> bool {
    if l.hidden {
        return false;
    }
    match feature_for(l) {
        Some(k) => {
            p.features.get(k)
                && o.components.get(k)
                && (k != "subtitle" || o.subtitle_mode == "hard")
        }
        None => o.components.video,
    }
}

fn subtitle_text_at(p: &Project, l: &Layer, t: f64) -> String {
    if !(t >= l.start && t < l.end) {
        return String::new();
    }
    match p.segments.iter().find(|s| t >= s.start && t < s.end) {
        Some(s) if !s.subtitle.is_empty() => s.subtitle.clone(),
        Some(s) if !s.translation.is_empty() => s.translation.clone(),
        Some(s) => s.original.clone(),
        None => String::new(),
    }
}

fn check_eligible(p: &Project, o: &ExportOptions, media: &Media) -> Result<(u32, u32, f64), String> {
    if media.width <= 1.0 || media.height <= 1.0 {
        return Err("Media không có luồng hình ảnh".into());
    }
    if o.fps != "original" {
        return Err("GPU compositor v1 chỉ hỗ trợ FPS gốc".into());
    }
    let codec = o.codec.trim().to_lowercase();
    if codec == "av1" || o.bit_depth >= 9.5 {
        return Err("GPU compositor v1 chưa hỗ trợ AV1/10-bit".into());
    }
    if o.components.subtitle && p.features.subtitle && o.subtitle_mode == "soft" {
        return Err("GPU compositor v1 chưa hỗ trợ phụ đề track mềm".into());
    }
    let w = crate::render::even(o.width);
    let h = crate::render::even(o.height);
    if (w - media.width).abs() > 0.5
        || (h - media.height).abs() > 0.5
        || (p.canvas.width - w).abs() > 0.5
        || (p.canvas.height - h).abs() > 0.5
    {
        return Err("GPU compositor v1 yêu cầu độ phân giải/canvas trùng video gốc".into());
    }
    let mut video_count = 0usize;
    for l in &p.layers {
        if !is_visible(l, p, o) {
            continue;
        }
        match l.kind.as_str() {
            "video" => {
                video_count += 1;
                if l.x != 0.0
                    || l.y != 0.0
                    || (l.width - w).abs() > 0.5
                    || (l.height - h).abs() > 0.5
                    || l.scale != 1.0
                    || l.rotation != 0.0
                    || l.opacity != 1.0
                    || l.flip_h
                    || l.flip_v
                {
                    return Err("Lớp video có biến đổi — GPU compositor v1 chưa hỗ trợ".into());
                }
            }
            "subtitle" | "text" | "image" => {}
            "glass" | "overlay" => {
                return Err(format!("GPU compositor v1 chưa hỗ trợ lớp {}", l.kind));
            }
            other => return Err(format!("GPU compositor v1 chưa hỗ trợ lớp {}", other)),
        }
    }
    if video_count != 1 {
        return Err("GPU compositor v1 cần đúng 1 lớp video gốc".into());
    }
    let fps = if media.fps > 0.0 { media.fps } else { 30.0 };
    Ok((w as u32, h as u32, fps))
}

fn premul_to_straight(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    rgba
}

fn raster_layer(
    db: &Db,
    p: &Project,
    l: &Layer,
    text: &str,
    w: u32,
    h: u32,
) -> Result<RgbaImage, String> {
    let mut image_url = String::new();
    if l.kind == "image" && !l.asset.is_empty() {
        let path = db.asset(&l.asset)?;
        let raw = fs::read(&path).map_err(|e| e.to_string())?;
        let ext = std::path::Path::new(&l.asset)
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
        image_url = format!("data:image/{};base64,{}", ext, b64);
    }
    let svg = canvas_svg_sized(p, l, text, &image_url, w as f64, h as f64);
    let raster = crate::render::svg_to_raster(&svg, w, h)?;
    Ok(RgbaImage {
        width: w,
        height: h,
        data: premul_to_straight(raster.rgba_premul),
    })
}

fn str_vec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

pub fn try_render(
    db: &Db,
    p: &Project,
    o: &ExportOptions,
    job_id: &str,
    ffmpeg: &str,
    ffprobe: &str,
    export_dir: &str,
) -> Result<GpuAttempt, String> {
    let Some(media) = p.media.as_ref() else {
        return Ok(GpuAttempt::NotEligible("Chưa có media".into()));
    };
    let (w, h, fps) = match check_eligible(p, o, media) {
        Ok(v) => v,
        Err(reason) => return Ok(GpuAttempt::NotEligible(reason)),
    };
    let comp = match GpuCompositor::new() {
        Ok(c) => c,
        Err(e) if e.starts_with("NO_ADAPTER:") => return Ok(GpuAttempt::NotEligible(e)),
        Err(e) => return Err(e),
    };
    let caps = hardware::detect_cached(ffmpeg);
    let choice = hardware::select_encoder(&caps, &o.codec, o.hardware, &o.hardware_encoder, 8);
    if hardware::is_vaapi_encoder(&choice.encoder) {
        return Ok(GpuAttempt::NotEligible(
            "GPU compositor v1 chưa hỗ trợ encoder VAAPI".into(),
        ));
    }
    let src_path = db.asset(&media.file)?;
    let duration = p.timeline_duration().max(0.01);
    let total_frames = ((duration * fps).round() as u64).max(1);
    let original = o.components.original
        && p.features.original
        && media.has_audio
        && p.mix.mode != "dub";
    let dub_enabled = o.components.dubbing && p.features.dubbing && p.mix.mode != "original";
    let timeline = if dub_enabled {
        audio_timeline(p, false)?
    } else {
        Vec::new()
    };
    let thread_plan = config::thread_plan(o, choice.hardware);
    let temp = db.root.join(format!("render-gpu-{}-{}", job_id, new_id()));
    fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
    let _temp_guard = TempGuard(temp.clone());

    // Đường ra giống render(): ưu tiên export_dir, nếu không ghi vào assets.
    let mut out_dir: Option<PathBuf> = None;
    let wanted = export_dir.trim().to_string();
    if !wanted.is_empty() {
        let dir = PathBuf::from(&wanted);
        if crate::render::is_writable_dir(&dir).is_ok() {
            out_dir = Some(dir);
        }
    }
    let output_name = format!("{}.mp4", new_id());
    let dest = if let Some(dir) = &out_dir {
        dir.join(format!(".qcut-{}.part.mp4", job_id))
    } else {
        db.asset(&output_name)?
    };
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }

    // Danh sách đoạn nguồn cần nối theo timeline (rỗng/cắt EDL).
    let has_cuts = !p.video_is_full_source();
    let clip_plan: Vec<(f64, f64)> = if has_cuts {
        p.effective_video_clips()
            .into_iter()
            .map(|c| (c.source_start.max(0.0), c.source_end.max(c.source_start)))
            .filter(|(s, e)| e - s > 0.001)
            .collect()
    } else {
        vec![(0.0, duration)]
    };
    if clip_plan.is_empty() {
        return Ok(GpuAttempt::NotEligible("Timeline không còn đoạn video nào".into()));
    }
    let src_path_s = src_path.to_string_lossy().to_string();

    // ---- FFmpeg decode (rawvideo RGBA) ----
    let mut dec_args = str_vec(&["-hide_banner", "-v", "error", "-nostdin"]);
    // Decode phần cứng chỉ bật cho nguồn liền mạch; nhiều clip dùng filter concat CPU
    // để tránh khác biệt timestamp/hwaccel giữa các input.
    let hw_decoder = if o.hardware && !has_cuts {
        hardware::probe_decode_for_encoder(&caps, &src_path, &choice.encoder)
            .filter(|hw| hw != "vaapi")
    } else {
        None
    };
    if !has_cuts {
        if let Some(hw) = &hw_decoder {
            dec_args.push("-hwaccel".into());
            dec_args.push(hw.clone());
        }
        dec_args.extend(str_vec(&["-i"]));
        dec_args.push(src_path_s.clone());
        dec_args.extend(str_vec(&[
            "-an",
            "-t",
            &format!("{:.3}", duration),
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ]));
    } else if clip_plan.len() == 1 {
        let (s, e) = clip_plan[0];
        dec_args.extend(str_vec(&["-ss", &format!("{:.6}", s), "-t", &format!("{:.6}", e - s), "-i"]));
        dec_args.push(src_path_s.clone());
        dec_args.extend(str_vec(&["-an", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]));
    } else {
        for (s, e) in &clip_plan {
            dec_args.extend(str_vec(&["-ss", &format!("{:.6}", s), "-t", &format!("{:.6}", e - s), "-i"]));
            dec_args.push(src_path_s.clone());
        }
        let n = clip_plan.len();
        let mut fg = String::new();
        for k in 0..n {
            fg.push_str(&format!("[{k}:v]setpts=PTS-STARTPTS[v{k}];"));
        }
        for k in 0..n {
            fg.push_str(&format!("[v{k}]"));
        }
        fg.push_str(&format!("concat=n={n}:v=1:a=0[vout]"));
        dec_args.extend(str_vec(&["-filter_complex"]));
        dec_args.push(fg);
        dec_args.extend(str_vec(&[
            "-map",
            "[vout]",
            "-vsync",
            "0",
            "-an",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ]));
    }

    // ---- FFmpeg encode ----
    let mut enc_args = str_vec(&[
        "-hide_banner",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
    ]);
    enc_args.push(format!("{}x{}", w, h));
    enc_args.extend(str_vec(&["-r"]));
    enc_args.push(fps.to_string());
    enc_args.extend(str_vec(&["-i", "pipe:0"]));
    let mut enc_inputs = 1usize;
    let mut enc_filters: Vec<String> = Vec::new();
    let mut enc_audio = String::new();
    let audio_desc;

    // ---- Audio: lồng tiếng (trộn WAV trước bằng mix_dubbing) ----
    let dub_wav: Option<String> = if dub_enabled && !timeline.is_empty() {
        Some(crate::render::mix_dubbing(
            db,
            ffmpeg,
            ffprobe,
            &timeline,
            p.mix.dub,
            &temp,
            job_id,
        )?)
    } else {
        None
    };

    // ---- Audio: tiếng gốc (hỗ trợ EDL nhiều clip) ----
    if original {
        if !has_cuts {
            enc_args.extend(str_vec(&["-i"]));
            enc_args.push(src_path_s.clone());
            let idx = enc_inputs;
            enc_inputs += 1;
            enc_filters.push(format!(
                "[{}:a:0]aresample=48000,asetpts=N/SR/TB,volume={}[original]",
                idx, p.mix.original
            ));
            enc_audio = "original".into();
        } else if clip_plan.len() == 1 {
            let (s, e) = clip_plan[0];
            let len = (e - s).max(0.001);
            enc_args.extend(str_vec(&[
                "-ss",
                &format!("{:.6}", s),
                "-t",
                &format!("{:.6}", len),
                "-i",
            ]));
            enc_args.push(src_path_s.clone());
            let idx = enc_inputs;
            enc_inputs += 1;
            enc_filters.push(format!(
                "[{}:a:0]atrim=duration={:.6},asetpts=PTS-STARTPTS,aresample=48000,volume={}[original]",
                idx, len, p.mix.original
            ));
            enc_audio = "original".into();
        } else {
            let first_idx = enc_inputs;
            for (s, e) in &clip_plan {
                let len = (e - s).max(0.001);
                enc_args.extend(str_vec(&[
                    "-ss",
                    &format!("{:.6}", s),
                    "-t",
                    &format!("{:.6}", len),
                    "-i",
                ]));
                enc_args.push(src_path_s.clone());
                let idx = enc_inputs;
                enc_inputs += 1;
                enc_filters.push(format!(
                    "[{}:a:0]atrim=duration={:.6},asetpts=PTS-STARTPTS[aclip{}]",
                    idx,
                    len,
                    idx - first_idx
                ));
            }
            let n = clip_plan.len();
            let labels: String = (0..n)
                .map(|k| format!("[aclip{}]", k))
                .collect();
            enc_filters.push(format!(
                "{}concat=n={}:v=0:a=1,aresample=48000,volume={}[original]",
                labels, n, p.mix.original
            ));
            enc_audio = "original".into();
        }
    }

    // ---- Audio: trộn lồng tiếng (voiceover ducking hoặc amix) ----
    if let Some(wav) = dub_wav {
        enc_args.extend(str_vec(&["-i"]));
        enc_args.push(wav);
        let idx = enc_inputs;
        enc_inputs += 1;
        enc_filters.push(format!(
            "[{}:a:0]aresample=48000,asetpts=N/SR/TB[dubmix]",
            idx
        ));
        if !enc_audio.is_empty() {
            if p.mix.mode == "voiceover" && !timeline.is_empty() {
                let active: Vec<String> = timeline
                    .iter()
                    .map(|e| crate::render::duck_expr(e.start, e.end, p.mix.fade_in, p.mix.fade_out))
                    .collect();
                let amount = crate::render::balanced_max(&active);
                let cur = enc_audio.clone();
                enc_filters.push(format!(
                    "[{}]volume='1-(1-{})*({})':eval=frame[ducked]",
                    cur, p.mix.duck, amount
                ));
                enc_filters.push(
                    "[ducked][dubmix]amix=inputs=2:normalize=0:duration=longest[aout]".into(),
                );
            } else {
                let cur = enc_audio.clone();
                enc_filters.push(format!(
                    "[{}][dubmix]amix=inputs=2:normalize=0:duration=longest[aout]",
                    cur
                ));
            }
            enc_audio = "aout".into();
        } else {
            enc_audio = "dubmix".into();
        }
    }

    // ---- Audio: nhạc nền (loop/fade/ducking) ----
    let music_tracks: Vec<&Music> = if p.features.music && o.components.music {
        p.music
            .iter()
            .filter(|m| {
                !m.muted
                    && !m.asset.is_empty()
                    && m.volume > 0.0
                    && (duration.min(m.end) - m.start.max(0.0)) > 0.05
            })
            .collect()
    } else {
        Vec::new()
    };
    if !music_tracks.is_empty() {
        let speech = if !timeline.is_empty() {
            let exprs: Vec<String> = timeline
                .iter()
                .map(|e| crate::render::duck_expr(e.start, e.end, p.mix.fade_in, p.mix.fade_out))
                .collect();
            crate::render::balanced_max(&exprs)
        } else {
            String::new()
        };
        let mut bus: Vec<String> = Vec::new();
        for m in &music_tracks {
            if is_library_file(&m.asset) {
                let _ = crate::library::ensure_library_file(db, &m.asset)?;
            }
            let at = m.start.max(0.0);
            let len = duration.min(m.end) - at;
            let fin = m.fade_in.min(len / 2.0);
            let fout = m.fade_out.min(len / 2.0);
            let tag = format!("music{}", bus.len());
            if m.r#loop {
                enc_args.extend(str_vec(&["-stream_loop", "-1"]));
            }
            enc_args.extend(str_vec(&["-i"]));
            enc_args.push(db.asset(&m.asset)?.to_string_lossy().to_string());
            let idx = enc_inputs;
            enc_inputs += 1;
            let mut chain: Vec<String> = vec![
                "aresample=48000".into(),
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
            if at > 0.0 {
                let ms = (at * 1000.0).round() as i64;
                chain.push(format!("adelay={}|{}", ms, ms));
            }
            if m.duck && !speech.is_empty() {
                chain.push(format!(
                    "volume='1-(1-{})*({})':eval=frame",
                    m.duck_to, speech
                ));
            }
            enc_filters.push(format!(
                "[{}:a:0]{}[{}]",
                idx,
                chain.join(","),
                tag
            ));
            bus.push(tag);
        }
        if !bus.is_empty() {
            let mut music_out = bus[0].clone();
            if bus.len() > 1 {
                let labels: String = bus.iter().map(|x| format!("[{}]", x)).collect();
                enc_filters.push(format!(
                    "{}amix=inputs={}:normalize=0:duration=longest[musicbus]",
                    labels,
                    bus.len()
                ));
                music_out = "musicbus".into();
            }
            if !enc_audio.is_empty() {
                let cur = enc_audio.clone();
                enc_filters.push(format!(
                    "[{}][{}]amix=inputs=2:normalize=0:duration=longest[withmusic]",
                    cur, music_out
                ));
                enc_audio = "withmusic".into();
            } else {
                enc_audio = music_out;
            }
        }
    }

    if !enc_audio.is_empty() {
        enc_filters.push(format!(
            "[{}]apad,atrim=duration={},asetpts=N/SR/TB[final_audio]",
            enc_audio, duration
        ));
        enc_audio = "final_audio".into();
        audio_desc = if dub_enabled && !timeline.is_empty() {
            "audio gốc + lồng tiếng + nhạc"
        } else if !music_tracks.is_empty() {
            "audio gốc + nhạc"
        } else {
            "audio gốc"
        };
    } else {
        audio_desc = "không audio";
    }

    enc_args.extend(str_vec(&["-map", "0:v:0"]));
    if !enc_audio.is_empty() {
        enc_args.extend(str_vec(&["-filter_complex"]));
        enc_args.push(enc_filters.join(";"));
        enc_args.extend(str_vec(&["-map"]));
        enc_args.push(format!("[{}]", enc_audio));
        enc_args.extend(str_vec(&["-c:a", "aac", "-b:a"]));
        enc_args.push(format!("{}k", o.audio_bitrate));
    } else {
        enc_args.push("-an".into());
    }
    enc_args.extend(str_vec(&["-c:v"]));
    enc_args.push(choice.encoder.clone());
    enc_args.extend(str_vec(&["-pix_fmt", "yuv420p"]));
    let is_sw = !choice.hardware;
    if is_sw {
        enc_args.extend(str_vec(&["-preset"]));
        enc_args.push(config::normalize_preset(&o.preset));
        enc_args.extend(str_vec(&["-crf"]));
        enc_args.push(o.quality.to_string());
        if o.bitrate > 0.0 {
            enc_args.extend(str_vec(&["-b:v"]));
            enc_args.push(format!("{}k", o.bitrate));
        }
        let codec_opt = o.codec.trim().to_lowercase();
        let profile = o.profile.trim().to_lowercase();
        let codec_is_h265 = codec_opt == "h265" || codec_opt == "hevc";
        let allowed = (codec_opt == "h264"
            && matches!(profile.as_str(), "baseline" | "main" | "high"))
            || (codec_is_h265 && profile == "main");
        if allowed {
            enc_args.extend(str_vec(&["-profile:v"]));
            enc_args.push(profile);
        }
    } else {
        let rate = if o.bitrate > 0.0 {
            o.bitrate
        } else {
            (w as f64 * h as f64 * fps * 0.08 / 1000.0).round().max(1.0)
        };
        enc_args.extend(str_vec(&["-b:v"]));
        enc_args.push(format!("{}k", rate));
    }
    if o.gop >= 1.0 && o.gop.is_finite() {
        enc_args.extend(str_vec(&["-g"]));
        enc_args.push((o.gop.round() as i64).clamp(1, 1_000_000).to_string());
    }
    if is_sw && o.bframes >= 1.0 && o.bframes.is_finite() {
        enc_args.extend(str_vec(&["-bf"]));
        enc_args.push((o.bframes.round() as i64).clamp(0, 16).to_string());
    }
    enc_args.extend(str_vec(&["-threads"]));
    enc_args.push(thread_plan.encoder_threads.to_string());
    enc_args.extend(str_vec(&["-t"]));
    enc_args.push(duration.to_string());
    enc_args.extend(str_vec(&["-movflags", "+faststart", "-progress", "pipe:1", "-nostats"]));
    enc_args.push(dest.to_string_lossy().to_string());

    let _ = db.job_update(
        job_id,
        crate::db::JobPatch {
            step: Some(format!(
                "GPU compositor wgpu ({}) · {} · decode {} → encode {}",
                comp.info().adapter,
                audio_desc,
                hw_decoder.as_deref().unwrap_or("software"),
                choice.encoder
            )),
            progress: Some(0.0),
            ..Default::default()
        },
    );

    // ---- Khởi động encoder + writer/reader threads (bounded queue) ----
    let mut enc_child = hidden_command(ffmpeg)
        .args(&enc_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Không chạy được FFmpeg encoder GPU pipeline: {e}"))?;
    let mut enc_stdin = enc_child.stdin.take().ok_or("Thiếu stdin encoder")?;
    let enc_stdout = enc_child.stdout.take();
    let enc_stderr = enc_child.stderr.take();
    let (enc_tx, enc_rx) = sync_channel::<Vec<u8>>(4);
    let writer_handle = std::thread::spawn(move || -> Result<(), String> {
        while let Ok(frame) = enc_rx.recv() {
            if let Err(e) = enc_stdin.write_all(&frame) {
                return Err(format!("Ghi frame vào encoder thất bại: {e}"));
            }
        }
        let _ = enc_stdin.flush();
        Ok(())
    });
    let stdout_handle = enc_stdout.map(|mut s| {
        std::thread::spawn(move || {
            let mut sink = Vec::new();
            let _ = s.read_to_end(&mut sink);
        })
    });
    let stderr_handle = enc_stderr.map(|mut s| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = s.read_to_string(&mut text);
            text
        })
    });

    // ---- Decoder thread (bounded queue) ----
    let frame_bytes = (w as usize) * (h as usize) * 4;
    let (frame_tx, frame_rx) = sync_channel::<Vec<u8>>(4);
    let dec_ffmpeg = ffmpeg.to_string();
    let dec_handle = std::thread::spawn(move || -> Result<(), String> {
        let mut cmd = hidden_command(&dec_ffmpeg);
        cmd.args(&dec_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Không chạy được FFmpeg decoder GPU pipeline: {e}"))?;
        let mut stdout = child.stdout.take().ok_or("Thiếu stdout decoder")?;
        let mut sent = 0usize;
        loop {
            let mut buf = vec![0u8; frame_bytes];
            if stdout.read_exact(&mut buf).is_err() {
                break;
            }
            sent += 1;
            if frame_tx.send(buf).is_err() {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
        }
        drop(stdout);
        let status = child.wait().map_err(|e| e.to_string())?;
        let mut err_text = String::new();
        if let Some(mut s) = child.stderr.take() {
            let _ = s.read_to_string(&mut err_text);
        }
        if !status.success() && sent == 0 {
            return Err(format!("FFmpeg decoder GPU pipeline thất bại: {}", err_text.trim()));
        }
        Ok(())
    });

    let monitor = sysinfo::ResourceMonitor::start();
    let started = Instant::now();
    let mut cache: HashMap<String, RgbaImage> = HashMap::new();
    let mut frames_done = 0u64;
    let mut last_step = Instant::now();
    let mut pipeline_err: Option<String> = None;
    for (idx, frame_data) in frame_rx.iter().enumerate() {
        if db.is_cancelled(job_id) {
            pipeline_err = Some("Đã hủy".into());
            break;
        }
        if idx as u64 >= total_frames {
            break;
        }
        let t = (idx as f64 + 0.5) / fps;
        let frame_img = RgbaImage {
            width: w,
            height: h,
            data: frame_data,
        };
        let mut order: Vec<Option<String>> = Vec::new();
        // Lớp video gốc (nền) luôn composite trước để canvas đục hoàn toàn.
        let mut ordered_layers: Vec<&Layer> = Vec::new();
        for l in &p.layers {
            if is_visible(l, p, o) && l.kind == "video" {
                ordered_layers.push(l);
            }
        }
        for l in &p.layers {
            if is_visible(l, p, o) && l.kind != "video" {
                ordered_layers.push(l);
            }
        }
        for l in ordered_layers {
            match l.kind.as_str() {
                "video" => order.push(None),
                "subtitle" => {
                    let text = subtitle_text_at(p, l, t);
                    if !text.is_empty() {
                        let key = format!("sub:{}:{}", l.id, text);
                        if !cache.contains_key(&key) {
                            match raster_layer(db, p, l, &text, w, h) {
                                Ok(img) => {
                                    cache.insert(key.clone(), img);
                                }
                                Err(e) => {
                                    pipeline_err = Some(e);
                                    break;
                                }
                            }
                        }
                        order.push(Some(key));
                    }
                }
                "text" => {
                    if t < l.start || t >= l.end {
                        continue;
                    }
                    let key = format!("text:{}", l.id);
                    if !cache.contains_key(&key) {
                        match raster_layer(db, p, l, &l.content, w, h) {
                            Ok(img) => {
                                cache.insert(key.clone(), img);
                            }
                            Err(e) => {
                                pipeline_err = Some(e);
                                break;
                            }
                        }
                    }
                    order.push(Some(key));
                }
                "image" => {
                    if t < l.start || t >= l.end {
                        continue;
                    }
                    let key = format!("image:{}", l.id);
                    if !cache.contains_key(&key) {
                        match raster_layer(db, p, l, "", w, h) {
                            Ok(img) => {
                                cache.insert(key.clone(), img);
                            }
                            Err(e) => {
                                pipeline_err = Some(e);
                                break;
                            }
                        }
                    }
                    order.push(Some(key));
                }
                _ => {}
            }
        }
        if pipeline_err.is_some() {
            break;
        }
        let mut specs: Vec<LayerSpec> = Vec::new();
        for item in &order {
            match item {
                None => {
                    let mut spec = LayerSpec::new(&frame_img);
                    spec.width = w as f32;
                    spec.height = h as f32;
                    spec.center_x = w as f32 * 0.5;
                    spec.center_y = h as f32 * 0.5;
                    specs.push(spec);
                }
                Some(key) => {
                    if let Some(img) = cache.get(key) {
                        let mut spec = LayerSpec::new(img);
                        spec.width = w as f32;
                        spec.height = h as f32;
                        spec.center_x = w as f32 * 0.5;
                        spec.center_y = h as f32 * 0.5;
                        specs.push(spec);
                    }
                }
            }
        }
        let out = match comp.composite(w, h, &specs) {
            Ok(img) => img,
            Err(e) => {
                pipeline_err = Some(e);
                break;
            }
        };
        if enc_tx.send(out.data).is_err() {
            break;
        }
        frames_done += 1;
        if last_step.elapsed() >= Duration::from_millis(250) {
            last_step = Instant::now();
            let progress = (frames_done as f64 / total_frames as f64 * 99.0).clamp(0.0, 99.0);
            let _ = db.job_update(
                job_id,
                crate::db::JobPatch {
                    progress: Some(progress),
                    step: Some(format!(
                        "GPU compositor wgpu · frame {}/{} · {:.1} fps",
                        frames_done,
                        total_frames,
                        frames_done as f64 / started.elapsed().as_secs_f64().max(0.001)
                    )),
                    ..Default::default()
                },
            );
        }
    }
    drop(frame_rx);
    drop(enc_tx);
    let dec_res = dec_handle.join().unwrap_or_else(|_| Err("decoder thread panic".into()));
    let writer_res = writer_handle
        .join()
        .unwrap_or_else(|_| Err("encoder writer thread panic".into()));
    if let Some(h) = stdout_handle {
        let _ = h.join();
    }
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let status = enc_child.wait().map_err(|e| e.to_string())?;
    let resources = monitor.finish();
    let elapsed = started.elapsed().as_secs_f64();
    let cleanup = |dest: &PathBuf| {
        let _ = fs::remove_file(dest);
    };
    if let Some(e) = pipeline_err {
        cleanup(&dest);
        let _ = enc_child.kill();
        return if e == "Đã hủy" { Err(e) } else { Err(e) };
    }
    if let Err(e) = dec_res {
        cleanup(&dest);
        return Err(e);
    }
    if !status.success() {
        cleanup(&dest);
        let tail: String = stderr_text.chars().rev().take(1200).collect::<String>().chars().rev().collect();
        return Err(format!("FFmpeg encoder GPU pipeline thất bại: {}", tail.trim()));
    }
    if let Err(e) = writer_res {
        cleanup(&dest);
        return Err(e);
    }
    if frames_done == 0 {
        cleanup(&dest);
        return Err("GPU pipeline không giải mã được frame nào".into());
    }
    let info = process::probe(db, ffprobe, &dest)?;
    let audio_streams = info
        .get("streams")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|s| s.get("codec_type").and_then(Value::as_str) == Some("audio"))
                .count()
        })
        .unwrap_or(0);
    let actual_duration = info
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| {
            d.as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| d.as_f64())
        })
        .unwrap_or(0.0);
    if audio_streams != usize::from(!enc_audio.is_empty())
        || !actual_duration.is_finite()
        || (actual_duration - duration).abs() > 1.0 / fps + 1024.0 / 48000.0
    {
        cleanup(&dest);
        return Err(format!(
            "GPU pipeline: sai số duration/audio (audio={}, duration={:.3}, mong đợi {:.3})",
            audio_streams, actual_duration, duration
        ));
    }
    let size = info
        .get("format")
        .and_then(|f| f.get("size"))
        .and_then(|v| {
            v.as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| v.as_f64())
        })
        .unwrap_or(0.0);
    let mut saved_to = String::new();
    let mut file_name = output_name.clone();
    if let Some(dir) = &out_dir {
        let target = crate::render::unique_path(dir, &p.name);
        if let Err(e) = fs::rename(&dest, &target) {
            cleanup(&dest);
            return Err(format!("Không lưu được video GPU pipeline: {e}"));
        }
        saved_to = target.to_string_lossy().to_string();
        file_name = String::new();
    }
    let avg_fps = frames_done as f64 / elapsed.max(0.001);
    let metrics = json!({
        "engine": "ffmpeg-cli-control-plane-v1",
        "compositor": "wgpu",
        "gpuAdapter": comp.info().to_json(),
        "pipeline": "ffmpeg-decode -> bounded-queue(4) -> wgpu-compositor -> bounded-queue(4) -> ffmpeg-encode",
        "elapsedMs": (elapsed * 1000.0).round() as i64,
        "frames": frames_done,
        "lastFps": 0.0,
        "avgFps": (avg_fps * 100.0).round() / 100.0,
        "encoder": choice.encoder.clone(),
        "encoderHardware": choice.hardware,
        "encoderRequested": choice.encoder.clone(),
        "decoder": if hw_decoder.is_some() { hw_decoder.as_deref().unwrap_or("software") } else { "software" },
        "smartRender": false,
        "smartRenderReason": "GPU compositor wgpu render đầy đủ (không stream-copy)",
        "videoMode": "encode",
        "audioMode": if !enc_audio.is_empty() { "encode" } else { "none" },
        "directRemux": false,
        "filterThreads": 0,
        "encoderThreads": thread_plan.encoder_threads,
        "threadsAuto": thread_plan.auto,
        "fallbackReason": choice.fallback_reason,
        "hardwareAcceleration": if choice.hardware || hw_decoder.is_some() { "hardware" } else { "software" },
        "resources": resources,
        "filterPath": "gpu-compositor",
        "fastFilterRequested": crate::render::fast_filter_requested(o),
        "fastFilterFallback": "GPU compositor pipeline được chọn trước filter CPU",
    });
    Ok(GpuAttempt::Done(
        serde_json::to_string(&json!({
            "file": file_name,
            "width": w as i64,
            "height": h as i64,
            "duration": actual_duration,
            "size": size,
            "codec": choice.encoder,
            "bitDepth": 8,
            "savedTo": saved_to,
            "saveError": "",
            "compositor": "wgpu",
            "metrics": metrics,
        }))
        .unwrap_or_else(|_| "{}".into()),
    ))
}
