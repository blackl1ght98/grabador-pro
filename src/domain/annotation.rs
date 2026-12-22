//! Anotaciones dibujadas sobre la grabación.

/// Herramienta de dibujo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AnnotationTool {
    Pen,
    Arrow,
    Rectangle,
}

impl AnnotationTool {
    pub const ALL: [AnnotationTool; 3] = [Self::Pen, Self::Arrow, Self::Rectangle];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pen => "Lápiz",
            Self::Arrow => "Flecha",
            Self::Rectangle => "Rectángulo",
        }
    }
}

/// Un trazo dibujado por el usuario.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub tool: AnnotationTool,
    /// Color en RGB.
    pub color: [u8; 3],
    /// Grosor relativo al ancho del fotograma (0..1).
    pub width: f32,
    /// Puntos normalizados (0..1) respecto al área capturada.
    pub points: Vec<(f32, f32)>,
}

/// Trazos activos y si la anotación está habilitada.
#[derive(Clone, Default)]
pub struct AnnotationLayer {
    pub enabled: bool,
    pub strokes: Vec<Stroke>,
}
