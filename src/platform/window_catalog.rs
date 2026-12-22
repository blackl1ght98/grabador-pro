//! Enumeración de las ventanas que se pueden capturar.
//!
//! `Window::enumerate` solo comprueba visibilidad básica de Win32, así que
//! deja pasar ventanas «fantasma»: aplicaciones UWP suspendidas, hosts del
//! shell y ventanas ocultas que siguen marcadas como visibles. Aquí se
//! descartan las que DWM tiene «cloaked» (ocultas de verdad), las de tamaño
//! ridículo y las del propio proceso.

use windows_capture::window::Window;
use windows_sys::Win32::{
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::IsIconic,
};

use crate::domain::capture::WindowEntry;

/// Tamaño mínimo para considerar que una ventana es algo que se pueda grabar.
const MIN_WIDTH: i32 = 64;
const MIN_HEIGHT: i32 = 32;

/// Lista ordenada de ventanas abiertas y capturables en este momento.
pub fn list() -> Vec<WindowEntry> {
    let own_pid = std::process::id();
    let mut list: Vec<WindowEntry> = Vec::new();
    if let Ok(windows) = Window::enumerate() {
        for window in windows {
            if window.process_id().is_ok_and(|pid| pid == own_pid) {
                continue;
            }
            // Otra instancia de la propia app tampoco es un buen destino.
            if window
                .process_name()
                .is_ok_and(|name| name.eq_ignore_ascii_case("grabador-pro.exe"))
            {
                continue;
            }
            let Ok(title) = window.title() else {
                continue;
            };
            // Ventanas de la propia app (principal, HUD, bandeja…) u otra
            // instancia: no tiene sentido grabarse a sí misma.
            if title.is_empty() || title.starts_with("Grabador Pro") {
                continue;
            }
            if !is_capturable(&window) {
                continue;
            }
            if list.iter().any(|entry| entry.title == title) {
                continue;
            }
            list.push(WindowEntry {
                hwnd: window.as_raw_hwnd() as isize,
                minimized: is_minimized(&window),
                title,
            });
        }
    }
    list.sort_by_key(|entry| entry.title.to_lowercase());
    list
}

fn is_capturable(window: &Window) -> bool {
    if !window.is_valid() {
        return false;
    }
    // Una ventana minimizada suele medir 160×28 en Windows 11: el tamaño no
    // debe descartarla, porque sigue siendo una ventana real y abierta.
    if !is_minimized(window) {
        let (Ok(width), Ok(height)) = (window.width(), window.height()) else {
            return false;
        };
        if width < MIN_WIDTH || height < MIN_HEIGHT {
            return false;
        }
    }
    !is_cloaked(window.as_raw_hwnd())
}

fn is_minimized(window: &Window) -> bool {
    unsafe { IsIconic(window.as_raw_hwnd() as _) != 0 }
}

/// DWM marca con `DWMWA_CLOAKED` las ventanas que no se ven aunque Win32
/// diga que son visibles (UWP suspendidas, hosts ocultos, escritorios
/// virtuales…).
fn is_cloaked(raw_hwnd: *mut std::ffi::c_void) -> bool {
    let mut cloaked: u32 = 0;
    let result = unsafe {
        DwmGetWindowAttribute(
            raw_hwnd as _,
            DWMWA_CLOAKED as u32,
            std::ptr::addr_of_mut!(cloaked) as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    // Si DWM no responde, se deja la ventana en la lista.
    result == 0 && cloaked != 0
}

/// Implementación real del catálogo de ventanas.
pub struct WindowsWindowCatalog;

impl crate::application::ports::WindowCatalog for WindowsWindowCatalog {
    fn list(&self) -> Vec<WindowEntry> {
        list()
    }
}
