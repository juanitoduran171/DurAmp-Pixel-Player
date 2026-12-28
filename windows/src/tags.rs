//! Etiquetas (título, artista, duración, bitrate) y búsqueda de música en carpetas.

use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use std::path::{Path, PathBuf};

pub const AUDIO: [&str; 9] = ["mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav", "mp4"];

pub fn has_ext(p: &Path, exts: &[&str]) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

#[derive(Debug, Default, Clone)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub bitrate: u32,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    /// disco × 1000 + pista
    pub track_no: u32,
}

pub fn read(p: &Path) -> Option<Tags> {
    // Las carátulas pueden pesar varios MB: no se leen
    let opt = ParseOptions::new().read_cover_art(false).parsing_mode(ParsingMode::Relaxed);
    let f = Probe::open(p).ok()?.options(opt).guess_file_type().ok()?.read().ok()?;
    let mut t = Tags { duration_ms: f.properties().duration().as_millis() as u64, ..Default::default() };
    t.bitrate = f.properties().audio_bitrate().or(f.properties().overall_bitrate()).unwrap_or(0);
    for tag in f.primary_tag().into_iter().chain(f.tags()) {
        let clean = |s: Option<std::borrow::Cow<str>>| s.map(|s| fix_mojibake(s.trim())).unwrap_or_default();
        if t.title.is_empty() {
            t.title = clean(tag.title());
        }
        if t.artist.is_empty() {
            t.artist = clean(tag.artist());
        }
        if t.album.is_empty() {
            t.album = clean(tag.album());
        }
        if t.album_artist.is_empty() {
            t.album_artist = clean(tag.get_string(&ItemKey::AlbumArtist).map(Into::into));
        }
        if t.genre.is_empty() {
            t.genre = clean(tag.genre());
        }
        if t.track_no == 0 {
            t.track_no = tag.disk().unwrap_or(0).min(999) * 1000 + tag.track().unwrap_or(0).min(999);
        }
    }
    Some(t)
}

/// Etiquetas UTF-8 leídas como Latin-1 ("ArcÃ¡ngel" → "Arcángel").
pub fn fix_mojibake(s: &str) -> String {
    let bytes: Option<Vec<u8>> = s.chars().map(|c| u8::try_from(c as u32).ok()).collect();
    match bytes {
        Some(b) if b.iter().any(|b| matches!(b, 0xC2 | 0xC3 | 0xC5 | 0xE2)) => String::from_utf8(b).unwrap_or_else(|_| s.into()),
        _ => s.into(),
    }
}

/// Archivos de audio de una carpeta y sus subcarpetas, ordenados por carpeta y nombre.
/// Un archivo suelto se devuelve tal cual.
pub fn collect(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for r in roots {
        walk(r, 0, &mut out);
    }
    out
}

fn walk(p: PathBuf, depth: u32, out: &mut Vec<PathBuf>) {
    if !p.is_dir() {
        if has_ext(&p, &AUDIO) {
            out.push(p);
        }
        return;
    }
    if depth > 32 {
        return; // enlaces en círculo
    }
    let Ok(rd) = std::fs::read_dir(&p) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    v.sort_by_cached_key(|p| crate::queue::norm(&p.to_string_lossy()));
    for e in v {
        walk(e, depth + 1, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mojibake() {
        assert_eq!(fix_mojibake("ArcÃ¡ngel"), "Arcángel");
        assert_eq!(fix_mojibake("Árbol"), "Árbol");
        assert_eq!(fix_mojibake("Ã solo"), "Ã solo");
        assert_eq!(fix_mojibake("日本"), "日本");
    }
}
