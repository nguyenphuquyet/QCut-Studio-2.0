use std::collections::HashSet;

use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, CursorIcon, Frame, Id, LayerId, Layout,
    Margin, Order, Pos2, Rect, ResizeDirection, Response, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, TextureHandle, Ui, UiBuilder, Vec2, ViewportCommand,
};
use eframe::egui::text::{CCursor, CCursorRange};
use serde_json::json;

use crate::icons::{self, Btn, Ic};
use crate::model::*;
use crate::theme;

use super::{
    card, elide_for_width, job_result_path, kind_label, note, progress_bar, status_color,
    status_label, Tab, TlSel,
};

// ---------------------------------------------------------------------------
// Shared visual helpers
// ---------------------------------------------------------------------------

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars <= 1 {
        "…".to_string()
    } else {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

pub(super) fn fit_chars(px_width: f32, px_per_char: f32) -> usize {
    ((px_width.max(0.0)) / px_per_char.max(1.0)).floor().max(0.0) as usize
}

fn dashed_line(painter: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke, dash: f32, gap: f32) {
    let dir = b - a;
    let len = dir.length();
    if len <= 0.5 {
        return;
    }
    let n = dir / len;
    let mut t = 0.0;
    while t < len {
        let e = (t + dash).min(len);
        painter.line_segment([a + n * t, a + n * e], stroke);
        t += dash + gap;
    }
}

pub(super) fn dashed_rect(painter: &egui::Painter, r: Rect, stroke: Stroke) {
    dashed_line(painter, r.left_top(), r.right_top(), stroke, 6.0, 5.0);
    dashed_line(painter, r.left_bottom(), r.right_bottom(), stroke, 6.0, 5.0);
    dashed_line(painter, r.left_top(), r.left_bottom(), stroke, 6.0, 5.0);
    dashed_line(painter, r.right_top(), r.right_bottom(), stroke, 6.0, 5.0);
}

// ---------------------------------------------------------------------------
// Custom text-edit context menu (Copy / Cut / Paste / Select All)
// ---------------------------------------------------------------------------

/// Extends `egui::TextEdit` with a right-click menu that works even when the
/// eframe clipboard feature is the only clipboard integration available.
pub(super) trait TextEditMenuExt<'t> {
    /// Single-line text edit with a right-click context menu.
    fn show_ctx(self, ui: &mut Ui) -> Response;
    /// Multi-line text edit with a right-click context menu.
    fn show_ctx_multiline(self, ui: &mut Ui) -> Response;
    /// Password / secret field: paste is enabled but copy & cut are disabled.
    fn show_ctx_secret(self, ui: &mut Ui) -> Response;
}

impl<'t> TextEditMenuExt<'t> for TextEdit<'t> {
    fn show_ctx(self, ui: &mut Ui) -> Response {
        text_edit_with_ctx(self, ui, false, false)
    }

    fn show_ctx_multiline(self, ui: &mut Ui) -> Response {
        text_edit_with_ctx(self, ui, true, false)
    }

    fn show_ctx_secret(self, ui: &mut Ui) -> Response {
        text_edit_with_ctx(self, ui, false, true)
    }
}

#[derive(Clone, Copy)]
enum TextMenuAction {
    Copy,
    Cut,
    Paste,
    SelectAll,
}

fn clamp_cursor_range(text_len: usize, range: CCursorRange) -> CCursorRange {
    let [lo, hi] = range.sorted_cursors();
    let lo = CCursor::new(lo.index.0.min(text_len));
    let hi = CCursor::new(hi.index.0.min(text_len));
    CCursorRange::two(lo, hi)
}

fn selected_cursor_range(text: &str, range: Option<CCursorRange>) -> Option<CCursorRange> {
    let range = clamp_cursor_range(text.chars().count(), range?);
    (!range.is_empty()).then_some(range)
}

fn paste_cursor_range(text: &str, range: Option<CCursorRange>) -> CCursorRange {
    match range {
        Some(range) => clamp_cursor_range(text.chars().count(), range),
        None => CCursorRange::one(CCursor::end_of_str(text)),
    }
}

fn read_clipboard_text() -> Option<String> {
    arboard::Clipboard::new()
        .ok()
        .and_then(|mut clipboard| clipboard.get_text().ok())
}

