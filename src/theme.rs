use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, Color32, Context, FontFamily, FontId, Stroke};

static DARK: AtomicBool = AtomicBool::new(false);

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub fn init(root: &Path) {
    let dark = std::fs::read_to_string(root.join("ui-theme"))
        .map(|s| s.trim() == "dark")
        .unwrap_or(false);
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
    c([19, 23, 34], [244, 245, 250])
}
/// Canvas/stage background behind the preview.
pub fn stage() -> Color32 {
    c([13, 17, 27], [228, 232, 242])
}
/// Panel and header surface.
pub fn panel() -> Color32 {
    c([24, 29, 43], [255, 255, 255])
}
/// Secondary raised surface.
pub fn panel2() -> Color32 {
    c([31, 38, 55], [240, 243, 250])
}
/// Third-level surface (hover, chips).
pub fn panel3() -> Color32 {
    c([40, 49, 71], [227, 232, 245])
}
pub fn line() -> Color32 {
    c([44, 53, 75], [219, 224, 239])
}
pub fn line_strong() -> Color32 {
    c([67, 80, 111], [182, 192, 222])
}
pub fn text() -> Color32 {
    c([230, 235, 245], [28, 34, 51])
}
pub fn muted() -> Color32 {
    c([152, 166, 193], [96, 106, 130])
}
/// Bright accent used for active highlights, icons and outlines.
pub fn accent() -> Color32 {
    c([96, 165, 250], [37, 99, 235])
}
/// Secondary / lighter accent (gradient end, highlights).
pub fn accent2() -> Color32 {
    c([125, 183, 255], [59, 130, 246])
}
/// Primary solid button color (mapped from the old purple token).
pub fn primary() -> Color32 {
    c([59, 130, 246], [37, 99, 235])
}
pub fn primary_hover() -> Color32 {
    c([96, 165, 250], [29, 78, 216])
}
pub fn accent_soft() -> Color32 {
    let v = if is_dark() {
        [96.0, 165.0, 250.0, 0.15]
    } else {
        [37.0, 99.0, 235.0, 0.10]
    };
    Color32::from_rgba_unmultiplied(v[0] as u8, v[1] as u8, v[2] as u8, (v[3] * 255.0) as u8)
}
pub fn accent_line() -> Color32 {
    if is_dark() {
        Color32::from_rgba_unmultiplied(96, 165, 250, 115)
    } else {
        Color32::from_rgba_unmultiplied(37, 99, 235, 105)
    }
}
pub fn ok() -> Color32 {
    c([110, 220, 170], [22, 110, 74])
}
pub fn warn() -> Color32 {
    // Orange with enough contrast on both surfaces (>= 4.5:1).
    c([253, 186, 116], [180, 83, 9])
}
pub fn err() -> Color32 {
    c([252, 165, 165], [190, 40, 66])
}
pub fn scrollbar() -> Color32 {
    c([53, 64, 90], [197, 208, 232])
}
pub fn scrollbar_hover() -> Color32 {
    c([75, 90, 122], [174, 189, 221])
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
    c([8, 11, 18], [255, 255, 255])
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
        style.spacing.item_spacing = egui::Vec2::new(8.0, 8.0);
        style.spacing.button_padding = egui::Vec2::new(10.0, 6.0);
        style.spacing.window_margin = egui::Margin::same(12);
        // Consistent, readable type scale (never below 12 px).
        use egui::{FontFamily as FF, FontId as F, TextStyle as TS};
        style.text_styles.insert(TS::Small, F::new(12.0, FF::Proportional));
        style.text_styles.insert(TS::Body, F::new(13.5, FF::Proportional));
        style.text_styles.insert(TS::Button, F::new(13.0, FF::Proportional));
        style.text_styles.insert(TS::Monospace, F::new(12.5, FF::Monospace));
        style.text_styles.insert(TS::Heading, F::new(20.0, FF::Proportional));
        style.spacing.interact_size = egui::Vec2::new(36.0, 30.0);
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
        v.window_corner_radius = egui::CornerRadius::same(12);
        v.menu_corner_radius = egui::CornerRadius::same(8);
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
        w.inactive.bg_stroke = Stroke::new(1.0, line);
        w.inactive.fg_stroke = Stroke::new(1.0, text);
        w.inactive.corner_radius = egui::CornerRadius::same(7);

        w.hovered.bg_fill = panel3;
        w.hovered.weak_bg_fill = panel3;
        w.hovered.bg_stroke = Stroke::new(1.0, line_strong);
        w.hovered.fg_stroke = Stroke::new(1.0, text);
        w.hovered.corner_radius = egui::CornerRadius::same(7);
        w.hovered.expansion = 0.0;

        w.active.bg_fill = accent_soft;
        w.active.weak_bg_fill = accent_soft;
        w.active.bg_stroke = Stroke::new(1.0, accent_line);
        w.active.fg_stroke = Stroke::new(1.0, accent);
        w.active.corner_radius = egui::CornerRadius::same(7);
        w.active.expansion = 0.0;

        w.open.bg_fill = panel3;
        w.open.weak_bg_fill = panel3;
        w.open.bg_stroke = Stroke::new(1.0, accent_line);
        w.open.fg_stroke = Stroke::new(1.0, text);
        w.open.corner_radius = egui::CornerRadius::same(7);

        v.selection.bg_fill = if dark {
            Color32::from_rgba_unmultiplied(59, 130, 246, 130)
        } else {
            Color32::from_rgba_unmultiplied(37, 99, 235, 70)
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
