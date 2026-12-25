use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, ComboBox, Context, CornerRadius, DragValue, FontId,
    Frame, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind,
    TextEdit, TextureHandle, TextureOptions, Ui, Vec2, vec2,
};
use serde_json::{json, Value};

use crate::db::Db;
use crate::icons;
use crate::icons::Ic;
use crate::theme;
use crate::library;
use crate::model::*;
use crate::process::{self, PiperVoice, resolve_tools};
use crate::translation;
use crate::update;
use crate::whisper_download;

mod studio_extra;
mod ui_shell;
mod ui_studio;

use ui_shell::TextEditMenuExt;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Recognition,
    Translation,
    Subtitle,
    Dubbing,
    Design,
    Music,
    Export,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::Recognition => "Nhận dạng",
            Tab::Translation => "Dịch",
            Tab::Subtitle => "Phụ đề",
            Tab::Dubbing => "Lồng tiếng",
            Tab::Design => "Thiết kế",
            Tab::Music => "Nhạc nền",
            Tab::Export => "Xuất video",
        }
    }
    const ALL: [Tab; 7] = [
        Tab::Recognition,
        Tab::Translation,
        Tab::Subtitle,
        Tab::Dubbing,
        Tab::Design,
        Tab::Music,
        Tab::Export,
    ];
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Providers,
    Tools,
    Models,
    Appearance,
    Account,
}

#[derive(Clone, PartialEq)]
enum TlSel {
    None,
    VideoClip(String),
    Segment(String),
    Layer(String),
    Music(String),
}

/// Resize handle of the selected preview layer (corners + edge midpoints).
#[derive(Clone, Copy, PartialEq, Eq)]
enum DragHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

impl DragHandle {
    const ALL: [DragHandle; 8] = [
        DragHandle::Nw,
        DragHandle::N,
        DragHandle::Ne,
        DragHandle::E,
        DragHandle::Se,
        DragHandle::S,
        DragHandle::Sw,
        DragHandle::W,
    ];
    fn local_signs(self) -> (f64, f64) {
        match self {
            DragHandle::Nw => (-1.0, -1.0),
            DragHandle::N => (0.0, -1.0),
            DragHandle::Ne => (1.0, -1.0),
            DragHandle::E => (1.0, 0.0),
            DragHandle::Se => (1.0, 1.0),
            DragHandle::S => (0.0, 1.0),
            DragHandle::Sw => (-1.0, 1.0),
            DragHandle::W => (-1.0, 0.0),
        }
    }
    fn cursor(self) -> egui::CursorIcon {
        match self {
            DragHandle::Nw | DragHandle::Se => egui::CursorIcon::ResizeNwSe,
            DragHandle::Ne | DragHandle::Sw => egui::CursorIcon::ResizeNeSw,
            DragHandle::N | DragHandle::S => egui::CursorIcon::ResizeVertical,
            DragHandle::E | DragHandle::W => egui::CursorIcon::ResizeHorizontal,
        }
    }
}

/// Live direct-manipulation gesture on a preview layer (move or handle resize).
/// One gesture becomes a single undo step via `undo_base` pushed on release.
/// Kéo chọn vùng OCR trực tiếp trên preview.
#[derive(Clone, Copy, PartialEq)]
enum OcrDragMode {
    /// Vẽ vùng mới.
    New,
    /// Di chuyển vùng hiện có.
    Move,
    /// Kéo cạnh/góc: bitmask 1=trái, 2=trên, 4=phải, 8=dưới.
    Resize(u8),
}

#[derive(Clone)]
struct OcrDrag {
    mode: OcrDragMode,
    orig: OcrRegion,
    /// Điểm bấm, tỉ lệ 0..1 theo khung video.
    anchor: (f64, f64),
}

#[derive(Clone)]
struct LayerDrag {
    id: String,
    handle: Option<DragHandle>,
    undo_base: Project,
    orig: Layer,
    press_video: Pos2,
    changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AutoStage {
    Recognition,
    Translation,
    Dubbing,
    Export,
}

impl AutoStage {
    fn index(self) -> usize {
        match self {
            AutoStage::Recognition => 0,
            AutoStage::Translation => 1,
            AutoStage::Dubbing => 2,
            AutoStage::Export => 3,
        }
    }
    fn kind(self) -> &'static str {
        match self {
            AutoStage::Recognition => "recognition",
            AutoStage::Translation => "translation",
            AutoStage::Dubbing => "dubbing",
            AutoStage::Export => "export",
        }
    }
    fn label(self) -> &'static str {
        match self {
            AutoStage::Recognition => "Nhận dạng",
            AutoStage::Translation => "Dịch",
            AutoStage::Dubbing => "Lồng tiếng",
            AutoStage::Export => "Xuất video",
        }
    }
    fn next(self) -> Option<AutoStage> {
        match self {
            AutoStage::Recognition => Some(AutoStage::Translation),
            AutoStage::Translation => Some(AutoStage::Dubbing),
            AutoStage::Dubbing => Some(AutoStage::Export),
            AutoStage::Export => None,
        }
    }
}

#[derive(Clone)]
struct AutoPipeline {
    stage: AutoStage,
    job_id: Option<String>,
}

pub struct App {
    db: Arc<Db>,
    settings: Settings,
    api_key_input: String,
    projects: Vec<ProjectSummary>,
    thumbs: HashMap<String, TextureHandle>,
    project: Option<Project>,
    saved_revision: i64,
    saved_project: Option<Project>,
    last_frame_project: Option<Project>,
    undo: Vec<Project>,
    redo: Vec<Project>,
    skip_history: bool,
    dirty: bool,
    db_changed: bool,
    tab: Tab,
    selected_segment: Option<String>,
    checked: HashSet<String>,
    selected_layer: Option<String>,
    layer_drag: Option<LayerDrag>,
    /// Snap guide lines (in video coordinates) shown while dragging a layer.
    snap_guide_v: Option<f32>,
    snap_guide_h: Option<f32>,
    segment_filter: String,
    playhead: f64,
    playing: bool,
    video: crate::video_frames::VideoFrames,
    audio: crate::audio_play::AudioPlayer,
    last_tick: Instant,
    jobs: Vec<Job>,
    last_job_poll: Instant,
    preview_error: String,
    preview_engine: crate::preview::Engine,
    preview_cache: HashMap<String, (u64, TextureHandle)>,
    preview_pending: HashMap<String, u64>,
    preview_images: HashMap<String, String>,
    glass_cache: HashMap<String, TextureHandle>,
    glass_pending: HashSet<String>,
    glass_last: HashMap<String, TextureHandle>,
    glass_frame: Option<crate::preview::Frame>,
    thumb_tex: Option<TextureHandle>,
    thumb_key: String,
    voices: Vec<PiperVoice>,
    show_settings: bool,
    settings_tab: SettingsTab,
    settings_msg: String,
    deps: Option<Value>,
    model_status: Option<Value>,
    last_model_poll: Instant,
    storage_text: String,
    provider_tests: Arc<Mutex<HashMap<String, String>>>,
    show_versions: bool,
    versions: Vec<VersionInfo>,
    versions_for: String,
    new_version_label: String,
    show_presets: bool,
    presets: Vec<PresetRecord>,
    new_preset_name: String,
    export: ExportOptions,
    srt_kind: String,
    new_name: String,
    rename_id: Option<String>,
    rename_name: String,
    confirm_delete: Option<String>,
    pending_back: bool,
    header_rename: bool,
    reload_requested: bool,
    add_overlay_id: String,
    add_music_id: String,
    toast: Option<(String, bool, Instant)>,
    preview_zoom: f32,
    ocr_region_edit: bool,
    ocr_drag: Option<OcrDrag>,
    preview_volume: f32,
    preview_muted: bool,
    dash_query: String,
    dash_create_open: bool,
    feature_menu: bool,
    show_jobs: bool,
    /// Hộp thoại "Xuất video" (cấu hình, mở từ nút Xuất trên header).
    show_export: bool,
    /// Hộp thoại tiến trình/kết quả xuất video (mở sau khi bấm nút Xuất video).
    show_export_progress: bool,
    /// Job export đang theo dõi trong hộp thoại tiến trình.
    export_job_id: Option<String>,
    tl_sel: TlSel,
    /// Menu chuột phải trên clip video: (vị trí màn hình, id clip, thời điểm timeline).
    video_ctx: Option<(Pos2, String, f64)>,
    /// Chỉ số clip video đang hiển thị ở preview (reset stream khi đổi clip).
    video_clip_index: Option<usize>,
    logo_tex: Option<TextureHandle>,
    timeline_zoom: f32,
    /// Resizable panel sizes (logical points).
    left_w: f32,
    right_w: f32,
    timeline_h: f32,
    /// Warnings popover under the preview status pill.
    show_warnings: bool,
    /// Show the original-language subtitle when no new subtitle is active.
    show_original_subtitle: bool,
    /// Background update checker state shared with its worker thread.
    update_state: Arc<Mutex<update::UpdateState>>,
    /// Automatic end-to-end pipeline (Recognition → Translation → Dubbing → Export).
    auto_pipeline: Option<AutoPipeline>,
    /// QCut AI account/token state shared with background network threads.
    account: Arc<Mutex<crate::account::AccountState>>,
    acc_email: String,
    acc_password: String,
    acc_name: String,
    acc_package_id: String,
    acc_provider: String,
    /// Login/register popup (opened from the bottom-left account button on the dashboard).
    show_login_modal: bool,
    show_plans_modal: bool,
    /// After a successful login from "Gói & Token", open the packages modal.
    open_plans_after_login: bool,
    show_auto_modal: bool,
    auto_engine: String,
    auto_source_platform: bool,
    auth_register: bool,
    /// Background model-info probe for the custom AI provider fields.
    probe_sig: String,
    probe_pending_sig: String,
    probe_started: Option<Instant>,
    probe_result: Arc<Mutex<Option<Result<Value, String>>>>,
    probe_info: String,
    /// Kết quả dò năng lực phần cứng cho hộp thoại Xuất video (chạy nền).
    hw_caps: Arc<Mutex<Option<crate::export::hardware::HardwareCapabilities>>>,
    hw_probe_target: Arc<Mutex<Option<String>>>,
}

// ---------- shared UI helpers ----------

/// Truncate `text` with an ellipsis so it fits within `max_w` pixels.
pub(crate) fn elide_for_width(ui: &Ui, text: &str, font: &egui::FontId, max_w: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    let full_w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), theme::text())
        .size()
        .x;
    if full_w <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for cut in (0..chars.len()).rev() {
        let cand: String = chars.iter().take(cut).collect::<String>() + "…";
        let cw = ui
            .painter()
            .layout_no_wrap(cand.clone(), font.clone(), theme::text())
            .size()
            .x;
        if cw <= max_w || cut == 0 {
            return cand;
        }
    }
    "…".to_owned()
}

/// Wrapped helper label (notes, warnings, descriptions) that never clips horizontally.
fn note(ui: &mut Ui, text: &str, color: Color32, size: f32) {
    ui.add(egui::Label::new(RichText::new(text).size(size).color(color)).wrap());
}

/// Slim 5px progress bar with rounded track, used across the app instead of
/// the default chunky pill.
fn progress_bar(ui: &mut Ui, frac: f32, color: Color32) {
    let w = ui.available_width();
    let h = 5.0_f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let radius = CornerRadius::same(3);
    ui.painter().rect_filled(rect, radius, theme::panel3());
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let fw = (rect.width() * f).max(h).min(rect.width());
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(fw, h)),
            radius,
            color,
        );
    }
}

fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let result = Frame::new()
        .inner_margin(Margin { left: 0, right: 0, top: 4, bottom: 10 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .font(theme::font_semibold(12.5))
                            .color(theme::text()),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
            }
            add(ui)
        })
        .inner;
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0, theme::line());
    ui.add_space(4.0);
    result
}

fn stat_chip(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    Frame::new()
        .fill(theme::panel2())
        .stroke(Stroke::new(1.0, theme::line()))
        .corner_radius(5)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.set_min_width(w);
            ui.set_max_width(w);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.add(
                    egui::Label::new(RichText::new(label).size(11.5).color(theme::muted())).wrap(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(value).strong().size(12.5).color(color))
                            .wrap(),
                    );
                });
            });
        });
}

/// Open a folder in the platform file manager.
fn open_folder(path: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
}

/// Label-above-control form field: fits any panel width without clipping.
fn field(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        // Sliders sit inside labels/values: keep them within the panel width.
        ui.spacing_mut().slider_width = (ui.available_width() - 56.0).clamp(60.0, 190.0);
        ui.add(
            egui::Label::new(
                RichText::new(label)
                    .font(theme::font_medium(11.5))
                    .color(theme::muted()),
            )
            .wrap(),
        );
        add(ui);
    });
    ui.add_space(2.0);
}

fn num_field(ui: &mut Ui, label: &str, value: &mut f64, min: f64, max: f64, speed: f64) {
    field(ui, label, |ui| {
        // Fill the panel width (same right edge as the "Tên" text field).
        let w = ui.available_width().max(60.0);
        ui.add_sized(
            [w, 26.0],
            DragValue::new(value).range(min..=max).speed(speed),
        );
    });
}

/// Two numeric fields side by side in equal-width columns (e.g. X / Y).
#[allow(clippy::too_many_arguments)]
fn num_field_pair(
    ui: &mut Ui,
    la: &str,
    va: &mut f64,
    mina: f64,
    maxa: f64,
    sa: f64,
    lb: &str,
    vb: &mut f64,
    minb: f64,
    maxb: f64,
    sb: f64,
) {
    ui.columns(2, |cols| {
        num_field(&mut cols[0], la, va, mina, maxa, sa);
        num_field(&mut cols[1], lb, vb, minb, maxb, sb);
    });
}

fn combo_pairs(ui: &mut Ui, id: &str, current: &mut String, options: &[(&str, &str)]) {
    let selected = options
        .iter()
        .find(|(v, _)| *v == current.as_str())
        .map(|(_, l)| *l)
        .unwrap_or(current.as_str());
    let w = ui.available_width().clamp(60.0, 4096.0);
    let font = theme::font_medium(13.0);
    let shown = elide_for_width(ui, selected, &font, (w - 30.0).max(24.0));
    ComboBox::from_id_salt(id)
        .width(w)
        .selected_text(RichText::new(shown).size(13.0))
        .show_ui(ui, |ui| {
            ui.set_min_width(w.max(180.0));
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
            ui.spacing_mut().interact_size.y = 24.0;
            for (v, l) in options {
                ui.selectable_value(current, (*v).to_string(), *l);
            }
        });
}

fn combo_owned(ui: &mut Ui, id: &str, current: &mut String, options: &[(String, String)]) {
    let selected = options
        .iter()
        .find(|(v, _)| v == current)
        .map(|(_, l)| l.clone())
        .unwrap_or_else(|| current.clone());
    let w = ui.available_width().clamp(60.0, 4096.0);
    let font = theme::font_medium(13.0);
    let shown = elide_for_width(ui, &selected, &font, (w - 30.0).max(24.0));
    ComboBox::from_id_salt(id)
        .width(w)
        .selected_text(RichText::new(shown).size(13.0))
        .show_ui(ui, |ui| {
            ui.set_min_width(w.max(180.0));
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
            ui.spacing_mut().interact_size.y = 24.0;
            for (v, l) in options {
                ui.selectable_value(current, v.clone(), l);
            }
        });
}

fn action_button(ui: &mut Ui, text: &str) -> bool {
    crate::icons::btn_full(ui, None, text, crate::icons::Btn::Primary, 34.0)
}

fn action_button_icon(ui: &mut Ui, ic: crate::icons::Ic, text: &str) -> bool {
    crate::icons::btn_full(ui, Some(ic), text, crate::icons::Btn::Primary, 34.0)
}

fn soft_button(ui: &mut Ui, text: &str) -> bool {
    crate::icons::btn_full(ui, None, text, crate::icons::Btn::Secondary, 32.0)
}
fn parse_hex(hex: &str) -> Color32 {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return Color32::from_rgb(r, g, b);
        }
    }
    Color32::WHITE
}

fn color_field(ui: &mut Ui, label: &str, hex: &mut String) {
    field(ui, label, |ui| {
        let mut c = parse_hex(hex);
        if ui.color_edit_button_srgba(&mut c).changed() {
            *hex = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        }
        ui.monospace(hex.as_str());
    });
}

fn opt_secret(ui: &mut Ui, opt: &mut Option<String>, width: f32) {
    let mut v = opt.clone().unwrap_or_default();
    if TextEdit::singleline(&mut v)
        .password(true)
        .desired_width(width)
        .hint_text("API key (bỏ trống nếu không cần)")
        .show_ctx_secret(ui)
        .changed()
    {
        *opt = if v.is_empty() { None } else { Some(v) };
    }
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "import" => "Nhập media",
        "recognition" => "Nhận dạng",
        "translation" => "Dịch",
        "dubbing" => "Lồng tiếng",
        "export" => "Xuất video",
        _ => "Tác vụ",
    }
}

fn status_label(status: &str) -> &'static str {
    match status {
        "queued" => "Đang chờ",
        "processing" => "Đang chạy",
        "completed" => "Hoàn thành",
        "failed" => "Thất bại",
        "cancelled" => "Đã hủy",
        _ => "Không rõ",
    }
}

fn status_color(status: &str) -> Color32 {
    match status {
        "completed" => theme::ok(),
        "failed" => theme::err(),
        "cancelled" => theme::muted(),
        "processing" => theme::accent2(),
        "queued" => theme::warn(),
        _ => theme::muted(),
    }
}

