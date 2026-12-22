//! Ventana de ajustes con pestañas.

#[allow(unused_imports)]
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsTab {
    General,
    Audio,
    Atajo,
    Historial,
    Actualizaciones,
}

impl App {
    pub(super) fn settings_window(&mut self, ui: &mut egui::Ui) {
        let selecting = self.screenshot_session.is_some() || self.selector.is_some();
        let locked = matches!(
            self.phase,
            Phase::Countdown { .. } | Phase::Recording { .. } | Phase::Finalizing { .. }
        ) || selecting;
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            // Navegación lateral
            ui.allocate_ui_with_layout(
                egui::vec2(168.0, height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.add_space(6.0);
                    let tabs = [
                        (SettingsTab::General, "General"),
                        (SettingsTab::Audio, "Audio"),
                        (SettingsTab::Atajo, "Atajos"),
                        (SettingsTab::Historial, "Historial"),
                        (SettingsTab::Actualizaciones, "Actualizaciones"),
                    ];
                    for (tab, label) in tabs {
                        if nav_item(ui, self.settings_tab == tab, label).clicked() {
                            self.settings_tab = tab;
                        }
                    }
                    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                        ui.add_space(6.0);
                        ui.label(
                            i18n::rich_text(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .size(10.0)
                                .color(theme::dim()),
                        );
                    });
                },
            );
            // Separador vertical de altura completa
            let (line_rect, _) = ui.allocate_exact_size(egui::vec2(9.0, height), Sense::hover());
            ui.painter().vline(
                line_rect.center().x,
                line_rect.y_range(),
                Stroke::new(1.0_f32, theme::line()),
            );
            // Panel de contenido
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), height),
                Layout::top_down(Align::Min),
                |ui| {
                    let (title, subtitle) = match self.settings_tab {
                        SettingsTab::General => ("General", "Sistema, grabación y destino"),
                        SettingsTab::Audio => ("Audio", "Sonido del sistema y micrófono"),
                        SettingsTab::Atajo => ("Atajos", "Combinaciones globales"),
                        SettingsTab::Historial => ("Historial", "Grabaciones recientes"),
                        SettingsTab::Actualizaciones => {
                            ("Actualizaciones", "Versión instalada y novedades")
                        }
                    };
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(i18n::rich_text(title).size(18.0).color(theme::text()));
                            ui.label(i18n::rich_text(subtitle).size(11.0).color(theme::muted()));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::accent_button(ui, "Cerrar", true).clicked() {
                                self.settings_open = false;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    widgets::hairline(ui);
                    ui.add_space(6.0);
                    self.notice(ui);
                    if locked {
                        ui.label(
                            i18n::rich_text("Los ajustes están bloqueados mientras se graba.")
                                .size(11.0)
                                .color(theme::amber()),
                        );
                        ui.add_space(6.0);
                    }
                    ui.add_enabled_ui(!locked, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                   if self.settings_tab == SettingsTab::General {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Sistema");
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(i18n::rich_text("Iniciar con Windows").size(13.0).color(theme::text()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut on = self.autostart;
                                widgets::toggle(ui, &mut on);
                                if on != self.autostart {
                                    match self.autostart_service.set_enabled(on) {
                                        Ok(()) => {
                                            self.autostart = on;
                                            self.save_config();
                                        }
                                        Err(error) => self.notice = Some((error, Instant::now())),
                                    }
                                }
                            });
                        });
                        ui.label(i18n::rich_text("Se abre automáticamente al iniciar sesión.").size(11.0).color(theme::dim()));
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.label(i18n::rich_text("Minimizar a la bandeja").size(13.0).color(theme::text()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut on = self.minimize_to_tray;
                                widgets::toggle(ui, &mut on);
                                if on != self.minimize_to_tray {
                                    self.minimize_to_tray = on;
                                    self.tray.set_enabled(on);
                                    self.save_config();
                                }
                            });
                        });
                        ui.label(i18n::rich_text("Al minimizar, la ventana se oculta junto al reloj.").size(11.0).color(theme::dim()));

                        ui.add_space(12.0);
                        widgets::hairline(ui);
                        ui.add_space(12.0);

                        widgets::section_title(ui, "Grabación");
                        ui.add_space(6.0);
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            ui.label(i18n::rich_text("Cuenta atrás").size(12.0).color(theme::text()));
                            changed |= ui.add(egui::DragValue::new(&mut self.countdown_seconds).speed(1).range(0..=10)).changed();
                            ui.label(i18n::rich_text("segundos · 0 = inmediato").size(11.0).color(theme::dim()));
                        });
                        ui.horizontal(|ui| {
                            ui.label(i18n::rich_text("Detener a los").size(12.0).color(theme::text()));
                            changed |= ui.add(egui::DragValue::new(&mut self.max_minutes).speed(1).range(0..=600)).changed();
                            ui.label(i18n::rich_text("minutos · 0 = sin límite").size(11.0).color(theme::dim()));
                        });
                        ui.horizontal(|ui| {
                            ui.label(i18n::rich_text("Detener al llegar a").size(12.0).color(theme::text()));
                            changed |= ui.add(egui::DragValue::new(&mut self.max_megabytes).speed(5).range(0..=100_000)).changed();
                            ui.label(i18n::rich_text("MB · 0 = sin límite").size(11.0).color(theme::dim()));
                        });
                        if changed {
                            self.save_config();
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                i18n::rich_text("Resaltar clics")
                                    .size(13.0)
                                    .color(theme::text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut on = self.highlight_clicks;
                                widgets::toggle(ui, &mut on);
                                if on != self.highlight_clicks {
                                    self.highlight_clicks = on;
                                    self.save_config();
                                }
                            });
                        });
                        ui.label(
                            i18n::rich_text("Dibuja un anillo al hacer clic durante la grabación.")
                                .size(11.0)
                                .color(theme::dim()),
                        );

                        ui.add_space(12.0);
                        widgets::hairline(ui);
                        ui.add_space(12.0);

                        widgets::section_title(ui, "Destino");
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(i18n::rich_text("Carpeta de grabaciones").size(11.5).color(theme::muted()));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::ghost_button(ui, "Cambiar carpeta…", true).clicked()
                                    && let Some(folder) = rfd::FileDialog::new()
                                        .set_directory(&self.output_dir)
                                        .pick_folder()
                                {
                                    self.output_dir = folder;
                                    self.save_config();
                                }
                            });
                        });
                        ui.label(i18n::rich_text(shorten_path(&self.output_dir)).font(FontId::monospace(11.0)).color(theme::muted()));
                        ui.add_space(8.0);
                        widgets::field_label(ui, "Plantilla del nombre");
                        let template = ui.add(
                            egui::TextEdit::singleline(&mut self.filename_template)
                                .desired_width(f32::INFINITY)
                                .hint_text("Grabacion {fecha} {hora}"),
                        );
                        ui.label(i18n::rich_text("Admite {fecha} y {hora} (o {date} y {time}).").size(10.5).color(theme::dim()));
                        if template.lost_focus() {
                            self.save_config();
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(i18n::rich_text("Próximo archivo").size(11.0).color(theme::muted()));
                            ui.label(i18n::rich_text(self.next_filename()).font(FontId::monospace(11.0)).color(theme::dim()));
                        });
                    });
                  }
                   if self.settings_tab == SettingsTab::Audio {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Audio");
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                i18n::rich_text("Audio del sistema")
                                    .size(13.5)
                                    .color(theme::text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut on = self.capture_audio;
                                widgets::toggle(ui, &mut on);
                                if on != self.capture_audio {
                                    self.capture_audio = on;
                                    self.save_config();
                                }
                            });
                        });
                        ui.label(
                            i18n::rich_text("Graba lo que se reproduce en el equipo.")
                                .size(11.5)
                                .color(theme::dim()),
                        );
                        ui.add_space(8.0);
                        ui.add_enabled_ui(self.capture_audio, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(i18n::rich_text("Micrófono").size(13.5).color(theme::text()));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let mut on = self.capture_microphone;
                                    widgets::toggle(ui, &mut on);
                                    if on != self.capture_microphone {
                                        self.capture_microphone = on;
                                        self.save_config();
                                    }
                                });
                            });
                            ui.label(
                                i18n::rich_text(
                                    "Mezcla el micrófono predeterminado con el audio del sistema.",
                                )
                                .size(11.5)
                                .color(theme::dim()),
                            );
                        });
                        if self.capture_microphone && !locked {
                            if self.mic_monitor.is_none() {
                                match self.mic_level.start(self.microphone_device.clone())
                                {
                                    Ok(monitor) => self.mic_monitor = Some(monitor),
                                    Err(error) => {
                                        self.notice =
                                            Some((format!("{error:#}"), Instant::now()));
                                    }
                                }
                            }
                            if let Some(monitor) = &self.mic_monitor {
                                ui.add_space(6.0);
                                widgets::field_label(ui, "Nivel del micrófono");
                                widgets::level_meter(ui, monitor.level());
                                let live = monitor.level() > 0.02;
                                ui.label(
                                    i18n::rich_text(if live {
                                        "Detectando sonido"
                                    } else {
                                        "Sin señal: habla o reproduce algo"
                                    })
                                    .size(10.5)
                                    .color(if live { theme::teal() } else { theme::dim() }),
                                );
                                if let Some(error) = monitor.error() {
                                    ui.label(
                                        egui::RichText::new(error)
                                            .size(10.5)
                                            .color(theme::rec()),
                                    );
                                }
                                ui.label(
                                    i18n::rich_text(
                                        "Si no se mueve, revisa el micrófono elegido y los permisos de Windows.",
                                    )
                                    .size(10.0)
                                    .color(theme::dim()),
                                );
                                ui.ctx().request_repaint_after(Duration::from_millis(60));
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.label(
                                i18n::rich_text("Supresión de ruido")
                                    .size(13.0)
                                    .color(theme::text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut on = self.noise_suppression;
                                widgets::toggle(ui, &mut on);
                                if on != self.noise_suppression {
                                    self.noise_suppression = on;
                                    self.save_config();
                                }
                            });
                        });
                        ui.label(
                            i18n::rich_text("Reduce el ruido de fondo del micrófono.")
                                .size(11.0)
                                .color(theme::dim()),
                        );
                        ui.add_space(8.0);
                        widgets::field_label(ui, "Dispositivo de micrófono");
                        let mut selected_mic = self
                            .microphone_device
                            .clone()
                            .unwrap_or_else(|| "Predeterminado".to_owned());
                        let mut mic_options = vec!["Predeterminado".to_owned()];
                        mic_options.extend(self.microphone_devices.iter().cloned());
                        egui::ComboBox::from_id_salt("dispositivo-microfono")
                            .width(ui.available_width() - 4.0)
                            .selected_text(i18n::tr(&selected_mic))
                            .show_ui(ui, |ui| {
                                for option in &mic_options {
                                    ui.selectable_value(
                                        &mut selected_mic,
                                        option.clone(),
                                        i18n::tr(option),
                                    );
                                }
                            });
                        let new_mic = if selected_mic == "Predeterminado" {
                            None
                        } else {
                            Some(selected_mic.clone())
                        };
                        if new_mic != self.microphone_device {
                            self.microphone_device = new_mic;
                            // Reinicia el medidor con el dispositivo nuevo.
                            self.mic_monitor = None;
                            self.save_config();
                        }
                        ui.add_space(4.0);
                        if widgets::ghost_button(ui, "Actualizar dispositivos", true).clicked() {
                            self.audio_devices = self.audio_catalog.render_devices();
                            self.microphone_devices = self.audio_catalog.capture_devices();
                            self.audio_devices_refresh = Instant::now();
                        }
                        ui.add_space(8.0);
                        widgets::field_label(ui, "Dispositivo de salida");
                        let mut selected = self
                            .audio_device
                            .clone()
                            .unwrap_or_else(|| "Predeterminado".to_owned());
                        let mut options = vec!["Predeterminado".to_owned()];
                        options.extend(self.audio_devices.iter().cloned());
                        egui::ComboBox::from_id_salt("dispositivo-audio")
                            .width(ui.available_width() - 4.0)
                            .selected_text(i18n::tr(&selected))
                            .show_ui(ui, |ui| {
                                for option in &options {
                                    ui.selectable_value(
                                        &mut selected,
                                        option.clone(),
                                        i18n::tr(option),
                                    );
                                }
                            });
                        let new_device = if selected == "Predeterminado" {
                            None
                        } else {
                            Some(selected.clone())
                        };
                        if new_device != self.audio_device {
                            self.audio_device = new_device;
                            self.save_config();
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(i18n::rich_text("Ganancia").size(12.0).color(theme::text()));
                            if ui
                                .add(
                                    egui::Slider::new(&mut self.audio_gain, 0.0..=3.0)
                                        .text("×")
                                        .fixed_decimals(2),
                                )
                                .changed()
                            {
                                self.save_config();
                            }
                        });
                        ui.add_space(10.0);
                        widgets::field_label(ui, "Nivel del audio");
                        widgets::level_meter(ui, self.level_smooth);
                    });
                  }
                   if self.settings_tab == SettingsTab::Atajo {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Atajo");
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                i18n::rich_text("Grabar / detener")
                                    .size(13.0)
                                    .color(theme::text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.capturing_shortcut {
                                    ui.label(
                                        i18n::rich_text("Pulsa la combinación…")
                                            .size(11.5)
                                            .color(theme::amber()),
                                    );
                                } else {
                                    if widgets::ghost_button(ui, "Cambiar", true).clicked() {
                                        // Se libera mientras se captura para
                                        // que el atajo actual no se dispare.
                                        if let (Some(manager), Some(current)) =
                                            (&self.hotkey_manager, &self.hotkey_current)
                                        {
                                            let _ = manager.unregister(*current);
                                        }
                                        self.hotkey_current = None;
                                        self.capturing_shortcut = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(
                                        i18n::rich_text(self.shortcut.label())
                                            .font(FontId::monospace(12.0))
                                            .color(theme::muted()),
                                    );
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            i18n::rich_text("Funciona desde cualquier aplicación.")
                                .size(11.0)
                                .color(theme::dim()),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                i18n::rich_text("Captura instantánea")
                                    .size(13.0)
                                    .color(theme::text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.capturing_screenshot_shortcut {
                                    ui.label(
                                        i18n::rich_text("Pulsa la combinación…")
                                            .size(11.5)
                                            .color(theme::amber()),
                                    );
                                } else {
                                    if widgets::ghost_button(ui, "Cambiar", true).clicked() {
                                        if let (Some(manager), Some(current)) =
                                            (&self.hotkey_manager, &self.screenshot_hotkey)
                                        {
                                            let _ = manager.unregister(*current);
                                        }
                                        self.screenshot_hotkey = None;
                                        self.capturing_screenshot_shortcut = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(
                                        i18n::rich_text(self.screenshot_shortcut.label())
                                            .font(FontId::monospace(12.0))
                                            .color(theme::muted()),
                                    );
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            i18n::rich_text("Guarda un PNG de la pantalla sin grabar vídeo.")
                                .size(11.0)
                                .color(theme::dim()),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                i18n::rich_text("Pausar / reanudar")
                                    .size(13.0)
                                    .color(theme::text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.capturing_pause_shortcut {
                                    ui.label(
                                        i18n::rich_text("Pulsa la combinación…")
                                            .size(11.5)
                                            .color(theme::amber()),
                                    );
                                } else {
                                    if widgets::ghost_button(ui, "Cambiar", true).clicked() {
                                        if let (Some(manager), Some(current)) =
                                            (&self.hotkey_manager, &self.pause_hotkey)
                                        {
                                            let _ = manager.unregister(*current);
                                        }
                                        self.pause_hotkey = None;
                                        self.capturing_pause_shortcut = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(
                                        i18n::rich_text(self.pause_shortcut.label())
                                            .font(FontId::monospace(12.0))
                                            .color(theme::muted()),
                                    );
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            i18n::rich_text("Solo actúa mientras se está grabando.")
                                .size(11.0)
                                .color(theme::dim()),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                i18n::rich_text("Marcador").size(13.0).color(theme::text()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.capturing_marker_shortcut {
                                    ui.label(
                                        i18n::rich_text("Pulsa la combinación…")
                                            .size(11.5)
                                            .color(theme::amber()),
                                    );
                                } else {
                                    if widgets::ghost_button(ui, "Cambiar", true).clicked() {
                                        if let (Some(manager), Some(current)) =
                                            (&self.hotkey_manager, &self.marker_hotkey)
                                        {
                                            let _ = manager.unregister(*current);
                                        }
                                        self.marker_hotkey = None;
                                        self.capturing_marker_shortcut = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.label(
                                        i18n::rich_text(self.marker_shortcut.label())
                                            .font(FontId::monospace(12.0))
                                            .color(theme::muted()),
                                    );
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            i18n::rich_text("Marca un momento para encontrarlo luego.")
                                .size(11.0)
                                .color(theme::dim()),
                        );
                        if self.hotkey_current.is_none()
                            && self.screenshot_hotkey.is_none()
                            && self.pause_hotkey.is_none()
                            && self.marker_hotkey.is_none()
                            && !self.capturing_shortcut
                            && !self.capturing_screenshot_shortcut
                            && !self.capturing_pause_shortcut
                            && !self.capturing_marker_shortcut
                        {
                            ui.label(
                                i18n::rich_text(self.hotkey_status.as_str())
                                    .size(11.0)
                                    .color(theme::amber()),
                            );
                        }
                    });
                  }
                   if self.settings_tab == SettingsTab::Historial {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Grabaciones recientes");
                        ui.add_space(6.0);
                        if self.history.is_empty() {
                            ui.label(
                                i18n::rich_text("Aún no hay grabaciones en esta carpeta.")
                                    .size(11.5)
                                    .color(theme::dim()),
                            );
                        }
                        let mut remove_index = None;
                        let mut edit_path: Option<PathBuf> = None;
                        // Se aparta la lista para poder usar `self` dentro del bucle.
                        let history = std::mem::take(&mut self.history);
                        for (index, item) in history.iter().enumerate() {
                            let name = item
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let date = chrono::DateTime::<chrono::Local>::from(item.modified)
                                .format("%d/%m %H:%M")
                                .to_string();
                            ui.horizontal(|ui| {
                                history_thumbnail(ui, &mut self.history_textures, item.thumbnail.as_deref());
                                ui.vertical(|ui| {
                                    ui.label(
                                        i18n::rich_text(name)
                                            .font(FontId::monospace(11.0))
                                            .color(theme::text()),
                                    );
                                    let mut details =
                                        format!("{date} · {}", fmt_bytes(item.size));
                                    if let Some(duration) = item.duration {
                                        details.push_str(&format!(
                                            " · {}",
                                            fmt_time(Duration::from_secs_f64(duration))
                                        ));
                                    }
                                    if let Some(resolution) = &item.resolution {
                                        details.push_str(&format!(" · {resolution}"));
                                    }
                                    ui.label(
                                        i18n::rich_text(details)
                                            .size(10.5)
                                            .color(theme::dim()),
                                    );
                                    if !item.markers.is_empty() {
                                        let times: Vec<String> = item
                                            .markers
                                            .iter()
                                            .take(8)
                                            .map(|seconds| {
                                                fmt_time(Duration::from_secs_f64(*seconds))
                                            })
                                            .collect();
                                        ui.label(
                                            i18n::rich_text(i18n::tr_args(
                                                "Marcadores: {}",
                                                &[&times.join(" · ")],
                                            ))
                                            .size(10.0)
                                            .color(theme::amber()),
                                        );
                                    }
                                    ui.horizontal(|ui| {
                                        if widgets::ghost_button(ui, "Abrir", true).clicked() {
                                            let _ = std::process::Command::new("explorer")
                                                .arg(&item.path)
                                                .spawn();
                                        }
                                        if widgets::ghost_button(ui, "Carpeta", true).clicked() {
                                            self.reveal(&item.path);
                                        }
                                        if widgets::ghost_button(ui, "Borrar", true).clicked() {
                                            remove_index = Some(index);
                                        }
                                        if widgets::ghost_button(ui, "Editar", true).clicked() {
                                            edit_path = Some(item.path.clone());
                                        }
                                    });
                                });
                            });
                            widgets::hairline(ui);
                        }
                        self.history = history;
                        if let Some(path) = edit_path {
                            self.open_editor(&path);
                            self.settings_open = false;
                        }
                        if let Some(index) = remove_index {
                            let path = self.history[index].path.clone();
                            let stem = path
                                .file_stem()
                                .and_then(|stem| stem.to_str())
                                .unwrap_or_default()
                                .to_owned();
                            if let Some(directory) = path.parent() {
                                let _ = std::fs::remove_file(
                                    directory.join(format!("{stem}.grabador.json")),
                                );
                                let _ = std::fs::remove_file(
                                    directory.join(format!("{stem}.mini.png")),
                                );
                            }
                            let _ = std::fs::remove_file(path);
                            self.history_textures.clear();
                            self.last_history_refresh = Instant::now()
                                .checked_sub(Duration::from_secs(60))
                                .unwrap_or_else(Instant::now);
                        }
                        if widgets::ghost_button(ui, "Actualizar lista", true).clicked() {
                            self.last_history_refresh = Instant::now()
                                .checked_sub(Duration::from_secs(60))
                                .unwrap_or_else(Instant::now);
                        }
                    });
                  }
                   if self.settings_tab == SettingsTab::Actualizaciones {
                    card(ui, |ui| {
                        widgets::section_title(ui, "Actualizaciones");
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                i18n::rich_text(i18n::tr_args(
                                    "Versión instalada: {}",
                                    &[env!("CARGO_PKG_VERSION")],
                                ))
                                    .size(11.5)
                                    .color(theme::muted()),
                            );
                            ui.add_space(6.0);
                            let busy = matches!(
                                self.update_state,
                                UpdateState::Checking | UpdateState::Downloading
                            );
                            if widgets::accent_button(ui, "Buscar actualizaciones", !busy).clicked() {
                                self.check_updates();
                            }
                            ui.add_space(8.0);
                        });
                        match &self.update_state {
                            UpdateState::Idle => {}
                            UpdateState::Checking => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        i18n::rich_text("Comprobando GitHub…")
                                            .size(11.0)
                                            .color(theme::muted()),
                                    );
                                });
                            }
                            UpdateState::UpToDate => {
                                ui.label(
                                    i18n::rich_text("Estás usando la última versión publicada.")
                                        .size(11.0)
                                        .color(theme::teal()),
                                );
                            }
                            UpdateState::Available(release) => {
                                if release.same_version {
                                    ui.label(
                                        i18n::rich_text(i18n::tr_args(
                                        "Hay una compilación actualizada de {} ({})",
                                        &[&release.version, &release.tag],
                                    ))
                                        .size(11.5)
                                        .color(theme::amber()),
                                    );
                                } else {
                                    ui.label(
                                        i18n::rich_text(i18n::tr_args(
                                        "Versión {} disponible ({})",
                                        &[&release.version, &release.tag],
                                    ))
                                        .size(11.5)
                                        .color(theme::amber()),
                                    );
                                }
                                ui.add_space(6.0);
                                if widgets::accent_button(ui, "Descargar e instalar", true).clicked()
                                {
                                    self.install_update(release.clone());
                                }
                                ui.add_space(3.0);
                                ui.label(
                                    i18n::rich_text(
                                        "Se instalará al cerrar la app y se abrirá sola. Si Windows pide permiso de administrador, acéptalo.",
                                    )
                                    .size(10.5)
                                    .color(theme::dim()),
                                );
                            }
                            UpdateState::Downloading => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        i18n::rich_text(
                                            "Descargando y preparando… si Windows pide permiso, acéptalo.",
                                        )
                                        .size(11.0)
                                        .color(theme::muted()),
                                    );
                                });
                            }
                            UpdateState::Scheduled => {
                                ui.label(
                                    i18n::rich_text("Actualización preparada. Cerrando e instalando…")
                                        .size(11.0)
                                        .color(theme::teal()),
                                );
                            }
                            UpdateState::Error(message) => {
                                ui.label(
                                    i18n::rich_text(message.as_str())
                                        .size(11.0)
                                        .color(theme::rec()),
                                );
                                if self.updates.error_file().is_some_and(|path| path.exists()) {
                                    ui.label(
                                        i18n::rich_text(
                                            "El actualizador dejó error-actualizacion.txt junto al ejecutable.",
                                        )
                                        .size(10.5)
                                        .color(theme::amber()),
                                    );
                                }
                            }
                        }
                        ui.add_space(4.0);
                        if widgets::ghost_button(ui, "Abrir página de descargas", true).clicked() {
                            let _ = std::process::Command::new("explorer")
                                .arg("https://github.com/blackl1ght98/grabador-pro/releases/latest")
                                .spawn();
                        }
                    });
                  }
                        });
                    });
                },
            );
        });
    }
}

