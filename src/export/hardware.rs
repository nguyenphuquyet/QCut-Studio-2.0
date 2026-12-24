//! Dò năng lực phần cứng thật lúc chạy bằng cách gọi chính FFmpeg đang dùng.
//!
//! Không suy đoán theo tên GPU/CPU: mỗi encoder ứng viên chỉ được đánh dấu
//! `available = true` sau khi FFmpeg khởi tạo và encode thử vài frame vào null.
//! Decoder phần cứng được probe trên chính file media sắp xuất (có cache).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::process;

/// Thiết bị render VAAPI mặc định trên Linux.
pub const VAAPI_DEVICE_DEFAULT: &str = "/dev/dri/renderD128";

/// Trả về thiết bị VAAPI đầu tiên tồn tại (Linux); `None` trên nền tảng khác.
pub fn vaapi_device() -> Option<&'static str> {
    const CANDIDATES: &[&str] = &[VAAPI_DEVICE_DEFAULT, "/dev/dri/renderD129"];
    CANDIDATES
        .iter()
        .copied()
        .find(|path| Path::new(path).exists())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct EncoderProbe {
    pub name: String,
    /// "h264" | "h265" | "av1"
    pub codec: String,
    /// "nvidia" | "intel" | "amd" | "apple" | "vaapi"
    pub vendor: String,
    pub available: bool,
    pub detail: String,
}

impl Default for EncoderProbe {
    fn default() -> Self {
        Self {
            name: String::new(),
            codec: String::new(),
            vendor: String::new(),
            available: false,
            detail: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct HardwareCapabilities {
    pub ffmpeg: String,
    /// Các phương thức tăng tốc mà bản FFmpeg báo cáo (`ffmpeg -hwaccels`).
    /// Đây là năng lực của bản build, chưa phải xác nhận thiết bị chạy được.
    pub hwaccels: Vec<String>,
    /// Kết quả probe thực tế từng encoder phần cứng có trong bản FFmpeg.
    pub encoders: Vec<EncoderProbe>,
    /// Encoder phần mềm có sẵn (libx264, libx265...).
    pub software_encoders: Vec<String>,
    /// Đã probe `libx265 -profile:v main10` với đầu vào 10-bit thành công chưa.
    pub h265_10bit: bool,
    /// Encoder AV1 phần mềm đã probe thành công ("libsvtav1" / "libaom-av1" / rỗng).
    pub av1_encoder: String,
    pub probed: bool,
    pub note: String,
}

struct Candidate {
    name: &'static str,
    codec: &'static str,
    vendor: &'static str,
    vaapi: bool,
}

const ENCODER_CANDIDATES: &[Candidate] = &[
    Candidate {
        name: "h264_nvenc",
        codec: "h264",
        vendor: "nvidia",
        vaapi: false,
    },
    Candidate {
        name: "hevc_nvenc",
        codec: "h265",
        vendor: "nvidia",
        vaapi: false,
    },
    Candidate {
        name: "av1_nvenc",
        codec: "av1",
        vendor: "nvidia",
        vaapi: false,
    },
    Candidate {
        name: "h264_qsv",
        codec: "h264",
        vendor: "intel",
        vaapi: false,
    },
    Candidate {
        name: "hevc_qsv",
        codec: "h265",
        vendor: "intel",
        vaapi: false,
    },
    Candidate {
        name: "av1_qsv",
        codec: "av1",
        vendor: "intel",
        vaapi: false,
    },
    Candidate {
        name: "h264_amf",
        codec: "h264",
        vendor: "amd",
        vaapi: false,
    },
    Candidate {
        name: "hevc_amf",
        codec: "h265",
        vendor: "amd",
        vaapi: false,
    },
    Candidate {
        name: "av1_amf",
        codec: "av1",
        vendor: "amd",
        vaapi: false,
    },
    Candidate {
        name: "h264_videotoolbox",
        codec: "h264",
        vendor: "apple",
        vaapi: false,
    },
    Candidate {
        name: "hevc_videotoolbox",
        codec: "h265",
        vendor: "apple",
        vaapi: false,
    },
    Candidate {
        name: "h264_vaapi",
        codec: "h264",
        vendor: "vaapi",
        vaapi: true,
    },
    Candidate {
        name: "hevc_vaapi",
        codec: "h265",
        vendor: "vaapi",
        vaapi: true,
    },
];

fn str_args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn parse_hwaccels(out: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for line in out.lines() {
        let t = line.trim();
        if t.is_empty() || t.ends_with(':') {
            continue;
        }
        let name = t
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if name.is_empty() || name.contains(':') {
            continue;
        }
        if !list.contains(&name) {
            list.push(name);
        }
    }
    list
}

fn parse_encoder_names(out: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in out.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() < 2 {
            continue;
        }
        let flags = toks[0];
        if flags.len() < 6 {
            continue;
        }
        let is_media = flags.starts_with('V') || flags.starts_with('A') || flags.starts_with('S');
        if !is_media {
            continue;
        }
        let name = toks[1];
        if !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_string());
        }
    }
    names
}

