use super::ui_shell as sh;
use super::ui_shell::TextEditMenuExt;
use super::*;
use crate::icons::{Btn, Ic};

/// Theme preview tile used in Settings → Giao diện.
fn theme_tile(ui: &mut Ui, label: &str, dark_preview: bool, active: bool, width: f32) -> bool {
    let height = 118.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let id = egui::Id::new(("theme_tile", label, rect.min.x.to_bits(), rect.min.y.to_bits()));
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered();
    let r = rect.shrink(0.5);
    let fill = if active {
        theme::accent_soft()
    } else {
        theme::panel()
    };
    let stroke = if active {
        Stroke::new(1.5, theme::accent())
    } else if hovered {
        Stroke::new(1.0, theme::line_strong())
    } else {
        Stroke::new(1.0, theme::line())
    };
    ui.painter().rect(
        r,
        egui::CornerRadius::same(10),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    // mini preview
    let prev = Rect::from_min_size(
        Pos2::new(r.left() + 8.0, r.top() + 8.0),
        Vec2::new((r.width() - 16.0).max(20.0), 78.0),
    );
    let (pbg, ppanel, pstage, ptext, paccent, pline) = if dark_preview {
        (
            Color32::from_rgb(13, 14, 16),
            Color32::from_rgb(20, 21, 24),
            Color32::from_rgb(8, 9, 11),
            Color32::from_rgb(142, 149, 165),
            Color32::from_rgb(45, 212, 191),
            Color32::from_rgb(42, 44, 51),
        )
    } else {
        (
            Color32::from_rgb(244, 245, 247),
            Color32::from_rgb(255, 255, 255),
            Color32::from_rgb(230, 232, 236),
            Color32::from_rgb(100, 108, 122),
            Color32::from_rgb(13, 148, 136),
            Color32::from_rgb(228, 230, 235),
        )
    };
    let painter = ui.painter().clone();
    painter.rect(prev, egui::CornerRadius::same(6), pbg, Stroke::new(1.0, pline), StrokeKind::Inside);
    let prev_clip = painter.with_clip_rect(prev.intersect(ui.clip_rect()));
    // top bar
    let top = Rect::from_min_size(prev.min, Vec2::new(prev.width(), 13.0));
    prev_clip.rect_filled(top, 0, ppanel);
    prev_clip.rect_filled(
        Rect::from_min_max(Pos2::new(prev.left(), top.bottom() - 1.0), Pos2::new(prev.right(), top.bottom())),
        0,
        pline,
    );
    prev_clip.rect_filled(
        Rect::from_min_size(Pos2::new(top.left() + 5.0, top.top() + 4.0), Vec2::new(22.0, 5.0)),
        egui::CornerRadius::same(2),
        paccent,
    );
    // left panel
    let left = Rect::from_min_max(
        Pos2::new(prev.left() + 1.0, top.bottom()),
        Pos2::new(prev.left() + prev.width() * 0.27, prev.bottom() - 1.0),
    );
    prev_clip.rect_filled(left, 0, ppanel);
    prev_clip.rect_filled(
        Rect::from_min_max(
            Pos2::new(left.right() - 1.0, left.top()),
            Pos2::new(left.right(), left.bottom()),
        ),
        0,
        pline,
    );
    // right panel
    let right = Rect::from_min_max(
        Pos2::new(prev.right() - prev.width() * 0.25, top.bottom()),
        Pos2::new(prev.right() - 1.0, prev.bottom() - 1.0),
    );
    prev_clip.rect_filled(right, 0, ppanel);
    prev_clip.rect_filled(
        Rect::from_min_max(
            Pos2::new(right.left(), right.top()),
            Pos2::new(right.left() + 1.0, right.bottom()),
        ),
        0,
        pline,
    );
    // mock text lines in left panel
    for i in 0..3 {
        let y = left.top() + 6.0 + i as f32 * 7.0;
        prev_clip.rect_filled(
            Rect::from_min_size(
                Pos2::new(left.left() + 5.0, y),
                Vec2::new((left.width() - 12.0).max(6.0) * if i == 0 { 0.9 } else { 0.65 }, 3.0),
            ),
            egui::CornerRadius::same(1),
            if i == 0 { paccent } else { pline },
        );
    }
    // mock timeline at bottom
    let tl_y = prev.bottom() - 19.0;
    prev_clip.rect_filled(
        Rect::from_min_max(Pos2::new(prev.left() + 1.0, tl_y), Pos2::new(prev.right() - 1.0, prev.bottom() - 1.0)),
        0,
        ppanel,
    );
    prev_clip.rect_filled(
        Rect::from_min_max(Pos2::new(prev.left() + 1.0, tl_y), Pos2::new(prev.right() - 1.0, tl_y + 1.0)),
        0,
        pline,
    );
    let _ = pstage;
    // mock blocks on timeline
    prev_clip.rect_filled(
        Rect::from_min_size(Pos2::new(prev.left() + 6.0, tl_y + 4.0), Vec2::new(prev.width() * 0.22, 3.0)),
        egui::CornerRadius::same(1),
        ptext,
    );
    prev_clip.rect_filled(
        Rect::from_min_size(Pos2::new(prev.left() + 6.0, tl_y + 9.0), Vec2::new(prev.width() * 0.30, 3.0)),
        egui::CornerRadius::same(1),
        paccent,
    );
    prev_clip.rect_filled(
        Rect::from_min_size(Pos2::new(prev.left() + 6.0, tl_y + 14.0), Vec2::new(prev.width() * 0.16, 2.5)),
        egui::CornerRadius::same(1),
        pline,
    );
    // stage mock in center
    let cx = (left.right() + right.left()) * 0.5;
    let cy = (top.bottom() + tl_y) * 0.5;
    let sw = (right.left() - left.right()) * 0.56;
    let sh = (tl_y - top.bottom()) * 0.56;
    let stage = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(sw.max(10.0), sh.max(8.0)));
    prev_clip.rect_filled(stage, egui::CornerRadius::same(2), pstage);
    // right panel mock lines
    for i in 0..3 {
        let y = right.top() + 6.0 + i as f32 * 7.0;
        prev_clip.rect_filled(
            Rect::from_min_size(
                Pos2::new(right.left() + 5.0, y),
                Vec2::new((right.width() - 12.0).max(5.0) * if i == 1 { 0.85 } else { 0.6 }, 3.0),
            ),
            egui::CornerRadius::same(1),
            if i == 1 { paccent } else { pline },
        );
    }

    // label row
    let ly = r.bottom() - 19.0;
    let radio_c = Pos2::new(r.left() + 17.0, ly);
    ui.painter().circle_stroke(
        radio_c,
        7.0,
        Stroke::new(1.5, if active { theme::accent() } else { theme::line_strong() }),
    );
    if active {
        ui.painter().circle_filled(radio_c, 3.5, theme::accent());
    }
    ui.painter().text(
        Pos2::new(r.left() + 30.0, ly),
        Align2::LEFT_CENTER,
        label,
        theme::font_medium(12.5),
        if active { theme::text() } else { theme::muted() },
    );
    if active {
        sh::paint_icon_center(
            ui,
            Ic::Check,
            Pos2::new(r.right() - 16.0, ly),
            13.0,
            theme::accent(),
            2.0,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn even_round(v: f64) -> f64 {
    ((v / 2.0).round() * 2.0).max(2.0)
}

pub(crate) fn apply_export_resolution(
    o: &mut ExportOptions,
    res: &str,
    canvas_w: f64,
    canvas_h: f64,
) {
    o.resolution = res.to_string();
    let aspect = if canvas_h > 0.0 { canvas_w / canvas_h } else { 16.0 / 9.0 };
    let aspect = if aspect.is_finite() && aspect > 0.05 { aspect } else { 16.0 / 9.0 };
    match res {
        "1080" => {
            o.height = 1080.0;
            o.width = even_round(1080.0 * aspect);
        }
        "720" => {
            o.height = 720.0;
            o.width = even_round(720.0 * aspect);
        }
        "480" => {
            o.height = 480.0;
            o.width = even_round(480.0 * aspect);
        }
        "source" => {
            o.width = even_round(canvas_w);
            o.height = even_round(canvas_h);
        }
        _ => {}
    }
}

/// Muted label in column 1 of a settings form grid (wraps inside the column).
fn settings_label(ui: &mut Ui, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(theme::font_medium(12.0))
                .color(theme::muted()),
        )
        .wrap(),
    );
}

/// Small wrapped description/status text inside a settings card.
fn settings_note(ui: &mut Ui, text: &str) {
    note(ui, text, theme::muted(), 12.0);
}

/// Compact on/off switch used in settings cards.
fn settings_toggle(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    let active = *on;
    let bg = if active {
        theme::primary()
    } else {
        theme::line_strong()
    };
    ui.painter().rect_filled(rect, CornerRadius::same(11), bg);
    let radius = 8.0;
    let cx = if active {
        rect.right() - radius - 3.0
    } else {
        rect.left() + radius + 3.0
    };
    ui.painter().circle_filled(
        Pos2::new(cx, rect.center().y),
        radius,
        Color32::WHITE,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.changed()
}

const SETTINGS_PROVIDER_OPTIONS: [(&str, &str); 4] = [
    ("openai", "OpenAI"),
    ("anthropic", "Anthropic"),
    ("gemini", "Gemini"),
    ("ollama", "Ollama"),
];

/// Two-column label/control grid shared by settings forms.
fn settings_grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([16.0, 12.0])
        .min_col_width(160.0)
        .show(ui, |ui| add(ui));
}

/// ComboBox sized to `width`, pre-eliding the selected label so it never clips.
fn settings_combo(
    ui: &mut Ui,
    id: &str,
    current: &mut String,
    options: &[(&str, &str)],
    width: f32,
) {
    let selected = options
        .iter()
        .find(|(v, _)| *v == current.as_str())
        .map(|(_, l)| *l)
        .unwrap_or(current.as_str());
    let font = theme::font_medium(13.0);
    let shown = elide_for_width(ui, selected, &font, (width - 30.0).max(24.0));
    ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(RichText::new(shown).size(13.0))
        .show_ui(ui, |ui| {
            ui.set_min_width(width.max(180.0));
            for (v, l) in options {
                ui.selectable_value(current, (*v).to_string(), *l);
            }
        });
}

impl App {
    // ---------- tab: Design ----------

    pub(super) fn tab_design(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project) {
        let total_w = ui.available_width().max(720.0);
        let left_w = (total_w - 404.0).max(360.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    self.design_left(ui, ctx, p);
                },
            );
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(
                Vec2::new(384.0, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    self.design_inspector(ui, p);
                },
            );
        });
    }

    /// Drain background preview workers (raster + glass blur) and upload finished textures.
    fn poll_preview_jobs(&mut self, ctx: &Context) {
        while let Some(done) = self.preview_engine.try_recv() {
            match done {
                crate::preview::Done::Raster {
                    layer_id,
                    key,
                    result,
                } => {
                    if self.preview_pending.get(&layer_id).copied() != Some(key) {
                        continue;
                    }
                    self.preview_pending.remove(&layer_id);
                    match result {
                        Ok(r) => {
                            let img = ColorImage::from_rgba_premultiplied(
                                [r.w as usize, r.h as usize],
                                &r.rgba_premul,
                            );
                            let tex = ctx.load_texture(
                                format!("qcut-layer-{}", new_id()),
                                img,
                                TextureOptions::LINEAR,
                            );
                            self.preview_cache.insert(layer_id, (key, tex));
                            self.preview_error.clear();
                            ctx.request_repaint();
                        }
                        Err(e) => {
                            self.preview_error = format!("Lỗi xem trước lớp: {}", e);
                        }
                    }
                }
                crate::preview::Done::Blur {
                    job_key,
                    frame_key,
                    result,
                } => {
                    if !self.glass_pending.contains(&job_key) {
                        continue;
                    }
                    self.glass_pending.remove(&job_key);
                    match result {
                        Ok((w, h, rgba)) => {
                            let img = ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                &rgba,
                            );
                            let tex = ctx.load_texture(
                                format!("qcut-glass-{}", new_id()),
                                img,
                                TextureOptions::LINEAR,
                            );
                            // Drop blurs of older frames; remember the latest one per blur strength.
                            let blur_key = job_key.rsplit('|').next().unwrap_or("").to_string();
                            let prefix = format!("{}|", frame_key);
                            self.glass_cache.retain(|k, _| k.starts_with(&prefix));
                            self.glass_cache.insert(job_key, tex.clone());
                            self.glass_last.insert(blur_key, tex);
                            ctx.request_repaint();
                        }
                        Err(e) => {
                            self.preview_error = format!("Lỗi làm mờ kính: {}", e);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn design_preview(
        &mut self,
        ctx: &Context,
        p: &Project,
        painter: &egui::Painter,
        canvas: Rect,
        scale: f32,
    ) {
        let dur = p.timeline_duration().max(0.0);
        let t = self.playhead.clamp(0.0, dur.max(0.0));
        let new_sub = active_new_subtitle_text(p, t);
        let orig_sub = active_original_subtitle_text(p, t);
        let sub_text = preview_subtitle_text(p, t, self.show_original_subtitle);
        let last_sub_idx = p
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind == "subtitle" && active_layer(p, l, t))
            .map(|(i, _)| i)
            .last();
        // Synthetic "original subtitle" preview when the user enabled it and there is no
        // subtitle layer/text to show it (e.g. OCR source text only).
        let synthetic: Option<Layer> = if last_sub_idx.is_none()
            && self.show_original_subtitle
            && new_sub.is_empty()
            && !orig_sub.is_empty()
        {
            let cw = p.canvas.width.max(320.0);
            let ch = p.canvas.height.max(180.0);
            let mut l = Layer::default();
            l.id = "original-subtitle-preview".into();
            l.kind = "subtitle".into();
            l.name = "Phụ đề gốc".into();
            l.x = cw * 0.08;
            l.y = ch * 0.80;
            l.width = cw * 0.84;
            l.height = ch * 0.12;
            l.font_size = (cw * 0.036).round().clamp(18.0, 110.0);
            l.font_weight = 600.0;
            l.background = "#101827".into();
            l.background_opacity = 0.0;
            l.radius = 0.0;
            l.padding = 16.0;
            l.max_lines = 2.0;
            l.color = "#ffffff".into();
            l.align = "center".into();
            l.border = 0.0;
            l.shadow = 0.0;
            Some(l)
        } else {
            None
        };

        self.poll_preview_jobs(ctx);

        // Keep a low-res CPU copy of the displayed frame/thumbnail for glass blur.
        let thumb_key = p
            .media
            .as_ref()
            .map(|m| m.thumbnail.clone())
            .unwrap_or_default();
        if self
            .glass_frame
            .as_ref()
            .map(|f| f.key.as_str())
            != Some(thumb_key.as_str())
        {
            self.glass_frame = if thumb_key.is_empty() {
                None
            } else {
                self.db
                    .asset(&thumb_key)
                    .ok()
                    .and_then(|path| fs::read(path).ok())
                    .and_then(|bytes| crate::preview::frame_from_bytes(&thumb_key, &bytes))
            };
            let prefix = format!("{}|", thumb_key);
            self.glass_cache.retain(|k, _| k.starts_with(&prefix));
            self.glass_pending.clear();
            self.glass_last.clear();
        }
        if self.preview_cache.len() > p.layers.len() {
            self.preview_cache
                .retain(|id, _| p.layers.iter().any(|l| &l.id == id));
        }

        // Active layers, bottom -> top (same rules as stage hit-testing).
        let mut items: Vec<(&Layer, String)> = Vec::new();
        for (i, l) in p.layers.iter().enumerate() {
            if l.kind == "video" || l.kind == "overlay" {
                continue;
            }
            if l.kind == "subtitle" {
                if Some(i) == last_sub_idx && !sub_text.is_empty() {
                    items.push((l, sub_text.clone()));
                }
                continue;
            }
            if active_layer(p, l, t) {
                let text = if l.kind == "text" {
                    l.content.clone()
                } else {
                    String::new()
                };
                items.push((l, text));
            }
        }
        if let Some(l) = synthetic.as_ref() {
            items.push((l, orig_sub.clone()));
        }

        // Pixel scale of preview textures, quantized to 1/8 so tiny window drags reuse cache.
        let px_scale = (((scale * ctx.pixels_per_point()) * 8.0).round() / 8.0).clamp(0.25, 1.0);

        // Contained video region inside the canvas (matches paint_tex_contain) for glass UVs.
        let frame_rect = match self.thumb_tex.as_ref() {
            Some(tex) => {
                let sz = tex.resolution_vec2();
                if sz.x > 0.0 && sz.y > 0.0 {
                    let s = (canvas.width() / sz.x).min(canvas.height() / sz.y);
                    Rect::from_center_size(canvas.center(), sz * s)
                } else {
                    canvas
                }
            }
            None => canvas,
        };

        let cp = painter.with_clip_rect(canvas.intersect(painter.clip_rect()));
        let mut pending_any = false;

        // Blur source: the live video frame (changes while playing/scrubbing); thumbnail as fallback.
        let (glass_key, glass_src): (String, Option<crate::preview::Frame>) =
            match self.video.cpu_frame() {
                Some(f) => (f.key.clone(), Some(f)),
                None => (thumb_key.clone(), self.glass_frame.clone()),
            };
        let glass_fw = glass_src.as_ref().map(|f| f.w as f64).unwrap_or(480.0);

        for (l, text) in &items {
            if l.kind == "glass" {
                if l.blur > 0.0 && p.canvas.width > 0.0 {
                    let sigma = (l.blur * (glass_fw / p.canvas.width)) as f32;
                    if sigma > 0.01 {
                        let sigma_q = (sigma * 4.0).round() / 4.0;
                        let blur_key = format!("{:.2}", sigma_q);
                        let job_key = format!("{}|{}", glass_key, blur_key);
                        let mut tex = self.glass_cache.get(&job_key).cloned();
                        if tex.is_none() {
                            if !self.glass_pending.contains(&job_key)
                                && self.glass_pending.len() < 2
                            {
                                if let Some(frame) = glass_src.clone() {
                                    self.glass_pending.insert(job_key.clone());
                                    self.preview_engine.spawn_blur(
                                        job_key.clone(),
                                        glass_key.clone(),
                                        frame,
                                        sigma_q,
                                    );
                                }
                            }
                            pending_any = true;
                            // Keep showing the previous blur (if any) until the new one lands.
                            tex = self.glass_last.get(&blur_key).cloned();
                        }
                        if let Some(tex) = tex {
                            self.paint_glass_blur(&cp, l, canvas, scale, &tex, frame_rect);
                        }
                    }
                }
                self.paint_glass_tint(&cp, l, canvas, scale);
                continue;
            }

            // Per-layer raster cache: key ignores position/rotation/scale/time.
            let image_url = if l.kind == "image" {
                self.preview_images
                    .entry(l.asset.clone())
                    .or_insert_with(|| preview_image_url(&self.db, &l.asset))
                    .clone()
            } else {
                String::new()
            };
            let zeroed = preview_zeroed_layer(l);
            let key = hash_str(&format!(
                "{:?}|{}|{}|{:.3}",
                zeroed, text, image_url, px_scale
            ));
            let draw_tex = self.preview_cache.get(&l.id).map(|(_, tex)| tex.clone());
            let up_to_date = self
                .preview_cache
                .get(&l.id)
                .map(|(k, _)| *k == key)
                .unwrap_or(false);
            if !up_to_date {
                if self.preview_pending.get(&l.id).copied() != Some(key) {
                    let m = (l.shadow * 2.0 + 4.0).max(0.0);
                    let out_w =
                        (((l.width + 2.0 * m) * px_scale as f64).round().max(1.0)) as u32;
                    let out_h =
                        (((l.height + 2.0 * m) * px_scale as f64).round().max(1.0)) as u32;
                    let svg = layer_svg_margin(l, text, &image_url, m);
                    self.preview_engine
                        .spawn_raster(l.id.clone(), key, svg, out_w, out_h);
                    self.preview_pending.insert(l.id.clone(), key);
                }
                pending_any = true;
            }
            if let Some(tex) = draw_tex {
                let m = (l.shadow * 2.0 + 4.0).max(0.0);
                let total_w = (l.width + 2.0 * m) * l.scale;
                let total_h = (l.height + 2.0 * m) * l.scale;
                let quad = preview_layer_quad(l, total_w, total_h, canvas, scale);
                let mut mesh = egui::Mesh::with_texture(tex.id());
                let uvs = [
                    Pos2::new(0.0, 0.0),
                    Pos2::new(1.0, 0.0),
                    Pos2::new(1.0, 1.0),
                    Pos2::new(0.0, 1.0),
                ];
                let base = mesh.vertices.len() as u32;
                for i in 0..4 {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: quad[i],
                        uv: uvs[i],
                        color: Color32::WHITE,
                    });
                }
                mesh.indices
                    .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                cp.add(egui::Shape::mesh(mesh));
            }
        }

        if pending_any || !self.preview_pending.is_empty() || !self.glass_pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn paint_glass_blur(
        &self,
        painter: &egui::Painter,
        l: &Layer,
        canvas: Rect,
        scale: f32,
        tex: &TextureHandle,
        frame_rect: Rect,
    ) {
        if frame_rect.width() <= 0.0 || frame_rect.height() <= 0.0 {
            return;
        }
        let pts = rounded_rect_screen_points(l, canvas, scale);
        if pts.len() < 3 {
            return;
        }
        let (cx, cy) = (l.x + l.width * 0.5, l.y + l.height * 0.5);
        let center = Pos2::new(
            canvas.left() + cx as f32 * scale,
            canvas.top() + cy as f32 * scale,
        );
        let uv_of = |pos: Pos2| {
            Pos2::new(
                (pos.x - frame_rect.left()) / frame_rect.width(),
                (pos.y - frame_rect.top()) / frame_rect.height(),
            )
        };
        let mut mesh = egui::Mesh::with_texture(tex.id());
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center,
            uv: uv_of(center),
            color: Color32::WHITE,
        });
        for pt in &pts {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: *pt,
                uv: uv_of(*pt),
                color: Color32::WHITE,
            });
        }
        let n = pts.len() as u32;
        for i in 0..n {
            mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]);
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    fn paint_glass_tint(
        &self,
        painter: &egui::Painter,
        l: &Layer,
        canvas: Rect,
        scale: f32,
    ) {
        let pts = rounded_rect_screen_points(l, canvas, scale);
        if pts.len() < 3 {
            return;
        }
        let bg = parse_hex(&l.background);
        let alpha = ((l.background_opacity.clamp(0.0, 1.0) * l.opacity.clamp(0.0, 1.0)) * 255.0)
            .round() as u8;
        let fill = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), alpha);
        let stroke = if l.border > 0.0 {
            Stroke::new(
                (l.border * l.scale * scale as f64).max(1.0) as f32,
                Color32::from_white_alpha(64),
            )
        } else {
            Stroke::NONE
        };
        if alpha > 0 || stroke.width > 0.0 {
            painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
        }
    }

    fn design_left(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project) {
        let width = ui.available_width().max(320.0);
        ui.set_width(width);
        let dur = p.timeline_duration().max(0.0);
        let thumb_name = p.media.as_ref().map(|m| m.thumbnail.clone()).unwrap_or_default();
        if thumb_name != self.thumb_key {
            self.thumb_key = thumb_name.clone();
            self.thumb_tex = if thumb_name.is_empty() {
                None
            } else {
                self.db
                    .asset(&thumb_name)
                    .ok()
                    .and_then(|path| fs::read(path).ok())
                    .and_then(|bytes| texture_from_bytes(ctx, &bytes))
            };
        }

        card(ui, "Xem trước bố cục", |ui| {
            let cw = p.canvas.width.max(1.0);
            let ch = p.canvas.height.max(1.0);
            let aspect = (cw / ch).clamp(0.2, 5.0) as f32;
            let w = ui.available_width().max(220.0);
            let h = (w / aspect).clamp(160.0, 520.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 8, Color32::from_rgb(7, 9, 14));
            let s = (rect.width() / cw as f32).min(rect.height() / ch as f32);
            let canvas = Rect::from_center_size(
                rect.center(),
                Vec2::new(cw as f32 * s, ch as f32 * s),
            );
            if let Some(tex) = self.thumb_tex.clone() {
                sh::paint_tex_contain(&painter, &tex, canvas);
            } else if p.media.is_none() {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "Ch?a c? media",
                    FontId::proportional(14.0),
                    theme::muted(),
                );
            }
            if p.media.is_some() {
                self.design_preview(ctx, &*p, &painter, canvas, s);
            }
            painter.rect_stroke(
                rect,
                8,
                Stroke::new(1.0, theme::line()),
                StrokeKind::Inside,
            );
            if (resp.clicked() || resp.dragged()) && dur > 0.0 {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let ratio =
                        ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
                    self.playhead = (ratio * dur).clamp(0.0, dur);
                    self.playing = false;
                    if let Some(s) = p
                        .segments
                        .iter()
                        .find(|s| self.playhead >= s.start && self.playhead < s.end)
                    {
                        self.selected_segment = Some(s.id.clone());
                    }
                }
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if action_button(ui, if self.playing { "Tạm dừng" } else { "Phát" }) {
                    if self.playing {
                        self.playing = false;
                    } else if dur > 0.0 {
                        if self.playhead >= dur {
                            self.playhead = 0.0;
                        }
                        self.last_tick = Instant::now();
                        self.playing = true;
                    }
                }
                if ui.button("Về đầu").clicked() {
                    self.playhead = 0.0;
                    self.playing = false;
                }
                let mut t = self.playhead;
                let slider = Slider::new(&mut t, 0.0..=dur.max(0.01)).fixed_decimals(2);
                if ui.add_sized([230.0, 20.0], slider).changed() {
                    self.playhead = t.clamp(0.0, dur.max(0.0));
                    self.playing = false;
                }
                ui.label(
                    RichText::new(format!(
                        "{} / {}",
                        format_time(self.playhead),
                        format_time(dur)
                    ))
                    .monospace()
                    .size(12.0)
                    .color(theme::muted()),
                );
            });
            if !self.preview_error.is_empty() {
                ui.label(
                    RichText::new(format!("Lỗi xem trước: {}", self.preview_error))
                        .size(12.0)
                        .color(theme::err()),
                );
            }
        });
        ui.add_space(8.0);

        card(ui, "Timeline", |ui| {
            let w = ui.available_width().max(320.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 164.0), Sense::click_and_drag());
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 8, Color32::from_rgb(10, 12, 19));
            painter.rect_stroke(rect, 8, Stroke::new(1.0, theme::line()), StrokeKind::Inside);
            let top = rect.top();
            let bottom = rect.bottom();
            let wave_top = top + 20.0;
            let wave_bot = top + 62.0;
            let wave_mid = (wave_top + wave_bot) / 2.0;
            let seg_y = top + 66.0;
            let seg_h = 26.0;
            let layer_y = top + 96.0;
            let layer_h = 18.0;
            let music_y = top + 118.0;
            let music_h = 18.0;
            let time_to_x = |t: f64| -> f32 {
                if dur <= 0.0 {
                    rect.left()
                } else {
                    let ratio = (t / dur).clamp(0.0, 1.0) as f32;
                    rect.left() + ratio * rect.width()
                }
            };
            if dur > 0.0 {
                let step = if dur <= 10.0 {
                    1.0
                } else if dur <= 30.0 {
                    2.0
                } else if dur <= 90.0 {
                    5.0
                } else if dur <= 300.0 {
                    15.0
                } else if dur <= 1200.0 {
                    60.0
                } else if dur <= 7200.0 {
                    300.0
                } else {
                    600.0
                };
                let label_stride = if dur / step > 16.0 {
                    (dur / step / 14.0).ceil() as i64
                } else {
                    1
                }
                .max(1);
                let mut idx: i64 = 0;
                let mut t = 0.0;
                while t <= dur + 1e-6 {
                    let x = time_to_x(t);
                    painter.line_segment(
                        [Pos2::new(x, top + 2.0), Pos2::new(x, top + 17.0)],
                        Stroke::new(1.0, theme::line()),
                    );
                    if idx % label_stride == 0 {
                        painter.text(
                            Pos2::new(x + 2.0, top + 2.0),
                            Align2::LEFT_TOP,
                            format_time(t),
                            FontId::proportional(9.0),
                            theme::muted(),
                        );
                    }
                    idx += 1;
                    t += step;
                }
            }
            let wf = p
                .media
                .as_ref()
                .map(|m| m.waveform.clone())
                .unwrap_or_default();
            if wf.is_empty() {
                painter.line_segment(
                    [
                        Pos2::new(rect.left() + 4.0, wave_mid),
                        Pos2::new(rect.right() - 4.0, wave_mid),
                    ],
                    Stroke::new(1.0, theme::line()),
                );
            } else {
                let max = wf.iter().cloned().fold(0.0f64, f64::max).max(1e-6);
                let n = wf.len();
                let buckets = n.min(640);
                let bw = rect.width() / buckets as f32;
                for bi in 0..buckets {
                    let s = bi * n / buckets;
                    let e = (((bi + 1) * n) / buckets).max(s + 1).min(n);
                    let a = wf[s..e].iter().cloned().fold(0.0f64, f64::max) / max;
                    let amp = (a.clamp(0.0, 1.0) as f32) * (wave_bot - wave_top) * 0.46;
                    let x = rect.left() + (bi as f32 + 0.5) * bw;
                    painter.line_segment(
                        [Pos2::new(x, wave_mid - amp), Pos2::new(x, wave_mid + amp)],
                        Stroke::new(1.0, Color32::from_rgb(56, 132, 178)),
                    );
                }
            }
            for (i, s) in p.segments.iter().enumerate() {
                if dur > 0.0 && s.start > dur {
                    continue;
                }
                let x1 = time_to_x(s.start);
                let x2 = time_to_x(s.end).max(x1 + 1.5);
                let r = Rect::from_min_max(
                    Pos2::new(x1, seg_y),
                    Pos2::new(x2.max(x1 + 1.5), seg_y + seg_h),
                );
                let selected = self.selected_segment.as_deref() == Some(s.id.as_str());
                let fill = if selected {
                    theme::accent_soft()
                } else {
                    theme::panel2()
                };
                painter.rect_filled(r, 3, fill);
                painter.rect_stroke(
                    r,
                    3,
                    Stroke::new(1.0, if selected { theme::accent2() } else { theme::line() }),
                    StrokeKind::Inside,
                );
                if !s.audio.is_empty() && s.audio_fingerprint == tts_fingerprint(s) {
                    let ar = Rect::from_min_max(
                        Pos2::new(x1, seg_y + seg_h - 3.0),
                        Pos2::new(x2, seg_y + seg_h),
                    );
                    painter.rect_filled(ar, 1, theme::ok());
                }
                if r.width() > 22.0 {
                    painter.text(
                        Pos2::new(x1 + 3.0, seg_y + 2.0),
                        Align2::LEFT_TOP,
                        format!("{}", i + 1),
                        FontId::proportional(9.0),
                        theme::text(),
                    );
                }
            }
            for l in &p.layers {
                if dur > 0.0 && l.start > dur {
                    continue;
                }
                let x1 = time_to_x(l.start);
                let x2 = time_to_x(l.end).max(x1 + 2.0);
                let r = Rect::from_min_max(
                    Pos2::new(x1, layer_y),
                    Pos2::new(x2, layer_y + layer_h),
                );
                let selected = self.selected_layer.as_deref() == Some(l.id.as_str());
                let color = if l.hidden {
                    Color32::from_rgb(52, 58, 78)
                } else {
                    match l.kind.as_str() {
                        "video" => Color32::from_rgb(37, 99, 235),
                        "subtitle" => Color32::from_rgb(217, 119, 6),
                        "glass" => Color32::from_rgb(13, 148, 136),
                        "text" => Color32::from_rgb(124, 58, 237),
                        "image" => Color32::from_rgb(22, 163, 74),
                        "overlay" => Color32::from_rgb(219, 39, 119),
                        _ => theme::panel2(),
                    }
                };
                painter.rect_filled(r, 3, color);
                painter.rect_stroke(
                    r,
                    3,
                    Stroke::new(
                        if selected { 1.5 } else { 1.0 },
                        if selected { Color32::WHITE } else { theme::line() },
                    ),
                    StrokeKind::Inside,
                );
                if r.width() > 34.0 && !l.name.is_empty() {
                    let short: String = l
                        .name
                        .chars()
                        .take((r.width() as usize / 7).max(1))
                        .collect();
                    painter.text(
                        Pos2::new(x1 + 3.0, layer_y + 2.0),
                        Align2::LEFT_TOP,
                        short,
                        FontId::proportional(9.0),
                        Color32::WHITE,
                    );
                }
            }
            for m in &p.music {
                if dur > 0.0 && m.start > dur {
                    continue;
                }
                let x1 = time_to_x(m.start);
                let x2 = time_to_x(m.end).max(x1 + 2.0);
                let r = Rect::from_min_max(
                    Pos2::new(x1, music_y),
                    Pos2::new(x2, music_y + music_h),
                );
                let color = if m.muted {
                    Color32::from_rgb(58, 61, 70)
                } else {
                    Color32::from_rgb(13, 148, 136)
                };
                painter.rect_filled(r, 3, color);
                painter.rect_stroke(r, 3, Stroke::new(1.0, theme::line()), StrokeKind::Inside);
                if r.width() > 30.0 && !m.name.is_empty() {
                    let short: String = m
                        .name
                        .chars()
                        .take((r.width() as usize / 7).max(1))
                        .collect();
                    painter.text(
                        Pos2::new(x1 + 3.0, music_y + 2.0),
                        Align2::LEFT_TOP,
                        short,
                        FontId::proportional(9.0),
                        Color32::WHITE,
                    );
                }
            }
            if dur > 0.0 {
                let px = time_to_x(self.playhead);
                painter.line_segment(
                    [Pos2::new(px, top + 2.0), Pos2::new(px, bottom - 2.0)],
                    Stroke::new(2.0, Color32::from_rgb(248, 113, 113)),
                );
                painter.circle_filled(Pos2::new(px, top + 4.0), 4.0, Color32::from_rgb(248, 113, 113));
            }
            if (resp.clicked() || resp.dragged()) && dur > 0.0 {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let ratio =
                        ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64;
                    self.playhead = (ratio * dur).clamp(0.0, dur);
                    self.playing = false;
                    if let Some(s) = p
                        .segments
                        .iter()
                        .find(|s| self.playhead >= s.start && self.playhead < s.end)
                    {
                        self.selected_segment = Some(s.id.clone());
                    }
                }
            }
        });
        ui.add_space(8.0);

        let mut add_layer_kind: Option<String> = None;
        let mut layer_action: Option<(u8, usize)> = None;
        let overlay_opts: Vec<(String, String)> = OVERLAY_CATALOG
            .iter()
            .map(|i| (i.id.to_string(), i.name.to_string()))
            .collect();
        card(ui, &format!("Lớp thiết kế ({})", p.layers.len()), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("+ Văn bản").clicked() {
                    add_layer_kind = Some("text".into());
                }
                if ui.small_button("+ Phụ đề").clicked() {
                    add_layer_kind = Some("subtitle".into());
                }
                if ui.small_button("+ Kính mờ").clicked() {
                    add_layer_kind = Some("glass".into());
                }
                if ui.small_button("+ Ảnh / Logo").clicked() {
                    add_layer_kind = Some("image".into());
                }
                combo_owned(ui, "overlay_pick", &mut self.add_overlay_id, &overlay_opts);
                if ui.small_button("+ Hiệu ứng").clicked() {
                    add_layer_kind = Some("overlay".into());
                }
            });
            ui.add_space(4.0);
            if p.layers.is_empty() {
                ui.label(
                    RichText::new("Chưa có lớp nào. Thêm chữ, phụ đề, kính mờ, ảnh/logo hoặc hiệu ứng ở trên.")
                        .size(12.0)
                        .color(theme::muted()),
                );
            }
            let n = p.layers.len();
            for i in 0..n {
                let selected = self.selected_layer.as_deref() == Some(p.layers[i].id.as_str());
                let name = p.layers[i].name.clone();
                let kind = p.layers[i].kind.clone();
                let mut hidden = p.layers[i].hidden;
                let mut locked = p.layers[i].locked;
                Frame::new()
                    .fill(if selected {
                        theme::panel3()
                    } else {
                        theme::panel2()
                    })
                    .stroke(Stroke::new(1.0, if selected { theme::accent() } else { theme::line() }))
                    .corner_radius(6)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button(if hidden { "Ẩn" } else { "Hiện" }).clicked() {
                                hidden = !hidden;
                            }
                            if ui.small_button(if locked { "Mở khóa" } else { "Khóa" }).clicked() {
                                locked = !locked;
                            }
                            let label = ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{} {}", layer_icon(&kind), name))
                                        .size(12.0)
                                        .color(if selected { theme::text() } else { theme::muted() }),
                                )
                                .sense(Sense::click()),
                            );
                            if label.clicked() {
                                layer_action = Some((0, i));
                            }
                            if i > 0 && ui.small_button("▲").clicked() {
                                layer_action = Some((1, i));
                            }
                            if i + 1 < n && ui.small_button("▼").clicked() {
                                layer_action = Some((2, i));
                            }
                            if ui.small_button("Nhân bản").clicked() {
                                layer_action = Some((3, i));
                            }
                            if ui.small_button("Xóa").clicked() {
                                layer_action = Some((4, i));
                            }
                        });
                    });
                p.layers[i].hidden = hidden;
                p.layers[i].locked = locked;
            }
        });
        if let Some(kind) = add_layer_kind {
            let ov = self.add_overlay_id.clone();
            self.add_design_layer(p, &kind, &ov);
        }
        if let Some((act, i)) = layer_action {
            match act {
                0 => {
                    if let Some(l) = p.layers.get(i) {
                        self.selected_layer = Some(l.id.clone());
                    }
                }
                1 => {
                    if i > 0 && i < p.layers.len() {
                        p.layers.swap(i, i - 1);
                    }
                }
                2 => {
                    if i + 1 < p.layers.len() {
                        p.layers.swap(i, i + 1);
                    }
                }
                3 => {
                    if i < p.layers.len() {
                        let mut copy = p.layers[i].clone();
                        copy.id = new_id();
                        copy.name = format!("{} (bản sao)", copy.name);
                        let nid = copy.id.clone();
                        p.layers.insert(i + 1, copy);
                        self.selected_layer = Some(nid);
                    }
                }
                4 => {
                    if i < p.layers.len() {
                        let removed = p.layers.remove(i);
                        if self.selected_layer.as_deref() == Some(removed.id.as_str()) {
                            self.selected_layer = p.layers.first().map(|l| l.id.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        ui.add_space(8.0);

        card(ui, "Canvas & tính năng dự án", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Rộng").color(theme::muted()));
                ui.add(
                    DragValue::new(&mut p.canvas.width)
                        .range(320.0..=7680.0)
                        .speed(3.0)
                        .fixed_decimals(0),
                );
                ui.label(RichText::new("Cao").color(theme::muted()));
                ui.add(
                    DragValue::new(&mut p.canvas.height)
                        .range(180.0..=4320.0)
                        .speed(3.0)
                        .fixed_decimals(0),
                );
                if ui.small_button("16:9").clicked() {
                    p.canvas.width = 1920.0;
                    p.canvas.height = 1080.0;
                }
                if ui.small_button("9:16").clicked() {
                    p.canvas.width = 1080.0;
                    p.canvas.height = 1920.0;
                }
                if ui.small_button("1:1").clicked() {
                    p.canvas.width = 1080.0;
                    p.canvas.height = 1080.0;
                }
            });
            ui.separator();
            ui.label(RichText::new("Bật / tắt tính năng trong dự án").color(theme::muted()).size(12.0));
            ui.horizontal_wrapped(|ui| {
                for (key, label) in FEATURE_LIST {
                    let mut on = p.features.get(key);
                    if ui.checkbox(&mut on, label).changed() {
                        if let Some(f) = p.features.get_mut(key) {
                            *f = on;
                        }
                    }
                }
            });
        });
    }

    pub(super) fn design_inspector(&mut self, ui: &mut Ui, p: &mut Project) {
        ui.set_width(ui.available_width());
        let sel_idx = self
            .selected_layer
            .as_ref()
            .and_then(|id| p.layers.iter().position(|l| &l.id == id));
        if sel_idx.is_none() {
            note(
                ui,
                "Chọn một lớp trên preview hoặc danh sách lớp để chỉnh sửa.",
                theme::muted(),
                12.0,
            );
        }
        if let Some(idx) = sel_idx {
            let sub_now = active_subtitle_text(p, self.playhead);
            let l = &mut p.layers[idx];
            card(ui, "Thuộc tính lớp", |ui| {
                field(ui, "Tên", |ui| {
                    TextEdit::singleline(&mut l.name)
                        .desired_width(f32::INFINITY)
                        .show_ctx(ui);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    ui.checkbox(&mut l.hidden, "Ẩn lớp");
                    ui.checkbox(&mut l.locked, "Khóa lớp");
                    ui.label(RichText::new(layer_icon(&l.kind)).size(12.0).color(theme::muted()));
                });
                ui.add_space(4.0);
                if l.kind == "text" {
                    ui.label(RichText::new("Nội dung chữ").size(12.0).color(theme::muted()));
                    TextEdit::multiline(&mut l.content)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .show_ctx_multiline(ui);
                } else if l.kind == "subtitle" {
                    note(
                        ui,
                        &format!(
                            "Chữ phụ đề hiện tại: {}",
                            if sub_now.is_empty() { "(trống)" } else { sub_now.as_str() }
                        ),
                        theme::muted(),
                        12.0,
                    );
                } else if l.kind == "image" {
                    note(
                        ui,
                        &format!(
                            "Ảnh: {}",
                            if l.asset.is_empty() { "(chưa chọn)" } else { l.asset.as_str() }
                        ),
                        theme::muted(),
                        12.0,
                    );
                    if soft_button(ui, "Chọn ảnh...") {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Ảnh", &["png", "jpg", "jpeg", "webp"])
                            .pick_file()
                        {
                            match self.db.image_asset(&path) {
                                Ok(file) => {
                                    l.asset = file;
                                }
                                Err(e) => self.toast_err(e),
                            }
                        }
                    }
                } else if l.kind == "overlay" {
                    note(
                        ui,
                        &format!("Hiệu ứng: {}", l.asset),
                        theme::muted(),
                        12.0,
                    );
                }
                ui.separator();
                ui.label(RichText::new("Vị trí & kích thước").strong().size(12.0));
                num_field_pair(
                    ui,
                    "X",
                    &mut l.x,
                    -3840.0,
                    3840.0,
                    1.0,
                    "Y",
                    &mut l.y,
                    -3840.0,
                    3840.0,
                    1.0,
                );
                num_field_pair(
                    ui,
                    "Rộng",
                    &mut l.width,
                    1.0,
                    7680.0,
                    1.0,
                    "Cao",
                    &mut l.height,
                    1.0,
                    7680.0,
                    1.0,
                );
                num_field(ui, "Xoay (độ)", &mut l.rotation, -360.0, 360.0, 1.0);
                num_field(ui, "Tỉ lệ", &mut l.scale, 0.25, 4.0, 0.02);
                num_field(ui, "Độ mờ", &mut l.opacity, 0.0, 1.0, 0.02);
                num_field(ui, "Bắt đầu (s)", &mut l.start, 0.0, 86400.0, 0.1);
                num_field(ui, "Kết thúc (s)", &mut l.end, 0.0, 86400.0, 0.1);
                if l.end <= l.start {
                    note(
                        ui,
                        "Thời gian kết thúc phải lớn hơn bắt đầu.",
                        theme::err(),
                        12.0,
                    );
                }
                ui.separator();
                ui.label(RichText::new("Màu sắc & khung").strong().size(12.0));
                color_field(ui, "Màu chữ", &mut l.color);
                color_field(ui, "Màu nền", &mut l.background);
                if l.kind == "subtitle" {
                    let mut bg_on = l.background_opacity > 0.0;
                    if ui.checkbox(&mut bg_on, "Nền phụ đề").changed() {
                        if bg_on {
                            if l.background_opacity <= 0.0 {
                                l.background_opacity = 0.82;
                            }
                            if l.radius <= 0.0 {
                                l.radius = 16.0;
                            }
                        } else {
                            l.background_opacity = 0.0;
                        }
                    }
                }
                num_field(ui, "Độ đục nền", &mut l.background_opacity, 0.0, 1.0, 0.02);
                num_field(ui, "Bo góc", &mut l.radius, 0.0, 400.0, 1.0);
                num_field(ui, "Đường viền", &mut l.border, 0.0, 30.0, 1.0);
                num_field(ui, "Đệm trong", &mut l.padding, 0.0, 200.0, 1.0);
                num_field(ui, "Làm mờ nền", &mut l.blur, 0.0, 60.0, 1.0);
                num_field(ui, "Đổ bóng", &mut l.shadow, 0.0, 100.0, 1.0);
                if matches!(l.kind.as_str(), "text" | "subtitle") {
                    ui.separator();
                    ui.label(RichText::new("Kiểu chữ").strong().size(12.0));
                    field(ui, "Phông chữ", |ui| {
                        combo_pairs(
                            ui,
                            "layer_font",
                            &mut l.font,
                            &[
                                ("Be Vietnam Pro", "Be Vietnam Pro"),
                                ("Arial", "Arial"),
                                ("serif", "Serif"),
                                ("monospace", "Monospace"),
                            ],
                        );
                    });
                    num_field(ui, "Cỡ chữ", &mut l.font_size, 8.0, 300.0, 1.0);
                    num_field(ui, "Độ đậm", &mut l.font_weight, 100.0, 900.0, 10.0);
                    field(ui, "Căn lề", |ui| {
                        combo_pairs(
                            ui,
                            "layer_align",
                            &mut l.align,
                            &[("left", "Trái"), ("center", "Giữa"), ("right", "Phải")],
                        );
                    });
                    num_field(ui, "Giãn dòng", &mut l.line_height, 0.5, 3.0, 0.02);
                    num_field(ui, "Giãn chữ", &mut l.letter_spacing, -10.0, 50.0, 0.5);
                    num_field(ui, "Số dòng tối đa", &mut l.max_lines, 1.0, 10.0, 1.0);
                    ui.checkbox(&mut l.circle, "Bo tròn thành hình elip");
                }
                if matches!(l.kind.as_str(), "image" | "video" | "overlay") {
                    ui.separator();
                    ui.label(RichText::new("Hiển thị media").strong().size(12.0));
                    field(ui, "Cách lấp khung", |ui| {
                        combo_pairs(
                            ui,
                            "layer_fit",
                            &mut l.fit,
                            &[
                                ("contain", "Vừa khung (contain)"),
                                ("cover", "Phủ kín (cover)"),
                                ("fill", "Kéo giãn (fill)"),
                                ("none", "Giữ kích thước"),
                            ],
                        );
                    });
                    if l.kind == "video" {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut l.flip_h, "Lật ngang");
                            ui.checkbox(&mut l.flip_v, "Lật dọc");
                        });
                    }
                    if l.kind == "overlay" {
                        field(ui, "Chế độ hòa trộn", |ui| {
                            combo_pairs(
                                ui,
                                "layer_blend",
                                &mut l.blend,
                                &[
                                    ("screen", "Screen (sáng)"),
                                    ("multiply", "Multiply (tối)"),
                                    ("normal", "Bình thường"),
                                ],
                            );
                        });
                    }
                }
            });
        } else {
            card(ui, "Thuộc tính lớp", |ui| {
                note(
                    ui,
                    "Chọn hoặc thêm một lớp để chỉnh sửa.",
                    theme::muted(),
                    12.0,
                );
            });
        }
    }

    pub(super) fn add_design_layer(&mut self, p: &mut Project, kind: &str, overlay_id: &str) {
        let cw = p.canvas.width.max(320.0);
        let ch = p.canvas.height.max(180.0);
        let mut l = Layer::default();
        match kind {
            "text" => {
                l.kind = "text".into();
                l.name = "Văn bản".into();
                l.content = "Nội dung mới".into();
                l.x = cw * 0.1;
                l.y = ch * 0.15;
                l.width = cw * 0.8;
                l.height = 100.0;
                l.font_size = (cw * 0.03).round().clamp(8.0, 300.0);
                l.max_lines = 2.0;
                l.background_opacity = 0.0;
                l.padding = 16.0;
            }
            "subtitle" => {
                l.kind = "subtitle".into();
                l.name = "Phụ đề".into();
                l.x = cw * 0.08;
                l.y = ch * 0.78;
                l.width = cw * 0.84;
                l.height = ch * 0.14;
                l.font_size = (cw * 0.028).round().clamp(16.0, 120.0);
                l.background = "#101827".into();
                l.background_opacity = 0.0;
                l.radius = 0.0;
                l.padding = 18.0;
                l.max_lines = 3.0;
                l.color = "#ffffff".into();
                l.align = "center".into();
                l.border = 0.0;
                l.shadow = 0.0;
            }
            "glass" => {
                l.kind = "glass".into();
                l.name = "Kính mờ".into();
                l.x = cw * 0.08;
                l.y = ch * 0.06;
                l.width = cw * 0.36;
                l.height = ch * 0.24;
                l.background = "#ffffff".into();
                l.background_opacity = 0.16;
                l.blur = 24.0;
                l.radius = 24.0;
                l.border = 1.0;
                l.padding = 16.0;
                l.color = "#ffffff".into();
                l.shadow = 0.0;
            }
            "image" => {
                l.kind = "image".into();
                l.name = "Ảnh / Logo".into();
                l.x = cw * 0.06;
                l.y = ch * 0.06;
                l.width = (cw * 0.3).max(120.0);
                l.height = (cw * 0.3 * 0.5625).max(70.0);
                l.fit = "contain".into();
                l.opacity = 1.0;
                l.radius = 0.0;
                l.background_opacity = 0.0;
                l.border = 0.0;
                l.shadow = 0.0;
            }
            "overlay" => {
                let item = OVERLAY_CATALOG
                    .iter()
                    .find(|x| x.id == overlay_id)
                    .unwrap_or(&OVERLAY_CATALOG[0]);
                match library::ensure_library_file(&self.db, item.file) {
                    Ok((file, _dur)) => {
                        l.kind = "overlay".into();
                        l.name = item.name.into();
                        l.asset = file;
                        l.x = 0.0;
                        l.y = 0.0;
                        l.width = cw;
                        l.height = ch;
                        l.fit = "cover".into();
                        l.blend = "screen".into();
                        l.opacity = 0.8;
                        l.start = 0.0;
                        l.end = 86400.0;
                        l.background_opacity = 0.0;
                        l.border = 0.0;
                        l.shadow = 0.0;
                    }
                    Err(e) => {
                        self.toast_err(format!("Không tạo được hiệu ứng: {}", e));
                        return;
                    }
                }
            }
            _ => return,
        }
        let id = l.id.clone();
        p.layers.push(l);
        self.selected_layer = Some(id);
    }

    // ---------- tab: Music ----------

    pub(super) fn tab_music(&mut self, ui: &mut Ui, _ctx: &Context, p: &mut Project) {
        let mut add_catalog: Option<usize> = None;
        let mut add_custom = false;
        card(ui, "Thêm nhạc nền", |ui| {
            let opts: Vec<(String, String)> = MUSIC_CATALOG
                .iter()
                .map(|i| (i.id.to_string(), i.name.to_string()))
                .collect();
            ui.horizontal_wrapped(|ui| {
                combo_owned(ui, "music_catalog", &mut self.add_music_id, &opts);
                if action_button(ui, "+ Thêm từ thư viện") {
                    add_catalog = MUSIC_CATALOG
                        .iter()
                        .position(|i| i.id == self.add_music_id)
                        .or(Some(0));
                }
                if ui.button("Nhập file nhạc...").clicked() {
                    add_custom = true;
                }
            });
            ui.label(
                RichText::new("Nhạc thư viện được tạo sẵn hoặc sao chép từ LIBRARY_DIR; nhạc tự nhập sẽ được sao chép vào dự án.")
                    .size(12.0)
                    .color(theme::muted()),
            );
        });
        if let Some(idx) = add_catalog {
            let item = &MUSIC_CATALOG[idx];
            match library::ensure_library_file(&self.db, item.file) {
                Ok((file, dur)) => {
                    p.music.push(Music {
                        id: new_id(),
                        name: item.name.to_string(),
                        asset: file,
                        source: item.id.to_string(),
                        file_duration: dur,
                        start: 0.0,
                        end: dur.max(0.0),
                        volume: 0.4,
                        fade_in: 1.5,
                        fade_out: 2.0,
                        r#loop: true,
                        duck: true,
                        duck_to: 0.3,
                        muted: false,
                    });
                    self.toast(format!("Đã thêm nhạc nền: {}", item.name));
                }
                Err(e) => self.toast_err(format!("Không chuẩn bị được nhạc: {}", e)),
            }
        }
        if add_custom {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Âm thanh", &["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus"])
                .pick_file()
            {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Nhạc tự nhập".into());
                match self.db.copy_media_file(&path, &name) {
                    Ok((file, orig)) => {
                        let tools = resolve_tools(self.settings.clone(), &self.db.root);
                        let dur = self
                            .db
                            .asset(&file)
                            .ok()
                            .and_then(|asset_path| {
                                process::probe(&self.db, &tools.ffprobe, &asset_path).ok()
                            })
                            .and_then(|v| {
                                v.get("format")
                                    .and_then(|f| f.get("duration"))
                                    .and_then(|d| {
                                        d.as_str()
                                            .and_then(|s| s.parse::<f64>().ok())
                                            .or_else(|| d.as_f64())
                                    })
                            })
                            .unwrap_or(0.0);
                        p.music.push(Music {
                            id: new_id(),
                            name: orig,
                            asset: file,
                            source: "custom".into(),
                            file_duration: dur,
                            start: 0.0,
                            end: dur.max(0.0),
                            volume: 0.4,
                            fade_in: 1.5,
                            fade_out: 2.0,
                            r#loop: true,
                            duck: true,
                            duck_to: 0.3,
                            muted: false,
                        });
                        self.toast("Đã thêm nhạc tự nhập");
                    }
                    Err(e) => self.toast_err(e),
                }
            }
        }
        ui.add_space(10.0);

        let media_dur = p.timeline_duration();
        if p.music.is_empty() {
            card(ui, "Nhạc trong dự án", |ui| {
                ui.label(
                    RichText::new("Chưa có nhạc nền. Thêm từ thư viện hoặc nhập file ở trên.")
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
            return;
        }
        let mut remove_idx: Option<usize> = None;
        let count = p.music.len();
        for i in 0..count {
            let m = &mut p.music[i];
            let mid = m.id.clone();
            let name = m.name.clone();
            let max_len = media_dur.max(0.0);
            ui.push_id(&mid, |ui| {
                card(ui, &format!("Nhạc #{} · {}", i + 1, name), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Tên").color(theme::muted()));
                        TextEdit::singleline(&mut m.name)
                            .desired_width(220.0)
                            .show_ctx(ui);
                        ui.label(
                            RichText::new(format!("Tệp: {}", m.asset))
                                .size(12.0)
                                .color(theme::muted()),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut m.muted, "Tắt tiếng");
                        ui.checkbox(&mut m.r#loop, "Lặp lại");
                        ui.checkbox(&mut m.duck, "Tự giảm khi có giọng lồng tiếng");
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Âm lượng").color(theme::muted()));
                        ui.add(
                            DragValue::new(&mut m.volume)
                                .range(0.0..=1.0)
                                .speed(0.02)
                                .fixed_decimals(2),
                        );
                        ui.label(RichText::new("Mức duck còn lại").color(theme::muted()));
                        ui.add(
                            DragValue::new(&mut m.duck_to)
                                .range(0.0..=1.0)
                                .speed(0.02)
                                .fixed_decimals(2),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Bắt đầu (s)").color(theme::muted()));
                        ui.add(
                            DragValue::new(&mut m.start)
                                .range(0.0..=86400.0)
                                .speed(0.1)
                                .fixed_decimals(2),
                        );
                        ui.label(RichText::new("Kết thúc (s)").color(theme::muted()));
                        ui.add(
                            DragValue::new(&mut m.end)
                                .range(0.0..=86400.0)
                                .speed(0.1)
                                .fixed_decimals(2),
                        );
                        ui.label(
                            RichText::new(format!(
                                "· thời lượng file {:.2}s{}",
                                m.file_duration,
                                if max_len > 0.0 {
                                    format!(" · video {}", format_time(max_len))
                                } else {
                                    String::new()
                                }
                            ))
                            .size(12.0)
                            .color(theme::muted()),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Fade vào (s)").color(theme::muted()));
                        ui.add(
                            DragValue::new(&mut m.fade_in)
                                .range(0.0..=30.0)
                                .speed(0.05)
                                .fixed_decimals(2),
                        );
                        ui.label(RichText::new("Fade ra (s)").color(theme::muted()));
                        ui.add(
                            DragValue::new(&mut m.fade_out)
                                .range(0.0..=30.0)
                                .speed(0.05)
                                .fixed_decimals(2),
                        );
                    });
                    if m.end <= m.start {
                        ui.label(
                            RichText::new("Thời gian kết thúc phải lớn hơn bắt đầu.")
                                .size(12.0)
                                .color(theme::warn()),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button("Xóa nhạc này").clicked() {
                            remove_idx = Some(i);
                        }
                        ui.label(
                            RichText::new(format!("Nguồn: {}", m.source))
                                .size(12.0)
                                .color(theme::muted()),
                        );
                    });
                });
            });
            ui.add_space(6.0);
        }
        if let Some(i) = remove_idx {
            if i < p.music.len() {
                p.music.remove(i);
            }
        }
    }

    // ---------- tab: Export ----------

    pub(super) fn tab_export(&mut self, ui: &mut Ui, ctx: &Context, p: &mut Project) {
        self.ensure_hw_probe(ctx);
        let hw_caps = self.hw_caps.lock().ok().and_then(|g| g.as_ref().cloned());
        let aspect = if p.canvas.height > 0.0 {
            p.canvas.width / p.canvas.height
        } else {
            16.0 / 9.0
        };
        card(ui, "Thành phần xuất", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [
                    ("video", "Video (hình ảnh)"),
                    ("original", "Âm thanh gốc"),
                    ("subtitle", "Phụ đề"),
                    ("glass", "Nền phụ đề / kính"),
                    ("dubbing", "Giọng lồng tiếng"),
                    ("text", "Lớp chữ"),
                    ("image", "Logo / ảnh"),
                    ("music", "Nhạc nền"),
                    ("overlay", "Lớp phủ"),
                ] {
                    let mut on = self.export.components.get(key);
                    if ui.checkbox(&mut on, label).changed() {
                        if let Some(c) = self.export.components.get_mut(key) {
                            *c = on;
                        }
                    }
                    if key != "video" && !p.features.get(key) {
                        ui.label(
                            RichText::new("(tắt trong dự án)")
                                .size(12.0)
                                .color(theme::warn()),
                        );
                    }
                }
            });
            ui.label(
                RichText::new("Bỏ chọn thành phần để lược bỏ khỏi video xuất. Thành phần đang tắt trong tính năng dự án sẽ không được xuất.")
                    .size(12.0)
                    .color(theme::muted()),
            );
        });
        ui.add_space(10.0);

        card(ui, "Engine xuất & phần cứng", |ui| {
            note(
                ui,
                "Engine: FFmpeg CLI + control plane trong ứng dụng. Năng lực phần cứng được probe thật (encode thử vài frame / decode thử trên media nguồn) và luôn fallback CPU nếu lỗi. Bản này không dùng GPU compositing/wgpu và không có zero-copy native decoder→encoder.",
                theme::muted(),
                12.0,
            );
            ui.add_space(4.0);
            match &hw_caps {
                Some(caps) => {
                    note(ui, &format!("FFmpeg: {}", caps.note), theme::text(), 12.0);
                    let hwaccels = if caps.hwaccels.is_empty() {
                        "(không có)".to_string()
                    } else {
                        caps.hwaccels.join(", ")
                    };
                    note(
                        ui,
                        &format!("Phương thức tăng tốc bản FFmpeg báo: {}", hwaccels),
                        theme::muted(),
                        12.0,
                    );
                    if caps.encoders.is_empty() {
                        note(
                            ui,
                            "Không có encoder phần cứng trong bản FFmpeg này → luôn encode CPU (libx264/libx265).",
                            theme::muted(),
                            12.0,
                        );
                    } else {
                        for e in &caps.encoders {
                            let line = if e.available {
                                format!("{} [{}] — khả dụng (probe OK)", e.name, e.vendor)
                            } else {
                                format!(
                                    "{} [{}] — không khả dụng: {}",
                                    e.name, e.vendor, e.detail
                                )
                            };
                            note(
                                ui,
                                &line,
                                if e.available { theme::ok() } else { theme::muted() },
                                12.0,
                            );
                        }
                    }
                    note(
                        ui,
                        &format!(
                            "Phần mềm: AV1 = {} · H.265 10-bit = {}",
                            if caps.av1_encoder.is_empty() {
                                "không khả dụng"
                            } else {
                                caps.av1_encoder.as_str()
                            },
                            if caps.h265_10bit {
                                "khả dụng (libx265 main10)"
                            } else {
                                "không khả dụng"
                            }
                        ),
                        theme::muted(),
                        12.0,
                    );
                    let bit_depth = if self.export.bit_depth >= 9.5 { 10 } else { 8 };
                    let choice = crate::export::hardware::select_encoder(
                        caps,
                        &self.export.codec,
                        self.export.hardware,
                        &self.export.hardware_encoder,
                        bit_depth,
                    );
                    let preview = if !self.export.hardware {
                        format!(
                            "Tăng tốc phần cứng đang tắt → lần xuất tới dùng CPU: {}",
                            choice.encoder
                        )
                    } else if choice.hardware {
                        format!(
                            "Lần xuất tới sẽ thử encoder phần cứng: {} (fallback CPU nếu lỗi)",
                            choice.encoder
                        )
                    } else {
                        format!(
                            "Lần xuất tới dùng CPU: {} ({})",
                            choice.encoder, choice.fallback_reason
                        )
                    };
                    note(
                        ui,
                        &preview,
                        if choice.hardware { theme::ok() } else { theme::warn() },
                        12.0,
                    );
                }
                None => {
                    note(
                        ui,
                        "Đang dò năng lực phần cứng bằng FFmpeg ở nền... (chỉ hiển thị kết quả đã probe thật)",
                        theme::muted(),
                        12.0,
                    );
                }
            }
            note(
                ui,
                "Decoder phần cứng được probe trên chính media nguồn mỗi lần xuất. fps/encoder/thời gian thực tế và lý do fallback (nếu có) nằm trong kết quả job bên dưới.",
                theme::muted(),
                12.0,
            );
            note(
                ui,
                "Tài nguyên: đo thật khi khả dụng (Linux: CPU%/RAM/RSS từ /proc; macOS: RSS tiến trình; GPU/VRAM khi có nvidia-smi; Windows chưa hỗ trợ). Không hiển thị số ước đoán.",
                theme::muted(),
                12.0,
            );
        });
        ui.add_space(10.0);

        let mut new_res: Option<String> = None;
        let mut enqueue_clicked = false;
        let mut open_tools = false;
        card(ui, "Thiết lập xuất video", |ui| {
            field(ui, "Preset nhanh", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for preset in crate::export::config::PRESETS {
                        if ui
                            .button(preset.label)
                            .on_hover_text(preset.description)
                            .clicked()
                        {
                            crate::export::config::apply_preset(
                                &mut self.export,
                                preset.id,
                                p.canvas.width,
                                p.canvas.height,
                            );
                        }
                    }
                });
            });
            field(ui, "Độ phân giải", |ui| {
                let mut res = self.export.resolution.clone();
                combo_pairs(
                    ui,
                    "export_res",
                    &mut res,
                    &[
                        ("source", "Theo canvas"),
                        ("1080", "1080p (Full HD)"),
                        ("720", "720p (HD)"),
                        ("480", "480p"),
                        ("custom", "Tùy chỉnh"),
                    ],
                );
                if res != self.export.resolution {
                    new_res = Some(res);
                }
            });
            field(ui, "Khung hình", |ui| {
                ui.label(RichText::new("Rộng").color(theme::muted()));
                let r1 = ui.add(
                    DragValue::new(&mut self.export.width)
                        .range(100.0..=3840.0)
                        .speed(2.0)
                        .fixed_decimals(0),
                );
                ui.label(RichText::new("Cao").color(theme::muted()));
                let r2 = ui.add(
                    DragValue::new(&mut self.export.height)
                        .range(100.0..=3840.0)
                        .speed(2.0)
                        .fixed_decimals(0),
                );
                if r1.changed() || r2.changed() {
                    self.export.resolution = "custom".into();
                }
                ui.label(
                    RichText::new(format!("Tỉ lệ canvas {:.2}", aspect))
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
            if let Some(m) = p.media.as_ref() {
                if self.export.width > m.width * 1.05 + 0.5
                    || self.export.height > m.height * 1.05 + 0.5
                {
                    ui.label(
                        RichText::new(format!(
                            "Cảnh báo: xuất lớn hơn độ phân giải gốc {}×{} (có thể mềm nét).",
                            m.width as i64, m.height as i64
                        ))
                        .size(12.0)
                        .color(theme::warn()),
                    );
                }
            }
            field(ui, "FPS", |ui| {
                combo_pairs(
                    ui,
                    "export_fps",
                    &mut self.export.fps,
                    &[
                        ("original", "Theo nguồn"),
                        ("24", "24"),
                        ("25", "25"),
                        ("30", "30"),
                        ("50", "50"),
                        ("60", "60"),
                    ],
                );
            });
            field(ui, "Codec", |ui| {
                combo_pairs(
                    ui,
                    "export_codec",
                    &mut self.export.codec,
                    &[
                        ("h264", "H.264"),
                        ("h265", "H.265 / HEVC"),
                        ("av1", "AV1 (nếu FFmpeg có encoder khả dụng)"),
                    ],
                );
            });
            field(ui, "Độ sâu màu", |ui| {
                let mut depth = if self.export.bit_depth >= 9.5 {
                    "10".to_string()
                } else {
                    "8".to_string()
                };
                combo_pairs(
                    ui,
                    "export_bit_depth",
                    &mut depth,
                    &[
                        ("8", "8-bit (yuv420p)"),
                        ("10", "10-bit (H.265 main10, libx265 phần mềm)"),
                    ],
                );
                self.export.bit_depth = if depth == "10" { 10.0 } else { 8.0 };
                let supported = hw_caps.as_ref().map(|c| c.h265_10bit).unwrap_or(true);
                let av1_ok = hw_caps
                    .as_ref()
                    .map(|c| !c.av1_encoder.is_empty())
                    .unwrap_or(true);
                if self.export.bit_depth >= 9.5 && self.export.codec != "h265" {
                    note(
                        ui,
                        "10-bit chỉ hỗ trợ codec H.265 — hãy chọn H.265 hoặc quay lại 8-bit.",
                        theme::warn(),
                        12.0,
                    );
                } else if self.export.bit_depth >= 9.5 && !supported {
                    note(
                        ui,
                        "Bản FFmpeg/libx265 này không probe được main10 10-bit — sẽ báo lỗi khi xuất; hãy chọn 8-bit.",
                        theme::warn(),
                        12.0,
                    );
                }
                if self.export.codec == "av1" && !av1_ok {
                    note(
                        ui,
                        "Bản FFmpeg này không có encoder AV1 khả dụng (libsvtav1/libaom-av1) — sẽ báo lỗi khi xuất.",
                        theme::warn(),
                        12.0,
                    );
                }
            });
            field(ui, "Preset encoder (CPU)", |ui| {
                let mut preset = crate::export::config::normalize_preset(&self.export.preset);
                combo_pairs(
                    ui,
                    "export_preset",
                    &mut preset,
                    &[
                        ("ultrafast", "ultrafast (nhanh nhất)"),
                        ("superfast", "superfast"),
                        ("veryfast", "veryfast"),
                        ("faster", "faster"),
                        ("fast", "fast"),
                        ("medium", "medium (mặc định)"),
                        ("slow", "slow"),
                        ("slower", "slower"),
                        ("veryslow", "veryslow (chậm, nét nhất)"),
                    ],
                );
                self.export.preset = preset;
            });
            field(ui, "Profile (CPU)", |ui| {
                combo_pairs(
                    ui,
                    "export_profile",
                    &mut self.export.profile,
                    &[
                        ("auto", "Tự động"),
                        ("baseline", "baseline (H.264)"),
                        ("main", "main (H.264/H.265)"),
                        ("high", "high (H.264)"),
                    ],
                );
            });
            field(ui, "GOP / keyframe (frames, 0 = tự động)", |ui| {
                ui.add(
                    DragValue::new(&mut self.export.gop)
                        .range(0.0..=600.0)
                        .speed(1.0)
                        .fixed_decimals(0),
                );
            });
            field(ui, "B-frames (CPU, 0 = tự động)", |ui| {
                ui.add(
                    DragValue::new(&mut self.export.bframes)
                        .range(0.0..=16.0)
                        .speed(1.0)
                        .fixed_decimals(0),
                );
            });
            field(ui, "Luồng CPU (0 = tự động theo máy)", |ui| {
                ui.add(
                    DragValue::new(&mut self.export.threads)
                        .range(0.0..=64.0)
                        .speed(1.0)
                        .fixed_decimals(0),
                );
                let cores = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(0);
                ui.label(
                    RichText::new(format!("Máy có {} luồng logic", cores))
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
            field(ui, "Encoder phần cứng", |ui| {
                let mut opts: Vec<(String, String)> = vec![(
                    "auto".to_string(),
                    "Tự động (tốt nhất khả dụng)".to_string(),
                )];
                if let Some(caps) = hw_caps.as_ref() {
                    for e in crate::export::hardware::available_hardware_encoders(
                        caps,
                        &self.export.codec,
                    ) {
                        opts.push((e.name.clone(), format!("{} ({})", e.name, e.vendor)));
                    }
                }
                let cur = self.export.hardware_encoder.clone();
                if !opts.iter().any(|(v, _)| v == &cur) {
                    opts.push((cur.clone(), format!("{} (không khả dụng)", cur)));
                }
                combo_owned(ui, "export_hw_encoder", &mut self.export.hardware_encoder, &opts);
                ui.label(
                    RichText::new("Chỉ liệt kê encoder đã probe thành công; chọn lỗi sẽ tự fallback CPU.")
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
            field(ui, "Chất lượng (CRF)", |ui| {
                ui.add(
                    DragValue::new(&mut self.export.quality)
                        .range(15.0..=40.0)
                        .speed(1.0)
                        .fixed_decimals(0),
                );
                ui.label(
                    RichText::new("nhỏ = nét hơn, file lớn hơn")
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
            field(ui, "Bitrate video (kbps)", |ui| {
                ui.add(
                    DragValue::new(&mut self.export.bitrate)
                        .range(0.0..=100000.0)
                        .speed(100.0)
                        .fixed_decimals(0),
                );
                ui.label(
                    RichText::new("0 = tự động theo CRF")
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
            field(ui, "Bitrate audio (kbps)", |ui| {
                ui.add(
                    DragValue::new(&mut self.export.audio_bitrate)
                        .range(64.0..=512.0)
                        .speed(8.0)
                        .fixed_decimals(0),
                );
            });
            field(ui, "Phụ đề", |ui| {
                combo_pairs(
                    ui,
                    "export_sub_mode",
                    &mut self.export.subtitle_mode,
                    &[
                        ("hard", "Ghi cứng vào hình (hard)"),
                        ("soft", "Track mềm (soft)"),
                        ("none", "Không xuất phụ đề"),
                    ],
                );
            });
            ui.checkbox(
                &mut self.export.hardware,
                "Dùng tăng tốc phần cứng khi có (NVENC / QSV / AMF / VAAPI / VideoToolbox — probe thật, fallback CPU nếu lỗi)",
            );
            ui.add_space(4.0);
            let dir_text = if self.settings.export_dir.is_empty() {
                "(mặc định trong Cài đặt)".to_string()
            } else {
                self.settings.export_dir.clone()
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Thư mục lưu").color(theme::muted()));
                ui.label(RichText::new(&dir_text).size(12.0).color(theme::text()));
                if ui.small_button("Đổi trong Cài đặt...").clicked() {
                    open_tools = true;
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if action_button(ui, "Xuất video") {
                    enqueue_clicked = true;
                }
                ui.label(
                    RichText::new("Tác vụ xuất dùng ảnh chụp dự án hiện tại; có thể hủy trong Hàng đợi tác vụ trên thanh tiêu đề.")
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
        });
        if let Some(res) = new_res {
            apply_export_resolution(&mut self.export, &res, p.canvas.width, p.canvas.height);
        }
        if open_tools {
            self.open_settings(Some(SettingsTab::Tools));
        }
        if enqueue_clicked {
            if p.media.is_none() {
                self.toast_err("Hãy nhập media trước khi xuất video.");
            } else {
                let payload = json!({ "options": self.export.clone() });
                self.enqueue_for(p, "export", payload);
            }
        }
        ui.add_space(10.0);

        let export_jobs: Vec<Job> = self
            .jobs
            .iter()
            .filter(|j| j.kind == "export")
            .cloned()
            .collect();
        card(
            ui,
            &format!("Lịch sử xuất video ({})", export_jobs.len()),
            |ui| {
                if export_jobs.is_empty() {
                    ui.label(
                        RichText::new("Chưa có lần xuất video nào.")
                            .size(12.0)
                            .color(theme::muted()),
                    );
                }
                for job in &export_jobs {
                    Frame::new()
                        .fill(theme::panel2())
                        .stroke(Stroke::new(1.0, theme::line()))
                        .corner_radius(6)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(status_label(&job.status))
                                        .color(status_color(&job.status))
                                        .size(12.0),
                                );
                                ui.label(
                                    RichText::new(format!("{:.0}%", job.progress))
                                        .size(12.0)
                                        .color(theme::muted()),
                                );
                                if !job.step.is_empty() {
                                    ui.label(
                                        RichText::new(&job.step).size(12.0).color(theme::muted()),
                                    );
                                }
                            });
                            if !job.error.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&job.error).size(12.0).color(theme::err()),
                                    )
                                    .wrap(),
                                );
                            }
                            if job.status == "completed" {
                                if let Some(path) = job_result_path(job) {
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
                                } else if let Ok(v) = serde_json::from_str::<Value>(&job.result) {
                                    if let Some(p) = v.get("file").and_then(Value::as_str) {
                                        ui.label(
                                            RichText::new(format!("File: {}", p))
                                                .size(12.0)
                                                .color(theme::muted()),
                                        );
                                    }
                                }
                                if let Ok(v) = serde_json::from_str::<Value>(&job.result) {
                                    if let Some(m) = v.get("metrics") {
                                        let enc = m
                                            .get("encoder")
                                            .and_then(Value::as_str)
                                            .unwrap_or("?");
                                        let hw = m
                                            .get("encoderHardware")
                                            .and_then(Value::as_bool)
                                            .unwrap_or(false);
                                        let dec = m
                                            .get("decoder")
                                            .and_then(Value::as_str)
                                            .unwrap_or("?");
                                        let smart = m
                                            .get("smartRender")
                                            .and_then(Value::as_bool)
                                            .unwrap_or(false);
                                        let avg = m
                                            .get("avgFps")
                                            .and_then(Value::as_f64)
                                            .unwrap_or(0.0);
                                        let ms = m
                                            .get("elapsedMs")
                                            .and_then(Value::as_i64)
                                            .unwrap_or(0);
                                        let mut line = format!(
                                            "Engine: {} ({}) · decode {} · {:.1} fps · {:.2}s",
                                            enc,
                                            if hw { "phần cứng" } else { "CPU" },
                                            dec,
                                            avg,
                                            ms as f64 / 1000.0
                                        );
                                        if smart {
                                            line.push_str(" · Smart Render stream-copy");
                                        }
                                        if let Some(res) = m.get("resources") {
                                            if res.get("available").and_then(Value::as_bool)
                                                == Some(true)
                                            {
                                                let mut parts: Vec<String> = Vec::new();
                                                if let Some(v) = res
                                                    .get("cpuPercentPeak")
                                                    .and_then(Value::as_f64)
                                                {
                                                    parts.push(format!("CPU {:.0}%", v));
                                                }
                                                if let Some(v) = res
                                                    .get("ramUsedPeakMb")
                                                    .and_then(Value::as_f64)
                                                {
                                                    parts.push(format!("RAM {:.0}MB", v));
                                                }
                                                if let Some(v) = res
                                                    .get("processRssPeakMb")
                                                    .and_then(Value::as_f64)
                                                {
                                                    parts.push(format!("RSS {:.0}MB", v));
                                                }
                                                if let Some(v) = res
                                                    .get("gpuPercentPeak")
                                                    .and_then(Value::as_f64)
                                                {
                                                    parts.push(format!("GPU {:.0}%", v));
                                                }
                                                if let Some(v) = res
                                                    .get("vramUsedPeakMb")
                                                    .and_then(Value::as_f64)
                                                {
                                                    parts.push(format!("VRAM {:.0}MB", v));
                                                }
                                                if !parts.is_empty() {
                                                    line.push_str(" · ");
                                                    line.push_str(&parts.join(" · "));
                                                }
                                            }
                                        }
                                        if let Some(fb) =
                                            m.get("fallbackReason").and_then(Value::as_str)
                                        {
                                            if !fb.is_empty() {
                                                line.push_str(&format!(" · fallback: {}", fb));
                                            }
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(line)
                                                    .size(12.0)
                                                    .color(theme::muted()),
                                            )
                                            .wrap(),
                                        );
                                    }
                                }
                            }
                        });
                    ui.add_space(4.0);
                }
            },
        );
    }

    // ---------- modal: Cắt video ----------

    pub(super) fn tab_trim(&mut self, ui: &mut Ui, p: &mut Project) {
        let Some(media) = p.media.clone() else {
            card(ui, "Cắt video", |ui| {
                note(
                    ui,
                    "Chưa có media. Hãy nhập video ở tab Nhận dạng trước khi cắt.",
                    theme::warn(),
                    12.5,
                );
            });
            return;
        };
        let dur = media.duration.max(0.0);
        // Giữ khoảng cắt luôn nằm trong thời lượng media.
        if !self.trim.start.is_finite() {
            self.trim.start = 0.0;
        }
        if !self.trim.end.is_finite() || self.trim.end <= 0.0 || self.trim.end > dur + 0.005 {
            self.trim.end = dur;
        }
        self.trim.start = self.trim.start.clamp(0.0, dur);
        self.trim.end = self.trim.end.clamp(0.0, dur);
        if self.trim.mode != "copy" && self.trim.mode != "encode" {
            self.trim.mode = "encode".into();
        }

        let mut queued = false;
        card(ui, "Đoạn cần cắt", |ui| {
            ui.label(RichText::new(&media.name).strong().size(15.0));
            note(
                ui,
                &format!(
                    "{} · {}×{} · {:.2} fps",
                    format_time(dur),
                    media.width as i64,
                    media.height as i64,
                    media.fps
                ),
                theme::muted(),
                12.0,
            );
            ui.add_space(4.0);
            field(ui, "Bắt đầu (giây)", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        DragValue::new(&mut self.trim.start)
                            .range(0.0..=dur)
                            .speed(0.1)
                            .fixed_decimals(2)
                            .suffix(" s"),
                    );
                    ui.label(
                        RichText::new(format_time(self.trim.start))
                            .size(12.0)
                            .color(theme::muted()),
                    );
                    if ui.small_button("Lấy đầu phát").clicked() {
                        self.trim.start = self.playhead.clamp(0.0, dur);
                    }
                });
            });
            field(ui, "Kết thúc (giây)", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        DragValue::new(&mut self.trim.end)
                            .range(0.0..=dur)
                            .speed(0.1)
                            .fixed_decimals(2)
                            .suffix(" s"),
                    );
                    ui.label(
                        RichText::new(format_time(self.trim.end))
                            .size(12.0)
                            .color(theme::muted()),
                    );
                    if ui.small_button("Lấy cuối phát").clicked() {
                        self.trim.end = self.playhead.clamp(0.0, dur);
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Toàn bộ video").clicked() {
                    self.trim.start = 0.0;
                    self.trim.end = dur;
                }
                if ui.small_button("10 giây quanh đầu phát").clicked() {
                    let start = (self.playhead - 5.0).clamp(0.0, (dur - 10.0).max(0.0));
                    self.trim.start = start;
                    self.trim.end = (start + 10.0).min(dur);
                }
                if self.playhead > 0.0 && ui.small_button("Từ đầu phát → hết").clicked() {
                    self.trim.start = self.playhead.clamp(0.0, dur);
                    self.trim.end = dur;
                }
            });
            ui.add_space(4.0);
            // Thanh xem trước vùng cắt trong toàn bộ thời lượng media.
            let bar_w = ui.available_width().max(100.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 30.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, CornerRadius::same(6), theme::panel2());
            painter.rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, theme::line()),
                StrokeKind::Inside,
            );
            let t_to_x = |t: f64| -> f32 {
                let f = if dur > 0.0 { (t / dur).clamp(0.0, 1.0) } else { 0.0 };
                rect.left() + f as f32 * rect.width()
            };
            if dur > 0.0 {
                let x0 = t_to_x(self.trim.start);
                let x1 = t_to_x(self.trim.end);
                if x1 > x0 + 0.5 {
                    let fill = Rect::from_min_max(
                        Pos2::new(x0, rect.top() + 1.0),
                        Pos2::new(x1, rect.bottom() - 1.0),
                    );
                    painter.rect_filled(fill, CornerRadius::same(5), theme::accent_soft());
                    painter.rect_stroke(
                        fill,
                        CornerRadius::same(5),
                        Stroke::new(1.0, theme::accent()),
                        StrokeKind::Inside,
                    );
                }
                for x in [x0, x1] {
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x - 1.0, rect.top()),
                            Pos2::new(x + 1.0, rect.bottom()),
                        ),
                        0,
                        theme::accent(),
                    );
                }
                let px = t_to_x(self.playhead);
                if px >= rect.left() && px <= rect.right() {
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(px - 0.75, rect.top()),
                            Pos2::new(px + 0.75, rect.bottom()),
                        ),
                        0,
                        Color32::from_rgb(248, 113, 121),
                    );
                }
            }
            let len = (self.trim.end - self.trim.start).max(0.0);
            let ok = self.trim.end - self.trim.start >= 0.05;
            note(
                ui,
                &format!(
                    "Đoạn cắt: {} → {} · dài {:.2} giây",
                    format_time(self.trim.start),
                    format_time(self.trim.end),
                    len
                ),
                if ok { theme::text() } else { theme::warn() },
                12.5,
            );
            if !ok {
                note(
                    ui,
                    "Thời điểm kết thúc phải lớn hơn thời điểm bắt đầu ít nhất 0,05 giây.",
                    theme::warn(),
                    12.0,
                );
            }
        });
        ui.add_space(10.0);

        card(ui, "Cách cắt & đầu ra", |ui| {
            ui.radio_value(
                &mut self.trim.mode,
                "encode".to_string(),
                "Chính xác — render lại H.264/AAC (khớp từng khung hình)",
            );
            ui.radio_value(
                &mut self.trim.mode,
                "copy".to_string(),
                "Nhanh — sao chép luồng, không render lại (có thể lệch tới keyframe gần nhất)",
            );
            note(
                ui,
                "Chế độ Nhanh giữ nguyên chất lượng gốc và chạy gần như tức thì; chế độ Chính xác cắt đúng thời điểm nhưng cần render lại.",
                theme::muted(),
                12.0,
            );
            ui.add_space(4.0);
            field(ui, "Tên file đầu ra (không bắt buộc)", |ui| {
                TextEdit::singleline(&mut self.trim.file_name)
                    .hint_text("Để trống để tự đặt tên")
                    .desired_width(ui.available_width().max(120.0))
                    .show_ctx(ui);
            });
            let dir_text = if self.settings.export_dir.is_empty() {
                "(mặc định trong Cài đặt)".to_string()
            } else {
                self.settings.export_dir.clone()
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Thư mục lưu").color(theme::muted()));
                ui.add(
                    egui::Label::new(RichText::new(&dir_text).size(12.0).color(theme::text()))
                        .wrap(),
                );
            });
            ui.add_space(6.0);
            let valid = self.trim.end - self.trim.start >= 0.05;
            if ui
                .add_enabled(
                    valid,
                    egui::Button::new(RichText::new("Cắt video").color(Color32::WHITE))
                        .fill(theme::accent())
                        .corner_radius(6),
                )
                .clicked()
            {
                queued = true;
            }
            note(
                ui,
                "Tác vụ cắt video chạy nền; file kết quả hiện trong Lịch sử cắt video bên dưới và trong Hàng đợi tác vụ.",
                theme::muted(),
                12.0,
            );
        });
        if queued {
            let payload = json!({ "trim": self.trim.clone() });
            self.enqueue_for(p, "trim", payload);
        }
        ui.add_space(10.0);

        let trim_jobs: Vec<Job> = self
            .jobs
            .iter()
            .filter(|j| j.kind == "trim")
            .cloned()
            .collect();
        card(
            ui,
            &format!("Lịch sử cắt video ({})", trim_jobs.len()),
            |ui| {
                if trim_jobs.is_empty() {
                    ui.label(
                        RichText::new("Chưa có lần cắt video nào.")
                            .size(12.0)
                            .color(theme::muted()),
                    );
                }
                for job in &trim_jobs {
                    Frame::new()
                        .fill(theme::panel2())
                        .stroke(Stroke::new(1.0, theme::line()))
                        .corner_radius(6)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(status_label(&job.status))
                                        .color(status_color(&job.status))
                                        .size(12.0),
                                );
                                ui.label(
                                    RichText::new(format!("{:.0}%", job.progress))
                                        .size(12.0)
                                        .color(theme::muted()),
                                );
                                if !job.step.is_empty() {
                                    ui.label(
                                        RichText::new(&job.step)
                                            .size(12.0)
                                            .color(theme::muted()),
                                    );
                                }
                                if (job.status == "queued" || job.status == "processing")
                                    && ui.small_button("Hủy").clicked()
                                {
                                    if let Err(e) = self.db.cancel_job(&job.id) {
                                        self.toast_err(e);
                                    } else {
                                        self.refresh_jobs_for(&p.id);
                                    }
                                }
                            });
                            if !job.error.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&job.error)
                                            .size(12.0)
                                            .color(theme::err()),
                                    )
                                    .wrap(),
                                );
                            }
                            if job.status == "completed" {
                                if let Some(path) = job_result_path(job) {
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
                        });
                    ui.add_space(4.0);
                }
            },
        );
    }

    // ---------- settings window ----------

    pub(super) fn settings_window(&mut self, ctx: &Context) {
        let anim = sh::modal_anim(ctx, egui::Id::new("qcut_settings_anim"), self.show_settings);
        if !self.show_settings && anim <= 0.001 {
            return;
        }
        let screen = ctx.viewport_rect();
        // Popup size follows the logical screen (scales with zoom); constrained to the window.
        let w = (screen.width() * 0.8).clamp(640.0, 960.0);
        let h = (screen.height() * 0.8).clamp(480.0, 760.0);
        let max_size = (screen.size() - vec2(48.0, 48.0)).max(vec2(320.0, 240.0));

        let mut close_clicked = false;
        let mut switch_to: Option<SettingsTab> = None;
        let mut save_clicked = false;
        let esc_pressed = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        });

        // Dim backdrop over the whole window; clicking outside the popup closes it.
        let mut backdrop_clicked = false;
        egui::Area::new(egui::Id::new("qcut_settings_backdrop"))
            .order(egui::Order::Background)
            .fixed_pos(screen.min)
            .interactable(self.show_settings)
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

        let window_resp = egui::Window::new("Cài đặt")
            .id(egui::Id::new("qcut_settings_window"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(true)
            .title_bar(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([w, h])
            .min_size([640.0, 480.0])
            .max_size(max_size)
            .constrain(true)
            .frame(
                Frame::new()
                    .fill(theme::panel())
                    .stroke(Stroke::new(1.0, theme::line()))
                    .corner_radius(egui::CornerRadius::same(12))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 12],
                        blur: 36,
                        spread: 0,
                        color: theme::shadow(),
                    })
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                ui.set_opacity(anim);
                let avail = ui.available_size();
                let avail_w = avail.x.max(1.0);
                let avail_h = avail.y.max(1.0);
                // Exact three-row partition: header + body + footer must fill avail_h.
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                const HEADER_H: f32 = 52.0;
                const FOOTER_H: f32 = 56.0;
                const NAV_W: f32 = 200.0;

                // ---- fixed header: title left, close right, bottom divider ----
                let (header_rect, _) =
                    ui.allocate_exact_size(vec2(avail_w, HEADER_H), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(header_rect.left(), header_rect.bottom() - 1.0),
                        header_rect.right_bottom(),
                    ),
                    0,
                    theme::line(),
                );
                {
                    let inner = header_rect.shrink2(vec2(20.0, 0.0));
                    let mut hui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(inner)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    hui.spacing_mut().item_spacing.x = 10.0;
                    icons::icon(&mut hui, Ic::Settings2, 18.0, theme::accent());
                    hui.label(
                        RichText::new("Cài đặt")
                            .font(theme::font_semibold(17.0))
                            .color(theme::text()),
                    );
                    hui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icons::icon_btn(ui, Ic::X, 16.0, false, true, "Đóng") {
                            close_clicked = true;
                        }
                    });
                }

                // ---- body: left nav (200px) + scrollable content ----
                let body_h = (avail_h - HEADER_H - FOOTER_H).max(0.0);
                let (body_rect, _) =
                    ui.allocate_exact_size(vec2(avail_w, body_h), Sense::hover());
                {
                    let mut body = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(body_rect)
                            .layout(Layout::left_to_right(Align::Min)),
                    );
                    body.spacing_mut().item_spacing = Vec2::ZERO;

                    let nav_w = NAV_W.min((avail_w - 160.0).max(120.0)).min(avail_w);
                    let (nav_rect, _) =
                        body.allocate_exact_size(vec2(nav_w, body_h), Sense::hover());
                    body.painter().rect_filled(nav_rect, 0, theme::panel2());
                    body.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(nav_rect.right() - 1.0, nav_rect.top()),
                            vec2(1.0, nav_rect.height()),
                        ),
                        0,
                        theme::line(),
                    );
                    let nav_inner = Rect::from_min_size(
                        Pos2::new(nav_rect.left() + 12.0, nav_rect.top() + 14.0),
                        vec2(
                            (nav_rect.width() - 24.0).max(20.0),
                            (nav_rect.height() - 28.0).max(20.0),
                        ),
                    );
                    let mut nav = body.new_child(
                        egui::UiBuilder::new()
                            .max_rect(nav_inner)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    nav.spacing_mut().item_spacing = vec2(0.0, 4.0);
                    for (tab, ic, label) in [
                        (SettingsTab::Providers, Ic::Bot, "Nhà cung cấp AI"),
                        (SettingsTab::Account, Ic::BadgeInfo, "Tài khoản & Token"),
                        (SettingsTab::Tools, Ic::Wrench, "Công cụ & thư mục"),
                        (SettingsTab::Models, Ic::Cpu, "Model Whisper"),
                        (SettingsTab::Appearance, Ic::Palette, "Giao diện"),
                    ] {
                        let active = self.settings_tab == tab;
                        if sh::side_nav(&mut nav, ic, label, active, 38.0, 13.0) {
                            switch_to = Some(tab);
                        }
                    }

                    let content_rect = Rect::from_min_size(
                        Pos2::new(nav_rect.right(), body_rect.top()),
                        vec2((body_rect.right() - nav_rect.right()).max(1.0), body_h),
                    );
                    let mut content_u = body.new_child(
                        egui::UiBuilder::new()
                            .max_rect(content_rect)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    ScrollArea::vertical()
                        .id_salt("settings_body_scroll")
                        .auto_shrink([false, false])
                        .show(&mut content_u, |ui| {
                            ui.set_width(ui.available_width());
                            Frame::new()
                                .inner_margin(Margin {
                                    left: 20,
                                    right: 24,
                                    top: 20,
                                    bottom: 24,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                                    ui.spacing_mut().button_padding = vec2(12.0, 6.0);
                                    match self.settings_tab {
                                        SettingsTab::Providers => {
                                            self.settings_providers_ui(ui, ctx)
                                        }
                                        SettingsTab::Account => {
                                            self.settings_account_ui(ui, ctx)
                                        }
                                        SettingsTab::Tools => self.settings_tools_ui(ui),
                                        SettingsTab::Models => {
                                            self.settings_models_ui(ui, ctx)
                                        }
                                        SettingsTab::Appearance => {
                                            self.settings_appearance_ui(ui, ctx)
                                        }
                                    }
                                });
                        });
                }

                // ---- fixed footer: divider + status left + Hủy / Lưu right ----
                let (footer_rect, _) =
                    ui.allocate_exact_size(vec2(avail_w, FOOTER_H), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_min_size(footer_rect.min, vec2(avail_w, 1.0)),
                    0,
                    theme::line(),
                );
                {
                    let inner = Rect::from_min_max(
                        Pos2::new(footer_rect.left() + 20.0, footer_rect.top() + 1.0),
                        Pos2::new(footer_rect.right() - 20.0, footer_rect.bottom()),
                    );
                    let mut fui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(inner)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    fui.spacing_mut().item_spacing.x = 8.0;
                    // Keep the save status readable without ever pushing the buttons out.
                    let msg_w = (fui.available_width() - 180.0 - 12.0).max(0.0);
                    if !self.settings_msg.is_empty() && msg_w >= 40.0 {
                        let col = if self.settings_msg.starts_with("Lỗi") {
                            theme::err()
                        } else {
                            theme::ok()
                        };
                        let font = theme::font_medium(12.0);
                        let shown = elide_for_width(&fui, &self.settings_msg, &font, msg_w);
                        let resp = fui.add(
                            egui::Label::new(RichText::new(shown).font(font).color(col)),
                        );
                        let _ = resp.on_hover_text(&self.settings_msg);
                    }
                    fui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if icons::btn(ui, "Lưu", Btn::Primary) {
                            save_clicked = true;
                        }
                        if icons::btn(ui, "Hủy", Btn::Secondary) {
                            close_clicked = true;
                        }
                    });
                }
            });

        sh::modal_scale_center(
            ctx,
            egui::LayerId::new(egui::Order::Foreground, egui::Id::new("qcut_settings_window")),
            anim,
        );
        let enter_pressed = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        if enter_pressed && !close_clicked {
            save_clicked = true;
        }

        if let Some(tab) = switch_to {
            if self.settings_tab != tab {
                self.settings_tab = tab;
                if tab == SettingsTab::Tools {
                    self.refresh_storage();
                    self.deps = None;
                }
                if tab == SettingsTab::Models {
                    self.model_status = None;
                    self.last_model_poll = Instant::now() - Duration::from_secs(5);
                    self.load_model_status();
                }
                if tab == SettingsTab::Account {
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
                ctx.request_repaint();
            }
        }
        if save_clicked {
            self.save_settings_from_ui();
        }
        let window_closed = window_resp
            .map(|r| r.response.should_close())
            .unwrap_or(false);
        if close_clicked || backdrop_clicked || esc_pressed || window_closed {
            self.show_settings = false;
        }
    }

    fn settings_appearance_ui(&mut self, ui: &mut Ui, ctx: &Context) {
        card(ui, "Giao diện", |ui| {
            settings_note(
                ui,
                "Chọn giao diện sáng hoặc tối. Màu nhấn của ứng dụng là xanh dương.",
            );
            ui.add_space(10.0);
            let gap = 12.0;
            let tw = ((ui.available_width() - gap) / 2.0).max(120.0);
            let mut pick: Option<bool> = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if theme_tile(ui, "Sáng", false, !theme::is_dark(), tw) {
                    pick = Some(false);
                }
                if theme_tile(ui, "Tối", true, theme::is_dark(), tw) {
                    pick = Some(true);
                }
            });
            if let Some(dark) = pick {
                if dark != theme::is_dark() {
                    theme::set_dark(&self.db.root, dark);
                    theme::apply_style(ctx);
                    ctx.request_repaint();
                }
            }
            ui.add_space(12.0);
            settings_note(
                ui,
                "Giao diện được lưu ngay khi chọn và áp dụng cho toàn bộ ứng dụng.",
            );
        });
        ui.add_space(16.0);
        card(ui, "Dữ liệu ứng dụng", |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new("Thư mục dữ liệu")
                        .font(theme::font_medium(12.0))
                        .color(theme::muted()),
                )
                .wrap(),
            );
            ui.add_space(2.0);
            Frame::new()
                .fill(theme::panel2())
                .stroke(Stroke::new(1.0, theme::line()))
                .corner_radius(7)
                .inner_margin(Margin {
                    left: 10,
                    right: 10,
                    top: 8,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            RichText::new(self.db.root.display().to_string())
                                .font(theme::font(12.0))
                                .color(theme::text()),
                        )
                        .wrap(),
                    );
                });
            ui.add_space(8.0);
            settings_note(
                ui,
                "Project, media, model, cài đặt và khóa API được lưu trong thư mục này.",
            );
            ui.add_space(4.0);
            if icons::btn_small(
                ui,
                Some(Ic::FolderOpen),
                "Mở thư mục dữ liệu",
                Btn::Secondary,
            ) {
                let path = self.db.root.display().to_string();
                if let Err(e) = super::open_folder(&path) {
                    self.toast_err(format!("Không mở được thư mục: {}", e));
                }
            }
        });
        ui.add_space(16.0);

        let update_state = self
            .update_state
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        let mut check_update = false;
        let mut open_update_modal = false;
        card(ui, "Cập nhật ứng dụng", |ui| {
            settings_note(
                ui,
                &format!(
                    "Phiên bản hiện tại: v{}. Ứng dụng kiểm tra máy chủ cập nhật khi khởi động và hiển thị thông báo ở giữa màn hình khi có bản mới.",
                    crate::update::APP_VERSION
                ),
            );
            ui.add_space(10.0);
            settings_grid(ui, "settings_update_grid", |ui| {
                settings_label(ui, "URL máy chủ cập nhật");
                TextEdit::singleline(&mut self.settings.update_url)
                    .desired_width(ui.available_width())
                    .hint_text("https://.../api/latest")
                    .show_ctx(ui);
                ui.end_row();

                settings_label(ui, "Tự động kiểm tra khi mở ứng dụng");
                ui.horizontal(|ui| {
                    settings_toggle(ui, &mut self.settings.update_check_on_startup);
                    ui.add(
                        egui::Label::new(
                            RichText::new(if self.settings.update_check_on_startup {
                                "Bật"
                            } else {
                                "Tắt"
                            })
                            .size(12.5)
                            .color(theme::text()),
                        )
                        .wrap(),
                    );
                });
                ui.end_row();
            });
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!update_state.busy(), |ui| {
                    if icons::btn_small(
                        ui,
                        Some(Ic::RefreshCw),
                        "Kiểm tra cập nhật",
                        Btn::Soft,
                    ) {
                        check_update = true;
                    }
                });
                if update_state.available().is_some() && !update_state.busy() {
                    if icons::btn_small(ui, Some(Ic::Download), "Xem bản cập nhật", Btn::Primary)
                    {
                        open_update_modal = true;
                    }
                }
                if let Some(path) = update_state.downloaded_path.as_ref() {
                    if icons::btn_small(ui, Some(Ic::FolderOpen), "Mở thư mục tải", Btn::Secondary)
                    {
                        if let Err(e) = crate::update::reveal_downloaded(path) {
                            self.toast_err(e);
                        }
                    }
                }
            });
            if !update_state.message.is_empty() {
                ui.add_space(6.0);
                let (text, color) = match update_state.phase {
                    crate::update::UpdatePhase::Error
                    | crate::update::UpdatePhase::DownloadError
                    | crate::update::UpdatePhase::LaunchError => (
                        update_state
                            .error
                            .clone()
                            .unwrap_or_else(|| update_state.message.clone()),
                        theme::err(),
                    ),
                    crate::update::UpdatePhase::UpToDate
                    | crate::update::UpdatePhase::Downloaded
                    | crate::update::UpdatePhase::Launched => {
                        (update_state.message.clone(), theme::ok())
                    }
                    crate::update::UpdatePhase::Available
                    | crate::update::UpdatePhase::Downloading => {
                        (update_state.message.clone(), theme::accent())
                    }
                    _ => (update_state.message.clone(), theme::muted()),
                };
                note(ui, &text, color, 12.0);
            }
        });
        if check_update {
            self.start_update_check(ctx);
        }
        if open_update_modal {
            if let Ok(mut s) = self.update_state.lock() {
                s.show_modal = true;
            }
            ctx.request_repaint();
        }
    }

    // ---------- update notification modal ----------

    pub(super) fn update_modal(&mut self, ctx: &Context) {
        use crate::update::{self, UpdatePhase};

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum UpdateAction {
            None,
            Close,
            OpenDownloadPage,
            StartUpdate,
        }

        let snapshot = self
            .update_state
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        if !snapshot.show_modal {
            return;
        }
        if !matches!(
            snapshot.phase,
            UpdatePhase::Available
                | UpdatePhase::Downloading
                | UpdatePhase::Downloaded
                | UpdatePhase::DownloadError
                | UpdatePhase::Launched
                | UpdatePhase::LaunchError
        ) {
            return;
        }
        let Some(info) = snapshot.info.clone() else {
            return;
        };
        let mut action = UpdateAction::None;

        let (open, _) = sh::modal_shell(
            ctx,
            "qcut_update_modal",
            "Cập nhật mới",
            Ic::Download,
            580.0,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    Frame::new()
                        .fill(theme::panel2())
                        .stroke(Stroke::new(1.0, theme::line()))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    RichText::new("Phiên bản hiện tại")
                                        .size(10.5)
                                        .color(theme::muted()),
                                );
                                ui.label(
                                    RichText::new(format!("v{}", update::APP_VERSION))
                                        .font(theme::font_semibold(14.0))
                                        .color(theme::text()),
                                );
                            });
                        });
                    Frame::new()
                        .fill(theme::accent_soft())
                        .stroke(Stroke::new(1.0, theme::accent_line()))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    RichText::new("Phiên bản mới")
                                        .size(10.5)
                                        .color(theme::muted()),
                                );
                                ui.label(
                                    RichText::new(format!("v{}", info.version.trim()))
                                        .font(theme::font_semibold(14.0))
                                        .color(theme::accent()),
                                );
                            });
                        });
                    if info.mandatory {
                        Frame::new()
                            .fill(theme::panel2())
                            .stroke(Stroke::new(1.0, theme::warn()))
                            .corner_radius(10)
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Bắt buộc")
                                        .font(theme::font_semibold(12.0))
                                        .color(theme::warn()),
                                );
                            });
                    }
                });
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!(
                        "QCut Studio v{} đã sẵn sàng. Tải xuống và cập nhật để dùng các tính năng mới nhất.",
                        info.version.trim()
                    ))
                    .font(theme::font_semibold(14.0))
                    .color(theme::text()),
                );
                if !info.published_at.trim().is_empty() {
                    ui.label(
                        RichText::new(format!("Phát hành: {}", info.published_at.trim()))
                            .size(11.5)
                            .color(theme::muted()),
                    );
                }
                ui.add_space(10.0);
                ScrollArea::vertical()
                    .id_salt("update_notes_scroll")
                    .max_height(230.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::new()
                            .fill(theme::panel2())
                            .stroke(Stroke::new(1.0, theme::line()))
                            .corner_radius(10)
                            .inner_margin(12)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("Có gì mới")
                                        .font(theme::font_semibold(12.5))
                                        .color(theme::text()),
                                );
                                ui.add_space(4.0);
                                let notes = if info.notes.trim().is_empty() {
                                    "Không có mô tả thay đổi."
                                } else {
                                    info.notes.trim()
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(notes)
                                            .font(theme::font(12.5))
                                            .color(theme::text()),
                                    )
                                    .wrap(),
                                );
                            });
                    });
                ui.add_space(10.0);
                if !info.file_name.trim().is_empty() {
                    note(
                        ui,
                        &format!("Tệp cập nhật: {}", info.file_name.trim()),
                        theme::muted(),
                        11.5,
                    );
                }

                match snapshot.phase {
                    UpdatePhase::Downloading => {
                        ui.add_space(10.0);
                        let total = snapshot.total.filter(|t| *t > 0);
                        let frac = total
                            .map(|t| (snapshot.received as f32 / t as f32).clamp(0.0, 1.0))
                            .unwrap_or(0.0);
                        progress_bar(ui, frac, theme::accent());
                        let received_mb = snapshot.received as f64 / (1024.0 * 1024.0);
                        let detail = match total {
                            Some(t) => format!(
                                "Đang tải... {:.0}% · {:.1} / {:.1} MB",
                                frac * 100.0,
                                received_mb,
                                t as f64 / (1024.0 * 1024.0)
                            ),
                            None => format!("Đang tải... {:.1} MB", received_mb),
                        };
                        note(ui, &detail, theme::muted(), 11.5);
                    }
                    UpdatePhase::Downloaded => {
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            icons::icon(ui, Ic::CircleCheck, 15.0, theme::ok());
                            ui.label(
                                RichText::new(
                                    "Đã tải xong bản cập nhật. Bấm “Cập nhật ngay” để mở bộ cài đặt.",
                                )
                                .size(12.5)
                                .color(theme::ok()),
                            );
                        });
                    }
                    UpdatePhase::Launched => {
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            icons::icon(ui, Ic::CircleCheck, 15.0, theme::ok());
                            ui.label(
                                RichText::new(
                                    "Đã mở bộ cài đặt. Hãy làm theo hướng dẫn để hoàn tất cập nhật rồi mở lại ứng dụng.",
                                )
                                .size(12.5)
                                .color(theme::ok()),
                            );
                        });
                    }
                    UpdatePhase::DownloadError | UpdatePhase::LaunchError => {
                        ui.add_space(10.0);
                        let err = snapshot
                            .error
                            .clone()
                            .unwrap_or_else(|| snapshot.message.clone());
                        ui.horizontal_wrapped(|ui| {
                            icons::icon(ui, Ic::BadgeInfo, 15.0, theme::err());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(err)
                                        .font(theme::font(12.0))
                                        .color(theme::err()),
                                )
                                .wrap(),
                            );
                        });
                    }
                    _ => {}
                }

                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let busy = snapshot.phase == UpdatePhase::Downloading;
                    let close_label = if snapshot.phase == UpdatePhase::Launched {
                        "Đóng"
                    } else {
                        "Để sau"
                    };
                    if icons::btn(ui, close_label, Btn::Secondary) {
                        action = UpdateAction::Close;
                    }
                    ui.add_enabled_ui(!busy, |ui| {
                        let update_label = match snapshot.phase {
                            UpdatePhase::Downloaded => "Cập nhật ngay",
                            UpdatePhase::DownloadError | UpdatePhase::LaunchError => "Thử lại",
                            UpdatePhase::Launched => "Mở lại bộ cài",
                            _ => "Cập nhật",
                        };
                        if icons::btn_icon(ui, Ic::RefreshCw, update_label, Btn::Primary) {
                            action = UpdateAction::StartUpdate;
                        }
                    });
                    ui.add_enabled_ui(!busy && !info.download_url.trim().is_empty(), |ui| {
                        if icons::btn_icon(ui, Ic::Download, "Tải xuống", Btn::Soft) {
                            action = UpdateAction::OpenDownloadPage;
                        }
                    });
                });
            },
        );
        if !open && action == UpdateAction::None {
            action = UpdateAction::Close;
        }

        match action {
            UpdateAction::None => {}
            UpdateAction::Close => {
                if let Ok(mut s) = self.update_state.lock() {
                    s.show_modal = false;
                }
            }
            UpdateAction::OpenDownloadPage => {
                if let Err(e) = update::open_url(&info.download_url) {
                    self.toast_err(e);
                }
            }
            UpdateAction::StartUpdate => {
                match snapshot.phase {
                    UpdatePhase::Downloaded | UpdatePhase::LaunchError => {
                        if let Some(path) = snapshot.downloaded_path.clone() {
                            if path.is_file() {
                                match update::launch_update(&path) {
                                    Ok(installer_launched) => {
                                        if let Ok(mut s) = self.update_state.lock() {
                                            s.phase = UpdatePhase::Launched;
                                            s.error = None;
                                            s.message = if installer_launched {
                                                "Đã mở bộ cài đặt. Ứng dụng sẽ tự đóng để hoàn tất cập nhật."
                                                    .into()
                                            } else {
                                                "Đã mở thư mục chứa bản cập nhật. Hãy giải nén và thay bản cũ."
                                                    .into()
                                            };
                                        }
                                        if installer_launched {
                                            // Installer is running: quit immediately so it can
                                            // replace/upgrade the app without file locks.
                                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                        }
                                    }
                                    Err(e) => {
                                        if let Ok(mut s) = self.update_state.lock() {
                                            s.phase = UpdatePhase::LaunchError;
                                            s.error = Some(e.clone());
                                            s.message = e;
                                        }
                                    }
                                }
                            } else if let Some(info) = snapshot.info.clone() {
                                update::spawn_download(
                                    info,
                                    self.update_state.clone(),
                                    Some(ctx.clone()),
                                );
                            }
                        } else if let Some(info) = snapshot.info.clone() {
                            update::spawn_download(
                                info,
                                self.update_state.clone(),
                                Some(ctx.clone()),
                            );
                        }
                    }
                    UpdatePhase::Launched => {
                        if let Some(path) = snapshot.downloaded_path.clone() {
                            match update::launch_update(&path) {
                                Ok(true) => {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                                Ok(false) => {}
                                Err(e) => self.toast_err(e),
                            }
                        }
                    }
                    _ => {
                        if let Some(info) = snapshot.info.clone() {
                            if info.download_url.trim().is_empty() {
                                self.toast_err("Bản cập nhật chưa có liên kết tải xuống");
                            } else {
                                update::spawn_download(
                                    info,
                                    self.update_state.clone(),
                                    Some(ctx.clone()),
                                );
                            }
                        }
                    }
                }
            }
        }
        ctx.request_repaint();
    }

    pub(super) fn save_settings_from_ui(&mut self) {
        let mut s = self.settings.clone();
        s.api_key = Some(self.api_key_input.clone());
        for c in s.providers.iter_mut() {
            if c.api_key.as_deref() == Some("") {
                c.api_key = None;
            }
            c.has_api_key = c.api_key.as_deref().map(|k| !k.is_empty()).unwrap_or(false);
        }
        match self.db.save_settings(s) {
            Ok(_) => {
                if let Ok(full) = self.db.get_settings(true) {
                    self.settings = full;
                    self.api_key_input = self.settings.api_key.clone().unwrap_or_default();
                }
                self.settings_msg = "Đã lưu cài đặt.".into();
                self.deps = None;
                let ff = resolve_tools(self.settings.clone(), &self.db.root).ffmpeg;
                self.video.set_ffmpeg(ff.clone());
                self.audio.set_ffmpeg(ff);
                self.refresh_voices();
                self.toast("Đã lưu cài đặt");
            }
            Err(e) => {
                self.settings_msg = format!("Lỗi: {}", e);
                self.toast_err(e);
            }
        }
    }

    fn settings_providers_ui(&mut self, ui: &mut Ui, ctx: &Context) {
        let preset = PROVIDER_PRESETS
            .iter()
            .find(|(id, ..)| *id == self.settings.provider.as_str())
            .copied();
        let can_apply = preset
            .map(|(_, url, model)| self.settings.base_url != url || self.settings.model != model)
            .unwrap_or(false);
        card(ui, "Provider mặc định", |ui| {
            settings_note(
                ui,
                "Dùng khi danh sách provider bên dưới không có provider nào được bật.",
            );
            ui.add_space(10.0);
            settings_grid(ui, "settings_provider_default_grid", |ui| {
                settings_label(ui, "Provider");
                {
                    let spacing = ui.spacing().item_spacing.x.max(8.0);
                    let avail = ui.available_width();
                    let btn_text = "Áp dụng URL/Model";
                    let btn_font = theme::font(13.0);
                    let btn_w = ui
                        .painter()
                        .layout_no_wrap(btn_text.to_owned(), btn_font, theme::text())
                        .size()
                        .x
                        + 2.0 * ui.spacing().button_padding.x
                        + 8.0;
                    let min_combo = 140.0_f32;
                    // Keep combo + button on one non-wrapping row so the button
                    // never wraps and overlaps the next form row; stack them
                    // with explicit spacing when the column is too narrow.
                    let stack = avail < btn_w + spacing + min_combo;
                    let combo_w = if stack {
                        avail
                    } else {
                        (avail - btn_w - spacing - 4.0).max(min_combo)
                    };
                    let mut apply_clicked = false;
                    if stack {
                        settings_combo(
                            ui,
                            "set_provider",
                            &mut self.settings.provider,
                            &SETTINGS_PROVIDER_OPTIONS,
                            combo_w,
                        );
                        ui.add_space(8.0);
                        apply_clicked = ui
                            .add_enabled(can_apply, egui::Button::new(btn_text))
                            .clicked();
                    } else {
                        ui.horizontal(|ui| {
                            settings_combo(
                                ui,
                                "set_provider",
                                &mut self.settings.provider,
                                &SETTINGS_PROVIDER_OPTIONS,
                                combo_w,
                            );
                            ui.add_space(4.0);
                            apply_clicked = ui
                                .add_enabled(can_apply, egui::Button::new(btn_text))
                                .clicked();
                        });
                    }
                    if apply_clicked {
                        if let Some((_, url, model)) = preset {
                            self.settings.base_url = url.to_string();
                            self.settings.model = model.to_string();
                        }
                    }
                }
                ui.end_row();

                settings_label(ui, "Base URL");
                TextEdit::singleline(&mut self.settings.base_url)
                    .desired_width(f32::INFINITY)
                    .show_ctx(ui);
                ui.end_row();

                settings_label(ui, "API key");
                ui.vertical(|ui| {
                    TextEdit::singleline(&mut self.api_key_input)
                        .password(true)
                        .desired_width(f32::INFINITY)
                        .hint_text("Bỏ trống nếu không dùng (ví dụ Ollama local)")
                        .show_ctx_secret(ui);
                    settings_note(
                        ui,
                        &format!(
                            "API key mặc định: {}",
                            if self.api_key_input.is_empty() {
                                "chưa có (sẽ xóa khi lưu)"
                            } else {
                                "đã nhập — được mã hóa khi lưu"
                            }
                        ),
                    );
                });
                ui.end_row();

                settings_label(ui, "Model");
                TextEdit::singleline(&mut self.settings.model)
                    .desired_width(f32::INFINITY)
                    .show_ctx(ui);
                ui.end_row();

                settings_label(ui, "Thông tin model");
                ui.vertical(|ui| {
                    if icons::btn_small(
                        ui,
                        Some(Ic::Search),
                        "Kiểm tra model & tự điền",
                        Btn::Secondary,
                    ) {
                        self.start_model_probe(ctx);
                    }
                    settings_note(
                        ui,
                        if self.probe_info.is_empty() {
                            "Tự động kiểm tra /models (hoặc thông tin model có sẵn) để điền giới hạn ngữ cảnh vào/ra và bật/tắt mức suy luận."
                        } else {
                            &self.probe_info
                        },
                    );
                });
                ui.end_row();

                });
        });
        ui.add_space(16.0);

        card(ui, "Ngữ cảnh dịch AI", |ui| {
            settings_note(
                ui,
                "QCut Studio gửi toàn bộ file SRT + prompt dịch trong một lượt để AI đọc và dịch toàn bộ. Giới hạn ngữ cảnh chỉ dùng khi cần nén ghi chú/bộ nhớ ngữ cảnh; nếu provider báo quá tải, ứng dụng mới tự chia nhỏ để hoàn tất.",
            );
            ui.add_space(10.0);
            settings_grid(ui, "settings_translation_context_grid", |ui| {
                settings_label(ui, "Ngữ cảnh đầu vào (token)");
                ui.vertical(|ui| {
                    ui.add_sized(
                        [140.0, 28.0],
                        DragValue::new(&mut self.settings.translation_input_tokens)
                            .range(TRANSLATION_INPUT_MIN..=TRANSLATION_INPUT_MAX)
                            .speed(256.0)
                            .fixed_decimals(0),
                    );
                    settings_note(
                        ui,
                        "Tổng prompt + ghi chú + ngữ cảnh + phụ đề gửi cho AI mỗi lượt.",
                    );
                });
                ui.end_row();

                settings_label(ui, "Ngữ cảnh đầu ra (token)");
                ui.vertical(|ui| {
                    ui.add_sized(
                        [140.0, 28.0],
                        DragValue::new(&mut self.settings.translation_output_tokens)
                            .range(TRANSLATION_OUTPUT_MIN..=TRANSLATION_OUTPUT_MAX)
                            .speed(128.0)
                            .fixed_decimals(0),
                    );
                    settings_note(
                        ui,
                        "Độ dài phản hồi tối đa (max output tokens) của mỗi lượt dịch.",
                    );
                });
                ui.end_row();

                settings_label(ui, "Tự động nén ngữ cảnh");
                ui.horizontal(|ui| {
                    settings_toggle(ui, &mut self.settings.translation_auto_compress);
                    ui.add(
                        egui::Label::new(
                            RichText::new(if self.settings.translation_auto_compress {
                                "Bật — tóm tắt ngữ cảnh cũ bằng AI khi gần đầy"
                            } else {
                                "Tắt — chỉ cắt bớt ngữ cảnh cũ khi đầy"
                            })
                            .size(12.5)
                            .color(theme::text()),
                        )
                        .wrap(),
                    );
                });
                ui.end_row();
            });
        });
        ui.add_space(16.0);

        Frame::new()
            .fill(theme::panel())
            .stroke(Stroke::new(1.0, theme::line()))
            .corner_radius(8)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Reasoning levels")
                            .strong()
                            .size(15.0)
                            .color(theme::text()),
                    );
                    let help = ui.add(
                        egui::Label::new(
                            RichText::new("?")
                                .strong()
                                .size(11.5)
                                .color(theme::muted()),
                        )
                        .sense(Sense::hover()),
                    );
                    let _ = help.on_hover_text(
                        "Bật để chọn mức suy nghĩ trong tab Dịch. Mỗi mức gồm Level hiển thị và API value gửi cho provider (ví dụ low/medium/high hoặc số token suy nghĩ tùy provider).",
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        settings_toggle(ui, &mut self.settings.reasoning_levels_enabled);
                    });
                });
                ui.add_space(2.0);
                settings_note(
                    ui,
                    "Bật để chọn mức suy nghĩ trong tab Dịch. Giá trị API được gửi theo từng provider: OpenAI/Ollama dùng reasoning/think, Anthropic dùng thinking budget, Gemini dùng thinkingConfig.",
                );
                ui.add_space(10.0);
                let mut remove_level: Option<usize> = None;
                let mut add_level = false;
                {
                    let levels = &mut self.settings.reasoning_levels;
                    for i in 0..levels.len() {
                        ui.push_id(("reasoning_level_row", i), |ui| {
                            ui.horizontal(|ui| {
                                let spacing = ui.spacing().item_spacing.x.max(8.0);
                                let avail = ui.available_width();
                                let trash_w = 30.0_f32;
                                let level_w = (avail * 0.32).clamp(96.0, 180.0);
                                let api_w =
                                    (avail - level_w - trash_w - spacing * 2.0).max(80.0);
                                let row = &mut levels[i];
                                settings_combo(
                                    ui,
                                    "reasoning_level_pick",
                                    &mut row.level,
                                    &REASONING_LEVEL_OPTIONS,
                                    level_w,
                                );
                                TextEdit::singleline(&mut row.api_value)
                                    .desired_width(api_w)
                                    .hint_text("API value")
                                    .show_ctx(ui);
                                if icons::icon_btn(
                                    ui,
                                    Ic::Trash,
                                    14.0,
                                    false,
                                    true,
                                    "Xóa mức",
                                ) {
                                    remove_level = Some(i);
                                }
                            });
                        });
                        ui.add_space(4.0);
                    }
                    if ui.small_button("+ Add level").clicked() {
                        add_level = true;
                    }
                    if add_level {
                        let mut chosen = "low";
                        for (v, _) in REASONING_LEVEL_OPTIONS {
                            if !levels.iter().any(|r| r.level == v) {
                                chosen = v;
                                break;
                            }
                        }
                        levels.push(ReasoningLevel {
                            level: chosen.to_string(),
                            api_value: chosen.to_string(),
                        });
                    }
                    if let Some(i) = remove_level {
                        if i < levels.len() {
                            levels.remove(i);
                        }
                    }
                }
            });
        ui.add_space(16.0);

        let mut add_provider = false;
        let mut remove_idx: Option<usize> = None;
        let mut test_req: Option<ProviderConfig> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Danh sách provider").strong().size(14.0));
            if ui.small_button("+ Thêm provider").clicked() {
                add_provider = true;
            }
        });
        ui.add_space(8.0);
        let tests = self
            .provider_tests
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default();
        let n = self.settings.providers.len();
        for i in 0..n {
            let pid = self.settings.providers[i].id.clone();
            let test_text = tests.get(&pid).cloned().unwrap_or_default();
            let mut test_clicked = false;
            let mut del_clicked = false;
            let title = {
                let c = &self.settings.providers[i];
                format!(
                    "Provider #{} · {}",
                    i + 1,
                    if c.name.is_empty() {
                        "(chưa đặt tên)"
                    } else {
                        c.name.as_str()
                    }
                )
            };
            ui.push_id(&pid, |ui| {
                let cfg = &mut self.settings.providers[i];
                card(ui, &title, |ui| {
                    ui.checkbox(&mut cfg.enabled, "Bật");
                    ui.add_space(6.0);
                    settings_grid(ui, "settings_provider_cfg_grid", |ui| {
                        settings_label(ui, "Tên");
                        TextEdit::singleline(&mut cfg.name)
                            .desired_width(f32::INFINITY)
                            .show_ctx(ui);
                        ui.end_row();

                        settings_label(ui, "Loại");
                        let w = ui.available_width();
                        settings_combo(
                            ui,
                            "prov_kind",
                            &mut cfg.provider,
                            &SETTINGS_PROVIDER_OPTIONS,
                            w,
                        );
                        ui.end_row();

                        settings_label(ui, "Base URL");
                        TextEdit::singleline(&mut cfg.base_url)
                            .desired_width(f32::INFINITY)
                            .show_ctx(ui);
                        ui.end_row();

                        settings_label(ui, "Model");
                        TextEdit::singleline(&mut cfg.model)
                            .desired_width(f32::INFINITY)
                            .show_ctx(ui);
                        ui.end_row();

                        settings_label(ui, "API key");
                        let w = ui.available_width();
                        opt_secret(ui, &mut cfg.api_key, w);
                        ui.end_row();
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if soft_button(ui, "Kiểm tra kết nối") {
                            test_clicked = true;
                        }
                        if ui.small_button("Xóa provider").clicked() {
                            del_clicked = true;
                        }
                    });
                    if !test_text.is_empty() {
                        let color = if test_text.starts_with("OK") {
                            theme::ok()
                        } else if test_text.starts_with("Đang") {
                            theme::warn()
                        } else {
                            theme::err()
                        };
                        ui.add_space(4.0);
                        note(ui, &test_text, color, 12.0);
                    }
                });
            });
            if test_clicked {
                test_req = Some(self.settings.providers[i].clone());
            }
            if del_clicked {
                remove_idx = Some(i);
            }
            ui.add_space(12.0);
        }
        if add_provider {
            let mut cfg = ProviderConfig::default();
            cfg.id = new_id();
            cfg.name = format!("API {}", self.settings.providers.len() + 1);
            cfg.provider = "openai".into();
            cfg.base_url = "https://api.openai.com/v1".into();
            cfg.model = "gpt-4o-mini".into();
            cfg.enabled = true;
            self.settings.providers.push(cfg);
        }
        if let Some(i) = remove_idx {
            if i < self.settings.providers.len() {
                self.settings.providers.remove(i);
            }
        }
        if let Some(cfg) = test_req {
            let id = cfg.id.clone();
            if let Ok(mut m) = self.provider_tests.lock() {
                m.insert(id.clone(), "Đang kiểm tra...".into());
            }
            let map = self.provider_tests.clone();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let v = translation::test_provider(&cfg);
                let text = if v.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                    format!(
                        "OK · {} ms · {}",
                        v.get("ms").and_then(Value::as_u64).unwrap_or(0),
                        v.get("sample").and_then(Value::as_str).unwrap_or("")
                    )
                } else {
                    format!(
                        "Lỗi: {}",
                        v.get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("không rõ")
                    )
                };
                if let Ok(mut m) = map.lock() {
                    m.insert(id, text);
                }
                repaint.request_repaint();
            });
        }
        self.maybe_probe_model(ctx);
    }

    fn start_model_probe(&mut self, ctx: &Context) {
        let provider = self.settings.provider.clone();
        let base = self.settings.base_url.trim().to_string();
        let key = self.api_key_input.trim().to_string();
        let model = self.settings.model.trim().to_string();
        if base.is_empty() || model.is_empty() {
            self.probe_info = "Cần nhập Base URL và Model để kiểm tra.".into();
            return;
        }
        self.probe_sig = format!("{}|{}|{}|{}", provider, base, key, model);
        self.probe_pending_sig = self.probe_sig.clone();
        self.probe_started = None;
        self.probe_info = "Đang kiểm tra thông tin model...".into();
        let shared = self.probe_result.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let result = translation::inspect_model(&provider, &base, &key, &model);
            if let Ok(mut slot) = shared.lock() {
                *slot = Some(result);
            }
            repaint.request_repaint();
        });
    }

    fn maybe_probe_model(&mut self, ctx: &Context) {
        let incoming = self
            .probe_result
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some(result) = incoming {
            match result {
                Ok(info) => {
                    let mut parts: Vec<String> = Vec::new();
                    let ctx_in = info
                        .get("context_input")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0);
                    let ctx_out = info
                        .get("context_output")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0);
                    if ctx_in > 0.0 {
                        let keep_default = (self.settings.translation_input_tokens - 500_000.0)
                            .abs()
                            < 0.5;
                        if !keep_default {
                            self.settings.translation_input_tokens = ctx_in.clamp(
                                TRANSLATION_INPUT_MIN,
                                TRANSLATION_INPUT_MAX,
                            );
                        }
                        parts.push(format!(
                            "ngữ cảnh vào {:.0} token",
                            self.settings.translation_input_tokens
                        ));
                    }
                    if ctx_out > 0.0 {
                        let keep_default = (self.settings.translation_output_tokens - 128_000.0)
                            .abs()
                            < 0.5;
                        if !keep_default {
                            self.settings.translation_output_tokens = ctx_out.clamp(
                                TRANSLATION_OUTPUT_MIN,
                                TRANSLATION_OUTPUT_MAX,
                            );
                        }
                        parts.push(format!(
                            "ngữ cảnh ra {:.0} token",
                            self.settings.translation_output_tokens
                        ));
                    }
                    if let Some(reason) = info
                        .get("supports_reasoning")
                        .and_then(Value::as_bool)
                    {
                        self.settings.reasoning_levels_enabled = reason;
                        parts.push(format!(
                            "mức suy luận {}",
                            if reason { "bật" } else { "tắt" }
                        ));
                    }
                    let model = info
                        .get("model")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let source = info
                        .get("source")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let api_err = info
                        .get("api_error")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if parts.is_empty() {
                        self.probe_info = format!(
                            "Đã nhận diện model {} nhưng không có thông số tự điền.{}",
                            model,
                            if api_err.is_empty() {
                                String::new()
                            } else {
                                format!(" (Lưu ý API: {})", api_err)
                            }
                        );
                    } else {
                        self.probe_info = format!(
                            "Đã tự điền cho {}: {} (nguồn: {}). Bấm Lưu để áp dụng.{}",
                            model,
                            parts.join(" · "),
                            source,
                            if api_err.is_empty() {
                                String::new()
                            } else {
                                format!(" (Lưu ý API: {})", api_err)
                            }
                        );
                    }
                }
                Err(e) => self.probe_info = format!("Không kiểm tra được model: {}", e),
            }
        }

        let sig = format!(
            "{}|{}|{}|{}",
            self.settings.provider,
            self.settings.base_url.trim(),
            self.api_key_input.trim(),
            self.settings.model.trim()
        );
        if self.settings.base_url.trim().is_empty() || self.settings.model.trim().is_empty() {
            self.probe_pending_sig.clear();
            self.probe_started = None;
            return;
        }
        if sig != self.probe_sig && sig != self.probe_pending_sig {
            self.probe_pending_sig = sig;
            self.probe_started = Some(Instant::now());
        }
        if self.probe_pending_sig == self.probe_sig || self.probe_pending_sig.is_empty() {
            return;
        }
        if let Some(started) = self.probe_started {
            if started.elapsed() >= Duration::from_millis(700) {
                self.start_model_probe(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
        }
    }

    pub(crate) fn settings_account_ui(&mut self, ui: &mut Ui, ctx: &Context) {
        let base = crate::account::api_base(&self.settings.update_url);
        let acc = self
            .account
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        if acc.busy {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let token = crate::account::token();

        if acc.logged_in {
            card(ui, "Tài khoản QCut AI", |ui| {
                ui.label(
                    RichText::new(if acc.name.trim().is_empty() {
                        acc.email.clone()
                    } else {
                        format!("{} ({})", acc.name, acc.email)
                    })
                    .strong()
                    .size(15.0)
                    .color(theme::text()),
                );
                ui.add_space(4.0);
                let used = acc.usage_percent.clamp(0.0, 100.0);
                settings_note(
                    ui,
                    &format!(
                        "Số dư: {:.0}đ · Đã dùng: {:.1}% hạn mức · Chi phí luỹ kế: {:.2}đ",
                        acc.tokens, used, acc.tokens_spent
                    ),
                );
                ui.add_space(4.0);
                progress_bar(ui, (used / 100.0) as f32, theme::accent());
                ui.add_space(6.0);
                settings_note(
                    ui,
                    &format!(
                        "Token AI đã dùng: {} vào / {} ra · Bảng giá: {:.0}đ/1M vào · {:.0}đ/1M ra · Tặng đăng ký: {:.0}đ",
                        acc.total_input_tokens.round() as i64,
                        acc.total_output_tokens.round() as i64,
                        acc.pricing_input,
                        acc.pricing_output,
                        acc.free_tokens
                    ),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if icons::btn_small(ui, Some(Ic::RefreshCw), "Làm mới", Btn::Secondary) {
                        if let Some(t) = token.clone() {
                            crate::account::refresh(
                                self.account.clone(),
                                base.clone(),
                                t,
                                Some(ctx.clone()),
                            );
                        }
                    }
                    if icons::btn_small(ui, Some(Ic::X), "Đăng xuất", Btn::Secondary) {
                        if let Some(t) = token.clone() {
                            crate::account::logout_async(
                                self.account.clone(),
                                base.clone(),
                                self.db.root.clone(),
                                t,
                                Some(ctx.clone()),
                            );
                        }
                        if let Ok(mut s) = self.account.lock() {
                            s.logged_in = false;
                            s.email.clear();
                            s.name.clear();
                            s.tokens = 0.0;
                            s.usage_percent = 0.0;
                            s.busy = false;
                        }
                        self.show_settings = false;
                        self.show_login_modal = false;
                        self.auth_register = false;
                        self.acc_password.clear();
                    }
                });
            });
            ui.add_space(12.0);
        } else {
            card(ui, "Đăng nhập / Đăng ký QCut AI", |ui| {
                settings_note(
                    ui,
                    &format!(
                        "Máy chủ QCut AI: {}. Đăng ký để nhận {:.0}đ vào số dư và dùng model AI nền tảng (trừ theo bảng giá /1M token).",
                        base, acc.free_tokens
                    ),
                );
                ui.add_space(8.0);
                if icons::btn_full(
                    ui,
                    Some(Ic::LockKeyhole),
                    "Đăng nhập / Đăng ký QCut AI",
                    Btn::Primary,
                    36.0,
                ) {
                    self.show_login_modal = true;
                    let api_base = crate::account::api_base(&self.settings.update_url);
                    crate::account::load_packages(self.account.clone(), api_base, Some(ctx.clone()));
                }
            });
            ui.add_space(12.0);
            if !acc.message.is_empty() {
                note(ui, &acc.message, theme::ok(), 12.5);
            }
            if !acc.error.is_empty() {
                note(ui, &acc.error, theme::err(), 12.5);
            }
            return;
        }

        // ---- Token packages + payment ----
        let package_opts: Vec<(String, String)> = acc
            .packages
            .iter()
            .filter_map(|p| {
                let id = p.get("id").and_then(Value::as_str)?.to_string();
                let name = p.get("name").and_then(Value::as_str).unwrap_or(&id);
                let tokens = p.get("tokens").and_then(Value::as_f64).unwrap_or(0.0);
                let bonus = p.get("bonusTokens").and_then(Value::as_f64).unwrap_or(0.0);
                let price = p.get("priceVnd").and_then(Value::as_f64).unwrap_or(0.0);
                let total = tokens + bonus;
                let label = if bonus > 0.0 {
                    format!(
                        "{} — nạp {:.0}đ → nhận {:.0}đ",
                        name, price, total
                    )
                } else {
                    format!("{} — nạp {:.0}đ → nhận {:.0}đ", name, price, total)
                };
                Some((id, label))
            })
            .collect();
        if !package_opts.iter().any(|(id, _)| id == &self.acc_package_id) {
            self.acc_package_id = package_opts
                .first()
                .map(|(id, _)| id.clone())
                .unwrap_or_default();
        }
        let provider_opts: Vec<(String, String)> = acc
            .providers
            .iter()
            .filter(|p| p.get("enabled").and_then(Value::as_bool).unwrap_or(false))
            .filter_map(|p| {
                let id = p.get("id").and_then(Value::as_str)?.to_string();
                let label = p
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_string();
                Some((id, label))
            })
            .collect();
        if !provider_opts.iter().any(|(id, _)| id == &self.acc_provider) {
            self.acc_provider = provider_opts
                .first()
                .map(|(id, _)| id.clone())
                .unwrap_or_default();
        }

        card(ui, "Nạp tiền vào số dư (VND)", |ui| {
            if package_opts.is_empty() {
                settings_note(ui, "Chưa tải được gói nạp từ máy chủ.");
                if icons::btn_small(ui, Some(Ic::RefreshCw), "Tải gói token", Btn::Secondary) {
                    crate::account::load_packages(
                        self.account.clone(),
                        base.clone(),
                        Some(ctx.clone()),
                    );
                }
            } else {
                field(ui, "Gói token", |ui| {
                    combo_owned(ui, "acc_package", &mut self.acc_package_id, &package_opts);
                });
                if provider_opts.is_empty() {
                    settings_note(
                        ui,
                        "Chưa có phương thức thanh toán nào được bật (SePay / GPMPay / PayOS / TinoPay).",
                    );
                } else {
                    field(ui, "Phương thức thanh toán", |ui| {
                        combo_owned(ui, "acc_provider", &mut self.acc_provider, &provider_opts);
                    });
                }
                ui.add_space(4.0);
                let can_buy = acc.logged_in
                    && token.is_some()
                    && !self.acc_package_id.is_empty()
                    && !self.acc_provider.is_empty()
                    && !acc.busy;
                if icons::btn_full(
                    ui,
                    Some(Ic::BadgeInfo),
                    if acc.logged_in {
                        "Tạo thanh toán nạp tiền"
                    } else {
                        "Đăng nhập để nạp tiền"
                    },
                    Btn::Primary,
                    34.0,
                ) && can_buy
                {
                    if let Some(t) = token.clone() {
                        crate::account::create_payment_async(
                            self.account.clone(),
                            base.clone(),
                            t,
                            self.acc_package_id.clone(),
                            self.acc_provider.clone(),
                            Some(ctx.clone()),
                        );
                    }
                }
            }
            if let Some(payment) = &acc.payment {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                let tx = payment.get("transaction");
                let pay = payment.get("payment");
                let tx_id = tx
                    .and_then(|t| t.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let amount = tx
                    .and_then(|t| t.get("amountVnd"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let tokens = tx
                    .and_then(|t| t.get("tokens"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let instructions = pay
                    .and_then(|p| p.get("instructions"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let checkout = pay
                    .and_then(|p| p.get("checkoutUrl"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                settings_note(
                    ui,
                    &format!(
                        "Giao dịch {} · {:.0}đ · {:.0} token",
                        tx_id, amount, tokens
                    ),
                );
                if !instructions.is_empty() {
                    note(ui, instructions, theme::text(), 12.5);
                }
                ui.horizontal_wrapped(|ui| {
                    if !checkout.is_empty()
                        && icons::btn_small(ui, Some(Ic::Upload), "Mở link / QR thanh toán", Btn::Secondary)
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(checkout.to_string()));
                    }
                    if !tx_id.is_empty()
                        && !acc.busy
                        && icons::btn_small(ui, Some(Ic::RefreshCw), "Kiểm tra đã thanh toán", Btn::Primary)
                    {
                        if let Some(t) = token.clone() {
                            crate::account::check_payment_async(
                                self.account.clone(),
                                base.clone(),
                                t,
                                tx_id.clone(),
                                Some(ctx.clone()),
                            );
                        }
                    }
                });
            }
        });

        if !acc.message.is_empty() {
            ui.add_space(8.0);
            note(ui, &acc.message, theme::ok(), 12.5);
        }
        if !acc.error.is_empty() {
            ui.add_space(8.0);
            note(ui, &acc.error, theme::err(), 12.5);
        }
        ui.add_space(8.0);
        settings_note(
            ui,
            "Số dư bằng VND dùng để trả phí model AI nền tảng theo cách các nền tảng lớn: giá niêm yết VND/1M token vào và ra, mỗi request trừ đúng input_tokens/1M × giá vào + output_tokens/1M × giá ra. Quản trị viên cấu hình giá, gói nạp và kết nối AI trên web tại /admin/platform.",
        );
    }

    fn settings_tools_ui(&mut self, ui: &mut Ui) {
        card(ui, "Đường dẫn công cụ", |ui| {
            field(ui, "Model faster-whisper", |ui| {
                TextEdit::singleline(&mut self.settings.whisper_model)
                    .desired_width(520.0)
                    .show_ctx(ui);
            });
            ui.checkbox(
                &mut self.settings.whisper_vad,
                "Dùng VAD lọc khoảng lặng (faster-whisper)",
            );
            field(ui, "Thiết bị Whisper", |ui| {
                combo_pairs(
                    ui,
                    "settings_whisper_device",
                    &mut self.settings.whisper_device,
                    &[
                        ("cpu", "CPU (int8, tương thích mọi CPU)"),
                        ("gpu", "GPU (CUDA float16, tự quay về CPU nếu không có)"),
                    ],
                );
            });
            field(ui, "Thiết bị OCR mặc định", |ui| {
                combo_pairs(
                    ui,
                    "settings_ocr_device",
                    &mut self.settings.rapid_ocr_device,
                    &GLOBAL_OCR_DEVICE_OPTIONS,
                );
            });
            ui.label(
                RichText::new("Whisper dùng Python runtime + faster-whisper (CTranslate2): CPU chạy int8 trên mọi CPU (kể cả CPU cũ không có AVX2), GPU dùng CUDA float16 nếu máy có CUDA và tự quay về CPU khi không khả dụng. RapidOCR dùng ONNX Runtime động, mặc định bản CPU-only tương thích mọi phần cứng; GPU khả dụng khi thư viện runtime GPU được đặt trong thư mục onnxruntime-gpu/ cạnh exe (hoặc QCUT_ORT_GPU_DIR/QCUT_ORT_GPU_LIB).")
                    .size(11.5)
                    .color(theme::muted()),
            );
            field(ui, "Piper", |ui| {
                TextEdit::singleline(&mut self.settings.piper)
                    .desired_width(520.0)
                    .show_ctx(ui);
            });
            field(ui, "Giọng Piper mặc định", |ui| {
                let mut current = self.settings.piper_model.trim().to_string();
                for v in &self.voices {
                    if !current.is_empty()
                        && basename(&current).eq_ignore_ascii_case(&basename(&v.path))
                    {
                        current = v.path.clone();
                        break;
                    }
                }
                self.settings.piper_model = current.clone();
                let mut opts: Vec<(String, String)> = vec![(
                    String::new(),
                    "Mặc định — Nữ hoạt ngôn (CapcutNuHoatNgon)".to_string(),
                )];
                for v in &self.voices {
                    let mut label = process::piper_voice_label(&v.name);
                    if !v.ready {
                        label.push_str(" (thiếu .json)");
                    }
                    opts.push((v.path.clone(), label));
                }
                if !current.is_empty()
                    && !opts
                        .iter()
                        .any(|(p, _)| p.eq_ignore_ascii_case(current.as_str()))
                {
                    opts.push((
                        current.clone(),
                        format!("Tùy chỉnh: {}", process::piper_voice_label(&current)),
                    ));
                }
                combo_owned(ui, "settings_piper_voice", &mut self.settings.piper_model, &opts);
            });
            field(ui, "FFmpeg", |ui| {
                TextEdit::singleline(&mut self.settings.ffmpeg)
                    .desired_width(520.0)
                    .show_ctx(ui);
            });
            field(ui, "FFprobe", |ui| {
                TextEdit::singleline(&mut self.settings.ffprobe)
                    .desired_width(520.0)
                    .show_ctx(ui);
            });
            field(ui, "Thư mục lưu video", |ui| {
                TextEdit::singleline(&mut self.settings.export_dir)
                    .desired_width(380.0)
                    .show_ctx(ui);
                if ui.button("Chọn...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.settings.export_dir = dir.to_string_lossy().to_string();
                    }
                }
            });
            ui.label(
                RichText::new("Để trống đường dẫn công cụ để tự động dùng bản đi kèm trong tools/ hoặc PATH. Thư mục lưu phải là đường dẫn tuyệt đối.")
                    .size(12.0)
                    .color(theme::muted()),
            );
            ui.label(
                RichText::new(format!("Thư mục dữ liệu: {}", self.db.root.display()))
                    .size(12.0)
                    .color(theme::muted()),
            );
        });
        ui.add_space(8.0);

        card(ui, "Kiểm tra phụ thuộc", |ui| {
            if action_button(ui, "Kiểm tra phụ thuộc") {
                let tools = resolve_tools(self.settings.clone(), &self.db.root);
                self.deps = Some(process::dependencies(&self.db, &tools));
            }
            if let Some(deps) = self.deps.clone() {
                for (key, label) in [
                    ("ffmpeg", "FFmpeg"),
                    ("ffprobe", "FFprobe"),
                    ("whisper", "Whisper (Python + faster-whisper + model)"),
                    ("rapidocr", "RapidOCR + ONNX Runtime động"),
                    ("piper", "Piper TTS + voice"),
                    ("local", "Kết nối AI (Base URL)"),
                ] {
                    if let Some(v) = deps.get(key) {
                        let ready = v.get("ready").and_then(Value::as_bool).unwrap_or(false);
                        let msg = v.get("message").and_then(Value::as_str).unwrap_or("");
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("{} {}", if ready { "✓" } else { "✗" }, label))
                                    .color(if ready { theme::ok() } else { theme::err() })
                                    .size(12.0),
                            );
                            ui.label(RichText::new(msg).size(12.0).color(theme::muted()));
                        });
                    }
                }
            } else {
                ui.label(
                    RichText::new("Bấm Kiểm tra phụ thuộc để xem trạng thái FFmpeg, Whisper, RapidOCR, Piper và kết nối AI.")
                        .size(12.0)
                        .color(theme::muted()),
                );
            }
        });
        ui.add_space(8.0);

        card(ui, "Bộ nhớ dữ liệu", |ui| {
            ui.label(
                RichText::new(if self.storage_text.is_empty() {
                    "Chưa có thống kê."
                } else {
                    self.storage_text.as_str()
                })
                .size(12.0)
                .color(theme::text()),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Làm mới thống kê").clicked() {
                    self.refresh_storage();
                }
                if ui.small_button("Dọn file tạm không dùng").clicked() {
                    match self.db.cleanup_storage() {
                        Ok(n) => {
                            self.refresh_storage();
                            self.toast(format!("Đã dọn {} file tạm", n));
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
            });
            ui.label(
                RichText::new("Thao tác dọn sẽ xóa các file trong thư mục assets không được dự án hoặc thư viện tham chiếu.")
                    .size(12.0)
                    .color(theme::muted()),
            );
        });
    }

    fn settings_models_ui(&mut self, ui: &mut Ui, ctx: &Context) {
        let status = self.model_status.clone();
        let Some(status) = status else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Đang tải danh sách model Whisper...")
                        .size(12.0)
                        .color(theme::muted()),
                );
            });
            ctx.request_repaint_after(Duration::from_millis(300));
            return;
        };
        let root = status
            .get("root")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        card(ui, "Môi trường nhận diện giọng nói (Python + faster-whisper)", |ui| {
            ui.label(
                RichText::new("Whisper dùng Python runtime độc lập + faster-whisper đi kèm bộ cài trong tools/python; nếu thiếu có thể tải và cài lại ngay trong ứng dụng, không cần cài Python hay LLVM thủ công.")
                    .size(12.0)
                    .color(theme::muted()),
            );
            ui.add_space(6.0);
            self.whisper_env_card(ui, ctx, true);
        });
        ui.add_space(8.0);
        card(ui, "Thư mục model Whisper", |ui| {
            ui.label(
                RichText::new(format!("Lưu tại: {}", root))
                    .size(12.0)
                    .color(theme::muted()),
            );
            ui.label(
                RichText::new("Tải model faster-whisper (CTranslate2) về máy để nhận dạng giọng nói. Có thể chọn model đang dùng cho dự án.")
                    .size(12.0)
                    .color(theme::muted()),
            );
        });
        ui.add_space(8.0);
        card(ui, "Thiết bị chạy Whisper", |ui| {
            let before = self.settings.whisper_device.clone();
            field(ui, "Thiết bị", |ui| {
                settings_combo(
                    ui,
                    "models_whisper_device",
                    &mut self.settings.whisper_device,
                    &[
                        ("cpu", "CPU (int8)"),
                        ("gpu", "GPU (CUDA float16)"),
                    ],
                    200.0,
                );
            });
            ui.label(
                RichText::new("CPU dùng int8 nên chạy nhanh và tương thích mọi CPU (kể cả CPU cũ không có AVX2); model tiny/base/small phù hợp CPU phổ thông. GPU dùng CUDA float16 khi máy có CUDA, nếu không sẽ tự quay về CPU; model large-v3-turbo khuyến nghị khi có GPU hoặc CPU mạnh.")
                    .size(12.0)
                    .color(theme::muted()),
            );
            if self.settings.whisper_device != before {
                self.save_settings_from_ui();
            }
        });
        ui.add_space(8.0);
        let models: Vec<Value> = status
            .get("models")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let current_model = self.settings.whisper_model.clone();
        let mut action: Option<(u8, String)> = None;
        let mut downloading = false;
        for m in &models {
            let id = m.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let label = m.get("label").and_then(Value::as_str).unwrap_or(&id).to_string();
            let description = m
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let size_label = m
                .get("sizeLabel")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let recommended = m
                .get("recommended")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let installed = m
                .get("installed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let path = m
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let installed_bytes = m
                .get("installedBytes")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let download = m.get("download").cloned();
            let dl_status = download
                .as_ref()
                .and_then(|d| d.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if dl_status == "downloading" {
                downloading = true;
            }
            ui.push_id(&id, |ui| {
                card(ui, &label, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("Kích thước: {}", size_label))
                                .size(12.0)
                                .color(theme::muted()),
                        );
                        if recommended {
                            ui.label(
                                RichText::new("Đề xuất")
                                    .size(12.0)
                                    .color(theme::accent2())
                                    .strong(),
                            );
                        }
                        if installed {
                            ui.label(
                                RichText::new("Đã tải")
                                    .size(12.0)
                                    .color(theme::ok())
                                    .strong(),
                            );
                            if !path.is_empty() && path == current_model {
                                ui.label(
                                    RichText::new("Đang dùng")
                                        .size(12.0)
                                        .color(theme::accent2())
                                        .strong(),
                                );
                            }
                        }
                    });
                    if !description.is_empty() {
                        ui.label(
                            RichText::new(description)
                                .size(12.0)
                                .color(theme::text()),
                        );
                    }
                    if installed {
                        if !path.is_empty() {
                            ui.label(
                                RichText::new(format!("Đường dẫn: {}", path))
                                    .size(12.0)
                                    .color(theme::muted()),
                            );
                        }
                        if installed_bytes > 0 {
                            ui.label(
                                RichText::new(format!(
                                    "Dung lượng: {}",
                                    format_bytes(installed_bytes as f64)
                                ))
                                .size(12.0)
                                .color(theme::muted()),
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            if path != current_model
                                && !path.is_empty()
                                && ui.small_button("Dùng model này").clicked()
                            {
                                action = Some((3, path.clone()));
                            }
                            if ui.small_button("Xóa model").clicked() {
                                action = Some((2, id.clone()));
                            }
                        });
                    } else {
                        if dl_status == "downloading" {
                            let progress = download
                                .as_ref()
                                .and_then(|d| d.get("progress"))
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0);
                            let downloaded = download
                                .as_ref()
                                .and_then(|d| d.get("downloaded"))
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0);
                            let total = download
                                .as_ref()
                                .and_then(|d| d.get("total"))
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0);
                            progress_bar(
                                ui,
                                (progress / 100.0).clamp(0.0, 1.0) as f32,
                                theme::accent2(),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Đang tải {:.0}% · {} / {}",
                                    progress,
                                    format_bytes(downloaded),
                                    format_bytes(total)
                                ))
                                .size(12.0)
                                .color(theme::muted()),
                            );
                        } else {
                            if dl_status == "error" {
                                let err = download
                                    .as_ref()
                                    .and_then(|d| d.get("error"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("Không rõ lỗi");
                                ui.label(
                                    RichText::new(format!("Lỗi tải model: {}", err))
                                        .size(12.0)
                                        .color(theme::err()),
                                );
                            }
                            let btn_label = if dl_status.is_empty() {
                                "Tải model"
                            } else {
                                "Tải lại model"
                            };
                            if action_button(ui, btn_label) {
                                action = Some((1, id.clone()));
                            }
                        }
                    }
                });
            });
            ui.add_space(6.0);
        }
        if let Some((kind, value)) = action {
            match kind {
                1 => match whisper_download::start_whisper_download(&self.db.root, &value) {
                    Ok(_) => {
                        self.load_model_status();
                        self.toast("Đã bắt đầu tải model Whisper");
                    }
                    Err(e) => self.toast_err(e),
                },
                2 => match whisper_download::remove_whisper_model(&self.db.root, &value) {
                    Ok(_) => {
                        self.load_model_status();
                        self.toast("Đã xóa model Whisper");
                    }
                    Err(e) => self.toast_err(e),
                },
                3 => {
                    self.settings.whisper_model = value;
                    self.save_settings_from_ui();
                    self.load_model_status();
                    self.toast("Đã chọn model Whisper đang dùng");
                }
                _ => {}
            }
        }
        if downloading || models.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
    }

    // ---------- versions window ----------

    pub(super) fn versions_window(&mut self, ctx: &Context) {
        if !self.show_versions {
            return;
        }
        let Some((pid, pname)) = self
            .project
            .as_ref()
            .map(|p| (p.id.clone(), p.name.clone()))
        else {
            self.show_versions = false;
            return;
        };
        if self.versions_for != pid {
            self.versions = self.db.list_versions(&pid).unwrap_or_default();
            self.versions_for = pid.clone();
        }
        let versions = self.versions.clone();
        let mut open = true;
        let mut save_clicked = false;
        let mut restore_id: Option<String> = None;
        egui::Window::new("Phiên bản dự án")
            .open(&mut open)
            .default_size([520.0, 460.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("Dự án: {}", pname))
                        .size(12.0)
                        .color(theme::muted()),
                );
                ui.horizontal_wrapped(|ui| {
                    TextEdit::singleline(&mut self.new_version_label)
                        .desired_width(300.0)
                        .hint_text("Tên phiên bản (tùy chọn)")
                        .show_ctx(ui);
                    if action_button(ui, "Lưu phiên bản") {
                        save_clicked = true;
                    }
                });
                ui.label(
                    RichText::new("Mỗi phiên bản lưu ảnh chụp toàn bộ dự án. Có thể khôi phục lại bất cứ lúc nào; trước khi khôi phục hệ thống tự lưu bản hiện tại.")
                        .size(12.0)
                        .color(theme::muted()),
                );
                ui.separator();
                ScrollArea::vertical()
                    .id_salt("versions_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if versions.is_empty() {
                            ui.label(
                                RichText::new("Chưa có phiên bản nào được lưu.")
                                    .size(12.0)
                                    .color(theme::muted()),
                            );
                        }
                        for v in &versions {
                            Frame::new()
                                .fill(theme::panel2())
                                .stroke(Stroke::new(1.0, theme::line()))
                                .corner_radius(6)
                                .inner_margin(8)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(&v.label)
                                                .size(12.0)
                                                .color(theme::text())
                                                .strong(),
                                        );
                                        ui.label(
                                            RichText::new(&v.created)
                                                .size(12.0)
                                                .color(theme::muted()),
                                        );
                                        if ui.small_button("Khôi phục").clicked() {
                                            restore_id = Some(v.id.clone());
                                        }
                                    });
                                });
                            ui.add_space(4.0);
                        }
                    });
            });
        if save_clicked {
            let label_src = self.new_version_label.trim().to_string();
            let label = if label_src.is_empty() {
                "Phiên bản thủ công".to_string()
            } else {
                label_src.chars().take(200).collect::<String>()
            };
            if self.save_self_project(false) {
                let res = match self.project.as_ref() {
                    Some(p) => self.db.snapshot(p, &label),
                    None => Err("Không có dự án đang mở".to_string()),
                };
                match res {
                    Ok(()) => {
                        self.new_version_label.clear();
                        self.versions = self.db.list_versions(&pid).unwrap_or_default();
                        self.versions_for = pid.clone();
                        self.toast("Đã lưu phiên bản dự án");
                    }
                    Err(e) => self.toast_err(e),
                }
            }
        }
        if let Some(vid) = restore_id {
            match self.db.restore_version(&pid, &vid) {
                Ok(restored) => {
                    self.adopt_db_project(restored);
                    self.versions = self.db.list_versions(&pid).unwrap_or_default();
                    self.versions_for = pid.clone();
                    self.toast("Đã khôi phục phiên bản dự án");
                }
                Err(e) => self.toast_err(e),
            }
        }
        if !open {
            self.show_versions = false;
        }
    }

    // ---------- presets window ----------

    pub(super) fn presets_window(&mut self, ctx: &Context) {
        if !self.show_presets {
            return;
        }
        let Some(pid) = self.project.as_ref().map(|p| p.id.clone()) else {
            self.show_presets = false;
            return;
        };
        let presets = self.presets.clone();
        let mut open = true;
        let mut save_clicked = false;
        let mut apply_id: Option<String> = None;
        let mut delete_id: Option<String> = None;
        egui::Window::new("Preset thiết kế")
            .open(&mut open)
            .default_size([520.0, 460.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    TextEdit::singleline(&mut self.new_preset_name)
                        .desired_width(300.0)
                        .hint_text("Tên preset (1-200 ký tự)")
                        .show_ctx(ui);
                    if action_button(ui, "Lưu preset") {
                        save_clicked = true;
                    }
                });
                ui.label(
                    RichText::new("Preset lưu toàn bộ lớp thiết kế và kích thước canvas của dự án hiện tại để dùng lại cho dự án khác.")
                        .size(12.0)
                        .color(theme::muted()),
                );
                ui.separator();
                ScrollArea::vertical()
                    .id_salt("presets_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if presets.is_empty() {
                            ui.label(
                                RichText::new("Chưa có preset thiết kế nào.")
                                    .size(12.0)
                                    .color(theme::muted()),
                            );
                        }
                        for pr in &presets {
                            Frame::new()
                                .fill(theme::panel2())
                                .stroke(Stroke::new(1.0, theme::line()))
                                .corner_radius(6)
                                .inner_margin(8)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(&pr.name)
                                                .size(12.0)
                                                .color(theme::text())
                                                .strong(),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{} lớp · canvas {:.0}×{:.0}",
                                                pr.data.layers.len(),
                                                pr.data.canvas.width,
                                                pr.data.canvas.height
                                            ))
                                            .size(12.0)
                                            .color(theme::muted()),
                                        );
                                        if ui.small_button("Áp dụng").clicked() {
                                            apply_id = Some(pr.id.clone());
                                        }
                                        if ui.small_button("Xóa").clicked() {
                                            delete_id = Some(pr.id.clone());
                                        }
                                    });
                                });
                            ui.add_space(4.0);
                        }
                    });
            });
        if save_clicked {
            let name = self.new_preset_name.trim().to_string();
            if self.save_self_project(false) {
                match self.db.add_preset(&pid, &name) {
                    Ok(_) => {
                        self.new_preset_name.clear();
                        self.presets = self.db.list_presets().unwrap_or_default();
                        self.toast("Đã lưu preset thiết kế");
                    }
                    Err(e) => self.toast_err(e),
                }
            }
        }
        if let Some(id) = apply_id {
            if let Some(pr) = self.presets.iter().find(|x| x.id == id).cloned() {
                if let Some(mut p) = self.project.take() {
                    let mut data = pr.data.clone();
                    for l in data.layers.iter_mut() {
                        l.id = new_id();
                    }
                    p.layers = data.layers;
                    p.canvas = data.canvas;
                    self.selected_layer = p.layers.first().map(|l| l.id.clone());
                    self.project = Some(p);
                    self.toast(format!("Đã áp dụng preset: {}", pr.name));
                }
            }
        }
        if let Some(id) = delete_id {
            match self.db.delete_preset(&id) {
                Ok(()) => {
                    self.presets = self.db.list_presets().unwrap_or_default();
                    self.toast("Đã xóa preset");
                }
                Err(e) => self.toast_err(e),
            }
        }
        if !open {
            self.show_presets = false;
        }
    }
}


