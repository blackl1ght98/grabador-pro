//! Vista previa en vivo de la grabación.

#[allow(unused_imports)]
use super::*;

impl App {
    pub(super) fn preview(&mut self, ui: &mut egui::Ui, height: f32) {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());

        ui.painter().rect(
            rect,
            Rounding::same(18.0),
            theme::card(),
            Stroke::new(1.0_f32, theme::line()),
        );
        let inner = rect.shrink(2.0);
        let mut image_area: Option<Rect> = None;

        if let Some(texture) = &self.preview_texture {
            let tex_size = egui::vec2(texture.size()[0] as f32, texture.size()[1] as f32);
            let scale = (inner.width() / tex_size.x).min(inner.height() / tex_size.y);
            let size = tex_size * scale;
            let image_rect = Rect::from_center_size(inner.center(), size);
            ui.put(
                image_rect,
                egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
                    .rounding(Rounding::same(16.0)),
            );
            image_area = Some(image_rect);
        } else if !matches!(self.phase, Phase::Countdown { .. }) {
            let painter = ui.painter();
            let center = inner.center() - egui::vec2(0.0, 10.0);
            painter.rect(
                Rect::from_center_size(center, egui::vec2(52.0, 34.0)),
                Rounding::same(6.0),
                Color32::TRANSPARENT,
                Stroke::new(1.5_f32, theme::line()),
            );
            painter.line_segment(
                [
                    center + egui::vec2(0.0, 17.0),
                    center + egui::vec2(0.0, 26.0),
                ],
                Stroke::new(1.5_f32, theme::line()),
            );
            painter.line_segment(
                [
                    center + egui::vec2(-11.0, 26.0),
                    center + egui::vec2(11.0, 26.0),
                ],
                Stroke::new(1.5_f32, theme::line()),
            );
            painter.text(
                inner.center() + egui::vec2(0.0, 52.0),
                Align2::CENTER_CENTER,
                i18n::t("La vista previa aparece al grabar"),
                FontId::proportional(13.5),
                theme::dim(),
            );
        }

        if let Some(image_rect) = image_area {
            self.webcam_overlay(ui, image_rect);
        }

        match &self.phase {
            Phase::Recording { session, .. } => {
                let time = ui.input(|i| i.time) as f32;
                let pulse = (time * 2.0).sin() * 0.5 + 0.5;
                let paused = session.backend().is_paused();
                let painter = ui.painter();
                if paused {
                    overlay_chip(
                        painter,
                        inner.min + egui::vec2(12.0, 12.0),
                        Align2::LEFT_TOP,
                        &format!(
                            "{}  {}",
                            i18n::t("PAUSA"),
                            fmt_time(session.backend().active_elapsed())
                        ),
                        Some(theme::amber()),
                    );
                } else {
                    overlay_chip(
                        painter,
                        inner.min + egui::vec2(12.0, 12.0),
                        Align2::LEFT_TOP,
                        &format!("REC  {}", fmt_time(session.backend().active_elapsed())),
                        Some(theme::rec().gamma_multiply(0.5 + 0.5 * pulse)),
                    );
                }
                if let Some(window) = session.backend().window_title() {
                    overlay_chip(
                        painter,
                        egui::pos2(inner.right() - 12.0, inner.top() + 12.0),
                        Align2::RIGHT_TOP,
                        &window,
                        None,
                    );
                } else if let Some(monitor) = self.monitors.get(self.monitor_index) {
                    let (width, height) = self
                        .region
                        .map(|region| (region.width, region.height))
                        .unwrap_or((monitor.width, monitor.height));
                    overlay_chip(
                        painter,
                        egui::pos2(inner.right() - 12.0, inner.top() + 12.0),
                        Align2::RIGHT_TOP,
                        &format!("{width} × {height} · {} fps", self.fps),
                        None,
                    );
                }
            }
            Phase::Countdown { started } => {
                let remaining = self.countdown().saturating_sub(started.elapsed());
                let number = (remaining.as_secs_f32().ceil() as i32).max(1);
                let painter = ui.painter();
                painter.rect(
                    inner,
                    Rounding::same(16.0),
                    Color32::from_rgba_unmultiplied(5, 8, 12, 210),
                    Stroke::NONE,
                );
                painter.text(
                    inner.center() - egui::vec2(0.0, 14.0),
                    Align2::CENTER_CENTER,
                    number.to_string(),
                    FontId::monospace(84.0),
                    OVERLAY_TEXT,
                );
                painter.text(
                    inner.center() + egui::vec2(0.0, 44.0),
                    Align2::CENTER_CENTER,
                    i18n::t("La grabación comienza"),
                    FontId::proportional(13.0),
                    OVERLAY_MUTED,
                );
            }
            _ => {}
        }
    }
}

