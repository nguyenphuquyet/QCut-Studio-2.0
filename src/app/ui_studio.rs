use std::fs;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, CursorIcon, Frame, Id, Layout, Margin,
    PointerButton, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit,
    TextureHandle, Ui, UiBuilder, Vec2,
};

use super::ui_shell as sh;
use super::ui_shell::TextEditMenuExt;
use serde_json::json;
use super::{
    preview_subtitle_text, progress_bar, texture_from_bytes, App, DragHandle, LayerDrag, OcrDrag,
    OcrDragMode, SettingsTab, Tab, TlSel,
};
use crate::icons::{self, Btn, Ic};
use crate::model::*;
use crate::theme;

/// Vùng video thật (contain) bên trong canvas; OCR region tính theo khung video gốc.
fn video_frame_rect(canvas: Rect, media: Option<&Media>) -> Rect {
    match media {
        Some(m) if m.width > 0.0 && m.height > 0.0 => {
            let (w, h) = (m.width as f32, m.height as f32);
            let s = (canvas.width() / w).min(canvas.height() / h);
            Rect::from_center_size(canvas.center(), Vec2::new(w * s, h * s))
        }
        _ => canvas,
    }
}

fn ocr_region_rect(f: Rect, r: &OcrRegion) -> Rect {
    Rect::from_min_max(
        Pos2::new(
            f.left() + r.left as f32 * f.width(),
            f.top() + r.top as f32 * f.height(),
        ),
        Pos2::new(
            f.left() + r.right as f32 * f.width(),
            f.top() + r.bottom as f32 * f.height(),
        ),
    )
}

/// (điểm, bitmask) 1=trái 2=trên 4=phải 8=dưới.
fn ocr_handle_points(rr: Rect) -> [(Pos2, u8); 8] {
    [
        (rr.left_top(), 3),
        (rr.center_top(), 2),
        (rr.right_top(), 6),
        (rr.right_center(), 4),
        (rr.right_bottom(), 12),
        (rr.center_bottom(), 8),
        (rr.left_bottom(), 9),
        (rr.left_center(), 1),
    ]
}

fn ocr_mask_cursor(mask: u8) -> CursorIcon {
    match mask {
        3 | 12 => CursorIcon::ResizeNwSe,
        6 | 9 => CursorIcon::ResizeNeSw,
        1 | 4 => CursorIcon::ResizeHorizontal,
        _ => CursorIcon::ResizeVertical,
    }
}

fn apply_ocr_drag(d: &OcrDrag, cur: (f64, f64)) -> OcrRegion {
    const MIN: f64 = 0.02;
    let o = &d.orig;
    let (mut l, mut t, mut r, mut b) = (o.left, o.top, o.right, o.bottom);
    match d.mode {
        OcrDragMode::New => {
            l = d.anchor.0.min(cur.0);
            r = d.anchor.0.max(cur.0);
            t = d.anchor.1.min(cur.1);
            b = d.anchor.1.max(cur.1);
        }
        OcrDragMode::Move => {
            let w = (o.right - o.left).max(0.0);
            let h = (o.bottom - o.top).max(0.0);
            l = (o.left + cur.0 - d.anchor.0).clamp(0.0, (1.0 - w).max(0.0));
            t = (o.top + cur.1 - d.anchor.1).clamp(0.0, (1.0 - h).max(0.0));
            r = l + w;
            b = t + h;
        }
        OcrDragMode::Resize(m) => {
            if m & 1 != 0 {
                l = cur.0.min(o.right - MIN);
            }
            if m & 4 != 0 {
                r = cur.0.max(o.left + MIN);
            }
            if m & 2 != 0 {
                t = cur.1.min(o.bottom - MIN);
            }
            if m & 8 != 0 {
                b = cur.1.max(o.top + MIN);
            }
        }
    }
    l = l.clamp(0.0, 1.0);
    t = t.clamp(0.0, 1.0);
    r = r.clamp(0.0, 1.0);
    b = b.clamp(0.0, 1.0);
    if r - l < MIN {
        r = (l + MIN).min(1.0);
        l = r - MIN;
    }
    if b - t < MIN {
        b = (t + MIN).min(1.0);
        t = b - MIN;
    }
    let q = |v: f64| (v * 1000.0).round() / 1000.0;
    OcrRegion {
        left: q(l).min(0.99),
        top: q(t).min(0.99),
        right: q(r).max(0.01),
        bottom: q(b).max(0.01),
    }
}

const RULER_H: f32 = 28.0;
const TRACK_H: f32 = 34.0;
const TRACK_COUNT: usize = 8;
const GRID_H: f32 = RULER_H + TRACK_H * TRACK_COUNT as f32;
const LABEL_W: f32 = 138.0;
/// Thứ tự hiển thị từ trên xuống: video → phụ đề → chữ → ảnh/logo →
/// hiệu ứng → âm thanh gốc → lồng tiếng → nhạc nền.
/// Chỉ số mảng: video, âm gốc, phụ đề, lồng tiếng, nhạc, hiệu ứng, chữ, ảnh.
const ROW_POS: [usize; TRACK_COUNT] = [0, 5, 1, 6, 7, 4, 2, 3];

struct TlHit {
    rect: Rect,
    sel: TlSel,
    start: f64,
    tip: String,
}

enum LAct {
    Select(String),
    Hide(usize),
    Lock(usize),
    Up(usize),
    Down(usize),
    Dup(usize),
    Del(usize),
}

fn layer_lucide(kind: &str) -> Ic {
    match kind {
        "text" => Ic::Type,
        "image" => Ic::ImagePlus,
        "overlay" => Ic::Layers,
        "subtitle" => Ic::Captions,
        "glass" => Ic::Layers,
        "video" => Ic::Film,
        _ => Ic::Layers,
    }
}

/// Flexible layer-name cell: lucide kind icon + truncated name. The text is
/// elided against `name_w` and clipped to its own allocation, so it can shrink
/// freely when the inspector panel is narrow.
fn layer_name_cell(
    ui: &mut Ui,
    name_w: f32,
    kind: &str,
    name: &str,
    fg: Color32,
    id: &str,
    acts: &mut Vec<LAct>,
) {
    let (nr, resp) = ui.allocate_exact_size(Vec2::new(name_w, 24.0), Sense::click());
    sh::paint_icon_center(
        ui,
        layer_lucide(kind),
        Pos2::new(nr.left() + 8.0, nr.center().y),
        13.5,
        fg,
        1.9,
    );
    let font = theme::font_medium(12.0);
    let shown = super::elide_for_width(ui, name, &font, (name_w - 24.0).max(0.0));
    if !shown.is_empty() {
        let clip = nr.intersect(ui.painter().clip_rect());
        ui.painter().with_clip_rect(clip).text(
            Pos2::new(nr.left() + 20.0, nr.center().y),
            Align2::LEFT_CENTER,
            shown,
            font,
            fg,
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let _ = resp
            .clone()
            .on_hover_text(format!("{}\nBấm để chọn lớp", name));
    }
    if resp.clicked() {
        acts.push(LAct::Select(id.to_string()));
    }
}

/// Six 24×24 layer action buttons, laid out right-to-left so the visual order
/// stays eye, lock, up, down, copy, delete.
fn layer_action_icons(
    ui: &mut Ui,
    i: usize,
    hidden: bool,
    locked: bool,
    acts: &mut Vec<LAct>,
) {
    let icon_col = theme::muted();
    if icons::mini_btn(ui, Ic::Trash, 12.0, icon_col, "Xóa", true) {
        acts.push(LAct::Del(i));
    }
    if icons::mini_btn(ui, Ic::Copy, 12.0, icon_col, "Nhân bản", true) {
        acts.push(LAct::Dup(i));
    }
    if icons::mini_btn(ui, Ic::ArrowDown, 12.0, icon_col, "Xuống", true) {
        acts.push(LAct::Down(i));
    }
    if icons::mini_btn(ui, Ic::ArrowUp, 12.0, icon_col, "Lên", true) {
        acts.push(LAct::Up(i));
    }
    if icons::mini_btn(
        ui,
        if locked {
            Ic::LockKeyhole
        } else {
            Ic::LockKeyholeOpen
        },
        12.0,
        if locked { theme::warn() } else { icon_col },
        if locked { "Mở khóa lớp" } else { "Khóa lớp" },
        true,
    ) {
        acts.push(LAct::Lock(i));
    }
    if icons::mini_btn(
        ui,
        if hidden { Ic::EyeOff } else { Ic::Eye },
        12.0,
        if hidden { theme::warn() } else { icon_col },
        if hidden { "Hiện lớp" } else { "Ẩn lớp" },
        true,
    ) {
        acts.push(LAct::Hide(i));
    }
}

fn seg_speech(s: &Segment) -> String {
    let t = if !s.tts_text.is_empty() {
        s.tts_text.as_str()
    } else if !s.subtitle.is_empty() {
        s.subtitle.as_str()
    } else if !s.translation.is_empty() {
        s.translation.as_str()
    } else if !s.original.is_empty() {
        s.original.as_str()
    } else {
        ""
    };
    t.to_string()
}

/// (fill, border, text) colors for a timeline block kind.
fn tl_palette(kind: &str) -> (Color32, Color32, Color32) {
    let dark = theme::is_dark();
    match kind {
        "video" => {
            if dark {
                (
                    Color32::from_rgb(14, 86, 94),
                    Color32::from_rgb(42, 190, 200),
                    Color32::from_rgb(214, 250, 252),
                )
            } else {
                (
                    Color32::from_rgb(227, 238, 255),
                    Color32::from_rgb(118, 162, 255),
                    Color32::from_rgb(20, 68, 170),
                )
            }
        }
        "original" => {
            if dark {
                (
                    Color32::from_rgba_unmultiplied(30, 74, 66, 230),
                    Color32::from_rgb(82, 160, 142),
                    Color32::from_rgb(204, 251, 241),
                )
            } else {
                (
                    Color32::from_rgb(219, 250, 235),
                    Color32::from_rgb(45, 190, 145),
                    Color32::from_rgb(6, 95, 70),
                )
            }
        }
        "subtitle" => {
            if dark {
                (
                    Color32::from_rgba_unmultiplied(94, 64, 20, 235),
                    Color32::from_rgb(226, 162, 60),
                    Color32::from_rgb(254, 243, 199),
                )
            } else {
                (
                    Color32::from_rgb(255, 236, 204),
                    Color32::from_rgb(245, 159, 46),
                    Color32::from_rgb(138, 66, 8),
                )
            }
        }
        "dubbing" => {
            if dark {
                (
                    Color32::from_rgba_unmultiplied(36, 72, 136, 235),
                    Color32::from_rgb(125, 183, 255),
                    Color32::from_rgb(219, 234, 254),
                )
            } else {
                (
                    Color32::from_rgb(236, 228, 255),
                    Color32::from_rgb(160, 130, 250),
                    Color32::from_rgb(73, 27, 150),
                )
            }
        }
        "dubbing_missing" => {
            if dark {
                (
                    Color32::from_rgba_unmultiplied(46, 50, 62, 220),
                    Color32::from_rgb(88, 96, 116),
                    Color32::from_rgb(170, 178, 196),
                )
            } else {
                (
                    Color32::from_rgb(242, 244, 248),
                    Color32::from_rgb(196, 203, 214),
                    Color32::from_rgb(95, 104, 120),
                )
            }
        }
        "music" => {
            if dark {
                (
                    Color32::from_rgba_unmultiplied(40, 62, 132, 235),
                    Color32::from_rgb(96, 150, 250),
                    Color32::from_rgb(219, 234, 254),
                )
            } else {
                (
                    Color32::from_rgb(214, 250, 244),
                    Color32::from_rgb(45, 200, 181),
                    Color32::from_rgb(12, 94, 84),
                )
            }
        }
        "overlay" => {
            if dark {
                (
                    Color32::from_rgba_unmultiplied(52, 66, 110, 230),
                    Color32::from_rgb(124, 170, 250),
                    Color32::from_rgb(224, 236, 255),
                )
            } else {
                (
                    Color32::from_rgb(252, 231, 243),
                    Color32::from_rgb(240, 110, 180),
                    Color32::from_rgb(154, 22, 77),
                )
            }
        }
        "text" => {
            if dark {
                (
                    Color32::from_rgba_unmultiplied(78, 62, 28, 230),
                    Color32::from_rgb(203, 175, 110),
                    Color32::from_rgb(254, 243, 199),
                )
            } else {
                (
                    Color32::from_rgb(255, 244, 200),
                    Color32::from_rgb(230, 172, 20),
                    Color32::from_rgb(112, 63, 8),
                )
            }
        }
        "image" => {
            if dark {
                (
                    Color32::from_rgba_unmultiplied(28, 74, 84, 230),
                    Color32::from_rgb(108, 176, 196),
                    Color32::from_rgb(207, 250, 254),
                )
            } else {
                (
                    Color32::from_rgb(222, 242, 254),
                    Color32::from_rgb(70, 181, 230),
                    Color32::from_rgb(12, 74, 110),
                )
            }
        }
        _ => {
            if dark {
                (
                    Color32::from_rgb(44, 48, 58),
                    Color32::from_rgb(90, 98, 116),
                    theme::text(),
                )
            } else {
                (
                    theme::panel2(),
                    theme::line_strong(),
                    theme::text(),
                )
            }
        }
    }
}

fn paint_block(
    painter: &egui::Painter,
    rect: Rect,
    label: Option<&str>,
    kind: &str,
    selected: bool,
) {
    if rect.width() < 1.0 || rect.height() < 1.0 {
        return;
    }
    let (fill, border, fg) = tl_palette(kind);
    let r = rect.shrink2(Vec2::new(0.0, 3.0));
    painter.rect_filled(r, CornerRadius::ZERO, fill);
    painter.rect_stroke(
        r,
        CornerRadius::ZERO,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if selected {
        painter.rect_stroke(
            r,
            CornerRadius::ZERO,
            Stroke::new(2.0, theme::accent()),
            StrokeKind::Inside,
        );
    }
    // Block text: skip when there is no usable width (< 30px), truncate with an ellipsis
    // measured from the galley, and always clip to the block's own rect.
    if let Some(text) = label {
        let text_w = r.width() - 10.0;
        if !text.is_empty() && text_w >= 30.0 {
            let font = theme::font_medium(12.0);
            let shown = elide_painter(painter, text, &font, text_w);
            if !shown.is_empty() {
                let galley = painter.layout_no_wrap(shown, font, fg);
                let clip = r.intersect(painter.clip_rect());
                if clip.width() > 1.0 && clip.height() > 2.0 {
                    let pos = Pos2::new(
                        (r.left() + 5.0).max(clip.left()),
                        r.center().y - galley.size().y / 2.0,
                    );
                    painter.with_clip_rect(clip).galley(pos, galley, fg);
                }
            }
        }
    }
}

/// Video timeline block with a tiled thumbnail filmstrip preview.
fn paint_video_block(
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    selected: bool,
    tex: Option<&TextureHandle>,
) {
    if rect.width() < 1.0 || rect.height() < 1.0 {
        return;
    }
    let Some(tex) = tex else {
        paint_block(painter, rect, Some(label), "video", selected);
        return;
    };
    let (fill, border, _) = tl_palette("video");
    let r = rect.shrink2(Vec2::new(0.0, 3.0));
    painter.rect_filled(r, CornerRadius::ZERO, fill);
    let clip = r.intersect(painter.clip_rect());
    if clip.width() > 1.0 && clip.height() > 1.0 {
        let p = painter.with_clip_rect(clip);
        let sz = tex.resolution_vec2();
        let aspect = if sz.y > 0.0 {
            (sz.x / sz.y).clamp(0.6, 2.4)
        } else {
            16.0 / 9.0
        };
        let tile_w = (r.height() * aspect).max(38.0);
        let mut x = r.left();
        while x < r.right() - 0.5 {
            let tr = Rect::from_min_max(
                Pos2::new(x, r.top()),
                Pos2::new((x + tile_w).min(r.right()), r.bottom()),
            );
            sh::paint_tex_cover(&p, tex, tr);
            x += tile_w;
        }
    }
    // Readable filename pill over the filmstrip.
    if !label.is_empty() && r.width() >= 48.0 {
        let font = theme::font_medium(11.5);
        let shown = elide_painter(painter, label, &font, (r.width() - 18.0).max(0.0));
        if !shown.is_empty() {
            let g = painter.layout_no_wrap(shown, font, Color32::WHITE);
            let pill_w = (g.size().x + 10.0).min(r.width() - 8.0);
            let pill_h = (g.size().y + 4.0).min(r.height() - 4.0);
            let pill = Rect::from_min_size(
                Pos2::new(r.left() + 4.0, r.center().y - pill_h / 2.0),
                Vec2::new(pill_w, pill_h),
            );
            painter.rect_filled(pill, CornerRadius::ZERO, Color32::from_black_alpha(140));
            let clip = r.intersect(painter.clip_rect());
            painter.with_clip_rect(clip).galley(
                Pos2::new(pill.left() + 5.0, pill.center().y - g.size().y / 2.0),
                g,
                Color32::WHITE,
            );
        }
    }
    painter.rect_stroke(
        r,
        CornerRadius::ZERO,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if selected {
        painter.rect_stroke(
            r,
            CornerRadius::ZERO,
            Stroke::new(2.0, theme::accent()),
            StrokeKind::Inside,
        );
    }
}

fn paint_waveform(painter: &egui::Painter, rect: Rect, color: Color32, wave: &[f64], seed: f32) {
    let r = rect.shrink2(Vec2::new(2.0, 0.0));
    if r.width() < 2.0 || r.height() < 2.0 {
        return;
    }
    let mid = r.center().y;
    let half = (r.height() / 2.0 - 3.0).max(1.0);
    let n = wave.len();
    let bars = (r.width() / 3.0).floor() as usize;
    for i in 0..bars {
        let x = r.left() + i as f32 * 3.0 + 1.0;
        let amp = if n > 0 {
            let fi = i as f64 * n as f64 / bars.max(1) as f64;
            let idx = (fi as usize).min(n - 1);
            wave[idx].clamp(0.0, 1.0) as f32
        } else {
            let t = (i as f32 * 0.37 + seed).sin() * 0.5 + 0.5;
            (0.25 + 0.55 * t * (i as f32 * 0.13 + seed).cos().abs()).clamp(0.0, 1.0)
        };
        let h = (amp * half).max(1.5);
        let alpha = (color.a() as f32 * 0.72) as u8;
        let c = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x, mid - h), Pos2::new(x + 1.6, mid + h)),
            1,
            c,
        );
    }
}

fn elide_painter(painter: &egui::Painter, text: &str, font: &egui::FontId, max_w: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    let full = painter
        .layout_no_wrap(text.to_owned(), font.clone(), theme::text())
        .size()
        .x;
    if full <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for cut in (0..chars.len()).rev() {
        let cand: String = chars.iter().take(cut).collect::<String>() + "…";
        let cw = painter
            .layout_no_wrap(cand.clone(), font.clone(), theme::text())
            .size()
            .x;
        if cw <= max_w || cut == 0 {
            return cand;
        }
    }
    "…".to_owned()
}

