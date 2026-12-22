//! Transporte de grabación (grabar, pausar, detener).

#[allow(unused_imports)]
use super::*;

impl App {
    pub(super) fn transport(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        if matches!(self.phase, Phase::Recording { .. })
            && self
                .recording_backend()
                .is_some_and(|backend| backend.annotation_enabled())
        {
            self.annotation_toolbar(ui);
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            if self.screenshot_session.is_some() {
                ui.add_space(24.0);
                ui.spinner();
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    ui.add_space(12.0);
                    ui.label(
                        i18n::rich_text("Preparando la zona…")
                            .size(17.0)
                            .color(theme::text()),
                    );
                    ui.label(
                        i18n::rich_text("capturando la pantalla")
                            .size(12.0)
                            .color(theme::muted()),
                    );
                });
                return;
            }
            match &self.phase {
                Phase::Recording { session, .. } => {
                    let paused = session.backend().is_paused();
                    let annotating = session.backend().annotation_enabled();
                    if widgets::record_button(ui, true, true).clicked() {
                        *action = Some(Action::Stop);
                    }
                    ui.add_space(8.0);
                    if widgets::ghost_button(ui, if paused { "Reanudar" } else { "Pausar" }, true)
                        .clicked()
                    {
                        *action = Some(Action::TogglePause);
                    }
                    ui.add_space(6.0);
                    if widgets::ghost_button(ui, "Marcador", true).clicked() {
                        *action = Some(Action::Marker);
                    }
                    ui.add_space(6.0);
                    if widgets::ghost_button(
                        ui,
                        if annotating { "Anotando" } else { "Anotar" },
                        true,
                    )
                    .clicked()
                    {
                        *action = Some(Action::ToggleAnnotation);
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            i18n::rich_text(if paused {
                                "Grabación en pausa"
                            } else {
                                "Detener grabación"
                            })
                            .size(17.0)
                            .color(theme::text()),
                        );
                        ui.label(
                            i18n::rich_text(if paused {
                                "pulsa Reanudar para continuar"
                            } else {
                                "el video se guarda al detener"
                            })
                            .size(12.0)
                            .color(theme::muted()),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    i18n::rich_text(fmt_time(session.backend().active_elapsed()))
                                        .font(FontId::monospace(30.0))
                                        .color(theme::text()),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                widgets::pill(
                                    ui,
                                    &format!("{:.0} fps", self.measured_fps),
                                    theme::muted(),
                                    Some(theme::teal()),
                                );
                                widgets::pill(ui, &fmt_bytes(self.file_size), theme::muted(), None);
                                if !self.markers.is_empty() {
                                    let count = self.markers.len().to_string();
                                    widgets::pill(
                                        ui,
                                        &i18n::tr_args("{} marcadores", &[&count]),
                                        theme::muted(),
                                        Some(theme::amber()),
                                    );
                                }
                                if paused {
                                    widgets::pill(
                                        ui,
                                        "en pausa",
                                        theme::muted(),
                                        Some(theme::amber()),
                                    );
                                }
                            });
                        });
                    });
                }
                Phase::Countdown { .. } => {
                    if widgets::record_button(ui, false, true).clicked() {
                        *action = Some(Action::CancelCountdown);
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            i18n::rich_text("Comenzando…")
                                .size(17.0)
                                .color(theme::text()),
                        );
                        ui.label(
                            i18n::rich_text("pulsa el botón para cancelar")
                                .size(12.0)
                                .color(theme::muted()),
                        );
                    });
                }
                Phase::Finalizing { .. } => {
                    ui.add_space(24.0);
                    ui.spinner();
                    ui.add_space(24.0);
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            i18n::rich_text("Procesando video…")
                                .size(17.0)
                                .color(theme::text()),
                        );
                        ui.label(
                            i18n::rich_text("cerrando el archivo MP4")
                                .size(12.0)
                                .color(theme::muted()),
                        );
                    });
                }
                _ => {
                    if widgets::record_button(ui, false, true).clicked() {
                        *action = Some(Action::Start);
                    }
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.label(
                            i18n::rich_text("Grabar pantalla")
                                .size(17.0)
                                .color(theme::text()),
                        );
                        ui.label(
                            i18n::rich_text(match self.region {
                                Some(_) => "solo la zona elegida · cuenta atrás de 3 s",
                                None => "cuenta atrás de 3 segundos",
                            })
                            .size(12.0)
                            .color(theme::muted()),
                        );
                    });
                }
            }
        });
    }
}
