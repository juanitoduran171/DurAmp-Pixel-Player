//! Botones en la vista previa que sale al acercar el ratón al icono de la barra de tareas.

use crate::media::Key;
use crate::skin::Sheet;
use crate::tr;
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP,
};
use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Lo que Windows pide.
pub enum Ask {
    Key(Key),
    /// La imagen de la vista previa, de este tamaño como mucho
    Thumb(u32, u32),
    /// La ventana entera, al pasar por encima de la vista previa
    Peek,
}

/// Lo que muestran los botones.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct State {
    pub song: bool,
    pub playing: bool,
    pub favorite: bool,
}

pub struct Taskbar(Rc<RefCell<Bar>>);

const IID: GUID = GUID::from_u128(0xea1afb91_9e28_4b86_90e9_9e9f8a5eefaf);
// Lugar de cada función en ITaskbarList3
const RELEASE: usize = 2;
const INIT: usize = 3;
const ADD_BUTTONS: usize = 15;
const UPDATE_BUTTONS: usize = 16;
type Buttons = unsafe extern "system" fn(*mut c_void, HWND, u32, *const THUMBBUTTON) -> HRESULT;
type Simple = unsafe extern "system" fn(*mut c_void) -> i32;

struct Bar {
    hwnd: HWND,
    list: *mut c_void,
    /// Mensaje con el que Windows avisa que ya hay botón en la barra (también si se reinicia el explorador)
    created: u32,
    icons: [HICON; 6],
    light: bool,
    state: State,
    ask: Box<dyn Fn(Ask)>,
}

impl Taskbar {
    /// None si Windows no lo ofrece: el reproductor funciona igual sin esto.
    pub fn new(hwnd: isize, ask: impl Fn(Ask) + 'static) -> Option<Taskbar> {
        let mut list = null_mut();
        let name: Vec<u16> = "TaskbarButtonCreated\0".encode_utf16().collect();
        let light = light_theme();
        unsafe {
            if CoCreateInstance(&TaskbarList, null_mut(), CLSCTX_INPROC_SERVER, &IID, &mut list) < 0 {
                return None;
            }
            if method::<Simple>(list, INIT)(list) < 0 {
                method::<Simple>(list, RELEASE)(list);
                return None;
            }
            let created = RegisterWindowMessageW(name.as_ptr());
            let bar = Bar { hwnd: hwnd as _, list, created, icons: icons(light), light, state: State::default(), ask: Box::new(ask) };
            let bar = Rc::new(RefCell::new(bar));
            // Vive lo mismo que la ventana, que se cierra con el programa
            SetWindowSubclass(hwnd as _, Some(proc), 2, Rc::into_raw(bar.clone()) as usize);
            bar.borrow().send(ADD_BUTTONS);
            Some(Taskbar(bar))
        }
    }

    /// Si la vista previa la dibuja DurAmp, o Windows con la ventana tal cual.
    pub fn set_custom(&self, on: bool) {
        let on = on as i32;
        for a in [DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP] {
            unsafe { DwmSetWindowAttribute(self.0.borrow().hwnd, a as u32, &on as *const i32 as _, 4) };
        }
        self.refresh();
    }

    /// La imagen cambió: Windows vuelve a pedirla cuando la necesita.
    pub fn refresh(&self) {
        unsafe { DwmInvalidateIconicBitmaps(self.0.borrow().hwnd) };
    }

    pub fn thumb(&self, s: &Sheet) {
        with_bitmap(s, |b| unsafe { DwmSetIconicThumbnail(self.0.borrow().hwnd, b, 0) });
    }

    pub fn peek(&self, s: &Sheet) {
        with_bitmap(s, |b| unsafe { DwmSetIconicLivePreviewBitmap(self.0.borrow().hwnd, b, null(), 0) });
    }

    /// Cierto si cambió algo.
    pub fn show(&self, s: State) -> bool {
        let mut b = self.0.borrow_mut();
        let changed = b.state != s;
        if changed {
            b.state = s;
            b.send(UPDATE_BUTTONS);
        }
        changed
    }
}

impl Bar {
    fn send(&self, what: usize) -> HRESULT {
        let s = self.state;
        let play = if s.playing { (2, tr("Pausa", "Pause")) } else { (1, tr("Reproducir", "Play")) };
        let heart = if s.favorite { (5, tr("Quitar de favoritos", "Remove from favorites")) } else { (4, tr("Agregar a favoritos", "Add to favorites")) };
        let all = [(0, tr("Anterior", "Previous")), play, (3, tr("Siguiente", "Next")), heart];
        let b: [THUMBBUTTON; 4] = std::array::from_fn(|i| {
            let mut b: THUMBBUTTON = unsafe { std::mem::zeroed() };
            b.dwMask = THB_ICON | THB_TOOLTIP | THB_FLAGS;
            b.iId = i as u32;
            b.hIcon = self.icons[all[i].0];
            b.szTip.iter_mut().zip(all[i].1.encode_utf16()).for_each(|(d, c)| *d = c);
            b.dwFlags = if s.song { THBF_ENABLED } else { THBF_DISABLED };
            b
        });
        unsafe { method::<Buttons>(self.list, what)(self.list, self.hwnd, b.len() as u32, b.as_ptr()) }
    }
}