fn layer_icon(kind: &str) -> &'static str {
    match kind {
        "video" => "[Video]",
        "subtitle" => "[Phụ đề]",
        "glass" => "[Kính]",
        "text" => "[Chữ]",
        "image" => "[Ảnh]",
        "overlay" => "[Hiệu ứng]",
        _ => "[Lớp]",
    }
}

fn basename(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string())
}

/// Resolve the path in a job result to a usable absolute path.
/// `savedTo` is already absolute; a relative `file` name refers to `<data>/assets`.
fn resolve_result_path(db: &Db, raw: &str) -> String {
    let p = Path::new(raw);
    if p.is_absolute() {
        return raw.to_string();
    }
    if let Ok(asset) = db.asset(raw) {
        return asset.to_string_lossy().to_string();
    }
    let in_root = db.root.join(raw);
    if in_root.exists() {
        return in_root.to_string_lossy().to_string();
    }
    db.assets_dir().join(raw).to_string_lossy().to_string()
}

fn job_result_path(db: &Db, job: &Job) -> Option<String> {
    if job.result.trim().is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(&job.result).ok()?;
    let raw = v
        .get("savedTo")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| v.get("file").and_then(Value::as_str).filter(|s| !s.is_empty()))?;
    Some(resolve_result_path(db, raw))
}

fn hash_str(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn texture_from_bytes(ctx: &Context, bytes: &[u8]) -> Option<TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let color = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture(
        format!("qcut-tex-{}", new_id()),
        color,
        TextureOptions::LINEAR,
    ))
}

/// New subtitle text (translated / edited subtitle) active at `t`, without falling back to the source.
/// Chỉ trả về câu đang nằm đúng trong [start, end) của playhead; ngoài khoảng đó là rỗng.
fn active_new_subtitle_text(p: &Project, t: f64) -> String {
    match p.segments.iter().find(|s| t >= s.start && t < s.end) {
        Some(s) if !s.subtitle.is_empty() => s.subtitle.clone(),
        Some(s) if !s.translation.is_empty() => s.translation.clone(),
        _ => String::new(),
    }
}

/// Original-language text of the active segment (rỗng nếu playhead không nằm trong câu nào).
fn active_original_subtitle_text(p: &Project, t: f64) -> String {
    p.segments
        .iter()
        .find(|s| t >= s.start && t < s.end)
        .map(|s| s.original.clone())
        .unwrap_or_default()
}

/// Text drawn by the preview/subtitle layers: exactly one subtitle at a time.
/// Original ("hard") subtitle only appears when the user enabled it and no new subtitle overlaps.
fn preview_subtitle_text(p: &Project, t: f64, show_original: bool) -> String {
    let new_text = active_new_subtitle_text(p, t);
    if !new_text.is_empty() {
        return new_text;
    }
    // Before any subtitle/translation exists, show the recognized text so the layer is visible
    // (export falls back to the original text the same way).
    let any_new = p
        .segments
        .iter()
        .any(|s| !s.subtitle.is_empty() || !s.translation.is_empty());
    if show_original || !any_new {
        let orig = active_original_subtitle_text(p, t);
        if !orig.is_empty() {
            return orig;
        }
    }
    String::new()
}

/// Gộp thay đổi từ DB (tác vụ nền) với thay đổi cục bộ chưa lưu theo từng trường.
/// Trả về `None` khi hai bên cùng sửa một trường theo hai cách khác nhau.
fn merge_project_three_way(base: &Project, local: &Project, remote: &Project) -> Option<Project> {
    if local.id != base.id || remote.id != base.id {
        return None;
    }
    let mut merged = local.clone();
    macro_rules! merge_field {
        ($field:ident) => {
            if remote.$field == base.$field {
                // DB không đổi trường này: giữ thay đổi cục bộ (nếu có).
            } else if local.$field == base.$field || local.$field == remote.$field {
                merged.$field = remote.$field.clone();
            } else {
                return None;
            }
        };
    }
    merge_field!(name);
    merge_field!(source);
    merge_field!(target);
    merge_field!(features);
    merge_field!(media);
    merge_field!(segments);
    merge_field!(dubbing_voice);
    merge_field!(layers);
    merge_field!(music);
    merge_field!(mix);
    merge_field!(canvas);
    merge_field!(recognition_engine);
    merge_field!(ocr);
    merge_field!(translation_prompt_preset);
    merge_field!(translation_custom_prompt);
    merge_field!(translation_context_notes);
    merge_field!(translation_reasoning_level);
    merged.id = remote.id.clone();
    merged.revision = remote.revision;
    merged.updated = remote.updated.clone();
    merged.created = remote.created.clone();
    Some(merged)
}

fn active_subtitle_text(p: &Project, t: f64) -> String {
    match p.segments.iter().find(|s| t >= s.start && t < s.end) {
        Some(s) if !s.subtitle.is_empty() => s.subtitle.clone(),
        Some(s) if !s.translation.is_empty() => s.translation.clone(),
        Some(s) => s.original.clone(),
        None => String::new(),
    }
}

fn preview_image_url(db: &Db, asset: &str) -> String {
    if asset.is_empty() {
        return String::new();
    }
    let Ok(path) = db.asset(asset) else {
        return String::new();
    };
    let Ok(bytes) = fs::read(&path) else {
        return String::new();
    };
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_lowercase();
    let mime = if ext == "jpg" || ext == "jpeg" {
        "image/jpeg"
    } else if ext == "webp" {
        "image/webp"
    } else {
        "image/png"
    };
    format!(
        "data:{};base64,{}",
        mime,
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

fn parse_srt_cues(raw: &str) -> Result<Vec<(i64, i64, String)>, String> {
    let text = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let text = text.trim();
    if text.is_empty() {
        return Err("File SRT trống.".into());
    }
    let timing_re = regex::Regex::new(
        r"^(\d{2,}):([0-5]\d):([0-5]\d)[,.](\d{3})\s+-->\s+(\d{2,}):([0-5]\d):([0-5]\d)[,.](\d{3})\s*$",
    )
    .map_err(|e| e.to_string())?;
    let split_re = regex::Regex::new(r"\n[ \t]*\n").map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (i, block) in split_re.split(text).enumerate() {
        let lines: Vec<&str> = block.split('\n').collect();
        if lines.len() < 3 {
            return Err(format!(
                "Mục SRT {} không hợp lệ (số thứ tự hoặc timestamp).",
                i + 1
            ));
        }
        let head = lines[0].trim();
        if head.is_empty() || !head.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!(
                "Mục SRT {} không hợp lệ (số thứ tự hoặc timestamp).",
                i + 1
            ));
        }
        let caps = timing_re.captures(lines[1].trim()).ok_or_else(|| {
            format!(
                "Mục SRT {} không hợp lệ (số thứ tự hoặc timestamp).",
                i + 1
            )
        })?;
        let num = |n: usize| -> i64 { caps[n].parse::<i64>().unwrap_or(0) };
        let stamp = |o: usize| -> i64 {
            num(o) * 3_600_000 + num(o + 1) * 60_000 + num(o + 2) * 1000 + num(o + 3)
        };
        let start = stamp(1);
        let end = stamp(5);
        let translation = lines[2..].join("\n").trim().to_string();
        if end <= start || translation.is_empty() || translation.chars().count() > 20000 {
            return Err(format!(
                "Mục SRT {} có thời gian hoặc nội dung không hợp lệ.",
                i + 1
            ));
        }
        out.push((start, end, translation));
    }
    Ok(out)
}

