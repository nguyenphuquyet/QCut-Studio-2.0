use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use egui_lucide::{Lucide, LucideIcon};

pub use egui_lucide::Lucide as Ic;

use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
    Soft,
    Danger,
    DangerSoft,
}

pub fn icon(ui: &mut Ui, ic: Lucide, size: f32, color: Color32) -> Response {
    let icon: LucideIcon = ic.size(size).color(color).stroke_width(1.8);
    ui.add(icon)
}

pub fn icon_sized(ui: &mut Ui, ic: Lucide, size: f32, color: Color32) -> Response {
    let icon: LucideIcon = ic.size(size).color(color).stroke_width(1.8);
    ui.add_sized(Vec2::splat(size + 2.0), icon)
}

/// Square/rounded icon-only button with a hover surface. Returns true when clicked.
pub fn icon_btn(ui: &mut Ui, ic: Lucide, size: f32, active: bool, enabled: bool, tip: &str) -> bool {
    let side = (size + 14.0).max(30.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let id = ui.id().with(("icon_btn", ic.name(), rect.min.x.to_bits(), rect.min.y.to_bits()));
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(rect, id, sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let radius = if side >= 36.0 { 9 } else { 7 };
    if active || pressed {
        ui.painter().rect(
            rect.shrink(1.0),
            CornerRadius::same(radius),
            theme::accent_soft(),
            Stroke::new(1.0, theme::accent_line()),
            StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter().rect_filled(
            rect.shrink(1.0),
            CornerRadius::same(radius),
            theme::panel2(),
        );
    }
    let color = if !enabled {
        if theme::is_dark() {
            Color32::from_rgba_unmultiplied(152, 166, 193, 90)
        } else {
            Color32::from_rgba_unmultiplied(96, 106, 130, 90)
        }
    } else if active {
        theme::accent()
    } else if hovered {
        theme::text()
    } else {
        theme::muted()
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(icon_rect)
            .layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)),
    );
    child.add(ic.size(size).color(color).stroke_width(1.8));
    if hovered && !tip.is_empty() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let _ = resp.clone().on_hover_text(tip);
    }
    resp.clicked()
}

/// Small icon-only inline action (no large hit area).
pub fn mini_btn(ui: &mut Ui, ic: Lucide, size: f32, color: Color32, tip: &str, enabled: bool) -> bool {
    let side = size + 12.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let id = ui.id().with(("mini_btn", ic.name(), rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let radius = if side >= 28.0 { 7 } else { 5 };
    if hovered {
        ui.painter().rect_filled(rect.shrink(1.0), CornerRadius::same(radius), theme::panel3());
    }
    let fg = if !enabled {
        if theme::is_dark() {
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 80)
        } else {
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 80)
        }
    } else if hovered {
        theme::text()
    } else {
        color
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(icon_rect)
            .layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)),
    );
    child.add(ic.size(size).color(fg).stroke_width(1.8));
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if !tip.is_empty() {
            let _ = resp.clone().on_hover_text(tip);
        }
    }
    resp.clicked()
}

fn btn_colors(kind: Btn, hovered: bool, enabled: bool) -> (Color32, Color32, Color32) {
    let (fill, stroke, fg) = match kind {
        Btn::Primary => {
            if hovered {
                (theme::primary_hover(), theme::primary_hover(), Color32::WHITE)
            } else {
                (theme::primary(), theme::primary(), Color32::WHITE)
            }
        }
        Btn::Secondary => {
            if hovered {
                (theme::panel3(), theme::line_strong(), theme::text())
            } else {
                (theme::panel2(), theme::line(), theme::text())
            }
        }
        Btn::Ghost => {
            if hovered {
                (theme::panel2(), theme::line(), theme::text())
            } else {
                (Color32::TRANSPARENT, Color32::TRANSPARENT, theme::muted())
            }
        }
        Btn::Soft => {
            if hovered {
                (theme::accent_line(), theme::accent(), theme::text())
            } else {
                (theme::accent_soft(), theme::accent_line(), theme::accent())
            }
        }
        Btn::Danger => {
            if hovered {
                (theme::err(), theme::err(), Color32::WHITE)
            } else {
                (theme::panel2(), theme::line(), theme::err())
            }
        }
        Btn::DangerSoft => {
            if hovered {
                (theme::err(), theme::err(), Color32::WHITE)
            } else {
                (theme::accent_soft(), theme::line(), theme::err())
            }
        }
    };
    if enabled {
        (fill, stroke, fg)
    } else {
        let f = if fill.a() == 0 {
            Color32::TRANSPARENT
        } else {
            Color32::from_rgba_unmultiplied(fill.r(), fill.g(), fill.b(), 70)
        };
        let fg2 = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 90);
        (f, stroke, fg2)
    }
}

