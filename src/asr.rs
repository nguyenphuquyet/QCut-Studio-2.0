use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::raw::c_int;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
};
use whisper_rs::whisper_rs_sys::{
    whisper_vad_context, whisper_vad_default_context_params, whisper_vad_default_params,
    whisper_vad_free, whisper_vad_free_segments, whisper_vad_init_from_file_with_params,
    whisper_vad_segments, whisper_vad_segments_from_probs, whisper_vad_segments_get_segment_t0,
    whisper_vad_segments_get_segment_t1, whisper_vad_segments_n_segments,
};

use crate::db::Db;
use crate::process::{hidden_command, PipeProcess};

const SAMPLE_RATE: usize = 16_000;
const WINDOW_SAMPLES: usize = SAMPLE_RATE * 30;

// ---------------------------------------------------------------------------------------------
// Whisper chạy trong TIẾN TRÌNH CON (`qcut --whisper-child ...`).
// whisper.cpp / ggml gọi abort() hoặc crash native khi gặp lỗi; nếu chạy trong chính app thì cả app
// chết mà không có log. Ở đây tiến trình con chết -> app chính vẫn sống, hiện lỗi + mã thoát + đường
// dẫn log (asr-trace.log, whisper-native.log, whisper-child-stderr.log, crash.log trong thư mục dữ liệu).
// ---------------------------------------------------------------------------------------------

/// Breadcrumb log: dòng cuối cho biết whisper.cpp chết ở bước nào.
fn trace(root: &Path, msg: &str) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("asr-trace.log"))
    {
        let _ = writeln!(f, "{} {}", secs, msg);
    }
}

#[cfg(target_arch = "x86_64")]
fn cpu_features() -> String {
    format!(
        "avx={} avx2={} fma={} f16c={} bmi2={} avx512f={}",
        is_x86_feature_detected!("avx"),
        is_x86_feature_detected!("avx2"),
        is_x86_feature_detected!("fma"),
        is_x86_feature_detected!("f16c"),
        is_x86_feature_detected!("bmi2"),
        is_x86_feature_detected!("avx512f"),
    )
}
#[cfg(not(target_arch = "x86_64"))]
fn cpu_features() -> String {
    "n/a".into()
}

static NATIVE_LOG: OnceLock<Mutex<File>> = OnceLock::new();

unsafe extern "C" fn native_log_cb(
    _level: whisper_rs::whisper_rs_sys::ggml_log_level,
    text: *const c_char,
    _user: *mut c_void,
) {
    if text.is_null() {
        return;
    }
    let s = CStr::from_ptr(text).to_string_lossy();
    if let Some(m) = NATIVE_LOG.get() {
        if let Ok(mut f) = m.lock() {
            let _ = f.write_all(s.as_bytes());
        }
    }
}

/// Đưa toàn bộ log của whisper.cpp + ggml vào `whisper-native.log` (GUI app không có stderr).
fn install_native_log(root: &Path) {
    if let Ok(f) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(root.join("whisper-native.log"))
    {
        let _ = NATIVE_LOG.set(Mutex::new(f));
        unsafe {
            whisper_rs::whisper_rs_sys::whisper_log_set(Some(native_log_cb), std::ptr::null_mut());
        }
    }
}

/// Refuse to hand a truncated / wrong file to whisper.cpp (it aborts the process on bad models).
fn validate_model(path: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("Không đọc được model Whisper {}: {}", path.display(), e))?;
    let mut magic = [0u8; 4];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|e| format!("Không đọc được model Whisper {}: {}", path.display(), e))?;
    if &magic != b"lmgg" && &magic != b"GGUF" {
        return Err(format!(
            "File model Whisper hỏng hoặc không phải ggml: {}. Xóa rồi tải lại model.",
            path.display()
        ));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if let Some(def) = crate::model::WHISPER_MODELS
        .iter()
        .find(|m| name == format!("ggml-{}.bin", m.id))
    {
        let min = (def.bytes as f64 * 0.97) as u64;
        if meta.len() < min {
            return Err(format!(
                "Model Whisper {} tải chưa đủ ({} / {} byte). Xóa rồi tải lại model.",
                def.label,
                meta.len(),
                def.bytes
            ));
        }
    }
    Ok(())
}

