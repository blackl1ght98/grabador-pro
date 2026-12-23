//! Editor de grabaciones: vista previa, anotaciones con tiempo, recorte y
//! exportación a un MP4 nuevo.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc::Receiver,
    },
    time::Instant,
};

use crate::{
    domain::annotation::{AnnotationTool, Stroke},
    platform::media::{self, ExportOptions, Sample, TimedStroke, VideoDecoder, VideoInfo},
};
use eframe::egui::Stroke as PaintStroke;

#[allow(unused_imports)]
use super::*;

/// Trazo colocado en la línea de tiempo.
#[derive(Clone)]
pub(super) struct EditorStroke {
    stroke: Stroke,
    start: f64,
    end: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportQuality {
    Compact,
    Balanced,
    High,
}

impl ExportQuality {
    const ALL: [ExportQuality; 3] = [Self::Compact, Self::Balanced, Self::High];

    fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compacta",
            Self::Balanced => "Equilibrada",
            Self::High => "Alta",
        }
    }

    fn bitrate(self) -> u32 {
        match self {
            Self::Compact => 8_000_000,
            Self::Balanced => 14_000_000,
            Self::High => 24_000_000,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum TimelineDrag {
    Playhead,
    MoveStroke(usize, f64),
    ResizeStart(usize),
    ResizeEnd(usize),
    MoveCut(usize, f64),
    ResizeCutStart(usize),
    ResizeCutEnd(usize),
}

struct ExportJob {
    progress: Arc<AtomicU32>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    receiver: Receiver<Result<PathBuf, String>>,
}

/// Estado de la ventana del editor.
pub(super) struct EditorState {
    path: PathBuf,
    decoder: Option<VideoDecoder>,
    info: Option<VideoInfo>,
    texture: Option<egui::TextureHandle>,
    frame_time: f64,
    playhead: f64,
    playing: bool,
    last_tick: Instant,
    strokes: Vec<EditorStroke>,
    tool: AnnotationTool,
    color: [u8; 3],
    current: Option<Stroke>,
    maximized: bool,
    /// Texto que se colocará con la herramienta Texto.
    text_input: String,
    text_size: f32,
    dragging_text: Option<usize>,
    /// Calidad de la exportación.
    quality: ExportQuality,
    trim_start: f64,
    trim_end: f64,
    /// Zoom de la línea de tiempo (1 = todo el vídeo) y desplazamiento.
    zoom: f64,
    view_start: f64,
    /// Trazo seleccionado en la línea de tiempo o la lista.
    selected: Option<usize>,
    /// Historial de cambios para deshacer/rehacer.
    undo: Vec<EditSnapshot>,
    redo: Vec<EditSnapshot>,
    /// Mensaje breve de estado (proyecto guardado, etc.).
    status: Option<(String, Instant)>,
    /// Tramos que se eliminan al exportar.
    cuts: Vec<crate::domain::edit::Cut>,
    cut_mode: bool,
    cut_drag: Option<(f64, f64)>,
    selected_cut: Option<usize>,
    /// Qué se está arrastrando en la línea de tiempo.
    timeline_drag: Option<TimelineDrag>,
    /// Guía vertical cuando el ajuste magnético engancha.
    snap_guide: Option<f64>,
    export: Option<ExportJob>,
    audio: Option<AudioPlayback>,
    exported: Option<PathBuf>,
    error: Option<String>,
}

impl EditorState {
    pub(super) fn open(path: PathBuf) -> Self {
        let mut state = Self {
            path,
            decoder: None,
            info: None,
            texture: None,
            frame_time: -1.0,
            playhead: 0.0,
            playing: false,
            last_tick: Instant::now(),
            strokes: Vec::new(),
            tool: AnnotationTool::Pen,
            color: [255, 70, 84],
            current: None,
            maximized: false,
            text_input: String::new(),
            text_size: 0.06,
            dragging_text: None,
            quality: ExportQuality::Balanced,
            trim_start: 0.0,
            trim_end: 0.0,
            zoom: 1.0,
            view_start: 0.0,
            selected: None,
            undo: Vec::new(),
            redo: Vec::new(),
            status: None,
            cuts: Vec::new(),
            cut_mode: false,
            cut_drag: None,
            selected_cut: None,
            timeline_drag: None,
            snap_guide: None,
            export: None,
            audio: None,
            exported: None,
            error: None,
        };
        match VideoDecoder::open(&state.path) {
            Ok(decoder) => {
                let info = decoder.info;
                state.trim_end = info.duration.as_secs_f64();
                state.info = Some(info);
                state.decoder = Some(decoder);
            }
            Err(error) => state.error = Some(format!("{error:#}")),
        }
        // Si hay un proyecto guardado para este vídeo, se retoma.
        if let Ok(text) = std::fs::read_to_string(project_path(&state))
            && let Some(project) = crate::domain::edit::Project::from_json(&text)
        {
            apply_project(&mut state, project);
        }
        state
    }

    fn duration(&self) -> f64 {
        self.info
            .map(|info| info.duration.as_secs_f64())
            .unwrap_or(0.0)
    }
}

impl App {
    /// Abre el editor para una grabación del historial.
    pub(super) fn open_editor(&mut self, path: &Path) {
        self.editor = Some(EditorState::open(path.to_path_buf()));
    }

    pub(super) fn editor_window(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let mut open = true;
        let mut close = false;
        egui::Window::new(i18n::t("Editor"))
            .id(egui::Id::new("ventana-editor"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size(if editor.maximized {
                (ctx.screen_rect().size() - egui::vec2(16.0, 40.0)).max(egui::vec2(820.0, 560.0))
            } else {
                egui::vec2(960.0, 640.0)
            })
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .frame(
                egui::Frame::none()
                    .fill(theme::panel())
                    .rounding(Rounding::same(16.0))
                    .stroke(PaintStroke::new(1.0_f32, theme::line()))
                    .inner_margin(egui::Margin::same(20.0)),
            )
            .show(ctx, |ui| {
                close = editor_ui(editor, ui);
            });
        if !open || close {
            self.editor = None;
        }
    }
}

/// Dibuja el editor completo; devuelve `true` si se pide cerrar.
fn editor_ui(editor: &mut EditorState, ui: &mut egui::Ui) -> bool {
    let mut close = false;
    // Atajos del editor: espacio reproducir/pausar, F8 deshacer, F9 exportar.
    let (space, undo_key, redo_key, export_key, delete_key, split_key) = ui.input(|input| {
        let control = input.modifiers.ctrl;
        (
            input.key_pressed(egui::Key::Space),
            (control && input.key_pressed(egui::Key::Z) && !input.modifiers.shift)
                || input.key_pressed(egui::Key::F8),
            (control && input.key_pressed(egui::Key::Y))
                || (control && input.modifiers.shift && input.key_pressed(egui::Key::Z)),
            input.key_pressed(egui::Key::F9),
            input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace),
            control && input.key_pressed(egui::Key::B),
        )
    });
    if space {
        toggle_play(editor);
    }
    if undo_key {
        undo(editor);
    }
    if redo_key {
        redo(editor);
    }
    if split_key {
        split_at_playhead(editor);
    }
    if delete_key {
        if editor.selected.is_some() || editor.selected_cut.is_some() {
            push_undo(editor);
        }
        if let Some(index) = editor.selected {
            editor.strokes.remove(index);
            editor.selected = None;
        } else if let Some(index) = editor.selected_cut {
            editor.cuts.remove(index);
            editor.selected_cut = None;
            editor.cuts = crate::domain::edit::normalize(&editor.cuts);
        }
    }
    if export_key && editor.export.is_none() {
        start_export(editor);
    }
    // Reproducción: avanza el cabezal y decodifica lo necesario.
    if editor.playing {
        let delta = editor.last_tick.elapsed().as_secs_f64();
        let target = (editor.playhead + delta).min(editor.trim_end);
        editor.playhead = target;
        advance_to(editor, ui.ctx(), target);
        // La vista sigue al cabezal cuando sale del tramo visible.
        let span = editor.duration().max(0.1) / editor.zoom;
        if editor.playhead < editor.view_start || editor.playhead > editor.view_start + span {
            editor.view_start =
                (editor.playhead - span * 0.2).clamp(0.0, (editor.duration() - span).max(0.0));
        }
        // Durante la reproducción se saltan los tramos cortados.
        if let Some(cut_end) = editor
            .cuts
            .iter()
            .find(|cut| cut.contains(editor.playhead))
            .map(|cut| cut.end)
        {
            editor.playhead = cut_end;
            if let Some(decoder) = editor.decoder.as_mut() {
                // Búsqueda directa: no se decodifica todo el corte.
                let _ = decoder.seek(Duration::from_secs_f64(cut_end));
                editor.frame_time = cut_end - 0.001;
            }
            let target = editor.playhead;
            advance_to(editor, ui.ctx(), target);
        }
        if editor.playhead >= editor.trim_end {
            editor.playing = false;
            pause_audio(editor);
        }
    }
    editor.last_tick = Instant::now();
    if editor.playing {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
    if editor.export.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    // Primer fotograma al abrir (frame_time empieza en -1).
    if editor.texture.is_none() && editor.decoder.is_some() {
        let target = editor.playhead;
        advance_to(editor, ui.ctx(), target);
    }

    // Resultado de la exportación en segundo plano.
    let finished = match &editor.export {
        Some(job) => job.receiver.try_recv().ok(),
        None => None,
    };
    if let Some(result) = finished {
        editor.export = None;
        match result {
            Ok(path) => editor.exported = Some(path),
            Err(error) => editor.error = Some(error),
        }
    }

    // Barra de acciones del editor.
    ui.horizontal(|ui| {
        if widgets::ghost_button(ui, "Abrir", true).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Vídeo MP4", &["mp4"])
                .pick_file()
        {
            *editor = EditorState::open(path);
        }
        if widgets::ghost_button(
            ui,
            if editor.maximized {
                "Restaurar"
            } else {
                "Maximizar"
            },
            true,
        )
        .clicked()
        {
            editor.maximized = !editor.maximized;
        }
        if widgets::ghost_button(ui, "Guardar", true).clicked() {
            let message = save_project(editor);
            editor.status = Some((message, Instant::now()));
        }
        ui.separator();
        if widgets::ghost_button(ui, "Deshacer", !editor.undo.is_empty()).clicked() {
            undo(editor);
        }
        if widgets::ghost_button(ui, "Rehacer", !editor.redo.is_empty()).clicked() {
            redo(editor);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::ghost_button(ui, "Cerrar", true).clicked() {
                close = true;
            }
            egui::ComboBox::from_id_salt("calidad-exportacion")
                .selected_text(i18n::t(editor.quality.label()))
                .width(110.0)
                .show_ui(ui, |ui| {
                    for quality in ExportQuality::ALL {
                        ui.selectable_value(&mut editor.quality, quality, i18n::t(quality.label()));
                    }
                });
            if widgets::accent_button(ui, "Exportar", editor.export.is_none()).clicked() {
                start_export(editor);
            }
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            i18n::rich_text(
                editor
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
            )
            .size(11.0)
            .color(theme::muted()),
        );
        if let Some((message, time)) = &editor.status
            && time.elapsed() < Duration::from_secs(6)
        {
            ui.label(
                i18n::rich_text(message.as_str())
                    .size(10.5)
                    .color(theme::teal()),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(job) = &editor.export {
                let progress = job.progress.load(Ordering::Relaxed) as f32 / 100.0;
                if widgets::ghost_button(ui, "Cancelar", true).clicked() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
                ui.add(
                    egui::ProgressBar::new(progress)
                        .desired_width(180.0)
                        .text(i18n::t("Exportando…")),
                );
            } else if let Some(path) = &editor.exported {
                if widgets::ghost_button(ui, "Abrir carpeta", true).clicked()
                    && let Some(directory) = path.parent()
                {
                    let _ = std::process::Command::new("explorer")
                        .arg(directory)
                        .spawn();
                }
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                ui.label(
                    i18n::rich_text(i18n::tr_args("Exportado: {}", &[&name]))
                        .size(10.5)
                        .color(theme::teal()),
                );
            }
        });
    });
    ui.add_space(6.0);
    widgets::hairline(ui);
    ui.add_space(10.0);

    if let Some(error) = &editor.error {
        ui.label(
            i18n::rich_text(error.as_str())
                .size(11.0)
                .color(theme::rec()),
        );
        ui.add_space(6.0);
    }

    ui.horizontal_top(|ui| {
        // Vista previa a la izquierda; inspector a la derecha.
        let inspector_width = 280.0;
        let preview_width = (ui.available_width() - inspector_width - 14.0).max(400.0);
        // Altura fija: el contenido no debe realimentar el tamaño de la ventana.
        let body_height = (ui.available_height() - 160.0).max(260.0);
        ui.allocate_ui_with_layout(
            egui::vec2(preview_width, body_height),
            Layout::top_down(Align::Min),
            |ui| {
                preview_area(editor, ui);
            },
        );
        ui.add_space(12.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), body_height),
            Layout::top_down(Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        inspector_panel(editor, ui);
                    });
            },
        );
    });

    ui.add_space(4.0);
    playback_controls(editor, ui);
    ui.add_space(4.0);
    tracks(editor, ui);
    close
}

