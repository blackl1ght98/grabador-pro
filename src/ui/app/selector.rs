//! Selector de zona a pantalla completa.

#[allow(unused_imports)]
use super::*;

/// Estado del selector de zona. Ocupa la ventana principal en modo
/// pantalla completa mientras dura la selección y la cuenta atrás.
pub(super) struct SelectorState {
    texture: egui::TextureHandle,
    pub(super) stage: OverlayStage,
    drag_start: Option<egui::Pos2>,
    drag_end: Option<egui::Pos2>,
    selection: Option<Rect>,
    pending: Option<Region>,
    /// `Some(Some(zona))` confirmado, `Some(None)` cancelado.
    result: Option<Option<Region>>,
}

#[derive(Clone, Copy)]
pub(super) enum OverlayStage {
    Selecting,
    /// Cuenta atrás a pantalla completa antes de empezar a grabar.
    Countdown {
        started: Instant,
        region: Region,
    },
}

impl SelectorState {
    pub(super) fn new(texture: egui::TextureHandle) -> Self {
        Self {
            texture,
            stage: OverlayStage::Selecting,
            drag_start: None,
            drag_end: None,
            selection: None,
            pending: None,
            result: None,
        }
    }
}

impl App {
    /// La ventana principal pasa a ocupar toda la pantalla para elegir zona.
    ///
    /// No se marca como always-on-top: en Windows esa combinación con
    /// fullscreen deja de repintar la ventana (eframe/glow) y el selector se
    /// quedaría congelado.
    pub(super) fn enter_selector_fullscreen(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Devuelve la ventana principal a su estado normal.
    pub(super) fn leave_selector_fullscreen(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
        set_main_window_capture_affinity(false);
    }
    /// Selector de zona a pantalla completa sobre la propia ventana.
    pub(super) fn selector_screen(&mut self, ctx: &egui::Context) {
        let countdown = self.countdown();
        let Some(overlay) = self.selector.as_mut() else {
            return;
        };
        let (screen_width, screen_height) = self
            .monitors
            .get(self.monitor_index)
            .map(|monitor| (monitor.width, monitor.height))
            .unwrap_or((1920, 1080));

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::BLACK))
            .show(ctx, |ui| {
                let screen = ui.max_rect();

                match overlay.stage {
                    OverlayStage::Selecting => {
                        let response = ui.interact(
                            screen,
                            ui.id().with("selector-zona-arrastre"),
                            Sense::click_and_drag(),
                        );
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);

                        if response.drag_started() {
                            // `press_origin` es donde se pulsó de verdad: egui
                            // solo marca el inicio cuando el puntero ya se ha
                            // movido, y eso recortaría la zona elegida.
                            overlay.drag_start = ui
                                .input(|i| i.pointer.press_origin())
                                .or(response.interact_pointer_pos());
                            overlay.drag_end = response.interact_pointer_pos();
                        } else if response.dragged() {
                            overlay.drag_end = response.interact_pointer_pos();
                        }

                        if let (Some(from), Some(to)) = (overlay.drag_start, overlay.drag_end) {
                            let selection = Rect::from_two_pos(from, to).intersect(screen);
                            if selection.width() >= 8.0 && selection.height() >= 8.0 {
                                overlay.selection = Some(selection);
                                overlay.pending = Some(region_from_selection(
                                    selection,
                                    screen,
                                    screen_width,
                                    screen_height,
                                ));
                            } else {
                                overlay.selection = None;
                                overlay.pending = None;
                            }
                        }

                        if response.drag_stopped()
                            && let Some(region) = overlay.pending
                        {
                            overlay.stage = OverlayStage::Countdown {
                                started: Instant::now(),
                                region,
                            };
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Escape))
                            || response.secondary_clicked()
                        {
                            overlay.result = Some(None);
                        }
                    }
                    OverlayStage::Countdown { started, region } => {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            overlay.result = Some(None);
                        }
                        if started.elapsed() >= countdown {
                            overlay.result = Some(Some(region));
                        }
                    }
                }

                let painter = ui.painter();
                let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(overlay.texture.id(), screen, uv, Color32::WHITE);
                painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(5, 8, 12, 165));

                if let Some(selection) = overlay.selection {
                    painter.with_clip_rect(selection).image(
                        overlay.texture.id(),
                        screen,
                        uv,
                        Color32::WHITE,
                    );
                    painter.rect(
                        selection,
                        Rounding::same(2.0),
                        Color32::TRANSPARENT,
                        Stroke::new(1.5_f32, theme::teal()),
                    );
                    if let Some(region) = overlay.pending {
                        let (anchor, align) = if selection.top() > screen.top() + 48.0 {
                            (
                                egui::pos2(selection.center().x, selection.top() - 8.0),
                                Align2::CENTER_BOTTOM,
                            )
                        } else {
                            (
                                egui::pos2(selection.center().x, selection.bottom() + 8.0),
                                Align2::CENTER_TOP,
                            )
                        };
                        overlay_chip(
                            painter,
                            anchor,
                            align,
                            &format!("{} × {}", region.width, region.height),
                            None,
                        );
                    }
                }

                match overlay.stage {
                    OverlayStage::Selecting => {
                        let hint = Rect::from_center_size(
                            egui::pos2(screen.center().x, screen.top() + 46.0),
                            egui::vec2(440.0, 36.0),
                        );
                        painter.rect_filled(
                            hint,
                            Rounding::same(18.0),
                            Color32::from_rgba_unmultiplied(10, 14, 20, 225),
                        );
                        painter.text(
                            hint.center(),
                            Align2::CENTER_CENTER,
                            i18n::t("Arrastra para elegir la zona · Esc para cancelar"),
                            FontId::proportional(13.0),
                            OVERLAY_TEXT,
                        );
                    }
                    OverlayStage::Countdown { started, .. } => {
                        let remaining = countdown.saturating_sub(started.elapsed());
                        let number = (remaining.as_secs_f32().ceil() as i32).max(1);
                        painter.circle_filled(
                            screen.center(),
                            92.0,
                            Color32::from_rgba_unmultiplied(5, 8, 12, 200),
                        );
                        painter.text(
                            screen.center() - egui::vec2(0.0, 12.0),
                            Align2::CENTER_CENTER,
                            number.to_string(),
                            FontId::monospace(120.0),
                            OVERLAY_TEXT,
                        );
                        painter.text(
                            screen.center() + egui::vec2(0.0, 58.0),
                            Align2::CENTER_CENTER,
                            i18n::t("La grabación comienza · Esc para cancelar"),
                            FontId::proportional(13.0),
                            OVERLAY_MUTED,
                        );
                    }
                }
            });

        if overlay.result.is_some() {
            // Nunca debe quedar en el video: la ventana ya está excluida de la
            // captura y la grabación empieza al salir del selector.
            let result = overlay.result;
            self.selector = None;
            self.leave_selector_fullscreen(ctx);
            if let Some(region) = result.flatten() {
                self.region = Some(region);
                self.preview_texture = None;
                self.level_smooth = 0.0;
                // La ventana se aparta mientras dura la grabación; vuelve al
                // guardar el video.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                self.minimized_while_recording = true;
                self.begin_recording();
            }
        }
    }
}

