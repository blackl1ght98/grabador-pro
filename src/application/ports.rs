//! Puertos de la aplicación: lo que la UI necesita del exterior.
//!
//! La UI depende de estos trait, no de Windows ni de WASAPI; la
//! infraestructura los implementa y `main` los inyecta.

use std::{path::PathBuf, sync::Arc, time::Duration};

use crate::domain::{
    capture::{MonitorInfo, Region, WindowEntry},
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

/// Catálogo de pantallas disponibles.
pub trait MonitorCatalog {
    fn list(&self) -> Vec<MonitorInfo>;
}

/// Catálogo de dispositivos de audio del sistema.
pub trait AudioDeviceCatalog {
    fn render_devices(&self) -> Vec<String>;
    fn capture_devices(&self) -> Vec<String>;
}

/// Medidor en vivo del micrófono.
pub trait MicLevelMonitor: Send {
    fn level(&self) -> f32;
    fn error(&self) -> Option<String>;
}

/// Fábrica de medidores del micrófono.
pub trait MicLevelService: Send + Sync {
    fn start(&self, device: Option<String>) -> anyhow::Result<Box<dyn MicLevelMonitor>>;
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
    /// Último fotograma de la webcam, si está activa.
    fn webcam_frame(&self) -> Option<crate::domain::webcam::WebcamFrame>;
    fn webcam_position(&self) -> crate::domain::webcam::WebcamPosition;
    fn set_webcam_position(&self, position: crate::domain::webcam::WebcamPosition);
    /// Área capturada en coordenadas de pantalla: x, y, ancho, alto.
    fn capture_area(&self) -> (i32, i32, u32, u32);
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

/// Datos de la última release publicada, sin detalles de GitHub.
#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag: String,
    /// URL del ejecutable suelto dentro de la release.
    pub exe_url: String,
    /// `true` cuando la versión es la misma pero el archivo publicado cambió.
    pub same_version: bool,
}

/// Comprobación e instalación de actualizaciones.
pub trait UpdateService: Send + Sync {
    fn check_latest(&self) -> Result<Option<ReleaseInfo>, String>;
    /// Descarga el ejecutable nuevo y deja un script que lo reemplaza al cerrar.
    fn download_and_schedule(&self, release: &ReleaseInfo) -> Result<PathBuf, String>;
    fn error_file(&self) -> Option<PathBuf>;
}

/// Captura instantánea de pantalla a PNG.
pub trait ScreenshotService: Send + Sync {
    fn capture(
        &self,
        monitor_index: usize,
        output_dir: &std::path::Path,
    ) -> anyhow::Result<PathBuf>;
}

/// Icono de la bandeja del sistema.
pub trait TrayService: Send + Sync {
    fn start(&self);
    fn set_enabled(&self, enabled: bool);
}

/// Cámaras de vídeo del sistema.
pub trait CameraCatalog: Send + Sync {
    fn list(&self) -> Vec<String>;
    /// Comprueba que la cámara entrega imagen.
    fn probe(&self) -> anyhow::Result<String>;
}

/// Arranque automático con Windows.
pub trait AutostartService: Send + Sync {
    fn is_enabled(&self) -> bool;
    fn set_enabled(&self, enabled: bool) -> Result<(), String>;
}

/// Registro de diagnóstico de la aplicación.
pub trait DiagnosticsService: Send + Sync {
    fn open_log(&self);
    fn log_path(&self) -> PathBuf;
}