/// Imagen del vídeo con los trazos activos y el dibujo en curso.
fn preview_area(editor: &mut EditorState, ui: &mut egui::Ui) {
    let width = ui.available_width();
    let aspect = editor
        .info
        .map(|info| info.height as f32 / info.width.max(1) as f32)
        .unwrap_or(9.0 / 16.0);
    // Altura fija por proporción: si dependiera del espacio disponible, el
    // tamaño de la ventana y la vista previa se realimentarían (parpadeo).
    let height = (width * aspect).clamp(160.0, ui.available_height().max(160.0));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(12.0), Color32::BLACK);

    if let Some(texture) = &editor.texture {
        let tex_size = egui::vec2(texture.size()[0] as f32, texture.size()[1] as f32);
        let scale = (rect.width() / tex_size.x).min(rect.height() / tex_size.y);
        let size = tex_size * scale;
        let image_rect = Rect::from_center_size(rect.center(), size);
        ui.put(
            image_rect,
            egui::Image::new(egui::load::SizedTexture::new(texture.id(), size)),
        );

        // Dibujo de anotaciones sobre la imagen.
        let response = ui.interact(image_rect, ui.id().with("editor-dibujo"), Sense::drag());
        let to_norm = |position: egui::Pos2| {
            (
                ((position.x - image_rect.left()) / image_rect.width()).clamp(0.0, 1.0),
                ((position.y - image_rect.top()) / image_rect.height()).clamp(0.0, 1.0),
            )
        };
        if response.drag_started()
            && let Some(position) = response.interact_pointer_pos()
        {
            if editor.tool == AnnotationTool::Text {
                // Coloca un título nuevo o mueve el seleccionado.
                let anchor = to_norm(position);
                let existing = editor.selected.filter(|index| {
                    editor
                        .strokes
                        .get(*index)
                        .is_some_and(|timed| timed.stroke.tool == AnnotationTool::Text)
                });
                push_undo(editor);
                if let Some(index) = existing {
                    editor.strokes[index].stroke.points = vec![anchor];
                    editor.dragging_text = Some(index);
                } else {
                    let text = if editor.text_input.trim().is_empty() {
                        i18n::t("Texto").to_owned()
                    } else {
                        editor.text_input.clone()
                    };
                    let start = editor.playhead;
                    let end = (start + 3.0).min(editor.duration());
                    editor.strokes.push(EditorStroke {
                        stroke: Stroke {
                            tool: AnnotationTool::Text,
                            color: editor.color,
                            width: editor.text_size,
                            points: vec![anchor],
                            text: Some(text),
                        },
                        start,
                        end,
                    });
                    editor.selected = Some(editor.strokes.len() - 1);
                    editor.dragging_text = Some(editor.strokes.len() - 1);
                }
            } else {
                editor.current = Some(Stroke {
                    tool: editor.tool,
                    color: editor.color,
                    width: 0.0035,
                    points: vec![to_norm(position)],
                    text: None,
                });
            }
        }
        if response.dragged()
            && let Some(position) = response.interact_pointer_pos()
        {
            if let Some(index) = editor.dragging_text {
                if let Some(timed) = editor.strokes.get_mut(index) {
                    timed.stroke.points = vec![to_norm(position)];
                }
            } else if let Some(stroke) = &mut editor.current {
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
        }
        if response.drag_stopped() {
            editor.dragging_text = None;
            if let Some(stroke) = editor.current.take()
                && stroke.points.len() >= 2
            {
                let start = editor.playhead;
                let end = (start + 3.0).min(editor.duration());
                push_undo(editor);
                editor.strokes.push(EditorStroke { stroke, start, end });
            }
        }

        let painter = ui.painter();
        for timed in &editor.strokes {
            if editor.playhead >= timed.start && editor.playhead <= timed.end {
                paint_stroke(painter, image_rect, &timed.stroke);
            }
        }
        if let Some(stroke) = &editor.current {
            paint_stroke(painter, image_rect, stroke);
        }
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            i18n::t("Cargando vista previa…"),
            FontId::proportional(12.0),
            theme::muted(),
        );
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// Línea de tiempo con recorte, trazos y cabezal.
/// Línea de tiempo con pistas separadas: anotaciones, cortes y recorte.
fn tracks(editor: &mut EditorState, ui: &mut egui::Ui) {
    let duration = editor.duration().max(0.1);
    let row = 28.0;
    let ruler = 18.0;
    let labels = 92.0;
    let width = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width, ruler + row * 3.0 + 6.0), Sense::hover());
    let area = Rect::from_min_max(egui::pos2(rect.left() + labels, rect.top()), rect.max);
    let span = duration / editor.zoom;
    editor.view_start = editor.view_start.clamp(0.0, (duration - span).max(0.0));
    let view_start = editor.view_start;
    // Tolerancia del ajuste magnético: 6 px en segundos.
    let snap = span / area.width().max(1.0) as f64 * 6.0;
    let to_x = |seconds: f64| area.left() + ((seconds - view_start) / span) as f32 * area.width();
    let from_x = |x: f32| {
        (view_start + ((x - area.left()) / area.width()) as f64 * span).clamp(0.0, duration)
    };
    let lane = |index: usize| {
        Rect::from_min_size(
            egui::pos2(area.left(), area.top() + ruler + index as f32 * row),
            egui::vec2(area.width(), row),
        )
    };
    let ruler_rect = Rect::from_min_size(area.left_top(), egui::vec2(area.width(), ruler));
    let playhead_x = to_x(editor.playhead);

    // ----- Interacción -----
    let ruler_response = ui.interact(ruler_rect, ui.id().with("regla"), Sense::click_and_drag());
    let strokes_response = ui.interact(
        lane(0),
        ui.id().with("pista-trazos"),
        Sense::click_and_drag(),
    );
    let cuts_response = ui.interact(
        lane(1),
        ui.id().with("pista-cortes"),
        Sense::click_and_drag(),
    );
    let trim_response = ui.interact(
        lane(2),
        ui.id().with("pista-recorte"),
        Sense::click_and_drag(),
    );

    if (ruler_response.dragged() || ruler_response.clicked())
        && let Some(position) = ruler_response.interact_pointer_pos()
    {
        editor.playhead = from_x(position.x).clamp(editor.trim_start, editor.trim_end);
    }
    if ruler_response.drag_stopped() || ruler_response.clicked() {
        let target = editor.playhead;
        seek_to(editor, ui.ctx(), target);
    }

    // Pista de anotaciones: mover, estirar o seleccionar.
    if strokes_response.drag_started()
        && let Some(position) = strokes_response.interact_pointer_pos()
    {
        let x = position.x;
        // El cabezal tiene prioridad y una zona de agarre generosa.
        if (x - playhead_x).abs() <= 6.0 {
            editor.timeline_drag = Some(TimelineDrag::Playhead);
        } else {
            let mut hit: Option<(usize, f64)> = None;
            for (index, timed) in editor.strokes.iter().enumerate().rev() {
                let left = to_x(timed.start);
                let right = to_x(timed.end).max(left + 6.0);
                if x >= left - 6.0 && x <= right + 6.0 {
                    hit = Some((index, from_x(x) - timed.start));
                    break;
                }
            }
            if hit.is_some() {
                push_undo(editor);
            }
            editor.timeline_drag = if let Some((index, offset)) = hit {
                editor.selected = Some(index);
                editor.selected_cut = None;
                let left = to_x(editor.strokes[index].start);
                let right = to_x(editor.strokes[index].end).max(left + 6.0);
                // Los clips estrechos se mueven enteros; los bordes solo en
                // los suficientemente anchos.
                let edge = if right - left >= 20.0 { 8.0 } else { 0.0 };
                if edge > 0.0 && (x - left).abs() < edge {
                    Some(TimelineDrag::ResizeStart(index))
                } else if edge > 0.0 && (x - right).abs() < edge {
                    Some(TimelineDrag::ResizeEnd(index))
                } else {
                    Some(TimelineDrag::MoveStroke(index, offset))
                }
            } else {
                editor.selected = None;
                Some(TimelineDrag::Playhead)
            };
        }
    }
    if strokes_response.dragged()
        && let Some(position) = strokes_response.interact_pointer_pos()
    {
        apply_timeline_drag(editor, from_x(position.x), duration, snap);
    }
    if strokes_response.drag_stopped() {
        if editor.timeline_drag == Some(TimelineDrag::Playhead) {
            let target = editor.playhead;
            seek_to(editor, ui.ctx(), target);
        }
        editor.snap_guide = None;
        editor.timeline_drag = None;
    }
    if strokes_response.clicked()
        && let Some(position) = strokes_response.interact_pointer_pos()
    {
        let x = position.x;
        if (x - playhead_x).abs() <= 6.0 {
            let target = from_x(x);
            seek_to(editor, ui.ctx(), target);
        } else {
            editor.selected = editor.strokes.iter().rposition(|timed| {
                let left = to_x(timed.start);
                let right = to_x(timed.end).max(left + 6.0);
                x >= left - 6.0 && x <= right + 6.0
            });
            if editor.selected.is_some() {
                editor.selected_cut = None;
            }
        }
    }

    // Pista de cortes: con el modo Cortar se marca un tramo; si no, se elige.
    if editor.cut_mode {
        if cuts_response.drag_started()
            && let Some(position) = cuts_response.interact_pointer_pos()
        {
            let seconds = from_x(position.x);
            editor.cut_drag = Some((seconds, seconds));
        }
        if cuts_response.dragged()
            && let Some(position) = cuts_response.interact_pointer_pos()
            && let Some((anchor, _)) = editor.cut_drag
        {
            editor.cut_drag = Some((anchor, from_x(position.x)));
        }
        if cuts_response.drag_stopped()
            && let Some((a, b)) = editor.cut_drag.take()
        {
            let cut = crate::domain::edit::Cut {
                start: a.min(b),
                end: a.max(b),
            };
            if cut.length() > 0.1 {
                push_undo(editor);
                editor.cuts.push(cut);
                editor.cuts = crate::domain::edit::normalize(&editor.cuts);
            }
        }
    } else {
        // Arrastrar un corte: moverlo o estirar sus bordes.
        if cuts_response.drag_started()
            && let Some(position) = cuts_response.interact_pointer_pos()
        {
            let x = position.x;
            if (x - playhead_x).abs() <= 6.0 {
                editor.timeline_drag = Some(TimelineDrag::Playhead);
            } else {
                let mut hit = None;
                for (index, cut) in editor.cuts.iter().enumerate().rev() {
                    let left = to_x(cut.start);
                    let right = to_x(cut.end).max(left + 6.0);
                    if x >= left - 6.0 && x <= right + 6.0 {
                        hit = Some((index, left, right));
                        break;
                    }
                }
                if let Some((index, left, right)) = hit {
                    push_undo(editor);
                    editor.selected_cut = Some(index);
                    editor.selected = None;
                    let edge = if right - left >= 20.0 { 8.0 } else { 0.0 };
                    editor.timeline_drag = if edge > 0.0 && (x - left).abs() < edge {
                        Some(TimelineDrag::ResizeCutStart(index))
                    } else if edge > 0.0 && (x - right).abs() < edge {
                        Some(TimelineDrag::ResizeCutEnd(index))
                    } else {
                        Some(TimelineDrag::MoveCut(
                            index,
                            from_x(x) - editor.cuts[index].start,
                        ))
                    };
                } else {
                    editor.timeline_drag = None;
                }
            }
        }
        if cuts_response.dragged()
            && let Some(position) = cuts_response.interact_pointer_pos()
        {
            apply_timeline_drag(editor, from_x(position.x), duration, snap);
        }
        if cuts_response.drag_stopped() {
            match editor.timeline_drag {
                Some(
                    TimelineDrag::MoveCut(..)
                    | TimelineDrag::ResizeCutStart(..)
                    | TimelineDrag::ResizeCutEnd(..),
                ) => {
                    editor.cuts = crate::domain::edit::normalize(&editor.cuts);
                    editor.selected_cut = None;
                }
                Some(TimelineDrag::Playhead) => {
                    let target = editor.playhead;
                    seek_to(editor, ui.ctx(), target);
                }
                _ => {}
            }
            editor.timeline_drag = None;
        }
        if cuts_response.clicked()
            && let Some(position) = cuts_response.interact_pointer_pos()
        {
            let x = position.x;
            editor.selected_cut = editor
                .cuts
                .iter()
                .position(|cut| x >= to_x(cut.start) && x <= to_x(cut.end));
            if editor.selected_cut.is_some() {
                editor.selected = None;
            }
        }
    }

    // Pista de recorte: cabezal si se agarra su línea; si no, el extremo más
    // cercano del recorte.
    if trim_response.drag_started() {
        if trim_response
            .interact_pointer_pos()
            .is_some_and(|position| (position.x - playhead_x).abs() <= 6.0)
        {
            editor.timeline_drag = Some(TimelineDrag::Playhead);
        } else {
            push_undo(editor);
            editor.timeline_drag = None;
        }
    }
    if trim_response.dragged()
        && let Some(position) = trim_response.interact_pointer_pos()
    {
        if editor.timeline_drag == Some(TimelineDrag::Playhead) {
            editor.playhead = from_x(position.x).clamp(editor.trim_start, editor.trim_end);
        } else {
            let seconds = snap_seconds(editor, from_x(position.x), snap);
            if (to_x(editor.trim_start) - position.x).abs()
                <= (to_x(editor.trim_end) - position.x).abs()
            {
                editor.trim_start = seconds.min(editor.trim_end - 0.5).max(0.0);
                editor.playhead = editor.playhead.max(editor.trim_start);
            } else {
                editor.trim_end = seconds.max(editor.trim_start + 0.5).min(duration);
                editor.playhead = editor.playhead.min(editor.trim_end);
            }
        }
    }
    if trim_response.drag_stopped() {
        if editor.timeline_drag == Some(TimelineDrag::Playhead) {
            let target = editor.playhead;
            seek_to(editor, ui.ctx(), target);
        }
        editor.snap_guide = None;
        editor.timeline_drag = None;
    }

    // Cursores según lo que hay bajo el puntero.
    if let Some(position) = strokes_response.hover_pos() {
        let x = position.x;
        let mut icon = egui::CursorIcon::Default;
        if (x - playhead_x).abs() <= 6.0 {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        } else {
            for timed in editor.strokes.iter().rev() {
                let left = to_x(timed.start);
                let right = to_x(timed.end).max(left + 6.0);
                if x >= left - 3.0 && x <= right + 3.0 {
                    icon = if (x - left).abs() < 8.0 || (x - right).abs() < 8.0 {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::Grab
                    };
                    break;
                }
            }
            ui.ctx().set_cursor_icon(icon);
        }
    }
    if let Some(position) = cuts_response.hover_pos() {
        let x = position.x;
        let mut icon = if editor.cut_mode {
            egui::CursorIcon::Crosshair
        } else {
            egui::CursorIcon::Default
        };
        if !editor.cut_mode {
            for cut in editor.cuts.iter().rev() {
                let left = to_x(cut.start);
                let right = to_x(cut.end).max(left + 6.0);
                if x >= left - 3.0 && x <= right + 3.0 {
                    icon = if (x - left).abs() < 8.0 || (x - right).abs() < 8.0 {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::Grab
                    };
                    break;
                }
            }
        }
        ui.ctx().set_cursor_icon(icon);
    }
    if trim_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }

    // ----- Dibujo -----
    let hover_stroke_x = strokes_response.hover_pos().map(|position| position.x);
    let hover_cut_x = cuts_response.hover_pos().map(|position| position.x);
    // Recortado a la zona de pistas: al hacer zoom nada se sale de su sitio.
    let painter = ui.painter().with_clip_rect(area);
    for (index, label) in ["Anotaciones", "Cortes", "Recorte"].iter().enumerate() {
        let band = lane(index);
        painter.rect_filled(band, Rounding::same(4.0), theme::card());
        ui.painter().text(
            egui::pos2(rect.left(), band.center().y),
            Align2::LEFT_CENTER,
            i18n::t(label),
            FontId::proportional(10.5),
            theme::muted(),
        );
    }
    painter.text(
        egui::pos2(area.left() + 4.0, ruler_rect.center().y),
        Align2::LEFT_CENTER,
        format!(
            "{} – {}",
            fmt_time(Duration::from_secs_f64(view_start)),
            fmt_time(Duration::from_secs_f64(view_start + span))
        ),
        FontId::monospace(9.5),
        theme::dim(),
    );

    // Recorte.
    let trim_lane = lane(2);
    let trim_rect = Rect::from_min_max(
        egui::pos2(to_x(editor.trim_start), trim_lane.top()),
        egui::pos2(to_x(editor.trim_end), trim_lane.bottom()),
    );
    painter.rect_filled(
        trim_rect,
        Rounding::same(4.0),
        theme::teal().gamma_multiply(0.20),
    );
    for value in [editor.trim_start, editor.trim_end] {
        painter.rect_filled(
            Rect::from_center_size(
                egui::pos2(to_x(value), trim_lane.center().y),
                egui::vec2(4.0, 18.0),
            ),
            Rounding::same(2.0),
            theme::teal(),
        );
    }

    // Trazos.
    let strokes_lane = lane(0);
    for (index, timed) in editor.strokes.iter().enumerate() {
        let left = to_x(timed.start);
        let right = to_x(timed.end).max(left + 6.0);
        let hovered = hover_stroke_x.is_some_and(|x| x >= left - 6.0 && x <= right + 6.0);
        let block = Rect::from_min_max(
            egui::pos2(left, strokes_lane.top() + 5.0),
            egui::pos2(right, strokes_lane.bottom() - 5.0),
        );
        let color = Color32::from_rgb(
            timed.stroke.color[0],
            timed.stroke.color[1],
            timed.stroke.color[2],
        );
        let selected = editor.selected == Some(index);
        painter.rect_filled(
            block,
            Rounding::same(3.0),
            color.gamma_multiply(if selected {
                1.0
            } else if hovered {
                0.85
            } else {
                0.6
            }),
        );
        if selected {
            painter.rect_stroke(
                block,
                Rounding::same(3.0),
                PaintStroke::new(1.0_f32, theme::text()),
            );
        }
        // Agarre en los bordes al pasar por encima o al seleccionar.
        if selected || hovered {
            for x in [block.left(), block.right()] {
                painter.rect_filled(
                    Rect::from_center_size(
                        egui::pos2(x, block.center().y),
                        egui::vec2(3.0, block.height()),
                    ),
                    Rounding::same(1.0),
                    theme::text().gamma_multiply(if selected { 1.0 } else { 0.6 }),
                );
            }
        }
    }

    // Cortes.
    let cuts_lane = lane(1);
    for (index, cut) in editor.cuts.iter().enumerate() {
        let left = to_x(cut.start);
        let right = to_x(cut.end).max(left + 6.0);
        let hovered = hover_cut_x.is_some_and(|x| x >= left - 6.0 && x <= right + 6.0);
        let band = Rect::from_min_max(
            egui::pos2(left, cuts_lane.top() + 5.0),
            egui::pos2(right, cuts_lane.bottom() - 5.0),
        );
        let selected = editor.selected_cut == Some(index);
        painter.rect_filled(
            band,
            Rounding::same(3.0),
            theme::rec().gamma_multiply(if hovered { 0.6 } else { 0.45 }),
        );
        if selected {
            painter.rect_stroke(
                band,
                Rounding::same(3.0),
                PaintStroke::new(1.0_f32, theme::rec()),
            );
        }
        if selected || hovered {
            for x in [band.left(), band.right()] {
                painter.rect_filled(
                    Rect::from_center_size(
                        egui::pos2(x, band.center().y),
                        egui::vec2(3.0, band.height()),
                    ),
                    Rounding::same(1.0),
                    theme::rec().gamma_multiply(if selected { 1.0 } else { 0.6 }),
                );
            }
        }
    }
    if let Some((a, b)) = editor.cut_drag {
        let band = Rect::from_min_max(
            egui::pos2(to_x(a.min(b)), cuts_lane.top() + 5.0),
            egui::pos2(to_x(a.max(b)), cuts_lane.bottom() - 5.0),
        );
        painter.rect_filled(band, Rounding::same(3.0), theme::rec().gamma_multiply(0.7));
    }

    // Cabezal sobre todas las pistas.
    let x = to_x(editor.playhead);
    painter.line_segment(
        [egui::pos2(x, area.top()), egui::pos2(x, area.bottom())],
        PaintStroke::new(1.5_f32, theme::teal()),
    );
    // Tirador del cabezal para agarrarlo con comodidad.
    painter.rect_filled(
        Rect::from_center_size(egui::pos2(x, ruler_rect.center().y), egui::vec2(11.0, 14.0)),
        Rounding::same(3.0),
        theme::teal(),
    );
    if let Some(guide) = editor.snap_guide {
        let guide_x = to_x(guide);
        painter.line_segment(
            [
                egui::pos2(guide_x, area.top()),
                egui::pos2(guide_x, area.bottom()),
            ],
            PaintStroke::new(1.0_f32, theme::amber()),
        );
    }
}