fn preview_zeroed_layer(l: &Layer) -> Layer {
    let mut z = l.clone();
    z.x = 0.0;
    z.y = 0.0;
    z.rotation = 0.0;
    z.scale = 1.0;
    z.start = 0.0;
    z.end = 0.0;
    z.locked = false;
    z.hidden = false;
    z.name.clear();
    z.id.clear();
    z
}

fn preview_layer_quad(l: &Layer, w_vid: f64, h_vid: f64, canvas: Rect, scale: f32) -> [Pos2; 4] {
    let (cx, cy) = (l.x + l.width * 0.5, l.y + l.height * 0.5);
    let (sin, cos) = l.rotation.to_radians().sin_cos();
    let hw = w_vid * 0.5;
    let hh = h_vid * 0.5;
    let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
    std::array::from_fn(|i| {
        let (lx, ly) = corners[i];
        let vx = cx + lx * cos - ly * sin;
        let vy = cy + lx * sin + ly * cos;
        Pos2::new(
            canvas.left() + vx as f32 * scale,
            canvas.top() + vy as f32 * scale,
        )
    })
}

/// Outlined rounded-rect vertices in screen space (6 segments per corner), rotated around
/// the layer center; clockwise starting from the top-right corner arc.
fn rounded_rect_screen_points(l: &Layer, canvas: Rect, scale: f32) -> Vec<Pos2> {
    let (cx, cy) = (l.x + l.width * 0.5, l.y + l.height * 0.5);
    let half_w = (l.width * l.scale * 0.5) as f32 * scale;
    let half_h = (l.height * l.scale * 0.5) as f32 * scale;
    let radius = (l.radius * l.scale).max(0.0) as f32 * scale;
    let r = radius.min(half_w.abs()).min(half_h.abs());
    let center = Pos2::new(
        canvas.left() + cx as f32 * scale,
        canvas.top() + cy as f32 * scale,
    );
    let (sin, cos) = (l.rotation as f32).to_radians().sin_cos();
    let map = |lx: f32, ly: f32| -> Pos2 {
        Pos2::new(
            center.x + lx * cos - ly * sin,
            center.y + lx * sin + ly * cos,
        )
    };
    if r <= 0.25 || half_w <= 0.0 || half_h <= 0.0 {
        return vec![
            map(-half_w, -half_h),
            map(half_w, -half_h),
            map(half_w, half_h),
            map(-half_w, half_h),
        ];
    }
    let mut pts = Vec::with_capacity(28);
    let corners: [(f32, f32, f32); 4] = [
        (half_w - r, -half_h + r, -90.0),
        (half_w - r, half_h - r, 0.0),
        (-half_w + r, half_h - r, 90.0),
        (-half_w + r, -half_h + r, 180.0),
    ];
    for (ox, oy, start_deg) in corners {
        for k in 0..=6 {
            let a = (start_deg + 90.0 * (k as f32 / 6.0)).to_radians();
            let (s, c) = a.sin_cos();
            pts.push(map(ox + r * c, oy + r * s));
        }
    }
    pts
}
