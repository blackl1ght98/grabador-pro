//! Icono en la bandeja del sistema (área de notificación).
//!
//! Un hilo propio crea una ventana oculta y su icono; el menú permite mostrar
//! la ventana principal o salir. Se activa o desactiva desde los ajustes sin
//! reiniciar la aplicación.

use std::{
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    thread,
};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{
            NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
            DispatchMessageW, GetCursorPos, GetMessageW, LoadIconW, MF_STRING, MSG, PostMessageW,
            PostQuitMessage, RegisterClassW, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
            TPM_LEFTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE,
            WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WNDCLASSW,
            WS_OVERLAPPED,
        },
    },
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_TRAY_TOGGLE: u32 = WM_APP + 2;
const TRAY_ID: u32 = 1;
const MENU_SHOW: usize = 1;
const MENU_EXIT: usize = 2;

static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static WANTED: AtomicBool = AtomicBool::new(false);
static STARTED: OnceLock<()> = OnceLock::new();

/// Arranca el hilo del icono (una sola vez por proceso).
pub fn start() {
    STARTED.get_or_init(|| {
        let _ = thread::Builder::new()
            .name("grabador-bandeja".into())
            .spawn(tray_thread);
    });
}

/// Muestra u oculta el icono de la bandeja.
pub fn set_enabled(enabled: bool) {
    WANTED.store(enabled, Ordering::SeqCst);
    let hwnd = TRAY_HWND.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            PostMessageW(hwnd as HWND, WM_TRAY_TOGGLE, usize::from(enabled), 0);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn tray_thread() {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let class_name = wide("GrabadorProTray");
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        let _ = RegisterClassW(&class);
        // Ventana normal oculta: Shell_NotifyIcon la acepta sin problemas.
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        TRAY_HWND.store(hwnd as isize, Ordering::SeqCst);
        if WANTED.load(Ordering::SeqCst) {
            add_icon(hwnd);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_icon(hwnd);
        TRAY_HWND.store(0, Ordering::SeqCst);
    }
}

fn app_icon() -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        // El icono incrustado por build.rs usa el identificador 1
        // (MAKEINTRESOURCE(1)).
        let icon = LoadIconW(instance, std::ptr::without_provenance(1));
        if icon.is_null() {
            LoadIconW(
                ptr::null_mut(),
                windows_sys::Win32::UI::WindowsAndMessaging::IDI_APPLICATION,
            )
        } else {
            icon
        }
    }
}

unsafe fn add_icon(hwnd: HWND) {
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = app_icon();
        let tip = wide("Grabador Pro");
        for (slot, unit) in data.szTip.iter_mut().zip(tip.iter()) {
            *slot = *unit;
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
    }
}

unsafe fn remove_icon(hwnd: HWND) {
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY_TOGGLE => {
                if wparam != 0 {
                    add_icon(hwnd);
                } else {
                    remove_icon(hwnd);
                }
                0
            }
            WM_TRAY => {
                let event = (lparam as u32) & 0xFFFF;
                if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                    show_menu(hwnd);
                } else if event == WM_LBUTTONDBLCLK {
                    restore_main_window();
                }
                0
            }
            WM_COMMAND => {
                match wparam & 0xFFFF {
                    MENU_SHOW => restore_main_window(),
                    MENU_EXIT => quit_app(),
                    _ => {}
                }
                0
            }
            WM_DESTROY => {
                remove_icon(hwnd);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let show = wide(crate::ui::i18n::t("Mostrar Grabador Pro"));
        let exit = wide(crate::ui::i18n::t("Salir"));
        AppendMenuW(menu, MF_STRING, MENU_SHOW, show.as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_EXIT, exit.as_ptr());

        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        // Sin poner la ventana en primer plano, el menú no se cierra al
        // hacer clic fuera.
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        DestroyMenu(menu);
    }
}

fn restore_main_window() {
    let Some(hwnd) = crate::ui::app::main_window_hwnd() else {
        return;
    };
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

fn quit_app() {
    let Some(hwnd) = crate::ui::app::main_window_hwnd() else {
        return;
    };
    unsafe {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

/// Adaptador del icono de bandeja al puerto de la UI.
pub struct SystemTray;

impl crate::application::ports::TrayService for SystemTray {
    fn start(&self) {
        crate::platform::tray::start();
    }

    fn set_enabled(&self, enabled: bool) {
        crate::platform::tray::set_enabled(enabled);
    }
}