fn playback_controls(editor: &mut EditorState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let label = if editor.playing {
            "Pausar"
        } else {
            "Reproducir"
        };
        if widgets::ghost_button(ui, label, true).clicked() {
            toggle_play(editor);
            let target = editor.playhead;
            advance_to(editor, ui.ctx(), target);
        }
        ui.label(
            i18n::rich_text(format!(
                "{} / {}",
                fmt_time(Duration::from_secs_f64(editor.playhead)),
                fmt_time(Duration::from_secs_f64(editor.duration()))
            ))
            .font(FontId::monospace(11.0))
            .color(theme::muted()),
        );
        ui.separator();
        if widgets::ghost_button(ui, "−", true).clicked() {
            zoom_by(editor, 0.5);
        }
        ui.label(
            i18n::rich_text(format!("{:.1}×", editor.zoom))
                .font(FontId::monospace(10.5))
                .color(theme::muted()),
        );
        if widgets::ghost_button(ui, "+", true).clicked() {
            zoom_by(editor, 2.0);
        }
        if widgets::ghost_button(ui, "Todo", true).clicked() {
            editor.zoom = 1.0;
            editor.view_start = 0.0;
        }
        ui.separator();
        if ui
            .selectable_label(editor.cut_mode, i18n::t("Cortar"))
            .clicked()
        {
            editor.cut_mode = !editor.cut_mode;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                i18n::rich_text(format!(
                    "{:.0}%",
                    editor.playhead / editor.duration().max(0.1) * 100.0
                ))
                .size(10.5)
                .color(theme::dim()),
            );
        });
    });
}

