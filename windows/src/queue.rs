//! Lista de reproducción: orden, aleatorio, repetición y canción actual. Sin audio ni pantalla.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Item {
    #[serde(skip)]
    pub uid: u64,
    pub path: PathBuf,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub duration_ms: u64,
    /// kbps
    #[serde(default)]
    pub bitrate: u32,
    /// Ya se leyeron sus etiquetas
    #[serde(default)]
    pub scanned: bool,
    #[serde(skip)]
    pub failed: bool,
}

impl Item {
    pub fn new(path: PathBuf) -> Item {
        let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Item { uid: 0, path, title, artist: String::new(), duration_ms: 0, bitrate: 0, scanned: false, failed: false }
    }
    pub fn label(&self) -> String {
        if self.artist.is_empty() { self.title.clone() } else { format!("{} - {}", self.artist, self.title) }
    }
}

#[derive(Default)]
pub struct Queue {
    pub items: Vec<Item>,
    pub cur: Option<usize>,
    pub repeat: bool,
    shuffle: bool,
    /// Orden aleatorio, por uid. Vacío si no hay aleatorio.
    order: Vec<u64>,
    last_uid: u64,
    rng: Rng,
}

/// xorshift64*: para mezclar canciones basta y sobra.
pub struct Rng(u64);

impl Default for Rng {
    fn default() -> Self {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Rng(t | 1)
    }
}

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as usize) % n
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

#[derive(Clone, Copy)]
pub enum Sort {
    Title,
    Artist,
    Path,
    Reverse,
    Random,
}

