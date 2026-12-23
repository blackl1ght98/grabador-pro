//! Anotaciones dibujadas sobre la grabación.

/// Herramienta de dibujo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AnnotationTool {
    Pen,
    Arrow,
    Rectangle,
    Pixelate,
    Spotlight,
    Text,
}

impl AnnotationTool {
    pub const ALL: [AnnotationTool; 6] = [
        Self::Text,
        Self::Pen,
        Self::Arrow,
        Self::Rectangle,
        Self::Pixelate,
        Self::Spotlight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pen => "Lápiz",
            Self::Arrow => "Flecha",
            Self::Rectangle => "Rectángulo",
            Self::Pixelate => "Pixelar",
            Self::Spotlight => "Foco",
            Self::Text => "Texto",
        }
    }

    /// Identificador estable para guardar proyectos.
    pub fn id(self) -> &'static str {
        match self {
            Self::Pen => "pen",
            Self::Arrow => "arrow",
            Self::Rectangle => "rect",
            Self::Pixelate => "pixel",
            Self::Spotlight => "focus",
            Self::Text => "text",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "pen" => Self::Pen,
            "arrow" => Self::Arrow,
            "rect" => Self::Rectangle,
            "pixel" => Self::Pixelate,
            "focus" => Self::Spotlight,
            "text" => Self::Text,
            _ => return None,
        })
    }
}

/// Un trazo dibujado por el usuario.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub tool: AnnotationTool,
    /// Color en RGB.
    pub color: [u8; 3],
    /// Grosor relativo al ancho del fotograma (0..1).
    pub width: f32,
    /// Puntos normalizados (0..1) respecto al área capturada.
    pub points: Vec<(f32, f32)>,
    /// Contenido cuando la herramienta es texto.
    pub text: Option<String>,
}

/// Trazos activos y si la anotación está habilitada.
#[derive(Clone, Default)]
pub struct AnnotationLayer {
    pub enabled: bool,
    pub strokes: Vec<Stroke>,
}