/// Inspector derecho: propiedades contextuales y exportación al final.
fn inspector_panel(editor: &mut EditorState, ui: &mut egui::Ui) {
    inspector_fields(editor, ui);
}

fn inspector_fields(editor: &mut EditorState, ui: &mut egui::Ui) {
    let duration = editor.duration();
    let mut close_selection = false;
    let mut remove_stroke = None;
    let mut remove_cut = None;

    if let Some(index) = editor.selected {
        if let Some(timed) = editor.strokes.get_mut(index) {
            widgets::section_title(ui, "Trazo");
            ui.add_space(4.0);
            let end = timed.end;
            ui.horizontal(|ui| {
                field_label(ui, "Inicio");
                ui.add(
                    egui::DragValue::new(&mut timed.start)
                        .speed(0.1)
                        .range(0.0..=end)
                        .suffix(" s"),
                );
            });
            let start = timed.start;
            ui.horizontal(|ui| {
                field_label(ui, "Fin");
                ui.add(
                    egui::DragValue::new(&mut timed.end)
                        .speed(0.1)
                        .range(start..=duration)
                        .suffix(" s"),
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::ghost_button(ui, "Eliminar", true).clicked() {
                    remove_stroke = Some(index);
                }
                if widgets::ghost_button(ui, "Cerrar selección", true).clicked() {
                    close_selection = true;
                }
            });
        }
    } else if let Some(index) = editor.selected_cut {
        if let Some(cut) = editor.cuts.get_mut(index) {
            widgets::section_title(ui, "Corte");
            ui.add_space(4.0);
            let end = cut.end;
            ui.horizontal(|ui| {
                field_label(ui, "Inicio");
                ui.add(
                    egui::DragValue::new(&mut cut.start)
                        .speed(0.1)
                        .range(0.0..=end)
                        .suffix(" s"),
                );
            });
            let start = cut.start;
            ui.horizontal(|ui| {
                field_label(ui, "Fin");
                ui.add(
                    egui::DragValue::new(&mut cut.end)
                        .speed(0.1)
                        .range(start..=duration)
                        .suffix(" s"),
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::ghost_button(ui, "Eliminar", true).clicked() {
                    remove_cut = Some(index);
                }
                if widgets::ghost_button(ui, "Cerrar selección", true).clicked() {
                    close_selection = true;
                }
            });
        }
    } else {
        widgets::section_title(ui, "Anotaciones");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for tool in AnnotationTool::ALL {
                if ui
                    .selectable_label(editor.tool == tool, i18n::t(tool.label()))
                    .clicked()
                {
                    editor.tool = tool;
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for color in [
                [255u8, 70, 84],
                [242, 184, 75],
                [61, 217, 194],
                [255, 255, 255],
            ] {
                let selected = editor.color == color;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::click());
                ui.painter().circle_filled(
                    rect.center(),
                    7.0,
                    Color32::from_rgb(color[0], color[1], color[2]),
                );
                ui.painter().circle_stroke(
                    rect.center(),
                    8.5,
                    PaintStroke::new(
                        1.0_f32,
                        if selected {
                            theme::text()
                        } else {
                            theme::line()
                        },
                    ),
                );
                if response.clicked() {
                    editor.color = color;
                }
            }
        });
        ui.add_space(8.0);
        if editor.tool == AnnotationTool::Text {
            widgets::field_label(ui, "Contenido");
            ui.add(
                egui::TextEdit::singleline(&mut editor.text_input)
                    .desired_width(f32::INFINITY)
                    .hint_text("Título"),
            );
            ui.horizontal(|ui| {
                ui.label(i18n::rich_text("Tamaño").size(11.0).color(theme::muted()));
                ui.add(
                    egui::DragValue::new(&mut editor.text_size)
                        .speed(0.002)
                        .range(0.02..=0.2),
                );
            });
            // Edita el contenido del título seleccionado.
            if let Some(index) = editor.selected
                && editor
                    .strokes
                    .get(index)
                    .is_some_and(|timed| timed.stroke.tool == AnnotationTool::Text)
            {
                let text = editor.text_input.clone();
                if let Some(timed) = editor.strokes.get_mut(index) {
                    timed.stroke.text = Some(text);
                }
            }
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            if widgets::ghost_button(ui, "Deshacer", true).clicked() {
                undo(editor);
            }
            if widgets::ghost_button(ui, "Borrar todo", true).clicked() {
                push_undo(editor);
                editor.strokes.clear();
                editor.cuts.clear();
                editor.selected = None;
                editor.selected_cut = None;
            }
        });
    }

    if close_selection {
        editor.selected = None;
        editor.selected_cut = None;
    }
    if let Some(index) = remove_stroke {
        push_undo(editor);
        editor.strokes.remove(index);
        editor.selected = None;
    }
    if let Some(index) = remove_cut {
        push_undo(editor);
        editor.cuts.remove(index);
        editor.selected_cut = None;
        editor.cuts = crate::domain::edit::normalize(&editor.cuts);
    }

    ui.add_space(6.0);
    widgets::hairline(ui);
    ui.add_space(6.0);
    widgets::section_title(ui, "Recorte");
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        field_label(ui, "Inicio");
        ui.add(
            egui::DragValue::new(&mut editor.trim_start)
                .speed(0.1)
                .range(0.0..=editor.trim_end)
                .suffix(" s"),
        );
        ui.add_space(4.0);
        field_label(ui, "Fin");
        ui.add(
            egui::DragValue::new(&mut editor.trim_end)
                .speed(0.1)
                .range(editor.trim_start..=duration)
                .suffix(" s"),
        );
    });
}

