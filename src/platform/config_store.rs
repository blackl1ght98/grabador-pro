//! Persistencia de la configuración en disco.
//!
//! En modo portable (con `portable.txt` junto al ejecutable) se guarda ahí;
//! si no, en `%APPDATA%\GrabadorPro`.

use std::path::PathBuf;

use crate::domain::config::Config;

/// Carpeta de datos de la aplicación.
pub fn data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join("portable.txt").exists()
    {
        return dir.to_path_buf();
    }
    std::env::var("APPDATA")
        .map(|appdata| PathBuf::from(appdata).join("GrabadorPro"))
        .unwrap_or_else(|_| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.txt")
}

pub fn load() -> Config {
    std::fs::read_to_string(config_path())
        .map(|text| Config::from_text(&text))
        .unwrap_or_default()
}

pub fn save(config: &Config) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, config.to_text());
}

/// Implementación en disco del puerto de configuración.
pub struct FileConfigRepository;

impl crate::application::ports::ConfigRepository for FileConfigRepository {
    fn load(&self) -> Config {
        load()
    }

    fn save(&self, config: &Config) {
        save(config);
    }
}