fn text_edit_with_ctx<'t>(
    edit: TextEdit<'t>,
    ui: &mut Ui,
    multiline: bool,
    secret: bool,
) -> Response {
    let (output, text) = edit.show_returning_text(ui);
    let mut response = output.response.response;
    let galley = output.galley;
    let galley_pos = output.galley_pos;
    let mut state = output.state;
    let ctx = ui.ctx().clone();
    let id = response.id;

    let mut state_dirty = false;
    let mut text_changed = false;

    // Right-click does not interact with the text cursor like a primary click,
    // so move focus and (when there is no selection to keep) place the caret
    // under the pointer before showing the menu.
    if response.secondary_clicked() {
        response.request_focus();
        let keep_selection = state
            .cursor
            .char_range()
            .is_some_and(|range| !range.is_empty());
        if !keep_selection {
            if let Some(pos) = response
                .interact_pointer_pos()
                .or_else(|| ctx.pointer_interact_pos())
            {
                let local = pos - galley_pos + Vec2::new(galley.rect.left(), 0.0);
                let cursor = galley.cursor_from_pos(local);
                state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
            }
        }
        state_dirty = true;
    }

    let mutable = text.is_mutable();
    let has_selection = state
        .cursor
        .char_range()
        .is_some_and(|range| !range.is_empty());
    let has_text = !text.as_str().is_empty();
    let mut action: Option<TextMenuAction> = None;

    response.context_menu(|ui| {
        ui.set_min_width(170.0);
        let can_copy = has_selection && !secret;
        if ui
            .add_enabled(can_copy, egui::Button::new("Sao chép"))
            .clicked()
        {
            action = Some(TextMenuAction::Copy);
            ui.close();
        }
        if ui
            .add_enabled(can_copy && mutable, egui::Button::new("Cắt"))
            .clicked()
        {
            action = Some(TextMenuAction::Cut);
            ui.close();
        }
        if ui
            .add_enabled(mutable, egui::Button::new("Dán"))
            .clicked()
        {
            action = Some(TextMenuAction::Paste);
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(has_text, egui::Button::new("Chọn tất cả"))
            .clicked()
        {
            action = Some(TextMenuAction::SelectAll);
            ui.close();
        }
    });

    if let Some(action) = action {
        match action {
            TextMenuAction::Copy | TextMenuAction::Cut => {
                if !secret {
                    if let Some(range) =
                        selected_cursor_range(text.as_str(), state.cursor.char_range())
                    {
                        let selected = text.char_range(range.as_sorted_char_range()).to_owned();
                        if !selected.is_empty() {
                            ctx.copy_text(selected);
                            if matches!(action, TextMenuAction::Cut) && mutable {
                                let cursor = text.delete_selected(&range);
                                state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
                                text_changed = true;
                                state_dirty = true;
                            }
                        }
                    }
                }
            }
            TextMenuAction::Paste => {
                if mutable {
                    if let Some(pasted) = read_clipboard_text() {
                        if !pasted.is_empty() {
                            let range =
                                paste_cursor_range(text.as_str(), state.cursor.char_range());
                            let insert = if multiline {
                                pasted
                            } else {
                                pasted.replace(['\r', '\n'], " ")
                            };
                            let mut cursor = text.delete_selected(&range);
                            text.insert_text_at(&mut cursor, &insert, usize::MAX);
                            state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
                            text_changed = true;
                            state_dirty = true;
                        }
                    }
                }
            }
            TextMenuAction::SelectAll => {
                let range = CCursorRange::select_all_str(text.as_str());
                state.cursor.set_char_range(Some(range));
                state_dirty = true;
            }
        }
        response.request_focus();
    }

    if text_changed {
        response.mark_changed();
    }
    if state_dirty || text_changed {
        state.store(&ctx, id);
        ctx.request_repaint();
    }

    response
}

pub(super) fn v_divider(ui: &mut Ui) {
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
    ui.painter().rect_filled(r, 0, theme::line());
    ui.add_space(4.0);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WinCtrl {
    Minimize,
    Maximize,
    Close,
}

/// Paint a caption glyph with a uniform 1.2px stroke inside a 10x10 box.
fn paint_caption_icon(
    painter: &egui::Painter,
    kind: WinCtrl,
    center: Pos2,
    color: Color32,
    maximized: bool,
) {
    let stroke = Stroke::new(1.2, color);
    let half = 5.0_f32;
    let x0 = center.x - half;
    let x1 = center.x + half;
    let y0 = center.y - half;
    let y1 = center.y + half;
    let p = |x: f32, y: f32| Pos2::new(x, y);
    match kind {
        WinCtrl::Minimize => {
            painter.line_segment([p(x0, center.y), p(x1, center.y)], stroke);
        }
        WinCtrl::Maximize => {
            if maximized {
                // Restore: two overlapping squares inside the same 10x10 box.
                let back_l = x0;
                let back_r = x1 - 2.0;
                let back_t = y0;
                let back_b = y1 - 2.0;
                let front = Rect::from_min_max(p(x0 + 2.0, y0 + 2.0), p(x1, y1));
                // Back square as an L-shaped outline (top, left + short stubs).
                painter.line_segment([p(back_l, back_b), p(back_l, back_t)], stroke);
                painter.line_segment([p(back_l, back_t), p(back_r, back_t)], stroke);
                painter.line_segment([p(back_l + 2.0, back_b), p(back_l, back_b)], stroke);
                painter.line_segment([p(back_r, back_t), p(back_r, back_t + 2.0)], stroke);
                painter.rect_stroke(front, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            } else {
                let sq = Rect::from_min_max(p(x0, y0), p(x1, y1));
                painter.rect_stroke(sq, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            }
        }
        WinCtrl::Close => {
            painter.line_segment([p(x0, y0), p(x1, y1)], stroke);
            painter.line_segment([p(x1, y0), p(x0, y1)], stroke);
        }
    }
}

/// True on macOS builds, where the title bar uses native-style traffic lights on
/// the left instead of Windows-style caption buttons on the right.
pub(super) const fn is_macos() -> bool {
    cfg!(target_os = "macos")
}

/// Width reserved at the left of a 48px header on macOS for the native traffic
/// lights (the titlebar is transparent and content is drawn underneath it).
pub(super) const MAC_TITLE_INSET: f32 = 78.0;

/// In-window tooltip used by the custom caption buttons, painted in its own
/// unclipped layer and clamped to the viewport so it never spills outside the
/// window border.
fn caption_tooltip(ctx: &Context, text: &str, anchor: Rect) {
    let viewport = ctx.content_rect();
    let painter = ctx.layer_painter(LayerId::new(
        Order::Tooltip,
        Id::new("qcut_caption_tooltip"),
    ));
    let font = theme::font(12.0);
    let galley = painter.layout_no_wrap(text.to_owned(), font, theme::text());
    let pad = Vec2::new(8.0, 5.0);
    let size = galley.size() + pad * 2.0;
    let mut pos = Pos2::new(anchor.center().x - size.x * 0.5, anchor.bottom() + 6.0);
    if pos.y + size.y > viewport.bottom() - 4.0 {
        pos.y = anchor.top() - 6.0 - size.y;
    }
    pos.x = pos.x.clamp(
        viewport.left() + 4.0,
        (viewport.right() - 4.0 - size.x).max(viewport.left() + 4.0),
    );
    pos.y = pos.y.clamp(
        viewport.top() + 4.0,
        (viewport.bottom() - 4.0 - size.y).max(viewport.top() + 4.0),
    );
    let tip_rect = Rect::from_min_size(pos, size);
    painter.rect(
        tip_rect,
        CornerRadius::same(6),
        theme::panel2(),
        Stroke::new(1.0, theme::line_strong()),
        StrokeKind::Inside,
    );
    painter.galley(pos + pad, galley, theme::text());
}

/// macOS-style traffic lights (close / minimize / zoom) drawn at the left edge
/// of `area` (our 48px header) and vertically centred with the header content.
/// Native titlebar buttons are hidden; the native window frame still provides
/// rounded corners and shadow.
fn mac_window_controls(ui: &mut Ui, area: Rect) {
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
    let diameter = 12.0_f32;
    let gap = 8.0_f32;
    let left = area.left() + 20.0;
    let cy = area.top() + (area.height() * 0.5).min(24.0);
    let specs: [(WinCtrl, [u8; 3], [u8; 3], &str); 3] = [
        (WinCtrl::Close, [255, 95, 87], [224, 68, 62], "Đóng"),
        (WinCtrl::Minimize, [254, 188, 46], [222, 161, 35], "Thu nhỏ"),
        (
            WinCtrl::Maximize,
            [40, 200, 64],
            [26, 171, 41],
            if maximized { "Khôi phục" } else { "Phóng to" },
        ),
    ];
    let mut tip: Option<(String, Rect)> = None;
    for (i, (kind, fill, edge, tip_text)) in specs.iter().enumerate() {
        let cx = left + diameter * 0.5 + (diameter + gap) * i as f32;
        let center = Pos2::new(cx, cy);
        let hit = Rect::from_center_size(center, Vec2::splat(diameter + 8.0));
        let id = ui.id().with(("mac_traffic_light", i));
        let resp = ui.interact(hit, id, Sense::click());
        let hovered = resp.hovered();
        let active = focused || hovered;
        let fill_color = if active {
            Color32::from_rgb(fill[0], fill[1], fill[2])
        } else {
            Color32::from_rgb(196, 196, 196)
        };
        let edge_color = if active {
            Color32::from_rgb(edge[0], edge[1], edge[2])
        } else {
            Color32::from_rgb(178, 178, 178)
        };
        ui.painter()
            .circle_filled(center, diameter * 0.5, fill_color);
        ui.painter()
            .circle_stroke(center, diameter * 0.5, Stroke::new(0.8, edge_color));
        if hovered {
            let glyph = Stroke::new(1.3, Color32::from_rgba_unmultiplied(0, 0, 0, 160));
            let r = diameter * 0.5;
            let p = |dx: f32, dy: f32| Pos2::new(cx + dx, cy + dy);
            match kind {
                WinCtrl::Close => {
                    let d = r * 0.42;
                    ui.painter().line_segment([p(-d, -d), p(d, d)], glyph);
                    ui.painter().line_segment([p(d, -d), p(-d, d)], glyph);
                }
                WinCtrl::Minimize => {
                    let d = r * 0.5;
                    ui.painter().line_segment([p(-d, 0.0), p(d, 0.0)], glyph);
                }
                WinCtrl::Maximize => {
                    let d = r * 0.42;
                    ui.painter().line_segment([p(-d, 0.0), p(d, 0.0)], glyph);
                    ui.painter().line_segment([p(0.0, -d), p(0.0, d)], glyph);
                }
            }
        }
        if hovered {
            tip = Some(((*tip_text).to_string(), hit));
        }
        if resp.clicked() {
            match kind {
                WinCtrl::Minimize => {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                WinCtrl::Maximize => {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                WinCtrl::Close => {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }
    if let Some((text, anchor)) = tip {
        caption_tooltip(&ctx, &text, anchor);
    }
}

/// Three custom caption buttons (minimize / maximize-restore / close), each 46px wide
/// and spanning the full height of `area` (titlebar), flush to its right edge.
/// On macOS the traffic lights are drawn at the left edge instead.
pub(super) fn window_controls(ui: &mut Ui, area: Rect) {
    if is_macos() {
        mac_window_controls(ui, area);
        return;
    }
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let btn_w = 46.0_f32;
    let btn_h = area.height();
    let top = area.top();
    let bottom = area.bottom();
    // Rounded top-right hover fill matching the DWM-rounded window corner.
    let corner_r: u8 = if maximized { 0 } else { 8 };
    let specs: [(WinCtrl, &str); 3] = [
        (WinCtrl::Minimize, "Thu nhỏ"),
        (
            WinCtrl::Maximize,
            if maximized { "Khôi phục" } else { "Phóng to" },
        ),
        (WinCtrl::Close, "Đóng"),
    ];
    let mut tip: Option<(String, Rect)> = None;
    for (i, (kind, tip_text)) in specs.iter().enumerate() {
        let x = area.right() - btn_w * (3 - i) as f32;
        let rect = Rect::from_min_size(Pos2::new(x, top), Vec2::new(btn_w, btn_h));
        let id = ui.id().with(("win_ctrl", *tip_text, i));
        let resp = ui.interact(rect, id, Sense::click());
        let hovered = resp.hovered();
        let pressed = resp.is_pointer_button_down_on();
        let hot = hovered || pressed;
        // Hover fill stops 1px above the header divider so the line stays visible.
        let fill_rect = Rect::from_min_max(
            rect.min,
            Pos2::new(rect.right(), (bottom - 1.0).max(top)),
        );
        if *kind == WinCtrl::Close && hot {
            let cr = CornerRadius {
                nw: 0,
                ne: corner_r,
                sw: 0,
                se: 0,
            };
            ui.painter()
                .rect_filled(fill_rect, cr, Color32::from_rgb(0xE8, 0x11, 0x23));
        } else if hot {
            ui.painter()
                .rect_filled(fill_rect, CornerRadius::ZERO, theme::panel3());
        }
        let color = if *kind == WinCtrl::Close && hot {
            Color32::WHITE
        } else if hot {
            theme::text()
        } else {
            theme::muted()
        };
        paint_caption_icon(ui.painter(), *kind, rect.center(), color, maximized);
        if hovered {
            tip = Some(((*tip_text).to_string(), rect));
        }
        if resp.clicked() {
            match kind {
                WinCtrl::Minimize => {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                WinCtrl::Maximize => {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                WinCtrl::Close => {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }
    if let Some((text, anchor)) = tip {
        caption_tooltip(&ctx, &text, anchor);
    }
}

/// Titlebar drag surface: drag moves the native window, double-click toggles maximize/restore.
/// On macOS the titlebar is merged with the app header, so this works there too.
pub(super) fn titlebar_drag_handle(ctx: &Context, resp: &egui::Response) {
    if resp.double_clicked() {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

#[cfg(target_os = "windows")]
fn sync_dwm_chrome(maximized: bool, border: Color32) -> bool {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Mutex;
    // Cache the last requested (maximized, COLORREF) and whether DWM accepted it.
    static STATE: Mutex<Option<(bool, u32, bool)>> = Mutex::new(None);
    static INIT: AtomicBool = AtomicBool::new(false);
    static LAST_COLOR: AtomicU32 = AtomicU32::new(0);
    // DWMWA_BORDER_COLOR = 34; DWMWA_COLOR_NONE tells DWM to draw no border (maximized).
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
    let color = if maximized {
        DWMWA_COLOR_NONE
    } else {
        ((border.b() as u32) << 16) | ((border.g() as u32) << 8) | (border.r() as u32)
    };
    if INIT.load(Ordering::Relaxed) {
        if let Ok(guard) = STATE.lock() {
            if let Some((m, c, ok)) = *guard {
                if m == maximized && c == color {
                    LAST_COLOR.store(color, Ordering::Relaxed);
                    return ok;
                }
            }
        }
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attr: u32,
            pv: *const core::ffi::c_void,
            cb: u32,
        ) -> i32;
    }
    let title: Vec<u16> = crate::WINDOW_TITLE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if hwnd == 0 {
        return false;
    }
    // Rounded corners on normal windows, square when maximized.
    let pref: i32 = if maximized { 1 } else { 2 };
    let hr_corner = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const i32 as *const core::ffi::c_void,
            4,
        )
    };
    let hr_border = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &color as *const u32 as *const core::ffi::c_void,
            4,
        )
    };
    let ok = hr_border == 0 && hr_corner == 0;
    if let Ok(mut guard) = STATE.lock() {
        *guard = Some((maximized, color, ok));
    }
    LAST_COLOR.store(color, Ordering::Relaxed);
    INIT.store(true, Ordering::Relaxed);
    ok
}

#[cfg(not(target_os = "windows"))]
fn sync_dwm_chrome(_maximized: bool, _border: Color32) -> bool {
    false
}

/// Borderless-window chrome: 1px outer border + 6px resize zones on all edges/corners.
/// Must run after the frame content so the resize cursor wins over child widgets.
pub(super) fn window_chrome(ctx: &Context) {
    // macOS uses the native window frame (rounded corners, shadow and native
    // resizing), so no custom border/resize zones are needed there.
    if is_macos() {
        return;
    }
    let viewport = ctx.viewport_rect();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let dwm_border = sync_dwm_chrome(maximized, theme::line());
    if viewport.width() <= 0.0 || viewport.height() <= 0.0 {
        return;
    }
    if !dwm_border {
        let painter = ctx.layer_painter(LayerId::new(
            Order::Foreground,
            Id::new("qcut_window_border"),
        ));
        // Fallback 1px border when DWM refused the border color attribute.
        painter.rect_stroke(
            viewport,
            CornerRadius::same(if maximized { 0 } else { 8 }),
            Stroke::new(1.0 / ctx.pixels_per_point().max(0.01), theme::line()),
            StrokeKind::Inside,
        );
    }
    if maximized {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    // The caption buttons fill the right 138px of the 48px titlebar right up to the window
    // edge: no edge-resize cursor/action may steal clicks from Close/Minimize/Maximize.
    if pos.x >= viewport.right() - 138.0 && pos.y <= viewport.top() + 48.0 {
        return;
    }
    let b = 6.0_f32;
    let left = pos.x <= viewport.left() + b;
    let right = pos.x >= viewport.right() - b;
    let top = pos.y <= viewport.top() + b;
    let bottom = pos.y >= viewport.bottom() - b;
    let dir = match (top, bottom, left, right) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (true, _, _, true) => Some(ResizeDirection::NorthEast),
        (_, true, true, _) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::North),
        (_, true, _, _) => Some(ResizeDirection::South),
        (_, _, true, _) => Some(ResizeDirection::West),
        (_, _, _, true) => Some(ResizeDirection::East),
        _ => None,
    };
    let Some(dir) = dir else {
        return;
    };
    ctx.set_cursor_icon(match dir {
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        _ => CursorIcon::Default,
    });
    if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary)) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

/// Draw a Lucide icon centered at `center` using a temporary child Ui.
pub(super) fn paint_icon_center(
    ui: &mut Ui,
    ic: Ic,
    center: Pos2,
    size: f32,
    color: Color32,
    stroke_width: f32,
) {
    let r = Rect::from_center_size(center, Vec2::new(size, size));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(r)
            .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
    );
    child.add(ic.size(size).color(color).stroke_width(stroke_width));
}

pub(super) fn paint_tex_contain(painter: &egui::Painter, tex: &TextureHandle, rect: Rect) {
    let sz = tex.resolution_vec2();
    if sz.x <= 0.0 || sz.y <= 0.0 {
        return;
    }
    let s = (rect.width() / sz.x).min(rect.height() / sz.y);
    let r = Rect::from_center_size(rect.center(), sz * s);
    painter.image(
        tex.id(),
        r,
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

pub(super) fn paint_tex_cover(painter: &egui::Painter, tex: &TextureHandle, rect: Rect) {
    let sz = tex.resolution_vec2();
    if sz.x <= 0.0 || sz.y <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let target_aspect = rect.width() / rect.height();
    let img_aspect = sz.x / sz.y;
    let uv = if img_aspect > target_aspect {
        let w = target_aspect / img_aspect;
        let x0 = (1.0 - w) * 0.5;
        Rect::from_min_max(Pos2::new(x0, 0.0), Pos2::new(x0 + w, 1.0))
    } else {
        let h = img_aspect / target_aspect;
        let y0 = (1.0 - h) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, y0), Pos2::new(1.0, y0 + h))
    };
    painter.image(tex.id(), rect, uv, Color32::WHITE);
}

/// Icon-only button with an optional count badge and hover/active surfaces.
pub(super) fn icon_badge_btn(
    ui: &mut Ui,
    ic: Ic,
    active: bool,
    enabled: bool,
    tip: &str,
    badge: Option<usize>,
) -> bool {
    let side = 34.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let id = ui
        .scope_id()
        .with(("badge_btn", ic.name(), rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let r = rect.shrink(1.0);
    if active || pressed {
        ui.painter().rect(
            r,
            CornerRadius::same(9),
            theme::accent_soft(),
            Stroke::new(1.0, theme::accent_line()),
            StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter().rect_filled(r, CornerRadius::same(9), theme::panel2());
    }
    let color = if !enabled {
        theme::muted().gamma_multiply(0.45)
    } else if active {
        theme::accent()
    } else if hovered {
        theme::text()
    } else {
        theme::muted()
    };
    let shift = if badge.map(|n| n > 0).unwrap_or(false) { 2.5 } else { 0.0 };
    paint_icon_center(
        ui,
        ic,
        rect.center() - Vec2::new(shift, 0.0),
        17.0,
        color,
        1.8,
    );
    if let Some(n) = badge.filter(|n| *n > 0) {
        let txt = if n > 9 { "9+".to_string() } else { n.to_string() };
        let bfont = theme::font_semibold(12.0);
        let bw = ui
            .painter()
            .layout_no_wrap(txt.clone(), bfont.clone(), Color32::WHITE)
            .size()
            .x
            + 8.0;
        let br = Rect::from_min_size(
            Pos2::new(rect.right() - bw, rect.top() + 2.0),
            Vec2::new(bw, 16.0),
        );
        ui.painter()
            .rect_filled(br, CornerRadius::same(8), theme::primary());
        ui.painter().text(
            br.center(),
            Align2::CENTER_CENTER,
            txt,
            bfont,
            Color32::WHITE,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if !tip.is_empty() {
            let _ = resp.clone().on_hover_text(tip);
        }
    }
    resp.clicked()
}

/// Top header navigation step button (icon + label).
pub(super) fn nav_step(ui: &mut Ui, ic: Ic, label: &str, active: bool) -> bool {
    let font = theme::font_medium(13.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme::text())
        .size()
        .x;
    let w = 12.0 * 2.0 + 16.0 + 7.0 + text_w;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::hover());
    let id = ui
        .scope_id()
        .with(("nav_step", label, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    if active {
        ui.painter()
            .rect_filled(rect.shrink(0.5), CornerRadius::same(6), theme::panel2());
    } else if hovered || pressed {
        ui.painter().rect_filled(
            rect.shrink(0.5),
            CornerRadius::same(6),
            theme::panel2().gamma_multiply(0.65),
        );
    }
    let color = if active || hovered {
        theme::text()
    } else {
        theme::muted()
    };
    let icon_color = if active { theme::accent() } else { color };
    let icon_center = Pos2::new(rect.left() + 12.0 + 8.0, rect.center().y);
    paint_icon_center(ui, ic, icon_center, 16.0, icon_color, 1.9);
    ui.painter().text(
        Pos2::new(rect.left() + 12.0 + 16.0 + 7.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    if active {
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 10.0, rect.bottom() - 2.0),
                Vec2::new(rect.width() - 20.0, 2.0),
            ),
            CornerRadius::same(1),
            theme::accent(),
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Compact icon-only nav step (used when the header is narrow).
pub(super) fn nav_step_compact(ui: &mut Ui, ic: Ic, label: &str, active: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(32.0, 34.0), Sense::hover());
    let id = ui
        .scope_id()
        .with(("nav_step_c", label, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered();
    if active || resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect.shrink(0.5), CornerRadius::same(6), theme::panel2());
    } else if hovered {
        ui.painter().rect_filled(
            rect.shrink(0.5),
            CornerRadius::same(6),
            theme::panel2().gamma_multiply(0.65),
        );
    }
    let color = if active {
        theme::accent()
    } else if hovered {
        theme::text()
    } else {
        theme::muted()
    };
    paint_icon_center(ui, ic, rect.center(), 16.0, color, 1.9);
    if active {
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 7.0, rect.bottom() - 2.0),
                Vec2::new(rect.width() - 14.0, 2.0),
            ),
            CornerRadius::same(1),
            theme::accent(),
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let _ = resp.clone().on_hover_text(label);
    }
    resp.clicked()
}

/// Segmented tab button (used in right panel).
pub(super) fn segment_tab(
    ui: &mut Ui,
    id: &str,
    ic: Ic,
    label: &str,
    active: bool,
    badge: Option<usize>,
    width: f32,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
    let rid = ui
        .scope_id()
        .with(("seg_tab", id, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, rid, Sense::click());
    let hovered = resp.hovered();
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::panel3());
    } else if hovered {
        ui.painter()
            .rect_filled(rect.shrink(0.5), CornerRadius::same(6), theme::panel2());
    }
    let color = if active {
        theme::text()
    } else if hovered {
        theme::text()
    } else {
        theme::muted()
    };
    let font = theme::font_semibold(12.0);
    let badge_n = badge.filter(|n| *n > 0);
    let badge_w = badge_n
        .map(|n| {
            ui.painter()
                .layout_no_wrap(n.to_string(), theme::font_medium(12.0), color)
                .size()
                .x
                + 14.0
        })
        .unwrap_or(0.0);
    // Truncate the label so the tab never spills outside its column.
    let max_text_w = (width - 8.0 - 14.0 - 6.0 - if badge_n.is_some() { 5.0 + badge_w } else { 0.0 })
        .max(0.0);
    let shown = super::elide_for_width(ui, label, &font, max_text_w);
    let text_w = ui
        .painter()
        .layout_no_wrap(shown.clone(), font.clone(), color)
        .size()
        .x;
    let total = 14.0 + 6.0 + text_w + if badge_n.is_some() { 5.0 + badge_w } else { 0.0 };
    let clip = ui.painter().with_clip_rect(rect.shrink2(Vec2::new(2.0, 0.0)));
    let mut x = rect.center().x - total / 2.0;
    paint_icon_center(ui, ic, Pos2::new(x + 7.0, rect.center().y), 14.0, color, 1.9);
    x += 14.0 + 6.0;
    clip.text(Pos2::new(x, rect.center().y), Align2::LEFT_CENTER, shown, font, color);
    x += text_w + 5.0;
    if let Some(n) = badge_n {
        let br = Rect::from_min_size(Pos2::new(x, rect.center().y - 9.0), Vec2::new(badge_w, 18.0));
        clip.rect_filled(br, CornerRadius::same(9), theme::accent_soft());
        clip.text(
            br.center(),
            Align2::CENTER_CENTER,
            n.to_string(),
            theme::font_medium(12.0),
            color,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Dashboard sidebar / settings sidebar navigation row.
pub(super) fn side_nav(
    ui: &mut Ui,
    ic: Ic,
    label: &str,
    active: bool,
    height: f32,
    font_size: f32,
) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let id = ui
        .scope_id()
        .with(("side_nav", label, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered();
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), theme::panel2());
    } else if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), theme::panel2().gamma_multiply(0.65));
    }
    let color = if active {
        theme::text()
    } else if hovered {
        theme::text()
    } else {
        theme::muted()
    };
    let icon_color = if active { theme::accent() } else { color };
    paint_icon_center(ui, ic, Pos2::new(rect.left() + 14.0 + 9.0, rect.center().y), 18.0, icon_color, 1.8);
    ui.painter().text(
        Pos2::new(rect.left() + 14.0 + 18.0 + 11.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::font_medium(font_size),
        color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Frameless search field with a leading magnifier icon.
pub(super) fn search_box(ui: &mut Ui, query: &mut String, hint: &str, width: f32) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(theme::bg())
        .stroke(Stroke::new(1.0, theme::line()))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 0))
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(40.0));
            ui.set_height(34.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                icons::icon(ui, Ic::Search, 15.0, theme::muted());
                let resp = TextEdit::singleline(query)
                    .frame(Frame::NONE)
                    .hint_text(RichText::new(hint).size(12.5).color(theme::muted()))
                    .desired_width(f32::INFINITY)
                    .font(theme::font(13.0))
                    .show_ctx(ui);
                if resp.changed() {
                    changed = true;
                }
            });
        });
    changed
}

/// Eased 0..1 modal animation value (open from center / close reverse).
pub(super) fn modal_anim(ctx: &Context, id: Id, open: bool) -> f32 {
    let raw = ctx.animate_bool_with_time(id, open, 0.16);
    if raw > 0.0 && raw < 1.0 {
        ctx.request_repaint();
    }
    raw * raw * (3.0 - 2.0 * raw)
}

/// Scale a modal layer from 90% to 100% around the screen center.
pub(super) fn modal_scale_center(ctx: &Context, layer_id: LayerId, t: f32) {
    let scale = 0.90 + 0.10 * t;
    let center = ctx.content_rect().center();
    let tr = egui::emath::TSTransform::new(center.to_vec2() * (1.0 - scale), scale);
    ctx.transform_layer_shapes_after_rounding(layer_id, tr);
}

/// Custom modal with a header (icon badge + title + close X), divider and body.
/// Opens from the center with a scale/fade animation and closes in reverse.
/// Returns `(still_open, body_result)`.
pub(super) fn modal_shell<R>(
    ctx: &Context,
    id: &str,
    title: &str,
    ic: Ic,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> (bool, R) {
    let closing_id = Id::new(("qcut_modal_closing", id));
    let anim_id = Id::new(("qcut_modal_anim", id));
    let closing = ctx.data(|d| d.get_temp::<bool>(closing_id).unwrap_or(false));
    let raw = ctx.animate_bool_with_time(anim_id, !closing, 0.16);
    if raw > 0.0 && raw < 1.0 {
        ctx.request_repaint();
    }
    let t = raw * raw * (3.0 - 2.0 * raw);
    let screen = ctx.viewport_rect();
    let mut close_clicked = false;

    // Backdrop (separate layer so only the panel scales).
    egui::Area::new(Id::new(("qcut_modal_backdrop", id)))
        .order(Order::Background)
        .fixed_pos(screen.min)
        .interactable(!closing)
        .fade_in(false)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                rect,
                0.0,
                Color32::from_black_alpha((150.0 * t).round() as u8),
            );
            if resp.clicked() {
                close_clicked = true;
            }
        });

    let panel_id = Id::new(("qcut_modal_panel", id));
    let resp = egui::Area::new(panel_id)
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .movable(false)
        .interactable(!closing)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_opacity(t);
            Frame::new()
                .fill(theme::panel())
                .stroke(Stroke::new(1.0, theme::line()))
                .corner_radius(10)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: theme::shadow(),
                })
                .show(ui, |ui| {
                    ui.set_width(width);
                    Frame::new()
                        .inner_margin(Margin {
                            left: 20,
                            right: 12,
                            top: 12,
                            bottom: 12,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                                ui.painter()
                                    .rect_filled(ir, CornerRadius::same(6), theme::panel2());
                                paint_icon_center(ui, ic, ir.center(), 15.0, theme::accent(), 1.9);
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(title)
                                        .font(theme::font_semibold(17.0))
                                        .color(theme::text()),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icons::icon_btn(ui, Ic::X, 16.0, false, !closing, "Đóng") {
                                        close_clicked = true;
                                    }
                                });
                            });
                        });
                    let (line_rect, _) =
                        ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
                    ui.painter().rect_filled(line_rect, 0, theme::line());
                    Frame::new()
                        .inner_margin(Margin {
                            left: 20,
                            right: 20,
                            top: 16,
                            bottom: 20,
                        })
                        .show(ui, |ui| {
                            ui.set_width(width - 40.0);
                            add(ui)
                        })
                        .inner
                })
                .inner
        })
        .inner;

    modal_scale_center(ctx, LayerId::new(Order::Foreground, panel_id), t);

    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if !closing && (close_clicked || esc) {
        ctx.data_mut(|d| d.insert_temp(closing_id, true));
        ctx.request_repaint();
    }
    let finished = closing && raw <= 0.001;
    if finished {
        ctx.data_mut(|d| d.insert_temp(closing_id, false));
    }
    (!finished, resp)
}

