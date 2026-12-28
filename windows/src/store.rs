//! Ajustes y lista guardados en %APPDATA%\DurAmp o, en la versión portable, en la carpeta `data` junto al programa.

use crate::queue::Item;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub volume: f32,
    pub balance: f32,
    pub eq_on: bool,
    pub preamp: f32,
    pub gains: [f32; 10],
    pub shuffle: bool,
    pub repeat: bool,
    pub remaining: bool,
    pub vis: u8,
    /// Nombre de un skin incluido o de un archivo de la carpeta de skins
    pub skin: String,
    pub scale: u32, // 0 = según la pantalla
    pub show_eq: bool,
    /// Carátula y letra; el ecualizador ocupa el mismo lugar
    pub show_lyrics: bool,
    /// Ajustes del analizador; vacío hasta que se cambien
    pub phases: Vec<i32>,
    pub show_list: bool,
    pub list_h: i32,
    /// Pestaña abierta
    pub tab: u8,
    pub on_top: bool,
    /// Vista previa en la barra de tareas: 0 carátula, 1 visualizador, 2 la ventana
    pub preview: u8,
    pub window: Option<(i32, i32)>,
    pub current: Option<usize>,
    pub position_ms: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            volume: 0.8,
            balance: 0.0,
            eq_on: false,
            preamp: 0.0,
            gains: [0.0; 10],
            shuffle: false,
            repeat: false,
            remaining: false,
            vis: 1,
            skin: "DurAmp".into(),
            scale: 0,
            show_eq: false,
            show_lyrics: true,
            phases: Vec::new(),
            show_list: true,
            list_h: 232,
            tab: 0,
            on_top: false,
            preview: 0,
            window: None,
            current: None,
            position_ms: 0,
        }
    }
}

/// `DURAMP_DATA` permite usar otra carpeta (pruebas).
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("DURAMP_DATA") {
        return d.into();
    }
    if let Some(d) = portable() {
        return d.into();
    }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DurAmp")
}

/// La carpeta de datos de la versión portable: la que tiene `portable.txt` junto al programa.
/// Si no se puede escribir ahí (disco protegido), se usa la normal en vez de perder los ajustes.
pub fn portable() -> Option<&'static Path> {
    static DATA: OnceLock<Option<PathBuf>> = OnceLock::new();
    DATA.get_or_init(|| portable_in(std::env::current_exe().ok()?.parent()?)).as_deref()
}

fn portable_in(exe: &Path) -> Option<PathBuf> {
    if !exe.join("portable.txt").is_file() {
        return None;
    }
    let data = exe.join("data");
    let probe = data.join("probe.tmp");
    std::fs::create_dir_all(&data).and_then(|_| std::fs::write(&probe, "")).ok()?;
    let _ = std::fs::remove_file(probe);
    Some(data)
}

/// Un USB puede cambiar de letra de un PC a otro: la música que iba en él se busca en la letra nueva.
pub fn follow_drive() {
    let Some(data) = portable() else { return };
    let Some(now) = data.to_str().and_then(|d| d.get(..2)).filter(|d| d.ends_with(':')) else { return };
    let old: Option<String> = read("drive.json");
    if old.as_deref() == Some(now) {
        return;
    }
    if let Some(old) = old {
        for name in ["playlist.json", "library.json", "personal.json"] {
            if let Some(mut v) = read::<Value>(name) {
                if move_drive(&mut v, &old, now, &mut HashMap::new(), &|p| Path::new(p).exists()) {
                    write(name, &v);
                }
            }
        }
    }
    write("drive.json", now);
}

