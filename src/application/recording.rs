//! Caso de uso: iniciar, controlar y cerrar una grabación.

use std::{path::Path, path::PathBuf, sync::Arc};

use crate::{
    application::ports::{RecordingBackend, RecordingEngine, RecordingHandle},
    domain::recording::RecordingRequest,
};

/// Grabación activa. La UI habla con ella, nunca con el motor de captura.
pub struct RecordingSession {
    handle: Box<dyn RecordingHandle>,
    backend: Arc<dyn RecordingBackend>,
    output_path: PathBuf,
}

impl RecordingSession {
    pub fn start(engine: &dyn RecordingEngine, request: RecordingRequest) -> anyhow::Result<Self> {
        let output_path = request.output_path.clone();
        let handle = engine.start(&request)?;
        let backend = handle.backend();
        Ok(Self {
            handle,
            backend,
            output_path,
        })
    }

    /// Sesión ligera que solo captura una imagen (selector de zona).
    pub fn start_screenshot(
        engine: &dyn RecordingEngine,
        monitor_index: usize,
    ) -> anyhow::Result<Self> {
        let handle = engine.start_screenshot(monitor_index)?;
        let backend = handle.backend();
        Ok(Self {
            handle,
            backend,
            output_path: PathBuf::new(),
        })
    }

    pub fn backend(&self) -> Arc<dyn RecordingBackend> {
        self.backend.clone()
    }

    pub fn output_path(&self) -> &Path {
        &self.output_path
    }

    pub fn request_stop(&self) {
        self.backend.request_stop();
    }

    /// Pausa o reanuda según el estado actual.
    pub fn toggle_pause(&self) {
        if self.backend.is_paused() {
            self.backend.request_resume();
        } else {
            self.backend.request_pause();
        }
    }

    /// Espera al cierre del archivo y devuelve la ruta final.
    pub fn finish(self) -> anyhow::Result<(PathBuf, Option<String>)> {
        self.handle.finish()
    }
}
