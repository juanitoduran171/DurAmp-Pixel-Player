//! Lo que se le pide directamente a Windows: menús emergentes e idioma.

use std::sync::OnceLock;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub enum Menu<T> {
    Item(String, T),
    Check(String, bool, T),
    Sub(String, Vec<Menu<T>>),
    Sep,
}

pub fn spanish() -> bool {
    static ES: OnceLock<bool> = OnceLock::new();
    *ES.get_or_init(|| unsafe { GetUserDefaultUILanguage() } & 0x3FF == 0x0A)
}

/// Límites verticales de la pantalla donde está la ventana, sin la barra de tareas.
pub fn work_area(hwnd: isize) -> Option<(i32, i32)> {
    unsafe {
        let mut i: MONITORINFO = std::mem::zeroed();
        i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let m = MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONEAREST);
        (GetMonitorInfoW(m, &mut i) != 0).then_some((i.rcWork.top, i.rcWork.bottom))
    }
}

/// Selector de color de Windows. `rgb` es 0x00RRGGBB.
pub fn pick_color(hwnd: isize, rgb: u32) -> Option<u32> {
    use windows_sys::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
    let swap = |c: u32| (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF; // Windows usa BGR
    let mut custom = [0xFFFFFF; 16];
    unsafe {
        let mut c: CHOOSECOLORW = std::mem::zeroed();
        c.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
        c.hwndOwner = hwnd as _;
        c.rgbResult = swap(rgb);
        c.lpCustColors = custom.as_mut_ptr();
        c.Flags = CC_FULLOPEN | CC_RGBINIT;
        (ChooseColorW(&mut c) != 0).then(|| swap(c.rgbResult))
    }
}

/// Al apagar Windows o actualizar DurAmp, la ventana se cierra como con la X y así guarda la lista y los ajustes.
pub fn close_on_shutdown(hwnd: isize) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        if m == WM_ENDSESSION && w != 0 {
            SendMessageW(h, WM_CLOSE, 0, 0);
        }
        DefSubclassProc(h, m, w, l)
    }
    unsafe { SetWindowSubclass(hwnd as _, Some(proc), 1, 0) };
}

/// Mientras exista, el desinstalador sabe que DurAmp está abierto. Windows lo quita al terminar el programa.
pub fn mark_running() {
    let name: Vec<u16> = "DurAmpInstalled\0".encode_utf16().collect();
    unsafe { windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
}

/// Página de Windows para elegir con qué se abre la música: ningún programa puede cambiarlo por su cuenta.
pub fn default_apps() {
    let _ = std::process::Command::new("explorer.exe").arg("ms-settings:defaultapps?registeredAppUser=DurAmp").spawn();
}

fn wide(s: &str) -> Vec<u16> {
    s.replace('&', "&&").encode_utf16().chain([0]).collect()
}

/// Muestra el menú junto al puntero y espera la elección.
pub fn popup<T: Clone>(hwnd: isize, menu: &[Menu<T>]) -> Option<T> {
    fn build<T: Clone>(menu: &[Menu<T>], out: &mut Vec<T>) -> HMENU {
        unsafe {
            let m = CreatePopupMenu();
            for e in menu {
                match e {
                    Menu::Item(s, v) | Menu::Check(s, _, v) => {
                        out.push(v.clone());
                        let on = matches!(e, Menu::Check(_, true, _));
                        AppendMenuW(m, MF_STRING | if on { MF_CHECKED } else { 0 }, out.len(), wide(s).as_ptr());
                    }
                    Menu::Sub(s, v) => {
                        let sub = build(v, out);
                        AppendMenuW(m, MF_POPUP, sub as usize, wide(s).as_ptr());
                    }
                    Menu::Sep => {
                        AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
                    }
                }
            }
            m
        }
    }
    let mut values = Vec::new();
    let m = build(menu, &mut values);
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    let pick = unsafe {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, std::ptr::null());
        DestroyMenu(m); // incluye los submenús
        r
    };
    values.into_iter().nth((pick as usize).checked_sub(1)?)
}