fn tail_detail(error: &str) -> String {
    let cleaned: String = error
        .lines()
        .rev()
        .take(3)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" | ");
    let short: String = cleaned.chars().take(280).collect();
    if short.trim().is_empty() {
        "Khởi tạo thất bại".into()
    } else {
        short
    }
}

/// Probe thật một encoder: encode vài frame lavfi vào null.
fn probe_encoder(ffmpeg: &str, c: &Candidate) -> (bool, String) {
    let mut args: Vec<String> = str_args(&["-hide_banner", "-v", "error"]);
    if c.vaapi {
        let Some(dev) = vaapi_device() else {
            return (
                false,
                format!("Không có thiết bị VAAPI ({})", VAAPI_DEVICE_DEFAULT),
            );
        };
        args.push("-vaapi_device".into());
        args.push(dev.to_string());
    }
    args.extend(str_args(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x144:r=30:d=0.4",
    ]));
    if c.vaapi {
        args.extend(str_args(&["-vf", "format=nv12,hwupload"]));
    }
    args.extend(str_args(&["-frames:v", "5", "-c:v", c.name, "-f", "null", "-"]));
    match process::run_plain(ffmpeg, &args, None, Some(Duration::from_secs(20))) {
        Ok(_) => (true, "Đã khởi tạo và encode thử thành công".into()),
        Err(e) => (false, tail_detail(&e)),
    }
}

/// Dò năng lực thật (không cache). Không bao giờ panic; lỗi FFmpeg được ghi vào `note`.
pub fn detect(ffmpeg: &str) -> HardwareCapabilities {
    let mut caps = HardwareCapabilities {
        ffmpeg: ffmpeg.to_string(),
        ..Default::default()
    };
    if ffmpeg.trim().is_empty() {
        caps.note = "Chưa cấu hình FFmpeg".into();
        return caps;
    }
    let hw_out = process::run_plain(
        ffmpeg,
        &str_args(&["-hide_banner", "-hwaccels"]),
        None,
        Some(Duration::from_secs(10)),
    );
    let enc_out = process::run_plain(
        ffmpeg,
        &str_args(&["-hide_banner", "-encoders"]),
        None,
        Some(Duration::from_secs(15)),
    );
    if hw_out.is_err() && enc_out.is_err() {
        let err = hw_out.err().or(enc_out.err()).unwrap_or_default();
        caps.note = format!("Không chạy được FFmpeg để dò phần cứng: {}", tail_detail(&err));
        return caps;
    }
    caps.hwaccels = hw_out
        .as_deref()
        .map(parse_hwaccels)
        .unwrap_or_default();
    let enc_names = enc_out
        .as_deref()
        .map(parse_encoder_names)
        .unwrap_or_default();
    for name in ["libx264", "libx265", "libaom-av1", "libsvtav1"] {
        if enc_names.iter().any(|x| x == name) {
            caps.software_encoders.push(name.to_string());
        }
    }
    // Probe thật H.265 10-bit (main10) bằng libx265 nếu có.
    if enc_names.iter().any(|x| x == "libx265") {
        let args = str_args(&[
            "-hide_banner",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=256x144:r=30:d=0.4",
            "-pix_fmt",
            "yuv420p10le",
            "-frames:v",
            "5",
            "-c:v",
            "libx265",
            "-profile:v",
            "main10",
            "-f",
            "null",
            "-",
        ]);
        caps.h265_10bit =
            process::run_plain(ffmpeg, &args, None, Some(Duration::from_secs(25))).is_ok();
    }
    // Probe thật encoder AV1 phần mềm (ưu tiên libsvtav1 nhanh hơn libaom-av1).
    for av1 in ["libsvtav1", "libaom-av1"] {
        if !enc_names.iter().any(|x| x == av1) {
            continue;
        }
        let args: Vec<String> = if av1 == "libsvtav1" {
            str_args(&[
                "-hide_banner",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=256x144:r=30:d=0.4",
                "-frames:v",
                "3",
                "-c:v",
                "libsvtav1",
                "-preset",
                "10",
                "-f",
                "null",
                "-",
            ])
        } else {
            str_args(&[
                "-hide_banner",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=256x144:r=30:d=0.4",
                "-frames:v",
                "2",
                "-c:v",
                "libaom-av1",
                "-cpu-used",
                "8",
                "-b:v",
                "200k",
                "-f",
                "null",
                "-",
            ])
        };
        if process::run_plain(ffmpeg, &args, None, Some(Duration::from_secs(30))).is_ok() {
            caps.av1_encoder = av1.to_string();
            break;
        }
    }
    for c in ENCODER_CANDIDATES {
        if !enc_names.iter().any(|n| n == c.name) {
            continue;
        }
        let (available, detail) = probe_encoder(ffmpeg, c);
        caps.encoders.push(EncoderProbe {
            name: c.name.to_string(),
            codec: c.codec.to_string(),
            vendor: c.vendor.to_string(),
            available,
            detail,
        });
    }
    caps.probed = true;
    let ok_count = caps.encoders.iter().filter(|e| e.available).count();
    caps.note = format!(
        "FFmpeg báo {} hwaccel, probe {} encoder phần cứng ({} khả dụng)",
        caps.hwaccels.len(),
        caps.encoders.len(),
        ok_count
    );
    caps
}

