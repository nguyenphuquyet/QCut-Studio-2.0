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
    c([13, 14, 16], [244, 245, 247])
}
/// Canvas/stage background behind the preview.
pub fn stage() -> Color32 {
    c([8, 9, 11], [230, 232, 236])
}
/// Panel and header surface.
pub fn panel() -> Color32 {
    c([20, 21, 24], [255, 255, 255])
}
/// Secondary raised surface.
pub fn panel2() -> Color32 {
    c([27, 28, 32], [247, 248, 250])
}
/// Third-level surface (hover, chips).
pub fn panel3() -> Color32 {
    c([37, 39, 44], [236, 238, 242])
}
pub fn line() -> Color32 {
    c([42, 44, 51], [228, 230, 235])
}
pub fn line_strong() -> Color32 {
    c([65, 68, 79], [196, 200, 208])
}
pub fn text() -> Color32 {
    c([237, 239, 243], [20, 22, 26])
}
pub fn muted() -> Color32 {
    c([142, 149, 165], [100, 108, 122])
}
/// Bright accent used for active highlights, icons and outlines.
pub fn accent() -> Color32 {
    c([45, 212, 191], [13, 148, 136])
}
/// Secondary / lighter accent (gradient end, highlights).
pub fn accent2() -> Color32 {
    c([94, 234, 212], [15, 118, 110])
}
/// Primary solid button color (mapped from the old purple token).
pub fn primary() -> Color32 {
    c([15, 143, 136], [13, 148, 136])
}
pub fn primary_hover() -> Color32 {
    c([20, 184, 166], [15, 118, 110])
}
pub fn accent_soft() -> Color32 {
    if is_dark() {
        Color32::from_rgba_unmultiplied(45, 212, 191, 28)
    } else {
        Color32::from_rgba_unmultiplied(13, 148, 136, 22)
    }
}
pub fn accent_line() -> Color32 {
    if is_dark() {
        Color32::from_rgba_unmultiplied(45, 212, 191, 105)
    } else {
        Color32::from_rgba_unmultiplied(13, 148, 136, 95)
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
    c([8, 9, 11], [255, 255, 255])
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
        // Solid scroll bars that reserve their own space, so they never overlap
        // content. Kept inside `all_styles_mut` so it survives theme switches.
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: false,
            bar_width: 8.0,
            bar_inner_margin: 10.0,
            bar_outer_margin: 2.0,
            // Draw the handle with the text/foreground color; the default
            // inactive bg_fill is almost identical to the panel background.
            foreground_color: true,
            ..egui::style::ScrollStyle::solid()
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
        w.noninteractive.corner_radius = egui::CornerRadius::same(6);

        w.inactive.bg_fill = panel2;
        w.inactive.weak_bg_fill = panel2;
        w.inactive.bg_stroke = Stroke::new(1.0, line);
        w.inactive.fg_stroke = Stroke::new(1.0, text);
        w.inactive.corner_radius = egui::CornerRadius::same(5);

        w.hovered.bg_fill = panel3;
        w.hovered.weak_bg_fill = panel3;
        w.hovered.bg_stroke = Stroke::new(1.0, line_strong);
        w.hovered.fg_stroke = Stroke::new(1.0, text);
        w.hovered.corner_radius = egui::CornerRadius::same(5);
        w.hovered.expansion = 0.0;

        w.active.bg_fill = accent_soft;
        w.active.weak_bg_fill = accent_soft;
        w.active.bg_stroke = Stroke::new(1.0, accent_line);
        w.active.fg_stroke = Stroke::new(1.0, accent);
        w.active.corner_radius = egui::CornerRadius::same(5);
        w.active.expansion = 0.0;

        w.open.bg_fill = panel3;
        w.open.weak_bg_fill = panel3;
        w.open.bg_stroke = Stroke::new(1.0, accent_line);
        w.open.fg_stroke = Stroke::new(1.0, text);
        w.open.corner_radius = egui::CornerRadius::same(5);

        v.selection.bg_fill = if dark {
            Color32::from_rgba_unmultiplied(45, 212, 191, 110)
        } else {
            Color32::from_rgba_unmultiplied(13, 148, 136, 64)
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