/// Decodifica hasta alcanzar el instante pedido.
fn advance_to(editor: &mut EditorState, ctx: &egui::Context, target: f64) {
    let mut decoded = 0;
    // Solo se sube a la GPU el último fotograma del lote.
    let mut latest: Option<Vec<u8>> = None;
    while editor.frame_time < target && decoded < 3 {
        let sample = match editor.decoder.as_mut() {
            Some(decoder) => decoder.next_sample(),
            None => return,
        };
        match sample {
            Ok(Sample::Video(frame)) => {
                let timestamp = frame.timestamp.as_secs_f64();
                latest = Some(frame.to_rgba());
                decoded += 1;
                editor.frame_time = timestamp;
                if timestamp >= target {
                    break;
                }
            }
            Ok(Sample::Audio { .. }) => continue,
            Ok(Sample::End) => {
                editor.playing = false;
                break;
            }
            Err(error) => {
                editor.error = Some(format!("{error:#}"));
                editor.playing = false;
                break;
            }
        }
    }
    if let Some(rgba) = latest {
        upload_frame(editor, ctx, rgba);
    }
}

/// Salta a un instante: hacia delante decodifica, hacia atrás reabre.
fn seek_to(editor: &mut EditorState, ctx: &egui::Context, target: f64) {
    // Un instante cortado no se puede previsualizar: se salta al final.
    let target = editor
        .cuts
        .iter()
        .find(|cut| cut.contains(target))
        .map(|cut| cut.end)
        .unwrap_or(target);
    editor.playhead = target;
    if target < editor.frame_time {
        match VideoDecoder::open(&editor.path) {
            Ok(decoder) => {
                editor.decoder = Some(decoder);
                editor.frame_time = 0.0;
            }
            Err(error) => {
                editor.error = Some(format!("{error:#}"));
                return;
            }
        }
    } else if target - editor.frame_time > 1.0 {
        // Salto largo hacia delante: se busca en el decodificador en vez de
        // decodificar todos los fotogramas intermedios.
        if let Some(decoder) = editor.decoder.as_mut() {
            let _ = decoder.seek(Duration::from_secs_f64(target));
            editor.frame_time = target - 0.001;
        }
    }
    advance_to(editor, ctx, target);
    seek_audio(editor, target);
}

