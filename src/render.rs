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

pub(crate) fn is_writable_dir(dir: &Path) -> Result<(), String> {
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

// ---------- Color metadata / explicit YUV↔RGB conversion ----------

#[derive(Clone, Debug, PartialEq)]
struct ColorSpec {
    /// Range dùng cho scale: "tv" hoặc "pc".
    range: String,
    /// Matrix dùng cho scale: bt709 / bt601 / smpte240m / fcc / bt2020.
    matrix: String,
    /// Chuỗi option cho setparams (rỗng nếu nguồn không có tag màu).
    tag_params: String,
}

fn default_color_matrix(w: f64, h: f64) -> &'static str {
    if w >= 1280.0 || h >= 720.0 {
        "bt709"
    } else {
        "bt601"
    }
}

fn probe_color_str(stream: Option<&Value>, key: &str) -> Option<String> {
    let s = stream?.get(key)?.as_str()?.trim().to_ascii_lowercase();
    if s.is_empty()
        || s == "unknown"
        || s == "reserved"
        || s == "unspecified"
    {
        None
    } else {
        Some(s)
    }
}

impl ColorSpec {
    fn fallback(w: f64, h: f64) -> Self {
        Self {
            range: "tv".into(),
            matrix: default_color_matrix(w, h).into(),
            tag_params: String::new(),
        }
    }

    fn from_stream(stream: Option<&Value>, w: f64, h: f64) -> Self {
        let range_raw = probe_color_str(stream, "color_range");
        let space_raw = probe_color_str(stream, "color_space");
        let transfer_raw = probe_color_str(stream, "color_transfer");
        let primaries_raw = probe_color_str(stream, "color_primaries");
        let range = match range_raw.as_deref() {
            Some("pc") | Some("full") | Some("jpeg") => "pc",
            _ => "tv",
        };
        let matrix = match space_raw.as_deref() {
            Some("bt709") => "bt709",
            Some("smpte170m") | Some("bt470bg") | Some("bt470") | Some("bt601") => "bt601",
            Some("smpte240m") => "smpte240m",
            Some("fcc") => "fcc",
            Some("bt2020nc") | Some("bt2020c") | Some("bt2020") => "bt2020",
            _ => default_color_matrix(w, h),
        };
        let mut parts: Vec<String> = Vec::new();
        if let Some(r) = &range_raw {
            let tag_range = match r.as_str() {
                "pc" | "full" | "jpeg" => "pc",
                _ => "tv",
            };
            parts.push(format!("range={}", tag_range));
        }
        if let Some(s) = &space_raw {
            parts.push(format!("colorspace={}", s));
        }
        if let Some(t) = &transfer_raw {
            parts.push(format!("color_trc={}", t));
        }
        if let Some(p) = &primaries_raw {
            parts.push(format!("color_primaries={}", p));
        }
        Self {
            range: range.to_string(),
            matrix: matrix.to_string(),
            tag_params: parts.join(":"),
        }
    }

