//! Paleta, tipografía y estilos de la interfaz.
//!
//! La dirección visual es la de una pequeña sala de control de emisión:
//! tinta azul profunda, un único acento bermellón para la grabación y un
//! verde azulado reservado al audio. La paleta se puede invertir a un tema
//! claro sin cambiar la estructura de la interfaz.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle,
    Visuals,
};

static LIGHT: AtomicBool = AtomicBool::new(false);

/// Cambia entre tema oscuro (`false`) y claro (`true`).
pub fn set_light(light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
}

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

fn pick(dark: Color32, light: Color32) -> Color32 {
    if is_light() { light } else { dark }
}

pub fn ink() -> Color32 {
    pick(
        Color32::from_rgb(0x0A, 0x0E, 0x13),
        Color32::from_rgb(0xF1, 0xF4, 0xF8),
    )
}
pub fn panel() -> Color32 {
    pick(
        Color32::from_rgb(0x0E, 0x14, 0x1C),
        Color32::from_rgb(0xFF, 0xFF, 0xFF),
    )
}
pub fn card() -> Color32 {
    pick(
        Color32::from_rgb(0x14, 0x1C, 0x26),
        Color32::from_rgb(0xFF, 0xFF, 0xFF),
    )
}
pub fn card_hover() -> Color32 {
    pick(
        Color32::from_rgb(0x1B, 0x25, 0x32),
        Color32::from_rgb(0xE8, 0xEE, 0xF5),
    )
}
pub fn line() -> Color32 {
    pick(
        Color32::from_rgb(0x23, 0x30, 0x40),
        Color32::from_rgb(0xD2, 0xDB, 0xE5),
    )
}
pub fn text() -> Color32 {
    pick(
        Color32::from_rgb(0xEA, 0xF0, 0xF8),
        Color32::from_rgb(0x16, 0x20, 0x2B),
    )
}
pub fn muted() -> Color32 {
    pick(
        Color32::from_rgb(0x8D, 0x9E, 0xB2),
        Color32::from_rgb(0x52, 0x61, 0x6F),
    )
}
pub fn dim() -> Color32 {
    pick(
        Color32::from_rgb(0x5A, 0x69, 0x7B),
        Color32::from_rgb(0x7B, 0x89, 0x97),
    )
}
pub fn rec() -> Color32 {
    pick(
        Color32::from_rgb(0xFF, 0x46, 0x54),
        Color32::from_rgb(0xD9, 0x29, 0x3A),
    )
}
pub fn teal() -> Color32 {
    pick(
        Color32::from_rgb(0x3D, 0xD9, 0xC2),
        Color32::from_rgb(0x0B, 0x8F, 0x7E),
    )
}
pub fn amber() -> Color32 {
    pick(
        Color32::from_rgb(0xF2, 0xB8, 0x4B),
        Color32::from_rgb(0xB2, 0x6B, 0x0E),
    )
}

pub fn setup(ctx: &egui::Context) {
    install_fonts(ctx);
    apply(ctx);
}

/// Aplica la paleta actual a la interfaz (se puede llamar al cambiar de tema).
pub fn apply(ctx: &egui::Context) {
    ctx.set_visuals(visuals());

    let mut style = (*ctx.style()).clone();
    style.animation_time = 0.12;
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(22.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.5));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(13.0));
    ctx.set_style(style);
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Segoe UI y Consolas viven en cualquier Windows; si faltan, egui usa
    // sus tipografías por defecto.
    if let Ok(data) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe".to_owned(), Arc::new(FontData::from_owned(data)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".to_owned());
    }
    if let Ok(data) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consolas".to_owned(), Arc::new(FontData::from_owned(data)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".to_owned());
    }

    ctx.set_fonts(fonts);
}

fn visuals() -> Visuals {
    let mut v = if is_light() {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    v.panel_fill = ink();
    v.window_fill = panel();
    v.extreme_bg_color = pick(
        Color32::from_rgb(0x0B, 0x10, 0x17),
        Color32::from_rgb(0xE6, 0xEC, 0xF3),
    );
    v.faint_bg_color = card();
    v.override_text_color = Some(text());
    v.hyperlink_color = teal();
    v.window_rounding = Rounding::same(14.0);
    v.menu_rounding = Rounding::same(12.0);
    v.selection.bg_fill = rec().gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0_f32, text());

    let radius = Rounding::same(10.0);

    v.widgets.noninteractive.bg_fill = card();
    v.widgets.noninteractive.weak_bg_fill = card();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, line());
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.noninteractive.rounding = radius;

    v.widgets.inactive.bg_fill = card_hover();
    v.widgets.inactive.weak_bg_fill = card();
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.inactive.rounding = radius;

    v.widgets.hovered.bg_fill = line();
    v.widgets.hovered.weak_bg_fill = card_hover();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, muted().gamma_multiply(0.5));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.hovered.rounding = radius;

    v.widgets.active.bg_fill = line();
    v.widgets.active.weak_bg_fill = card_hover();
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, rec().gamma_multiply(0.6));
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.active.rounding = radius;

    v.widgets.open.bg_fill = card();
    v.widgets.open.weak_bg_fill = card();
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, line());
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, text());
    v.widgets.open.rounding = Rounding::same(8.0);

    v
}
