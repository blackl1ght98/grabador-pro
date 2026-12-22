//! Anotaciones en vivo: se dibujan sobre la vista previa y se componen en el
//! video antes de codificar.

#[allow(unused_imports)]
use super::*;

use crate::domain::annotation::{AnnotationTool, Stroke};
use eframe::egui::Stroke as Stroke_;

/// Estado de la herramienta de anotación en la interfaz.
pub(super) struct AnnotationState {
    pub(super) tool: AnnotationTool,
    pub(super) color: [u8; 3],
    current: Option<Stroke>,
}

impl Default for AnnotationState {
    fn default() -> Self {
        Self {
            tool: AnnotationTool::Pen,
            color: [255, 70, 84],
            current: None,
        }
    }
}

impl App {
    /// Grabación activa, si la hay.
    pub(super) fn recording_backend(&self) -> Option<Arc<dyn RecordingBackend>> {
        match &self.phase {
            Phase::Recording { session, .. } => Some(session.backend()),
            _ => None,
        }
    }

    /// Activa o desactiva el modo de anotación de la grabación.
    pub(super) fn toggle_annotation(&mut self) {
        if let Some(backend) = self.recording_backend() {
            let enabled = !backend.annotation_enabled();
            backend.set_annotation_enabled(enabled);
            if !enabled {
                self.annotation.current = None;
            }
        }
    }

    /// Barra de herramientas de anotación (encima del transporte).
    pub(super) fn annotation_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                i18n::rich_text("Anotaciones")
                    .size(12.0)
                    .color(theme::text()),
            );
            for tool in AnnotationTool::ALL {
                if ui
                    .selectable_label(self.annotation.tool == tool, i18n::t(tool.label()))
                    .clicked()
                {
                    self.annotation.tool = tool;
                }
            }
            ui.separator();
            for color in [
                [255u8, 70, 84],
                [242, 184, 75],
                [61, 217, 194],
                [255, 255, 255],
            ] {
                let selected = self.annotation.color == color;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::click());
                ui.painter().circle_filled(
                    rect.center(),
                    7.0,
                    Color32::from_rgb(color[0], color[1], color[2]),
                );
                if selected {
                    ui.painter().circle_stroke(
                        rect.center(),
                        8.5,
                        Stroke_::new(1.5_f32, theme::text()),
                    );
                }
                if response.clicked() {
                    self.annotation.color = color;
                }
            }
            ui.separator();
            if let Some(backend) = self.recording_backend() {
                if widgets::ghost_button(ui, "Deshacer", true).clicked() {
                    backend.undo_stroke();
                }
                if widgets::ghost_button(ui, "Borrar todo", true).clicked() {
                    backend.clear_strokes();
                }
            }
        });
    }

    /// Dibuja los trazos sobre la vista previa y captura el trazo en curso.
    pub(super) fn annotation_overlay(&mut self, ui: &mut egui::Ui, image_rect: Rect) {
        let Some(backend) = self.recording_backend() else {
            return;
        };
        if !backend.annotation_enabled() {
            return;
        }
        let response = ui.interact(image_rect, ui.id().with("anotacion"), Sense::drag());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let to_norm = |pos: egui::Pos2| {
            (
                ((pos.x - image_rect.left()) / image_rect.width()).clamp(0.0, 1.0),
                ((pos.y - image_rect.top()) / image_rect.height()).clamp(0.0, 1.0),
            )
        };

        if response.drag_started()
            && let Some(position) = response.interact_pointer_pos()
        {
            self.annotation.current = Some(Stroke {
                tool: self.annotation.tool,
                color: self.annotation.color,
                width: 0.0035,
                points: vec![to_norm(position)],
            });
        }
        if response.dragged()
            && let Some(position) = response.interact_pointer_pos()
            && let Some(stroke) = &mut self.annotation.current
        {
            let point = to_norm(position);
            let last = *stroke.points.last().unwrap();
            let (dx, dy) = (point.0 - last.0, point.1 - last.1);
            if (dx * dx + dy * dy).sqrt() > 0.003 {
                match stroke.tool {
                    AnnotationTool::Pen => stroke.points.push(point),
                    _ => {
                        stroke.points.truncate(1);
                        stroke.points.push(point);
                    }
                }
            }
        }
        if response.drag_stopped()
            && let Some(stroke) = self.annotation.current.take()
            && stroke.points.len() >= 2
        {
            backend.add_stroke(stroke);
        }

        let strokes = backend.annotations();
        let painter = ui.painter();
        for stroke in &strokes {
            paint_stroke_preview(painter, image_rect, stroke);
        }
        if let Some(stroke) = &self.annotation.current {
            paint_stroke_preview(painter, image_rect, stroke);
        }
    }
}

/// Dibuja un trazo sobre la imagen de la vista previa.
fn paint_stroke_preview(painter: &egui::Painter, rect: Rect, stroke: &Stroke) {
    if stroke.points.len() < 2 {
        return;
    }
    let color = Color32::from_rgb(stroke.color[0], stroke.color[1], stroke.color[2]);
    let map = |(x, y): (f32, f32)| rect.min + egui::vec2(x * rect.width(), y * rect.height());
    let width = 2.0_f32;
    let stroke_style = Stroke_::new(width, color);
    match stroke.tool {
        AnnotationTool::Pen => {
            let points: Vec<egui::Pos2> = stroke.points.iter().map(|point| map(*point)).collect();
            painter.add(egui::Shape::line(points, stroke_style));
        }
        AnnotationTool::Rectangle => {
            let from = map(stroke.points[0]);
            let to = map(*stroke.points.last().unwrap());
            painter.rect_stroke(Rect::from_two_pos(from, to), 0.0, stroke_style);
        }
        AnnotationTool::Arrow => {
            let from = map(stroke.points[0]);
            let to = map(*stroke.points.last().unwrap());
            painter.line_segment([from, to], stroke_style);
            let direction = to - from;
            if direction.length() < 1.0 {
                return;
            }
            let direction = direction.normalized();
            let head = 10.0;
            for angle in [2.6f32, -2.6] {
                let (sin, cos) = angle.sin_cos();
                let end = to
                    + egui::vec2(
                        direction.x * cos - direction.y * sin,
                        direction.x * sin + direction.y * cos,
                    ) * head;
                painter.line_segment([to, end], stroke_style);
            }
        }
    }
}

impl AnnotationState {
    /// Olvida el trazo en curso (al empezar una grabación nueva).
    pub(super) fn reset_current(&mut self) {
        self.current = None;
    }
}
