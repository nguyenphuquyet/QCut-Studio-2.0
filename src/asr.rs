use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::db::Db;
use crate::process::{
    hidden_command, whisper_env_ready, whisper_python_exe, whisper_worker_script, PipeProcess,
};

// ---------------------------------------------------------------------------------------------
// Whisper chạy trong tiến trình Python riêng (tools/whisper/whisper_worker.py) dùng
// faster-whisper / CTranslate2. Runtime Python + faster-whisper đi kèm bộ cài trong
// tools/python/ (bản dự phòng/cài lại nằm ở <data_dir>/tools/python/); model faster-whisper
// nằm trong <data_dir>/models/faster-whisper/.
// ---------------------------------------------------------------------------------------------

/// Breadcrumb log: dòng cuối cho biết bước đang chạy khi nhận dạng.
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

fn validate_model(model_path: &Path) -> Result<(), String> {
    if !model_path.is_dir() {
        return Err(format!(
            "Thiếu model faster-whisper: {}. Vào Cài đặt → Model Whisper để tải model.",
            model_path.display()
        ));
    }
    for name in ["config.json", "model.bin"] {
        if !model_path.join(name).is_file() {
            return Err(format!(
                "Model faster-whisper chưa đủ file ({}) tại {}. Hãy tải lại model.",
                name,
                model_path.display()
            ));
        }
    }
    Ok(())
}

/// Transcribe using the bundled Python worker (`faster-whisper`).
pub fn transcribe(
    input: &Path,
    ffmpeg: &str,
    model_path: &Path,
    use_vad: bool,
    language: &str,
    device: &str,
    db: &Arc<Db>,
    job_id: &str,
    on_event: &mut dyn FnMut(AsrEvent),
) -> Result<(), String> {
    let root = db.root.clone();
    let _ = std::fs::remove_file(root.join("asr-trace.log"));
    trace(
        &root,
        &format!("start input={} model={}", input.display(), model_path.display()),
    );
    let result = transcribe_inner(
        input, ffmpeg, model_path, use_vad, language, device, db, job_id, on_event,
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
    use_vad: bool,
    language: &str,
    device: &str,
    db: &Arc<Db>,
    job_id: &str,
    on_event: &mut dyn FnMut(AsrEvent),
) -> Result<(), String> {
    let root = db.root.clone();
    if !whisper_env_ready(&root) {
        return Err(
            "Thiếu môi trường Whisper (Python + faster-whisper trong tools/python). Vào Cài đặt → Model Whisper để cài lại hoặc cài lại ứng dụng."
                .into(),
        );
    }
    let python = whisper_python_exe(&root);
    if !python.is_file() {
        return Err(format!(
            "Không tìm thấy Python runtime cho Whisper: {}. Hãy cài lại môi trường Whisper trong Cài đặt.",
            python.display()
        ));
    }
    let worker = whisper_worker_script();
    if !worker.is_file() {
        return Err(format!(
            "Thiếu script worker Whisper: {}",
            worker.display()
        ));
    }
    validate_model(model_path)?;

    let raw_language = language.trim();
    let raw_event = if raw_language.is_empty() || raw_language.eq_ignore_ascii_case("auto") {
        "auto".to_string()
    } else {
        raw_language.to_string()
    };

    let samples = decode_audio(input, ffmpeg, db, job_id)?;
    trace(&root, &format!("decoded samples={}", samples.len()));
    if samples.is_empty() {
        on_event(AsrEvent::Language(raw_event));
        return Ok(());
    }
    let samples = Arc::new(samples);

    let stderr_path = root.join("whisper-worker-stderr.log");
    let child_stderr = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&stderr_path)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    let device_arg = whisper_device_arg(device);
    let mut cmd = hidden_command(&python.to_string_lossy());
    cmd.arg(&worker)
        .arg(&root)
        .arg(model_path)
        .arg(if use_vad { "1" } else { "0" })
        .arg(raw_event.as_str())
        .arg(samples.len().to_string())
        .arg(device_arg)
        .env("HF_HUB_DISABLE_TELEMETRY", "1")
        .env("HF_HUB_DISABLE_PROGRESS_BARS", "1")
        .env("PYTHONNOUSERSITE", "1")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(child_stderr);
    trace(
        &root,
        &format!(
            "spawn whisper worker python={} device={} vad={} samples={}",
            python.display(),
            device_arg,
            use_vad,
            samples.len()
        ),
    );
    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Không chạy được tiến trình Whisper ({}): {}",
            python.display(),
            e
        )
    })?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Không mở được stdin của tiến trình Whisper".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Không mở được stdout của tiến trình Whisper".to_string())?;

    // Ghi mẫu âm thanh (f32le) sang Python bằng luồng riêng để vòng lặp chính vẫn kiểm tra hủy.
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
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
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
                    child_err = Some(
                        v.get("v")
                            .and_then(Value::as_str)
                            .unwrap_or("lỗi không rõ")
                            .to_string(),
                    );
                }
                "done" => got_done = true,
                _ => {}
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child
        .wait()
        .map_err(|e| format!("Không chờ được tiến trình Whisper: {}", e))?;
    let _ = writer.join();
    let _ = reader.join();

    if let Some(e) = child_err {
        return Err(e);
    }
    if got_done && status.success() {
        return Ok(());
    }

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
        "Tiến trình nhận dạng Whisper (faster-whisper) dừng bất thường ({}).",
        crate::diag::describe_exit_code(code)
    );
    let err_tail = crate::diag::tail_lines(&stderr_path, 6);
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
        " Xem log trong {}: asr-trace.log, whisper-worker-stderr.log, whisper-env-install.log, crash.log.",
        root.display()
    ));
    crate::diag::crash_log(&root, &format!("---- whisper worker dừng ----\n{}", msg));
    Err(msg)
}

/// Chuẩn hóa lựa chọn thiết bị Whisper gửi sang worker Python.
fn whisper_device_arg(device: &str) -> &'static str {
    match device.trim().to_ascii_lowercase().as_str() {
        "gpu" => "gpu",
        "auto" => "auto",
        _ => "cpu",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whisper_device_arg_supports_auto() {
        assert_eq!(whisper_device_arg("auto"), "auto");
        assert_eq!(whisper_device_arg(" AUTO "), "auto");
        assert_eq!(whisper_device_arg("gpu"), "gpu");
        assert_eq!(whisper_device_arg(" GPU "), "gpu");
        assert_eq!(whisper_device_arg("cpu"), "cpu");
        assert_eq!(whisper_device_arg(""), "cpu");
    }
}
