//! Benchmark tái lập cho export engine.
//!
//! Chạy thủ công: `qcut-studio --benchmark [report.json]`.
//! Mọi con số đều đo từ lần export thật qua `ExportEngine` + kết quả FFmpeg;
//! không có benchmark mô phỏng hay số liệu bịa. Có thể đổi kích thước/thời lượng
//! qua biến môi trường `QCUT_BENCH_WIDTH`, `QCUT_BENCH_HEIGHT`,
//! `QCUT_BENCH_FPS`, `QCUT_BENCH_SECONDS`.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::db::Db;
use crate::export::ExportEngine;
use crate::model::*;
use crate::process::{self, resolve_tools, RunOptions};

#[derive(Clone, Copy, Debug)]
pub struct BenchConfig {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub seconds: f64,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30.0,
            seconds: 2.5,
        }
    }
}

fn probe_duration(info: &Value) -> f64 {
    match info.get("format").and_then(|f| f.get("duration")) {
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn generate_source(
    db: &Db,
    ffmpeg: &str,
    ffprobe: &str,
    cfg: &BenchConfig,
) -> Result<Media, String> {
    let file = "bench-source.mp4".to_string();
    let path = db.asset(&file)?;
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-y".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!(
            "testsrc2=s={}x{}:r={}:d={}",
            cfg.width, cfg.height, cfg.fps, cfg.seconds
        ),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!(
            "sine=frequency=440:sample_rate=48000:duration={}",
            cfg.seconds
        ),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "ultrafast".into(),
        "-crf".into(),
        "28".into(),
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
        db,
        ffmpeg,
        &args,
        RunOptions {
            timeout: Some(Duration::from_secs(300)),
            ..Default::default()
        },
    )?;
    let info = process::probe(db, ffprobe, &path)?;
    let duration = probe_duration(&info);
    if !duration.is_finite() || duration <= 0.05 {
        return Err("Video nguồn benchmark không hợp lệ".into());
    }
    Ok(Media {
        file,
        name: "bench-source.mp4".into(),
        duration,
        width: cfg.width as f64,
        height: cfg.height as f64,
        fps: cfg.fps,
        codec: "h264".into(),
        has_audio: true,
        thumbnail: String::new(),
        waveform: Vec::new(),
    })
}

fn generate_music(db: &Db, ffmpeg: &str, seconds: f64) -> Result<String, String> {
    let file = "bench-music.wav".to_string();
    let path = db.asset(&file)?;
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-y".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("sine=frequency=220:sample_rate=48000:duration={}", seconds),
        "-c:a".into(),
        "pcm_s16le".into(),
        path.to_string_lossy().to_string(),
    ];
    process::run(
        db,
        ffmpeg,
        &args,
        RunOptions {
            timeout: Some(Duration::from_secs(60)),
            ..Default::default()
        },
    )?;
    Ok(file)
}

fn scenario_config(o: &ExportOptions) -> Value {
    json!({
        "codec": o.codec,
        "width": o.width,
        "height": o.height,
        "fps": o.fps,
        "quality": o.quality,
        "bitrate": o.bitrate,
        "preset": o.preset,
        "profile": o.profile,
        "gop": o.gop,
        "bframes": o.bframes,
        "threads": o.threads,
        "hardware": o.hardware,
        "hardwareEncoder": o.hardware_encoder,
        "subtitleMode": o.subtitle_mode,
        "fastFilter": o.fast_filter,
    })
}

