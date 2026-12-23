//! Panel de captura: pantalla, zona o ventana.

#[allow(unused_imports)]
use super::*;

impl App {
    /// Zona inicial (centrada) para escribir coordenadas sin arrastrar.
    pub(super) fn default_region(&self) -> Region {
        let (screen_width, screen_height) = self
            .monitors
            .get(self.monitor_index)
            .map(|monitor| (monitor.width, monitor.height))
            .unwrap_or((1920, 1080));
        let width = 640.min(screen_width.saturating_sub(2)) & !1;
        let height = 480.min(screen_height.saturating_sub(2)) & !1;
        Region {
            x: ((screen_width - width) / 2) & !1,
            y: ((screen_height - height) / 2) & !1,
            width,
            height,
        }
        .clamp_to(screen_width, screen_height)
    }
    /// Modo de captura actual: pantalla completa, zona o ventana.
    pub(super) fn area_mode(&self) -> AreaMode {
        self.capture_mode
    }
    /// Reenumera las ventanas capturables (como mucho cada 2 s).
    pub(super) fn refresh_windows(&mut self) {
        if self.last_window_refresh.elapsed() < Duration::from_secs(2)
            && !self.window_list.is_empty()
        {
            return;
        }
        self.last_window_refresh = Instant::now();
        self.window_list = self.window_catalog.list();
    }
    /// Busca una ventana capturable por su título exacto.
    pub(super) fn find_window_by_title(&self, title: &str) -> Option<WindowTarget> {
        self.window_catalog
            .list()
            .into_iter()
            .find(|entry| entry.title == title)
            .map(|entry| WindowTarget {
                hwnd: entry.hwnd,
                title: entry.title,
            })
    }
    pub(super) fn window_selector(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            widgets::field_label(ui, "Ventana a capturar");
            if widgets::ghost_button(ui, "Actualizar lista", true).clicked() {
                self.last_window_refresh = Instant::now()
                    .checked_sub(Duration::from_secs(60))
                    .unwrap_or_else(Instant::now);
            }
        });
        self.refresh_windows();
        let selected = self
            .window_target
            .as_ref()
            .map(|target| target.title.clone())
            .unwrap_or_else(|| i18n::t("Elige una ventana…").to_owned());
        let mut clicked: Option<WindowEntry> = None;
        egui::ComboBox::from_id_salt("selector-ventana")
            .width(ui.available_width() - 4.0)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if self.window_list.is_empty() {
                    ui.label(
                        i18n::rich_text("No hay ventanas disponibles.")
                            .size(11.0)
                            .color(theme::dim()),
                    );
                }
                for entry in &self.window_list {
                    let chosen = self
                        .window_target
                        .as_ref()
                        .is_some_and(|target| target.hwnd == entry.hwnd);
                    let label = if entry.minimized {
                        format!("{} · {}", entry.title, i18n::t("minimizada"))
                    } else {
                        entry.title.clone()
                    };
                    if ui.selectable_label(chosen, label).clicked() {
                        clicked = Some(entry.clone());
                    }
                }
            });
        if let Some(entry) = clicked {
            self.window_target = Some(WindowTarget {
                hwnd: entry.hwnd,
                title: entry.title,
            });
            self.save_config();
        }
    }
    /// Opciones de captura, ahora en el panel principal (fuera de Ajustes).
    /// Devuelve la altura ocupada para que la vista previa se ajuste.
    pub(super) fn capture_panel(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) -> f32 {
        let selecting = self.screenshot_session.is_some() || self.selector.is_some();
        let locked = matches!(
            self.phase,
            Phase::Countdown { .. } | Phase::Recording { .. } | Phase::Finalizing { .. }
        ) || selecting;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(i18n::rich_text("Captura").size(14.0).color(theme::text()));
                if locked {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            i18n::rich_text("bloqueado al grabar")
                                .size(11.0)
                                .color(theme::amber()),
                        );
                    });
                }
            });
            ui.add_space(4.0);
            ui.add_enabled_ui(!locked, |ui| {
                ui.columns(4, |columns| {
                    // Pantalla
                    {
                        let ui = &mut columns[0];
                        widgets::field_label(ui, "Pantalla");
                        let previous_monitor = self.monitor_index;
                        egui::ComboBox::from_id_salt("selector-pantalla")
                            .width(ui.available_width() - 4.0)
                            .selected_text(
                                self.monitors
                                    .get(self.monitor_index)
                                    .map(MonitorInfo::label)
                                    .unwrap_or_else(|| i18n::t("Pantalla principal").to_owned()),
                            )
                            .show_ui(ui, |ui| {
                                for (index, monitor) in self.monitors.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.monitor_index,
                                        index,
                                        monitor.label(),
                                    );
                                }
                            });
                        if self.monitor_index != previous_monitor {
                            *action = Some(Action::ClearRegion);
                        }
                    }
                    // Área
                    {
                        let ui = &mut columns[1];
                        widgets::field_label(ui, "Área");
                        let mut mode = self.area_mode();
                        if widgets::segmented(
                            ui,
                            "area",
                            &mut mode,
                            &[
                                (AreaMode::Screen, "Pantalla"),
                                (AreaMode::Region, "Zona"),
                                (AreaMode::Window, "Ventana"),
                            ],
                        ) {
                            self.capture_mode = mode;
                            match mode {
                                AreaMode::Screen => {
                                    self.region = None;
                                    self.window_target = None;
                                    self.save_config();
                                }
                                AreaMode::Region => {
                                    self.window_target = None;
                                    if self.region.is_none() {
                                        self.region = Some(self.default_region());
                                    }
                                    self.save_config();
                                }
                                AreaMode::Window => {
                                    self.region = None;
                                    self.refresh_windows();
                                    self.save_config();
                                }
                            }
                        }
                        if mode == AreaMode::Region {
                            ui.add_space(4.0);
                            match self.region {
                                Some(region) => {
                                    ui.label(
                                        i18n::rich_text(format!(
                                            "{} × {} en ({}, {})",
                                            region.width, region.height, region.x, region.y
                                        ))
                                        .font(FontId::monospace(10.5))
                                        .color(theme::muted()),
                                    );
                                }
                                None => {
                                    ui.label(
                                        i18n::rich_text("Arrastra sobre la pantalla.")
                                            .size(10.5)
                                            .color(theme::dim()),
                                    );
                                }
                            }
                            if let Some(mut region) = self.region {
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    ui.label(i18n::rich_text("X").size(10.5).color(theme::dim()));
                                    ui.add(egui::DragValue::new(&mut region.x).speed(1));
                                    ui.label(i18n::rich_text("Y").size(10.5).color(theme::dim()));
                                    ui.add(egui::DragValue::new(&mut region.y).speed(1));
                                });
                                ui.horizontal(|ui| {
                                    ui.label(i18n::rich_text("A").size(10.5).color(theme::dim()));
                                    ui.add(
                                        egui::DragValue::new(&mut region.width)
                                            .speed(1)
                                            .range(2..=u32::MAX),
                                    );
                                    ui.label(i18n::rich_text("L").size(10.5).color(theme::dim()));
                                    ui.add(
                                        egui::DragValue::new(&mut region.height)
                                            .speed(1)
                                            .range(2..=u32::MAX),
                                    );
                                });
                                let (screen_width, screen_height) = self
                                    .monitors
                                    .get(self.monitor_index)
                                    .map(|monitor| (monitor.width, monitor.height))
                                    .unwrap_or((1920, 1080));
                                let clamped = region.clamp_to(screen_width, screen_height);
                                if Some(clamped) != self.region {
                                    self.region = Some(clamped);
                                    self.save_config();
                                }
                            }
                            ui.add_space(3.0);
                            ui.horizontal(|ui| {
                                if widgets::ghost_button(ui, "Elegir zona…", true).clicked() {
                                    *action = Some(Action::StartRegionPicker);
                                }
                                if self.region.is_none()
                                    && widgets::ghost_button(ui, "Introducir valores", true)
                                        .clicked()
                                {
                                    self.region = Some(self.default_region());
                                    self.save_config();
                                }
                            });
                        }
                    }
                    // Fotogramas por segundo
                    {
                        let ui = &mut columns[2];
                        widgets::field_label(ui, "Fotogramas por segundo");
                        let mut fps = self.fps;
                        if widgets::segmented(
                            ui,
                            "fps",
                            &mut fps,
                            &[(30u32, "30 fps"), (60u32, "60 fps")],
                        ) {
                            self.fps = fps;
                            self.save_config();
                        }
                    }
                    // Calidad
                    {
                        let ui = &mut columns[3];
                        widgets::field_label(ui, "Calidad");
                        let mut quality = self.quality;
                        let options = Quality::ALL.map(|q| (q, q.label()));
                        if widgets::segmented(ui, "calidad", &mut quality, &options) {
                            self.quality = quality;
                            self.save_config();
                        }
                        ui.add_space(4.0);
                        ui.label(
                            i18n::rich_text(format!(
                                "≈ {:.0} Mbps · MP4 H.264",
                                self.effective_bitrate() as f64 / 1_000_000.0
                            ))
                            .size(10.5)
                            .color(theme::dim()),
                        );
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(i18n::rich_text("Webcam").size(13.0).color(theme::text()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut on = self.webcam;
                        widgets::toggle(ui, &mut on);
                        if on != self.webcam {
                            self.webcam = on;
                            self.save_config();
                        }
                        ui.add_space(8.0);
                        if widgets::ghost_button(ui, "Probar", true).clicked() {
                            self.camera_names = self.cameras.list();
                            let message = match self.cameras.probe() {
                                Ok(message) => message,
                                Err(error) => format!("{error:#}"),
                            };
                            self.notice = Some((message, Instant::now()));
                        }
                        ui.add_space(8.0);
                        for (label, position) in [
                            ("↖", crate::domain::webcam::WEBCAM_TOP_LEFT),
                            ("↗", crate::domain::webcam::WEBCAM_TOP_RIGHT),
                            ("↙", crate::domain::webcam::WEBCAM_BOTTOM_LEFT),
                            ("↘", crate::domain::webcam::WEBCAM_BOTTOM_RIGHT),
                        ] {
                            let selected = self.webcam_position == position;
                            if ui.selectable_label(selected, label).clicked() {
                                self.webcam_position = position;
                                if let Some(backend) = self.recording_backend() {
                                    backend.set_webcam_position(position);
                                }
                                self.save_config();
                            }
                        }
                    });
                });
                let camera_list = if self.camera_names.is_empty() {
                    i18n::t("No se detectan cámaras").to_owned()
                } else {
                    self.camera_names.join(" · ")
                };
                ui.label(i18n::rich_text(camera_list).size(10.5).color(theme::dim()));
                if self.webcam {
                    ui.label(
                        i18n::rich_text("Superpone la cámara en la esquina inferior derecha.")
                            .size(11.0)
                            .color(theme::dim()),
                    );
                }
                if self.area_mode() == AreaMode::Window {
                    ui.add_space(6.0);
                    self.window_selector(ui);
                }
            });
        })
    }
}
