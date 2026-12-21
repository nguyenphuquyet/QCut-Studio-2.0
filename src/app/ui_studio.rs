use std::fs;
use std::time::Instant;

use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, CursorIcon, Frame, Id, Layout, Margin,
    PointerButton, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder, Vec2,
};

use super::ui_shell as sh;
use super::ui_shell::TextEditMenuExt;
use serde_json::json;
use super::{
    note, preview_subtitle_text, texture_from_bytes, App, DragHandle, LayerDrag, OcrDrag,
    OcrDragMode, RightTab, Tab, TlSel,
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

const RULER_H: f32 = 26.0;
const TRACK_H: f32 = 32.0;
const TRACK_COUNT: usize = 8;
const GRID_H: f32 = RULER_H + TRACK_H * TRACK_COUNT as f32;
const LABEL_W: f32 = 156.0;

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
                    Color32::from_rgba_unmultiplied(37, 64, 112, 235),
                    Color32::from_rgb(96, 165, 250),
                    Color32::from_rgb(219, 234, 254),
                )
            } else {
                (
                    Color32::from_rgb(219, 234, 254),
                    Color32::from_rgb(147, 197, 253),
                    Color32::from_rgb(30, 64, 175),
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
                    Color32::from_rgb(204, 251, 241),
                    Color32::from_rgb(94, 190, 170),
                    Color32::from_rgb(17, 94, 89),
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
                    Color32::from_rgb(254, 243, 199),
                    Color32::from_rgb(232, 172, 68),
                    Color32::from_rgb(120, 53, 15),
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
                    Color32::from_rgb(219, 234, 254),
                    Color32::from_rgb(96, 165, 250),
                    Color32::from_rgb(30, 64, 175),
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
                    Color32::from_rgb(238, 241, 247),
                    Color32::from_rgb(174, 184, 202),
                    Color32::from_rgb(86, 98, 120),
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
                    Color32::from_rgb(224, 231, 255),
                    Color32::from_rgb(129, 155, 250),
                    Color32::from_rgb(30, 58, 138),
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
                    Color32::from_rgb(226, 236, 255),
                    Color32::from_rgb(142, 176, 250),
                    Color32::from_rgb(30, 64, 175),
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
                    Color32::from_rgb(254, 243, 199),
                    Color32::from_rgb(214, 180, 110),
                    Color32::from_rgb(113, 63, 18),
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
                    Color32::from_rgb(207, 250, 254),
                    Color32::from_rgb(112, 186, 204),
                    Color32::from_rgb(21, 94, 117),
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
    painter.rect_filled(r, CornerRadius::same(5), fill);
    painter.rect_stroke(
        r,
        CornerRadius::same(5),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if selected {
        painter.rect_stroke(
            r,
            CornerRadius::same(5),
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
        if matches!(self.tab, Tab::Design | Tab::Music) {
            self.tab = Tab::Recognition;
        }
        let full = ui.available_rect_before_wrap();
        if full.width() < 10.0 || full.height() < 10.0 {
            return;
        }
        ui.painter().rect_filled(full, 0, theme::bg());

        // ---- single 48px header panel (Frame has no stroke/top border; one divider drawn at its bottom) ----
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

        // ---- vertical partition: body / timeline (180..480, default 260) ----
        let min_body = 140.0_f32;
        let max_tl = (full.height() - min_body).max(80.0);
        let tl_h = self.timeline_h.clamp(180.0, 480.0).min(max_tl);
        let timeline = Rect::from_min_max(
            Pos2::new(full.left(), full.bottom() - tl_h),
            full.right_bottom(),
        );
        let body = Rect::from_min_max(
            full.min,
            Pos2::new(full.right(), timeline.top()),
        );

        // ---- horizontal partition: left (300..460) / preview / right (300..460) ----
        let mut left_w = self.left_w.clamp(300.0, 460.0);
        let mut right_w = self.right_w.clamp(300.0, 460.0);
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

        self.timeline_shell(ui, ctx, p, timeline);
        self.left_shell(ui, ctx, p, left);
        self.right_shell(ui, ctx, p, right);
        self.stage_shell(ui, ctx, p, center);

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
                self.left_w = (pos.x - full.left()).clamp(300.0, 460.0);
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
                self.right_w = (full.right() - pos.x).clamp(300.0, 460.0);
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
                self.timeline_h = (full.bottom() - pos.y).clamp(180.0, 480.0);
            }
        }

        self.jobs_modal(ctx, p);
        self.feature_menu_shell(ctx, p);
    }

    fn header_shell(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project, rect: Rect) {
        // Header surface (the single divider line is painted at the end, above hover fills).
        ui.painter().rect_filled(rect, 0, theme::panel());
        if rect.width() < 40.0 || rect.height() < 10.0 {
            return;
        }

        // Empty titlebar strip: drag moves the window, double-click maximizes/restores.
        // Registered before child widgets so buttons/labels/tabs win hit-test ties (later = topmost).
        let drag_resp = ui.interact(
            rect,
            Id::new("studio_titlebar_drag"),
            Sense::click_and_drag(),
        );
        sh::titlebar_drag_handle(ctx, &drag_resp);

        let narrow = rect.width() < 900.0;
        let compact_tabs = rect.width() < 1200.0;

        // ---- caption buttons: 3 x 46x32, flush right, vertically centered ----
        // On macOS the native-style traffic lights live on the left instead, so
        // the right tool cluster can use the full width of the header.
        let mac = sh::is_macos();
        const WIN_W: f32 = 138.0;
        let win_rect = Rect::from_min_max(
            Pos2::new(rect.right() - WIN_W, rect.top()),
            rect.right_bottom(),
        );
        if mac {
            let lights_rect = Rect::from_min_size(
                rect.min,
                Vec2::new(sh::MAC_TITLE_INSET, rect.height()),
            );
            let mut lights_ui = region_ui(
                ui,
                lights_rect,
                "hdr_mac_traffic_lights",
                Layout::left_to_right(Align::Center),
            );
            sh::window_controls(&mut lights_ui, lights_rect);
        } else {
            let mut win_ui = region_ui(
                ui,
                win_rect,
                "hdr_win_controls",
                Layout::left_to_right(Align::Center),
            );
            sh::window_controls(&mut win_ui, win_rect);
        }

        // Thin vertical divider (20px tall, centered) between app tools and window buttons.
        let sep_gap = if narrow { 5.0 } else { 7.0 };
        let win_w = if mac { 0.0 } else { WIN_W };
        let sep_x = rect.right() - win_w - sep_gap;
        if !mac {
            let sep_h = 20.0_f32.min(rect.height());
            ui.painter().rect_filled(
                Rect::from_min_size(
                    Pos2::new(sep_x, rect.center().y - sep_h * 0.5),
                    Vec2::new(1.0, sep_h),
                ),
                0,
                theme::line(),
            );
        }

        // ---- right tool cluster (fixed budget, packed right-to-left) ----
        let tools_w = if narrow { 278.0 } else { 304.0 };
        let tools_right = sep_x - if mac { 0.0 } else { sep_gap };
        let tools_left = tools_right - tools_w;
        let right_rect = Rect::from_min_max(
            Pos2::new(tools_left.max(rect.left()), rect.top()),
            Pos2::new(tools_right.max(rect.left()), rect.bottom()),
        );
        {
            let mut rt = region_ui(ui, right_rect, "hdr_right", Layout::right_to_left(Align::Center));
            rt.spacing_mut().item_spacing.x = if narrow { 2.0 } else { 4.0 };
            let icon_sz = if narrow { 16.0 } else { 17.0 };
            let dark = theme::is_dark();
            if icons::icon_btn(
                &mut rt,
                if dark { Ic::Sun } else { Ic::Moon },
                icon_sz,
                false,
                true,
                if dark {
                    "Chuyển giao diện sáng"
                } else {
                    "Chuyển giao diện tối"
                },
            ) {
                theme::toggle(&self.db.root, ctx);
            }
            if icons::icon_btn(&mut rt, Ic::Settings2, icon_sz, false, true, "Cài đặt") {
                self.open_settings(None);
            }
            if icons::icon_btn(
                &mut rt,
                Ic::SlidersHorizontal,
                icon_sz,
                self.feature_menu,
                true,
                "Tính năng của project",
            ) {
                self.feature_menu = !self.feature_menu;
            }
            let active_jobs = self
                .jobs
                .iter()
                .filter(|j| j.status == "queued" || j.status == "processing")
                .count();
            if sh::icon_badge_btn(
                &mut rt,
                Ic::ListChecks,
                self.show_jobs,
                true,
                "Hàng đợi tác vụ",
                Some(active_jobs),
            ) {
                self.show_jobs = !self.show_jobs;
            }
            if icons::icon_btn(
                &mut rt,
                Ic::RotateCcwClock,
                icon_sz,
                false,
                true,
                "Lịch sử phiên bản",
            ) {
                self.versions = self.db.list_versions(&p.id).unwrap_or_default();
                self.versions_for = p.id.clone();
                self.show_versions = true;
            }
            sh::v_divider(&mut rt);
            let save_tip = if mac {
                "Lưu dự án (⌘S)"
            } else {
                "Lưu dự án (Ctrl+S)"
            };
            if icons::icon_btn(&mut rt, Ic::Save, icon_sz, false, true, save_tip) {
                if self.save_current(p, true) {
                    self.toast("Đã lưu dự án");
                }
            }
            let redo_enabled = !self.redo.is_empty();
            if icons::icon_btn(&mut rt, Ic::Redo2, icon_sz, false, redo_enabled, "Làm lại") {
                if let Some(next) = self.redo.pop() {
                    let cur = p.clone();
                    self.undo.push(cur);
                    *p = next;
                    self.skip_history = true;
                }
            }
            let undo_enabled = !self.undo.is_empty();
            if icons::icon_btn(&mut rt, Ic::Undo2, icon_sz, false, undo_enabled, "Hoàn tác") {
                if let Some(prev) = self.undo.pop() {
                    let cur = p.clone();
                    self.redo.push(cur);
                    *p = prev;
                    self.skip_history = true;
                }
            }
        }

        // ---- workflow steps ----
        let mut steps: Vec<(Tab, Ic, &str)> = Vec::new();
        if p.features.recognition {
            steps.push((Tab::Recognition, Ic::AudioLines, "Nhận dạng"));
        }
        if p.features.translation {
            steps.push((Tab::Translation, Ic::Languages, "Dịch"));
        }
        if p.features.subtitle {
            steps.push((Tab::Subtitle, Ic::Captions, "Phụ đề"));
        }
        if p.features.dubbing {
            steps.push((Tab::Dubbing, Ic::MicVocal, "Lồng tiếng"));
        }
        steps.push((Tab::Export, Ic::Download, "Xuất"));

        let step_font = theme::font_medium(13.0);
        let full_steps_w: f32 = steps
            .iter()
            .map(|(_, _, label)| {
                24.0 + 16.0
                    + 7.0
                    + ui.painter()
                        .layout_no_wrap((*label).to_owned(), step_font.clone(), theme::text())
                        .size()
                        .x
            })
            .sum::<f32>()
            + 6.0 * (steps.len().saturating_sub(1)) as f32;
        let compact_steps_w =
            32.0 * steps.len() as f32 + 6.0 * (steps.len().saturating_sub(1)) as f32;

        // ---- left cluster geometry ----
        let pad_l = if mac {
            sh::MAC_TITLE_INSET + if narrow { 10.0 } else { 12.0 }
        } else if narrow {
            10.0
        } else {
            12.0
        };
        let gap = if narrow { 6.0 } else { 8.0 };
        let right_edge = right_rect.left() - 8.0;
        let back_w = 31.0_f32;
        let logo_w = 32.0_f32;
        let fixed_left = pad_l + back_w + gap + logo_w + gap;
        let div_before = if narrow { 10.0 } else { 24.0 };
        let div_after = if narrow { 8.0 } else { 12.0 };
        let div_zone = div_before + 1.0 + div_after;
        let use_compact = compact_tabs || fixed_left + div_zone + full_steps_w > right_edge;
        let steps_w = if use_compact {
            compact_steps_w
        } else {
            full_steps_w
        };
        let name_space = right_edge - fixed_left - div_zone - steps_w;
        let capacity = name_space.clamp(0.0, 220.0);
        let show_name = capacity >= 60.0;
        let name_w = if show_name {
            if self.header_rename {
                capacity
            } else {
                let probe = if p.name.trim().is_empty() {
                    "Tên dự án".to_string()
                } else {
                    p.name.clone()
                };
                let tw = ui
                    .painter()
                    .layout_no_wrap(probe, theme::font_medium(14.0), theme::text())
                    .size()
                    .x;
                (tw + 6.0).clamp(104.0, 220.0).min(capacity)
            }
        } else {
            0.0
        };

        let mut x = rect.left() + pad_l;

        // Back button.
        {
            let back_rect = Rect::from_min_size(
                Pos2::new(x, rect.center().y - 17.0),
                Vec2::new(back_w, 34.0),
            );
            let mut bk = region_ui(ui, back_rect, "hdr_back", Layout::left_to_right(Align::Center));
            if icons::icon_btn(&mut bk, Ic::ArrowLeft, 17.0, false, true, "Về danh sách dự án") {
                self.pending_back = true;
            }
        }
        x += back_w + gap;

        // App icon / project thumbnail 32x32.
        let logo_rect = Rect::from_center_size(
            Pos2::new(x + logo_w * 0.5, rect.center().y),
            Vec2::splat(logo_w),
        );
        ui.painter().rect(
            logo_rect,
            CornerRadius::same(9),
            theme::accent_soft(),
            Stroke::new(1.0, theme::accent_line()),
            StrokeKind::Inside,
        );
        if let Some(tex) = self.logo_tex.clone() {
            let sz = tex.resolution_vec2();
            if sz.x > 0.0 && sz.y > 0.0 {
                let s = (20.0 / sz.x).min(20.0 / sz.y);
                let r = Rect::from_center_size(logo_rect.center(), sz * s);
                ui.painter().image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        } else {
            sh::paint_icon_center(
                ui,
                Ic::Clapperboard,
                logo_rect.center(),
                18.0,
                theme::accent(),
                1.9,
            );
        }
        x += logo_w + gap;

        // Project name (max 220px, truncated with hover tooltip) + save status.
        if show_name {
            let col_rect = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(name_w, rect.height()));
            let mut pj = region_ui(ui, col_rect, "hdr_project", Layout::top_down(Align::Min));
            pj.set_width(name_w);
            pj.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
            let title_font = theme::font_medium(14.0);
            let status_font = theme::font_medium(12.0);
            let title_h = if self.header_rename {
                pj.spacing().interact_size.y
            } else {
                pj.ctx().fonts_mut(|f| f.row_height(&title_font))
            };
            let status_h = pj.ctx().fonts_mut(|f| f.row_height(&status_font)).max(16.0);
            let content_h = title_h + 1.0 + status_h;
            pj.add_space(((col_rect.height() - content_h) * 0.5).max(0.0));
            if self.header_rename {
                let resp = TextEdit::singleline(&mut p.name)
                    .id(Id::new("header_project_name_edit"))
                    .frame(Frame::NONE)
                    .margin(Margin {
                        left: 0,
                        right: 0,
                        top: 0,
                        bottom: 0,
                    })
                    .font(theme::font_medium(14.0))
                    .text_color(theme::text())
                    .desired_width(name_w)
                    .hint_text("Tên dự án")
                    .show_ctx(&mut pj);
                if !resp.has_focus() {
                    resp.request_focus();
                }
                if resp.lost_focus() || pj.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.header_rename = false;
                }
            } else {
                let empty = p.name.trim().is_empty();
                let shown = if empty { "(Chưa đặt tên)" } else { p.name.as_str() };
                let full = if empty {
                    "(Chưa đặt tên)".to_string()
                } else {
                    p.name.clone()
                };
                let resp = pj
                    .add(
                        egui::Label::new(
                            RichText::new(shown)
                                .font(theme::font_medium(14.0))
                                .color(if empty { theme::muted() } else { theme::text() }),
                        )
                        .truncate()
                        .sense(Sense::click()),
                    )
                    .on_hover_text(full);
                if resp.double_clicked() {
                    self.header_rename = true;
                }
            }
            let dirty = self.saved_project.as_ref() != Some(&*p);
            pj.allocate_ui_with_layout(
                Vec2::new(name_w, status_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    sh::paint_icon_center(
                        ui,
                        if dirty { Ic::FileClock } else { Ic::CircleCheck },
                        ir.center(),
                        12.0,
                        if dirty { theme::warn() } else { theme::ok() },
                        1.9,
                    );
                    ui.label(
                        RichText::new(if dirty { "Chưa lưu" } else { "Đã lưu" })
                            .font(status_font)
                            .color(if dirty { theme::warn() } else { theme::ok() }),
                    );
                },
            );
            x += name_w;
        }

        // 24px gap + thin vertical divider + tabs (left-aligned, never centered by offset).
        let div_x = x + div_before;
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(div_x, rect.top() + 14.0),
                Vec2::new(1.0, (rect.height() - 28.0).max(0.0)),
            ),
            0,
            theme::line(),
        );
        let tabs_x = div_x + 1.0 + div_after;
        let steps_avail = (right_edge - tabs_x).max(0.0);
        let steps_rect = Rect::from_min_size(
            Pos2::new(tabs_x, rect.top()),
            Vec2::new(steps_w.min(steps_avail), rect.height()),
        );
        if steps_rect.width() > 4.0 {
            let mut st = region_ui(ui, steps_rect, "hdr_steps", Layout::left_to_right(Align::Center));
            st.spacing_mut().item_spacing.x = 6.0;
            for (t, ic, label) in steps {
                let active = self.tab == t;
                let clicked = if use_compact {
                    sh::nav_step_compact(&mut st, ic, label, active)
                } else {
                    sh::nav_step(&mut st, ic, label, active)
                };
                if clicked {
                    self.tab = t;
                }
            }
        }

        // Single thin divider at the bottom edge of the header, painted last so hover fills
        // and buttons never cover it.
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left(), rect.bottom() - 1.0),
                Vec2::new(rect.width(), 1.0),
            ),
            0,
            theme::line(),
        );
    }

    fn left_shell(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project, rect: Rect) {
        let mut region = region_ui(ui, rect, "studio_left", Layout::top_down(Align::Min));
        region.painter().rect_filled(rect, 0, theme::panel());
        region.painter().rect_filled(
            Rect::from_min_max(
                Pos2::new(rect.right() - 1.0, rect.top()),
                rect.right_bottom(),
            ),
            0,
            theme::line(),
        );
        let banner = self.progress_banner();
        let footer_h = if banner.is_some() { 94.0_f32 } else { 58.0_f32 };
        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 20.0, rect.top() + 12.0),
            // The solid scroll bar reserves its own width inside the ScrollArea
            // (10 px inner gap + 8 px bar + 2 px outer gap), so the ScrollArea
            // can reach the panel edge and the bar sits ~2 px from it.
            Pos2::new(
                rect.right() - 4.0,
                (rect.bottom() - footer_h).max(rect.top() + 40.0),
            ),
        );
        if content.width() < 40.0 || content.height() < 30.0 {
            return;
        }
        let mut c = region_ui(&mut region, content, "left_content", Layout::top_down(Align::Min));
        ScrollArea::vertical()
                    .id_salt("studio_left_scroll")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(&mut c, |ui| {
                        // Gutter an toàn 10px bên phải để viền nút/khung không bị clip.
                        let w = (ui.available_width() - 10.0).max(120.0);
                        ui.set_width(w);
                        ui.set_max_width(w);
                        ui.add_space(4.0);
                        let (step, title, desc) = match self.tab {
                            Tab::Translation => (
                                "Bước 2/4",
                                "Dịch phụ đề",
                                "Dịch theo ngữ cảnh toàn bộ file phụ đề.",
                            ),
                            Tab::Subtitle => (
                                "Bước 3/4",
                                "Phụ đề",
                                "Chỉnh nội dung, thời gian và hiển thị phụ đề.",
                            ),
                            Tab::Dubbing => (
                                "Bước 4/4",
                                "Lồng tiếng",
                                "Tạo giọng đọc cho từng câu phụ đề.",
                            ),
                            Tab::Export => (
                                "Xuất bản",
                                "Xuất video",
                                "Thiết lập định dạng và kết xuất video.",
                            ),
                            _ => (
                                "Bước 1/4",
                                "Nhận dạng",
                                "Tạo phụ đề từ âm thanh hoặc chữ trên hình.",
                            ),
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title)
                                        .font(theme::font_semibold(17.0))
                                        .color(theme::text()),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(step)
                                        .font(theme::font_medium(11.0))
                                        .color(theme::muted()),
                                )
                                .wrap(),
                            );
                        });
                        ui.add_space(2.0);
                        note(ui, desc, theme::muted(), 11.5);
                        ui.add_space(10.0);
                        ui.set_width(ui.available_width());
                        match self.tab {
                            Tab::Recognition => self.tab_recognition(ui, ctx, p),
                            Tab::Translation => self.tab_translation(ui, ctx, p),
                            Tab::Subtitle => self.tab_subtitle(ui, ctx, p),
                            Tab::Dubbing => self.tab_dubbing(ui, ctx, p),
                            Tab::Export => self.tab_export(ui, ctx, p),
                            _ => self.tab_recognition(ui, ctx, p),
                        }
                        ui.add_space(20.0);
                    });

        // ---- pinned footer: progress + important action ----
        let footer_top = rect.bottom() - footer_h;
        region.painter().rect_filled(
            Rect::from_min_max(
                Pos2::new(rect.left(), footer_top),
                Pos2::new(rect.right() - 1.0, footer_top + 1.0),
            ),
            0,
            theme::line(),
        );
        let footer_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 20.0, footer_top + 9.0),
            Pos2::new(rect.right() - 22.0, rect.bottom() - 8.0),
        );
        let mut pin_primary = false;
        {
            let mut f = region_ui(&mut region, footer_rect, "left_footer", Layout::top_down(Align::Min));
            f.set_width(footer_rect.width());
            f.set_max_width(footer_rect.width());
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
                let (bar_rect, _) = f.allocate_exact_size(
                    Vec2::new(f.available_width(), 8.0),
                    Sense::hover(),
                );
                f.painter()
                    .rect_filled(bar_rect, CornerRadius::same(4), theme::panel3());
                let fw = bar_rect.width() * frac.clamp(0.0, 1.0);
                if fw > 0.5 {
                    let fill = Rect::from_min_size(
                        bar_rect.min,
                        Vec2::new(fw.max(6.0).min(bar_rect.width()), bar_rect.height()),
                    );
                    f.painter()
                        .rect_filled(fill, CornerRadius::same(4), theme::accent());
                }
                f.add_space(2.0);
            }
            let (primary_ic, primary_label) = match self.tab {
                Tab::Translation => (Ic::Languages, "Dịch toàn bộ (AI)".to_string()),
                Tab::Subtitle => (Ic::Captions, "Lưu phụ đề".to_string()),
                Tab::Dubbing => (
                    Ic::MicVocal,
                    "Tạo lồng tiếng (tất cả câu còn thiếu)".to_string(),
                ),
                Tab::Export => (Ic::Download, "Xuất video".to_string()),
                _ => (
                    Ic::AudioLines,
                    if p.recognition_engine == "rapidocr" {
                        "Bắt đầu quét OCR".to_string()
                    } else {
                        "Bắt đầu nhận dạng Whisper".to_string()
                    },
                ),
            };
            if icons::btn_full(
                &mut f,
                Some(primary_ic),
                &primary_label,
                icons::Btn::Primary,
                30.0,
            ) {
                pin_primary = true;
            }
        }
        if pin_primary {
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
                    if self.save_current(p, true) {
                        self.toast("Đã lưu dự án và phụ đề");
                    }
                }
                Tab::Dubbing => {
                    if p.segments.is_empty() {
                        self.toast_err("Chưa có câu phụ đề để lồng tiếng.");
                    } else {
                        self.enqueue_for(p, "dubbing", json!({"ids": []}));
                    }
                }
                Tab::Export => {
                    if p.media.is_none() {
                        self.toast_err("Hãy nhập media trước khi xuất video.");
                    } else {
                        let payload = json!({ "options": self.export.clone() });
                        self.enqueue_for(p, "export", payload);
                    }
                }
                _ => {}
            }
        }
    }
}