pub(super) fn field_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::font_medium(12.0))
            .color(theme::muted()),
    );
}

// ---------------------------------------------------------------------------
// Dashboard
// ---------------------------------------------------------------------------

fn social_btn(ui: &mut Ui, ic: Ic, tip: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
    let id = ui
        .scope_id()
        .with(("social_btn", tip, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::panel2());
    }
    let color = if hovered { theme::accent() } else { theme::muted() };
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(8),
        Stroke::new(1.0, theme::line()),
        StrokeKind::Inside,
    );
    paint_icon_center(ui, ic, rect.center(), 16.0, color, 1.8);
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let _ = resp.clone().on_hover_text(tip);
    }
    resp.clicked()
}

fn link_row(ui: &mut Ui, ic: Ic, text: &str, tip: &str) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::hover());
    let id = ui
        .scope_id()
        .with(("link_row", text, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered();
    let color = if hovered { theme::accent() } else { theme::muted() };
    paint_icon_center(ui, ic, Pos2::new(rect.left() + 7.0, rect.center().y), 13.0, color, 1.8);
    ui.painter().text(
        Pos2::new(rect.left() + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        theme::font(12.0),
        color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let _ = resp.clone().on_hover_text(tip);
    }
    resp.clicked()
}

fn side_tool_row(ui: &mut Ui, ic: Ic, label: &str, tip: &str) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::hover());
    let id = ui
        .scope_id()
        .with(("side_tool", tip, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered();
    let box_rect = Rect::from_min_size(rect.min, Vec2::splat(32.0));
    if hovered {
        ui.painter()
            .rect_filled(box_rect, CornerRadius::same(8), theme::panel2());
    }
    ui.painter().rect_stroke(
        box_rect.shrink(0.5),
        CornerRadius::same(8),
        Stroke::new(1.0, if hovered { theme::accent_line() } else { theme::line() }),
        StrokeKind::Inside,
    );
    paint_icon_center(
        ui,
        ic,
        box_rect.center(),
        16.0,
        if hovered { theme::accent() } else { theme::muted() },
        1.8,
    );
    ui.painter().text(
        Pos2::new(box_rect.right() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::font(12.0),
        if hovered { theme::text() } else { theme::muted() },
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let _ = resp.clone().on_hover_text(tip);
    }
    resp.clicked()
}

fn project_date(raw: &str) -> String {
    let date = raw.get(0..10).unwrap_or(raw);
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() == 3 {
        let y = parts[0];
        let m = parts[1].trim_start_matches('0');
        let d = parts[2].trim_start_matches('0');
        format!("{}/{}/{}", d, m, y)
    } else {
        date.to_string()
    }
}

/// Nền chuyển màu bo góc cho ô "Dự án mới".
fn paint_hero(painter: &egui::Painter, r: Rect, hovered: bool) {
    const RAD: f32 = 14.0;
    let lift = if hovered { 18 } else { 0 };
    let color = |x: f32| {
        let t = ((x - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
        Color32::from_rgb(
            mix(0.0, 66.0).saturating_add(lift),
            mix(166.0, 82.0).saturating_add(lift),
            mix(184.0, 214.0).saturating_add(lift),
        )
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.center(), color(r.center().x));
    let corners = [
        (Pos2::new(r.right() - RAD, r.top() + RAD), -90.0_f32),
        (Pos2::new(r.right() - RAD, r.bottom() - RAD), 0.0),
        (Pos2::new(r.left() + RAD, r.bottom() - RAD), 90.0),
        (Pos2::new(r.left() + RAD, r.top() + RAD), 180.0),
    ];
    for (center, start) in corners {
        for step in 0..=8 {
            let angle = (start + step as f32 * 90.0 / 8.0).to_radians();
            let p = Pos2::new(center.x + RAD * angle.cos(), center.y + RAD * angle.sin());
            mesh.colored_vertex(p, color(p.x));
        }
    }
    let n = mesh.vertices.len() as u32 - 1;
    for i in 1..=n {
        mesh.add_triangle(0, i, i % n + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn project_card(
    ui: &mut Ui,
    sum: &ProjectSummary,
    thumb: Option<&TextureHandle>,
    open_id: &mut Option<String>,
    dup_id: &mut Option<String>,
    rename_start: &mut Option<(String, String)>,
    delete_start: &mut Option<(String, String)>,
) {
    let w = ui.available_width().max(200.0);
    let thumb_h = (((w - 12.0) * 9.0 / 16.0).round()).max(90.0);
    let card_h = thumb_h + 106.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, card_h), Sense::hover());
    let thumb_rect = Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::new(w - 12.0, thumb_h));
    let id = ui
        .scope_id()
        .with(("pcard", &sum.id, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let thumb_resp = ui.interact(thumb_rect, id.with("thumb"), Sense::click());
    let hovered_card = ui.rect_contains_pointer(rect);
    let hovered_thumb = ui.rect_contains_pointer(thumb_rect);

    let painter = ui.painter().with_clip_rect(rect.expand(2.0));
    painter.rect(
        rect,
        CornerRadius::same(10),
        theme::panel(),
        Stroke::new(
            1.0,
            if hovered_card {
                theme::accent_line()
            } else {
                theme::line()
            },
        ),
        StrokeKind::Inside,
    );
    painter.rect_filled(thumb_rect, CornerRadius::same(7), theme::panel2());
    if let Some(tex) = thumb {
        paint_tex_cover(&painter, tex, thumb_rect);
    } else {
        paint_icon_center(
            ui,
            if sum.media.is_some() { Ic::Film } else { Ic::Clapperboard },
            thumb_rect.center(),
            40.0,
            theme::muted().gamma_multiply(0.8),
            1.6,
        );
    }
    painter.rect_stroke(
        thumb_rect,
        CornerRadius::same(7),
        Stroke::new(1.0, theme::line().gamma_multiply(0.8)),
        StrokeKind::Inside,
    );

    // Duration pill.
    if let Some(m) = &sum.media {
        if m.duration > 0.0 {
            let txt = format_time(m.duration);
            let tw = painter
                .layout_no_wrap(txt.clone(), theme::font_medium(12.0), Color32::WHITE)
                .size()
                .x;
            let pr = Rect::from_min_size(
                Pos2::new(thumb_rect.right() - tw - 24.0, thumb_rect.bottom() - 28.0),
                Vec2::new(tw + 14.0, 20.0),
            );
            painter.rect_filled(pr, CornerRadius::same(5), Color32::from_black_alpha(180));
            painter.text(
                pr.center(),
                Align2::CENTER_CENTER,
                txt,
                theme::font_medium(12.0),
                Color32::WHITE,
            );
        }
    }

    // Hover overlay on the thumbnail.
    if hovered_thumb {
        painter.rect_filled(thumb_rect, CornerRadius::same(7), Color32::from_black_alpha(95));
        paint_icon_center(ui, Ic::FolderOpen, thumb_rect.center(), 30.0, Color32::WHITE, 1.8);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if thumb_resp.clicked() {
        *open_id = Some(sum.id.clone());
    }

    // Text info.
    let info_left = rect.left() + 14.0;
    let name_y = thumb_rect.bottom() + 13.0;
    let name_font = theme::font_semibold(15.0);
    let name_max = fit_chars(w - 28.0, 7.6);
    painter.text(
        Pos2::new(info_left, name_y),
        Align2::LEFT_TOP,
        truncate_chars(&sum.name, name_max),
        name_font,
        theme::text(),
    );

    let date_y = name_y + 25.0;
    paint_icon_center(ui, Ic::Clock3, Pos2::new(info_left + 7.0, date_y + 8.0), 13.0, theme::muted(), 1.8);
    painter.text(
        Pos2::new(info_left + 19.0, date_y + 8.0),
        Align2::LEFT_CENTER,
        project_date(&sum.updated),
        theme::font(12.0),
        theme::muted(),
    );
    painter.text(
        Pos2::new(rect.right() - 14.0, date_y + 8.0),
        Align2::RIGHT_CENTER,
        format!("{} câu", sum.segments),
        theme::font(12.0),
        theme::muted(),
    );

    // Status tag.
    let (tag_text, tag_color, tag_danger, tag_neutral) = match sum.status.as_str() {
        "processing" => ("Đang xử lý", theme::accent(), false, false),
        "queued" => ("Đang chờ", theme::accent(), false, false),
        "failed" => ("Tác vụ lỗi", theme::err(), true, false),
        _ => {
            if sum.media.is_some() {
                ("Sẵn sàng chỉnh sửa", theme::accent(), false, false)
            } else {
                ("Chờ import", theme::muted(), false, true)
            }
        }
    };
    let tag_font = theme::font_medium(12.0);
    let tag_tw = painter
        .layout_no_wrap(tag_text.to_owned(), tag_font.clone(), tag_color)
        .size()
        .x;
    let tag_rect = Rect::from_min_size(
        Pos2::new(info_left, rect.bottom() - 39.0),
        Vec2::new(tag_tw + 16.0, 24.0),
    );
    let tag_bg = if tag_danger {
        Color32::from_rgba_unmultiplied(tag_color.r(), tag_color.g(), tag_color.b(), 30)
    } else if tag_neutral {
        theme::panel2()
    } else {
        theme::accent_soft()
    };
    painter.rect_filled(tag_rect, CornerRadius::same(6), tag_bg);
    painter.text(
        tag_rect.center(),
        Align2::CENTER_CENTER,
        tag_text,
        tag_font,
        tag_color,
    );

    // Action icon buttons (rename / duplicate / delete).
    let btn_area = Rect::from_min_max(
        Pos2::new(rect.right() - 106.0, rect.bottom() - 43.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 9.0),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(btn_area)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 2.0;
    if icons::mini_btn(&mut child, Ic::Pencil, 15.0, theme::muted(), "Đổi tên project", true) {
        *rename_start = Some((sum.id.clone(), sum.name.clone()));
    }
    if icons::mini_btn(&mut child, Ic::Copy, 15.0, theme::muted(), "Nhân bản project", true) {
        *dup_id = Some(sum.id.clone());
    }
    if icons::mini_btn(&mut child, Ic::Trash, 15.0, theme::muted(), "Xóa project", true) {
        *delete_start = Some((sum.id.clone(), sum.name.clone()));
    }
}

impl super::App {
    pub(super) fn dashboard_shell(&mut self, ui: &mut Ui, ctx: &Context) {
        self.ensure_dashboard_thumbs(ctx);
        let mut open_id: Option<String> = None;
        let mut dup_id: Option<String> = None;
        let mut rename_start: Option<(String, String)> = None;
        let mut delete_start: Option<(String, String)> = None;
        let mut open_settings = false;
        let mut open_account_tab = false;
        let mut open_login_modal = false;
        let mut open_plans_modal = false;
        let mut open_blank_modal = false;
        let mut pick_file_clicked = false;
        let mut close_create = false;
        let mut close_delete = false;
        let mut close_rename = false;
        let mut submit_create = false;
        let mut submit_delete = false;
        let mut submit_rename = false;
        let mut toggle_theme = false;
        let mut copied_mail = false;
        let mut open_url: Option<&'static str> = None;

        let projects = self.projects.clone();
        let thumbs: Vec<Option<TextureHandle>> = projects
            .iter()
            .map(|s| s.media.as_ref().and_then(|m| self.thumbs.get(&m.thumbnail).cloned()))
            .collect();
        let logo = self.logo_tex.clone();
        let dash_account = self
            .account
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();

        // Root title strip: dragging empty top-48px space moves the window. Interactive
        // widgets rendered afterwards sit above this interaction.
        let root_rect = ui.available_rect_before_wrap();
        let title_drag_rect = Rect::from_min_size(
            root_rect.min,
            Vec2::new(root_rect.width(), 48.0_f32.min(root_rect.height())),
        );
        let title_drag = ui.interact(
            title_drag_rect,
            Id::new("dash_titlebar_drag"),
            Sense::click_and_drag(),
        );

        // ---- sidebar ----
        egui::Panel::left("dash_sidebar")
            .resizable(false)
            .default_size(240.0)
            .min_size(240.0)
            .max_size(240.0)
            .frame(
                Frame::new()
                    .fill(theme::panel())
                    .inner_margin(Margin {
                        left: 16,
                        right: 16,
                        // macOS: leave room for the native traffic lights that
                        // overlay the top-left corner of the content view.
                        top: if is_macos() { 40 } else { 20 },
                        bottom: 16,
                    }),
            )
            .show(ui, |ui| {
                // Brand
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (lr, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    ui.painter()
                        .rect_filled(lr, CornerRadius::same(10), theme::panel2());
                    if let Some(tex) = &logo {
                        let sz = tex.resolution_vec2();
                        if sz.x > 0.0 && sz.y > 0.0 {
                            let s = (lr.width() / sz.x).min(lr.height() / sz.y);
                            let r = Rect::from_center_size(lr.center(), sz * s);
                            ui.painter().image(
                                tex.id(),
                                r,
                                Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                    } else {
                        paint_icon_center(ui, Ic::Clapperboard, lr.center(), 20.0, theme::accent(), 1.9);
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(
                                RichText::new("QCut")
                                    .font(theme::font_bold(19.0))
                                    .color(theme::text()),
                            );
                            ui.label(
                                RichText::new("Studio")
                                    .font(theme::font(19.0))
                                    .color(theme::muted()),
                            );
                        });
                        ui.label(
                            RichText::new("Video đa ngôn ngữ")
                                .font(theme::font(12.0))
                                .color(theme::muted()),
                        );
                    });
                });
                ui.add_space(24.0);
                let _ = side_nav(ui, Ic::House, "Bắt đầu", true, 44.0, 14.0);
                if side_nav(ui, Ic::BadgeInfo, "Gói & Token", false, 44.0, 14.0) {
                    open_plans_modal = true;
                }
                if side_nav(ui, Ic::Settings2, "Cài đặt", false, 44.0, 14.0) {
                    open_settings = true;
                }

                // Footer pinned to bottom.
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    // Bottom-left account button: login popup / account & balance.
                    if dashboard_account_button(ui, &dash_account) {
                        if dash_account.logged_in {
                            open_account_tab = true;
                        } else {
                            open_login_modal = true;
                        }
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if social_btn(ui, Ic::Share2, "Facebook") {
                            open_url = Some("https://www.facebook.com/quyetdzz.210");
                        }
                        if social_btn(ui, Ic::ListMusic, "TikTok") {
                            open_url = Some("https://www.tiktok.com/@quyet.210");
                        }
                    });
                    ui.add_space(10.0);
                    if link_row(ui, Ic::Mail, "quyetguic@gmail.com", "Bấm để sao chép email") {
                        copied_mail = true;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "© {} QCut Studio. All rights reserved.",
                            2026
                        ))
                        .font(theme::font(12.0))
                        .color(theme::muted()),
                    );
                    ui.add_space(12.0);
                    let (line_rect, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().rect_filled(line_rect, 0, theme::line());
                    ui.add_space(10.0);
                    let dark = theme::is_dark();
                    if side_tool_row(
                        ui,
                        if dark { Ic::Sun } else { Ic::Moon },
                        if dark {
                            "Chuyển sang giao diện sáng"
                        } else {
                            "Chuyển sang giao diện tối"
                        },
                        "Đổi giao diện",
                    ) {
                        toggle_theme = true;
                    }
                });
            });

        // ---- main ----
        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::bg()).inner_margin(Margin::same(0)))
            .show(ui, |ui| {
                let full = ui.available_rect_before_wrap();
                let bar_h = 48.0_f32.min(full.height());
                let bar_rect = Rect::from_min_size(full.min, Vec2::new(full.width(), bar_h));
                ui.painter().rect_filled(bar_rect, 0, theme::panel());
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        Pos2::new(bar_rect.left(), bar_rect.bottom() - 1.0),
                        Vec2::new(bar_rect.width(), 1.0),
                    ),
                    0,
                    theme::line(),
                );
                if !is_macos() {
                    let mut bar_ui = ui.new_child(
                        UiBuilder::new()
                            .max_rect(bar_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    bar_ui.set_clip_rect(bar_rect.intersect(ui.clip_rect()));
                    window_controls(&mut bar_ui, bar_rect);
                }
                let content_rect =
                    Rect::from_min_max(Pos2::new(full.left(), bar_rect.bottom()), full.max);
                let mut content_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(content_rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                content_ui.set_clip_rect(content_rect.intersect(ui.clip_rect()));
                Frame::new()
                    .fill(theme::bg())
                    .inner_margin(Margin {
                        left: 32,
                        // Compensate for the solid scroll bar so the right gutter
                        // visually matches the left one.
                        right: 12,
                        top: 20,
                        bottom: 24,
                    })
                    .show(&mut content_ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("dash_scroll_v2")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);

                        // Create area: cả banner là nút tạo dự án.
                        let avail_w = ui.available_width();
                        let (area, banner) =
                            ui.allocate_exact_size(Vec2::new(avail_w, 156.0), Sense::click());
                        paint_hero(ui.painter(), area, banner.hovered());
                        let c = area.center();
                        paint_icon_center(
                            ui,
                            Ic::Plus,
                            Pos2::new(c.x - 62.0, c.y - 10.0),
                            24.0,
                            Color32::WHITE,
                            2.4,
                        );
                        ui.painter().text(
                            Pos2::new(c.x - 40.0, c.y - 10.0),
                            Align2::LEFT_CENTER,
                            "Dự án mới",
                            theme::font_semibold(19.0),
                            Color32::WHITE,
                        );
                        ui.painter().text(
                            Pos2::new(c.x, c.y + 24.0),
                            Align2::CENTER_CENTER,
                            "Chọn video hoặc audio — MP4, MOV, MKV, MP3, WAV",
                            theme::font(12.0),
                            Color32::from_white_alpha(210),
                        );
                        if banner.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if banner.clicked() {
                            pick_file_clicked = true;
                        }
                        ui.add_space(8.0);
                        if icons::btn_small(ui, Some(Ic::Upload), "Tạo dự án trống", Btn::Secondary) {
                            open_blank_modal = true;
                        }

                        ui.add_space(20.0);

                        // Projects header.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new("Dự án của bạn")
                                    .font(theme::font_semibold(17.0))
                                    .color(theme::text()),
                            );
                            ui.label(
                                RichText::new(format!("{}", projects.len()))
                                    .font(theme::font_medium(12.5))
                                    .color(theme::muted()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                search_box(ui, &mut self.dash_query, "Tìm dự án…", 240.0);
                            });
                        });
                        ui.add_space(12.0);

                        let q = self.dash_query.trim().to_lowercase();
                        let shown: Vec<usize> = (0..projects.len())
                            .filter(|&i| {
                                q.is_empty() || projects[i].name.to_lowercase().contains(&q)
                            })
                            .collect();

                        if projects.is_empty() {
                            let (r, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 250.0),
                                Sense::hover(),
                            );
                            let mut child = ui.new_child(
                                UiBuilder::new()
                                    .max_rect(r)
                                    .layout(Layout::top_down(Align::Center)),
                            );
                            child.add_space(34.0);
                            paint_icon_center(
                                &mut child,
                                Ic::Film,
                                Pos2::new(r.center().x, r.top() + 72.0),
                                48.0,
                                theme::line_strong(),
                                1.6,
                            );
                            child.add_space(6.0);
                            child.label(
                                RichText::new(
                                    "Dự án được lưu tự động. Bắt đầu bằng cách tạo dự án mới.",
                                )
                                .font(theme::font(13.0))
                                .color(theme::muted()),
                            );
                        } else if shown.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Không có dự án nào khớp “{}”.",
                                        self.dash_query.trim()
                                    ))
                                    .font(theme::font(13.0))
                                    .color(theme::muted()),
                                );
                            });
                        } else {
                            let gap = 20.0;
                            let avail = ui.available_width();
                            let cols = (((avail + gap) / (270.0 + gap)).floor() as usize).clamp(1, 5);
                            for row in shown.chunks(cols) {
                                ui.columns(cols, |columns| {
                                    for (ci, idx) in row.iter().enumerate() {
                                        let col_ui = &mut columns[ci];
                                        project_card(
                                            col_ui,
                                            &projects[*idx],
                                            thumbs.get(*idx).and_then(|t| t.as_ref()),
                                            &mut open_id,
                                            &mut dup_id,
                                            &mut rename_start,
                                            &mut delete_start,
                                        );
                                    }
                                });
                                ui.add_space(gap);
                            }
                        }
                    });
                    });
            });
        // macOS: traffic lights over the top-left sidebar strip, vertically
        // centred with the 48px header. Registered after the drag surface so
        // clicks on the buttons win over window dragging.
        if is_macos() {
            let strip = Rect::from_min_size(
                root_rect.min,
                Vec2::new(MAC_TITLE_INSET, 48.0_f32.min(root_rect.height())),
            );
            window_controls(ui, strip);
        }
        titlebar_drag_handle(ctx, &title_drag);

        // ---- actions ----
        if toggle_theme {
            theme::toggle(&self.db.root, ctx);
        }
        if copied_mail {
            ctx.copy_text("quyetguic@gmail.com".to_string());
            self.toast("Đã sao chép email: quyetguic@gmail.com");
        }
        if let Some(url) = open_url {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        if open_settings {
            self.open_settings(None);
        }
        if open_account_tab {
            self.open_settings(Some(super::SettingsTab::Account));
        }
        if open_login_modal {
            self.show_login_modal = true;
            let base = crate::account::api_base(&self.settings.update_url);
            crate::account::load_packages(self.account.clone(), base, Some(ctx.clone()));
        }
        if open_plans_modal {
            self.show_plans_modal = true;
            let base = crate::account::api_base(&self.settings.update_url);
            crate::account::load_packages(self.account.clone(), base.clone(), Some(ctx.clone()));
            if let Some(token) = crate::account::token() {
                crate::account::refresh(self.account.clone(), base, token, Some(ctx.clone()));
            }
        }
        if open_blank_modal {
            self.dash_create_open = true;
            self.rename_id = None;
            self.rename_name = "Untitled project".to_string();
        }
        if let Some(id) = open_id {
            self.open_project(&id);
        }
        if let Some(id) = dup_id {
            match self.db.duplicate_project(&id) {
                Ok(p) => {
                    self.refresh_projects();
                    self.toast(format!("Đã nhân bản: {}", p.name));
                }
                Err(e) => self.toast_err(e),
            }
        }
        if let Some((id, name)) = rename_start {
            self.rename_id = Some(id);
            self.rename_name = name;
        }
        if let Some((id, _name)) = delete_start {
            self.confirm_delete = Some(id);
        }
        if pick_file_clicked {
            self.dashboard_pick_and_create();
        }

        // ---- modals ----
        // Create blank project modal.
        if self.dash_create_open {
            let (open, enter_pressed) = modal_shell(
                ctx,
                "dash_create_modal",
                "Tạo project trống",
                Ic::Plus,
                440.0,
                |ui| {
                    field_label(ui, "Tên project");
                    ui.add_space(2.0);
                    let edit = TextEdit::singleline(&mut self.rename_name)
                        .hint_text("Untitled project")
                        .desired_width(f32::INFINITY)
                        .font(theme::font(14.0))
                        .margin(Margin::symmetric(10, 9))
                        .show_ctx(ui);
                    if !ui.memory(|m| m.focused().is_some()) {
                        edit.request_focus();
                    }
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Project sẽ được lưu tự động. Bạn có thể đổi tên bất cứ lúc nào.")
                            .font(theme::font(12.0))
                            .color(theme::muted()),
                    );
                    ui.add_space(16.0);
                    let enabled = !self.rename_name.trim().is_empty();
                    let mut submit = false;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if icons::btn_enabled(
                            ui,
                            Some(Ic::Plus),
                            "Tạo project",
                            Btn::Primary,
                            enabled,
                            "",
                        ) {
                            submit = true;
                        }
                        if icons::btn(ui, "Hủy", Btn::Secondary) {
                            close_create = true;
                        }
                    });
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    submit || (enter && enabled)
                },
            );
            if !open {
                close_create = true;
            }
            if enter_pressed {
                submit_create = true;
            }
            if submit_create && !close_create {
                let name = self.rename_name.trim().to_string();
                if name.is_empty() {
                    self.toast_err("Tên dự án không được để trống");
                } else {
                    match self.db.insert_project(&name) {
                        Ok(p) => {
                            self.dash_create_open = false;
                            self.rename_name.clear();
                            self.toast("Đã tạo dự án");
                            self.open_project(&p.id);
                            return;
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
            }
            if close_create {
                self.dash_create_open = false;
                if self.rename_id.is_none() {
                    self.rename_name.clear();
                }
            }
        }

        // Rename project modal.
        if let Some(id) = self.rename_id.clone() {
            if !self.dash_create_open {
                let (open, submit) = modal_shell(
                    ctx,
                    "dash_rename_modal",
                    "Đổi tên project",
                    Ic::Pencil,
                    440.0,
                    |ui| {
                        field_label(ui, "Tên project");
                        ui.add_space(2.0);
                        let edit = TextEdit::singleline(&mut self.rename_name)
                            .hint_text("Tên project")
                            .desired_width(f32::INFINITY)
                            .font(theme::font(14.0))
                            .margin(Margin::symmetric(10, 9))
                            .show_ctx(ui);
                        if !ui.memory(|m| m.focused().is_some()) {
                            edit.request_focus();
                        }
                        ui.add_space(16.0);
                        let enabled = !self.rename_name.trim().is_empty();
                        let mut submit = false;
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if icons::btn_enabled(ui, None, "Lưu tên", Btn::Primary, enabled, "") {
                                submit = true;
                            }
                            if icons::btn(ui, "Hủy", Btn::Secondary) {
                                close_rename = true;
                            }
                        });
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        submit || (enter && enabled)
                    },
                );
                if !open {
                    close_rename = true;
                }
                if submit && !close_rename {
                    submit_rename = true;
                }
                if close_rename {
                    self.rename_id = None;
                    self.rename_name.clear();
                } else if submit_rename {
                    let name = self.rename_name.trim().to_string();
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
                                self.rename_id = None;
                                self.rename_name.clear();
                            }
                            Err(e) => self.toast_err(e),
                        }
                    }
                }
            }
        }

        // Delete project modal.
        if let Some(id) = self.confirm_delete.clone() {
            let name = projects
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let (open, submit) = modal_shell(
                ctx,
                "dash_delete_modal",
                "Xóa project?",
                Ic::Trash,
                460.0,
                |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Bạn muốn xóa project “{}”?",
                            truncate_chars(&name, 80)
                        ))
                        .font(theme::font(14.0))
                        .color(theme::text()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Thao tác này không thể hoàn tác.")
                            .font(theme::font(12.5))
                            .color(theme::muted()),
                    );
                    ui.add_space(18.0);
                    let mut submit = false;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if icons::btn_icon(ui, Ic::Trash, "Xóa project", Btn::Danger) {
                            submit = true;
                        }
                        if icons::btn(ui, "Hủy", Btn::Secondary) {
                            close_delete = true;
                        }
                    });
                    submit
                },
            );
            if !open {
                close_delete = true;
            }
            if close_delete {
                self.confirm_delete = None;
            } else if submit {
                match self.db.delete_project(&id) {
                    Ok(_) => {
                        self.refresh_projects();
                        self.toast("Đã xóa dự án");
                    }
                    Err(e) => self.toast_err(e),
                }
                self.confirm_delete = None;
            }
        }
    }

    fn dashboard_pick_and_create(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Video / Audio",
                &[
                    "mp4", "mov", "mkv", "webm", "avi", "m4v", "mpeg", "mpg", "mp3", "wav",
                    "m4a", "aac", "flac", "ogg", "opus",
                ],
            )
            .pick_file()
        else {
            return;
        };
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled project".to_string());
        let name: String = if stem.trim().is_empty() {
            "Untitled project".to_string()
        } else {
            stem.chars().take(200).collect()
        };
        match self.db.insert_project(&name) {
            Ok(proj) => match self.db.link_asset(&path.to_string_lossy()) {
                Ok((file, orig)) => {
                    self.toast(format!("Đã tạo dự án: {}", proj.name));
                    self.open_project(&proj.id);
                    if let Some(mut p) = self.project.take() {
                        self.enqueue_for(&mut p, "import", json!({"file": file, "name": orig}));
                        self.project = Some(p);
                    }
                }
                Err(e) => {
                    self.toast_err(e);
                    self.open_project(&proj.id);
                }
            },
            Err(e) => self.toast_err(e),
        }
    }

    // -----------------------------------------------------------------------
    // Jobs / warnings modal
    // -----------------------------------------------------------------------

    pub(super) fn jobs_modal(&mut self, ctx: &Context, p: &mut Project) {
        if !self.show_jobs {
            return;
        }
        let warns = warnings(p);
        let jobs = self.jobs.clone();
        let mut warning_click: Option<WarningItem> = None;
        let mut cancel_id: Option<String> = None;
        let mut retry_id: Option<String> = None;
        let mut reveal_path: Option<String> = None;

        let (open, _) = modal_shell(
            ctx,
            "jobs_modal",
            "Lịch sử tác vụ & cảnh báo",
            Ic::ListChecks,
            740.0,
            |ui| {
                let jobs_max_h = (ctx.content_rect().height() - 380.0).clamp(150.0, 340.0);

                // ---- Warnings ----
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let warn_color = if warns.is_empty() { theme::ok() } else { theme::warn() };
                    icons::icon(
                        ui,
                        if warns.is_empty() { Ic::CircleCheck } else { Ic::CircleAlert },
                        15.0,
                        warn_color,
                    );
                    ui.label(
                        RichText::new("Cảnh báo")
                            .font(theme::font_semibold(13.5))
                            .color(theme::text()),
                    );
                    Frame::new()
                        .fill(theme::panel2())
                        .corner_radius(4)
                        .inner_margin(Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{}", warns.len()))
                                    .font(theme::font_medium(11.0))
                                    .color(theme::muted()),
                            );
                        });
                    if !warns.is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new("Bấm vào cảnh báo để tới mốc thời gian")
                                    .font(theme::font(11.0))
                                    .color(theme::muted()),
                            );
                        });
                    }
                });
                ui.add_space(6.0);
                if warns.is_empty() {
                    Frame::new()
                        .fill(theme::panel2())
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("Không có cảnh báo.")
                                    .font(theme::font(12.0))
                                    .color(theme::ok()),
                            );
                        });
                } else {
                    Frame::new()
                        .fill(theme::panel2())
                        .stroke(Stroke::new(1.0, theme::line()))
                        .corner_radius(6)
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical()
                                .id_salt("jobs_warns_scroll")
                                .max_height(150.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                                    for w in &warns {
                                        Frame::new()
                                            .fill(theme::panel())
                                            .corner_radius(5)
                                            .inner_margin(Margin::symmetric(8, 4))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 8.0;
                                                    if let Some(t) = w.time {
                                                        Frame::new()
                                                            .fill(theme::panel3())
                                                            .corner_radius(3)
                                                            .inner_margin(Margin::symmetric(5, 1))
                                                            .show(ui, |ui| {
                                                                ui.label(
                                                                    RichText::new(format_time(t))
                                                                        .font(theme::font_medium(10.5))
                                                                        .color(theme::muted()),
                                                                );
                                                            });
                                                    }
                                                    let r = ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&w.text)
                                                                .font(theme::font(12.0))
                                                                .color(theme::text()),
                                                        )
                                                        .sense(Sense::click())
                                                        .wrap(),
                                                    );
                                                    if r.hovered() {
                                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                                    }
                                                    if r.on_hover_text("Bấm để tới câu / mốc thời gian").clicked() {
                                                        warning_click = Some(w.clone());
                                                    }
                                                });
                                            });
                                    }
                                });
                        });
                }
                ui.add_space(12.0);
                let (line_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(line_rect, 0, theme::line());
                ui.add_space(12.0);

                // ---- Jobs ----
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    icons::icon(ui, Ic::ListChecks, 15.0, theme::accent());
                    ui.label(
                        RichText::new("Tác vụ")
                            .font(theme::font_semibold(13.5))
                            .color(theme::text()),
                    );
                    Frame::new()
                        .fill(theme::panel2())
                        .corner_radius(4)
                        .inner_margin(Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{}", jobs.len()))
                                    .font(theme::font_medium(11.0))
                                    .color(theme::muted()),
                            );
                        });
                });
                ui.add_space(6.0);
                if jobs.is_empty() {
                    Frame::new()
                        .fill(theme::panel2())
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("Chưa có tác vụ nào.")
                                    .font(theme::font(12.0))
                                    .color(theme::muted()),
                            );
                        });
                } else {
                    ScrollArea::vertical()
                        .id_salt("jobs_list_scroll")
                        .max_height(jobs_max_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for job in &jobs {
                                let is_active =
                                    job.status == "queued" || job.status == "processing";
                                let sc = status_color(&job.status);
                                Frame::new()
                                    .fill(theme::panel2())
                                    .stroke(Stroke::new(1.0, theme::line()))
                                    .corner_radius(7)
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 7.0;
                                            // Status dot
                                            let (dot, _) = ui.allocate_exact_size(
                                                Vec2::splat(8.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(dot.center(), 3.5, sc);
                                            ui.label(
                                                RichText::new(kind_label(&job.kind))
                                                    .font(theme::font_semibold(12.5))
                                                    .color(theme::text()),
                                            );
                                            Frame::new()
                                                .fill(Color32::from_rgba_unmultiplied(
                                                    sc.r(), sc.g(), sc.b(), 26,
                                                ))
                                                .corner_radius(4)
                                                .inner_margin(Margin::symmetric(6, 2))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(status_label(&job.status))
                                                            .font(theme::font_medium(11.0))
                                                            .color(sc),
                                                    );
                                                });
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if is_active {
                                                        if icons::btn_small_enabled(
                                                            ui,
                                                            Some(Ic::X),
                                                            "Hủy",
                                                            Btn::DangerSoft,
                                                            true,
                                                            "",
                                                        ) {
                                                            cancel_id = Some(job.id.clone());
                                                        }
                                                    }
                                                    if job.status == "failed"
                                                        || job.status == "cancelled"
                                                    {
                                                        if icons::btn_small_enabled(
                                                            ui,
                                                            Some(Ic::RefreshCw),
                                                            "Thử lại",
                                                            Btn::Secondary,
                                                            true,
                                                            "",
                                                        ) {
                                                            retry_id = Some(job.id.clone());
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(6.0);
                                        let progress =
                                            (job.progress / 100.0).clamp(0.0, 1.0) as f32;
                                        progress_bar(ui, progress, sc);
                                        if !job.step.is_empty() {
                                            ui.add_space(3.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&job.step)
                                                        .font(theme::font(11.5))
                                                        .color(theme::muted()),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        if !job.error.is_empty() {
                                            ui.add_space(3.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&job.error)
                                                        .font(theme::font(11.5))
                                                        .color(theme::err()),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        if job.kind == "export" && job.status == "completed" {
                                            if let Some(path) = job_result_path(&self.db, job) {
                                                ui.add_space(4.0);
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&path)
                                                            .font(theme::font(11.5))
                                                            .color(theme::ok()),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.add_space(2.0);
                                                ui.horizontal(|ui| {
                                                    if icons::btn_small(
                                                        ui,
                                                        Some(Ic::Copy),
                                                        "Sao chép đường dẫn",
                                                        Btn::Secondary,
                                                    ) {
                                                        ui.ctx().copy_text(path.clone());
                                                    }
                                                    if icons::btn_small(
                                                        ui,
                                                        Some(Ic::FolderOpen),
                                                        "Mở thư mục",
                                                        Btn::Secondary,
                                                    ) {
                                                        reveal_path = Some(path.clone());
                                                    }
                                                });
                                            }
                                        }
                                    });
                                ui.add_space(6.0);
                            }
                        });
                }
            },
        );
        if !open {
            self.show_jobs = false;
        }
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
            self.show_jobs = false;
        }
        if let Some(id) = cancel_id {
            if let Err(e) = self.db.cancel_job(&id) {
                self.toast_err(e);
            }
            self.refresh_jobs_for(&p.id);
        }
        if let Some(id) = retry_id {
            match self.db.retry_job(&id) {
                Ok(_) => {
                    self.refresh_jobs_for(&p.id);
                    self.toast("Đã xếp hàng thử lại");
                }
                Err(e) => self.toast_err(e),
            }
        }
        if let Some(path) = reveal_path {
            Self::reveal_in_explorer(&path);
        }
    }
}

