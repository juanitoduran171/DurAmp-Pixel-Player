//! Qué filas muestra cada pestaña de la biblioteca. Solo datos: el dibujo y los clics están en app.rs.

use crate::library::{Ids, Kind, Library, Personal};
use crate::tr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Queue,
    Artists,
    Tracks,
    Favorites,
    Genres,
    Recent,
    Added,
    Folders,
    Search,
}

/// Las que tienen pestaña propia; las demás van en el menú "Más".
pub const TABS: [View; 4] = [View::Queue, View::Artists, View::Tracks, View::Favorites];
pub const MORE: [View; 4] = [View::Genres, View::Folders, View::Recent, View::Added];

impl View {
    pub fn name(self) -> &'static str {
        match self {
            View::Queue => tr("Lista", "Playlist"),
            View::Artists => tr("Artistas", "Artists"),
            View::Tracks => tr("Pistas", "Tracks"),
            View::Favorites => tr("Favoritos", "Favorites"),
            View::Genres => tr("Géneros", "Genres"),
            View::Recent => tr("Recientes", "Recent"),
            View::Added => tr("Añadidos", "Added"),
            View::Folders => tr("Carpetas", "Folders"),
            View::Search => tr("Buscar", "Search"),
        }
    }
    /// Para guardarla en los ajustes.
    pub fn from_index(i: u8) -> View {
        TABS.into_iter().chain(MORE).find(|v| *v as u8 == i).unwrap_or(View::Queue)
    }
    pub fn kind(self) -> Option<Kind> {
        match self {
            View::Artists => Some(Kind::Artist),
            View::Genres => Some(Kind::Genre),
            View::Folders => Some(Kind::Folder),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Row {
    PlayAll,
    ShuffleAll,
    PickFolder(&'static str),
    Note(String),
    Section(String),
    Group { title: String, detail: String, tracks: Ids },
    Track(u32),
}

#[derive(Default)]
pub struct Page {
    pub head: String,
    pub rows: Vec<Row>,
}

/// Un artista, álbum, género o carpeta abierto.
#[derive(Clone)]
pub struct Group {
    pub title: String,
    pub tracks: Ids,
}

pub fn count(n: usize) -> String {
    format!("{n} {}", if n == 1 { tr("pista", "track") } else { tr("pistas", "tracks") })
}

const MAX_GROUPS: usize = 30;
const MAX_TRACKS: usize = 300;

impl Page {
    /// Las canciones que se ven, en orden: es lo que suena al elegir una.
    pub fn tracks(&self) -> Ids {
        self.rows.iter().filter_map(|r| if let Row::Track(t) = r { Some(*t) } else { None }).collect()
    }

    fn list(head: String, ids: &[u32], empty: &str) -> Page {
        let mut rows = if ids.is_empty() { vec![Row::Note(empty.into())] } else { vec![Row::PlayAll, Row::ShuffleAll] };
        rows.extend(ids.iter().map(|&i| Row::Track(i)));
        Page { head, rows }
    }

    pub fn build(lib: &Library, me: &Personal, view: View, group: Option<&Group>, query: &str) -> Page {
        if lib.root.is_none() {
            let rows = vec![Row::PickFolder(tr("Elegir la carpeta de música…", "Choose your music folder…"))];
            return Page { head: tr("Biblioteca vacía", "Empty library").into(), rows };
        }
        if lib.tracks.is_empty() {
            let root = lib.root.as_ref().unwrap().display();
            return Page {
                head: view.name().into(),
                rows: vec![Row::Note(format!("{} {root}", tr("No hay música en", "No music in"))), Row::PickFolder(tr("Elegir otra carpeta…", "Choose another folder…"))],
            };
        }
        if let Some(g) = group {
            return Page::list(format!("‹  {} · {}", g.title, count(g.tracks.len())), &g.tracks, "");
        }
        if let Some(kind) = view.kind() {
            let g = lib.groups(kind);
            return Page { head: format!("{} · {}", view.name(), g.len()), rows: g.into_iter().map(group_row).collect() };
        }
        if view == View::Search {
            return Page::search(lib, query);
        }
        let (ids, empty) = match view {
            View::Favorites => (lib.resolve(&me.favorites), tr("Pulsa el corazón para agregar la canción que suena", "Press the heart to add the current song")),
            View::Recent => (lib.resolve(&me.history), tr("Aún no has escuchado nada", "You haven't played anything yet")),
            View::Added => (lib.recently_added(MAX_TRACKS), ""),
            _ => ((0..lib.tracks.len() as u32).collect(), ""),
        };
        Page::list(format!("{} · {}", view.name(), count(ids.len())), &ids, empty)
    }

    fn search(lib: &Library, query: &str) -> Page {
        if query.trim().is_empty() {
            let msg = tr("Escribe el nombre de un artista, álbum o canción", "Type an artist, album or song name");
            return Page { head: String::new(), rows: vec![Row::Note(msg.into())] };
        }
        let r = lib.search(query);
        let total = r.artists.len() + r.albums.len() + r.tracks.len();
        let mut rows = Vec::new();
        for (name, list) in [(tr("ARTISTAS", "ARTISTS"), r.artists), (tr("ÁLBUMES", "ALBUMS"), r.albums)] {
            if !list.is_empty() {
                rows.push(Row::Section(format!("{name} · {}", list.len())));
                rows.extend(list.into_iter().take(MAX_GROUPS).map(group_row));
            }
        }
        if !r.tracks.is_empty() {
            rows.push(Row::Section(format!("{} · {}", tr("PISTAS", "TRACKS"), r.tracks.len())));
            rows.extend(r.tracks.iter().take(MAX_TRACKS).map(|&i| Row::Track(i)));
        }
        if rows.is_empty() {
            rows.push(Row::Note(tr("Sin resultados", "No results").into()));
        }
        Page { head: total.to_string(), rows }
    }
}

fn group_row((title, tracks): (String, Ids)) -> Row {
    Row::Group { title, detail: tracks.len().to_string(), tracks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::sample;

    #[test]
    fn pages() {
        let (l, mut me) = (sample(), Personal::default());
        let p = Page::build(&l, &me, View::Artists, None, "");
        assert_eq!(p.rows.len(), 3);
        let Row::Group { title, tracks, .. } = &p.rows[0] else { panic!() };
        let g = Group { title: title.clone(), tracks: tracks.clone() };
        assert_eq!(Page::build(&l, &me, View::Artists, Some(&g), "").tracks(), g.tracks);
        assert_eq!(Page::build(&l, &me, View::Tracks, None, "").tracks(), [0, 1, 2, 3]);
        assert!(matches!(Page::build(&l, &me, View::Favorites, None, "").rows[..], [Row::Note(_)]));
        me.favorites = vec![l.tracks[2].path.clone(), "C:\\ya no existe.mp3".into()];
        assert_eq!(Page::build(&l, &me, View::Favorites, None, "").tracks(), [2]);
        assert!(matches!(Page::build(&Library::default(), &me, View::Tracks, None, "").rows[..], [Row::PickFolder(_)]));
    }

    #[test]
    fn view_survives_settings() {
        for v in TABS.into_iter().chain(MORE) {
            assert_eq!(View::from_index(v as u8), v);
        }
        assert_eq!(View::from_index(View::Search as u8), View::Queue);
    }
}
