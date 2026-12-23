use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{json, Value};

use crate::db::Db;
use crate::library::ensure_library_file;
use crate::model::*;
use crate::process::{self, filter_graph_option, resolve_tools, RunOptions};

// ---------- SVG rasterization (resvg) ----------
fn font_resolver() -> &'static resvg::usvg::FontdbResolver {
    static FONTS: OnceLock<resvg::usvg::FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(|| {
        resvg::usvg::FontdbResolver::new(|| {
            let mut db = resvg::usvg::fontdb::Database::new();
            db.load_system_fonts();
            let mut dirs: Vec<PathBuf> = Vec::new();
            if let Ok(cwd) = std::env::current_dir() {
                dirs.push(cwd.join("assets").join("fonts"));
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(p) = exe.parent() {
                    dirs.push(p.join("assets").join("fonts"));
                    dirs.push(p.join("fonts"));
                    // macOS .app bundle: Contents/MacOS -> Contents/Resources.
                    dirs.push(p.join("..").join("Resources").join("assets").join("fonts"));
                }
            }
            // Installed packages keep resources next to the executable; in a
            // macOS .app this resolves Contents/Resources/assets/fonts.
            dirs.push(crate::process::base_root().join("assets").join("fonts"));
            dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join("fonts"));
            for dir in dirs {
                for name in [
                    "BeVietnamPro-Regular.ttf",
                    "BeVietnamPro-Medium.ttf",
                    "BeVietnamPro-SemiBold.ttf",
                    "BeVietnamPro-Bold.ttf",
                ] {
                    let p = dir.join(name);
                    if let Ok(bytes) = fs::read(&p) {
                        db.load_font_data(bytes);
                    }
                }
            }
            db
        })
    })
}

pub fn svg_to_png(svg: &str, out: &Path) -> Result<(), String> {
    let resolver = font_resolver();
    let resolvers = resvg::usvg::Resolvers {
        font: resolver,
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default(), &resolvers)
        .map_err(|e| format!("SVG không hợp lệ: {}", e))?;
    let size = tree.size();
    let tw = (size.width().round() as i64).clamp(1, 16384) as u32;
    let th = (size.height().round() as i64).clamp(1, 16384) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(tw, th)
        .ok_or_else(|| "Không tạo được pixmap".to_string())?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    let png = pixmap.encode_png().map_err(|e| e.to_string())?;
    fs::write(out, png).map_err(|e| e.to_string())
}

/// Rasterized SVG pixels in premultiplied RGBA, for direct preview texture upload.
pub struct Raster {
    pub w: u32,
    pub h: u32,
    pub rgba_premul: Vec<u8>,
}

/// Rasterize an SVG straight to premultiplied RGBA at `out_w x out_h` (no PNG encode, no temp file).
pub fn svg_to_raster(svg: &str, out_w: u32, out_h: u32) -> Result<Raster, String> {
    let resolver = font_resolver();
    let resolvers = resvg::usvg::Resolvers {
        font: resolver,
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default(), &resolvers)
        .map_err(|e| format!("SVG không hợp lệ: {}", e))?;
    let size = tree.size();
    let w = out_w.clamp(1, 16384);
    let h = out_h.clamp(1, 16384);
    let sx = w as f32 / size.width().max(0.001);
    let sy = h as f32 / size.height().max(0.001);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| "Không tạo được pixmap".to_string())?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(sx, sy),
        &mut pixmap.as_mut(),
    );
    Ok(Raster {
        w,
        h,
        rgba_premul: pixmap.data().to_vec(),
    })
}

/// Render an SVG layer to a PNG at the given output size (used by the UI preview).
pub fn render_svg_file(svg: &str, out: &Path) -> Result<(), String> {
    svg_to_png(svg, out)
}

// ---------- Helpers ----------
pub fn even(n: f64) -> f64 {
    ((n / 2.0).round() * 2.0).max(2.0)
}

pub fn balanced_max(items: &[String]) -> String {
    match items.len() {
        0 => "0".into(),
        1 => items[0].clone(),
        n => {
            let mid = n >> 1;
            format!(
                "max({},{})",
                balanced_max(&items[..mid]),
                balanced_max(&items[mid..])
            )
        }
    }
}

fn num(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn sanitize_base(name: &str) -> String {
    let re = regex::Regex::new(r#"[\\/:*?"<>|\u0000-\u001f]+"#).unwrap();
    let replaced = re.replace_all(name, "_").to_string();
    let trimmed = replaced.trim().trim_end_matches(['.', ' ']).to_string();
    if trimmed.is_empty() {
        "video".into()
    } else {
        trimmed
    }
}

pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let base = sanitize_base(name);
    let mut i = 1usize;
    loop {
        let file = if i == 1 {
            format!("{}.mp4", base)
        } else {
            format!("{} ({}).mp4", base, i)
        };
        let p = dir.join(file);
        if !p.exists() {
            return p;
        }
        i += 1;
    }
}

// ---------- Trim / cut video ----------

/// Kiểm tra và chuẩn hóa khoảng cắt `[start, end]` theo thời lượng media.
/// `end <= 0` được hiểu là cắt tới hết media; trả về `(start, end)` đã clamp.
pub fn trim_range(start: f64, end: f64, media_duration: f64) -> Result<(f64, f64), String> {
    if !start.is_finite() || !end.is_finite() || !media_duration.is_finite() {
        return Err("Thời điểm cắt không hợp lệ.".into());
    }
    let limit = media_duration.max(0.0);
    let start = start.clamp(0.0, limit);
    let end = if end <= 0.0 { limit } else { end.min(limit) };
    if end - start < 0.05 {
        return Err("Thời điểm kết thúc phải lớn hơn thời điểm bắt đầu ít nhất 0,05 giây.".into());
    }
    Ok((start, end))
}

fn strip_file_ext(name: &str, ext: &str) -> String {
    let suffix = format!(".{}", ext);
    if !ext.is_empty() && name.to_lowercase().ends_with(&suffix) {
        name[..name.len() - suffix.len()].to_string()
    } else {
        name.to_string()
    }
}

fn unique_trim_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let ext = ext.trim_start_matches('.').to_lowercase();
    let ext = if ext.is_empty() { "mp4".to_string() } else { ext };
    let base = sanitize_base(&strip_file_ext(name.trim(), &ext));
    let mut i = 1usize;
    loop {
        let file = if i == 1 {
            format!("{}.{}", base, ext)
        } else {
            format!("{} ({}).{}", base, i, ext)
        };
        let p = dir.join(file);
        if !p.exists() {
            return p;
        }
        i += 1;
    }
}