fn caps_cache() -> &'static Mutex<HashMap<String, HardwareCapabilities>> {
    static CACHE: OnceLock<Mutex<HashMap<String, HardwareCapabilities>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Phiên bản có cache theo đường dẫn FFmpeg (tránh probe lại mỗi frame UI/job).
pub fn detect_cached(ffmpeg: &str) -> HardwareCapabilities {
    let key = ffmpeg.trim().to_string();
    if let Ok(cache) = caps_cache().lock() {
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
    }
    let caps = detect(&key);
    if let Ok(mut cache) = caps_cache().lock() {
        if cache.len() >= 8 {
            cache.clear();
        }
        cache.insert(key, caps.clone());
    }
    caps
}

/// Kết quả chọn encoder cho codec đích.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncoderChoice {
    pub encoder: String,
    pub hardware: bool,
    /// Rỗng nếu đúng lựa chọn; ngược lại ghi rõ vì sao fallback.
    pub fallback_reason: String,
}

/// Chọn encoder: ưu tiên encoder phần cứng đã probe thành công, fallback CPU.
/// `bit_depth >= 10` chỉ hỗ trợ H.265 qua libx265 phần mềm (main10).
pub fn select_encoder(
    caps: &HardwareCapabilities,
    codec: &str,
    hardware_enabled: bool,
    preferred: &str,
    bit_depth: u32,
) -> EncoderChoice {
    let codec_key = if codec == "h265" || codec == "hevc" {
        "h265"
    } else if codec == "av1" {
        "av1"
    } else {
        "h264"
    };
    if bit_depth >= 10 {
        if codec_key != "h265" {
            return EncoderChoice {
                encoder: "libx265".into(),
                hardware: false,
                fallback_reason: "10-bit chỉ hỗ trợ codec H.265 (libx265 main10)".into(),
            };
        }
        let reason = if !caps.h265_10bit {
            "Bản FFmpeg/libx265 không hỗ trợ H.265 10-bit (main10)".to_string()
        } else if hardware_enabled {
            "10-bit dùng libx265 phần mềm (không dùng hardware encoder)".to_string()
        } else {
            String::new()
        };
        return EncoderChoice {
            encoder: "libx265".into(),
            hardware: false,
            fallback_reason: reason,
        };
    }
    let software = match codec_key {
        "h265" => "libx265".to_string(),
        "av1" => {
            if !caps.av1_encoder.is_empty() {
                caps.av1_encoder.clone()
            } else if caps.software_encoders.iter().any(|n| n == "libsvtav1") {
                "libsvtav1".to_string()
            } else {
                "libaom-av1".to_string()
            }
        }
        _ => "libx264".to_string(),
    };
    if !hardware_enabled {
        return EncoderChoice {
            encoder: software,
            hardware: false,
            fallback_reason: String::new(),
        };
    }
    let available: Vec<&EncoderProbe> = caps
        .encoders
        .iter()
        .filter(|e| e.codec == codec_key && e.available)
        .collect();
    let pref = preferred.trim();
    if pref.is_empty() || pref.eq_ignore_ascii_case("auto") {
        if let Some(best) = available.first() {
            return EncoderChoice {
                encoder: best.name.clone(),
                hardware: true,
                fallback_reason: String::new(),
            };
        }
        let why = if !caps.probed {
            "Chưa dò được năng lực phần cứng (FFmpeg không phản hồi)".to_string()
        } else if caps.encoders.iter().any(|e| e.codec == codec_key) {
            format!(
                "Không có encoder phần cứng {} khả dụng (probe khởi tạo thất bại)",
                codec_key
            )
        } else {
            format!(
                "Bản FFmpeg không cung cấp encoder phần cứng cho {}",
                codec_key
            )
        };
        return EncoderChoice {
            encoder: software,
            hardware: false,
            fallback_reason: why,
        };
    }
    if let Some(found) = caps.encoders.iter().find(|e| e.name == pref) {
        if found.available && found.codec == codec_key {
            return EncoderChoice {
                encoder: found.name.clone(),
                hardware: true,
                fallback_reason: String::new(),
            };
        }
        let why = if found.codec != codec_key {
            format!("Encoder {} không hỗ trợ codec {}", pref, codec_key)
        } else {
            format!("Encoder {} không khả dụng: {}", pref, found.detail)
        };
        if let Some(best) = available.first() {
            return EncoderChoice {
                encoder: best.name.clone(),
                hardware: true,
                fallback_reason: why,
            };
        }
        return EncoderChoice {
            encoder: software,
            hardware: false,
            fallback_reason: why,
        };
    }
    let why = format!("Không tìm thấy encoder {} trong FFmpeg", pref);
    if let Some(best) = available.first() {
        return EncoderChoice {
            encoder: best.name.clone(),
            hardware: true,
            fallback_reason: why,
        };
    }
    EncoderChoice {
        encoder: software,
        hardware: false,
        fallback_reason: why,
    }
}

