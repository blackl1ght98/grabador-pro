//! Arranque automático con Windows usando la clave `Run` del usuario
//! (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), sin privilegios.

use std::{os::windows::process::CommandExt, process::Command};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "GrabadorPro";

fn reg(args: &[&str]) -> Option<std::process::Output> {
    Command::new("reg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
}

/// ¿Está registrada la aplicación para arrancar con Windows?
pub fn is_enabled() -> bool {
    reg(&["query", KEY, "/v", VALUE]).is_some_and(|output| output.status.success())
}

/// Activa o desactiva el arranque automático.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let output = if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let value = format!("\"{}\"", exe.display());
        reg(&["add", KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &value, "/f"])
    } else {
        reg(&["delete", KEY, "/v", VALUE, "/f"])
    };
    match output {
        Some(output) if output.status.success() => Ok(()),
        Some(_) => {
            Err("No se pudo modificar el arranque automático (clave Run del usuario)".to_owned())
        }
        None => Err("No se pudo ejecutar reg.exe".to_owned()),
    }
}

/// Adaptador del registro al puerto de arranque automático.
pub struct RegistryAutostart;

impl crate::application::ports::AutostartService for RegistryAutostart {
    fn is_enabled(&self) -> bool {
        is_enabled()
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        set_enabled(enabled)
    }
}
