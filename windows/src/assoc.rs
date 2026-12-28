//! Integración con Windows: qué extensiones se abren con DurAmp y con qué icono.
//!
//! Se escribe solo en el usuario actual. Aquí DurAmp queda disponible para cada extensión; cuál es el programa
//! predeterminado lo elige la persona en Configuración, porque Windows no deja cambiarlo desde un programa.

use crate::tr;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

include!("types.rs");

/// `HKCU\<base>`, para poder probar sin tocar el registro de verdad.
struct Registry {
    base: String,
    exe: PathBuf,
}

fn real() -> Option<Registry> {
    Some(Registry { base: "Software".into(), exe: std::env::current_exe().ok()? })
}

pub fn is_on(ext: &str) -> bool {
    real().is_some_and(|r| r.is_on(ext))
}

/// Integra las extensiones de `on` y quita las de `off`.
pub fn change(on: &[&str], off: &[&str]) -> bool {
    let Some(r) = real() else { return false };
    let ok = r.change(on, off);
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    ok
}

/// Lo que pide el instalador: exactamente estas, separadas por comas.
pub fn set_exactly(list: &str) {
    let (on, off): (Vec<_>, Vec<_>) = TYPES.iter().partition(|t| list.split(',').any(|l| l.trim().eq_ignore_ascii_case(t)));
    change(&on, &off);
}

/// Si la carpeta de la versión portable cambió de sitio, lo integrado pasa a apuntar a la nueva.
pub fn repair() {
    let Some(r) = real() else { return };
    let lost: Vec<_> = TYPES.into_iter().filter(|t| r.owner(t).is_some_and(|e| !e.exists())).collect();
    if !lost.is_empty() {
        change(&lost, &[]);
    }
}

impl Registry {
    /// El .exe al que apunta ahora la extensión.
    fn owner(&self, ext: &str) -> Option<PathBuf> {
        let c = self.get(&format!(r"Classes\DurAmp.{ext}\shell\open\command"), "")?;
        Some(c.strip_prefix('"')?.split('"').next()?.into())
    }

    fn is_on(&self, ext: &str) -> bool {
        self.owner(ext).is_some_and(|e| same(&e, &self.exe))
    }

    fn change(&self, on: &[&str], off: &[&str]) -> bool {
        // Las que ahora son de otra copia de DurAmp no se tocan
        for ext in off.iter().filter(|t| self.is_on(t)) {
            self.delete(&format!(r"Classes\DurAmp.{ext}"));
            self.delete_value(&format!(r"Classes\.{ext}\OpenWithProgids"), &format!("DurAmp.{ext}"));
            self.delete_value(r"DurAmp\Capabilities\FileAssociations", &format!(".{ext}"));
        }
        let ok = on.iter().all(|ext| self.add(ext));
        if TYPES.iter().all(|t| self.owner(t).is_none()) {
            self.delete("DurAmp");
            self.delete_value("RegisteredApplications", "DurAmp");
        }
        ok
    }

    fn add(&self, ext: &str) -> bool {
        let Some(n) = TYPES.iter().position(|t| *t == ext) else { return false };
        let exe = self.exe.display();
        let class = format!(r"Classes\DurAmp.{ext}");
        let skin = ext == "wsz";
        let name = if skin { tr("Skin de DurAmp", "DurAmp skin").into() } else { format!("Audio {}", ext.to_uppercase()) };
        self.set(&class, "", &name)
            && self.set(&format!(r"{class}\DefaultIcon"), "", &format!("{exe},-{}", FIRST_ICON + n))
            // Sin esto, el explorador no ofrece abrir más de 15 canciones a la vez
            && (skin || self.set(&format!(r"{class}\shell\open"), "MultiSelectModel", "Player"))
            && self.set(&format!(r"{class}\shell\open\command"), "", &format!("\"{exe}\" \"%1\""))
            && self.set(&format!(r"Classes\.{ext}\OpenWithProgids"), &format!("DurAmp.{ext}"), "")
            // Para que salga en Configuración > Aplicaciones predeterminadas
            && self.set(r"DurAmp\Capabilities", "ApplicationName", "DurAmp")
            && self.set(r"DurAmp\Capabilities", "ApplicationDescription", "DurAmp Pixel Player")
            && self.set(r"DurAmp\Capabilities\FileAssociations", &format!(".{ext}"), &format!("DurAmp.{ext}"))
            && self.set("RegisteredApplications", "DurAmp", &format!(r"{}\DurAmp\Capabilities", self.base))
    }

    fn key(&self, key: &str) -> Vec<u16> {
        wide(&format!(r"{}\{key}", self.base))
    }

    fn set(&self, key: &str, name: &str, value: &str) -> bool {
        let v = wide(value);
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, self.key(key).as_ptr(), wide(name).as_ptr(), REG_SZ, v.as_ptr().cast(), v.len() as u32 * 2) == 0 }
    }

    fn get(&self, key: &str, name: &str) -> Option<String> {
        let mut v = [0u16; 2048];
        let mut n = std::mem::size_of_val(&v) as u32;
        let (key, name) = (self.key(key), wide(name));
        let e = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), v.as_mut_ptr().cast(), &mut n)
        };
        (e == 0).then(|| String::from_utf16_lossy(&v[..(n as usize / 2).saturating_sub(1)]))
    }

    fn delete(&self, key: &str) {
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, self.key(key).as_ptr()) };
    }

    fn delete_value(&self, key: &str, name: &str) {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, self.key(key).as_ptr(), wide(name).as_ptr()) };
    }
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_audio_type_can_be_integrated() {
        assert!(crate::tags::AUDIO.iter().all(|t| TYPES.contains(t)));
    }

    #[test]
    fn integrates_and_leaves_no_trace() {
        let base = format!(r"Software\DurAmpTest-{}", std::process::id());
        let a = Registry { base: base.clone(), exe: r"C:\Mi música\DurAmp.exe".into() };
        let b = Registry { base: base.clone(), exe: r"D:\portable\DurAmp.exe".into() };
        // Otro programa ya registrado para .mp3
        assert!(a.set(r"Classes\.mp3\OpenWithProgids", "Otro.mp3", ""));

        assert!(a.change(&["mp3", "flac"], &[]));
        assert!(a.is_on("mp3") && a.is_on("flac") && !a.is_on("wav") && !b.is_on("mp3"));
        assert_eq!(a.get(r"Classes\DurAmp.flac\DefaultIcon", "").unwrap(), r"C:\Mi música\DurAmp.exe,-3");
        assert_eq!(a.get(r"Classes\DurAmp.mp3\shell\open\command", "").unwrap(), r#""C:\Mi música\DurAmp.exe" "%1""#);
        assert_eq!(a.get(r"DurAmp\Capabilities\FileAssociations", ".mp3").unwrap(), "DurAmp.mp3");

        // La otra copia se queda con una; la primera no puede quitársela
        assert!(b.change(&["flac"], &[]));
        assert!(a.change(&[], &TYPES));
        assert!(b.is_on("flac") && a.owner("mp3").is_none());
        assert!(b.get("RegisteredApplications", "DurAmp").is_some());

        assert!(b.change(&[], &TYPES));
        assert!(b.get("RegisteredApplications", "DurAmp").is_none() && b.get(r"DurAmp\Capabilities", "ApplicationName").is_none());
        assert!(a.get(r"Classes\.mp3\OpenWithProgids", "Otro.mp3").is_some() && a.get(r"Classes\.mp3\OpenWithProgids", "DurAmp.mp3").is_none());
        let whole = wide(&base);
        assert_eq!(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, whole.as_ptr()) }, 0);
    }
}
