use std::ffi::{c_void, CStr};
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperVadContext,
    WhisperVadContextParams, WhisperVadParams,
};

use crate::db::Db;
use crate::process::PipeProcess;

const SAMPLE_RATE: usize = 16_000;
const WINDOW_SAMPLES: usize = SAMPLE_RATE * 30;

/// Breadcrumb log: if whisper.cpp aborts natively (no Rust panic), the last line shows where.
fn trace(db: &Db, msg: &str) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(db.root.join("asr-trace.log"))
    {
        let _ = writeln!(f, "{} {}", secs, msg);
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
    Segment {
        start: f64,
        end: f64,
        text: String,
        language: String,
    },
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

/// Return original-timeline sample windows (aligned to 30s) that contain speech.
fn speech_window_clips(vad_model_path: &Path, samples: &[f32]) -> Result<Vec<(usize, usize)>, String> {
    if !vad_model_path.is_file() {
        return Err(format!(
            "Thiếu model VAD Silero: {}",
            vad_model_path.display()
        ));
    }
    let model_str = vad_model_path
        .to_str()
        .ok_or_else(|| "Đường dẫn model VAD không hợp lệ".to_string())?;
    let mut ctx = WhisperVadContext::new(model_str, WhisperVadContextParams::new())
        .map_err(|e| format!("Không tải được model VAD Silero: {}", e))?;
    let mut params = WhisperVadParams::new();
    params.set_threshold(0.5);
    params.set_min_speech_duration(0);
    params.set_min_silence_duration(2000);
    params.set_speech_pad(120);
    params.set_max_speech_duration(f32::MAX);
    let speech = ctx
        .segments_from_samples(params, samples)
        .map_err(|e| format!("Lỗi chạy VAD Silero: {}", e))?;
    let audio_samples = samples.len();
    let mut windows: Vec<(usize, usize)> = Vec::new();
    for i in 0..speech.num_segments() {
        let Some(seg) = speech.get_segment(i) else {
            continue;
        };
        if !seg.start.is_finite() || !seg.end.is_finite() {
            continue;
        }
        let start_i = (seg.start as f64 * 160.0).round();
        let end_i = (seg.end as f64 * 160.0).round();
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

unsafe extern "C" fn abort_callback(data: *mut c_void) -> bool {
    if data.is_null() {
        return false;
    }
    let flag = &*(data as *const AtomicBool);
    flag.load(Ordering::Relaxed)
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// Transcribe using native whisper.cpp, with optional native Silero VAD.
pub fn transcribe(
    input: &Path,
    ffmpeg: &str,
    model_path: &Path,
    vad_model_path: &Path,
    use_vad: bool,
    language: &str,
    db: &Arc<Db>,
    job_id: &str,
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

    let _ = std::fs::remove_file(db.root.join("asr-trace.log"));
    trace(db, &format!("start input={} model={}", input.display(), model_path.display()));
    let samples = decode_audio(input, ffmpeg, db, job_id)?;
    trace(db, &format!("decoded samples={}", samples.len()));
    if samples.is_empty() {
        on_event(AsrEvent::Language(raw_event));
        return Ok(());
    }

    // Silero VAD needs at least a second of audio to be meaningful; skip it for tiny clips.
    let use_vad = use_vad && samples.len() >= SAMPLE_RATE;
    let windows: Vec<usize> = if use_vad {
        trace(db, "vad begin");
        let merged = speech_window_clips(vad_model_path, &samples)?;
        trace(db, &format!("vad done windows={}", merged.len()));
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

    if !model_path.is_file() {
        return Err(format!(
            "Thiếu model Whisper: {}",
            model_path.display()
        ));
    }
    validate_model(model_path)?;
    trace(db, "load whisper model");
    let ctx = WhisperContext::new_with_params(model_path, WhisperContextParameters::default())
        .map_err(|e| format!("Không tải được model Whisper ({}): {}", model_path.display(), e))?;

    trace(db, "model loaded");
    let mut current_language: Option<String> = explicit.clone();
    let mut language_emitted = false;
    if let Some(lang) = &current_language {
        on_event(AsrEvent::Language(lang.clone()));
        language_emitted = true;
    }
    let mut prev_end: f64 = 0.0;

    for (win_idx, &window_start) in windows.iter().enumerate() {
        if db.is_cancelled(job_id) {
            return Err("Đã hủy".into());
        }
        let mut window = vec![0.0f32; WINDOW_SAMPLES];
        if window_start < samples.len() {
            let end = (window_start + WINDOW_SAMPLES).min(samples.len());
            let n = end - window_start;
            window[..n].copy_from_slice(&samples[window_start..end]);
        }
        let offset = window_start as f64 / SAMPLE_RATE as f64;

        let abort_flag = Arc::new(AtomicBool::new(false));
        let monitor_stop = Arc::new(AtomicBool::new(false));
        let monitor = {
            let dbc = Arc::clone(db);
            let jid = job_id.to_string();
            let af = Arc::clone(&abort_flag);
            let stop = Arc::clone(&monitor_stop);
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    if dbc.is_cancelled(&jid) {
                        af.store(true, Ordering::Relaxed);
                        break;
                    }
                    std::thread::park_timeout(Duration::from_millis(80));
                }
            })
        };

        let result: Result<(), String> = (|| {
            trace(db, &format!("window {}/{} create_state", win_idx + 1, windows.len()));
            let mut state = ctx
                .create_state()
                .map_err(|e| format!("Không tạo được trạng thái Whisper: {}", e))?;
            let mut params = FullParams::new(SamplingStrategy::BeamSearch {
                beam_size: 5,
                patience: 1.0,
            });
            params.set_no_context(false);
            params.set_token_timestamps(true);
            params.set_suppress_blank(true);
            params.set_suppress_nst(false);
            params.set_translate(false);
            params.set_print_special(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);
            let lang_param: Option<&str> = if win_idx == 0 && explicit.is_none() {
                None
            } else {
                current_language.as_deref()
            };
            params.set_language(lang_param);
            let abort_ptr = Arc::as_ptr(&abort_flag) as *mut c_void;
            unsafe {
                params.set_abort_callback(Some(abort_callback));
                params.set_abort_callback_user_data(abort_ptr);
            }
            trace(db, &format!("window {}/{} full", win_idx + 1, windows.len()));
            state
                .full(params, &window)
                .map_err(|e| format!("Whisper nhận dạng thất bại: {}", e))?;
            trace(db, &format!("window {}/{} full done", win_idx + 1, windows.len()));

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
            Ok(())
        })();

        monitor_stop.store(true, Ordering::Relaxed);
        monitor.thread().unpark();
        let _ = monitor.join();

        if let Err(e) = result {
            if db.is_cancelled(job_id) || abort_flag.load(Ordering::Relaxed) {
                return Err("Đã hủy".into());
            }
            return Err(e);
        }
        if db.is_cancelled(job_id) {
            return Err("Đã hủy".into());
        }
    }
    Ok(())
}