/// Cắt một đoạn video/audio từ media nguồn của dự án bằng FFmpeg.
/// Kết quả trả về chuỗi JSON giống job export (`file`, `savedTo`, `duration`...).
pub fn trim_video(
    db: &Db,
    media: &Media,
    opts: &TrimOptions,
    job_id: &str,
) -> Result<String, String> {
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    let ffmpeg = settings.ffmpeg.clone();
    let ffprobe = settings.ffprobe.clone();
    if ffmpeg.trim().is_empty() {
        return Err("Thiếu FFmpeg".into());
    }
    if media.duration <= 0.0 {
        return Err("Media chưa có thời lượng hợp lệ.".into());
    }
    let src = db.asset(&media.file)?;
    let (start, end) = trim_range(opts.start, opts.end, media.duration)?;
    let duration = end - start;
    let copy_mode = opts.mode == "copy";
    let src_ext = src
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "mp4".to_string());
    // Chế độ sao chép luồng giữ nguyên container gốc để không lỗi codec;
    // chế độ render lại luôn xuất MP4 (H.264/AAC).
    let out_ext = if copy_mode {
        src_ext.clone()
    } else {
        "mp4".to_string()
    };
    let mp4_family = matches!(out_ext.as_str(), "mp4" | "m4v" | "mov");

    let wanted = settings.export_dir.trim().to_string();
    let mut out_dir: Option<PathBuf> = None;
    let mut save_error = String::new();
    if !wanted.is_empty() {
        let dir = PathBuf::from(&wanted);
        match is_writable_dir(&dir) {
            Ok(()) => out_dir = Some(dir),
            Err(e) => save_error = e,
        }
    }
    let default_base = {
        let stem = Path::new(&media.name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "video".into());
        format!("{}-cut", stem)
    };
    let base_name = if opts.file_name.trim().is_empty() {
        default_base
    } else {
        opts.file_name.trim().to_string()
    };
    let dest_final = match &out_dir {
        Some(dir) => unique_trim_path(dir, &base_name, &out_ext),
        None => {
            let name = format!("{}.{}", new_id(), out_ext);
            db.asset(&name)?
        }
    };
    let part = match &out_dir {
        Some(_) => dest_final.with_file_name(format!(".qcut-{}.part.{}", job_id, out_ext)),
        None => dest_final.clone(),
    };
    if let Some(parent) = part.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-y".into(),
        "-ss".into(),
        format!("{:.3}", start),
        "-i".into(),
        src.to_string_lossy().to_string(),
        "-t".into(),
        format!("{:.3}", duration),
        "-map".into(),
        "0:v:0?".into(),
        "-map".into(),
        "0:a:0?".into(),
    ];
    if copy_mode {
        args.push("-c".into());
        args.push("copy".into());
        args.push("-avoid_negative_ts".into());
        args.push("make_zero".into());
    } else {
        args.extend(
            [
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "20",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-threads",
                "2",
            ]
            .iter()
            .map(|s| s.to_string()),
        );
    }
    if mp4_family {
        args.push("-movflags".into());
        args.push("+faststart".into());
    }
    args.extend(["-progress", "pipe:1", "-nostats"].iter().map(|s| s.to_string()));
    args.push(part.to_string_lossy().to_string());

    let mut pending = String::new();
    let mut last_emit: Option<Instant> = None;
    let run_result = {
        let mut on_progress = |chunk: &str| {
            pending.push_str(chunk);
            while let Some(pos) = pending.find('\n') {
                let line = pending[..pos].trim().to_string();
                pending.drain(..pos + 1);
                let raw = line
                    .strip_prefix("out_time_us=")
                    .or_else(|| line.strip_prefix("out_time_ms="));
                let Some(raw) = raw else { continue };
                let Ok(us) = raw.trim().parse::<f64>() else {
                    continue;
                };
                let now = Instant::now();
                let due = last_emit
                    .map(|t| now.duration_since(t) >= Duration::from_millis(200))
                    .unwrap_or(true);
                if due {
                    last_emit = Some(now);
                    let frac = (us / 1_000_000.0 / duration).clamp(0.0, 0.99);
                    let _ = db.job_update(
                        job_id,
                        crate::db::JobPatch {
                            progress: Some(frac * 100.0),
                            step: Some(if copy_mode {
                                "Đang cắt nhanh (sao chép luồng)".into()
                            } else {
                                "Đang cắt và render lại".into()
                            }),
                            ..Default::default()
                        },
                    );
                }
            }
        };
        process::run(
            db,
            &ffmpeg,
            &args,
            RunOptions {
                job_id: Some(job_id),
                on_data: Some(&mut on_progress),
                ..Default::default()
            },
        )
    };
    if let Err(e) = run_result {
        let _ = fs::remove_file(&part);
        return Err(e);
    }

    let info = match process::probe(db, &ffprobe, &part) {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(format!("Không đọc được video sau khi cắt: {}", e));
        }
    };
    let streams = info
        .get("streams")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    if streams == 0 {
        let _ = fs::remove_file(&part);
        return Err("FFmpeg không tạo được luồng video/audio hợp lệ.".into());
    }
    let actual_duration = num(info.get("format").and_then(|f| f.get("duration")));
    let size = num(info.get("format").and_then(|f| f.get("size")));
    let mut saved_to = String::new();
    let file_name_out;
    if out_dir.is_some() {
        if let Err(e) = fs::rename(&part, &dest_final) {
            let _ = fs::remove_file(&part);
            return Err(format!("Không lưu được file đã cắt: {}", e));
        }
        saved_to = dest_final.to_string_lossy().to_string();
        file_name_out = String::new();
    } else {
        file_name_out = dest_final
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
    }
    Ok(serde_json::to_string(&json!({
        "file": file_name_out,
        "savedTo": saved_to,
        "start": start,
        "end": end,
        "duration": actual_duration,
        "size": size,
        "mode": if copy_mode { "copy" } else { "encode" },
        "saveError": save_error,
    }))
    .unwrap_or_else(|_| "{}".into()))
}

pub(crate) fn duck_expr(start: f64, end: f64, fade_in: f64, fade_out: f64) -> String {
    format!(
        "if(lt(t,{}),0,if(lt(t,{}),(t-{})/{},if(lt(t,{}),1,if(lt(t,{}),({}-t)/{},0))))",
        start - fade_in,
        start,
        start - fade_in,
        fade_in,
        end,
        end + fade_out,
        end + fade_out,
        fade_out
    )
}