fn upload_frame(editor: &mut EditorState, ctx: &egui::Context, rgba: Vec<u8>) {
    let Some(info) = editor.info else {
        return;
    };
    // Se reduce antes de subir: mover 8 MB por fotograma a 60 fps provoca
    // tirones y la vista previa no necesita la resolución completa.
    let (width, height) = (info.width as usize, info.height as usize);
    let step = width.div_ceil(1280).max(1);
    let (target_width, target_height) = (width.div_ceil(step), height.div_ceil(step));
    let data = if step > 1 {
        let mut small = Vec::with_capacity(target_width * target_height * 4);
        for y in (0..height).step_by(step) {
            for x in (0..width).step_by(step) {
                let i = (y * width + x) * 4;
                small.extend_from_slice(&rgba[i..i + 4]);
            }
        }
        small
    } else {
        rgba
    };
    let image = egui::ColorImage::from_rgba_unmultiplied([target_width, target_height], &data);
    match &mut editor.texture {
        Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
        None => {
            editor.texture =
                Some(ctx.load_texture("editor-frame", image, egui::TextureOptions::LINEAR));
        }
    }
}

fn start_export(editor: &mut EditorState) {
    let progress = Arc::new(AtomicU32::new(0));
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (sender, receiver) = std::sync::mpsc::channel();
    let stem = editor
        .path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("grabacion")
        .to_owned();
    let output = editor.path.with_file_name(format!("{stem} (editado).mp4"));
    let options = ExportOptions {
        input: editor.path.clone(),
        output,
        start: editor.trim_start,
        end: editor.trim_end,
        cuts: editor.cuts.clone(),
        strokes: editor
            .strokes
            .iter()
            .map(|timed| TimedStroke {
                stroke: timed.stroke.clone(),
                start: timed.start,
                end: timed.end,
            })
            .collect(),
        progress: progress.clone(),
        cancel: cancel.clone(),
        bitrate: editor.quality.bitrate(),
    };
    editor.playing = false;
    editor.exported = None;
    editor.error = None;
    std::thread::spawn(move || {
        let result = media::export(options).map_err(|error| format!("{error:#}"));
        let _ = sender.send(result);
    });
    editor.export = Some(ExportJob {
        progress,
        cancel,
        receiver,
    });
}

