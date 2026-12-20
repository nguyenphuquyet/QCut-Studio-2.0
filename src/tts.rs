use std::fs;
use std::path::Path;

use serde_json::json;

use crate::db::Db;
use crate::model::*;
use crate::process::{self, resolve_tools, RunOptions};
use crate::translation;

#[derive(Clone, Debug)]
pub struct SpeechPadding {
    pub start_sample: i64,
    pub end_sample: i64,
    pub duration: f64,
    pub removed_leading: f64,
    pub removed_trailing: f64,
}
impl SpeechPadding {
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "startSample": self.start_sample,
            "endSample": self.end_sample,
            "duration": self.duration,
            "removedLeading": self.removed_leading,
            "removedTrailing": self.removed_trailing,
        })
    }
}

struct Rendered {
    file: String,
    duration: f64,
    speed: f64,
    fits: bool,
}

const SILENCE: f32 = 1e-4;
const KEEP_LEADING: f64 = 0.02;
const KEEP_TRAILING: f64 = 0.05;

pub fn speech_padding(
    db: &Db,
    file: &str,
    pcm: &Path,
    job_id: &str,
) -> Result<SpeechPadding, String> {
    let s = resolve_tools(db.get_settings(false)?, &db.root);
    let args = vec![
        "-y".into(),
        "-i".into(),
        db.asset(file)?.to_string_lossy().to_string(),
        "-map".into(),
        "0:a:0".into(),
        "-ar".into(),
        AUDIO_RATE.to_string(),
        "-ac".into(),
        "2".into(),
        "-f".into(),
        "f32le".into(),
        pcm.to_string_lossy().to_string(),
    ];
    process::run(
        db,
        &s.ffmpeg,
        &args,
        RunOptions {
            job_id: Some(job_id),
            ..Default::default()
        },
    )?;
    let data = fs::read(pcm).map_err(|e| e.to_string())?;
    if data.len() % 8 != 0 || data.is_empty() {
        return Err("Raw TTS PCM không hợp lệ".into());
    }
    let frames = (data.len() / 8) as i64;
    let silent = |i: i64| -> bool {
        let idx = (i * 8) as usize;
        let l = f32::from_le_bytes([data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]);
        let r = f32::from_le_bytes([
            data[idx + 4],
            data[idx + 5],
            data[idx + 6],
            data[idx + 7],
        ]);
        l.abs() < SILENCE && r.abs() < SILENCE
    };
    let mut first = 0i64;
    let mut last = frames;
    while first < last && silent(first) {
        first += 1;
    }
    if first == last {
        return Err("Raw TTS chỉ có silence; hãy kiểm tra TTS generation.".into());
    }
    while last > first && silent(last - 1) {
        last -= 1;
    }
    let leading = (first - (KEEP_LEADING * AUDIO_RATE as f64).round() as i64).max(0);
    let trailing = (frames - last - (KEEP_TRAILING * AUDIO_RATE as f64).round() as i64).max(0);
    let start_sample = if (leading as f64) > 0.005 * AUDIO_RATE as f64 {
        leading
    } else {
        0
    };
    let end_sample = frames
        - if (trailing as f64) > 0.005 * AUDIO_RATE as f64 {
            trailing
        } else {
            0
        };
    Ok(SpeechPadding {
        start_sample,
        end_sample,
        duration: (end_sample - start_sample) as f64 / AUDIO_RATE as f64,
        removed_leading: start_sample as f64 / AUDIO_RATE as f64,
        removed_trailing: (frames - end_sample) as f64 / AUDIO_RATE as f64,
    })
}

pub fn tempo_filter(speed: f64) -> String {
    let mut parts: Vec<String> = Vec::new();
    // atempo của FFmpeg chỉ nhận 0.5..=100 trong một bước.
    let mut rest = speed.max(0.5);
    while rest > 2.0 {
        parts.push("atempo=2".into());
        rest /= 2.0;
    }
    parts.push(format!("atempo={}", rest));
    parts.join(",")
}

fn probe_duration(db: &Db, ffprobe: &str, path: &Path) -> Result<f64, String> {
    let info = process::probe(db, ffprobe, path)?;
    Ok(info
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| d.as_f64()))
        .unwrap_or(0.0))
}

