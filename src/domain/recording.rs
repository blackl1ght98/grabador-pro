//! Datos de una grabación: la petición que prepara la UI y la vista previa.

use std::{path::PathBuf, time::Duration};

use super::capture::{Region, WindowTarget};

/// Todo lo necesario para iniciar una grabación, en términos del dominio.
#[derive(Clone, Debug)]
pub struct RecordingRequest {
    pub monitor_index: usize,
    pub fps: u32,
    pub bitrate: u32,
    pub capture_audio: bool,
    pub capture_microphone: bool,
    pub microphone_device: Option<String>,
    pub audio_device: Option<String>,
    pub audio_gain: f32,
    pub output_path: PathBuf,
    pub region: Option<Region>,
    pub window: Option<WindowTarget>,
    pub max_duration: Option<Duration>,
    pub max_bytes: Option<u64>,
    /// Supresión de ruido del micrófono.
    pub noise_suppression: bool,
    /// Dibuja un anillo al hacer clic.
    pub highlight_clicks: bool,
    /// Superpone la webcam.
    pub webcam: bool,
    /// Posición normalizada del PiP de la webcam.
    pub webcam_position: (f32, f32),
}

/// Miniatura RGBA lista para mostrar en la interfaz.
pub struct PreviewFrame {
    pub rgba: Vec<u8>,
    pub width: usize,
    pub height: usize,
}