pub enum AsrEvent {
    Language(String),
    Progress {
        /// Overall child progress in 0..100 (includes VAD, model load and ASR phases).
        percent: f64,
        /// "vad", "load" or "asr".
        phase: String,
        /// 1-based current ASR window index (0 for non-window phases).
        window: usize,
        /// Total ASR windows (0 for non-window phases).
        windows: usize,
        /// Progress within the current phase/window in 0..100.
        window_percent: f64,
    },
    Segment {
        start: f64,
        end: f64,
        text: String,
        language: String,
    },
}

type VadProgressCallback = unsafe extern "C" fn(c_int, *mut c_void);

unsafe extern "C" {
    // Patched into vendored whisper.cpp (include/whisper.h + src/whisper.cpp).
    // Bindings in src/bindings.rs may be generated from an older header, so
    // declare it manually here.
    fn whisper_vad_detect_speech_with_progress(
        vctx: *mut whisper_vad_context,
        samples: *const f32,
        n_samples: c_int,
        progress_callback: Option<VadProgressCallback>,
        progress_callback_user_data: *mut c_void,
    ) -> bool;
}

/// Decode audio to 16 kHz mono float samples through FFmpeg.
fn decode_audio(input: &Path, ffmpeg: &str, db: &Arc<Db>, job_id: &str) -> Result<Vec<f32>, String> {
    let args: Vec<String> = vec![
        "-v".into(),
        "error".into(),
        "-nostdin".into(),
        "-i".into(),
        input.to_string_lossy().to_string(),
        "-vn".into(),
        "-ac".into(),
        "1".into(),
        "-ar".into(),
        "16000".into(),
        "-f".into(),
        "f32le".into(),
        "pipe:1".into(),
    ];
    let mut proc = PipeProcess::spawn(Some(db), ffmpeg, &args, Some(job_id), None, None)?;
    let mut samples: Vec<f32> = Vec::new();
    let mut carry: Vec<u8> = Vec::new();
    loop {
        while let Some(chunk) = proc.try_receive() {
            push_f32le(&chunk, &mut samples, &mut carry);
        }
        if let Err(e) = proc.guard() {
            proc.finish_ignoring_status(&mut |_| {});
            return Err(e);
        }
        match proc.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if let Some(chunk) = proc.receive(Duration::from_millis(40)) {
                    push_f32le(&chunk, &mut samples, &mut carry);
                }
            }
            Err(e) => {
                proc.kill();
                proc.finish_ignoring_status(&mut |_| {});
                return Err(e);
            }
        }
    }
    let result = proc.finish(&mut |chunk| {
        push_f32le(chunk, &mut samples, &mut carry);
    });
    result?;
    Ok(samples)
}

fn push_f32le(chunk: &[u8], samples: &mut Vec<f32>, carry: &mut Vec<u8>) {
    carry.extend_from_slice(chunk);
    let complete = carry.len() / 4 * 4;
    if complete > 0 {
        samples.reserve(complete / 4);
        for raw in carry[..complete].chunks_exact(4) {
            samples.push(f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]));
        }
        carry.drain(..complete);
    }
}

struct VadCtxGuard(*mut whisper_vad_context);
impl Drop for VadCtxGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { whisper_vad_free(self.0) };
        }
    }
}

struct VadSegmentsGuard(*mut whisper_vad_segments);
impl Drop for VadSegmentsGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { whisper_vad_free_segments(self.0) };
        }
    }
}

struct VadProgressCtx {
    base: f64,
    span: f64,
}

unsafe extern "C" fn vad_progress_cb(progress: c_int, user_data: *mut c_void) {
    if user_data.is_null() {
        return;
    }
    let ctx = &*(user_data as *const VadProgressCtx);
    let wp = progress.clamp(0, 100) as f64;
    emit_progress(
        "vad",
        ctx.base + ctx.span * wp / 100.0,
        0,
        0,
        wp,
    );
}

