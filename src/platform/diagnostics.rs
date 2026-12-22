//! Registro de diagnóstico en archivo.
//!
//! Escribe en `<carpeta de datos>/grabador.log` (junto al ejecutable en modo
//! portable, o en `%APPDATA%\GrabadorPro`). El archivo se rota a `grabador.old.log`
//! cuando supera 2 MB, para que no crezca sin límite.

use std::{
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

/// Prepara la carpeta de datos y el archivo de registro. Se llama una vez al
/// arrancar; si falla, la app sigue funcionando sin registro.
pub fn init() {
    let dir = super::config_store::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("grabador.log");
    if std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() > MAX_LOG_BYTES) {
        let _ = std::fs::rename(&path, dir.join("grabador.old.log"));
    }
    let _ = LOG_PATH.set(path);
}

/// Ruta del archivo de registro, si se pudo preparar.
pub fn path() -> Option<&'static PathBuf> {
    LOG_PATH.get()
}

/// Añade una línea con fecha y hora al registro.
pub fn write(message: impl AsRef<str>) {
    let Some(path) = LOG_PATH.get() else {
        return;
    };
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let _guard = WRITE_LOCK.lock().unwrap();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[{stamp}] {}", message.as_ref());
    }
}

/// Atajo: `diag!("texto {variable}")` → `diagnostics::write(format!(...))`.
macro_rules! diag {
    ($($arg:tt)*) => {
        crate::platform::diagnostics::write(format!($($arg)*))
    };
}
pub(crate) use diag;

/// Abre la carpeta de datos con el archivo de registro seleccionado.
pub fn open() {
    let Some(path) = path() else {
        return;
    };
    let _ = std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
}

/// Adaptador del registro de diagnóstico al puerto de la UI.
pub struct FileDiagnostics;

impl crate::application::ports::DiagnosticsService for FileDiagnostics {
    fn open_log(&self) {
        open();
    }

    fn log_path(&self) -> PathBuf {
        path()
            .cloned()
            .unwrap_or_else(|| crate::platform::config_store::data_dir().join("grabador.log"))
    }
}
