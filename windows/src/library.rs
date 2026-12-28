//! Biblioteca: la música de la carpeta elegida, con sus etiquetas. Se guarda en library.json y al
//! arrancar solo se vuelven a leer los archivos nuevos o cambiados.

use crate::queue::{norm, Item};
use crate::{store, tags, tr};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

/// Sin .mp4: en una carpeta de música suelen ser videos.
const EXTS: [&str; 8] = ["mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav"];
const MAX_HISTORY: usize = 200;

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    artist: String,
    album: String,
    album_artist: String,
    genre: String,
    pub duration_ms: u64,
    bitrate: u32,
    /// disco × 1000 + pista
    track_no: u32,
    added: u64,
    mtime: u64,
    size: u64,
    #[serde(skip)]
    key: Keys,
}

/// Textos sin tildes ni mayúsculas, para ordenar y buscar; se calculan una vez al cargar.
#[derive(Clone, Default, Debug)]
struct Keys {
    title: String,
    artist: String,
    album: String,
    file: String,
    folder: String,
}

impl Track {
    pub fn artist(&self) -> &str {
        if self.artist.is_empty() { tr("Artista desconocido", "Unknown artist") } else { &self.artist }
    }
    pub fn album(&self) -> &str {
        if self.album.is_empty() { tr("Álbum desconocido", "Unknown album") } else { &self.album }
    }
    fn genre(&self) -> &str {
        if self.genre.is_empty() { tr("Sin género", "No genre") } else { &self.genre }
    }
    pub fn item(&self) -> Item {
        let mut i = Item::new(self.path.clone());
        (i.title, i.artist) = (self.title.clone(), self.artist.clone());
        (i.duration_ms, i.bitrate, i.scanned) = (self.duration_ms, self.bitrate, true);
        i
    }

    fn prepare(&mut self, root: &Path) {
        let folder = self.path.parent().and_then(|p| p.strip_prefix(root).ok()).map(|p| p.to_string_lossy().into_owned());
        self.key = Keys {
            title: norm(&self.title),
            artist: norm(self.artist()),
            album: norm(self.album()),
            file: norm(&self.path.file_name().unwrap_or_default().to_string_lossy()),
            folder: folder.filter(|f| !f.is_empty()).unwrap_or_else(|| root_name(root)),
        };
    }

    fn read_tags(&mut self) {
        self.title = self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let Some(t) = tags::read(&self.path) else { return };
        if !t.title.is_empty() {
            self.title = t.title;
        }
        (self.artist, self.album, self.album_artist, self.genre) = (t.artist, t.album, t.album_artist, t.genre);
        (self.duration_ms, self.bitrate, self.track_no) = (t.duration_ms, t.bitrate, t.track_no);
    }
}

fn root_name(root: &Path) -> String {
    root.file_name().map_or(root.to_string_lossy(), |n| n.to_string_lossy()).into_owned()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Artist,
    Genre,
    Folder,
}

/// Índices dentro de `Library::tracks`.
pub type Ids = Vec<u32>;

pub struct Found {
    pub artists: Vec<(String, Ids)>,
    pub albums: Vec<(String, Ids)>,
    pub tracks: Ids,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Library {
    pub root: Option<PathBuf>,
    /// Ordenadas por título
    pub tracks: Vec<Track>,
    #[serde(skip)]
    by_path: HashMap<PathBuf, u32>,
}

impl Library {
    fn new(root: PathBuf, mut tracks: Vec<Track>) -> Library {
        tracks.iter_mut().for_each(|t| t.prepare(&root));
        tracks.sort_by(|a, b| (&a.key.title, &a.key.artist).cmp(&(&b.key.title, &b.key.artist)));
        let by_path = tracks.iter().enumerate().map(|(i, t)| (t.path.clone(), i as u32)).collect();
        Library { root: Some(root), tracks, by_path }
    }

    pub fn load() -> Library {
        let l: Library = store::read("library.json").unwrap_or_default();
        l.root.map_or_else(Library::default, |r| Library::new(r, l.tracks))
    }

    pub fn save(&self) {
        store::write("library.json", self);
    }

    pub fn find(&self, p: &Path) -> Option<u32> {
        self.by_path.get(p).copied()
    }

    pub fn resolve<'a>(&self, paths: impl IntoIterator<Item = &'a PathBuf>) -> Ids {
        paths.into_iter().filter_map(|p| self.find(p)).collect()
    }

    fn t(&self, i: u32) -> &Track {
        &self.tracks[i as usize]
    }