/// Minúsculas y sin tildes, para ordenar.
pub fn norm(s: &str) -> String {
    use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
    s.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

impl Queue {
    pub fn current(&self) -> Option<&Item> {
        self.items.get(self.cur?)
    }
    pub fn index_of(&self, uid: u64) -> Option<usize> {
        self.items.iter().position(|i| i.uid == uid)
    }
    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        self.order.clear();
        if on {
            self.order = self.items.iter().map(|i| i.uid).collect();
            self.rng.shuffle(&mut self.order);
            // La que suena va primero, para que después pasen todas las demás
            if let Some(u) = self.current().map(|i| i.uid) {
                let p = self.order.iter().position(|&o| o == u).unwrap();
                self.order.swap(0, p);
            }
        }
    }

    /// Añade al final o después de la actual (`next`). Devuelve el índice de la primera.
    pub fn add(&mut self, mut new: Vec<Item>, next: bool) -> usize {
        for i in &mut new {
            self.last_uid += 1;
            i.uid = self.last_uid;
        }
        let uids: Vec<u64> = new.iter().map(|i| i.uid).collect();
        let at = match self.cur {
            Some(c) if next => c + 1,
            _ => self.items.len(),
        };
        self.items.splice(at..at, new);
        if self.shuffle {
            let cur = self.current().map(|i| i.uid);
            let after = cur.and_then(|u| self.order.iter().position(|&o| o == u)).map_or(0, |p| p + 1);
            if next {
                self.order.splice(after..after, uids);
            } else {
                // Las nuevas se reparten entre las que faltan por sonar
                self.order.extend(uids);
                self.rng.shuffle(&mut self.order[after..]);
            }
        }
        at
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.cur = None;
    }

    /// Conserva solo los que cumplan `keep`. Devuelve true si la canción actual se quitó
    /// (queda como actual la que ocupa su lugar).
    pub fn retain(&mut self, keep: impl Fn(usize, &Item) -> bool) -> bool {
        let flags: Vec<bool> = self.items.iter().enumerate().map(|(i, it)| keep(i, it)).collect();
        let removed = self.cur.is_some_and(|c| !flags[c]);
        let before = self.cur.map(|c| flags[..c].iter().filter(|&&f| f).count());
        let mut f = flags.iter();
        self.items.retain(|_| *f.next().unwrap());
        if self.shuffle {
            let live: std::collections::HashSet<u64> = self.items.iter().map(|i| i.uid).collect();
            self.order.retain(|u| live.contains(u));
        }
        self.cur = before.filter(|_| !self.items.is_empty()).map(|b| b.min(self.items.len() - 1));
        removed
    }

    /// El usuario eligió esta canción.
    pub fn select(&mut self, i: usize) {
        if self.shuffle {
            // Pasa a sonar justo después de la anterior: así no se salta ninguna de las pendientes
            let uid = self.items[i].uid;
            let from = self.order.iter().position(|&o| o == uid).unwrap();
            let cur = self.current().and_then(|c| self.order.iter().position(|&o| o == c.uid));
            if cur.is_none_or(|c| from > c) {
                self.order.remove(from);
                self.order.insert(cur.map_or(0, |c| c + 1), uid);
            }
        }
        self.cur = Some(i);
    }

    /// La primera del orden aleatorio.
    pub fn first(&self) -> usize {
        self.order.first().and_then(|&u| self.index_of(u)).unwrap_or(0)
    }

    fn step(&self, forward: bool, wrap: bool) -> Option<usize> {
        let n = self.items.len();
        if n == 0 {
            return None;
        }
        let Some(cur) = self.cur else { return Some(0) };
        let mut pos = if self.shuffle { self.order.iter().position(|&o| o == self.items[cur].uid)? } else { cur };
        // Las que no se pudieron abrir se saltan
        for _ in 0..n {
            pos = match forward {
                true if pos + 1 < n => pos + 1,
                true if wrap => 0,
                false if pos > 0 => pos - 1,
                false if wrap => n - 1,
                _ => return None,
            };
            let i = if self.shuffle { self.index_of(self.order[pos])? } else { pos };
            if !self.items[i].failed {
                return Some(i);
            }
        }
        None
    }

    pub fn next(&self) -> Option<usize> {
        self.step(true, self.repeat)
    }
    pub fn prev(&self) -> Option<usize> {
        self.step(false, self.repeat)
    }

    /// Reordena sin perder la canción actual.
    pub fn sort(&mut self, by: Sort) {
        let uid = self.current().map(|i| i.uid);
        match by {
            Sort::Title => self.items.sort_by_cached_key(|i| norm(&i.title)),
            Sort::Artist => self.items.sort_by_cached_key(|i| (norm(&i.artist), norm(&i.title))),
            Sort::Path => self.items.sort_by_cached_key(|i| norm(&i.path.to_string_lossy())),
            Sort::Reverse => self.items.reverse(),
            Sort::Random => self.rng.shuffle(&mut self.items),
        }
        self.cur = uid.and_then(|u| self.index_of(u));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(n: usize) -> Queue {
        let mut q = Queue::default();
        q.add((0..n).map(|i| Item::new(format!("{i}.mp3").into())).collect(), false);
        q
    }

    #[test]
    fn linear_and_repeat() {
        let mut q = q(3);
        q.cur = Some(2);
        assert_eq!(q.next(), None);
        assert_eq!(q.prev(), Some(1));
        q.repeat = true;
        assert_eq!(q.next(), Some(0));
        q.cur = Some(0);
        assert_eq!(q.prev(), Some(2));
    }

    #[test]
    fn broken_files_are_skipped() {
        let mut q = q(4);
        q.cur = Some(0);
        q.repeat = true;
        q.items[1].failed = true;
        assert_eq!(q.next(), Some(2));
        q.items.iter_mut().for_each(|i| i.failed = true);
        assert_eq!(q.next(), None);
    }

    #[test]
    fn shuffle_plays_every_song_once() {
        let mut q = q(50);
        q.cur = Some(7);
        q.set_shuffle(true);
        let mut seen = vec![7];
        // A mitad de camino el usuario elige otra a mano: tampoco se debe perder ninguna
        while let Some(n) = q.next() {
            q.cur = Some(n);
            seen.push(n);
            if seen.len() == 20 {
                let pick = (0..50).find(|i| !seen.contains(i)).unwrap();
                q.select(pick);
                seen.push(pick);
            }
        }
        assert_eq!(seen.len(), 50);
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 50);
    }

    #[test]
    fn removing_keeps_current() {
        let mut q = q(5);
        q.set_shuffle(true);
        q.cur = Some(3);
        assert!(!q.retain(|i, _| i != 1));
        assert_eq!(q.current().unwrap().title, "3");
        assert!(q.retain(|i, _| i != 2));
        assert_eq!(q.current().unwrap().title, "4");
        q.retain(|_, _| false);
        assert_eq!((q.cur, q.next()), (None, None));
    }

    #[test]
    fn sort_and_insert_next() {
        let mut q = q(3);
        q.cur = Some(0);
        q.add(vec![Item::new("Ánimo.mp3".into())], true);
        assert_eq!(q.items[1].title, "Ánimo");
        q.sort(Sort::Title);
        assert_eq!(q.items[3].title, "Ánimo");
        assert_eq!(q.cur, Some(0));
        q.sort(Sort::Reverse);
        assert_eq!(q.cur, Some(3));
    }
}