fn run_scenario(
    db: &Db,
    name: &str,
    description: &str,
    p: &Project,
    options: &ExportOptions,
    job_id: &str,
    expect_smart: Option<bool>,
) -> Value {
    let started = Instant::now();
    let base = json!({
        "name": name,
        "description": description,
        "config": scenario_config(options),
    });
    match ExportEngine::run(db, p, options, job_id) {
        Ok(result) => {
            let wall_ms = started.elapsed().as_millis() as i64;
            let parsed: Value = serde_json::from_str(&result).unwrap_or(Value::Null);
            let metrics = parsed.get("metrics").cloned().unwrap_or(Value::Null);
            let smart = metrics.get("smartRender").and_then(Value::as_bool);
            if let Some(expected) = expect_smart {
                if smart != Some(expected) {
                    return json!({
                        "name": name, "description": description, "status": "error",
                        "wallMs": wall_ms,
                        "error": format!("smartRender mong đợi {} nhưng nhận {:?}", expected, smart),
                        "config": scenario_config(options),
                    });
                }
            }
            let output = parsed
                .get("savedTo")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    parsed
                        .get("file")
                        .and_then(Value::as_str)
                        .and_then(|f| db.asset(f).ok())
                });
            let output_bytes = output
                .as_ref()
                .and_then(|p| fs::metadata(p).ok())
                .map(|m| m.len())
                .unwrap_or(0);
            let mut out = base;
            if let Some(obj) = out.as_object_mut() {
                obj.insert("status".into(), json!("ok"));
                obj.insert("wallMs".into(), json!(wall_ms));
                obj.insert("outputBytes".into(), json!(output_bytes));
                obj.insert("metrics".into(), metrics);
            }
            out
        }
        Err(e) => {
            let wall_ms = started.elapsed().as_millis() as i64;
            let mut out = base;
            if let Some(obj) = out.as_object_mut() {
                obj.insert("status".into(), json!("error"));
                obj.insert("wallMs".into(), json!(wall_ms));
                obj.insert("error".into(), json!(e));
            }
            out
        }
    }
}

fn skipped_scenario(name: &str, description: &str, reason: &str, options: &ExportOptions) -> Value {
    json!({
        "name": name,
        "description": description,
        "status": "skipped",
        "reason": reason,
        "config": scenario_config(options),
    })
}

