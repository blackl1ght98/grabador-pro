//! Widgets dibujados a mano para mantener una identidad propia:
//! botón de grabación, interruptor, segmentos, medidor de audio y píldoras.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Rounding, Sense, Stroke, Vec2};

use crate::ui::theme;

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Píldora compacta con punto de color opcional.
pub fn pill(ui: &mut egui::Ui, label: &str, fg: Color32, dot: Option<Color32>) {
    let label = crate::ui::i18n::tr(label);
    let galley = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(12.0), fg);
    let mut size = galley.size() + egui::vec2(22.0, 10.0);
    if dot.is_some() {
        size.x += 12.0;
    }
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(size.y / 2.0), theme::card());
    let mut x = rect.left() + 11.0;
    if let Some(color) = dot {
        painter.circle_filled(egui::pos2(x + 3.0, rect.center().y), 3.5, color);
        x += 12.0;
    }
    painter.galley(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    let text = crate::ui::i18n::tr(text);
    ui.label(egui::RichText::new(text).size(13.0).color(theme::text()));
    ui.add_space(2.0);
}

pub fn field_label(ui: &mut egui::Ui, text: &str) {
    let text = crate::ui::i18n::tr(text);
    ui.label(egui::RichText::new(text).size(11.5).color(theme::muted()));
    ui.add_space(1.0);
}

/// Línea divisoria de 1 píxel.
pub fn hairline(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, theme::line()),
    );
}

/// Control segmentado; devuelve `true` si la selección cambió.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let enabled = ui.is_enabled();
    let mut changed = false;
    let height = 36.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(10.0), theme::ink());

    let n = options.len().max(1) as f32;
    let seg_w = width / n;
    for (i, (val, label)) in options.iter().enumerate() {
        let seg = Rect::from_min_size(
            egui::pos2(rect.left() + i as f32 * seg_w, rect.top()),
            egui::vec2(seg_w, height),
        )
        .shrink(3.0);
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(seg, ui.id().with((id, i)), sense);
        if resp.clicked() && *value != *val {
            *value = *val;
            changed = true;
        }
        let selected = *value == *val;
        let hover = ui
            .ctx()
            .animate_bool_with_time(resp.id, resp.hovered() && enabled, 0.1);
        if selected {
            ui.painter().rect(
                seg,
                Rounding::same(8.0),
                theme::card_hover(),
                Stroke::new(1.0_f32, theme::line()),
            );
        } else if hover > 0.01 {
            ui.painter().rect_filled(
                seg,
                Rounding::same(8.0),
                theme::card_hover().gamma_multiply(0.35 * hover),
            );
        }
        let color = if !enabled {
            theme::dim()
        } else if selected {
            theme::text()
        } else {
            theme::muted()
        };
        let label = crate::ui::i18n::tr(label);
        ui.painter().text(
            seg.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.5),
            color,
        );
    }
    changed
}

/// Interruptor con animación del pomo.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(46.0, 26.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let track = lerp_color(theme::line(), theme::teal(), t);
    let track = if enabled {
        track
    } else {
        track.gamma_multiply(0.4)
    };
    ui.painter()
        .rect_filled(rect, Rounding::same(rect.height() / 2.0), track);
    let x = rect.left() + 13.0 + (rect.width() - 26.0) * t;
    ui.painter()
        .circle_filled(egui::pos2(x, rect.center().y), 9.0, Color32::WHITE);
    resp
}

