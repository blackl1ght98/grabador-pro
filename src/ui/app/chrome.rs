//! Cabecera, pie y estado de la ventana principal.

#[allow(unused_imports)]
use super::*;

impl App {
    pub(super) fn notice(&self, ui: &mut egui::Ui) {
        let Some((message, time)) = &self.notice else {
            return;
        };
        if time.elapsed() > Duration::from_secs(5) {
            return;
        }
        ui.horizontal(|ui| {
            ui.label(
                i18n::rich_text(message.as_str())
                    .size(11.5)
                    .color(theme::teal()),
            );
        });
    }
    pub(super) fn header(&self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::hover());
            let center = rect.center();
            ui.painter().circle_filled(center, 9.0, theme::rec());
            ui.painter().circle_filled(center, 3.6, theme::text());
            ui.add_space(4.0);
            ui.label(i18n::rich_text("Grabador").size(20.0).color(theme::text()));
            ui.label(i18n::rich_text("Pro").size(20.0).color(theme::muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::gear_button(ui, self.settings_open).clicked() {
                    *action = Some(Action::OpenSettings);
                }
                ui.add_space(8.0);
                self.status_pill(ui);
            });
        });
    }
    pub(super) fn status_pill(&self, ui: &mut egui::Ui) {
        let (label, color) = if self.selector.is_some() || self.screenshot_session.is_some() {
            ("Seleccionando zona", theme::teal())
        } else {
            match &self.phase {
                Phase::Idle => ("Listo", theme::teal()),
                Phase::Countdown { .. } => ("Cuenta atrás", theme::amber()),
                Phase::Recording { .. } => ("Grabando", theme::rec()),
                Phase::Finalizing { .. } => ("Procesando", theme::amber()),
                Phase::Saved { .. } => ("Guardado", theme::teal()),
                Phase::Failed { .. } => ("Error", theme::rec()),
            }
        };
        widgets::pill(ui, label, theme::text(), Some(color));
    }
    pub(super) fn footer(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        self.notice(ui);
        match &self.phase {
            Phase::Saved { path, warning } => {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter()
                        .circle_filled(rect.center(), 4.0, theme::teal());
                    ui.label(i18n::rich_text("Guardado").size(12.0).color(theme::teal()));
                    ui.label(
                        i18n::rich_text(shorten_path(path))
                            .font(FontId::monospace(11.5))
                            .color(theme::muted()),
                    );
                    if let Some(warning) = warning {
                        ui.label(
                            i18n::rich_text("con advertencias")
                                .size(11.5)
                                .color(theme::amber()),
                        )
                        .on_hover_text(warning.as_str());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::accent_button(ui, "Nueva grabación", true).clicked() {
                            *action = Some(Action::NewRecording);
                        }
                        if widgets::ghost_button(ui, "Abrir carpeta", true).clicked()
                            && let Some(dir) = path.parent()
                        {
                            *action = Some(Action::OpenFolder(dir.to_path_buf()));
                        }
                    });
                });
            }
            Phase::Failed { message } => {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, theme::rec());
                    ui.label(i18n::rich_text(message).size(12.0).color(theme::rec()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_button(ui, "Volver", true).clicked() {
                            *action = Some(Action::NewRecording);
                        }
                    });
                });
            }
            Phase::Recording { session, .. } => {
                ui.horizontal(|ui| {
                    ui.label(
                        i18n::rich_text("Grabando en")
                            .size(11.5)
                            .color(theme::muted()),
                    );
                    ui.label(
                        i18n::rich_text(shorten_path(session.output_path()))
                            .font(FontId::monospace(11.0))
                            .color(theme::dim()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.capture_audio {
                            widgets::pill(
                                ui,
                                "audio del sistema",
                                theme::muted(),
                                Some(theme::teal()),
                            );
                        }
                    });
                });
            }
            _ => {
                ui.horizontal(|ui| {
                    if self.screenshot_session.is_some() || self.selector.is_some() {
                        ui.label(
                            i18n::rich_text("Selecciona la zona en pantalla · Esc cancela")
                                .size(11.5)
                                .color(theme::dim()),
                        );
                    } else {
                        ui.label(
                            i18n::rich_text("Listo para grabar · MP4 con H.264 y AAC")
                                .size(11.5)
                                .color(theme::dim()),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            i18n::rich_text(shorten_path(&self.output_dir))
                                .font(FontId::monospace(11.0))
                                .color(theme::dim()),
                        );
                    });
                });
            }
        }
    }
}

impl App {
    /// Aviso de grabaciones interrumpidas con opción de conservarlas.
    pub(super) fn recovery_banner(&mut self, ui: &mut egui::Ui) {
        if self.recoverable.is_empty() {
            return;
        }
        let mut keep: Option<PathBuf> = None;
        let mut discard: Option<PathBuf> = None;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                ui.painter()
                    .circle_filled(rect.center(), 4.0, theme::amber());
                ui.label(
                    i18n::rich_text("Grabación interrumpida")
                        .size(13.5)
                        .color(theme::text()),
                );
            });
            ui.label(
                i18n::rich_text(
                    "La app se cerró sin terminar de guardar. El archivo puede estar incompleto.",
                )
                .size(11.0)
                .color(theme::dim()),
            );
            for path in &self.recoverable {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(path.file_name().unwrap_or_default().to_string_lossy())
                            .font(FontId::monospace(10.5))
                            .color(theme::muted()),
                    );
                    if widgets::ghost_button(ui, "Conservar", true).clicked() {
                        keep = Some(path.clone());
                    }
                    if widgets::ghost_button(ui, "Descartar", true).clicked() {
                        discard = Some(path.clone());
                    }
                });
            }
        });

        if let Some(path) = keep {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .replace(".grabando.mp4", " (recuperado).mp4");
            let target = path.with_file_name(name);
            match std::fs::rename(&path, &target) {
                Ok(()) => {
                    let target_name = target
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    self.notice = Some((
                        i18n::tr_args("Guardado como {}", &[&target_name]),
                        Instant::now(),
                    ));
                }
                Err(error) => self.notice = Some((format!("{error}"), Instant::now())),
            }
            self.recoverable = find_recoverable(&self.output_dir);
        }
        if let Some(path) = discard {
            let _ = std::fs::remove_file(&path);
            self.recoverable = find_recoverable(&self.output_dir);
        }
    }
}