/// Dibuja un trazo sobre la imagen de la vista previa.
fn paint_stroke(painter: &egui::Painter, rect: Rect, stroke: &Stroke) {
    let minimum = if stroke.tool == AnnotationTool::Text {
        1
    } else {
        2
    };
    if stroke.points.len() < minimum {
        return;
    }
    let color = Color32::from_rgb(stroke.color[0], stroke.color[1], stroke.color[2]);
    let map = |(x, y): (f32, f32)| rect.min + egui::vec2(x * rect.width(), y * rect.height());
    let style = PaintStroke::new(2.0_f32, color);
    match stroke.tool {
        AnnotationTool::Pen => {
            let points: Vec<egui::Pos2> = stroke.points.iter().map(|point| map(*point)).collect();
            painter.add(egui::Shape::line(points, style));
        }
        AnnotationTool::Rectangle => {
            let from = map(stroke.points[0]);
            let to = map(*stroke.points.last().unwrap());
            painter.rect_stroke(Rect::from_two_pos(from, to), 0.0, style);
        }
        AnnotationTool::Arrow => {
            let from = map(stroke.points[0]);
            let to = map(*stroke.points.last().unwrap());
            painter.line_segment([from, to], style);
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
                painter.line_segment([to, end], style);
            }
        }
        AnnotationTool::Pixelate => {
            let from = map(stroke.points[0]);
            let to = map(*stroke.points.last().unwrap());
            let area = Rect::from_two_pos(from, to);
            painter.rect_filled(area, 2.0, Color32::from_gray(110).gamma_multiply(0.45));
            painter.rect_stroke(area, 2.0, style);
        }
        AnnotationTool::Spotlight => {
            let from = map(stroke.points[0]);
            let to = map(*stroke.points.last().unwrap());
            let bbox = Rect::from_two_pos(from, to);
            let dark = Color32::from_black_alpha(110);
            painter.rect_filled(
                Rect::from_min_max(rect.min, egui::pos2(rect.right(), bbox.top())),
                0.0,
                dark,
            );
            painter.rect_filled(
                Rect::from_min_max(egui::pos2(rect.left(), bbox.bottom()), rect.max),
                0.0,
                dark,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    egui::pos2(rect.left(), bbox.top()),
                    egui::pos2(bbox.left(), bbox.bottom()),
                ),
                0.0,
                dark,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    egui::pos2(bbox.right(), bbox.top()),
                    egui::pos2(rect.right(), bbox.bottom()),
                ),
                0.0,
                dark,
            );
            painter.rect_stroke(bbox, 12.0, style);
        }
        AnnotationTool::Text => {
            let anchor = map(stroke.points[0]);
            let text = stroke.text.as_deref().unwrap_or("Texto");
            painter.text(
                anchor,
                Align2::LEFT_TOP,
                text,
                FontId::proportional((stroke.width * rect.height()).max(10.0)),
                color,
            );
        }
    }
}

enum AudioCommand {
    Play {
        at: f64,
        end: f64,
        cuts: Vec<crate::domain::edit::Cut>,
    },
    Seek {
        at: f64,
        cuts: Vec<crate::domain::edit::Cut>,
    },
    Pause,
    Stop,
}

/// Reproduce el audio de la grabación mientras se ve la vista previa.
struct AudioPlayback {
    commands: std::sync::mpsc::Sender<AudioCommand>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl AudioPlayback {
    fn start(path: PathBuf) -> Self {
        let (sender, receiver) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || audio_loop(path, receiver));
        Self {
            commands: sender,
            thread: Some(thread),
        }
    }

    fn send(&self, command: AudioCommand) {
        let _ = self.commands.send(command);
    }
}

