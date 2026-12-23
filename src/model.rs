use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

pub const MAX_BORROW_SECONDS: f64 = 1.5;
pub const MAX_TTS_SPEED: f64 = 1.6;
pub const ABSOLUTE_TTS_SPEED: f64 = 5.0;
/// Giọng đọc ngắn hơn phụ đề thì được làm chậm tối đa tới tốc độ này để lấp đầy thời lượng câu.
pub const MIN_TTS_SPEED: f64 = 0.8;
/// Chừa một đoạn nhỏ cuối câu để giọng không dính sang câu sau.
pub const FIT_MARGIN: f64 = 0.03;
/// Đệm im lặng thêm vào trước atempo (xem `render_at_speed`).
pub const TEMPO_PAD: f64 = 0.05;
pub const AUDIO_RATE: u32 = 48000;

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}
pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn d_true() -> bool {
    true
}
fn d_one() -> f64 {
    1.0
}
fn default_language() -> String {
    "zh".into()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Features {
    pub recognition: bool,
    pub translation: bool,
    pub subtitle: bool,
    pub glass: bool,
    pub dubbing: bool,
    pub original: bool,
    pub text: bool,
    pub image: bool,
    pub music: bool,
    pub overlay: bool,
}
impl Default for Features {
    fn default() -> Self {
        Self {
            recognition: true,
            translation: true,
            subtitle: true,
            glass: true,
            dubbing: true,
            original: true,
            text: true,
            image: true,
            music: true,
            overlay: true,
        }
    }
}
impl Features {
    pub fn get(&self, k: &str) -> bool {
        match k {
            "recognition" => self.recognition,
            "translation" => self.translation,
            "subtitle" => self.subtitle,
            "glass" => self.glass,
            "dubbing" => self.dubbing,
            "original" => self.original,
            "text" => self.text,
            "image" => self.image,
            "music" => self.music,
            "overlay" => self.overlay,
            _ => false,
        }
    }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut bool> {
        Some(match k {
            "recognition" => &mut self.recognition,
            "translation" => &mut self.translation,
            "subtitle" => &mut self.subtitle,
            "glass" => &mut self.glass,
            "dubbing" => &mut self.dubbing,
            "original" => &mut self.original,
            "text" => &mut self.text,
            "image" => &mut self.image,
            "music" => &mut self.music,
            "overlay" => &mut self.overlay,
            _ => return None,
        })
    }
}

pub const FEATURE_LIST: [(&str, &str); 10] = [
    ("recognition", "Nhận dạng"),
    ("translation", "Dịch"),
    ("subtitle", "Phụ đề"),
    ("glass", "Kính mờ"),
    ("dubbing", "Lồng tiếng"),
    ("original", "Âm thanh gốc"),
    ("text", "Chữ"),
    ("image", "Ảnh"),
    ("music", "Nhạc nền"),
    ("overlay", "Hiệu ứng"),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct AudioTiming {
    pub raw_file: String,
    pub raw_tts_duration: f64,
    pub required_speed: f64,
    pub applied_speed: f64,
    pub retry_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Segment {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub original: String,
    pub translation: String,
    pub subtitle: String,
    pub tts_text: String,
    pub language: String,
    pub verified: bool,
    pub translation_verified: bool,
    pub locked: bool,
    pub voice: String,
    pub speed: f64,
    pub volume: f64,
    pub delay: f64,
    pub audio: String,
    pub audio_duration: f64,
    pub audio_fingerprint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_timing: Option<AudioTiming>,
    pub overflow: String,
}
impl Default for Segment {
    fn default() -> Self {
        Self {
            id: new_id(),
            start: 0.0,
            end: 3.0,
            original: String::new(),
            translation: String::new(),
            subtitle: String::new(),
            tts_text: String::new(),
            language: "zh".into(),
            verified: false,
            translation_verified: false,
            locked: false,
            voice: String::new(),
            speed: 1.0,
            volume: 1.0,
            delay: 0.0,
            audio: String::new(),
            audio_duration: 0.0,
            audio_fingerprint: String::new(),
            audio_timing: None,
            overflow: "warn".into(),
        }
    }
}
impl Segment {
    pub fn new(start: f64, end: f64, original: String, language: String) -> Self {
        Self {
            start,
            end,
            original,
            language,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Layer {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub content: String,
    pub asset: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
    pub scale: f64,
    pub opacity: f64,
    pub locked: bool,
    pub hidden: bool,
    pub start: f64,
    pub end: f64,
    pub font: String,
    pub font_size: f64,
    pub font_weight: f64,
    pub color: String,
    pub background: String,
    pub background_opacity: f64,
    pub border: f64,
    pub radius: f64,
    pub padding: f64,
    pub blur: f64,
    pub shadow: f64,
    pub align: String,
    pub line_height: f64,
    pub letter_spacing: f64,
    pub max_lines: f64,
    pub circle: bool,
    pub flip_h: bool,
    pub flip_v: bool,
    pub fit: String,
    pub blend: String,
}
impl Default for Layer {
    fn default() -> Self {
        Self {
            id: new_id(),
            kind: "text".into(),
            name: "Layer".into(),
            content: String::new(),
            asset: String::new(),
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
            rotation: 0.0,
            scale: 1.0,
            opacity: 1.0,
            locked: false,
            hidden: false,
            start: 0.0,
            end: 86400.0,
            font: "Be Vietnam Pro".into(),
            font_size: 52.0,
            font_weight: 600.0,
            color: "#ffffff".into(),
            background: "#101827".into(),
            background_opacity: 0.0,
            border: 0.0,
            radius: 0.0,
            padding: 16.0,
            blur: 16.0,
            shadow: 0.0,
            align: "center".into(),
            line_height: 1.3,
            letter_spacing: 0.0,
            max_lines: 2.0,
            circle: false,
            flip_h: false,
            flip_v: false,
            fit: "contain".into(),
            blend: "screen".into(),
        }
    }
}

/// Một đoạn video nguồn còn lại trên timeline (danh sách clip được nối liên
/// tiếp từ 0 theo thứ tự trong `Project.video_clips`, không có khoảng trống).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct VideoClip {
    pub id: String,
    /// Thời điểm bắt đầu trong media gốc (giây).
    pub source_start: f64,
    /// Thời điểm kết thúc trong media gốc (giây).
    pub source_end: f64,
}
impl Default for VideoClip {
    fn default() -> Self {
        Self {
            id: new_id(),
            source_start: 0.0,
            source_end: 0.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Music {
    pub id: String,
    pub name: String,
    pub asset: String,
    pub source: String,
    pub file_duration: f64,
    pub start: f64,
    pub end: f64,
    pub volume: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub r#loop: bool,
    pub duck: bool,
    pub duck_to: f64,
    pub muted: bool,
}
impl Default for Music {
    fn default() -> Self {
        Self {
            id: new_id(),
            name: "Nhạc nền".into(),
            asset: String::new(),
            source: String::new(),
            file_duration: 0.0,
            start: 0.0,
            end: 86400.0,
            volume: 0.4,
            fade_in: 1.5,
            fade_out: 2.0,
            r#loop: true,
            duck: true,
            duck_to: 0.3,
            muted: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Media {
    pub file: String,
    pub name: String,
    pub duration: f64,
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    pub codec: String,
    pub has_audio: bool,
    pub thumbnail: String,
    pub waveform: Vec<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Mix {
    pub mode: String,
    pub original: f64,
    pub dub: f64,
    pub duck: f64,
    pub fade_in: f64,
    pub fade_out: f64,
}
impl Default for Mix {
    fn default() -> Self {
        Self {
            mode: "voiceover".into(),
            original: 0.7,
            dub: 1.0,
            duck: 0.2,
            fade_in: 0.15,
            fade_out: 0.4,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Canvas {
    pub width: f64,
    pub height: f64,
}
impl Default for Canvas {
    fn default() -> Self {
        Self {
            width: 1920.0,
            height: 1080.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct OcrRegion {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}
impl Default for OcrRegion {
    fn default() -> Self {
        Self {
            left: 0.0,
            top: 0.7,
            right: 1.0,
            bottom: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct OcrSettings {
    pub device: String,
    pub language: String,
    pub sample_fps: f64,
    pub confidence: f64,
    pub region: OcrRegion,
    /// Đánh dấu đã nâng cấu hình OCR cũ (mẫu 4 fps) lên mức chính xác hơn.
    pub timing_v2: bool,
}
impl Default for OcrSettings {
    fn default() -> Self {
        Self {
            // Empty inherits Settings.rapid_ocr_device (CPU by default).
            device: String::new(),
            language: "zh".into(),
            sample_fps: 6.0,
            confidence: 0.65,
            region: OcrRegion::default(),
            timing_v2: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub revision: i64,
    pub updated: String,
    pub created: String,
    pub source: String,
    pub target: String,
    pub features: Features,
    pub media: Option<Media>,
    /// Danh sách đoạn video còn lại sau khi cắt/xoá trên timeline.
    /// Rỗng = dùng toàn bộ media gốc từ 0 đến hết (tương thích project cũ).
    pub video_clips: Vec<VideoClip>,
    pub segments: Vec<Segment>,
    pub dubbing_voice: String,
    pub layers: Vec<Layer>,
    pub music: Vec<Music>,
    pub mix: Mix,
    pub canvas: Canvas,
    pub recognition_engine: String,
    pub ocr: OcrSettings,
    pub translation_prompt_preset: String,
    pub translation_custom_prompt: String,
    pub translation_context_notes: String,
    pub translation_reasoning_level: String,
}
impl Default for Project {
    fn default() -> Self {
        let now = now_iso();
        Self {
            id: new_id(),
            name: String::new(),
            revision: 0,
            updated: now.clone(),
            created: now,
            source: "zh".into(),
            target: "vi".into(),
            features: Features::default(),
            media: None,
            video_clips: Vec::new(),
            segments: Vec::new(),
            dubbing_voice: String::new(),
            layers: Vec::new(),
            music: Vec::new(),
            mix: Mix::default(),
            canvas: Canvas::default(),
            recognition_engine: "whisper".into(),
            ocr: OcrSettings::default(),
            translation_prompt_preset: "school".into(),
            translation_custom_prompt: String::new(),
            translation_context_notes: String::new(),
            translation_reasoning_level: "medium".into(),
        }
    }
}

/// Rolling translation memory persisted in a translation job payload. Older
/// batches are compressed into `summary`; the newest source/translation pairs
/// stay in `recent` so the model can keep names and pronouns consistent.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct TranslationContextPair {
    pub source: String,
    pub translation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct TranslationContext {
    pub summary: String,
    pub recent: Vec<TranslationContextPair>,
    pub compressions: u32,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub context_tokens: u32,
}

impl Project {
    /// Danh sách clip video hiệu lực: project chưa cắt = 1 clip toàn bộ media.
    pub fn effective_video_clips(&self) -> Vec<VideoClip> {
        let dur = self
            .media
            .as_ref()
            .map(|m| m.duration)
            .unwrap_or(0.0)
            .max(0.0);
        let valid: Vec<VideoClip> = self
            .video_clips
            .iter()
            .filter(|c| {
                c.source_start.is_finite()
                    && c.source_end.is_finite()
                    && c.source_end - c.source_start > 0.001
            })
            .cloned()
            .collect();
        if valid.is_empty() {
            if dur > 0.0 {
                vec![VideoClip {
                    id: "full".into(),
                    source_start: 0.0,
                    source_end: dur,
                }]
            } else {
                Vec::new()
            }
        } else {
            valid
        }
    }

    /// Thời lượng timeline sau khi cắt/xoá video.
    pub fn timeline_duration(&self) -> f64 {
        let clips = self.effective_video_clips();
        if clips.is_empty() {
            self.media
                .as_ref()
                .map(|m| m.duration)
                .unwrap_or(0.0)
                .max(0.0)
        } else {
            clips
                .iter()
                .map(|c| (c.source_end - c.source_start).max(0.0))
                .sum()
        }
    }

    /// True nếu timeline video vẫn phủ liên tục toàn bộ media gốc từ 0 đến hết
    /// (kể cả khi đã tách thành nhiều clip liền kề nhưng chưa xoá đoạn nào).
    pub fn video_is_full_source(&self) -> bool {
        let dur = self
            .media
            .as_ref()
            .map(|m| m.duration)
            .unwrap_or(0.0)
            .max(0.0);
        if dur <= 0.0 {
            return true;
        }
        let clips = self.effective_video_clips();
        if clips.is_empty() {
            return true;
        }
        let mut cursor = 0.0;
        for c in &clips {
            if (c.source_start - cursor).abs() > 0.002 {
                return false;
            }
            cursor = c.source_end;
        }
        (cursor - dur).abs() <= 0.01
    }

    /// Map thời điểm trên timeline -> (chỉ số clip hiệu lực, thời điểm trong media gốc).
    pub fn source_at_timeline(&self, t: f64) -> Option<(usize, f64)> {
        let clips = self.effective_video_clips();
        if clips.is_empty() {
            return None;
        }
        let mut cursor = 0.0;
        for (i, c) in clips.iter().enumerate() {
            let len = (c.source_end - c.source_start).max(0.0);
            if t < cursor + len - 1e-9 || i + 1 == clips.len() {
                let off = (t - cursor).clamp(0.0, len);
                return Some((i, (c.source_start + off).clamp(c.source_start, c.source_end)));
            }
            cursor += len;
        }
        None
    }

    /// Old projects defaulted subtitle layers to a dark pill background. Move them to the
    /// text-only style (transparent background, square corners).
    pub fn migrate_subtitle_backgrounds(&mut self) {
        for l in &mut self.layers {
            let old_dark_bg = l.background.trim().trim_start_matches('#').eq_ignore_ascii_case("101827");
            if l.kind == "subtitle" && old_dark_bg && l.background_opacity >= 0.8 {
                l.background_opacity = 0.0;
                l.radius = 0.0;
            }
            // Old glass layers used the subtitle pill's dark tint; frosted glass should stay bright.
            if l.kind == "glass" && old_dark_bg && l.background_opacity <= 0.7 {
                l.background = "#ffffff".into();
                l.background_opacity = 0.16;
            }
        }
    }
}

pub fn create_project(name: &str) -> Project {
    let now = now_iso();
    let video = Layer {
        kind: "video".into(),
        name: "Video nguồn".into(),
        ..Default::default()
    };
    let glass = Layer {
        kind: "glass".into(),
        name: "Subtitle Glass".into(),
        x: 120.0,
        y: 918.0,
        width: 1680.0,
        height: 120.0,
        background_opacity: 0.55,
        radius: 0.0,
        blur: 30.0,
        ..Default::default()
    };
    let subtitle = Layer {
        kind: "subtitle".into(),
        name: "Phụ đề".into(),
        x: 120.0,
        y: 918.0,
        width: 1680.0,
        height: 120.0,
        max_lines: 1.0,
        ..Default::default()
    };
    Project {
        name: name.to_string(),
        created: now.clone(),
        updated: now,
        layers: vec![video, glass, subtitle],
        ..Default::default()
    }
}

// ---------- Video clip editing (timeline split / ripple delete) ----------

/// Khoảng [bắt đầu, kết thúc] trên timeline của clip thứ `index` trong `clips`.
pub fn clip_timeline_range(clips: &[VideoClip], index: usize) -> (f64, f64) {
    let mut cursor = 0.0;
    for (i, c) in clips.iter().enumerate() {
        let len = (c.source_end - c.source_start).max(0.0);
        if i == index {
            return (cursor, cursor + len);
        }
        cursor += len;
    }
    (cursor, cursor)
}

/// Chuẩn hoá danh sách clip theo thời lượng media; nếu còn 1 clip phủ toàn bộ
/// media thì xoá về mặc định (`video_clips` rỗng).
pub fn normalize_video_clips(clips: &mut Vec<VideoClip>, media_duration: f64) {
    let dur = media_duration.max(0.0);
    for c in clips.iter_mut() {
        c.source_start = c.source_start.clamp(0.0, dur);
        c.source_end = c.source_end.clamp(0.0, dur);
    }
    clips.retain(|c| c.source_end - c.source_start > 0.02);
    if clips.len() == 1 {
        let c = &clips[0];
        if c.source_start <= 0.002 && (c.source_end - dur).abs() <= 0.01 {
            clips.clear();
        }
    }
}

/// Tách clip video tại thời điểm `t` trên timeline. Trả về id của clip bên phải
/// (clip mới) nếu tách thành công.
pub fn split_video_clip_at(p: &mut Project, t: f64) -> Option<String> {
    if !t.is_finite() {
        return None;
    }
    let clips = p.effective_video_clips();
    let mut cursor = 0.0;
    for (i, c) in clips.iter().enumerate() {
        let len = (c.source_end - c.source_start).max(0.0);
        let ts = cursor;
        let te = cursor + len;
        if t > ts + 0.05 && t < te - 0.05 {
            let cut_src = c.source_start + (t - ts);
            let mut first = c.clone();
            first.source_end = cut_src;
            let mut second = c.clone();
            second.id = new_id();
            second.source_start = cut_src;
            let right_id = second.id.clone();
            let mut next: Vec<VideoClip> = clips[..i].to_vec();
            next.push(first);
            next.push(second);
            next.extend_from_slice(&clips[i + 1..]);
            if let Some(m) = &p.media {
                normalize_video_clips(&mut next, m.duration);
            }
            p.video_clips = next;
            return Some(right_id);
        }
        cursor = te;
    }
    None
}

fn subtract_clip_range(c: &VideoClip, ts: f64, a: f64, b: f64) -> Vec<VideoClip> {
    let len = (c.source_end - c.source_start).max(0.0);
    let te = ts + len;
    if te <= a + 0.001 || ts >= b - 0.001 {
        return vec![c.clone()];
    }
    let cut_from = a.max(ts);
    let cut_to = b.min(te);
    let keep_left = cut_from - ts;
    let keep_right = te - cut_to;
    let mut out: Vec<VideoClip> = Vec::new();
    let mut kept_left = false;
    if keep_left > 0.02 {
        let mut left = c.clone();
        left.source_end = c.source_start + keep_left;
        out.push(left);
        kept_left = true;
    }
    if keep_right > 0.02 {
        let mut right = c.clone();
        if kept_left {
            right.id = new_id();
        }
        right.source_start = c.source_start + (cut_to - ts);
        out.push(right);
    }
    out
}

fn clear_segment_audio(s: &mut Segment) {
    s.audio.clear();
    s.audio_duration = 0.0;
    s.audio_fingerprint.clear();
    s.audio_timing = None;
    s.verified = false;
    s.translation_verified = false;
}

fn slice_chars_ratio(text: &str, from: f64, to: f64) -> String {
    if text.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len() as f64;
    let i0 = ((n * from.clamp(0.0, 1.0)).round() as usize).min(chars.len());
    let i1 = ((n * to.clamp(0.0, 1.0)).round() as usize).min(chars.len());
    if i1 <= i0 {
        String::new()
    } else {
        chars[i0..i1]
            .iter()
            .collect::<String>()
            .trim()
            .to_string()
    }
}

fn ripple_other_tracks(p: &mut Project, a: f64, b: f64) {
    let cut = (b - a).max(0.0);
    if cut <= 0.0 {
        return;
    }
    // --- segments ---
    let mut new_segments: Vec<Segment> = Vec::new();
    for s in std::mem::take(&mut p.segments) {
        if s.end <= a + 1e-6 {
            new_segments.push(s);
            continue;
        }
        if s.start >= b - 1e-6 {
            let mut n = s;
            n.start -= cut;
            n.end -= cut;
            new_segments.push(n);
            continue;
        }
        let total = (s.end - s.start).max(1e-6);
        let before_end = a.min(s.end);
        let after_start = b.max(s.start);
        if s.start < a - 0.02 && before_end - s.start > 0.05 {
            let f1 = ((before_end - s.start) / total).clamp(0.0, 1.0);
            let mut before = s.clone();
            before.end = before_end;
            before.original = slice_chars_ratio(&s.original, 0.0, f1);
            before.translation = slice_chars_ratio(&s.translation, 0.0, f1);
            before.subtitle = slice_chars_ratio(&s.subtitle, 0.0, f1);
            before.tts_text = slice_chars_ratio(&s.tts_text, 0.0, f1);
            clear_segment_audio(&mut before);
            new_segments.push(before);
        }
        if s.end > b + 0.02 && s.end - after_start > 0.05 {
            let f0 = ((after_start - s.start) / total).clamp(0.0, 1.0);
            let mut after = s.clone();
            after.id = new_id();
            after.start = after_start - cut;
            after.end = s.end - cut;
            after.original = slice_chars_ratio(&s.original, f0, 1.0);
            after.translation = slice_chars_ratio(&s.translation, f0, 1.0);
            after.subtitle = slice_chars_ratio(&s.subtitle, f0, 1.0);
            after.tts_text = slice_chars_ratio(&s.tts_text, f0, 1.0);
            clear_segment_audio(&mut after);
            new_segments.push(after);
        }
    }
    new_segments.sort_by(|x, y| {
        x.start
            .partial_cmp(&y.start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    p.segments = new_segments;

    // --- layers (giữ nguyên lớp video gốc) ---
    let mut new_layers: Vec<Layer> = Vec::new();
    for l in std::mem::take(&mut p.layers) {
        if l.kind == "video" {
            new_layers.push(l);
            continue;
        }
        if l.end <= a + 1e-6 {
            new_layers.push(l);
            continue;
        }
        if l.start >= b - 1e-6 {
            let mut n = l;
            n.start -= cut;
            n.end -= cut;
            new_layers.push(n);
            continue;
        }
        let before_end = a.min(l.end);
        let after_start = b.max(l.start);
        if l.start < a - 0.02 && before_end - l.start > 0.05 {
            let mut before = l.clone();
            before.end = before_end;
            new_layers.push(before);
        }
        if l.end > b + 0.02 && l.end - after_start > 0.05 {
            let mut after = l.clone();
            after.id = new_id();
            after.name = format!("{} (2)", l.name);
            after.start = after_start - cut;
            after.end = l.end - cut;
            new_layers.push(after);
        }
    }
    p.layers = new_layers;

    // --- music ---
    let mut new_music: Vec<Music> = Vec::new();
    for m in std::mem::take(&mut p.music) {
        if m.end <= a + 1e-6 {
            new_music.push(m);
            continue;
        }
        if m.start >= b - 1e-6 {
            let mut n = m;
            n.start -= cut;
            n.end -= cut;
            new_music.push(n);
            continue;
        }
        if m.start < a - 1e-6 {
            if m.end > b + 1e-6 {
                let mut n = m;
                n.end -= cut;
                new_music.push(n);
            } else {
                let mut n = m;
                n.end = a;
                if n.end - n.start > 0.05 {
                    new_music.push(n);
                }
            }
        } else if m.end > b + 1e-6 {
            let mut n = m;
            n.start = a;
            n.end -= cut;
            if n.end - n.start > 0.05 {
                new_music.push(n);
            }
        }
    }
    p.music = new_music;
}

fn shift_tracks_after(p: &mut Project, at: f64, delta: f64) {
    if delta <= 0.0 {
        return;
    }
    for s in &mut p.segments {
        if s.start >= at - 0.001 {
            s.start += delta;
            s.end += delta;
        }
    }
    for l in &mut p.layers {
        if l.kind != "video" && l.start >= at - 0.001 {
            l.start += delta;
            l.end += delta;
        }
    }
    for m in &mut p.music {
        if m.start >= at - 0.001 {
            m.start += delta;
            m.end += delta;
        }
    }
}

/// Xoá khoảng `[a, b]` trên timeline khỏi video và ripple (dồn trái) toàn bộ
/// clip video, phụ đề, lớp phủ, nhạc nền để giữ đồng bộ.
/// Trả về `false` (không thay đổi gì) nếu không còn đoạn video nào.
pub fn ripple_delete_timeline_range(p: &mut Project, a: f64, b: f64) -> bool {
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    let tl_dur = p.timeline_duration();
    let a = a.clamp(0.0, tl_dur);
    let b = b.clamp(a, tl_dur);
    if b - a < 0.02 {
        return false;
    }
    let clips = p.effective_video_clips();
    let mut cursor = 0.0;
    let mut next_clips: Vec<VideoClip> = Vec::new();
    for c in &clips {
        let len = (c.source_end - c.source_start).max(0.0);
        next_clips.extend(subtract_clip_range(c, cursor, a, b));
        cursor += len;
    }
    next_clips.retain(|c| c.source_end - c.source_start > 0.02);
    if next_clips.is_empty() {
        return false;
    }
    if let Some(m) = &p.media {
        normalize_video_clips(&mut next_clips, m.duration);
    }
    p.video_clips = next_clips;
    ripple_other_tracks(p, a, b);
    true
}

/// Nhân bản một clip video (chèn ngay sau nó) và đẩy các track phía sau sang phải.
/// Trả về id clip mới.
pub fn duplicate_video_clip_after(p: &mut Project, id: &str) -> Option<String> {
    let clips = p.effective_video_clips();
    let idx = clips.iter().position(|c| c.id == id)?;
    let len = (clips[idx].source_end - clips[idx].source_start).max(0.0);
    if len <= 0.02 {
        return None;
    }
    let (_, te) = clip_timeline_range(&clips, idx);
    let mut next = clips.clone();
    let mut dup = clips[idx].clone();
    dup.id = new_id();
    let nid = dup.id.clone();
    next.insert(idx + 1, dup);
    shift_tracks_after(p, te, len);
    p.video_clips = next;
    if let Some(m) = &p.media {
        normalize_video_clips(&mut p.video_clips, m.duration);
    }
    Some(nid)
}

pub fn feature_for(l: &Layer) -> Option<&'static str> {
    match l.kind.as_str() {
        "video" => None,
        "subtitle" => Some("subtitle"),
        "glass" => Some("glass"),
        "text" => Some("text"),
        "image" => Some("image"),
        "overlay" => Some("overlay"),
        _ => None,
    }
}
pub fn active_layer(p: &Project, l: &Layer, t: f64) -> bool {
    !l.hidden
        && feature_for(l).map(|f| p.features.get(f)).unwrap_or(true)
        && t >= l.start
        && t < l.end
}
pub fn format_time(n: f64) -> String {
    let m = (n / 60.0).floor() as i64;
    let s = n % 60.0;
    format!("{:02}:{:05.2}", m.max(0), s.max(0.0))
}
pub fn format_bytes(bytes: f64) -> String {
    if !bytes.is_finite() || bytes <= 0.0 {
        return "0 MB".into();
    }
    if bytes >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", bytes / 1024.0 / 1024.0 / 1024.0)
    } else {
        format!("{:.0} MB", bytes / 1024.0 / 1024.0)
    }
}
pub fn speech_text(s: &Segment) -> String {
    if !s.tts_text.is_empty() {
        s.tts_text.clone()
    } else if !s.subtitle.is_empty() {
        s.subtitle.clone()
    } else if !s.translation.is_empty() {
        s.translation.clone()
    } else {
        s.original.clone()
    }
}
pub fn tts_fingerprint(s: &Segment) -> String {
    let v = json!([
        "segment-atempo-v3",
        s.original,
        s.translation,
        s.subtitle,
        s.tts_text,
        speech_text(s),
        s.voice,
        s.speed,
        s.start,
        s.end,
        s.delay
    ]);
    serde_json::to_string(&v).unwrap_or_default()
}
/// Returns true when any field changed.
pub fn edit_segment_text(s: &mut Segment, changes: SegmentChanges) -> bool {
    let mut changed = false;
    if let Some(ref translation) = changes.translation {
        if *translation != s.translation {
            if changes.subtitle.is_none() && !s.subtitle.is_empty() && s.subtitle == s.translation {
                s.subtitle = translation.clone();
            }
            if changes.tts_text.is_none()
                && !s.tts_text.is_empty()
                && s.tts_text == s.translation
            {
                s.tts_text = translation.clone();
            }
            s.translation = translation.clone();
            changed = true;
        }
    }
    if let Some(ref subtitle) = changes.subtitle {
        if *subtitle != s.subtitle {
            if changes.tts_text.is_none()
                && !s.tts_text.is_empty()
                && s.tts_text == s.subtitle
            {
                s.tts_text = subtitle.clone();
            }
            s.subtitle = subtitle.clone();
            changed = true;
        }
    }
    if let Some(ref t) = changes.tts_text {
        if *t != s.tts_text {
            s.tts_text = t.clone();
            changed = true;
        }
    }
    changed
}
#[derive(Default, Clone)]
pub struct SegmentChanges {
    pub translation: Option<String>,
    pub subtitle: Option<String>,
    pub tts_text: Option<String>,
}

pub fn srt(p: &Project, kind: &str) -> String {
    let stamp = |t: f64| {
        let ms = (t * 1000.0).round() as i64;
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            (ms / 60_000) % 60,
            (ms / 1000) % 60,
            ms % 1000
        )
    };
    // Translated text: prefer the edited subtitle, then the translation, and
    // fall back to the recognized original when the translation step has not
    // run yet so exported SRT cues never end up with empty content.
    let translated = |s: &Segment| -> String {
        if !s.subtitle.trim().is_empty() {
            s.subtitle.clone()
        } else if !s.translation.trim().is_empty() {
            s.translation.clone()
        } else {
            s.original.clone()
        }
    };
    let mut segs: Vec<&Segment> = p.segments.iter().collect();
    segs.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    segs.iter()
        .enumerate()
        .map(|(i, s)| {
            let text = match kind {
                "original" => s.original.clone(),
                "bilingual" => {
                    let tr = translated(s);
                    if tr.trim().is_empty() || tr.trim() == s.original.trim() {
                        s.original.clone()
                    } else if s.original.trim().is_empty() {
                        tr
                    } else {
                        format!("{}\n{}", s.original, tr)
                    }
                }
                _ => translated(s),
            };
            format!("{}\n{} --> {}\n{}\n", i + 1, stamp(s.start), stamp(s.end), text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Clone, Debug)]
pub struct WarningItem {
    pub text: String,
    pub id: Option<String>,
    pub step: String,
    pub time: Option<f64>,
}
pub fn warnings(p: &Project) -> Vec<WarningItem> {
    let mut out = Vec::new();
    if p.media.is_none() {
        out.push(WarningItem {
            text: "Chưa có media nguồn".into(),
            id: None,
            step: "recognition".into(),
            time: None,
        });
    }
    let mut sorted: Vec<&Segment> = p.segments.iter().collect();
    sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    for (i, s) in sorted.iter().enumerate() {
        let mut add = |text: &str, step: &str| {
            out.push(WarningItem {
                text: text.into(),
                id: Some(s.id.clone()),
                step: step.into(),
                time: Some(s.start),
            });
        };
        if p.features.recognition && !s.verified {
            add("Transcript chưa kiểm tra", "recognition");
        }
        if p.features.translation && s.translation.is_empty() {
            add("Chưa có bản dịch", "translation");
        }
        if p.features.subtitle {
            if i > 0 && sorted[i - 1].end > s.start {
                add("Phụ đề chồng thời gian", "subtitle");
            }
            let txt = if !s.subtitle.is_empty() { &s.subtitle } else { &s.translation };
            let len = txt.chars().count() as f64;
            if s.end > s.start && len / (s.end - s.start) > 25.0 {
                add("Phụ đề đọc quá nhanh", "subtitle");
            }
        }
        if p.features.dubbing {
            if s.audio.is_empty() {
                add("Chưa tạo giọng đọc", "dubbing");
            } else if s.audio_fingerprint != tts_fingerprint(s) {
                add("Giọng đọc cần tạo lại sau khi sửa", "dubbing");
            }
            let next_start = sorted
                .get(i + 1)
                .map(|n| n.start.min(n.start + n.delay))
                .unwrap_or(f64::INFINITY);
            let timeline_dur = {
                let d = p.timeline_duration();
                if d.is_finite() && d > 0.0 {
                    d
                } else {
                    f64::INFINITY
                }
            };
            let slot_end = (s.end + MAX_BORROW_SECONDS)
                .min(timeline_dur)
                .min(next_start);
            if s.audio_duration > 0.0
                && s.start + s.delay + s.audio_duration > slot_end + 0.001
                && s.overflow == "warn"
            {
                add("Giọng đọc dài hơn slot; không tự cắt lời", "dubbing");
            }
        }
    }
    for l in &p.layers {
        if l.hidden || feature_for(l).map(|f| !p.features.get(f)).unwrap_or(false) {
            continue;
        }
        if l.kind == "text" || l.kind == "image" {
            let margin = if l.kind == "text" { p.canvas.width * 0.05 } else { 0.0 };
            if l.x < margin
                || l.y < margin
                || l.x + l.width * l.scale > p.canvas.width - margin
                || l.y + l.height * l.scale > p.canvas.height - margin
            {
                out.push(WarningItem {
                    text: format!(
                        "{}: ngoài {}",
                        l.name,
                        if margin > 0.0 { "Safe Area" } else { "canvas" }
                    ),
                    id: Some(l.id.clone()),
                    step: "design".into(),
                    time: Some(l.start),
                });
            }
        }
    }
    out
}

// ---------- Audio timeline ----------
#[derive(Clone)]
pub struct SpeechWindow {
    pub start: f64,
    pub end: f64,
    pub duration: f64,
}
pub fn ordered_segments(p: &Project) -> Result<Vec<&Segment>, String> {
    let mut list: Vec<&Segment> = p.segments.iter().collect();
    list.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut ids = std::collections::HashSet::new();
    for s in &list {
        if !ids.insert(s.id.as_str()) {
            return Err(format!("Duplicate segment ID: {}", s.id));
        }
    }
    Ok(list)
}
pub fn speech_window_for(
    p: &Project,
    s: &Segment,
    sorted: &[&Segment],
    index: usize,
    borrow: f64,
) -> SpeechWindow {
    let start = s.start + s.delay;
    let next = sorted.get(index + 1);
    let timeline_dur = {
        let d = p.timeline_duration();
        if d.is_finite() && d > 0.0 {
            d
        } else {
            f64::INFINITY
        }
    };
    let end = (s.end + borrow)
        .min(timeline_dur)
        .min(
            next.map(|n| n.start.min(n.start + n.delay))
                .unwrap_or(f64::INFINITY),
        );
    let delay_samples = (start * AUDIO_RATE as f64).round();
    let available_samples = (end * AUDIO_RATE as f64).floor() - delay_samples;
    let start_q = delay_samples / AUDIO_RATE as f64;
    let duration = available_samples / AUDIO_RATE as f64;
    SpeechWindow {
        start: start_q,
        end,
        duration,
    }
}
pub fn speech_window(p: &Project, s: &Segment) -> SpeechWindow {
    let sorted = ordered_segments(p).unwrap_or_default();
    let index = sorted.iter().position(|x| x.id == s.id).unwrap_or(0);
    speech_window_for(p, s, &sorted, index, MAX_BORROW_SECONDS)
}
pub fn speech_window_preferred(p: &Project, s: &Segment) -> SpeechWindow {
    let sorted = ordered_segments(p).unwrap_or_default();
    let index = sorted.iter().position(|x| x.id == s.id).unwrap_or(0);
    speech_window_for(p, s, &sorted, index, 0.0)
}

#[derive(Clone)]
pub struct AudioEntry {
    pub segment: Segment,
    pub start: f64,
    pub end: f64,
    pub delay_samples: i64,
    pub delay_ms: f64,
}
pub fn audio_timeline(p: &Project, strict: bool) -> Result<Vec<AudioEntry>, String> {
    let sorted = ordered_segments(p)?;
    let mut entries = Vec::new();
    for (index, s) in sorted.iter().enumerate() {
        if speech_text(s).trim().is_empty() && s.audio.is_empty() {
            continue;
        }
        let window = speech_window_for(p, s, &sorted, index, MAX_BORROW_SECONDS);
        let valid = !s.audio.is_empty()
            && s.audio_fingerprint == tts_fingerprint(s)
            && s.audio_duration.is_finite()
            && s.audio_duration > 0.0
            && window.start >= 0.0
            && s.audio_duration <= window.duration + 1.0 / AUDIO_RATE as f64;
        if !valid {
            if strict {
                return Err(format!(
                    "Segment {}: TTS thiếu, đã cũ hoặc tràn timestamp; hãy tạo lại giọng đọc.",
                    s.id
                ));
            }
            continue;
        }
        let delay_samples = (window.start * AUDIO_RATE as f64).round() as i64;
        entries.push(AudioEntry {
            segment: (*s).clone(),
            start: delay_samples as f64 / AUDIO_RATE as f64,
            end: delay_samples as f64 / AUDIO_RATE as f64 + s.audio_duration,
            delay_samples,
            delay_ms: window.start * 1000.0,
        });
    }
    let mut previous_end = 0.0;
    let mut out = Vec::new();
    for e in entries {
        if e.start + 1.0 / (AUDIO_RATE as f64) < previous_end {
            if strict {
                return Err(format!(
                    "Segment {}: delay gây chồng tiếng; hãy kiểm tra timestamp.",
                    e.segment.id
                ));
            }
            continue;
        }
        previous_end = e.end;
        out.push(e);
    }
    Ok(out)
}

// ---------- composition ----------
pub fn xml_escape(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
pub fn wrap_text(text: &str, l: &Layer) -> Vec<String> {
    let denom = l.font_size * 0.57 + l.letter_spacing;
    let max = if denom > 0.0 {
        ((l.width - l.padding * 2.0) / denom).floor().max(1.0) as usize
    } else {
        1
    };
    let mut result = Vec::new();
    for line in text.split('\n') {
        let mut chars: Vec<char> = line.chars().collect();
        if chars.is_empty() {
            result.push(String::new());
            continue;
        }
        while !chars.is_empty() {
            let mut end = max.min(chars.len());
            if end < chars.len() {
                if let Some(space) = chars[..end].iter().rposition(|c| *c == ' ') {
                    if (space as f64) > max as f64 * 0.45 {
                        end = space + 1;
                    }
                }
            }
            let part: String = chars.drain(..end).collect();
            result.push(part.trim().to_string());
        }
    }
    if result.is_empty() {
        result.push(String::new());
    }
    result
}
pub fn layer_svg_inner(l: &Layer, text: &str, image_url: &str) -> String {
    let w = l.width;
    let h = l.height;
    let clip = format!("c{}", l.id.replace('-', ""));
    let lines = wrap_text(text, l);
    let line_h = l.font_size * l.line_height;
    let x = if l.align == "left" {
        l.padding
    } else if l.align == "right" {
        w - l.padding
    } else {
        w / 2.0
    };
    let anchor = if l.align == "left" {
        "start"
    } else if l.align == "right" {
        "end"
    } else {
        "middle"
    };
    let y = (h - lines.len() as f64 * line_h) / 2.0 + l.font_size;
    let shape = if l.circle {
        format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"/>",
            w / 2.0,
            h / 2.0,
            w / 2.0,
            h / 2.0
        )
    } else {
        format!("<rect width=\"{}\" height=\"{}\" rx=\"{}\"/>", w, h, l.radius)
    };
    let tspans: String = lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            format!(
                "<tspan x=\"{}\" dy=\"{}\">{}</tspan>",
                x,
                if i > 0 { line_h } else { 0.0 },
                xml_escape(line)
            )
        })
        .collect();
    let outline = if l.kind == "subtitle" && l.background_opacity < 0.3 {
        format!(
            " stroke=\"#000\" stroke-opacity=\"0.9\" stroke-width=\"{}\" stroke-linejoin=\"round\" paint-order=\"stroke\"",
            (l.font_size * 0.09).max(1.5)
        )
    } else {
        String::new()
    };
    let inner_content = if l.kind == "image" {
        format!(
            "<image href=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"xMidYMid slice\"/>",
            xml_escape(image_url),
            w,
            h
        )
    } else if l.kind == "glass" {
        String::new()
    } else {
        format!(
            "<text x=\"{}\" y=\"{}\" text-anchor=\"{}\" font-family=\"{}\" font-size=\"{}\" font-weight=\"{}\" letter-spacing=\"{}\"{} fill=\"{}\">{}</text>",
            x,
            y,
            anchor,
            xml_escape(&l.font),
            l.font_size,
            l.font_weight,
            l.letter_spacing,
            outline,
            xml_escape(&l.color),
            tspans
        )
    };
    let border = if l.border > 0.0 {
        format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"/>",
            l.border / 2.0,
            l.border / 2.0,
            w - l.border,
            h - l.border,
            if l.circle { w.min(h) / 2.0 } else { l.radius },
            xml_escape(&l.color),
            l.border
        )
    } else {
        String::new()
    };
    // Subtitle backgrounds must stay readable (alpha >= 200/255 ≈ 0.784).
    // Subtitle background opacity is honoured as-is; text-only subtitles get an outline.
    let bg_opacity = l.background_opacity;
    format!(
        "<defs><clipPath id=\"{clip}\">{shape}</clipPath><filter id=\"shadow\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\"><feDropShadow dx=\"0\" dy=\"{}\" stdDeviation=\"{}\" flood-opacity=\"0.6\"/></filter></defs><g opacity=\"{}\"{}><g clip-path=\"url(#{clip})\"><rect width=\"{}\" height=\"{}\" fill=\"{}\" fill-opacity=\"{}\"/>{}</g>{}</g>",
        l.shadow / 4.0,
        l.shadow / 3.0,
        l.opacity,
        if l.shadow > 0.0 { " filter=\"url(#shadow)\"" } else { "" },
        w,
        h,
        xml_escape(&l.background),
        bg_opacity,
        inner_content,
        border
    )
}
pub fn layer_svg(l: &Layer, text: &str, image_url: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}</svg>",
        l.width,
        l.height,
        l.width,
        l.height,
        layer_svg_inner(l, text, image_url)
    )
}
/// Standalone layer SVG with a transparent margin so shadows are not clipped.
pub fn layer_svg_margin(l: &Layer, text: &str, image_url: &str, margin: f64) -> String {
    let m = margin.max(0.0);
    let w = l.width + 2.0 * m;
    let h = l.height + 2.0 * m;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\">{}</svg>",
        w,
        h,
        -m,
        -m,
        w,
        h,
        layer_svg_inner(l, text, image_url)
    )
}
pub fn canvas_svg_sized(
    p: &Project,
    l: &Layer,
    text: &str,
    image_url: &str,
    out_w: f64,
    out_h: f64,
) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{out_w}\" height=\"{out_h}\" viewBox=\"0 0 {} {}\"><g transform=\"translate({} {}) rotate({}) scale({}) translate({} {})\">{}</g></svg>",
        p.canvas.width,
        p.canvas.height,
        l.x + l.width / 2.0,
        l.y + l.height / 2.0,
        l.rotation,
        l.scale,
        -l.width / 2.0,
        -l.height / 2.0,
        layer_svg_inner(l, text, image_url)
    )
}
pub fn canvas_svg_empty(out_w: f64, out_h: f64) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{out_w}\" height=\"{out_h}\" viewBox=\"0 0 {out_w} {out_h}\"/>"
    )
}

// ---------- bộ prompt dịch SRT ----------
pub const CUSTOM_PROMPT_ID: &str = "custom";
/// Let the AI analyse the whole subtitle file and choose genre/style/pronouns itself.
pub const AUTO_PROMPT_ID: &str = "auto";
pub const AUTO_PROMPT_TEMPLATE: &str = "Dịch file sau sang tiếng Việt. Trước khi dịch, hãy tự đọc và phân tích toàn bộ nội dung phụ đề để xác định thể loại, bối cảnh, quan hệ nhân vật, cách xưng hô và phong cách ngôn ngữ phù hợp; sau đó dịch nhất quán theo phân tích đó. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm, không bỏ sót, không gộp đoạn và giữ nguyên mốc thời gian của file srt.";
pub const DEFAULT_CUSTOM_PROMPT: &str =
    "Dịch file sau sang tiếng Việt. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm và giữ nguyên mốc thời gian của file srt.";

/// (id, tên thể loại, mô tả ngắn, prompt). `{SO_DOAN}` được thay bằng số đoạn của dự án.
pub const TRANSLATION_PROMPTS: [(&str, &str, &str, &str); 10] = [
    (
        "school",
        "Thanh xuân vườn trường",
        "Học đường, ngôn tình tuổi trẻ.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại thanh xuân vườn trường Trung Quốc. Vì vậy, hãy sử dụng từ ngữ hiện đại, tự nhiên, mang đậm phong cách học đường, ngôn tình tuổi trẻ. Các đại từ nhân xưng và cách xưng hô giữa các nhân vật phải phù hợp với lứa tuổi học sinh, sinh viên, thầy cô giáo (phân chia ngôi thứ, bạn bè, thanh mai trúc mã rõ ràng, gần gũi). Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "historical",
        "Cổ trang võ hiệp",
        "Giang hồ cổ trang, từ Hán Việt, xưng hô theo lối cổ.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại cổ trang võ hiệp Trung Quốc. Vì vậy, hãy sử dụng từ ngữ Hán Việt theo phong cách cổ trang võ hiệp. Các đại từ nhân xưng phải theo lối cổ (ta, ngươi, huynh, đệ, tại hạ, các hạ, tiền bối, vãn bối...), phân chia ngôi thứ và vai vế giữa các nhân vật phải rõ ràng, nhất quán từ đầu đến cuối. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm, không bỏ sót, không gộp đoạn, và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "kim_dung",
        "Kiếm hiệp kiểu Kim Dung",
        "Hào sảng, môn phái, ân oán giang hồ.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại kiếm hiệp kinh điển kiểu Kim Dung. Vì vậy, hãy sử dụng từ Hán Việt giang hồ (môn phái, chưởng môn, nội công, bí kíp, ân oán giang hồ...) với giọng văn hào sảng, dứt khoát. Các đại từ nhân xưng theo lối cổ: tại hạ, các hạ, lão phu, tiểu muội, sư huynh, sư đệ, sư phụ, tiền bối, vãn bối; phân định rõ thứ bậc sư môn và vai vế giữa các nhân vật, giữ nhất quán toàn bản dịch. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "tien_hiep",
        "Tiên hiệp, huyền huyễn tu chân",
        "Tu tiên, tông môn, sư đồ, cấp bậc tu vi.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại tiên hiệp, huyền huyễn tu chân. Vì vậy, hãy sử dụng nhiều từ Hán Việt đúng chất tu tiên (tu vi, linh khí, đạo hữu, tiên môn, sư tôn, đồ nhi, bổn tọa, lão phu, tại hạ...) với văn phong thanh thoát, trang trọng. Các đại từ nhân xưng theo lối cổ, thể hiện rõ cấp bậc tu vi và vai vế sư đồ, tông môn giữa các nhân vật; xưng hô phải nhất quán từ đầu đến cuối. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm, không bỏ sót hay gộp đoạn, và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "cung_dau",
        "Cung đấu, cổ trang cung đình",
        "Hậu cung, triều đình, lễ nghi, địa vị.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại cổ trang cung đình, cung đấu Trung Quốc. Vì vậy, hãy sử dụng từ Hán Việt trang nghiêm, đúng lễ nghi triều đình (bệ hạ, hoàng thượng, hoàng hậu, quý phi, nương nương, thần thiếp, thần, nô tì, bổn cung, ai gia...). Các đại từ nhân xưng và lối xưng hô phải thể hiện đúng địa vị, thứ bậc giữa vua, phi tần, quan lại và cung nhân, rõ ràng và nhất quán toàn bản; lời thoại tinh tế, hàm súc. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "ngon_tinh_co_dai",
        "Ngôn tình cổ đại",
        "Lãng mạn, mềm mại, nhã nhặn.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại ngôn tình cổ đại Trung Quốc. Vì vậy, hãy sử dụng từ Hán Việt giàu hình ảnh, nhã nhặn, giữ cảm xúc tinh tế, không quá sống sượng. Các đại từ nhân xưng theo lối cổ (chàng, nàng, thiếp, ta, tiểu thư, công tử, phu quân, nương tử...), phân chia ngôi thứ và quan hệ giữa các nhân vật phải rõ ràng, nhất quán, đặc biệt trong các cảnh tình cảm. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "lich_su",
        "Lịch sử chính kịch",
        "Triều chính, quân sự, quân thần, trang trọng.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại lịch sử chính kịch Trung Hoa. Vì vậy, hãy sử dụng từ Hán Việt chuẩn mực về quan chế, quân sự, triều chính (tướng quân, thừa tướng, chủ công, mạt tướng, bổn vương, thần...) với câu văn gãy gọn, mạnh mẽ, uy nghiêm. Các đại từ nhân xưng theo lối cổ, thể hiện rõ chức tước, quân thần và vai vế giữa các nhân vật, nhất quán từ đầu đến cuối. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "hai_co_trang",
        "Hài hước cổ trang",
        "Dí dỏm, tinh nghịch nhưng vẫn giữ chất Hán Việt.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại cổ trang hài hước Trung Quốc. Vì vậy, hãy sử dụng từ Hán Việt và đại từ nhân xưng theo lối cổ (ta, ngươi, huynh đài, tiểu đệ, lão huynh, các hạ...), giọng văn dí dỏm, có thể thêm chút tinh nghịch trong lời thoại nhưng không lạc khỏi bối cảnh cổ đại. Phân chia ngôi thứ và vai vế giữa các nhân vật phải rõ ràng, nhất quán. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm, không bỏ sót hay gộp đoạn, và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "modern",
        "Đô thị ngôn tình, tổng tài",
        "Hiện đại, công sở, tình cảm đô thị.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại ngôn tình đô thị, tổng tài Trung Quốc. Vì vậy, hãy sử dụng từ ngữ hiện đại, tự nhiên, mượt mà, mang phong cách công sở và tình cảm đô thị, hạn chế từ Hán Việt cổ. Các đại từ nhân xưng và cách xưng hô (anh, em, cô, tôi, cậu, tổng giám đốc, thư ký...) phải phù hợp với địa vị, tuổi tác và mức độ thân thiết giữa các nhân vật, rõ ràng và nhất quán. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm và giữ nguyên mốc thời gian của file srt.",
    ),
    (
        "trinh_tham",
        "Trinh thám, hình sự",
        "Phá án, điều tra, căng thẳng.",
        "Dịch file sau sang tiếng Việt. Chú ý quan trọng: nội dung tệp đính kèm thuộc thể loại trinh thám, hình sự Trung Quốc. Vì vậy, hãy sử dụng từ ngữ hiện đại, chính xác, súc tích, đúng thuật ngữ điều tra và pháp y (hiện trường, nghi phạm, nhân chứng, giám định, vụ án...), giữ không khí căng thẳng, logic. Các đại từ nhân xưng và cách xưng hô giữa cảnh sát, nghi phạm, nhân chứng phải đúng vai vế và nhất quán từ đầu đến cuối. Bản dịch cần đầy đủ {SO_DOAN} đoạn theo tệp đính kèm và giữ nguyên mốc thời gian của file srt.",
    ),
];

pub fn translation_prompt_template(p: &Project) -> String {
    if p.translation_prompt_preset == AUTO_PROMPT_ID {
        AUTO_PROMPT_TEMPLATE.to_string()
    } else if p.translation_prompt_preset == CUSTOM_PROMPT_ID {
        if p.translation_custom_prompt.trim().is_empty() {
            DEFAULT_CUSTOM_PROMPT.to_string()
        } else {
            p.translation_custom_prompt.clone()
        }
    } else {
        TRANSLATION_PROMPTS
            .iter()
            .find(|(id, ..)| *id == p.translation_prompt_preset)
            .map(|(_, _, _, text)| (*text).to_string())
            .unwrap_or_else(|| TRANSLATION_PROMPTS[0].3.to_string())
    }
}
pub fn fill_translation_prompt(template: &str, segment_count: usize) -> String {
    template.replace("{SO_DOAN}", &segment_count.to_string())
}
pub fn project_translation_prompt_for(p: &Project, segment_count: usize) -> String {
    let mut prompt = fill_translation_prompt(&translation_prompt_template(p), segment_count);
    let notes = p.translation_context_notes.trim();
    if !notes.is_empty() {
        prompt.push_str("\n\nNgữ cảnh bổ sung (bảng tên, quan hệ nhân vật, cách xưng hô, thuật ngữ...):\n");
        prompt.push_str(notes);
    }
    prompt
}
pub fn project_translation_prompt(p: &Project) -> String {
    project_translation_prompt_for(p, p.segments.len())
}

pub const SOURCE_LANGS: [(&str, &str); 24] = [
    ("auto", "Tự động"),
    ("zh", "中文 · Tiếng Trung"),
    ("vi", "Tiếng Việt"),
    ("en", "English"),
    ("ja", "日本語 · Tiếng Nhật"),
    ("ko", "한국어 · Tiếng Hàn"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("pl", "Polski"),
    ("nl", "Nederlands"),
    ("sv", "Svenska"),
    ("tr", "Türkçe"),
    ("th", "ไทย"),
    ("id", "Bahasa Indonesia"),
    ("ms", "Bahasa Melayu"),
    ("tl", "Filipino"),
    ("ar", "العربية"),
    ("hi", "हिन्दी"),
    ("bn", "বাংলা"),
];
pub const OCR_LANGS: [(&str, &str); 8] = [
    ("zh", "中文 · Tiếng Trung (ưu tiên)"),
    ("vi", "Tiếng Việt"),
    ("en", "English"),
    ("ja", "日本語 · Tiếng Nhật"),
    ("ko", "한국어 · Tiếng Hàn"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
];
/// Project-level OCR device selection. Empty value inherits the global
/// `Settings.rapid_ocr_device` (CPU by default).
pub const OCR_DEVICE_OPTIONS: [(&str, &str); 9] = [
    ("", "Theo cài đặt chung"),
    ("cpu", "CPU (tương thích mọi phần cứng)"),
    ("auto", "Tự động (GPU nếu có, không thì CPU)"),
    ("gpu", "GPU (tự dò, lỗi thì CPU)"),
    ("cuda", "CUDA (NVIDIA)"),
    ("directml", "DirectML (Windows)"),
    ("coreml", "CoreML (macOS)"),
    ("rocm", "ROCm (AMD, Linux)"),
    ("tensorrt", "TensorRT (NVIDIA)"),
];
/// Global default OCR device, used when a project does not override it.
pub const GLOBAL_OCR_DEVICE_OPTIONS: [(&str, &str); 8] = [
    ("cpu", "CPU (mặc định, tương thích mọi phần cứng)"),
    ("auto", "Tự động (GPU nếu có, không thì CPU)"),
    ("gpu", "GPU (tự dò, lỗi thì CPU)"),
    ("cuda", "CUDA (NVIDIA)"),
    ("directml", "DirectML (Windows)"),
    ("coreml", "CoreML (macOS)"),
    ("rocm", "ROCm (AMD, Linux)"),
    ("tensorrt", "TensorRT (NVIDIA)"),
];

// ---------- settings ----------
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub model: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_api_key: bool,
}
impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            id: new_id(),
            name: "Provider".into(),
            provider: "openai".into(),
            base_url: String::new(),
            api_key: None,
            model: String::new(),
            enabled: true,
            has_api_key: false,
        }
    }
}
pub const PROVIDER_PRESETS: [(&str, &str, &str); 4] = [
    ("openai", "https://api.openai.com/v1", "gpt-4o-mini"),
    ("anthropic", "https://api.anthropic.com", "claude-haiku-4-5"),
    ("gemini", "https://generativelanguage.googleapis.com", "gemini-2.5-flash"),
    ("ollama", "http://127.0.0.1:11434", "qwen3:8b"),
];

pub const TRANSLATION_INPUT_MIN: f64 = 1024.0;
pub const TRANSLATION_INPUT_MAX: f64 = 1_000_000.0;
pub const TRANSLATION_OUTPUT_MIN: f64 = 128.0;
pub const TRANSLATION_OUTPUT_MAX: f64 = 128_000.0;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ReasoningLevel {
    pub level: String,
    pub api_value: String,
}
impl Default for ReasoningLevel {
    fn default() -> Self {
        Self {
            level: "low".into(),
            api_value: "low".into(),
        }
    }
}

pub const REASONING_LEVEL_OPTIONS: [(&str, &str); 7] = [
    ("minimal", "minimal"),
    ("low", "low"),
    ("medium", "medium"),
    ("high", "high"),
    ("xhigh", "xhigh"),
    ("max", "max"),
    ("none", "none"),
];

pub fn default_reasoning_levels() -> Vec<ReasoningLevel> {
    ["low", "medium", "high", "xhigh", "max"]
        .iter()
        .map(|v| ReasoningLevel {
            level: (*v).into(),
            api_value: (*v).into(),
        })
        .collect()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub provider: String,
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub model: String,
    pub providers: Vec<ProviderConfig>,
    pub translation_input_tokens: f64,
    pub translation_output_tokens: f64,
    /// When true, translation uses the logged-in QCut AI platform proxy
    /// instead of the locally configured providers below.
    pub use_platform_ai: bool,
    pub translation_auto_compress: bool,
    pub reasoning_levels_enabled: bool,
    /// One-time marker used to migrate old settings to default reasoning "medium".
    #[serde(default)]
    pub reasoning_medium_default_migrated: bool,
    pub reasoning_levels: Vec<ReasoningLevel>,
    pub whisper_model: String,
    pub whisper_device: String,
    pub rapid_ocr_device: String,
    pub whisper_compute: String,
    pub whisper_vad: bool,
    pub piper: String,
    pub piper_model: String,
    pub ffmpeg: String,
    pub ffprobe: String,
    pub export_dir: String,
    pub update_url: String,
    pub update_check_on_startup: bool,
    pub has_api_key: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: "openai".into(),
            base_url: "http://127.0.0.1:11434/v1".into(),
            api_key: None,
            model: "qwen3:8b".into(),
            providers: Vec::new(),
            translation_input_tokens: 500_000.0,
            translation_output_tokens: 128_000.0,
            use_platform_ai: false,
            translation_auto_compress: true,
            reasoning_levels_enabled: true,
            reasoning_medium_default_migrated: false,
            reasoning_levels: default_reasoning_levels(),
            whisper_model: String::new(),
            whisper_device: "cpu".into(),
            rapid_ocr_device: "cpu".into(),
            whisper_compute: "int8".into(),
            whisper_vad: true,
            piper: String::new(),
            piper_model: String::new(),
            ffmpeg: String::new(),
            ffprobe: String::new(),
            export_dir: String::new(),
            update_url: crate::update::default_update_url(),
            update_check_on_startup: true,
            has_api_key: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ExportComponents {
    pub video: bool,
    pub original: bool,
    pub subtitle: bool,
    pub glass: bool,
    pub dubbing: bool,
    pub text: bool,
    pub image: bool,
    pub music: bool,
    pub overlay: bool,
}
impl Default for ExportComponents {
    fn default() -> Self {
        Self {
            video: true,
            original: true,
            subtitle: true,
            glass: true,
            dubbing: true,
            text: true,
            image: true,
            music: true,
            overlay: true,
        }
    }
}
impl ExportComponents {
    pub fn get(&self, k: &str) -> bool {
        match k {
            "subtitle" => self.subtitle,
            "glass" => self.glass,
            "text" => self.text,
            "image" => self.image,
            "overlay" => self.overlay,
            _ => true,
        }
    }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut bool> {
        Some(match k {
            "subtitle" => &mut self.subtitle,
            "glass" => &mut self.glass,
            "text" => &mut self.text,
            "image" => &mut self.image,
            "overlay" => &mut self.overlay,
            "video" => &mut self.video,
            "original" => &mut self.original,
            "dubbing" => &mut self.dubbing,
            "music" => &mut self.music,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ExportOptions {
    pub resolution: String,
    pub width: f64,
    pub height: f64,
    pub fps: String,
    pub codec: String,
    pub quality: f64,
    pub bitrate: f64,
    pub audio_bitrate: f64,
    pub hardware: bool,
    pub subtitle_mode: String,
    pub components: ExportComponents,
    /// Preset encoder phần mềm: ultrafast..veryslow.
    pub preset: String,
    /// Profile codec phần mềm: "auto" | "baseline" | "main" | "high".
    pub profile: String,
    /// GOP / keyframe interval (frames). 0 = để encoder tự chọn.
    pub gop: f64,
    /// Số B-frame (encoder phần mềm). 0 = để encoder tự chọn.
    pub bframes: f64,
    /// Số luồng encoder/filter; 0 = tự động theo số nhân CPU.
    pub threads: f64,
    /// "auto" hoặc tên encoder phần cứng cụ thể (vd h264_nvenc).
    pub hardware_encoder: String,
    /// Độ sâu màu đầu ra: 8 (mặc định) hoặc 10 (H.265 main10, libx265 phần mềm).
    pub bit_depth: f64,
}
impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            resolution: "1080".into(),
            width: 1920.0,
            height: 1080.0,
            fps: "original".into(),
            codec: "h264".into(),
            quality: 23.0,
            bitrate: 0.0,
            audio_bitrate: 192.0,
            hardware: true,
            subtitle_mode: "hard".into(),
            components: ExportComponents::default(),
            preset: "medium".into(),
            profile: "auto".into(),
            gop: 0.0,
            bframes: 0.0,
            threads: 0.0,
            hardware_encoder: "auto".into(),
            bit_depth: 8.0,
        }
    }
}

/// Tùy chọn cho tính năng "Cắt video": cắt một đoạn [start, end] của media nguồn.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TrimOptions {
    /// Thời điểm bắt đầu (giây).
    pub start: f64,
    /// Thời điểm kết thúc (giây). Giá trị <= 0 nghĩa là lấy tới hết media.
    pub end: f64,
    /// "encode" = render lại H.264/AAC (chính xác từng khung hình);
    /// "copy" = sao chép luồng, không render lại (nhanh, có thể lệch tới keyframe).
    pub mode: String,
    /// Tên file đầu ra (không bắt buộc, không cần phần mở rộng).
    pub file_name: String,
}
impl Default for TrimOptions {
    fn default() -> Self {
        Self {
            start: 0.0,
            end: 0.0,
            mode: "encode".into(),
            file_name: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub project_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub status: String,
    pub progress: f64,
    pub step: String,
    pub error: String,
    pub created: String,
    pub updated: String,
    pub result: String,
    pub payload: Value,
}

// ---------- Whisper catalog (faster-whisper / CTranslate2) ----------
pub struct WhisperModelFile {
    pub name: &'static str,
    pub bytes: u64,
}
pub struct WhisperModelDef {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub repo: &'static str,
    pub files: &'static [WhisperModelFile],
    pub bytes: u64,
    pub recommended: bool,
}

const FS_TINY: [WhisperModelFile; 4] = [
    WhisperModelFile { name: "config.json", bytes: 2_249 },
    WhisperModelFile { name: "model.bin", bytes: 75_538_270 },
    WhisperModelFile { name: "tokenizer.json", bytes: 2_203_239 },
    WhisperModelFile { name: "vocabulary.txt", bytes: 459_861 },
];
const FS_BASE: [WhisperModelFile; 4] = [
    WhisperModelFile { name: "config.json", bytes: 2_309 },
    WhisperModelFile { name: "model.bin", bytes: 145_217_532 },
    WhisperModelFile { name: "tokenizer.json", bytes: 2_203_239 },
    WhisperModelFile { name: "vocabulary.txt", bytes: 459_861 },
];
const FS_SMALL: [WhisperModelFile; 4] = [
    WhisperModelFile { name: "config.json", bytes: 2_370 },
    WhisperModelFile { name: "model.bin", bytes: 483_546_902 },
    WhisperModelFile { name: "tokenizer.json", bytes: 2_203_239 },
    WhisperModelFile { name: "vocabulary.txt", bytes: 459_861 },
];
const FS_MEDIUM: [WhisperModelFile; 4] = [
    WhisperModelFile { name: "config.json", bytes: 2_257 },
    WhisperModelFile { name: "model.bin", bytes: 1_527_906_378 },
    WhisperModelFile { name: "tokenizer.json", bytes: 2_203_239 },
    WhisperModelFile { name: "vocabulary.txt", bytes: 459_861 },
];
const FS_LARGE_V3_TURBO: [WhisperModelFile; 5] = [
    WhisperModelFile { name: "config.json", bytes: 2_263 },
    WhisperModelFile { name: "model.bin", bytes: 1_617_884_929 },
    WhisperModelFile { name: "preprocessor_config.json", bytes: 340 },
    WhisperModelFile { name: "tokenizer.json", bytes: 2_710_337 },
    WhisperModelFile { name: "vocabulary.json", bytes: 1_068_114 },
];

pub const WHISPER_MODELS: [WhisperModelDef; 5] = [
    WhisperModelDef {
        id: "tiny",
        label: "Tiny",
        description: "Nhẹ nhất, tải nhanh, độ chính xác thấp. Phù hợp máy yếu.",
        repo: "Systran/faster-whisper-tiny",
        files: &FS_TINY,
        bytes: 78_203_619,
        recommended: false,
    },
    WhisperModelDef {
        id: "base",
        label: "Base",
        description: "Nhẹ, nhanh và cân bằng hơn Tiny. Phù hợp CPU phổ thông.",
        repo: "Systran/faster-whisper-base",
        files: &FS_BASE,
        bytes: 147_882_941,
        recommended: false,
    },
    WhisperModelDef {
        id: "small",
        label: "Small",
        description: "Cân bằng tốc độ và độ chính xác. Chạy tốt trên CPU.",
        repo: "Systran/faster-whisper-small",
        files: &FS_SMALL,
        bytes: 486_212_372,
        recommended: false,
    },
    WhisperModelDef {
        id: "medium",
        label: "Medium",
        description: "Chính xác cao hơn Small nhưng nặng và chậm hơn trên CPU.",
        repo: "Systran/faster-whisper-medium",
        files: &FS_MEDIUM,
        bytes: 1_530_571_735,
        recommended: false,
    },
    WhisperModelDef {
        id: "large-v3-turbo",
        label: "Large-v3 Turbo",
        description: "Gần bằng large-v3 nhưng nhanh hơn nhiều. Khuyến nghị cho đa số video.",
        repo: "mobiuslabsgmbh/faster-whisper-large-v3-turbo",
        files: &FS_LARGE_V3_TURBO,
        bytes: 1_621_665_983,
        recommended: true,
    },
];
pub fn whisper_model_id(value: &str) -> String {
    let normalized = value.trim().replace('\\', "/");
    let normalized = normalized.trim_end_matches('/');
    if normalized.is_empty() {
        return String::new();
    }
    let tail = normalized.rsplit('/').next().unwrap_or("");
    WHISPER_MODELS
        .iter()
        .find(|m| {
            tail == m.id
                || tail == format!("ggml-{}.bin", m.id)
                || tail == format!("ggml-{}", m.id)
                || tail == format!("faster-whisper-{}", m.id)
        })
        .map(|m| m.id.to_string())
        .unwrap_or_default()
}

// Library catalogs
pub struct LibraryItem {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub file: &'static str,
}
pub const OVERLAY_CATALOG: [LibraryItem; 6] = [
    LibraryItem { id: "snow", name: "Tuyết rơi", desc: "Bông tuyết nhẹ, rơi chậm", file: "lib-overlay-snow.mp4" },
    LibraryItem { id: "blizzard", name: "Bão tuyết", desc: "Tuyết dày, gió xiên", file: "lib-overlay-blizzard.mp4" },
    LibraryItem { id: "rain", name: "Mưa", desc: "Mưa rào, hạt mảnh", file: "lib-overlay-rain.mp4" },
    LibraryItem { id: "sparkle", name: "Bụi vàng", desc: "Hạt sáng lấp lánh bay lên", file: "lib-overlay-sparkle.mp4" },
    LibraryItem { id: "bokeh", name: "Bokeh", desc: "Đốm sáng mờ trôi chậm", file: "lib-overlay-bokeh.mp4" },
    LibraryItem { id: "embers", name: "Tàn lửa", desc: "Đốm lửa cam bay lên", file: "lib-overlay-embers.mp4" },
];
pub const MUSIC_CATALOG: [LibraryItem; 4] = [
    LibraryItem { id: "calm", name: "Buông bỏ sự phụ thuộc nơi anh", desc: "", file: "lib-music-1.mp3" },
    LibraryItem { id: "warm", name: "Là em tự đa tình", desc: "", file: "lib-music-2.mp3" },
    LibraryItem { id: "dream", name: "Trang giấy cuối cùng", desc: "", file: "lib-music-3.mp3" },
    LibraryItem { id: "pulse", name: "Đào hoa nặc", desc: "Arpeggio đều, vui tươi vừa phải", file: "lib-music-4.mp3" },
];
pub fn is_library_file(f: &str) -> bool {
    f.starts_with("lib-")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub id: String,
    pub label: String,
    pub created: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetData {
    pub layers: Vec<Layer>,
    pub canvas: Canvas,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetRecord {
    pub id: String,
    pub name: String,
    pub data: PresetData,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub updated: String,
    pub created: String,
    pub media: Option<Media>,
    pub segments: usize,
    pub status: String,
}

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434/v1";
pub fn export_dir_default() -> String {
    dirs::home_dir()
        .map(|h| h.join(if cfg!(target_os = "macos") { "Movies" } else { "Videos" }).join("QCut"))
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn json_pretty(v: &impl Serialize) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(text: &str) -> Segment {
        Segment::new(0.0, 2.0, text.to_string(), "zh".into())
    }

    #[test]
    fn srt_translated_falls_back_to_original_when_untranslated() {
        let mut p = Project::default();
        p.segments = vec![sample("你好")];
        let text = srt(&p, "translated");
        assert!(text.contains("00:00:00,000 --> 00:00:02,000"));
        assert!(text.contains("你好"), "SRT translated must not be empty: {text}");
    }

    #[test]
    fn srt_translated_prefers_subtitle_then_translation() {
        let mut p = Project::default();
        let mut s = sample("你好");
        s.translation = "Xin chào".into();
        p.segments = vec![s.clone()];
        assert!(srt(&p, "translated").contains("Xin chào"));

        s.subtitle = "Xin chào (phụ đề)".into();
        p.segments = vec![s];
        assert!(srt(&p, "translated").contains("Xin chào (phụ đề)"));
    }

    #[test]
    fn srt_bilingual_hides_empty_translation() {
        let mut p = Project::default();
        p.segments = vec![sample("你好")];
        let text = srt(&p, "bilingual");
        assert!(text.contains("你好"));
        assert!(!text.contains("你好\n\n"), "no empty trailing line: {text}");

        p.segments[0].translation = "Xin chào".into();
        let text = srt(&p, "bilingual");
        assert!(text.contains("你好\nXin chào"));
    }

    #[test]
    fn srt_numbers_sorted_cues() {
        let mut p = Project::default();
        let mut later = sample("câu sau");
        later.start = 5.0;
        later.end = 6.0;
        let mut earlier = sample("câu trước");
        earlier.start = 1.0;
        earlier.end = 2.0;
        p.segments = vec![later, earlier];
        let text = srt(&p, "original");
        let first = text.find("câu trước").unwrap_or(usize::MAX);
        let second = text.find("câu sau").unwrap_or(usize::MAX);
        assert!(first < second);
        assert!(text.starts_with("1\n00:00:01,000 --> 00:00:02,000"));
    }

    #[test]
    fn speech_text_priority() {
        let mut s = sample("gốc");
        assert_eq!(speech_text(&s), "gốc");
        s.translation = "dịch".into();
        assert_eq!(speech_text(&s), "dịch");
        s.subtitle = "phụ đề".into();
        assert_eq!(speech_text(&s), "phụ đề");
        s.tts_text = "tts".into();
        assert_eq!(speech_text(&s), "tts");
    }

    #[test]
    fn edit_segment_text_propagates_shared_values() {
        let mut s = sample("gốc");
        s.translation = "dịch".into();
        s.subtitle = "dịch".into();
        s.tts_text = "dịch".into();
        assert!(edit_segment_text(
            &mut s,
            SegmentChanges {
                translation: Some("dịch mới".into()),
                ..Default::default()
            }
        ));
        assert_eq!(s.translation, "dịch mới");
        assert_eq!(s.subtitle, "dịch mới");
        assert_eq!(s.tts_text, "dịch mới");
        assert!(!edit_segment_text(
            &mut s,
            SegmentChanges {
                translation: Some("dịch mới".into()),
                ..Default::default()
            }
        ));
    }

    #[test]
    fn speech_window_respects_next_segment_and_media_end() {
        let mut p = Project::default();
        let mut first = sample("một");
        first.start = 1.0;
        first.end = 2.0;
        let mut second = sample("hai");
        second.start = 3.0;
        second.end = 4.0;
        p.segments = vec![first.clone(), second];
        p.media = Some(Media {
            file: "ref-x.mp4".into(),
            name: "x.mp4".into(),
            duration: 2.5,
            width: 640.0,
            height: 360.0,
            fps: 25.0,
            codec: "h264".into(),
            has_audio: true,
            thumbnail: String::new(),
            waveform: Vec::new(),
        });
        let window = speech_window(&p, &first);
        assert!(window.start >= 1.0);
        assert!(window.end <= 2.5);
        assert!(window.duration > 0.0);
        assert!(window.duration <= 1.5 + 1e-9);
    }

    #[test]
    fn audio_timeline_strict_rejects_missing_tts() {
        let mut p = Project::default();
        p.segments = vec![sample("một")];
        assert!(audio_timeline(&p, true).is_err());
        assert!(audio_timeline(&p, false).unwrap_or_default().is_empty());
    }

    #[test]
    fn project_json_roundtrip_keeps_segments_and_layers() {
        let mut p = create_project("Kiểm tra");
        p.segments = vec![sample("你好")];
        p.segments[0].translation = "Xin chào".into();
        let raw = serde_json::to_string(&p).unwrap();
        let back: Project = serde_json::from_str(&raw).unwrap();
        assert_eq!(back.name, "Kiểm tra");
        assert_eq!(back.segments.len(), 1);
        assert_eq!(back.segments[0].translation, "Xin chào");
        assert_eq!(back.layers.len(), 3);
    }

    #[test]
    fn whisper_model_id_normalizes_paths() {
        assert_eq!(whisper_model_id("tiny"), "tiny");
        assert_eq!(whisper_model_id("ggml-base.bin"), "base");
        assert_eq!(whisper_model_id("models/faster-whisper-small"), "small");
        assert_eq!(whisper_model_id("C:\\models\\ggml-tiny"), "tiny");
        assert_eq!(whisper_model_id("unknown"), "");
    }

    #[test]
    fn format_helpers() {
        assert_eq!(format_time(65.5), "01:05.50");
        assert_eq!(format_bytes(0.0), "0 MB");
        assert_eq!(format_bytes(1024.0 * 1024.0), "1 MB");
        assert_eq!(format_bytes(1024.0 * 1024.0 * 1024.0), "1.00 GB");
    }

    #[test]
    fn wrap_text_wraps_long_lines() {
        let layer = Layer {
            width: 100.0,
            font_size: 20.0,
            padding: 0.0,
            ..Default::default()
        };
        let lines = wrap_text("hello world hello world", &layer);
        assert!(lines.len() > 1, "expected multiple lines: {lines:?}");
        assert_eq!(wrap_text("", &layer), vec![String::new()]);
    }

    #[test]
    fn xml_escape_covers_special_characters() {
        assert_eq!(
            xml_escape("<a & \"b\">"),
            "&lt;a &amp; &quot;b&quot;&gt;"
        );
    }

    #[test]
    fn subtitle_background_migration_only_touches_old_layers() {
        let mut p = create_project("migrate");
        for l in &mut p.layers {
            if l.kind == "subtitle" {
                l.background = "#101827".into();
                l.background_opacity = 0.9;
                l.radius = 8.0;
            }
        }
        p.migrate_subtitle_backgrounds();
        let sub = p.layers.iter().find(|l| l.kind == "subtitle").unwrap();
        assert_eq!(sub.background_opacity, 0.0);
        assert_eq!(sub.radius, 0.0);
    }

    fn clip_test_project() -> Project {
        let mut p = create_project("clips");
        p.media = Some(Media {
            file: "a.mp4".into(),
            name: "a.mp4".into(),
            duration: 10.0,
            width: 640.0,
            height: 360.0,
            fps: 25.0,
            codec: "h264".into(),
            has_audio: true,
            thumbnail: String::new(),
            waveform: Vec::new(),
        });
        p.segments = vec![
            Segment::new(1.0, 3.0, "Một hai ba bốn".into(), "vi".into()),
            Segment::new(6.0, 8.0, "Sáu bảy tám".into(), "vi".into()),
        ];
        p.music = vec![Music {
            start: 0.0,
            end: 10.0,
            ..Default::default()
        }];
        p
    }

    #[test]
    fn split_video_clip_and_identity_flags() {
        let mut p = clip_test_project();
        assert!(p.video_is_full_source());
        assert_eq!(p.timeline_duration(), 10.0);
        let right = split_video_clip_at(&mut p, 4.0).expect("split");
        assert_eq!(p.video_clips.len(), 2);
        assert_eq!((p.video_clips[0].source_start, p.video_clips[0].source_end), (0.0, 4.0));
        assert_eq!((p.video_clips[1].source_start, p.video_clips[1].source_end), (4.0, 10.0));
        assert_eq!(p.video_clips[1].id, right);
        // Tách liền kề vẫn phủ toàn bộ nguồn → vẫn có thể dùng đường fast-path.
        assert!(p.video_is_full_source());
        assert_eq!(p.timeline_duration(), 10.0);
        assert_eq!(p.source_at_timeline(5.0), Some((1, 5.0)));
        assert!(split_video_clip_at(&mut p, 4.0).is_none());
    }

    #[test]
    fn ripple_delete_middle_clip_closes_gap_and_shifts_tracks() {
        let mut p = clip_test_project();
        split_video_clip_at(&mut p, 4.0).unwrap();
        split_video_clip_at(&mut p, 7.0).unwrap();
        // clips: [0,4], [4,7], [7,10]; xoá clip giữa [4,7]
        assert!(ripple_delete_timeline_range(&mut p, 4.0, 7.0));
        assert_eq!(p.video_clips.len(), 2);
        assert_eq!((p.video_clips[0].source_start, p.video_clips[0].source_end), (0.0, 4.0));
        assert_eq!((p.video_clips[1].source_start, p.video_clips[1].source_end), (7.0, 10.0));
        assert!(!p.video_is_full_source());
        assert_eq!(p.timeline_duration(), 7.0);
        assert_eq!(p.source_at_timeline(5.0), Some((1, 8.0)));
        // Đoạn phụ đề [1,3] giữ nguyên; [6,8] bị cắt đầu 1s và dời về [3,5].
        assert_eq!(p.segments[0].start, 1.0);
        assert_eq!(p.segments[0].end, 3.0);
        // [6,8] mất phần [6,7] nằm trong vùng xoá, phần [7,8] dồn về [4,5].
        assert_eq!(p.segments[1].start, 4.0);
        assert_eq!(p.segments[1].end, 5.0);
        // Nhạc nền co lại theo timeline.
        assert_eq!(p.music[0].end, 7.0);
        // Không thể xoá toàn bộ video.
        assert!(!ripple_delete_timeline_range(&mut p, 0.0, 100.0));
    }

    #[test]
    fn duplicate_video_clip_shifts_later_tracks() {
        let mut p = clip_test_project();
        split_video_clip_at(&mut p, 5.0).unwrap();
        assert_eq!(p.video_clips.len(), 2);
        let first_id = p.video_clips[0].id.clone();
        let nid = duplicate_video_clip_after(&mut p, &first_id).expect("dup");
        assert_eq!(p.video_clips.len(), 3);
        assert_eq!(p.video_clips[1].id, nid);
        assert_eq!(
            (
                p.video_clips[1].source_start,
                p.video_clips[1].source_end
            ),
            (0.0, 5.0)
        );
        // Clip [0,5] được nhân bản nên timeline dài 15s; track sau mốc 5s dời +5s.
        assert_eq!(p.timeline_duration(), 15.0);
        assert_eq!(p.segments[1].start, 11.0);
        assert_eq!(p.segments[1].end, 13.0);
    }
}