impl super::App {
    /// Login/register popup opened from the bottom-left account button on the
    /// project dashboard (and from the translation tab when using platform AI).
    pub(super) fn login_modal(&mut self, ctx: &Context) {
        let anim = modal_anim(ctx, Id::new("qcut_login_anim"), self.show_login_modal);
        if !self.show_login_modal && anim <= 0.001 {
            return;
        }
        let acc = self
            .account
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        if self.show_login_modal && acc.logged_in {
            self.show_login_modal = false;
            self.auth_register = false;
            self.acc_password.clear();
        }
        if acc.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(180));
        }
        let base = crate::account::api_base(&self.settings.update_url);
        let screen = ctx.viewport_rect();
        let mut backdrop_clicked = false;
        egui::Area::new(Id::new("qcut_login_backdrop"))
            .order(Order::Background)
            .fixed_pos(screen.min)
            .interactable(self.show_login_modal)
            .fade_in(false)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    Color32::from_black_alpha((140.0 * anim).round() as u8),
                );
                if resp.clicked() {
                    backdrop_clicked = true;
                }
            });

        let mut close = false;
        let win_w = 440.0_f32.min((screen.width() - 40.0).max(320.0));
        let win_h = if self.auth_register { 520.0_f32 } else { 460.0_f32 };
        egui::Window::new("Đăng nhập QCut AI")
            .id(Id::new("qcut_login_modal"))
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([win_w, win_h])
            .frame(
                Frame::new()
                    .fill(theme::panel())
                    .stroke(Stroke::new(1.0, theme::line()))
                    .corner_radius(CornerRadius::same(10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 12],
                        blur: 32,
                        spread: 0,
                        color: theme::shadow(),
                    })
                    .inner_margin(Margin::same(24)),
            )
            .show(ctx, |ui| {
                ui.set_opacity(anim);
                ui.set_width(win_w - 48.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if let Some(tex) = self.logo_tex.clone() {
                        let (lr, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                        paint_tex_contain(ui.painter(), &tex, lr);
                    }
                    ui.label(
                        RichText::new("QCut AI")
                            .font(theme::font_bold(20.0))
                            .color(theme::text()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icons::icon_btn(ui, Ic::X, 16.0, false, true, "Đóng") {
                            close = true;
                        }
                    });
                });
                ui.add_space(4.0);
                note(
                    ui,
                    "Đăng nhập để dùng model AI nền tảng QCut AI, nạp tiền VND và thanh toán theo giá /1M token.",
                    theme::muted(),
                    12.0,
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let w = ((ui.available_width() - 8.0) / 2.0).max(80.0);
                    if icons::btn_w(
                        ui,
                        "Đăng nhập",
                        if self.auth_register { Btn::Secondary } else { Btn::Primary },
                        w,
                        34.0,
                    ) {
                        self.auth_register = false;
                    }
                    if icons::btn_w(
                        ui,
                        "Đăng ký",
                        if self.auth_register { Btn::Primary } else { Btn::Secondary },
                        w,
                        34.0,
                    ) {
                        self.auth_register = true;
                    }
                });
                ui.add_space(4.0);
                let label = |ui: &mut Ui, text: &str| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .font(theme::font_medium(12.0))
                                .color(theme::muted()),
                        )
                        .wrap(),
                    );
                };
                label(ui, "Email");
                let _ = TextEdit::singleline(&mut self.acc_email)
                    .desired_width(ui.available_width())
                    .hint_text("ban@example.com")
                    .show_ctx(ui);
                if self.auth_register {
                    label(ui, "Tên hiển thị");
                    let _ = TextEdit::singleline(&mut self.acc_name)
                        .desired_width(ui.available_width())
                        .hint_text("Tên của bạn")
                        .show_ctx(ui);
                }
                label(ui, "Mật khẩu");
                let _ = TextEdit::singleline(&mut self.acc_password)
                    .password(true)
                    .desired_width(ui.available_width())
                    .hint_text("Ít nhất 6 ký tự")
                    .show_ctx_secret(ui);
                ui.add_space(6.0);
                let busy = acc.busy;
                if icons::btn_full(
                    ui,
                    Some(Ic::LockKeyhole),
                    if self.auth_register { "Tạo tài khoản" } else { "Đăng nhập" },
                    Btn::Primary,
                    38.0,
                ) && !busy
                {
                    if self.acc_email.trim().is_empty() || self.acc_password.is_empty() {
                        self.toast_err("Nhập email và mật khẩu");
                    } else if self.auth_register && self.acc_password.len() < 6 {
                        self.toast_err("Mật khẩu cần ít nhất 6 ký tự");
                    } else if self.auth_register {
                        crate::account::register_async(
                            self.account.clone(),
                            base.clone(),
                            self.db.root.clone(),
                            self.acc_email.clone(),
                            self.acc_password.clone(),
                            self.acc_name.clone(),
                            Some(ctx.clone()),
                        );
                    } else {
                        crate::account::login_async(
                            self.account.clone(),
                            base.clone(),
                            self.db.root.clone(),
                            self.acc_email.clone(),
                            self.acc_password.clone(),
                            Some(ctx.clone()),
                        );
                    }
                }
                if acc.busy {
                    note(ui, "Đang xử lý...", theme::accent(), 12.0);
                }
                if acc.free_tokens > 0.0 {
                    note(
                        ui,
                        &format!(
                            "Tặng {:.0}đ vào số dư khi đăng ký · trả phí AI theo giá /1M token",
                            acc.free_tokens
                        ),
                        theme::muted(),
                        12.0,
                    );
                }
                if !acc.message.is_empty() {
                    note(ui, &acc.message, theme::ok(), 12.0);
                }
                if !acc.error.is_empty() {
                    note(ui, &acc.error, theme::err(), 12.0);
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    if icons::btn_small(ui, None, "Đóng", Btn::Secondary) {
                        close = true;
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Máy chủ: {}", base))
                                .font(theme::font(11.0))
                                .color(theme::muted()),
                        )
                        .truncate(),
                    );
                });
            });
        modal_scale_center(ctx, LayerId::new(Order::Foreground, Id::new("qcut_login_modal")), anim);
        if close
            || backdrop_clicked
            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.show_login_modal = false;
            self.open_plans_after_login = false;
        }
    }

    /// Packages / pricing / top-up popup opened from the project dashboard sidebar.
    pub(super) fn plans_modal(&mut self, ctx: &Context) {
        let anim = modal_anim(ctx, Id::new("qcut_plans_anim"), self.show_plans_modal);
        if !self.show_plans_modal && anim <= 0.001 {
            return;
        }
        let logged_in = self
            .account
            .lock()
            .map(|s| s.logged_in)
            .unwrap_or(false);
        if self.show_plans_modal && !logged_in {
            // Packages/payment require an account: show the shared login/register
            // popup instead, then continue to this modal after login.
            self.show_plans_modal = false;
            self.show_login_modal = true;
            self.open_plans_after_login = true;
            let base = crate::account::api_base(&self.settings.update_url);
            crate::account::load_packages(self.account.clone(), base, Some(ctx.clone()));
            return;
        }
        let screen = ctx.viewport_rect();
        let mut backdrop_clicked = false;
        egui::Area::new(Id::new("qcut_plans_backdrop"))
            .order(Order::Background)
            .fixed_pos(screen.min)
            .interactable(self.show_plans_modal)
            .fade_in(false)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    Color32::from_black_alpha((140.0 * anim).round() as u8),
                );
                if resp.clicked() {
                    backdrop_clicked = true;
                }
            });
        let win_w = 620.0_f32.min((screen.width() - 48.0).max(360.0));
        let win_h = 640.0_f32.min((screen.height() - 48.0).max(320.0));
        let mut close = false;
        egui::Window::new("QCut AI · Gói & Token")
            .id(Id::new("qcut_plans_modal"))
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([win_w, win_h])
            .frame(
                Frame::new()
                    .fill(theme::panel())
                    .stroke(Stroke::new(1.0, theme::line()))
                    .corner_radius(CornerRadius::same(10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 12],
                        blur: 32,
                        spread: 0,
                        color: theme::shadow(),
                    })
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                ui.set_opacity(anim);
                let avail = ui.available_size();
                ui.set_width(avail.x);
                let (header, _) = ui.allocate_exact_size(Vec2::new(avail.x, 52.0), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(header.left(), header.bottom() - 1.0),
                        header.right_bottom(),
                    ),
                    0,
                    theme::line(),
                );
                {
                    let inner = header.shrink2(Vec2::new(20.0, 0.0));
                    let mut hui = ui.new_child(
                        UiBuilder::new()
                            .max_rect(inner)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    hui.spacing_mut().item_spacing.x = 8.0;
                    let (icon_rect, _) = hui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    paint_icon_center(
                        &mut hui,
                        Ic::BadgeInfo,
                        icon_rect.center(),
                        18.0,
                        theme::accent(),
                        1.9,
                    );
                    hui.label(
                        RichText::new("QCut AI · Gói & Token")
                            .font(theme::font_semibold(16.0))
                            .color(theme::text()),
                    );
                    hui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icons::icon_btn(ui, Ic::X, 16.0, false, true, "Đóng") {
                            close = true;
                        }
                    });
                }
                let body_h = (avail.y - 52.0).max(100.0);
                let (body_rect, _) = ui.allocate_exact_size(Vec2::new(avail.x, body_h), Sense::hover());
                let mut body = ui.new_child(
                    UiBuilder::new()
                        .max_rect(body_rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                ScrollArea::vertical()
                    .id_salt("plans_modal_scroll")
                    .auto_shrink([false, false])
                    .show(&mut body, |ui| {
                        Frame::new()
                            .inner_margin(Margin {
                                left: 20,
                                right: 12,
                                top: 16,
                                bottom: 20,
                            })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                self.settings_account_ui(ui, ctx);
                            });
                    });
            });
        modal_scale_center(ctx, LayerId::new(Order::Foreground, Id::new("qcut_plans_modal")), anim);
        if close
            || backdrop_clicked
            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.show_plans_modal = false;
        }
    }

    /// Popup for configuring the automatic 4-step pipeline before starting:
    /// Whisper/OCR, platform AI vs custom AI, and export video options.
    pub(super) fn auto_modal(&mut self, ctx: &Context) {
        let anim = modal_anim(ctx, Id::new("qcut_auto_anim"), self.show_auto_modal);
        if !self.show_auto_modal && anim <= 0.001 {
            return;
        }
        let screen = ctx.viewport_rect();
        let mut backdrop_clicked = false;
        egui::Area::new(Id::new("qcut_auto_backdrop"))
            .order(Order::Background)
            .fixed_pos(screen.min)
            .interactable(self.show_auto_modal)
            .fade_in(false)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    Color32::from_black_alpha((140.0 * anim).round() as u8),
                );
                if resp.clicked() {
                    backdrop_clicked = true;
                }
            });
        let acc = self
            .account
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        let has_media = self
            .project
            .as_ref()
            .map(|p| p.media.is_some())
            .unwrap_or(false);
        let (canvas_w, canvas_h) = self
            .project
            .as_ref()
            .map(|p| (p.canvas.width, p.canvas.height))
            .unwrap_or((1920.0, 1080.0));
        let win_w = 560.0_f32.min((screen.width() - 48.0).max(360.0));
        let win_h = 650.0_f32.min((screen.height() - 48.0).max(360.0));
        let mut close = false;
        let mut start = false;
        egui::Window::new("Tự động toàn bộ")
            .id(Id::new("qcut_auto_modal"))
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([win_w, win_h])
            .frame(
                Frame::new()
                    .fill(theme::panel())
                    .stroke(Stroke::new(1.0, theme::line()))
                    .corner_radius(CornerRadius::same(10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 12],
                        blur: 32,
                        spread: 0,
                        color: theme::shadow(),
                    })
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                ui.set_opacity(anim);
                let avail = ui.available_size();
                ui.set_width(avail.x);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (header, _) = ui.allocate_exact_size(Vec2::new(avail.x, 56.0), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(header.left(), header.bottom() - 1.0),
                        header.right_bottom(),
                    ),
                    0,
                    theme::line(),
                );
                {
                    let inner = header.shrink2(Vec2::new(20.0, 0.0));
                    let mut hui = ui.new_child(
                        UiBuilder::new()
                            .max_rect(inner)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    hui.spacing_mut().item_spacing.x = 8.0;
                    let (icon_rect, _) = hui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                    paint_icon_center(&mut hui, Ic::ListChecks, icon_rect.center(), 20.0, theme::accent(), 1.9);
                    hui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("Tự động toàn bộ 4 bước")
                                .font(theme::font_semibold(16.0))
                                .color(theme::text()),
                        );
                        ui.label(
                            RichText::new("Nhận dạng → Dịch → Lồng tiếng → Xuất video")
                                .font(theme::font(11.5))
                                .color(theme::muted()),
                        );
                    });
                    hui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icons::icon_btn(ui, Ic::X, 16.0, false, true, "Đóng") {
                            close = true;
                        }
                    });
                }
                let body_h = (avail.y - 56.0 - 58.0).max(120.0);
                let (body_rect, _) = ui.allocate_exact_size(Vec2::new(avail.x, body_h), Sense::hover());
                let mut body = ui.new_child(
                    UiBuilder::new()
                        .max_rect(body_rect)
                        .layout(Layout::top_down(Align::Min)),
                );
                ScrollArea::vertical()
                    .id_salt("auto_modal_scroll")
                    .auto_shrink([false, false])
                    .show(&mut body, |ui| {
                        Frame::new()
                            .inner_margin(Margin {
                                left: 20,
                                right: 12,
                                top: 14,
                                bottom: 14,
                            })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                                if !has_media {
                                    note(
                                        ui,
                                        "Chưa có media nguồn. Hãy nhập media ở tab Nhận dạng trước khi chạy tự động.",
                                        theme::warn(),
                                        12.0,
                                    );
                                }
                                card(ui, "1. Nhận dạng", |ui| {
                                    ui.radio_value(
                                        &mut self.auto_engine,
                                        "whisper".to_string(),
                                        "Whisper (ASR từ âm thanh)",
                                    );
                                    ui.radio_value(
                                        &mut self.auto_engine,
                                        "rapidocr".to_string(),
                                        "RapidOCR (quét phụ đề cứng trên video)",
                                    );
                                    if self.auto_engine == "rapidocr" {
                                        note(
                                            ui,
                                            "RapidOCR phù hợp video có phụ đề cứng trong hình; không hỗ trợ file chỉ có âm thanh.",
                                            theme::muted(),
                                            11.5,
                                        );
                                    } else {
                                        let env = self.whisper_env_json();
                                        let installed = env
                                            .get("installed")
                                            .and_then(|v| v.as_bool())
                                            .unwrap_or(false);
                                        if !installed || self.settings.whisper_model.trim().is_empty() {
                                            note(
                                                ui,
                                                "Whisper cần môi trường Python + faster-whisper và model đã tải trong Cài đặt → Model Whisper.",
                                                theme::warn(),
                                                11.5,
                                            );
                                        } else {
                                            note(
                                                ui,
                                                &format!(
                                                    "Model Whisper: {}",
                                                    crate::process::basename(&self.settings.whisper_model)
                                                ),
                                                theme::muted(),
                                                11.5,
                                            );
                                        }
                                    }
                                });
                                card(ui, "2. Dịch bằng AI", |ui| {
                                    ui.radio_value(
                                        &mut self.auto_source_platform,
                                        true,
                                        "QCut AI nền tảng (proxy, trừ số dư VND theo giá /1M token)",
                                    );
                                    ui.radio_value(
                                        &mut self.auto_source_platform,
                                        false,
                                        "AI tự cấu hình (nhà cung cấp/model riêng trong Cài đặt)",
                                    );
                                    if self.auto_source_platform {
                                        if acc.logged_in {
                                            note(
                                                ui,
                                                &format!(
                                                    "Đã đăng nhập: {} · Số dư: {:.0}đ · Giá {:.0}đ/1M vào · {:.0}đ/1M ra",
                                                    acc.email,
                                                    acc.tokens,
                                                    acc.pricing_input,
                                                    acc.pricing_output
                                                ),
                                                theme::muted(),
                                                11.5,
                                            );
                                        } else {
                                            note(
                                                ui,
                                                "Chưa đăng nhập QCut AI. Hãy đăng nhập trước hoặc chọn AI tự cấu hình.",
                                                theme::warn(),
                                                11.5,
                                            );
                                            if icons::btn_small(
                                                ui,
                                                Some(Ic::LockKeyhole),
                                                "Đăng nhập QCut AI",
                                                Btn::Secondary,
                                            ) {
                                                self.show_auto_modal = false;
                                                self.show_login_modal = true;
                                                let base = crate::account::api_base(
                                                    &self.settings.update_url,
                                                );
                                                crate::account::load_packages(
                                                    self.account.clone(),
                                                    base,
                                                    Some(ctx.clone()),
                                                );
                                            }
                                        }
                                    } else {
                                        note(
                                            ui,
                                            "Dùng danh sách nhà cung cấp AI đang bật trong Cài đặt → Nhà cung cấp AI.",
                                            theme::muted(),
                                            11.5,
                                        );
                                    }
                                });
                                card(ui, "3. Prompt dịch", |ui| {
                                    let Some(p) = self.project.as_mut() else {
                                        note(ui, "Chưa có dự án.", theme::warn(), 11.5);
                                        return;
                                    };
                                    let mut prompt_opts: Vec<(&str, &str)> = vec![(
                                        AUTO_PROMPT_ID,
                                        "Tự động phân tích (AI tự chọn phong cách)",
                                    )];
                                    prompt_opts.extend(
                                        TRANSLATION_PROMPTS
                                            .iter()
                                            .map(|(id, label, _, _)| (*id, *label)),
                                    );
                                    prompt_opts.push((
                                        CUSTOM_PROMPT_ID,
                                        "Tùy chỉnh (tự nhập prompt)",
                                    ));
                                    super::field(ui, "Bộ prompt theo thể loại", |ui| {
                                        super::combo_pairs(
                                            ui,
                                            "auto_prompt_preset",
                                            &mut p.translation_prompt_preset,
                                            &prompt_opts,
                                        );
                                    });
                                    if p.translation_prompt_preset == AUTO_PROMPT_ID {
                                        note(
                                            ui,
                                            "AI sẽ tự đọc toàn bộ file SRT để phân tích thể loại, bối cảnh, nhân vật, cách xưng hô và phong cách phù hợp rồi dịch nhất quán.",
                                            theme::muted(),
                                            11.5,
                                        );
                                    } else if p.translation_prompt_preset == CUSTOM_PROMPT_ID {
                                        super::field(ui, "Prompt tùy chỉnh", |ui| {
                                            let w = ui.available_width().max(80.0);
                                            let _ = TextEdit::multiline(
                                                &mut p.translation_custom_prompt,
                                            )
                                            .desired_width(w)
                                            .desired_rows(4)
                                            .show_ctx_multiline(ui);
                                        });
                                    }
                                });
                                card(ui, "4. Cấu hình xuất video", |ui| {
                                    let before_res = self.export.resolution.clone();
                                    super::field(ui, "Độ phân giải", |ui| {
                                        super::combo_pairs(
                                            ui,
                                            "auto_export_res",
                                            &mut self.export.resolution,
                                            &[
                                                ("source", "Giữ kích thước video gốc"),
                                                ("1080", "1080p"),
                                                ("720", "720p"),
                                                ("480", "480p"),
                                            ],
                                        );
                                    });
                                    if self.export.resolution != before_res {
                                        let res = self.export.resolution.clone();
                                        super::studio_extra::apply_export_resolution(
                                            &mut self.export,
                                            &res,
                                            canvas_w,
                                            canvas_h,
                                        );
                                    }
                                    super::field(ui, "Codec", |ui| {
                                        super::combo_pairs(
                                            ui,
                                            "auto_export_codec",
                                            &mut self.export.codec,
                                            &[("h264", "H.264 (tương thích cao)"), ("h265", "H.265 / HEVC")],
                                        );
                                    });
                                    super::field(ui, "Phụ đề", |ui| {
                                        super::combo_pairs(
                                            ui,
                                            "auto_export_sub",
                                            &mut self.export.subtitle_mode,
                                            &[
                                                ("hard", "Ghi cứng vào hình"),
                                                ("soft", "Track mềm"),
                                                ("none", "Không xuất phụ đề"),
                                            ],
                                        );
                                    });
                                    super::field(ui, "FPS", |ui| {
                                        super::combo_pairs(
                                            ui,
                                            "auto_export_fps",
                                            &mut self.export.fps,
                                            &[
                                                ("original", "Theo video gốc"),
                                                ("30", "30 fps"),
                                                ("25", "25 fps"),
                                                ("24", "24 fps"),
                                            ],
                                        );
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Chất lượng (CRF)").size(12.0).color(theme::muted()));
                                        ui.add(
                                            egui::DragValue::new(&mut self.export.quality)
                                                .range(16.0..=32.0)
                                                .speed(0.5),
                                        );
                                    });
                                    ui.checkbox(
                                        &mut self.export.hardware,
                                        "Dùng tăng tốc phần cứng khi có (tự fallback CPU)",
                                    );
                                    note(
                                        ui,
                                        &format!(
                                            "Xuất {}×{} · {} fps · {} · phụ đề {}",
                                            self.export.width.max(0.0) as i64,
                                            self.export.height.max(0.0) as i64,
                                            if self.export.fps == "original" {
                                                "gốc".to_string()
                                            } else {
                                                self.export.fps.clone()
                                            },
                                            self.export.codec,
                                            self.export.subtitle_mode
                                        ),
                                        theme::muted(),
                                        11.5,
                                    );
                                });
                                ui.add_space(4.0);
                                note(
                                    ui,
                                    "Sau khi bắt đầu, tiến trình hiển thị ở footer cột trái; có thể dừng bằng nút Dừng tự động trên header timeline.",
                                    theme::muted(),
                                    11.5,
                                );
                            });
                    });
                let (footer_rect, _) =
                    ui.allocate_exact_size(Vec2::new(avail.x, 58.0), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        footer_rect.min,
                        Vec2::new(footer_rect.width(), 1.0),
                    ),
                    0,
                    theme::line(),
                );
                let inner_footer = Rect::from_min_max(
                    Pos2::new(footer_rect.left() + 20.0, footer_rect.top() + 1.0),
                    Pos2::new(footer_rect.right() - 20.0, footer_rect.bottom()),
                );
                let mut fui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner_footer)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                fui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icons::btn(ui, "Hủy", Btn::Secondary) {
                        close = true;
                    }
                    if icons::btn_icon(ui, Ic::Play, "Bắt đầu tự động", Btn::Primary) {
                        start = true;
                    }
                });
            });
        modal_scale_center(ctx, LayerId::new(Order::Foreground, Id::new("qcut_auto_modal")), anim);
        if close
            || backdrop_clicked
            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.show_auto_modal = false;
        }
        if start {
            if self.project.is_some() {
                if let Some(p) = self.project.as_mut() {
                    p.recognition_engine = self.auto_engine.clone();
                }
                self.settings.use_platform_ai = self.auto_source_platform;
                self.save_settings_from_ui();
                self.save_self_project(false);
                self.show_auto_modal = false;
                self.start_auto_pipeline(ctx);
            } else {
                self.toast_err("Không có dự án để chạy tự động.");
            }
        }
    }
}

