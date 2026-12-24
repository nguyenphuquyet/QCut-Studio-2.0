//! Headless functional self-test used by CI/CD on Windows, Linux and macOS.
//!
//! Runs the real pipelines of the app against the bundled tools (no GUI, no
//! display server required) and writes a JSON report:
//!
//! ```text
//! qcut-studio --self-test [report.json]
//! ```
//!
//! Exit code is 0 only when every check passes. CI runs it on the staged
//! package before artifacts are uploaded, so a broken build is never published.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::db::Db;
use crate::model::*;
use crate::process::{self, resolve_tools, RunOptions};
use crate::{ocr, render, tts};

fn probe(db: &Db, ffprobe: &str, path: &Path) -> Result<Value, String> {
    process::probe(db, ffprobe, path)
}

fn stream_count(info: &Value, codec_type: &str) -> usize {
    info.get("streams")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|s| s.get("codec_type").and_then(Value::as_str) == Some(codec_type))
                .count()
        })
        .unwrap_or(0)
}

fn probe_duration(info: &Value) -> f64 {
    info.get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| d.as_f64()))
        .unwrap_or(0.0)
}

fn record(
    checks: &mut Vec<Value>,
    name: &str,
    started: Instant,
    result: Result<String, String>,
) -> bool {
    let elapsed = started.elapsed().as_millis() as u64;
    match result {
        Ok(message) => {
            eprintln!("[ok]   {name} ({elapsed} ms) {message}");
            checks.push(json!({
                "name": name,
                "ok": true,
                "ms": elapsed,
                "message": message,
            }));
            true
        }
        Err(error) => {
            eprintln!("[FAIL] {name} ({elapsed} ms) {error}");
            checks.push(json!({
                "name": name,
                "ok": false,
                "ms": elapsed,
                "message": error,
            }));
            false
        }
    }
}

/// Runs every headless check and returns the process exit code (0 = pass).
pub fn run(report_path: Option<&str>) -> i32 {
    let root = std::env::temp_dir().join(format!("qcut-selftest-{}", new_id()));
    if let Err(e) = fs::create_dir_all(&root) {
        eprintln!("Không tạo được thư mục self-test: {e}");
        return 1;
    }
    let started = Instant::now();
    eprintln!("QCut Studio self-test · root={}", root.display());

    let mut checks: Vec<Value> = Vec::new();
    let all_ok = run_checks(&root, &mut checks);

    let report = json!({
        "ok": all_ok,
        "platform": crate::update::current_platform(),
        "version": crate::update::APP_VERSION,
        "ms": started.elapsed().as_millis() as u64,
        "checks": checks,
    });
    let text = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into());
    println!("{text}");
    if let Some(path) = report_path {
        if let Some(parent) = Path::new(path).parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(e) = fs::write(path, format!("{text}\n")) {
            eprintln!("Không ghi được báo cáo self-test: {e}");
        }
    }
    let _ = fs::remove_dir_all(&root);
    if all_ok {
        0
    } else {
        1
    }
}