fn import_translated_srt(p: &mut Project, raw: &str) -> Result<(usize, usize), String> {
    let cues = parse_srt_cues(raw)?;
    let mut order: Vec<usize> = (0..p.segments.len()).collect();
    order.sort_by(|a, b| {
        p.segments[*a]
            .start
            .partial_cmp(&p.segments[*b].start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if cues.len() != order.len() {
        return Err(format!(
            "SRT có {} mục, dự án có {} phụ đề. Hãy giữ số mục và timestamp của SRT gốc.",
            cues.len(),
            order.len()
        ));
    }
    for (i, &idx) in order.iter().enumerate() {
        let s = &p.segments[idx];
        let start_ms = (s.start * 1000.0).round() as i64;
        let end_ms = (s.end * 1000.0).round() as i64;
        if cues[i].0 != start_ms || cues[i].1 != end_ms {
            return Err(format!(
                "Timestamp mục {} không khớp. Hãy dùng timestamp của SRT gốc; dự án chưa bị thay đổi.",
                i + 1
            ));
        }
    }
    let mut imported = 0usize;
    let mut skipped = 0usize;
    for (i, &idx) in order.iter().enumerate() {
        let s = &mut p.segments[idx];
        if s.locked {
            skipped += 1;
            continue;
        }
        edit_segment_text(
            s,
            SegmentChanges {
                translation: Some(cues[i].2.clone()),
                ..Default::default()
            },
        );
        s.translation_verified = false;
        imported += 1;
    }
    Ok((imported, skipped))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, db: Arc<Db>) -> Self {
        theme::apply_style(&cc.egui_ctx);
        let settings = db.get_settings(true).unwrap_or_default();
        let api_key_input = settings.api_key.clone().unwrap_or_default();
        let video_ffmpeg = resolve_tools(settings.clone(), &db.root).ffmpeg;
        let audio_ffmpeg = video_ffmpeg.clone();
        let update_state = Arc::new(Mutex::new(update::UpdateState::default()));
        crate::account::init(&db.root);
        let account_state = Arc::new(Mutex::new(crate::account::AccountState::default()));
        let saved_account_email = crate::account::saved_email();
        let saved_account_token = crate::account::token();
        let mut app = Self {
            db,
            settings,
            api_key_input,
            projects: Vec::new(),
            thumbs: HashMap::new(),
            project: None,
            saved_revision: 0,
            saved_project: None,
            last_frame_project: None,
            undo: Vec::new(),
            redo: Vec::new(),
            skip_history: false,
            dirty: false,
            db_changed: false,
            tab: Tab::Recognition,
            selected_segment: None,
            checked: HashSet::new(),
            selected_layer: None,
            layer_drag: None,
            snap_guide_v: None,
            snap_guide_h: None,
            segment_filter: String::new(),
            playhead: 0.0,
            playing: false,
            video: crate::video_frames::VideoFrames::new(video_ffmpeg),
            audio: crate::audio_play::AudioPlayer::new(audio_ffmpeg),
            last_tick: Instant::now(),
            jobs: Vec::new(),
            last_job_poll: Instant::now(),
            preview_error: String::new(),
            preview_engine: crate::preview::Engine::new(),
            preview_cache: HashMap::new(),
            preview_pending: HashMap::new(),
            preview_images: HashMap::new(),
            glass_cache: HashMap::new(),
            glass_pending: HashSet::new(),
            glass_last: HashMap::new(),
            glass_frame: None,
            thumb_tex: None,
            thumb_key: String::new(),
            voices: process::list_piper_voices(),
            show_settings: false,
            settings_tab: SettingsTab::Providers,
            settings_msg: String::new(),
            deps: None,
            model_status: None,
            last_model_poll: Instant::now() - Duration::from_secs(5),
            storage_text: String::new(),
            provider_tests: Arc::new(Mutex::new(HashMap::new())),
            show_versions: false,
            versions: Vec::new(),
            versions_for: String::new(),
            new_version_label: String::new(),
            show_presets: false,
            presets: Vec::new(),
            new_preset_name: String::new(),
            export: ExportOptions::default(),
            srt_kind: "translated".into(),
            new_name: String::new(),
            rename_id: None,
            rename_name: String::new(),
            confirm_delete: None,
            pending_back: false,
            header_rename: false,
            reload_requested: false,
            add_overlay_id: OVERLAY_CATALOG[0].id.to_string(),
            add_music_id: MUSIC_CATALOG[0].id.to_string(),
            toast: None,
            preview_zoom: 1.0,
            ocr_region_edit: false,
            ocr_drag: None,
            preview_volume: 0.85,
            preview_muted: false,
            dash_query: String::new(),
            dash_create_open: false,
            feature_menu: false,
            show_jobs: false,
            show_export: false,
            show_export_progress: false,
            export_job_id: None,
            tl_sel: TlSel::None,
            video_ctx: None,
            video_clip_index: None,
            logo_tex: texture_from_bytes(&cc.egui_ctx, include_bytes!("../public/logo.png")),
            timeline_zoom: 1.0,
            left_w: 340.0,
            right_w: 340.0,
            timeline_h: 320.0,
            show_warnings: false,
            show_original_subtitle: false,
            update_state: update_state.clone(),
            auto_pipeline: None,
            account: account_state.clone(),
            acc_email: saved_account_email,
            acc_password: String::new(),
            acc_name: String::new(),
            acc_package_id: String::new(),
            acc_provider: String::new(),
            show_login_modal: false,
            show_plans_modal: false,
            open_plans_after_login: false,
            show_auto_modal: false,
            auto_engine: "whisper".into(),
            auto_source_platform: false,
            auth_register: false,
            probe_sig: String::new(),
            probe_pending_sig: String::new(),
            probe_started: None,
            probe_result: Arc::new(Mutex::new(None)),
            probe_info: String::new(),
            hw_caps: Arc::new(Mutex::new(None)),
            hw_probe_target: Arc::new(Mutex::new(None)),
        };
        app.refresh_projects();
        let account_base = crate::account::api_base(&app.settings.update_url);
        if let Some(token) = saved_account_token {
            crate::account::refresh(
                account_state,
                account_base,
                token,
                Some(cc.egui_ctx.clone()),
            );
        } else {
            crate::account::load_packages(account_state, account_base, Some(cc.egui_ctx.clone()));
        }
        if app.settings.update_check_on_startup && !app.settings.update_url.trim().is_empty() {
            update::spawn_check(
                app.settings.update_url.clone(),
                update_state,
                Some(cc.egui_ctx.clone()),
            );
        }
        app
    }

    fn start_update_check(&mut self, ctx: &Context) {
        let url = self.settings.update_url.trim().to_string();
        if url.is_empty() {
            self.toast_err("Chưa cấu hình URL kiểm tra cập nhật");
            return;
        }
        update::spawn_check(url, self.update_state.clone(), Some(ctx.clone()));
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), false, Instant::now()));
    }

    fn toast_err(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), true, Instant::now()));
    }

    /// Bắt đầu dò năng lực phần cứng ở nền (một lần cho mỗi đường dẫn FFmpeg).
    fn ensure_hw_probe(&mut self, ctx: &Context) {
        let ffmpeg = resolve_tools(self.settings.clone(), &self.db.root).ffmpeg;
        if ffmpeg.trim().is_empty() {
            return;
        }
        {
            let done = self
                .hw_caps
                .lock()
                .map(|g| g.as_ref().map(|c| c.ffmpeg == ffmpeg).unwrap_or(false))
                .unwrap_or(false);
            if done {
                return;
            }
            let mut busy = match self.hw_probe_target.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            if busy.as_deref() == Some(ffmpeg.as_str()) {
                ctx.request_repaint_after(Duration::from_millis(250));
                return;
            }
            *busy = Some(ffmpeg.clone());
        }
        let store = self.hw_caps.clone();
        let target = self.hw_probe_target.clone();
        let ff = ffmpeg.clone();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let caps = crate::export::hardware::detect_cached(&ff);
            if let Ok(mut g) = store.lock() {
                *g = Some(caps);
            }
            if let Ok(mut g) = target.lock() {
                if g.as_deref() == Some(ff.as_str()) {
                    *g = None;
                }
            }
            repaint_ctx.request_repaint();
        });
    }

    fn refresh_projects(&mut self) {
        self.projects = self.db.project_summaries().unwrap_or_default();
    }

    fn refresh_voices(&mut self) {
        self.voices = process::list_piper_voices();
    }

    fn refresh_jobs_for(&mut self, pid: &str) {
        self.jobs = self.db.get_jobs(Some(pid)).unwrap_or_default();
        self.last_job_poll = Instant::now();
    }

    fn open_project(&mut self, id: &str) {
        match self.db.get_project(id) {
            Ok(p) => {
                self.saved_revision = p.revision;
                self.saved_project = Some(p.clone());
                self.last_frame_project = Some(p.clone());
                self.undo.clear();
                self.redo.clear();
                self.skip_history = false;
                self.dirty = false;
                self.db_changed = false;
                self.selected_segment = p.segments.first().map(|s| s.id.clone());
                self.selected_layer = p.layers.first().map(|l| l.id.clone());
                self.layer_drag = None;
                self.snap_guide_v = None;
                self.snap_guide_h = None;
                self.checked.clear();
                self.segment_filter.clear();
                self.export = ExportOptions::default();
                self.preview_cache.clear();
                self.preview_pending.clear();
                self.preview_images.clear();
                self.glass_cache.clear();
                self.glass_pending.clear();
                self.glass_last.clear();
                self.glass_frame = None;
                self.thumb_key.clear();
                self.thumb_tex = None;
                self.video.reset();
                self.audio.stop();
                self.preview_error.clear();
                self.tab = Tab::Recognition;
                self.playhead = 0.0;
                self.playing = false;
                self.reload_requested = false;
                self.versions_for.clear();
                self.rename_id = None;
                self.tl_sel = TlSel::None;
                self.video_ctx = None;
                self.video_clip_index = None;
                self.feature_menu = false;
                self.show_jobs = false;
                self.show_export = false;
                self.show_export_progress = false;
                self.export_job_id = None;
                self.preview_zoom = 1.0;
                self.timeline_zoom = 1.0;
                self.playing = false;
                self.auto_pipeline = None;
                self.refresh_jobs_for(&p.id);
                self.project = Some(p);
            }
            Err(e) => self.toast_err(e),
        }
    }

    fn back_to_dashboard(&mut self) {
        self.project = None;
        self.saved_project = None;
        self.last_frame_project = None;
        self.undo.clear();
        self.redo.clear();
        self.playing = false;
        self.auto_pipeline = None;
        self.header_rename = false;
        self.show_export = false;
        self.show_export_progress = false;
        self.export_job_id = None;
        self.video_ctx = None;
        self.video_clip_index = None;
        self.layer_drag = None;
        self.snap_guide_v = None;
        self.snap_guide_h = None;
        self.refresh_projects();
    }

    fn adopt_db_project(&mut self, p: Project) {
        self.saved_revision = p.revision;
        self.saved_project = Some(p.clone());
        self.last_frame_project = Some(p.clone());
        let seg_ok = self
            .selected_segment
            .as_ref()
            .map(|id| p.segments.iter().any(|s| &s.id == id))
            .unwrap_or(false);
        if !seg_ok {
            self.selected_segment = p.segments.first().map(|s| s.id.clone());
        }
        let layer_ok = self
            .selected_layer
            .as_ref()
            .map(|id| p.layers.iter().any(|l| &l.id == id))
            .unwrap_or(false);
        if !layer_ok {
            self.selected_layer = p.layers.first().map(|l| l.id.clone());
        }
        self.checked.retain(|id| p.segments.iter().any(|s| &s.id == id));
        self.layer_drag = None;
        self.snap_guide_v = None;
        self.snap_guide_h = None;
        self.undo.clear();
        self.redo.clear();
        self.skip_history = false;
        self.dirty = false;
        self.db_changed = false;
        self.project = Some(p);
    }

    /// Áp dụng bản gộp DB + thay đổi cục bộ mà không làm mất phần người dùng đang sửa.
    fn adopt_merged_project(&mut self, merged: Project, remote: Project) {
        let keep_segment = self
            .selected_segment
            .clone()
            .filter(|id| merged.segments.iter().any(|s| &s.id == id));
        let keep_layer = self
            .selected_layer
            .clone()
            .filter(|id| merged.layers.iter().any(|l| &l.id == id));
        self.saved_revision = remote.revision;
        self.saved_project = Some(remote);
        self.last_frame_project = Some(merged.clone());
        self.selected_segment = keep_segment.or_else(|| merged.segments.first().map(|s| s.id.clone()));
        self.selected_layer = keep_layer.or_else(|| merged.layers.first().map(|l| l.id.clone()));
        self.checked
            .retain(|id| merged.segments.iter().any(|s| &s.id == id));
        self.layer_drag = None;
        self.snap_guide_v = None;
        self.snap_guide_h = None;
        self.undo.clear();
        self.redo.clear();
        self.skip_history = false;
        self.dirty = self.saved_project.as_ref() != Some(&merged);
        self.db_changed = false;
        self.project = Some(merged);
    }

    /// Save the explicitly passed project (used while the project is temporarily taken out of self).
    fn save_current(&mut self, p: &mut Project, force: bool) -> bool {
        if !force && self.saved_project.as_ref() == Some(&*p) {
            return true;
        }
        match self.db.save_project(p.clone(), Some(self.saved_revision)) {
            Ok(next) => {
                *p = next.clone();
                self.saved_revision = next.revision;
                self.saved_project = Some(next.clone());
                self.last_frame_project = Some(next);
                self.dirty = false;
                self.db_changed = false;
                true
            }
            Err(e) => {
                self.toast_err(e);
                false
            }
        }
    }

    fn save_self_project(&mut self, force: bool) -> bool {
        let Some(mut p) = self.project.take() else {
            return false;
        };
        let ok = self.save_current(&mut p, force);
        self.project = Some(p);
        ok
    }

    fn enqueue_for(&mut self, p: &mut Project, kind: &str, payload: Value) -> Option<String> {
        if !self.save_current(p, false) {
            return None;
        }
        match self.db.enqueue(&p.id, kind, payload) {
            Ok(id) => {
                self.refresh_jobs_for(&p.id);
                self.toast(format!("Đã xếp hàng: {}", kind_label(kind)));
                Some(id)
            }
            Err(e) => {
                self.toast_err(e);
                None
            }
        }
    }

    /// Start Whisper/OCR recognition from the pinned action button or the tab.
    fn start_recognition(&mut self, ctx: &Context, p: &mut Project) {
        if p.media.is_none() {
            self.toast_err("Hãy nhập media trước khi nhận dạng.");
        } else if p.recognition_engine == "rapidocr" {
            self.enqueue_for(p, "recognition", json!({}));
        } else {
            let env = self.whisper_env_json();
            let env_status = env
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("idle");
            let env_installed = env
                .get("installed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if env_status == "installing" {
                self.toast("Đang tải & cài đặt bộ nhận diện giọng nói, vui lòng chờ hoàn tất.");
                ctx.request_repaint_after(Duration::from_millis(300));
            } else if !env_installed {
                match whisper_download::start_whisper_env_install(&self.db.root) {
                    Ok(_) => {
                        self.load_model_status();
                        self.toast(
                            "Đã bắt đầu tải & cài đặt bộ nhận diện giọng nói (~150 MB). Bấm lại sau khi cài xong để nhận dạng.",
                        );
                        ctx.request_repaint_after(Duration::from_millis(300));
                    }
                    Err(e) => self.toast_err(e),
                }
            } else if self.settings.whisper_model.trim().is_empty() {
                self.toast_err(
                    "Chưa có model faster-whisper. Vào Cài đặt → Model Whisper để tải model trước.",
                );
            } else {
                self.enqueue_for(p, "recognition", json!({}));
            }
        }
    }

    /// Progress banner (0..1 + label) for the auto pipeline or the active job.
    fn progress_banner(&self) -> Option<(f32, String)> {
        if let Some(pipe) = &self.auto_pipeline {
            let job = pipe
                .job_id
                .as_ref()
                .and_then(|id| self.jobs.iter().find(|j| &j.id == id));
            let pct = job
                .map(|j| {
                    if j.status == "queued" {
                        0.0
                    } else {
                        j.progress.clamp(0.0, 100.0)
                    }
                })
                .unwrap_or(0.0);
            let frac = (pipe.stage.index() as f32 + (pct / 100.0) as f32) / 4.0;
            let step = job.map(|j| j.step.trim()).unwrap_or("");
            let mut label = format!(
                "Tự động {}/4 · {} · {:.0}%",
                pipe.stage.index() + 1,
                pipe.stage.label(),
                pct
            );
            if !step.is_empty() {
                label.push_str(" · ");
                label.push_str(step);
            }
            return Some((frac.clamp(0.0, 1.0), label));
        }
        let job = self
            .jobs
            .iter()
            .find(|j| j.status == "processing")
            .or_else(|| self.jobs.iter().find(|j| j.status == "queued"))?;
        let pct = if job.status == "queued" {
            0.0
        } else {
            job.progress.clamp(0.0, 100.0)
        };
        Some((
            ((pct / 100.0) as f32).clamp(0.0, 1.0),
            format!("{} · {:.0}% · {}", kind_label(&job.kind), pct, job.step.trim()),
        ))
    }

    fn auto_start_stage(&mut self, pipe: &mut AutoPipeline, ctx: &Context) -> bool {
        let stage = pipe.stage;
        let (has_media, has_video_image, engine, segment_count) = match self.project.as_ref() {
            Some(p) => (
                p.media.is_some(),
                p.media.as_ref().map(|m| m.width > 0.0).unwrap_or(false),
                p.recognition_engine.clone(),
                p.segments.len(),
            ),
            None => {
                self.toast_err("Không có dự án để chạy tự động.");
                return false;
            }
        };
        match stage {
            AutoStage::Recognition => {
                if !has_media {
                    self.toast_err("Hãy nhập media trước khi chạy tự động.");
                    return false;
                }
                if engine == "rapidocr" {
                    if !has_video_image {
                        self.toast_err("RapidOCR cần video có hình để nhận dạng.");
                        return false;
                    }
                } else {
                    let env = self.whisper_env_json();
                    let status = env
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or("idle");
                    let installed = env
                        .get("installed")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if status == "installing" {
                        self.toast(
                            "Đang tải & cài đặt bộ nhận diện giọng nói, vui lòng chờ hoàn tất rồi chạy lại tự động.",
                        );
                        ctx.request_repaint_after(Duration::from_millis(300));
                        return false;
                    }
                    if !installed {
                        self.toast_err(
                            "Thiếu môi trường Whisper (Python + faster-whisper). Vào Cài đặt → Model Whisper để cài/tải trước.",
                        );
                        return false;
                    }
                    if self.settings.whisper_model.trim().is_empty() {
                        self.toast_err(
                            "Chưa có model faster-whisper. Vào Cài đặt → Model Whisper để tải model trước.",
                        );
                        return false;
                    }
                }
            }
            AutoStage::Translation => {
                if segment_count == 0 {
                    self.toast_err("Chưa có câu phụ đề để dịch.");
                    return false;
                }
                if self.settings.use_platform_ai && crate::account::token().is_none() {
                    self.toast_err(
                        "Bạn chọn dịch bằng QCut AI nền tảng nhưng chưa đăng nhập. Hãy đăng nhập hoặc chọn AI tự cấu hình.",
                    );
                    return false;
                }
            }
            AutoStage::Dubbing => {
                if segment_count == 0 {
                    self.toast_err("Chưa có câu phụ đề để lồng tiếng.");
                    return false;
                }
            }
            AutoStage::Export => {
                if !has_media {
                    self.toast_err("Hãy nhập media trước khi xuất video.");
                    return false;
                }
            }
        }
        if !self.save_self_project(false) {
            self.toast_err("Không lưu được dự án trước khi chạy tự động.");
            return false;
        }
        let Some(pid) = self.project.as_ref().map(|p| p.id.clone()) else {
            return false;
        };
        let payload = match stage {
            AutoStage::Recognition => json!({}),
            AutoStage::Translation => json!({"ids": []}),
            AutoStage::Dubbing => json!({"ids": []}),
            AutoStage::Export => json!({"options": self.export.clone()}),
        };
        match self.db.enqueue(&pid, stage.kind(), payload) {
            Ok(id) => {
                pipe.job_id = Some(id);
                self.refresh_jobs_for(&pid);
                self.tab = match stage {
                    AutoStage::Recognition => Tab::Recognition,
                    AutoStage::Translation => Tab::Translation,
                    AutoStage::Dubbing => Tab::Dubbing,
                    AutoStage::Export => Tab::Export,
                };
                self.toast(format!(
                    "Tự động {}/4: bắt đầu {}",
                    stage.index() + 1,
                    stage.label()
                ));
                ctx.request_repaint();
                true
            }
            Err(e) => {
                self.toast_err(format!(
                    "Không bắt đầu được bước {}: {}",
                    stage.label(),
                    e
                ));
                false
            }
        }
    }

    fn start_auto_pipeline(&mut self, ctx: &Context) {
        if self.auto_pipeline.is_some() {
            self.toast("Chế độ tự động đang chạy.");
            return;
        }
        let mut pipe = AutoPipeline {
            stage: AutoStage::Recognition,
            job_id: None,
        };
        if self.auto_start_stage(&mut pipe, ctx) {
            self.auto_pipeline = Some(pipe);
        }
    }

    fn stop_auto_pipeline(&mut self) {
        if let Some(pipe) = self.auto_pipeline.take() {
            if let Some(id) = pipe.job_id {
                let _ = self.db.cancel_job(&id);
            }
            if let Some(pid) = self.project.as_ref().map(|p| p.id.clone()) {
                self.refresh_jobs_for(&pid);
            }
            self.toast("Đã dừng chế độ tự động.");
        }
    }

    /// Advance the auto pipeline after the current step's job finished.
    fn auto_step(&mut self, ctx: &Context) {
        let Some(mut pipe) = self.auto_pipeline.take() else {
            return;
        };
        let Some(job_id) = pipe.job_id.clone() else {
            if self.auto_start_stage(&mut pipe, ctx) {
                self.auto_pipeline = Some(pipe);
            }
            return;
        };
        let job = self
            .jobs
            .iter()
            .find(|j| j.id == job_id)
            .cloned()
            .or_else(|| self.db.get_job(&job_id).ok().flatten());
        let status = job.as_ref().map(|j| j.status.clone()).unwrap_or_default();
        match status.as_str() {
            "completed" => {
                // Reload the latest project state written by the finished step.
                if let Some(pid) = self.project.as_ref().map(|p| p.id.clone()) {
                    if let Ok(db_p) = self.db.get_project(&pid) {
                        let local_dirty = self
                            .project
                            .as_ref()
                            .map(|p| self.saved_project.as_ref() != Some(p))
                            .unwrap_or(false);
                        if !local_dirty {
                            self.adopt_db_project(db_p);
                        } else {
                            let merged = match (&self.saved_project, &self.project) {
                                (Some(base), Some(local)) => {
                                    merge_project_three_way(base, local, &db_p)
                                }
                                _ => None,
                            };
                            if let Some(merged) = merged {
                                self.adopt_merged_project(merged, db_p);
                            } else {
                                self.toast_err(
                                    "Dữ liệu dự án thay đổi trong lúc tự động; đã dừng chuỗi tự động.",
                                );
                                return;
                            }
                        }
                    }
                }
                if let Some(next) = pipe.stage.next() {
                    pipe.stage = next;
                    pipe.job_id = None;
                    if self.auto_start_stage(&mut pipe, ctx) {
                        self.auto_pipeline = Some(pipe);
                    }
                } else {
                    self.toast("Tự động hoàn tất: đã nhận dạng, dịch, lồng tiếng và xuất video.");
                    ctx.request_repaint();
                }
            }
            "failed" | "cancelled" => {
                let err = job
                    .as_ref()
                    .map(|j| j.error.clone())
                    .unwrap_or_default();
                if status == "failed" {
                    let short: String = err.chars().take(180).collect();
                    self.toast_err(format!(
                        "Tự động dừng ở bước {}: {}",
                        pipe.stage.label(),
                        short
                    ));
                } else {
                    self.toast("Đã dừng chế độ tự động.");
                }
                ctx.request_repaint();
            }
            _ => {
                self.auto_pipeline = Some(pipe);
            }
        }
    }

    fn open_settings(&mut self, tab: Option<SettingsTab>) {
        if let Ok(s) = self.db.get_settings(true) {
            self.settings = s;
            self.api_key_input = self.settings.api_key.clone().unwrap_or_default();
        }
        self.show_settings = true;
        if let Some(t) = tab {
            self.settings_tab = t;
        }
        self.settings_msg.clear();
        self.model_status = None;
        self.last_model_poll = Instant::now() - Duration::from_secs(5);
        self.deps = None;
        if self.settings_tab == SettingsTab::Account {
            let base = crate::account::api_base(&self.settings.update_url);
            crate::account::load_packages(self.account.clone(), base.clone(), None);
            if let Some(token) = crate::account::token() {
                crate::account::refresh(self.account.clone(), base, token, None);
            }
        }
        if let Ok(mut m) = self.provider_tests.lock() {
            m.clear();
        }
        if self.settings_tab == SettingsTab::Tools {
            self.refresh_storage();
        }
        self.refresh_voices();
    }

    fn refresh_storage(&mut self) {
        self.storage_text = match self.db.storage_stats() {
            Ok((count, bytes, path)) => {
                format!("{} file · {} · {}", count, format_bytes(bytes as f64), path)
            }
            Err(e) => format!("Lỗi: {}", e),
        };
    }

    fn poll(&mut self, ctx: &Context) {
        if self.show_login_modal {
            let acc = self
                .account
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            if acc.logged_in {
                self.show_login_modal = false;
                self.auth_register = false;
                self.acc_password.clear();
                if self.open_plans_after_login {
                    self.open_plans_after_login = false;
                    self.show_plans_modal = true;
                    let base = crate::account::api_base(&self.settings.update_url);
                    crate::account::load_packages(
                        self.account.clone(),
                        base.clone(),
                        Some(ctx.clone()),
                    );
                    if let Some(token) = crate::account::token() {
                        crate::account::refresh(
                            self.account.clone(),
                            base,
                            token,
                            Some(ctx.clone()),
                        );
                    }
                }
            }
        }
        // Audio preview first: while a new audio window is priming (FFmpeg
        // startup / first decoded chunk), hold the playback clock so video,
        // subtitles and dubbing voice always start together.
        let audio_ready = self.audio.update(
            &self.db,
            self.project.as_ref(),
            self.playhead,
            self.playing,
            self.preview_volume,
            self.preview_muted,
        );

        // Playback clock
        if self.playing {
            if !audio_ready {
                self.last_tick = Instant::now();
                ctx.request_repaint_after(Duration::from_millis(16));
            } else {
                let now = Instant::now();
                let dt = now.duration_since(self.last_tick).as_secs_f64().clamp(0.0, 0.25);
                self.last_tick = now;
                let dur = self
                    .project
                    .as_ref()
                    .map(|p| p.timeline_duration())
                    .unwrap_or(0.0);
                self.playhead += dt;
                if self.playhead >= dur || dur <= 0.0 {
                    self.playhead = dur.max(0.0);
                    self.playing = false;
                } else {
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
            }
        }

        // Jobs polling
        let pid_opt = self.project.as_ref().map(|p| p.id.clone());
        if let Some(pid) = pid_opt {
            if self.last_job_poll.elapsed() >= Duration::from_millis(280) {
                self.last_job_poll = Instant::now();
                let prev: HashMap<String, String> = self
                    .jobs
                    .iter()
                    .map(|j| (j.id.clone(), j.status.clone()))
                    .collect();
                let new_jobs = self.db.get_jobs(Some(&pid)).unwrap_or_default();
                let mut finished: Vec<(String, String, String)> = Vec::new();
                for j in &new_jobs {
                    if let Some(ps) = prev.get(&j.id) {
                        if (ps == "queued" || ps == "processing")
                            && matches!(j.status.as_str(), "completed" | "failed" | "cancelled")
                        {
                            finished.push((j.kind.clone(), j.status.clone(), j.error.clone()));
                        }
                    }
                }
                self.jobs = new_jobs;
                for (kind, status, err) in &finished {
                    match status.as_str() {
                        "completed" => self.toast(format!("Hoàn thành: {}", kind_label(kind))),
                        "failed" => {
                            let short: String = err.chars().take(180).collect();
                            self.toast_err(format!("{} thất bại: {}", kind_label(kind), short));
                        }
                        _ => {}
                    }
                }
                if let Ok(db_p) = self.db.get_project(&pid) {
                    if db_p.revision != self.saved_revision {
                        let local_dirty = self
                            .project
                            .as_ref()
                            .map(|p| self.saved_project.as_ref() != Some(p))
                            .unwrap_or(false);
                        if !local_dirty {
                            self.adopt_db_project(db_p);
                        } else {
                            let merged = match (&self.saved_project, &self.project) {
                                (Some(base), Some(local)) => {
                                    merge_project_three_way(base, local, &db_p)
                                }
                                _ => None,
                            };
                            if let Some(merged) = merged {
                                self.adopt_merged_project(merged, db_p);
                            } else {
                                self.db_changed = true;
                            }
                        }
                    }
                }
                self.auto_step(ctx);
            }
        }

        // Whisper model/runtime status polling (Settings → Model Whisper and Recognition tab)
        let want_models = (self.show_settings && self.settings_tab == SettingsTab::Models)
            || (self.project.is_some() && self.tab == Tab::Recognition);
        if want_models {
            let busy = self.model_status_busy();
            let interval = if busy { 250 } else { 700 };
            if self.model_status.is_none()
                || self.last_model_poll.elapsed() >= Duration::from_millis(interval)
            {
                self.load_model_status();
            }
            if self.model_status_busy() {
                ctx.request_repaint_after(Duration::from_millis(300));
            }
        }

        // Update checker / downloader progress.
        let update_busy = self
            .update_state
            .lock()
            .map(|s| s.busy())
            .unwrap_or(false);
        if update_busy {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    fn load_model_status(&mut self) {
        self.model_status = Some(whisper_download::whisper_model_status(&self.db.root));
        self.last_model_poll = Instant::now();
    }

    fn model_status_busy(&self) -> bool {
        let Some(v) = self.model_status.as_ref() else {
            return false;
        };
        let env_installing = v
            .get("env")
            .and_then(|e| e.get("status"))
            .and_then(Value::as_str)
            == Some("installing");
        let model_downloading = v
            .get("models")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter().any(|m| {
                    m.get("download")
                        .and_then(|d| d.get("status"))
                        .and_then(Value::as_str)
                        == Some("downloading")
                })
            })
            .unwrap_or(false);
        env_installing || model_downloading
    }

    fn whisper_env_json(&self) -> Value {
        self.model_status
            .as_ref()
            .and_then(|v| v.get("env"))
            .cloned()
            .unwrap_or_else(|| whisper_download::whisper_env_status(&self.db.root))
    }

    fn whisper_env_card(&mut self, ui: &mut Ui, ctx: &Context, show_reinstall: bool) {
        let env = self.whisper_env_json();
        let status = env
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("idle")
            .to_string();
        let installed = env
            .get("installed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let installing = status == "installing";
        let progress = env
            .get("progress")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(0.0, 100.0);
        let detail = env
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let error = env
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let python = env
            .get("python")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        ui.push_id("whisper_env_card", |ui| {
            Frame::new()
                .fill(theme::panel2())
                .stroke(Stroke::new(
                    1.0,
                    if status == "error" {
                        theme::err()
                    } else if installed {
                        theme::ok()
                    } else {
                        theme::line()
                    },
                ))
                .corner_radius(8)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        let (title, color) = if installed {
                            ("Môi trường Whisper đã sẵn sàng", theme::ok())
                        } else if installing {
                            ("Đang cài đặt môi trường Whisper", theme::warn())
                        } else if status == "error" {
                            ("Môi trường Whisper gặp lỗi", theme::err())
                        } else {
                            ("Chưa cài đặt môi trường Whisper", theme::warn())
                        };
                        ui.label(
                            RichText::new(title)
                                .strong()
                                .size(13.0)
                                .color(color),
                        );
                        if installing {
                            ui.spinner();
                        }
                    });
                    if installing {
                        ui.add_space(4.0);
                        progress_bar(ui, (progress / 100.0) as f32, theme::accent2());
                        ui.label(
                            RichText::new(format!("{:.0}% · {}", progress, detail))
                                .size(12.0)
                                .color(theme::text()),
                        );
                        ui.label(
                            RichText::new(
                                "Đang tải Python runtime độc lập và cài faster-whisper (không cần cài Python thủ công).",
                            )
                            .size(11.5)
                            .color(theme::muted()),
                        );
                    } else {
                        if !detail.is_empty() && status != "done" {
                            ui.label(
                                RichText::new(detail)
                                    .size(12.0)
                                    .color(theme::muted()),
                            );
                        }
                        if status == "error" && !error.is_empty() {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!("Lỗi: {}", error))
                                    .size(12.0)
                                    .color(theme::err()),
                            );
                        }
                        if installed {
                            ui.label(
                                RichText::new(format!(
                                    "Python + faster-whisper: {}",
                                    python
                                ))
                                .size(11.5)
                                .color(theme::muted()),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "Bộ nhận diện giọng nói dùng Python + faster-whisper (~150 MB), đi kèm trong bộ cài; nếu thiếu có thể tải và cài ngay trong ứng dụng.",
                                )
                                .size(11.5)
                                .color(theme::muted()),
                            );
                        }
                    }
                    ui.add_space(6.0);
                    if installing {
                        ui.label(
                            RichText::new("Vui lòng chờ, quá trình cài đặt chạy nền...")
                                .size(11.5)
                                .color(theme::muted()),
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            if !installed {
                                if action_button(
                                    ui,
                                    "Tải & Cài đặt bộ nhận diện giọng nói (~150 MB)",
                                ) {
                                    match whisper_download::start_whisper_env_install(
                                        &self.db.root,
                                    ) {
                                        Ok(_) => {
                                            self.load_model_status();
                                            self.toast(
                                                "Đã bắt đầu tải & cài đặt bộ nhận diện giọng nói",
                                            );
                                        }
                                        Err(e) => self.toast_err(e),
                                    }
                                }
                            }
                            if show_reinstall || installed || status == "error" {
                                let label = "Cài lại / Sửa lỗi môi trường Whisper";
                                let clicked = if installed {
                                    soft_button(ui, label)
                                } else {
                                    ui.button(label).clicked()
                                };
                                if clicked {
                                    match whisper_download::reinstall_whisper_env(&self.db.root) {
                                        Ok(_) => {
                                            self.load_model_status();
                                            self.toast(
                                                "Đã bắt đầu cài lại môi trường Whisper",
                                            );
                                        }
                                        Err(e) => self.toast_err(e),
                                    }
                                }
                            }
                        });
                    }
                });
        });
        if installing {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
    }

    fn post_frame(&mut self) {
        if let Some(p) = self.project.clone() {
            // During a layer drag every frame updates the same gesture: keep history frozen
            // and push a single undo snapshot when the drag stops.
            if self.skip_history || self.layer_drag.is_some() {
                self.skip_history = false;
                self.last_frame_project = Some(p.clone());
            } else if let Some(prev) = self.last_frame_project.clone() {
                if prev != p {
                    self.undo.push(prev);
                    if self.undo.len() > 80 {
                        self.undo.remove(0);
                    }
                    self.redo.clear();
                    self.last_frame_project = Some(p.clone());
                }
            } else {
                self.last_frame_project = Some(p.clone());
            }
            self.dirty = self.saved_project.as_ref() != Some(&p);
        } else {
            self.dirty = false;
        }
    }

    fn jobs_active(&self) -> bool {
        self.jobs
            .iter()
            .any(|j| j.status == "queued" || j.status == "processing")
    }

    fn show_toast(&mut self, ctx: &Context) {
        let Some((msg, is_err, at)) = self.toast.clone() else {
            return;
        };
        if at.elapsed() >= Duration::from_secs(5) {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::new("qcut_toast"))
            .anchor(Align2::RIGHT_BOTTOM, [-16.0, -16.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(if is_err {
                        Color32::from_rgb(88, 28, 32)
                    } else {
                        Color32::from_rgb(20, 62, 48)
                    })
                    .stroke(Stroke::new(1.0, if is_err { theme::err() } else { theme::ok() }))
                    .corner_radius(8)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_max_width(460.0);
                        ui.add(egui::Label::new(RichText::new(&msg).color(Color32::WHITE)).wrap());
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(300));
    }

    fn ensure_dashboard_thumbs(&mut self, ctx: &Context) {
        let keys: HashSet<String> = self
            .projects
            .iter()
            .filter_map(|s| s.media.as_ref().map(|m| m.thumbnail.clone()))
            .filter(|k| !k.is_empty())
            .collect();
        self.thumbs.retain(|k, _| keys.contains(k));
        for key in keys {
            if self.thumbs.contains_key(&key) {
                continue;
            }
            if let Ok(path) = self.db.asset(&key) {
                if let Ok(bytes) = fs::read(path) {
                    if let Some(tex) = texture_from_bytes(ctx, &bytes) {
                        self.thumbs.insert(key, tex);
                    }
                }
            }
        }
    }

    // ---------- dashboard ----------

    fn dashboard_ui(&mut self, ui: &mut Ui, ctx: &Context) {
        self.ensure_dashboard_thumbs(ctx);
        let mut actions: Vec<(String, String, String)> = Vec::new();
        let mut open_settings_clicked = false;
        let mut create_clicked = false;
        let projects = self.projects.clone();
        let thumbs: Vec<Option<TextureHandle>> = projects
            .iter()
            .map(|s| {
                s.media
                    .as_ref()
                    .and_then(|m| self.thumbs.get(&m.thumbnail).cloned())
            })
            .collect();
        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::bg()).inner_margin(24))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("dash_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("QCut Studio").size(28.0).strong().color(theme::text()));
                            ui.label(
                                RichText::new("Lồng tiếng, phụ đề & thiết kế video")
                                    .color(theme::muted()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if soft_button(ui, "Cài đặt") {
                                    open_settings_clicked = true;
                                }
                            });
                        });
                        ui.add_space(14.0);
                        card(ui, "Dự án mới", |ui| {
                            ui.horizontal(|ui| {
                                TextEdit::singleline(&mut self.new_name)
                                    .hint_text("Nhập tên dự án...")
                                    .desired_width(360.0)
                                    .show_ctx(ui);
                                if action_button(ui, "+ Tạo dự án") {
                                    create_clicked = true;
                                }
                            });
                            ui.label(
                                RichText::new("Mỗi dự án lưu riêng media, phụ đề, giọng lồng tiếng, lớp thiết kế và nhạc nền.")
                                    .size(12.0)
                                    .color(theme::muted()),
                            );
                        });
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(format!("Dự án của bạn ({})", projects.len()))
                                .strong()
                                .size(17.0),
                        );
                        ui.add_space(6.0);
                        if projects.is_empty() {
                            card(ui, "", |ui| {
                                ui.label(RichText::new("Chưa có dự án nào. Hãy tạo dự án đầu tiên ở trên.").color(theme::muted()));
                            });
                        }
                        for (row_idx, row) in projects.chunks(2).enumerate() {
                            ui.columns(2, |cols| {
                                for (ci, sum) in row.iter().enumerate() {
                                    let idx = row_idx * 2 + ci;
                                    let thumb = thumbs.get(idx).cloned().flatten();
                                    let ui = &mut cols[ci];
                                    card(ui, "", |ui| {
                                        ui.horizontal(|ui| {
                                            let (r, _) = ui.allocate_exact_size(
                                                Vec2::new(112.0, 64.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                r,
                                                6,
                                                Color32::from_rgb(10, 12, 18),
                                            );
                                            if let Some(tex) = &thumb {
                                                ui.painter().image(
                                                    tex.id(),
                                                    r,
                                                    Rect::from_min_max(
                                                        Pos2::new(0.0, 0.0),
                                                        Pos2::new(1.0, 1.0),
                                                    ),
                                                    Color32::WHITE,
                                                );
                                            } else {
                                                ui.painter().text(
                                                    r.center(),
                                                    Align2::CENTER_CENTER,
                                                    if sum.media.is_some() { "MEDIA" } else { "QCUT" },
                                                    FontId::proportional(13.0),
                                                    theme::muted(),
                                                );
                                            }
                                            ui.vertical(|ui| {
                                                if self.rename_id.as_deref() == Some(&sum.id) {
                                                    ui.horizontal(|ui| {
                                                        TextEdit::singleline(
                                                            &mut self.rename_name,
                                                        )
                                                        .desired_width(180.0)
                                                        .show_ctx(ui);
                                                        if ui.small_button("Lưu").clicked() {
                                                            actions.push((
                                                                "rename".into(),
                                                                sum.id.clone(),
                                                                self.rename_name.clone(),
                                                            ));
                                                            self.rename_id = None;
                                                        }
                                                        if ui.small_button("Hủy").clicked() {
                                                            self.rename_id = None;
                                                        }
                                                    });
                                                } else {
                                                    ui.label(
                                                        RichText::new(&sum.name)
                                                            .strong()
                                                            .size(16.0),
                                                    );
                                                }
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} · {} câu phụ đề",
                                                        sum.media
                                                            .as_ref()
                                                            .map(|m| format!(
                                                                "{} · {}",
                                                                format_time(m.duration),
                                                                m.codec
                                                            ))
                                                            .unwrap_or_else(|| "Chưa có media".into()),
                                                        sum.segments
                                                    ))
                                                    .size(12.0)
                                                    .color(theme::muted()),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Cập nhật: {}",
                                                        sum.updated.replace('T', " ").chars().take(19).collect::<String>()
                                                    ))
                                                    .size(12.0)
                                                    .color(theme::muted()),
                                                );
                                            });
                                        });
                                        ui.add_space(4.0);
                                        if sum.status == "processing" || sum.status == "queued" {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Tác vụ: {}",
                                                    status_label(&sum.status)
                                                ))
                                                .color(status_color(&sum.status))
                                                .size(12.0),
                                            );
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            if action_button(ui, "Mở") {
                                                actions.push(("open".into(), sum.id.clone(), String::new()));
                                            }
                                            if ui.button("Nhân bản").clicked() {
                                                actions.push(("dup".into(), sum.id.clone(), String::new()));
                                            }
                                            if ui.button("Đổi tên").clicked() {
                                                actions.push(("rename_start".into(), sum.id.clone(), sum.name.clone()));
                                            }
                                            if self.confirm_delete.as_deref() == Some(&sum.id) {
                                                if ui
                                                    .add(
                                                        egui::Button::new("Xác nhận xóa")
                                                            .fill(Color32::from_rgb(127, 29, 29)),
                                                    )
                                                    .clicked()
                                                {
                                                    actions.push(("delete".into(), sum.id.clone(), String::new()));
                                                    self.confirm_delete = None;
                                                }
                                                if ui.small_button("Hủy").clicked() {
                                                    self.confirm_delete = None;
                                                }
                                            } else if ui.button("Xóa").clicked() {
                                                self.confirm_delete = Some(sum.id.clone());
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                            });
                            ui.add_space(6.0);
                        }
                    });
            });

        if create_clicked {
            let name = self.new_name.trim().to_string();
            match self.db.insert_project(&name) {
                Ok(p) => {
                    self.new_name.clear();
                    self.toast("Đã tạo dự án");
                    self.open_project(&p.id);
                }
                Err(e) => self.toast_err(e),
            }
        }
        if open_settings_clicked {
            self.open_settings(None);
        }
        for (act, id, val) in actions {
            match act.as_str() {
                "open" => self.open_project(&id),
                "dup" => match self.db.duplicate_project(&id) {
                    Ok(p) => {
                        self.refresh_projects();
                        self.toast(format!("Đã nhân bản: {}", p.name));
                    }
                    Err(e) => self.toast_err(e),
                },
                "rename_start" => {
                    self.rename_id = Some(id);
                    self.rename_name = val;
                }
                "rename" => {
                    let name = val.trim().to_string();
                    if name.is_empty() {
                        self.toast_err("Tên dự án không được để trống");
                    } else {
                        match self.db.mutate_project(&id, |p| {
                            p.name = name;
                            Ok(())
                        }) {
                            Ok(_) => {
                                self.refresh_projects();
                                self.toast("Đã đổi tên dự án");
                            }
                            Err(e) => self.toast_err(e),
                        }
                    }
                }
                "delete" => match self.db.delete_project(&id) {
                    Ok(_) => {
                        self.refresh_projects();
                        self.toast("Đã xóa dự án");
                    }
                    Err(e) => self.toast_err(e),
                },
                _ => {}
            }
        }
    }

    // ---------- studio frame ----------

    fn studio_ui(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project) {
        self.top_bar(ui, ctx, p);
        egui::Panel::left("studio_segments")
            .resizable(true)
            .default_size(320.0)
            .min_size(250.0)
            .max_size(460.0)
            .frame(Frame::new().fill(theme::panel()).inner_margin(8))
            .show(ui, |ui| self.segments_panel(ui, p));
        egui::Panel::right("studio_jobs")
            .resizable(true)
            .default_size(350.0)
            .min_size(280.0)
            .max_size(520.0)
            .frame(Frame::new().fill(theme::panel()).inner_margin(8))
            .show(ui, |ui| self.right_panel(ui, ctx, p));
        let tab = self.tab;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::bg()).inner_margin(12))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("tab_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match tab {
                        Tab::Recognition => self.tab_recognition(ui, ctx, p),
                        Tab::Translation => self.tab_translation(ui, ctx, p),
                        Tab::Subtitle => self.tab_subtitle(ui, ctx, p),
                        Tab::Dubbing => self.tab_dubbing(ui, ctx, p),
                        Tab::Design => self.tab_design(ui, ctx, p),
                        Tab::Music => self.tab_music(ui, ctx, p),
                        Tab::Export => self.tab_export(ui, ctx, p),
                    });
            });
    }

    fn top_bar(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project) {
        egui::Panel::top("studio_top")
            .frame(Frame::new().fill(theme::panel()).inner_margin(Margin::symmetric(12, 8)))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("← Dự án").clicked() {
                        self.pending_back = true;
                    }
                    TextEdit::singleline(&mut p.name)
                        .desired_width(230.0)
                        .font(FontId::proportional(16.0))
                        .show_ctx(ui);
                    let is_dirty = self.saved_project.as_ref() != Some(&*p);
                    if is_dirty {
                        ui.label(RichText::new("● Chưa lưu").color(theme::warn()).size(12.0));
                    } else {
                        ui.label(RichText::new("Đã lưu").color(theme::ok()).size(12.0));
                    }
                    if action_button(ui, "Lưu") {
                        if self.save_current(p, true) {
                            self.toast("Đã lưu dự án");
                        }
                    }
                    let undo_enabled = !self.undo.is_empty();
                    if ui
                        .add_enabled(undo_enabled, egui::Button::new("Hoàn tác"))
                        .clicked()
                    {
                        if let Some(prev) = self.undo.pop() {
                            let cur = p.clone();
                            self.redo.push(cur);
                            *p = prev;
                            self.skip_history = true;
                            self.playing = false;
                            self.video.reset();
                            self.video_clip_index = None;
                            self.audio.stop();
                        }
                    }
                    let redo_enabled = !self.redo.is_empty();
                    if ui
                        .add_enabled(redo_enabled, egui::Button::new("Làm lại"))
                        .clicked()
                    {
                        if let Some(next) = self.redo.pop() {
                            let cur = p.clone();
                            self.undo.push(cur);
                            *p = next;
                            self.skip_history = true;
                            self.playing = false;
                            self.video.reset();
                            self.video_clip_index = None;
                            self.audio.stop();
                        }
                    }
                    if ui.button("Phiên bản").clicked() {
                        self.versions = self.db.list_versions(&p.id).unwrap_or_default();
                        self.versions_for = p.id.clone();
                        self.show_versions = true;
                    }
                    if ui.button("Preset thiết kế").clicked() {
                        self.presets = self.db.list_presets().unwrap_or_default();
                        self.show_presets = true;
                    }
                    if ui.button("Cài đặt").clicked() {
                        self.open_settings(None);
                    }
                    if self.db_changed {
                        ui.label(
                            RichText::new("Dự án đã đổi trên DB — dùng nút Tải lại ở cột phải")
                                .color(theme::warn())
                                .size(12.0),
                        );
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for t in Tab::ALL {
                        let selected = self.tab == t;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(t.label())
                                        .color(if selected { Color32::WHITE } else { theme::muted() }),
                                )
                                .fill(if selected { theme::accent() } else { theme::panel() })
                                .stroke(Stroke::new(1.0, if selected { theme::accent() } else { theme::line() }))
                                .corner_radius(6),
                            )
                            .clicked()
                        {
                            self.tab = t;
                        }
                    }
                    if let Some(media) = &p.media {
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {}",
                                media.name,
                                format_time(media.duration),
                                format!("{}×{}", media.width as i64, media.height as i64)
                            ))
                            .size(12.0)
                            .color(theme::muted()),
                        );
                    } else {
                        ui.label(RichText::new("Chưa có media").size(12.0).color(theme::warn()));
                    }
                });
            });
        let _ = ctx;
    }

    // ---------- left segments panel ----------

    fn segments_panel(&mut self, ui: &mut Ui, p: &mut Project) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Câu phụ đề ({})", p.segments.len()))
                    .strong()
                    .size(15.0),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("+ Câu").clicked() {
                    let at = if let Some(id) = &self.selected_segment {
                        p.segments
                            .iter()
                            .find(|s| &s.id == id)
                            .map(|s| s.end)
                            .unwrap_or(self.playhead)
                    } else {
                        self.playhead
                    };
                    let id = Self::add_segment_at(p, at);
                    self.selected_segment = Some(id);
                }
                if ui.small_button("Xóa").clicked() {
                    if let Some(id) = self.selected_segment.clone() {
                        p.segments.retain(|s| s.id != id);
                        self.checked.remove(&id);
                        self.selected_segment = p.segments.first().map(|s| s.id.clone());
                    }
                }
            });
        });
        TextEdit::singleline(&mut self.segment_filter)
            .hint_text("Tìm trong phụ đề...")
            .desired_width(f32::INFINITY)
            .show_ctx(ui);
        ui.add_space(4.0);

        let mut order: Vec<usize> = (0..p.segments.len()).collect();
        order.sort_by(|a, b| {
            p.segments[*a]
                .start
                .partial_cmp(&p.segments[*b].start)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let filter = self.segment_filter.to_lowercase();
        let mut select_id: Option<String> = None;
        let mut toggle_check: Option<String> = None;
        ScrollArea::vertical()
            .id_salt("segments_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for idx in order {
                    let s = &p.segments[idx];
                    if !filter.is_empty() {
                        let hay = format!(
                            "{} {} {} {}",
                            s.original, s.translation, s.subtitle, s.tts_text
                        )
                        .to_lowercase();
                        if !hay.contains(&filter) {
                            continue;
                        }
                    }
                    let selected = self.selected_segment.as_deref() == Some(s.id.as_str());
                    let mut checked = self.checked.contains(&s.id);
                    Frame::new()
                        .fill(if selected { theme::panel3() } else { theme::panel() })
                        .corner_radius(4)
                        .inner_margin(Margin::symmetric(6, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                if ui.checkbox(&mut checked, "").changed() {
                                    toggle_check = Some(s.id.clone());
                                }
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    let mut meta = format!(
                                        "{}  {} → {}",
                                        idx + 1,
                                        format_time(s.start),
                                        format_time(s.end)
                                    );
                                    if s.locked {
                                        meta.push_str("  · Khóa");
                                    }
                                    if !s.audio.is_empty() {
                                        meta.push_str(if s.audio_fingerprint == tts_fingerprint(s) {
                                            "  · Có giọng"
                                        } else {
                                            "  · Giọng cũ"
                                        });
                                    }
                                    let time = ui.add(
                                        egui::Label::new(
                                            RichText::new(meta).size(11.0).color(theme::muted()),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    let text = if !s.subtitle.is_empty() {
                                        s.subtitle.as_str()
                                    } else if !s.translation.is_empty() {
                                        s.translation.as_str()
                                    } else if !s.original.is_empty() {
                                        s.original.as_str()
                                    } else {
                                        "(trống)"
                                    };
                                    let body = ui.add(
                                        egui::Label::new(
                                            RichText::new(text).size(13.0).color(theme::text()),
                                        )
                                        .sense(Sense::click())
                                        .wrap(),
                                    );
                                    if time.clicked() || body.clicked() {
                                        select_id = Some(s.id.clone());
                                    }
                                });
                            });
                        });
                    ui.add_space(2.0);
                }
            });
        if let Some(id) = toggle_check {
            if !self.checked.remove(&id) {
                self.checked.insert(id);
            }
        }
        if let Some(id) = select_id {
            if let Some(s) = p.segments.iter().find(|s| s.id == id) {
                self.playhead = s.start;
                self.selected_segment = Some(id);
            }
        }
    }

    fn add_segment_at(p: &mut Project, at: f64) -> String {
        let timeline = p.timeline_duration();
        let dur = if timeline > 0.0 { timeline } else { 60.0 };
        let start = at.clamp(0.0, (dur - 0.5).max(0.0));
        let mut end = (start + 2.0).min(dur.max(start + 1.0));
        if end <= start {
            end = start + 1.0;
        }
        let lang = if p.source == "auto" {
            "zh".to_string()
        } else {
            p.source.clone()
        };
        let seg = Segment {
            start,
            end,
            language: lang,
            voice: p.dubbing_voice.clone(),
            ..Default::default()
        };
        let id = seg.id.clone();
        p.segments.push(seg);
        id
    }

    // ---------- right panel: warnings + jobs ----------

    fn right_panel(&mut self, ui: &mut Ui, _ctx: &Context, p: &Project) {
        let warns = warnings(p);
        let jobs = self.jobs.clone();
        let mut warning_click: Option<WarningItem> = None;
        ScrollArea::vertical()
            .id_salt("right_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                card(ui, &format!("Cảnh báo ({})", warns.len()), |ui| {
                    if warns.is_empty() {
                        ui.label(RichText::new("Không có cảnh báo.").size(12.0).color(theme::ok()));
                    } else {
                        for w in &warns {
                            let text = match w.time {
                                Some(t) => format!("[{}] {}", format_time(t), w.text),
                                None => w.text.clone(),
                            };
                            if ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(text).size(12.0).color(theme::warn()),
                                    )
                                    .sense(Sense::click())
                                    .wrap(),
                                )
                                .on_hover_text("Bấm để tới câu / mốc thời gian")
                                .clicked()
                            {
                                warning_click = Some(w.clone());
                            }
                        }
                    }
                });
                ui.add_space(8.0);
                if self.db_changed {
                    card(ui, "Dữ liệu đã thay đổi", |ui| {
                        ui.label(
                            RichText::new(
                                "Tác vụ nền đã cập nhật dự án trong khi bạn có thay đổi chưa lưu.",
                            )
                            .size(12.0)
                            .color(theme::warn()),
                        );
                        if action_button(ui, "Tải lại từ DB (bỏ thay đổi chưa lưu)") {
                            self.reload_requested = true;
                        }
                    });
                    ui.add_space(8.0);
                }
                card(ui, &format!("Tác vụ ({})", jobs.len()), |ui| {
                    if jobs.is_empty() {
                        ui.label(RichText::new("Chưa có tác vụ nào.").size(12.0).color(theme::muted()));
                    }
                    for job in &jobs {
                        let is_active = job.status == "queued" || job.status == "processing";
                        Frame::new()
                            .fill(theme::panel2())
                            .stroke(Stroke::new(1.0, theme::line()))
                            .corner_radius(6)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(kind_label(&job.kind)).strong());
                                    ui.label(
                                        RichText::new(status_label(&job.status))
                                            .color(status_color(&job.status))
                                            .size(12.0),
                                    );
                                });
                                let progress = (job.progress / 100.0).clamp(0.0, 1.0) as f32;
                                progress_bar(ui, progress, status_color(&job.status));
                                if !job.step.is_empty() {
                                    ui.label(
                                        RichText::new(&job.step).size(12.0).color(theme::muted()),
                                    );
                                }
                                if !job.error.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&job.error).size(12.0).color(theme::err()),
                                        )
                                        .wrap(),
                                    );
                                }
                                if job.kind == "export" && job.status == "completed" {
                                    if let Some(path) = job_result_path(&self.db, job) {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&path).size(12.0).color(theme::ok()),
                                            )
                                            .wrap(),
                                        );
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Sao chép đường dẫn").clicked() {
                                                ui.ctx().copy_text(path.clone());
                                            }
                                            if ui.small_button("Mở thư mục").clicked() {
                                                Self::reveal_in_explorer(&path);
                                            }
                                        });
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if is_active && ui.small_button("Hủy").clicked() {
                                        if let Err(e) = self.db.cancel_job(&job.id) {
                                            self.toast_err(e);
                                        }
                                        self.refresh_jobs_for(&p.id);
                                    }
                                    if (job.status == "failed" || job.status == "cancelled")
                                        && ui.small_button("Thử lại").clicked()
                                    {
                                        match self.db.retry_job(&job.id) {
                                            Ok(_) => {
                                                self.refresh_jobs_for(&p.id);
                                                self.toast("Đã xếp hàng thử lại");
                                            }
                                            Err(e) => self.toast_err(e),
                                        }
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
            });
        if let Some(w) = warning_click {
            if let Some(id) = w.id {
                if let Some(s) = p.segments.iter().find(|s| s.id == id) {
                    self.playhead = w.time.unwrap_or(s.start);
                    self.selected_segment = Some(id);
                }
            } else if let Some(t) = w.time {
                self.playhead = t;
            }
            let step_lower = w.step.to_lowercase();
            if step_lower.contains("translation") || step_lower.contains("dịch") {
                self.tab = Tab::Translation;
            } else if step_lower.contains("dubbing") || step_lower.contains("tts") {
                self.tab = Tab::Dubbing;
            } else if step_lower.contains("subtitle") {
                self.tab = Tab::Subtitle;
            } else if step_lower.contains("recognition") || step_lower.contains("media") {
                self.tab = Tab::Recognition;
            } else if step_lower.contains("export") {
                self.tab = Tab::Export;
            }
        }
    }

    fn reveal_in_explorer(path: &str) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let normalized = path.replace('/', "\\");
            let target = Path::new(path);
            // Explorer cần đúng cú pháp `/select,"<đường dẫn>"` (không để Rust tự quote cả
            // `/select,...`), nếu không đường dẫn có khoảng trắng sẽ mở sai thư mục.
            let arg = if target.is_file() {
                format!("/select,\"{}\"", normalized)
            } else {
                let dir = target
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|p| p.to_string_lossy().replace('/', "\\"))
                    .unwrap_or(normalized);
                format!("\"{}\"", dir)
            };
            let _ = std::process::Command::new("explorer")
                .raw_arg(arg)
                .spawn();
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let dir = Path::new(path)
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new(path));
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }

    // ---------- tab: Recognition ----------

    fn tab_recognition(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project) {
        let media = p.media.clone();
        let settings_info = self.settings.whisper_model.clone();
        card(ui, "Media nguồn", |ui| {
            if let Some(m) = &media {
                ui.label(RichText::new(&m.name).strong().size(16.0));
                note(
                    ui,
                    &format!(
                        "{} · {}×{} · {:.2} fps · codec {} · {}",
                        format_time(m.duration),
                        m.width as i64,
                        m.height as i64,
                        m.fps,
                        m.codec,
                        if m.has_audio { "có tiếng" } else { "không có âm thanh" }
                    ),
                    theme::muted(),
                    12.0,
                );
                if !m.has_audio {
                    note(
                        ui,
                        "Media không có âm thanh: Whisper sẽ không nhận dạng được lời thoại.",
                        theme::warn(),
                        12.0,
                    );
                }
            } else {
                note(
                    ui,
                    "Chưa nhập media. Chọn video hoặc audio để bắt đầu.",
                    theme::muted(),
                    12.5,
                );
            }
            ui.add_space(4.0);
            if crate::icons::btn_full(
                ui,
                Some(Ic::FolderOpen),
                if media.is_some() { "Đổi media nguồn..." } else { "Nhập media..." },
                crate::icons::Btn::Secondary,
                32.0,
            ) {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        "Media",
                        &[
                            "mp4", "mov", "mkv", "webm", "mp3", "wav", "m4a", "aac", "flac",
                            "ogg", "avi", "m4v", "mpeg", "mpg", "opus",
                        ],
                    )
                    .pick_file()
                {
                    match self.db.link_asset(&path.to_string_lossy()) {
                        Ok((file, orig)) => {
                            self.enqueue_for(p, "import", json!({"file": file, "name": orig}));
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
            }
        });
        ui.add_space(10.0);
        card(ui, "Nhận dạng lời thoại / phụ đề cứng", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(
                    &mut p.recognition_engine,
                    "whisper".to_string(),
                    "Whisper (ASR từ âm thanh)",
                );
                ui.radio_value(
                    &mut p.recognition_engine,
                    "rapidocr".to_string(),
                    "RapidOCR (quét phụ đề cứng)",
                );
            });
            ui.add_space(4.0);
            field(ui, "Ngôn ngữ nguồn", |ui| {
                let mut opts: Vec<(&str, &str)> = SOURCE_LANGS.iter().copied().collect();
                if p.recognition_engine == "rapidocr" {
                    opts = OCR_LANGS.iter().copied().collect();
                }
                combo_pairs(ui, "rec_source_lang", &mut p.source, &opts);
                if p.recognition_engine == "rapidocr" && p.source == "auto" {
                    p.source = "zh".into();
                }
            });
            if p.recognition_engine == "rapidocr" {
                ui.add_space(4.0);
                field(ui, "Ngôn ngữ OCR", |ui| {
                    let mut lang = p.ocr.language.clone();
                    combo_pairs(ui, "ocr_lang", &mut lang, &OCR_LANGS);
                    p.ocr.language = lang;
                });
                field(ui, "Thiết bị OCR", |ui| {
                    combo_pairs(ui, "ocr_device", &mut p.ocr.device, &OCR_DEVICE_OPTIONS);
                });
                num_field(ui, "Mẫu / giây (fps)", &mut p.ocr.sample_fps, 1.0, 12.0, 1.0);
                field(ui, "Độ tin cậy tối thiểu", |ui| {
                    ui.add(Slider::new(&mut p.ocr.confidence, 0.1..=1.0).fixed_decimals(2));
                });
                note(
                    ui,
                    "Vùng quét (tỉ lệ 0..1 theo khung hình)",
                    theme::muted(),
                    12.0,
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label("Trái");
                    ui.add(DragValue::new(&mut p.ocr.region.left).range(0.0..=0.99).speed(0.01));
                    ui.label("Trên");
                    ui.add(DragValue::new(&mut p.ocr.region.top).range(0.0..=0.99).speed(0.01));
                    ui.label("Phải");
                    ui.add(DragValue::new(&mut p.ocr.region.right).range(0.01..=1.0).speed(0.01));
                    ui.label("Dưới");
                    ui.add(DragValue::new(&mut p.ocr.region.bottom).range(0.01..=1.0).speed(0.01));
                });
                if soft_button(
                    ui,
                    if self.ocr_region_edit {
                        "Xong chọn vùng"
                    } else {
                        "Chọn vùng trên preview"
                    },
                ) {
                    if p.media.is_none() {
                        self.toast_err("Hãy nhập media trước khi chọn vùng OCR.");
                    } else {
                        self.ocr_region_edit = !self.ocr_region_edit;
                        self.ocr_drag = None;
                    }
                }
                note(
                    ui,
                    &format!(
                        "Vùng hiện tại: ngang {:.0}%–{:.0}%, dọc {:.0}%–{:.0}%. Bấm nút trên rồi kéo chuột trên video để vẽ vùng; kéo cạnh/góc để chỉnh, kéo bên trong để dời. Tua timeline tới khung có phụ đề để canh cho chuẩn.",
                        p.ocr.region.left * 100.0,
                        p.ocr.region.right * 100.0,
                        p.ocr.region.top * 100.0,
                        p.ocr.region.bottom * 100.0
                    ),
                    theme::muted(),
                    12.0,
                );
                if p.ocr.region.right <= p.ocr.region.left
                    || p.ocr.region.bottom <= p.ocr.region.top
                {
                    note(
                        ui,
                        "Vùng OCR phải có chiều rộng và chiều cao lớn hơn 0.",
                        theme::err(),
                        12.0,
                    );
                }
                let _ = &settings_info;
            } else {
                self.whisper_env_card(ui, ctx, false);
                ui.add_space(4.0);
                note(
                    ui,
                    &format!(
                        "Model faster-whisper: {}",
                        if settings_info.is_empty() {
                            "(chưa chọn)".to_string()
                        } else {
                            basename(&settings_info)
                        }
                    ),
                    theme::muted(),
                    12.0,
                );
                {
                    let before = self.settings.whisper_device.clone();
                    field(ui, "Thiết bị Whisper", |ui| {
                        combo_pairs(
                            ui,
                            "rec_whisper_device",
                            &mut self.settings.whisper_device,
                            &[
                                ("auto", "Tự động (GPU nếu có, fallback CPU)"),
                                ("cpu", "CPU (int8)"),
                                ("gpu", "GPU (CUDA float16, tự quay về CPU)"),
                            ],
                        );
                    });
                    if self.settings.whisper_device != before {
                        self.save_settings_from_ui();
                    }
                }
                if settings_info.is_empty() {
                    note(
                        ui,
                        "Chưa có model faster-whisper. Hãy vào Cài đặt → Model Whisper để tải model trước.",
                        theme::warn(),
                        12.0,
                    );
                }
                ui.add_space(2.0);
                if soft_button(ui, "Cài đặt Whisper / tải model...") {
                    self.open_settings(Some(SettingsTab::Models));
                }
            }
        });
        ui.add_space(10.0);
        let last_rec = self
            .jobs
            .iter()
            .find(|j| j.kind == "recognition")
            .cloned();
        if let Some(j) = last_rec {
            card(ui, "Lần nhận dạng gần nhất", |ui| {
                ui.label(format!(
                    "{} · {}% · {}",
                    status_label(&j.status),
                    j.progress.round() as i64,
                    j.step
                ));
                if !j.error.is_empty() {
                    note(ui, &j.error, theme::err(), 12.0);
                }
            });
        }
    }

    // ---------- tab: Translation ----------

    fn tab_translation(&mut self, ui: &mut Ui, _ctx: &Context, p: &mut Project) {
        // Chuẩn hóa preset đã lưu (dữ liệu cũ "inherit"/id lạ → preset đầu tiên).
        let preset_known = p.translation_prompt_preset == CUSTOM_PROMPT_ID
            || TRANSLATION_PROMPTS
                .iter()
                .any(|(id, ..)| *id == p.translation_prompt_preset);
        if !preset_known {
            p.translation_prompt_preset = TRANSLATION_PROMPTS[0].0.to_string();
        }

        let total = p.segments.len();
        let translated = p
            .segments
            .iter()
            .filter(|s| !s.translation.trim().is_empty())
            .count();
        let locked = p.segments.iter().filter(|s| s.locked).count();
        let checked: Vec<String> = p
            .segments
            .iter()
            .filter(|s| self.checked.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        let provider_info = {
            let active: Vec<String> = self
                .settings
                .providers
                .iter()
                .filter(|c| c.enabled)
                .map(|c| format!("{} ({})", c.name, c.model))
                .collect();
            if active.is_empty() {
                format!(
                    "{} · {} · {}",
                    self.settings.provider, self.settings.base_url, self.settings.model
                )
            } else {
                active.join(", ")
            }
        };
        // self.jobs đã sắp xếp mới nhất trước.
        let job = self
            .jobs
            .iter()
            .find(|j| j.kind == "translation")
            .cloned();

        // ---------- Trạng thái dịch ----------
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                ui.painter()
                    .rect_filled(tile, CornerRadius::same(6), theme::panel2());
                ui_shell::paint_icon_center(ui, Ic::Languages, tile.center(), 17.0, theme::accent(), 1.9);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width().max(80.0));
                    ui.add(
                        egui::Label::new(
                            RichText::new("Dịch phụ đề")
                                .font(theme::font_semibold(15.0))
                                .color(theme::text()),
                        )
                        .wrap(),
                    );
                    let (status_text, status_color) = match &job {
                        Some(j) if j.status == "queued" => {
                            ("Đang chờ hàng đợi…".to_string(), theme::accent2())
                        }
                        Some(j) if j.status == "processing" => (
                            format!("Đang dịch… {}%", j.progress.round() as i64),
                            theme::accent2(),
                        ),
                        Some(j) if j.status == "failed" => {
                            ("Lần dịch gần nhất thất bại".to_string(), theme::err())
                        }
                        Some(j) if j.status == "cancelled" => {
                            ("Lần dịch gần nhất đã hủy".to_string(), theme::warn())
                        }
                        Some(j) if j.status == "completed" => (
                            format!(
                                "Lần dịch gần nhất hoàn tất · {}%",
                                j.progress.round() as i64
                            ),
                            theme::ok(),
                        ),
                        _ if total == 0 => {
                            ("Chưa có câu phụ đề để dịch".to_string(), theme::muted())
                        }
                        _ => (
                            format!("Sẵn sàng dịch {} câu phụ đề", total),
                            theme::muted(),
                        ),
                    };
                    note(ui, &status_text, status_color, 12.0);
                });
            });

            if let Some(j) = &job {
                let active = j.status == "processing" || j.status == "queued";
                if active {
                    ui.add_space(6.0);
                    let frac = (j.progress / 100.0).clamp(0.0, 1.0) as f32;
                    progress_bar(ui, frac, theme::accent());
                    if !j.step.is_empty() {
                        note(ui, &j.step, theme::muted(), 12.0);
                    }
                    if soft_button(ui, "Hủy dịch") {
                        if let Err(e) = self.db.cancel_job(&j.id) {
                            self.toast_err(e);
                        }
                        self.refresh_jobs_for(&p.id);
                    }
                } else if j.status == "failed" || j.status == "cancelled" {
                    if !j.error.is_empty() {
                        note(ui, &j.error, theme::err(), 12.0);
                    }
                    if soft_button(ui, "Thử lại") {
                        match self.db.retry_job(&j.id) {
                            Ok(_) => {
                                self.refresh_jobs_for(&p.id);
                                self.toast("Đã xếp hàng thử lại");
                            }
                            Err(e) => self.toast_err(e),
                        }
                    }
                }

                // ---------- Nhật ký tiến trình AI (kiểu agent) ----------
                let log_entries: Vec<(String, String)> = j
                    .payload
                    .get("agentLog")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|e| {
                                let kind = e
                                    .get("kind")
                                    .and_then(Value::as_str)
                                    .unwrap_or("info")
                                    .to_string();
                                let text = e
                                    .get("text")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                (!text.trim().is_empty()).then_some((kind, text))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let job_active = j.status == "processing" || j.status == "queued";
                if !log_entries.is_empty() {
                    ui.add_space(8.0);
                    let waiting = job_active
                        && log_entries
                            .last()
                            .map(|(k, _)| k == "wait")
                            .unwrap_or(false);
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    let wait_secs = if waiting {
                        let start = j
                            .payload
                            .get("agentLog")
                            .and_then(Value::as_array)
                            .and_then(|arr| {
                                arr.iter().rev().find_map(|e| {
                                    (e.get("kind").and_then(Value::as_str) == Some("wait"))
                                        .then(|| e.get("at").and_then(Value::as_u64).unwrap_or(now_ms))
                                })
                            })
                            .unwrap_or(now_ms);
                        now_ms.saturating_sub(start) / 1000
                    } else {
                        0
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        icons::icon(ui, Ic::ListChecks, 14.0, theme::accent());
                        ui.label(
                            RichText::new("Tiến trình AI")
                                .font(theme::font_semibold(12.5))
                                .color(theme::text()),
                        );
                        if waiting {
                            ui.label(
                                RichText::new(format!("đang suy nghĩ… {}s", wait_secs))
                                    .font(theme::font(11.5))
                                    .color(theme::accent2()),
                            );
                        } else if job_active {
                            ui.label(
                                RichText::new("đang chạy…")
                                    .font(theme::font(11.5))
                                    .color(theme::accent2()),
                            );
                        } else {
                            ui.label(
                                RichText::new(format!("{} bước", log_entries.len()))
                                    .font(theme::font(11.5))
                                    .color(theme::muted()),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    Frame::new()
                        .fill(theme::panel2())
                        .stroke(Stroke::new(1.0, theme::line()))
                        .corner_radius(10)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical()
                                .id_salt("translation_agent_log")
                                .max_height(260.0)
                                .auto_shrink([false, false])
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 6.0);
                                    for (kind, text) in &log_entries {
                                        let (icon, color) = match kind.as_str() {
                                            "think" => (Ic::Bot, theme::accent()),
                                            "wait" => (Ic::Clock3, theme::accent2()),
                                            "reply" | "ok" | "done" | "save" => {
                                                (Ic::CircleCheck, theme::ok())
                                            }
                                            "warn" | "split" | "retry" => {
                                                (Ic::TriangleAlert, theme::warn())
                                            }
                                            "err" => (Ic::CircleAlert, theme::err()),
                                            "model" => (Ic::Cpu, theme::accent()),
                                            _ => (Ic::BadgeInfo, theme::muted()),
                                        };
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            ui.vertical(|ui| {
                                                ui.add_space(2.0);
                                                icons::icon(ui, icon, 13.0, color);
                                            });
                                            ui.vertical(|ui| {
                                                let w = (ui.available_width() - 2.0).max(60.0);
                                                ui.set_max_width(w);
                                                let is_think = kind == "think";
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(text)
                                                            .font(theme::font(if is_think {
                                                                12.0
                                                            } else {
                                                                11.8
                                                            }))
                                                            .color(if is_think {
                                                                theme::text()
                                                            } else {
                                                                theme::muted()
                                                            }),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                        });
                                    }
                                });
                        });
                    if job_active {
                        ui.ctx().request_repaint_after(Duration::from_millis(300));
                    }
                }
            }

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(2.0);
            field(ui, "Ngôn ngữ đích", |ui| {
                let opts: Vec<(&str, &str)> = SOURCE_LANGS
                    .iter()
                    .copied()
                    .filter(|(v, _)| *v != "auto")
                    .collect();
                combo_pairs(ui, "target_lang", &mut p.target, &opts);
            });
            if self.settings.reasoning_levels_enabled && !self.settings.reasoning_levels.is_empty()
            {
                field(ui, "Mức suy nghĩ", |ui| {
                    let mut opts: Vec<(String, String)> = vec![(
                        String::new(),
                        "Mặc định (không gửi reasoning)".to_string(),
                    )];
                    for r in &self.settings.reasoning_levels {
                        let level = r.level.trim();
                        let api = r.api_value.trim();
                        let label = if api.is_empty() {
                            level.to_string()
                        } else {
                            format!("{} (API: {})", level, api)
                        };
                        opts.push((r.level.clone(), label));
                    }
                    combo_owned(
                        ui,
                        "translation_reasoning_level",
                        &mut p.translation_reasoning_level,
                        &opts,
                    );
                });
            }
            if soft_button(ui, "Cài đặt AI / provider...") {
                self.open_settings(Some(SettingsTab::Providers));
            }
            note(
                ui,
                &format!("Provider hiện tại: {}", provider_info),
                theme::muted(),
                12.0,
            );
            let source_note = if p.source == "auto" {
                "Nguồn: Tự động".to_string()
            } else {
                format!("Nguồn: {}", p.source)
            };
            note(ui, &source_note, theme::muted(), 12.0);
        });
        ui.add_space(10.0);

        // ---------- Nguồn AI dịch (nhà cung cấp riêng / QCut AI nền tảng) ----------
        card(ui, "Nguồn AI dịch", |ui| {
            let before = self.settings.use_platform_ai;
            ui.radio_value(
                &mut self.settings.use_platform_ai,
                false,
                "Dùng nhà cung cấp AI riêng (cấu hình trong Cài đặt)",
            );
            ui.radio_value(
                &mut self.settings.use_platform_ai,
                true,
                "Dùng model AI của nền tảng QCut AI (proxy, trừ token)",
            );
            if self.settings.use_platform_ai != before {
                self.save_settings_from_ui();
            }
            let acc = self
                .account
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            if self.settings.use_platform_ai {
                if acc.logged_in {
                    note(
                        ui,
                        &format!(
                            "Đã đăng nhập: {} · Số dư: {:.0}đ · Đã dùng: {:.1}%",
                            acc.email, acc.tokens, acc.usage_percent
                        ),
                        theme::muted(),
                        12.0,
                    );
                    progress_bar(
                        ui,
                        (acc.usage_percent / 100.0).clamp(0.0, 1.0) as f32,
                        theme::accent(),
                    );
                    note(
                        ui,
                        &format!(
                            "Bảng giá: {:.0}đ/1M token vào · {:.0}đ/1M token ra",
                            acc.pricing_input, acc.pricing_output
                        ),
                        theme::muted(),
                        12.0,
                    );
                    if soft_button(ui, "Nạp tiền / Tài khoản QCut AI...") {
                        self.open_settings(Some(SettingsTab::Account));
                    }
                } else {
                    note(
                        ui,
                        "Chưa đăng nhập QCut AI. Đăng nhập để dùng model AI của nền tảng và nhận token miễn phí khi đăng ký.",
                        theme::warn(),
                        12.0,
                    );
                    if action_button(ui, "Đăng nhập / Đăng ký QCut AI") {
                        self.show_login_modal = true;
                        let base = crate::account::api_base(&self.settings.update_url);
                        crate::account::load_packages(
                            self.account.clone(),
                            base,
                            Some(ui.ctx().clone()),
                        );
                    }
                }
            } else {
                note(
                    ui,
                    &format!("Đang dùng provider riêng: {}", provider_info),
                    theme::muted(),
                    12.0,
                );
            }
            if acc.busy {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
        });
        ui.add_space(10.0);

        // ---------- Prompt dịch ----------
        card(ui, "Prompt dịch", |ui| {
            let mut prompt_opts: Vec<(&str, &str)> = vec![(
                AUTO_PROMPT_ID,
                "Tự động phân tích (AI tự chọn phong cách)",
            )];
            prompt_opts.extend(
                TRANSLATION_PROMPTS
                    .iter()
                    .map(|(id, label, _, _)| (*id, *label)),
            );
            prompt_opts.push((CUSTOM_PROMPT_ID, "Tùy chỉnh (tự nhập prompt)"));
            field(ui, "Bộ prompt theo thể loại", |ui| {
                combo_pairs(
                    ui,
                    "prompt_preset",
                    &mut p.translation_prompt_preset,
                    &prompt_opts,
                );
            });

            if p.translation_prompt_preset == CUSTOM_PROMPT_ID {
                field(ui, "Prompt tùy chỉnh", |ui| {
                    let w = ui.available_width().max(80.0);
                    TextEdit::multiline(&mut p.translation_custom_prompt)
                        .desired_rows(6)
                        .desired_width(w)
                        .hint_text(
                            "Nhập yêu cầu dịch riêng: văn phong, cách xưng hô, tên riêng, thuật ngữ...",
                        )
                        .show_ctx_multiline(ui);
                });
                let chars = p.translation_custom_prompt.chars().count();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{} ký tự", chars))
                            .size(12.0)
                            .color(theme::muted()),
                    );
                    ui.label(RichText::new("·").size(12.0).color(theme::muted()));
                    ui.label(
                        RichText::new(format!("{{SO_DOAN}} → {} đoạn", total))
                            .size(12.0)
                            .color(theme::muted()),
                    );
                });
                if p.translation_custom_prompt.trim().is_empty() {
                    note(
                        ui,
                        "Đang để trống: dùng prompt tùy chỉnh mặc định.",
                        theme::muted(),
                        12.0,
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Điền prompt mẫu").clicked() {
                        p.translation_custom_prompt = DEFAULT_CUSTOM_PROMPT.to_string();
                    }
                    if !p.translation_custom_prompt.is_empty() && ui.small_button("Xóa ô nhập").clicked()
                    {
                        p.translation_custom_prompt.clear();
                    }
                });
            } else if let Some((_, label, desc, _)) = TRANSLATION_PROMPTS
                .iter()
                .find(|(id, ..)| *id == p.translation_prompt_preset)
            {
                note(ui, &format!("{} — {}", label, desc), theme::text(), 12.5);
                note(
                    ui,
                    &format!("{{SO_DOAN}} → {} đoạn khi dịch toàn bộ dự án.", total),
                    theme::muted(),
                    12.0,
                );
            }
            note(
                ui,
                "Prompt đang chọn được ghép với ghi chú trong Cửa sổ ngữ cảnh và gửi cho AI khi dịch.",
                theme::muted(),
                12.0,
            );
        });
        ui.add_space(10.0);

        // ---------- Cửa sổ ngữ cảnh ----------
        card(ui, "Cửa sổ ngữ cảnh", |ui| {
            note(
                ui,
                "Ghi chú dưới đây được nối vào cuối prompt dịch: bảng tên, quan hệ nhân vật, cách xưng hô, thuật ngữ cần giữ nhất quán...",
                theme::muted(),
                12.0,
            );
            field(ui, "Ghi chú ngữ cảnh cho AI", |ui| {
                let w = ui.available_width().max(80.0);
                TextEdit::multiline(&mut p.translation_context_notes)
                    .desired_rows(4)
                    .desired_width(w)
                    .hint_text(
                        "Ví dụ:\n- 陆沉 = Lục Trầm, tổng tài\n- 苏晚 = Tô Vãn, thư ký\n- Xưng hô: anh/em khi thân mật, Lục tổng/Tô tiểu thư khi công việc",
                    )
                    .show_ctx_multiline(ui);
            });
            let notes_chars = p.translation_context_notes.chars().count();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("{} ký tự ghi chú", notes_chars))
                        .size(12.0)
                        .color(theme::muted()),
                );
                if !p.translation_context_notes.is_empty() && ui.small_button("Xóa ghi chú").clicked()
                {
                    p.translation_context_notes.clear();
                }
            });

            let prompt_text = project_translation_prompt(p);
            let prompt_chars = prompt_text.chars().count();
            let prompt_tokens = translation::estimate_tokens(&prompt_text);
            let notes_chars = p.translation_context_notes.chars().count();
            let input_limit = translation::input_token_limit(&self.settings);
            let output_limit = translation::output_token_limit(&self.settings);
            let memory: Option<TranslationContext> = job.as_ref().and_then(|j| {
                j.payload
                    .get("contextMemory")
                    .cloned()
                    .and_then(|v| serde_json::from_value(v).ok())
            });
            egui::CollapsingHeader::new("Xem nội dung gửi tới AI").show(ui, |ui| {
            Frame::new()
                .fill(theme::panel2())
                .stroke(Stroke::new(1.0, theme::line()))
                .corner_radius(8)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        ui_shell::paint_icon_center(
                            ui,
                            Ic::FileClock,
                            r.center(),
                            14.0,
                            theme::accent(),
                            1.9,
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new("CỬA SỔ NGỮ CẢNH GỬI TỚI AI")
                                    .strong()
                                    .size(11.0)
                                    .color(theme::accent()),
                            )
                            .wrap(),
                        );
                    });
                    let over_input = prompt_tokens > input_limit;
                    note(
                        ui,
                        &format!(
                            "{} đoạn nguồn · prompt {} ký tự (~{} token) · ghi chú {} ký tự",
                            total, prompt_chars, prompt_tokens, notes_chars
                        ),
                        if over_input {
                            theme::warn()
                        } else {
                            theme::muted()
                        },
                        11.5,
                    );
                    note(
                        ui,
                        &format!(
                            "Giới hạn theo Cài đặt: vào ~{} token / ra ~{} token · Tự động nén ngữ cảnh: {}",
                            input_limit,
                            output_limit,
                            if self.settings.translation_auto_compress {
                                "Bật"
                            } else {
                                "Tắt"
                            }
                        ),
                        theme::muted(),
                        11.5,
                    );
                    if over_input {
                        note(
                            ui,
                            "Ngữ cảnh hiện tại vượt giới hạn đầu vào trong Cài đặt — khi dịch sẽ tự động nén bộ nhớ ngữ cảnh/cắt ghi chú; nếu provider báo quá tải mới tự chia nhỏ để hoàn tất.",
                            theme::warn(),
                            11.5,
                        );
                    }
                    if let Some(mem) = &memory {
                        if mem.compressions > 0
                            || !mem.summary.trim().is_empty()
                            || !mem.recent.is_empty()
                        {
                            ui.add_space(3.0);
                            note(
                                ui,
                                &format!(
                                    "Bộ nhớ ngữ cảnh: đã nén {} lần · ngữ cảnh ~{} token · lượt gần nhất vào ~{} / ra ~{} token · {} câu gần đây",
                                    mem.compressions,
                                    mem.context_tokens,
                                    mem.input_tokens,
                                    mem.output_tokens,
                                    mem.recent.len()
                                ),
                                theme::ok(),
                                11.5,
                            );
                            if !mem.summary.trim().is_empty() {
                                let mut s = mem.summary.trim().to_string();
                                if s.chars().count() > 360 {
                                    s = s.chars().take(360).collect::<String>() + "…";
                                }
                                note(ui, &format!("Tóm tắt: {}", s), theme::text(), 11.5);
                            }
                        }
                    }
                    ui.add_space(4.0);
                    let win_w = ui.available_width().max(80.0);
                    let inner_w = (win_w - 22.0).max(60.0);
                    ScrollArea::vertical()
                        .id_salt("translation_context_window")
                        .max_height(230.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_max_width(inner_w);
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.add(
                                egui::Label::new(
                                    RichText::new("PROMPT HỆ THỐNG")
                                        .strong()
                                        .size(10.5)
                                        .color(theme::muted()),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&prompt_text)
                                        .size(12.0)
                                        .color(theme::text()),
                                )
                                .wrap(),
                            );
                            ui.add_space(2.0);
                            ui.separator();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("PHỤ ĐỀ NGUỒN ({})", total))
                                        .strong()
                                        .size(10.5)
                                        .color(theme::muted()),
                                )
                                .wrap(),
                            );
                            if p.segments.is_empty() {
                                note(
                                    ui,
                                    "Chưa có câu phụ đề. Hãy nhận dạng hoặc nhập phụ đề trước.",
                                    theme::muted(),
                                    12.0,
                                );
                            } else {
                                for (i, s) in p.segments.iter().enumerate() {
                                    let head = format!(
                                        "#{}  {} → {}",
                                        i + 1,
                                        format_time(s.start),
                                        format_time(s.end)
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(head)
                                                .size(11.0)
                                                .color(theme::accent2()),
                                        )
                                        .wrap(),
                                    );
                                    let src = if s.original.trim().is_empty() {
                                        "(trống)".to_string()
                                    } else {
                                        s.original.trim().to_string()
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(src).size(12.0).color(theme::text()),
                                        )
                                        .wrap(),
                                    );
                                    if !s.translation.trim().is_empty() {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!("→ {}", s.translation.trim()))
                                                    .size(11.5)
                                                    .color(theme::ok()),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    if i + 1 < p.segments.len() {
                                        ui.add_space(2.0);
                                    }
                                }
                            }
                        });
                });
            });
        });
        ui.add_space(10.0);

        // ---------- Hành động ----------
        card(ui, "Hành động", |ui| {
            ui.columns(2, |cols| {
                stat_chip(&mut cols[0], "Tổng", &total.to_string(), theme::text());
                stat_chip(&mut cols[0], "Khóa", &locked.to_string(), theme::muted());
                stat_chip(&mut cols[1], "Đã dịch", &translated.to_string(), theme::ok());
                stat_chip(&mut cols[1], "Đã chọn", &checked.len().to_string(), theme::accent2());
            });
            ui.add_space(4.0);
            if !checked.is_empty() {
                if crate::icons::btn_full(
                    ui,
                    Some(Ic::Play),
                    &format!("Dịch câu đã chọn ({})", checked.len()),
                    crate::icons::Btn::Soft,
                    32.0,
                ) {
                    self.enqueue_for(p, "translation", json!({"ids": checked.clone()}));
                }
                if soft_button(ui, "Bỏ chọn tất cả") {
                    self.checked.clear();
                }
            }
            if translated > 0 {
                ui.add_space(2.0);
                if crate::icons::btn_full(
                    ui,
                    Some(Ic::Trash),
                    &format!("Xóa bản dịch cũ ({})", translated),
                    crate::icons::Btn::DangerSoft,
                    32.0,
                ) {
                    let mut cleared = 0usize;
                    for s in p.segments.iter_mut() {
                        if s.locked || s.translation.trim().is_empty() {
                            continue;
                        }
                        if edit_segment_text(
                            s,
                            SegmentChanges {
                                translation: Some(String::new()),
                                ..Default::default()
                            },
                        ) {
                            cleared += 1;
                        }
                        s.translation_verified = false;
                    }
                    if cleared > 0 {
                        self.toast(&format!(
                            "Đã xóa {} bản dịch cũ (giữ nguyên câu khóa).",
                            cleared
                        ));
                    }
                }
                if locked > 0 {
                    note(ui, "Câu đang khóa được giữ nguyên bản dịch.", theme::muted(), 12.0);
                }
            }
            note(
                ui,
                "Câu đang khóa sẽ không bị ghi đè. Tiến trình dịch được lưu để tiếp tục khi Thử lại.",
                theme::muted(),
                12.0,
            );
        });
    }

    // ---------- tab: Subtitle ----------

    fn tab_subtitle(&mut self, ui: &mut Ui, _ctx: &Context, p: &mut Project) {
        self.segment_editor(ui, p);
        self.subtitle_tools(ui, p);
    }

    fn segment_editor(&mut self, ui: &mut Ui, p: &mut Project) {
        let sel_id = self.selected_segment.clone();
        let idx_opt = sel_id
            .as_ref()
            .and_then(|id| p.segments.iter().position(|s| &s.id == id));
        let mut enqueue_seg: Option<Vec<String>> = None;
        let selected_voice = idx_opt
            .and_then(|i| p.segments.get(i))
            .map(|s| s.voice.clone())
            .unwrap_or_default();
        let voice_opts = self.build_voice_options(&selected_voice, "Theo giọng dự án / mặc định");
        if let Some(idx) = idx_opt {
            card(ui, &format!("Câu phụ đề #{}", idx + 1), |ui| {
                let s = &mut p.segments[idx];
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Bắt đầu").color(theme::muted()));
                    ui.add(DragValue::new(&mut s.start).range(0.0..=86400.0).speed(0.05));
                    ui.label(RichText::new("Kết thúc").color(theme::muted()));
                    ui.add(DragValue::new(&mut s.end).range(0.0..=86400.0).speed(0.05));
                    ui.label(
                        RichText::new(format!("Thời lượng {:.2}s", (s.end - s.start).max(0.0)))
                            .size(12.0)
                            .color(theme::muted()),
                    );
                });
                if s.end <= s.start {
                    note(ui, "Thời gian kết thúc phải lớn hơn bắt đầu.", theme::err(), 12.0);
                }
                ui.add_space(4.0);
                ui.label(RichText::new("Văn bản gốc").color(theme::muted()).size(12.0));
                TextEdit::multiline(&mut s.original)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .show_ctx_multiline(ui);
                ui.label(RichText::new("Bản dịch").color(theme::muted()).size(12.0));
                let old_tr = s.translation.clone();
                let tr_resp = TextEdit::multiline(&mut s.translation)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .show_ctx_multiline(ui);
                if tr_resp.changed() {
                    let new_tr = s.translation.clone();
                    s.translation = old_tr;
                    edit_segment_text(
                        s,
                        SegmentChanges {
                            translation: Some(new_tr),
                            ..Default::default()
                        },
                    );
                    s.translation_verified = false;
                }
                ui.label(RichText::new("Phụ đề hiển thị").color(theme::muted()).size(12.0));
                let old_sub = s.subtitle.clone();
                let sub_resp = TextEdit::multiline(&mut s.subtitle)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .show_ctx_multiline(ui);
                if sub_resp.changed() {
                    let new_sub = s.subtitle.clone();
                    s.subtitle = old_sub;
                    edit_segment_text(
                        s,
                        SegmentChanges {
                            subtitle: Some(new_sub),
                            ..Default::default()
                        },
                    );
                }
                ui.label(RichText::new("Văn bản đọc TTS (tùy chọn)").color(theme::muted()).size(12.0));
                TextEdit::multiline(&mut s.tts_text)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text("Để trống sẽ dùng phụ đề / bản dịch / văn bản gốc")
                    .show_ctx_multiline(ui);
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut s.verified, "Đã kiểm tra gốc");
                    ui.checkbox(&mut s.translation_verified, "Đã kiểm tra dịch");
                    ui.checkbox(&mut s.locked, "Khóa câu");
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Giọng đọc & thời lượng").strong().size(13.0));
                field(ui, "Giọng Piper", |ui| {
                    combo_owned(ui, "seg_voice", &mut s.voice, &voice_opts);
                });
                field(ui, "Tốc độ (1 = tự khớp phụ đề)", |ui| {
                    ui.add(DragValue::new(&mut s.speed).range(0.5..=5.0).speed(0.02));
                });
                field(ui, "Âm lượng (0–3)", |ui| {
                    ui.add(DragValue::new(&mut s.volume).range(0.0..=3.0).speed(0.02));
                });
                field(ui, "Trễ (giây, -30..30)", |ui| {
                    ui.add(DragValue::new(&mut s.delay).range(-30.0..=30.0).speed(0.05));
                });
                field(ui, "Khi tràn thời gian", |ui| {
                    combo_pairs(
                        ui,
                        "seg_overflow",
                        &mut s.overflow,
                        &[("warn", "Cảnh báo"), ("allow", "Cho phép tràn")],
                    );
                });
                ui.add_space(4.0);
                if s.audio.is_empty() {
                    note(ui, "Chưa tạo audio lồng tiếng cho câu này.", theme::muted(), 12.0);
                } else {
                    let valid = s.audio_fingerprint == tts_fingerprint(s);
                    note(
                        ui,
                        &format!(
                            "Audio: {} · {:.2}s · {}",
                            basename(&s.audio),
                            s.audio_duration,
                            if valid { "khớp nội dung" } else { "đã cũ (cần tạo lại)" }
                        ),
                        if valid { theme::ok() } else { theme::warn() },
                        12.0,
                    );
                    if let Some(t) = &s.audio_timing {
                        note(
                            ui,
                            &format!(
                                "Tốc độ gốc {:.2} → áp dụng {:.2} · thử rút gọn {} lần",
                                t.required_speed, t.applied_speed, t.retry_count
                            ),
                            theme::muted(),
                            12.0,
                        );
                    }
                }
                if action_button(ui, "Tạo lồng tiếng câu này") {
                    enqueue_seg = Some(vec![s.id.clone()]);
                }
                if !s.audio.is_empty() && soft_button(ui, "Xóa audio của câu") {
                    s.audio.clear();
                    s.audio_duration = 0.0;
                    s.audio_fingerprint.clear();
                    s.audio_timing = None;
                }
            });
            ui.add_space(10.0);
        } else {
            card(ui, "Câu phụ đề", |ui| {
                note(
                    ui,
                    "Chọn một câu ở danh sách bên trái hoặc thêm câu mới.",
                    theme::muted(),
                    12.0,
                );
                if action_button(ui, "+ Thêm câu tại vị trí phát") {
                    let id = Self::add_segment_at(p, self.playhead);
                    self.selected_segment = Some(id);
                }
            });
            ui.add_space(10.0);
        }

        if let Some(ids) = enqueue_seg {
            self.enqueue_for(p, "dubbing", json!({ "ids": ids }));
        }
    }

    fn subtitle_tools(&mut self, ui: &mut Ui, p: &mut Project) {
        // SRT transfer
        card(ui, "Xuất / nhập SRT", |ui| {
            field(ui, "Loại phụ đề", |ui| {
                combo_pairs(
                    ui,
                    "srt_kind",
                    &mut self.srt_kind,
                    &[
                        ("original", "SRT gốc"),
                        ("translated", "SRT đã dịch"),
                        ("bilingual", "SRT song ngữ"),
                    ],
                );
            });
            let srt_text = srt(p, &self.srt_kind);
            let count = srt_text.matches(" --> ").count();
            ui.label(
                RichText::new(format!("{} mục · {} ký tự", count, srt_text.chars().count()))
                    .size(12.0)
                    .color(theme::muted()),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("Xuất file SRT...").clicked() {
                    let default_name = format!("subtitle-{}.srt", self.srt_kind);
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SubRip", &["srt"])
                        .set_file_name(&default_name)
                        .save_file()
                    {
                        let mut content = String::from("\u{feff}");
                        content.push_str(&srt(p, &self.srt_kind));
                        match fs::write(&path, content.as_bytes()) {
                            Ok(_) => self.toast(format!("Đã xuất SRT: {}", path.display())),
                            Err(e) => self.toast_err(format!("Không ghi được SRT: {}", e)),
                        }
                    }
                }
                if ui.button("Sao chép SRT").clicked() {
                    ui.ctx().copy_text(srt(p, &self.srt_kind));
                    self.toast("Đã sao chép SRT vào bộ nhớ tạm");
                }
                if ui.button("Nhập SRT đã dịch...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SubRip", &["srt"])
                        .pick_file()
                    {
                        match fs::read(&path) {
                            Ok(bytes) => {
                                let raw = String::from_utf8_lossy(&bytes);
                                match import_translated_srt(p, &raw) {
                                    Ok((imported, skipped)) => {
                                        self.toast(format!(
                                            "Đã nhập {} câu dịch (bỏ qua {} câu khóa)",
                                            imported, skipped
                                        ));
                                    }
                                    Err(e) => self.toast_err(e),
                                }
                            }
                            Err(e) => self.toast_err(format!("Không đọc được file: {}", e)),
                        }
                    }
                }
            });
            note(
                ui,
                "Nhập SRT yêu cầu đúng số mục và timestamp của SRT gốc; câu đang khóa được giữ nguyên. Câu đã sửa sẽ được đánh dấu chưa kiểm tra dịch.",
                theme::muted(),
                12.0,
            );
        });
        ui.add_space(10.0);

        let checked_count = p.segments.iter().filter(|s| self.checked.contains(&s.id)).count();
        card(ui, "Công cụ bảng phụ đề", |ui| {
            if action_button(ui, "+ Thêm câu tại vị trí phát") {
                let id = Self::add_segment_at(p, self.playhead);
                self.selected_segment = Some(id);
            }
            let mut dup_src: Option<String> = None;
            if let Some(id) = self.selected_segment.clone() {
                if soft_button(ui, "Nhân bản câu đang chọn") {
                    dup_src = Some(id);
                }
            }
            if let Some(id) = dup_src {
                if let Some(src) = p.segments.iter().find(|s| s.id == id).cloned() {
                    let mut copy = src;
                    copy.id = new_id();
                    copy.start = copy.end;
                    copy.end = copy.start + (copy.end - copy.start).max(1.0);
                    copy.audio.clear();
                    copy.audio_duration = 0.0;
                    copy.audio_fingerprint.clear();
                    copy.audio_timing = None;
                    copy.verified = false;
                    copy.translation_verified = false;
                    let new_id_v = copy.id.clone();
                    p.segments.push(copy);
                    self.selected_segment = Some(new_id_v);
                }
            }
            if checked_count > 0 && soft_button(ui, &format!("Xóa {} câu đã chọn", checked_count)) {
                p.segments.retain(|s| !self.checked.contains(&s.id));
                self.checked.clear();
                if self
                    .selected_segment
                    .as_ref()
                    .map(|id| !p.segments.iter().any(|s| &s.id == id))
                    .unwrap_or(false)
                {
                    self.selected_segment = p.segments.first().map(|s| s.id.clone());
                }
            }
            if soft_button(ui, "Xóa toàn bộ phụ đề") {
                p.segments.clear();
                self.selected_segment = None;
                self.checked.clear();
                self.toast("Đã xóa toàn bộ phụ đề");
            }
        });
    }

    fn build_voice_options(&self, current_voice: &str, empty_label: &str) -> Vec<(String, String)> {
        let mut opts: Vec<(String, String)> = vec![(String::new(), empty_label.to_string())];
        for v in &self.voices {
            let mut label = process::piper_voice_label(&v.name);
            if !v.ready {
                label.push_str(" (thiếu .json)");
            }
            opts.push((v.path.clone(), label));
        }
        if !current_voice.trim().is_empty()
            && !opts
                .iter()
                .any(|(p, _)| p.eq_ignore_ascii_case(current_voice.trim()))
        {
            opts.push((
                current_voice.to_string(),
                format!("Giọng đã lưu: {}", process::piper_voice_label(current_voice)),
            ));
        }
        opts
    }

    // ---------- tab: Dubbing ----------

    fn tab_dubbing(&mut self, ui: &mut Ui, _ctx: &Context, p: &mut Project) {
        let voice_opts =
            self.build_voice_options(&p.dubbing_voice, "Theo cài đặt Piper mặc định");
        let piper_default = self.settings.piper_model.clone();
        let piper_default_label = if piper_default.trim().is_empty() {
            "(chưa cấu hình)".to_string()
        } else {
            let resolved = resolve_tools(self.settings.clone(), &self.db.root).piper_model;
            format!(
                "{} — {}",
                process::piper_voice_label(&resolved),
                basename(&resolved)
            )
        };
        card(ui, "Giọng lồng tiếng cho dự án", |ui| {
            let before_voice = p.dubbing_voice.clone();
            field(ui, "Giọng Piper", |ui| {
                combo_owned(ui, "project_voice", &mut p.dubbing_voice, &voice_opts);
                if soft_button(ui, "Cài đặt Piper...") {
                    self.open_settings(Some(SettingsTab::Tools));
                }
            });
            if p.dubbing_voice != before_voice {
                let voice = p.dubbing_voice.trim().to_string();
                for seg in p.segments.iter_mut() {
                    seg.voice = voice.clone();
                }
            }
            note(
                ui,
                &format!("Giọng mặc định trong Cài đặt: {}", piper_default_label),
                theme::muted(),
                12.0,
            );
            note(
                ui,
                "Đổi giọng dự án sẽ áp dụng cho tất cả các câu; có thể chỉnh riêng từng câu trong bảng phụ đề.",
                theme::muted(),
                12.0,
            );
            let checked: Vec<String> = p
                .segments
                .iter()
                .filter(|s| self.checked.contains(&s.id))
                .map(|s| s.id.clone())
                .collect();
            if action_button(ui, "Áp dụng giọng cho câu đã chọn") && !checked.is_empty() {
                for s in p.segments.iter_mut() {
                    if checked.contains(&s.id) {
                        s.voice = p.dubbing_voice.clone();
                    }
                }
            }
            if soft_button(ui, "Áp dụng cho tất cả các câu") {
                let voice = p.dubbing_voice.clone();
                for s in p.segments.iter_mut() {
                    s.voice = voice.clone();
                }
            }
        });
        ui.add_space(10.0);

        card(ui, "Trộn âm thanh gốc & lồng tiếng", |ui| {
            field(ui, "Chế độ trộn", |ui| {
                combo_pairs(
                    ui,
                    "mix_mode",
                    &mut p.mix.mode,
                    &[
                        ("voiceover", "Voiceover — giữ tiếng gốc, chèn giọng lồng tiếng"),
                        ("dub", "Lồng tiếng thay thế — chỉ phát giọng lồng tiếng"),
                        ("mix", "Trộn đều — tiếng gốc + giọng lồng tiếng"),
                        ("original", "Chỉ âm thanh gốc"),
                    ],
                );
            });
            if p.mix.mode != "original" {
                field(ui, "Âm lượng gốc", |ui| {
                    ui.add(Slider::new(&mut p.mix.original, 0.0..=2.0).fixed_decimals(2));
                });
                field(ui, "Âm lượng lồng tiếng", |ui| {
                    ui.add(Slider::new(&mut p.mix.dub, 0.0..=2.0).fixed_decimals(2));
                });
                field(ui, "Mức duck tiếng gốc khi có giọng", |ui| {
                    ui.add(Slider::new(&mut p.mix.duck, 0.0..=1.0).fixed_decimals(2));
                });
                field(ui, "Fade vào (s)", |ui| {
                    ui.add(DragValue::new(&mut p.mix.fade_in).range(0.0..=10.0).speed(0.05));
                });
                field(ui, "Fade ra (s)", |ui| {
                    ui.add(DragValue::new(&mut p.mix.fade_out).range(0.0..=10.0).speed(0.05));
                });
            }
        });
        ui.add_space(10.0);

        let total = p.segments.len();
        let with_text = p
            .segments
            .iter()
            .filter(|s| !speech_text(s).trim().is_empty())
            .count();
        let valid = p
            .segments
            .iter()
            .filter(|s| !s.audio.is_empty() && s.audio_fingerprint == tts_fingerprint(s))
            .count();
        let checked: Vec<String> = p
            .segments
            .iter()
            .filter(|s| self.checked.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        card(ui, "Tạo giọng lồng tiếng (Piper)", |ui| {
            ui.label(format!(
                "Tổng {} câu · có văn bản đọc {} · audio hợp lệ {}",
                total, with_text, valid
            ));
            progress_bar(
                ui,
                if total > 0 {
                    valid as f32 / total as f32
                } else {
                    0.0
                },
                theme::ok(),
            );
            if checked.is_empty() {
                if action_button(ui, "Tạo lồng tiếng (tất cả câu còn thiếu)") {
                    self.enqueue_for(p, "dubbing", json!({"ids": []}));
                }
            } else if action_button(ui, "Tạo lồng tiếng cho câu đã chọn") {
                self.enqueue_for(p, "dubbing", json!({"ids": checked.clone()}));
            }
            if !checked.is_empty() && soft_button(ui, &format!("Xóa audio {} câu đã chọn", checked.len()))
            {
                for s in p.segments.iter_mut() {
                    if checked.contains(&s.id) {
                        s.audio.clear();
                        s.audio_duration = 0.0;
                        s.audio_fingerprint.clear();
                        s.audio_timing = None;
                    }
                }
            }
            let mut clear_selected = false;
            if let Some(sel) = self.selected_segment.clone() {
                if soft_button(ui, "Xóa audio câu đang chọn") {
                    clear_selected = true;
                }
                if clear_selected {
                    if let Some(s) = p.segments.iter_mut().find(|s| s.id == sel) {
                        s.audio.clear();
                        s.audio_duration = 0.0;
                        s.audio_fingerprint.clear();
                        s.audio_timing = None;
                    }
                }
            }
            note(
                ui,
                "Piper đọc văn bản TTS (hoặc phụ đề / bản dịch / gốc), tự căn tốc độ và rút gọn câu nếu vượt thời lượng cho phép. Audio đã hợp lệ sẽ được dùng lại; xóa audio nếu muốn tạo lại.",
                theme::muted(),
                12.0,
            );
        });
    }

    // ---------- root App::ui ----------

    fn refresh_jobs_retry(&mut self, pid: &str) {
        self.refresh_jobs_for(pid);
    }
}

