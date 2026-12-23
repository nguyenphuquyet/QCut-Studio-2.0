use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::db::{Db, JobPatch};
use crate::model::*;
use crate::process::{self, resolve_tools, tools_root, RunOptions};
use crate::render;
use crate::translation;
use crate::tts;

// ---------- Checkpoint helpers ----------
struct Checkpoint {
    end: f64,
    language: Option<String>,
    segments: Vec<Segment>,
}

fn valid_segment(s: &Segment) -> bool {
    s.start.is_finite()
        && s.end.is_finite()
        && s.start >= 0.0
        && s.end > s.start
        && s.end <= 86400.0
        && s.original.chars().count() <= 20000
}

fn load_checkpoint(job: &Job, key: &str) -> Option<Checkpoint> {
    let raw = job.payload.get(key)?;
    let end = raw.get("end").and_then(Value::as_f64).filter(|v| v.is_finite())?;
    let arr = raw.get("segments").and_then(Value::as_array)?;
    let mut segments = Vec::new();
    for item in arr {
        let s: Segment = serde_json::from_value(item.clone()).ok()?;
        if !valid_segment(&s) {
            return None;
        }
        segments.push(s);
    }
    let language = raw
        .get("language")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    Some(Checkpoint {
        end,
        language,
        segments,
    })
}

fn save_checkpoint(db: &Db, job: &mut Job, key: &str, value: Option<Value>) -> Result<(), String> {
    match value {
        Some(v) => {
            job.payload[key] = v;
        }
        None => {
            if let Some(obj) = job.payload.as_object_mut() {
                obj.remove(key);
            }
        }
    }
    db.set_job_payload(&job.id, &job.payload)
}

fn cancelled(db: &Db, id: &str) -> Result<(), String> {
    if db.is_cancelled(id) {
        Err("Đã hủy".into())
    } else {
        Ok(())
    }
}

fn file_exists(db: &Db, file: &str) -> bool {
    if file.is_empty() {
        return false;
    }
    db.asset(file).map(|p| p.exists()).unwrap_or(false)
}

fn has_dubbing(s: &Segment) -> bool {
    !s.audio.is_empty() && s.audio_fingerprint == tts_fingerprint(s)
}

fn asr_finished(end: f64, duration: f64) -> bool {
    end > 0.0 && end >= duration - 0.25
}

fn asr_resume_start(end: f64) -> f64 {
    if end > 0.75 {
        end - 0.75
    } else {
        0.0
    }
}

