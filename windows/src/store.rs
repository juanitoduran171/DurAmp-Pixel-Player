//! Ajustes y lista guardados en %APPDATA%\DurAmp.

use crate::queue::Item;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};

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
    pub show_list: bool,
    pub list_h: i32,
    pub on_top: bool,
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
            show_list: true,
            list_h: 232,
            on_top: false,
            window: None,
            current: None,
            position_ms: 0,
        }
    }
}

/// `DURAMP_DATA` permite usar otra carpeta (pruebas, versión portátil).
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("DURAMP_DATA") {
        return d.into();
    }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DurAmp")
}

pub fn skins_dir() -> PathBuf {
    dir().join("skins")
}

fn read<T: DeserializeOwned>(p: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// Escribe aparte y reemplaza: un corte de luz no deja el archivo a medias.
fn write<T: Serialize + ?Sized>(p: &Path, v: &T) {
    let Ok(data) = serde_json::to_vec(v) else { return };
    let tmp = p.with_extension("tmp");
    let _ = std::fs::create_dir_all(dir());
    if std::fs::write(&tmp, data).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

pub fn load() -> (Settings, Vec<Item>) {
    let d = dir();
    (read(&d.join("settings.json")).unwrap_or_default(), read(&d.join("playlist.json")).unwrap_or_default())
}

pub fn save_settings(s: &Settings) {
    write(&dir().join("settings.json"), s);
}

pub fn save_playlist(items: &[Item]) {
    write(&dir().join("playlist.json"), items);
}