impl App {
    fn right_shell(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project, rect: Rect) {
        let mut region = region_ui(ui, rect, "studio_right", Layout::top_down(Align::Min));
        region.painter().rect_filled(rect, 0, theme::panel());
        region.painter().rect_filled(
            Rect::from_min_max(
                Pos2::new(rect.left(), rect.top()),
                Pos2::new(rect.left() + 1.0, rect.bottom()),
            ),
            0,
            theme::line(),
        );
        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 20.0, rect.top() + 12.0),
            Pos2::new(rect.right() - 4.0, rect.bottom() - 12.0),
        );
        if content.width() < 40.0 || content.height() < 30.0 {
            return;
        }
        let mut c = region_ui(&mut region, content, "right_content", Layout::top_down(Align::Min));
        ScrollArea::vertical()
                    .id_salt("studio_right_scroll")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(&mut c, |ui| {
                        // Gutter an toàn 10px bên phải để viền nút/khung không bị clip.
                        let w = (ui.available_width() - 10.0).max(120.0);
                        ui.set_width(w);
                        ui.set_max_width(w);
                        ui.add_space(8.0);
                        self.right_tabs_ui(ui, p);
                        ui.add_space(12.0);
                        match self.right_tab {
                            RightTab::Design => self.right_design_ui(ui, p),
                            RightTab::Music => self.tab_music(ui, ctx, p),
                        }
                        ui.add_space(16.0);
                    });
    }

    fn right_tabs_ui(&mut self, ui: &mut Ui, p: &Project) {
        let w = ui.available_width();
        Frame::new()
            .fill(theme::panel2())
            .stroke(Stroke::new(1.0, theme::line()))
            .corner_radius(10)
            .inner_margin(Margin::same(3))
            .show(ui, |ui| {
                ui.set_width((w - 6.0).max(60.0));
                let inner = ui.available_width();
                let tw = (((inner - 2.0) / 2.0).floor() - 1.0).max(40.0);
                let mut next: Option<RightTab> = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if sh::segment_tab(
                        ui,
                        "right_design",
                        Ic::Layers,
                        "Bố cục & hiệu ứng",
                        self.right_tab == RightTab::Design,
                        None,
                        tw,
                    ) {
                        next = Some(RightTab::Design);
                    }
                    if sh::segment_tab(
                        ui,
                        "right_music",
                        Ic::ListMusic,
                        "Nhạc nền",
                        self.right_tab == RightTab::Music,
                        Some(p.music.len()),
                        tw,
                    ) {
                        next = Some(RightTab::Music);
                    }
                });
                if let Some(t) = next {
                    self.right_tab = t;
                }
            });
    }
    fn right_design_ui(&mut self, ui: &mut Ui, p: &mut Project) {
        let avail = ui.available_width();
        ui.add(
            egui::Label::new(
                RichText::new("Thiết kế video")
                    .font(theme::font_semibold(17.0))
                    .color(theme::text()),
            )
            .wrap(),
        );
        ui.add_space(1.0);
        ui.add(
            egui::Label::new(
                RichText::new("Thêm lớp, tinh chỉnh bố cục và hiệu ứng.")
                    .font(theme::font(12.0))
                    .color(theme::muted()),
            )
            .wrap(),
        );
        ui.add_space(10.0);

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

        ui.add_space(10.0);
        self.design_inspector(ui, p);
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

        // ---- responsive bars ----
        let wide_top = rect.width() >= 400.0;
        let top_h = if rect.width() < 320.0 { 38.0 } else { 44.0 };
        let status_h = if rect.width() < 260.0 { 28.0 } else { 32.0 };
        let top_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), top_h));
        let status_rect = Rect::from_min_max(
            Pos2::new(rect.left(), rect.bottom() - status_h),
            rect.right_bottom(),
        );
        let host = Rect::from_min_max(
            Pos2::new(rect.left(), top_rect.bottom()),
            Pos2::new(rect.right(), status_rect.top().max(top_rect.bottom())),
        );

        let dur = p.media.as_ref().map(|m| m.duration).unwrap_or(0.0).max(0.0);
        let cw = p.canvas.width.max(1.0) as f32;
        let ch = p.canvas.height.max(1.0) as f32;
        let pad_x = if host.width() < 320.0 { 16.0 } else { 56.0 };
        let pad_y = if host.height() < 220.0 { 16.0 } else { 40.0 };
        let fit = (((host.width() - pad_x).max(24.0)) / cw)
            .min(((host.height() - pad_y).max(24.0)) / ch);

        // ---- top bar ----
        painter.rect_filled(top_rect, 0, theme::bg());
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(top_rect.left(), top_rect.bottom() - 1.0),
                top_rect.right_bottom(),
            ),
            0,
            theme::line(),
        );
        {
            let pct_text = format!(
                "{:.0}%",
                (fit * self.preview_zoom.clamp(0.25, 4.0) * 100.0).max(1.0)
            );
            let pct_w = (painter
                .layout_no_wrap(
                    pct_text.clone(),
                    theme::font_medium(12.0),
                    theme::text(),
                )
                .size()
                .x
                + 16.0)
                .clamp(40.0, 64.0);
            let reset_w = if wide_top {
                painter
                    .layout_no_wrap(
                        "Vừa khung".to_owned(),
                        theme::font_medium(12.0),
                        theme::text(),
                    )
                    .size()
                    .x
                    + 40.0
            } else {
                30.0
            };
            let cluster_w = 30.0 + 4.0 + pct_w + 4.0 + 30.0 + 4.0 + reset_w;
            let cluster_rect = Rect::from_min_max(
                Pos2::new(
                    (top_rect.right() - 8.0 - cluster_w).max(top_rect.left() + 4.0),
                    top_rect.top() + 1.0,
                ),
                Pos2::new(top_rect.right() - 8.0, top_rect.bottom() - 1.0),
            );
            // left info (elided to whatever room is left of the zoom cluster)
            let info_rect = Rect::from_min_max(
                Pos2::new(top_rect.left() + 12.0, top_rect.top() + 1.0),
                Pos2::new((cluster_rect.left() - 8.0).max(top_rect.left() + 12.0), top_rect.bottom() - 1.0),
            );
            let info_w = info_rect.width();
            if info_w >= 40.0 {
                let lp = painter.with_clip_rect(info_rect);
                let mut x = info_rect.left();
                let cy = info_rect.center().y;
                if wide_top && info_w >= 130.0 {
                    let f = theme::font_medium(13.0);
                    let g = lp.layout_no_wrap("Xem trước".to_owned(), f.clone(), theme::muted());
                    let w = g.size().x;
                    lp.galley(Pos2::new(x, cy - g.size().y / 2.0), g, theme::muted());
                    x += w + 8.0;
                }
                let dims = format!(
                    "{} × {}",
                    p.canvas.width as i64, p.canvas.height as i64
                );
                let dfont = theme::font(12.0);
                let rem = info_rect.right() - x;
                if rem >= 28.0 {
                    let shown = super::elide_for_width(&region, &dims, &dfont, rem);
                    let dg = lp.layout_no_wrap(shown, dfont, theme::muted());
                    lp.galley(
                        Pos2::new(x, cy - dg.size().y / 2.0),
                        dg,
                        theme::muted(),
                    );
                }
            }
            // right zoom cluster
            let mut actions = region_ui(
                &mut region,
                cluster_rect,
                "stage_top_actions",
                Layout::right_to_left(Align::Center),
            );
            actions.spacing_mut().item_spacing.x = 4.0;
            if wide_top {
                if icons::btn_small(
                    &mut actions,
                    Some(Ic::RotateCcw),
                    "Vừa khung",
                    Btn::Secondary,
                ) {
                    self.preview_zoom = 1.0;
                }
            } else if icons::icon_btn(
                &mut actions,
                Ic::RotateCcw,
                15.0,
                false,
                true,
                "Vừa khung",
            ) {
                self.preview_zoom = 1.0;
            }
            let (zr, _) = actions.allocate_exact_size(Vec2::new(pct_w, 28.0), Sense::hover());
            let zresp = actions.interact(zr, Id::new("stage_zoom_pct"), Sense::click());
            if zresp.hovered() {
                actions
                    .painter()
                    .rect_filled(zr, CornerRadius::same(6), theme::panel3());
                actions.ctx().set_cursor_icon(CursorIcon::PointingHand);
                let _ = zresp
                    .clone()
                    .on_hover_text("Tỉ lệ hiển thị thực tế · bấm để về 100%");
            }
            let clipz = actions.painter().with_clip_rect(zr);
            clipz.text(
                zr.center(),
                Align2::CENTER_CENTER,
                &pct_text,
                theme::font_medium(12.0),
                if zresp.hovered() {
                    theme::text()
                } else {
                    theme::muted()
                },
            );
            if zresp.clicked() {
                self.preview_zoom = 1.0;
            }
            if icons::icon_btn(
                &mut actions,
                Ic::Plus,
                15.0,
                false,
                true,
                "Phóng to",
            ) {
                self.preview_zoom = (self.preview_zoom + 0.25).min(4.0);
            }
            if icons::icon_btn(
                &mut actions,
                Ic::Minus,
                15.0,
                false,
                true,
                "Thu nhỏ",
            ) {
                self.preview_zoom = (self.preview_zoom - 0.25).max(0.25);
            }
        }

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
                    if let Some(tex) =
                        self.video
                            .update(ctx, &path, m.width, m.height, t, self.playing)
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

        // ---- status bar ----
        painter.rect_filled(status_rect, 0, theme::panel());
        painter.rect_filled(
            Rect::from_min_max(
                status_rect.left_top(),
                Pos2::new(status_rect.right(), status_rect.top() + 1.0),
            ),
            0,
            theme::line(),
        );
        let warns = warnings(p);
        let wcount = warns.len();
        let (full_info, info_col, info_ic): (String, Color32, Ic) = match &p.media {
            Some(m) => (
                format!(
                    "{} · {} · {}×{} · {}",
                    m.name,
                    format_time(m.duration),
                    m.width as i64,
                    m.height as i64,
                    m.codec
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
                (status_rect.right() - 10.0 - pw).max(status_rect.left() + 4.0),
                status_rect.center().y - 11.0 + 0.5,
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
        // info (left of the pill, elided)
        {
            let ix = status_rect.left() + 12.0;
            let max_text_w = pill_rect.left() - 8.0 - (ix + 14.0 + 6.0);
            if max_text_w >= 12.0 && status_rect.width() >= 120.0 {
                sh::paint_icon_center(
                    &mut region,
                    info_ic,
                    Pos2::new(ix + 7.0, status_rect.center().y + 0.5),
                    13.0,
                    info_col,
                    1.8,
                );
                let font = theme::font(12.0);
                let shown = super::elide_for_width(&region, &full_info, &font, max_text_w);
                let info_rect = Rect::from_min_max(
                    Pos2::new(ix + 20.0, status_rect.top() + 1.0),
                    Pos2::new(pill_rect.left() - 8.0, status_rect.bottom()),
                );
                painter.with_clip_rect(info_rect).text(
                    Pos2::new(ix + 20.0, status_rect.center().y + 0.5),
                    Align2::LEFT_CENTER,
                    &shown,
                    font,
                    info_col,
                );
                if shown != full_info && status_rect.width() >= 200.0 {
                    let iresp = region.interact(
                        info_rect,
                        Id::new("stage_status_info"),
                        Sense::hover(),
                    );
                    let _ = iresp.on_hover_text(&full_info);
                }
            }
        }

        // ---- warnings popup (click on "N cảnh báo") ----
        if self.show_warnings && !self.db_changed {
            let scr = ctx.content_rect();
            let pop_w = (scr.width() - 24.0).clamp(220.0, 340.0);
            let lo = (pop_w + 8.0).min(scr.right() - 8.0);
            let anchor_x = pill_rect.right().clamp(lo, (scr.right() - 8.0).max(lo));
            let anchor_y = (status_rect.top() - 6.0).max(scr.top() + 60.0);
            let mut close = false;
            let area = egui::Area::new(Id::new("stage_warnings_popup"))
                .order(egui::Order::Foreground)
                .pivot(Align2::RIGHT_BOTTOM)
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

    fn tl_cut(&mut self, p: &mut Project) {
        let at = self.playhead;
        let inside = |a: f64, b: f64| at - a > 0.05 && b - at > 0.05;
        let sel = self.tl_sel.clone();
        match sel {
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
        painter.rect_filled(rect, 0, theme::panel());
        painter.rect_filled(
            Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + 1.0)),
            0,
            theme::line(),
        );
        let bar_h = 46.0_f32.min(rect.height());
        let bar_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), bar_h));
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(bar_rect.left(), bar_rect.bottom() - 1.0),
                bar_rect.right_bottom(),
            ),
            0,
            theme::line(),
        );
        let dur = p.media.as_ref().map(|m| m.duration).unwrap_or(0.0).max(0.0);
        let total_dur = if dur > 0.0 { dur } else { 30.0 };

        // ---- toolbar geometry (measured so clusters never clip/overlap) ----
        let title_font = theme::font_semibold(13.5);
        let count_font = theme::font(12.0);
        let title_w = painter
            .layout_no_wrap("Timeline".to_owned(), title_font.clone(), theme::text())
            .size()
            .x;
        let count_txt = format!("{} câu", p.segments.len());
        let count_w = painter
            .layout_no_wrap(count_txt.clone(), count_font.clone(), theme::muted())
            .size()
            .x;
        let left_x0 = bar_rect.left() + 14.0;
        let left_w = title_w + 6.0 + count_w;
        let left_x1 = left_x0 + left_w;

        let pct_label = format!("{:.0}%", self.timeline_zoom * 100.0);
        let pct_font = theme::font_medium(12.0);
        let pct_w = painter
            .layout_no_wrap(pct_label.clone(), pct_font.clone(), theme::text())
            .size()
            .x
            + 8.0;
        let icon_side = 30.0_f32;
        let gap = 4.0_f32;
        let right_x1 = bar_rect.right() - 10.0;
        // right cluster: [minus] [pct] [plus] | [cut] [copy] [delete]
        let right_w = icon_side * 5.0 + 1.0 + pct_w + gap * 6.0;
        let right_x0 = right_x1 - right_w;
        let cy_bar = bar_rect.center().y - 0.5;

        // Auto pipeline button in the timeline header (left of the right cluster).
        let auto_w = 158.0_f32;
        let auto_gap = 8.0_f32;
        let auto_rect = Rect::from_min_max(
            Pos2::new(right_x0 - auto_gap - auto_w, bar_rect.top() + 8.0),
            Pos2::new(right_x0 - auto_gap, bar_rect.bottom() - 8.0),
        );
        let content_right = (auto_rect.left() - 8.0).max(left_x0);

        // left title (clipped before the auto button / right cluster)
        {
            let clip = Rect::from_min_max(
                Pos2::new(left_x0, bar_rect.top() + 1.0),
                Pos2::new(content_right, bar_rect.bottom() - 1.0),
            );
            let lp = painter.with_clip_rect(clip);
            let g1 = lp.layout_no_wrap("Timeline".to_owned(), title_font, theme::text());
            lp.galley(
                Pos2::new(left_x0, cy_bar - g1.size().y / 2.0),
                g1,
                theme::text(),
            );
            let g2 = lp.layout_no_wrap(count_txt, count_font, theme::muted());
            lp.galley(
                Pos2::new(left_x0 + title_w + 6.0, cy_bar - g2.size().y / 2.0),
                g2,
                theme::muted(),
            );
        }

        {
            let mut au = region_ui(
                &mut region,
                auto_rect,
                "tl_auto",
                Layout::left_to_right(Align::Center),
            );
            let running = self.auto_pipeline.is_some();
            let (ic, label, kind) = if running {
                (Ic::X, "Dừng tự động", icons::Btn::DangerSoft)
            } else {
                (Ic::ListChecks, "Tự động toàn bộ", icons::Btn::Soft)
            };
            if icons::btn_small_icon_w(&mut au, Some(ic), label, kind, auto_w) {
                if running {
                    self.stop_auto_pipeline();
                } else {
                    self.auto_engine = p.recognition_engine.clone();
                    self.auto_source_platform = self.settings.use_platform_ai;
                    self.show_auto_modal = true;
                }
            }
        }

        // center transport (responsive: shrink/hide slider first, then hide time/mute/skips)
        {
            let cs0 = (left_x1 + 8.0).max(bar_rect.left() + 8.0);
            let cs1 = content_right.min(bar_rect.right() - 8.0);
            let avail_c = (cs1 - cs0).max(0.0);
            let time_full = format!("{} / {}", format_time(self.playhead), format_time(dur));
            let time_font = theme::font_medium(12.0);
            let want_time = painter
                .layout_no_wrap(time_full.clone(), time_font.clone(), theme::text())
                .size()
                .x
                + 8.0;
            let mut show_skips = false;
            let mut show_mute = false;
            let mut show_time = false;
            let mut slider_w = 0.0_f32;
            if avail_c >= 180.0 + want_time {
                show_skips = true;
                show_mute = true;
                show_time = true;
                slider_w = (avail_c - (144.0 + want_time)).clamp(36.0, 100.0);
            } else if avail_c >= 140.0 + want_time {
                show_skips = true;
                show_mute = true;
                show_time = true;
            } else if avail_c >= 106.0 + want_time {
                show_skips = true;
                show_time = true;
            } else if avail_c >= 30.0 + 34.0 + 30.0 + 8.0 {
                show_skips = true;
            }
            let mut parts: Vec<f32> = Vec::new();
            if show_skips {
                parts.push(30.0);
                parts.push(34.0);
                parts.push(30.0);
            }
            if show_time {
                parts.push(want_time);
            }
            if show_mute {
                parts.push(30.0);
            }
            if slider_w > 0.0 {
                parts.push(slider_w);
            }
            if parts.is_empty() {
                parts.push(34.0);
            }
            let total_w: f32 = parts.iter().sum::<f32>()
                + gap * (parts.len().saturating_sub(1)) as f32;
            let tx0 = cs0 + ((avail_c - total_w) * 0.5).max(0.0);
            let tr_rect = Rect::from_min_max(
                Pos2::new(tx0, bar_rect.top() + 1.0),
                Pos2::new(
                    (tx0 + total_w).min(bar_rect.right() - 2.0),
                    bar_rect.bottom() - 1.0,
                ),
            );
            let mut tr = region_ui(
                &mut region,
                tr_rect,
                "tl_transport",
                Layout::left_to_right(Align::Center),
            );
            tr.spacing_mut().item_spacing.x = gap;
            if show_skips {
                if icons::icon_btn(&mut tr, Ic::SkipBack, 15.0, false, true, "Về đầu") {
                    self.playhead = 0.0;
                    self.last_tick = Instant::now();
                }
            }
            {
                let (pr, _) = tr.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                let pid = Id::new("tl_play_btn");
                let presp = tr.interact(pr, pid, Sense::click());
                let pcol = if presp.hovered() {
                    theme::primary_hover()
                } else {
                    theme::primary()
                };
                tr.painter().circle_filled(pr.center(), 15.0, pcol);
                sh::paint_icon_center(
                    &mut tr,
                    if self.playing { Ic::Pause } else { Ic::Play },
                    pr.center()
                        + if self.playing {
                            Vec2::ZERO
                        } else {
                            Vec2::new(1.0, 0.0)
                        },
                    14.0,
                    Color32::WHITE,
                    2.2,
                );
                if presp.hovered() {
                    tr.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if presp.clicked() {
                    if !self.playing && dur > 0.0 && self.playhead >= dur - 0.02 {
                        self.playhead = 0.0;
                    }
                    self.playing = !self.playing;
                    self.last_tick = Instant::now();
                }
            }
            if show_skips {
                if icons::icon_btn(&mut tr, Ic::SkipForward, 15.0, false, true, "Đến cuối") {
                    self.playhead = dur;
                    self.last_tick = Instant::now();
                }
            }
            if show_time {
                let (t_rect, _) =
                    tr.allocate_exact_size(Vec2::new(want_time, 22.0), Sense::hover());
                let tg = tr
                    .painter()
                    .layout_no_wrap(time_full, time_font, theme::text());
                let tp = tr.painter().with_clip_rect(t_rect);
                tp.galley(
                    Pos2::new(
                        t_rect.center().x - tg.size().x / 2.0,
                        t_rect.center().y - tg.size().y / 2.0,
                    ),
                    tg,
                    theme::text(),
                );
            }
            if show_mute {
                if icons::icon_btn(
                    &mut tr,
                    if self.preview_muted {
                        Ic::VolumeX
                    } else {
                        Ic::Volume2
                    },
                    16.0,
                    self.preview_muted,
                    true,
                    if self.preview_muted {
                        "Bật tiếng"
                    } else {
                        "Tắt tiếng"
                    },
                ) {
                    self.preview_muted = !self.preview_muted;
                }
            }
            if slider_w > 0.0 {
                let mut vresp = None;
                tr.scope(|ui| {
                    ui.spacing_mut().slider_width = slider_w;
                    ui.spacing_mut().slider_rail_height = 6.0;
                    let v = ui.visuals_mut();
                    v.selection.bg_fill = theme::accent();
                    v.widgets.inactive.bg_fill = theme::line_strong();
                    v.widgets.inactive.fg_stroke = Stroke::new(2.0, theme::accent());
                    v.widgets.hovered.bg_fill = theme::accent();
                    v.widgets.hovered.fg_stroke = Stroke::new(2.0, theme::panel());
                    v.widgets.active.bg_fill = theme::accent();
                    v.widgets.active.fg_stroke = Stroke::new(2.0, Color32::WHITE);
                    let r = ui.add(
                        egui::Slider::new(&mut self.preview_volume, 0.0..=1.0)
                            .show_value(false)
                            .trailing_fill(true),
                    );
                    vresp = Some(r);
                });
                if let Some(r) = vresp {
                    if r.changed() && self.preview_volume > 0.0 {
                        self.preview_muted = false;
                    }
                    if r.hovered() {
                        let _ = r.on_hover_text("Âm lượng");
                    }
                }
            }
        }

        // ---- right actions ----
        {
            let rr = Rect::from_min_max(
                Pos2::new(right_x0, bar_rect.top() + 1.0),
                Pos2::new(right_x1, bar_rect.bottom() - 1.0),
            );
            let mut rt = region_ui(
                &mut region,
                rr,
                "tl_actions",
                Layout::right_to_left(Align::Center),
            );
            rt.spacing_mut().item_spacing.x = gap;
            let has_sel = self.tl_has_sel(p);
            if icons::icon_btn(&mut rt, Ic::Trash, 15.0, false, has_sel, "Xóa mục đã chọn") {
                self.tl_delete(p);
            }
            if icons::icon_btn(&mut rt, Ic::Copy, 15.0, false, has_sel, "Nhân bản mục đã chọn") {
                self.tl_duplicate(p);
            }
            let can_cut = self.can_cut(p);
            if icons::icon_btn(&mut rt, Ic::Scissors, 15.0, false, can_cut, "Cắt tại playhead (S)") {
                self.tl_cut(p);
            }
            let (dr, _) = rt.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
            rt.painter().rect_filled(dr, 0, theme::line());
            if icons::icon_btn(&mut rt, Ic::Plus, 15.0, false, true, "Phóng to timeline") {
                self.timeline_zoom = (self.timeline_zoom * 1.5).min(20.0);
            }
            let (zr, _) = rt.allocate_exact_size(Vec2::new(pct_w, 22.0), Sense::hover());
            rt.painter().with_clip_rect(zr).text(
                zr.center(),
                Align2::CENTER_CENTER,
                &pct_label,
                pct_font,
                theme::muted(),
            );
            if icons::icon_btn(&mut rt, Ic::Minus, 15.0, false, true, "Thu nhỏ timeline") {
                self.timeline_zoom = (self.timeline_zoom / 1.5).max(0.25);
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
        painter.rect_filled(chart_rect, 0, theme::bg());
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
            (Ic::Film, "Video", Color32::from_rgb(120, 152, 188)),
            (Ic::AudioLines, "Âm thanh gốc", Color32::from_rgb(108, 170, 151)),
            (Ic::Captions, "Phụ đề", theme::accent()),
            (
                Ic::MicVocal,
                "Lồng tiếng",
                if theme::is_dark() {
                    Color32::from_rgb(162, 136, 202)
                } else {
                    Color32::from_rgb(124, 92, 170)
                },
            ),
            (Ic::ListMusic, "Nhạc nền", theme::accent()),
            (Ic::Layers, "Hiệu ứng", theme::accent()),
            (Ic::Type, "Lớp chữ", Color32::from_rgb(203, 175, 110)),
            (Ic::Image, "Ảnh / Logo", Color32::from_rgb(108, 176, 196)),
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

        let mut chart_ui = region_ui(&mut region, chart_rect, "tl_chart", Layout::top_down(Align::Min));
        let scroll_out = ScrollArea::both()
            .id_salt("tl_chart_scroll")
            .auto_shrink([false, false])
            .show(&mut chart_ui, |ui| {
                let (crect, resp) = ui.allocate_exact_size(
                    Vec2::new(chart_w, GRID_H),
                    Sense::click_and_drag(),
                );
                let cp = ui.painter().clone();
                let top = crect.top();
                cp.rect_filled(crect, 0, theme::bg());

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
                let row_y = |row: usize| top + RULER_H + row as f32 * TRACK_H;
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

                // Row 0: video
                if let Some(m) = &p.media {
                    if let Some(r) = block_rect(0.0, total_dur, 0) {
                        let label = format!("{} · {}", m.name, format_time(total_dur));
                        paint_block(&cp, r, Some(&label), "video", false);
                    }
                }
                // Row 1: original audio waveform
                if p.features.original {
                    if let Some(m) = &p.media {
                        if m.has_audio {
                            if let Some(r) = block_rect(0.0, total_dur, 1) {
                                paint_block(&cp, r, None, "original", false);
                                let col = tl_palette("original").1;
                                paint_waveform(&cp, r, col, &m.waveform, 1.7);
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
                            let t = start.clamp(0.0, total_dur);
                            self.playhead = t;
                            self.playing = false;
                            self.last_tick = Instant::now();
                            match sel {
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
                let y = base_top + RULER_H + i as f32 * TRACK_H;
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
                        Pos2::new(label_rect.left() + 22.0, cy),
                        14.5,
                        *dot,
                        1.9,
                    );
                    lp.text(
                        Pos2::new(label_rect.left() + 40.0, cy),
                        Align2::LEFT_CENTER,
                        *name,
                        theme::font_medium(12.0),
                        theme::text(),
                    );
                    lp.circle_filled(Pos2::new(label_rect.right() - 16.0, cy), 3.0, *dot);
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
                                        self.tab = Tab::Export;
                                    }
                                    if key == "music" && self.right_tab == RightTab::Music {
                                        self.right_tab = RightTab::Design;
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