impl Drop for AudioPlayback {
    fn drop(&mut self) {
        let _ = self.commands.send(AudioCommand::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn toggle_play(editor: &mut EditorState) {
    editor.playing = !editor.playing;
    editor.last_tick = Instant::now();
    if editor.playing {
        if editor.audio.is_none() {
            editor.audio = Some(AudioPlayback::start(editor.path.clone()));
        }
        if let Some(audio) = &editor.audio {
            audio.send(AudioCommand::Play {
                at: editor.playhead,
                end: editor.trim_end,
                cuts: editor.cuts.clone(),
            });
        }
    } else {
        pause_audio(editor);
    }
}

fn pause_audio(editor: &EditorState) {
    if let Some(audio) = &editor.audio {
        audio.send(AudioCommand::Pause);
    }
}

fn seek_audio(editor: &EditorState, target: f64) {
    if editor.playing
        && let Some(audio) = &editor.audio
    {
        audio.send(AudioCommand::Seek {
            at: target,
            cuts: editor.cuts.clone(),
        });
    }
}

/// Abre el decodificador de audio en un instante concreto.
fn open_audio_at(path: &Path, seconds: f64) -> Option<VideoDecoder> {
    let mut decoder = VideoDecoder::open_audio(path).ok()?;
    loop {
        match decoder.next_audio() {
            Ok(Some((timestamp, _))) if timestamp.as_secs_f64() < seconds => continue,
            _ => break,
        }
    }
    Some(decoder)
}

fn audio_loop(path: PathBuf, commands: std::sync::mpsc::Receiver<AudioCommand>) {
    let mut output: Option<media::AudioOutput> = None;
    let mut decoder: Option<VideoDecoder> = None;
    let mut playing = false;
    let mut cuts: Vec<crate::domain::edit::Cut> = Vec::new();
    let mut end = f64::INFINITY;
    loop {
        loop {
            match commands.try_recv() {
                Ok(AudioCommand::Play {
                    at,
                    end: stop,
                    cuts: new_cuts,
                }) => {
                    cuts = new_cuts;
                    end = stop;
                    decoder = open_audio_at(&path, at);
                    playing = true;
                }
                Ok(AudioCommand::Seek { at, cuts: new_cuts }) => {
                    cuts = new_cuts;
                    if playing {
                        decoder = open_audio_at(&path, at);
                    }
                }
                Ok(AudioCommand::Pause) => playing = false,
                Ok(AudioCommand::Stop) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
            }
        }
        if !playing {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if output.is_none() {
            output = media::AudioOutput::open().ok();
        }
        let Some(device) = output.as_ref() else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        let Some(current) = decoder.as_mut() else {
            playing = false;
            continue;
        };
        match current.next_audio() {
            Ok(Some((timestamp, bytes))) => {
                let seconds = timestamp.as_secs_f64();
                if seconds > end {
                    playing = false;
                    continue;
                }
                // Los tramos cortados tampoco suenan en la vista previa.
                if crate::domain::edit::mapped_time(seconds, &cuts).is_none() {
                    continue;
                }
                if device.write(&bytes).is_err() {
                    playing = false;
                }
            }
            Ok(None) | Err(_) => playing = false,
        }
    }
}

fn zoom_by(editor: &mut EditorState, factor: f64) {
    let duration = editor.duration().max(0.1);
    let old_span = duration / editor.zoom;
    let anchor = if editor.playhead >= editor.view_start
        && editor.playhead <= editor.view_start + old_span
    {
        (editor.playhead - editor.view_start) / old_span
    } else {
        0.5
    };
    editor.zoom = (editor.zoom * factor).clamp(1.0, 16.0);
    let span = duration / editor.zoom;
    editor.view_start = (editor.playhead - anchor * span).clamp(0.0, (duration - span).max(0.0));
}

/// Aplica el arrastre en curso sobre trazos o recorte.
fn apply_timeline_drag(editor: &mut EditorState, seconds: f64, duration: f64, snap: f64) {
    // Ajuste magnético en los movimientos y estirados.
    let raw_seconds = seconds;
    let seconds = match editor.timeline_drag {
        Some(
            TimelineDrag::MoveStroke(..)
            | TimelineDrag::ResizeStart(..)
            | TimelineDrag::ResizeEnd(..)
            | TimelineDrag::MoveCut(..)
            | TimelineDrag::ResizeCutStart(..)
            | TimelineDrag::ResizeCutEnd(..),
        ) => snap_seconds(editor, seconds, snap),
        _ => seconds,
    };
    editor.snap_guide = (seconds != raw_seconds).then_some(seconds);
    match editor.timeline_drag {
        Some(TimelineDrag::Playhead) => {
            editor.playhead = seconds.clamp(editor.trim_start, editor.trim_end);
        }
        Some(TimelineDrag::MoveStroke(index, offset)) => {
            if let Some(timed) = editor.strokes.get_mut(index) {
                let length = (timed.end - timed.start).max(0.2);
                let start = (seconds - offset).clamp(0.0, (duration - length).max(0.0));
                timed.start = start;
                timed.end = start + length;
            }
        }
        Some(TimelineDrag::ResizeStart(index)) => {
            if let Some(timed) = editor.strokes.get_mut(index) {
                timed.start = seconds.clamp(0.0, timed.end - 0.2);
            }
        }
        Some(TimelineDrag::ResizeEnd(index)) => {
            if let Some(timed) = editor.strokes.get_mut(index) {
                timed.end = seconds.clamp(timed.start + 0.2, duration);
            }
        }
        Some(TimelineDrag::MoveCut(index, offset)) => {
            if let Some(cut) = editor.cuts.get_mut(index) {
                let length = (cut.end - cut.start).max(0.2);
                let start = (seconds - offset).clamp(0.0, (duration - length).max(0.0));
                cut.start = start;
                cut.end = start + length;
            }
        }
        Some(TimelineDrag::ResizeCutStart(index)) => {
            if let Some(cut) = editor.cuts.get_mut(index) {
                cut.start = seconds.clamp(0.0, cut.end - 0.2);
            }
        }
        Some(TimelineDrag::ResizeCutEnd(index)) => {
            if let Some(cut) = editor.cuts.get_mut(index) {
                cut.end = seconds.clamp(cut.start + 0.2, duration);
            }
        }
        None => {}
    }
}

/// Etiqueta de campo con ancho fijo: los controles quedan alineados.
fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.add_sized(
        [38.0, 18.0],
        egui::Label::new(i18n::rich_text(text).size(11.0).color(theme::muted())),
    );
}

/// Foto del estado editable, para el historial de deshacer.
#[derive(Clone)]
struct EditSnapshot {
    strokes: Vec<EditorStroke>,
    cuts: Vec<crate::domain::edit::Cut>,
    trim_start: f64,
    trim_end: f64,
    selected: Option<usize>,
    selected_cut: Option<usize>,
}

fn snapshot(editor: &EditorState) -> EditSnapshot {
    EditSnapshot {
        strokes: editor.strokes.clone(),
        cuts: editor.cuts.clone(),
        trim_start: editor.trim_start,
        trim_end: editor.trim_end,
        selected: editor.selected,
        selected_cut: editor.selected_cut,
    }
}

fn restore(editor: &mut EditorState, snap: EditSnapshot) {
    editor.strokes = snap.strokes;
    editor.cuts = snap.cuts;
    editor.trim_start = snap.trim_start;
    editor.trim_end = snap.trim_end;
    editor.selected = snap.selected;
    editor.selected_cut = snap.selected_cut;
}

/// Guarda el estado actual en el historial antes de un cambio.
fn push_undo(editor: &mut EditorState) {
    editor.undo.push(snapshot(editor));
    if editor.undo.len() > 50 {
        editor.undo.remove(0);
    }
    editor.redo.clear();
}

fn undo(editor: &mut EditorState) {
    if let Some(previous) = editor.undo.pop() {
        editor.redo.push(snapshot(editor));
        restore(editor, previous);
    }
}

fn redo(editor: &mut EditorState) {
    if let Some(next) = editor.redo.pop() {
        editor.undo.push(snapshot(editor));
        restore(editor, next);
    }
}

/// Ruta del proyecto de edición junto al vídeo.
fn project_path(editor: &EditorState) -> PathBuf {
    editor.path.with_extension("gproj.json")
}

/// Guarda el proyecto junto al vídeo; devuelve un mensaje de estado.
fn save_project(editor: &mut EditorState) -> String {
    let project = crate::domain::edit::Project {
        trim_start: editor.trim_start,
        trim_end: editor.trim_end,
        cuts: editor.cuts.clone(),
        strokes: editor
            .strokes
            .iter()
            .map(|timed| crate::domain::edit::TimedStroke {
                stroke: timed.stroke.clone(),
                start: timed.start,
                end: timed.end,
            })
            .collect(),
    };
    let path = project_path(editor);
    match std::fs::write(&path, project.to_json()) {
        Ok(()) => i18n::tr_args(
            "Proyecto guardado: {}",
            &[&path.file_name().unwrap_or_default().to_string_lossy()],
        ),
        Err(error) => format!("{error}"),
    }
}

/// Aplica un proyecto guardado sobre el estado actual.
fn apply_project(editor: &mut EditorState, project: crate::domain::edit::Project) {
    editor.trim_start = project.trim_start;
    editor.trim_end = project.trim_end;
    editor.cuts = project.cuts;
    editor.strokes = project
        .strokes
        .into_iter()
        .map(|timed| EditorStroke {
            stroke: timed.stroke,
            start: timed.start,
            end: timed.end,
        })
        .collect();
    editor.selected = None;
    editor.selected_cut = None;
    editor.undo.clear();
    editor.redo.clear();
}

/// Ajusta un instante a los puntos cercanos (cabezal, bordes de trazo o corte,
/// recorte) dentro de una tolerancia en segundos.
fn snap_seconds(editor: &EditorState, value: f64, tolerance: f64) -> f64 {
    if tolerance <= 0.0 {
        return value;
    }
    let mut targets = vec![0.0, editor.trim_start, editor.trim_end, editor.playhead];
    for cut in &editor.cuts {
        targets.push(cut.start);
        targets.push(cut.end);
    }
    for timed in &editor.strokes {
        targets.push(timed.start);
        targets.push(timed.end);
    }
    targets
        .into_iter()
        .filter(|target| (target - value).abs() <= tolerance)
        .min_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()))
        .unwrap_or(value)
}

/// Divide en el cabezal los trazos que lo cruzan.
fn split_at_playhead(editor: &mut EditorState) {
    let at = editor.playhead;
    let crosses = |timed: &EditorStroke| timed.start + 0.05 < at && at + 0.05 < timed.end;
    if !editor.strokes.iter().any(crosses) {
        editor.status = Some((
            i18n::t("Nada que dividir en el cabezal").to_owned(),
            Instant::now(),
        ));
        return;
    }
    editor.status = Some((i18n::t("Trazo dividido").to_owned(), Instant::now()));
    push_undo(editor);
    let mut result = Vec::with_capacity(editor.strokes.len() + 2);
    for timed in editor.strokes.drain(..) {
        if crosses(&timed) {
            result.push(EditorStroke {
                stroke: timed.stroke.clone(),
                start: timed.start,
                end: at,
            });
            result.push(EditorStroke {
                stroke: timed.stroke,
                start: at,
                end: timed.end,
            });
        } else {
            result.push(timed);
        }
    }
    editor.strokes = result;
}