/// Bottom-left account chip in the project dashboard sidebar. Clicking it opens
/// the login popup (when signed out) or the account settings tab (when signed in).
fn dashboard_account_button(ui: &mut Ui, acc: &crate::account::AccountState) -> bool {
    let w = ui.available_width().max(80.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 48.0), Sense::click());
    let hovered = resp.hovered();
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        if hovered { theme::panel3() } else { theme::panel2() },
        Stroke::new(1.0, theme::line()),
        StrokeKind::Inside,
    );
    let c = Pos2::new(rect.left() + 24.0, rect.center().y);
    ui.painter().circle_filled(c, 15.0, theme::accent_soft());
    paint_icon_center(ui, Ic::BadgeInfo, c, 16.0, theme::accent(), 1.8);
    let text_x = rect.left() + 46.0;
    let max_w = (rect.width() - 54.0).max(40.0);
    if acc.logged_in {
        let name = if acc.name.trim().is_empty() {
            acc.email.clone()
        } else {
            acc.name.clone()
        };
        let title = elide_for_width(ui, &name, &theme::font_semibold(12.5), max_w);
        let sub = elide_for_width(
            ui,
            &format!("Số dư: {:.0}đ · {:.0}%", acc.tokens, acc.usage_percent),
            &theme::font(11.0),
            max_w,
        );
        ui.painter().text(
            Pos2::new(text_x, rect.center().y - 8.0),
            Align2::LEFT_CENTER,
            title,
            theme::font_semibold(12.5),
            theme::text(),
        );
        ui.painter().text(
            Pos2::new(text_x, rect.center().y + 9.0),
            Align2::LEFT_CENTER,
            sub,
            theme::font(11.0),
            theme::muted(),
        );
    } else {
        let title = elide_for_width(ui, "Đăng nhập / Đăng ký", &theme::font_semibold(12.5), max_w);
        let sub = elide_for_width(ui, "QCut AI · Ví VND", &theme::font(11.0), max_w);
        ui.painter().text(
            Pos2::new(text_x, rect.center().y - 8.0),
            Align2::LEFT_CENTER,
            title,
            theme::font_semibold(12.5),
            theme::text(),
        );
        ui.painter().text(
            Pos2::new(text_x, rect.center().y + 9.0),
            Align2::LEFT_CENTER,
            sub,
            theme::font(11.0),
            theme::muted(),
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.clicked()
}

// Keep TlSel referenced from this module so future edits can reuse it.
#[allow(dead_code)]
fn _keep_types(_: TlSel, _: HashSet<String>) {}
