//! Comprobación e instalación de actualizaciones desde GitHub Releases.

use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};

use serde_json::Value;

const LATEST_URL: &str = "https://api.github.com/repos/blackl1ght98/grabador-pro/releases/latest";
const USER_AGENT: &str = "Grabador-Pro-Updater";

/// Datos de la última release publicada.
#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub tag: String,
    /// URL del ejecutable suelto dentro de la release.
    pub exe_url: String,
    /// `true` cuando la versión es la misma pero el archivo publicado cambió.
    pub same_version: bool,
}

/// Comprueba GitHub y devuelve `Some` solo si hay una versión más nueva.
pub fn check_latest() -> Result<Option<Release>, String> {
    let client = client()?;
    let value: Value = client
        .get(LATEST_URL)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(|error| format!("No se pudo contactar con GitHub: {error}"))?
        .json()
        .map_err(|error| format!("Respuesta de GitHub incorrecta: {error}"))?;

    let tag = value
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let version = normalize_version(&tag);
    if version.is_empty() {
        return Err("GitHub no devolvió una versión válida".to_owned());
    }
    let version_newer = is_newer(&version, &current_version());

    let asset = value
        .get("assets")
        .and_then(Value::as_array)
        .and_then(|assets| {
            assets.iter().find(|asset| {
                asset
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name == "grabador-pro.exe")
            })
        });
    let exe_url = asset
        .and_then(|asset| asset.get("browser_download_url"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();

    if exe_url.is_empty() {
        return Err("La release no incluye grabador-pro.exe".to_owned());
    }

    // Si la versión es la misma, comparamos el tamaño del archivo publicado
    // con el instalado: detecta archivos reemplazados bajo el mismo tag.
    let remote_size = asset
        .and_then(|asset| asset.get("size"))
        .and_then(Value::as_u64);
    let local_size = std::env::current_exe()
        .ok()
        .and_then(|path| fs::metadata(path).ok())
        .map(|metadata| metadata.len());
    let same_version = !version_newer && remote_size.is_some() && remote_size != local_size;

    if !version_newer && !same_version {
        return Ok(None);
    }

    Ok(Some(Release {
        version,
        tag,
        exe_url,
        same_version,
    }))
}

/// Descarga el ejecutable nuevo y deja un script que reemplaza el actual
/// cuando la aplicación termine (Windows impide sobrescribir un exe en uso).
/// Devuelve la ruta del script para poder cerrar la app justo después.
pub fn download_and_schedule(release: &Release) -> Result<PathBuf, String> {
    let client = client()?;
    let bytes = client
        .get(&release.exe_url)
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.bytes())
        .map_err(|error| format!("No se pudo descargar la actualización: {error}"))?;

    let current = std::env::current_exe().map_err(|error| error.to_string())?;
    let directory = current
        .parent()
        .ok_or_else(|| "No se encontró la carpeta del ejecutable".to_owned())?;

    let pending = directory.join("grabador-pro-nuevo.exe");
    fs::write(&pending, bytes.as_ref())
        .map_err(|error| format!("No se pudo escribir el archivo nuevo: {error}. Prueba a ejecutar la app como administrador."))?;

    let script = directory.join("actualizar-grabador.bat");
    let pid = std::process::id();
    let content = format!(
        "@echo off\r\n\
         :esperar\r\n\
         tasklist /FI \"PID eq {pid}\" /NH | find \"{pid}\" >nul\r\n\
         if not errorlevel 1 (\r\n\
           ping -n 2 127.0.0.1 >nul\r\n\
           goto esperar\r\n\
         )\r\n\
         move /Y \"{nuevo}\" \"{actual}\" >nul\r\n\
         if errorlevel 1 (\r\n\
           echo No se pudo reemplazar el ejecutable. Ejecuta la app como administrador. > \"{directorio}\\error-actualizacion.txt\"\r\n\
         ) else (\r\n\
           start \"\" \"{actual}\"\r\n\
         )\r\n\
         del \"%~f0\"\r\n",
        pid = pid,
        nuevo = pending.display(),
        actual = current.display(),
        directorio = directory.display(),
    );
    fs::write(&script, content)
        .map_err(|error| format!("No se pudo preparar la actualización: {error}"))?;

    Command::new("cmd")
        .args(["/C", "start", "", "/MIN", script.to_string_lossy().as_ref()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("No se pudo iniciar el actualizador: {error}"))?;

    Ok(script)
}

fn current_version() -> String {
    // Variable de prueba: permite simular una versión anterior sin recompilar.
    std::env::var("GRABADOR_TEST_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned())
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|error| format!("No se pudo crear el cliente HTTP: {error}"))
}

fn normalize_version(text: &str) -> String {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let mut parts = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if character.is_ascii_digit() {
            current.push(character);
        } else if !current.is_empty() {
            parts.push(current.parse::<u64>().unwrap_or(0).to_string());
            current.clear();
        }
    }
    if !current.is_empty() {
        parts.push(current.parse::<u64>().unwrap_or(0).to_string());
    }
    parts.join(".")
}

fn is_newer(latest: &str, current: &str) -> bool {
    let latest: Vec<u64> = latest
        .split('.')
        .filter_map(|part| part.parse().ok())
        .collect();
    let current: Vec<u64> = current
        .split('.')
        .filter_map(|part| part.parse().ok())
        .collect();
    let length = latest.len().max(current.len());
    for index in 0..length {
        let a = *latest.get(index).unwrap_or(&0);
        let b = *current.get(index).unwrap_or(&0);
        if a != b {
            return a > b;
        }
    }
    false
}

/// Muestra la ruta del archivo de error que puede dejar el script.
pub fn error_file() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(|dir| dir.join("error-actualizacion.txt"))
}

impl From<Release> for crate::application::ports::ReleaseInfo {
    fn from(release: Release) -> Self {
        Self {
            version: release.version,
            tag: release.tag,
            exe_url: release.exe_url,
            same_version: release.same_version,
        }
    }
}

impl From<&crate::application::ports::ReleaseInfo> for Release {
    fn from(release: &crate::application::ports::ReleaseInfo) -> Self {
        Self {
            version: release.version.clone(),
            tag: release.tag.clone(),
            exe_url: release.exe_url.clone(),
            same_version: release.same_version,
        }
    }
}

/// Adaptador de GitHub Releases al puerto de actualizaciones.
pub struct GitHubUpdater;

impl crate::application::ports::UpdateService for GitHubUpdater {
    fn check_latest(&self) -> Result<Option<crate::application::ports::ReleaseInfo>, String> {
        check_latest().map(|release| release.map(Into::into))
    }

    fn download_and_schedule(
        &self,
        release: &crate::application::ports::ReleaseInfo,
    ) -> Result<PathBuf, String> {
        download_and_schedule(&Release::from(release))
    }

    fn error_file(&self) -> Option<PathBuf> {
        error_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_y_compara_versiones() {
        assert_eq!(normalize_version("v1.2.3"), "1.2.3");
        assert_eq!(normalize_version("0.2.0-beta"), "0.2.0");
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
    }
}
