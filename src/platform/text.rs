//! Rasterizado de títulos de texto sobre el búfer BGRA del vídeo.

use std::sync::OnceLock;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};

static FONT: OnceLock<Option<FontRef<'static>>> = OnceLock::new();

fn font() -> Option<&'static FontRef<'static>> {
    FONT.get_or_init(|| {
        // Se prefiere una fuente de Windows; si no está, no se dibuja texto.
        let candidates = [
            r"C:\Windows\Fonts\segoeuib.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
        ];
        for path in candidates {
            if let Ok(data) = std::fs::read(path) {
                let leaked: &'static [u8] = Box::leak(data.into_boxed_slice());
                if let Ok(font) = FontRef::try_from_slice(leaked) {
                    return Some(font);
                }
            }
        }
        None
    })
    .as_ref()
}

/// Dibuja `text` con la esquina superior izquierda en `anchor` (normalizado)
/// y un tamaño relativo a la altura del fotograma.
pub fn draw_text(
    buffer: &mut [u8],
    width: u32,
    height: u32,
    anchor: (f32, f32),
    text: &str,
    size: f32,
    color: [u8; 3],
) {
    let Some(font) = font() else {
        return;
    };
    let px = (size * height as f32).max(8.0);
    let scaled = font.as_scaled(PxScale::from(px));
    let mut pen_x = anchor.0 * width as f32;
    let baseline = anchor.1 * height as f32 + scaled.ascent();
    for character in text.chars() {
        if character == '\n' || character == '\r' {
            continue;
        }
        let glyph_id = scaled.glyph_id(character);
        let glyph =
            glyph_id.with_scale_and_position(PxScale::from(px), ab_glyph::point(pen_x, baseline));
        if let Some(outlined) = scaled.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|x, y, coverage| {
                let px_x = bounds.min.x as i32 + x as i32;
                let px_y = bounds.min.y as i32 + y as i32;
                if px_x < 0 || px_y < 0 || px_x >= width as i32 || px_y >= height as i32 {
                    return;
                }
                // El búfer llega de abajo a arriba.
                let buffer_y = height as usize - 1 - px_y as usize;
                let index = (buffer_y * width as usize + px_x as usize) * 4;
                if index + 3 > buffer.len() {
                    return;
                }
                let alpha = coverage * 0.95;
                // BGRA: el color se escribe en orden inverso.
                for (channel, value) in color.iter().rev().enumerate() {
                    let base = buffer[index + channel] as f32;
                    buffer[index + channel] = (base * (1.0 - alpha) + *value as f32 * alpha) as u8;
                }
            });
        }
        pen_x += scaled.h_advance(glyph_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dibuja_texto() {
        let width = 200u32;
        let height = 100u32;
        let mut buffer = vec![0u8; (width * height * 4) as usize];
        draw_text(
            &mut buffer,
            width,
            height,
            (0.1, 0.1),
            "A",
            0.5,
            [255, 255, 255],
        );
        let lit = buffer
            .chunks_exact(4)
            .filter(|px| px[0] > 0 || px[1] > 0 || px[2] > 0)
            .count();
        assert!(lit > 20, "píxeles dibujados: {lit}");
    }
}
