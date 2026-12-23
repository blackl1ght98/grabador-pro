//! Capa de infraestructura: adaptadores concretos de Windows (captura,
//! audio, registro, GitHub, bandeja…). Implementa los puertos de aplicación.

pub mod audio;
pub mod autostart;
pub mod camera;
pub mod config_store;
pub mod diagnostics;
pub mod media;
pub mod mp4;
pub mod recorder;
pub mod screenshot;
pub mod tray;
pub mod updater;
pub mod window_catalog;