fn paint_button(
    ui: &mut Ui,
    ic: Option<Lucide>,
    label: &str,
    width: Option<f32>,
    height: f32,
    kind: Btn,
    enabled: bool,
    tip: &str,
    pad_x: f32,
    font_size: f32,
) -> Response {
    let font = theme::font_medium(font_size);
    let icon_size = 15.0;
    let gap = if ic.is_some() && !label.is_empty() { 7.0 } else { 0.0 };
    let full_text_w = if label.is_empty() {
        0.0
    } else {
        ui.painter().layout_no_wrap(label.to_owned(), font.clone(), theme::text()).size().x
    };
    let natural_w = pad_x * 2.0 + if ic.is_some() { icon_size } else { 0.0 } + gap + full_text_w;
    let w = width.unwrap_or(natural_w.max(34.0));
    // Never draw text past the button bounds: truncate with an ellipsis and keep the full label in the tooltip.
    let mut text = label.to_owned();
    let mut text_w = full_text_w;
    let mut truncated = false;
    let max_text_w = (w - pad_x * 2.0 - if ic.is_some() { icon_size } else { 0.0 } - gap).max(0.0);
    if !label.is_empty() && text_w > max_text_w {
        truncated = true;
        let mut cut = label.chars().count();
        while cut > 0 {
            cut -= 1;
            let cand: String = label.chars().take(cut).collect::<String>() + "…";
            let cw = ui.painter().layout_no_wrap(cand.clone(), font.clone(), theme::text()).size().x;
            text = cand;
            text_w = cw;
            if cw <= max_text_w || cut == 0 {
                break;
            }
        }
        if text_w > max_text_w {
            // Not even the ellipsis fits: draw nothing.
            text.clear();
            text_w = 0.0;
        }
    }
    let label: &str = text.as_str();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let id = ui.id().with(("btn", label, ic.map(|i| i.name()).unwrap_or(""), rect.min.x.to_bits(), rect.min.y.to_bits()));
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(rect, id, sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (fill, stroke, fg) = btn_colors(kind, hovered, enabled);
    let r = rect.shrink(if pressed { 0.4 } else { 0.0 });
    let radius = 8;
    if fill.a() > 0 || stroke.a() > 0 {
        ui.painter().rect(
            r,
            CornerRadius::same(radius),
            fill,
            Stroke::new(1.0, stroke),
            StrokeKind::Inside,
        );
    }
    let total_w = if ic.is_some() { icon_size } else { 0.0 } + gap + text_w;
    let mut x = rect.center().x - total_w / 2.0;
    if let Some(ic) = ic {
        let ir = Rect::from_min_size(Pos2::new(x, rect.center().y - icon_size / 2.0), Vec2::splat(icon_size));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(ir)
                .layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        child.add(ic.size(icon_size).color(fg).stroke_width(1.9));
        x += icon_size + gap;
    }
    if !label.is_empty() {
        ui.painter().text(
            Pos2::new(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if !tip.is_empty() {
            let _ = resp.clone().on_hover_text(tip);
        }
    }
    resp
}

pub fn btn(ui: &mut Ui, label: &str, kind: Btn) -> bool {
    paint_button(ui, None, label, None, 34.0, kind, true, "", 12.0, 13.0).clicked()
}

pub fn btn_w(ui: &mut Ui, label: &str, kind: Btn, width: f32, height: f32) -> bool {
    paint_button(ui, None, label, Some(width), height, kind, true, "", 12.0, 13.0).clicked()
}

pub fn btn_icon(ui: &mut Ui, ic: Lucide, label: &str, kind: Btn) -> bool {
    paint_button(ui, Some(ic), label, None, 34.0, kind, true, "", 12.0, 13.0).clicked()
}

pub fn btn_icon_w(ui: &mut Ui, ic: Lucide, label: &str, kind: Btn, width: f32, height: f32) -> bool {
    paint_button(ui, Some(ic), label, Some(width), height, kind, true, "", 12.0, 13.0).clicked()
}

pub fn btn_full(ui: &mut Ui, ic: Option<Lucide>, label: &str, kind: Btn, height: f32) -> bool {
    let w = ui.available_width();
    paint_button(ui, ic, label, Some(w), height, kind, true, "", 12.0, 13.0).clicked()
}

pub fn btn_enabled(ui: &mut Ui, ic: Option<Lucide>, label: &str, kind: Btn, enabled: bool, tip: &str) -> bool {
    paint_button(ui, ic, label, None, 34.0, kind, enabled, tip, 12.0, 13.0).clicked()
}

pub fn btn_small(ui: &mut Ui, ic: Option<Lucide>, label: &str, kind: Btn) -> bool {
    paint_button(ui, ic, label, None, 28.0, kind, true, "", 9.0, 12.0).clicked()
}

pub fn btn_small_enabled(ui: &mut Ui, ic: Option<Lucide>, label: &str, kind: Btn, enabled: bool, tip: &str) -> bool {
    paint_button(ui, ic, label, None, 28.0, kind, enabled, tip, 9.0, 12.0).clicked()
}

pub fn btn_small_w(ui: &mut Ui, ic: Option<Lucide>, label: &str, kind: Btn, width: f32) -> bool {
    paint_button(ui, ic, label, Some(width), 28.0, kind, true, "", 8.0, 12.0).clicked()
}

pub fn btn_small_icon_w(ui: &mut Ui, ic: Option<Lucide>, label: &str, kind: Btn, width: f32) -> bool {
    paint_button(ui, ic, label, Some(width), 30.0, kind, true, "", 8.0, 12.0).clicked()
}

/// Render an image icon + text as a plain non-button label (for chips/status).
pub fn icon_text(ui: &mut Ui, ic: Lucide, text: &str, color: Color32, size: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        icon(ui, ic, size, color);
        ui.label(egui::RichText::new(text).size(size).color(color));
    });
}