/// Sube la última miniatura compartida como textura de la interfaz.
pub(super) fn pull_preview(
    texture: &mut Option<egui::TextureHandle>,
    ctx: &egui::Context,
    preview: &PreviewFrame,
) {
    let image =
        egui::ColorImage::from_rgba_unmultiplied([preview.width, preview.height], &preview.rgba);
    match texture {
        Some(handle) => handle.set(image, egui::TextureOptions::LINEAR),
        None => {
            *texture = Some(ctx.load_texture("vista-previa", image, egui::TextureOptions::LINEAR));
        }
    }
}

impl App {
    /// Superpone la webcam en la vista previa mientras se graba, y permite
    /// arrastrarla para colocarla donde quieras.
    fn webcam_overlay(&mut self, ui: &mut egui::Ui, area: Rect) {
        if !self.webcam || !matches!(self.phase, Phase::Recording { .. }) {
            return;
        }
        let Some((texture_id, texture_size)) = self
            .webcam_texture
            .as_ref()
            .map(|texture| (texture.id(), texture.size()))
        else {
            return;
        };
        let pip_height = (area.height() * 0.22).max(40.0);
        let pip_width = pip_height * texture_size[0] as f32 / texture_size[1].max(1) as f32;
        let free = egui::vec2(
            (area.width() - pip_width).max(1.0),
            (area.height() - pip_height).max(1.0),
        );
        let top_left = area.min
            + egui::vec2(
                free.x * self.webcam_position.0,
                free.y * self.webcam_position.1,
            );
        let pip_rect = Rect::from_min_size(top_left, egui::vec2(pip_width, pip_height));
        ui.painter().image(
            texture_id,
            pip_rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        ui.painter().rect_stroke(
            pip_rect,
            Rounding::same(4.0),
            Stroke::new(2.0_f32, Color32::WHITE),
        );
        let response = ui.interact(
            pip_rect.expand(6.0),
            ui.id().with("mover-webcam"),
            Sense::drag(),
        );
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let relative = pointer - area.min - egui::vec2(pip_width, pip_height) / 2.0;
            let position = (
                (relative.x / free.x).clamp(0.0, 1.0),
                (relative.y / free.y).clamp(0.0, 1.0),
            );
            self.webcam_position = position;
            if let Some(backend) = self.recording_backend() {
                backend.set_webcam_position(position);
            }
        }
        if response.drag_stopped() {
            self.save_config();
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
    }
}

/// Sube a la GPU una versión reducida del fotograma de la webcam.
pub(super) fn upload_webcam_preview(
    texture: &mut Option<egui::TextureHandle>,
    ctx: &egui::Context,
    frame: &crate::domain::webcam::WebcamFrame,
) {
    let width = frame.width as usize;
    let height = frame.height as usize;
    if width == 0 || height == 0 {
        return;
    }
    let step = width.div_ceil(320).max(1);
    let target_width = width.div_ceil(step);
    let target_height = height.div_ceil(step);
    let mut rgba = Vec::with_capacity(target_width * target_height * 4);
    for y in (0..height).step_by(step) {
        for x in (0..width).step_by(step) {
            let i = (y * width + x) * 4;
            if i + 3 >= frame.bgra.len() {
                continue;
            }
            rgba.extend_from_slice(&[frame.bgra[i + 2], frame.bgra[i + 1], frame.bgra[i], 255]);
        }
    }
    // Un fotograma incompleto no debe romper la textura.
    if rgba.len() != target_width * target_height * 4 {
        return;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([target_width, target_height], &rgba);
    match texture {
        Some(handle) => handle.set(image, egui::TextureOptions::LINEAR),
        None => {
            *texture =
                Some(ctx.load_texture("webcam-preview", image, egui::TextureOptions::LINEAR));
        }
    }
}