/// Deterministic child UI placed at an explicit rect (never moves parent cursor).
fn region_ui(ui: &mut Ui, rect: Rect, id: &str, layout: Layout) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(layout),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

fn nice_time_step(raw: f64) -> f64 {
    let raw = raw.max(0.05);
    let pow = 10f64.powf(raw.log10().floor());
    let n = raw / pow;
    let m = if n <= 1.0 {
        1.0
    } else if n <= 2.0 {
        2.0
    } else if n <= 5.0 {
        5.0
    } else {
        10.0
    };
    m * pow
}

// ---------------------------------------------------------------------------
// Preview layer geometry (video coordinates <-> screen coordinates)
// ---------------------------------------------------------------------------
fn video_to_screen(pos: Pos2, canvas: Rect, scale: f32) -> Pos2 {
    Pos2::new(canvas.left() + pos.x * scale, canvas.top() + pos.y * scale)
}

fn screen_to_video(pos: Pos2, canvas: Rect, scale: f32) -> Pos2 {
    let s = scale.max(0.0001);
    Pos2::new((pos.x - canvas.left()) / s, (pos.y - canvas.top()) / s)
}

fn rotate_local(x: f64, y: f64, deg: f64) -> (f64, f64) {
    let (sin, cos) = deg.to_radians().sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

fn layer_center_video(l: &Layer) -> (f64, f64) {
    (l.x + l.width * 0.5, l.y + l.height * 0.5)
}

/// Half of the visual (scale-applied) layer size, in video pixels.
fn layer_visual_half(l: &Layer) -> (f64, f64) {
    let s = l.scale.abs().max(0.0001);
    (l.width.abs() * s * 0.5, l.height.abs() * s * 0.5)
}

/// Local offset from the layer center (scaled video pixels) -> video coordinates.
fn layer_local_to_video(l: &Layer, lx: f64, ly: f64) -> (f64, f64) {
    let (cx, cy) = layer_center_video(l);
    let (rx, ry) = rotate_local(lx, ly, l.rotation);
    (cx + rx, cy + ry)
}

fn layer_quad_screen(l: &Layer, canvas: Rect, scale: f32) -> [Pos2; 4] {
    let (hw, hh) = layer_visual_half(l);
    let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
    std::array::from_fn(|i| {
        let (vx, vy) = layer_local_to_video(l, corners[i].0, corners[i].1);
        video_to_screen(Pos2::new(vx as f32, vy as f32), canvas, scale)
    })
}

fn layer_handle_points_screen(l: &Layer, canvas: Rect, scale: f32) -> [Pos2; 8] {
    let (hw, hh) = layer_visual_half(l);
    std::array::from_fn(|i| {
        let (sx, sy) = DragHandle::ALL[i].local_signs();
        let (vx, vy) = layer_local_to_video(l, sx * hw, sy * hh);
        video_to_screen(Pos2::new(vx as f32, vy as f32), canvas, scale)
    })
}

fn layer_aabb_screen(quad: &[Pos2; 4]) -> Rect {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in quad {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    Rect::from_min_max(Pos2::new(min_x, min_y), Pos2::new(max_x, max_y))
}

fn point_in_quad(p: Pos2, quad: &[Pos2; 4]) -> bool {
    let mut pos = false;
    let mut neg = false;
    for i in 0..4 {
        let a = quad[i];
        let b = quad[(i + 1) % 4];
        let cr = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if cr > 0.01 {
            pos = true;
        } else if cr < -0.01 {
            neg = true;
        }
    }
    !(pos && neg)
}

/// Visual (rotated + scaled) AABB of a layer in video coordinates, shifted by (dx, dy).
fn layer_aabb_video(l: &Layer, dx: f64, dy: f64) -> (f64, f64, f64, f64) {
    let (cx, cy) = layer_center_video(l);
    let (cx, cy) = (cx + dx, cy + dy);
    let (hw, hh) = layer_visual_half(l);
    let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (ox, oy) in corners {
        let (rx, ry) = rotate_local(ox, oy, l.rotation);
        let (x, y) = (cx + rx, cy + ry);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    (min_x, max_x, min_y, max_y)
}

/// Clamp a move delta so the layer's visual AABB stays inside the video frame.
fn clamp_move_delta(l: &Layer, dx: f64, dy: f64, cw: f64, ch: f64) -> (f64, f64) {
    let (min_x, max_x, min_y, max_y) = layer_aabb_video(l, 0.0, 0.0);
    let (mut lo_x, mut hi_x) = (-min_x, cw - max_x);
    if lo_x > hi_x {
        let mid = (lo_x + hi_x) * 0.5;
        lo_x = mid;
        hi_x = mid;
    }
    let (mut lo_y, mut hi_y) = (-min_y, ch - max_y);
    if lo_y > hi_y {
        let mid = (lo_y + hi_y) * 0.5;
        lo_y = mid;
        hi_y = mid;
    }
    (dx.clamp(lo_x, hi_x), dy.clamp(lo_y, hi_y))
}

/// Snap a move delta to the frame's edges/center lines (within `tol` video px).
/// Returns (snapped dx, snapped dy, vertical guide x, horizontal guide y).
fn snap_move_delta(
    l: &Layer,
    dx0: f64,
    dy0: f64,
    cw: f64,
    ch: f64,
    tol: f64,
) -> (f64, f64, Option<f64>, Option<f64>) {
    let (min_x, max_x, min_y, max_y) = layer_aabb_video(l, 0.0, 0.0);
    let xs = [min_x + dx0, (min_x + max_x) * 0.5 + dx0, max_x + dx0];
    let ys = [min_y + dy0, (min_y + max_y) * 0.5 + dy0, max_y + dy0];
    let targets_x = [0.0, cw * 0.5, cw];
    let targets_y = [0.0, ch * 0.5, ch];
    let mut best_x: Option<(f64, f64, f64)> = None; // (abs diff, adjust, guide line)
    for &t in &targets_x {
        for &v in &xs {
            let d = t - v;
            if d.abs() <= tol && best_x.map(|b| d.abs() < b.0).unwrap_or(true) {
                best_x = Some((d.abs(), d, t));
            }
        }
    }
    let mut best_y: Option<(f64, f64, f64)> = None;
    for &t in &targets_y {
        for &v in &ys {
            let d = t - v;
            if d.abs() <= tol && best_y.map(|b| d.abs() < b.0).unwrap_or(true) {
                best_y = Some((d.abs(), d, t));
            }
        }
    }
    match (best_x, best_y) {
        (Some(bx), Some(by)) => (dx0 + bx.1, dy0 + by.1, Some(bx.2), Some(by.2)),
        (Some(bx), None) => (dx0 + bx.1, dy0, Some(bx.2), None),
        (None, Some(by)) => (dx0, dy0 + by.1, None, Some(by.2)),
        (None, None) => (dx0, dy0, None, None),
    }
}

/// Layers actually drawn in the preview at time `t`, bottom -> top (indices into `p.layers`).
/// Mirrors `design_preview`: skips video/overlay layers and only keeps the top-most active
/// subtitle layer when subtitle text is present.
fn preview_visible_layers(p: &Project, t: f64, show_original: bool) -> Vec<usize> {
    let sub_text = preview_subtitle_text(p, t, show_original);
    let last_sub_idx = p
        .layers
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == "subtitle" && active_layer(p, l, t))
        .map(|(i, _)| i)
        .last();
    let mut out = Vec::new();
    for (i, l) in p.layers.iter().enumerate() {
        if l.kind == "video" || l.kind == "overlay" {
            continue;
        }
        if l.kind == "subtitle" {
            if Some(i) == last_sub_idx && !sub_text.is_empty() {
                out.push(i);
            }
            continue;
        }
        if active_layer(p, l, t) {
            out.push(i);
        }
    }
    out
}

/// Apply one frame of a layer move/resize gesture to `l`.
#[allow(clippy::too_many_arguments)]
fn apply_layer_drag(
    drag: &mut LayerDrag,
    l: &mut Layer,
    cur_video: Pos2,
    cw: f64,
    ch: f64,
    view_scale: f32,
    shift: bool,
    guide_v: &mut Option<f32>,
    guide_h: &mut Option<f32>,
) {
    let orig = &drag.orig;
    *guide_v = None;
    *guide_h = None;
    if drag.handle.is_none() {
        // ---- move: pointer delta in video coordinates, snap, clamp inside the frame ----
        let dx0 = cur_video.x as f64 - drag.press_video.x as f64;
        let dy0 = cur_video.y as f64 - drag.press_video.y as f64;
        let tol = (7.0 / view_scale.max(0.01)) as f64;
        let (dx_s, dy_s, gx, gy) = snap_move_delta(orig, dx0, dy0, cw, ch, tol);
        let (dx, dy) = clamp_move_delta(orig, dx_s, dy_s, cw, ch);
        if let Some(g) = gx {
            if (dx - dx_s).abs() < 1e-3 {
                *guide_v = Some(g as f32);
            }
        }
        if let Some(g) = gy {
            if (dy - dy_s).abs() < 1e-3 {
                *guide_h = Some(g as f32);
            }
        }
        l.x = orig.x + dx;
        l.y = orig.y + dy;
    } else if let Some(handle) = drag.handle {
        // ---- resize from a handle ----
        let (sx, sy) = handle.local_signs();
        let lscale = orig.scale.abs().max(0.0001);
        let w_vis = (orig.width.abs() * lscale).max(0.01);
        let h_vis = (orig.height.abs() * lscale).max(0.01);
        let (sin, cos) = orig.rotation.to_radians().sin_cos();
        let dvx = cur_video.x as f64 - drag.press_video.x as f64;
        let dvy = cur_video.y as f64 - drag.press_video.y as f64;
        // Pointer delta in the layer's local (rotated) axes.
        let ldx = dvx * cos + dvy * sin;
        let ldy = -dvx * sin + dvy * cos;
        let mut w_new = if sx != 0.0 { w_vis + sx * ldx } else { w_vis };
        let mut h_new = if sy != 0.0 { h_vis + sy * ldy } else { h_vis };
        const MIN_VIS: f64 = 16.0;
        if shift {
            // Keep aspect ratio (corner handles use the dominant axis; edge handles scale both).
            let f_min = (MIN_VIS / w_vis).max(MIN_VIS / h_vis);
            let f = match (sx != 0.0, sy != 0.0) {
                (true, true) => {
                    let fx = w_new / w_vis;
                    let fy = h_new / h_vis;
                    if (fx - 1.0).abs() >= (fy - 1.0).abs() {
                        fx
                    } else {
                        fy
                    }
                }
                (true, false) => w_new / w_vis,
                (false, true) => h_new / h_vis,
                _ => 1.0,
            }
            .max(f_min);
            w_new = w_vis * f;
            h_new = h_vis * f;
        } else {
            w_new = w_new.max(MIN_VIS);
            h_new = h_new.max(MIN_VIS);
        }
        // Unrotated: limit the moving edges so they cannot cross the video frame borders.
        let (ocx, ocy) = layer_center_video(orig);
        if orig.rotation.abs() < 1e-6 {
            if sx > 0.0 {
                let left_anchor = ocx - w_vis * 0.5;
                w_new = w_new.min((cw - left_anchor).max(MIN_VIS.min(w_vis)));
            } else if sx < 0.0 {
                let right_anchor = ocx + w_vis * 0.5;
                w_new = w_new.min(right_anchor.max(MIN_VIS.min(w_vis)));
            }
            if sy > 0.0 {
                let top_anchor = ocy - h_vis * 0.5;
                h_new = h_new.min((ch - top_anchor).max(MIN_VIS.min(h_vis)));
            } else if sy < 0.0 {
                let bottom_anchor = ocy + h_vis * 0.5;
                h_new = h_new.min(bottom_anchor.max(MIN_VIS.min(h_vis)));
            }
        }
        // The opposite edge/corner stays anchored in video space.
        let (anchor_wx, anchor_wy) =
            layer_local_to_video(orig, -sx * w_vis * 0.5, -sy * h_vis * 0.5);
        let (arx, ary) = rotate_local(-sx * w_new * 0.5, -sy * h_new * 0.5, orig.rotation);
        let new_cx = anchor_wx - arx;
        let new_cy = anchor_wy - ary;
        let new_w = (w_new / lscale).max(0.01);
        let new_h = (h_new / lscale).max(0.01);
        l.width = new_w;
        l.height = new_h;
        l.x = new_cx - new_w * 0.5;
        l.y = new_cy - new_h * 0.5;
        // Keep the resized layer inside the frame (mostly relevant for rotated layers).
        let (fx, fy) = clamp_move_delta(l, 0.0, 0.0, cw, ch);
        l.x += fx;
        l.y += fy;
    }
    drag.changed = (l.x - drag.orig.x).abs() > 1e-6
        || (l.y - drag.orig.y).abs() > 1e-6
        || (l.width - drag.orig.width).abs() > 1e-6
        || (l.height - drag.orig.height).abs() > 1e-6;
}

impl App {
    pub(super) fn studio_shell(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project) {
        // Tab::Export không còn là một cột: mở hộp thoại xuất video.
        if self.tab == Tab::Export {
            self.show_export = true;
            self.tab = Tab::Subtitle;
        }
        self.studio_shortcuts(ctx, p);
        let full = ui.available_rect_before_wrap();
        if full.width() < 10.0 || full.height() < 10.0 {
            return;
        }
        ui.painter().rect_filled(full, 0, theme::bg());

        const HEADER_H: f32 = 48.0;
        egui::Panel::top("studio_header")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(HEADER_H.min(full.height()))
            .frame(
                Frame::new()
                    .fill(theme::panel())
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                self.header_shell(ui, ctx, p, rect);
            });

        let full = ui.available_rect_before_wrap();
        if full.height() < 10.0 || full.width() < 10.0 {
            self.jobs_modal(ctx, p);
            self.feature_menu_shell(ctx, p);
            return;
        }
        ui.painter().rect_filled(full, 0, theme::bg());

        // ---- vertical partition: body / timeline (180..480, default 260) ----
        let min_body = 140.0_f32;
        let max_tl = (full.height() - min_body).max(80.0);
        let tl_h = self.timeline_h.clamp(200.0, 480.0).min(max_tl);
        let timeline = Rect::from_min_max(
            Pos2::new(full.left(), full.bottom() - tl_h),
            full.right_bottom(),
        );
        let body = Rect::from_min_max(
            full.min,
            Pos2::new(full.right(), timeline.top()),
        );

        // ---- horizontal partition: left (300..460) / preview / right (300..460) ----
        let mut left_w = self.left_w.clamp(340.0, 480.0);
        let mut right_w = self.right_w.clamp(280.0, 440.0);
        let min_center = 240.0_f32;
        if left_w + right_w + min_center > body.width() {
            let extra = left_w + right_w - body.width() + min_center;
            let l_room = (left_w - 170.0).max(0.0);
            let r_room = (right_w - 170.0).max(0.0);
            if l_room + r_room > 0.0 {
                let cut_l = (extra * l_room / (l_room + r_room)).min(l_room);
                left_w -= cut_l;
                right_w = (right_w - (extra - cut_l)).max(170.0);
            }
        }
        let left_w = left_w.max(120.0).min((body.width() - 100.0).max(80.0));
        let right_w = right_w
            .max(120.0)
            .min((body.width() - left_w - 80.0).max(60.0));
        let left = Rect::from_min_size(body.min, Vec2::new(left_w, body.height()));
        let right = Rect::from_min_max(
            Pos2::new(body.right() - right_w, body.top()),
            body.right_bottom(),
        );
        let center = Rect::from_min_max(
            Pos2::new(left.right(), body.top()),
            Pos2::new(right.left(), body.bottom()),
        );

        // Các khung cách nhau bằng khe hở thay vì viền.
        self.timeline_shell(ui, ctx, p, timeline.shrink(2.0));
        self.left_shell(ui, ctx, p, left.shrink(2.0));
        self.right_shell(ui, ctx, p, right.shrink(2.0));
        self.stage_shell(ui, ctx, p, center.shrink(2.0));

        // ---- resize handles (registered last so they win pointer hits on borders) ----
        let lh = Rect::from_min_max(
            Pos2::new(left.right() - 3.0, body.top()),
            Pos2::new(left.right() + 3.0, body.bottom()),
        );
        let lresp = ui.interact(lh, Id::new("studio_resize_left"), Sense::drag());
        if lresp.hovered() || lresp.dragged() {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if lresp.dragged() || lresp.drag_started() {
            if let Some(pos) = lresp.interact_pointer_pos() {
                self.left_w = (pos.x - full.left()).clamp(340.0, 480.0);
            }
        }
        let rh = Rect::from_min_max(
            Pos2::new(right.left() - 3.0, body.top()),
            Pos2::new(right.left() + 3.0, body.bottom()),
        );
        let rresp = ui.interact(rh, Id::new("studio_resize_right"), Sense::drag());
        if rresp.hovered() || rresp.dragged() {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if rresp.dragged() || rresp.drag_started() {
            if let Some(pos) = rresp.interact_pointer_pos() {
                self.right_w = (full.right() - pos.x).clamp(280.0, 440.0);
            }
        }
        let th = Rect::from_min_max(
            Pos2::new(full.left(), timeline.top() - 3.0),
            Pos2::new(full.right(), timeline.top() + 3.0),
        );
        let tresp = ui.interact(th, Id::new("studio_resize_timeline"), Sense::drag());
        if tresp.hovered() || tresp.dragged() {
            ctx.set_cursor_icon(CursorIcon::ResizeVertical);
        }
        if tresp.dragged() || tresp.drag_started() {
            if let Some(pos) = tresp.interact_pointer_pos() {
                self.timeline_h = (full.bottom() - pos.y).clamp(200.0, 480.0);
            }
        }

        self.export_modal(ctx, p);
        self.export_progress_modal(ctx, p);
        self.video_ctx_menu(ctx, p);
        self.jobs_modal(ctx, p);
        self.feature_menu_shell(ctx, p);
    }

    /// Phím tắt: Space phát/dừng, S cắt, Delete xóa, Ctrl/⌘ + S, Z, Shift+Z, D.
    fn studio_shortcuts(&mut self, ctx: &Context, p: &mut Project) {
        if ctx.text_edit_focused()
            || self.header_rename
            || self.show_settings
            || self.show_versions
            || self.show_presets
            || self.show_jobs
            || self.show_export
            || self.show_export_progress
            || self.video_ctx.is_some()
            || self.show_auto_modal
            || self.show_login_modal
            || self.show_plans_modal
        {
            return;
        }
        use egui::{Key, Modifiers};
        let key = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        // Tổ hợp có Shift phải được kiểm tra trước.
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y) {
            self.redo_step(p);
        }
        if key(Modifiers::COMMAND, Key::Z) {
            self.undo_step(p);
        }
        if key(Modifiers::COMMAND, Key::S) && self.save_current(p, true) {
            self.toast("Đã lưu dự án");
        }
        if key(Modifiers::COMMAND, Key::D) && self.tl_has_sel(p) {
            self.tl_duplicate(p);
        }
        if key(Modifiers::NONE, Key::Space) {
            self.toggle_play(p);
        }
        if key(Modifiers::NONE, Key::S) && self.can_cut(p) {
            self.tl_cut(p);
        }
        if (key(Modifiers::NONE, Key::Delete) || key(Modifiers::NONE, Key::Backspace))
            && self.tl_has_sel(p)
        {
            self.tl_delete(p);
        }
    }

    fn undo_step(&mut self, p: &mut Project) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(p.clone());
            *p = prev;
            self.skip_history = true;
            self.after_video_edit(p);
        }
    }

    fn redo_step(&mut self, p: &mut Project) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(p.clone());
            *p = next;
            self.skip_history = true;
            self.after_video_edit(p);
        }
    }

    fn toggle_play(&mut self, p: &Project) {
        let dur = p.timeline_duration();
        if dur <= 0.0 {
            return;
        }
        if !self.playing && self.playhead >= dur - 0.02 {
            self.playhead = 0.0;
        }
        self.playing = !self.playing;
        self.last_tick = Instant::now();
    }

    fn export_modal(&mut self, ctx: &Context, p: &mut Project) {
        // Tạm ẩn khi cửa sổ Cài đặt đang mở để không che nhau.
        if !self.show_export || self.show_settings {
            return;
        }
        let max_h = (ctx.content_rect().height() - 235.0).max(160.0);
        let mut open_tools = false;
        let mut enqueue_clicked = false;
        let (open, _) = sh::modal_shell(ctx, "export_modal", "Xuất video", Ic::Download, 600.0, |ui| {
            ScrollArea::vertical()
                .id_salt("export_modal_scroll")
                .max_height(max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| self.tab_export(ui, ctx, p));
            ui.add_space(8.0);
            let (line_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line_rect, 0, theme::line());
            ui.add_space(8.0);
            let dir_text = if self.settings.export_dir.is_empty() {
                "(mặc định trong Cài đặt)".to_string()
            } else {
                self.settings.export_dir.clone()
            };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Thư mục lưu: {}", dir_text))
                        .size(12.0)
                        .color(theme::muted()),
                );
                if ui.small_button("Đổi...").clicked() {
                    open_tools = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icons::btn_small_w(
                        ui,
                        Some(Ic::Download),
                        "Xuất video",
                        Btn::Primary,
                        150.0,
                    ) {
                        enqueue_clicked = true;
                    }
                });
            });
        });
        if !open {
            self.show_export = false;
        }
        if open_tools {
            self.open_settings(Some(SettingsTab::Tools));
        }
        if enqueue_clicked {
            if p.media.is_none() {
                self.toast_err("Hãy nhập media trước khi xuất video.");
            } else {
                let payload = json!({ "options": self.export.clone() });
                if let Some(id) = self.enqueue_for(p, "export", payload) {
                    self.export_job_id = Some(id);
                    self.show_export = false;
                    self.show_export_progress = true;
                }
            }
        }
    }

    fn export_progress_modal(&mut self, ctx: &Context, p: &mut Project) {
        if !self.show_export_progress || self.show_settings {
            return;
        }
        let Some(job_id) = self.export_job_id.clone() else {
            self.show_export_progress = false;
            return;
        };
        let job = self
            .jobs
            .iter()
            .find(|j| j.id == job_id)
            .cloned()
            .or_else(|| self.db.get_job(&job_id).ok().flatten());
        let Some(job) = job else {
            self.show_export_progress = false;
            self.export_job_id = None;
            return;
        };
        let active = job.status == "queued" || job.status == "processing";
        if active {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let completed = job.status == "completed";
        let result_path = if completed {
            super::job_result_path(&job).map(|raw| {
                if std::path::Path::new(&raw).is_absolute() {
                    raw
                } else {
                    self.db
                        .asset(&raw)
                        .map(|pb| pb.to_string_lossy().to_string())
                        .unwrap_or(raw)
                }
            })
        } else {
            None
        };
        let title = match job.status.as_str() {
            "completed" => "Xuất video hoàn tất",
            "failed" => "Xuất video thất bại",
            "cancelled" => "Đã hủy xuất video",
            _ => "Đang xuất video",
        };
        let mut reveal_path: Option<String> = None;
        let mut copy_path = false;
        let mut cancel_clicked = false;
        let mut retry_clicked = false;
        let mut close_clicked = false;
        let mut open_config = false;
        let (open, _) = sh::modal_shell(
            ctx,
            "export_progress_modal",
            title,
            Ic::Download,
            560.0,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(super::status_label(&job.status))
                            .font(theme::font_semibold(15.0))
                            .color(super::status_color(&job.status)),
                    );
                    ui.label(
                        RichText::new(format!("{:.0}%", job.progress.clamp(0.0, 100.0)))
                            .size(13.0)
                            .color(theme::muted()),
                    );
                });
                ui.add_space(8.0);
                progress_bar(
                    ui,
                    (job.progress.clamp(0.0, 100.0) as f32 / 100.0).clamp(0.0, 1.0),
                    super::status_color(&job.status),
                );
                ui.add_space(6.0);
                if !job.step.is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&job.step).size(12.5).color(theme::text()),
                        )
                        .wrap(),
                    );
                }
                if !job.error.is_empty() {
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(RichText::new(&job.error).size(12.5).color(theme::err()))
                            .wrap(),
                    );
                }
                if let Some(path) = &result_path {
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(RichText::new(path).size(12.5).color(theme::ok()))
                            .wrap(),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if icons::btn_small(
                            ui,
                            Some(Ic::FolderOpen),
                            "Mở trong thư mục",
                            Btn::Primary,
                        ) {
                            reveal_path = Some(path.clone());
                        }
                        if icons::btn_small(
                            ui,
                            Some(Ic::Copy),
                            "Sao chép đường dẫn",
                            Btn::Secondary,
                        ) {
                            copy_path = true;
                        }
                    });
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if active
                        && icons::btn_small(ui, Some(Ic::X), "Hủy xuất", Btn::Secondary)
                    {
                        cancel_clicked = true;
                    }
                    if (job.status == "failed" || job.status == "cancelled")
                        && icons::btn_small(ui, Some(Ic::RotateCcw), "Thử lại", Btn::Primary)
                    {
                        retry_clicked = true;
                    }
                    if completed
                        && icons::btn_small(ui, Some(Ic::Download), "Xuất video khác", Btn::Secondary)
                    {
                        open_config = true;
                    }
                    if icons::btn_small(ui, None, "Đóng", Btn::Secondary) {
                        close_clicked = true;
                    }
                });
            },
        );
        if !open {
            close_clicked = true;
        }
        if let Some(path) = reveal_path {
            Self::reveal_in_explorer(&path);
        }
        if copy_path {
            if let Some(path) = &result_path {
                ctx.copy_text(path.clone());
            }
        }
        if cancel_clicked {
            if let Err(e) = self.db.cancel_job(&job_id) {
                self.toast_err(e);
            }
            self.refresh_jobs_for(&p.id);
        }
        if retry_clicked {
            match self.db.retry_job(&job_id) {
                Ok(new_id) => {
                    self.export_job_id = Some(new_id);
                    self.refresh_jobs_for(&p.id);
                }
                Err(e) => self.toast_err(e),
            }
        }
        if open_config {
            self.show_export_progress = false;
            self.export_job_id = None;
            self.show_export = true;
        }
        if close_clicked {
            self.show_export_progress = false;
            self.export_job_id = None;
        }
    }

    fn header_shell(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project, rect: Rect) {
        ui.painter().rect_filled(rect, 0, theme::panel());
        if rect.width() < 40.0 || rect.height() < 10.0 {
            return;
        }
        // Đăng ký vùng kéo cửa sổ trước để các nút phía trên được ưu tiên.
        let drag_resp = ui.interact(
            rect,
            Id::new("studio_titlebar_drag"),
            Sense::click_and_drag(),
        );
        sh::titlebar_drag_handle(ctx, &drag_resp);

        let mac = sh::is_macos();
        let win_w = if mac { 0.0 } else { 138.0 };
        if mac {
            let lights = Rect::from_min_size(rect.min, Vec2::new(sh::MAC_TITLE_INSET, rect.height()));
            let mut u = region_ui(ui, lights, "hdr_mac_lights", Layout::left_to_right(Align::Center));
            sh::window_controls(&mut u, lights);
        } else {
            let win = Rect::from_min_max(
                Pos2::new(rect.right() - win_w, rect.top()),
                rect.right_bottom(),
            );
            let mut u = region_ui(ui, win, "hdr_win", Layout::left_to_right(Align::Center));
            sh::window_controls(&mut u, win);
        }

        // Trái: quay lại, lưu, lịch sử.
        let left_x = rect.left() + if mac { sh::MAC_TITLE_INSET + 8.0 } else { 8.0 };
        let left = Rect::from_min_size(Pos2::new(left_x, rect.top()), Vec2::new(160.0, rect.height()));
        {
            let mut u = region_ui(ui, left, "hdr_left", Layout::left_to_right(Align::Center));
            u.spacing_mut().item_spacing.x = 4.0;
            if icons::icon_btn(&mut u, Ic::ArrowLeft, 16.0, false, true, "Về danh sách dự án") {
                self.pending_back = true;
            }
            sh::v_divider(&mut u);
            let tip = if mac { "Lưu (⌘S)" } else { "Lưu (Ctrl+S)" };
            if icons::icon_btn(&mut u, Ic::Save, 16.0, false, true, tip) && self.save_current(p, true)
            {
                self.toast("Đã lưu dự án");
            }
            if icons::icon_btn(&mut u, Ic::RotateCcwClock, 16.0, false, true, "Lịch sử phiên bản") {
                self.versions = self.db.list_versions(&p.id).unwrap_or_default();
                self.versions_for = p.id.clone();
                self.show_versions = true;
            }
        }

        // Giữa: tên dự án (bấm đúp để đổi).
        let mid = Rect::from_center_size(rect.center(), Vec2::new(220.0, 26.0));
        {
            let mut u = region_ui(
                ui,
                mid,
                "hdr_title",
                Layout::centered_and_justified(egui::Direction::LeftToRight),
            );
            if self.header_rename {
                let resp = TextEdit::singleline(&mut p.name)
                    .id(Id::new("header_project_name_edit"))
                    .desired_width(220.0)
                    .hint_text("Tên dự án")
                    .show_ctx(&mut u);
                if !resp.has_focus() {
                    resp.request_focus();
                }
                if resp.lost_focus() || u.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.header_rename = false;
                }
            } else {
                let dirty = self.saved_project.as_ref() != Some(&*p);
                let name = if p.name.trim().is_empty() {
                    "Chưa đặt tên"
                } else {
                    p.name.as_str()
                };
                let shown = if dirty {
                    format!("{} •", name)
                } else {
                    name.to_string()
                };
                let resp = u
                    .add(
                        egui::Label::new(
                            RichText::new(shown)
                                .font(theme::font_medium(13.0))
                                .color(theme::text()),
                        )
                        .truncate()
                        .sense(Sense::click()),
                    )
                    .on_hover_text(if dirty {
                        "Chưa lưu · bấm đúp để đổi tên"
                    } else {
                        "Đã lưu · bấm đúp để đổi tên"
                    });
                if resp.double_clicked() {
                    self.header_rename = true;
                }
            }
        }

        // Phải: công cụ và nút Xuất.
        let right = Rect::from_min_max(
            Pos2::new(rect.right() - win_w - 300.0, rect.top()),
            Pos2::new(rect.right() - win_w - 8.0, rect.bottom()),
        );
        {
            let mut u = region_ui(ui, right, "hdr_right", Layout::right_to_left(Align::Center));
            u.spacing_mut().item_spacing.x = 4.0;
            if icons::btn_small_w(&mut u, Some(Ic::Upload), "Xuất", Btn::Primary, 100.0) {
                self.show_export = true;
            }
            sh::v_divider(&mut u);
            if icons::icon_btn(&mut u, Ic::Settings2, 16.0, false, true, "Cài đặt") {
                self.open_settings(None);
            }
            let active_jobs = self
                .jobs
                .iter()
                .filter(|j| j.status == "queued" || j.status == "processing")
                .count();
            if sh::icon_badge_btn(
                &mut u,
                Ic::ListChecks,
                self.show_jobs,
                true,
                "Hàng đợi tác vụ",
                Some(active_jobs),
            ) {
                self.show_jobs = !self.show_jobs;
            }
            if icons::icon_btn(
                &mut u,
                Ic::SlidersHorizontal,
                16.0,
                self.feature_menu,
                true,
                "Tính năng của project",
            ) {
                self.feature_menu = !self.feature_menu;
            }
            let dark = theme::is_dark();
            if icons::icon_btn(
                &mut u,
                if dark { Ic::Sun } else { Ic::Moon },
                16.0,
                false,
                true,
                "Đổi giao diện sáng / tối",
            ) {
                theme::toggle(&self.db.root, ctx);
            }
        }
    }

    fn left_shell(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project, rect: Rect) {
        let mut region = region_ui(ui, rect, "studio_left", Layout::top_down(Align::Min));
        region
            .painter()
            .rect_filled(rect, CornerRadius::same(10), theme::panel());

        // ---- thanh công cụ: biểu tượng trên, nhãn dưới ----
        let mut tabs: Vec<(Tab, Ic, &str)> = Vec::new();
        if p.features.recognition {
            tabs.push((Tab::Recognition, Ic::AudioLines, "Nhận dạng"));
        }
        if p.features.translation {
            tabs.push((Tab::Translation, Ic::Languages, "Dịch"));
        }
        if p.features.subtitle {
            tabs.push((Tab::Subtitle, Ic::Captions, "Phụ đề"));
        }
        if p.features.dubbing {
            tabs.push((Tab::Dubbing, Ic::MicVocal, "Lồng tiếng"));
        }
        tabs.push((Tab::Design, Ic::Type, "Chữ & lớp"));
        if p.features.music {
            tabs.push((Tab::Music, Ic::ListMusic, "Nhạc"));
        }
        if !tabs.iter().any(|t| t.0 == self.tab) {
            self.tab = Tab::Design;
        }
        const BAR_H: f32 = 62.0;
        let cell_w = (rect.width() - 8.0) / tabs.len() as f32;
        for (i, (tab, ic, label)) in tabs.iter().enumerate() {
            let cell = Rect::from_min_size(
                Pos2::new(rect.left() + 4.0 + cell_w * i as f32, rect.top() + 4.0),
                Vec2::new(cell_w, BAR_H - 8.0),
            );
            let resp = region.interact(cell, Id::new(("studio_tool_tab", *label)), Sense::click());
            let active = self.tab == *tab;
            let color = if active {
                theme::accent()
            } else if resp.hovered() {
                theme::text()
            } else {
                theme::muted()
            };
            if active || resp.hovered() {
                let fill = if active { theme::accent_soft() } else { theme::panel2() };
                region
                    .painter()
                    .rect_filled(cell.shrink2(Vec2::new(2.0, 0.0)), CornerRadius::same(8), fill);
            }
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            sh::paint_icon_center(
                &mut region,
                *ic,
                Pos2::new(cell.center().x, cell.top() + 18.0),
                21.0,
                color,
                1.8,
            );
            region.painter().text(
                Pos2::new(cell.center().x, cell.bottom() - 9.0),
                Align2::CENTER_CENTER,
                *label,
                theme::font_medium(11.0),
                color,
            );
            if resp.clicked() {
                self.tab = *tab;
            }
        }
        region.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left(), rect.top() + BAR_H),
                Vec2::new(rect.width(), 1.0),
            ),
            0,
            theme::line(),
        );

        // ---- nút chính ghim ở đáy + tiến trình ----
        let banner = self.progress_banner();
        let primary: Option<(Ic, &str)> = match self.tab {
            Tab::Recognition => Some((
                Ic::AudioLines,
                if p.recognition_engine == "rapidocr" {
                    "Bắt đầu quét OCR"
                } else {
                    "Bắt đầu nhận dạng"
                },
            )),
            Tab::Translation => Some((Ic::Languages, "Dịch toàn bộ")),
            Tab::Subtitle => Some((Ic::Plus, "Thêm câu tại vị trí phát")),
            Tab::Dubbing => Some((Ic::MicVocal, "Tạo lồng tiếng cho câu còn thiếu")),
            _ => None,
        };
        let mut footer_h = 14.0_f32;
        if primary.is_some() {
            footer_h += 42.0;
        }
        if banner.is_some() {
            footer_h += 34.0;
        }
        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 14.0, rect.top() + BAR_H + 10.0),
            Pos2::new(rect.right() - 10.0, rect.bottom() - footer_h - 4.0),
        );
        if content.width() < 40.0 || content.height() < 30.0 {
            return;
        }
        let mut c = region_ui(&mut region, content, "left_content", Layout::top_down(Align::Min));
        if self.tab == Tab::Subtitle {
            // Danh sách phụ đề có vùng cuộn riêng.
            c.set_width((content.width() - 8.0).max(120.0));
            egui::CollapsingHeader::new("Nhập / xuất SRT và công cụ").show(&mut c, |ui| {
                ScrollArea::vertical()
                    .id_salt("subtitle_tools_scroll")
                    .max_height(260.0)
                    .show(ui, |ui| self.subtitle_tools(ui, p));
            });
            let before = self.selected_segment.clone();
            self.segments_panel(&mut c, p);
            if self.selected_segment != before {
                if let Some(id) = self.selected_segment.clone() {
                    self.tl_sel = TlSel::Segment(id);
                }
            }
        } else {
            ScrollArea::vertical()
                .id_salt("studio_left_scroll")
                .auto_shrink([false, false])
                .show(&mut c, |ui| {
                    let w = (ui.available_width() - 8.0).max(120.0);
                    ui.set_width(w);
                    ui.set_max_width(w);
                    match self.tab {
                        Tab::Recognition => self.tab_recognition(ui, ctx, p),
                        Tab::Translation => self.tab_translation(ui, ctx, p),
                        Tab::Dubbing => self.tab_dubbing(ui, ctx, p),
                        Tab::Design => self.right_design_ui(ui, p),
                        Tab::Music => self.tab_music(ui, ctx, p),
                        _ => {}
                    }
                    ui.add_space(18.0);
                });
        }

        let footer_top = rect.bottom() - footer_h;
        region.painter().rect_filled(
            Rect::from_min_max(
                Pos2::new(rect.left() + 12.0, footer_top),
                Pos2::new(rect.right() - 12.0, footer_top + 1.0),
            ),
            0,
            theme::line(),
        );
        let footer = Rect::from_min_max(
            Pos2::new(rect.left() + 14.0, footer_top + 6.0),
            Pos2::new(rect.right() - 14.0, rect.bottom() - 4.0),
        );
        let mut clicked = false;
        {
            let mut f = region_ui(&mut region, footer, "left_footer", Layout::top_down(Align::Min));
            f.set_width(footer.width());
            f.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            if let Some((frac, label)) = &banner {
                f.add(
                    egui::Label::new(
                        RichText::new(label.clone())
                            .font(theme::font_medium(11.5))
                            .color(theme::muted()),
                    )
                    .truncate(),
                );
                progress_bar(&mut f, *frac, theme::accent());
            }
            if let Some((ic, label)) = primary {
                clicked = icons::btn_full(&mut f, Some(ic), label, Btn::Primary, 34.0);
            }
        }
        if !clicked {
            return;
        }
        match self.tab {
            Tab::Recognition => self.start_recognition(ctx, p),
            Tab::Translation => {
                if p.segments.is_empty() {
                    self.toast_err("Chưa có câu phụ đề để dịch.");
                } else {
                    self.enqueue_for(p, "translation", json!({"ids": []}));
                }
            }
            Tab::Subtitle => {
                let id = Self::add_segment_at(p, self.playhead);
                self.selected_segment = Some(id.clone());
                self.tl_sel = TlSel::Segment(id);
            }
            Tab::Dubbing => {
                if p.segments.is_empty() {
                    self.toast_err("Chưa có câu phụ đề để lồng tiếng.");
                } else {
                    self.enqueue_for(p, "dubbing", json!({"ids": []}));
                }
            }
            _ => {}
        }
    }
}