fn run_checks(root: &Path, checks: &mut Vec<Value>) -> bool {
    let db = match Db::open(root.to_path_buf()) {
        Ok(db) => db,
        Err(e) => {
            record(checks, "database_open", Instant::now(), Err(e));
            return false;
        }
    };
    let mut ok = true;

    // ---- 1. Database + project lifecycle ----
    let t = Instant::now();
    let mut project_id = String::new();
    ok &= record(
        checks,
        "database_project_lifecycle",
        t,
        (|| -> Result<String, String> {
            let p = db.insert_project("Self-test project")?;
            project_id = p.id.clone();
            let mut next = p.clone();
            next.segments = vec![
                Segment::new(0.0, 1.0, "你好，世界".into(), "zh".into()),
                Segment::new(1.0, 2.0, "第二句".into(), "zh".into()),
            ];
            let saved = db.save_project(next, None)?;
            let loaded = db.get_project(&saved.id)?;
            if loaded.segments.len() != 2 {
                return Err("Đọc lại project không giữ đủ segment".into());
            }
            let dup = db.duplicate_project(&saved.id)?;
            db.delete_project(&dup.id)?;
            if db.list_projects()?.is_empty() {
                return Err("Danh sách project trống sau khi lưu".into());
            }
            let mut settings = db.get_settings(false)?;
            settings.api_key = Some("selftest-key".into());
            settings.export_dir = db.root.join("exports").to_string_lossy().to_string();
            db.save_settings(settings)?;
            let secret = db.get_settings(true)?;
            if secret.api_key.as_deref() != Some("selftest-key") {
                return Err("Mã hóa/lưu API key thất bại".into());
            }
            Ok("project, settings và API key hoạt động".into())
        })(),
    );

    // ---- 2. SRT export (original / translated fallback / bilingual) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "srt_export",
        t,
        (|| -> Result<String, String> {
            let mut p = db.get_project(&project_id)?;
            let translated = srt(&p, "translated");
            if !translated.contains("你好，世界") {
                return Err("SRT đã dịch bị trống khi chưa có bản dịch".into());
            }
            if !translated.contains("00:00:00,000 --> 00:00:01,000") {
                return Err("SRT thiếu timestamp".into());
            }
            p.segments[0].translation = "Xin chào, thế giới".into();
            p.segments[0].subtitle = "Xin chào, thế giới".into();
            let text = srt(&p, "translated");
            if !text.contains("Xin chào, thế giới") {
                return Err("SRT đã dịch không dùng bản dịch".into());
            }
            let bilingual = srt(&p, "bilingual");
            if !bilingual.contains("你好，世界") || !bilingual.contains("Xin chào, thế giới") {
                return Err("SRT song ngữ thiếu một trong hai ngôn ngữ".into());
            }
            Ok(format!(
                "{} cue, {} ký tự",
                text.matches(" --> ").count(),
                text.chars().count()
            ))
        })(),
    );

    // ---- 3. Tool resolution (bundled FFmpeg / Piper / voice) ----
    let t = Instant::now();
    let mut settings = Settings::default();
    ok &= record(
        checks,
        "tools_resolved",
        t,
        (|| -> Result<String, String> {
            settings = resolve_tools(db.get_settings(false)?, &db.root);
            for (label, value) in [
                ("piper", settings.piper.as_str()),
                ("ffmpeg", settings.ffmpeg.as_str()),
                ("ffprobe", settings.ffprobe.as_str()),
            ] {
                if value.trim().is_empty() || !Path::new(value).is_file() {
                    return Err(format!("Không tìm thấy {label}: {value}"));
                }
            }
            if !Path::new(&settings.piper_model).is_file()
                || !Path::new(&format!("{}.json", settings.piper_model)).is_file()
            {
                return Err("Không tìm thấy model Piper + .onnx.json".into());
            }
            Ok(format!(
                "piper={} · voice={}",
                process::basename(&settings.piper),
                process::basename(&settings.piper_model)
            ))
        })(),
    );

    // ---- 4. FFmpeg encode + FFprobe ----
    let t = Instant::now();
    let mut media_file = String::new();
    let mut media_duration = 0.0;
    ok &= record(
        checks,
        "ffmpeg_encode_probe",
        t,
        (|| -> Result<String, String> {
            if settings.ffmpeg.is_empty() {
                return Err("Thiếu FFmpeg".into());
            }
            media_file = "selftest-src.mp4".to_string();
            let path = db.asset(&media_file)?;
            let args = vec![
                "-hide_banner".into(),
                "-y".into(),
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                "color=c=0x1e3a8a:s=640x360:r=25:d=1".into(),
                "-f".into(),
                "lavfi".into(),
                "-i".into(),
                "sine=frequency=440:sample_rate=48000:duration=1".into(),
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "ultrafast".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "128k".into(),
                "-shortest".into(),
                path.to_string_lossy().to_string(),
            ];
            process::run(
                &db,
                &settings.ffmpeg,
                &args,
                RunOptions {
                    timeout: Some(Duration::from_secs(180)),
                    ..Default::default()
                },
            )?;
            let info = probe(&db, &settings.ffprobe, &path)?;
            let duration = probe_duration(&info);
            media_duration = duration;
            if stream_count(&info, "video") == 0 || stream_count(&info, "audio") == 0 {
                return Err("Video test thiếu stream video/audio".into());
            }
            if !(0.5..=1.6).contains(&duration) {
                return Err(format!("Thời lượng video test không hợp lệ: {duration:.2}s"));
            }
            Ok(format!("MP4 {:.2}s, video+audio OK", duration))
        })(),
    );

    // ---- 5. Piper TTS (real synthesis with bundled voice) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "piper_tts",
        t,
        (|| -> Result<String, String> {
            let mut segment = Segment::new(
                0.0,
                3.0,
                "Xin chào, đây là bài kiểm tra giọng nói.".into(),
                "vi".into(),
            );
            segment.translation = segment.original.clone();
            let (file, duration) = tts::synthesize_piper(&db, &segment, "selftest-tts")?;
            let path = db.asset(&file)?;
            let size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
            if size < 1000 {
                return Err(format!("WAV Piper quá nhỏ: {size} byte"));
            }
            if !duration.is_finite() || duration <= 0.1 {
                return Err(format!("Thời lượng TTS không hợp lệ: {duration:.2}s"));
            }
            Ok(format!("Piper WAV {size} byte · {duration:.2}s"))
        })(),
    );

    // ---- 6. Bundled Python + faster-whisper + worker protocol ----
    let t = Instant::now();
    ok &= record(
        checks,
        "python_whisper",
        t,
        (|| -> Result<String, String> {
            if !process::whisper_env_ready(&db.root) {
                return Err("Môi trường Python/faster-whisper chưa sẵn sàng".into());
            }
            let python = process::whisper_python_exe(&db.root);
            if !python.is_file() {
                return Err(format!("Thiếu Python runtime: {}", python.display()));
            }
            let out = process::run_plain(
                &python.to_string_lossy(),
                &[
                    "-c".into(),
                    "import faster_whisper, ctranslate2; print(faster_whisper.__version__, ctranslate2.__version__)".into(),
                ],
                None,
                Some(Duration::from_secs(300)),
            )?;
            let worker = process::whisper_worker_script();
            if !worker.is_file() {
                return Err(format!("Thiếu worker: {}", worker.display()));
            }
            let output = process::hidden_command(&python.to_string_lossy())
                .arg(&worker)
                .output()
                .map_err(|e| e.to_string())?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            if !stdout.contains("\"t\":\"err\"") {
                return Err(format!(
                    "Worker Whisper không trả JSON hợp lệ: {}",
                    stdout.trim()
                ));
            }
            Ok(format!(
                "faster-whisper/ctranslate2 {} · worker protocol OK",
                out.trim()
            ))
        })(),
    );

    // ---- 7. ONNX Runtime + RapidOCR models + real OCR pipeline ----
    let t = Instant::now();
    ok &= record(
        checks,
        "ocr_pipeline",
        t,
        (|| -> Result<String, String> {
            let status = ocr::runtime_status()?;
            let models = process::tools_root().join("models").join("rapidocr");
            for name in [
                "ch_PP-OCRv5_mobile_det.onnx",
                "ch_PP-OCRv5_rec_mobile_infer.onnx",
                "en_PP-OCRv5_rec_mobile_infer.onnx",
                "latin_PP-OCRv5_rec_mobile_infer.onnx",
                "korean_PP-OCRv5_rec_mobile_infer.onnx",
                "ppocrv5_dict.txt",
                "ppocrv5_en_dict.txt",
                "ppocrv5_latin_dict.txt",
                "ppocrv5_korean_dict.txt",
            ] {
                if !models.join(name).is_file() {
                    return Err(format!("Thiếu model RapidOCR: {name}"));
                }
            }
            if media_file.is_empty() {
                return Err("Chưa có video test cho OCR".into());
            }
            let input = db.asset(&media_file)?;
            let mut events = 0usize;
            ocr::recognize(
                &input,
                &settings.ffmpeg,
                &models,
                "vi",
                "cpu",
                2.0,
                0.6,
                media_duration.max(0.5),
                &OcrRegion::default(),
                0.0,
                640.0,
                360.0,
                &db,
                "selftest-ocr",
                &mut |_| events += 1,
            )?;
            Ok(format!("{status} · {events} sự kiện OCR"))
        })(),
    );

    // ---- 8. Full export render (subtitle burn-in + audio) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "render_export",
        t,
        (|| -> Result<String, String> {
            if media_file.is_empty() {
                return Err("Chưa có video test cho export".into());
            }
            let mut p = db.get_project(&project_id)?;
            p.name = "Self-test export".into();
            p.media = Some(Media {
                file: media_file.clone(),
                name: "selftest-src.mp4".into(),
                duration: media_duration.max(0.5),
                width: 640.0,
                height: 360.0,
                fps: 25.0,
                codec: "h264".into(),
                has_audio: true,
                thumbnail: String::new(),
                waveform: Vec::new(),
            });
            p.canvas = Canvas {
                width: 640.0,
                height: 360.0,
            };
            p.mix.mode = "original".into();
            p.segments = vec![Segment {
                translation: "Xin chào từ QCut Studio".into(),
                subtitle: "Xin chào từ QCut Studio".into(),
                ..Segment::new(0.1, 0.9, "你好".into(), "zh".into())
            }];
            p.layers = vec![Layer {
                kind: "subtitle".into(),
                name: "Phụ đề".into(),
                x: 20.0,
                y: 240.0,
                width: 600.0,
                height: 100.0,
                font_size: 30.0,
                start: 0.0,
                end: media_duration.max(0.5),
                ..Default::default()
            }];
            let saved = db.save_project(p, None)?;

            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "25".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.hardware = false;
            options.subtitle_mode = "hard".into();
            options.components.dubbing = false;
            options.components.music = false;
            options.components.glass = false;
            options.components.text = false;
            options.components.image = false;
            options.components.overlay = false;

            let result =
                crate::export::ExportEngine::run(&db, &saved, &options, "selftest-export")?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "Kết quả export thiếu metrics".to_string())?;
            if metrics.get("smartRender").and_then(Value::as_bool) != Some(false) {
                return Err("Export có phụ đề không được phép Smart Render stream-copy".into());
            }
            if metrics.get("encoder").and_then(Value::as_str) != Some("libx264") {
                return Err(format!(
                    "hardware=false nhưng encoder thực tế không phải libx264: {:?}",
                    metrics.get("encoder")
                ));
            }
            if metrics.get("encoderHardware").and_then(Value::as_bool) != Some(false) {
                return Err("hardware=false nhưng metrics báo encoder phần cứng".into());
            }
            if !metrics
                .get("resources")
                .map(|r| r.is_object())
                .unwrap_or(false)
            {
                return Err("metrics thiếu đối tượng resources".into());
            }
            let saved_to = value
                .get("savedTo")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let file = value
                .get("file")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let output = if !saved_to.is_empty() {
                PathBuf::from(&saved_to)
            } else {
                db.asset(&file)?
            };
            if !output.is_file() {
                return Err(format!("Không thấy video xuất: {}", output.display()));
            }
            let size = fs::metadata(&output).map_err(|e| e.to_string())?.len();
            if size < 10_000 {
                return Err(format!("Video xuất quá nhỏ: {size} byte"));
            }
            let info = probe(&db, &settings.ffprobe, &output)?;
            if stream_count(&info, "video") == 0 || stream_count(&info, "audio") == 0 {
                return Err("Video xuất thiếu stream video/audio".into());
            }
            let elapsed = metrics
                .get("elapsedMs")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            Ok(format!(
                "Xuất MP4 {size} byte · {:.2}s · cpu libx264 · {} ms",
                probe_duration(&info),
                elapsed
            ))
        })(),
    );

    // ---- 8b. Hardware capability probe (real FFmpeg probes, never fake) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "export_hardware_probe",
        t,
        (|| -> Result<String, String> {
            if settings.ffmpeg.is_empty() {
                return Err("Thiếu FFmpeg".into());
            }
            let caps = crate::export::hardware::detect_cached(&settings.ffmpeg);
            if !caps.probed {
                return Err(format!("Không probe được năng lực phần cứng: {}", caps.note));
            }
            if !caps.software_encoders.iter().any(|n| n == "libx264") {
                return Err("Bản FFmpeg thiếu libx264".into());
            }
            let cpu = crate::export::hardware::select_encoder(&caps, "h264", false, "auto", 8);
            if cpu.hardware || cpu.encoder != "libx264" {
                return Err("Chọn encoder khi tắt phần cứng không trả về libx264".into());
            }
            let listed = caps
                .hwaccels
                .first()
                .cloned()
                .unwrap_or_else(|| "không có".into());
            let hw: Vec<String> = caps
                .encoders
                .iter()
                .filter(|e| e.available)
                .map(|e| e.name.clone())
                .collect();
            Ok(format!(
                "hwaccels=[{}] · encoder khả dụng=[{}] · {}",
                listed,
                hw.join(", "),
                caps.note
            ))
        })(),
    );

    // ---- 8c. Smart Render stream-copy (no re-encode) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "smart_render_copy",
        t,
        (|| -> Result<String, String> {
            let base = db.get_project(&project_id)?;
            let mut p = base.clone();
            p.name = "Self-test smart render".into();
            p.layers = vec![Layer {
                kind: "video".into(),
                name: "Video nguồn".into(),
                x: 0.0,
                y: 0.0,
                width: 640.0,
                height: 360.0,
                start: 0.0,
                end: media_duration.max(0.5),
                ..Default::default()
            }];
            p.mix.mode = "original".into();
            p.mix.original = 1.0;
            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "original".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.hardware = false;
            options.components.video = true;
            options.components.original = true;
            options.components.subtitle = false;
            options.components.glass = false;
            options.components.dubbing = false;
            options.components.text = false;
            options.components.image = false;
            options.components.music = false;
            options.components.overlay = false;
            let saved = db.save_project(p, None)?;
            let result =
                crate::export::ExportEngine::run(&db, &saved, &options, "selftest-smart")?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "Smart Render result thiếu metrics".to_string())?;
            if metrics.get("smartRender").and_then(Value::as_bool) != Some(true) {
                return Err(format!(
                    "Không kích hoạt được Smart Render stream-copy: {}",
                    metrics
                        .get("smartRenderReason")
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                ));
            }
            if metrics.get("encoder").and_then(Value::as_str) != Some("copy") {
                return Err("Smart Render không dùng encoder copy".into());
            }
            if metrics.get("directRemux").and_then(Value::as_bool) != Some(true)
                || metrics.get("audioMode").and_then(Value::as_str) != Some("copy")
            {
                return Err(format!(
                    "Direct remux audio AAC không bật: audioMode={:?} directRemux={:?}",
                    metrics.get("audioMode"),
                    metrics.get("directRemux")
                ));
            }
            let path = value
                .get("savedTo")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    value
                        .get("file")
                        .and_then(Value::as_str)
                        .and_then(|f| db.asset(f).ok())
                })
                .ok_or_else(|| "Không xác định được file Smart Render".to_string())?;
            if !path.is_file() {
                return Err(format!("Không thấy file Smart Render: {}", path.display()));
            }
            let info = probe(&db, &settings.ffprobe, &path)?;
            if stream_count(&info, "video") == 0 || stream_count(&info, "audio") == 0 {
                return Err("File Smart Render thiếu stream video/audio".into());
            }
            Ok(format!(
                "direct remux video+audio copy OK · {:.2}s · {}",
                probe_duration(&info),
                metrics
                    .get("smartRenderReason")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            ))
        })(),
    );

    // ---- 8d. Hardware encode if an actual probed encoder exists (skip otherwise) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "hardware_export_optional",
        t,
        (|| -> Result<String, String> {
            let caps = crate::export::hardware::detect_cached(&settings.ffmpeg);
            let Some(hw) = crate::export::hardware::available_hardware_encoders(&caps, "h264")
                .into_iter()
                .next()
                .cloned()
            else {
                return Ok(
                    "Không có encoder phần cứng khả dụng trên máy này — bỏ qua (không tính fail)"
                        .into(),
                );
            };
            let saved = db.get_project(&project_id)?;
            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "25".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.hardware = true;
            options.hardware_encoder = hw.name.clone();
            options.components.dubbing = false;
            options.components.music = false;
            options.components.glass = false;
            options.components.text = false;
            options.components.image = false;
            options.components.overlay = false;
            let result = crate::export::ExportEngine::run(
                &db,
                &saved,
                &options,
                "selftest-hardware",
            )?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "Hardware export result thiếu metrics".to_string())?;
            let used = metrics
                .get("encoder")
                .and_then(Value::as_str)
                .unwrap_or("");
            let is_hw = metrics
                .get("encoderHardware")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !is_hw || used != hw.name {
                return Err(format!(
                    "Đã probe {} khả dụng nhưng export dùng {} (hardware={})",
                    hw.name, used, is_hw
                ));
            }
            Ok(format!(
                "Hardware encode OK: {} · {} ms",
                used,
                metrics
                    .get("elapsedMs")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
            ))
        })(),
    );

    // ---- 8d2. Forced fallback to CPU when requested hardware encoder is missing ----
    let t = Instant::now();
    ok &= record(
        checks,
        "export_fallback_reason",
        t,
        (|| -> Result<String, String> {
            let saved = db.get_project(&project_id)?;
            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "25".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.hardware = true;
            options.hardware_encoder = "encoder_khong_ton_tai".into();
            options.components.dubbing = false;
            options.components.music = false;
            options.components.glass = false;
            options.components.text = false;
            options.components.image = false;
            options.components.overlay = false;
            let caps = crate::export::hardware::detect_cached(&settings.ffmpeg);
            let h264_hw = crate::export::hardware::available_hardware_encoders(&caps, "h264")
                .into_iter()
                .next()
                .cloned();
            let result = crate::export::ExportEngine::run(
                &db,
                &saved,
                &options,
                "selftest-fallback",
            )?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "Fallback export result thiếu metrics".to_string())?;
            let enc = metrics
                .get("encoder")
                .and_then(Value::as_str)
                .unwrap_or("");
            let is_hw = metrics
                .get("encoderHardware")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let reason = metrics
                .get("fallbackReason")
                .and_then(Value::as_str)
                .unwrap_or("");
            // Encoder ưu tiên không tồn tại → phải fallback sang encoder phần cứng
            // khả dụng kế tiếp (nếu có, vd VideoToolbox trên macOS arm64) hoặc CPU libx264.
            let valid = match &h264_hw {
                Some(hw) => (is_hw && enc == hw.name) || (!is_hw && enc == "libx264"),
                None => !is_hw && enc == "libx264",
            };
            if !valid || reason.is_empty() {
                return Err(format!(
                    "Fallback không đúng: encoder={} hardware={} reason={:?} hw_kha_dung={:?}",
                    enc,
                    is_hw,
                    reason,
                    h264_hw.as_ref().map(|h| h.name.as_str())
                ));
            }
            Ok(format!(
                "Fallback OK (encoder={} hardware={}) · lý do: {}",
                enc, is_hw, reason
            ))
        })(),
    );

    // ---- 8d3. Benchmark harness smoke (real tiny export scenarios) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "export_benchmark_smoke",
        t,
        (|| -> Result<String, String> { crate::export::benchmark::smoke() })(),
    );

    // ---- 8e. Timeline video clip edit (split/delete EDL) renders correctly ----
    let t = Instant::now();
    ok &= record(
        checks,
        "timeline_video_clip_export",
        t,
        (|| -> Result<String, String> {
            let mut p = db.get_project(&project_id)?;
            let d = media_duration.max(0.5);
            let fps = 25.0f64;
            let a = ((d * 0.35 * fps).round() / fps).clamp(0.05, d - 0.1);
            let mut b = ((d * 0.55 * fps).round() / fps).clamp(a + 0.05, d - 0.05);
            if b >= d - 1.0 / fps {
                b = (d - 2.0 / fps).max(a + 1.0 / fps);
            }
            let expected = a + (d - b);
            p.name = "Self-test timeline clips".into();
            p.video_clips = vec![
                VideoClip {
                    id: new_id(),
                    source_start: 0.0,
                    source_end: a,
                },
                VideoClip {
                    id: new_id(),
                    source_start: b,
                    source_end: d,
                },
            ];
            if let Some(l) = p.layers.iter_mut().find(|l| l.kind == "video") {
                l.end = l.end.max(expected + 0.5);
            }
            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "original".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.preset = "veryfast".into();
            options.hardware = false;
            options.components.video = true;
            options.components.original = true;
            options.components.subtitle = false;
            options.components.glass = false;
            options.components.dubbing = false;
            options.components.text = false;
            options.components.image = false;
            options.components.music = false;
            options.components.overlay = false;
            let result =
                crate::export::ExportEngine::run(&db, &p, &options, "selftest-clips")?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "Clip export result thiếu metrics".to_string())?;
            if metrics.get("smartRender").and_then(Value::as_bool) != Some(false) {
                return Err("Video đã cắt/xoá đoạn không được phép stream-copy".into());
            }
            let path = value
                .get("savedTo")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    value
                        .get("file")
                        .and_then(Value::as_str)
                        .and_then(|f| db.asset(f).ok())
                })
                .ok_or_else(|| "Không xác định được file clip export".to_string())?;
            if !path.is_file() {
                return Err(format!("Không thấy file clip export: {}", path.display()));
            }
            let info = probe(&db, &settings.ffprobe, &path)?;
            if stream_count(&info, "video") == 0 || stream_count(&info, "audio") == 0 {
                return Err("File clip export thiếu stream video/audio".into());
            }
            let got = probe_duration(&info);
            if (got - expected).abs() > 0.2 {
                return Err(format!(
                    "Thời lượng timeline sau khi cắt không đúng: {got:.2}s (mong đợi {expected:.2}s)"
                ));
            }
            Ok(format!(
                "2 clip (0→{:.2}s, {:.2}→{:.2}s) → {:.2}s · video+audio OK",
                a, b, d, got
            ))
        })(),
    );

    // ---- 8f. AV1 / H.265 10-bit optional (chỉ chạy khi FFmpeg probe được) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "export_av1_10bit_optional",
        t,
        (|| -> Result<String, String> {
            let caps = crate::export::hardware::detect_cached(&settings.ffmpeg);
            let base = db.get_project(&project_id)?;
            let mut notes: Vec<String> = Vec::new();
            let base_options = || {
                let mut options = ExportOptions::default();
                options.width = 640.0;
                options.height = 360.0;
                options.fps = "25".into();
                options.quality = 30.0;
                options.hardware = false;
                options.components.subtitle = false;
                options.components.glass = false;
                options.components.dubbing = false;
                options.components.text = false;
                options.components.image = false;
                options.components.music = false;
                options.components.overlay = false;
                options
            };
            if caps.h265_10bit {
                let saved = base.clone();
                let mut options = base_options();
                options.codec = "h265".into();
                options.bit_depth = 10.0;
                options.preset = "ultrafast".into();
                let result = crate::export::ExportEngine::run(
                    &db,
                    &saved,
                    &options,
                    "selftest-10bit",
                )?;
                let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
                if value.get("bitDepth").and_then(Value::as_u64) != Some(10) {
                    return Err("Kết quả 10-bit thiếu bitDepth=10".into());
                }
                let path = value
                    .get("savedTo")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| {
                        value
                            .get("file")
                            .and_then(Value::as_str)
                            .and_then(|f| db.asset(f).ok())
                    })
                    .ok_or_else(|| "Không xác định được file 10-bit".to_string())?;
                let info = probe(&db, &settings.ffprobe, &path)?;
                let pix = info
                    .get("streams")
                    .and_then(Value::as_array)
                    .and_then(|arr| {
                        arr.iter().find(|s| {
                            s.get("codec_type").and_then(Value::as_str) == Some("video")
                        })
                    })
                    .and_then(|s| s.get("pix_fmt"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !pix.contains("10") {
                    return Err(format!("File 10-bit có pix_fmt không đúng: {pix}"));
                }
                notes.push(format!("H.265 10-bit OK ({pix})"));
            } else {
                notes.push("H.265 10-bit: FFmpeg/libx265 không hỗ trợ — bỏ qua".into());
            }
            if !caps.av1_encoder.is_empty() {
                let saved = base.clone();
                let mut options = base_options();
                options.codec = "av1".into();
                options.quality = 35.0;
                let result =
                    crate::export::ExportEngine::run(&db, &saved, &options, "selftest-av1")?;
                let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
                let path = value
                    .get("savedTo")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| {
                        value
                            .get("file")
                            .and_then(Value::as_str)
                            .and_then(|f| db.asset(f).ok())
                    })
                    .ok_or_else(|| "Không xác định được file AV1".to_string())?;
                let info = probe(&db, &settings.ffprobe, &path)?;
                let codec_name = info
                    .get("streams")
                    .and_then(Value::as_array)
                    .and_then(|arr| {
                        arr.iter().find(|s| {
                            s.get("codec_type").and_then(Value::as_str) == Some("video")
                        })
                    })
                    .and_then(|s| s.get("codec_name"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if codec_name != "av1" {
                    return Err(format!("File AV1 có codec_name không đúng: {codec_name}"));
                }
                notes.push(format!("AV1 OK ({})", caps.av1_encoder));
            } else {
                notes.push("AV1: không có encoder khả dụng — bỏ qua".into());
            }
            Ok(notes.join(" · "))
        })(),
    );

    // ---- 8g. GPU compositor (wgpu + WGSL) parity vs CPU if adapter exists ----
    let t = Instant::now();
    ok &= record(
        checks,
        "gpu_compositor_parity",
        t,
        (|| -> Result<String, String> { crate::export::gpu_compositor::selftest_smoke() })(),
    );

    // ---- 8h. GPU compositor pipeline end-to-end (wgpu decode→compose→encode) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "gpu_compositor_pipeline",
        t,
        (|| -> Result<String, String> {
            let mut p = db.get_project(&project_id)?;
            p.name = "Self-test gpu pipeline".into();
            p.video_clips.clear();
            let d = p
                .media
                .as_ref()
                .map(|m| m.duration)
                .unwrap_or(1.0)
                .max(0.5);
            // Dựng lại đúng 1 lớp video gốc + 1 lớp phụ đề (điều kiện GPU pipeline v1).
            p.layers.retain(|l| l.kind == "subtitle");
            p.layers.insert(
                0,
                Layer {
                    kind: "video".into(),
                    name: "Video nguồn".into(),
                    x: 0.0,
                    y: 0.0,
                    width: 640.0,
                    height: 360.0,
                    start: 0.0,
                    end: d,
                    ..Default::default()
                },
            );
            if let Some(sub) = p.layers.iter_mut().find(|l| l.kind == "subtitle") {
                sub.start = 0.0;
                sub.end = d;
                sub.hidden = false;
            }
            if p.segments.is_empty() {
                p.segments = vec![Segment {
                    translation: "GPU pipeline test".into(),
                    subtitle: "GPU pipeline test".into(),
                    ..Segment::new(0.0, d, "GPU".into(), "vi".into())
                }];
            }
            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "original".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.preset = "ultrafast".into();
            options.hardware = false;
            options.subtitle_mode = "hard".into();
            options.gpu_compositor = true;
            options.components.subtitle = true;
            options.components.dubbing = false;
            options.components.music = false;
            options.components.glass = false;
            options.components.text = false;
            options.components.image = false;
            options.components.overlay = false;
            let result = crate::export::ExportEngine::run(
                &db,
                &p,
                &options,
                "selftest-gpu-pipeline",
            )?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "GPU pipeline result thiếu metrics".to_string())?;
            let compositor = metrics
                .get("compositor")
                .and_then(Value::as_str)
                .unwrap_or("");
            let path = value
                .get("savedTo")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    value
                        .get("file")
                        .and_then(Value::as_str)
                        .and_then(|f| db.asset(f).ok())
                });
            if compositor == "wgpu" {
                let path = path.ok_or_else(|| "Không xác định được file GPU pipeline".to_string())?;
                if !path.is_file() {
                    return Err(format!("Không thấy file GPU pipeline: {}", path.display()));
                }
                let info = probe(&db, &settings.ffprobe, &path)?;
                if stream_count(&info, "video") == 0 || stream_count(&info, "audio") == 0 {
                    return Err("File GPU pipeline thiếu stream video/audio".into());
                }
                let got = probe_duration(&info);
                let expected = d.max(0.5);
                if (got - expected).abs() > 0.3 {
                    return Err(format!(
                        "Thời lượng GPU pipeline không đúng: {got:.2}s (mong đợi {expected:.2}s)"
                    ));
                }
                let adapter = metrics
                    .get("gpuAdapter")
                    .and_then(|a| a.get("adapter"))
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                Ok(format!(
                    "GPU pipeline wgpu OK: adapter={adapter} · {got:.2}s · video+audio"
                ))
            } else {
                let reason = metrics
                    .get("gpuCompositorFallback")
                    .and_then(Value::as_str)
                    .unwrap_or("không rõ");
                Ok(format!(
                    "GPU pipeline không đủ điều kiện — đã fallback CPU: {reason}"
                ))
            }
        })(),
    );

    // ---- 8i. GPU compositor pipeline với timeline đã cắt (EDL nhiều clip) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "gpu_compositor_timeline_clips",
        t,
        (|| -> Result<String, String> {
            let mut p = db.get_project(&project_id)?;
            p.name = "Self-test gpu timeline clips".into();
            let d = p
                .media
                .as_ref()
                .map(|m| m.duration)
                .unwrap_or(1.0)
                .max(0.5);
            let fps = 25.0f64;
            let a = ((d * 0.35 * fps).round() / fps).clamp(0.05, d - 0.1);
            let mut b = ((d * 0.55 * fps).round() / fps).clamp(a + 0.05, d - 0.05);
            if b >= d - 1.0 / fps {
                b = (d - 2.0 / fps).max(a + 1.0 / fps);
            }
            let expected = a + (d - b);
            p.video_clips = vec![
                VideoClip {
                    id: new_id(),
                    source_start: 0.0,
                    source_end: a,
                },
                VideoClip {
                    id: new_id(),
                    source_start: b,
                    source_end: d,
                },
            ];
            p.layers.retain(|l| l.kind == "subtitle");
            p.layers.insert(
                0,
                Layer {
                    kind: "video".into(),
                    name: "Video nguồn".into(),
                    x: 0.0,
                    y: 0.0,
                    width: 640.0,
                    height: 360.0,
                    start: 0.0,
                    end: d,
                    ..Default::default()
                },
            );
            if let Some(sub) = p.layers.iter_mut().find(|l| l.kind == "subtitle") {
                sub.start = 0.0;
                sub.end = d;
                sub.hidden = false;
            }
            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "original".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.preset = "ultrafast".into();
            options.hardware = false;
            options.subtitle_mode = "hard".into();
            options.gpu_compositor = true;
            options.components.subtitle = true;
            options.components.dubbing = false;
            options.components.music = false;
            options.components.glass = false;
            options.components.text = false;
            options.components.image = false;
            options.components.overlay = false;
            let result = crate::export::ExportEngine::run(
                &db,
                &p,
                &options,
                "selftest-gpu-clips",
            )?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "GPU pipeline clip result thiếu metrics".to_string())?;
            let compositor = metrics
                .get("compositor")
                .and_then(Value::as_str)
                .unwrap_or("");
            if compositor != "wgpu" {
                let reason = metrics
                    .get("gpuCompositorFallback")
                    .and_then(Value::as_str)
                    .unwrap_or("không rõ");
                return Ok(format!("GPU pipeline không khả dụng — fallback CPU: {reason}"));
            }
            let path = value
                .get("savedTo")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    value
                        .get("file")
                        .and_then(Value::as_str)
                        .and_then(|f| db.asset(f).ok())
                })
                .ok_or_else(|| "Không xác định được file GPU clip export".to_string())?;
            let info = probe(&db, &settings.ffprobe, &path)?;
            if stream_count(&info, "video") == 0 || stream_count(&info, "audio") == 0 {
                return Err("File GPU clip export thiếu stream video/audio".into());
            }
            let got = probe_duration(&info);
            if (got - expected).abs() > 0.3 {
                return Err(format!(
                    "Thời lượng GPU clip export không đúng: {got:.2}s (mong đợi {expected:.2}s)"
                ));
            }
            Ok(format!(
                "GPU pipeline wgpu + timeline cắt OK: {expected:.2}s · video+audio"
            ))
        })(),
    );

    // ---- 8j. GPU compositor pipeline + encoder phần cứng (optional) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "gpu_compositor_hardware_optional",
        t,
        (|| -> Result<String, String> {
            let caps = crate::export::hardware::detect_cached(&settings.ffmpeg);
            let hw = crate::export::hardware::available_hardware_encoders(&caps, "h264")
                .into_iter()
                .next()
                .cloned();
            let Some(hw) = hw else {
                return Ok(
                    "Không có encoder phần cứng H.264 khả dụng trên máy này — bỏ qua".into(),
                );
            };
            match crate::export::gpu_compositor::GpuCompositor::new() {
                Ok(_) => {}
                Err(e) if e.starts_with("NO_ADAPTER:") => {
                    return Ok(format!("Không có adapter GPU cho wgpu — bỏ qua ({e})"));
                }
                Err(e) => return Err(e),
            }
            let mut p = db.get_project(&project_id)?;
            p.name = "Self-test gpu hardware".into();
            p.video_clips.clear();
            let d = p
                .media
                .as_ref()
                .map(|m| m.duration)
                .unwrap_or(1.0)
                .max(0.5);
            p.layers.retain(|l| l.kind == "subtitle");
            p.layers.insert(
                0,
                Layer {
                    kind: "video".into(),
                    name: "Video nguồn".into(),
                    x: 0.0,
                    y: 0.0,
                    width: 640.0,
                    height: 360.0,
                    start: 0.0,
                    end: d,
                    ..Default::default()
                },
            );
            if let Some(sub) = p.layers.iter_mut().find(|l| l.kind == "subtitle") {
                sub.start = 0.0;
                sub.end = d;
                sub.hidden = false;
            }
            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "original".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.preset = "ultrafast".into();
            options.hardware = true;
            options.hardware_encoder = hw.name.clone();
            options.subtitle_mode = "hard".into();
            options.gpu_compositor = true;
            options.components.subtitle = true;
            options.components.dubbing = false;
            options.components.music = false;
            options.components.glass = false;
            options.components.text = false;
            options.components.image = false;
            options.components.overlay = false;
            let result = crate::export::ExportEngine::run(
                &db,
                &p,
                &options,
                "selftest-gpu-hw",
            )?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "GPU hardware result thiếu metrics".to_string())?;
            let compositor = metrics
                .get("compositor")
                .and_then(Value::as_str)
                .unwrap_or("");
            if compositor != "wgpu" {
                let reason = metrics
                    .get("gpuCompositorFallback")
                    .and_then(Value::as_str)
                    .unwrap_or("không rõ");
                return Err(format!(
                    "GPU compositor + hw encoder ({}) đã probe được nhưng bị fallback: {reason}",
                    hw.name
                ));
            }
            let used = metrics
                .get("encoder")
                .and_then(Value::as_str)
                .unwrap_or("");
            let is_hw = metrics
                .get("encoderHardware")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !is_hw || used != hw.name {
                return Err(format!(
                    "GPU pipeline dùng encoder {used} (hardware={is_hw}), mong đợi {}",
                    hw.name
                ));
            }
            let path = value
                .get("savedTo")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    value
                        .get("file")
                        .and_then(Value::as_str)
                        .and_then(|f| db.asset(f).ok())
                })
                .ok_or_else(|| "Không xác định được file GPU hardware export".to_string())?;
            let info = probe(&db, &settings.ffprobe, &path)?;
            if stream_count(&info, "video") == 0 || stream_count(&info, "audio") == 0 {
                return Err("File GPU hardware export thiếu stream video/audio".into());
            }
            let got = probe_duration(&info);
            let expected = d.max(0.5);
            if (got - expected).abs() > 0.3 {
                return Err(format!(
                    "Thời lượng GPU hardware export không đúng: {got:.2}s (mong đợi {expected:.2}s)"
                ));
            }
            let dec = metrics
                .get("decoder")
                .and_then(Value::as_str)
                .unwrap_or("software");
            Ok(format!(
                "GPU pipeline + hw encode OK: compositor=wgpu · encoder={used} · decoder={dec} · {got:.2}s video+audio"
            ))
        })(),
    );

    // ---- 8k. GPU compositor pipeline + audio mix (lồng tiếng voiceover + nhạc nền) ----
    let t = Instant::now();
    ok &= record(
        checks,
        "gpu_compositor_audio_mix",
        t,
        (|| -> Result<String, String> {
            let mut p = db.get_project(&project_id)?;
            p.name = "Self-test gpu audio mix".into();
            p.video_clips.clear();
            let d = p
                .media
                .as_ref()
                .map(|m| m.duration)
                .unwrap_or(1.0)
                .max(0.5);
            p.layers = vec![Layer {
                kind: "video".into(),
                name: "Video nguồn".into(),
                x: 0.0,
                y: 0.0,
                width: 640.0,
                height: 360.0,
                start: 0.0,
                end: d,
                ..Default::default()
            }];
            let mut seg = Segment::new(0.0, d, "GPU audio".into(), "vi".into());
            seg.translation = "Hi".into();
            let (file, dur) =
                crate::tts::synthesize_piper(&db, &seg, "selftest-gpu-audio-tts")?;
            seg.audio = file;
            seg.audio_duration = dur;
            seg.audio_fingerprint = crate::model::tts_fingerprint(&seg);
            p.segments = vec![seg];
            p.mix.mode = "voiceover".into();
            p.features.dubbing = true;
            p.features.music = true;
            p.music = vec![Music {
                asset: media_file.clone(),
                start: 0.0,
                end: d,
                volume: 0.2,
                fade_in: 0.05,
                fade_out: 0.05,
                r#loop: true,
                duck: true,
                duck_to: 0.4,
                muted: false,
                ..Default::default()
            }];
            let mut options = ExportOptions::default();
            options.width = 640.0;
            options.height = 360.0;
            options.fps = "original".into();
            options.codec = "h264".into();
            options.quality = 30.0;
            options.preset = "ultrafast".into();
            options.hardware = false;
            options.gpu_compositor = true;
            options.components.subtitle = false;
            options.components.dubbing = true;
            options.components.music = true;
            options.components.glass = false;
            options.components.text = false;
            options.components.image = false;
            options.components.overlay = false;
            let result = crate::export::ExportEngine::run(
                &db,
                &p,
                &options,
                "selftest-gpu-audio",
            )?;
            let value: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
            let metrics = value
                .get("metrics")
                .ok_or_else(|| "GPU audio mix result thiếu metrics".to_string())?;
            let compositor = metrics
                .get("compositor")
                .and_then(Value::as_str)
                .unwrap_or("");
            if compositor != "wgpu" {
                let reason = metrics
                    .get("gpuCompositorFallback")
                    .and_then(Value::as_str)
                    .unwrap_or("không rõ");
                return Ok(format!("GPU pipeline không khả dụng — fallback CPU: {reason}"));
            }
            if metrics.get("audioMode").and_then(Value::as_str) != Some("encode") {
                return Err("GPU audio mix thiếu audioMode=encode".into());
            }
            let path = value
                .get("savedTo")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    value
                        .get("file")
                        .and_then(Value::as_str)
                        .and_then(|f| db.asset(f).ok())
                })
                .ok_or_else(|| "Không xác định được file GPU audio mix".to_string())?;
            let info = probe(&db, &settings.ffprobe, &path)?;
            if stream_count(&info, "video") == 0 || stream_count(&info, "audio") == 0 {
                return Err("File GPU audio mix thiếu stream video/audio".into());
            }
            let got = probe_duration(&info);
            let expected = d.max(0.5);
            if (got - expected).abs() > 0.3 {
                return Err(format!(
                    "Thời lượng GPU audio mix không đúng: {got:.2}s (mong đợi {expected:.2}s)"
                ));
            }
            Ok(format!(
                "GPU pipeline + voiceover ducking + nhạc nền OK: {got:.2}s video+audio"
            ))
        })(),
    );

    // ---- 9. SVG overlay/subtitle rasterization ----
    let t = Instant::now();
    ok &= record(
        checks,
        "svg_rasterization",
        t,
        (|| -> Result<String, String> {
            let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"320\" height=\"180\"><rect width=\"320\" height=\"180\" fill=\"#0f172a\"/><text x=\"20\" y=\"100\" font-size=\"36\" fill=\"#ffffff\">QCut Studio</text></svg>";
            let raster = render::svg_to_raster(svg, 320, 180)?;
            if raster.rgba_premul.len() != 320 * 180 * 4 {
                return Err("Kích thước raster SVG không hợp lệ".into());
            }
            if !raster.rgba_premul.iter().any(|v| *v > 0) {
                return Err("Raster SVG trống".into());
            }
            Ok("SVG → RGBA OK".into())
        })(),
    );

    ok
}