/// Resolve the voice for a segment: explicit segment override, then the
/// project voice, then the global Piper default from Settings.
pub fn effective_voice(settings: &Settings, p: &Project, segment: &Segment) -> String {
    let seg = segment.voice.trim();
    if !seg.is_empty() {
        return seg.to_string();
    }
    let project = p.dubbing_voice.trim();
    if !project.is_empty() {
        return project.to_string();
    }
    settings.piper_model.trim().to_string()
}

/// Raw Piper synthesis: returns (asset file name, duration).
pub fn synthesize_piper(
    db: &Db,
    segment: &Segment,
    job_id: &str,
) -> Result<(String, f64), String> {
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    let voice = if segment.voice.trim().is_empty() {
        settings.piper_model.clone()
    } else {
        segment.voice.trim().to_string()
    };
    if voice.is_empty() {
        return Err("Chưa cấu hình model Piper (.onnx) trong Settings".into());
    }
    let text = speech_text(segment);
    if text.trim().is_empty() {
        return Err("TTS Text trống".into());
    }
    let file = format!("{}.wav", new_id());
    let args = vec![
        "--model".into(),
        voice,
        "--output_file".into(),
        db.asset(&file)?.to_string_lossy().to_string(),
        "--length_scale".into(),
        "1".into(),
    ];
    process::run(
        db,
        &settings.piper,
        &args,
        RunOptions {
            job_id: Some(job_id),
            input: Some(&text),
            ..Default::default()
        },
    )?;
    let info = process::probe(db, &settings.ffprobe, &db.asset(&file)?)?;
    let duration = info
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| d.as_f64()))
        .unwrap_or(0.0);
    Ok((file, duration))
}

#[allow(clippy::too_many_arguments)]
fn render_at_speed(
    db: &Db,
    ffmpeg: &str,
    ffprobe: &str,
    pcm: &Path,
    padding: &SpeechPadding,
    target: f64,
    start_speed: f64,
    max_speed: f64,
    job_id: &str,
    check: &dyn Fn() -> bool,
) -> Result<Rendered, String> {
    let mut speed = start_speed;
    let mut used = speed;
    let mut file = String::new();
    let mut duration = f64::INFINITY;
    let mut pass = 0;
    while pass < 4 && speed <= max_speed + 1e-9 {
        pass += 1;
        used = speed;
        let out = format!("{}.wav", new_id());
        if check() {
            return Err("Đã hủy".into());
        }
        let af = format!(
            "atrim=start_sample={}:end_sample={},asetpts=PTS-STARTPTS,{}asetpts=N/SR/TB",
            padding.start_sample,
            padding.end_sample,
            if (speed - 1.0).abs() < f64::EPSILON {
                String::new()
            } else {
                format!("apad=pad_dur={},{},", TEMPO_PAD, tempo_filter(speed))
            }
        );
        let args = vec![
            "-y".into(),
            "-f".into(),
            "f32le".into(),
            "-ar".into(),
            AUDIO_RATE.to_string(),
            "-ac".into(),
            "2".into(),
            "-i".into(),
            pcm.to_string_lossy().to_string(),
            "-map".into(),
            "0:a:0".into(),
            "-af".into(),
            af,
            "-ac".into(),
            "2".into(),
            "-c:a".into(),
            "pcm_s16le".into(),
            db.asset(&out)?.to_string_lossy().to_string(),
        ];
        process::run(
            db,
            ffmpeg,
            &args,
            RunOptions {
                job_id: Some(job_id),
                ..Default::default()
            },
        )?;
        if !file.is_empty() {
            let _ = fs::remove_file(db.asset(&file)?);
        }
        file = out;
        duration = probe_duration(db, ffprobe, &db.asset(&file)?)?;
        if !duration.is_finite() || duration <= 0.0 {
            return Err("Processed TTS không hợp lệ".into());
        }
        if duration <= target {
            return Ok(Rendered {
                file,
                duration,
                speed: used,
                fits: true,
            });
        }
        if speed >= max_speed {
            break;
        }
        speed = (speed * (duration + 0.012) / target).min(max_speed);
    }
    Ok(Rendered {
        file,
        duration,
        speed: used,
        fits: false,
    })
}