fn decode_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Probe decoder phần cứng trên chính file nguồn (chỉ decode 1 frame).
/// Trả về tên hwaccel khả dụng đầu tiên hoặc `None` để dùng decode CPU.
pub fn probe_decode(caps: &HardwareCapabilities, src: &Path) -> Option<String> {
    probe_decode_with(caps, src, false)
}

/// Như `probe_decode` nhưng ưu tiên `cuda` khi encoder là NVENC (tránh lỗi
/// tương tác D3D11VA-decode + NVENC-encode trên driver/NVENC cũ như Quadro K600).
pub fn probe_decode_for_encoder(
    caps: &HardwareCapabilities,
    src: &Path,
    encoder: &str,
) -> Option<String> {
    probe_decode_with(caps, src, encoder.to_ascii_lowercase().contains("nvenc"))
}

fn probe_decode_with(
    caps: &HardwareCapabilities,
    src: &Path,
    prefer_cuda: bool,
) -> Option<String> {
    if caps.ffmpeg.trim().is_empty() || caps.hwaccels.is_empty() {
        return None;
    }
    let key = format!(
        "{}|{}|{}",
        caps.ffmpeg,
        src.to_string_lossy(),
        if prefer_cuda { "cuda" } else { "auto" }
    );
    if let Ok(cache) = decode_cache().lock() {
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
    }
    let order: &[&str] = if cfg!(target_os = "windows") {
        if prefer_cuda {
            &["cuda", "d3d11va", "qsv", "dxva2"]
        } else {
            &["d3d11va", "cuda", "qsv", "dxva2"]
        }
    } else if cfg!(target_os = "macos") {
        &["videotoolbox"]
    } else {
        &["cuda", "qsv", "vaapi"]
    };
    let mut chosen: Option<String> = None;
    for cand in order {
        let cand = *cand;
        if !caps.hwaccels.iter().any(|h| h.as_str() == cand) {
            continue;
        }
        if cand == "vaapi" && vaapi_device().is_none() {
            continue;
        }
        let mut args = str_args(&["-hide_banner", "-v", "error"]);
        if cand == "vaapi" {
            if let Some(dev) = vaapi_device() {
                args.push("-vaapi_device".into());
                args.push(dev.to_string());
            }
        }
        args.extend(str_args(&["-hwaccel", cand, "-i"]));
        args.push(src.to_string_lossy().to_string());
        args.extend(str_args(&[
            "-frames:v", "1", "-an", "-f", "null", "-",
        ]));
        if process::run_plain(
            &caps.ffmpeg,
            &args,
            None,
            Some(Duration::from_secs(20)),
        )
        .is_ok()
        {
            chosen = Some(cand.to_string());
            break;
        }
    }
    if let Ok(mut cache) = decode_cache().lock() {
        if cache.len() >= 32 {
            cache.clear();
        }
        cache.insert(key, chosen.clone());
    }
    chosen
}