    fn sort_by_album(&self, ids: &mut Ids) {
        ids.sort_by_key(|&i| {
            let t = self.t(i);
            (&t.key.album, t.track_no, &t.key.title)
        });
    }

    /// Agrupa en orden alfabético; los nombres que solo difieren en tildes o mayúsculas van juntos.
    pub fn groups(&self, kind: Kind) -> Vec<(String, Ids)> {
        let mut map: BTreeMap<String, (String, Ids)> = BTreeMap::new();
        for (i, t) in self.tracks.iter().enumerate() {
            let name = match kind {
                Kind::Artist => t.artist(),
                Kind::Genre => t.genre(),
                Kind::Folder => &t.key.folder,
            };
            let key = if kind == Kind::Artist { t.key.artist.clone() } else { norm(name) };
            map.entry(key).or_insert_with(|| (name.to_string(), Ids::new())).1.push(i as u32);
        }
        let mut out: Vec<_> = map.into_values().collect();
        for (_, ids) in &mut out {
            if kind == Kind::Folder {
                ids.sort_by_key(|&i| &self.t(i).key.file);
            } else {
                self.sort_by_album(ids);
            }
        }
        out
    }

    pub fn recently_added(&self, max: usize) -> Ids {
        let mut v: Ids = (0..self.tracks.len() as u32).collect();
        v.sort_by_key(|&i| std::cmp::Reverse(self.t(i).added));
        v.truncate(max);
        v
    }

    /// Todas las palabras deben aparecer, sin importar tildes ni mayúsculas.
    pub fn search(&self, query: &str) -> Found {
        let q = norm(query);
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut artists: BTreeMap<&str, (String, Ids)> = BTreeMap::new();
        let mut albums: BTreeMap<(&str, String), (String, Ids)> = BTreeMap::new();
        let mut tracks = Ids::new();
        if words.is_empty() {
            return Found { artists: vec![], albums: vec![], tracks };
        }
        for (i, t) in self.tracks.iter().enumerate() {
            let (k, i) = (&t.key, i as u32);
            let all = |a: &str, b: &str| words.iter().all(|w| a.contains(w) || b.contains(w));
            if all(&k.artist, "") {
                artists.entry(&k.artist).or_insert_with(|| (t.artist().into(), Ids::new())).1.push(i);
            }
            if k.album.contains(words[0]) && all(&k.album, &k.artist) {
                // Dos discos con el mismo nombre se distinguen por el artista del álbum o, si no lo dice, por la carpeta
                let owner = if t.album_artist.is_empty() { k.folder.clone() } else { norm(&t.album_artist) };
                albums.entry((&k.album, owner)).or_insert_with(|| (t.album().into(), Ids::new())).1.push(i);
            }
            if all(&k.title, &k.artist) {
                tracks.push(i);
            }
        }
        let finish = |mut v: Vec<(String, Ids)>| {
            v.iter_mut().for_each(|g| self.sort_by_album(&mut g.1));
            v
        };
        Found { artists: finish(artists.into_values().collect()), albums: finish(albums.into_values().collect()), tracks }
    }

    /// Vuelve a leer la carpeta. None si no cambió nada; error si la carpeta no está (p. ej. un disco desconectado).
    pub fn scan(root: &Path, old: &Library, progress: impl Fn(usize, usize) + Sync) -> Result<Option<Library>, ()> {
        let mut files = Vec::new();
        walk(root, 0, &mut files).map_err(|_| ())?;
        let same_root = old.root.as_deref() == Some(root);
        let mut kept = Vec::new();
        let mut fresh = Vec::new();
        for f in files {
            match old.find(&f.path).map(|i| old.t(i)).filter(|o| (o.mtime, o.size) == (f.mtime, f.size)) {
                Some(o) => kept.push(o.clone()),
                None => fresh.push(f),
            }
        }
        if same_root && fresh.is_empty() && kept.len() == old.tracks.len() {
            return Ok(None);
        }
        let (next, total) = (AtomicUsize::new(0), fresh.len());
        let out = Mutex::new(kept);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, Relaxed);
                    let Some(f) = fresh.get(i) else { break };
                    let mut t = f.clone();
                    t.read_tags();
                    out.lock().unwrap().push(t);
                    if i % 100 == 0 {
                        progress(i, total);
                    }
                });
            }
        });
        Ok(Some(Library::new(root.into(), out.into_inner().unwrap())))
    }
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<Track>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)?.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let (name, path) = (e.file_name(), e.path());
        if m.is_dir() {
            if depth < 32 && name != "$RECYCLE.BIN" && name != "System Volume Information" {
                let _ = walk(&path, depth + 1, out); // una subcarpeta sin permiso no impide leer el resto
            }
        } else if tags::has_ext(&path, &EXTS) {
            let secs = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            out.push(Track { path, added: secs(m.created()), mtime: secs(m.modified()), size: m.len(), ..Default::default() });
        }
    }
    Ok(())
}