/// Dibuja (y cachea) la miniatura de una grabación del historial.
fn history_thumbnail(
    ui: &mut egui::Ui,
    cache: &mut std::collections::HashMap<PathBuf, Option<egui::TextureHandle>>,
    path: Option<&Path>,
) {
    let size = egui::vec2(96.0, 54.0);
    let texture = path.and_then(|path| {
        cache
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                image::open(path).ok().map(|image| {
                    let rgba = image.to_rgba8();
                    let dimensions = [rgba.width() as usize, rgba.height() as usize];
                    let color = egui::ColorImage::from_rgba_unmultiplied(dimensions, rgba.as_raw());
                    ui.ctx().load_texture(
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string(),
                        color,
                        egui::TextureOptions::LINEAR,
                    )
                })
            })
            .as_ref()
    });
    match texture {
        Some(texture) => {
            ui.add(
                egui::Image::new(egui::load::SizedTexture::new(texture.id(), size))
                    .rounding(Rounding::same(8.0)),
            );
        }
        None => {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter()
                .rect_filled(rect, Rounding::same(8.0), theme::card_hover());
        }
    }
}

/// Elemento de navegación lateral con estado seleccionado y acento.
fn nav_item(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    let height = 32.0;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, Rounding::same(8.0), theme::card_hover());
        painter.rect_filled(
            Rect::from_min_size(
                rect.left_top() + egui::vec2(0.0, 7.0),
                egui::vec2(3.0, height - 14.0),
            ),
            Rounding::same(2.0),
            theme::teal(),
        );
    } else if hover > 0.01 {
        painter.rect_filled(
            rect,
            Rounding::same(8.0),
            widgets::lerp_color(theme::card(), theme::card_hover(), hover),
        );
    }
    let color = if selected {
        theme::text()
    } else {
        theme::muted()
    };
    painter.text(
        rect.left_center() + egui::vec2(14.0, 0.0),
        Align2::LEFT_CENTER,
        i18n::tr(label),
        FontId::proportional(13.0),
        color,
    );
    response
}