/// TEMP-QA: append one UI-frame duration (ms) to the file named by `QCUT_PERF_LOG`.
fn perf_log_frame(ms: f64) {
    use std::io::Write;
    static LOG: std::sync::OnceLock<Option<Mutex<std::fs::File>>> = std::sync::OnceLock::new();
    let log = LOG.get_or_init(|| {
        std::env::var("QCUT_PERF_LOG")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .and_then(|p| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(p)
                    .ok()
            })
            .map(Mutex::new)
    });
    if let Some(f) = log {
        if let Ok(mut f) = f.lock() {
            let _ = writeln!(f, "{:.3}", ms);
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::panel().to_normalized_gamma_f32()
    }

    /// Chỉ lưu trạng thái cửa sổ (vị trí/kích thước/maximize) trong `window-state.ron`,
    /// không lưu bộ nhớ egui để tránh mang theo trạng thái widget giữa các phiên.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    /// Lưu định kỳ thường xuyên hơn mặc định 30s để không mất thay đổi nếu ứng dụng bị đóng đột ngột.
    fn auto_save_interval(&self) -> Duration {
        Duration::from_secs(5)
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let perf_t0 = Instant::now();
        let ctx = ui.ctx().clone();
        // TEMP-QA: allow zoom-factor testing from the environment.
        if let Ok(z) = std::env::var("QCUT_ZOOM") {
            if let Ok(zf) = z.parse::<f32>() {
                if (ctx.zoom_factor() - zf).abs() > 0.0001 {
                    ctx.set_zoom_factor(zf);
                }
            }
        }
        self.poll(&ctx);
        if self.project.is_some() {
            let mut p = self.project.take().unwrap();
            self.studio_shell(ui, &ctx, &mut p);
            self.project = Some(p);
            if self.reload_requested {
                self.reload_requested = false;
                if let Some(pid) = self.project.as_ref().map(|p| p.id.clone()) {
                    if let Ok(db_p) = self.db.get_project(&pid) {
                        self.adopt_db_project(db_p);
                        self.toast("Đã tải lại dự án từ cơ sở dữ liệu");
                    }
                }
            }
            self.settings_window(&ctx);
            self.versions_window(&ctx);
            self.presets_window(&ctx);
            if self.pending_back {
                self.pending_back = false;
                self.back_to_dashboard();
            }
            self.post_frame();
        } else {
            self.dashboard_shell(ui, &ctx);
            self.settings_window(&ctx);
            self.post_frame();
        }
        self.login_modal(&ctx);
        self.plans_modal(&ctx);
        self.auto_modal(&ctx);
        self.update_modal(&ctx);
        self.show_toast(&ctx);
        ui_shell::window_chrome(&ctx);
        // TEMP-QA: per-frame UI time while dragging a preview layer.
        if self.layer_drag.is_some() {
            perf_log_frame(perf_t0.elapsed().as_secs_f64() * 1000.0);
        }
        if self.project.is_some()
            && (self.jobs_active() || self.playing || self.db_changed)
        {
            ctx.request_repaint_after(Duration::from_millis(220));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_result_path_resolves_relative_asset_and_keeps_absolute() {
        let root = std::env::temp_dir().join(format!("qcut-job-path-{}", crate::model::new_id()));
        let db = Db::open(root.clone()).unwrap();
        let mut job = Job::default();
        let abs = root.join("exports").join("Video demo.mp4");
        job.result = json!({"savedTo": abs.to_string_lossy(), "file": ""}).to_string();
        assert_eq!(
            job_result_path(&db, &job).unwrap(),
            abs.to_string_lossy().to_string()
        );
        job.result = json!({"savedTo": "", "file": "abc123.mp4"}).to_string();
        let expected = db.asset("abc123.mp4").unwrap();
        assert_eq!(
            std::path::PathBuf::from(job_result_path(&db, &job).unwrap()),
            expected
        );
        let _ = fs::remove_dir_all(&root);
    }

    const SRT: &str = "\u{feff}1\r\n00:00:00,000 --> 00:00:02,000\r\nXin chào\r\ntiếp theo\r\n\r\n2\r\n00:00:02,000 --> 00:00:04,000\r\nTạm biệt\r\n";

    #[test]
    fn parse_srt_handles_bom_crlf_and_multiline_text() {
        let cues = parse_srt_cues(SRT).expect("parse srt");
        assert_eq!(cues.len(), 2);
        assert_eq!((cues[0].0, cues[0].1), (0, 2000));
        assert_eq!(cues[0].2, "Xin chào\ntiếp theo");
        assert_eq!((cues[1].0, cues[1].1), (2000, 4000));
        assert_eq!(cues[1].2, "Tạm biệt");
    }

    #[test]
    fn parse_srt_rejects_invalid_documents() {
        assert!(parse_srt_cues("").is_err());
        assert!(parse_srt_cues("1\n00:00:00,000 --> 00:00:02,000\n").is_err());
        assert!(parse_srt_cues("x\n00:00:00,000 --> 00:00:02,000\ntext").is_err());
        assert!(parse_srt_cues("1\n00:00:05,000 --> 00:00:02,000\ntext").is_err());
        assert!(parse_srt_cues("1\n00:00:00,000 --> 00:00:02,000\n   ").is_err());
    }

    #[test]
    fn import_srt_applies_translation_and_skips_locked_segments() {
        let mut p = Project::default();
        p.segments = vec![
            Segment::new(0.0, 2.0, "第一句".into(), "zh".into()),
            Segment::new(2.0, 4.0, "第二句".into(), "zh".into()),
        ];
        p.segments[1].locked = true;
        let (imported, skipped) = import_translated_srt(&mut p, SRT).expect("import srt");
        assert_eq!((imported, skipped), (1, 1));
        assert_eq!(p.segments[0].translation, "Xin chào\ntiếp theo");
        assert!(p.segments[1].translation.is_empty());

        let mut shifted = Project::default();
        shifted.segments = vec![Segment::new(0.5, 2.0, "第一句".into(), "zh".into())];
        assert!(import_translated_srt(&mut shifted, SRT).is_err());
    }

    #[test]
    fn preview_subtitle_prefers_new_text_then_original_fallback() {
        let mut p = Project::default();
        p.segments = vec![Segment::new(0.0, 2.0, "Gốc".into(), "zh".into())];
        // No translation yet: the recognized text is shown so the layer is visible.
        assert_eq!(preview_subtitle_text(&p, 1.0, false), "Gốc");

        p.segments[0].translation = "Dịch".into();
        assert_eq!(preview_subtitle_text(&p, 1.0, false), "Dịch");
        assert_eq!(preview_subtitle_text(&p, 1.0, true), "Dịch");
        assert_eq!(preview_subtitle_text(&p, 3.0, true), "");
    }
}
