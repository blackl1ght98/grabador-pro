//! Tipos de captura del dominio: qué se graba y con qué forma.
//!
//! Son datos y reglas puras: no conocen Windows, WASAPI ni egui.

/// Zona rectangular de la pantalla, en píxeles físicos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    /// Ajusta la zona a los límites de la pantalla, con lados pares
    /// (H.264 4:2:0 los necesita).
    pub fn clamp_to(self, screen_width: u32, screen_height: u32) -> Self {
        let x = self.x.min(screen_width.saturating_sub(2)) & !1;
        let y = self.y.min(screen_height.saturating_sub(2)) & !1;
        let max_width = (screen_width - x) & !1;
        let max_height = (screen_height - y) & !1;
        Self {
            x,
            y,
            width: (self.width & !1).clamp(2, max_width.max(2)),
            height: (self.height & !1).clamp(2, max_height.max(2)),
        }
    }
}

/// Ventana elegida como fuente de captura.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowTarget {
    pub hwnd: isize,
    pub title: String,
}

/// Ventana capturable que se muestra en el selector.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WindowEntry {
    pub hwnd: isize,
    pub title: String,
    /// Está minimizada: se puede elegir, pero hay que restaurarla para grabar.
    pub minimized: bool,
}

/// Monitor disponible para capturar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
}

impl MonitorInfo {
    pub fn label(&self) -> String {
        format!("{}  ·  {}×{}", self.name, self.width, self.height)
    }
}

/// Modo visible del selector de área.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AreaMode {
    Screen,
    Region,
    Window,
}

/// Calidad de codificación; el identificador se guarda en la configuración.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Alta,
    Equilibrada,
    Compacta,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Self::Alta, Self::Equilibrada, Self::Compacta];

    pub fn label(self) -> &'static str {
        match self {
            Self::Alta => "Alta",
            Self::Equilibrada => "Equilibrada",
            Self::Compacta => "Compacta",
        }
    }

    pub fn from_label(label: &str) -> Self {
        match label.to_lowercase().as_str() {
            "alta" => Self::Alta,
            "compacta" => Self::Compacta,
            _ => Self::Equilibrada,
        }
    }

    /// Bits por segundo de referencia a 1080p60.
    pub fn base_bitrate(self) -> f64 {
        match self {
            Self::Alta => 24_000_000.0,
            Self::Equilibrada => 14_000_000.0,
            Self::Compacta => 8_000_000.0,
        }
    }
}