/// Return original-timeline sample windows (aligned to 30s) that contain speech.
fn speech_window_clips(
    vad_model_path: &Path,
    samples: &[f32],
    vad_base: f64,
    vad_span: f64,
) -> Result<Vec<(usize, usize)>, String> {
    if !vad_model_path.is_file() {
        return Err(format!(
            "Thiếu model VAD Silero: {}",
            vad_model_path.display()
        ));
    }
    let model_str = vad_model_path
        .to_str()
        .ok_or_else(|| "Đường dẫn model VAD không hợp lệ".to_string())?;
    let model_c = CString::new(model_str)
        .map_err(|_| "Đường dẫn model VAD không hợp lệ".to_string())?;
    let cparams = unsafe { whisper_vad_default_context_params() };
    let raw_ctx =
        unsafe { whisper_vad_init_from_file_with_params(model_c.as_ptr(), cparams) };
    if raw_ctx.is_null() {
        return Err(format!(
            "Không tải được model VAD Silero: {}",
            vad_model_path.display()
        ));
    }
    let ctx = VadCtxGuard(raw_ctx);

    let mut params = unsafe { whisper_vad_default_params() };
    params.threshold = 0.5;
    params.min_speech_duration_ms = 0;
    params.min_silence_duration_ms = 2000;
    params.speech_pad_ms = 120;
    params.max_speech_duration_s = f32::MAX;

    let mut cb_ctx = VadProgressCtx {
        base: vad_base,
        span: vad_span,
    };
    let n_samples = samples.len().min(c_int::MAX as usize) as c_int;
    let detected = unsafe {
        whisper_vad_detect_speech_with_progress(
            ctx.0,
            samples.as_ptr(),
            n_samples,
            Some(vad_progress_cb),
            (&mut cb_ctx as *mut VadProgressCtx) as *mut c_void,
        )
    };
    if !detected {
        return Err("Lỗi chạy VAD Silero: failed to detect speech".to_string());
    }
    let raw_segments = unsafe { whisper_vad_segments_from_probs(ctx.0, params) };
    if raw_segments.is_null() {
        return Err("Lỗi chạy VAD Silero: không tạo được đoạn thoại".to_string());
    }
    let speech = VadSegmentsGuard(raw_segments);
    let n_segments = unsafe { whisper_vad_segments_n_segments(speech.0) };
    let audio_samples = samples.len();
    let mut windows: Vec<(usize, usize)> = Vec::new();
    for i in 0..n_segments {
        let seg_start =
            unsafe { whisper_vad_segments_get_segment_t0(speech.0, i) };
        let seg_end = unsafe { whisper_vad_segments_get_segment_t1(speech.0, i) };
        let (start_f, end_f) = (seg_start as f64, seg_end as f64);
        if !start_f.is_finite() || !end_f.is_finite() {
            continue;
        }
        let start_i = (start_f * 160.0).round();
        let end_i = (end_f * 160.0).round();
        if !start_i.is_finite() || !end_i.is_finite() {
            continue;
        }
        let clamp = |v: f64| -> usize {
            if v <= 0.0 {
                0
            } else if v >= audio_samples as f64 {
                audio_samples
            } else {
                v as usize
            }
        };
        let start = clamp(start_i);
        let end = clamp(end_i);
        if end <= start {
            continue;
        }
        let start = (start / WINDOW_SAMPLES) * WINDOW_SAMPLES;
        let end = ((end + WINDOW_SAMPLES - 1) / WINDOW_SAMPLES) * WINDOW_SAMPLES;
        let end = end.min(audio_samples);
        if let Some(last) = windows.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        windows.push((start, end));
    }
    Ok(windows)
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// Transcribe using native whisper.cpp (in a child process), with optional native Silero VAD.
pub fn transcribe(
    input: &Path,
    ffmpeg: &str,
    model_path: &Path,
    vad_model_path: &Path,
    use_vad: bool,
    language: &str,
    device: &str,
    db: &Arc<Db>,
    job_id: &str,
    on_event: &mut dyn FnMut(AsrEvent),
) -> Result<(), String> {
    let root = db.root.clone();
    let _ = std::fs::remove_file(root.join("asr-trace.log"));
    trace(&root, &format!("start input={} model={}", input.display(), model_path.display()));
    trace(&root, &format!("cpu {}", cpu_features()));
    let result = transcribe_inner(
        input, ffmpeg, model_path, vad_model_path, use_vad, language, device, db, job_id, on_event,
    );
    match &result {
        Ok(()) => trace(&root, "finished ok"),
        Err(e) => trace(&root, &format!("finished error: {}", e)),
    }
    result
}

fn transcribe_inner(
    input: &Path,
    ffmpeg: &str,
    model_path: &Path,
    vad_model_path: &Path,
    use_vad: bool,
    language: &str,
    device: &str,
    db: &Arc<Db>,
    job_id: &str,
    on_event: &mut dyn FnMut(AsrEvent),
) -> Result<(), String> {
    let root = db.root.clone();
    let raw_language = language.trim();
    let raw_event = if raw_language.is_empty() {
        "auto".to_string()
    } else {
        raw_language.to_string()
    };
    if !model_path.is_file() {
        return Err(format!("Thiếu model Whisper: {}", model_path.display()));
    }
    validate_model(model_path)?;

    let samples = decode_audio(input, ffmpeg, db, job_id)?;
    trace(&root, &format!("decoded samples={}", samples.len()));
    if samples.is_empty() {
        on_event(AsrEvent::Language(raw_event));
        return Ok(());
    }
    let samples = Arc::new(samples);

    let exe = std::env::current_exe()
        .map_err(|e| format!("Không xác định được đường dẫn app để chạy Whisper: {}", e))?;
    let child_stderr = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(root.join("whisper-child-stderr.log"))
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    let mut cmd = hidden_command(&exe.to_string_lossy());
    cmd.arg("--whisper-child")
        .arg(&root)
        .arg(model_path)
        .arg(vad_model_path)
        .arg(if use_vad { "1" } else { "0" })
        .arg(raw_event.as_str())
        .arg(samples.len().to_string())
        .arg(if device.trim().eq_ignore_ascii_case("gpu") { "gpu" } else { "cpu" })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(child_stderr);
    trace(&root, "spawn whisper child");
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không chạy được tiến trình Whisper ({}): {}", exe.display(), e))?;
    let mut stdin = child.stdin.take().ok_or_else(|| "Không mở được stdin của tiến trình Whisper".to_string())?;
    let stdout = child.stdout.take().ok_or_else(|| "Không mở được stdout của tiến trình Whisper".to_string())?;

    // Ghi mẫu âm thanh sang con (luồng riêng để vòng lặp chính còn kiểm tra hủy / nhận sự kiện).
    let data = Arc::clone(&samples);
    let writer = std::thread::spawn(move || {
        let mut buf: Vec<u8> = Vec::with_capacity(65_536 * 4);
        for chunk in data.chunks(65_536) {
            buf.clear();
            for s in chunk {
                buf.extend_from_slice(&s.to_le_bytes());
            }
            if stdin.write_all(&buf).is_err() {
                return;
            }
        }
        let _ = stdin.flush();
    });

    let (tx, rx) = channel::<Value>();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });

    let mut got_done = false;
    let mut child_err: Option<String> = None;
    loop {
        if db.is_cancelled(job_id) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = writer.join();
            let _ = reader.join();
            return Err("Đã hủy".into());
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(v) => match v.get("t").and_then(Value::as_str).unwrap_or("") {
                "lang" => {
                    if let Some(l) = v.get("v").and_then(Value::as_str) {
                        on_event(AsrEvent::Language(l.to_string()));
                    }
                }
                "seg" => {
                    let start = v.get("s").and_then(Value::as_f64).unwrap_or(0.0);
                    let end = v.get("e").and_then(Value::as_f64).unwrap_or(0.0);
                    let text = v.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                    let lang = v.get("lang").and_then(Value::as_str).unwrap_or("").to_string();
                    on_event(AsrEvent::Segment {
                        start,
                        end,
                        text,
                        language: lang,
                    });
                }
                "prog" => {
                    let percent = v.get("v").and_then(Value::as_f64).unwrap_or(0.0);
                    let phase = v
                        .get("p")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let window = v.get("i").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let windows = v.get("n").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let window_percent = v.get("w").and_then(Value::as_f64).unwrap_or(0.0);
                    on_event(AsrEvent::Progress {
                        percent,
                        phase,
                        window,
                        windows,
                        window_percent,
                    });
                }
                "err" => {
                    child_err = Some(v.get("v").and_then(Value::as_str).unwrap_or("lỗi không rõ").to_string());
                }
                "done" => got_done = true,
                _ => {}
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().map_err(|e| format!("Không chờ được tiến trình Whisper: {}", e))?;
    let _ = writer.join();
    let _ = reader.join();

    if let Some(e) = child_err {
        return Err(e);
    }
    if got_done && status.success() {
        return Ok(());
    }

    // Tiến trình con chết bất thường: gom thông tin để người dùng có log.
    #[cfg(unix)]
    let code: i64 = {
        use std::os::unix::process::ExitStatusExt;
        status
            .code()
            .map(|c| c as i64)
            .or_else(|| status.signal().map(|s| 128 + s as i64))
            .unwrap_or(-1)
    };
    #[cfg(not(unix))]
    let code: i64 = status.code().map(|c| c as i64).unwrap_or(-1);
    let mut msg = format!(
        "Whisper bị crash trong tiến trình con ({}).",
        crate::diag::describe_exit_code(code)
    );
    let err_tail = crate::diag::tail_lines(&root.join("whisper-child-stderr.log"), 4);
    if !err_tail.is_empty() {
        msg.push_str(" stderr: ");
        msg.push_str(&err_tail.join(" | "));
        msg.push('.');
    }
    let step = crate::diag::tail_lines(&root.join("asr-trace.log"), 1);
    if let Some(s) = step.first() {
        msg.push_str(&format!(" Bước cuối: {}.", s));
    }
    msg.push_str(&format!(
        " Xem log trong {}: asr-trace.log, whisper-native.log, whisper-child-stderr.log, crash.log.",
        root.display()
    ));
    crate::diag::crash_log(&root, &format!("---- whisper child chết ----\n{}", msg));
    Err(msg)
}

fn emit(v: Value) {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{}", v);
    let _ = out.flush();
}

fn emit_progress(phase: &str, percent: f64, window: usize, windows: usize, window_percent: f64) {
    emit(json!({
        "t": "prog",
        "v": percent.clamp(0.0, 100.0),
        "p": phase,
        "i": window,
        "n": windows,
        "w": window_percent.clamp(0.0, 100.0),
    }));
}

/// Entry của tiến trình con: `qcut --whisper-child <root> <model> <vad> <use_vad> <lang> <n_samples>`;
/// nhận n_samples f32 little-endian qua stdin, in sự kiện JSON mỗi dòng ra stdout.
pub fn child_main(args: &[String]) -> i32 {
    if args.len() < 7 {
        return 2;
    }
    let root = PathBuf::from(&args[0]);
    crate::diag::init(&root, "whisper-child");
    install_native_log(&root);
    let model = PathBuf::from(&args[1]);
    let vad = PathBuf::from(&args[2]);
    let use_vad = args[3] == "1";
    let language = args[4].clone();
    let n: usize = args[5].parse().unwrap_or(0);
    let use_gpu = args[6] == "gpu";

    let mut samples: Vec<f32> = Vec::with_capacity(n);
    {
        let stdin = std::io::stdin();
        let mut lock = stdin.lock();
        let mut buf = vec![0u8; 1 << 18];
        let mut remaining = n * 4;
        while remaining > 0 {
            let take = remaining.min(buf.len());
            if lock.read_exact(&mut buf[..take]).is_err() {
                emit(json!({"t": "err", "v": "Tiến trình Whisper không nhận đủ dữ liệu âm thanh"}));
                return 3;
            }
            for c in buf[..take].chunks_exact(4) {
                samples.push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
            }
            remaining -= take;
        }
    }
    trace(&root, &format!("child got samples={}", samples.len()));

    let mut on_event = |ev: AsrEvent| match ev {
        AsrEvent::Language(l) => emit(json!({"t": "lang", "v": l})),
        AsrEvent::Progress {
            percent,
            phase,
            window,
            windows,
            window_percent,
        } => emit_progress(&phase, percent, window, windows, window_percent),
        AsrEvent::Segment {
            start,
            end,
            text,
            language,
        } => emit(json!({"t": "seg", "s": start, "e": end, "text": text, "lang": language})),
    };
    match run_whisper(&root, &samples, &model, &vad, use_vad, &language, use_gpu, &mut on_event) {
        Ok(()) => {
            emit(json!({"t": "done"}));
            0
        }
        Err(e) => {
            emit(json!({"t": "err", "v": e}));
            1
        }
    }
}

static GGML_BACKENDS: OnceLock<Result<(), String>> = OnceLock::new();

/// Nạp các backend động của ggml (`ggml-cpu-*`, ...) từ thư mục chứa file thực thi.
/// ggml sẽ tự chọn biến thể CPU có điểm cao nhất mà CPU hiện tại hỗ trợ.
fn ensure_ggml_backends(root: &Path) -> Result<(), String> {
    GGML_BACKENDS
        .get_or_init(|| load_ggml_backends(root))
        .clone()
}

fn load_ggml_backends(root: &Path) -> Result<(), String> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or_else(|| {
            "Không xác định được thư mục chứa file thực thi để nạp backend ggml".to_string()
        })?;
    let exe_dir_c = CString::new(exe_dir.to_string_lossy().as_bytes()).map_err(|_| {
        format!(
            "Đường dẫn thư mục thực thi không hợp lệ cho ggml: {}",
            exe_dir.display()
        )
    })?;

    let mut candidates: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&exe_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if lower.contains("ggml-cpu") && (lower.ends_with(".dll") || lower.contains(".so")) {
                candidates.push(name);
            }
        }
    }
    candidates.sort();
    trace(
        root,
        &format!(
            "ggml backend dir={} candidates={:?}",
            exe_dir.display(),
            candidates
        ),
    );

    unsafe {
        whisper_rs::whisper_rs_sys::ggml_backend_load_all_from_path(exe_dir_c.as_ptr());
    }

    let mut loaded: Vec<String> = Vec::new();
    unsafe {
        let count = whisper_rs::whisper_rs_sys::ggml_backend_reg_count();
        for i in 0..count {
            let reg = whisper_rs::whisper_rs_sys::ggml_backend_reg_get(i);
            if reg.is_null() {
                continue;
            }
            let name = whisper_rs::whisper_rs_sys::ggml_backend_reg_name(reg);
            if !name.is_null() {
                loaded.push(CStr::from_ptr(name).to_string_lossy().to_string());
            }
        }
    }
    trace(root, &format!("ggml backends loaded={:?}", loaded));

    if loaded.iter().any(|name| name.eq_ignore_ascii_case("CPU")) {
        return Ok(());
    }

    #[cfg(windows)]
    let expected = "ggml-cpu-*.dll";
    #[cfg(not(windows))]
    let expected = "libggml-cpu-*.so";

    Err(format!(
        "Không nạp được backend CPU động của ggml từ {}. Đã nạp: {:?}; file backend tìm thấy: {:?}. Gói chạy phải có đủ các file {} cạnh file thực thi (build với GGML_BACKEND_DL=ON và GGML_CPU_ALL_VARIANTS=ON).",
        exe_dir.display(),
        loaded,
        candidates,
        expected
    ))
}