/// Có nên thêm `-vaapi_device`/`hwupload` cho encoder này không.
pub fn is_vaapi_encoder(name: &str) -> bool {
    name.ends_with("_vaapi")
}

/// Danh sách encoder phần cứng (tên) khả dụng cho codec UI (`h264`/`h265`/`av1`).
pub fn available_hardware_encoders<'a>(
    caps: &'a HardwareCapabilities,
    codec: &str,
) -> Vec<&'a EncoderProbe> {
    let key = if codec == "h265" || codec == "hevc" {
        "h265"
    } else if codec == "av1" {
        "av1"
    } else {
        "h264"
    };
    caps.encoders
        .iter()
        .filter(|e| e.codec == key && e.available)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hwaccels_and_encoder_table() {
        let hw = "Hardware acceleration methods:\nvdpau\ncuda\nvaapi\n";
        assert_eq!(parse_hwaccels(hw), vec!["vdpau", "cuda", "vaapi"]);
        let enc = "Encoders:\n V....D libx264              H.264\n V..... h264_nvenc           NVIDIA\n A..... aac                  AAC\n";
        let names = parse_encoder_names(enc);
        assert!(names.contains(&"libx264".to_string()));
        assert!(names.contains(&"h264_nvenc".to_string()));
        assert!(names.contains(&"aac".to_string()));
    }

    #[test]
    fn select_encoder_prefers_probed_hardware_and_falls_back() {
        let caps = HardwareCapabilities {
            ffmpeg: "ffmpeg".into(),
            hwaccels: vec!["cuda".into()],
            encoders: vec![
                EncoderProbe {
                    name: "h264_nvenc".into(),
                    codec: "h264".into(),
                    vendor: "nvidia".into(),
                    available: true,
                    detail: "ok".into(),
                },
                EncoderProbe {
                    name: "hevc_nvenc".into(),
                    codec: "h265".into(),
                    vendor: "nvidia".into(),
                    available: false,
                    detail: "driver missing".into(),
                },
            ],
            software_encoders: vec!["libx264".into(), "libx265".into()],
            h265_10bit: true,
            av1_encoder: String::new(),
            probed: true,
            note: String::new(),
        };
        let auto = select_encoder(&caps, "h264", true, "auto", 8);
        assert_eq!(auto.encoder, "h264_nvenc");
        assert!(auto.hardware);
        let off = select_encoder(&caps, "h264", false, "auto", 8);
        assert_eq!(off.encoder, "libx264");
        assert!(!off.hardware);
        let hevc = select_encoder(&caps, "h265", true, "auto", 8);
        assert_eq!(hevc.encoder, "libx265");
        assert!(!hevc.hardware);
        assert!(!hevc.fallback_reason.is_empty());
        let wrong = select_encoder(&caps, "h265", true, "h264_nvenc", 8);
        assert_eq!(wrong.encoder, "libx265");
        assert!(wrong.fallback_reason.contains("không hỗ trợ"));
        let h10 = select_encoder(&caps, "h265", true, "auto", 10);
        assert_eq!(h10.encoder, "libx265");
        assert!(!h10.hardware);
        assert!(h10.fallback_reason.contains("10-bit"));
        let h10_bad = select_encoder(&caps, "h264", false, "auto", 10);
        assert!(h10_bad.fallback_reason.contains("H.265"));
    }
}
