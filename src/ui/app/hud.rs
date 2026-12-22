//! HUD flotante de grabación.

#[allow(unused_imports)]
use super::*;

/// Estado compartido del HUD flotante de grabación.
pub(super) struct HudShared {
    pub(super) shared: Arc<dyn RecordingBackend>,
    pub(super) finishing: AtomicBool,
    pub(super) stop_requested: AtomicBool,
    pub(super) pause_requested: AtomicBool,
    pub(super) marker_requested: AtomicBool,
    pub(super) excluded: AtomicBool,
    pub(super) stop_label: String,
}

pub(super) type HudState = Arc<HudShared>;

impl App {
    /// Ventana flotante con el tiempo de grabación y el botón de parada.
    ///
    /// Se excluye de la captura con `WDA_EXCLUDEFROMCAPTURE`: la ves tú, pero
    /// no queda en el video. `Alt+3` detiene la grabación igual que el botón.
    pub(super) fn show_recording_hud(&mut self, ctx: &egui::Context) {
        let Some(hud) = self.hud.clone() else {
            return;
        };
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1920.0, 1080.0));
        let size = egui::vec2(400.0, 58.0);
        let builder = egui::ViewportBuilder::default()
            .with_title(HUD_TITLE)
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size(size)
            .with_position(egui::pos2(
                (monitor.x - size.x) / 2.0,
                monitor.y - size.y - 56.0,
            ));
        let callback_hud = hud.clone();
        ctx.show_viewport_deferred(
            egui::ViewportId::from_hash_of("hud-grabacion"),
            builder,
            move |ctx, _class| Self::hud_ui(ctx, &callback_hud),
        );
        if hud.pause_requested.swap(false, Ordering::Relaxed) {
            self.toggle_pause();
        }
        if hud.marker_requested.swap(false, Ordering::Relaxed) {
            self.add_marker();
        }
        if hud.stop_requested.swap(false, Ordering::Relaxed) {
            self.stop_recording();
        }
    }

    /// Dibuja el HUD; se ejecuta dentro de su viewport diferido.
    fn hud_ui(ctx: &egui::Context, hud: &HudState) {
        let finishing = hud.finishing.load(Ordering::Relaxed);
        let shared = &hud.shared;
        let elapsed = shared.active_elapsed();
        let paused = shared.is_paused();
        let region = shared.region();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::panel())
                    .inner_margin(egui::Margin::symmetric(16.0, 11.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (dot_rect, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                    let time = ui.input(|i| i.time) as f32;
                    let pulse = (time * 2.5).sin() * 0.5 + 0.5;
                    if finishing || paused {
                        ui.painter()
                            .circle_filled(dot_rect.center(), 5.0, theme::amber());
                    } else {
                        ui.painter().circle_filled(
                            dot_rect.center(),
                            5.0,
                            theme::rec().gamma_multiply(0.55 + 0.45 * pulse),
                        );
                    }
                    if finishing {
                        ui.label(
                            i18n::rich_text("Procesando…")
                                .size(14.0)
                                .color(theme::text()),
                        );
                    } else {
                        ui.label(
                            i18n::rich_text(fmt_time(elapsed))
                                .font(FontId::monospace(22.0))
                                .color(theme::text()),
                        );
                        if paused {
                            ui.label(
                                i18n::rich_text("PAUSA")
                                    .font(FontId::monospace(10.5))
                                    .color(theme::amber()),
                            );
                        }
                        if let Some(region) = region {
                            ui.label(
                                i18n::rich_text(format!("{}×{}", region.width, region.height))
                                    .size(10.5)
                                    .color(theme::dim()),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !finishing {
                            if hud_stop_button(ui).clicked() {
                                hud.stop_requested.store(true, Ordering::Relaxed);
                            }
                            ui.add_space(2.0);
                            if hud_pause_button(ui, paused).clicked() {
                                hud.pause_requested.store(true, Ordering::Relaxed);
                            }
                            ui.add_space(2.0);
                            if hud_marker_button(ui).clicked() {
                                hud.marker_requested.store(true, Ordering::Relaxed);
                            }
                            ui.add_space(2.0);
                        }
                        hud_keycap(ui, &hud.stop_label);
                    });
                });
            });
        // El cronómetro cambia cada segundo; con 200 ms sobra.
        ctx.request_repaint_after(Duration::from_millis(200));
        if !hud.excluded.load(Ordering::Relaxed) {
            hud.excluded
                .store(exclude_from_capture(HUD_TITLE), Ordering::Relaxed);
        }
    }
}

fn hud_stop_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        Rounding::same(8.0),
        theme::rec().gamma_multiply(0.75 + 0.25 * hover),
    );
    painter.rect_filled(
        Rect::from_center_size(rect.center(), egui::vec2(9.0, 9.0)),
        Rounding::same(2.0),
        Color32::WHITE,
    );
    resp
}

fn hud_pause_button(ui: &mut egui::Ui, paused: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        Rounding::same(8.0),
        theme::card_hover().gamma_multiply(0.55 + 0.45 * hover),
    );
    let color = theme::amber();
    if paused {
        let center = rect.center();
        painter.add(egui::Shape::convex_polygon(
            vec![
                center + egui::vec2(-4.0, -6.0),
                center + egui::vec2(7.0, 0.0),
                center + egui::vec2(-4.0, 6.0),
            ],
            color,
            Stroke::NONE,
        ));
    } else {
        painter.rect_filled(
            Rect::from_center_size(rect.center() + egui::vec2(-3.5, 0.0), egui::vec2(4.0, 11.0)),
            Rounding::same(1.0),
            color,
        );
        painter.rect_filled(
            Rect::from_center_size(rect.center() + egui::vec2(3.5, 0.0), egui::vec2(4.0, 11.0)),
            Rounding::same(1.0),
            color,
        );
    }
    resp
}

fn hud_marker_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        Rounding::same(8.0),
        theme::card_hover().gamma_multiply(0.55 + 0.45 * hover),
    );
    let center = rect.center();
    let color = theme::teal();
    painter.line_segment(
        [
            center + egui::vec2(-4.0, -7.0),
            center + egui::vec2(-4.0, 8.0),
        ],
        Stroke::new(1.8_f32, color),
    );
    painter.add(egui::Shape::convex_polygon(
        vec![
            center + egui::vec2(-3.0, -7.0),
            center + egui::vec2(7.0, -4.0),
            center + egui::vec2(-3.0, -1.0),
        ],
        color,
        Stroke::NONE,
    ));
    resp
}

fn hud_keycap(ui: &mut egui::Ui, label: &str) {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::monospace(10.5), theme::muted());
    let size = galley.size() + egui::vec2(12.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        Rounding::same(5.0),
        theme::card(),
        Stroke::new(1.0_f32, theme::line()),
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, theme::muted());
}