/// Función número `i` del objeto COM.
unsafe fn method<F: Copy>(obj: *mut c_void, i: usize) -> F {
    let table = *(obj as *const *const *const c_void);
    std::mem::transmute_copy(&*table.add(i))
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, bar: usize) -> LRESULT {
    let bar = &*(bar as *const RefCell<Bar>);
    if m == WM_COMMAND && (w >> 16) as u32 == THBN_CLICKED {
        if let Ok(b) = bar.try_borrow() {
            (b.ask)(Ask::Key(match w & 0xFFFF {
                0 => Key::Prev,
                1 => Key::Toggle,
                2 => Key::Next,
                _ => Key::Favorite,
            }));
        }
        return 0;
    }
    if m == WM_DWMSENDICONICTHUMBNAIL || m == WM_DWMSENDICONICLIVEPREVIEWBITMAP {
        if let Ok(b) = bar.try_borrow() {
            let (w, h) = ((l >> 16) as u32 & 0xFFFF, l as u32 & 0xFFFF);
            (b.ask)(if m == WM_DWMSENDICONICTHUMBNAIL { Ask::Thumb(w, h) } else { Ask::Peek });
        }
        return 0;
    }
    if let Ok(mut b) = bar.try_borrow_mut() {
        if m == b.created {
            b.send(ADD_BUTTONS);
        } else if m == WM_SETTINGCHANGE && light_theme() != b.light {
            b.light = !b.light;
            let new = icons(b.light);
            let old = std::mem::replace(&mut b.icons, new);
            b.send(UPDATE_BUTTONS);
            for i in old {
                DestroyIcon(i);
            }
        }
    }
    DefSubclassProc(h, m, w, l)
}

/// Windows copia el mapa de bits, así que se borra al terminar.
fn with_bitmap(s: &Sheet, f: impl Fn(HBITMAP) -> HRESULT) {
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (s.w as i32, -(s.h as i32));
    (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
    let mut px = null_mut();
    unsafe {
        let b = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut px, null_mut(), 0);
        if !b.is_null() {
            for (i, p) in s.px.iter().enumerate() {
                *(px as *mut u32).add(i) = p | 0xFF00_0000;
            }
            f(b);
            DeleteObject(b);
        }
    }
}

/// La barra de tareas puede ser clara u oscura, aparte del tema de las apps.
fn light_theme() -> bool {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("SystemUsesLightTheme"));
    let (mut v, mut n) = (0u32, 4u32);
    let e = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as _, &mut n)
    };
    e == 0 && v != 0
}

fn icons(light: bool) -> [HICON; 6] {
    let rgb = if light { 0x202020 } else { 0xFFFFFF };
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as usize;
    std::array::from_fn(|i| {
        let px: Vec<u32> = coverage(i, size).into_iter().map(|a| (a as u32) << 24 | rgb).collect();
        let mask = vec![0u8; size.div_ceil(16) * 2 * size];
        unsafe {
            let color = CreateBitmap(size as i32, size as i32, 1, 32, px.as_ptr().cast());
            let mask = CreateBitmap(size as i32, size as i32, 1, 1, mask.as_ptr().cast());
            let icon = CreateIconIndirect(&ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color });
            DeleteObject(color);
            DeleteObject(mask);
            icon
        }
    })
}

/// Opacidad de cada píxel del dibujo `i`, con bordes suaves.
fn coverage(i: usize, size: usize) -> Vec<u8> {
    const SUB: usize = 8;
    let at = |v: usize| (v as f32 + 0.5) / (size * SUB) as f32;
    (0..size * size)
        .map(|p| {
            let (x, y) = (p % size * SUB, p / size * SUB);
            let n = (0..SUB * SUB).filter(|s| inside(i, at(x + s % SUB), at(y + s / SUB))).count();
            (n * 255 / (SUB * SUB)) as u8
        })
        .collect()
}

/// Los dibujos, en un cuadro de 1 × 1: anterior, reproducir, pausa, siguiente, corazón vacío y lleno.
fn inside(i: usize, x: f32, y: f32) -> bool {
    let triangle = |x: f32, from: f32, to: f32| x >= from && (y - 0.5).abs() <= (to - x) / (to - from) * 0.38;
    let heart = |k: f32| {
        let (x, y) = ((x - 0.5) * k, (0.54 - y) * k);
        (x * x + y * y - 1.0).powi(3) - x * x * y * y * y <= 0.0
    };
    let next = |x: f32| triangle(x, 0.14, 0.72) || (0.72..0.86).contains(&x) && (y - 0.5).abs() <= 0.38;
    match i {
        0 => next(1.0 - x),
        1 => triangle(x, 0.2, 0.9),
        2 => ((0.2..0.42).contains(&x) || (0.58..0.8).contains(&x)) && (y - 0.5).abs() <= 0.38,
        3 => next(x),
        4 => heart(2.6) && !heart(3.6),
        _ => heart(2.6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawings_fit_and_differ() {
        for size in [16, 20, 24, 32] {
            let all: Vec<_> = (0..6).map(|i| coverage(i, size)).collect();
            for (i, a) in all.iter().enumerate() {
                let ink = a.iter().map(|&v| v as usize).sum::<usize>() / 255;
                assert!(ink * 100 > size * size * 12 && ink * 100 < size * size * 70, "{i} a {size}: {ink}");
                let edge = (0..size).flat_map(|k| [a[k], a[(size - 1) * size + k], a[k * size], a[k * size + size - 1]]);
                assert_eq!(edge.max(), Some(0), "{i} a {size} toca el borde");
                assert!(all[..i].iter().all(|b| a != b));
            }
        }
    }
}
