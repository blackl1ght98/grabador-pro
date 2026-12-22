//! Ventana «Acerca de Grabador Pro»: identidad, versión y enlaces útiles.

#[allow(unused_imports)]
use super::*;

impl App {
    pub(super) fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        egui::Window::new(i18n::t("Acerca de"))
            .id(egui::Id::new("ventana-acerca"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .frame(
                egui::Frame::none()
                    .fill(theme::panel())
                    .rounding(Rounding::same(16.0))
                    .stroke(Stroke::new(1.0_f32, theme::line()))
                    .inner_margin(egui::Margin::same(24.0)),
            )
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), Sense::hover());
                    let center = rect.center();
                    ui.painter().circle_filled(center, 26.0, theme::rec());
                    ui.painter().circle_filled(center, 10.0, theme::text());
                    ui.add_space(6.0);
                    ui.label(
                        i18n::rich_text("Grabador Pro")
                            .size(22.0)
                            .color(theme::text()),
                    );
                    ui.label(
                        i18n::rich_text(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .size(11.5)
                            .color(theme::muted()),
                    );
                });
                ui.add_space(12.0);
                ui.label(
                    i18n::rich_text("Grabador de pantalla con audio del sistema para Windows.")
                        .size(12.0)
                        .color(theme::dim()),
                );
                ui.add_space(2.0);
                ui.label(
                    i18n::rich_text("Rust · egui · Windows Graphics Capture · WASAPI")
                        .size(10.5)
                        .color(theme::dim()),
                );
                ui.add_space(14.0);
                widgets::hairline(ui);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if widgets::accent_button(ui, "Abrir página de descargas", true).clicked() {
                        let _ = std::process::Command::new("explorer")
                            .arg("https://github.com/blackl1ght98/grabador-pro/releases/latest")
                            .spawn();
                    }
                    if widgets::ghost_button(ui, "Abrir registro", true).clicked() {
                        self.diagnostics.open_log();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_button(ui, "Cerrar", true).clicked() {
                            self.about_open = false;
                        }
                    });
                });
            });
        if !open {
            self.about_open = false;
        }
    }
}