pub fn synchronize_speech(
    db: &Db,
    p: &Project,
    source: &Segment,
    job_id: &str,
    check: &dyn Fn() -> bool,
) -> Result<Segment, String> {
    let settings = resolve_tools(db.get_settings(false)?, &db.root);
    let mut s = source.clone();
    s.voice = effective_voice(&settings, p, source);
    let preferred = speech_window_preferred(p, source);
    let extended = speech_window(p, source);
    if extended.start < 0.0 || extended.duration <= 0.0 {
        return Err(format!(
            "Segment {}: không có khoảng thời gian hợp lệ cho TTS.",
            s.id
        ));
    }
    let log_dir = db
        .root
        .join("audio-diagnostics")
        .join(format!("{}-{}", job_id, new_id()));
    fs::create_dir_all(&log_dir).map_err(|e| e.to_string())?;
    let mut allow_shorten = true;

    let mut retry_count: i64 = 0;
    loop {
        if check() {
            return Err("Đã hủy".into());
        }
        let raw_segment = Segment {
            speed: 1.0,
            ..s.clone()
        };
        let (raw_file, raw_duration) = synthesize_piper(db, &raw_segment, job_id)?;
        if check() {
            return Err("Đã hủy".into());
        }
        if !raw_duration.is_finite() || raw_duration <= 0.0 {
            return Err(format!("Segment {}: raw TTS không hợp lệ.", s.id));
        }
        let pcm = log_dir.join(format!("{}-{}.f32le", s.id, retry_count));
        let inner: Result<Segment, String> = (|| {
            let padding = speech_padding(db, &raw_file, &pcm, job_id)?;
            let dur = padding.duration;
            let max_speed = if s.speed > 2.0 {
                s.speed
            } else {
                MAX_TTS_SPEED
            };
            let window = if preferred.duration > 0.0
                && dur / preferred.duration <= max_speed
            {
                preferred.clone()
            } else {
                extended.clone()
            };
            let required_speed = dur / window.duration;
            // Giọng tự nhiên ngắn hơn phụ đề: làm chậm để kéo dài vừa hết thời lượng câu
            // (chỉ tính tới cuối phụ đề, không mượn thêm thời gian của câu sau).
            // Tốc độ câu < 1.0 do người dùng đặt = cho phép chậm hơn mức mặc định.
            let slow_floor = if s.speed >= 0.5 && s.speed < 1.0 {
                s.speed
            } else {
                MIN_TTS_SPEED
            };
            let fill_speed = || -> f64 {
                let target = (preferred.duration - FIT_MARGIN).max(0.05);
                ((dur + TEMPO_PAD) / target).clamp(slow_floor, 1.0)
            };
            let start_for = |w: &SpeechWindow| -> f64 {
                if s.speed > 2.0 {
                    s.speed.max(dur / w.duration)
                } else if dur <= w.duration {
                    if preferred.duration > 0.0 && dur < preferred.duration {
                        fill_speed()
                    } else {
                        1.0
                    }
                } else {
                    1.0f64.max(MAX_TTS_SPEED.min(s.speed)).max(dur / w.duration)
                }
            };

            let finish = |mut s: Segment,
                          r: &Rendered,
                          win: &SpeechWindow,
                          padding: &SpeechPadding,
                          retry_count: i64|
             -> Result<Segment, String> {
                let overlap = (r.duration - win.duration).max(0.0);
                let log = json!({
                    "stage": "audio processing",
                    "segmentId": s.id,
                    "originalText": source.original,
                    "translatedText": speech_text(&s),
                    "start": s.start,
                    "end": s.end,
                    "targetDuration": s.end - s.start,
                    "availableDuration": win.duration,
                    "extendedDuration": extended.duration,
                    "rawTtsDuration": raw_duration,
                    "finalTtsDuration": r.duration,
                    "padding": padding.to_json(),
                    "requiredSpeed": dur / win.duration,
                    "appliedSpeed": r.speed,
                    "delayMs": extended.start * 1000.0,
                    "audioFile": r.file,
                    "rawFile": raw_file,
                    "retryCount": retry_count,
                    "overlap": overlap,
                });
                let _ = fs::write(
                    log_dir.join(format!("{}-{}.json", s.id, retry_count)),
                    serde_json::to_string_pretty(&log).unwrap_or_default(),
                );
                s.audio = r.file.clone();
                s.audio_duration = r.duration;
                s.audio_fingerprint = tts_fingerprint(&s);
                s.audio_timing = Some(AudioTiming {
                    raw_file: raw_file.clone(),
                    raw_tts_duration: raw_duration,
                    required_speed: dur / win.duration,
                    applied_speed: r.speed,
                    retry_count,
                });
                Ok(s)
            };

            let fallback = || -> Result<Segment, String> {
                let need = dur / extended.duration;
                if need > ABSOLUTE_TTS_SPEED {
                    return Err(format!(
                        "Segment {}: cần tốc độ {:.1}x (tối đa {}x) để vừa {:.2}s. Hãy kéo dài timestamp hoặc rút gọn bản dịch bằng tay.",
                        s.id, need, ABSOLUTE_TTS_SPEED, extended.duration
                    ));
                }
                let r = render_at_speed(
                    db,
                    &settings.ffmpeg,
                    &settings.ffprobe,
                    &pcm,
                    &padding,
                    extended.duration,
                    start_for(&extended),
                    ABSOLUTE_TTS_SPEED.max(s.speed),
                    job_id,
                    check,
                )?;
                if !r.fits {
                    if !r.file.is_empty() {
                        let _ = fs::remove_file(db.asset(&r.file)?);
                    }
                    return Err(format!(
                        "Segment {}: không vừa timestamp dù đã tăng tốc tới {}x.",
                        s.id, ABSOLUTE_TTS_SPEED
                    ));
                }
                finish(s.clone(), &r, &extended, &padding, retry_count)
            };

            if required_speed <= max_speed {
                let r = render_at_speed(
                    db,
                    &settings.ffmpeg,
                    &settings.ffprobe,
                    &pcm,
                    &padding,
                    window.duration,
                    start_for(&window),
                    max_speed,
                    job_id,
                    check,
                )?;
                if r.fits {
                    return finish(s.clone(), &r, &window, &padding, retry_count);
                }
                if !r.file.is_empty() {
                    let _ = fs::remove_file(db.asset(&r.file)?);
                }
            }

            if retry_count >= 3 || !allow_shorten {
                return fallback();
            }
            if check() {
                return Err("Đã hủy".into());
            }
            let text = match translation::shorten_translation(
                db,
                p,
                &s,
                &speech_text(&s),
                extended.duration,
                dur,
                check,
            ) {
                Ok(t) => t,
                Err(e) if e == "Đã hủy" => return Err(e),
                Err(_) => String::new(),
            };
            if text.trim().is_empty() {
                allow_shorten = false;
                return fallback();
            }
            s.tts_text = text.clone();
            s.translation = text.clone();
            if !s.subtitle.is_empty() {
                s.subtitle = text;
            }
            s.translation_verified = false;
            // Signal caller to retry with the shortened text.
            Err("__retry_shorten__".into())
        })();
        let _ = fs::remove_file(&pcm);
        match inner {
            Ok(result) => return Ok(result),
            Err(e) if e == "__retry_shorten__" => {
                retry_count += 1;
                continue;
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempo_filter_builds_valid_ffmpeg_chain() {
        assert_eq!(tempo_filter(1.0), "atempo=1");
        assert_eq!(tempo_filter(0.5), "atempo=0.5");
        assert_eq!(tempo_filter(3.0), "atempo=2,atempo=1.5");
        assert_eq!(tempo_filter(4.0), "atempo=2,atempo=2");
        // FFmpeg atempo rejects values below 0.5 in a single step.
        assert_eq!(tempo_filter(0.1), "atempo=0.5");
    }

    #[test]
    fn effective_voice_priority() {
        let settings = Settings {
            piper_model: "global.onnx".into(),
            ..Default::default()
        };
        let mut project = Project::default();
        project.dubbing_voice = "project.onnx".into();
        let mut segment = Segment::default();

        assert_eq!(effective_voice(&settings, &project, &segment), "project.onnx");
        segment.voice = "segment.onnx".into();
        assert_eq!(effective_voice(&settings, &project, &segment), "segment.onnx");
        project.dubbing_voice.clear();
        assert_eq!(effective_voice(&settings, &project, &segment), "segment.onnx");
        segment.voice.clear();
        assert_eq!(effective_voice(&settings, &project, &segment), "global.onnx");
    }

    #[test]
    fn speech_padding_json_shape() {
        let padding = SpeechPadding {
            start_sample: 480,
            end_sample: 24000,
            duration: 0.49,
            removed_leading: 0.01,
            removed_trailing: 0.02,
        };
        let value = padding.to_json();
        assert_eq!(value["startSample"], 480);
        assert_eq!(value["endSample"], 24000);
        assert_eq!(value["removedLeading"], 0.01);
    }
}
