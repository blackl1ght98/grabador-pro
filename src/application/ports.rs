//! Puertos de la aplicación: lo que la UI necesita del exterior.
//!
//! La UI depende de estos trait, no de Windows ni de WASAPI; la
//! infraestructura los implementa y `main` los inyecta.

use std::{path::PathBuf, sync::Arc, time::Duration};

use crate::domain::{
    capture::{Region, WindowEntry},
    config::Config,
    recording::{PreviewFrame, RecordingRequest},
};

/// Acceso a los ajustes persistentes.
pub trait ConfigRepository {
    fn load(&self) -> Config;
    fn save(&self, config: &Config);
}

/// Catálogo de ventanas capturables.
pub trait WindowCatalog {
    fn list(&self) -> Vec<WindowEntry>;
}

/// Catálogo de dispositivos de audio del sistema.
pub trait AudioDeviceCatalog {
    fn render_devices(&self) -> Vec<String>;
    fn capture_devices(&self) -> Vec<String>;
}

/// Estado de una grabación en curso, compartido con la UI y el HUD.
pub trait RecordingBackend: Send + Sync {
    fn request_stop(&self);
    fn request_pause(&self);
    fn request_resume(&self);
    fn is_paused(&self) -> bool;
    /// El hilo de captura sigue vivo.
    fn is_alive(&self) -> bool;
    fn active_elapsed(&self) -> Duration;
    fn level(&self) -> f32;
    fn video_frames(&self) -> u64;
    fn temp_size(&self) -> u64;
    fn window_title(&self) -> Option<String>;
    fn region(&self) -> Option<Region>;
    fn error(&self) -> Option<String>;
    fn take_preview(&self) -> Option<PreviewFrame>;
    fn take_screenshot(&self) -> Option<PreviewFrame>;
}

/// Fábrica de grabaciones; la captura de Windows la implementa.
pub trait RecordingEngine {
    fn start(&self, request: &RecordingRequest) -> anyhow::Result<Box<dyn RecordingHandle>>;
    fn start_screenshot(&self, monitor_index: usize) -> anyhow::Result<Box<dyn RecordingHandle>>;
}

/// Grabación ya iniciada: acceso a su estado y cierre ordenado.
pub trait RecordingHandle: Send {
    fn backend(&self) -> Arc<dyn RecordingBackend>;
    fn finish(self: Box<Self>) -> anyhow::Result<(PathBuf, Option<String>)>;
}