/// Chạy bộ benchmark trên `root` (thư mục tạm do caller tạo/xoá).
/// `smoke = true`: chỉ chạy 2 scenario nhẹ để self-test kiểm tra harness.
pub fn run_with(cfg: BenchConfig, smoke: bool, root: PathBuf) -> Result<Value, String> {
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let db = Db::open(root.clone())?;
    let mut settings = db.get_settings(false)?;
    settings.export_dir = root.join("exports").to_string_lossy().to_string();
    db.save_settings(settings)?;
    let settings = resolve_tools(db.get_settings(false)?, &root);
    let ffmpeg = settings.ffmpeg.clone();
    let ffprobe = settings.ffprobe.clone();
    if ffmpeg.trim().is_empty() {
        return Err("Thiếu FFmpeg để chạy benchmark".into());
    }
    let media = generate_source(&db, &ffmpeg, &ffprobe, &cfg)?;
    let duration = media.duration;
    let caps = crate::export::hardware::detect_cached(&ffmpeg);
    let w = cfg.width as f64;
    let h = cfg.height as f64;

    let video_layer = Layer {
        kind: "video".into(),
        name: "Video nguồn".into(),
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
        start: 0.0,
        end: duration,
        ..Default::default()
    };
    let subtitle_layer = Layer {
        kind: "subtitle".into(),
        name: "Phụ đề".into(),
        x: w * 0.07,
        y: h * 0.82,
        width: w * 0.86,
        height: 120.0,
        font_size: (w * 0.035).round().clamp(20.0, 110.0),
        start: 0.0,
        end: duration,
        ..Default::default()
    };

    let base_components = || ExportComponents {
        video: true,
        original: true,
        subtitle: false,
        glass: false,
        dubbing: false,
        text: false,
        image: false,
        music: false,
        overlay: false,
    };

    let mut p_smart = create_project("Benchmark smart");
    p_smart.media = Some(media.clone());
    p_smart.canvas = Canvas { width: w, height: h };
    p_smart.mix.mode = "original".into();
    p_smart.mix.original = 1.0;
    p_smart.layers = vec![video_layer.clone()];
    let mut o_smart = ExportOptions::default();
    o_smart.width = w;
    o_smart.height = h;
    o_smart.fps = "original".into();
    o_smart.codec = "h264".into();
    o_smart.quality = 23.0;
    o_smart.hardware = false;
    o_smart.components = base_components();

    let mut p_sub = create_project("Benchmark subtitle");
    p_sub.media = Some(media.clone());
    p_sub.canvas = Canvas { width: w, height: h };
    p_sub.mix.mode = "original".into();
    p_sub.layers = vec![video_layer.clone(), subtitle_layer];
    p_sub.segments = vec![Segment {
        translation: "QCut Studio benchmark subtitle".into(),
        subtitle: "QCut Studio benchmark subtitle".into(),
        ..Segment::new(0.0, duration, "Benchmark".into(), "vi".into())
    }];
    let mut o_sub = o_smart.clone();
    o_sub.components.subtitle = true;

    let mut scenarios: Vec<Value> = Vec::new();
    scenarios.push(run_scenario(
        &db,
        "smart_render_copy",
        "Video gốc identity, không phụ đề/overlay, audio gốc volume 1.0 → direct remux stream-copy cả video lẫn audio AAC",
        &p_smart,
        &o_smart,
        "bench-smart",
        Some(true),
    ));
    scenarios.push(run_scenario(
        &db,
        "h264_software_auto",
        "H.264 phần mềm + burn-in phụ đề + audio gốc, threads tự động theo CPU",
        &p_sub,
        &o_sub,
        "bench-h264-auto",
        Some(false),
    ));

    if !smoke {
        let mut o_gpu = o_sub.clone();
        o_gpu.gpu_compositor = true;
        scenarios.push(run_scenario(
            &db,
            "gpu_compositor_pipeline",
            "GPU compositor wgpu/WGSL trong đường export thật (decode → bounded queue → wgpu → encode), tự fallback filter CPU nếu không đủ điều kiện",
            &p_sub,
            &o_gpu,
            "bench-gpu-pipeline",
            Some(false),
        ));

        let hw_gpu = crate::export::hardware::available_hardware_encoders(&caps, "h264")
            .into_iter()
            .next()
            .cloned();
        let mut o_gpu_hw = o_gpu.clone();
        o_gpu_hw.hardware = true;
        if let Some(hw) = hw_gpu {
            o_gpu_hw.hardware_encoder = hw.name.clone();
            scenarios.push(run_scenario(
                &db,
                "gpu_compositor_hardware_optional",
                "GPU compositor wgpu + encoder phần cứng H.264 đã probe (decode phần cứng ưu tiên NVENC→CUDA), tự fallback filter CPU nếu lỗi",
                &p_sub,
                &o_gpu_hw,
                "bench-gpu-hw",
                Some(false),
            ));
        } else {
            scenarios.push(skipped_scenario(
                "gpu_compositor_hardware_optional",
                "GPU compositor + encoder phần cứng",
                "Không có encoder phần cứng H.264 khả dụng trên máy này (probe thất bại hoặc FFmpeg không hỗ trợ)",
                &o_gpu_hw,
            ));
        }

        let mut o_limited = o_sub.clone();
        o_limited.threads = 2.0;
        scenarios.push(run_scenario(
            &db,
            "h264_threads2_limited",
            "Cùng cấu hình nhưng giới hạn 2 luồng (mô phỏng baseline hardcode cũ)",
            &p_sub,
            &o_limited,
            "bench-h264-t2",
            Some(false),
        ));

        let mut o_fast = o_sub.clone();
        o_fast.preset = "veryfast".into();
        scenarios.push(run_scenario(
            &db,
            "h264_veryfast",
            "H.264 phần mềm preset veryfast (cùng CRF 23, threads tự động)",
            &p_sub,
            &o_fast,
            "bench-h264-fast",
            Some(false),
        ));

        let mut o_h265 = o_sub.clone();
        o_h265.codec = "h265".into();
        o_h265.quality = 26.0;
        if caps.software_encoders.iter().any(|n| n == "libx265") {
            scenarios.push(run_scenario(
                &db,
                "h265_software_auto",
                "H.265 phần mềm + burn-in phụ đề + audio gốc, threads tự động",
                &p_sub,
                &o_h265,
                "bench-h265-auto",
                Some(false),
            ));
        } else {
            scenarios.push(skipped_scenario(
                "h265_software_auto",
                "H.265 phần mềm",
                "Bản FFmpeg không có libx265",
                &o_h265,
            ));
        }

        // Video stream-copy + trộn audio gốc + nhạc nền (hybrid audio/video).
        if let Ok(music_file) = generate_music(&db, &ffmpeg, duration) {
            let mut p_mix = p_smart.clone();
            p_mix.name = "Benchmark audio mix".into();
            p_mix.music = vec![Music {
                name: "Bench music".into(),
                asset: music_file,
                start: 0.0,
                end: duration,
                volume: 0.25,
                fade_in: 0.1,
                fade_out: 0.1,
                r#loop: true,
                duck: false,
                muted: false,
                ..Default::default()
            }];
            let mut o_mix = o_smart.clone();
            o_mix.components.music = true;
            scenarios.push(run_scenario(
                &db,
                "smart_copy_with_audio_mix",
                "Stream-copy video gốc + trộn audio gốc và nhạc nền (không re-encode video)",
                &p_mix,
                &o_mix,
                "bench-smart-audio",
                Some(true),
            ));
            let mut o_gpu_mix = o_mix.clone();
            o_gpu_mix.gpu_compositor = true;
            scenarios.push(run_scenario(
                &db,
                "gpu_compositor_audio_mix",
                "GPU compositor wgpu + trộn audio gốc và nhạc nền (loop/fade/ducking) bằng filter_complex",
                &p_mix,
                &o_gpu_mix,
                "bench-gpu-audio-mix",
                Some(false),
            ));
        }

        // Hardware decode (ưu tiên phần cứng nếu probe thành công; encoder phần cứng nếu có).
        let mut o_hwdec = o_sub.clone();
        o_hwdec.hardware = true;
        o_hwdec.hardware_encoder = "auto".into();
        scenarios.push(run_scenario(
            &db,
            "h264_hw_decode_optional",
            "Bật ưu tiên phần cứng: probe -hwaccel trên media nguồn; dùng encoder phần cứng đã probe nếu có, nếu không tự fallback CPU",
            &p_sub,
            &o_hwdec,
            "bench-h264-hwdec",
            Some(false),
        ));

        // Hardware encode chỉ chạy khi probe thật tìm thấy encoder khả dụng.
        let hw = crate::export::hardware::available_hardware_encoders(&caps, "h264")
            .into_iter()
            .next()
            .cloned();
        let mut o_hw = o_sub.clone();
        o_hw.hardware = true;
        if let Some(hw) = hw {
            o_hw.hardware_encoder = hw.name.clone();
            scenarios.push(run_scenario(
                &db,
                "h264_hardware_optional",
                "H.264 encoder phần cứng đã probe thành công (fallback CPU nếu lỗi lúc chạy)",
                &p_sub,
                &o_hw,
                "bench-h264-hw",
                Some(false),
            ));
        } else {
            scenarios.push(skipped_scenario(
                "h264_hardware_optional",
                "H.264 encoder phần cứng",
                "Không có encoder phần cứng H.264 khả dụng trên máy này (probe thất bại hoặc FFmpeg không hỗ trợ)",
                &o_hw,
            ));
        }
    }

    let failed = scenarios
        .iter()
        .any(|s| s.get("status").and_then(Value::as_str) == Some("error"));
    let hw_list: Vec<Value> = caps
        .encoders
        .iter()
        .filter(|e| e.available)
        .map(|e| json!({"name": e.name, "codec": e.codec, "vendor": e.vendor}))
        .collect();
    let gpu_compositor = crate::export::gpu_compositor::smoke_json();
    let gpu_ok = gpu_compositor
        .get("ok")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(json!({
        "ok": !failed && gpu_ok,
        "gpuCompositor": gpu_compositor,
        "platform": crate::update::current_platform(),
        "version": crate::update::APP_VERSION,
        "generatedAt": now_iso(),
        "config": {
            "width": cfg.width,
            "height": cfg.height,
            "fps": cfg.fps,
            "seconds": cfg.seconds,
            "sourceDuration": duration,
        },
        "hardware": {
            "note": caps.note,
            "hwaccels": caps.hwaccels,
            "availableHardwareEncoders": hw_list,
            "softwareEncoders": caps.software_encoders,
        },
        "notes": [
            "Mọi số đo lấy từ export thật qua ExportEngine/FFmpeg trên máy chạy benchmark.",
            "h264_threads2_limited là cấu hình giới hạn luồng trên cùng engine hiện tại (mô phỏng baseline hardcode cũ), không phải binary phiên bản cũ.",
            "hardware scenario chỉ chạy khi probe encoder thật thành công; nếu không sẽ ghi skipped, không bịa số.",
            "Không đo CPU/GPU/RAM/VRAM ở harness này; chỉ đo thời gian, fps, frame, encoder/decoder, kích thước file."
        ],
        "scenarios": scenarios,
    }))
}

