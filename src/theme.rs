use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Color32, Context, FontFamily, FontId, Stroke};

static DARK: AtomicBool = AtomicBool::new(false);

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub fn init(root: &Path) {
    let dark = std::fs::read_to_string(root.join("ui-theme"))
        .map(|s| s.trim() != "light")
        .unwrap_or(true);
    DARK.store(dark, Ordering::Relaxed);
}

pub fn set_dark(root: &Path, dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
    let path = root.join("ui-theme");
    if dark {
        let _ = std::fs::write(path, "dark");
    } else {
        let _ = std::fs::write(path, "light");
    }
}

pub fn toggle(root: &Path, ctx: &Context) {
    let next = !is_dark();
    set_dark(root, next);
    apply_style(ctx);
    ctx.request_repaint();
}

fn c(dark: [u8; 3], light: [u8; 3]) -> Color32 {
    let v = if is_dark() { dark } else { light };
    Color32::from_rgb(v[0], v[1], v[2])
}

/// Main application background.
pub fn bg() -> Color32 {
    c([9, 9, 10], [232, 234, 237])
}
/// Canvas/stage background behind the preview.
pub fn stage() -> Color32 {
    c([24, 24, 27], [255, 255, 255])
}
/// Panel and header surface.
pub fn panel() -> Color32 {
    c([24, 24, 27], [255, 255, 255])
}
/// Secondary raised surface.
pub fn panel2() -> Color32 {
    c([36, 36, 41], [243, 244, 246])
}
/// Third-level surface (hover, chips).
pub fn panel3() -> Color32 {
    c([50, 50, 57], [231, 233, 237])
}
pub fn line() -> Color32 {
    c([40, 40, 46], [229, 231, 235])
}
pub fn line_strong() -> Color32 {
    c([72, 72, 79], [196, 199, 206])
}
pub fn text() -> Color32 {
    c([232, 232, 235], [24, 25, 28])
}
pub fn muted() -> Color32 {
    c([140, 141, 148], [104, 108, 118])
}
/// Bright accent used for active highlights, icons and outlines.
pub fn accent() -> Color32 {
    c([0, 218, 232], [0, 143, 158])
}
/// Secondary / lighter accent (gradient end, highlights).
pub fn accent2() -> Color32 {
    c([128, 229, 238], [0, 116, 130])
}
/// Primary solid button color (mapped from the old purple token).
pub fn primary() -> Color32 {
    c([0, 205, 220], [0, 190, 205])
}
pub fn primary_hover() -> Color32 {
    c([74, 228, 238], [0, 172, 187])
}
/// Chữ/biểu tượng đặt trên nút primary (nền cyan sáng).
pub fn on_primary() -> Color32 {
    Color32::from_rgb(6, 24, 28)
}
pub fn accent_soft() -> Color32 {
    if is_dark() {
        Color32::from_rgba_unmultiplied(34, 207, 222, 28)
    } else {
        Color32::from_rgba_unmultiplied(0, 143, 158, 22)
    }
}
pub fn accent_line() -> Color32 {
    if is_dark() {
        Color32::from_rgba_unmultiplied(34, 207, 222, 105)
    } else {
        Color32::from_rgba_unmultiplied(0, 143, 158, 95)
    }
}
pub fn ok() -> Color32 {
    c([52, 211, 153], [5, 122, 85])
}
pub fn warn() -> Color32 {
    c([250, 204, 21], [161, 98, 7])
}
pub fn err() -> Color32 {
    c([248, 113, 113], [185, 28, 28])
}
pub fn scrollbar() -> Color32 {
    c([58, 61, 70], [201, 205, 213])
}
pub fn scrollbar_hover() -> Color32 {
    c([85, 90, 101], [168, 174, 186])
}
pub fn white() -> Color32 {
    Color32::WHITE
}
pub fn shadow() -> Color32 {
    if is_dark() {
        Color32::from_black_alpha(110)
    } else {
        Color32::from_rgba_unmultiplied(20, 28, 60, 34)
    }
}
pub fn preview_bg() -> Color32 {
    c([14, 14, 16], [245, 246, 248])
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn font_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bv-medium".into()))
}
pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bv-semibold".into()))
}
pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bv-bold".into()))
}

