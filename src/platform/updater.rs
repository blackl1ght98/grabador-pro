//! Comprobación e instalación de actualizaciones desde GitHub Releases.

use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};

use serde_json::Value;
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

use super::diagnostics::diag;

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
///
/// Todo se prepara en la carpeta temporal, que siempre es escribible. Si la
/// carpeta del ejecutable necesita permisos (Archivos de programa), el script
/// se lanza con UAC para poder reemplazarlo. Devuelve la ruta del script.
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

    // Zona de preparación escribible: el único paso que toca la carpeta de
    // instalación es el reemplazo final, y ese se hace con permiso.
    let staging = std::env::temp_dir().join("GrabadorPro-actualizacion");
    fs::create_dir_all(&staging)
        .map_err(|error| format!("No se pudo preparar la actualización: {error}"))?;
    let pending = staging.join("grabador-pro-nuevo.exe");
    fs::write(&pending, bytes.as_ref())
        .map_err(|error| format!("No se pudo escribir el archivo nuevo: {error}"))?;

    // Si la carpeta de instalación no es escribible, hay que elevar.
    let needs_elevation = !can_write(directory);
    let relaunch = if needs_elevation {
        format!("explorer.exe \"{}\"", current.display())
    } else {
        format!("start \"\" \"{}\"", current.display())
    };

    let script = staging.join("actualizar-grabador.bat");
    let pid = std::process::id();
    let error_file = directory.join("error-actualizacion.txt");
    let log_file = std::env::var("PUBLIC")
        .map(|public| std::path::PathBuf::from(public).join("GrabadorPro-actualizacion.log"))
        .unwrap_or_else(|_| staging.join("actualizacion.log"));
    let content = format!(
        "@echo off\r\n\
         setlocal\r\n\
         set LOG=\"{log}\"\r\n\
         echo [%date% %time%] Inicio de la actualizacion> %LOG%\r\n\
         whoami >> %LOG% 2>&1\r\n\
         echo Esperando a que cierre el PID {pid}...>> %LOG%\r\n\
         set ESPERAS=0\r\n\
         :esperar\r\n\
         tasklist /FI \"PID eq {pid}\" /NH | find \"{pid}\" >nul\r\n\
         if errorlevel 1 goto listo\r\n\
         set /a ESPERAS+=1\r\n\
         if %ESPERAS% GEQ 240 (\r\n\
           echo La aplicacion no se cerro a tiempo.>> %LOG%\r\n\
           goto error\r\n\
         )\r\n\
         ping -n 2 127.0.0.1 >nul\r\n\
         goto esperar\r\n\
         :listo\r\n\
         echo Reemplazando el ejecutable...>> %LOG%\r\n\
         set INTENTOS=0\r\n\
         :mover\r\n\
         move /Y \"{nuevo}\" \"{actual}\" >> %LOG% 2>&1\r\n\
         if not errorlevel 1 goto exito\r\n\
         set /a INTENTOS+=1\r\n\
         if %INTENTOS% GEQ 5 goto error\r\n\
         ping -n 2 127.0.0.1 >nul\r\n\
         goto mover\r\n\
         :exito\r\n\
         echo Actualizado correctamente.>> %LOG%\r\n\
         {relanzar}\r\n\
         goto fin\r\n\
         :error\r\n\
         echo ERROR: no se pudo actualizar.>> %LOG%\r\n\
         echo No se pudo actualizar Grabador Pro.> \"{error}\"\r\n\
         echo.\r\n\
         echo No se pudo actualizar Grabador Pro. Instala la nueva version desde la pagina de releases.\r\n\
         pause\r\n\
         :fin\r\n\
         del \"%~f0\"\r\n",
        pid = pid,
        nuevo = pending.display(),
        actual = current.display(),
        error = error_file.display(),
        relanzar = relaunch,
        log = log_file.display(),
    );
    fs::write(&script, content)
        .map_err(|error| format!("No se pudo preparar la actualización: {error}"))?;

    if needs_elevation {
        if let Err(error) = run_elevated(&script) {
            // No se deja basura si el permiso no se concedió.
            let _ = fs::remove_file(&pending);
            let _ = fs::remove_file(&script);
            diag!("Actualización sin permiso de administrador: {error}");
            return Err(error);
        }
    } else {
        Command::new("cmd")
            .args(["/C", "start", "", "/MIN", script.to_string_lossy().as_ref()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("No se pudo iniciar el actualizador: {error}"))?;
    }

    Ok(script)
}

/// Comprueba si el proceso puede escribir en una carpeta.
fn can_write(directory: &std::path::Path) -> bool {
    let probe = directory.join(".grabador-permiso.tmp");
    match fs::write(&probe, b"x") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Ejecuta el script pidiendo permiso de administrador (UAC).
fn run_elevated(script: &std::path::Path) -> Result<(), String> {
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
    let verb = wide("runas");
    let file = wide("cmd.exe");
    // Ruta absoluta entre comillas: no depende del directorio de trabajo del
    // proceso elevado (que puede no ser accesible con otras credenciales).
    let params = wide(&format!("/C call \"{}\"", script.display()));
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;

    if result <= 32 {
        return Err(match result {
            5 => "Acceso denegado al pedir permiso de administrador".to_owned(),
            1223 => "Actualización cancelada: se necesita permiso de administrador".to_owned(),
            code => format!("No se pudo pedir permiso de administrador (código {code})"),
        });
    }
    Ok(())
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
