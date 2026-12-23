//! Smart Rendering — giai đoạn 1: stream-copy an toàn khi toàn bộ video không
//! cần biến đổi hình ảnh (chỉ 1 lớp video gốc, đủ khung, đúng codec/kích thước/fps).
//!
//! Chưa hỗ trợ hybrid/keyframe-segment rendering: nếu có bất kỳ lớp phủ, phụ đề
//! burn-in, đổi kích thước/fps/codec, hoặc crop/transform thì toàn bộ video được
//! decode + filter + encode lại (an toàn, không cắt sai keyframe).

use crate::model::{ExportOptions, Layer, Media, Project};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamCopyDecision {
    pub allowed: bool,
    pub reason: String,
}

impl StreamCopyDecision {
    fn allow(reason: &str) -> Self {
        Self {
            allowed: true,
            reason: reason.to_string(),
        }
    }
    fn deny(reason: impl Into<String>) -> Self {
        Self {
            allowed: false,
            reason: reason.into(),
        }
    }
}

/// Chuẩn hóa tên codec giữa ffprobe (`hevc`) và tùy chọn xuất (`h265`).
pub fn normalized_codec(codec: &str) -> &str {
    match codec.trim().to_lowercase().as_str() {
        "h265" | "hevc" | "hvc1" | "hev1" => "hevc",
        "avc" | "avc1" | "h264" | "x264" => "h264",
        "av1" | "av01" => "av1",
        _ => "other",
    }
}

/// Codec đích tương ứng lựa chọn UI (`h264`/`h265`).
pub fn target_codec(option: &str) -> &'static str {
    if option.trim().eq_ignore_ascii_case("h265")
        || option.trim().eq_ignore_ascii_case("hevc")
    {
        "hevc"
    } else if option.trim().eq_ignore_ascii_case("av1") {
        "av1"
    } else {
        "h264"
    }
}

/// Quyết định có thể stream-copy video gốc hay không (không kèm audio: audio
/// vẫn đi qua filter graph riêng để trộn/chuẩn hóa như hiện tại).
pub fn decide_stream_copy(
    p: &Project,
    o: &ExportOptions,
    media: &Media,
    visible_layers: &[&Layer],
    out_w: f64,
    out_h: f64,
    duration: f64,
) -> StreamCopyDecision {
    if o.bit_depth >= 9.5 {
        return StreamCopyDecision::deny(
            "Xuất 10-bit yêu cầu render lại bằng libx265 main10 (không stream-copy)",
        );
    }
    if !p.video_is_full_source() {
        return StreamCopyDecision::deny(
            "Video đã bị cắt/xoá đoạn trên timeline; cần render lại theo các clip",
        );
    }
    if visible_layers.len() != 1 {
        return StreamCopyDecision::deny("Có nhiều hơn 1 lớp hình ảnh cần composite");
    }
    let Some(video_layer) = visible_layers.first().copied() else {
        return StreamCopyDecision::deny("Không có lớp video");
    };
    if video_layer.kind != "video" {
        return StreamCopyDecision::deny("Lớp hiển thị không phải video gốc");
    }
    if o.fps != "original" {
        return StreamCopyDecision::deny("Đổi FPS yêu cầu render lại");
    }
    if out_w != media.width || out_h != media.height {
        return StreamCopyDecision::deny("Đổi độ phân giải yêu cầu render lại");
    }
    if p.canvas.width != out_w || p.canvas.height != out_h {
        return StreamCopyDecision::deny("Canvas khác kích thước video gốc");
    }
    let media_codec = normalized_codec(&media.codec);
    if media_codec != target_codec(&o.codec) {
        return StreamCopyDecision::deny("Codec nguồn khác codec đích");
    }
    if media_codec != "h264" && media_codec != "hevc" {
        return StreamCopyDecision::deny("Codec nguồn không hỗ trợ stream-copy an toàn");
    }
    let identity = video_layer.x == 0.0
        && video_layer.y == 0.0
        && video_layer.width == out_w
        && video_layer.height == out_h
        && video_layer.scale == 1.0
        && video_layer.rotation == 0.0
        && video_layer.opacity == 1.0
        && !video_layer.flip_h
        && !video_layer.flip_v
        && video_layer.start == 0.0
        && video_layer.end >= duration;
    if !identity {
        return StreamCopyDecision::deny("Lớp video có biến đổi vị trí/kích thước/hiệu ứng");
    }
    // Các thành phần phụ (phụ đề burn-in, kính, chữ, ảnh, overlay) đã bị loại
    // khỏi `visible_layers`; nếu vẫn còn thì không thể copy.
    StreamCopyDecision::allow("Stream-copy video gốc (không re-encode)")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{create_project, Layer, Media};

    fn media() -> Media {
        Media {
            file: "a.mp4".into(),
            name: "a.mp4".into(),
            duration: 10.0,
            width: 1920.0,
            height: 1080.0,
            fps: 30.0,
            codec: "h264".into(),
            has_audio: true,
            thumbnail: String::new(),
            waveform: Vec::new(),
        }
    }

    fn video_layer() -> Layer {
        Layer {
            kind: "video".into(),
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
            start: 0.0,
            end: 10.0,
            ..Default::default()
        }
    }

    #[test]
    fn allows_identity_video_copy() {
        let p = create_project("t");
        let m = media();
        let layer = video_layer();
        let o = ExportOptions {
            fps: "original".into(),
            codec: "h264".into(),
            ..Default::default()
        };
        let d = decide_stream_copy(&p, &o, &m, &[&layer], 1920.0, 1080.0, 10.0);
        assert!(d.allowed, "{}", d.reason);
        let o2 = ExportOptions {
            codec: "h265".into(),
            ..o.clone()
        };
        assert!(!decide_stream_copy(&p, &o2, &m, &[&layer], 1920.0, 1080.0, 10.0).allowed);
        let o10 = ExportOptions {
            codec: "h265".into(),
            bit_depth: 10.0,
            ..o.clone()
        };
        assert!(!decide_stream_copy(&p, &o10, &m, &[&layer], 1920.0, 1080.0, 10.0).allowed);
        let scaled = Layer {
            scale: 0.5,
            ..video_layer()
        };
        assert!(!decide_stream_copy(&p, &o, &m, &[&scaled], 1920.0, 1080.0, 10.0).allowed);
        assert!(!decide_stream_copy(&p, &o, &m, &[&layer], 1280.0, 720.0, 10.0).allowed);
    }

    #[test]
    fn normalizes_codec_names() {
        assert_eq!(normalized_codec("hevc"), "hevc");
        assert_eq!(normalized_codec("H265"), "hevc");
        assert_eq!(normalized_codec("avc1"), "h264");
        assert_eq!(target_codec("h265"), "hevc");
    }
}