fn run_whisper(
    root: &Path,
    samples: &[f32],
    model_path: &Path,
    vad_model_path: &Path,
    use_vad: bool,
    language: &str,
    use_gpu: bool,
    on_event: &mut dyn FnMut(AsrEvent),
) -> Result<(), String> {
    let raw_language = language.trim();
    let raw_event = if raw_language.is_empty() {
        "auto".to_string()
    } else {
        raw_language.to_string()
    };
    let explicit = if raw_language.is_empty() || raw_language.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(raw_language.to_string())
    };

    // Nạp dynamic backend (ggml-cpu-* tối ưu theo CPU hiện tại) trước khi khởi tạo Whisper.
    ensure_ggml_backends(root)?;
    let info = unsafe { whisper_rs::whisper_rs_sys::whisper_print_system_info() };
    if !info.is_null() {
        let s = unsafe { CStr::from_ptr(info) }.to_string_lossy().to_string();
        trace(root, &format!("system_info {}", s.trim()));
    }

    // Silero VAD needs at least a second of audio to be meaningful; skip it for tiny clips.
    let use_vad = use_vad && samples.len() >= SAMPLE_RATE;
    // Child progress scale: with VAD, VAD 0..15, model load 15..20, ASR 20..100;
    // without VAD, model load 0..5, ASR 5..100.
    let (load_base, asr_base) = if use_vad { (15.0, 20.0) } else { (0.0, 5.0) };
    let windows: Vec<usize> = if use_vad {
        trace(root, "vad begin");
        emit_progress("vad", 0.0, 0, 0, 0.0);
        let merged = speech_window_clips(vad_model_path, samples, 0.0, 15.0)?;
        emit_progress("vad", 15.0, 0, 0, 100.0);
        trace(root, &format!("vad done windows={}", merged.len()));
        if merged.is_empty() {
            on_event(AsrEvent::Language(raw_event));
            return Ok(());
        }
        let mut starts = Vec::new();
        for (start, end) in merged {
            let mut s = start;
            while s < end {
                starts.push(s);
                s += WINDOW_SAMPLES;
            }
        }
        starts
    } else {
        (0..samples.len()).step_by(WINDOW_SAMPLES).collect()
    };
    if windows.is_empty() {
        on_event(AsrEvent::Language(raw_event));
        return Ok(());
    }

    emit_progress("load", load_base, 0, 0, 0.0);
    trace(root, "load whisper model");
    // GPU chỉ có tác dụng nếu whisper-rs được build với feature vulkan/cuda; nếu không sẽ tự dùng CPU.
    let mut cparams = WhisperContextParameters::default();
    cparams.use_gpu(use_gpu);
    trace(root, &format!("device={}", if use_gpu { "gpu" } else { "cpu" }));
    let ctx = WhisperContext::new_with_params(model_path, cparams)
        .map_err(|e| format!("Không tải được model Whisper ({}): {}", model_path.display(), e))?;
    trace(root, "model loaded");
    // Một state dùng lại cho mọi cửa sổ (tránh cấp phát/giải phóng KV cache lớn lặp đi lặp lại).
    let mut state = ctx
        .create_state()
        .map_err(|e| format!("Không tạo được trạng thái Whisper: {}", e))?;
    trace(root, "state created");
    emit_progress("load", asr_base, 0, 0, 100.0);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8) as i32;

    let mut current_language: Option<String> = explicit.clone();
    let mut language_emitted = false;
    if let Some(lang) = &current_language {
        on_event(AsrEvent::Language(lang.clone()));
        language_emitted = true;
    }
    let mut prev_end: f64 = 0.0;
    let total_windows = windows.len();

    for (win_idx, &window_start) in windows.iter().enumerate() {
        let mut window = vec![0.0f32; WINDOW_SAMPLES];
        if window_start < samples.len() {
            let end = (window_start + WINDOW_SAMPLES).min(samples.len());
            let n = end - window_start;
            window[..n].copy_from_slice(&samples[window_start..end]);
        }
        let offset = window_start as f64 / SAMPLE_RATE as f64;
        let win_num = win_idx + 1;
        let win_span = (100.0 - asr_base) / total_windows as f64;
        let win_base = asr_base + win_idx as f64 * win_span;
        emit_progress("asr", win_base, win_num, total_windows, 0.0);

        // CPU (đặc biệt CPU cũ) dùng Greedy best_of=1 và tắt temperature
        // fallback để tránh decode lặp nhiều lần; GPU vẫn giữ BeamSearch 5.
        let strategy = if use_gpu {
            SamplingStrategy::BeamSearch {
                beam_size: 5,
                patience: 1.0,
            }
        } else {
            SamplingStrategy::Greedy { best_of: 1 }
        };
        let mut params = FullParams::new(strategy);
        if !use_gpu {
            params.set_temperature_inc(0.0);
        }
        // Mỗi cửa sổ độc lập như trước (trước đây tạo state mới mỗi cửa sổ).
        params.set_no_context(true);
        params.set_n_threads(threads);
        params.set_token_timestamps(true);
        params.set_suppress_blank(true);
        params.set_suppress_nst(false);
        params.set_translate(false);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        let mut last_cb_percent = 0i32;
        params.set_progress_callback_safe(move |progress: i32| {
            let p = progress.clamp(0, 100);
            if p > last_cb_percent {
                last_cb_percent = p;
                let wp = p as f64;
                emit_progress(
                    "asr",
                    win_base + win_span * wp / 100.0,
                    win_num,
                    total_windows,
                    wp,
                );
            }
        });
        let lang_param: Option<&str> = if win_idx == 0 && explicit.is_none() {
            None
        } else {
            current_language.as_deref()
        };
        params.set_language(lang_param);
        trace(root, &format!("window {}/{} full", win_num, total_windows));
        state
            .full(params, &window)
            .map_err(|e| format!("Whisper nhận dạng thất bại: {}", e))?;
        emit_progress(
            "asr",
            win_base + win_span,
            win_num,
            total_windows,
            100.0,
        );
        trace(root, &format!("window {}/{} full done", win_num, total_windows));

        if win_idx == 0 && explicit.is_none() {
            let lang_id = state.full_lang_id_from_state();
            let ptr = unsafe { whisper_rs::whisper_rs_sys::whisper_lang_str(lang_id) };
            let detected = if ptr.is_null() {
                raw_event.clone()
            } else {
                let value = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().to_string();
                if value.trim().is_empty() {
                    raw_event.clone()
                } else {
                    value
                }
            };
            current_language = Some(detected.clone());
            if !language_emitted {
                on_event(AsrEvent::Language(detected));
                language_emitted = true;
            }
        }
        let detected = current_language
            .clone()
            .unwrap_or_else(|| raw_event.clone());
        let eot = ctx.token_eot();
        let n_segments = state.full_n_segments();
        for i in 0..n_segments {
            let Some(seg) = state.get_segment(i) else {
                continue;
            };
            let text = match seg.to_str_lossy() {
                Ok(t) => t.into_owned(),
                Err(_) => continue,
            };
            if text.trim().is_empty() {
                continue;
            }
            let mut first_t0: Option<i64> = None;
            let mut last_t1: Option<i64> = None;
            for j in 0..seg.n_tokens() {
                if let Some(tok) = seg.get_token(j) {
                    let id = tok.token_id();
                    if id >= 0 && id < eot {
                        let data = tok.token_data();
                        if first_t0.is_none() {
                            first_t0 = Some(data.t0);
                        }
                        last_t1 = Some(data.t1);
                    }
                }
            }
            let (raw_start, raw_end) = match (first_t0, last_t1) {
                (Some(t0), Some(t1)) => (
                    t0 as f64 / 100.0 - 0.05 + offset,
                    t1 as f64 / 100.0 + offset,
                ),
                _ => (
                    seg.start_timestamp() as f64 / 100.0 + offset,
                    seg.end_timestamp() as f64 / 100.0 + offset,
                ),
            };
            let mut start = raw_start;
            let mut end = raw_end;
            if start < prev_end {
                start = prev_end;
            }
            if start < 0.0 {
                start = 0.0;
            }
            if end <= start {
                end = start + 0.1;
            }
            prev_end = end;
            on_event(AsrEvent::Segment {
                start: round3(start),
                end: round3(end),
                text,
                language: detected.clone(),
            });
        }
    }
    Ok(())
}