/// Botón principal de grabación: anillo pulsante, círculo bermellón y
/// cuadrado de parada cuando se está grabando.
pub fn record_button(ui: &mut egui::Ui, recording: bool, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(92.0, 92.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let center = rect.center();
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered() && enabled, 0.12);
    let pressed = if resp.is_pointer_button_down_on() {
        1.0
    } else {
        0.0
    };
    let time = ui.input(|i| i.time) as f32;
    let pulse = if recording {
        (time * 2.6).sin() * 0.5 + 0.5
    } else {
        0.0
    };

    let base = 34.0 + 2.5 * hover - 2.0 * pressed;
    let accent = if enabled {
        theme::rec()
    } else {
        theme::rec().gamma_multiply(0.3)
    };
    let painter = ui.painter();
    let ring_alpha = if recording {
        0.2 + 0.4 * pulse
    } else {
        0.16 + 0.22 * hover
    };
    painter.circle_stroke(
        center,
        base + 9.0,
        Stroke::new(1.25_f32, theme::rec().gamma_multiply(ring_alpha)),
    );
    painter.circle_stroke(
        center,
        base + 4.0,
        Stroke::new(1.0_f32, theme::rec().gamma_multiply(ring_alpha * 0.6)),
    );
    painter.circle_filled(center, base, accent);
    if recording {
        let side = base * 0.5;
        painter.rect_filled(
            Rect::from_center_size(center, Vec2::splat(side)),
            Rounding::same(3.0),
            Color32::WHITE,
        );
    } else {
        painter.circle_filled(center, base * 0.32, Color32::WHITE);
    }
    resp
}

/// Botón secundario con contorno.
pub fn ghost_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let enabled = enabled && ui.is_enabled();
    let color = if enabled { theme::text() } else { theme::dim() };
    let label = crate::ui::i18n::tr(label);
    let galley = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(12.5), color);
    let size = galley.size() + egui::vec2(24.0, 13.0);
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered() && enabled, 0.1);
    let painter = ui.painter();
    painter.rect(
        rect,
        Rounding::same(9.0),
        theme::card_hover().gamma_multiply(0.25 + 0.75 * hover),
        Stroke::new(1.0_f32, theme::line()),
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

/// Botón sólido con acento (para acciones confirmadas).
pub fn accent_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let enabled = enabled && ui.is_enabled();
    let text_color = if enabled { theme::ink() } else { theme::dim() };
    let label = crate::ui::i18n::tr(label);
    let galley = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(12.5), text_color);
    let size = galley.size() + egui::vec2(26.0, 13.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered() && enabled, 0.1);
    let fill = if enabled {
        lerp_color(theme::teal(), theme::text(), 0.18 * hover)
    } else {
        theme::line()
    };
    ui.painter().rect_filled(rect, Rounding::same(9.0), fill);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, text_color);
    resp
}

/// Botón de engranaje para abrir los ajustes.
pub fn gear_button(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    let center = rect.center();
    let color = if active {
        theme::teal()
    } else {
        lerp_color(theme::muted(), theme::text(), hover)
    };
    let painter = ui.painter();
    painter.circle_filled(
        center,
        15.0,
        theme::card_hover().gamma_multiply(0.25 + 0.75 * hover),
    );
    for i in 0..8 {
        let angle = i as f32 * std::f32::consts::TAU / 8.0;
        let dir = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [center + dir * 5.6, center + dir * 9.2],
            Stroke::new(2.6_f32, color),
        );
    }
    painter.circle_stroke(center, 6.0, Stroke::new(2.0_f32, color));
    painter.circle_filled(center, 2.0, color);
    response
}

/// Medidor de nivel de audio con barras y escala de color.
pub fn level_meter(ui: &mut egui::Ui, level: f32) {
    let height = 26.0;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let bars = ((rect.width() / 9.0).floor() as usize).clamp(8, 48);
    let gap = 3.0;
    let bar_w = (rect.width() - gap * (bars as f32 - 1.0)) / bars as f32;
    for i in 0..bars {
        let x = rect.left() + i as f32 * (bar_w + gap);
        let bar = Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(bar_w, height));
        let threshold = i as f32 / bars as f32;
        let lit = level > threshold;
        let color = if lit {
            if threshold > 0.82 {
                theme::rec()
            } else if threshold > 0.55 {
                theme::amber()
            } else {
                theme::teal()
            }
        } else {
            theme::line().gamma_multiply(0.6)
        };
        ui.painter().rect_filled(bar, Rounding::same(1.5), color);
    }
}