fn is_writable_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let probe = dir.join(format!(".qcut-probe-{}", new_id()));
    match fs::OpenOptions::new().write(true).create(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

// ---------- Audio mix (bounded fan-in) ----------
pub fn mix_dubbing(
    db: &Db,
    ffmpeg: &str,
    ffprobe: &str,
    timeline_in: &[AudioEntry],
    gain: f64,
    temp: &Path,
    job_id: &str,
) -> Result<String, String> {
    let mut timeline: Vec<AudioEntry> = timeline_in.to_vec();
    timeline.sort_by_key(|e| e.delay_samples);
    let mut ids = std::collections::HashSet::new();
    for entry in &timeline {
        if !ids.insert(entry.segment.id.clone()) {
            return Err(format!(
                "Duplicate segment ID in final mix: {}",
                entry.segment.id
            ));
        }
        if entry.delay_samples < 0 {
            return Err(format!(
                "Invalid audio delay: {}",
                entry.segment.id
            ));
        }
    }
    if timeline.is_empty() {
        return Err("Không có audio lồng tiếng để trộn".into());
    }
    let work = temp.join(format!("dubbing-{}", new_id()));
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let mut files: Vec<String> = Vec::new();
    let mut serial = 0usize;
    let mut mix = |inputs: &[String], mut filters: Vec<String>| -> Result<String, String> {
        let out = work.join(format!("mix-{}.wav", serial));
        serial += 1;
        let graph = PathBuf::from(format!("{}.txt", out.to_string_lossy()));
        let labels: String = (0..inputs.len()).map(|i| format!("[a{}]", i)).collect();
        filters.push(format!(
            "{}amix=inputs={}:normalize=0:duration=longest:dropout_transition=0[out]",
            labels,
            inputs.len()
        ));
        fs::write(&graph, filters.join(";\n")).map_err(|e| e.to_string())?;
        let mut args: Vec<String> = vec!["-y".into()];
        for file in inputs {
            args.push("-i".into());
            args.push(file.clone());
        }
        args.push(filter_graph_option(db, ffmpeg));
        args.push(graph.to_string_lossy().to_string());
        args.push("-map".into());
        args.push("[out]".into());
        args.push("-ar".into());
        args.push(AUDIO_RATE.to_string());
        args.push("-ac".into());
        args.push("2".into());
        args.push("-c:a".into());
        args.push("pcm_f32le".into());
        args.push(out.to_string_lossy().to_string());
        process::run(
            db,
            ffmpeg,
            &args,
            RunOptions {
                job_id: Some(job_id),
                ..Default::default()
            },
        )?;
        Ok(out.to_string_lossy().to_string())
    };
    let mut offset = 0usize;
    while offset < timeline.len() {
        let end = (offset + 48).min(timeline.len());
        let batch = &timeline[offset..end];
        for entry in batch {
            let s = &entry.segment;
            let info = process::probe(db, ffprobe, &db.asset(&s.audio)?)?;
            let measured = num(info.get("format").and_then(|f| f.get("duration")));
            if !measured.is_finite()
                || measured <= 0.0
                || (measured - s.audio_duration).abs() > 1.0 / AUDIO_RATE as f64
            {
                return Err(format!(
                    "Segment {}: audio duration khác metadata; tạo lại TTS.",
                    s.id
                ));
            }
        }
        let inputs: Vec<String> = batch
            .iter()
            .map(|e| db.asset(&e.segment.audio).map(|p| p.to_string_lossy().to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let filters: Vec<String> = batch
            .iter()
            .enumerate()
            .map(|(i, e)| {
                format!(
                    "[{}:a:0]aresample={},asetpts=N/SR/TB,volume={},adelay={}S:all=1[a{}]",
                    i,
                    AUDIO_RATE,
                    e.segment.volume * gain,
                    e.delay_samples,
                    i
                )
            })
            .collect();
        files.push(mix(&inputs, filters)?);
        offset = end;
    }
    while files.len() > 1 {
        let mut next: Vec<String> = Vec::new();
        let mut i = 0usize;
        while i < files.len() {
            let end = (i + 48).min(files.len());
            let batch = &files[i..end];
            let filters: Vec<String> = (0..batch.len())
                .map(|j| format!("[{}:a:0]asetpts=N/SR/TB[a{}]", j, j))
                .collect();
            next.push(mix(batch, filters)?);
            i = end;
        }
        files = next;
    }
    Ok(files[0].clone())
}

// ---------- Render ----------
struct RenderCtx<'a> {
    db: &'a Db,
    p: &'a Project,
    o: &'a ExportOptions,
    job_id: &'a str,
    ffmpeg: &'a str,
    ffprobe: &'a str,
    temp: PathBuf,
    args: Vec<String>,
    filters: Vec<String>,
    inputs: i64,
    serial: i64,
    w: f64,
    h: f64,
    fps: f64,
    duration: f64,
    rx: f64,
    ry: f64,
    current: String,
    audio_path: String,
    /// Nhãn video nguồn (mặc định `0:v`; khi cắt clip là `basevideo` đã concat).
    source_video: String,
    /// Nhãn audio gốc (mặc định `0:a:0`; khi cắt clip là `orig_audio_cat`).
    source_audio: String,
}

impl<'a> RenderCtx<'a> {
    fn label(&mut self) -> String {
        self.serial += 1;
        format!("v{}", self.serial)
    }

    /// Dựng chuỗi video nguồn từ các clip đã cắt (mỗi clip là một input riêng).
    fn ensure_source_video(&mut self, clips: &[VideoClip], full_source: bool) {
        if full_source || self.source_video != "0:v" {
            return;
        }
        let n = clips.len();
        if n <= 1 {
            self.filters
                .push("[0:v:0]setpts=PTS-STARTPTS[basevideo]".into());
        } else {
            for k in 0..n {
                self.filters.push(format!(
                    "[{}:v:0]setpts=PTS-STARTPTS[vclip{}]",
                    k, k
                ));
            }
            let labels: String = (0..n).map(|k| format!("[vclip{}]", k)).collect();
            self.filters.push(format!(
                "{}concat=n={}:v=1:a=0[basevideo]",
                labels, n
            ));
        }
        self.source_video = "basevideo".into();
    }

    fn add_image(
        &mut self,
        l: &Layer,
        text: &str,
        start: f64,
        end: f64,
    ) -> Result<(), String> {
        if end <= start {
            return Ok(());
        }
        let mut image_url = String::new();
        if l.kind == "image" && !l.asset.is_empty() {
            let path = self.db.asset(&l.asset)?;
            let raw = fs::read(&path).map_err(|e| e.to_string())?;
            let ext = Path::new(&l.asset)
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_default();
            let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
            image_url = format!("data:image/{};base64,{}", ext, b64);
        }
        let svg = canvas_svg_sized(self.p, l, text, &image_url, self.w, self.h);
        let file = self.temp.join(format!("{}.png", new_id()));
        svg_to_png(&svg, &file)?;
        self.args.push("-loop".into());
        self.args.push("1".into());
        self.args.push("-framerate".into());
        self.args.push(self.fps.to_string());
        self.args.push("-i".into());
        self.args.push(file.to_string_lossy().to_string());
        let idx = self.inputs;
        self.inputs += 1;
        let next = self.label();
        let s0 = start.max(0.0);
        let e0 = end.min(self.duration);
        self.filters.push(format!(
            "[{}][{}:v]overlay=0:0:enable='between(t,{},{})':shortest=1[{}]",
            self.current, idx, s0, e0, next
        ));
        self.current = next;
        Ok(())
    }

    fn subtitle_png(
        &self,
        l: &Layer,
        text: &str,
        name: &str,
    ) -> Result<(), String> {
        let svg = if text.is_empty() {
            canvas_svg_empty(self.w, self.h)
        } else {
            canvas_svg_sized(self.p, l, text, "", self.w, self.h)
        };
        svg_to_png(&svg, &self.temp.join(name))
    }

    fn add_subtitle_track(&mut self, l: &Layer) -> Result<(), String> {
        let duration = self.duration;
        let mut times: Vec<f64> = vec![0.0, duration];
        for s in &self.p.segments {
            times.push(s.start.max(0.0).min(duration));
            times.push(s.end.max(0.0).min(duration));
        }
        times.push(l.start.max(0.0).min(duration));
        times.push(l.end.max(0.0).min(duration));
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let rounded: Vec<f64> = times
            .iter()
            .map(|x| (x * 1e4).round() / 1e4)
            .collect();
        let mut uniq: Vec<f64> = Vec::new();
        for x in rounded {
            if uniq.last().map(|p| x > *p).unwrap_or(true) {
                uniq.push(x);
            }
        }
        let mut cache: HashMap<String, String> = HashMap::new();
        let mut cache_png = |text: &str| -> Result<String, String> {
            if let Some(f) = cache.get(text) {
                return Ok(f.clone());
            }
            let file = format!("{}.png", new_id());
            if text.is_empty() {
                let svg = canvas_svg_empty(self.w, self.h);
                svg_to_png(&svg, &self.temp.join(&file))?;
            } else {
                let svg = canvas_svg_sized(self.p, l, text, "", self.w, self.h);
                svg_to_png(&svg, &self.temp.join(&file))?;
            }
            cache.insert(text.to_string(), file.clone());
            Ok(file)
        };
        let mut lines: Vec<String> = vec!["ffconcat version 1.0".into()];
        for i in 0..uniq.len().saturating_sub(1) {
            let t = uniq[i];
            let mid = (t + uniq[i + 1]) / 2.0;
            let s = if mid >= l.start && mid < l.end {
                self.p
                    .segments
                    .iter()
                    .find(|s| mid >= s.start && mid < s.end)
            } else {
                None
            };
            let text = match s {
                Some(s) if !s.subtitle.is_empty() => s.subtitle.clone(),
                Some(s) if !s.translation.is_empty() => s.translation.clone(),
                Some(s) => s.original.clone(),
                None => String::new(),
            };
            let file = cache_png(&text)?;
            lines.push(format!("file '{}'", file));
            lines.push(format!("option framerate {}", self.fps));
            lines.push(format!("duration {:.4}", uniq[i + 1] - t));
        }
        let empty = cache_png("")?;
        lines.push(format!("file '{}'", empty));
        lines.push(format!("option framerate {}", self.fps));
        let concat = self.temp.join(format!("{}.ffconcat", new_id()));
        fs::write(&concat, lines.join("\n")).map_err(|e| e.to_string())?;
        let idx = self.inputs;
        self.inputs += 1;
        let next = self.label();
        self.args.push("-f".into());
        self.args.push("concat".into());
        self.args.push("-safe".into());
        self.args.push("0".into());
        self.args.push("-i".into());
        self.args.push(concat.to_string_lossy().to_string());
        self.filters.push(format!(
            "[{}][{}:v]overlay=0:0:eof_action=pass[{}]",
            self.current, idx, next
        ));
        self.current = next;
        Ok(())
    }

    fn add_overlay(&mut self, l: &Layer) -> Result<(), String> {
        let start = l.start.max(0.0);
        let end = l.end.min(self.duration);
        if l.asset.is_empty() || end <= start {
            return Ok(());
        }
        if is_library_file(&l.asset) {
            ensure_library_file(self.db, &l.asset)?;
        }
        let path = self.db.asset(&l.asset)?;
        self.args.push("-stream_loop".into());
        self.args.push("-1".into());
        self.args.push("-i".into());
        self.args.push(path.to_string_lossy().to_string());
        let idx = self.inputs;
        self.inputs += 1;
        let ov = self.label();
        let c1 = self.label();
        let c2 = self.label();
        let bl = self.label();
        let next = self.label();
        self.filters.push(format!(
            "[{}:v]scale={}:{}:force_original_aspect_ratio=increase,crop={}:{},setsar=1,format=gbrp[{}]",
            idx, self.w, self.h, self.w, self.h, ov
        ));
        self.filters.push(format!(
            "[{}]format=gbrp,split[{}][{}]",
            self.current, c1, c2
        ));
        self.filters.push(format!(
            "[{}][{}]blend=all_mode={}:all_opacity={}:shortest=1[{}]",
            c1, ov, l.blend, l.opacity, bl
        ));
        self.filters.push(format!(
            "[{}][{}]overlay=0:0:enable='between(t,{},{})':shortest=1[{}]",
            c2, bl, start, end, next
        ));
        self.current = next;
        Ok(())
    }
}

pub fn render(db: &Db, p: &Project, o: &ExportOptions, job_id: &str) -> Result<String, String> {
    let Some(media) = p.media.as_ref() else {
        return Err("Hãy import media trước khi export".into());
    };
    let timeline = if o.components.dubbing && p.features.dubbing && p.mix.mode != "original" {
        audio_timeline(p, false)?
    } else {
        Vec::new()
    };
    let temp = db.root.join(format!("render-{}-{}", job_id, new_id()));
    fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    let ffmpeg = settings.ffmpeg.clone();
    let ffprobe = settings.ffprobe.clone();
    let duration = p.timeline_duration().max(0.0);
    if !duration.is_finite() || duration <= 0.0 {
        return Err("Media chưa có thời lượng hợp lệ để xuất".into());
    }
    let clips = p.effective_video_clips();
    let full_source = p.video_is_full_source();
    let w = even(o.width);
    let h = even(o.height);
    let fps = if o.fps == "original" {
        if media.fps > 0.0 {
            media.fps
        } else {
            30.0
        }
    } else {
        o.fps.parse::<f64>().unwrap_or(30.0)
    };

    let visible_layers: Vec<&Layer> = p
        .layers
        .iter()
        .filter(|l| {
            let f = feature_for(l);
            !l.hidden
                && match f {
                    Some(k) => {
                        p.features.get(k)
                            && o.components.get(k)
                            && (k != "subtitle" || o.subtitle_mode == "hard")
                    }
                    None => o.components.video,
                }
        })
        .collect();
    let copy_decision = crate::export::smart_render::decide_stream_copy(
        p,
        o,
        media,
        &visible_layers,
        w,
        h,
        duration,
    );
    let copy_video = copy_decision.allowed;

    // Dò năng lực phần cứng thật (có cache) và chọn backend có fallback rõ ràng.
    let caps = crate::export::hardware::detect_cached(&ffmpeg);
    let codec_opt = o.codec.trim().to_lowercase();
    let bit_depth: u32 = if o.bit_depth >= 9.5 { 10 } else { 8 };
    if !matches!(codec_opt.as_str(), "h264" | "h265" | "hevc" | "av1") {
        return Err(format!("Codec xuất không được hỗ trợ: {}", o.codec));
    }
    if bit_depth >= 10 && !matches!(codec_opt.as_str(), "h265" | "hevc") {
        return Err("Độ sâu màu 10-bit chỉ hỗ trợ codec H.265 (libx265 main10)".into());
    }
    if bit_depth >= 10 && !caps.h265_10bit {
        return Err(
            "Bản FFmpeg/libx265 không hỗ trợ H.265 10-bit (main10); hãy chọn 8-bit hoặc dùng FFmpeg có libx265 main10."
                .into(),
        );
    }
    let choice = if copy_video {
        crate::export::hardware::EncoderChoice {
            encoder: "copy".into(),
            hardware: false,
            fallback_reason: String::new(),
        }
    } else {
        crate::export::hardware::select_encoder(
            &caps,
            &o.codec,
            o.hardware,
            &o.hardware_encoder,
            bit_depth,
        )
    };
    if codec_opt == "av1" && !choice.hardware && caps.av1_encoder.is_empty() {
        return Err(
            "Bản FFmpeg không có encoder AV1 phần mềm khả dụng (libsvtav1/libaom-av1).".into(),
        );
    }
    let mut encoder_name = choice.encoder.clone();
    let mut encoder_is_hw = choice.hardware;
    let mut fallback_reason = choice.fallback_reason.clone();
    let src_path = db.asset(&media.file)?;
    // Direct remux: khi video đã stream-copy và audio gốc giữ nguyên (không mix/volume/nhạc/lồng tiếng),
    // copy luôn luồng AAC của nguồn vào MP4 thay vì giải mã + encode lại AAC.
    let music_would_play = o.components.music
        && p.features.music
        && p.music.iter().any(|m| {
            !m.muted
                && !m.asset.is_empty()
                && m.volume > 0.0
                && (duration.min(m.end) - m.start.max(0.0)) > 0.05
        });
    let mut audio_copy = false;
    if copy_video
        && media.has_audio
        && o.components.original
        && p.features.original
        && p.mix.mode != "dub"
        && timeline.is_empty()
        && !music_would_play
        && (p.mix.original - 1.0).abs() < 1e-6
    {
        if let Ok(info) = process::probe(db, &ffprobe, &src_path) {
            let codec = info
                .get("streams")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter().find(|s| {
                        s.get("codec_type").and_then(Value::as_str) == Some("audio")
                    })
                })
                .and_then(|s| s.get("codec_name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            audio_copy = codec.eq_ignore_ascii_case("aac");
        }
    }
    let hw_decoder = if o.hardware && !copy_video && media.width > 1.0 {
        crate::export::hardware::probe_decode(&caps, &src_path)
    } else {
        None
    };
    let mut input_args: Vec<String> = vec!["-hide_banner".into(), "-y".into()];
    let uses_vaapi = crate::export::hardware::is_vaapi_encoder(&encoder_name)
        || hw_decoder.as_deref() == Some("vaapi");
    if uses_vaapi {
        if let Some(dev) = crate::export::hardware::vaapi_device() {
            input_args.push("-vaapi_device".into());
            input_args.push(dev.to_string());
        }
    }
    if full_source {
        if let Some(hw) = &hw_decoder {
            input_args.push("-hwaccel".into());
            input_args.push(hw.clone());
        }
        input_args.push("-i".into());
        input_args.push(src_path.to_string_lossy().to_string());
    } else {
        // Mỗi clip là một input được seek đúng đoạn nguồn; filter graph sẽ concat.
        for c in &clips {
            let len = (c.source_end - c.source_start).max(0.0);
            if let Some(hw) = &hw_decoder {
                input_args.push("-hwaccel".into());
                input_args.push(hw.clone());
            }
            input_args.push("-ss".into());
            input_args.push(format!("{:.3}", c.source_start.max(0.0)));
            input_args.push("-t".into());
            input_args.push(format!("{:.3}", len.max(0.001)));
            input_args.push("-i".into());
            input_args.push(src_path.to_string_lossy().to_string());
        }
    }
    let source_input_count = if full_source {
        1i64
    } else {
        clips.len().max(1) as i64
    };
    let thread_plan = crate::export::config::thread_plan(o, encoder_is_hw);
    let _ = db.job_update(
        job_id,
        crate::db::JobPatch {
            step: Some(format!(
                "Chuẩn bị xuất · {} · decode {} · encode {}",
                if copy_video {
                    "Smart Render (stream copy)"
                } else {
                    "Render"
                },
                hw_decoder.as_deref().unwrap_or("CPU"),
                encoder_name
            )),
            ..Default::default()
        },
    );

    let mut ctx = RenderCtx {
        db,
        p,
        o,
        job_id,
        ffmpeg: &ffmpeg,
        ffprobe: &ffprobe,
        temp: temp.clone(),
        args: input_args,
        filters: Vec::new(),
        inputs: source_input_count,
        serial: 0,
        w,
        h,
        fps,
        duration,
        rx: w / p.canvas.width,
        ry: h / p.canvas.height,
        current: "base".into(),
        audio_path: String::new(),
        source_video: "0:v".into(),
        source_audio: "0:a:0".into(),
    };
    if !copy_video {
        ctx.filters.push(format!(
            "color=c=black:s={}x{}:r={}:d={}[base]",
            w, h, fps, duration
        ));
    }
    let rx = ctx.rx;
    let ry = ctx.ry;
    let mut partial: Option<PathBuf> = None;

    let result: Result<String, String> = (|| {
        for l in &p.layers {
            if copy_video {
                break;
            }
            let feature = feature_for(l);
            if l.hidden
                || feature
                    .map(|f| !p.features.get(f) || !o.components.get(f))
                    .unwrap_or(false)
                || (l.kind == "video" && !o.components.video)
            {
                continue;
            }
            if l.kind == "video" && media.width > 0.0 {
                let lw = even(l.width * l.scale * rx);
                let lh = even(l.height * l.scale * ry);
                let scaled = ctx.label();
                let mut transform = match l.fit.as_str() {
                    "cover" => format!(
                        "scale={}:{}:force_original_aspect_ratio=increase,crop={}:{}",
                        lw, lh, lw, lh
                    ),
                    "fill" => format!("scale={}:{}", lw, lh),
                    "none" => format!(
                        "scale={}:{},pad=max(iw\\,{}):max(ih\\,{}):(ow-iw)/2:(oh-ih)/2:color=black@0,crop={}:{}",
                        even(media.width * rx * l.scale),
                        even(media.height * ry * l.scale),
                        lw,
                        lh,
                        lw,
                        lh
                    ),
                    _ => format!(
                        "scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=black@0",
                        lw, lh, lw, lh
                    ),
                };
                transform.push_str(",format=rgba");
                if l.flip_h {
                    transform.push_str(",hflip");
                }
                if l.flip_v {
                    transform.push_str(",vflip");
                }
                transform.push_str(&format!(",colorchannelmixer=aa={}", l.opacity));
                if l.rotation != 0.0 {
                    transform.push_str(&format!(
                        ",rotate={}*PI/180:ow=rotw({}*PI/180):oh=roth({}*PI/180):c=none",
                        l.rotation, l.rotation, l.rotation
                    ));
                }
                ctx.ensure_source_video(&clips, full_source);
                ctx.filters.push(format!(
                    "[{}]{}[{}]",
                    ctx.source_video, transform, scaled
                ));
                let next = ctx.label();
                ctx.filters.push(format!(
                    "[{}][{}]overlay=x={}-overlay_w/2:y={}-overlay_h/2:enable='between(t,{},{})'[{}]",
                    ctx.current,
                    scaled,
                    (l.x + l.width / 2.0) * rx,
                    (l.y + l.height / 2.0) * ry,
                    l.start,
                    l.end,
                    next
                ));
                ctx.current = next;
            } else if l.kind == "subtitle" {
                if o.subtitle_mode == "hard" && !p.segments.is_empty() {
                    ctx.add_subtitle_track(l)?;
                }
            } else if l.kind == "glass" {
                if l.blur > 0.0 {
                    let mask_file = ctx.temp.join(format!("{}.png", new_id()));
                    let mut mask_layer = l.clone();
                    mask_layer.background = "#ffffff".into();
                    mask_layer.background_opacity = 1.0;
                    mask_layer.opacity = 1.0;
                    mask_layer.border = 0.0;
                    mask_layer.shadow = 0.0;
                    let svg = canvas_svg_sized(p, &mask_layer, "", "", w, h);
                    svg_to_png(&svg, &mask_file)?;
                    let mask_index = ctx.inputs;
                    ctx.inputs += 1;
                    ctx.args.push("-loop".into());
                    ctx.args.push("1".into());
                    ctx.args.push("-framerate".into());
                    ctx.args.push(fps.to_string());
                    ctx.args.push("-i".into());
                    ctx.args.push(mask_file.to_string_lossy().to_string());
                    let a = ctx.label();
                    let b = ctx.label();
                    let blur = ctx.label();
                    let mask = ctx.label();
                    let masked = ctx.label();
                    let next = ctx.label();
                    ctx.filters.push(format!("[{}]split[{}][{}]", ctx.current, a, b));
                    ctx.filters
                        .push(format!("[{}]gblur=sigma={}[{}]", b, l.blur * rx, blur));
                    ctx.filters
                        .push(format!("[{}:v]alphaextract[{}]", mask_index, mask));
                    ctx.filters
                        .push(format!("[{}][{}]alphamerge[{}]", blur, mask, masked));
                    ctx.filters.push(format!(
                        "[{}][{}]overlay=0:0:enable='between(t,{},{})'[{}]",
                        a, masked, l.start, l.end, next
                    ));
                    ctx.current = next;
                }
                // Tint, border and shadow must be drawn over the blurred layer too.
                if l.background_opacity > 0.0 || l.border > 0.0 || l.shadow > 0.0 {
                    ctx.add_image(l, "", l.start, l.end)?;
                }
            } else if l.kind == "overlay" {
                ctx.add_overlay(l)?;
            } else {
                ctx.add_image(l, &l.content, l.start, l.end)?;
            }
        }

        // Dubbing mix
        if !timeline.is_empty() {
            let file = mix_dubbing(db, &ffmpeg, &ffprobe, &timeline, p.mix.dub, &temp, job_id)?;
            let index = ctx.inputs;
            ctx.inputs += 1;
            ctx.args.push("-i".into());
            ctx.args.push(file);
            ctx.filters
                .push(format!("[{}:a:0]asetpts=N/SR/TB[dubmix]", index));
            ctx.audio_path = "dubmix".into();
        }
        let original = o.components.original
            && p.features.original
            && media.has_audio
            && p.mix.mode != "dub";
        if original && !audio_copy {
            if !full_source {
                let n = clips.len();
                if n <= 1 {
                    let len = clips
                        .first()
                        .map(|c| (c.source_end - c.source_start).max(0.0))
                        .unwrap_or(duration)
                        .min(duration)
                        .max(0.001);
                    ctx.filters.push(format!(
                        "[0:a:0]atrim=duration={:.3},asetpts=PTS-STARTPTS[orig_audio_cat]",
                        len
                    ));
                } else {
                    for (k, c) in clips.iter().enumerate() {
                        let len = (c.source_end - c.source_start).max(0.0).max(0.001);
                        ctx.filters.push(format!(
                            "[{}:a:0]atrim=duration={:.3},asetpts=PTS-STARTPTS[aclip{}]",
                            k, len, k
                        ));
                    }
                    let labels: String = (0..n).map(|k| format!("[aclip{}]", k)).collect();
                    ctx.filters.push(format!(
                        "{}concat=n={}:v=0:a=1[orig_audio_cat]",
                        labels, n
                    ));
                }
                ctx.source_audio = "orig_audio_cat".into();
            }
            ctx.filters.push(format!(
                "[{}]aresample=48000,asetpts=N/SR/TB,volume={}[original]",
                ctx.source_audio, p.mix.original
            ));
            if !ctx.audio_path.is_empty() {
                if p.mix.mode == "voiceover" {
                    let active: Vec<String> = timeline
                        .iter()
                        .map(|e| duck_expr(e.start, e.end, p.mix.fade_in, p.mix.fade_out))
                        .collect();
                    let amount = balanced_max(&active);
                    ctx.filters.push(format!(
                        "[original]volume='1-(1-{})*({})':eval=frame[ducked]",
                        p.mix.duck, amount
                    ));
                    ctx.filters.push(
                        "[ducked][dubmix]amix=inputs=2:normalize=0:duration=longest[aout]".into(),
                    );
                } else {
                    ctx.filters.push(
                        "[original][dubmix]amix=inputs=2:normalize=0:duration=longest[aout]".into(),
                    );
                }
                ctx.audio_path = "aout".into();
            } else {
                ctx.audio_path = "original".into();
            }
        }

        // Music tracks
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
                    .map(|e| duck_expr(e.start, e.end, p.mix.fade_in, p.mix.fade_out))
                    .collect();
                balanced_max(&exprs)
            } else {
                String::new()
            };
            let mut bus: Vec<String> = Vec::new();
            for m in &music_tracks {
                if is_library_file(&m.asset) {
                    ensure_library_file(db, &m.asset)?;
                }
                let at = m.start.max(0.0);
                let len = duration.min(m.end) - at;
                let fin = m.fade_in.min(len / 2.0);
                let fout = m.fade_out.min(len / 2.0);
                let tag = format!("music{}", bus.len());
                if m.r#loop {
                    ctx.args.push("-stream_loop".into());
                    ctx.args.push("-1".into());
                }
                ctx.args.push("-i".into());
                ctx.args
                    .push(db.asset(&m.asset)?.to_string_lossy().to_string());
                let index = ctx.inputs;
                ctx.inputs += 1;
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
                ctx.filters.push(format!(
                    "[{}:a:0]{}[{}]",
                    index,
                    chain.join(","),
                    tag
                ));
                bus.push(tag);
            }
            let mut music_out = bus[0].clone();
            if bus.len() > 1 {
                let labels: String = bus.iter().map(|x| format!("[{}]", x)).collect();
                ctx.filters.push(format!(
                    "{}amix=inputs={}:normalize=0:duration=longest[musicbus]",
                    labels,
                    bus.len()
                ));
                music_out = "musicbus".into();
            }
            if !ctx.audio_path.is_empty() {
                ctx.filters.push(format!(
                    "[{}][{}]amix=inputs=2:normalize=0:duration=longest[withmusic]",
                    ctx.audio_path, music_out
                ));
                ctx.audio_path = "withmusic".into();
            } else {
                ctx.audio_path = music_out;
            }
        }
        if !ctx.audio_path.is_empty() {
            ctx.filters.push(format!(
                "[{}]apad,atrim=duration={},asetpts=N/SR/TB[final_audio]",
                ctx.audio_path, duration
            ));
            ctx.audio_path = "final_audio".into();
        }
        let _ = fs::create_dir_all(db.root.join("audio-diagnostics"));
        let diag = json!({
            "stage": "FFmpeg export",
            "duration": duration,
            "timeline": timeline.iter().map(|e| json!({
                "segment": e.segment,
                "start": e.start,
                "end": e.end,
                "delaySamples": e.delay_samples,
                "delayMs": e.delay_ms,
            })).collect::<Vec<_>>(),
        });
        let _ = fs::write(
            db.root
                .join("audio-diagnostics")
                .join(format!("{}.json", temp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())),
            serde_json::to_string_pretty(&diag).unwrap_or_default(),
        );

        let mut sub_index: Option<i64> = None;
        if o.components.subtitle && p.features.subtitle && o.subtitle_mode == "soft" {
            let file = temp.join("subtitle.srt");
            fs::write(&file, srt(p, "translated")).map_err(|e| e.to_string())?;
            let idx = ctx.inputs;
            ctx.inputs += 1;
            sub_index = Some(idx);
            ctx.args.push("-i".into());
            ctx.args.push(file.to_string_lossy().to_string());
        }
        let graph = temp.join("filter.txt");
        let base_filters = ctx.filters.clone();
        let needs_graph = !base_filters.is_empty() || !copy_video;

        let output = format!("{}.mp4", new_id());
        let mut out_dir: Option<PathBuf> = None;
        let mut save_error = String::new();
        let wanted = settings.export_dir.trim().to_string();
        if !wanted.is_empty() {
            let dir = PathBuf::from(&wanted);
            match is_writable_dir(&dir) {
                Ok(()) => out_dir = Some(dir),
                Err(e) => save_error = e,
            }
        }
        let dest = if let Some(dir) = &out_dir {
            let d = dir.join(format!(".qcut-{}.part.mp4", job_id));
            partial = Some(d.clone());
            d
        } else {
            db.asset(&output)?
        };

        let mut common: Vec<String> = ctx.args.clone();
        if needs_graph {
            common.push("-filter_complex_threads".into());
            common.push(thread_plan.filter_threads.to_string());
            common.push(filter_graph_option(db, &ffmpeg));
            common.push(graph.to_string_lossy().to_string());
        }
        common.push("-map".into());
        common.push(if copy_video {
            "0:v:0".into()
        } else {
            "[outvideo]".into()
        });
        if audio_copy {
            common.push("-map".into());
            common.push("0:a:0".into());
        } else if !ctx.audio_path.is_empty() {
            common.push("-map".into());
            common.push(format!("[{}]", ctx.audio_path));
        }
        if let Some(si) = sub_index {
            common.push("-map".into());
            common.push(format!("{}:s:0", si));
            common.push("-c:s".into());
            common.push("mov_text".into());
        }
        common.push("-t".into());
        common.push(duration.to_string());
        if !copy_video {
            common.push("-r".into());
            common.push(fps.to_string());
        }
        if audio_copy {
            common.extend(["-c:a", "copy"].iter().map(|s| s.to_string()));
        } else {
            common.extend(
                ["-c:a", "aac", "-b:a", &format!("{}k", o.audio_bitrate)]
                    .iter()
                    .map(|s| s.to_string()),
            );
        }
        common.extend(
            ["-movflags", "+faststart", "-progress", "pipe:1", "-nostats"]
                .iter()
                .map(|s| s.to_string()),
        );

        let cpu = if copy_video {
            "copy".to_string()
        } else {
            crate::export::hardware::select_encoder(&caps, &o.codec, false, "auto", bit_depth)
                .encoder
        };
        let encode_started = Instant::now();
        let mut metrics_frames: u64 = 0;
        let mut metrics_fps: f64 = 0.0;
        let mut resource_metrics: Value = Value::Null;
        let mut encode = |codec: &str| -> Result<(), String> {
            // Filter graph cuối phụ thuộc encoder (VAAPI cần hwupload; CPU xuất yuv420p).
            let mut filters = base_filters.clone();
            if !copy_video {
                if crate::export::hardware::is_vaapi_encoder(codec) {
                    filters.push(format!("[{}]format=nv12,hwupload[outvideo]", ctx.current));
                } else if bit_depth >= 10 {
                    filters.push(format!("[{}]format=yuv420p10le[outvideo]", ctx.current));
                } else {
                    filters.push(format!("[{}]format=yuv420p[outvideo]", ctx.current));
                }
            }
            if needs_graph {
                fs::write(&graph, filters.join(";\n")).map_err(|e| e.to_string())?;
            }
            db.job_update(
                job_id,
                crate::db::JobPatch {
                    step: Some(format!("Encoding {}×{} · {}", w, h, codec)),
                    progress: Some(0.0),
                    ..Default::default()
                },
            )?;
            let mut args = common.clone();
            args.push("-c:v".into());
            args.push(codec.to_string());
            let is_software = codec == cpu;
            let is_av1_soft = codec == "libsvtav1" || codec == "libaom-av1";
            if !copy_video {
                if is_av1_soft {
                    if codec == "libsvtav1" {
                        args.push("-preset".into());
                        args.push("8".into());
                        args.push("-crf".into());
                        args.push(o.quality.clamp(1.0, 63.0).to_string());
                        if o.bitrate > 0.0 {
                            args.push("-b:v".into());
                            args.push(format!("{}k", o.bitrate));
                        }
                    } else {
                        args.push("-cpu-used".into());
                        args.push("6".into());
                        if o.bitrate > 0.0 {
                            args.push("-b:v".into());
                            args.push(format!("{}k", o.bitrate));
                        } else {
                            args.push("-crf".into());
                            args.push(o.quality.clamp(1.0, 63.0).to_string());
                            args.push("-b:v".into());
                            args.push("0".into());
                        }
                    }
                } else if is_software {
                    args.push("-preset".into());
                    args.push(crate::export::config::normalize_preset(&o.preset));
                    args.push("-crf".into());
                    args.push(o.quality.to_string());
                    if bit_depth >= 10 {
                        args.push("-pix_fmt".into());
                        args.push("yuv420p10le".into());
                    }
                    if o.bitrate > 0.0 {
                        args.push("-b:v".into());
                        args.push(format!("{}k", o.bitrate));
                    }
                } else {
                    let rate = if o.bitrate > 0.0 {
                        o.bitrate
                    } else {
                        (w * h * fps * 0.08 / 1000.0).round().max(1.0)
                    };
                    args.push("-b:v".into());
                    args.push(format!("{}k", rate));
                }
                if is_software && !is_av1_soft {
                    let mut profile = o.profile.trim().to_lowercase();
                    if bit_depth >= 10 {
                        profile = "main10".into();
                    }
                    let codec_is_h265 = o.codec == "h265" || o.codec == "hevc";
                    let allowed_profile = (o.codec == "h264"
                        && matches!(profile.as_str(), "baseline" | "main" | "high"))
                        || (codec_is_h265 && profile == "main")
                        || (codec_is_h265 && bit_depth >= 10 && profile == "main10");
                    if allowed_profile {
                        args.push("-profile:v".into());
                        args.push(profile);
                    }
                }
                if o.gop >= 1.0 && o.gop.is_finite() {
                    args.push("-g".into());
                    args.push((o.gop.round() as i64).clamp(1, 1_000_000).to_string());
                }
                if is_software && !is_av1_soft && o.bframes >= 1.0 && o.bframes.is_finite() {
                    args.push("-bf".into());
                    args.push((o.bframes.round() as i64).clamp(0, 16).to_string());
                }
                args.push("-threads".into());
                args.push(thread_plan.encoder_threads.to_string());
            }
            args.push(dest.to_string_lossy().to_string());

            let mut tracker = crate::export::progress::ProgressTracker::new();
            let codec_label = if copy_video { "Stream copy" } else { codec };
            let mut cb = |chunk: &str| {
                if !tracker.feed(chunk) {
                    return;
                }
                if !tracker.should_emit(Duration::from_millis(250)) {
                    return;
                }
                let progress = ((tracker.data.out_time / duration.max(0.001)) * 100.0)
                    .clamp(0.0, 99.0);
                let prefix = format!("Encoding {}×{} · {}", w, h, codec_label);
                let step = crate::export::progress::progress_step(
                    &prefix,
                    &tracker.data,
                    duration,
                );
                let _ = db.job_update(
                    job_id,
                    crate::db::JobPatch {
                        progress: Some(progress),
                        step: Some(step),
                        ..Default::default()
                    },
                );
            };
            let monitor = crate::export::sysinfo::ResourceMonitor::start();
            let run_result = process::run(
                db,
                &ffmpeg,
                &args,
                RunOptions {
                    job_id: Some(job_id),
                    on_data: Some(&mut cb),
                    ..Default::default()
                },
            );
            resource_metrics = monitor.finish();
            run_result?;
            drop(cb);
            metrics_frames = tracker.data.frame;
            metrics_fps = if tracker.data.fps > 0.0 {
                tracker.data.fps
            } else if tracker.elapsed().as_secs_f64() > 0.001 {
                tracker.data.frame as f64 / tracker.elapsed().as_secs_f64()
            } else {
                0.0
            };
            Ok(())
        };
        if let Err(e) = encode(&encoder_name) {
            if encoder_name == cpu || !encoder_is_hw || e.contains("hủy") || e.contains("Đã hủy") {
                return Err(e);
            }
            let short_err: String = e.chars().take(180).collect();
            fallback_reason = format!(
                "Encoder phần cứng {} lỗi khi chạy ({}); fallback {}",
                encoder_name, short_err, cpu
            );
            let fallback_step = format!(
                "Encoder {} lỗi; chuyển CPU ({})",
                encoder_name, cpu
            );
            db.job_update(
                job_id,
                crate::db::JobPatch {
                    step: Some(fallback_step),
                    progress: Some(0.0),
                    ..Default::default()
                },
            )?;
            encoder_name = cpu.clone();
            encoder_is_hw = false;
            encode(&cpu)?;
        }
        let info = process::probe(db, &ffprobe, &dest)?;
        let audio_streams = info
            .get("streams")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|s| s.get("codec_type").and_then(Value::as_str) == Some("audio"))
                    .count()
            })
            .unwrap_or(0);
        let actual_duration = num(info.get("format").and_then(|f| f.get("duration")));
        let has_audio_output = audio_copy || !ctx.audio_path.is_empty();
        if audio_streams != usize::from(has_audio_output)
            || !actual_duration.is_finite()
            || (actual_duration - duration).abs() > 1.0 / fps + 1024.0 / 48000.0
        {
            return Err("FFmpeg export: sai số duration hoặc audio stream không hợp lệ; xem audio-diagnostics.".into());
        }
        let mut saved_to = String::new();
        if let Some(dir) = &out_dir {
            db.job_update(
                job_id,
                crate::db::JobPatch {
                    step: Some("Đang lưu vào thư mục xuất".into()),
                    ..Default::default()
                },
            )?;
            let target = unique_path(dir, &p.name);
            fs::rename(&dest, &target).map_err(|e| e.to_string())?;
            saved_to = target.to_string_lossy().to_string();
            partial = None;
        }
        let size = num(info.get("format").and_then(|f| f.get("size")));
        let elapsed = encode_started.elapsed().as_secs_f64();
        let avg_fps = if elapsed > 0.001 {
            metrics_frames as f64 / elapsed
        } else {
            metrics_fps
        };
        let smart_reason = if audio_copy {
            format!("{}; audio AAC stream-copy (direct remux)", copy_decision.reason)
        } else {
            copy_decision.reason.clone()
        };
        let audio_mode = if audio_copy {
            "copy"
        } else if ctx.audio_path.is_empty() {
            "none"
        } else {
            "encode"
        };
        let metrics = json!({
            "engine": "ffmpeg-cli-control-plane-v1",
            "elapsedMs": (elapsed * 1000.0).round() as i64,
            "frames": metrics_frames,
            "lastFps": (metrics_fps * 100.0).round() / 100.0,
            "avgFps": (avg_fps * 100.0).round() / 100.0,
            "encoder": encoder_name.clone(),
            "encoderHardware": encoder_is_hw,
            "encoderRequested": if copy_video { "copy" } else { choice.encoder.as_str() },
            "decoder": if copy_video { "copy" } else { hw_decoder.as_deref().unwrap_or("software") },
            "smartRender": copy_video,
            "smartRenderReason": smart_reason,
            "videoMode": if copy_video { "copy" } else { "encode" },
            "audioMode": audio_mode,
            "directRemux": copy_video && audio_copy,
            "filterThreads": thread_plan.filter_threads,
            "encoderThreads": thread_plan.encoder_threads,
            "threadsAuto": thread_plan.auto,
            "fallbackReason": fallback_reason,
            "hardwareAcceleration": if copy_video {
                "stream-copy"
            } else if encoder_is_hw || hw_decoder.is_some() {
                "hardware"
            } else {
                "software"
            },
            "resources": resource_metrics,
        });
        Ok(serde_json::to_string(&json!({
            "file": if saved_to.is_empty() { output.clone() } else { String::new() },
            "width": w.round() as i64,
            "height": h.round() as i64,
            "duration": actual_duration,
            "size": size,
            "codec": encoder_name,
            "bitDepth": bit_depth,
            "savedTo": saved_to,
            "saveError": save_error,
            "metrics": metrics,
        })).unwrap_or_else(|_| "{}".into()))
    })();

    if let Some(pfile) = &partial {
        let _ = fs::remove_file(pfile);
    }
    let _ = fs::remove_dir_all(&temp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn even_rounds_to_even_pixels() {
        assert_eq!(even(1.0), 2.0);
        assert_eq!(even(2.4), 2.0);
        assert_eq!(even(1920.0), 1920.0);
        assert_eq!(even(0.0), 2.0);
    }

    #[test]
    fn balanced_max_nests_limits() {
        assert_eq!(balanced_max(&[]), "0");
        assert_eq!(balanced_max(&["a".into()]), "a");
        let value = balanced_max(&["a".into(), "b".into(), "c".into()]);
        assert!(value.starts_with("max("), "{value}");
        assert!(value.contains('a') && value.contains('b') && value.contains('c'));
    }

    #[test]
    fn unique_path_avoids_overwriting() {
        let dir = std::env::temp_dir().join(format!("qcut-render-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        let first = unique_path(&dir, "Video: demo");
        assert_eq!(first.file_name().unwrap().to_string_lossy(), "Video_ demo.mp4");
        fs::write(&first, b"x").unwrap();
        let second = unique_path(&dir, "Video: demo");
        assert_eq!(
            second.file_name().unwrap().to_string_lossy(),
            "Video_ demo (2).mp4"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trim_range_validates_and_clamps() {
        assert_eq!(trim_range(1.0, 4.0, 10.0).unwrap(), (1.0, 4.0));
        assert_eq!(trim_range(-1.0, 0.0, 10.0).unwrap(), (0.0, 10.0));
        assert_eq!(trim_range(8.0, 99.0, 10.0).unwrap(), (8.0, 10.0));
        assert!(trim_range(5.0, 5.0, 10.0).is_err());
        assert!(trim_range(9.0, 9.01, 10.0).is_err());
        assert!(trim_range(0.0, 5.0, 0.0).is_err());
    }

    #[test]
    fn trim_output_path_keeps_extension_and_avoids_overwrite() {
        let dir = std::env::temp_dir().join(format!("qcut-trim-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        let first = unique_trim_path(&dir, "Đoạn: cắt.mp4", "mp4");
        assert_eq!(first.file_name().unwrap().to_string_lossy(), "Đoạn_ cắt.mp4");
        fs::write(&first, b"x").unwrap();
        let second = unique_trim_path(&dir, "Đoạn: cắt", "mp4");
        assert_eq!(
            second.file_name().unwrap().to_string_lossy(),
            "Đoạn_ cắt (2).mp4"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duck_expr_covers_fade_window() {
        let expr = duck_expr(2.0, 4.0, 0.5, 0.5);
        assert!(expr.starts_with("if(lt(t,1.5),0"));
        assert!(expr.contains("4.5-t"));
    }

    #[test]
    fn svg_rasterizes_shapes_and_text() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\"><rect width=\"64\" height=\"64\" fill=\"#1d4ed8\"/><text x=\"8\" y=\"40\" font-size=\"24\" fill=\"#ffffff\">QCut</text></svg>";
        let raster = svg_to_raster(svg, 64, 64).expect("rasterize svg");
        assert_eq!(raster.w, 64);
        assert_eq!(raster.h, 64);
        assert_eq!(raster.rgba_premul.len(), 64 * 64 * 4);
        assert!(raster.rgba_premul.iter().any(|v| *v > 0));
    }
}