pub(super) fn overlay_chip(
    painter: &egui::Painter,
    anchor: egui::Pos2,
    align: Align2,
    text: &str,
    dot: Option<Color32>,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::monospace(12.0), OVERLAY_TEXT);
    let mut size = galley.size() + egui::vec2(20.0, 9.0);
    if dot.is_some() {
        size.x += 10.0;
    }
    let offset = if align == Align2::RIGHT_TOP {
        egui::vec2(-size.x, 0.0)
    } else if align == Align2::CENTER_BOTTOM {
        egui::vec2(-size.x / 2.0, -size.y)
    } else if align == Align2::CENTER_TOP {
        egui::vec2(-size.x / 2.0, 0.0)
    } else {
        egui::Vec2::ZERO
    };
    let rect = Rect::from_min_size(anchor + offset, size);
    painter.rect_filled(
        rect,
        Rounding::same(size.y / 2.0),
        Color32::from_rgba_unmultiplied(5, 8, 12, 180),
    );
    let mut x = rect.left() + 10.0;
    if let Some(color) = dot {
        painter.circle_filled(egui::pos2(x + 3.0, rect.center().y), 3.5, color);
        x += 10.0;
    }
    painter.galley(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        OVERLAY_TEXT,
    );
}

/// Traduce un rectángulo de la vista previa a píxeles del monitor.
fn region_from_selection(
    selection: Rect,
    image: Rect,
    screen_width: u32,
    screen_height: u32,
) -> Region {
    let scale_x = screen_width as f32 / image.width();
    let scale_y = screen_height as f32 / image.height();
    let x = ((selection.left() - image.left()) * scale_x)
        .round()
        .max(0.0) as u32;
    let y = ((selection.top() - image.top()) * scale_y).round().max(0.0) as u32;
    let width = (selection.width() * scale_x).round() as u32;
    let height = (selection.height() * scale_y).round() as u32;
    Region {
        x,
        y,
        width,
        height,
    }
    .clamp_to(screen_width, screen_height)
}
