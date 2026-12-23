//! Cấu hình engine xuất: preset nhanh và kế hoạch luồng CPU.

use crate::model::ExportOptions;

/// Kế hoạch số luồng cho filter graph và encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadPlan {
    pub filter_threads: usize,
    pub encoder_threads: usize,
    pub auto: bool,
}

/// Chia luồng theo số nhân CPU thực tế; `options.threads > 0` cho phép ép thủ công.
pub fn thread_plan(options: &ExportOptions, hardware_encoder: bool) -> ThreadPlan {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 64);
    if options.threads.is_finite() && options.threads > 0.5 {
        let enc = (options.threads.round() as i64).clamp(1, 64) as usize;
        let filt = if hardware_encoder {
            (enc / 2).clamp(1, 8)
        } else {
            ((enc + 1) / 2).clamp(1, 16)
        };
        return ThreadPlan {
            filter_threads: filt,
            encoder_threads: enc,
            auto: false,
        };
    }
    if hardware_encoder {
        ThreadPlan {
            filter_threads: (cores / 2).clamp(1, 8),
            encoder_threads: (cores / 2).clamp(1, 4),
            auto: true,
        }
    } else {
        ThreadPlan {
            filter_threads: (cores / 2).clamp(1, 8),
            encoder_threads: cores.clamp(1, 32),
            auto: true,
        }
    }
}

/// Preset xuất nhanh cho UI.
#[derive(Clone, Copy, Debug)]
pub struct ExportPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub codec: &'static str,
    /// "1080" | "720" | "480" | "source" | "custom"
    pub resolution: &'static str,
    pub width: f64,
    pub height: f64,
    pub fps: &'static str,
    pub quality: f64,
    pub preset: &'static str,
    pub audio_bitrate: f64,
}

pub const PRESETS: &[ExportPreset] = &[
    ExportPreset {
        id: "balanced1080",
        label: "1080p cân bằng",
        description: "H.264 · 1080p · CRF 23 · preset medium",
        codec: "h264",
        resolution: "1080",
        width: 0.0,
        height: 0.0,
        fps: "original",
        quality: 23.0,
        preset: "medium",
        audio_bitrate: 192.0,
    },
    ExportPreset {
        id: "fast1080",
        label: "1080p nhanh",
        description: "H.264 · 1080p · CRF 23 · preset veryfast",
        codec: "h264",
        resolution: "1080",
        width: 0.0,
        height: 0.0,
        fps: "original",
        quality: 23.0,
        preset: "veryfast",
        audio_bitrate: 160.0,
    },
    ExportPreset {
        id: "quality1080",
        label: "1080p chất lượng cao",
        description: "H.264 · 1080p · CRF 18 · preset slow",
        codec: "h264",
        resolution: "1080",
        width: 0.0,
        height: 0.0,
        fps: "original",
        quality: 18.0,
        preset: "slow",
        audio_bitrate: 256.0,
    },
    ExportPreset {
        id: "hevc1080",
        label: "1080p H.265 nhỏ gọn",
        description: "H.265 · 1080p · CRF 26 · preset medium",
        codec: "h265",
        resolution: "1080",
        width: 0.0,
        height: 0.0,
        fps: "original",
        quality: 26.0,
        preset: "medium",
        audio_bitrate: 160.0,
    },
    ExportPreset {
        id: "uhd4k",
        label: "4K H.265",
        description: "H.265 · 3840×2160 · CRF 24 · preset medium",
        codec: "h265",
        resolution: "custom",
        width: 3840.0,
        height: 2160.0,
        fps: "original",
        quality: 24.0,
        preset: "medium",
        audio_bitrate: 192.0,
    },
];

fn even_round(v: f64) -> f64 {
    ((v / 2.0).round() * 2.0).max(2.0)
}

/// Áp preset vào `ExportOptions`, giữ nguyên tỉ lệ canvas khi chọn 1080/720/480.
/// Trả về `true` nếu tìm thấy preset.
pub fn apply_preset(
    options: &mut ExportOptions,
    preset_id: &str,
    canvas_w: f64,
    canvas_h: f64,
) -> bool {
    let Some(p) = PRESETS.iter().find(|p| p.id == preset_id) else {
        return false;
    };
    options.codec = p.codec.to_string();
    options.resolution = p.resolution.to_string();
    options.fps = p.fps.to_string();
    options.quality = p.quality;
    options.preset = p.preset.to_string();
    options.audio_bitrate = p.audio_bitrate;
    let aspect = if canvas_h > 0.0 {
        canvas_w / canvas_h
    } else {
        16.0 / 9.0
    };
    let aspect = if aspect.is_finite() && aspect > 0.05 {
        aspect
    } else {
        16.0 / 9.0
    };
    match p.resolution {
        "1080" => {
            options.height = 1080.0;
            options.width = even_round(1080.0 * aspect);
        }
        "720" => {
            options.height = 720.0;
            options.width = even_round(720.0 * aspect);
        }
        "480" => {
            options.height = 480.0;
            options.width = even_round(480.0 * aspect);
        }
        "source" => {
            options.width = even_round(if canvas_w > 0.0 { canvas_w } else { 1920.0 });
            options.height = even_round(if canvas_h > 0.0 { canvas_h } else { 1080.0 });
        }
        "custom" => {
            options.width = p.width.max(2.0);
            options.height = p.height.max(2.0);
        }
        _ => {}
    }
    true
}

pub const SOFTWARE_PRESETS: &[&str] = &[
    "ultrafast",
    "superfast",
    "veryfast",
    "faster",
    "fast",
    "medium",
    "slow",
    "slower",
    "veryslow",
];

/// Chuẩn hóa preset software; giá trị lạ quay về `medium`.
pub fn normalize_preset(value: &str) -> String {
    let v = value.trim().to_lowercase();
    if SOFTWARE_PRESETS.contains(&v.as_str()) {
        v
    } else {
        "medium".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ExportOptions;

    #[test]
    fn thread_plan_is_bounded_and_respects_manual_value() {
        let mut o = ExportOptions::default();
        o.threads = 0.0;
        let auto = thread_plan(&o, false);
        assert!(auto.auto);
        assert!(auto.encoder_threads >= 1);
        assert!(auto.filter_threads >= 1 && auto.filter_threads <= 16);
        o.threads = 6.0;
        let manual = thread_plan(&o, false);
        assert!(!manual.auto);
        assert_eq!(manual.encoder_threads, 6);
        assert_eq!(manual.filter_threads, 3);
        let hw = thread_plan(&o, true);
        assert_eq!(hw.encoder_threads, 6);
        assert_eq!(hw.filter_threads, 3);
    }

    #[test]
    fn preset_applies_codec_and_keeps_aspect() {
        let mut o = ExportOptions::default();
        assert!(apply_preset(&mut o, "hevc1080", 1920.0, 1080.0));
        assert_eq!(o.codec, "h265");
        assert_eq!(o.height, 1080.0);
        assert_eq!(o.width, 1920.0);
        assert_eq!(o.preset, "medium");
        assert!(apply_preset(&mut o, "uhd4k", 1920.0, 1080.0));
        assert_eq!((o.width, o.height), (3840.0, 2160.0));
        assert!(!apply_preset(&mut o, "missing", 1920.0, 1080.0));
    }

    #[test]
    fn preset_keeps_vertical_aspect_ratio() {
        let mut o = ExportOptions::default();
        assert!(apply_preset(&mut o, "balanced1080", 1080.0, 1920.0));
        assert_eq!(o.height, 1080.0);
        assert_eq!(o.width, 608.0);
    }
}