fn num_value(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn update(db: &Db, id: &str, progress: Option<f64>, step: impl Into<String>) {
    let _ = db.job_update(
        id,
        JobPatch {
            progress,
            step: Some(step.into()),
            ..Default::default()
        },
    );
}

// ---------- Import ----------
fn import_media(db: &Db, job: &Job, p: &Project) -> Result<(), String> {
    let file = job
        .payload
        .get("file")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let name = job
        .payload
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let src = db.asset(&file)?;
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    let ffmpeg = settings.ffmpeg.clone();
    let info = process::probe(db, &settings.ffprobe, &src)?;
    let streams: Vec<Value> = info
        .get("streams")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let v = streams
        .iter()
        .find(|s| s.get("codec_type").and_then(Value::as_str) == Some("video"))
        .cloned();
    let a = streams
        .iter()
        .find(|s| s.get("codec_type").and_then(Value::as_str) == Some("audio"))
        .cloned();
    let duration = num_value(info.get("format").and_then(|f| f.get("duration")));
    if !duration.is_finite() || duration <= 0.0 || duration > 86400.0 || (v.is_none() && a.is_none())
    {
        return Err("Media không hợp lệ hoặc dài hơn 24 giờ".into());
    }
    let mut thumbnail = String::new();
    update(db, &job.id, Some(15.0), "Đọc metadata, tạo thumbnail");
    if v.is_some() {
        thumbnail = format!("{}.jpg", new_id());
        let args: Vec<String> = vec![
            "-y".into(),
            "-ss".into(),
            format!("{}", 1.0f64.min(duration / 2.0)),
            "-i".into(),
            src.to_string_lossy().to_string(),
            "-frames:v".into(),
            "1".into(),
            "-vf".into(),
            "scale=640:-2".into(),
            db.asset(&thumbnail)?.to_string_lossy().to_string(),
        ];
        process::run(
            db,
            &ffmpeg,
            &args,
            RunOptions {
                job_id: Some(&job.id),
                ..Default::default()
            },
        )?;
    }
    // Dùng trực tiếp file gốc: preview, OCR và render đều giải mã bằng FFmpeg
    // nên không cần transcode toàn bộ video sang proxy (rất chậm và tốn đĩa).
    let preview = file.clone();
    let mut waveform: Vec<f64> = Vec::new();
    if a.is_some() {
        update(db, &job.id, Some(65.0), "Chuẩn bị waveform");
        let wave = format!("{}.pcm", new_id());
        let wave_path = db.asset(&wave)?;
        let wave_res = (|| -> Result<(), String> {
            let args: Vec<String> = vec![
                "-progress".into(),
                "pipe:1".into(),
                "-nostats".into(),
                "-y".into(),
                "-i".into(),
                src.to_string_lossy().to_string(),
                "-vn".into(),
                "-ac".into(),
                "1".into(),
                "-ar".into(),
                "100".into(),
                "-f".into(),
                "s16le".into(),
                wave_path.to_string_lossy().to_string(),
            ];
            let mut pending = String::new();
            let mut last_emit: Option<Instant> = None;
            let mut on_progress = |chunk: &str| {
                pending.push_str(chunk);
                while let Some(pos) = pending.find('\n') {
                    let line = pending[..pos].trim().to_string();
                    pending.drain(..pos + 1);
                    let raw = line
                        .strip_prefix("out_time_us=")
                        .or_else(|| line.strip_prefix("out_time_ms="));
                    let Some(raw) = raw else { continue };
                    let Ok(us) = raw.trim().parse::<f64>() else { continue };
                    let now = Instant::now();
                    let due = last_emit
                        .map(|t| now.duration_since(t) >= Duration::from_millis(250))
                        .unwrap_or(true);
                    if due {
                        last_emit = Some(now);
                        let frac = (us / 1_000_000.0 / duration).clamp(0.0, 1.0);
                        update(
                            db,
                            &job.id,
                            Some(65.0 + frac * 30.0),
                            "Chuẩn bị waveform",
                        );
                    }
                }
            };
            process::run(
                db,
                &ffmpeg,
                &args,
                RunOptions {
                    job_id: Some(&job.id),
                    on_data: Some(&mut on_progress),
                    ..Default::default()
                },
            )?;
            let data = fs::read(&wave_path).map_err(|e| e.to_string())?;
            let samples = data.len() / 2;
            if samples > 0 {
                let stride = ((samples as f64 / 1500.0).ceil() as usize).max(1);
                let mut i = 0usize;
                while i < samples {
                    let end = (i + stride).min(samples);
                    let mut max = 0.0f64;
                    for j in i..end {
                        let raw = i16::from_le_bytes([data[j * 2], data[j * 2 + 1]]) as f64;
                        let v = (raw / 32768.0).abs();
                        if v > max {
                            max = v;
                        }
                    }
                    waveform.push(max);
                    i += stride;
                }
            }
            Ok(())
        })();
        let _ = fs::remove_file(&wave_path);
        wave_res?;
    }
    cancelled(db, &job.id)?;
    let v_width = v
        .as_ref()
        .and_then(|s| s.get("width"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let v_height = v
        .as_ref()
        .and_then(|s| s.get("height"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let fps = v
        .as_ref()
        .and_then(|s| s.get("r_frame_rate"))
        .and_then(Value::as_str)
        .and_then(|rat| {
            let mut it = rat.split('/');
            let n = it.next().and_then(|x| x.parse::<f64>().ok());
            let d = it.next().and_then(|x| x.parse::<f64>().ok());
            match (n, d) {
                (Some(n), Some(d)) if d > 0.0 && n > 0.0 && n.is_finite() && d.is_finite() => {
                    Some(n / d)
                }
                _ => None,
            }
        })
        .unwrap_or(30.0);
    let codec = v
        .as_ref()
        .and_then(|s| s.get("codec_name"))
        .and_then(Value::as_str)
        .or_else(|| {
            a.as_ref()
                .and_then(|s| s.get("codec_name"))
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .to_string();
    let media = Media {
        file: preview,
        name,
        duration,
        width: v_width,
        height: v_height,
        fps,
        codec,
        has_audio: a.is_some(),
        thumbnail,
        waveform,
    };
    db.mutate_project(&p.id, |next| {
        next.media = Some(media.clone());
        if v_width > 0.0 && v_height > 0.0 {
            let ratio = v_width / v_height;
            next.canvas = if ratio >= 1.0 {
                Canvas {
                    width: 1920.0,
                    height: (1920.0 / ratio).round(),
                }
            } else {
                Canvas {
                    width: (1080.0 * ratio).round(),
                    height: 1080.0,
                }
            };
            let cw = next.canvas.width;
            let ch = next.canvas.height;
            for l in &mut next.layers {
                if l.kind == "video" {
                    l.width = cw;
                    l.height = ch;
                }
                if l.kind == "glass" || l.kind == "subtitle" {
                    l.x = cw * 0.07;
                    l.width = cw * 0.86;
                    l.y = ch * 0.85;
                    l.height = 120.0;
                    l.font_size = (cw * 0.027).round();
                }
            }
        }
        Ok(())
    })?;
    Ok(())
}

// ---------- Recognition: Whisper ASR ----------
struct RecOptions {
    engine: String,
    source: String,
    ocr: OcrSettings,
}

fn rec_options(job: &Job, p: &Project) -> RecOptions {
    let r = job.payload.get("recognition");
    let engine = r
        .and_then(|x| x.get("engine"))
        .and_then(Value::as_str)
        .filter(|s| *s == "whisper" || *s == "rapidocr")
        .map(String::from)
        .unwrap_or_else(|| {
            if p.recognition_engine == "rapidocr" {
                "rapidocr".into()
            } else {
                "whisper".into()
            }
        });
    let source = r
        .and_then(|x| x.get("source"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| p.source.clone());
    let ocr = r
        .and_then(|x| x.get("ocr"))
        .and_then(|v| serde_json::from_value::<OcrSettings>(v.clone()).ok())
        .unwrap_or_else(|| p.ocr.clone());
    RecOptions {
        engine,
        source,
        ocr,
    }
}

fn recognize(db: &Arc<Db>, job: &Job, p: &Project) -> Result<(), String> {
    let media = p.media.clone().ok_or_else(|| "Chưa có media".to_string())?;
    let rec = rec_options(job, p);
    if rec.engine == "rapidocr" {
        return recognize_ocr(db, job, p, &rec.ocr);
    }
    if !process::whisper_env_ready(&db.root) {
        return Err(
            "Thiếu môi trường Whisper (Python + faster-whisper trong tools/python). Vào Cài đặt → Model Whisper để cài lại hoặc cài lại ứng dụng."
                .into(),
        );
    }
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    if settings.whisper_model.trim().is_empty() {
        return Err(
            "Chưa có model faster-whisper. Vào Cài đặt → Model Whisper để tải model trước khi nhận dạng."
                .into(),
        );
    }
    let mut job = job.clone();
    let cp = load_checkpoint(&job, "asr");
    let mut segments: Vec<Segment> = cp.as_ref().map(|c| c.segments.clone()).unwrap_or_default();
    let mut done_until = cp.as_ref().map(|c| c.end).unwrap_or(0.0);
    let mut language = cp
        .as_ref()
        .and_then(|c| c.language.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| p.source.clone());
    let finished = asr_finished(done_until, media.duration);
    let mut start_at = if finished {
        0.0
    } else {
        asr_resume_start(done_until)
    };
    let mut saved_at: Option<Instant> = None;
    let media_src = db.asset(&media.file)?;
    let mut slice: Option<PathBuf> = None;
    let mut last_progress = if finished {
        ((done_until / media.duration) * 100.0).clamp(0.0, 99.0)
    } else {
        ((start_at / media.duration) * 100.0).clamp(0.0, 99.0)
    };

    let outcome: Result<(), String> = (|| {
        if finished {
            update(
                db,
                &job.id,
                Some(((done_until / media.duration) * 100.0).min(99.0)),
                format!("Đã nhận dạng {} câu trước đó; lưu kết quả", segments.len()),
            );
        } else {
            let mut input = media_src.clone();
            if start_at > 0.0 {
                update(
                    db,
                    &job.id,
                    Some(last_progress),
                    format!("Tiếp tục nhận dạng từ {}", format_time(start_at)),
                );
                let slice_name = format!("{}.wav", new_id());
                let slice_path = db.asset(&slice_name)?;
                let args: Vec<String> = vec![
                    "-y".into(),
                    "-ss".into(),
                    format!("{}", start_at),
                    "-i".into(),
                    media_src.to_string_lossy().to_string(),
                    "-vn".into(),
                    "-ac".into(),
                    "1".into(),
                    "-ar".into(),
                    "16000".into(),
                    "-c:a".into(),
                    "pcm_s16le".into(),
                    slice_path.to_string_lossy().to_string(),
                ];
                match process::run(
                    db,
                    &settings.ffmpeg,
                    &args,
                    RunOptions {
                        job_id: Some(&job.id),
                        ..Default::default()
                    },
                ) {
                    Ok(_) => {
                        input = slice_path.clone();
                        slice = Some(slice_path);
                    }
                    Err(e) if e == "Đã hủy" => return Err(e),
                    Err(_) => {
                        let _ = fs::remove_file(&slice_path);
                        slice = None;
                        start_at = 0.0;
                        done_until = 0.0;
                        last_progress = 0.0;
                        language = p.source.clone();
                        segments.clear();
                        update(
                            db,
                            &job.id,
                            Some(0.0),
                            "Không cắt được audio, nhận dạng lại từ đầu",
                        );
                    }
                }
            } else {
                update(
                    db,
                    &job.id,
                    Some(last_progress),
                    "Đang giải mã âm thanh...",
                );
            }

            let model_path = Path::new(&settings.whisper_model).to_path_buf();
            let mut checkpoint_job = job.clone();
            let run_result = {
                let mut on_event = |event: crate::asr::AsrEvent| match event {
                    crate::asr::AsrEvent::Language(l) => {
                        if !l.is_empty() {
                            language = l;
                        }
                    }
                    crate::asr::AsrEvent::Progress {
                        percent,
                        phase,
                        window,
                        windows,
                        window_percent,
                    } => {
                        if !percent.is_finite() || !window_percent.is_finite() {
                            return;
                        }
                        let fraction = (percent / 100.0).clamp(0.0, 1.0);
                        let mapped = if media.duration > 0.0 {
                            let remaining = (media.duration - start_at).max(0.0);
                            ((start_at + fraction * remaining) / media.duration * 100.0)
                                .clamp(0.0, 99.0)
                        } else {
                            0.0
                        };
                        if mapped > last_progress {
                            last_progress = mapped;
                        }
                        let wp = window_percent.clamp(0.0, 100.0);
                        let status = match phase.as_str() {
                            "vad" => format!("Đang lọc khoảng lặng (VAD)... {:.0}%", wp),
                            "load" => "Đang tải model faster-whisper...".to_string(),
                            "asr" if windows > 0 => format!(
                                "Đang nhận diện đoạn {}/{} ({:.0}%)...",
                                window, windows, wp
                            ),
                            _ => format!("Đang nhận dạng... {:.0}%", fraction * 100.0),
                        };
                        update(db, &job.id, Some(last_progress), status);
                    }
                    crate::asr::AsrEvent::Segment {
                        start: st,
                        end: en,
                        text,
                        language: seg_language,
                    } => {
                        if !st.is_finite()
                            || !en.is_finite()
                            || !(en > st)
                            || st < 0.0
                            || en > 86400.0
                        {
                            return;
                        }
                        if text.chars().count() > 20000 {
                            return;
                        }
                        let last_end = segments.last().map(|s| s.end).unwrap_or(done_until);
                        let start = st + start_at;
                        let end = en + start_at;
                        if end <= last_end + 1e-3 {
                            return;
                        }
                        let seg = Segment {
                            id: new_id(),
                            start: last_end.max(start),
                            end,
                            original: text,
                            language: if seg_language.is_empty() {
                                language.clone()
                            } else {
                                seg_language
                            },
                            ..Default::default()
                        };
                        segments.push(seg);
                        let seg_progress =
                            (((start_at + en) / media.duration) * 100.0).clamp(0.0, 99.0);
                        if seg_progress > last_progress {
                            last_progress = seg_progress;
                        }
                        update(
                            db,
                            &job.id,
                            Some(last_progress),
                            format!("Nhận dạng {}: {} câu", language, segments.len()),
                        );
                        if !segments.is_empty() {
                            let now = Instant::now();
                            let should_save = saved_at
                                .map(|t| now.duration_since(t) >= Duration::from_millis(1500))
                                .unwrap_or(true);
                            if should_save {
                                saved_at = Some(now);
                                let end = segments.last().map(|s| s.end).unwrap_or(0.0);
                                let value = json!({
                                    "end": end,
                                    "language": language,
                                    "segments": &segments,
                                });
                                let _ = save_checkpoint(
                                    db,
                                    &mut checkpoint_job,
                                    "asr",
                                    Some(value),
                                );
                            }
                        }
                    }
                };
                let result = crate::asr::transcribe(
                    &input,
                    &settings.ffmpeg,
                    &model_path,
                    settings.whisper_vad,
                    &rec.source,
                    &settings.whisper_device,
                    db,
                    &job.id,
                    &mut on_event,
                );
                drop(on_event);
                result
            };
            if !segments.is_empty() {
                let end = segments.last().map(|s| s.end).unwrap_or(0.0);
                let value = json!({
                    "end": end,
                    "language": language,
                    "segments": &segments,
                });
                save_checkpoint(db, &mut job, "asr", Some(value))?;
            }
            run_result?;
        }
        Ok(())
    })();

    if let Some(sp) = &slice {
        let _ = fs::remove_file(sp);
    }
    outcome?;
    cancelled(db, &job.id)?;
    let snapshot_segments = serde_json::to_string(&p.segments).unwrap_or_default();
    db.mutate_project(&p.id, |next| {
        if serde_json::to_string(&next.segments).unwrap_or_default() != snapshot_segments {
            return Err("Transcript đã được sửa khi nhận dạng đang chạy; kết quả không ghi đè. Chạy lại khi sẵn sàng.".into());
        }
        next.source = language.clone();
        let voice = next.dubbing_voice.clone();
        let mut updated = segments.clone();
        for s in &mut updated {
            s.voice = voice.clone();
        }
        next.segments = updated;
        Ok(())
    })?;
    save_checkpoint(db, &mut job, "asr", None)?;
    Ok(())
}

// ---------- Recognition: RapidOCR ----------
fn recognize_ocr(db: &Arc<Db>, job: &Job, p: &Project, ocr: &OcrSettings) -> Result<(), String> {
    let media = p.media.clone().ok_or_else(|| "Chưa có media".to_string())?;
    if media.width <= 0.0 || media.height <= 0.0 {
        return Err("RapidOCR cần video có hình.".into());
    }
    let mut job = job.clone();
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    let cp = load_checkpoint(&job, "ocr");
    let mut segments: Vec<Segment> = cp.as_ref().map(|c| c.segments.clone()).unwrap_or_default();
    let done_until = cp.as_ref().map(|c| c.end).unwrap_or(0.0);
    let finished = done_until > 0.0 && done_until >= media.duration - 0.1;
    let mut parse_error: Option<String> = None;
    let mut saved_at: Option<Instant> = None;
    let duration = media.duration;

    update(
        db,
        &job.id,
        Some(((done_until / duration) * 100.0).min(99.0)),
        if finished {
            format!("RapidOCR: lưu {} câu đã quét", segments.len())
        } else if done_until > 0.0 {
            format!("RapidOCR: tiếp tục từ {}", format_time(done_until))
        } else {
            "RapidOCR: chuẩn bị model và quét phụ đề cứng".to_string()
        },
    );

    let outcome: Result<(), String> = (|| {
        if !finished {
            let models = tools_root().join("models").join("rapidocr");
            let device = if ocr.device.trim().is_empty() {
                settings.rapid_ocr_device.trim()
            } else {
                ocr.device.trim()
            };
            let device = if device.is_empty() { "cpu" } else { device };
            let mut on_event_job = job.clone();
            let run_result = {
                let mut on_event = |event: crate::ocr::OcrEvent| match event {
                    crate::ocr::OcrEvent::Progress(progress) => {
                        if progress.is_finite() {
                            update(
                                db,
                                &job.id,
                                Some(progress.clamp(0.0, 99.0)),
                                format!("RapidOCR: {} câu", segments.len()),
                            );
                        }
                    }
                    crate::ocr::OcrEvent::Segment { start: st, end: en, text } => {
                        let trimmed_len = text.trim().chars().count();
                        let valid = st.is_finite()
                            && st >= 0.0
                            && en.is_finite()
                            && en > 0.0
                            && trimmed_len >= 1
                            && trimmed_len <= 20000;
                        if !valid || en <= st || en > duration + 0.1 {
                            parse_error = Some(
                                "RapidOCR trả về nội dung hoặc timestamp không hợp lệ.".into(),
                            );
                            return;
                        }
                        let last_end = segments.last().map(|s| s.end).unwrap_or(done_until);
                        let start = last_end.max(st);
                        let end = en.min(duration);
                        if end <= start + 1e-3 {
                            return;
                        }
                        segments.push(Segment {
                            id: new_id(),
                            start,
                            end,
                            original: text.trim().to_string(),
                            language: ocr.language.clone(),
                            voice: p.dubbing_voice.clone(),
                            ..Default::default()
                        });
                        let now = Instant::now();
                        let should_save = saved_at
                            .map(|t| now.duration_since(t) >= Duration::from_millis(1500))
                            .unwrap_or(true);
                        if should_save {
                            saved_at = Some(now);
                            let value = json!({
                                "end": segments.last().map(|s| s.end).unwrap_or(0.0),
                                "segments": &segments,
                            });
                            let _ = save_checkpoint(db, &mut on_event_job, "ocr", Some(value));
                        }
                    }
                };
                let result = crate::ocr::recognize(
                    &db.asset(&media.file)?,
                    &settings.ffmpeg,
                    &models,
                    &ocr.language,
                    device,
                    ocr.sample_fps,
                    ocr.confidence,
                    duration,
                    &ocr.region,
                    done_until,
                    media.width,
                    media.height,
                    db,
                    &job.id,
                    &mut on_event,
                );
                drop(on_event);
                result
            };
            job = on_event_job;
            let now = Instant::now();
            saved_at = Some(now);
            if !segments.is_empty() {
                let value = json!({
                    "end": segments.last().map(|s| s.end).unwrap_or(0.0),
                    "segments": &segments,
                });
                save_checkpoint(db, &mut job, "ocr", Some(value))?;
            }
            run_result?;
        }
        Ok(())
    })();

    if let Err(e) = outcome {
        if parse_error.is_none() {
            return Err(e);
        }
    }
    if db.is_cancelled(&job.id) {
        return Err("Đã hủy".into());
    }
    if let Some(e) = parse_error {
        return Err(e);
    }
    if segments.is_empty() {
        return Err("Không tìm thấy phụ đề cứng. Kiểm tra vùng quét, ngôn ngữ hoặc giảm độ tin cậy. Phụ đề cũ được giữ nguyên.".into());
    }
    let snapshot_segments = serde_json::to_string(&p.segments).unwrap_or_default();
    let snapshot_file = media.file.clone();
    db.mutate_project(&p.id, |next| {
        let same_file = next
            .media
            .as_ref()
            .map(|m| m.file == snapshot_file)
            .unwrap_or(false);
        if !same_file
            || serde_json::to_string(&next.segments).unwrap_or_default() != snapshot_segments
        {
            return Err(
                "Video hoặc phụ đề đã thay đổi khi OCR đang chạy; kết quả không ghi đè.".into(),
            );
        }
        next.source = ocr.language.clone();
        let voice = next.dubbing_voice.clone();
        let mut updated = segments.clone();
        for s in &mut updated {
            s.voice = voice.clone();
        }
        next.segments = updated;
        Ok(())
    })?;
    save_checkpoint(db, &mut job, "ocr", None)?;
    Ok(())
}

// ---------- Translation ----------
fn translation_job(db: &Db, job: &Job, p_in: &Project) -> Result<(), String> {
    let mut job = job.clone();
    let mut p = p_in.clone();
    // `p` is refreshed after saving translations below; keep it mutable for the
    // retry/refresh flow.
    let ids: Vec<String> = job
        .payload
        .get("ids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let mut completed_order: Vec<String> = job
        .payload
        .get("completedIds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let completed: HashSet<String> = completed_order.iter().cloned().collect();
    let mut context_memory: TranslationContext = job
        .payload
        .get("contextMemory")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let selected: Vec<Segment> = p
        .segments
        .iter()
        .filter(|s| {
            !s.locked
                && !completed.contains(&s.id)
                && (ids.is_empty() || ids.iter().any(|x| x == &s.id))
        })
        .cloned()
        .collect();
    let total = selected.len();
    if total == 0 {
        return Ok(());
    }
    cancelled(db, &job.id)?;
    update(
        db,
        &job.id,
        Some(5.0),
        format!("Đang gửi toàn bộ {} câu cho AI đọc và dịch...", total),
    );
    // Fresh log for this run (retries reuse the old job payload).
    if let Some(obj) = job.payload.as_object_mut() {
        obj.remove("agentLog");
    }
    let payload_base = job.payload.clone();
    let report_job_id = job.id.clone();
    let agent_log = std::cell::RefCell::new(Vec::<Value>::new());
    let report = |kind: &str, text: &str| {
        let trimmed: String = text.trim().chars().take(8000).collect();
        if trimmed.is_empty() {
            return;
        }
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let snapshot = {
            let mut log = agent_log.borrow_mut();
            log.push(json!({"kind": kind, "text": trimmed, "at": at}));
            if log.len() > 400 {
                let drop_n = log.len() - 400;
                log.drain(0..drop_n);
            }
            log.clone()
        };
        let mut payload = payload_base.clone();
        payload["agentLog"] = Value::Array(snapshot);
        let _ = db.set_job_payload(&report_job_id, &payload);
        let short: String = trimmed
            .replace('\n', " ")
            .chars()
            .take(140)
            .collect();
        let _ = db.job_update(
            &report_job_id,
            JobPatch {
                step: Some(short),
                ..Default::default()
            },
        );
    };
    report(
        "read",
        &format!("Bắt đầu tác vụ dịch · {} câu cần xử lý", total),
    );
    let check = || db.is_cancelled(&job.id);
    // Whole-file translation: one request with the complete SRT + prompt. The
    // provider layer only splits automatically when a provider reports that the
    // file is too large for its context window.
    let result = match translation::translate(
        db,
        &p,
        &selected,
        &mut context_memory,
        &check,
        &report,
    ) {
        Ok(r) => r,
        Err(e) => {
            report("err", &format!("Dừng dịch: {}", e));
            job.payload["contextMemory"] =
                serde_json::to_value(&context_memory).unwrap_or(Value::Null);
            job.payload["agentLog"] = Value::Array(agent_log.borrow().clone());
            let _ = db.set_job_payload(&job.id, &job.payload);
            return Err(e);
        }
    };
    cancelled(db, &job.id)?;
    db.mutate_project(&p.id, |next| {
        for s in &mut next.segments {
            let Some(old) = selected.iter().find(|x| x.id == s.id) else {
                continue;
            };
            if !s.locked && old.original == s.original && old.translation == s.translation {
                if let Some(t) = result.get(&s.id) {
                    edit_segment_text(
                        s,
                        SegmentChanges {
                            translation: Some(t.clone()),
                            ..Default::default()
                        },
                    );
                    s.translation_verified = false;
                }
            }
        }
        Ok(())
    })?;
    let mut translated = 0usize;
    for s in &selected {
        if result.contains_key(&s.id) {
            translated += 1;
            if !completed.contains(&s.id) {
                completed_order.push(s.id.clone());
            }
        }
    }
    report(
        "save",
        &format!(
            "Lưu {} câu đã dịch vào dự án{}",
            translated,
            if translated < total {
                format!(" (còn {} câu lỗi)", total - translated)
            } else {
                String::new()
            }
        ),
    );
    job.payload["completedIds"] = json!(completed_order);
    job.payload["contextMemory"] =
        serde_json::to_value(&context_memory).unwrap_or(Value::Null);
    job.payload["agentLog"] = Value::Array(agent_log.borrow().clone());
    db.set_job_payload(&job.id, &job.payload)?;
    let compression_note = if context_memory.compressions > 0 {
        format!(
            " · đã nén ngữ cảnh {} lần ({} token ngữ cảnh)",
            context_memory.compressions, context_memory.context_tokens
        )
    } else {
        String::new()
    };
    if translated < total {
        let missing = total - translated;
        update(
            db,
            &job.id,
            Some(((translated as f64 / total as f64) * 100.0).min(99.0)),
            format!(
                "Đã dịch {}/{} câu · còn {} câu lỗi — bấm Thử lại để dịch tiếp từ đoạn lỗi",
                translated, total, missing
            ),
        );
        return Err(format!(
            "Đã dịch {}/{} câu{}. Còn {} câu bị lỗi — bấm Thử lại để dịch tiếp từ đoạn lỗi.",
            translated, total, compression_note, missing
        ));
    }
    update(
        db,
        &job.id,
        Some(100.0),
        format!(
            "Đã dịch toàn bộ {}/{} câu trong một lượt{}",
            translated, total, compression_note
        ),
    );
    Ok(())
}

// ---------- Dubbing ----------
fn dubbing_job(db: &Db, job: &Job, p: &Project) -> Result<(), String> {
    let ids: Vec<String> = job
        .payload
        .get("ids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    let sorted = ordered_segments(p)?;
    let selected: Vec<Segment> = sorted
        .into_iter()
        .filter(|s| ids.is_empty() || ids.iter().any(|x| x == &s.id))
        .map(|s| {
            let mut owned = s.clone();
            owned.voice = tts::effective_voice(&settings, p, s);
            owned
        })
        .collect();
    let total = selected.len();
    let mut failed: Vec<String> = Vec::new();
    let mut reused = 0usize;
    for (i, s) in selected.iter().enumerate() {
        cancelled(db, &job.id)?;
        let text = speech_text(s);
        if text.trim().is_empty() {
            continue;
        }
        if has_dubbing(s) && file_exists(db, &s.audio) {
            reused += 1;
            update(
                db,
                &job.id,
                Some(((i + 1) as f64 / total as f64) * 100.0),
                format!(
                    "Piper: {}/{} · dùng lại {} câu đã xong",
                    i + 1,
                    total,
                    reused
                ),
            );
            continue;
        }
        let check = || db.is_cancelled(&job.id);
        let generated = match tts::synchronize_speech(db, p, s, &job.id, &check) {
            Ok(g) => g,
            Err(e) => {
                if e == "Đã hủy" {
                    return Err(e);
                }
                failed.push(format!("{}: {}", s.id, e));
                continue;
            }
        };
        cancelled(db, &job.id)?;
        let s_fp = tts_fingerprint(s);
        let s_window = speech_window(p, s);
        db.mutate_project(&p.id, |next| {
            let Some(pos) = next.segments.iter().position(|x| x.id == s.id) else {
                return Err(format!(
                    "Segment {} đã thay đổi trong khi tạo TTS; hãy tạo lại.",
                    s.id
                ));
            };
            let matches = {
                let current = &next.segments[pos];
                let mut normalized = current.clone();
                normalized.voice = tts::effective_voice(&settings, next, current);
                let c_window = speech_window(next, current);
                tts_fingerprint(&normalized) == s_fp
                    && c_window.start == s_window.start
                    && c_window.end == s_window.end
                    && c_window.duration == s_window.duration
            };
            if !matches {
                return Err(format!(
                    "Segment {} đã thay đổi trong khi tạo TTS; hãy tạo lại.",
                    s.id
                ));
            }
            let current = &mut next.segments[pos];
            current.voice = generated.voice.clone();
            current.tts_text = generated.tts_text.clone();
            current.translation = generated.translation.clone();
            current.subtitle = generated.subtitle.clone();
            current.translation_verified = generated.translation_verified;
            current.audio = generated.audio.clone();
            current.audio_duration = generated.audio_duration;
            current.audio_fingerprint = generated.audio_fingerprint.clone();
            current.audio_timing = generated.audio_timing.clone();
            Ok(())
        })?;
        update(
            db,
            &job.id,
            Some(((i + 1) as f64 / total as f64) * 100.0),
            format!("Piper: {}/{}", i + 1, total),
        );
    }
    if !failed.is_empty() {
        return Err(format!(
            "{} câu chưa tạo được: {}",
            failed.len(),
            failed.join(" | ")
        ));
    }
    Ok(())
}

// ---------- Trim / cut video ----------
fn trim_job(db: &Arc<Db>, job: &Job, p: &Project) -> Result<(), String> {
    let media = p
        .media
        .clone()
        .ok_or_else(|| "Chưa có media để cắt video.".to_string())?;
    let opts: TrimOptions = match job.payload.get("trim") {
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|_| "Tùy chọn cắt video không hợp lệ.".to_string())?,
        None => TrimOptions::default(),
    };
    update(db, &job.id, Some(0.0), "Bắt đầu cắt video");
    let result = render::trim_video(db, &media, &opts, &job.id)?;
    cancelled(db, &job.id)?;
    db.job_update(
        &job.id,
        JobPatch {
            result: Some(result),
            ..Default::default()
        },
    )?;
    Ok(())
}

// ---------- Execute ----------
fn execute(db: &Arc<Db>, job: &Job) -> Result<(), String> {
    let p = db.get_project(&job.project_id)?;
    match job.kind.as_str() {
        "import" => import_media(db, job, &p),
        "recognition" => recognize(db, job, &p),
        "translation" => translation_job(db, job, &p),
        "dubbing" => dubbing_job(db, job, &p),
        "trim" => trim_job(db, job, &p),
        "export" => {
            let frozen: Project = job
                .payload
                .get("project")
                .and_then(|v| serde_json::from_value::<Project>(v.clone()).ok())
                .unwrap_or_else(|| p.clone());
            let options: ExportOptions = match job.payload.get("options") {
                Some(v) => serde_json::from_value(v.clone())
                    .map_err(|_| "Tùy chọn xuất không hợp lệ".to_string())?,
                None => ExportOptions::default(),
            };
            let result = crate::export::ExportEngine::run(db, &frozen, &options, &job.id)?;
            cancelled(db, &job.id)?;
            db.job_update(
                &job.id,
                JobPatch {
                    result: Some(result),
                    ..Default::default()
                },
            )?;
            Ok(())
        }
        _ => Err("Loại job không được hỗ trợ".into()),
    }
}

fn redact(db: &Db, message: &str) -> String {
    let secret = db
        .get_settings(true)
        .ok()
        .and_then(|s| s.api_key)
        .unwrap_or_default();
    if secret.is_empty() {
        message.to_string()
    } else {
        message.replace(&secret, "[REDACTED]")
    }
}

pub fn start_worker(db: Arc<Db>) {
    let _ = db.fail_interrupted_jobs();
    // Big stack: giữ an toàn cho worker xử lý media/FFmpeg và các thư viện native.
    let _ = std::thread::Builder::new()
        .name("qcut-worker".into())
        .stack_size(128 * 1024 * 1024)
        .spawn(move || loop {
            match db.claim_next_job() {
                Ok(Some(job)) => {
                    let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        execute(&db, &job)
                    })) {
                        Ok(r) => r,
                        Err(p) => {
                            let msg = p
                                .downcast_ref::<&str>()
                                .map(|s| s.to_string())
                                .or_else(|| p.downcast_ref::<String>().cloned())
                                .unwrap_or_else(|| "panic".into());
                            Err(format!("Lỗi nội bộ: {}", msg))
                        }
                    };
                    match result {
                        Ok(()) => {
                            if !db.is_cancelled(&job.id) {
                                let _ = db.job_update(
                                    &job.id,
                                    JobPatch {
                                        status: Some("completed".into()),
                                        progress: Some(100.0),
                                        step: Some("Hoàn thành".into()),
                                        ..Default::default()
                                    },
                                );
                            }
                        }
                        Err(e) => {
                            let status = db
                                .get_job(&job.id)
                                .ok()
                                .flatten()
                                .map(|j| j.status)
                                .unwrap_or_default();
                            if status != "cancelled" {
                                let mut message = if e.trim().is_empty() {
                                    "Tác vụ thất bại".to_string()
                                } else {
                                    redact(&db, &e)
                                };
                                if matches!(
                                    job.kind.as_str(),
                                    "recognition" | "translation" | "dubbing"
                                ) {
                                    message.push_str(
                                        " — bấm Thử lại để tiếp tục từ phần đã xong.",
                                    );
                                }
                                let _ = db.job_update(
                                    &job.id,
                                    JobPatch {
                                        status: Some("failed".into()),
                                        error: Some(message),
                                        ..Default::default()
                                    },
                                );
                            }
                        }
                    }
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(200)),
                Err(_) => std::thread::sleep(Duration::from_millis(1000)),
            }
        });
}

#[allow(dead_code)]
fn _unused(_: &Path) {}
