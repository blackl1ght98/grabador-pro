//! Paleta, tipografía y estilos de la interfaz.
//!
//! La dirección visual es la de una pequeña sala de control de emisión:
//! tinta azul profunda, un único acento bermellón para la grabación y un
//! verde azulado reservado al audio.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle,
    Visuals,
};

pub const INK: Color32 = Color32::from_rgb(0x0A, 0x0E, 0x13);
pub const PANEL: Color32 = Color32::from_rgb(0x0E, 0x14, 0x1C);
pub const CARD: Color32 = Color32::from_rgb(0x14, 0x1C, 0x26);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x1B, 0x25, 0x32);
pub const LINE: Color32 = Color32::from_rgb(0x23, 0x30, 0x40);
pub const TEXT: Color32 = Color32::from_rgb(0xEA, 0xF0, 0xF8);
pub const MUTED: Color32 = Color32::from_rgb(0x8D, 0x9E, 0xB2);
pub const DIM: Color32 = Color32::from_rgb(0x5A, 0x69, 0x7B);
pub const REC: Color32 = Color32::from_rgb(0xFF, 0x46, 0x54);
pub const TEAL: Color32 = Color32::from_rgb(0x3D, 0xD9, 0xC2);
pub const AMBER: Color32 = Color32::from_rgb(0xF2, 0xB8, 0x4B);

pub fn setup(ctx: &egui::Context) {
    install_fonts(ctx);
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
    let mut v = Visuals::dark();
    v.panel_fill = INK;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(0x0B, 0x10, 0x17);
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = TEAL;
    v.window_rounding = Rounding::same(14.0);
    v.menu_rounding = Rounding::same(12.0);
    v.selection.bg_fill = REC.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);

    let radius = Rounding::same(10.0);

    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.weak_bg_fill = CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.rounding = radius;

    v.widgets.inactive.bg_fill = CARD_HOVER;
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.rounding = radius;

    v.widgets.hovered.bg_fill = LINE;
    v.widgets.hovered.weak_bg_fill = CARD_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, MUTED.gamma_multiply(0.5));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.rounding = radius;

    v.widgets.active.bg_fill = LINE;
    v.widgets.active.weak_bg_fill = CARD_HOVER;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, REC.gamma_multiply(0.6));
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.active.rounding = radius;

    v.widgets.open.bg_fill = CARD;
    v.widgets.open.weak_bg_fill = CARD;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.open.rounding = Rounding::same(8.0);

    v
}