impl App {
    fn right_shell(&mut self, ui: &mut Ui, _ctx: &Context, p: &mut Project, rect: Rect) {
        let mut region = region_ui(ui, rect, "studio_right", Layout::top_down(Align::Min));
        region
            .painter()
            .rect_filled(rect, CornerRadius::same(10), theme::panel());

        // Nội dung bảng phụ thuộc vào mục đang chọn.
        let layer = matches!(self.tl_sel, TlSel::Layer(_));
        let video_clip = matches!(self.tl_sel, TlSel::VideoClip(_));
        let segment = !layer
            && !video_clip
            && (matches!(self.tl_sel, TlSel::Segment(_)) || self.tab == Tab::Subtitle);
        let title = if layer {
            "Thuộc tính lớp"
        } else if video_clip {
            "Clip video"
        } else if segment {
            "Phụ đề & giọng đọc"
        } else {
            "Chi tiết dự án"
        };
        region.painter().text(
            Pos2::new(rect.left() + 12.0, rect.top() + 17.0),
            Align2::LEFT_CENTER,
            title,
            theme::font_semibold(13.0),
            theme::text(),
        );
        region.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left(), rect.top() + 34.0),
                Vec2::new(rect.width(), 1.0),
            ),
            0,
            theme::line(),
        );
        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 12.0, rect.top() + 42.0),
            Pos2::new(rect.right() - 4.0, rect.bottom() - 6.0),
        );
        if content.width() < 40.0 || content.height() < 30.0 {
            return;
        }
        let mut c = region_ui(&mut region, content, "right_content", Layout::top_down(Align::Min));
        ScrollArea::vertical()
            .id_salt("studio_right_scroll")
            .auto_shrink([false, false])
            .show(&mut c, |ui| {
                let w = (ui.available_width() - 8.0).max(120.0);
                ui.set_width(w);
                ui.set_max_width(w);
                if layer {
                    self.design_inspector(ui, p);
                } else if video_clip {
                    self.video_clip_info(ui, p);
                } else if segment {
                    self.segment_editor(ui, p);
                } else {
                    self.project_info(ui, p);
                }
                ui.add_space(12.0);
            });
    }

    /// Bảng thao tác nhanh cho clip video đang chọn trên timeline.
    fn video_clip_info(&mut self, ui: &mut Ui, p: &mut Project) {
        let Some((idx, id, a, b)) = self.selected_video_clip_range(p) else {
            ui.label(
                RichText::new("Chưa chọn clip video. Bấm vào track Video để chọn.")
                    .size(12.0)
                    .color(theme::muted()),
            );
            return;
        };
        let clips = p.effective_video_clips();
        let (src_a, src_b) = (
            clips[idx].source_start,
            clips[idx].source_end,
        );
        ui.label(
            RichText::new(format!("Clip {} / {}", idx + 1, clips.len()))
                .strong()
                .size(14.0),
        );
        ui.label(
            RichText::new(format!(
                "Timeline: {} → {}",
                format_time(a),
                format_time(b)
            ))
            .size(12.0)
            .color(theme::muted()),
        );
        ui.label(
            RichText::new(format!(
                "Nguồn gốc: {} → {}",
                format_time(src_a),
                format_time(src_b)
            ))
            .size(12.0)
            .color(theme::muted()),
        );
        ui.label(
            RichText::new(format!(
                "Dài {:.2}s · Đầu phát {}",
                (b - a).max(0.0),
                format_time(self.playhead)
            ))
            .size(12.0)
            .color(theme::muted()),
        );
        ui.add_space(8.0);
        let at = self.playhead;
        let can_split = at > a + 0.05 && at < b - 0.05;
        let can_left = at > a + 0.05 && at < b - 0.02;
        let can_right = at > a + 0.02 && at < b - 0.05;
        if ui
            .add_enabled(can_split, egui::Button::new("Cắt tại đầu phát (S)"))
            .clicked()
        {
            self.tl_sel = TlSel::VideoClip(id.clone());
            self.tl_cut(p);
        }
        if ui
            .add_enabled(
                can_left,
                egui::Button::new("Xoá từ đầu clip → đầu phát"),
            )
            .clicked()
        {
            self.tl_sel = TlSel::VideoClip(id.clone());
            self.tl_video_delete_before_playhead(p);
        }
        if ui
            .add_enabled(
                can_right,
                egui::Button::new("Xoá từ đầu phát → cuối clip"),
            )
            .clicked()
        {
            self.tl_sel = TlSel::VideoClip(id.clone());
            self.tl_video_delete_after_playhead(p);
        }
        if ui.button("Xoá cả clip này (ripple)").clicked() {
            self.tl_sel = TlSel::VideoClip(id.clone());
            self.delete_selected_video_clip(p);
        }
        if ui.button("Nhân bản clip").clicked() {
            self.tl_sel = TlSel::VideoClip(id.clone());
            self.tl_duplicate(p);
        }
        ui.add_space(8.0);
        super::note(
            ui,
            "Bấm phải clip trên track Video để mở menu nhanh. Phím S: cắt tại đầu phát · Delete/Backspace: xoá clip đang chọn · Ctrl+D: nhân bản · Ctrl+Z: hoàn tác.",
            theme::muted(),
            12.0,
        );
    }

    fn project_info(&mut self, ui: &mut Ui, p: &mut Project) {
        let row = |ui: &mut Ui, label: &str, value: String| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(12.0).color(theme::muted()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(value).size(12.0).color(theme::text()))
                            .truncate(),
                    );
                });
            });
        };
        match &p.media {
            Some(m) => {
                row(ui, "Tệp", m.name.clone());
                row(
                    ui,
                    "Thời lượng timeline",
                    format_time(p.timeline_duration()),
                );
                row(ui, "Media gốc", format_time(m.duration));
                row(ui, "Video gốc", format!("{}×{}", m.width as i64, m.height as i64));
                let clips = p.effective_video_clips();
                let edl = if p.video_is_full_source() {
                    "Nguyên bản".to_string()
                } else {
                    format!("Đã cắt · {} clip", clips.len())
                };
                row(ui, "Clip video", edl);
            }
            None => row(ui, "Media", "Chưa nhập".to_string()),
        }
        let translated = p.segments.iter().filter(|s| !s.translation.is_empty()).count();
        let voiced = p
            .segments
            .iter()
            .filter(|s| !s.audio.is_empty() && s.audio_fingerprint == tts_fingerprint(s))
            .count();
        row(ui, "Câu phụ đề", p.segments.len().to_string());
        row(ui, "Đã dịch", translated.to_string());
        row(ui, "Đã lồng tiếng", voiced.to_string());
        row(ui, "Khung xuất", format!("{}×{}", p.canvas.width as i64, p.canvas.height as i64));

        ui.add_space(8.0);
        ui.label(RichText::new("Tỉ lệ khung hình").size(12.0).color(theme::muted()));
        ui.horizontal(|ui| {
            for (label, w, h) in [
                ("16:9", 1920.0, 1080.0),
                ("9:16", 1080.0, 1920.0),
                ("1:1", 1080.0, 1080.0),
            ] {
                let active = p.canvas.width == w && p.canvas.height == h;
                let kind = if active { Btn::Primary } else { Btn::Secondary };
                if icons::btn_small_w(ui, None, label, kind, 58.0) {
                    p.canvas.width = w;
                    p.canvas.height = h;
                }
            }
        });
        ui.add_space(12.0);
        ui.label(
            RichText::new("Chọn một mục trên timeline hoặc khung phát để chỉnh.")
                .size(12.0)
                .color(theme::muted()),
        );
    }

    fn right_design_ui(&mut self, ui: &mut Ui, p: &mut Project) {
        let avail = ui.available_width();

        // ---- add layer: equal 2-column Grid, spacing [8, 8] ----
        let col_w = ((avail - 8.0) / 2.0).floor().max(72.0) - 1.0;
        let mut add_kind: Option<&'static str> = None;
        egui::Grid::new("design_add_grid")
            .num_columns(2)
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                if icons::btn_small_icon_w(ui, Some(Ic::Type), "Văn bản", Btn::Secondary, col_w) {
                    add_kind = Some("text");
                }
                if icons::btn_small_icon_w(
                    ui,
                    Some(Ic::ImagePlus),
                    "Ảnh / Logo",
                    Btn::Secondary,
                    col_w,
                ) {
                    add_kind = Some("image");
                }
                ui.end_row();
                if icons::btn_small_icon_w(ui, Some(Ic::Captions), "Phụ đề", Btn::Secondary, col_w)
                {
                    add_kind = Some("subtitle");
                }
                if icons::btn_small_icon_w(ui, Some(Ic::Layers), "Kính mờ", Btn::Secondary, col_w) {
                    add_kind = Some("glass");
                }
                ui.end_row();
            });
        if let Some(kind) = add_kind {
            self.add_design_layer(p, kind, "");
            if let Some(f) = p.features.get_mut(kind) {
                *f = true;
            }
            if let Some(last) = p.layers.last() {
                self.selected_layer = Some(last.id.clone());
                self.tl_sel = TlSel::Layer(last.id.clone());
            }
        }
        ui.add_space(8.0);

        // ---- overlay picker + add overlay button (both fit the panel width) ----
        {
            let add_w = 104.0_f32.min((avail * 0.42).floor()).max(72.0);
            let pick_w = (avail - add_w - 8.0 - 2.0).max(60.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let cur_name = OVERLAY_CATALOG
                    .iter()
                    .find(|i| i.id == self.add_overlay_id)
                    .map(|i| i.name)
                    .unwrap_or("Hiệu ứng");
                let font = theme::font_medium(13.0);
                let shown = super::elide_for_width(ui, cur_name, &font, (pick_w - 36.0).max(20.0));
                egui::ComboBox::from_id_salt("design_overlay_pick")
                    .width(pick_w)
                    .selected_text(RichText::new(shown).size(12.5))
                    .show_ui(ui, |ui| {
                        ui.set_min_width(pick_w.max(160.0));
                        for it in OVERLAY_CATALOG.iter() {
                            if ui
                                .selectable_label(self.add_overlay_id == it.id, it.name)
                                .clicked()
                            {
                                self.add_overlay_id = it.id.to_string();
                            }
                        }
                    });
                if icons::btn_small_icon_w(
                    ui,
                    Some(Ic::Layers),
                    "Hiệu ứng",
                    Btn::Secondary,
                    add_w,
                ) {
                    let oid = self.add_overlay_id.clone();
                    self.add_design_layer(p, "overlay", &oid);
                    if let Some(f) = p.features.get_mut("overlay") {
                        *f = true;
                    }
                    if let Some(last) = p.layers.last() {
                        self.selected_layer = Some(last.id.clone());
                        self.tl_sel = TlSel::Layer(last.id.clone());
                    }
                }
            });
        }

        // ---- original / hard subtitle toggle ----
        ui.add_space(8.0);
        let orig_resp = ui.checkbox(&mut self.show_original_subtitle, "Hiện phụ đề gốc");
        if orig_resp.hovered() {
            let _ = orig_resp
                .clone()
                .on_hover_text("Hiện phụ đề gốc khi không có phụ đề mới trùng thời điểm");
        }
        ui.add(
            egui::Label::new(
                RichText::new("Chỉ hiện phụ đề gốc khi không có phụ đề mới cùng lúc.")
                    .font(theme::font(12.0))
                    .color(theme::muted()),
            )
            .wrap(),
        );

        ui.add_space(12.0);
        if avail >= 198.0 {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Danh sách layer")
                        .font(theme::font_semibold(13.5))
                        .color(theme::text()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icons::btn_small(ui, Some(Ic::Bookmark), "Preset", Btn::Soft) {
                        self.presets = self.db.list_presets().unwrap_or_default();
                        self.show_presets = true;
                    }
                });
            });
        } else {
            ui.add(
                egui::Label::new(
                    RichText::new("Danh sách layer")
                        .font(theme::font_semibold(13.5))
                        .color(theme::text()),
                )
                .wrap(),
            );
            if icons::btn_small_w(ui, Some(Ic::Bookmark), "Preset", Btn::Soft, avail) {
                self.presets = self.db.list_presets().unwrap_or_default();
                self.show_presets = true;
            }
        }
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "{} lớp · trên cùng hiển thị trước",
                    p.layers.len()
                ))
                .font(theme::font(12.0))
                .color(theme::muted()),
            )
            .wrap(),
        );
        ui.add_space(6.0);

        // ---- layer list (top-most first): flexible name + 6 fixed 24×24 action icons ----
        let snapshot: Vec<(usize, String, String, String, bool, bool)> = p
            .layers
            .iter()
            .enumerate()
            .rev()
            .map(|(i, l)| {
                (
                    i,
                    l.id.clone(),
                    l.kind.clone(),
                    l.name.clone(),
                    l.hidden,
                    l.locked,
                )
            })
            .collect();
        let mut acts: Vec<LAct> = Vec::new();
        let sel_id = self
            .selected_layer
            .clone()
            .or_else(|| p.layers.first().map(|l| l.id.clone()));
        for (i, id, kind, name, hidden, locked) in snapshot {
            let selected = sel_id.as_deref() == Some(id.as_str());
            let row_fill = if selected {
                theme::accent_soft()
            } else {
                theme::panel2()
            };
            let row_stroke = if selected {
                theme::accent_line()
            } else {
                theme::line()
            };
            Frame::new()
                .fill(row_fill)
                .stroke(Stroke::new(1.0, row_stroke))
                .corner_radius(7)
                .inner_margin(Margin {
                    left: 8,
                    right: 8,
                    top: 3,
                    bottom: 3,
                })
                .show(ui, |ui| {
                    let row_w = ui.available_width();
                    // 6 icon + 5 khe + dự phòng 8px (mini_btn có thể to hơn 24px)
                    let btn_total = 6.0 * 24.0 + 5.0 * 2.0 + 8.0;
                    let fg = if hidden {
                        theme::muted()
                    } else if selected {
                        theme::accent()
                    } else {
                        theme::text()
                    };
                    if row_w >= btn_total + 48.0 {
                        // Single row: flexible name next to a fixed 154px action cluster.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let name_w = (row_w - btn_total).max(24.0);
                            layer_name_cell(ui, name_w, &kind, &name, fg, &id, &mut acts);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                layer_action_icons(ui, i, hidden, locked, &mut acts);
                            });
                        });
                    } else {
                        // Narrow panel: name gets the full row width and the
                        // action icons move to a second, right-aligned line.
                        layer_name_cell(ui, row_w, &kind, &name, fg, &id, &mut acts);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            layer_action_icons(ui, i, hidden, locked, &mut acts);
                        });
                    }
                });
            ui.add_space(4.0);
        }

        for a in acts {
            match a {
                LAct::Select(id) => {
                    self.selected_layer = Some(id.clone());
                    self.tl_sel = TlSel::Layer(id);
                }
                LAct::Hide(i) => {
                    if let Some(l) = p.layers.get_mut(i) {
                        l.hidden = !l.hidden;
                    }
                }
                LAct::Lock(i) => {
                    if let Some(l) = p.layers.get_mut(i) {
                        l.locked = !l.locked;
                    }
                }
                LAct::Up(i) => {
                    if i + 1 < p.layers.len() {
                        p.layers.swap(i, i + 1);
                    }
                }
                LAct::Down(i) => {
                    if i > 0 {
                        p.layers.swap(i - 1, i);
                    }
                }
                LAct::Dup(i) => {
                    if let Some(l) = p.layers.get(i).cloned() {
                        let mut n = l.clone();
                        n.id = new_id();
                        n.name = format!("{} (bản sao)", l.name);
                        let new_id_ = n.id.clone();
                        p.layers.push(n);
                        self.selected_layer = Some(new_id_.clone());
                        self.tl_sel = TlSel::Layer(new_id_);
                    }
                }
                LAct::Del(i) => {
                    let is_video = p.layers.get(i).map(|l| l.kind == "video").unwrap_or(false);
                    if is_video {
                        self.toast_err("Không thể xóa lớp video gốc");
                    } else if let Some(l) = p.layers.get(i) {
                        let id = l.id.clone();
                        p.layers.remove(i);
                        if self.selected_layer.as_deref() == Some(id.as_str()) {
                            self.selected_layer = p.layers.first().map(|x| x.id.clone());
                        }
                        if self.tl_sel == TlSel::Layer(id) {
                            self.tl_sel = TlSel::None;
                        }
                        self.toast("Đã xóa lớp");
                    }
                }
            }
        }

    }

    fn ensure_stage_thumb(&mut self, ctx: &Context, p: &Project) {
        let key = p
            .media
            .as_ref()
            .map(|m| m.thumbnail.clone())
            .unwrap_or_default();
        if key == self.thumb_key {
            return;
        }
        self.thumb_key = key.clone();
        self.thumb_tex = None;
        if key.is_empty() {
            return;
        }
        if let Ok(path) = self.db.asset(&key) {
            if let Ok(bytes) = fs::read(path) {
                self.thumb_tex = texture_from_bytes(ctx, &bytes);
            }
        }
    }

    fn stage_shell(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project, rect: Rect) {
        if rect.width() < 20.0 || rect.height() < 20.0 {
            return;
        }
        let mut region = region_ui(ui, rect, "studio_stage", Layout::top_down(Align::Min));
        let painter = region.painter().clone();

        painter.rect_filled(rect, CornerRadius::same(10), theme::panel());
        let top_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 34.0));
        let status_rect = Rect::from_min_max(
            Pos2::new(rect.left(), rect.bottom() - 44.0),
            rect.right_bottom(),
        );
        let host = Rect::from_min_max(
            Pos2::new(rect.left(), top_rect.bottom()),
            Pos2::new(rect.right(), status_rect.top().max(top_rect.bottom())),
        );

        let dur = p.timeline_duration().max(0.0);
        let cw = p.canvas.width.max(1.0) as f32;
        let ch = p.canvas.height.max(1.0) as f32;
        let pad_x = if host.width() < 320.0 { 16.0 } else { 56.0 };
        let pad_y = if host.height() < 220.0 { 16.0 } else { 40.0 };
        let fit = (((host.width() - pad_x).max(24.0)) / cw)
            .min(((host.height() - pad_y).max(24.0)) / ch);

        painter.text(
            Pos2::new(top_rect.left() + 12.0, top_rect.center().y),
            Align2::LEFT_CENTER,
            "Trình phát",
            theme::font_semibold(13.0),
            theme::text(),
        );
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(top_rect.left(), top_rect.bottom() - 1.0),
                Vec2::new(top_rect.width(), 1.0),
            ),
            0,
            theme::line(),
        );

        // ---- stage host / canvas ----
        painter.rect_filled(host, 0, theme::stage());
        let scale = (fit * self.preview_zoom.clamp(0.25, 4.0)).max(0.01);
        let c_size = Vec2::new(cw * scale, ch * scale);
        let canvas = Rect::from_center_size(host.center(), c_size);

        // shadow behind canvas
        for (i, a) in [(8.0_f32, 8_u8), (4.0, 14), (2.0, 20)] {
            painter.rect_filled(
                canvas.expand(i),
                CornerRadius::same((8.0 + i) as u8),
                Color32::from_black_alpha(a),
            );
        }
        painter.rect_filled(canvas, CornerRadius::same(2), Color32::BLACK);

        let canvas_clip = canvas.intersect(host).intersect(rect);
        let has_media = p.media.is_some();
        // Chọn vùng OCR bằng chuột ngay trên preview (chỉ khi engine = RapidOCR, đang ở tab Nhận dạng).
        let ocr_show =
            has_media && p.recognition_engine == "rapidocr" && self.tab == Tab::Recognition;
        let ocr_edit = ocr_show && self.ocr_region_edit;
        let frame_rect = video_frame_rect(canvas, p.media.as_ref());
        let ocr_done_rect =
            Rect::from_min_size(Pos2::new(host.left() + 10.0, host.top() + 10.0), Vec2::new(64.0, 24.0));
        let ocr_reset_rect = Rect::from_min_size(
            Pos2::new(ocr_done_rect.right() + 6.0, ocr_done_rect.top()),
            Vec2::new(96.0, 24.0),
        );
        // Layers drawn in the preview at the current playhead (bottom -> top), mirroring design_preview.
        let visible: Vec<usize> = if has_media {
            let t_now = self.playhead.clamp(0.0, dur.max(0.0));
            preview_visible_layers(p, t_now, self.show_original_subtitle)
        } else {
            Vec::new()
        };
        // Visible layers that can receive pointer interaction (locked layers are skipped).
        let candidates: Vec<usize> = visible
            .iter()
            .copied()
            .filter(|&i| !ocr_edit && !p.layers[i].locked && !p.layers[i].hidden)
            .collect();
        let selected_idx = self
            .selected_layer
            .as_ref()
            .and_then(|id| p.layers.iter().position(|l| &l.id == id));
        if has_media {
            let cp = painter.with_clip_rect(canvas_clip);
            self.ensure_stage_thumb(ctx, p);
            let mut drawn = false;
            if let Some(m) = p.media.as_ref().filter(|m| !m.thumbnail.is_empty()) {
                if let Ok(path) = self.db.asset(&m.file) {
                    let t = self.playhead.clamp(0.0, dur);
                    // Map thời gian timeline -> thời gian media gốc theo các clip đã cắt.
                    let (clip_idx, src_t) = p.source_at_timeline(t).unwrap_or((0, t));
                    if self.video_clip_index != Some(clip_idx) {
                        self.video.reset();
                        self.video_clip_index = Some(clip_idx);
                    }
                    if let Some(tex) =
                        self.video
                            .update(ctx, &path, m.width, m.height, src_t, self.playing)
                    {
                        sh::paint_tex_contain(&cp, &tex, canvas);
                        drawn = true;
                    }
                }
            }
            if !drawn {
                if let Some(tex) = self.thumb_tex.clone() {
                    sh::paint_tex_contain(&cp, &tex, canvas);
                }
            }
            // Khi đang chọn vùng OCR, ẩn mọi lớp/overlay khác để chỉ thấy video gốc + vùng quét.
            if !ocr_edit {
                self.design_preview(ctx, &*p, &cp, canvas, scale);
            }
            // Snap guide lines (thin, only during a snapped drag).
            if !ocr_edit {
                if let Some(gx) = self.snap_guide_v {
                    let sx = video_to_screen(Pos2::new(gx, 0.0), canvas, scale).x;
                    cp.line_segment(
                        [Pos2::new(sx, canvas.top()), Pos2::new(sx, canvas.bottom())],
                        Stroke::new(1.0, theme::accent()),
                    );
                }
                if let Some(gy) = self.snap_guide_h {
                    let sy = video_to_screen(Pos2::new(0.0, gy), canvas, scale).y;
                    cp.line_segment(
                        [Pos2::new(canvas.left(), sy), Pos2::new(canvas.right(), sy)],
                        Stroke::new(1.0, theme::accent()),
                    );
                }
            }
            // Selection frame (blue) + 8 handles for the selected visible layer.
            if !ocr_edit {
                if let Some(idx) = selected_idx {
                    if visible.contains(&idx) {
                        let l = &p.layers[idx];
                        let quad = layer_quad_screen(l, canvas, scale);
                        let stroke = Stroke::new(1.5, theme::accent());
                        for i in 0..4 {
                            cp.line_segment([quad[i], quad[(i + 1) % 4]], stroke);
                        }
                        if !l.locked {
                            for hp in layer_handle_points_screen(l, canvas, scale) {
                                if canvas_clip.expand(2.0).contains(hp) {
                                    let hr = Rect::from_center_size(hp, Vec2::splat(8.0));
                                    cp.rect(
                                        hr,
                                        CornerRadius::same(2),
                                        Color32::WHITE,
                                        Stroke::new(1.5, theme::accent()),
                                        StrokeKind::Inside,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        } else {
            sh::paint_icon_center(
                &mut region,
                Ic::Film,
                Pos2::new(host.center().x, host.center().y - 18.0),
                38.0,
                theme::muted(),
                1.5,
            );
            let max_w = (host.width() - 24.0).max(80.0);
            let g = painter.layout(
                "Import video hoặc audio để bắt đầu".to_owned(),
                theme::font_medium(13.0),
                theme::muted(),
                max_w,
            );
            let pos = Pos2::new(
                host.center().x - g.size().x / 2.0,
                host.center().y + 12.0,
            );
            painter.with_clip_rect(host.intersect(painter.clip_rect())).galley(
                pos,
                g,
                theme::muted(),
            );
        }
        painter.rect_stroke(
            canvas,
            CornerRadius::same(2),
            Stroke::new(1.0, theme::line_strong()),
            StrokeKind::Inside,
        );

        if !self.preview_error.is_empty() {
            let max_w = (host.width() - 32.0).max(60.0);
            let g = painter.layout(
                self.preview_error.clone(),
                theme::font(12.0),
                theme::err(),
                max_w,
            );
            let pos = Pos2::new(
                host.center().x - g.size().x / 2.0,
                (host.bottom() - 8.0 - g.size().y).max(host.top() + 4.0),
            );
            painter
                .with_clip_rect(host.intersect(painter.clip_rect()))
                .galley(pos, g, theme::err());
        }

        // ---- OCR region overlay ----
        if ocr_show {
            let rr = ocr_region_rect(frame_rect, &p.ocr.region);
            let cp = painter.with_clip_rect(canvas_clip);
            let dim = Color32::from_black_alpha(if ocr_edit { 140 } else { 80 });
            cp.rect_filled(
                Rect::from_min_max(frame_rect.min, Pos2::new(frame_rect.right(), rr.top())),
                0,
                dim,
            );
            cp.rect_filled(
                Rect::from_min_max(Pos2::new(frame_rect.left(), rr.bottom()), frame_rect.max),
                0,
                dim,
            );
            cp.rect_filled(
                Rect::from_min_max(
                    Pos2::new(frame_rect.left(), rr.top()),
                    Pos2::new(rr.left(), rr.bottom()),
                ),
                0,
                dim,
            );
            cp.rect_filled(
                Rect::from_min_max(
                    Pos2::new(rr.right(), rr.top()),
                    Pos2::new(frame_rect.right(), rr.bottom()),
                ),
                0,
                dim,
            );
            cp.rect_stroke(rr, 0, Stroke::new(2.0, theme::accent()), StrokeKind::Inside);
            cp.text(
                Pos2::new(rr.left() + 6.0, rr.top() + 4.0),
                Align2::LEFT_TOP,
                format!(
                    "Vùng OCR · {:.0}–{:.0}% ngang, {:.0}–{:.0}% dọc",
                    p.ocr.region.left * 100.0,
                    p.ocr.region.right * 100.0,
                    p.ocr.region.top * 100.0,
                    p.ocr.region.bottom * 100.0
                ),
                theme::font_medium(12.0),
                Color32::WHITE,
            );
            if ocr_edit {
                for (pt, _) in ocr_handle_points(rr) {
                    cp.rect(
                        Rect::from_center_size(pt, Vec2::splat(9.0)),
                        CornerRadius::same(2),
                        Color32::WHITE,
                        Stroke::new(1.5, theme::accent()),
                        StrokeKind::Inside,
                    );
                }
                let hover = ctx.input(|i| i.pointer.hover_pos());
                for (r, label) in [(ocr_done_rect, "Xong"), (ocr_reset_rect, "Mặc định")] {
                    let hot = hover.map(|h| r.contains(h)).unwrap_or(false);
                    painter.rect_filled(
                        r,
                        CornerRadius::same(12),
                        if hot { theme::primary_hover() } else { theme::primary() },
                    );
                    painter.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        label,
                        theme::font_medium(12.0),
                        Color32::WHITE,
                    );
                }
                let hint = "Kéo trên video để chọn vùng chữ · kéo cạnh/góc để chỉnh · kéo bên trong để dời · Esc để thoát";
                let g = painter.layout_no_wrap(hint.to_owned(), theme::font(12.0), Color32::WHITE);
                let bw = (g.size().x + 20.0).min(host.width() - 20.0).max(40.0);
                let br = Rect::from_center_size(
                    Pos2::new(host.center().x, host.bottom() - 20.0),
                    Vec2::new(bw, 24.0),
                );
                painter.rect_filled(br, CornerRadius::same(12), Color32::from_black_alpha(170));
                painter
                    .with_clip_rect(br)
                    .galley(Pos2::new(br.left() + 10.0, br.center().y - g.size().y / 2.0), g, Color32::WHITE);
            }
        }

        // ---- interactions ----
        // Host (video preview) is registered FIRST so every layer / handle widget registered
        // afterwards sits above it and wins pointer hits. Layers are registered bottom -> top,
        // same order as they are painted; handles are registered last (highest priority).
        let host_resp = region.interact(host, Id::new("stage_host_v2"), Sense::click_and_drag());

        // OCR region widgets: frame (vẽ mới) < region (dời) < handles (chỉnh cạnh) < nút Xong/Mặc định.
        let mut ocr_frame_resp: Option<egui::Response> = None;
        let mut ocr_move_resp: Option<egui::Response> = None;
        let mut ocr_done_resp: Option<egui::Response> = None;
        let mut ocr_reset_resp: Option<egui::Response> = None;
        let mut ocr_handle_resps: Vec<(u8, egui::Response)> = Vec::new();
        if ocr_edit {
            let clip = frame_rect.intersect(canvas_clip);
            let rr = ocr_region_rect(frame_rect, &p.ocr.region);
            ocr_frame_resp = Some(region.interact(clip, Id::new("ocr_frame"), Sense::click_and_drag()));
            ocr_move_resp = Some(region.interact(rr.intersect(clip), Id::new("ocr_move"), Sense::drag()));
            for (i, (pt, mask)) in ocr_handle_points(rr).iter().enumerate() {
                let hit = Rect::from_center_size(*pt, Vec2::splat(16.0)).intersect(clip);
                if hit.width() < 2.0 || hit.height() < 2.0 {
                    continue;
                }
                let resp = region.interact(hit, Id::new(("ocr_handle", i)), Sense::drag());
                ocr_handle_resps.push((*mask, resp));
            }
            ocr_done_resp = Some(region.interact(ocr_done_rect, Id::new("ocr_done"), Sense::click()));
            ocr_reset_resp =
                Some(region.interact(ocr_reset_rect, Id::new("ocr_reset"), Sense::click()));
        }

        let mut layer_resps: Vec<(usize, egui::Response)> = Vec::new();
        let mut handle_resps: Vec<(DragHandle, egui::Response)> = Vec::new();
        if has_media {
            for &idx in &candidates {
                let quad = layer_quad_screen(&p.layers[idx], canvas, scale);
                let hit_rect = layer_aabb_screen(&quad).intersect(canvas_clip);
                if hit_rect.width() < 1.0 || hit_rect.height() < 1.0 {
                    continue;
                }
                let id = Id::new(("stage_layer_hit", p.layers[idx].id.as_str()));
                let resp = region.interact(hit_rect, id, Sense::click_and_drag());
                layer_resps.push((idx, resp));
            }
            if let Some(idx) = selected_idx {
                if candidates.contains(&idx) {
                    let pts = layer_handle_points_screen(&p.layers[idx], canvas, scale);
                    for (hi, h) in DragHandle::ALL.iter().enumerate() {
                        let hr = Rect::from_center_size(pts[hi], Vec2::splat(14.0));
                        let hit = hr.intersect(canvas_clip);
                        if hit.width() < 2.0 || hit.height() < 2.0 {
                            continue;
                        }
                        let id = Id::new(("stage_layer_handle", p.layers[idx].id.as_str(), hi));
                        let resp = region.interact(hit, id, Sense::drag());
                        handle_resps.push((*h, resp));
                    }
                }
            }
        }

        // Hover priority: handles > top-most layer > host.
        let mut hovered_handle: Option<DragHandle> = None;
        for (h, r) in &handle_resps {
            if r.hovered() {
                hovered_handle = Some(*h);
                break;
            }
        }
        let mut hovered_layer = false;
        if hovered_handle.is_none() {
            let hover_pos = ctx.input(|i| i.pointer.hover_pos());
            for (idx, r) in layer_resps.iter().rev() {
                if r.hovered() {
                    let inside = hover_pos
                        .map(|pos| {
                            let quad = layer_quad_screen(&p.layers[*idx], canvas, scale);
                            point_in_quad(pos, &quad)
                        })
                        .unwrap_or(true);
                    if inside {
                        hovered_layer = true;
                        break;
                    }
                }
            }
        }

        let had_active_drag = self.layer_drag.is_some();
        let primary_down = ctx.input(|i| i.pointer.primary_down());
        let press_origin = ctx.input(|i| i.pointer.press_origin());
        let pointer_pos = ctx.input(|i| i.pointer.interact_pos());
        let shift = ctx.input(|i| i.modifiers.shift);
        let mut consumed = false;

        // (1) Continue / finish an active layer drag. One gesture = one undo step (pushed on release).
        if let Some(mut drag) = self.layer_drag.take() {
            consumed = true;
            let idx_opt = p.layers.iter().position(|l| l.id == drag.id);
            if let Some(idx) = idx_opt {
                if primary_down {
                    if let Some(pos) = pointer_pos {
                        let cur_v = screen_to_video(pos, canvas, scale);
                        apply_layer_drag(
                            &mut drag,
                            &mut p.layers[idx],
                            cur_v,
                            cw as f64,
                            ch as f64,
                            scale,
                            shift,
                            &mut self.snap_guide_v,
                            &mut self.snap_guide_h,
                        );
                        ctx.request_repaint();
                    }
                    self.layer_drag = Some(drag);
                } else {
                    if drag.changed && drag.undo_base != *p {
                        self.undo.push(drag.undo_base);
                        if self.undo.len() > 80 {
                            self.undo.remove(0);
                        }
                        self.redo.clear();
                    }
                    self.skip_history = true;
                    self.snap_guide_v = None;
                    self.snap_guide_h = None;
                }
            } else {
                // Layer vanished mid-drag: cancel without touching history.
                self.skip_history = true;
                self.snap_guide_v = None;
                self.snap_guide_h = None;
            }
        }

        // (2) No active drag this frame: start a drag, or select a layer, or click empty area.
        if !had_active_drag && has_media {
            let start_pos = press_origin.or(pointer_pos).unwrap_or(canvas.center());
            let press_v = screen_to_video(start_pos, canvas, scale);
            let started_handle = handle_resps
                .iter()
                .find(|(_, r)| r.drag_started_by(PointerButton::Primary))
                .map(|(h, _)| *h);
            if let Some(h) = started_handle {
                if let Some(idx) = selected_idx {
                    if p.layers.get(idx).map(|l| !l.locked).unwrap_or(false) {
                        let orig = p.layers[idx].clone();
                        let mut drag = LayerDrag {
                            id: orig.id.clone(),
                            handle: Some(h),
                            undo_base: p.clone(),
                            orig,
                            press_video: press_v,
                            changed: false,
                        };
                        self.playing = false;
                        self.last_tick = Instant::now();
                        if let Some(pos) = pointer_pos {
                            let cur_v = screen_to_video(pos, canvas, scale);
                            apply_layer_drag(
                                &mut drag,
                                &mut p.layers[idx],
                                cur_v,
                                cw as f64,
                                ch as f64,
                                scale,
                                shift,
                                &mut self.snap_guide_v,
                                &mut self.snap_guide_h,
                            );
                        }
                        self.layer_drag = Some(drag);
                        ctx.request_repaint();
                    }
                }
                consumed = true;
            } else if let Some(idx) = layer_resps
                .iter()
                .rev()
                .find(|(_, r)| r.drag_started_by(PointerButton::Primary))
                .map(|(idx, _)| *idx)
            {
                let id = p.layers[idx].id.clone();
                self.selected_layer = Some(id.clone());
                self.tl_sel = TlSel::Layer(id.clone());
                let orig = p.layers[idx].clone();
                let mut drag = LayerDrag {
                    id,
                    handle: None,
                    undo_base: p.clone(),
                    orig,
                    press_video: press_v,
                    changed: false,
                };
                self.playing = false;
                self.last_tick = Instant::now();
                if let Some(pos) = pointer_pos {
                    let cur_v = screen_to_video(pos, canvas, scale);
                    apply_layer_drag(
                        &mut drag,
                        &mut p.layers[idx],
                        cur_v,
                        cw as f64,
                        ch as f64,
                        scale,
                        shift,
                        &mut self.snap_guide_v,
                        &mut self.snap_guide_h,
                    );
                }
                self.layer_drag = Some(drag);
                ctx.request_repaint();
                consumed = true;
            } else if let Some(idx) = layer_resps
                .iter()
                .rev()
                .find(|(_, r)| r.clicked() || r.is_pointer_button_down_on())
                .map(|(idx, _)| *idx)
            {
                // Click/press on a layer: select it and sync with the right-hand layer list.
                let id = p.layers[idx].id.clone();
                if self.selected_layer.as_deref() != Some(id.as_str()) {
                    self.selected_layer = Some(id.clone());
                    self.tl_sel = TlSel::Layer(id);
                    ctx.request_repaint();
                }
                consumed = true;
            }
        }

        // OCR region editing: kéo chuột trên video để vẽ / dời / chỉnh vùng quét.
        if ocr_edit {
            consumed = true;
            let esc = !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if esc || ocr_done_resp.as_ref().map(|r| r.clicked()).unwrap_or(false) {
                self.ocr_region_edit = false;
                self.ocr_drag = None;
            } else if ocr_reset_resp.as_ref().map(|r| r.clicked()).unwrap_or(false) {
                p.ocr.region = OcrRegion::default();
            } else {
                let to_norm = |pos: Pos2| -> (f64, f64) {
                    (
                        ((pos.x - frame_rect.left()) / frame_rect.width().max(1.0)).clamp(0.0, 1.0) as f64,
                        ((pos.y - frame_rect.top()) / frame_rect.height().max(1.0)).clamp(0.0, 1.0) as f64,
                    )
                };
                if self.ocr_drag.is_none() {
                    let started = |r: &egui::Response| r.drag_started_by(PointerButton::Primary);
                    let mode = ocr_handle_resps
                        .iter()
                        .find(|(_, r)| started(r))
                        .map(|(m, _)| OcrDragMode::Resize(*m))
                        .or_else(|| {
                            ocr_move_resp
                                .as_ref()
                                .filter(|r| started(r))
                                .map(|_| OcrDragMode::Move)
                        })
                        .or_else(|| {
                            ocr_frame_resp
                                .as_ref()
                                .filter(|r| started(r))
                                .map(|_| OcrDragMode::New)
                        });
                    if let Some(mode) = mode {
                        let origin = press_origin.or(pointer_pos).unwrap_or(frame_rect.center());
                        self.ocr_drag = Some(OcrDrag {
                            mode,
                            orig: p.ocr.region.clone(),
                            anchor: to_norm(origin),
                        });
                        self.playing = false;
                        self.last_tick = Instant::now();
                    }
                }
                if let Some(d) = self.ocr_drag.clone() {
                    if primary_down {
                        if let Some(pos) = pointer_pos {
                            p.ocr.region = apply_ocr_drag(&d, to_norm(pos));
                            ctx.request_repaint();
                        }
                    } else {
                        self.ocr_drag = None;
                    }
                }
            }
        }

        // Host events only when no layer/handle consumed the pointer.
        if !consumed {
            if host_resp.double_clicked() {
                if has_media {
                    if dur > 0.0 && self.playhead >= dur - 0.02 {
                        self.playhead = 0.0;
                    }
                    self.playing = !self.playing;
                    self.last_tick = Instant::now();
                }
            } else if host_resp.clicked() {
                // Click on empty area: deselect (and seek when the click is inside the video).
                let was_selected = self.selected_layer.is_some()
                    || matches!(self.tl_sel, TlSel::Layer(_));
                self.selected_layer = None;
                if matches!(self.tl_sel, TlSel::Layer(_)) {
                    self.tl_sel = TlSel::None;
                }
                if was_selected {
                    ctx.request_repaint();
                }
                if let Some(pos) = host_resp.interact_pointer_pos() {
                    if canvas.contains(pos) && host.contains(pos) && dur > 0.0 {
                        let ratio =
                            ((pos.x - canvas.left()) / canvas.width()).clamp(0.0, 1.0) as f64;
                        self.playhead = ratio * dur;
                        self.playing = false;
                        self.last_tick = Instant::now();
                        if let Some(seg) = p
                            .segments
                            .iter()
                            .find(|s| self.playhead >= s.start && self.playhead <= s.end)
                        {
                            self.selected_segment = Some(seg.id.clone());
                            self.tl_sel = TlSel::Segment(seg.id.clone());
                        }
                    }
                }
            } else if host_resp.dragged() {
                // Drag on empty canvas scrubs the playhead (layers win their own drags).
                if let Some(pos) = host_resp.interact_pointer_pos() {
                    if canvas.contains(pos) && host.contains(pos) && dur > 0.0 {
                        let ratio =
                            ((pos.x - canvas.left()) / canvas.width()).clamp(0.0, 1.0) as f64;
                        self.playhead = ratio * dur;
                        self.playing = false;
                        self.last_tick = Instant::now();
                        if let Some(seg) = p
                            .segments
                            .iter()
                            .find(|s| self.playhead >= s.start && self.playhead <= s.end)
                        {
                            self.selected_segment = Some(seg.id.clone());
                            self.tl_sel = TlSel::Segment(seg.id.clone());
                        }
                    }
                }
            }
        }

        // ---- arrow keys nudge the selected layer: 1px, Shift = 10px (video pixels) ----
        if self.layer_drag.is_none()
            && has_media
            && !ctx.text_edit_focused()
            && !self.header_rename
            && !self.show_settings
            && !self.show_versions
            && !self.show_presets
            && !self.show_jobs
            && !self.show_export
            && !self.feature_menu
        {
            let (nx, ny) = ctx.input(|i| {
                let step = if i.modifiers.shift { 10.0_f64 } else { 1.0_f64 };
                let mut x = 0.0_f64;
                let mut y = 0.0_f64;
                if i.key_pressed(egui::Key::ArrowLeft) {
                    x -= step;
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    x += step;
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    y -= step;
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    y += step;
                }
                (x, y)
            });
            if nx != 0.0 || ny != 0.0 {
                if let Some(idx) = selected_idx {
                    let l = &mut p.layers[idx];
                    let movable =
                        !l.locked && !l.hidden && l.kind != "video" && l.kind != "overlay";
                    if movable {
                        let (dx, dy) = clamp_move_delta(l, nx, ny, cw as f64, ch as f64);
                        if dx != 0.0 || dy != 0.0 {
                            l.x += dx;
                            l.y += dy;
                            ctx.request_repaint();
                        }
                    }
                }
            }
        }

        // ---- cursor feedback ----
        if has_media {
            if ocr_edit {
                let hovered_mask = ocr_handle_resps
                    .iter()
                    .find(|(_, r)| r.hovered())
                    .map(|(m, _)| *m);
                let icon = match (&self.ocr_drag, hovered_mask) {
                    (Some(d), _) => match d.mode {
                        OcrDragMode::Resize(m) => ocr_mask_cursor(m),
                        OcrDragMode::Move => CursorIcon::Grabbing,
                        OcrDragMode::New => CursorIcon::Crosshair,
                    },
                    (None, Some(m)) => ocr_mask_cursor(m),
                    (None, None) => {
                        if ocr_move_resp.as_ref().map(|r| r.hovered()).unwrap_or(false) {
                            CursorIcon::Grab
                        } else {
                            CursorIcon::Crosshair
                        }
                    }
                };
                ctx.set_cursor_icon(icon);
            } else if let Some(drag) = &self.layer_drag {
                ctx.set_cursor_icon(match drag.handle {
                    Some(h) => h.cursor(),
                    None => CursorIcon::Move,
                });
            } else if let Some(h) = hovered_handle {
                ctx.set_cursor_icon(h.cursor());
            } else if hovered_layer {
                ctx.set_cursor_icon(CursorIcon::Move);
            } else if host_resp.hovered() {
                if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                    if canvas.contains(pos) && host.contains(pos) {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                }
            }
        }

        // ---- thanh điều khiển trình phát ----
        {
            let cy = status_rect.center().y;
            let now = format_time(self.playhead);
            let g = painter.layout_no_wrap(now, theme::font_medium(12.0), theme::accent());
            let gw = g.size().x;
            painter.galley(
                Pos2::new(status_rect.left() + 12.0, cy - g.size().y / 2.0),
                g,
                theme::accent(),
            );
            painter.text(
                Pos2::new(status_rect.left() + 12.0 + gw + 4.0, cy),
                Align2::LEFT_CENTER,
                format!("/ {}", format_time(dur)),
                theme::font(12.0),
                theme::muted(),
            );

            let mid = Rect::from_center_size(status_rect.center(), Vec2::new(104.0, 34.0));
            let mut t = region_ui(&mut region, mid, "player_transport", Layout::left_to_right(Align::Center));
            t.spacing_mut().item_spacing.x = 4.0;
            if icons::icon_btn(&mut t, Ic::SkipBack, 15.0, false, true, "Về đầu") {
                self.playhead = 0.0;
                self.last_tick = Instant::now();
            }
            let play = if self.playing { Ic::Pause } else { Ic::Play };
            if icons::icon_btn(&mut t, play, 18.0, false, true, "Phát / dừng (Space)") {
                self.toggle_play(p);
            }
            if icons::icon_btn(&mut t, Ic::SkipForward, 15.0, false, true, "Đến cuối") {
                self.playhead = dur;
                self.last_tick = Instant::now();
            }

            let right = Rect::from_min_max(
                Pos2::new(mid.right() + 4.0, status_rect.top()),
                Pos2::new(status_rect.right() - 6.0, status_rect.bottom()),
            );
            let mut a = region_ui(&mut region, right, "player_view", Layout::right_to_left(Align::Center));
            a.spacing_mut().item_spacing.x = 2.0;
            if icons::icon_btn(&mut a, Ic::RotateCcw, 14.0, false, true, "Vừa khung") {
                self.preview_zoom = 1.0;
            }
            if icons::icon_btn(&mut a, Ic::Plus, 14.0, false, true, "Phóng to") {
                self.preview_zoom = (self.preview_zoom + 0.25).min(4.0);
            }
            if rect.width() >= 520.0 {
                let pct = (fit * self.preview_zoom.clamp(0.25, 4.0) * 100.0).max(1.0);
                a.label(RichText::new(format!("{:.0}%", pct)).size(11.5).color(theme::muted()));
            }
            if icons::icon_btn(&mut a, Ic::Minus, 14.0, false, true, "Thu nhỏ") {
                self.preview_zoom = (self.preview_zoom - 0.25).max(0.25);
            }
            if rect.width() >= 620.0 {
                a.spacing_mut().slider_width = 70.0;
                let r = a.add(
                    egui::Slider::new(&mut self.preview_volume, 0.0..=1.0)
                        .show_value(false)
                        .trailing_fill(true),
                );
                if r.changed() && self.preview_volume > 0.0 {
                    self.preview_muted = false;
                }
            }
            let vol = if self.preview_muted { Ic::VolumeX } else { Ic::Volume2 };
            if icons::icon_btn(&mut a, vol, 15.0, self.preview_muted, true, "Bật / tắt tiếng") {
                self.preview_muted = !self.preview_muted;
            }
        }

        // ---- nút cảnh báo ở góc trên trình phát ----
        let warns = warnings(p);
        let wcount = warns.len();
        let (full_info, info_col, info_ic): (String, Color32, Ic) = match &p.media {
            Some(m) => (
                format!(
                    "{} · {} · {}×{} · {}{}",
                    m.name,
                    format_time(p.timeline_duration()),
                    m.width as i64,
                    m.height as i64,
                    m.codec,
                    if p.video_is_full_source() {
                        String::new()
                    } else {
                        format!(" · {} clip", p.effective_video_clips().len())
                    }
                ),
                theme::muted(),
                Ic::Film,
            ),
            None => ("Chưa có media".to_string(), theme::warn(), Ic::FolderOpen),
        };
        let (pill_text, pill_color, pill_ic): (String, Color32, Ic) = if self.db_changed {
            (
                if rect.width() < 420.0 {
                    "Tải lại DB".to_string()
                } else {
                    "Dữ liệu đã đổi trên DB · bấm để tải lại".to_string()
                },
                theme::warn(),
                Ic::TriangleAlert,
            )
        } else if wcount == 0 {
            ("Không có cảnh báo".to_string(), theme::ok(), Ic::CircleCheck)
        } else {
            (
                format!("{} cảnh báo", wcount),
                theme::warn(),
                Ic::CircleAlert,
            )
        };
        let pill_font = theme::font_medium(12.0);
        let ptw = painter
            .layout_no_wrap(pill_text.clone(), pill_font.clone(), pill_color)
            .size()
            .x;
        let pw = 10.0 + 13.0 + 5.0 + ptw + 10.0;
        let pill_rect = Rect::from_min_size(
            Pos2::new(
                (top_rect.right() - 8.0 - pw).max(top_rect.left() + 4.0),
                top_rect.center().y - 11.0,
            ),
            Vec2::new(pw, 22.0),
        );
        let presp = region.interact(pill_rect, Id::new("stage_status_pill"), Sense::click());
        {
            let bg = Color32::from_rgba_unmultiplied(
                pill_color.r(),
                pill_color.g(),
                pill_color.b(),
                if presp.hovered() { 42 } else { 24 },
            );
            let bd = Color32::from_rgba_unmultiplied(
                pill_color.r(),
                pill_color.g(),
                pill_color.b(),
                80,
            );
            painter.rect(
                pill_rect,
                CornerRadius::same(6),
                bg,
                Stroke::new(1.0, bd),
                StrokeKind::Inside,
            );
            sh::paint_icon_center(
                &mut region,
                pill_ic,
                Pos2::new(pill_rect.left() + 10.0 + 6.5, pill_rect.center().y),
                13.0,
                pill_color,
                1.9,
            );
            painter.with_clip_rect(pill_rect).text(
                Pos2::new(pill_rect.left() + 10.0 + 13.0 + 5.0, pill_rect.center().y),
                Align2::LEFT_CENTER,
                &pill_text,
                pill_font,
                pill_color,
            );
        }
        if presp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            let tip = if self.db_changed {
                "Dữ liệu đã đổi trên DB · bấm để tải lại".to_string()
            } else if wcount == 0 {
                "Không có cảnh báo".to_string()
            } else {
                let mut s = String::new();
                for (i, w) in warns.iter().take(8).enumerate() {
                    if i > 0 {
                        s.push('\n');
                    }
                    s.push_str("• ");
                    s.push_str(&w.text);
                }
                if wcount > 8 {
                    s.push_str(&format!("\n… và {} cảnh báo khác", wcount - 8));
                }
                s.push_str("\nBấm để xem danh sách cảnh báo");
                s
            };
            let _ = presp.clone().on_hover_text(tip);
        }
        if presp.clicked() {
            if self.db_changed {
                self.reload_requested = true;
                self.toast("Đang tải lại dữ liệu từ DB");
            } else if wcount > 0 {
                self.show_warnings = !self.show_warnings;
            } else {
                self.show_warnings = false;
            }
        }
        // ---- warnings popup (click on "N cảnh báo") ----
        if self.show_warnings && !self.db_changed {
            let scr = ctx.content_rect();
            let pop_w = (scr.width() - 24.0).clamp(220.0, 340.0);
            let lo = (pop_w + 8.0).min(scr.right() - 8.0);
            let anchor_x = pill_rect.right().clamp(lo, (scr.right() - 8.0).max(lo));
            let anchor_y = pill_rect.bottom() + 6.0;
            let mut close = false;
            let area = egui::Area::new(Id::new("stage_warnings_popup"))
                .order(egui::Order::Foreground)
                .pivot(Align2::RIGHT_TOP)
                .fixed_pos(Pos2::new(anchor_x, anchor_y))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(theme::panel())
                        .stroke(Stroke::new(1.0, theme::line_strong()))
                        .corner_radius(10)
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(pop_w - 24.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("Cảnh báo ({})", wcount))
                                        .font(theme::font_semibold(13.0))
                                        .color(theme::text()),
                                )
                                .wrap(),
                            );
                            ui.add_space(4.0);
                            if warns.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new("Không có cảnh báo.")
                                            .size(12.0)
                                            .color(theme::ok()),
                                    )
                                    .wrap(),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("stage_warn_scroll")
                                    .max_height(236.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        for w in &warns {
                                            let clickable = w.id.is_some();
                                            let resp = ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!("• {}", w.text))
                                                        .size(12.0)
                                                        .color(theme::warn()),
                                                )
                                                .wrap()
                                                .sense(if clickable {
                                                    Sense::click()
                                                } else {
                                                    Sense::hover()
                                                }),
                                            );
                                            if clickable && resp.hovered() {
                                                ui.ctx()
                                                    .set_cursor_icon(CursorIcon::PointingHand);
                                            }
                                            if clickable && resp.clicked() {
                                                if let Some(id) = w.id.clone() {
                                                    let t = w.time.unwrap_or(0.0).clamp(0.0, dur.max(0.0));
                                                    if p.segments.iter().any(|s| s.id == id) {
                                                        self.playhead = t;
                                                        self.playing = false;
                                                        self.last_tick = Instant::now();
                                                        self.selected_segment = Some(id.clone());
                                                        self.tl_sel = TlSel::Segment(id);
                                                    } else if p.layers.iter().any(|l| l.id == id) {
                                                        self.playhead = t;
                                                        self.playing = false;
                                                        self.last_tick = Instant::now();
                                                        self.selected_layer = Some(id.clone());
                                                        self.tl_sel = TlSel::Layer(id);
                                                    } else if p.music.iter().any(|m| m.id == id) {
                                                        self.selected_layer = None;
                                                        self.tl_sel = TlSel::Music(id);
                                                    }
                                                }
                                                close = true;
                                            }
                                        }
                                    });
                            }
                        });
                });
            if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.show_warnings = false;
            } else if ctx.input(|i| i.pointer.any_pressed()) {
                if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                    if !area.response.rect.contains(pos) && !pill_rect.contains(pos) {
                        self.show_warnings = false;
                    }
                }
            }
        }
    }

    fn tl_has_sel(&self, p: &Project) -> bool {
        match &self.tl_sel {
            TlSel::VideoClip(id) => p.effective_video_clips().iter().any(|c| &c.id == id),
            TlSel::Segment(id) => p.segments.iter().any(|s| &s.id == id),
            TlSel::Layer(id) => p
                .layers
                .iter()
                .any(|l| &l.id == id && l.kind != "video"),
            TlSel::Music(id) => p.music.iter().any(|m| &m.id == id),
            TlSel::None => false,
        }
    }

    fn can_cut(&self, p: &Project) -> bool {
        let at = self.playhead;
        let inside = |a: f64, b: f64| at - a > 0.05 && b - at > 0.05;
        match &self.tl_sel {
            TlSel::VideoClip(id) => {
                let clips = p.effective_video_clips();
                clips
                    .iter()
                    .position(|c| &c.id == id)
                    .map(|i| {
                        let (a, b) = crate::model::clip_timeline_range(&clips, i);
                        inside(a, b)
                    })
                    .unwrap_or(false)
            }
            TlSel::Segment(id) => p
                .segments
                .iter()
                .find(|s| &s.id == id)
                .map(|s| !s.locked && inside(s.start, s.end))
                .unwrap_or(false),
            TlSel::Layer(id) => p
                .layers
                .iter()
                .find(|l| &l.id == id)
                .map(|l| l.kind != "video" && !l.locked && inside(l.start, l.end))
                .unwrap_or(false),
            _ => false,
        }
    }

    fn after_video_edit(&mut self, p: &Project) {
        let dur = p.timeline_duration().max(0.0);
        if self.playhead > dur {
            self.playhead = dur;
        }
        self.playing = false;
        self.video.reset();
        self.video_clip_index = None;
        self.audio.stop();
    }

    fn selected_video_clip_range(&self, p: &Project) -> Option<(usize, String, f64, f64)> {
        let TlSel::VideoClip(id) = self.tl_sel.clone() else {
            return None;
        };
        let clips = p.effective_video_clips();
        let idx = clips.iter().position(|c| c.id == id)?;
        let (a, b) = crate::model::clip_timeline_range(&clips, idx);
        Some((idx, id, a, b))
    }

    fn delete_selected_video_clip(&mut self, p: &mut Project) {
        let Some((idx, _, a, b)) = self.selected_video_clip_range(p) else {
            return;
        };
        if !crate::model::ripple_delete_timeline_range(p, a, b) {
            self.toast_err("Không thể xoá clip video cuối cùng");
            return;
        }
        let remaining = p.effective_video_clips();
        if remaining.is_empty() {
            self.tl_sel = TlSel::None;
        } else {
            let next_idx = idx.min(remaining.len().saturating_sub(1));
            self.tl_sel = TlSel::VideoClip(remaining[next_idx].id.clone());
        }
        self.after_video_edit(p);
        self.toast("Đã xoá đoạn video (ripple)");
    }

    fn tl_video_delete_before_playhead(&mut self, p: &mut Project) {
        let Some((_, id, a, b)) = self.selected_video_clip_range(p) else {
            return;
        };
        let at = self.playhead;
        if at <= a + 0.05 || at >= b - 0.02 {
            self.toast_err("Đưa đầu phát vào giữa clip video đang chọn trước");
            return;
        }
        if crate::model::ripple_delete_timeline_range(p, a, at) {
            self.playhead = a;
            self.tl_sel = TlSel::VideoClip(id);
            self.after_video_edit(p);
            self.toast("Đã xoá phần đầu clip video (ripple)");
        } else {
            self.toast_err("Không thể xoá clip video cuối cùng");
        }
    }

    fn tl_video_delete_after_playhead(&mut self, p: &mut Project) {
        let Some((_, id, a, b)) = self.selected_video_clip_range(p) else {
            return;
        };
        let at = self.playhead;
        if at <= a + 0.02 || at >= b - 0.05 {
            self.toast_err("Đưa đầu phát vào giữa clip video đang chọn trước");
            return;
        }
        if crate::model::ripple_delete_timeline_range(p, at, b) {
            self.tl_sel = TlSel::VideoClip(id);
            self.after_video_edit(p);
            self.toast("Đã xoá phần cuối clip video (ripple)");
        } else {
            self.toast_err("Không thể xoá clip video cuối cùng");
        }
    }

    fn tl_cut(&mut self, p: &mut Project) {
        let at = self.playhead;
        let inside = |a: f64, b: f64| at - a > 0.05 && b - at > 0.05;
        let sel = self.tl_sel.clone();
        match sel {
            TlSel::VideoClip(id) => {
                let clips = p.effective_video_clips();
                let Some(idx) = clips.iter().position(|c| c.id == id) else {
                    return;
                };
                let (a, b) = crate::model::clip_timeline_range(&clips, idx);
                if !inside(a, b) {
                    return;
                }
                if let Some(nid) = crate::model::split_video_clip_at(p, at) {
                    self.tl_sel = TlSel::VideoClip(nid);
                    self.video.reset();
                    self.video_clip_index = None;
                    self.toast("Đã cắt clip video tại playhead");
                }
            }
            TlSel::Segment(id) => {
                let Some(si) = p.segments.iter().position(|s| s.id == id) else {
                    return;
                };
                if p.segments[si].locked || !inside(p.segments[si].start, p.segments[si].end) {
                    return;
                }
                let s = p.segments[si].clone();
                let ratio = ((at - s.start) / (s.end - s.start).max(0.001)).clamp(0.0, 1.0);
                let cut_str = |t: &str| -> (String, String) {
                    let chars: Vec<char> = t.chars().collect();
                    let pos = ((chars.len() as f64) * ratio).round() as usize;
                    let pos = pos.min(chars.len());
                    (
                        chars[..pos].iter().collect::<String>().trim().to_string(),
                        chars[pos..].iter().collect::<String>().trim().to_string(),
                    )
                };
                let (o1, o2) = cut_str(&s.original);
                let (t1, t2) = cut_str(&s.translation);
                let (su1, su2) = cut_str(&s.subtitle);
                let (tt1, tt2) = cut_str(&s.tts_text);
                let mut first = s.clone();
                first.end = at;
                first.original = o1;
                first.translation = t1;
                first.subtitle = su1;
                first.tts_text = tt1;
                first.audio.clear();
                first.audio_duration = 0.0;
                first.audio_fingerprint.clear();
                first.audio_timing = None;
                first.verified = false;
                first.translation_verified = false;
                let mut second = s.clone();
                second.id = new_id();
                second.start = at;
                second.original = o2;
                second.translation = t2;
                second.subtitle = su2;
                second.tts_text = tt2;
                second.audio.clear();
                second.audio_duration = 0.0;
                second.audio_fingerprint.clear();
                second.audio_timing = None;
                second.verified = false;
                second.translation_verified = false;
                let nid = second.id.clone();
                p.segments.splice(si..=si, [first, second]);
                self.selected_segment = Some(nid.clone());
                self.tl_sel = TlSel::Segment(nid);
                self.toast("Đã cắt câu tại playhead");
            }
            TlSel::Layer(id) => {
                let Some(li) = p.layers.iter().position(|l| l.id == id) else {
                    return;
                };
                let l = p.layers[li].clone();
                if l.kind == "video" || l.locked || !inside(l.start, l.end) {
                    return;
                }
                let mut first = l.clone();
                first.end = at;
                let mut second = l.clone();
                second.id = new_id();
                second.name = format!("{} (2)", l.name);
                second.start = at;
                let nid = second.id.clone();
                p.layers.splice(li..=li, [first, second]);
                self.selected_layer = Some(nid.clone());
                self.tl_sel = TlSel::Layer(nid);
                self.toast("Đã cắt lớp tại playhead");
            }
            _ => {}
        }
    }

    fn tl_duplicate(&mut self, p: &mut Project) {
        match self.tl_sel.clone() {
            TlSel::VideoClip(id) => {
                if let Some(nid) = crate::model::duplicate_video_clip_after(p, &id) {
                    self.tl_sel = TlSel::VideoClip(nid);
                    self.after_video_edit(p);
                    self.toast("Đã nhân bản clip video");
                }
            }
            TlSel::Segment(id) => {
                let Some(s) = p.segments.iter().find(|s| s.id == id).cloned() else {
                    return;
                };
                let len = (s.end - s.start).max(0.1);
                let mut n = s.clone();
                n.id = new_id();
                n.start = s.end;
                n.end = s.end + len;
                n.audio.clear();
                n.audio_duration = 0.0;
                n.audio_fingerprint.clear();
                n.audio_timing = None;
                n.verified = false;
                n.translation_verified = false;
                let nid = n.id.clone();
                let start = n.start;
                p.segments.push(n);
                p.segments
                    .sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
                self.selected_segment = Some(nid.clone());
                self.tl_sel = TlSel::Segment(nid);
                self.playhead = start.max(0.0);
                self.toast("Đã nhân bản câu");
            }
            TlSel::Layer(id) => {
                let Some(l) = p.layers.iter().find(|l| l.id == id).cloned() else {
                    return;
                };
                if l.kind == "video" {
                    self.toast_err("Không thể nhân bản lớp video gốc");
                    return;
                }
                let mut n = l.clone();
                n.id = new_id();
                n.name = format!("{} copy", l.name);
                n.x += 20.0;
                let nid = n.id.clone();
                p.layers.push(n);
                self.selected_layer = Some(nid.clone());
                self.tl_sel = TlSel::Layer(nid);
                self.toast("Đã nhân bản lớp");
            }
            TlSel::Music(id) => {
                let Some(m) = p.music.iter().find(|m| m.id == id).cloned() else {
                    return;
                };
                let mut n = m.clone();
                n.id = new_id();
                n.name = format!("{} copy", m.name);
                let nid = n.id.clone();
                p.music.push(n);
                self.tl_sel = TlSel::Music(nid);
                self.toast("Đã nhân bản nhạc nền");
            }
            TlSel::None => {}
        }
    }

    fn tl_delete(&mut self, p: &mut Project) {
        match self.tl_sel.clone() {
            TlSel::VideoClip(_) => {
                self.delete_selected_video_clip(p);
            }
            TlSel::Segment(id) => {
                let before = p.segments.len();
                p.segments.retain(|s| s.id != id);
                if p.segments.len() == before {
                    return;
                }
                self.checked.remove(&id);
                if self.selected_segment.as_deref() == Some(id.as_str()) {
                    self.selected_segment = None;
                }
                self.tl_sel = TlSel::None;
                self.toast("Đã xóa câu");
            }
            TlSel::Layer(id) => {
                let is_video = p
                    .layers
                    .iter()
                    .find(|l| l.id == id)
                    .map(|l| l.kind == "video")
                    .unwrap_or(false);
                if is_video {
                    self.toast_err("Không thể xóa lớp video gốc");
                    return;
                }
                p.layers.retain(|l| l.id != id);
                if self.selected_layer.as_deref() == Some(id.as_str()) {
                    self.selected_layer = p.layers.first().map(|l| l.id.clone());
                }
                self.tl_sel = TlSel::None;
                self.toast("Đã xóa lớp");
            }
            TlSel::Music(id) => {
                p.music.retain(|m| m.id != id);
                self.tl_sel = TlSel::None;
                self.toast("Đã xóa nhạc nền");
            }
            TlSel::None => {}
        }
    }

    fn timeline_shell(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project, rect: Rect) {
        if rect.width() < 40.0 || rect.height() < 40.0 {
            return;
        }
        let mut region = region_ui(ui, rect, "studio_timeline", Layout::top_down(Align::Min));
        let painter = region.painter().clone();
        painter.rect_filled(rect, CornerRadius::same(10), theme::panel());
        let bar_h = 40.0_f32.min(rect.height());
        let bar_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), bar_h));
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(bar_rect.left(), bar_rect.bottom() - 1.0),
                bar_rect.right_bottom(),
            ),
            0,
            theme::line(),
        );
        let dur = p.timeline_duration().max(0.0);
        let total_dur = if dur > 0.0 { dur } else { 30.0 };

        // ---- thanh công cụ: sửa bên trái, tự động + thu phóng bên phải ----
        {
            let lr = Rect::from_min_max(
                Pos2::new(bar_rect.left() + 8.0, bar_rect.top()),
                Pos2::new(bar_rect.center().x, bar_rect.bottom()),
            );
            let mut l = region_ui(&mut region, lr, "tl_edit", Layout::left_to_right(Align::Center));
            l.spacing_mut().item_spacing.x = 2.0;
            let can_undo = !self.undo.is_empty();
            if icons::icon_btn(&mut l, Ic::Undo2, 15.0, false, can_undo, "Hoàn tác (Ctrl+Z)") {
                self.undo_step(p);
            }
            let can_redo = !self.redo.is_empty();
            if icons::icon_btn(&mut l, Ic::Redo2, 15.0, false, can_redo, "Làm lại (Ctrl+Shift+Z)") {
                self.redo_step(p);
            }
            sh::v_divider(&mut l);
            let can_cut = self.can_cut(p);
            if icons::icon_btn(&mut l, Ic::Scissors, 15.0, false, can_cut, "Cắt tại đầu phát (S)") {
                self.tl_cut(p);
            }
            let has_sel = self.tl_has_sel(p);
            if icons::icon_btn(&mut l, Ic::Copy, 15.0, false, has_sel, "Nhân bản (Ctrl+D)") {
                self.tl_duplicate(p);
            }
            if icons::icon_btn(&mut l, Ic::Trash, 15.0, false, has_sel, "Xóa (Delete)") {
                self.tl_delete(p);
            }
            if let Some((_, _, a, b)) = self.selected_video_clip_range(p) {
                let at = self.playhead;
                let can_left = at > a + 0.05 && at < b - 0.02;
                let can_right = at > a + 0.02 && at < b - 0.05;
                if l
                    .add_enabled(
                        can_left,
                        egui::Button::new(RichText::new("Xoá đầu→phát").size(11.5)),
                    )
                    .on_hover_text("Xoá phần clip video từ đầu clip đến đầu phát (ripple toàn timeline)")
                    .clicked()
                {
                    self.tl_video_delete_before_playhead(p);
                }
                if l
                    .add_enabled(
                        can_right,
                        egui::Button::new(RichText::new("Xoá phát→cuối").size(11.5)),
                    )
                    .on_hover_text("Xoá phần clip video từ đầu phát đến cuối clip (ripple toàn timeline)")
                    .clicked()
                {
                    self.tl_video_delete_after_playhead(p);
                }
            }

            let rr = Rect::from_min_max(
                Pos2::new(bar_rect.center().x, bar_rect.top()),
                Pos2::new(bar_rect.right() - 8.0, bar_rect.bottom()),
            );
            let mut r = region_ui(&mut region, rr, "tl_view", Layout::right_to_left(Align::Center));
            r.spacing_mut().item_spacing.x = 4.0;
            if icons::icon_btn(&mut r, Ic::Plus, 14.0, false, true, "Phóng to timeline") {
                self.timeline_zoom = (self.timeline_zoom * 1.5).min(20.0);
            }
            r.spacing_mut().slider_width = 110.0;
            r.add(
                egui::Slider::new(&mut self.timeline_zoom, 0.25..=20.0)
                    .logarithmic(true)
                    .show_value(false),
            );
            if icons::icon_btn(&mut r, Ic::Minus, 14.0, false, true, "Thu nhỏ timeline") {
                self.timeline_zoom = (self.timeline_zoom / 1.5).max(0.25);
            }
            sh::v_divider(&mut r);
            let running = self.auto_pipeline.is_some();
            let (ic, label, kind) = if running {
                (Ic::X, "Dừng tự động", Btn::DangerSoft)
            } else {
                (Ic::ListChecks, "Tự động toàn bộ", Btn::Soft)
            };
            if icons::btn_small_w(&mut r, Some(ic), label, kind, 150.0) {
                if running {
                    self.stop_auto_pipeline();
                } else {
                    self.auto_engine = p.recognition_engine.clone();
                    self.auto_source_platform = self.settings.use_platform_ai;
                    self.show_auto_modal = true;
                }
            }
        }

        // ---- track grid: fixed label column + scrollable chart ----
        let grid_top = bar_rect.bottom() + 1.0;
        let grid_bottom = rect.bottom();
        if grid_bottom - grid_top < 24.0 {
            return;
        }
        let chart_rect = Rect::from_min_max(
            Pos2::new(rect.left() + LABEL_W, grid_top),
            Pos2::new(rect.right(), grid_bottom),
        );
        let label_rect = Rect::from_min_max(
            Pos2::new(rect.left(), grid_top),
            Pos2::new(rect.left() + LABEL_W, grid_bottom),
        );
        painter.rect_filled(chart_rect, 0, theme::panel2());
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(label_rect.right() - 1.0, grid_top),
                Pos2::new(label_rect.right(), grid_bottom),
            ),
            0,
            theme::line(),
        );

        let block_tip = |name: &str, start: f64, end: f64| -> String {
            format!(
                "{}\n{} → {} · dài {:.1}s",
                name,
                format_time(start),
                format_time(end),
                (end - start).max(0.0)
            )
        };
        let tracks: [(Ic, &str, Color32); TRACK_COUNT] = [
            (Ic::Film, "Video", tl_palette("video").1),
            (Ic::AudioLines, "Âm thanh gốc", tl_palette("original").1),
            (Ic::Captions, "Phụ đề", tl_palette("subtitle").1),
            (Ic::MicVocal, "Lồng tiếng", tl_palette("dubbing").1),
            (Ic::ListMusic, "Nhạc nền", tl_palette("music").1),
            (Ic::Layers, "Hiệu ứng", tl_palette("overlay").1),
            (Ic::Type, "Lớp chữ", tl_palette("text").1),
            (Ic::Image, "Ảnh / Logo", tl_palette("image").1),
        ];

        // The solid vertical bar reserves its own width inside the ScrollArea; take
        // that into account so zoom = 100% never creates a horizontal scrollbar.
        let v_bar = if chart_rect.height() < GRID_H {
            ctx.global_style().spacing.scroll.allocated_width()
        } else {
            0.0
        };
        let view_w = (chart_rect.width() - 12.0 - v_bar).max(80.0);
        let zoom = self.timeline_zoom;
        let pps = (view_w as f64 / total_dur) * zoom as f64;
        let chart_w = ((total_dur * pps) as f32).max(view_w);

        self.ensure_stage_thumb(ctx, p);
        let video_tex = self.thumb_tex.clone();
        let mut chart_ui = region_ui(&mut region, chart_rect, "tl_chart", Layout::top_down(Align::Min));
        let scroll_out = ScrollArea::both()
            .id_salt("tl_chart_scroll")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(&mut chart_ui, |ui| {
                let (crect, resp) = ui.allocate_exact_size(
                    Vec2::new(chart_w, GRID_H + 8.0),
                    Sense::click_and_drag(),
                );
                let cp = ui.painter().clone();
                let top = crect.top();
                cp.rect_filled(crect, 0, theme::panel2());

                // constant track row separators
                for i in 0..=TRACK_COUNT {
                    let y = top + RULER_H + i as f32 * TRACK_H;
                    cp.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(crect.left(), y - 1.0),
                            Pos2::new(crect.right(), y),
                        ),
                        0,
                        theme::line(),
                    );
                }

                // ruler ticks with nice steps
                let step = nice_time_step(80.0 / pps).max(0.05);
                let n_ticks = ((total_dur / step).floor() as usize + 1).min(400);
                for i in 0..n_ticks {
                    let t = i as f64 * step;
                    let x = crect.left() + (t * pps) as f32;
                    if x > crect.right() - 2.0 {
                        break;
                    }
                    cp.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x, top + RULER_H - 6.0),
                            Pos2::new(x + 1.0, top + RULER_H),
                        ),
                        0,
                        theme::line_strong(),
                    );
                    let lg = cp.layout_no_wrap(
                        format_time(t),
                        theme::font_medium(12.0),
                        theme::muted(),
                    );
                    if x + 4.0 + lg.size().x <= crect.right() - 1.0 {
                        let lr = Rect::from_min_size(
                            Pos2::new(x + 4.0, top + RULER_H * 0.5 - lg.size().y / 2.0),
                            lg.size(),
                        );
                        if lr.left() >= crect.left() {
                            cp.galley(lr.min, lg, theme::muted());
                        }
                    }
                }

                let mut hits: Vec<TlHit> = Vec::new();
                let row_y = |row: usize| top + RULER_H + ROW_POS[row] as f32 * TRACK_H;
                let block_rect = |start: f64, end: f64, row: usize| -> Option<Rect> {
                    let x0 = crect.left() + (start.max(0.0) * pps) as f32;
                    if x0 >= crect.right() - 1.0 {
                        return None;
                    }
                    let x1 = (crect.left() + (end.max(start + 0.05) * pps) as f32)
                        .max(x0 + 6.0)
                        .min(crect.right());
                    let y0 = row_y(row);
                    Some(Rect::from_min_max(
                        Pos2::new(x0 + 0.5, y0 + 0.5),
                        Pos2::new((x1 - 0.5).max(x0 + 1.5), y0 + TRACK_H - 0.5),
                    ))
                };

                // Row 0: video clips (đã cắt / xoá đoạn trên timeline)
                if let Some(m) = &p.media {
                    let clips = p.effective_video_clips();
                    let full_source = p.video_is_full_source();
                    let single_full = !clips.is_empty()
                        && clips.len() == 1
                        && clips[0].source_start.abs() <= 0.002
                        && (clips[0].source_end - m.duration.max(0.0)).abs() <= 0.01;
                    let mut cursor = 0.0f64;
                    for (ci, c) in clips.iter().enumerate() {
                        let len = (c.source_end - c.source_start).max(0.0);
                        let ts = cursor;
                        let te = cursor + len;
                        cursor = te;
                        if len <= 0.001 {
                            continue;
                        }
                        let Some(r) = block_rect(ts, te, 0) else {
                            continue;
                        };
                        let selected =
                            matches!(&self.tl_sel, TlSel::VideoClip(id) if id == &c.id);
                        let label = if single_full {
                            format!("{} · {}", m.name, format_time(len))
                        } else {
                            format!(
                                "Clip {} · {}→{}",
                                ci + 1,
                                format_time(c.source_start),
                                format_time(c.source_end)
                            )
                        };
                        paint_video_block(&cp, r, &label, selected, video_tex.as_ref());
                        let tip = format!(
                            "{} · clip {}/{} · nguồn {} → {} · dài {:.2}s{}\nBấm: chọn clip · Chuột phải: cắt/xoá · S: cắt tại đầu phát · Delete: xoá đoạn (ripple) · Ctrl+D: nhân bản",
                            m.name,
                            ci + 1,
                            clips.len(),
                            format_time(c.source_start),
                            format_time(c.source_end),
                            len,
                            if full_source { "" } else { " · đã cắt" }
                        );
                        hits.push(TlHit {
                            rect: r,
                            sel: TlSel::VideoClip(c.id.clone()),
                            start: ts,
                            tip,
                        });
                    }
                }
                // Row 1: original audio waveform (theo từng clip video)
                if p.features.original {
                    if let Some(m) = &p.media {
                        if m.has_audio {
                            let clips = p.effective_video_clips();
                            let mut cursor = 0.0f64;
                            for c in clips.iter() {
                                let len = (c.source_end - c.source_start).max(0.0);
                                let ts = cursor;
                                let te = cursor + len;
                                cursor = te;
                                if len <= 0.001 {
                                    continue;
                                }
                                let Some(r) = block_rect(ts, te, 1) else {
                                    continue;
                                };
                                paint_block(&cp, r, None, "original", false);
                                let col = tl_palette("original").1;
                                let wf = &m.waveform;
                                let whole = clips.len() == 1
                                    && c.source_start.abs() <= 0.002
                                    && (c.source_end - m.duration.max(0.0)).abs() <= 0.01;
                                if whole && !wf.is_empty() {
                                    paint_waveform(&cp, r, col, wf, 1.7);
                                } else if !wf.is_empty() && m.duration > 0.0 {
                                    let n = wf.len();
                                    let i0 = (((c.source_start / m.duration).clamp(0.0, 1.0))
                                        * n as f64)
                                        .floor() as usize;
                                    let i1 = (((c.source_end / m.duration).clamp(0.0, 1.0))
                                        * n as f64)
                                        .ceil() as usize;
                                    let i0 = i0.min(n);
                                    let i1 = i1.min(n);
                                    if i1 > i0 {
                                        paint_waveform(&cp, r, col, &wf[i0..i1], 1.7);
                                    }
                                }
                            }
                        }
                    }
                }
                // Row 2: subtitle segments
                if p.features.subtitle {
                    for (idx, s) in p.segments.iter().enumerate() {
                        if s.end <= 0.0 {
                            continue;
                        }
                        let Some(r) = block_rect(s.start, s.end, 2) else {
                            continue;
                        };
                        let label = if !s.subtitle.is_empty() {
                            s.subtitle.clone()
                        } else if !s.translation.is_empty() {
                            s.translation.clone()
                        } else if !s.original.is_empty() {
                            s.original.clone()
                        } else {
                            format!("Câu {}", idx + 1)
                        };
                        let selected = matches!(&self.tl_sel, TlSel::Segment(id) if id == &s.id);
                        paint_block(&cp, r, Some(&label), "subtitle", selected);
                        hits.push(TlHit {
                            rect: r,
                            sel: TlSel::Segment(s.id.clone()),
                            start: s.start,
                            tip: block_tip(&label, s.start, s.end),
                        });
                    }
                }
                // Row 3: dubbing segments
                if p.features.dubbing {
                    for s in p.segments.iter() {
                        let ready = !s.audio.is_empty() && s.audio_fingerprint == tts_fingerprint(s);
                        let start = (s.start + s.delay).max(0.0);
                        let len = if s.audio_duration > 0.0 {
                            s.audio_duration
                        } else {
                            (s.end - s.start).max(0.2)
                        };
                        let end = (start + len).max(start + 0.2);
                        let Some(r) = block_rect(start, end, 3) else {
                            continue;
                        };
                        let kind = if ready {
                            "dubbing"
                        } else {
                            "dubbing_missing"
                        };
                        let speech = seg_speech(s);
                        let label = if ready {
                            speech.clone()
                        } else if s.audio.is_empty() {
                            "Chưa có lồng tiếng".to_string()
                        } else {
                            "Cần tạo lại".to_string()
                        };
                        let selected = matches!(&self.tl_sel, TlSel::Segment(id) if id == &s.id);
                        paint_block(&cp, r, Some(&label), kind, selected);
                        let tip_name = if speech.is_empty() {
                            label.clone()
                        } else {
                            speech
                        };
                        hits.push(TlHit {
                            rect: r,
                            sel: TlSel::Segment(s.id.clone()),
                            start,
                            tip: block_tip(
                                &format!("Lồng tiếng · {}", tip_name),
                                start,
                                end,
                            ),
                        });
                    }
                }
                // Row 4: music
                if p.features.music {
                    for m in p.music.iter() {
                        let start = m.start.max(0.0);
                        let end = if m.end > m.start + 0.05 {
                            m.end.min(total_dur).max(start + 0.2)
                        } else {
                            total_dur.max(start + 0.2)
                        };
                        let Some(r) = block_rect(start, end, 4) else {
                            continue;
                        };
                        let selected = matches!(&self.tl_sel, TlSel::Music(id) if id == &m.id);
                        paint_block(&cp, r, Some(&m.name), "music", selected);
                        hits.push(TlHit {
                            rect: r,
                            sel: TlSel::Music(m.id.clone()),
                            start: m.start,
                            tip: block_tip(&m.name, start, end),
                        });
                    }
                }
                // Rows 5..7: layers (overlay / text / image)
                for l in p.layers.iter() {
                    let (row, key, enabled) = match l.kind.as_str() {
                        "overlay" => (5usize, "overlay", p.features.overlay),
                        "text" => (6, "text", p.features.text),
                        "image" => (7, "image", p.features.image),
                        _ => continue,
                    };
                    if !enabled || l.hidden {
                        continue;
                    }
                    if dur > 0.0 && l.start >= total_dur {
                        continue;
                    }
                    let end = if l.end > l.start + 0.05 {
                        l.end.min(total_dur).max(l.start + 0.15)
                    } else {
                        total_dur
                    };
                    let Some(r) = block_rect(l.start, end, row) else {
                        continue;
                    };
                    let selected = matches!(&self.tl_sel, TlSel::Layer(id) if id == &l.id);
                    paint_block(&cp, r, Some(&l.name), key, selected);
                    hits.push(TlHit {
                        rect: r,
                        sel: TlSel::Layer(l.id.clone()),
                        start: l.start,
                        tip: block_tip(&l.name, l.start, end),
                    });
                }

                // Playhead
                let head = self.playhead.clamp(0.0, total_dur);
                let px = crect.left() + (head * pps) as f32;
                if px >= crect.left() - 1.0 && px <= crect.right() + 1.0 {
                    let red = Color32::from_rgb(248, 113, 121);
                    cp.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(px - 0.75, top),
                            Pos2::new(px + 0.75, crect.bottom()),
                        ),
                        0,
                        red,
                    );
                    cp.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(px - 5.0, top),
                            Pos2::new(px + 5.0, top),
                            Pos2::new(px, top + 8.0),
                        ],
                        red,
                        Stroke::NONE,
                    ));
                }

                // Hover: cursor + tooltip (full name + duration)
                if let Some(pos) = resp.hover_pos() {
                    if let Some(h) = hits.iter().rev().find(|h| h.rect.contains(pos)) {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                        let _ = resp.clone().on_hover_text(h.tip.clone());
                    }
                }

                // Chuột phải lên clip video: chọn clip + mở menu cắt/xoá tại chỗ.
                if resp.secondary_clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        if let Some(h) = hits.iter().rev().find(|h| h.rect.contains(pos)) {
                            if let TlSel::VideoClip(id) = &h.sel {
                                let t = ((pos.x - crect.left()) / crect.width())
                                    .clamp(0.0, 1.0) as f64
                                    * total_dur;
                                let t = t.clamp(0.0, total_dur);
                                self.playhead = t;
                                self.playing = false;
                                self.last_tick = Instant::now();
                                self.tl_sel = TlSel::VideoClip(id.clone());
                                self.video_ctx = Some((pos, id.clone(), t));
                            }
                        }
                    }
                }

                // Interactions: click a block to select + jump to its start; click/drag empty area to seek.
                if resp.clicked() || resp.dragged() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let hit = if resp.clicked() {
                            hits.iter()
                                .rev()
                                .find(|h| h.rect.contains(pos))
                                .map(|h| (h.sel.clone(), h.start))
                        } else {
                            None
                        };
                        if let Some((sel, start)) = hit {
                            let t = match &sel {
                                TlSel::VideoClip(_) => {
                                    (((pos.x - crect.left()) / crect.width()).clamp(0.0, 1.0)
                                        as f64
                                        * total_dur)
                                        .clamp(0.0, total_dur)
                                }
                                _ => start.clamp(0.0, total_dur),
                            };
                            self.playhead = t;
                            self.playing = false;
                            self.last_tick = Instant::now();
                            match sel {
                                TlSel::VideoClip(id) => {
                                    self.tl_sel = TlSel::VideoClip(id);
                                }
                                TlSel::Segment(id) => {
                                    self.selected_segment = Some(id.clone());
                                    self.tl_sel = TlSel::Segment(id);
                                }
                                TlSel::Layer(id) => {
                                    self.selected_layer = Some(id.clone());
                                    self.tl_sel = TlSel::Layer(id);
                                }
                                TlSel::Music(id) => {
                                    self.tl_sel = TlSel::Music(id);
                                }
                                TlSel::None => {}
                            }
                        } else {
                            let ratio = ((pos.x - crect.left()) / crect.width())
                                .clamp(0.0, 1.0) as f64;
                            self.playhead = ratio * total_dur;
                            self.playing = false;
                            self.last_tick = Instant::now();
                            if let Some(seg) = p
                                .segments
                                .iter()
                                .find(|s| self.playhead >= s.start && self.playhead <= s.end)
                            {
                                self.selected_segment = Some(seg.id.clone());
                                self.tl_sel = TlSel::Segment(seg.id.clone());
                            }
                        }
                    }
                }
            });
        let scroll_y = scroll_out.state.offset().y;

        // ---- fixed label column, vertically synced with the chart scroll ----
        {
            let mut labels =
                region_ui(&mut region, label_rect, "tl_labels", Layout::top_down(Align::Min));
            let lp = labels.painter().clone();
            lp.rect_filled(label_rect, 0, theme::panel());
            let base_top = label_rect.top() - scroll_y;
            let head_bottom = base_top + RULER_H;
            if head_bottom > label_rect.top() + 1.0 && base_top < label_rect.bottom() {
                let hg = lp.layout_no_wrap(
                    "TRACK".to_owned(),
                    theme::font_semibold(12.0),
                    theme::muted(),
                );
                lp.galley(
                    Pos2::new(
                        label_rect.left() + 14.0,
                        base_top + RULER_H * 0.5 - hg.size().y / 2.0,
                    ),
                    hg,
                    theme::muted(),
                );
                lp.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(label_rect.left(), head_bottom - 1.0),
                        Pos2::new(label_rect.right() - 1.0, head_bottom),
                    ),
                    0,
                    theme::line(),
                );
            }
            for (i, (ic, name, dot)) in tracks.iter().enumerate() {
                let y = base_top + RULER_H + ROW_POS[i] as f32 * TRACK_H;
                if y + TRACK_H < label_rect.top() - 2.0 || y > label_rect.bottom() + 2.0 {
                    continue;
                }
                let cy = y + TRACK_H * 0.5;
                lp.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(label_rect.left(), y + TRACK_H - 1.0),
                        Pos2::new(label_rect.right() - 1.0, y + TRACK_H),
                    ),
                    0,
                    theme::line(),
                );
                if cy >= label_rect.top() - 8.0 && cy <= label_rect.bottom() + 8.0 {
                    sh::paint_icon_center(
                        &mut labels,
                        *ic,
                        Pos2::new(label_rect.left() + 18.0, cy),
                        14.5,
                        *dot,
                        1.9,
                    );
                    lp.text(
                        Pos2::new(label_rect.left() + 34.0, cy),
                        Align2::LEFT_CENTER,
                        *name,
                        theme::font_medium(12.0),
                        theme::text(),
                    );
                }
            }
            lp.rect_filled(
                Rect::from_min_max(
                    Pos2::new(label_rect.right() - 1.0, label_rect.top()),
                    Pos2::new(label_rect.right(), label_rect.bottom()),
                ),
                0,
                theme::line(),
            );
        }
    }

    /// Menu chuột phải trên clip video ở track Video (cắt / xoá các kiểu tại chỗ).
    fn video_ctx_menu(&mut self, ctx: &Context, p: &mut Project) {
        let Some((pos, clip_id, t)) = self.video_ctx.clone() else {
            return;
        };
        let clips = p.effective_video_clips();
        let Some(ci) = clips.iter().position(|c| c.id == clip_id) else {
            self.video_ctx = None;
            return;
        };
        let (ts, te) = crate::model::clip_timeline_range(&clips, ci);
        let mut action: Option<&'static str> = None;
        let mut close = false;
        let max_x = (ctx.content_rect().right() - 240.0).max(8.0);
        let max_y = (ctx.content_rect().bottom() - 300.0).max(8.0);
        let menu_pos = Pos2::new(pos.x.min(max_x).max(8.0), pos.y.min(max_y).max(8.0));
        let area = egui::Area::new(Id::new("video_ctx_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu_pos)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(theme::panel())
                    .stroke(Stroke::new(1.0, theme::line()))
                    .corner_radius(8)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.set_min_width(224.0);
                        ui.label(
                            RichText::new(format!(
                                "Clip video {} · {} → {}",
                                ci + 1,
                                format_time(ts),
                                format_time(te)
                            ))
                            .size(12.0)
                            .color(theme::muted()),
                        );
                        ui.separator();
                        let can_split = t > ts + 0.05 && t < te - 0.05;
                        if ui
                            .add_enabled(
                                can_split,
                                egui::Button::new("Cắt clip tại vị trí này"),
                            )
                            .clicked()
                        {
                            action = Some("split");
                        }
                        if ui.button("Xoá đoạn video này (ripple)").clicked() {
                            action = Some("delete");
                        }
                        let can_left = t > ts + 0.05;
                        let can_right = t < te - 0.05;
                        if ui
                            .add_enabled(
                                can_left,
                                egui::Button::new("Xoá từ đầu clip đến đây"),
                            )
                            .clicked()
                        {
                            action = Some("del_left");
                        }
                        if ui
                            .add_enabled(
                                can_right,
                                egui::Button::new("Xoá từ đây đến cuối clip"),
                            )
                            .clicked()
                        {
                            action = Some("del_right");
                        }
                        if ui.button("Nhân bản clip").clicked() {
                            action = Some("dup");
                        }
                    });
            });
        if let Some(act) = action {
            self.tl_sel = TlSel::VideoClip(clip_id.clone());
            self.playhead = t.clamp(0.0, p.timeline_duration().max(0.0));
            match act {
                "split" => {
                    if let Some(nid) = crate::model::split_video_clip_at(p, t) {
                        self.tl_sel = TlSel::VideoClip(nid);
                        self.video.reset();
                        self.video_clip_index = None;
                        self.toast("Đã cắt clip video tại vị trí này");
                    } else {
                        self.toast_err("Không thể cắt tại vị trí này");
                    }
                }
                "delete" => self.delete_selected_video_clip(p),
                "del_left" => self.tl_video_delete_before_playhead(p),
                "del_right" => self.tl_video_delete_after_playhead(p),
                "dup" => {
                    if let Some(nid) = crate::model::duplicate_video_clip_after(p, &clip_id) {
                        self.tl_sel = TlSel::VideoClip(nid);
                        self.after_video_edit(p);
                        self.toast("Đã nhân bản clip video");
                    }
                }
                _ => {}
            }
            close = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary)) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area.response.rect.contains(pos) && action.is_none() {
                    close = true;
                }
            }
        }
        if close {
            self.video_ctx = None;
        }
    }

    fn feature_menu_shell(&mut self, ctx: &Context, p: &mut Project) {
        if !self.feature_menu {
            return;
        }
        let anchor = ctx.content_rect().right_top() + Vec2::new(-320.0, 60.0);
        let mut close = false;
        let area_resp = egui::Area::new(Id::new("feature_menu_v2"))
            .order(egui::Order::Foreground)
            .fixed_pos(anchor)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(theme::panel())
                    .stroke(Stroke::new(1.0, theme::line()))
                    .corner_radius(12)
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(232.0);
                        ui.label(
                            RichText::new("Tính năng của project")
                                .font(theme::font_semibold(13.5))
                                .color(theme::text()),
                        );
                        ui.add_space(4.0);
                        for (key, label) in FEATURE_LIST {
                            let mut on = p.features.get(key);
                            if ui.checkbox(&mut on, label).changed() {
                                if let Some(f) = p.features.get_mut(key) {
                                    *f = on;
                                }
                                if !on {
                                    let tab_key = match self.tab {
                                        Tab::Recognition => "recognition",
                                        Tab::Translation => "translation",
                                        Tab::Subtitle => "subtitle",
                                        Tab::Dubbing => "dubbing",
                                        _ => "",
                                    };
                                    if tab_key == key {
                                        self.tab = Tab::Design;
                                    }
                                }
                            }
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Tắt tính năng vẫn giữ nguyên dữ liệu.")
                                .font(theme::font(12.0))
                                .color(theme::muted()),
                        );
                        let (line_rect, _) = ui
                            .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                        ui.painter().rect_filled(line_rect, 0, theme::line());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if icons::btn_small(ui, Some(Ic::Bookmark), "Preset thiết kế", Btn::Soft)
                            {
                                self.presets = self.db.list_presets().unwrap_or_default();
                                self.show_presets = true;
                                close = true;
                            }
                            if icons::btn_small(ui, Some(Ic::ListChecks), "Lịch sử tác vụ", Btn::Soft)
                            {
                                self.show_jobs = true;
                                close = true;
                            }
                        });
                    });
            });
        if close {
            self.feature_menu = false;
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.feature_menu = false;
            return;
        }
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if pos.y > 56.0 && !area_resp.response.rect.contains(pos) {
                    self.feature_menu = false;
                }
            }
        }
    }
}