fn config_from_env() -> BenchConfig {
    let mut cfg = BenchConfig::default();
    if let Ok(v) = std::env::var("QCUT_BENCH_WIDTH") {
        if let Ok(n) = v.trim().parse::<u32>() {
            if (160..=7680).contains(&n) {
                cfg.width = n;
            }
        }
    }
    if let Ok(v) = std::env::var("QCUT_BENCH_HEIGHT") {
        if let Ok(n) = v.trim().parse::<u32>() {
            if (120..=4320).contains(&n) {
                cfg.height = n;
            }
        }
    }
    if let Ok(v) = std::env::var("QCUT_BENCH_FPS") {
        if let Ok(n) = v.trim().parse::<f64>() {
            if n.is_finite() && (10.0..=120.0).contains(&n) {
                cfg.fps = n;
            }
        }
    }
    if let Ok(v) = std::env::var("QCUT_BENCH_SECONDS") {
        if let Ok(n) = v.trim().parse::<f64>() {
            if n.is_finite() && (0.5..=60.0).contains(&n) {
                cfg.seconds = n;
            }
        }
    }
    cfg
}

/// Entry point CLI `qcut-studio --benchmark [report.json]`.
pub fn run(report_path: Option<&str>) -> i32 {
    let cfg = config_from_env();
    let root = std::env::temp_dir().join(format!("qcut-bench-{}", new_id()));
    let result = run_with(cfg, false, root.clone());
    let _ = fs::remove_dir_all(&root);
    match result {
        Ok(report) => {
            let text = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into());
            println!("{text}");
            if let Some(path) = report_path {
                if let Some(parent) = std::path::Path::new(path).parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Err(e) = fs::write(path, format!("{text}\n")) {
                    eprintln!("Không ghi được báo cáo benchmark: {e}");
                    return 1;
                }
            }
            if report.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("Benchmark lỗi: {e}");
            1
        }
    }
}

/// Phiên bản nhẹ dùng trong self-test CI để xác nhận harness chạy thật.
pub fn smoke() -> Result<String, String> {
    let root = std::env::temp_dir().join(format!("qcut-bench-smoke-{}", new_id()));
    let cfg = BenchConfig {
        width: 640,
        height: 360,
        fps: 25.0,
        seconds: 0.8,
    };
    let result = run_with(cfg, true, root.clone());
    let _ = fs::remove_dir_all(&root);
    let report = result?;
    let ok = report.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let scenarios = report
        .get("scenarios")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let names: Vec<String> = scenarios
        .iter()
        .map(|s| {
            format!(
                "{}={}",
                s.get("name").and_then(Value::as_str).unwrap_or("?"),
                s.get("status").and_then(Value::as_str).unwrap_or("?")
            )
        })
        .collect();
    if !ok {
        return Err(format!("Benchmark smoke có scenario lỗi: {}", names.join(", ")));
    }
    Ok(format!("smoke OK: {}", names.join(", ")))
}