pub fn apply_style(ctx: &Context) {
    let dark = is_dark();
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let (bg, panel, panel2, panel3) = (bg(), panel(), panel2(), panel3());
    let (line, line_strong, text, muted, accent) = (line(), line_strong(), text(), muted(), accent());
    let accent_soft = accent_soft();
    let accent_line = accent_line();
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::Vec2::new(6.0, 6.0);
        style.spacing.button_padding = egui::Vec2::new(10.0, 5.0);
        style.spacing.window_margin = egui::Margin::same(10);
        // Consistent, readable type scale (never below 12 px).
        use egui::{FontFamily as FF, FontId as F, TextStyle as TS};
        style.text_styles.insert(TS::Small, F::new(12.0, FF::Proportional));
        style.text_styles.insert(TS::Body, F::new(13.5, FF::Proportional));
        style.text_styles.insert(TS::Button, F::new(13.0, FF::Proportional));
        style.text_styles.insert(TS::Monospace, F::new(12.5, FF::Monospace));
        style.text_styles.insert(TS::Heading, F::new(20.0, FF::Proportional));
        style.spacing.interact_size = egui::Vec2::new(34.0, 28.0);
        style.spacing.combo_width = 140.0;
        style.spacing.slider_width = 160.0;
        // Slim floating overlay scroll bars (modern editor / macOS style):
        // 3px dormant thumb that expands to 5px on hover; no bulky track.
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 5.0,
            floating_width: 3.0,
            handle_min_length: 24.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 2.0,
            foreground_color: true,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.12,
            interact_background_opacity: 0.22,
            dormant_handle_opacity: 0.35,
            active_handle_opacity: 0.62,
            interact_handle_opacity: 0.92,
            ..egui::style::ScrollStyle::floating()
        };

        let v = &mut style.visuals;
        v.panel_fill = bg;
        v.window_fill = panel;
        v.extreme_bg_color = bg;
        v.faint_bg_color = panel2;
        v.window_stroke = Stroke::new(1.0, line);
        v.window_corner_radius = egui::CornerRadius::same(10);
        v.menu_corner_radius = egui::CornerRadius::same(6);
        v.override_text_color = Some(text);
        v.hyperlink_color = accent;
        v.warn_fg_color = warn();
        v.error_fg_color = err();

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = panel;
        w.noninteractive.weak_bg_fill = panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, line);
        w.noninteractive.fg_stroke = Stroke::new(1.0, muted);
        w.noninteractive.corner_radius = egui::CornerRadius::same(8);

        w.inactive.bg_fill = panel2;
        w.inactive.weak_bg_fill = panel2;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, text);
        w.inactive.corner_radius = egui::CornerRadius::same(8);

        w.hovered.bg_fill = panel3;
        w.hovered.weak_bg_fill = panel3;
        w.hovered.bg_stroke = Stroke::new(1.0, line_strong);
        w.hovered.fg_stroke = Stroke::new(1.0, text);
        w.hovered.corner_radius = egui::CornerRadius::same(8);
        w.hovered.expansion = 0.0;

        w.active.bg_fill = accent_soft;
        w.active.weak_bg_fill = accent_soft;
        w.active.bg_stroke = Stroke::new(1.0, accent_line);
        w.active.fg_stroke = Stroke::new(1.0, accent);
        w.active.corner_radius = egui::CornerRadius::same(8);
        w.active.expansion = 0.0;

        w.open.bg_fill = panel3;
        w.open.weak_bg_fill = panel3;
        w.open.bg_stroke = Stroke::new(1.0, accent_line);
        w.open.fg_stroke = Stroke::new(1.0, text);
        w.open.corner_radius = egui::CornerRadius::same(8);

        v.selection.bg_fill = if dark {
            Color32::from_rgba_unmultiplied(34, 207, 222, 110)
        } else {
            Color32::from_rgba_unmultiplied(0, 143, 158, 64)
        };
        v.selection.stroke = Stroke::new(1.0, accent);
        v.text_cursor.stroke = Stroke::new(1.5, accent);
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        // Rail / handle colors for sliders (visible in both themes).
        w.inactive.bg_fill = panel2;
        w.hovered.bg_fill = panel3;
        w.active.bg_fill = accent_soft;
        style.spacing.slider_width = 100.0;
        style.spacing.interact_size.y = 28.0;
    });
}