    fn from_probe(info: &Value, w: f64, h: f64) -> Self {
        let stream = info
            .get("streams")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter().find(|s| {
                    s.get("codec_type").and_then(Value::as_str) == Some("video")
                })
            });
        Self::from_stream(stream, w, h)
    }

    fn yuv_scale_opts(&self) -> String {
        format!(
            "in_color_matrix={0}:out_color_matrix={0}:in_range={1}:out_range={1}",
            self.matrix, self.range
        )
    }

    /// YUV (nguồn) → RGBA full-range; phải đứng ngay trước `format=rgba` để scale nhận conversion.
    fn yuv_to_rgba_filter(&self) -> String {
        format!(
            "scale=in_color_matrix={0}:out_color_matrix={0}:in_range={1}:out_range=pc",
            self.matrix, self.range
        )
    }

    /// RGBA full-range (video layer sau transform) → YUVA420P theo matrix/range nguồn.
    fn rgba_to_yuva_filter(&self) -> String {
        format!(
            "scale=in_range=pc:out_color_matrix={0}:out_range={1}",
            self.matrix, self.range
        )
    }

    /// RGB/RGBA full-range (PNG phụ đề/chữ/ảnh) → YUVA420P theo matrix/range nguồn.
    fn rgb_to_yuva_filter(&self) -> String {
        format!(
            "scale=in_range=pc:out_color_matrix={0}:out_range={1}",
            self.matrix, self.range
        )
    }

    fn setparams_filter(&self) -> Option<String> {
        if self.tag_params.is_empty() {
            None
        } else {
            Some(format!("setparams={}", self.tag_params))
        }
    }

    fn tag_suffix(&self) -> String {
        match self.setparams_filter() {
            Some(s) => format!(",{}", s),
            None => String::new(),
        }
    }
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
    /// Matrix/range/tag màu của nguồn để mọi bước YUV↔RGB dùng thống nhất.
    color: ColorSpec,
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
        let png = self.label();
        let next = self.label();
        let s0 = start.max(0.0);
        let e0 = end.min(self.duration);
        self.filters.push(format!(
            "[{}:v]{},format=yuva420p[{}]",
            idx,
            self.color.rgb_to_yuva_filter(),
            png
        ));
        self.filters.push(format!(
            "[{}][{}]overlay=0:0:enable='between(t,{},{})':shortest=1[{}]",
            self.current, png, s0, e0, next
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
        let png = self.label();
        let next = self.label();
        self.args.push("-f".into());
        self.args.push("concat".into());
        self.args.push("-safe".into());
        self.args.push("0".into());
        self.args.push("-i".into());
        self.args.push(concat.to_string_lossy().to_string());
        self.filters.push(format!(
            "[{}:v]{},format=yuva420p[{}]",
            idx,
            self.color.rgb_to_yuva_filter(),
            png
        ));
        self.filters.push(format!(
            "[{}][{}]overlay=0:0:eof_action=pass[{}]",
            self.current, png, next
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
        let out = self.label();
        // Asset overlay có thể là video (YUV) hoặc ảnh (RGB); chọn matrix/range đúng cho
        // bước chuyển sang GBRP, rồi trả kết quả về yuv420p theo matrix/range nguồn.
        let asset_info = process::probe(self.db, self.ffprobe, &path).ok();
        let asset_pix = asset_info
            .as_ref()
            .and_then(|v| {
                v.get("streams")
                    .and_then(Value::as_array)
                    .and_then(|a| {
                        a.iter().find(|s| {
                            s.get("codec_type").and_then(Value::as_str) == Some("video")
                        })
                    })
            })
            .and_then(|s| s.get("pix_fmt"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let asset_is_rgb = asset_pix.starts_with("rgb")
            || asset_pix.starts_with("bgr")
            || asset_pix.starts_with("gbr")
            || asset_pix.starts_with("argb")
            || asset_pix.starts_with("abgr")
            || asset_pix.starts_with("rgba")
            || asset_pix.starts_with("bgra")
            || asset_pix.starts_with("pal8")
            || asset_pix.starts_with("gray");
        let asset_scale_opts = if asset_is_rgb {
            "in_range=pc:out_range=pc".to_string()
        } else {
            let spec = asset_info
                .as_ref()
                .map(|info| ColorSpec::from_probe(info, self.w, self.h))
                .unwrap_or_else(|| self.color.clone());
            format!(
                "in_color_matrix={0}:out_color_matrix={0}:in_range={1}:out_range=pc",
                spec.matrix, spec.range
            )
        };
        self.filters.push(format!(
            "[{}:v]scale={}:{}:force_original_aspect_ratio=increase:{},crop={}:{},setsar=1,format=gbrp[{}]",
            idx, self.w, self.h, asset_scale_opts, self.w, self.h, ov
        ));
        let main_opts = format!(
            "in_color_matrix={0}:out_color_matrix={0}:in_range={1}:out_range=pc",
            self.color.matrix, self.color.range
        );
        self.filters.push(format!(
            "[{}]scale={}:{}:{},format=gbrp,split[{}][{}]",
            self.current, self.w, self.h, main_opts, c1, c2
        ));
        self.filters.push(format!(
            "[{}][{}]blend=all_mode={}:all_opacity={}:shortest=1[{}]",
            c1, ov, l.blend, l.opacity, bl
        ));
        self.filters.push(format!(
            "[{}][{}]overlay=0:0:enable='between(t,{},{})':shortest=1[{}]",
            c2, bl, start, end, next
        ));
        self.filters.push(format!(
            "[{}]scale=in_range=pc:out_color_matrix={}:out_range={},format=yuv420p[{}]",
            next, self.color.matrix, self.color.range, out
        ));
        self.current = out;
        Ok(())
    }
}

// ---------- Fast filter path (video identity + phụ đề hard) ----------

/// Quyết định bật fast-path từ option + env; env hợp lệ sẽ ghi đè option để dễ so sánh.
fn fast_filter_requested_from(option: bool, env_value: Option<&str>) -> bool {
    if let Some(raw) = env_value {
        match raw.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => return true,
            "0" | "false" | "off" | "no" => return false,
            _ => {}
        }
    }
    option
}

pub(crate) fn fast_filter_requested(o: &ExportOptions) -> bool {
    let env = std::env::var("QCUT_FAST_FILTER").ok();
    fast_filter_requested_from(o.fast_filter, env.as_deref())
}

fn parse_rate_value(value: Option<&Value>) -> Option<f64> {
    let v = value?;
    if let Some(n) = v.as_f64() {
        return (n.is_finite() && n > 0.0).then_some(n);
    }
    let s = v.as_str()?.trim();
    if let Some((a, b)) = s.split_once('/') {
        let a = a.trim().parse::<f64>().ok()?;
        let b = b.trim().parse::<f64>().ok()?;
        if a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0 {
            Some(a / b)
        } else {
            None
        }
    } else {
        let n = s.parse::<f64>().ok()?;
        (n.is_finite() && n > 0.0).then_some(n)
    }
}

fn parse_aspect_ratio(value: &str) -> Option<(f64, f64)> {
    let parts: Vec<&str> = value
        .trim()
        .split(|c| c == ':' || c == '/')
        .collect();
    if parts.len() != 2 {
        return None;
    }
    let a = parts[0].trim().parse::<f64>().ok()?;
    let b = parts[1].trim().parse::<f64>().ok()?;
    if a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0 {
        Some((a, b))
    } else {
        None
    }
}

fn fast_color_allowed(value: &str, allowed: &[&str]) -> bool {
    let v = value.trim().to_ascii_lowercase();
    if v.is_empty() || v == "unknown" || v == "unspecified" {
        return true;
    }
    allowed.iter().any(|a| *a == v)
}

fn check_probe_rotation(v: &Value) -> Result<(), String> {
    if let Some(rot) = v.get("tags").and_then(|t| t.get("rotate")) {
        let deg = if let Some(n) = rot.as_f64() {
            n
        } else if let Some(s) = rot.as_str() {
            s.trim()
                .parse::<f64>()
                .map_err(|_| "rotation metadata không xác minh được".to_string())?
        } else {
            return Err("rotation metadata không xác minh được".into());
        };
        if deg.abs() > 0.01 {
            return Err(format!("nguồn có rotation metadata {}°", deg));
        }
    }
    if let Some(list) = v.get("side_data_list").and_then(Value::as_array) {
        for sd in list {
            if let Some(rot) = sd.get("rotation") {
                let deg = if let Some(n) = rot.as_f64() {
                    n
                } else if let Some(s) = rot.as_str() {
                    s.trim()
                        .parse::<f64>()
                        .map_err(|_| "rotation metadata không xác minh được".to_string())?
                } else {
                    return Err("rotation metadata không xác minh được".into());
                };
                if deg.abs() > 0.01 {
                    return Err(format!("nguồn có rotation metadata {}°", deg));
                }
            }
        }
    }
    Ok(())
}

/// Trả `Ok(())` nếu đủ cả 10 điều kiện an toàn để dùng filter rút gọn:
/// `[0:v]format=yuv420p` + (một) overlay phụ đề hard; ngược lại trả lý do fallback.
#[allow(clippy::too_many_arguments)]
fn evaluate_fast_filter(
    p: &Project,
    o: &ExportOptions,
    media: &Media,
    visible_layers: &[&Layer],
    out_w: f64,
    out_h: f64,
    duration: f64,
    fps: f64,
    bit_depth: u32,
    encoder: &str,
    probe: Result<&Value, &str>,
    requested: bool,
) -> Result<(), String> {
    if !requested {
        return Err("fast-path đang tắt (mặc định)".into());
    }
    if !duration.is_finite() || duration <= 0.0 {
        return Err("thời lượng không hợp lệ".into());
    }
    if media.width <= 1.0 || media.height <= 1.0 {
        return Err("nguồn không có kích thước video hợp lệ".into());
    }
    if bit_depth >= 10 {
        return Err("xuất 10-bit không dùng fast-path".into());
    }
    if crate::export::hardware::is_vaapi_encoder(encoder) {
        return Err("encoder VAAPI cần format nv12/hwupload".into());
    }
    if !p.video_is_full_source() {
        return Err("timeline đã cắt/xoá hoặc không phủ toàn bộ nguồn".into());
    }
    if (out_w - media.width).abs() > 0.5 || (out_h - media.height).abs() > 0.5 {
        return Err(format!(
            "độ phân giải output {}x{} khác nguồn {}x{}",
            out_w, out_h, media.width, media.height
        ));
    }
    if (p.canvas.width - out_w).abs() > 0.5 || (p.canvas.height - out_h).abs() > 0.5 {
        return Err("canvas khác kích thước output/nguồn".into());
    }
    let mut video_count = 0usize;
    let mut subtitle_count = 0usize;
    for l in visible_layers {
        match l.kind.as_str() {
            "video" => {
                video_count += 1;
                if l.x.abs() > 1e-6
                    || l.y.abs() > 1e-6
                    || (l.width - out_w).abs() > 0.5
                    || (l.height - out_h).abs() > 0.5
                    || (l.scale - 1.0).abs() > 1e-6
                    || l.rotation.abs() > 1e-6
                    || (l.opacity - 1.0).abs() > 1e-6
                    || l.flip_h
                    || l.flip_v
                {
                    return Err("lớp video có biến đổi vị trí/kích thước/rotation/opacity/flip".into());
                }
                if l.start > 1e-6 || l.end < duration - 1e-6 {
                    return Err("lớp video không phủ hết thời lượng timeline".into());
                }
            }
            "subtitle" => {
                subtitle_count += 1;
                if subtitle_count > 1 {
                    return Err("có nhiều hơn 1 lớp phụ đề hard".into());
                }
                if o.subtitle_mode != "hard" {
                    return Err("lớp phụ đề không dùng chế độ hard".into());
                }
                if !o.components.subtitle || !p.features.subtitle {
                    return Err("phụ đề đang tắt trong thành phần/tính năng".into());
                }
            }
            other => {
                return Err(format!("có lớp '{}' không hỗ trợ fast-path", other));
            }
        }
    }
    if video_count != 1 {
        return Err("cần đúng 1 lớp video gốc hiển thị".into());
    }
    let info = match probe {
        Ok(v) => v,
        Err(e) => return Err(format!("không probe được nguồn: {e}")),
    };
    let streams = info
        .get("streams")
        .and_then(Value::as_array)
        .ok_or_else(|| "probe nguồn thiếu streams".to_string())?;
    let video_streams: Vec<&Value> = streams
        .iter()
        .filter(|s| s.get("codec_type").and_then(Value::as_str) == Some("video"))
        .collect();
    if video_streams.len() != 1 {
        return Err(format!(
            "nguồn có {} video stream (cần đúng 1)",
            video_streams.len()
        ));
    }
    let v = video_streams[0];
    let pw = v
        .get("width")
        .and_then(Value::as_f64)
        .ok_or_else(|| "probe thiếu width".to_string())?;
    let ph = v
        .get("height")
        .and_then(Value::as_f64)
        .ok_or_else(|| "probe thiếu height".to_string())?;
    if (pw - out_w).abs() > 0.5 || (ph - out_h).abs() > 0.5 {
        return Err(format!(
            "kích thước probe {}x{} khác output {}x{}",
            pw, ph, out_w, out_h
        ));
    }
    let pix = v.get("pix_fmt").and_then(Value::as_str).unwrap_or("");
    if pix != "yuv420p" {
        return Err(format!("pix_fmt nguồn '{}' khác yuv420p", pix));
    }
    let sar = v
        .get("sample_aspect_ratio")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if sar.is_empty() {
        return Err("SAR không xác minh được (probe thiếu sample_aspect_ratio)".into());
    }
    let (sn, sd) = parse_aspect_ratio(sar)
        .ok_or_else(|| format!("SAR không xác minh được: '{}'", sar))?;
    if (sn / sd - 1.0).abs() > 0.01 {
        return Err(format!("SAR '{}' khác 1:1", sar));
    }
    let dar = v
        .get("display_aspect_ratio")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !dar.is_empty() {
        let (dn, dd) = parse_aspect_ratio(dar)
            .ok_or_else(|| format!("DAR không xác minh được: '{}'", dar))?;
        if (dn / dd - out_w / out_h).abs() > 0.01 {
            return Err(format!("DAR '{}' khác tỉ lệ output", dar));
        }
    }
    check_probe_rotation(v)?;
    let r_fps = parse_rate_value(v.get("r_frame_rate"))
        .ok_or_else(|| "không xác minh được r_frame_rate".to_string())?;
    let avg_fps = parse_rate_value(v.get("avg_frame_rate"))
        .ok_or_else(|| "không xác minh được avg_frame_rate".to_string())?;
    if (r_fps - avg_fps).abs() > 0.01 {
        return Err(format!(
            "nguồn VFR: r_frame_rate {} khác avg_frame_rate {}",
            r_fps, avg_fps
        ));
    }
    if (fps - r_fps).abs() > 0.01 {
        return Err(format!("FPS đích {} khác FPS nguồn {}", fps, r_fps));
    }
    let range = v
        .get("color_range")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !fast_color_allowed(range, &["tv"]) {
        return Err(format!("color_range '{}' không an toàn", range));
    }
    let space = v
        .get("color_space")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !fast_color_allowed(
        space,
        &["bt709", "bt601", "bt470bg", "smpte170m", "smpte240m"],
    ) {
        return Err(format!("color_space '{}' không an toàn", space));
    }
    let transfer = v
        .get("color_transfer")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !fast_color_allowed(transfer, &["bt709", "bt601", "smpte170m", "linear"]) {
        return Err(format!("color_transfer '{}' không an toàn", transfer));
    }
    let primaries = v
        .get("color_primaries")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !fast_color_allowed(primaries, &["bt709", "bt470bg", "smpte170m", "smpte240m"]) {
        return Err(format!("color_primaries '{}' không an toàn", primaries));
    }
    Ok(())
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
    let mut gpu_compositor_fallback: Option<String> = None;
    if o.gpu_compositor {
        match crate::export::gpu_pipeline::try_render(
            db,
            p,
            o,
            job_id,
            &ffmpeg,
            &ffprobe,
            &settings.export_dir,
        ) {
            Ok(crate::export::gpu_pipeline::GpuAttempt::Done(result)) => {
                let _ = fs::remove_dir_all(&temp);
                return Ok(result);
            }
            Ok(crate::export::gpu_pipeline::GpuAttempt::NotEligible(reason)) => {
                gpu_compositor_fallback = Some(reason);
            }
            Err(e) => {
                // Tự fallback về đường filter graph CPU (có retry hardware → CPU riêng)
                // thay vì làm hỏng job; trừ khi người dùng đã hủy.
                if e == "Đã hủy" {
                    let _ = fs::remove_dir_all(&temp);
                    return Err(e);
                }
                let _ = db.job_update(
                    job_id,
                    crate::db::JobPatch {
                        step: Some(format!(
                            "GPU compositor lỗi — chuyển sang filter CPU: {e}"
                        )),
                        ..Default::default()
                    },
                );
                gpu_compositor_fallback = Some(format!("GPU pipeline lỗi: {e}"));
            }
        }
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

    // Probe metadata màu của nguồn một lần cho cả fast-path và filter graph cũ.
    let source_probe: Result<Value, String> = if copy_video {
        Err("stream-copy".into())
    } else {
        process::probe(db, &ffprobe, &src_path)
    };
    let color_spec = if copy_video {
        ColorSpec::fallback(w, h)
    } else {
        match &source_probe {
            Ok(info) => ColorSpec::from_probe(info, w, h),
            Err(_) => ColorSpec::fallback(w, h),
        }
    };
    // Quyết định fast-path filter rút gọn (mặc định tắt; env QCUT_FAST_FILTER ghi đè).
    let fast_requested = fast_filter_requested(o);
    let mut fast_filter_fallback = String::new();
    let mut use_fast_filter = false;
    if copy_video {
        fast_filter_fallback = "không áp dụng cho stream-copy/Smart Render".into();
    } else if fast_requested {
        let probe_arg = match &source_probe {
            Ok(v) => Ok(v),
            Err(e) => Err(e.as_str()),
        };
        match evaluate_fast_filter(
            p,
            o,
            media,
            &visible_layers,
            w,
            h,
            duration,
            fps,
            bit_depth,
            &choice.encoder,
            probe_arg,
            fast_requested,
        ) {
            Ok(()) => use_fast_filter = true,
            Err(reason) => fast_filter_fallback = reason,
        }
    } else {
        fast_filter_fallback = "fast-path đang tắt (mặc định hoặc QCUT_FAST_FILTER=0)".into();
    }
    let filter_path = if copy_video {
        "stream-copy"
    } else if use_fast_filter {
        "fast"
    } else {
        "legacy"
    };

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
        crate::export::hardware::probe_decode_for_encoder(&caps, &src_path, &encoder_name)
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
    let mut prep_step = format!(
        "Chuẩn bị xuất · {} · filter {} · decode {} · encode {}",
        if copy_video {
            "Smart Render (stream copy)"
        } else {
            "Render"
        },
        match filter_path {
            "fast" => "nhanh (fast-path)",
            "stream-copy" => "stream-copy",
            _ => "đầy đủ",
        },
        hw_decoder.as_deref().unwrap_or("CPU"),
        encoder_name
    );
    if !use_fast_filter && !copy_video {
        let short: String = fast_filter_fallback.chars().take(140).collect();
        prep_step.push_str(&format!(" · lý do: {}", short));
    }
    let _ = db.job_update(
        job_id,
        crate::db::JobPatch {
            step: Some(prep_step),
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
        color: color_spec.clone(),
    };
    if use_fast_filter {
        let label = ctx.label();
        ctx.filters
            .push(format!("[0:v]format=yuv420p[{}]", label));
        ctx.current = label;
    } else if !copy_video {
        ctx.filters.push(format!(
            "color=c=black:s={}x{}:r={}:d={},format=yuv420p{}[base]",
            w,
            h,
            fps,
            duration,
            color_spec.tag_suffix()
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
            if use_fast_filter {
                // Video identity đã nằm ở [0:v]format=yuv420p; eligibility chỉ cho phép
                // tối đa 1 subtitle hard (các layer khác đều bị từ chối).
                if l.kind == "subtitle" && o.subtitle_mode == "hard" && !p.segments.is_empty() {
                    ctx.add_subtitle_track(l)?;
                }
                continue;
            }
            if l.kind == "video" && media.width > 0.0 {
                let lw = even(l.width * l.scale * rx);
                let lh = even(l.height * l.scale * ry);
                let scaled = ctx.label();
                let scale_opts = color_spec.yuv_scale_opts();
                let mut transform = match l.fit.as_str() {
                    "cover" => format!(
                        "scale={}:{}:force_original_aspect_ratio=increase:{},crop={}:{}",
                        lw, lh, scale_opts, lw, lh
                    ),
                    "fill" => format!("scale={}:{}:{}", lw, lh, scale_opts),
                    "none" => format!(
                        "scale={}:{}:{}:pad=max(iw\\,{}):max(ih\\,{}):(ow-iw)/2:(oh-ih)/2:color=black@0,crop={}:{}",
                        even(media.width * rx * l.scale),
                        even(media.height * ry * l.scale),
                        scale_opts,
                        lw,
                        lh,
                        lw,
                        lh
                    ),
                    _ => format!(
                        "scale={}:{}:force_original_aspect_ratio=decrease:{},pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=black@0",
                        lw, lh, scale_opts, lw, lh
                    ),
                };
                if l.flip_h {
                    transform.push_str(",hflip");
                }
                if l.flip_v {
                    transform.push_str(",vflip");
                }
                let needs_rgba =
                    (l.opacity - 1.0).abs() > 1e-9 || l.rotation.abs() > 1e-9;
                if needs_rgba {
                    // Chỉ cần RGBA khi có opacity/rotation; mọi bước YUV↔RGBA đều chỉ định
                    // matrix/range nguồn tường minh, sau đó trả về YUVA420P cùng matrix/range.
                    transform.push_str(&format!(
                        ",{},format=rgba",
                        color_spec.yuv_to_rgba_filter()
                    ));
                    transform.push_str(&format!(",colorchannelmixer=aa={}", l.opacity));
                    if l.rotation != 0.0 {
                        transform.push_str(&format!(
                            ",rotate={}*PI/180:ow=rotw({}*PI/180):oh=roth({}*PI/180):c=none",
                            l.rotation, l.rotation, l.rotation
                        ));
                    }
                    transform.push_str(&format!(
                        ",{},format=yuva420p",
                        color_spec.rgba_to_yuva_filter()
                    ));
                } else {
                    // Identity/scale/flip thuần YUV: không đổi màu, chỉ thêm alpha 255 để overlay.
                    transform.push_str(",format=yuva420p");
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
                let tag_suffix = color_spec.tag_suffix();
                if crate::export::hardware::is_vaapi_encoder(codec) {
                    filters.push(format!(
                        "[{}]format=nv12{},hwupload[outvideo]",
                        ctx.current, tag_suffix
                    ));
                } else if bit_depth >= 10 {
                    filters.push(format!(
                        "[{}]format=yuv420p10le{}[outvideo]",
                        ctx.current, tag_suffix
                    ));
                } else {
                    filters.push(format!(
                        "[{}]format=yuv420p{}[outvideo]",
                        ctx.current, tag_suffix
                    ));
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
            "gpuCompositorRequested": o.gpu_compositor,
            "gpuCompositorFallback": gpu_compositor_fallback,
            "filterPath": filter_path,
            "fastFilterRequested": fast_requested,
            "fastFilterFallback": fast_filter_fallback,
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

    // ---------- Fast filter path tests ----------

    struct FastFixture {
        p: Project,
        m: Media,
        v: Layer,
        s: Layer,
        o: ExportOptions,
    }

    fn fast_probe() -> Value {
        json!({
            "streams": [{
                "codec_type": "video",
                "width": 1920,
                "height": 1080,
                "pix_fmt": "yuv420p",
                "sample_aspect_ratio": "1:1",
                "display_aspect_ratio": "16:9",
                "r_frame_rate": "30/1",
                "avg_frame_rate": "30/1",
                "color_range": "tv",
                "color_space": "bt709",
                "color_transfer": "bt709",
                "color_primaries": "bt709"
            }]
        })
    }

    fn fast_fixture() -> FastFixture {
        let m = Media {
            file: "a.mp4".into(),
            name: "a.mp4".into(),
            duration: 30.0,
            width: 1920.0,
            height: 1080.0,
            fps: 30.0,
            codec: "h264".into(),
            has_audio: true,
            thumbnail: String::new(),
            waveform: Vec::new(),
        };
        let mut p = create_project("Fast");
        p.media = Some(m.clone());
        p.canvas = Canvas {
            width: 1920.0,
            height: 1080.0,
        };
        p.features.subtitle = true;
        p.features.original = true;
        let v = Layer {
            kind: "video".into(),
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
            scale: 1.0,
            rotation: 0.0,
            opacity: 1.0,
            start: 0.0,
            end: 30.0,
            ..Default::default()
        };
        let s = Layer {
            kind: "subtitle".into(),
            start: 0.0,
            end: 30.0,
            ..Default::default()
        };
        let o = ExportOptions::default();
        FastFixture { p, m, v, s, o }
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_fast(
        f: &FastFixture,
        layers: &[&Layer],
        out_w: f64,
        out_h: f64,
        fps: f64,
        bit_depth: u32,
        encoder: &str,
        probe: Result<&Value, &str>,
        requested: bool,
    ) -> Result<(), String> {
        evaluate_fast_filter(
            &f.p, &f.o, &f.m, layers, out_w, out_h, 30.0, fps, bit_depth, encoder, probe, requested,
        )
    }

    #[test]
    fn legacy_filter_preserves_bt709_color_and_tags() {
        let exe_ff = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let exe_fp = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
        let tools = crate::process::tools_root().join("ffmpeg");
        let ffmpeg = tools.join(exe_ff);
        let ffprobe = tools.join(exe_fp);
        if !ffmpeg.is_file() || !ffprobe.is_file() {
            eprintln!("SKIP legacy_filter_preserves_bt709_color_and_tags: thiếu FFmpeg cục bộ");
            return;
        }
        let root = std::env::temp_dir().join(format!("qcut-legacy-color-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let db = crate::db::Db::open(root.join("data")).unwrap();
        let mut settings = db.get_settings(false).unwrap();
        settings.ffmpeg = ffmpeg.to_string_lossy().to_string();
        settings.ffprobe = ffprobe.to_string_lossy().to_string();
        settings.export_dir = root.join("exports").to_string_lossy().to_string();
        db.save_settings(settings).unwrap();
        let src_path = db.asset("bars709.mp4").unwrap();
        let st = std::process::Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "smptebars=s=320x180:r=30:d=1",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-qp",
                "0",
                "-pix_fmt",
                "yuv420p",
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_trc",
                "bt709",
                "-color_primaries",
                "bt709",
                src_path.to_string_lossy().as_ref(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success(), "không tạo được nguồn bars709");
        // Video layer + subtitle layer (segments rỗng) để buộc đường filter cũ,
        // không stream-copy; không có overlay phụ đề nên vùng màu sạch.
        let media = Media {
            file: "bars709.mp4".into(),
            name: "bars709.mp4".into(),
            duration: 1.0,
            width: 320.0,
            height: 180.0,
            fps: 30.0,
            codec: "h264".into(),
            has_audio: false,
            thumbnail: String::new(),
            waveform: Vec::new(),
        };
        let mut p = create_project("Legacy color");
        p.media = Some(media.clone());
        p.canvas = Canvas {
            width: 320.0,
            height: 180.0,
        };
        p.layers = vec![
            Layer {
                kind: "video".into(),
                x: 0.0,
                y: 0.0,
                width: 320.0,
                height: 180.0,
                start: 0.0,
                end: 1.0,
                ..Default::default()
            },
            Layer {
                kind: "subtitle".into(),
                start: 0.0,
                end: 1.0,
                ..Default::default()
            },
        ];
        p.segments.clear();
        p.mix.mode = "original".into();
        let mut o = ExportOptions::default();
        o.width = 320.0;
        o.height = 180.0;
        o.fps = "original".into();
        o.codec = "h264".into();
        o.quality = 0.0;
        o.preset = "ultrafast".into();
        o.hardware = false;
        o.subtitle_mode = "hard".into();
        o.fast_filter = false;
        o.components.video = true;
        o.components.original = false;
        o.components.subtitle = true;
        o.components.glass = false;
        o.components.text = false;
        o.components.image = false;
        o.components.overlay = false;
        o.components.music = false;
        o.components.dubbing = false;
        let result = crate::export::ExportEngine::run(&db, &p, &o, "legacy-color").unwrap();
        let v: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(v["metrics"]["filterPath"], "legacy");
        let out_path = v["savedTo"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                v["file"]
                    .as_str()
                    .and_then(|f| db.asset(f).ok())
            })
            .expect("không có file export");
        let info = crate::process::probe(&db, &ffprobe.to_string_lossy(), &out_path).unwrap();
        let stream = info["streams"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .find(|s| s.get("codec_type").and_then(Value::as_str) == Some("video"))
            })
            .expect("thiếu video stream");
        assert_eq!(stream["color_range"], "tv", "mất tag color_range: {stream}");
        assert_eq!(stream["color_space"], "bt709", "mất tag color_space: {stream}");
        assert_eq!(stream["color_transfer"], "bt709", "mất tag color_transfer: {stream}");
        assert_eq!(stream["color_primaries"], "bt709", "mất tag color_primaries: {stream}");
        let raw = |path: &Path| -> Vec<u8> {
            let out = std::process::Command::new(&ffmpeg)
                .args([
                    "-hide_banner",
                    "-v",
                    "error",
                    "-i",
                    path.to_string_lossy().as_ref(),
                    "-frames:v",
                    "1",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "yuv420p",
                    "-",
                ])
                .output()
                .unwrap();
            assert!(out.status.success(), "decode raw thất bại");
            out.stdout
        };
        let a = raw(&src_path);
        let b = raw(&out_path);
        let w = 320usize;
        let h = 180usize;
        let y_off = |x: usize, y: usize| y * w + x;
        let u_off = |x: usize, y: usize| w * h + (y / 2) * (w / 2) + (x / 2);
        let v_off = |x: usize, y: usize| w * h + (w / 2) * (h / 2) + (y / 2) * (w / 2) + (x / 2);
        let mut max_diff = 0i32;
        for x in [20, 60, 100, 140, 180, 220, 260, 300] {
            for y in [30, 90] {
                max_diff = max_diff.max((a[y_off(x, y)] as i32 - b[y_off(x, y)] as i32).abs());
                max_diff = max_diff.max((a[u_off(x, y)] as i32 - b[u_off(x, y)] as i32).abs());
                max_diff = max_diff.max((a[v_off(x, y)] as i32 - b[v_off(x, y)] as i32).abs());
            }
        }
        let _ = fs::remove_dir_all(&root);
        assert!(max_diff <= 6, "màu thanh bars lệch quá ngưỡng: max_diff={max_diff}");
    }

    #[test]
    fn legacy_filter_color_cases_bt709_bt601_untagged() {
        let exe_ff = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let exe_fp = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
        let tools = crate::process::tools_root().join("ffmpeg");
        let ffmpeg = tools.join(exe_ff);
        let ffprobe = tools.join(exe_fp);
        if !ffmpeg.is_file() || !ffprobe.is_file() {
            eprintln!("SKIP legacy_filter_color_cases_bt709_bt601_untagged: thiếu FFmpeg");
            return;
        }
        let root = std::env::temp_dir().join(format!("qcut-legacy-color-cases-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let db = crate::db::Db::open(root.join("data")).unwrap();
        let mut settings = db.get_settings(false).unwrap();
        settings.ffmpeg = ffmpeg.to_string_lossy().to_string();
        settings.ffprobe = ffprobe.to_string_lossy().to_string();
        settings.export_dir = root.join("exports").to_string_lossy().to_string();
        db.save_settings(settings).unwrap();
        let ff = ffmpeg.to_string_lossy().to_string();
        let fp = ffprobe.to_string_lossy().to_string();
        let run_ff = |args: &[String]| {
            let out = std::process::Command::new(&ff).args(args).output().unwrap();
            assert!(
                out.status.success(),
                "ffmpeg fail: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            out.stdout
        };
        // PNG đỏ 40x40 (RGB full-range) cho case image.
        let red_png = db.asset("red.png").unwrap();
        run_ff(&[
            "-hide_banner".into(), "-y".into(), "-f".into(), "lavfi".into(), "-i".into(),
            "color=c=0xFF0000:s=40x40,format=rgba".into(), "-frames:v".into(), "1".into(),
            red_png.to_string_lossy().to_string(),
        ]);
        let raw_frame = |path: &Path| -> Vec<u8> {
            run_ff(&[
                "-hide_banner".into(), "-v".into(), "error".into(), "-i".into(),
                path.to_string_lossy().to_string(), "-frames:v".into(), "1".into(),
                "-f".into(), "rawvideo".into(), "-pix_fmt".into(), "yuv420p".into(), "-".into(),
            ])
        };
        let sample_yuv = |raw: &[u8], x: usize, y: usize| -> (u8, u8, u8) {
            let w = 320usize;
            let h = 180usize;
            (
                raw[y * w + x],
                raw[w * h + (y / 2) * (w / 2) + (x / 2)],
                raw[w * h + (w / 2) * (h / 2) + (y / 2) * (w / 2) + (x / 2)],
            )
        };
        let close = |a: (u8, u8, u8), b: (u8, u8, u8), tol: i32| -> bool {
            (a.0 as i32 - b.0 as i32).abs() <= tol
                && (a.1 as i32 - b.1 as i32).abs() <= tol
                && (a.2 as i32 - b.2 as i32).abs() <= tol
        };
        let kinds = [
            ("bt709", Some(("tv", "bt709", "bt709", "bt709"))),
            ("bt601", Some(("tv", "smpte170m", "smpte170m", "smpte170m"))),
            ("untagged", None),
        ];
        let cases = ["subtitle", "text", "image", "scale", "rotation"];
        for (kind, tags) in kinds {
            let file = format!("bars_{kind}.mp4");
            let src_path = db.asset(&file).unwrap();
            let mut args: Vec<String> = vec![
                "-hide_banner".into(), "-y".into(), "-f".into(), "lavfi".into(), "-i".into(),
                "smptebars=s=320x180:r=30:d=0.2".into(),
            ];
            if let Some((r, s, trc, p)) = tags {
                args.extend([
                    "-color_range".into(), r.into(), "-colorspace".into(), s.into(),
                    "-color_trc".into(), trc.into(), "-color_primaries".into(), p.into(),
                ]);
            } else {
                args.extend([
                    "-vf".into(),
                    "setparams=range=unknown:colorspace=unknown:color_primaries=unknown:color_trc=unknown".into(),
                ]);
            }
            args.extend([
                "-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(),
                "-qp".into(), "0".into(), "-pix_fmt".into(), "yuv420p".into(),
                src_path.to_string_lossy().to_string(),
            ]);
            run_ff(&args);
            let src_raw = raw_frame(&src_path);
            let matrix = match kind { "bt709" => "bt709", _ => "bt601" };
            let red_expected: (u8, u8, u8) = match matrix {
                "bt709" => (63, 102, 240),
                _ => (81, 90, 240),
            };
            for case in cases {
                let media = Media {
                    file: file.clone(),
                    name: file.clone(),
                    duration: 0.2,
                    width: 320.0,
                    height: 180.0,
                    fps: 30.0,
                    codec: "h264".into(),
                    has_audio: false,
                    thumbnail: String::new(),
                    waveform: Vec::new(),
                };
                let mut p = create_project(&format!("Legacy {kind} {case}"));
                p.media = Some(media);
                p.canvas = Canvas { width: 320.0, height: 180.0 };
                let mut video = Layer {
                    kind: "video".into(),
                    x: 0.0,
                    y: 0.0,
                    width: 320.0,
                    height: 180.0,
                    start: 0.0,
                    end: 0.2,
                    ..Default::default()
                };
                let mut extra: Option<Layer> = None;
                let mut segment: Option<Segment> = None;
                let mut o = ExportOptions::default();
                o.width = 320.0;
                o.height = 180.0;
                o.fps = "original".into();
                o.codec = "h264".into();
                o.quality = 0.0;
                o.preset = "ultrafast".into();
                o.hardware = false;
                o.subtitle_mode = "hard".into();
                o.fast_filter = false;
                o.components.original = false;
                o.components.glass = false;
                o.components.text = false;
                o.components.image = false;
                o.components.overlay = false;
                o.components.music = false;
                o.components.dubbing = false;
                match case {
                    "subtitle" => {
                        extra = Some(Layer {
                            kind: "subtitle".into(),
                            x: 20.0, y: 10.0, width: 160.0, height: 40.0,
                            font_size: 20.0, color: "#ffffff".into(),
                            background: "#ff0000".into(), background_opacity: 1.0,
                            start: 0.0, end: 0.2,
                            ..Default::default()
                        });
                        segment = Some(Segment {
                            subtitle: "TEST".into(),
                            ..Segment::new(0.0, 0.2, "TEST".into(), "vi".into())
                        });
                        o.components.subtitle = true;
                    }
                    "text" => {
                        extra = Some(Layer {
                            kind: "text".into(),
                            content: "X".into(),
                            x: 20.0, y: 10.0, width: 160.0, height: 40.0,
                            font_size: 24.0, color: "#ffffff".into(),
                            background: "#ff0000".into(), background_opacity: 1.0,
                            start: 0.0, end: 0.2,
                            ..Default::default()
                        });
                        o.components.text = true;
                    }
                    "image" => {
                        extra = Some(Layer {
                            kind: "image".into(),
                            asset: "red.png".into(),
                            x: 20.0, y: 10.0, width: 40.0, height: 40.0,
                            fit: "fill".into(),
                            start: 0.0, end: 0.2,
                            ..Default::default()
                        });
                        o.components.image = true;
                    }
                    "scale" => {
                        video.x = 80.0; video.y = 45.0;
                        video.width = 160.0; video.height = 90.0;
                        video.fit = "fill".into();
                    }
                    "rotation" => {
                        video.rotation = 180.0;
                    }
                    _ => {}
                }
                p.layers = vec![video];
                if let Some(e) = extra { p.layers.push(e); }
                if let Some(s) = segment { p.segments = vec![s]; }
                p.mix.mode = "original".into();
                let result = crate::export::ExportEngine::run(&db, &p, &o, "legacy-color-case").unwrap();
                let v: Value = serde_json::from_str(&result).unwrap();
                assert_eq!(v["metrics"]["filterPath"], "legacy", "{kind}/{case}");
                let out_path = v["savedTo"].as_str().filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| v["file"].as_str().and_then(|f| db.asset(f).ok()))
                    .expect("no output");
                let info = crate::process::probe(&db, &fp, &out_path).unwrap();
                let stream = info["streams"].as_array().and_then(|a| a.iter().find(|s| {
                    s.get("codec_type").and_then(Value::as_str) == Some("video")
                })).expect("no video stream");
                let tag = |k: &str| stream.get(k).and_then(Value::as_str).unwrap_or("");
                if let Some((r, s, trc, p)) = tags {
                    assert_eq!(tag("color_range"), r, "{kind}/{case} range");
                    assert_eq!(tag("color_space"), s, "{kind}/{case} space");
                    assert_eq!(tag("color_transfer"), trc, "{kind}/{case} transfer");
                    assert_eq!(tag("color_primaries"), p, "{kind}/{case} primaries");
                } else {
                    assert_eq!(tag("color_range"), "", "{kind}/{case} untagged range");
                    assert_eq!(tag("color_space"), "", "{kind}/{case} untagged space");
                    assert_eq!(tag("color_transfer"), "", "{kind}/{case} untagged transfer");
                    assert_eq!(tag("color_primaries"), "", "{kind}/{case} untagged primaries");
                }
                let out_raw = raw_frame(&out_path);
                let xs = [22usize, 68, 114, 160, 205, 251, 297];
                if case == "scale" {
                    for sx in xs {
                        let src_px = sample_yuv(&src_raw, sx, 90);
                        let ox = 80 + sx / 2;
                        let out_px = sample_yuv(&out_raw, ox, 90);
                        assert!(close(src_px, out_px, 10), "{kind}/scale x={sx} src={src_px:?} out={out_px:?}");
                    }
                    let corner = sample_yuv(&out_raw, 4, 4);
                    assert!(close(corner, (16, 128, 128), 4), "{kind}/scale bg={corner:?}");
                } else if case == "rotation" {
                    for sx in xs {
                        let src_px = sample_yuv(&src_raw, sx, 90);
                        let out_px = sample_yuv(&out_raw, 319 - sx, 179 - 90);
                        assert!(close(src_px, out_px, 14), "{kind}/rotation x={sx} src={src_px:?} out={out_px:?}");
                    }
                } else {
                    for sx in xs {
                        let src_px = sample_yuv(&src_raw, sx, 90);
                        let out_px = sample_yuv(&out_raw, sx, 90);
                        assert!(close(src_px, out_px, 5), "{kind}/{case} x={sx} src={src_px:?} out={out_px:?}");
                    }
                    if case == "subtitle" || case == "text" {
                        let px = sample_yuv(&out_raw, 25, 15);
                        assert!(close(px, red_expected, 8), "{kind}/{case} red bg={px:?} expected={red_expected:?}");
                    } else if case == "image" {
                        let px = sample_yuv(&out_raw, 40, 30);
                        assert!(close(px, red_expected, 8), "{kind}/image red={px:?} expected={red_expected:?}");
                    }
                }
            }
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn fast_filter_colored_subtitles_bt709_bt601_untagged() {
        let exe_ff = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let exe_fp = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
        let tools = crate::process::tools_root().join("ffmpeg");
        let ffmpeg = tools.join(exe_ff);
        let ffprobe = tools.join(exe_fp);
        if !ffmpeg.is_file() || !ffprobe.is_file() {
            eprintln!("SKIP fast_filter_colored_subtitles_bt709_bt601_untagged: thiếu FFmpeg");
            return;
        }
        let root = std::env::temp_dir().join(format!("qcut-fast-color-subs-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let db = crate::db::Db::open(root.join("data")).unwrap();
        let mut settings = db.get_settings(false).unwrap();
        settings.ffmpeg = ffmpeg.to_string_lossy().to_string();
        settings.ffprobe = ffprobe.to_string_lossy().to_string();
        settings.export_dir = root.join("exports").to_string_lossy().to_string();
        db.save_settings(settings).unwrap();
        let ff = ffmpeg.to_string_lossy().to_string();
        let fp = ffprobe.to_string_lossy().to_string();
        let run_ff = |args: &[String]| {
            let out = std::process::Command::new(&ff).args(args).output().unwrap();
            assert!(out.status.success(), "ffmpeg fail: {}", String::from_utf8_lossy(&out.stderr));
            out.stdout
        };
        let raw_frame = |path: &Path| -> Vec<u8> {
            run_ff(&[
                "-hide_banner".into(), "-v".into(), "error".into(), "-i".into(),
                path.to_string_lossy().to_string(), "-frames:v".into(), "1".into(),
                "-f".into(), "rawvideo".into(), "-pix_fmt".into(), "yuv420p".into(), "-".into(),
            ])
        };
        let sample = |raw: &[u8], x: usize, y: usize| -> (u8, u8, u8) {
            let w = 320usize;
            let h = 180usize;
            (
                raw[y * w + x],
                raw[w * h + (y / 2) * (w / 2) + (x / 2)],
                raw[w * h + (w / 2) * (h / 2) + (y / 2) * (w / 2) + (x / 2)],
            )
        };
        let close = |a: (u8, u8, u8), b: (u8, u8, u8), tol: i32| -> bool {
            (a.0 as i32 - b.0 as i32).abs() <= tol
                && (a.1 as i32 - b.1 as i32).abs() <= tol
                && (a.2 as i32 - b.2 as i32).abs() <= tol
        };
        let expected_yuv = |r: f64, g: f64, b: f64, matrix: &str| -> (u8, u8, u8) {
            let (kr, kb) = if matrix == "bt709" { (0.2126, 0.0722) } else { (0.299, 0.114) };
            let kg = 1.0 - kr - kb;
            let yp = kr * r + kg * g + kb * b;
            let cb = (b - yp) / (2.0 * (1.0 - kb));
            let cr = (r - yp) / (2.0 * (1.0 - kr));
            (
                (16.0 + 219.0 * yp).round().clamp(0.0, 255.0) as u8,
                (128.0 + 224.0 * cb).round().clamp(0.0, 255.0) as u8,
                (128.0 + 224.0 * cr).round().clamp(0.0, 255.0) as u8,
            )
        };
        let kinds = [
            ("bt709", Some(("tv", "bt709", "bt709", "bt709")), "bt709"),
            ("bt601", Some(("tv", "smpte170m", "smpte170m", "smpte170m")), "bt601"),
            ("untagged", None, "bt601"),
        ];
        for (kind, tags, matrix) in kinds {
            let file = format!("subs_bars_{kind}.mp4");
            let src_path = db.asset(&file).unwrap();
            let mut args: Vec<String> = vec![
                "-hide_banner".into(), "-y".into(), "-f".into(), "lavfi".into(), "-i".into(),
                "smptebars=s=320x180:r=30:d=0.2".into(),
            ];
            if let Some((r, s, trc, p)) = tags {
                args.extend([
                    "-color_range".into(), r.into(), "-colorspace".into(), s.into(),
                    "-color_trc".into(), trc.into(), "-color_primaries".into(), p.into(),
                ]);
            } else {
                args.extend([
                    "-vf".into(),
                    "setparams=range=unknown:colorspace=unknown:color_primaries=unknown:color_trc=unknown".into(),
                ]);
            }
            args.extend([
                "-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(),
                "-qp".into(), "0".into(), "-pix_fmt".into(), "yuv420p".into(),
                src_path.to_string_lossy().to_string(),
            ]);
            run_ff(&args);
            let src_raw = raw_frame(&src_path);
            let colors = [("red", "#ff0000", (1.0, 0.0, 0.0)), ("yellow", "#ffff00", (1.0, 1.0, 0.0))];
            for (cname, hex, rgb) in colors {
                let mut outputs: Vec<(bool, Vec<u8>)> = Vec::new();
                for fast in [false, true] {
                    let media = Media {
                        file: file.clone(), name: file.clone(), duration: 0.2,
                        width: 320.0, height: 180.0, fps: 30.0, codec: "h264".into(),
                        has_audio: false, thumbnail: String::new(), waveform: Vec::new(),
                    };
                    let mut p = create_project(&format!("Fast color {kind} {cname} {fast}"));
                    p.media = Some(media);
                    p.canvas = Canvas { width: 320.0, height: 180.0 };
                    p.layers = vec![
                        Layer {
                            kind: "video".into(), x: 0.0, y: 0.0, width: 320.0, height: 180.0,
                            start: 0.0, end: 0.2, ..Default::default()
                        },
                        Layer {
                            kind: "subtitle".into(), x: 20.0, y: 10.0, width: 160.0, height: 40.0,
                            font_size: 20.0, color: "#ffffff".into(),
                            background: hex.into(), background_opacity: 1.0,
                            start: 0.0, end: 0.2, ..Default::default()
                        },
                    ];
                    p.segments = vec![Segment {
                        subtitle: "TEST".into(),
                        ..Segment::new(0.0, 0.2, "TEST".into(), "vi".into())
                    }];
                    p.mix.mode = "original".into();
                    let mut o = ExportOptions::default();
                    o.width = 320.0; o.height = 180.0;
                    o.fps = "original".into(); o.codec = "h264".into();
                    o.quality = 0.0; o.preset = "ultrafast".into();
                    o.hardware = false; o.subtitle_mode = "hard".into();
                    o.fast_filter = fast;
                    o.components.original = false;
                    o.components.glass = false; o.components.text = false;
                    o.components.image = false; o.components.overlay = false;
                    o.components.music = false; o.components.dubbing = false;
                    o.components.subtitle = true;
                    let result = crate::export::ExportEngine::run(&db, &p, &o, "fast-color-sub").unwrap();
                    let v: Value = serde_json::from_str(&result).unwrap();
                    assert_eq!(v["metrics"]["filterPath"], if fast { "fast" } else { "legacy" }, "{kind}/{cname}");
                    let fb = v["metrics"]["fastFilterFallback"].as_str().unwrap_or("");
                    if fast {
                        assert_eq!(fb, "", "{kind}/{cname}/{fast}");
                    } else {
                        assert!(!fb.is_empty(), "{kind}/{cname}/{fast}: thiếu lý do legacy");
                    }
                    let out_path = v["savedTo"].as_str().filter(|s| !s.is_empty())
                        .map(PathBuf::from)
                        .or_else(|| v["file"].as_str().and_then(|f| db.asset(f).ok()))
                        .expect("no output");
                    let info = crate::process::probe(&db, &fp, &out_path).unwrap();
                    let stream = info["streams"].as_array().and_then(|a| a.iter().find(|s| {
                        s.get("codec_type").and_then(Value::as_str) == Some("video")
                    })).expect("no video stream");
                    let tag = |k: &str| stream.get(k).and_then(Value::as_str).unwrap_or("");
                    if let Some((r, s, trc, p)) = tags {
                        assert_eq!(tag("color_range"), r, "{kind}/{cname} range");
                        assert_eq!(tag("color_space"), s, "{kind}/{cname} space");
                        assert_eq!(tag("color_transfer"), trc, "{kind}/{cname} transfer");
                        assert_eq!(tag("color_primaries"), p, "{kind}/{cname} primaries");
                    } else {
                        assert_eq!(tag("color_range"), "", "{kind}/{cname} untagged range");
                        assert_eq!(tag("color_space"), "", "{kind}/{cname} untagged space");
                        assert_eq!(tag("color_transfer"), "", "{kind}/{cname} untagged transfer");
                        assert_eq!(tag("color_primaries"), "", "{kind}/{cname} untagged primaries");
                    }
                    let raw = raw_frame(&out_path);
                    // Ô phụ đề (nền đặc) đúng matrix/range nguồn.
                    let expected = expected_yuv(rgb.0, rgb.1, rgb.2, matrix);
                    let sub_px = sample(&raw, 25, 15);
                    assert!(close(sub_px, expected, 8), "{kind}/{cname}/{fast} sub={sub_px:?} expected={expected:?}");
                    // Các ô màu bar ngoài vùng phụ đề không bị lệch so với nguồn.
                    for sx in [22usize, 68, 114, 160, 205, 251, 297] {
                        let src_px = sample(&src_raw, sx, 90);
                        let out_px = sample(&raw, sx, 90);
                        assert!(close(src_px, out_px, 5), "{kind}/{cname}/{fast} bar x={sx} src={src_px:?} out={out_px:?}");
                    }
                    outputs.push((fast, raw));
                }
                // Fast và legacy phải cho cùng màu phụ đề (sai khác nhỏ do encode/order).
                let legacy_px = sample(&outputs[0].1, 25, 15);
                let fast_px = sample(&outputs[1].1, 25, 15);
                assert!(close(legacy_px, fast_px, 4), "{kind}/{cname} legacy={legacy_px:?} fast={fast_px:?}");
            }
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn fast_filter_defaults_off_and_env_override() {
        assert!(!ExportOptions::default().fast_filter);
        assert!(!fast_filter_requested_from(false, None));
        assert!(fast_filter_requested_from(true, None));
        assert!(fast_filter_requested_from(false, Some("1")));
        assert!(fast_filter_requested_from(false, Some(" true ")));
        assert!(!fast_filter_requested_from(true, Some("0")));
        assert!(!fast_filter_requested_from(true, Some("off")));
    }

    #[test]
    fn fast_filter_accepts_identity_video_and_optional_subtitle() {
        let f = fast_fixture();
        let probe = fast_probe();
        // Default/requested=false must fallback.
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), false).is_err());
        // Requested=true, valid identity + optional one hard subtitle.
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_ok());
        assert!(eval_fast(
            &f,
            &[&f.v, &f.s],
            1920.0,
            1080.0,
            30.0,
            8,
            "libx264",
            Ok(&probe),
            true
        )
        .is_ok());
        // Color metadata unspecified (missing keys) is accepted as verified unspecified.
        let mut unspec = fast_probe();
        for key in ["color_range", "color_space", "color_transfer", "color_primaries"] {
            unspec["streams"][0].as_object_mut().unwrap().remove(key);
        }
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&unspec), true).is_ok());
    }

    #[test]
    fn fast_filter_rejects_unsafe_probe_and_format_conditions() {
        let f = fast_fixture();
        let probe = fast_probe();
        // Probe failures.
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Err("ffprobe lỗi"), true).is_err());
        let mut no_streams = fast_probe();
        no_streams["streams"] = json!([]);
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&no_streams), true).is_err());
        let mut two_video = fast_probe();
        let second = two_video["streams"][0].clone();
        two_video["streams"].as_array_mut().unwrap().push(second);
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&two_video), true).is_err());
        // Size mismatch probe/output/canvas or source.
        let mut size_probe = fast_probe();
        size_probe["streams"][0]["width"] = json!(1280);
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&size_probe), true).is_err());
        assert!(eval_fast(&f, &[&f.v], 1280.0, 720.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        let mut canvas_bad = fast_fixture();
        canvas_bad.p.canvas.width = 1280.0;
        assert!(eval_fast(&canvas_bad, &[&canvas_bad.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        // SAR / DAR / rotation / VFR / FPS / pix_fmt / color metadata.
        let mut bad = fast_probe();
        bad["streams"][0]["sample_aspect_ratio"] = json!("4:3");
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        let mut bad = fast_probe();
        bad["streams"][0].as_object_mut().unwrap().remove("sample_aspect_ratio");
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        let mut bad = fast_probe();
        bad["streams"][0]["display_aspect_ratio"] = json!("4:3");
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        let mut bad = fast_probe();
        bad["streams"][0]["side_data_list"] = json!([{"rotation": -90}]);
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        let mut bad = fast_probe();
        bad["streams"][0]["tags"] = json!({"rotate": "180"});
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        let mut bad = fast_probe();
        bad["streams"][0]["avg_frame_rate"] = json!("2997/100");
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        let mut bad = fast_probe();
        bad["streams"][0].as_object_mut().unwrap().remove("avg_frame_rate");
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 25.0, 8, "libx264", Ok(&probe), true).is_err());
        let mut bad = fast_probe();
        bad["streams"][0]["pix_fmt"] = json!("yuv420p10le");
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        for (key, value) in [
            ("color_range", "pc"),
            ("color_space", "bt2020nc"),
            ("color_transfer", "smpte2084"),
            ("color_primaries", "bt2020"),
        ] {
            let mut bad = fast_probe();
            bad["streams"][0][key] = json!(value);
            assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&bad), true).is_err());
        }
    }

    #[test]
    fn fast_filter_rejects_unsafe_timeline_layers_and_encoder() {
        let f = fast_fixture();
        let probe = fast_probe();
        // EDL gap / not full source.
        let mut edl = fast_fixture();
        edl.p.video_clips = vec![
            VideoClip { id: "a".into(), source_start: 0.0, source_end: 10.0 },
            VideoClip { id: "b".into(), source_start: 12.0, source_end: 30.0 },
        ];
        assert!(eval_fast(&edl, &[&edl.v], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        // 10-bit / VAAPI.
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 10, "libx264", Ok(&probe), true).is_err());
        assert!(eval_fast(&f, &[&f.v], 1920.0, 1080.0, 30.0, 8, "h264_vaapi", Ok(&probe), true).is_err());
        // Transform/opacity/rotation/flip/timing.
        let bad_layers = vec![
            Layer { x: 1.0, ..f.v.clone() },
            Layer { y: 1.0, ..f.v.clone() },
            Layer { width: 1280.0, ..f.v.clone() },
            Layer { height: 720.0, ..f.v.clone() },
            Layer { scale: 0.5, ..f.v.clone() },
            Layer { rotation: 15.0, ..f.v.clone() },
            Layer { opacity: 0.5, ..f.v.clone() },
            Layer { flip_h: true, ..f.v.clone() },
            Layer { flip_v: true, ..f.v.clone() },
            Layer { start: 1.0, ..f.v.clone() },
            Layer { end: 29.0, ..f.v.clone() },
        ];
        for bad in &bad_layers {
            assert!(eval_fast(&f, &[bad], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        }
        // Extra / multiple layers.
        let glass = Layer { kind: "glass".into(), ..f.v.clone() };
        assert!(eval_fast(&f, &[&f.v, &glass], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        let text = Layer { kind: "text".into(), ..f.v.clone() };
        assert!(eval_fast(&f, &[&f.v, &text], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        let overlay = Layer { kind: "overlay".into(), ..f.v.clone() };
        assert!(eval_fast(&f, &[&f.v, &overlay], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        let v2 = f.v.clone();
        assert!(eval_fast(&f, &[&f.v, &v2], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        let s2 = f.s.clone();
        assert!(eval_fast(&f, &[&f.v, &f.s, &s2], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        // Subtitle mode not hard / components off.
        let mut soft = fast_fixture();
        soft.o.subtitle_mode = "soft".into();
        assert!(eval_fast(&soft, &[&soft.v, &soft.s], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
        let mut no_sub = fast_fixture();
        no_sub.o.components.subtitle = false;
        assert!(eval_fast(&no_sub, &[&no_sub.v, &no_sub.s], 1920.0, 1080.0, 30.0, 8, "libx264", Ok(&probe), true).is_err());
    }
}