/// Favoritos e historial; el más reciente primero.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Personal {
    pub favorites: Vec<PathBuf>,
    pub history: Vec<PathBuf>,
}

impl Personal {
    pub fn load() -> Personal {
        store::read("personal.json").unwrap_or_default()
    }
    pub fn save(&self) {
        store::write("personal.json", self);
    }
    pub fn is_favorite(&self, p: &Path) -> bool {
        self.favorites.iter().any(|f| f == p)
    }
    /// Devuelve el estado nuevo.
    pub fn toggle_favorite(&mut self, p: &Path) -> bool {
        let n = self.favorites.len();
        self.favorites.retain(|f| f != p);
        let on = self.favorites.len() == n;
        if on {
            self.favorites.insert(0, p.into());
        }
        self.save();
        on
    }
    pub fn played(&mut self, p: &Path) {
        self.history.retain(|h| h != p);
        self.history.insert(0, p.into());
        self.history.truncate(MAX_HISTORY);
        self.save();
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sample() -> Library {
        let t = |path: &str, title: &str, artist: &str, album: &str, no: u32, added: u64| Track {
            path: path.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            track_no: no,
            added,
            ..Default::default()
        };
        Library::new(
            "C:\\M".into(),
            vec![
                t("C:\\M\\a\\2.mp3", "Zeta", "Árbol", "Uno", 2, 5),
                t("C:\\M\\a\\1.mp3", "Beta", "arbol", "Uno", 1, 9),
                t("C:\\M\\b\\1.mp3", "Alfa", "Mar", "Uno", 1, 7),
                t("C:\\M\\suelta.mp3", "Canción del árbol", "", "", 0, 1),
            ],
        )
    }

    fn titles(l: &Library, ids: &Ids) -> Vec<String> {
        ids.iter().map(|&i| l.t(i).title.clone()).collect()
    }

    #[test]
    fn groups_merge_accents_and_sort_by_track() {
        let l = sample();
        let g = l.groups(Kind::Artist);
        assert_eq!(g.len(), 3);
        assert_eq!(titles(&l, &g[0].1), ["Beta", "Zeta"]);
        let f: Vec<String> = l.groups(Kind::Folder).into_iter().map(|g| g.0).collect();
        assert_eq!(f, ["a", "b", "M"]);
        assert_eq!(titles(&l, &l.recently_added(2)), ["Beta", "Alfa"]);
    }

    #[test]
    fn search_ignores_accents_and_splits_albums() {
        let l = sample();
        let r = l.search("ARBOL");
        assert_eq!((r.artists.len(), r.albums.len()), (1, 0));
        assert_eq!(titles(&l, &r.tracks), ["Beta", "Canción del árbol", "Zeta"]);
        assert_eq!(l.search("uno").albums.len(), 2);
        assert_eq!(titles(&l, &l.search("zeta árb").tracks), ["Zeta"]);
        assert!(l.search("  ").tracks.is_empty());
    }

    #[test]
    fn scan_reads_only_what_changed() {
        let d = std::env::temp_dir().join(format!("duramp-lib-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        for f in ["uno.mp3", "sub\\dos.flac", "nota.txt"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let l = Library::scan(&d, &Library::default(), |_, _| {}).unwrap().unwrap();
        assert_eq!(l.tracks.len(), 2);
        assert!(Library::scan(&d, &l, |_, _| {}).unwrap().is_none());
        std::fs::remove_file(d.join("uno.mp3")).unwrap();
        let l = Library::scan(&d, &l, |_, _| {}).unwrap().unwrap();
        assert_eq!(l.tracks[0].title, "dos");
        std::fs::remove_dir_all(&d).unwrap();
        assert!(Library::scan(&d, &l, |_, _| {}).is_err());
    }

    #[test]
    fn favorites_newest_first() {
        let mut p = Personal::default();
        std::env::set_var("DURAMP_DATA", std::env::temp_dir().join("duramp-test-data"));
        assert!(p.toggle_favorite(Path::new("a")));
        assert!(p.toggle_favorite(Path::new("b")));
        assert_eq!(p.favorites[0], Path::new("b"));
        assert!(!p.toggle_favorite(Path::new("a")));
        assert!(!p.is_favorite(Path::new("a")));
    }
}