/// Cambia la letra solo en las rutas cuya carpeta principal ya no está en la vieja y sí en la nueva.
fn move_drive(v: &mut Value, old: &str, new: &str, seen: &mut HashMap<String, bool>, exists: &dyn Fn(&str) -> bool) -> bool {
    let mut fix = |s: &str| -> Option<String> {
        let rest = s.strip_prefix(old).filter(|r| r.starts_with('\\'))?;
        let top = rest[1..].split('\\').next().unwrap_or("");
        let moved = *seen
            .entry(top.to_string())
            .or_insert_with(|| !exists(&format!("{old}\\{top}")) && exists(&format!("{new}\\{top}")));
        moved.then(|| format!("{new}{rest}"))
    };
    match v {
        Value::String(s) => {
            let new = fix(s);
            let changed = new.is_some();
            *s = new.unwrap_or_else(|| std::mem::take(s));
            changed
        }
        Value::Array(a) => a.iter_mut().fold(false, |c, v| move_drive(v, old, new, seen, exists) | c),
        Value::Object(o) => {
            let mut changed = false;
            *o = std::mem::take(o)
                .into_iter()
                .map(|(k, v)| {
                    let key = fix(&k);
                    changed |= key.is_some();
                    (key.unwrap_or(k), v)
                })
                .collect();
            o.values_mut().fold(changed, |c, v| move_drive(v, old, new, seen, exists) | c)
        }
        _ => false,
    }
}

/// Lo puso el instalador: el desinstalador está junto al programa.
pub fn installed() -> bool {
    std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").is_file())
}

pub fn skins_dir() -> PathBuf {
    dir().join("skins")
}

/// Presets propios del analizador
pub fn phases_dir() -> PathBuf {
    dir().join("analyzer")
}

pub fn read<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(dir().join(name)).ok()?).ok()
}

/// Escribe aparte y reemplaza: un corte de luz no deja el archivo a medias.
pub fn write<T: Serialize + ?Sized>(name: &str, v: &T) {
    let p = dir().join(name);
    let Ok(data) = serde_json::to_vec(v) else { return };
    let tmp = p.with_extension("tmp");
    let _ = std::fs::create_dir_all(dir());
    if std::fs::write(&tmp, data).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

pub fn load() -> (Settings, Vec<Item>) {
    (read("settings.json").unwrap_or_default(), read("playlist.json").unwrap_or_default())
}

pub fn save_settings(s: &Settings) {
    write("settings.json", s);
}

pub fn save_playlist(items: &[Item]) {
    write("playlist.json", items);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_needs_its_marker() {
        let d = std::env::temp_dir().join(format!("duramp-portable-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(portable_in(&d), None);
        std::fs::write(d.join("portable.txt"), "").unwrap();
        assert_eq!(portable_in(&d), Some(d.join("data")));
        assert_eq!(std::fs::read_dir(d.join("data")).unwrap().count(), 0);
        // Si no se puede crear la carpeta, usa la normal
        std::fs::remove_dir(d.join("data")).unwrap();
        std::fs::write(d.join("data"), "").unwrap();
        assert_eq!(portable_in(&d), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn music_follows_the_usb_drive() {
        let mut v = serde_json::json!({
            "root": "E:\\Música",
            "tracks": [{"path": "E:\\Música\\a.mp3", "title": "E: no es ruta"}, {"path": "C:\\Música\\b.mp3"}, {"path": "E:\\Se quedó\\c.mp3"}],
            "plays": {"E:\\Música\\a.mp3": 3},
        });
        let there = |p: &str| ["F:\\Música", "E:\\Se quedó", "F:\\Se quedó"].contains(&p);
        assert!(move_drive(&mut v, "E:", "F:", &mut HashMap::new(), &there));
        let want = serde_json::json!({
            "root": "F:\\Música",
            "tracks": [{"path": "F:\\Música\\a.mp3", "title": "E: no es ruta"}, {"path": "C:\\Música\\b.mp3"}, {"path": "E:\\Se quedó\\c.mp3"}],
            "plays": {"F:\\Música\\a.mp3": 3},
        });
        assert_eq!(v, want);
        assert!(!move_drive(&mut v, "E:", "F:", &mut HashMap::new(), &there));
    }
}
